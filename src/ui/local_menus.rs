//! Exact in-pane local Settings menu stack matching `qcgc_exact.exe`
//! (`FUN_14001ee80`, `FUN_140024a70`, `FUN_140026370`, `FUN_140027700`).
//!
//! Replaces the non-standard 4-tab popup `OptionsDialog` with native `MenuListCtrl`
//! menus navigated with Up/Down/Enter/Escape/Left/Right/Delete exactly like Windows QCGC.

use crate::audio::AudioBus;
use crate::config::{
    CHANNEL_COLORS_LIGHT, ColorScheme, Config, InterfaceConfig, PREDEF_COLORS_DARK,
    PREDEF_COLORS_LIGHT, ViewConfig,
};
use crate::i18n::Translations;
use crate::menu_model::{LOCAL_MENU_FLAGS, MenuItem, MenuModel};
use crate::ui::AppState;
use crate::ui::dialogs::{show_message_box, show_prompt_dialog};
use gtk4::prelude::*;
use serde_json::json;
use std::collections::HashMap;
use std::rc::Rc;

/// Local menu IDs (stored negated on the menu stack, matching `FUN_14001ee80`).
pub const MENU_GENERAL: i32 = 1013; // 0x3f5
pub const MENU_AUDIO: i32 = 1014; // 0x3f6
pub const MENU_INTERFACE: i32 = 1015; // 0x3f7
pub const MENU_SECURITY: i32 = 1016; // 0x3f8
pub const MENU_CHANNELS: i32 = 1017; // 0x3f9
pub const MENU_VIEWS: i32 = 1018; // 0x3fa
pub const MENU_COLOURS: i32 = 1019; // 0x3fb
pub const MENU_JOYPAD: i32 = 1036; // 0x40c
pub const MENU_VIEW_BASE: i32 = 1100; // 0x44c + view_idx
pub const MENU_CHANNEL_BASE: i32 = 1190; // 0x4a6 + ch_idx

/// Helper IDs for inline submenus (still kept negative on the stack).
pub const MENU_PROFILES: i32 = 1050;
pub const MENU_AUDIO_DEV_SOUND: i32 = 1040;
pub const MENU_AUDIO_DEV_NOTIF: i32 = 1041;
pub const MENU_AUDIO_DEV_STREAMS: i32 = 1042;
pub const MENU_SPEECH: i32 = 1055;
pub const MENU_LANGUAGE: i32 = 1056;
pub const MENU_ENHANCEMENTS: i32 = 1060;
pub const MENU_OFFLINE: i32 = 100;
pub const MENU_ROOT_LOCAL: i32 = 101;

fn plain_item(label: impl Into<String>, value: impl Into<String>) -> MenuItem {
    MenuItem {
        label: label.into(),
        value: value.into(),
        ..Default::default()
    }
}

fn check_item(label: impl Into<String>, value: impl Into<String>, checked: bool) -> MenuItem {
    MenuItem {
        label: label.into(),
        value: value.into(),
        checkable: true,
        checked,
        ..Default::default()
    }
}

fn tr_or(tr: &Translations, key: &str, fallback: &str) -> String {
    let val = tr.get_plain(key);
    if val.is_empty() || val == key {
        fallback.to_string()
    } else {
        val
    }
}

fn tr_fmt_or(tr: &Translations, key: &str, arg: &str, fallback_label: &str) -> String {
    let raw = tr.get_plain(key);
    if raw.is_empty() || raw == key {
        format!("{fallback_label}\t{arg}")
    } else if raw.contains("{}") {
        raw.replace("{}", arg)
    } else if raw.contains('\t') {
        format!("{raw}{arg}")
    } else {
        format!("{raw}\t{arg}")
    }
}

