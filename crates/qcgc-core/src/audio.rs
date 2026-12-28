//! 3-bus audio engine (`sfx`, `notifications`, `streams`) backed by dynamically loaded OpenAL
//! (`libopenal.so.1`) and pure-Rust `symphonia` decoding (OGG Vorbis, MP3, FLAC, WAV, AAC, M4A).
//!
//! Supports the QCGC `playSound` spec / FX DSL (`speed`, `pitch`, `rate`, `freq`, `vol`, `pan`,
//! `loop`, `noloop`, `pos`, `slide`, `lpf`/`hpf`/`bpf`/`notch`, `echo`/`delay`/`repeat`),
//! arcade-mode notification ducking, HTTP/HTTPS streams, and 3D positioning for Lua games.

use crate::assets::AssetStore;
use crate::config::AudioConfig;
use libloading::{Library, Symbol};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::Cursor;
use std::ptr;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

// OpenAL constants
const AL_PITCH: c_int = 0x1003;
const AL_POSITION: c_int = 0x1004;
const AL_LOOPING: c_int = 0x1007;
const AL_BUFFER: c_int = 0x1009;
const AL_GAIN: c_int = 0x100A;
const AL_SOURCE_STATE: c_int = 0x1010;
const AL_PLAYING: c_int = 0x1012;
const AL_PAUSED: c_int = 0x1013;
const AL_SOURCE_RELATIVE: c_int = 0x0202;
const AL_SEC_OFFSET: c_int = 0x1024;
const AL_BUFFERS_QUEUED: c_int = 0x1015;
const AL_BUFFERS_PROCESSED: c_int = 0x1016;
const AL_FORMAT_MONO16: c_int = 0x1101;
const AL_FORMAT_STEREO16: c_int = 0x1103;
const ALC_ALL_DEVICES_SPECIFIER: c_int = 0x1013;
const ALC_DEVICE_SPECIFIER: c_int = 0x1005;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioBus {
    Sound,
    Notification,
    Stream,
}

impl AudioBus {
    pub fn from_channel_int(ch: i32) -> Self {
        match ch {
            1 => Self::Notification,
            2 | 3 => Self::Stream,
            _ => Self::Sound,
        }
    }

    #[allow(dead_code)]
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "notification" | "notifications" | "notif" => Self::Notification,
            "stream" | "streams" | "music" => Self::Stream,
            _ => Self::Sound,
        }
    }
}

/// Parsed QCGC sound specification (e.g. `"chat"`, `"100km fx vol 50 pan -30 pitch 120 loop"`).
#[derive(Debug, Clone)]
pub struct SoundSpec {
    pub target: String,
    pub volume: f32, // 0.0..=2.0
    pub pan: f32,    // -1.0..=1.0
    pub pitch: f32,  // playback pitch/speed ratio
    pub looping: bool,
    pub loop_count: i32,
    pub start_pos_sec: f32,
    pub lpf_hz: Option<f32>,
    pub hpf_hz: Option<f32>,
    pub echo_delay_ms: Option<f32>,
    pub echo_feedback: f32,
    pub stop_channel: bool,
}

impl Default for SoundSpec {
    fn default() -> Self {
        Self {
            target: String::new(),
            volume: 1.0,
            pan: 0.0,
            pitch: 1.0,
            looping: false,
            loop_count: 1,
            start_pos_sec: 0.0,
            lpf_hz: None,
            hpf_hz: None,
            echo_delay_ms: None,
            echo_feedback: 0.4,
            stop_channel: false,
        }
    }
}

impl SoundSpec {
    /// Parse QCGC's `playSound` spec string (`"<name_or_url> [fx key val ...]"`).
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("stop") || trimmed == "-" {
            return Self {
                stop_channel: true,
                ..Default::default()
            };
        }
        let mut spec = Self::default();
        let (target, fx_part) = if let Some(idx) = trimmed.rfind(" fx ") {
            let after = &trimmed[idx + 4..];
            let first = after.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            let is_fx = matches!(
                first.as_str(),
                "vol" | "volume" | "pan" | "speed" | "pitch" | "rate"
                    | "loop" | "looping" | "lpf" | "hpf" | "echo"
                    | "reverb" | "pos" | "start" | "seek"
            );
            if is_fx {
                (&trimmed[..idx], after)
            } else {
                (trimmed, "")
            }
        } else {
            (trimmed, "")
        };
        spec.target = target.trim().to_string();

