//! User configuration compatible with Windows QCGC `config.json` schema.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Exact 16 predefined palette colors extracted from `qcgc.exe` (`FUN_14067d850`).
pub const PREDEF_COLORS_LIGHT: [&str; 16] = [
    "#000000", "#4c0099", "#990099", "#99004d", "#ff0000", "#663300", "#ffaa00", "#999900",
    "#339900", "#005500", "#007f80", "#0000ff", "#000066", "#606060", "#b0b0b0", "#007fff",
];
pub const PREDEF_COLORS_DARK: [&str; 16] = [
    "#ffffff", "#7f00ff", "#ff00ff", "#ffbfca", "#ff0000", "#994c00", "#ffaa00", "#ffff00",
    "#55ff00", "#00cc00", "#00ffff", "#0000ff", "#6673ff", "#b0b0b0", "#606060", "#007fff",
];
pub const CHANNEL_COLORS_LIGHT: [&str; 10] = [
    "#ff0000", "#000000", "#000080", "#007f80", "#004080", "#006600", "#606060", "#000000",
    "#007f80", "#ff0000",
];
pub const CHANNEL_COLORS_DARK: [&str; 10] = [
    "#ff0000", "#ffffff", "#8080ff", "#00ffff", "#3399ff", "#00ff00", "#b0b0b0", "#ffffff",
    "#00ffff", "#ff0000",
];
pub const CHANNEL_DEFAULT_FLAGS: [u32; 10] = [
    0x4f, 0x05, 0x15, 0x1f, 0x1f, 0x1d, 0x15, 0x1b, 0x1f, 0x4f,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelConfig {
    pub id: usize,
    pub name: String,
    /// Display mode: 0=never, 1=if active, 2=if inactive, 3=always (`chf0..3`).
    pub show: u8,
    pub speak: bool,
    /// Raw Windows QCGC speech mode (`flags & 3`: 0=never, 1=active only, 2=inactive only, 3=always).
    pub speak_mode: u8,
    /// Raw Windows QCGC sound play mode (`(flags >> 2) & 3`: 0=never, 1=active only, 2=inactive only, 3=always).
    pub sndplay_mode: u8,
    pub sound: String,
    /// `"normal"` or `"notification"`.
    pub sound_type: String,
    pub no_log: bool,
    pub no_braille: bool,
    pub no_arcade: bool,
    pub show_timestamp: bool,
    pub desktop_notif: bool,
    pub text_color: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            show: 3,
            speak: true,
            speak_mode: 3,
            sndplay_mode: 3,
            sound: String::new(),
            sound_type: "normal".to_string(),
            no_log: false,
            no_braille: false,
            no_arcade: false,
            show_timestamp: false,
            desktop_notif: false,
            text_color: "#000000".to_string(),
            bold: false,
            italic: false,
            underline: false,
            strikeout: false,
        }
    }
}