/// Pure builder returning a `MenuModel` for any positive local menu ID (`1013..1019`, `1036`, `1100+i`, `1190+i`).
/// Exposed for unit tests to verify exact item ordering and defaults without GTK.
pub fn build_local_menu_model(
    positive_id: i32,
    cfg: &Config,
    tr: &Translations,
    audio_devices: &[String],
) -> Option<MenuModel> {
    let iface = cfg.active_interface();
    let back_lbl = tr_or(tr, "back", "Back");
    let items = match positive_id {
        MENU_GENERAL => vec![
            check_item(tr_or(tr, "askconfbq", "Confirm before quitting"), "askconfbq", cfg.general.confirm_on_quit),
            check_item(tr_or(tr, "openMaximized", "Open maximized"), "openMaximized", cfg.general.open_maximized),
            check_item(tr_or(tr, "openFullScreen", "Open full screen"), "openFullScreen", cfg.general.open_fullscreen),
            check_item(tr_or(tr, "useTrayIcon", "Use system tray icon"), "useTrayIcon", cfg.general.tray_icon),
            check_item(tr_or(tr, "useAutoLogin", "Auto login"), "useAutoLogin", cfg.general.auto_login),
            check_item(tr_or(tr, "autolog", "Save conversation logs automatically"), "autolog", cfg.userlog.enabled),
            plain_item(
                tr_fmt_or(tr, "logfolder", &cfg.effective_log_dir().display().to_string(), "Log folder:"),
                "logfolder",
            ),
            plain_item(back_lbl, "back"),
        ],
        MENU_AUDIO => vec![
            plain_item(
                tr_fmt_or(tr, "soundvolume", &(cfg.audio.sound.volume as i32).to_string(), "Sound volume:"),
                "soundvolume",
            ),
            plain_item(
                tr_fmt_or(tr, "sounddevice", &cfg.audio.sound.device, "Sound audio output:"),
                "sounddevice",
            ),
            plain_item(
                tr_fmt_or(tr, "notifvolume", &(cfg.audio.notifications.volume as i32).to_string(), "Notifications volume:"),
                "notifvolume",
            ),
            plain_item(
                tr_fmt_or(tr, "notifdevice", &cfg.audio.notifications.device, "Notifications audio output:"),
                "notifdevice",
            ),
            plain_item(
                tr_fmt_or(tr, "streamsvolume", &(cfg.audio.streams.volume as i32).to_string(), "Music/streams volume:"),
                "streamsvolume",
            ),
            plain_item(
                tr_fmt_or(tr, "streamsdevice", &cfg.audio.streams.device, "Music/streams audio output:"),
                "streamsdevice",
            ),
            check_item(
                tr_or(tr, "duke", "Duck notifications sounds when arcade mode is active"),
                "duke",
                cfg.audio.sound.duck_in_arcade,
            ),
            // client_en.tm "interfaceSounds" is literally "Disable interface sounds" (inverted!).
            check_item(
                tr_or(tr, "interfaceSounds", "Disable interface sounds"),
                "interfaceSounds",
                !cfg.audio.sound.interface_sounds,
            ),
            check_item(
                tr_or(tr, "usedsound", "Use DirectSound instead of WASAPI"),
                "usedsound",
                cfg.audio.use_direct_sound,
            ),
            plain_item(back_lbl, "back"),
        ],
        MENU_INTERFACE => vec![
            plain_item(
                tr_fmt_or(tr, "profile", &cfg.active_profile, "Profile:"),
                "profile",
            ),
            plain_item(tr_or(tr, "channels", "Channels"), "channels"),
            plain_item(tr_or(tr, "views", "Views / buffers"), "views"),
            plain_item(tr_or(tr, "colours", "Colours"), "colours"),
            plain_item(
                tr_fmt_or(tr, "font", &format!("{} {}", iface.font.face, iface.font.size), "Font:"),
                "font",
            ),
            plain_item(
                tr_fmt_or(tr, "visualTheme", &iface.theme, "Visual theme:"),
                "visualTheme",
            ),
            check_item(tr_or(tr, "usetooltips", "Show tooltips"), "usetooltips", cfg.general.tooltips_on),
            plain_item(
                tr_fmt_or(tr, "tooltipdelay", &format!("{:.1}s", cfg.general.tooltip_delay_sec), "Tooltip delay:"),
                "tooltipdelay",
            ),
            check_item(
                tr_or(tr, "usesaytooltips", "Read menu tooltips"),
                "usesaytooltips",
                cfg.general.say_menu_tooltips,
            ),
            plain_item(
                tr_fmt_or(tr, "saytooltipdelay", &format!("{:.1}s", cfg.general.say_tooltip_delay_sec), "Tooltip speech delay:"),
                "saytooltipdelay",
            ),
            check_item(tr_or(tr, "usewebview", "Use embedded web view"), "usewebview", cfg.general.use_webview),
            plain_item(back_lbl, "back"),
        ],
        MENU_SECURITY => vec![
            check_item(tr_or(tr, "secureonly", "Secure connections only (TLS)"), "secureonly", cfg.security.secure_only),
            check_item(tr_or(tr, "rememberpassword2", "Remember password"), "rememberpassword2", cfg.security.remember_password),
            check_item(tr_or(tr, "useAutoLogin", "Auto login"), "useAutoLogin", cfg.general.auto_login),
            plain_item(back_lbl, "back"),
        ],
        MENU_CHANNELS => {
            let mut v = Vec::new();
            for ch in &iface.channels {
                let name = tr_or(tr, &ch.name, &format!("Channel {}", ch.id));
                v.push(plain_item(name, format!("ch:{}", ch.id)));
            }
            v.push(plain_item(back_lbl, "back"));
            v
        }
        MENU_VIEWS => {
            let mut v = Vec::new();
            for (i, vw) in iface.views.iter().enumerate() {
                let name = tr_or(tr, &vw.name, &vw.name);
                v.push(plain_item(name, format!("view:{i}")));
            }
            v.push(plain_item(tr_or(tr, "addview", "Add view"), "addview"));
            v.push(plain_item(back_lbl, "back"));
            v
        }
        MENU_COLOURS => {
            let dark = cfg.effective_theme_is_dark();
            let palette = if dark { &PREDEF_COLORS_DARK } else { &PREDEF_COLORS_LIGHT };
            let mut v = Vec::new();
            for (i, hex) in palette.iter().enumerate() {
                let lbl = format!("{} {} ({hex})", tr_or(tr, "predefcol", "Color"), i + 1);
                let mut it = plain_item(lbl, format!("predefcol:{i}"));
                it.foreground_color = Some((*hex).to_string());
                v.push(it);
            }
            v.push(plain_item(format!("{} ({})", tr_or(tr, "fgcolor", "Text color"), iface.colours.fg_color), "fgcolor"));
            v.push(plain_item(format!("{} ({})", tr_or(tr, "bgcolor", "Background color"), iface.colours.bg_color), "bgcolor"));
            v.push(plain_item(format!("{} ({})", tr_or(tr, "fgselcolor", "Selected text color"), iface.colours.fg_sel_color), "fgselcolor"));
            v.push(plain_item(format!("{} ({})", tr_or(tr, "bgselcolor", "Selected background color"), iface.colours.bg_sel_color), "bgselcolor"));
            v.push(plain_item(format!("{} ({})", tr_or(tr, "grayedcolor", "Disabled text color"), iface.colours.grayed_color), "grayedcolor"));
            v.push(plain_item(tr_or(tr, "resetLightModel", "Reset to light palette"), "resetLightModel"));
            v.push(plain_item(tr_or(tr, "resetDarkModel", "Reset to dark palette"), "resetDarkModel"));
            v.push(plain_item(back_lbl, "back"));
            v
        }
        MENU_JOYPAD => vec![
            plain_item(tr_or(tr, "menujoypad", "Joypad configuration (Linux SDL/evdev)"), "menujoypad"),
            plain_item(back_lbl, "back"),
        ],
        MENU_PROFILES => {
            let mut names: Vec<String> = cfg.profiles.keys().cloned().collect();
            names.sort();
            let mut v = Vec::new();
            for name in names {
                let active = name == cfg.active_profile;
                v.push(check_item(name.clone(), format!("prof:{name}"), active));
            }
            v.push(plain_item(tr_or(tr, "newProfile", "New profile..."), "newProfile"));
            v.push(plain_item(tr_or(tr, "renProfile", "Rename profile..."), "renProfile"));
            v.push(plain_item(tr_or(tr, "delProfile", "Delete profile"), "delProfile"));
            v.push(plain_item(back_lbl, "back"));
            v
        }
        MENU_AUDIO_DEV_SOUND | MENU_AUDIO_DEV_NOTIF | MENU_AUDIO_DEV_STREAMS => {
            let current = match positive_id {
                MENU_AUDIO_DEV_SOUND => &cfg.audio.sound.device,
                MENU_AUDIO_DEV_NOTIF => &cfg.audio.notifications.device,
                _ => &cfg.audio.streams.device,
            };
            let mut v: Vec<MenuItem> = audio_devices
                .iter()
                .map(|d| check_item(d.clone(), format!("dev:{positive_id}:{d}"), d == current))
                .collect();
            v.push(plain_item(back_lbl, "back"));
            v
        }
        MENU_SPEECH => vec![
            check_item("Speech enabled", "sp_enabled", cfg.speech.enabled),
            check_item("Braille output", "sp_braille", cfg.speech.braille),
            plain_item(format!("Volume:\t{}%", cfg.speech.volume as i32), "sp_volume"),
            plain_item(format!("Rate:\t{}%", cfg.speech.rate as i32), "sp_rate"),
            plain_item(format!("Pitch:\t{}%", cfg.speech.pitch as i32), "sp_pitch"),
            plain_item(format!("Engine:\t{}", cfg.speech.engine), "sp_engine"),
            plain_item(format!("Output mode:\t{}", cfg.speech.output_mode), "sp_outmode"),
            check_item("Speak menu moves via Prism", "sp_menuprism", cfg.speech.speak_menus_via_prism),
            plain_item(back_lbl, "back"),
        ],
        MENU_ENHANCEMENTS => vec![
            check_item("Main menu (Create/Join) on top at login", "enh_mainmenu", cfg.general.prefer_main_menu_on_login),
            check_item("Check for updates on startup", "enh_auto_update", cfg.general.auto_check_updates),
            plain_item("Check for client updates", "enh_check_update"),
            check_item("Play connecting sound", "enh_conn_ing", cfg.audio.play_connecting_sound),
            check_item("Play connected sound", "enh_conn_ed", cfg.audio.play_connected_sound),
            check_item("Play disconnect sound", "enh_disconn", cfg.audio.play_disconnect_sound),
            plain_item("Switch menu stack (Alt+Shift+M)", "enh_stack"),
            plain_item("Search History / Menu (Ctrl+F)", "enh_search"),
            plain_item("Jump to next unread view (Alt+U)", "enh_unread"),
            plain_item("Reconnect (Ctrl+R)", "enh_reconnect"),
            plain_item("View debug log", "enh_debuglog"),
            plain_item("Copy last error", "enh_copyerr"),
            plain_item(back_lbl, "back"),
        ],
        MENU_LANGUAGE => {
            let mut v: Vec<MenuItem> = crate::i18n::SUPPORTED_LANGS
                .iter()
                .map(|&(code, name)| check_item(format!("{name} ({code})"), format!("lang:{code}"), tr.lang == code))
                .collect();
            v.push(plain_item(back_lbl, "back"));
            v
        }
        id if (MENU_VIEW_BASE..MENU_CHANNEL_BASE).contains(&id) => {
            let view_idx = (id - MENU_VIEW_BASE) as usize;
            let view = iface.views.get(view_idx)?;
            let mut v = vec![plain_item(
                format!("{}:\t{}", tr_or(tr, "viewname", "View name"), tr_or(tr, &view.name, &view.name)),
                format!("vrename:{view_idx}"),
            )];
            for ch in &iface.channels {
                let ch_name = tr_or(tr, &ch.name, &format!("Channel {}", ch.id));
                let on = view.channels.get(&ch.id).copied().unwrap_or(ch.show) != 0;
                v.push(check_item(ch_name, format!("vch:{view_idx}:{}", ch.id), on));
            }
            v.push(check_item(
                tr_or(tr, "vPrivateCursor", "Private cursor"),
                format!("vpriv:{view_idx}"),
                view.private_cursor,
            ));
            v.push(check_item(
                tr_or(tr, "vSayPos", "Announce position"),
                format!("vsaypos:{view_idx}"),
                view.say_position,
            ));
            v.push(plain_item(back_lbl, "back"));
            v
        }
        id if (MENU_CHANNEL_BASE..MENU_CHANNEL_BASE + 32).contains(&id) => {
            let ch_idx = (id - MENU_CHANNEL_BASE) as usize;
            let ch = iface.channels.get(ch_idx)?;
            let speak_modes = ["Never", "Active only", "Inactive only", "Always"];
            let sp_lbl = speak_modes.get((ch.speak_mode as usize).min(3)).unwrap_or(&"Always");
            let snd_lbl = speak_modes.get((ch.sndplay_mode as usize).min(3)).unwrap_or(&"Always");
            let stype_lbl = if ch.sound_type == "notification" {
                "Notification"
            } else {
                "Normal"
            };
            vec![
                plain_item(format!("{}:\t{sp_lbl}", tr_or(tr, "speak", "Speak")), format!("c_speak:{ch_idx}")),
                plain_item(format!("{}:\t{snd_lbl}", tr_or(tr, "sndplay", "Play sound")), format!("c_sndplay:{ch_idx}")),
                plain_item(format!("{}:\t{stype_lbl}", tr_or(tr, "playsndtype", "Sound bus")), format!("c_sndtype:{ch_idx}")),
                check_item(tr_or(tr, "chnolog", "Exclude from log"), format!("c_nolog:{ch_idx}"), ch.no_log),
                check_item(tr_or(tr, "bold", "Bold"), format!("c_bold:{ch_idx}"), ch.bold),
                check_item(tr_or(tr, "italic", "Italic"), format!("c_italic:{ch_idx}"), ch.italic),
                check_item(tr_or(tr, "strikeout", "Strikeout"), format!("c_strike:{ch_idx}"), ch.strikeout),
                check_item(tr_or(tr, "nobraille", "Disable braille"), format!("c_nobraille:{ch_idx}"), ch.no_braille),
                check_item(tr_or(tr, "noarcade", "Mute in arcade games"), format!("c_noarcade:{ch_idx}"), ch.no_arcade),
                check_item(tr_or(tr, "showtimestamp", "Show timestamp"), format!("c_ts:{ch_idx}"), ch.show_timestamp),
                check_item(tr_or(tr, "useWinNotif", "Desktop notification"), format!("c_notif:{ch_idx}"), ch.desktop_notif),
                plain_item(format!("{}:\t{}", tr_or(tr, "textcolor", "Text color"), ch.text_color), format!("c_color:{ch_idx}")),
                plain_item(back_lbl, "back"),
            ]
        }
        MENU_OFFLINE => vec![
            plain_item(tr_or(tr, "connection", "Connect"), "connect"),
            plain_item(tr_or(tr, "genOpt", "General options"), "open:1013"),
            plain_item(tr_or(tr, "audioOpt", "Audio options"), "open:1014"),
            plain_item(tr_or(tr, "interfaceOpt", "Interface & reading options"), "open:1015"),
            plain_item(tr_or(tr, "secuOpt", "Security options"), "open:1016"),
            plain_item("Speech & braille (Prism)", "open:1055"),
            plain_item("Client enhancements", "open:1060"),
            plain_item("Language", "open:1056"),
            plain_item(tr_or(tr, "saveHistory", "Save history..."), "save_history"),
            plain_item(tr_or(tr, "saveView", "Save view..."), "save_view"),
            plain_item(tr_or(tr, "copyView", "Copy view"), "copy_view"),
            plain_item(tr_or(tr, "clearHistory", "Clear history"), "clear_history"),
            plain_item(tr_or(tr, "about", "About"), "about"),
            plain_item(tr_or(tr, "tbmClose", "Quit"), "quit"),
        ],
        MENU_ROOT_LOCAL => vec![
            plain_item(tr_or(tr, "genOpt", "General options"), "open:1013"),
            plain_item(tr_or(tr, "audioOpt", "Audio options"), "open:1014"),
            plain_item(tr_or(tr, "interfaceOpt", "Interface & reading options"), "open:1015"),
            plain_item(tr_or(tr, "secuOpt", "Security options"), "open:1016"),
            plain_item("Speech & braille (Prism)", "open:1055"),
            plain_item("Client enhancements", "open:1060"),
            plain_item("Language", "open:1056"),
            plain_item(tr_or(tr, "saveHistory", "Save history..."), "save_history"),
            plain_item(tr_or(tr, "saveView", "Save view..."), "save_view"),
            plain_item(tr_or(tr, "copyView", "Copy view"), "copy_view"),
            plain_item(tr_or(tr, "clearHistory", "Clear history"), "clear_history"),
            plain_item("Send history report", "history_report"),
            plain_item(tr_or(tr, "about", "About"), "about"),
            plain_item("Disconnect", "disconnect"),
            plain_item(back_lbl, "back"),
        ],
        _ => return None,
    };
    Some(MenuModel::from_local(-positive_id, LOCAL_MENU_FLAGS, items, 0))
}

