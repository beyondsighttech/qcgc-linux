//! Direct FFI wrapper over `ethindp/prism` v0.18.4 (`vendor/prism/lib/libprism.so` + `prism.h`).
//!
//! Provides unified access to Orca, Speech Dispatcher, Spiel, and any other Prism backend on Linux,
//! running all speech/braille calls on a dedicated worker thread so the GTK4 UI never blocks.

#![allow(non_camel_case_types, dead_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

pub type PrismBackendId = u64;

pub const PRISM_BACKEND_INVALID: PrismBackendId = 0;
pub const PRISM_BACKEND_SPEECH_DISPATCHER: PrismBackendId = 0xE3D6_F895_D949_EBFE;
pub const PRISM_BACKEND_ORCA: PrismBackendId = 0x10AA_1FC0_5A17_F96C;
pub const PRISM_BACKEND_SPIEL: PrismBackendId = 0x478B_44F1_4AD3_D89C;
pub const PRISM_BACKEND_GDK_SPEECH: PrismBackendId = 0xD39D_8723_4941_6B11;
pub const PRISM_BACKEND_CLIPBOARD: PrismBackendId = 0x7056_908D_E8F9_F991;
pub const PRISM_BACKEND_NO_SPEECH: PrismBackendId = 0xC2C0_EAB0_BF97_A5F0;

pub const PRISM_BACKEND_SUPPORTS_SPEAK: u64 = 1 << 2;
pub const PRISM_BACKEND_SUPPORTS_BRAILLE: u64 = 1 << 4;
pub const PRISM_BACKEND_SUPPORTS_OUTPUT: u64 = 1 << 5;
pub const PRISM_BACKEND_SUPPORTS_IS_SPEAKING: u64 = 1 << 6;
pub const PRISM_BACKEND_SUPPORTS_STOP: u64 = 1 << 7;
pub const PRISM_BACKEND_SUPPORTS_SET_VOLUME: u64 = 1 << 10;
pub const PRISM_BACKEND_SUPPORTS_GET_VOLUME: u64 = 1 << 11;
pub const PRISM_BACKEND_SUPPORTS_SET_RATE: u64 = 1 << 12;
pub const PRISM_BACKEND_SUPPORTS_GET_RATE: u64 = 1 << 13;
pub const PRISM_BACKEND_SUPPORTS_SET_PITCH: u64 = 1 << 14;
pub const PRISM_BACKEND_SUPPORTS_GET_PITCH: u64 = 1 << 15;
pub const PRISM_BACKEND_SUPPORTS_REFRESH_VOICES: u64 = 1 << 16;
pub const PRISM_BACKEND_SUPPORTS_COUNT_VOICES: u64 = 1 << 17;
pub const PRISM_BACKEND_SUPPORTS_GET_VOICE_NAME: u64 = 1 << 18;
pub const PRISM_BACKEND_SUPPORTS_GET_VOICE_LANGUAGE: u64 = 1 << 19;
pub const PRISM_BACKEND_SUPPORTS_GET_VOICE: u64 = 1 << 20;
pub const PRISM_BACKEND_SUPPORTS_SET_VOICE: u64 = 1 << 21;
pub const PRISM_BACKEND_IS_SCREEN_READER: u64 = 1 << 56;
pub const PRISM_BACKEND_IS_SPEECH_ENGINE: u64 = 1 << 57;

#[repr(C)]
struct PrismContext {
    _opaque: [u8; 0],
}

#[repr(C)]
struct PrismBackend {
    _opaque: [u8; 0],
}

