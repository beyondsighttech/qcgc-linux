//! Pure, toolkit-independent local Settings menu stack matching `qcgc_exact.exe`
//! (`FUN_14001ee80`, `FUN_140024a70`, `FUN_140026370`, `FUN_140027700`).
//! Shared by both `qcgc-ui-gtk` (GTK4) and `qcgc-ui-wx` (wxDragon).

use crate::config::{Config, PREDEF_COLORS_DARK, PREDEF_COLORS_LIGHT};
use crate::i18n::{SUPPORTED_LANGS, Translations};
use crate::menu_model::{LOCAL_MENU_FLAGS, MenuItem, MenuModel};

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

pub fn tr_or(tr: &Translations, key: &str, fallback: &str) -> String {
    let val = tr.get_plain(key);
    if val.is_empty() || val == key {
        fallback.to_string()
    } else {
        val
    }
}

pub fn tr_fmt_or(tr: &Translations, key: &str, arg: &str, fallback_label: &str) -> String {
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

/// Pure builder returning a `MenuModel` for any positive local menu ID.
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
            plain_item(tr_or(tr, "menujoypad", "Joypad configuration"), "menujoypad"),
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
            plain_item("Search History / Menu (Ctrl+Shift+F)", "enh_search"),
            plain_item("Jump to next unread view (Alt+U)", "enh_unread"),
            plain_item("Reconnect (Ctrl+Shift+R)", "enh_reconnect"),
            plain_item("View debug log", "enh_debuglog"),
            plain_item("Copy last error", "enh_copyerr"),
            plain_item(back_lbl, "back"),
        ],
        MENU_LANGUAGE => {
            let mut v: Vec<MenuItem> = SUPPORTED_LANGS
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