impl AppState {
    /// Push or refresh a local menu on the menu stack (`-positive_id`).
    pub fn push_local_menu(self: &Rc<Self>, positive_id: i32) {
        let model_opt = {
            let cfg = self.config.borrow();
            let tr = self.tr.borrow();
            let devs = self.audio.devices();
            build_local_menu_model(positive_id, &cfg, &tr, &devs)
        };
        let Some(mut model) = model_opt else {
            return;
        };
        let neg_id = model.id;
        {
            let mut stack = self.menu_stack.borrow_mut();
            if let Some(pos) = stack.iter().position(|m| m.id == neg_id) {
                let prev_sel = stack[pos].selected;
                model.selected = prev_sel.min(model.items.len().saturating_sub(1));
                stack[pos] = model;
                if pos + 1 != stack.len() {
                    let m = stack.remove(pos);
                    stack.push(m);
                }
            } else {
                stack.push(model);
                self.typeahead.borrow_mut().clear();
                self.audio.play_ui("menuopen");
            }
        }
        self.render_menu();
        self.focus_menu_selected();
        self.announce_selected_menu_item(false);
    }

    /// Rebuild a local menu in place on the stack, preserving selection index.
    pub fn refresh_top_local_menu(self: &Rc<Self>) {
        let top_id = self.menu_stack.borrow().last().map(|m| m.id).unwrap_or(0);
        if top_id >= 0 {
            return;
        }
        let pos_id = -top_id;
        let model_opt = {
            let cfg = self.config.borrow();
            let tr = self.tr.borrow();
            let devs = self.audio.devices();
            build_local_menu_model(pos_id, &cfg, &tr, &devs)
        };
        if let Some(mut fresh) = model_opt {
            let mut stack = self.menu_stack.borrow_mut();
            if let Some(last) = stack.last_mut() {
                if last.id == top_id {
                    fresh.selected = last.selected.min(fresh.items.len().saturating_sub(1));
                    *last = fresh;
                }
            }
        }
        self.render_menu();
    }