#[repr(C)]
struct PrismRegistry {
    _opaque: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PrismConfig {
    version: u8,
    registry: *mut PrismRegistry,
    availability_callback: Option<extern "C" fn(*mut c_void, PrismBackendId, *const c_char, bool)>,
    availability_userdata: *mut c_void,
    availability_poll_interval_ms: u32,
    availability_debounce_samples: u32,
    availability_backoff_max_ms: u32,
    availability_auto_power_manage: bool,
    availability_baseline_callback: Option<extern "C" fn(*mut c_void)>,
}

type PrismError = c_int;
const PRISM_OK: PrismError = 0;

#[link(name = "prism")]
unsafe extern "C" {
    fn prism_config_init() -> PrismConfig;
    fn prism_init(cfg: *mut PrismConfig) -> *mut PrismContext;
    fn prism_shutdown(ctx: *mut PrismContext);
    fn prism_registry_count(ctx: *mut PrismContext) -> usize;
    fn prism_registry_id_at(ctx: *mut PrismContext, index: usize) -> PrismBackendId;
    fn prism_registry_id(ctx: *mut PrismContext, name: *const c_char) -> PrismBackendId;
    fn prism_registry_name(ctx: *mut PrismContext, id: PrismBackendId) -> *const c_char;
    fn prism_registry_priority(ctx: *mut PrismContext, id: PrismBackendId) -> c_int;
    fn prism_registry_create(ctx: *mut PrismContext, id: PrismBackendId) -> *mut PrismBackend;
    fn prism_registry_create_best(ctx: *mut PrismContext) -> *mut PrismBackend;
    fn prism_backend_free(backend: *mut PrismBackend);
    fn prism_backend_name(backend: *mut PrismBackend) -> *const c_char;
    fn prism_backend_get_features(backend: *mut PrismBackend) -> u64;
    fn prism_backend_initialize(backend: *mut PrismBackend) -> PrismError;
    fn prism_backend_speak(
        backend: *mut PrismBackend,
        text: *const c_char,
        interrupt: bool,
    ) -> PrismError;
    fn prism_backend_braille(backend: *mut PrismBackend, text: *const c_char) -> PrismError;
    fn prism_backend_output(
        backend: *mut PrismBackend,
        text: *const c_char,
        interrupt: bool,
    ) -> PrismError;
    fn prism_backend_stop(backend: *mut PrismBackend) -> PrismError;
    fn prism_backend_set_volume(backend: *mut PrismBackend, volume: f32) -> PrismError;
    fn prism_backend_set_rate(backend: *mut PrismBackend, rate: f32) -> PrismError;
    fn prism_backend_set_pitch(backend: *mut PrismBackend, pitch: f32) -> PrismError;
    fn prism_backend_refresh_voices(backend: *mut PrismBackend) -> PrismError;
    fn prism_backend_count_voices(backend: *mut PrismBackend, out_count: *mut usize) -> PrismError;
    fn prism_backend_get_voice_name(
        backend: *mut PrismBackend,
        voice_id: usize,
        out_name: *mut *const c_char,
    ) -> PrismError;
    fn prism_backend_get_voice_language(
        backend: *mut PrismBackend,
        voice_id: usize,
        out_language: *mut *const c_char,
    ) -> PrismError;
    fn prism_backend_set_voice(backend: *mut PrismBackend, voice_id: usize) -> PrismError;
    fn prism_error_string(error: PrismError) -> *const c_char;
    fn prism_version_string() -> *const c_char;
}

fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
}

fn err_str(code: PrismError) -> String {
    unsafe { cstr_to_string(prism_error_string(code)) }
}

#[derive(Debug, Clone)]
pub struct BackendInfo {
    pub id: PrismBackendId,
    pub name: String,
    pub priority: i32,
}

#[derive(Debug, Clone)]
pub struct VoiceInfo {
    pub index: usize,
    pub name: String,
    pub language: String,
}

