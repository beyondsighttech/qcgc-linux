//! Sandboxed Lua 5.4 arcade game runtime (`mlua` vendored) supporting `games/luaglib.game`
//! and QCGC arcade game archives (`games/<name>.game`).
//!
//! Security: removes `io`, `debug`, `dofile`, `loadfile`, `package.loadlib`, strips filesystem
//! searchers, restricts `os` to read-only time helpers, enforces text-only `load()`, and installs
//! a periodic instruction hook so `stop()` cleanly aborts infinite loops without deadlocking.

use crate::assets::{AssetStore, LUAGLIB_ARCHIVE_PASSWORD};
use crate::audio::{AudioBus, AudioEngine};
use crate::speech::SpeechEngine;
use aes::Aes128;
use base64::Engine as _;
use md5::{Digest as _, Md5};
use mlua::{Function, HookTriggers, Lua, MultiValue, Result as LuaResult, Table, Value as LuaValue, VmState};
use ofb::cipher::{KeyIvInit, StreamCipher};
use sha2::Sha256;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

type Aes128Ofb = ofb::Ofb<Aes128>;

#[derive(Clone, Default)]
pub struct InputState {
    pub keys_down: Arc<Mutex<HashSet<i32>>>,
    pub keys_pressed: Arc<Mutex<HashSet<i32>>>,
    pub keys_released: Arc<Mutex<HashSet<i32>>>,
    pub reliable_in: Arc<Mutex<VecDeque<Vec<u8>>>>,
    pub unreliable_in: Arc<Mutex<VecDeque<Vec<u8>>>>,
}

impl InputState {
    pub fn push_reliable(&self, bytes: Vec<u8>) {
        if let Ok(mut q) = self.reliable_in.lock() {
            if q.len() < 4096 {
                q.push_back(bytes);
            }
        }
    }

    pub fn key_down(&self, code: i32) {
        if let Ok(mut d) = self.keys_down.lock() {
            if d.insert(code) {
                if let Ok(mut p) = self.keys_pressed.lock() {
                    p.insert(code);
                }
            }
        }
    }

    pub fn key_up(&self, code: i32) {
        if let Ok(mut d) = self.keys_down.lock() {
            d.remove(&code);
        }
        if let Ok(mut r) = self.keys_released.lock() {
            r.insert(code);
        }
    }
}

pub struct LuaGameHost {
    stop_flag: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    pub input: InputState,
}

impl LuaGameHost {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        game_name: String,
        game_password: String,
        username: String,
        assets: AssetStore,
        speech: SpeechEngine,
        audio: AudioEngine,
        on_history: Arc<dyn Fn(String, i32) + Send + Sync>,
        on_server_cmd: Arc<dyn Fn(String) + Send + Sync>,
        on_exit: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_bg = stop_flag.clone();
        let input = InputState::default();
        let input_bg = input.clone();

        audio.set_arcade_mode(true);
        let handle = thread::Builder::new()
            .name(format!("qcgc-lua-{game_name}"))
            .spawn(move || {
                let res = run_lua_game(
                    &game_name,
                    &game_password,
                    &username,
                    &assets,
                    &speech,
                    &audio,
                    &input_bg,
                    stop_bg.clone(),
                    on_history.clone(),
                    on_server_cmd.clone(),
                );
                audio.set_arcade_mode(false);
                if let Err(e) = res {
                    let msg = e.to_string();
                    if !msg.contains("__qcgc_stop__") {
                        log::error!("Lua arcade game '{game_name}' error: {msg}");
                        on_history(format!("Lua error: {msg}"), 0);
                    }
                }
                on_exit();
            })
            .expect("spawn lua game thread");

        Self {
            stop_flag,
            handle: Some(handle),
            input,
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            // Instruction hook aborts pure-Lua loops within ~10k ops; join off-thread if somehow stuck in FFI.
            let (tx, rx) = std::sync::mpsc::channel();
            thread::Builder::new()
                .name("qcgc-lua-join".into())
                .spawn(move || {
                    let _ = h.join();
                    let _ = tx.send(());
                })
                .ok();
            let _ = rx.recv_timeout(Duration::from_millis(750));
        }
    }
}