    /// Handle Left/Right/Delete/Up/Down inline adjustments inside local settings menus (`FUN_140027700`).
    /// Returns `true` if handled.
    pub fn handle_local_menu_key(
        self: &Rc<Self>,
        menu_id: i32,
        row_idx: usize,
        key: crate::keymap::LogicalKey,
        mods: crate::keymap::Modifiers,
    ) -> bool {
        use crate::keymap::LogicalKey;
        let pos_id = -menu_id;

        // Audio menu (1014): Left/Right adjust bus volume by ±1% (`FUN_1400106b0`!).
        if pos_id == MENU_AUDIO && mods.is_empty() && matches!(key, LogicalKey::Left | LogicalKey::Right) {
            let delta = if key == LogicalKey::Right { 1.0 } else { -1.0 };
            let bus = match row_idx {
                0 | 1 => Some(AudioBus::Sound),
                2 | 3 => Some(AudioBus::Notification),
                4 | 5 => Some(AudioBus::Stream),
                _ => None,
            };
            if let Some(b) = bus {
                self.active_vol_bus.set(match b {
                    AudioBus::Sound => 0,
                    AudioBus::Notification => 1,
                    AudioBus::Stream => 2,
                });
                self.adjust_bus_volume(b, delta);
                self.refresh_top_local_menu();
                return true;
            }
        }

        // Interface menu (1015): Left/Right adjust tooltip delays by ±0.1s.
        if pos_id == MENU_INTERFACE && mods.is_empty() && matches!(key, LogicalKey::Left | LogicalKey::Right) {
            let step = if key == LogicalKey::Right { 0.1 } else { -0.1 };
            let updated_msg = match row_idx {
                7 => {
                    let mut cfg = self.config.borrow_mut();
                    cfg.general.tooltip_delay_sec =
                        ((cfg.general.tooltip_delay_sec + step) * 10.0).round() / 10.0;
                    cfg.general.tooltip_delay_sec = cfg.general.tooltip_delay_sec.clamp(0.1, 10.0);
                    let v = cfg.general.tooltip_delay_sec;
                    let _ = cfg.save();
                    Some(format!("{v:.1}s"))
                }
                9 => {
                    let mut cfg = self.config.borrow_mut();
                    cfg.general.say_tooltip_delay_sec =
                        ((cfg.general.say_tooltip_delay_sec + step) * 10.0).round() / 10.0;
                    cfg.general.say_tooltip_delay_sec =
                        cfg.general.say_tooltip_delay_sec.clamp(0.1, 10.0);
                    let v = cfg.general.say_tooltip_delay_sec;
                    let _ = cfg.save();
                    Some(format!("{v:.1}s"))
                }
                _ => None,
            };
            if let Some(msg) = updated_msg {
                self.refresh_top_local_menu();
                self.announce(&msg, true, true);
                return true;
            }
        }

        // Speech menu (1055): Left/Right adjust volume/rate/pitch by ±5%.
        if pos_id == MENU_SPEECH && mods.is_empty() && matches!(key, LogicalKey::Left | LogicalKey::Right) {
            let step = if key == LogicalKey::Right { 5.0 } else { -5.0 };
            let updated = {
                let mut cfg = self.config.borrow_mut();
                let res = match row_idx {
                    2 => {
                        cfg.speech.volume = (cfg.speech.volume + step).clamp(0.0, 100.0);
                        Some(format!("{}%", cfg.speech.volume as i32))
                    }
                    3 => {
                        cfg.speech.rate = (cfg.speech.rate + step).clamp(0.0, 100.0);
                        Some(format!("{}%", cfg.speech.rate as i32))
                    }
                    4 => {
                        cfg.speech.pitch = (cfg.speech.pitch + step).clamp(0.0, 100.0);
                        Some(format!("{}%", cfg.speech.pitch as i32))
                    }
                    _ => None,
                };
                if res.is_some() {
                    let _ = cfg.save();
                    self.apply_speech_config(&cfg);
                }
                res
            };
            if let Some(msg) = updated {
                self.refresh_top_local_menu();
                self.announce(&msg, true, true);
                return true;
            }
        }

        // Views menu (1018): Delete removes view >= 1 with confirmation; Ctrl/Shift+Up/Down reorders!
        if pos_id == MENU_VIEWS {
            let view_count = self.config.borrow().active_interface().views.len();
            if row_idx < view_count {
                if mods.is_empty() && key == LogicalKey::Delete && row_idx >= 1 {
                    let s = self.clone();
                    let msg = self.tr.borrow().get_plain("nodelview2");
                    let v = json!({
                        "title": msg,
                        "message": msg,
                        "flags": 0x0A,
                    });
                    show_message_box(
                        &self.window,
                        &v,
                        self.dialog_speech(),
                        Rc::new(move |res| {
                            if res == 2 {
                                {
                                    let mut cfg = s.config.borrow_mut();
                                    let views = &mut cfg.active_interface_mut().views;
                                    if row_idx >= 1 && row_idx < views.len() {
                                        views.remove(row_idx);
                                    }
                                    let _ = cfg.save();
                                    s.history.borrow_mut().sync_config(&cfg);
                                }
                                s.refresh_top_local_menu();
                                s.render_history();
                            }
                        }),
                    );
                    return true;
                }
                if (mods.ctrl || mods.shift) && !mods.alt {
                    if key == LogicalKey::Up && row_idx >= 2 {
                        {
                            let mut cfg = self.config.borrow_mut();
                            cfg.active_interface_mut().views.swap(row_idx, row_idx - 1);
                            let _ = cfg.save();
                            self.history.borrow_mut().sync_config(&cfg);
                        }
                        if let Some(last) = self.menu_stack.borrow_mut().last_mut() {
                            last.selected = row_idx - 1;
                        }
                        self.refresh_top_local_menu();
                        self.render_history();
                        self.announce_selected_menu_item(true);
                        return true;
                    }
                    if key == LogicalKey::Down && row_idx >= 1 && row_idx + 1 < view_count {
                        {
                            let mut cfg = self.config.borrow_mut();
                            cfg.active_interface_mut().views.swap(row_idx, row_idx + 1);
                            let _ = cfg.save();
                            self.history.borrow_mut().sync_config(&cfg);
                        }
                        if let Some(last) = self.menu_stack.borrow_mut().last_mut() {
                            last.selected = row_idx + 1;
                        }
                        self.refresh_top_local_menu();
                        self.render_history();
                        self.announce_selected_menu_item(true);
                        return true;
                    }
                }
            }
        }

        false
    }