#[derive(Debug, Clone)]
pub struct SpeechSettings {
    /// Empty or `"auto"` selects the best available Prism backend.
    pub engine: String,
    pub voice: String,
    /// Volume 0..=100 (converted to Prism 0.0..=1.0).
    pub volume: f32,
    /// Rate 0..=100 (50 = normal, converted to Prism 0.0..=1.0 or backend scale).
    pub rate: f32,
    /// Pitch 0..=100 (50 = normal).
    pub pitch: f32,
    pub braille_enabled: bool,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            engine: "auto".to_string(),
            voice: String::new(),
            volume: 100.0,
            rate: 50.0,
            pitch: 50.0,
            braille_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SpeechStatus {
    pub prism_version: String,
    pub active_backend: String,
    pub active_features: u64,
    pub available_backends: Vec<BackendInfo>,
    pub voices: Vec<VoiceInfo>,
}

enum SpeechCmd {
    Speak {
        text: String,
        interrupt: bool,
        braille: bool,
    },
    Braille(String),
    Stop,
    ApplySettings(SpeechSettings),
    Shutdown,
}

/// Thread-safe handle to the Prism speech & braille subsystem.
#[derive(Clone)]
pub struct SpeechEngine {
    tx: Sender<SpeechCmd>,
    status: Arc<Mutex<SpeechStatus>>,
}

impl SpeechEngine {
    pub fn start(initial: SpeechSettings) -> Self {
        let (tx, rx) = mpsc::channel::<SpeechCmd>();
        let status = Arc::new(Mutex::new(SpeechStatus {
            prism_version: unsafe { cstr_to_string(prism_version_string()) },
            ..Default::default()
        }));
        let status_bg = status.clone();

        thread::Builder::new()
            .name("qcgc-prism-speech".to_string())
            .spawn(move || {
                let mut worker = PrismWorker::new(initial, status_bg);
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        SpeechCmd::Speak {
                            text,
                            interrupt,
                            braille,
                        } => worker.speak(&text, interrupt, braille),
                        SpeechCmd::Braille(text) => worker.braille(&text),
                        SpeechCmd::Stop => worker.stop(),
                        SpeechCmd::ApplySettings(s) => worker.apply_settings(s),
                        SpeechCmd::Shutdown => break,
                    }
                }
            })
            .expect("spawn prism speech thread");

        Self { tx, status }
    }

    pub fn speak(&self, text: &str, interrupt: bool) {
        if text.is_empty() {
            return;
        }
        let _ = self.tx.send(SpeechCmd::Speak {
            text: text.to_string(),
            interrupt,
            braille: false,
        });
    }

    pub fn output(&self, text: &str, interrupt: bool, braille: bool) {
        if text.is_empty() {
            return;
        }
        let _ = self.tx.send(SpeechCmd::Speak {
            text: text.to_string(),
            interrupt,
            braille,
        });
    }

    pub fn braille(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let _ = self.tx.send(SpeechCmd::Braille(text.to_string()));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(SpeechCmd::Stop);
    }

    pub fn apply_settings(&self, settings: SpeechSettings) {
        let _ = self.tx.send(SpeechCmd::ApplySettings(settings));
    }

    pub fn status(&self) -> SpeechStatus {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// True when Prism currently has an active speaking/output backend (not None/Clipboard/No Speech).
    pub fn has_speech_backend(&self) -> bool {
        let st = self.status();
        let name = st.active_backend.trim();
        if name.is_empty()
            || name.eq_ignore_ascii_case("none")
            || name.eq_ignore_ascii_case("no speech")
            || name.eq_ignore_ascii_case("clipboard")
            || name.eq_ignore_ascii_case("initializing...")
        {
            return false;
        }
        (st.active_features & (PRISM_BACKEND_SUPPORTS_SPEAK | PRISM_BACKEND_SUPPORTS_OUTPUT)) != 0
    }

    /// Screen reader name reported to QCGC auth (`srn`).
    pub fn screen_reader_name(&self) -> String {
        let st = self.status();
        if st.active_backend.is_empty() {
            "None".to_string()
        } else {
            st.active_backend
        }
    }

    /// Screen reader version reported to QCGC auth (`srv`).
    pub fn screen_reader_version(&self) -> String {
        let st = self.status();
        if st.prism_version.is_empty() {
            "0.18.4".to_string()
        } else {
            format!("Prism {}", st.prism_version)
        }
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(SpeechCmd::Shutdown);
    }
}

struct PrismWorker {
    ctx: *mut PrismContext,
    backend: *mut PrismBackend,
    features: u64,
    settings: SpeechSettings,
    status: Arc<Mutex<SpeechStatus>>,
}

impl PrismWorker {
    fn new(settings: SpeechSettings, status: Arc<Mutex<SpeechStatus>>) -> Self {
        let mut cfg = unsafe { prism_config_init() };
        cfg.availability_poll_interval_ms = 2000;
        let ctx = unsafe { prism_init(&mut cfg) };
        let mut me = Self {
            ctx,
            backend: ptr::null_mut(),
            features: 0,
            settings,
            status,
        };
        if ctx.is_null() {
            log::warn!("Prism failed to initialize (prism_init returned NULL)");
            return me;
        }
        me.refresh_backend_list();
        me.select_backend();
        me
    }