impl ChannelConfig {
    /// Exact default channel colors and bitflags extracted from `qcgc.exe` (`FUN_14067d850`).
    pub fn defaults() -> Vec<Self> {
        let default_sounds = ["", "", "chat", "pm", "invite", "chat", "msg", "notif", "friend", "admin"];
        (0..10)
            .map(|id| {
                let flags = CHANNEL_DEFAULT_FLAGS[id];
                let speak_mode = (flags & 3) as u8;
                let sndplay_mode = ((flags >> 2) & 3) as u8;
                let is_notif = (flags & 0x10) != 0;
                Self {
                    id,
                    name: format!("channel{id}"),
                    show: 3,
                    speak: speak_mode != 0,
                    speak_mode,
                    sndplay_mode,
                    sound: default_sounds[id].to_string(),
                    sound_type: if is_notif { "notification" } else { "normal" }.to_string(),
                    no_log: (flags & 0x20) != 0,
                    bold: (flags & 0x40) != 0,
                    italic: (flags & 0x80) != 0,
                    strikeout: (flags & 0x100) != 0,
                    no_braille: (flags & 0x200) != 0,
                    no_arcade: (flags & 0x400) != 0,
                    show_timestamp: (flags & 0x800) != 0,
                    desktop_notif: (flags & 0x1000) != 0,
                    text_color: CHANNEL_COLORS_LIGHT[id].to_string(),
                    underline: false,
                }
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewConfig {
    pub id: String,
    pub name: String,
    /// Map of channel id -> display mode override (0..3). If absent, inherits channel default.
    pub channels: HashMap<usize, u8>,
    pub private_cursor: bool,
    pub say_position: bool,
    pub read_only: bool,
}

impl Default for ViewConfig {
    fn default() -> Self {
        Self {
            id: "$view0".to_string(),
            name: "view0".to_string(),
            channels: HashMap::new(),
            private_cursor: false,
            say_position: false,
            read_only: false,
        }
    }
}

impl ViewConfig {
    /// Exact default buffers and channel bitmasks extracted from `qcgc.exe` (`0x14067da12..0x14067dcdd`).
    pub fn defaults() -> Vec<Self> {
        let from_mask = |mask: u32| -> HashMap<usize, u8> {
            (0..10)
                .map(|c| (c, if (mask & (1 << c)) != 0 { 3 } else { 0 }))
                .collect()
        };
        vec![
            Self {
                id: "$view0".into(),
                name: "view0".into(), // General: 0x3ff (all channels 0..9)
                channels: from_mask(0x3ff),
                ..Default::default()
            },
            Self {
                id: "$view1".into(),
                name: "view1".into(), // Game: 0x83 (0, 1, 7)
                channels: from_mask(0x83),
                ..Default::default()
            },
            Self {
                id: "$view2".into(),
                name: "view2".into(), // Discussions: 0x33d (0, 2, 3, 4, 5, 8, 9)
                channels: from_mask(0x33d),
                ..Default::default()
            },
            Self {
                id: "$view3".into(),
                name: "view3".into(), // Private messages: 0x308 (3, 8, 9)
                channels: from_mask(0x308),
                ..Default::default()
            },
            Self {
                id: "$view4".into(),
                name: "view4".into(), // Invitations: 0x311 (0, 4, 8, 9)
                channels: from_mask(0x311),
                ..Default::default()
            },
            Self {
                id: "$view5".into(),
                name: "view5".into(), // Friends: 0x301 (0, 8, 9)
                channels: from_mask(0x301),
                ..Default::default()
            },
            Self {
                id: "$view6".into(),
                name: "view6".into(), // Public chat: 0x325 (0, 2, 5, 8, 9)
                channels: from_mask(0x325),
                ..Default::default()
            },
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorScheme {
    pub fg_color: String,
    pub win_bg_color: String,
    pub bg_color: String,
    pub fg_sel_color: String,
    pub bg_sel_color: String,
    pub grayed_color: String,
}

impl ColorScheme {
    /// Exact Windows QCGC Light palette (`DAT_1408b3250` in `FUN_14067d850`).
    pub fn light() -> Self {
        Self {
            fg_color: "#000000".into(),
            win_bg_color: "#f0f0f0".into(),
            bg_color: "#ffffff".into(),
            fg_sel_color: "#ffffff".into(),
            bg_sel_color: "#0078d7".into(),
            grayed_color: "#6d6d6d".into(),
        }
    }

    /// Exact Windows QCGC Dark palette (`DAT_1408b3230` in `FUN_14067d850`).
    pub fn dark() -> Self {
        Self {
            fg_color: "#f0f0f0".into(),
            win_bg_color: "#0f0f0f".into(),
            bg_color: "#000000".into(),
            fg_sel_color: "#ffffff".into(),
            bg_sel_color: "#ff8728".into(),
            grayed_color: "#929292".into(),
        }
    }
}

impl Default for ColorScheme {
    fn default() -> Self {
        Self::light()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FontConfig {
    pub face: String,
    pub size: u32,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            face: "Sans".into(),
            size: 11,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitterConfig {
    /// `"auto"`, `"vertical"`, or `"horizontal"`.
    pub orientation: String,
    pub invert: bool,
    pub position: i32,
}

impl Default for SplitterConfig {
    fn default() -> Self {
        Self {
            orientation: "auto".into(),
            invert: false,
            position: 420,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct InterfaceConfig {
    pub theme: String, // "auto", "light", "dark", "classic"
    pub font: FontConfig,
    pub colours: ColorScheme,
    pub splitter: SplitterConfig,
    pub disable_rtf_colors: bool,
    pub disable_menu_colors: bool,
    pub window_width: i32,
    pub window_height: i32,
    pub channels: Vec<ChannelConfig>,
    pub views: Vec<ViewConfig>,
}

impl Default for InterfaceConfig {
    fn default() -> Self {
        Self {
            theme: "auto".into(),
            font: FontConfig::default(),
            colours: ColorScheme::default(),
            splitter: SplitterConfig::default(),
            disable_rtf_colors: false,
            disable_menu_colors: false,
            window_width: 0,
            window_height: 0,
            channels: ChannelConfig::defaults(),
            views: ViewConfig::defaults(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechConfig {
    pub engine: String,
    pub subengine: String,
    pub language: String,
    pub voice: String,
    pub volume: f32,
    pub rate: f32,
    pub pitch: f32,
    pub inflexion: f32,
    pub braille: bool,
    pub enabled: bool,
    /// `"auto"` (Prism only when speaking backend active, else AT-SPI2), `"prism"`, `"atspi"`, or `"both"`.
    pub output_mode: String,
    /// Whether menu item focus moves also call Prism (default `false` to match `FUN_1400721a0` and avoid double speech in Linda/Orca).
    pub speak_menus_via_prism: bool,
}

impl Default for SpeechConfig {
    fn default() -> Self {
        Self {
            engine: "auto".into(),
            subengine: String::new(),
            language: String::new(),
            voice: String::new(),
            volume: 100.0,
            rate: 50.0,
            pitch: 50.0,
            inflexion: 50.0,
            braille: true,
            enabled: true,
            output_mode: "auto".into(),
            speak_menus_via_prism: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioBusConfig {
    pub volume: f32,
    pub device: String,
    pub duck_in_arcade: bool,
    pub interface_sounds: bool,
}

impl Default for AudioBusConfig {
    fn default() -> Self {
        Self {
            volume: 80.0,
            device: "Default".into(),
            duck_in_arcade: true,
            interface_sounds: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub sound: AudioBusConfig,
    pub notifications: AudioBusConfig,
    pub streams: AudioBusConfig,
    pub buffer_ms: u32,
    pub use_direct_sound: bool,
    /// Off by default per user preference.
    pub play_connecting_sound: bool,
    /// Off by default per user preference.
    pub play_connected_sound: bool,
    pub play_disconnect_sound: bool,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sound: AudioBusConfig::default(),
            notifications: AudioBusConfig {
                volume: 85.0,
                ..AudioBusConfig::default()
            },
            streams: AudioBusConfig {
                volume: 60.0,
                ..AudioBusConfig::default()
            },
            buffer_ms: 40,
            use_direct_sound: false,
            play_connecting_sound: false,
            play_connected_sound: false,
            play_disconnect_sound: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub locale: String,
    pub confirm_on_quit: bool,
    pub open_maximized: bool,
    pub open_fullscreen: bool,
    pub tray_icon: bool,
    pub auto_login: bool,
    pub tooltips_on: bool,
    pub tooltip_delay_sec: f32,
    pub say_menu_tooltips: bool,
    pub say_tooltip_delay_sec: f32,
    pub use_webview: bool,
    pub show_message_details: bool,
    pub allow_multi_instance: bool,
    /// Client enhancement: show lobby main menu (`2800`) on top at login while keeping `2808` in menu stack (`Alt+Shift+M`).
    pub prefer_main_menu_on_login: bool,
    /// Client enhancement: check GitHub Releases for newer client builds on startup.
    pub auto_check_updates: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            locale: String::new(),
            confirm_on_quit: true,
            open_maximized: false,
            open_fullscreen: false,
            tray_icon: false,
            auto_login: false,
            tooltips_on: true,
            tooltip_delay_sec: 0.5,
            say_menu_tooltips: true,
            say_tooltip_delay_sec: 0.7,
            use_webview: false,
            show_message_details: false,
            allow_multi_instance: false,
            prefer_main_menu_on_login: true,
            auto_check_updates: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    pub secure_only: bool,
    pub remember_password: bool,
    pub allow_auto_links: bool,
    pub allow_auto_download: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            secure_only: true,
            remember_password: false,
            allow_auto_links: true,
            allow_auto_download: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CachedToken {
    pub token: String,
    pub expires: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserLogConfig {
    pub enabled: bool,
    pub dir: String,
}

impl Default for UserLogConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub speech: SpeechConfig,
    pub audio: AudioConfig,
    pub security: SecurityConfig,
    pub userlog: UserLogConfig,
    pub login: String,
    pub password: String,
    pub tokens: HashMap<String, CachedToken>,
    pub active_profile: String,
    pub profiles: HashMap<String, InterfaceConfig>,
    pub client_private_data: HashMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        let mut profiles = HashMap::new();
        profiles.insert("default".into(), InterfaceConfig::default());
        Self {
            general: GeneralConfig::default(),
            speech: SpeechConfig::default(),
            audio: AudioConfig::default(),
            security: SecurityConfig::default(),
            userlog: UserLogConfig::default(),
            login: String::new(),
            password: String::new(),
            tokens: HashMap::new(),
            active_profile: "default".into(),
            profiles,
            client_private_data: HashMap::new(),
        }
    }
}

impl Config {
    pub fn active_interface(&self) -> &InterfaceConfig {
        self.profiles
            .get(&self.active_profile)
            .or_else(|| self.profiles.get("default"))
            .expect("default profile exists")
    }

    pub fn active_interface_mut(&mut self) -> &mut InterfaceConfig {
        let key = self.active_profile.clone();
        self.profiles.entry(key).or_default()
    }

    pub fn config_dir() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join(".portable").exists() {
                    return dir.join("config");
                }
            }
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("qcgc-linux")
    }

    pub fn data_dir() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join(".portable").exists() {
                    return dir.to_path_buf();
                }
            }
        }
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("qcgc-linux")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        if let Ok(raw) = std::fs::read_to_string(path) {
            match serde_json::from_str::<Config>(&raw) {
                Ok(mut cfg) => {
                    if cfg.profiles.is_empty() {
                        cfg.profiles
                            .insert("default".into(), InterfaceConfig::default());
                    }
                    if !cfg.profiles.contains_key(&cfg.active_profile) {
                        cfg.active_profile = cfg
                            .profiles
                            .keys()
                            .next()
                            .cloned()
                            .unwrap_or_else(|| "default".into());
                    }
                    for p in cfg.profiles.values_mut() {
                        if p.channels.is_empty() {
                            p.channels = ChannelConfig::defaults();
                        }
                        if p.views.is_empty() {
                            p.views = ViewConfig::defaults();
                        }
                    }
                    return cfg;
                }
                Err(e) => {
                    log::warn!("Failed to parse {}: {e}; using defaults", path.display());
                }
            }
        }
        Self::default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        use std::io::Write;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = path.with_extension(format!("json.tmp.{}.{nanos}", std::process::id()));
        let data = serde_json::to_string_pretty(self)?;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let write_res = opts.open(&tmp).and_then(|mut f| {
            f.write_all(data.as_bytes())?;
            f.sync_all()
        });
        if let Err(e) = write_res {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }

    /// Matches `FUN_14004b410` cache key layout: `"{login}.{server}.{srn}.{lang}."`.
    pub fn token_cache_key(login: &str, server: &str, srn: &str, lang: &str) -> String {
        format!("{login}.{server}.{srn}.{lang}.")
    }

    pub fn cached_token(&self, username_or_key: &str, now_unix: u64) -> Option<String> {
        let entry = self.tokens.get(username_or_key)?;
        if !entry.token.is_empty() && entry.expires > now_unix + 60 {
            Some(entry.token.clone())
        } else {
            None
        }
    }

    pub fn store_token(&mut self, username_or_key: &str, token: String, expires: u64) {
        self.tokens
            .insert(username_or_key.to_string(), CachedToken { token, expires });
    }

    pub fn clear_tokens_for(&mut self, username: &str) {
        let prefix = format!("{username}.");
        self.tokens
            .retain(|k, _| k != username && !k.starts_with(&prefix));
    }

    pub fn effective_log_dir(&self) -> PathBuf {
        if !self.userlog.dir.trim().is_empty() {
            PathBuf::from(self.userlog.dir.trim())
        } else {
            Self::data_dir().join("logs")
        }
    }

    pub fn effective_theme_is_dark(&self) -> bool {
        match self.active_interface().theme.as_str() {
            "dark" => true,
            "light" | "classic" => false,
            _ => {
                // Simple desktop dark-mode detection via GTK/env hints.
                if let Ok(t) = std::env::var("GTK_THEME") {
                    if t.to_ascii_lowercase().contains("dark") {
                        return true;
                    }
                }
                false
            }
        }
    }
}