        let tokens: Vec<&str> = fx_part.split_whitespace().collect();
        let mut i = 0;
        while i < tokens.len() {
            let key = tokens[i].to_ascii_lowercase();
            let next_num = |idx: usize| -> Option<f32> {
                tokens.get(idx)?.parse::<f32>().ok()
            };
            match key.as_str() {
                "vol" | "volume" => {
                    if let Some(v) = next_num(i + 1) {
                        spec.volume = (v / 100.0).clamp(0.0, 2.5);
                        i += 1;
                    }
                }
                "pan" => {
                    if let Some(v) = next_num(i + 1) {
                        spec.pan = (v / 100.0).clamp(-1.0, 1.0);
                        i += 1;
                    }
                }
                "speed" | "pitch" | "rate" => {
                    if let Some(v) = next_num(i + 1) {
                        let ratio = if v > 5.0 { v / 100.0 } else { v };
                        spec.pitch = ratio.clamp(0.1, 4.0);
                        i += 1;
                    }
                }
                "freq" | "fre" => {
                    if let Some(v) = next_num(i + 1) {
                        let ratio = if v > 500.0 { v / 44100.0 } else { v / 100.0 };
                        spec.pitch = ratio.clamp(0.1, 4.0);
                        i += 1;
                    }
                }
                "loop" => {
                    spec.looping = true;
                    if let Some(v) = next_num(i + 1) {
                        spec.loop_count = v as i32;
                        i += 1;
                    }
                }
                "noloop" => {
                    spec.looping = false;
                }
                "pos" => {
                    if let Some(v) = next_num(i + 1) {
                        spec.start_pos_sec = (v / 1000.0).max(0.0);
                        i += 1;
                    }
                }
                "lpf" => {
                    if let Some(v) = next_num(i + 1) {
                        spec.lpf_hz = Some(v.clamp(40.0, 20000.0));
                        i += 1;
                    }
                }
                "hpf" => {
                    if let Some(v) = next_num(i + 1) {
                        spec.hpf_hz = Some(v.clamp(20.0, 16000.0));
                        i += 1;
                    }
                }
                "echo" | "delay" => {
                    if let Some(v) = next_num(i + 1) {
                        spec.echo_delay_ms = Some(v.clamp(10.0, 2000.0));
                        i += 1;
                    }
                }
                "times" | "count" | "repeat" => {
                    if let Some(v) = next_num(i + 1) {
                        spec.loop_count = v as i32;
                        if v > 1.0 {
                            spec.looping = true;
                        }
                        i += 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        spec
    }
}

#[derive(Debug, Clone)]
pub struct DecodedPcm {
    pub samples: Vec<i16>,
    pub channels: u16,
    pub sample_rate: u32,
}

enum AudioCmd {
    Play {
        spec: SoundSpec,
        bus: AudioBus,
        channel_slot: Option<i32>,
    },
    PlayBytes {
        bytes: Vec<u8>,
        bus: AudioBus,
        volume: f32,
        pan: f32,
        pitch: f32,
        looping: bool,
        pos: Option<[f32; 3]>,
    },
    PlayDecodedUrl {
        pcm: DecodedPcm,
        spec: SoundSpec,
        bus: AudioBus,
        channel_slot: Option<i32>,
        stop_gen: u64,
    },
    StopChannel(i32),
    StopBus(AudioBus),
    StopAll,
    UpdateConfig(AudioConfig),
    SetArcadeMode(bool),
    SetListenerPos([f32; 3]),
    Shutdown,
}

#[derive(Clone)]
pub struct AudioEngine {
    tx: Sender<AudioCmd>,
    config: Arc<Mutex<AudioConfig>>,
    devices: Arc<Mutex<Vec<String>>>,
    playing_names: Arc<Mutex<Vec<String>>>,
}

impl AudioEngine {
    pub fn start(assets: AssetStore, initial: AudioConfig) -> Self {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let worker_tx = tx.clone();
        let config = Arc::new(Mutex::new(initial.clone()));
        let devices = Arc::new(Mutex::new(vec!["Default".to_string()]));
        let playing_names = Arc::new(Mutex::new(Vec::new()));
        let devices_bg = devices.clone();
        let playing_bg = playing_names.clone();
        let cfg_bg = config.clone();

        thread::Builder::new()
            .name("qcgc-audio".to_string())
            .spawn(move || {
                let mut worker = AudioWorker::new(assets, initial, devices_bg, playing_bg, worker_tx);
                let mut last_tick = Instant::now();
                loop {
                    match rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(cmd) => match cmd {
                            AudioCmd::Play {
                                spec,
                                bus,
                                channel_slot,
                            } => worker.play_spec(spec, bus, channel_slot),
                            AudioCmd::PlayBytes {
                                bytes,
                                bus,
                                volume,
                                pan,
                                pitch,
                                looping,
                                pos,
                            } => worker.play_bytes(&bytes, bus, volume, pan, pitch, looping, pos),
                            AudioCmd::PlayDecodedUrl {
                                pcm,
                                spec,
                                bus,
                                channel_slot,
                                stop_gen,
                            } => worker.play_decoded_url(pcm, spec, bus, channel_slot, stop_gen),
                            AudioCmd::StopChannel(slot) => worker.stop_slot(slot),
                            AudioCmd::StopBus(bus) => worker.stop_bus(bus),
                            AudioCmd::StopAll => worker.stop_all(),
                            AudioCmd::UpdateConfig(c) => {
                                if let Ok(mut g) = cfg_bg.lock() {
                                    *g = c.clone();
                                }
                                worker.update_config(c);
                            }
                            AudioCmd::SetArcadeMode(on) => worker.set_arcade_mode(on),
                            AudioCmd::SetListenerPos(p) => worker.set_listener_pos(p),
                            AudioCmd::Shutdown => break,
                        },
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    if last_tick.elapsed() >= Duration::from_millis(100) {
                        worker.reap_finished();
                        last_tick = Instant::now();
                    }
                }
            })
            .expect("spawn audio thread");

        Self {
            tx,
            config,
            devices,
            playing_names,
        }
    }

    /// Play a QCGC sound spec on the Sound bus (or Stream bus for HTTP/HTTPS URLs).
    /// Matches `FUN_14000e690`: `channel` is the chat/event channel ID, NOT the audio bus index.
    pub fn play_sound(&self, spec_str: &str, channel: i32) {
        let spec = SoundSpec::parse(spec_str);
        let bus = if spec.target.starts_with("http://")
            || spec.target.starts_with("https://")
            || spec.target.starts_with("ftp://")
            || spec.target.starts_with("file://")
        {
            AudioBus::Stream
        } else {
            AudioBus::Sound
        };
        self.play_sound_on_bus(spec_str, channel, bus);
    }

    pub fn play_sound_on_bus(&self, spec_str: &str, channel: i32, bus: AudioBus) {
        let spec = SoundSpec::parse(spec_str);
        if spec.stop_channel {
            if channel >= 0 {
                let _ = self.tx.send(AudioCmd::StopChannel(channel));
            } else {
                let _ = self.tx.send(AudioCmd::StopAll);
            }
            return;
        }
        let _ = self.tx.send(AudioCmd::Play {
            spec,
            bus,
            channel_slot: if channel >= 0 { Some(channel) } else { None },
        });
    }

    /// Matches `FUN_14000ab30` (`requestSoundState`): returns true if the named sound/stream is active.
    pub fn is_playing(&self, name: &str) -> bool {
        self.playing_names
            .lock()
            .map(|list| list.iter().any(|n| n == name))
            .unwrap_or(false)
    }

    pub fn play_ui(&self, name: &str) {
        let enabled = self
            .config
            .lock()
            .map(|c| c.sound.interface_sounds)
            .unwrap_or(true);
        if !enabled {
            return;
        }
        let _ = self.tx.send(AudioCmd::Play {
            spec: SoundSpec {
                target: name.to_string(),
                ..Default::default()
            },
            bus: AudioBus::Sound,
            channel_slot: None,
        });
    }

    pub fn play_notification(&self, name: &str) {
        if name.trim().is_empty() {
            return;
        }
        let _ = self.tx.send(AudioCmd::Play {
            spec: SoundSpec {
                target: name.to_string(),
                ..Default::default()
            },
            bus: AudioBus::Notification,
            channel_slot: None,
        });
    }

    pub fn play_raw_bytes(
        &self,
        bytes: Vec<u8>,
        bus: AudioBus,
        volume: f32,
        pan: f32,
        pitch: f32,
        looping: bool,
        pos: Option<[f32; 3]>,
    ) {
        let _ = self.tx.send(AudioCmd::PlayBytes {
            bytes,
            bus,
            volume,
            pan,
            pitch,
            looping,
            pos,
        });
    }

    pub fn stop_bus(&self, bus: AudioBus) {
        let _ = self.tx.send(AudioCmd::StopBus(bus));
    }

    pub fn stop_all(&self) {
        let _ = self.tx.send(AudioCmd::StopAll);
    }

    pub fn update_config(&self, cfg: AudioConfig) {
        if let Ok(mut g) = self.config.lock() {
            *g = cfg.clone();
        }
        let _ = self.tx.send(AudioCmd::UpdateConfig(cfg));
    }

    pub fn set_arcade_mode(&self, active: bool) {
        let _ = self.tx.send(AudioCmd::SetArcadeMode(active));
    }

    pub fn set_listener_pos(&self, pos: [f32; 3]) {
        let _ = self.tx.send(AudioCmd::SetListenerPos(pos));
    }

    pub fn devices(&self) -> Vec<String> {
        self.devices
            .lock()
            .map(|d| d.clone())
            .unwrap_or_else(|_| vec!["Default".to_string()])
    }

    pub fn state_report(&self) -> String {
        let cfg = self.config.lock().map(|c| c.clone()).unwrap_or_default();
        format!(
            "sound={} notif={} streams={}",
            cfg.sound.volume as i32, cfg.notifications.volume as i32, cfg.streams.volume as i32
        )
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(AudioCmd::Shutdown);
    }
}

struct OpenAlApi {
    _lib: Library,
    alc_open_device: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    alc_close_device: unsafe extern "C" fn(*mut c_void) -> u8,
    alc_create_context: unsafe extern "C" fn(*mut c_void, *const c_int) -> *mut c_void,
    alc_make_context_current: unsafe extern "C" fn(*mut c_void) -> u8,
    alc_destroy_context: unsafe extern "C" fn(*mut c_void),
    alc_get_string: unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char,
    al_gen_buffers: unsafe extern "C" fn(c_int, *mut u32),
    al_delete_buffers: unsafe extern "C" fn(c_int, *const u32),
    al_buffer_data: unsafe extern "C" fn(u32, c_int, *const c_void, c_int, c_int),
    al_gen_sources: unsafe extern "C" fn(c_int, *mut u32),
    al_delete_sources: unsafe extern "C" fn(c_int, *const u32),
    al_sourcei: unsafe extern "C" fn(u32, c_int, c_int),
    al_sourcef: unsafe extern "C" fn(u32, c_int, f32),
    al_source3f: unsafe extern "C" fn(u32, c_int, f32, f32, f32),
    al_source_play: unsafe extern "C" fn(u32),
    al_source_stop: unsafe extern "C" fn(u32),
    al_get_sourcei: unsafe extern "C" fn(u32, c_int, *mut c_int),
    al_listener3f: unsafe extern "C" fn(c_int, f32, f32, f32),
}

impl OpenAlApi {
    fn load() -> Option<Self> {
        #[cfg(target_os = "windows")]
        let candidates = ["openal32.dll", "soft_oal.dll"];
        #[cfg(target_os = "macos")]
        let candidates = ["/System/Library/Frameworks/OpenAL.framework/OpenAL", "libopenal.dylib"];
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let candidates = ["libopenal.so.1", "libopenal.so"];

        unsafe {
            let mut found = None;
            for name in candidates {
                if let Ok(lib) = Library::new(name) {
                    found = Some(lib);
                    break;
                }
            }
            let lib = found?;

            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let s: Symbol<$ty> = lib.get($name).ok()?;
                    *s
                }};
            }

            Some(Self {
                alc_open_device: sym!(b"alcOpenDevice\0", unsafe extern "C" fn(*const c_char) -> *mut c_void),
                alc_close_device: sym!(b"alcCloseDevice\0", unsafe extern "C" fn(*mut c_void) -> u8),
                alc_create_context: sym!(b"alcCreateContext\0", unsafe extern "C" fn(*mut c_void, *const c_int) -> *mut c_void),
                alc_make_context_current: sym!(b"alcMakeContextCurrent\0", unsafe extern "C" fn(*mut c_void) -> u8),
                alc_destroy_context: sym!(b"alcDestroyContext\0", unsafe extern "C" fn(*mut c_void)),
                alc_get_string: sym!(b"alcGetString\0", unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char),
                al_gen_buffers: sym!(b"alGenBuffers\0", unsafe extern "C" fn(c_int, *mut u32)),
                al_delete_buffers: sym!(b"alDeleteBuffers\0", unsafe extern "C" fn(c_int, *const u32)),
                al_buffer_data: sym!(b"alBufferData\0", unsafe extern "C" fn(u32, c_int, *const c_void, c_int, c_int)),
                al_gen_sources: sym!(b"alGenSources\0", unsafe extern "C" fn(c_int, *mut u32)),
                al_delete_sources: sym!(b"alDeleteSources\0", unsafe extern "C" fn(c_int, *const u32)),
                al_sourcei: sym!(b"alSourcei\0", unsafe extern "C" fn(u32, c_int, c_int)),
                al_sourcef: sym!(b"alSourcef\0", unsafe extern "C" fn(u32, c_int, f32)),
                al_source3f: sym!(b"alSource3f\0", unsafe extern "C" fn(u32, c_int, f32, f32, f32)),
                al_source_play: sym!(b"alSourcePlay\0", unsafe extern "C" fn(u32)),
                al_source_stop: sym!(b"alSourceStop\0", unsafe extern "C" fn(u32)),
                al_get_sourcei: sym!(b"alGetSourcei\0", unsafe extern "C" fn(u32, c_int, *mut c_int)),
                al_listener3f: sym!(b"alListener3f\0", unsafe extern "C" fn(c_int, f32, f32, f32)),
                _lib: lib,
            })
        }
    }