    pub fn apply_speech_config(&self, cfg: &Config) {
        self.speech.apply_settings(crate::speech::SpeechSettings {
            engine: cfg.speech.engine.clone(),
            voice: cfg.speech.voice.clone(),
            volume: cfg.speech.volume,
            rate: cfg.speech.rate,
            pitch: cfg.speech.pitch,
            braille_enabled: cfg.speech.braille,
        });
    }

    /// Dispatch activation of any local menu item (`FUN_140024a70`).
    pub fn handle_local_menu_choice(self: &Rc<Self>, choice: &str) {
        if let Some(id_str) = choice.strip_prefix("open:") {
            if let Ok(id) = id_str.parse::<i32>() {
                self.push_local_menu(id);
            }
            return;
        }
        if let Some(ch_str) = choice.strip_prefix("ch:") {
            if let Ok(ch_idx) = ch_str.parse::<i32>() {
                self.push_local_menu(MENU_CHANNEL_BASE + ch_idx);
            }
            return;
        }
        if let Some(v_str) = choice.strip_prefix("view:") {
            if let Ok(v_idx) = v_str.parse::<i32>() {
                self.push_local_menu(MENU_VIEW_BASE + v_idx);
            }
            return;
        }
        if let Some(rest) = choice.strip_prefix("dev:") {
            let mut parts = rest.splitn(2, ':');
            if let (Some(id_s), Some(dev)) = (parts.next(), parts.next()) {
                let Ok(id) = id_s.parse::<i32>() else { return };
                let aud = {
                    let mut cfg = self.config.borrow_mut();
                    match id {
                        MENU_AUDIO_DEV_SOUND => cfg.audio.sound.device = dev.to_string(),
                        MENU_AUDIO_DEV_NOTIF => cfg.audio.notifications.device = dev.to_string(),
                        _ => cfg.audio.streams.device = dev.to_string(),
                    }
                    let _ = cfg.save();
                    cfg.audio.clone()
                };
                self.audio.update_config(aud);
                self.pop_top_menu();
                self.refresh_top_local_menu();
            }
            return;
        }
        if let Some(name) = choice.strip_prefix("prof:") {
            {
                let mut cfg = self.config.borrow_mut();
                if cfg.profiles.contains_key(name) {
                    cfg.active_profile = name.to_string();
                    let _ = cfg.save();
                    self.history.borrow_mut().sync_config(&cfg);
                }
            }
            self.apply_theme_and_css();
            self.render_history();
            self.refresh_top_local_menu();
            self.announce(name, true, true);
            return;
        }
        if let Some(code) = choice.strip_prefix("lang:") {
            self.tr.borrow_mut().reload(&self.assets.primary_dir(), code);
            {
                let mut cfg = self.config.borrow_mut();
                cfg.general.locale = code.to_string();
                let _ = cfg.save();
            }
            self.update_title(None);
            self.render_history();
            self.refresh_top_local_menu();
            return;
        }
        if let Some(idx_s) = choice.strip_prefix("predefcol:") {
            let Ok(idx) = idx_s.parse::<usize>() else { return };
            let dark = self.config.borrow().effective_theme_is_dark();
            let cur = if dark { PREDEF_COLORS_DARK[idx] } else { PREDEF_COLORS_LIGHT[idx] };
            self.prompt_hex_color("Color (e.g. #ff0000)", cur, Rc::new(move |s, _hex| {
                s.push_system_message("Per-index palette colors are applied dynamically from the active theme.");
            }));
            return;
        }
        if let Some(rest) = choice.strip_prefix("vch:") {
            let mut p = rest.split(':');
            if let (Some(vi), Some(ci)) = (p.next().and_then(|s| s.parse::<usize>().ok()), p.next().and_then(|s| s.parse::<usize>().ok())) {
                {
                    let mut cfg = self.config.borrow_mut();
                    let iface = cfg.active_interface_mut();
                    if let Some(vw) = iface.views.get_mut(vi) {
                        let cur = vw.channels.get(&ci).copied().unwrap_or(3);
                        vw.channels.insert(ci, if cur == 0 { 3 } else { 0 });
                    }
                    let _ = cfg.save();
                    self.history.borrow_mut().sync_config(&cfg);
                }
                self.render_history();
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(false);
            }
            return;
        }
        if let Some(vi) = choice.strip_prefix("vrename:").and_then(|s| s.parse::<usize>().ok()) {
            let cur = self.config.borrow().active_interface().views.get(vi).map(|v| v.name.clone()).unwrap_or_default();
            let s = self.clone();
            let v = json!({ "title": "Rename view", "message": "View name:", "value": cur });
            show_prompt_dialog(&self.window, &v, self.dialog_speech(), Rc::new(move |res| {
                if let Some(name) = res.filter(|n| !n.trim().is_empty()) {
                    {
                        let mut cfg = s.config.borrow_mut();
                        if let Some(vw) = cfg.active_interface_mut().views.get_mut(vi) {
                            vw.name = name.trim().to_string();
                        }
                        let _ = cfg.save();
                        s.history.borrow_mut().sync_config(&cfg);
                    }
                    s.render_history();
                    s.refresh_top_local_menu();
                }
            }));
            return;
        }
        if let Some(vi) = choice.strip_prefix("vpriv:").and_then(|s| s.parse::<usize>().ok()) {
            {
                let mut cfg = self.config.borrow_mut();
                if let Some(vw) = cfg.active_interface_mut().views.get_mut(vi) {
                    vw.private_cursor = !vw.private_cursor;
                }
                let _ = cfg.save();
                self.history.borrow_mut().sync_config(&cfg);
            }
            self.refresh_top_local_menu();
            self.announce_selected_menu_item(false);
            return;
        }
        if let Some(vi) = choice.strip_prefix("vsaypos:").and_then(|s| s.parse::<usize>().ok()) {
            {
                let mut cfg = self.config.borrow_mut();
                if let Some(vw) = cfg.active_interface_mut().views.get_mut(vi) {
                    vw.say_position = !vw.say_position;
                }
                let _ = cfg.save();
                self.history.borrow_mut().sync_config(&cfg);
            }
            self.refresh_top_local_menu();
            self.announce_selected_menu_item(false);
            return;
        }
        if let Some(ch_res) = self.handle_channel_choice(choice) {
            if ch_res {
                return;
            }
        }

        match choice {
            // --- General (1013) ---
            "askconfbq" => self.toggle_cfg(|c| c.general.confirm_on_quit = !c.general.confirm_on_quit),
            "openMaximized" => self.toggle_cfg(|c| c.general.open_maximized = !c.general.open_maximized),
            "openFullScreen" => self.toggle_cfg(|c| c.general.open_fullscreen = !c.general.open_fullscreen),
            "useTrayIcon" => self.toggle_cfg(|c| c.general.tray_icon = !c.general.tray_icon),
            "useAutoLogin" => self.toggle_cfg(|c| c.general.auto_login = !c.general.auto_login),
            "autolog" => {
                self.toggle_cfg(|c| c.userlog.enabled = !c.userlog.enabled);
                self.history.borrow_mut().sync_config(&self.config.borrow());
            }
            "logfolder" => {
                let s = self.clone();
                let dlg = gtk4::FileDialog::builder().title("Select log folder").build();
                dlg.select_folder(Some(&self.window), gtk4::gio::Cancellable::NONE, move |res| {
                    if let Ok(folder) = res {
                        if let Some(p) = folder.path() {
                            let mut cfg = s.config.borrow_mut();
                            cfg.userlog.dir = p.to_string_lossy().to_string();
                            let _ = cfg.save();
                            s.history.borrow_mut().sync_config(&cfg);
                            drop(cfg);
                            s.refresh_top_local_menu();
                        }
                    }
                });
            }

            // --- Audio (1014) ---
            "soundvolume" => self.adjust_bus_volume(AudioBus::Sound, 5.0),
            "notifvolume" => self.adjust_bus_volume(AudioBus::Notification, 5.0),
            "streamsvolume" => self.adjust_bus_volume(AudioBus::Stream, 5.0),
            "sounddevice" => self.push_local_menu(MENU_AUDIO_DEV_SOUND),
            "notifdevice" => self.push_local_menu(MENU_AUDIO_DEV_NOTIF),
            "streamsdevice" => self.push_local_menu(MENU_AUDIO_DEV_STREAMS),
            "duke" => {
                let aud = {
                    let mut cfg = self.config.borrow_mut();
                    let next = !cfg.audio.sound.duck_in_arcade;
                    cfg.audio.sound.duck_in_arcade = next;
                    cfg.audio.notifications.duck_in_arcade = next;
                    cfg.audio.streams.duck_in_arcade = next;
                    let _ = cfg.save();
                    cfg.audio.clone()
                };
                self.audio.update_config(aud);
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(false);
            }
            "interfaceSounds" => {
                let aud = {
                    let mut cfg = self.config.borrow_mut();
                    cfg.audio.sound.interface_sounds = !cfg.audio.sound.interface_sounds;
                    let _ = cfg.save();
                    cfg.audio.clone()
                };
                self.audio.update_config(aud);
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(false);
            }
            "usedsound" => self.toggle_cfg(|c| c.audio.use_direct_sound = !c.audio.use_direct_sound),

            // --- Interface (1015) ---
            "profile" => self.push_local_menu(MENU_PROFILES),
            "channels" => self.push_local_menu(MENU_CHANNELS),
            "views" => self.push_local_menu(MENU_VIEWS),
            "colours" => self.push_local_menu(MENU_COLOURS),
            "font" => {
                let s = self.clone();
                let dlg = gtk4::FontDialog::new();
                let desc = {
                    let cfg = self.config.borrow();
                    let f = &cfg.active_interface().font;
                    gtk4::pango::FontDescription::from_string(&format!("{} {}", f.face, f.size.max(8)))
                };
                dlg.choose_font(Some(&self.window), Some(&desc), gtk4::gio::Cancellable::NONE, move |res| {
                    if let Ok(fd) = res {
                        let face = fd.family().map(|g| g.to_string()).unwrap_or_else(|| "Sans".into());
                        let size = (fd.size() / gtk4::pango::SCALE).max(8) as u32;
                        {
                            let mut cfg = s.config.borrow_mut();
                            let iface = cfg.active_interface_mut();
                            iface.font.face = face;
                            iface.font.size = size;
                            let _ = cfg.save();
                        }
                        s.apply_theme_and_css();
                        s.refresh_top_local_menu();
                    }
                });
            }
            "visualTheme" => {
                {
                    let mut cfg = self.config.borrow_mut();
                    let next = match cfg.active_interface().theme.as_str() {
                        "auto" => "light",
                        "light" => "dark",
                        _ => "auto",
                    };
                    let iface = cfg.active_interface_mut();
                    iface.theme = next.to_string();
                    iface.colours = if next == "dark" { ColorScheme::dark() } else { ColorScheme::light() };
                    let _ = cfg.save();
                }
                self.apply_theme_and_css();
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(false);
            }
            "usetooltips" => self.toggle_cfg(|c| c.general.tooltips_on = !c.general.tooltips_on),
            "tooltipdelay" => {
                self.toggle_cfg(|c| {
                    let next = c.general.tooltip_delay_sec + 0.1;
                    c.general.tooltip_delay_sec = if next > 5.0 { 0.2 } else { (next * 10.0).round() / 10.0 };
                });
            }
            "usesaytooltips" => self.toggle_cfg(|c| c.general.say_menu_tooltips = !c.general.say_menu_tooltips),
            "saytooltipdelay" => {
                self.toggle_cfg(|c| {
                    let next = c.general.say_tooltip_delay_sec + 0.1;
                    c.general.say_tooltip_delay_sec = if next > 5.0 { 0.2 } else { (next * 10.0).round() / 10.0 };
                });
            }
            "usewebview" => self.toggle_cfg(|c| c.general.use_webview = !c.general.use_webview),

            // --- Security (1016) ---
            "secureonly" => self.toggle_cfg(|c| c.security.secure_only = !c.security.secure_only),
            "rememberpassword2" => self.toggle_cfg(|c| {
                c.security.remember_password = !c.security.remember_password;
                if !c.security.remember_password {
                    c.password.clear();
                }
            }),

            // --- Views (1018) ---
            "addview" => {
                let s = self.clone();
                let v = json!({ "title": "Add view", "message": "View name:", "value": "Custom" });
                show_prompt_dialog(&self.window, &v, self.dialog_speech(), Rc::new(move |res| {
                    if let Some(name) = res.filter(|n| !n.trim().is_empty()) {
                        {
                            let mut cfg = s.config.borrow_mut();
                            let iface = cfg.active_interface_mut();
                            let idx = iface.views.len();
                            let mut chs = HashMap::new();
                            for c in 0..10 {
                                chs.insert(c, 3);
                            }
                            iface.views.push(ViewConfig {
                                id: format!("$custom{idx}"),
                                name: name.trim().to_string(),
                                channels: chs,
                                ..Default::default()
                            });
                            let _ = cfg.save();
                            s.history.borrow_mut().sync_config(&cfg);
                        }
                        s.render_history();
                        s.refresh_top_local_menu();
                    }
                }));
            }

            // --- Colours (1019) ---
            "fgcolor" => {
                let cur = self.config.borrow().active_interface().colours.fg_color.clone();
                self.prompt_hex_color("Text color (#RRGGBB)", &cur, Rc::new(|s, hex| {
                    s.config.borrow_mut().active_interface_mut().colours.fg_color = hex;
                    let _ = s.config.borrow().save();
                    s.apply_theme_and_css();
                    s.refresh_top_local_menu();
                }));
            }
            "bgcolor" => {
                let cur = self.config.borrow().active_interface().colours.bg_color.clone();
                self.prompt_hex_color("Background color (#RRGGBB)", &cur, Rc::new(|s, hex| {
                    s.config.borrow_mut().active_interface_mut().colours.bg_color = hex;
                    let _ = s.config.borrow().save();
                    s.apply_theme_and_css();
                    s.refresh_top_local_menu();
                }));
            }
            "fgselcolor" => {
                let cur = self.config.borrow().active_interface().colours.fg_sel_color.clone();
                self.prompt_hex_color("Selected text color (#RRGGBB)", &cur, Rc::new(|s, hex| {
                    s.config.borrow_mut().active_interface_mut().colours.fg_sel_color = hex;
                    let _ = s.config.borrow().save();
                    s.apply_theme_and_css();
                    s.refresh_top_local_menu();
                }));
            }
            "bgselcolor" => {
                let cur = self.config.borrow().active_interface().colours.bg_sel_color.clone();
                self.prompt_hex_color("Selected background color (#RRGGBB)", &cur, Rc::new(|s, hex| {
                    s.config.borrow_mut().active_interface_mut().colours.bg_sel_color = hex;
                    let _ = s.config.borrow().save();
                    s.apply_theme_and_css();
                    s.refresh_top_local_menu();
                }));
            }
            "grayedcolor" => {
                let cur = self.config.borrow().active_interface().colours.grayed_color.clone();
                self.prompt_hex_color("Disabled text color (#RRGGBB)", &cur, Rc::new(|s, hex| {
                    s.config.borrow_mut().active_interface_mut().colours.grayed_color = hex;
                    let _ = s.config.borrow().save();
                    s.apply_theme_and_css();
                    s.refresh_top_local_menu();
                }));
            }
            "resetLightModel" => {
                {
                    let mut cfg = self.config.borrow_mut();
                    let iface = cfg.active_interface_mut();
                    iface.theme = "light".into();
                    iface.colours = ColorScheme::light();
                    for (i, ch) in iface.channels.iter_mut().enumerate() {
                        if let Some(hex) = CHANNEL_COLORS_LIGHT.get(i) {
                            ch.text_color = (*hex).to_string();
                        }
                    }
                    let _ = cfg.save();
                    self.history.borrow_mut().sync_config(&cfg);
                }
                self.apply_theme_and_css();
                self.render_history();
                self.refresh_top_local_menu();
            }
            "resetDarkModel" => {
                {
                    let mut cfg = self.config.borrow_mut();
                    let iface = cfg.active_interface_mut();
                    iface.theme = "dark".into();
                    iface.colours = ColorScheme::dark();
                    for (i, ch) in iface.channels.iter_mut().enumerate() {
                        if let Some(hex) = crate::config::CHANNEL_COLORS_DARK.get(i) {
                            ch.text_color = (*hex).to_string();
                        }
                    }
                    let _ = cfg.save();
                    self.history.borrow_mut().sync_config(&cfg);
                }
                self.apply_theme_and_css();
                self.render_history();
                self.refresh_top_local_menu();
            }

            // --- Profiles ---
            "newProfile" => {
                let s = self.clone();
                let v = json!({ "title": "New profile", "message": "Profile name:", "value": "" });
                show_prompt_dialog(&self.window, &v, self.dialog_speech(), Rc::new(move |res| {
                    if let Some(name) = res.filter(|n| !n.trim().is_empty()) {
                        let clean = name.trim().to_string();
                        let mut cfg = s.config.borrow_mut();
                        let base: InterfaceConfig = cfg.active_interface().clone();
                        cfg.profiles.insert(clean.clone(), base);
                        cfg.active_profile = clean;
                        let _ = cfg.save();
                        drop(cfg);
                        s.refresh_top_local_menu();
                    }
                }));
            }
            "renProfile" => {
                let cur = self.config.borrow().active_profile.clone();
                let s = self.clone();
                let v = json!({ "title": "Rename profile", "message": "New name:", "value": cur });
                show_prompt_dialog(&self.window, &v, self.dialog_speech(), Rc::new(move |res| {
                    if let Some(name) = res.filter(|n| !n.trim().is_empty()) {
                        let clean = name.trim().to_string();
                        let mut cfg = s.config.borrow_mut();
                        let old = cfg.active_profile.clone();
                        if old != clean {
                            if let Some(p) = cfg.profiles.remove(&old) {
                                cfg.profiles.insert(clean.clone(), p);
                                cfg.active_profile = clean;
                                let _ = cfg.save();
                            }
                        }
                        drop(cfg);
                        s.refresh_top_local_menu();
                    }
                }));
            }
            "delProfile" => {
                let mut cfg = self.config.borrow_mut();
                if cfg.profiles.len() > 1 {
                    let old = cfg.active_profile.clone();
                    cfg.profiles.remove(&old);
                    cfg.active_profile = cfg.profiles.keys().next().cloned().unwrap_or_else(|| "default".into());
                    let _ = cfg.save();
                    drop(cfg);
                    self.refresh_top_local_menu();
                } else {
                    drop(cfg);
                    self.audio.play_ui("menudisabled");
                }
            }

            // --- Speech (1055) ---
            "sp_enabled" => self.toggle_cfg(|c| c.speech.enabled = !c.speech.enabled),
            "sp_braille" => {
                self.toggle_cfg(|c| c.speech.braille = !c.speech.braille);
                self.apply_speech_config(&self.config.borrow());
            }
            "sp_volume" => {
                self.toggle_cfg(|c| c.speech.volume = if c.speech.volume >= 100.0 { 10.0 } else { (c.speech.volume + 10.0).min(100.0) });
                self.apply_speech_config(&self.config.borrow());
            }
            "sp_rate" => {
                self.toggle_cfg(|c| c.speech.rate = if c.speech.rate >= 100.0 { 10.0 } else { (c.speech.rate + 10.0).min(100.0) });
                self.apply_speech_config(&self.config.borrow());
            }
            "sp_pitch" => {
                self.toggle_cfg(|c| c.speech.pitch = if c.speech.pitch >= 100.0 { 10.0 } else { (c.speech.pitch + 10.0).min(100.0) });
                self.apply_speech_config(&self.config.borrow());
            }
            "sp_engine" => {
                self.toggle_cfg(|c| {
                    c.speech.engine = match c.speech.engine.as_str() {
                        "auto" => "speech-dispatcher",
                        "speech-dispatcher" => "orca",
                        "orca" => "none",
                        _ => "auto",
                    }
                    .to_string();
                });
                self.apply_speech_config(&self.config.borrow());
            }
            "sp_outmode" => {
                self.toggle_cfg(|c| {
                    c.speech.output_mode = match c.speech.output_mode.as_str() {
                        "auto" => "prism",
                        "prism" => "atspi",
                        "atspi" => "both",
                        _ => "auto",
                    }
                    .to_string();
                });
            }
            "sp_menuprism" => {
                self.toggle_cfg(|c| c.speech.speak_menus_via_prism = !c.speech.speak_menus_via_prism);
            }

            // --- Client enhancements (1060) ---
            "enh_mainmenu" => {
                self.toggle_cfg(|c| c.general.prefer_main_menu_on_login = !c.general.prefer_main_menu_on_login);
            }
            "enh_auto_update" => {
                self.toggle_cfg(|c| c.general.auto_check_updates = !c.general.auto_check_updates);
            }
            "enh_check_update" => {
                self.check_for_updates(false);
            }
            "enh_conn_ing" => {
                self.toggle_cfg(|c| c.audio.play_connecting_sound = !c.audio.play_connecting_sound);
            }
            "enh_conn_ed" => {
                self.toggle_cfg(|c| c.audio.play_connected_sound = !c.audio.play_connected_sound);
            }
            "enh_disconn" => {
                self.toggle_cfg(|c| c.audio.play_disconnect_sound = !c.audio.play_disconnect_sound);
            }
            "enh_stack" => {
                self.pop_top_menu();
                self.open_menu_stack_switcher();
            }
            "enh_search" => {
                self.pop_top_menu();
                self.prompt_pane_search();
            }
            "enh_unread" => {
                self.pop_top_menu();
                let _ = self.handle_accel(crate::keymap::AccelAction::NextUnreadView);
            }
            "enh_reconnect" => {
                self.pop_top_menu();
                let _ = self.handle_accel(crate::keymap::AccelAction::Reconnect);
            }
            "enh_debuglog" => self.show_debug_log_dialog(),
            "enh_copyerr" => self.copy_last_error(),

            // --- Root / Offline / Actions ---
            "connect" => self.prompt_connect(None),
            "disconnect" => {
                if let Some(c) = self.conn.borrow_mut().take() {
                    c.disconnect();
                }
                self.connected.set(false);
                self.open_offline_menu();
            }
            "copy_view" => self.copy_current_view(),
            "clear_history" => {
                let _ = self.handle_accel(crate::keymap::AccelAction::ClearHistory);
            }
            "save_history" => self.save_history_dialog(false),
            "save_view" => self.save_history_dialog(true),
            "history_report" => {
                let text = self.history.borrow().all_history_text();
                self.send(crate::protocol::ClientMsg::HistoryReport { text });
            }
            "about" => crate::ui::dialogs::show_about_dialog(&self.window, &self.tr.borrow()),
            "quit" => {
                self.allow_quit.set(true);
                self.window.close();
            }
            "menujoypad" => {
                self.push_system_message("Joypad support uses system gamepads automatically when available.");
            }
            "back" => self.pop_top_menu(),
            _ => {}
        }
    }

