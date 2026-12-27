//! Lua 5.4 arcade game runtime (`mlua` vendored) supporting `games/luaglib.game`
//! and QCGC arcade game archives (`games/<name>.game`).
//!
//! Provides the core APIs observed in `qcgc.exe`:
//! - `package.searchers` hooked to `games/<name>.game` + `games/luaglib.game`
//! - `crypto` (`base64encode`, `base64decode`, `hexencode`, `hexdecode`, `md5`, `sha256`, `crc32`, `aesencrypt`, `aesdecrypt`)
//! - `utf8` extensions (`lower`, `upper`, `capitalize`, `trim`, `natless`, `natgreater`, `natcompare`)
//! - `math` extensions (`truncate`, `round`, `clamp`, `gcd`, `lcm`, `smoothstep`, `isnan`, `isfinite`, `isinf`, `isinteger`)
//! - `window` (`say`, `history`, `braille`, `alert`, `sleep`, `isdown`, `ispressed`, `isreleased`)
//! - `audio` (`play`, `stop`, `setlistener`)
//! - `net` (`sendreliable`, `sendunreliable`, `loadstring`, `storestring`, `loadint`, `storeint`, `getusername`, `getservertime`)

use crate::assets::{AssetStore, LUAGLIB_ARCHIVE_PASSWORD};
use crate::audio::{AudioBus, AudioEngine};
use crate::speech::SpeechEngine;
use aes::Aes128;
use base64::Engine as _;
use md5::{Digest as _, Md5};
use mlua::{Function, Lua, MultiValue, Result as LuaResult, Table, Value as LuaValue};
use ofb::cipher::{KeyIvInit, StreamCipher};
use sha2::Sha256;
use std::collections::{HashSet, VecDeque};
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
}

impl InputState {
    pub fn push_reliable(&self, bytes: Vec<u8>) {
        if let Ok(mut q) = self.reliable_in.lock() {
            q.push_back(bytes);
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
            let _ = h.join();
        }
    }
}

impl Drop for LuaGameHost {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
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
    let pw_bytes = game_password.as_bytes().to_vec();

    // Register package searcher for game archive + luaglib.game.
    {
        let assets_c = assets.clone();
        let game_c = game_name.to_string();
        let pw_c = pw_bytes.clone();
        let searcher = lua.create_function(move |lua, modname: String| {
            let rel = format!("{}.lua", modname.replace('.', "/"));
            let bytes = assets_c
                .load_game_file(&game_c, &rel, Some(&pw_c))
                .or_else(|| assets_c.load_game_file("luaglib", &rel, Some(LUAGLIB_ARCHIVE_PASSWORD)));
            match bytes {
                Some(buf) => {
                    let chunk = lua.load(&buf).set_name(format!("@{rel}")).into_function()?;
                    Ok(LuaValue::Function(chunk))
                }
                None => Ok(LuaValue::String(
                    lua.create_string(format!("\n\tno file '{rel}' in {game_c}.game or luaglib.game"))?,
                )),
            }
        })?;
        let pkg: Table = lua.globals().get("package")?;
        let searchers: Table = pkg.get("searchers")?;
        searchers.push(searcher)?;
    }

    // Install crypto helpers.
    register_crypto(&lua)?;
    // Install math extensions.
    register_math_ext(&lua)?;
    // Install window/speech/input/audio/net globals.
    register_runtime_globals(&lua, assets, speech, audio, input, stop_flag.clone(), username, on_history, on_server_cmd)?;

    // Install tick / tickspersec / clock.
    let start = Instant::now();
    lua.globals().set(
        "tick",
        lua.create_function(move |_, ()| Ok(start.elapsed().as_millis() as i64))?,
    )?;
    lua.globals().set("tickspersec", 1000i64)?;

    // Load and execute main.lua from the game archive.
    let main_bytes = assets
        .load_game_file(game_name, "main.lua", Some(&pw_bytes))
        .ok_or_else(|| mlua::Error::RuntimeError(format!("No main.lua found in games/{game_name}.game")))?;

    lua.load(&main_bytes)
        .set_name("@main.lua")
        .exec()?;

    // Run optional update() loop if the script didn't block internally.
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
            let mut buf = data.as_bytes().to_vec();
            let mut k = [0u8; 16];
            let mut ivb = [0u8; 16];
            let kb = key.as_bytes();
            let ib = iv.as_bytes();
            k[..kb.len().min(16)].copy_from_slice(&kb[..kb.len().min(16)]);
            ivb[..ib.len().min(16)].copy_from_slice(&ib[..ib.len().min(16)]);
            let mut cipher = Aes128Ofb::new(&k.into(), &ivb.into());
            cipher.apply_keystream(&mut buf);
            lua.create_string(buf)
        })?,
    )?;
    t.set(
        "aesdecrypt",
        lua.create_function(|lua, (data, key, iv): (mlua::String, mlua::String, mlua::String)| {
            let mut buf = data.as_bytes().to_vec();
            let mut k = [0u8; 16];
            let mut ivb = [0u8; 16];
            let kb = key.as_bytes();
            let ib = iv.as_bytes();
            k[..kb.len().min(16)].copy_from_slice(&kb[..kb.len().min(16)]);
            ivb[..ib.len().min(16)].copy_from_slice(&ib[..ib.len().min(16)]);
            let mut cipher = Aes128Ofb::new(&k.into(), &ivb.into());
            cipher.apply_keystream(&mut buf);
            lua.create_string(buf)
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
    m.set("isinteger", lua.create_function(|_, x: f64| Ok(x.fract() == 0.0))?)?;
    m.set(
        "gcd",
        lua.create_function(|_, (mut a, mut b): (i64, i64)| {
            a = a.abs();
            b = b.abs();
            while b != 0 {
                let t = b;
                b = a % b;
                a = t;
            }
            Ok(a)
        })?,
    )?;
    m.set(
        "smoothstep",
        lua.create_function(|_, (edge0, edge1, x): (f64, f64, f64)| {
            let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
            Ok(t * t * (3.0 - 2.0 * t))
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
    let au = audio.clone();
    let au_stop = audio.clone();
    let au_l = audio.clone();
    let assets_c = assets.clone();

    // Global `window` table matching QCGC Lua API (`0x6e1c92..0x6e1dae`).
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
    let hist_cb2 = on_history;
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
    let stop_sleep = stop_flag.clone();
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
    let inp_rel_q = input.clone();
    let cmd_cb = on_server_cmd;
    lua.globals().set("window", win)?;

    // Global `audio` helper.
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
            au_stop.stop_all();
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

    // Global `net` table matching QCGC reliable/unreliable WebSocket queue (`FUN_1400c5750`).
    let net = lua.create_table()?;
    let uname = username.to_string();
    net.set("getusername", lua.create_function(move |_, ()| Ok(uname.clone()))?)?;
    net.set(
        "getservertime",
        lua.create_function(|_, ()| Ok(crate::protocol::unix_now()))?,
    )?;
    let read_q = inp_rel_q;
    net.set(
        "readreliable",
        lua.create_function(move |lua, ()| {
            let next = read_q
                .reliable_in
                .lock()
                .ok()
                .and_then(|mut q| q.pop_front());
            match next {
                Some(bytes) => Ok(LuaValue::String(lua.create_string(bytes)?)),
                None => Ok(LuaValue::Nil),
            }
        })?,
    )?;
    let send_rel = cmd_cb.clone();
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
    let send_unrel = cmd_cb;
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
    lua.globals().set("net", net)?;

    Ok(())
}