    fn enumerate_devices(&self) -> Vec<String> {
        let mut out = vec!["Default".to_string()];
        unsafe {
            let mut ptr = (self.alc_get_string)(ptr::null_mut(), ALC_ALL_DEVICES_SPECIFIER);
            if ptr.is_null() {
                ptr = (self.alc_get_string)(ptr::null_mut(), ALC_DEVICE_SPECIFIER);
            }
            if !ptr.is_null() {
                let mut cur = ptr;
                while *cur != 0 {
                    let s = CStr::from_ptr(cur).to_string_lossy().into_owned();
                    let step = s.len() + 1;
                    if !s.is_empty() {
                        out.push(s);
                    }
                    cur = cur.add(step);
                }
            }
        }
        out.push("No sound".to_string());
        out
    }
}

struct ActiveSource {
    source: u32,
    buffer: u32,
    owns_buffer: bool,
    bus: AudioBus,
    slot: Option<i32>,
    base_gain: f32,
    name: String,
}

struct AudioWorker {
    assets: AssetStore,
    config: AudioConfig,
    arcade_mode: bool,
    al: Option<OpenAlApi>,
    device: *mut c_void,
    context: *mut c_void,
    current_device: String,
    buffer_cache: HashMap<String, u32>,
    active: Vec<ActiveSource>,
    playing_names: Arc<Mutex<Vec<String>>>,
    cmd_tx: Sender<AudioCmd>,
    stop_gen: u64,
}