    fn handle_channel_choice(self: &Rc<Self>, choice: &str) -> Option<bool> {
        let (prefix, idx_s) = choice.split_once(':')?;
        let ci = idx_s.parse::<usize>().ok()?;
        match prefix {
            "c_speak" => {
                let mut cfg = self.config.borrow_mut();
                if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                    ch.speak_mode = (ch.speak_mode + 1) % 4;
                    ch.speak = ch.speak_mode != 0;
                }
                let _ = cfg.save();
                self.history.borrow_mut().sync_config(&cfg);
            }
            "c_sndplay" => {
                let mut cfg = self.config.borrow_mut();
                if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                    ch.sndplay_mode = (ch.sndplay_mode + 1) % 4;
                }
                let _ = cfg.save();
                self.history.borrow_mut().sync_config(&cfg);
            }
            "c_sndtype" => {
                let mut cfg = self.config.borrow_mut();
                if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                    ch.sound_type = if ch.sound_type == "notification" {
                        "normal"
                    } else {
                        "notification"
                    }
                    .to_string();
                }
                let _ = cfg.save();
                self.history.borrow_mut().sync_config(&cfg);
            }
            "c_nolog" => self.toggle_ch(ci, |c| c.no_log = !c.no_log),
            "c_bold" => self.toggle_ch(ci, |c| c.bold = !c.bold),
            "c_italic" => self.toggle_ch(ci, |c| c.italic = !c.italic),
            "c_strike" => self.toggle_ch(ci, |c| c.strikeout = !c.strikeout),
            "c_nobraille" => self.toggle_ch(ci, |c| c.no_braille = !c.no_braille),
            "c_noarcade" => self.toggle_ch(ci, |c| c.no_arcade = !c.no_arcade),
            "c_ts" => self.toggle_ch(ci, |c| c.show_timestamp = !c.show_timestamp),
            "c_notif" => self.toggle_ch(ci, |c| c.desktop_notif = !c.desktop_notif),
            "c_color" => {
                let cur = self.config.borrow().active_interface().channels.get(ci).map(|c| c.text_color.clone()).unwrap_or_default();
                self.prompt_hex_color("Channel color (#RRGGBB)", &cur, Rc::new(move |s, hex| {
                    {
                        let mut cfg = s.config.borrow_mut();
                        if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                            ch.text_color = hex;
                        }
                        let _ = cfg.save();
                        s.history.borrow_mut().sync_config(&cfg);
                    }
                    s.render_history();
                    s.refresh_top_local_menu();
                }));
                return Some(true);
            }
            _ => return None,
        }
        self.render_history();
        self.refresh_top_local_menu();
        self.announce_selected_menu_item(false);
        Some(true)
    }

    fn toggle_cfg<F: FnOnce(&mut Config)>(self: &Rc<Self>, f: F) {
        {
            let mut cfg = self.config.borrow_mut();
            f(&mut cfg);
            let _ = cfg.save();
        }
        self.refresh_top_local_menu();
        self.announce_selected_menu_item(false);
    }

    fn toggle_ch<F: FnOnce(&mut crate::config::ChannelConfig)>(self: &Rc<Self>, ci: usize, f: F) {
        let mut cfg = self.config.borrow_mut();
        if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
            f(ch);
        }
        let _ = cfg.save();
        self.history.borrow_mut().sync_config(&cfg);
    }

    fn prompt_hex_color(
        self: &Rc<Self>,
        title: &str,
        current: &str,
        on_ok: Rc<dyn Fn(Rc<Self>, String)>,
    ) {
        let s = self.clone();
        let v = json!({ "title": title, "message": "Enter #RRGGBB color:", "value": current });
        show_prompt_dialog(&self.window, &v, self.dialog_speech(), Rc::new(move |res| {
            if let Some(raw) = res {
                if let Some(hex) = crate::menu_model::resolve_color_name(&raw) {
                    on_ok(s.clone(), hex);
                }
            }
        }));
    }
}