impl Drop for LuaGameHost {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
}

/// Remove dangerous Lua stdlib globals and restrict `load()` to text mode only (no bytecode).
pub(crate) fn sandbox_lua(lua: &Lua) -> LuaResult<()> {
    let g = lua.globals();
    // Strip filesystem, debug, and arbitrary file-loading primitives.
    g.set("io", LuaValue::Nil)?;
    g.set("debug", LuaValue::Nil)?;
    g.set("dofile", LuaValue::Nil)?;
    g.set("loadfile", LuaValue::Nil)?;

    // Restrict `os` to pure read-only time helpers (games commonly call os.time/clock/date/difftime).
    if let Ok(os_tbl) = g.get::<Table>("os") {
        let safe_os = lua.create_table()?;
        for key in ["clock", "date", "difftime", "time"] {
            if let Ok(val) = os_tbl.get::<LuaValue>(key) {
                safe_os.set(key, val)?;
            }
        }
        g.set("os", safe_os)?;
    }

    // Wrap `load` so binary Lua bytecode chunks are refused.
    if let Ok(orig_load) = g.get::<Function>("load") {
        let safe_load = lua.create_function(
            move |_, (chunk, name, _mode, env): (LuaValue, Option<String>, Option<String>, Option<LuaValue>)| {
                let text_mode = "t".to_string();
                let res: MultiValue = match env {
                    Some(e) => orig_load.call((chunk, name, text_mode, e))?,
                    None => orig_load.call((chunk, name, text_mode))?,
                };
                Ok(res)
            },
        )?;
        g.set("load", safe_load)?;
    }

    // Strip filesystem/native-library loading from `package`.
    if let Ok(pkg) = g.get::<Table>("package") {
        pkg.set("loadlib", LuaValue::Nil)?;
        pkg.set("path", "")?;
        pkg.set("cpath", "")?;
        pkg.set("searchpath", LuaValue::Nil)?;
    }
    Ok(())
}