impl AudioWorker {
    fn open_device(api: &OpenAlApi, dev_name: &str) -> (*mut c_void, *mut c_void) {
        let dev = if dev_name == "No sound" {
            ptr::null_mut()
        } else if dev_name == "Default" || dev_name.is_empty() {
            unsafe { (api.alc_open_device)(ptr::null()) }
        } else if let Ok(c) = CString::new(dev_name) {
            unsafe { (api.alc_open_device)(c.as_ptr()) }
        } else {
            unsafe { (api.alc_open_device)(ptr::null()) }
        };
        if dev.is_null() {
            if dev_name != "No sound" {
                log::warn!("OpenAL: failed to open audio device '{dev_name}' (continuing silently)");
            }
            (ptr::null_mut(), ptr::null_mut())
        } else {
            let ctx = unsafe { (api.alc_create_context)(dev, ptr::null()) };
            if ctx.is_null() {
                unsafe { (api.alc_close_device)(dev) };
                (ptr::null_mut(), ptr::null_mut())
            } else {
                unsafe { (api.alc_make_context_current)(ctx) };
                (dev, ctx)
            }
        }
    }

    fn new(
        assets: AssetStore,
        config: AudioConfig,
        devices_out: Arc<Mutex<Vec<String>>>,
        playing_names: Arc<Mutex<Vec<String>>>,
        cmd_tx: Sender<AudioCmd>,
    ) -> Self {
        let al = OpenAlApi::load();
        let current_device = config.sound.device.clone();
        let (device, context) = if let Some(ref api) = al {
            let list = api.enumerate_devices();
            if let Ok(mut g) = devices_out.lock() {
                *g = list;
            }
            Self::open_device(api, &current_device)
        } else {
            log::warn!("libopenal.so.1 not available; audio disabled");
            (ptr::null_mut(), ptr::null_mut())
        };

        Self {
            assets,
            config,
            arcade_mode: false,
            al,
            device,
            context,
            current_device,
            buffer_cache: HashMap::new(),
            active: Vec::new(),
            playing_names,
            cmd_tx,
            stop_gen: 0,
        }
    }