    fn refresh_backend_list(&self) {
        if self.ctx.is_null() {
            return;
        }
        let count = unsafe { prism_registry_count(self.ctx) };
        let mut list = Vec::with_capacity(count);
        for i in 0..count {
            let id = unsafe { prism_registry_id_at(self.ctx, i) };
            let name = unsafe { cstr_to_string(prism_registry_name(self.ctx, id)) };
            let priority = unsafe { prism_registry_priority(self.ctx, id) };
            if id != PRISM_BACKEND_INVALID {
                list.push(BackendInfo { id, name, priority });
            }
        }
        list.sort_by(|a, b| b.priority.cmp(&a.priority));
        if let Ok(mut st) = self.status.lock() {
            st.available_backends = list;
        }
    }

    fn release_backend(&mut self) {
        if !self.backend.is_null() {
            unsafe { prism_backend_free(self.backend) };
            self.backend = ptr::null_mut();
            self.features = 0;
        }
    }

    fn select_backend(&mut self) {
        self.release_backend();
        if self.ctx.is_null() {
            return;
        }
        let engine = self.settings.engine.trim();
        if engine.eq_ignore_ascii_case("none") || engine.eq_ignore_ascii_case("off") {
            if let Ok(mut st) = self.status.lock() {
                st.active_backend = "None".to_string();
                st.active_features = 0;
                st.voices.clear();
            }
            return;
        }

        let created = if engine.is_empty() || engine.eq_ignore_ascii_case("auto") {
            unsafe { prism_registry_create_best(self.ctx) }
        } else if let Ok(cname) = CString::new(engine) {
            let id = unsafe { prism_registry_id(self.ctx, cname.as_ptr()) };
            if id != PRISM_BACKEND_INVALID {
                let b = unsafe { prism_registry_create(self.ctx, id) };
                if !b.is_null() {
                    b
                } else {
                    unsafe { prism_registry_create_best(self.ctx) }
                }
            } else {
                unsafe { prism_registry_create_best(self.ctx) }
            }
        } else {
            unsafe { prism_registry_create_best(self.ctx) }
        };

        if created.is_null() {
            log::warn!("Prism: no available speech backend initialized");
            if let Ok(mut st) = self.status.lock() {
                st.active_backend.clear();
                st.active_features = 0;
                st.voices.clear();
            }
            return;
        }

        // Some Prism backends returned from create are already initialized; calling initialize is safe.
        let init_rc = unsafe { prism_backend_initialize(created) };
        if init_rc != PRISM_OK && init_rc != 15 /* PRISM_ERROR_ALREADY_INITIALIZED */ {
            log::warn!("Prism backend init returned {}: {}", init_rc, err_str(init_rc));
        }

        self.backend = created;
        self.features = unsafe { prism_backend_get_features(created) };
        let name = unsafe { cstr_to_string(prism_backend_name(created)) };
        log::info!(
            "Prism active backend: '{}' (features={:#x}, version={})",
            name,
            self.features,
            unsafe { cstr_to_string(prism_version_string()) }
        );

        let voices = self.query_voices();
        if let Ok(mut st) = self.status.lock() {
            st.active_backend = name;
            st.active_features = self.features;
            st.voices = voices;
        }
        self.push_prosody();
    }