/// Install an instruction hook that aborts Lua execution when `stop_flag` is set.
pub(crate) fn install_stop_hook(lua: &Lua, stop_flag: Arc<AtomicBool>) -> LuaResult<()> {
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        move |_lua, _debug| {
            if stop_flag.load(Ordering::SeqCst) {
                Err(mlua::Error::RuntimeError("__qcgc_stop__".into()))
            } else {
                Ok(VmState::Continue)
            }
        },
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_lua_game(
    game_name: &str,
    game_password: &str,
    username: &str,
    assets: &AssetStore,
    speech: &SpeechEngine,
    audio: &AudioEngine,
    input: &InputState,
    stop_flag: Arc<AtomicBool>,
    on_history: Arc<dyn Fn(String, i32) + Send + Sync>,
    on_server_cmd: Arc<dyn Fn(String) + Send + Sync>,
) -> LuaResult<()> {
    let lua = Lua::new();
    sandbox_lua(&lua)?;
    install_stop_hook(&lua, stop_flag.clone())?;
    let pw_bytes = game_password.as_bytes().to_vec();

    // Replace `package.searchers` with ONLY our sandboxed game/luaglib archive searcher.
    {
        let assets_c = assets.clone();
        let game_c = game_name.to_string();
        let pw_c = pw_bytes.clone();
        let searcher = lua.create_function(move |lua, modname: String| {
            if modname.contains("..") || modname.contains('/') || modname.contains('\\') {
                return Ok(LuaValue::String(
                    lua.create_string(format!("\n\tinvalid module name '{modname}'"))?,
                ));
            }
            let rel = format!("{}.lua", modname.replace('.', "/"));
            let bytes = assets_c
                .load_game_file(&game_c, &rel, Some(&pw_c))
                .or_else(|| assets_c.load_game_file("luaglib", &rel, Some(LUAGLIB_ARCHIVE_PASSWORD)));
            match bytes {
                Some(buf) => {
                    let chunk = lua
                        .load(&buf)
                        .set_mode(mlua::ChunkMode::Text)
                        .set_name(format!("@{rel}"))
                        .into_function()?;
                    Ok(LuaValue::Function(chunk))
                }
                None => Ok(LuaValue::String(
                    lua.create_string(format!("\n\tno file '{rel}' in {game_c}.game or luaglib.game"))?,
                )),
            }
        })?;
        let pkg: Table = lua.globals().get("package")?;
        let new_searchers = lua.create_table()?;
        if let Ok(preload_searcher) = pkg.get::<Table>("searchers").and_then(|s| s.get::<Function>(1)) {
            new_searchers.set(1, preload_searcher)?;
            new_searchers.set(2, searcher)?;
        } else {
            new_searchers.set(1, searcher)?;
        }
        pkg.set("searchers", new_searchers)?;
    }

    register_crypto(&lua)?;
    register_math_ext(&lua)?;
    register_utf8_ext(&lua)?;
    register_runtime_globals(
        &lua,
        assets,
        speech,
        audio,
        input,
        stop_flag.clone(),
        username,
        on_history,
        on_server_cmd,
    )?;

    let start = Instant::now();
    lua.globals().set(
        "tick",
        lua.create_function(move |_, ()| Ok(start.elapsed().as_millis() as i64))?,
    )?;
    lua.globals().set("tickspersec", 1000i64)?;

    let main_bytes = assets
        .load_game_file(game_name, "main.lua", Some(&pw_bytes))
        .ok_or_else(|| {
            mlua::Error::RuntimeError(format!("No main.lua found in games/{game_name}.game"))
        })?;

    lua.load(&main_bytes)
        .set_mode(mlua::ChunkMode::Text)
        .set_name("@main.lua")
        .exec()?;

    if let Ok(update_fn) = lua.globals().get::<Function>("update") {
        while !stop_flag.load(Ordering::SeqCst) {
            let cont: Option<bool> = update_fn.call(())?;
            if cont == Some(false) {
                break;
            }
            thread::sleep(Duration::from_millis(16));
        }
    }

    Ok(())
}

fn aes128_ofb_crypt(data: &[u8], key: &[u8], iv: &[u8]) -> LuaResult<Vec<u8>> {
    if key.len() != 16 {
        return Err(mlua::Error::RuntimeError(format!(
            "AES-128 key must be 16 bytes, got {}",
            key.len()
        )));
    }
    if iv.len() != 16 {
        return Err(mlua::Error::RuntimeError(format!(
            "AES-128 IV must be 16 bytes, got {}",
            iv.len()
        )));
    }
    let mut buf = data.to_vec();
    let k: [u8; 16] = key.try_into().expect("checked 16 bytes");
    let ivb: [u8; 16] = iv.try_into().expect("checked 16 bytes");
    let mut cipher = Aes128Ofb::new(&k.into(), &ivb.into());
    cipher.apply_keystream(&mut buf);
    Ok(buf)
}

fn register_crypto(lua: &Lua) -> LuaResult<()> {
    let t = lua.create_table()?;
    t.set(
        "base64encode",
        lua.create_function(|_, s: mlua::String| {
            Ok(base64::engine::general_purpose::STANDARD.encode(s.as_bytes()))
        })?,
    )?;
    t.set(
        "base64decode",
        lua.create_function(|lua, s: String| {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(s.as_bytes())
                .map_err(mlua::Error::external)?;
            lua.create_string(bytes)
        })?,
    )?;
    t.set(
        "hexencode",
        lua.create_function(|_, s: mlua::String| Ok(hex::encode(s.as_bytes())))?,
    )?;
    t.set(
        "hexdecode",
        lua.create_function(|lua, s: String| {
            let bytes = hex::decode(s).map_err(mlua::Error::external)?;
            lua.create_string(bytes)
        })?,
    )?;
    t.set(
        "md5",
        lua.create_function(|_, s: mlua::String| {
            let mut h = Md5::new();
            h.update(s.as_bytes());
            Ok(hex::encode(h.finalize()))
        })?,
    )?;
    t.set(
        "sha256",
        lua.create_function(|_, s: mlua::String| {
            let mut h = Sha256::new();
            h.update(s.as_bytes());
            Ok(hex::encode(h.finalize()))
        })?,
    )?;
    t.set(
        "crc32",
        lua.create_function(|_, s: mlua::String| Ok(crc32fast::hash(&s.as_bytes())))?,
    )?;
    t.set(
        "aesencrypt",
        lua.create_function(|lua, (data, key, iv): (mlua::String, mlua::String, mlua::String)| {
            let out = aes128_ofb_crypt(&data.as_bytes(), &key.as_bytes(), &iv.as_bytes())?;
            lua.create_string(out)
        })?,
    )?;
    t.set(
        "aesdecrypt",
        lua.create_function(|lua, (data, key, iv): (mlua::String, mlua::String, mlua::String)| {
            let out = aes128_ofb_crypt(&data.as_bytes(), &key.as_bytes(), &iv.as_bytes())?;
            lua.create_string(out)
        })?,
    )?;
    lua.globals().set("crypto", t)?;
    Ok(())
}

fn register_math_ext(lua: &Lua) -> LuaResult<()> {
    let m: Table = lua.globals().get("math")?;
    m.set("truncate", lua.create_function(|_, x: f64| Ok(x.trunc()))?)?;
    m.set("round", lua.create_function(|_, x: f64| Ok(x.round()))?)?;
    m.set(
        "clamp",
        lua.create_function(|_, (x, lo, hi): (f64, f64, f64)| Ok(x.clamp(lo, hi)))?,
    )?;
    m.set("isnan", lua.create_function(|_, x: f64| Ok(x.is_nan()))?)?;
    m.set("isinf", lua.create_function(|_, x: f64| Ok(x.is_infinite()))?)?;
    m.set("isfinite", lua.create_function(|_, x: f64| Ok(x.is_finite()))?)?;
    m.set("isinteger", lua.create_function(|_, x: f64| Ok(x.is_finite() && x.fract() == 0.0))?)?;
    m.set(
        "gcd",
        lua.create_function(|_, (mut a, mut b): (i64, i64)| {
            a = a.saturating_abs();
            b = b.saturating_abs();
            while b != 0 {
                let t = b;
                b = a % b;
                a = t;
            }
            Ok(a)
        })?,
    )?;
    m.set(
        "lcm",
        lua.create_function(|_, (a, b): (i64, i64)| {
            let (mut x, mut y) = (a.saturating_abs(), b.saturating_abs());
            if x == 0 || y == 0 {
                return Ok(0i64);
            }
            while y != 0 {
                let t = y;
                y = x % y;
                x = t;
            }
            Ok((a.saturating_abs() / x).saturating_mul(b.saturating_abs()))
        })?,
    )?;
    m.set(
        "smoothstep",
        lua.create_function(|_, (edge0, edge1, x): (f64, f64, f64)| {
            let denom = edge1 - edge0;
            if denom.abs() < f64::EPSILON {
                return Ok(if x < edge0 { 0.0 } else { 1.0 });
            }
            let t = ((x - edge0) / denom).clamp(0.0, 1.0);
            Ok(t * t * (3.0 - 2.0 * t))
        })?,
    )?;
    Ok(())
}

fn register_utf8_ext(lua: &Lua) -> LuaResult<()> {
    let u: Table = lua.globals().get("utf8")?;
    u.set("lower", lua.create_function(|_, s: String| Ok(s.to_lowercase()))?)?;
    u.set("upper", lua.create_function(|_, s: String| Ok(s.to_uppercase()))?)?;
    u.set("trim", lua.create_function(|_, s: String| Ok(s.trim().to_string()))?)?;
    u.set(
        "capitalize",
        lua.create_function(|_, s: String| {
            let mut chars = s.chars();
            let Some(first) = chars.next() else {
                return Ok(String::new());
            };
            Ok(first.to_uppercase().collect::<String>() + chars.as_str())
        })?,
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn register_runtime_globals(
    lua: &Lua,
    assets: &AssetStore,
    speech: &SpeechEngine,
    audio: &AudioEngine,
    input: &InputState,
    stop_flag: Arc<AtomicBool>,
    username: &str,
    on_history: Arc<dyn Fn(String, i32) + Send + Sync>,
    on_server_cmd: Arc<dyn Fn(String) + Send + Sync>,
) -> LuaResult<()> {
    let sp = speech.clone();
    let sp_b = speech.clone();
    let sp_a = speech.clone();
    let au = audio.clone();
    let au_stop = audio.clone();
    let au_l = audio.clone();
    let assets_c = assets.clone();

    let win = lua.create_table()?;
    let hist_cb = on_history.clone();
    win.set(
        "say",
        lua.create_function(move |_, (text, hist): (String, Option<bool>)| {
            sp.speak(&text, true);
            if hist.unwrap_or(false) {
                hist_cb(text, 1);
            }
            Ok(())
        })?,
    )?;
    let hist_cb2 = on_history.clone();
    win.set(
        "history",
        lua.create_function(move |_, (text, ch): (String, Option<i32>)| {
            hist_cb2(text, ch.unwrap_or(1));
            Ok(())
        })?,
    )?;
    win.set(
        "braille",
        lua.create_function(move |_, text: String| {
            sp_b.braille(&text);
            Ok(())
        })?,
    )?;
    let hist_alert = on_history;
    win.set(
        "alert",
        lua.create_function(move |_, (text, _title): (String, Option<String>)| {
            sp_a.speak(&text, true);
            hist_alert(text, 0);
            Ok(())
        })?,
    )?;
    let stop_sleep = stop_flag;
    win.set(
        "sleep",
        lua.create_function(move |_, ms: u64| {
            let step = 10u64;
            let mut rem = ms;
            while rem > 0 {
                if stop_sleep.load(Ordering::SeqCst) {
                    return Err(mlua::Error::RuntimeError("__qcgc_stop__".into()));
                }
                thread::sleep(Duration::from_millis(rem.min(step)));
                rem = rem.saturating_sub(step);
            }
            Ok(())
        })?,
    )?;

    let inp_down = input.clone();
    win.set(
        "isdown",
        lua.create_function(move |_, key: i32| {
            Ok(inp_down.keys_down.lock().map(|g| g.contains(&key)).unwrap_or(false))
        })?,
    )?;
    let inp_pressed = input.clone();
    win.set(
        "ispressed",
        lua.create_function(move |_, key: i32| {
            Ok(inp_pressed
                .keys_pressed
                .lock()
                .map(|mut g| g.remove(&key))
                .unwrap_or(false))
        })?,
    )?;
    let inp_rel = input.clone();
    win.set(
        "isreleased",
        lua.create_function(move |_, key: i32| {
            Ok(inp_rel
                .keys_released
                .lock()
                .map(|mut g| g.remove(&key))
                .unwrap_or(false))
        })?,
    )?;
    lua.globals().set("window", win)?;

    let aud = lua.create_table()?;
    aud.set(
        "play",
        lua.create_function(move |_, (name, vol, pan, pitch): (String, Option<f32>, Option<f32>, Option<f32>)| {
            if let Some(bytes) = assets_c.load_sound(&name) {
                au.play_raw_bytes(
                    bytes,
                    AudioBus::Sound,
                    vol.unwrap_or(1.0),
                    pan.unwrap_or(0.0),
                    pitch.unwrap_or(1.0),
                    false,
                    None,
                );
            } else {
                au.play_sound(&name, 0);
            }
            Ok(())
        })?,
    )?;
    aud.set(
        "stop",
        lua.create_function(move |_, ()| {
            // Stop only arcade/sound bus so app notifications and streams survive.
            au_stop.stop_bus(AudioBus::Sound);
            Ok(())
        })?,
    )?;
    aud.set(
        "setlistener",
        lua.create_function(move |_, (x, y, z): (f32, f32, f32)| {
            au_l.set_listener_pos([x, y, z]);
            Ok(())
        })?,
    )?;
    lua.globals().set("audio", aud)?;

    let net = lua.create_table()?;
    let uname = username.to_string();
    net.set("getusername", lua.create_function(move |_, ()| Ok(uname.clone()))?)?;
    net.set(
        "getservertime",
        lua.create_function(|_, ()| Ok(crate::protocol::unix_now()))?,
    )?;
    let read_q = input.clone();
    net.set(
        "readreliable",
        lua.create_function(move |lua, ()| {
            let next = read_q.reliable_in.lock().ok().and_then(|mut q| q.pop_front());
            match next {
                Some(bytes) => Ok(LuaValue::String(lua.create_string(bytes)?)),
                None => Ok(LuaValue::Nil),
            }
        })?,
    )?;
    let read_uq = input.clone();
    net.set(
        "readunreliable",
        lua.create_function(move |lua, ()| {
            let next = read_uq.unreliable_in.lock().ok().and_then(|mut q| q.pop_front());
            match next {
                Some(bytes) => Ok(LuaValue::String(lua.create_string(bytes)?)),
                None => Ok(LuaValue::Nil),
            }
        })?,
    )?;
    let send_rel = on_server_cmd.clone();
    net.set(
        "sendreliable",
        lua.create_function(move |_, args: MultiValue| {
            if let Some(LuaValue::String(s)) = args.into_iter().next() {
                let b64 = base64::engine::general_purpose::STANDARD.encode(s.as_bytes());
                send_rel(format!("__send_bin__:{b64}"));
                return Ok(true);
            }
            Ok(false)
        })?,
    )?;
    let send_unrel = on_server_cmd;
    net.set(
        "sendunreliable",
        lua.create_function(move |_, args: MultiValue| {
            if let Some(LuaValue::String(s)) = args.into_iter().next() {
                let b64 = base64::engine::general_purpose::STANDARD.encode(s.as_bytes());
                send_unrel(format!("__send_bin__:{b64}"));
                return Ok(true);
            }
            Ok(false)
        })?,
    )?;
    let kv_str: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new(HashMap::new()));
    let kv_int: Arc<Mutex<HashMap<String, i64>>> = Arc::new(Mutex::new(HashMap::new()));
    let kvs_l = kv_str.clone();
    net.set(
        "loadstring",
        lua.create_function(move |_, (key, def): (String, Option<String>)| {
            Ok(kvs_l
                .lock()
                .ok()
                .and_then(|m| m.get(&key).cloned())
                .unwrap_or_else(|| def.unwrap_or_default()))
        })?,
    )?;
    net.set(
        "storestring",
        lua.create_function(move |_, (key, val): (String, String)| {
            if let Ok(mut m) = kv_str.lock() {
                if m.len() < 1024 || m.contains_key(&key) {
                    m.insert(key, val);
                }
            }
            Ok(())
        })?,
    )?;
    let kvi_l = kv_int.clone();
    net.set(
        "loadint",
        lua.create_function(move |_, (key, def): (String, Option<i64>)| {
            Ok(kvi_l
                .lock()
                .ok()
                .and_then(|m| m.get(&key).copied())
                .unwrap_or_else(|| def.unwrap_or(0)))
        })?,
    )?;
    net.set(
        "storeint",
        lua.create_function(move |_, (key, val): (String, i64)| {
            if let Ok(mut m) = kv_int.lock() {
                if m.len() < 1024 || m.contains_key(&key) {
                    m.insert(key, val);
                }
            }
            Ok(())
        })?,
    )?;
    lua.globals().set("net", net)?;

    Ok(())
}