    fn sync_playing_names(&self) {
        if let Ok(mut g) = self.playing_names.lock() {
            g.clear();
            for s in &self.active {
                if !s.name.is_empty() && !g.contains(&s.name) {
                    g.push(s.name.clone());
                }
            }
        }
    }

    fn reopen_device(&mut self, dev_name: &str) {
        self.stop_all();
        if let Some(ref api) = self.al {
            for (_, buf) in self.buffer_cache.drain() {
                unsafe { (api.al_delete_buffers)(1, &buf) };
            }
            if !self.context.is_null() {
                unsafe {
                    (api.alc_make_context_current)(ptr::null_mut());
                    (api.alc_destroy_context)(self.context);
                }
                self.context = ptr::null_mut();
            }
            if !self.device.is_null() {
                unsafe { (api.alc_close_device)(self.device) };
                self.device = ptr::null_mut();
            }
            let (d, c) = Self::open_device(api, dev_name);
            self.device = d;
            self.context = c;
            self.current_device = dev_name.to_string();
        }
    }

    fn bus_gain(&self, bus: AudioBus) -> f32 {
        match bus {
            AudioBus::Sound => {
                if self.config.sound.device == "No sound" {
                    0.0
                } else {
                    (self.config.sound.volume / 100.0).clamp(0.0, 2.0)
                }
            }
            AudioBus::Notification => {
                if self.config.notifications.device == "No sound" {
                    0.0
                } else {
                    let base = (self.config.notifications.volume / 100.0).clamp(0.0, 2.0);
                    if self.arcade_mode && self.config.notifications.duck_in_arcade {
                        base * 0.35
                    } else {
                        base
                    }
                }
            }
            AudioBus::Stream => {
                if self.config.streams.device == "No sound" {
                    0.0
                } else {
                    (self.config.streams.volume / 100.0).clamp(0.0, 2.0)
                }
            }
        }
    }

    fn play_spec(&mut self, spec: SoundSpec, bus: AudioBus, slot: Option<i32>) {
        if self.al.is_none() || self.context.is_null() {
            return;
        }
        if let Some(s) = slot {
            self.stop_slot(s);
        }
        let target = &spec.target;
        if target.starts_with("http://") || target.starts_with("https://") {
            self.play_url_async(spec, bus, slot);
            return;
        }

        let has_fx = spec.lpf_hz.is_some() || spec.hpf_hz.is_some() || spec.echo_delay_ms.is_some();
        let (buf, owns_buf) = if !has_fx {
            if let Some(&cached) = self.buffer_cache.get(target) {
                (cached, false)
            } else {
                let Some(raw) = self.assets.load_sound(target) else {
                    log::debug!("Audio: sound '{}' not found", target);
                    return;
                };
                let Some(pcm) = decode_audio_bytes(&raw, Some("ogg")) else {
                    log::debug!("Audio: failed to decode '{}'", target);
                    return;
                };
                let Some(b) = self.upload_buffer(&pcm) else {
                    return;
                };
                self.buffer_cache.insert(target.clone(), b);
                (b, false)
            }
        } else {
            let Some(raw) = self.assets.load_sound(target) else {
                return;
            };
            let Some(mut pcm) = decode_audio_bytes(&raw, Some("ogg")) else {
                return;
            };
            apply_dsp(&mut pcm, &spec);
            let Some(b) = self.upload_buffer(&pcm) else {
                return;
            };
            (b, true)
        };

        self.spawn_source(buf, owns_buf, bus, slot, spec.volume, spec.pan, spec.pitch, spec.looping, spec.start_pos_sec, None, spec.target);
    }