    fn query_voices(&self) -> Vec<VoiceInfo> {
        if self.backend.is_null() {
            return Vec::new();
        }
        if (self.features & PRISM_BACKEND_SUPPORTS_COUNT_VOICES) == 0 {
            return Vec::new();
        }
        if (self.features & PRISM_BACKEND_SUPPORTS_REFRESH_VOICES) != 0 {
            let _ = unsafe { prism_backend_refresh_voices(self.backend) };
        }
        let mut count: usize = 0;
        if unsafe { prism_backend_count_voices(self.backend, &mut count) } != PRISM_OK {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(count.min(256));
        for i in 0..count.min(512) {
            let mut nptr: *const c_char = ptr::null();
            let mut lptr: *const c_char = ptr::null();
            let name = if (self.features & PRISM_BACKEND_SUPPORTS_GET_VOICE_NAME) != 0
                && unsafe { prism_backend_get_voice_name(self.backend, i, &mut nptr) } == PRISM_OK
            {
                cstr_to_string(nptr)
            } else {
                format!("Voice {i}")
            };
            let language = if (self.features & PRISM_BACKEND_SUPPORTS_GET_VOICE_LANGUAGE) != 0
                && unsafe { prism_backend_get_voice_language(self.backend, i, &mut lptr) }
                    == PRISM_OK
            {
                cstr_to_string(lptr)
            } else {
                String::new()
            };
            out.push(VoiceInfo {
                index: i,
                name,
                language,
            });
        }
        out
    }

    fn push_prosody(&self) {
        if self.backend.is_null() {
            return;
        }
        if (self.features & PRISM_BACKEND_SUPPORTS_SET_VOLUME) != 0 {
            let vol = (self.settings.volume / 100.0).clamp(0.0, 1.0);
            let _ = unsafe { prism_backend_set_volume(self.backend, vol) };
        }
        if (self.features & PRISM_BACKEND_SUPPORTS_SET_RATE) != 0 {
            let rate = (self.settings.rate / 100.0).clamp(0.0, 1.0);
            let _ = unsafe { prism_backend_set_rate(self.backend, rate) };
        }
        if (self.features & PRISM_BACKEND_SUPPORTS_SET_PITCH) != 0 {
            let pitch = (self.settings.pitch / 100.0).clamp(0.0, 1.0);
            let _ = unsafe { prism_backend_set_pitch(self.backend, pitch) };
        }
        if !self.settings.voice.is_empty()
            && (self.features & PRISM_BACKEND_SUPPORTS_SET_VOICE) != 0
        {
            if let Ok(st) = self.status.lock() {
                if let Some(v) = st.voices.iter().find(|v| v.name == self.settings.voice) {
                    let _ = unsafe { prism_backend_set_voice(self.backend, v.index) };
                }
            }
        }
    }

    fn apply_settings(&mut self, settings: SpeechSettings) {
        let engine_changed = !self.settings.engine.eq_ignore_ascii_case(&settings.engine);
        self.settings = settings;
        if engine_changed {
            self.select_backend();
        } else {
            self.push_prosody();
        }
    }

    fn speak(&mut self, text: &str, interrupt: bool, braille: bool) {
        if self.backend.is_null() {
            return;
        }
        let Ok(ctext) = CString::new(text.replace('\0', " ")) else {
            return;
        };
        let use_output =
            braille && self.settings.braille_enabled && (self.features & PRISM_BACKEND_SUPPORTS_OUTPUT) != 0;
        let rc = if use_output {
            unsafe { prism_backend_output(self.backend, ctext.as_ptr(), interrupt) }
        } else if (self.features & PRISM_BACKEND_SUPPORTS_SPEAK) != 0 {
            let r = unsafe { prism_backend_speak(self.backend, ctext.as_ptr(), interrupt) };
            if braille && self.settings.braille_enabled && (self.features & PRISM_BACKEND_SUPPORTS_BRAILLE) != 0 {
                let _ = unsafe { prism_backend_braille(self.backend, ctext.as_ptr()) };
            }
            r
        } else if braille && (self.features & PRISM_BACKEND_SUPPORTS_BRAILLE) != 0 {
            unsafe { prism_backend_braille(self.backend, ctext.as_ptr()) }
        } else {
            PRISM_OK
        };
        if rc != PRISM_OK {
            log::debug!("Prism speak returned {}: {}", rc, err_str(rc));
        }
    }

    fn braille(&mut self, text: &str) {
        if self.backend.is_null() || !self.settings.braille_enabled {
            return;
        }
        if (self.features & PRISM_BACKEND_SUPPORTS_BRAILLE) == 0 {
            return;
        }
        if let Ok(ctext) = CString::new(text.replace('\0', " ")) {
            let _ = unsafe { prism_backend_braille(self.backend, ctext.as_ptr()) };
        }
    }

    fn stop(&mut self) {
        if self.backend.is_null() {
            return;
        }
        if (self.features & PRISM_BACKEND_SUPPORTS_STOP) != 0 {
            let _ = unsafe { prism_backend_stop(self.backend) };
        }
    }
}

impl Drop for PrismWorker {
    fn drop(&mut self) {
        self.release_backend();
        if !self.ctx.is_null() {
            unsafe { prism_shutdown(self.ctx) };
            self.ctx = ptr::null_mut();
        }
    }
}