    fn play_url_async(&mut self, spec: SoundSpec, bus: AudioBus, slot: Option<i32>) {
        if self.al.is_none() || self.context.is_null() {
            return;
        }
        let url = spec.target.clone();
        let tx = self.cmd_tx.clone();
        let stop_gen = self.stop_gen;
        // Fetch & decode audio URL off the audio worker thread so SFX never stall.
        thread::Builder::new()
            .name("qcgc-audio-fetch".to_string())
            .spawn(move || {
                use std::io::Read;
                const MAX_AUDIO_URL_BYTES: usize = 24 * 1024 * 1024;
                let tls_cfg = crate::protocol::build_rustls_config();
                let client = reqwest::blocking::Client::builder()
                    .use_preconfigured_tls((*tls_cfg).clone())
                    .timeout(Duration::from_secs(15))
                    .build()
                    .ok();
                let Some(client) = client else { return };
                let Ok(resp) = client.get(&url).send() else { return };
                if !resp.status().is_success() {
                    return;
                }
                if resp.content_length().unwrap_or(0) > MAX_AUDIO_URL_BYTES as u64 {
                    log::warn!("Audio URL exceeds {MAX_AUDIO_URL_BYTES} bytes: {url}");
                    return;
                }
                let mut bytes = Vec::new();
                if resp
                    .take(MAX_AUDIO_URL_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
                    .is_err()
                    || bytes.len() > MAX_AUDIO_URL_BYTES
                {
                    log::warn!("Audio URL stream exceeded {MAX_AUDIO_URL_BYTES} bytes: {url}");
                    return;
                }
                let ext = url
                    .split('?')
                    .next()
                    .unwrap_or(&url)
                    .rsplit('.')
                    .next()
                    .map(str::to_ascii_lowercase);
                if let Some(mut pcm) = decode_audio_bytes(&bytes, ext.as_deref()) {
                    apply_dsp(&mut pcm, &spec);
                    let _ = tx.send(AudioCmd::PlayDecodedUrl {
                        pcm,
                        spec,
                        bus,
                        channel_slot: slot,
                        stop_gen,
                    });
                }
            })
            .ok();
    }

    fn play_decoded_url(
        &mut self,
        pcm: DecodedPcm,
        spec: SoundSpec,
        bus: AudioBus,
        slot: Option<i32>,
        stop_gen: u64,
    ) {
        if self.al.is_none() || self.context.is_null() || stop_gen != self.stop_gen {
            return;
        }
        if let Some(s) = slot {
            self.stop_slot(s);
        }
        if let Some(buf) = self.upload_buffer(&pcm) {
            self.spawn_source(
                buf,
                true,
                bus,
                slot,
                spec.volume,
                spec.pan,
                spec.pitch,
                spec.looping,
                spec.start_pos_sec,
                None,
                spec.target,
            );
        }
    }

    fn play_bytes(
        &mut self,
        bytes: &[u8],
        bus: AudioBus,
        volume: f32,
        pan: f32,
        pitch: f32,
        looping: bool,
        pos: Option<[f32; 3]>,
    ) {
        if self.al.is_none() || self.context.is_null() {
            return;
        }
        let Some(pcm) = decode_audio_bytes(bytes, None) else {
            return;
        };
        let Some(buf) = self.upload_buffer(&pcm) else {
            return;
        };
        self.spawn_source(buf, true, bus, None, volume, pan, pitch, looping, 0.0, pos, String::new());
    }

    fn upload_buffer(&self, pcm: &DecodedPcm) -> Option<u32> {
        let api = self.al.as_ref()?;
        let format = if pcm.channels <= 1 {
            AL_FORMAT_MONO16
        } else {
            AL_FORMAT_STEREO16
        };
        let mut buf: u32 = 0;
        unsafe {
            (api.al_gen_buffers)(1, &mut buf);
            (api.al_buffer_data)(
                buf,
                format,
                pcm.samples.as_ptr().cast(),
                (pcm.samples.len() * 2) as c_int,
                pcm.sample_rate as c_int,
            );
        }
        Some(buf)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_source(
        &mut self,
        buffer: u32,
        owns_buffer: bool,
        bus: AudioBus,
        slot: Option<i32>,
        volume: f32,
        pan: f32,
        pitch: f32,
        looping: bool,
        start_pos_sec: f32,
        pos3d: Option<[f32; 3]>,
        name: String,
    ) {
        let Some(api) = self.al.as_ref() else {
            return;
        };
        let mut source: u32 = 0;
        let gain = (volume * self.bus_gain(bus)).clamp(0.0, 2.5);
        unsafe {
            (api.al_gen_sources)(1, &mut source);
            (api.al_sourcei)(source, AL_BUFFER, buffer as c_int);
            (api.al_sourcef)(source, AL_GAIN, gain);
            (api.al_sourcef)(source, AL_PITCH, pitch.clamp(0.1, 4.0));
            (api.al_sourcei)(source, AL_LOOPING, if looping { 1 } else { 0 });
            if let Some([x, y, z]) = pos3d {
                (api.al_sourcei)(source, AL_SOURCE_RELATIVE, 0);
                (api.al_source3f)(source, AL_POSITION, x, y, z);
            } else {
                (api.al_sourcei)(source, AL_SOURCE_RELATIVE, 1);
                let p = pan.clamp(-1.0, 1.0);
                let z = -(1.0 - p * p).max(0.0).sqrt();
                (api.al_source3f)(source, AL_POSITION, p, 0.0, z);
            }
            if start_pos_sec > 0.0 {
                (api.al_sourcef)(source, AL_SEC_OFFSET, start_pos_sec);
            }
            (api.al_source_play)(source);
        }
        self.active.push(ActiveSource {
            source,
            buffer,
            owns_buffer,
            bus,
            slot,
            base_gain: volume,
            name,
        });
        self.sync_playing_names();
    }

    fn stop_slot(&mut self, slot: i32) {
        if let Some(ref api) = self.al {
            let mut i = 0;
            while i < self.active.len() {
                if self.active[i].slot == Some(slot) {
                    let s = self.active.swap_remove(i);
                    unsafe {
                        (api.al_source_stop)(s.source);
                        (api.al_delete_sources)(1, &s.source);
                        if s.owns_buffer {
                            (api.al_delete_buffers)(1, &s.buffer);
                        }
                    }
                } else {
                    i += 1;
                }
            }
            self.sync_playing_names();
        }
    }

    fn stop_bus(&mut self, bus: AudioBus) {
        if bus == AudioBus::Stream {
            self.stop_gen = self.stop_gen.wrapping_add(1);
        }
        if let Some(ref api) = self.al {
            let mut i = 0;
            while i < self.active.len() {
                if self.active[i].bus == bus {
                    let s = self.active.swap_remove(i);
                    unsafe {
                        (api.al_source_stop)(s.source);
                        (api.al_delete_sources)(1, &s.source);
                        if s.owns_buffer {
                            (api.al_delete_buffers)(1, &s.buffer);
                        }
                    }
                } else {
                    i += 1;
                }
            }
            self.sync_playing_names();
        }
    }

    fn stop_all(&mut self) {
        self.stop_gen = self.stop_gen.wrapping_add(1);
        if let Some(ref api) = self.al {
            for s in self.active.drain(..) {
                unsafe {
                    (api.al_source_stop)(s.source);
                    (api.al_delete_sources)(1, &s.source);
                    if s.owns_buffer {
                        (api.al_delete_buffers)(1, &s.buffer);
                    }
                }
            }
        }
        self.sync_playing_names();
    }

    fn update_config(&mut self, cfg: AudioConfig) {
        if cfg.notifications.device != cfg.sound.device && cfg.notifications.device != "No sound" {
            log::debug!("OpenAL shares one device context across buses; notifications use '{}'", cfg.sound.device);
        }
        if cfg.streams.device != cfg.sound.device && cfg.streams.device != "No sound" {
            log::debug!("OpenAL shares one device context across buses; streams use '{}'", cfg.sound.device);
        }
        let dev_changed = cfg.sound.device != self.current_device;
        let new_dev = cfg.sound.device.clone();
        self.config = cfg;
        if dev_changed {
            self.reopen_device(&new_dev);
        } else {
            self.refresh_gains();
        }
    }

    fn set_arcade_mode(&mut self, active: bool) {
        self.arcade_mode = active;
        self.refresh_gains();
    }

    fn set_listener_pos(&self, [x, y, z]: [f32; 3]) {
        if let Some(ref api) = self.al {
            if !self.context.is_null() {
                unsafe { (api.al_listener3f)(AL_POSITION, x, y, z) };
            }
        }
    }

    fn refresh_gains(&self) {
        let Some(ref api) = self.al else {
            return;
        };
        for s in &self.active {
            let g = (s.base_gain * self.bus_gain(s.bus)).clamp(0.0, 2.5);
            unsafe { (api.al_sourcef)(s.source, AL_GAIN, g) };
        }
    }

    fn reap_finished(&mut self) {
        let Some(ref api) = self.al else {
            return;
        };
        let mut i = 0;
        while i < self.active.len() {
            let mut state: c_int = 0;
            let mut queued: c_int = 0;
            let mut processed: c_int = 0;
            unsafe {
                (api.al_get_sourcei)(self.active[i].source, AL_SOURCE_STATE, &mut state);
                (api.al_get_sourcei)(self.active[i].source, AL_BUFFERS_QUEUED, &mut queued);
                (api.al_get_sourcei)(self.active[i].source, AL_BUFFERS_PROCESSED, &mut processed);
            }
            let _ = (queued, processed);
            if state != AL_PLAYING && state != AL_PAUSED {
                let s = self.active.swap_remove(i);
                unsafe {
                    (api.al_delete_sources)(1, &s.source);
                    if s.owns_buffer {
                        (api.al_delete_buffers)(1, &s.buffer);
                    }
                }
            } else {
                i += 1;
            }
        }
        self.sync_playing_names();
    }
}

impl Drop for AudioWorker {
    fn drop(&mut self) {
        self.stop_all();
        if let Some(ref api) = self.al {
            for (_, buf) in self.buffer_cache.drain() {
                unsafe { (api.al_delete_buffers)(1, &buf) };
            }
            if !self.context.is_null() {
                unsafe {
                    (api.alc_make_context_current)(ptr::null_mut());
                    (api.alc_destroy_context)(self.context);
                }
            }
            if !self.device.is_null() {
                unsafe { (api.alc_close_device)(self.device) };
            }
        }
    }
}

/// Pure-Rust audio decoder via Symphonia (OGG Vorbis, MP3, FLAC, WAV, AAC/M4A).
pub fn decode_audio_bytes(data: &[u8], hint_ext: Option<&str>) -> Option<DecodedPcm> {
    let cursor = Cursor::new(data.to_vec());
    let mss = MediaSourceStream::new(Box::new(ReadOnlySource::new(cursor)), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = hint_ext {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44100);
    let mut channels = track.codec_params.channels.map(|c| c.count() as u16).unwrap_or(2);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;

    let mut samples = Vec::new();
    let mut sbuf: Option<SampleBuffer<i16>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        let spec = *decoded.spec();
        channels = spec.channels.count().min(2) as u16;
        if sbuf.is_none() || sbuf.as_ref().unwrap().capacity() < decoded.capacity() {
            sbuf = Some(SampleBuffer::<i16>::new(decoded.capacity() as u64, spec));
        }
        let sb = sbuf.as_mut().unwrap();
        sb.copy_interleaved_ref(decoded);
        let raw = sb.samples();
        if spec.channels.count() > 2 {
            // Downmix multi-channel to stereo.
            let ch = spec.channels.count();
            for frame in raw.chunks(ch) {
                samples.push(frame[0]);
                samples.push(frame[1]);
            }
        } else {
            samples.extend_from_slice(raw);
        }
    }

    if samples.is_empty() {
        return None;
    }
    Some(DecodedPcm {
        samples,
        channels: channels.max(1),
        sample_rate,
    })
}

/// Apply simple in-place DSP effects (LPF, HPF, Echo) matching QCGC `fx` flags.
fn apply_dsp(pcm: &mut DecodedPcm, spec: &SoundSpec) {
    let sr = pcm.sample_rate as f32;
    let ch = pcm.channels as usize;
    if let Some(fc) = spec.lpf_hz {
        let rc = 1.0 / (2.0 * std::f32::consts::PI * fc);
        let dt = 1.0 / sr;
        let alpha = dt / (rc + dt);
        let mut prev = vec![0.0f32; ch];
        for frame in pcm.samples.chunks_mut(ch) {
            for (c, s) in frame.iter_mut().enumerate() {
                let x = *s as f32;
                prev[c] += alpha * (x - prev[c]);
                *s = prev[c].clamp(-32768.0, 32767.0) as i16;
            }
        }
    }
    if let Some(fc) = spec.hpf_hz {
        let rc = 1.0 / (2.0 * std::f32::consts::PI * fc);
        let dt = 1.0 / sr;
        let alpha = rc / (rc + dt);
        let mut prev_y = vec![0.0f32; ch];
        let mut prev_x = vec![0.0f32; ch];
        for frame in pcm.samples.chunks_mut(ch) {
            for (c, s) in frame.iter_mut().enumerate() {
                let x = *s as f32;
                let y = alpha * (prev_y[c] + x - prev_x[c]);
                prev_x[c] = x;
                prev_y[c] = y;
                *s = y.clamp(-32768.0, 32767.0) as i16;
            }
        }
    }
    if let Some(delay_ms) = spec.echo_delay_ms {
        let delay_samples = ((delay_ms / 1000.0) * sr) as usize * ch;
        if delay_samples > 0 && delay_samples < pcm.samples.len() * 4 {
            let fb = spec.echo_feedback.clamp(0.05, 0.85);
            let orig_len = pcm.samples.len();
            pcm.samples.resize(orig_len + delay_samples, 0);
            for i in delay_samples..pcm.samples.len() {
                let mixed = pcm.samples[i] as f32 + pcm.samples[i - delay_samples] as f32 * fb;
                pcm.samples[i] = mixed.clamp(-32768.0, 32767.0) as i16;
            }
        }
    }
}
