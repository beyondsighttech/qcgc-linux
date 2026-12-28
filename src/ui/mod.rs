//! Screen-reader-first GTK4 + AT-SPI2 + Prism `MainWindow` matching Windows QCGC v2025.9.16
//! (`qcgc_exact.exe`): exact menu stack, in-pane local Settings menus (`1013..1019`, `1036`,
//! `1100+i`, `1190+i`), exact 31-entry accelerator table, 500ms typeahead, `keyInMenu`,
//! exact RGB palettes, 80%x80% window geometry, ActivityIndicator spinner, and crisp layout.

pub mod connect_dialog;
pub mod dialogs;
pub mod local_menus;

use crate::assets::AssetStore;
use crate::audio::{AudioBus, AudioEngine};
use crate::config::Config;
use crate::games_ai;
use crate::history::{CursorMove, HistoryManager, extract_first_url};
use crate::i18n::{Translations, detect_system_lang};
use crate::keymap::{
    AccelAction, LogicalKey, Modifiers, encode_server_key, logical_key_from_gdk_keyval,
    match_accelerator,
};
use crate::lua_engine::LuaGameHost;
use crate::menu_model::{MenuItem, MenuModel, TypeaheadState};
use crate::protocol::{
    CLIENT_VERSION, ClientMsg, ConnectionHandle, LoginCredentials, ServerEvent, debug_log,
    unix_now,
};
use crate::speech::{SpeechEngine, SpeechSettings};
use crate::ui::connect_dialog::{ConnectSubmission, show_connect_dialog};
use crate::ui::dialogs::{
    create_progress_dialog, desktop_notify, dialog_should_use_prism, open_browser_html,
    open_browser_url, show_about_dialog, show_message_box, show_prompt_dialog,
    show_prompt_number_dialog, show_readonly_text_dialog, show_update_dialog,
};
use crate::ui::local_menus::{MENU_AUDIO, MENU_OFFLINE, MENU_ROOT_LOCAL};
use crate::updater::{UpdateInfo, check_github_update_async, download_file_async};

use base64::Engine as _;
use gtk4::gdk;
use gtk4::glib;
use gtk4::glib::translate::IntoGlib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, CssProvider, Entry, EventControllerKey, Image, Label,
    ListBox, ListBoxRow, Orientation, Paned, PolicyType, ScrolledWindow, SelectionMode, Spinner,
    TextView, Window, WrapMode,
};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

pub struct AppState {
    pub config: Rc<RefCell<Config>>,
    pub tr: Rc<RefCell<Translations>>,
    pub assets: AssetStore,
    pub speech: SpeechEngine,
    pub audio: AudioEngine,
    pub history: Rc<RefCell<HistoryManager>>,
    /// Exact menu stack matching `qcgc_exact.exe` (`param_1[0x4c8..0x4d0]`).
    pub menu_stack: RefCell<Vec<MenuModel>>,
    pub typeahead: RefCell<TypeaheadState>,
    /// Active volume bus cycled by `F6` (`0`=sound, `1`=notifications, `2`=streams).
    pub active_vol_bus: Cell<u8>,
    pub conn: RefCell<Option<ConnectionHandle>>,
    pub event_tx: UnboundedSender<ServerEvent>,
    pub arcade_password: RefCell<String>,
    pub lua_host: RefCell<Option<LuaGameHost>>,
    pub chat_sent_history: RefCell<Vec<String>>,
    pub chat_hist_cursor: Cell<Option<usize>>,
    pub tooltip_timer: RefCell<Option<glib::SourceId>>,
    pub rebuilding_menu: Cell<bool>,
    pub connected: Cell<bool>,
    pub connecting: Cell<bool>,
    pub connected_at: RefCell<Option<Instant>>,
    pub last_error: RefCell<String>,
    pub search_query: RefCell<String>,
    pub search_in_menu: Cell<bool>,
    pub current_server_label: RefCell<String>,
    pub allow_quit: Cell<bool>,
    pub css_provider: CssProvider,

    // Core widgets matching `FUN_1400665c0`
    pub window: Window,
    pub paned: Paned,
    pub view_label: Label,
    pub history_view: TextView,
    pub menu_label: Label,
    pub menu_list: ListBox,
    pub chat_entry: Entry,
    pub activity_spinner: Spinner,
    pub live_label: Label,
}

impl AppState {
    pub fn active_menu(&self) -> Option<MenuModel> {
        self.menu_stack.borrow().last().cloned()
    }

    /// Single-announcement speech dispatch matching `FUN_140005310` (prevents Linda/Orca double speech).
    /// When `output_mode == "auto"`: calls Prism ONLY if a speaking backend is active, otherwise falls
    /// back to AT-SPI2 `Accessible::announce` — never both simultaneously.
    pub fn announce(&self, text: &str, interrupt: bool, braille: bool) {
        if text.is_empty() {
            return;
        }
        let (enabled, mode) = {
            let cfg = self.config.borrow();
            (cfg.speech.enabled, cfg.speech.output_mode.clone())
        };
        if !enabled {
            return;
        }
        let use_prism = match mode.as_str() {
            "prism" | "both" => true,
            "atspi" => false,
            _ => self.speech.has_speech_backend(),
        };
        let use_atspi = match mode.as_str() {
            "prism" => false,
            "atspi" | "both" => true,
            _ => !use_prism,
        };
        if use_prism {
            self.speech.output(text, interrupt, braille);
        }
        if use_atspi {
            self.live_label.set_text(text);
            self.live_label
                .announce(text, gtk4::AccessibleAnnouncementPriority::Medium);
        }
    }

    pub fn dialog_speech(&self) -> Option<&SpeechEngine> {
        let cfg = self.config.borrow();
        if dialog_should_use_prism(cfg.speech.enabled, &cfg.speech.output_mode) {
            Some(&self.speech)
        } else {
            None
        }
    }

    pub fn send(&self, msg: ClientMsg) {
        if let Some(ref conn) = *self.conn.borrow() {
            conn.send(msg);
        }
    }

    pub fn server_title_key(server_addr: &str) -> &'static str {
        let lower = server_addr.to_ascii_lowercase();
        if lower.starts_with("localhost") || lower.starts_with("127.0.0.1") {
            return "servernamelocal";
        }
        let is_alt = lower.contains("play.qcsalon.net")
            || lower.contains("alt.qcsalon.net")
            || lower.contains("178.32.213.197");
        let is_secure = lower.ends_with(":1443") || lower.ends_with(":443");
        match (is_alt, is_secure) {
            (true, true) => "servernamealtssl",
            (true, false) => "servernamealt",
            (false, true) => "servernamessl",
            (false, false) => "servername",
        }
    }

    /// Exact Windows QCGC window titles (`02_app_actions_localmenu.c:3727..3759`, `5457`, `client_en.properties:2..8`):
    /// - Offline / disconnected: `winTitle1` -> `"QuentinC Gameroom 2025.9.16"`
    /// - Connecting / connected: `winTitle2` -> `"<localized servername> [<login>]"`
    pub fn format_window_title(&self, extra: Option<&str>) -> String {
        if let Some(e) = extra.filter(|s| !s.is_empty()) {
            return e.to_string();
        }
        let tr = self.tr.borrow();
        let user = self.config.borrow().login.clone();
        if (self.connected.get() || self.connecting.get()) && !user.is_empty() {
            let srv = self.current_server_label.borrow();
            let key = if srv.is_empty() {
                "servernamessl"
            } else {
                Self::server_title_key(&srv)
            };
            let sname = tr.get_plain(key);
            let sname = if sname.is_empty() || sname == key {
                "QuentinC Gameroom".to_string()
            } else {
                sname
            };
            let fmt = tr.fmt_plain("winTitle2", &[&sname, &user]);
            if fmt.is_empty() || fmt == "winTitle2" {
                format!("{sname} [{user}]")
            } else {
                fmt
            }
        } else {
            tr.fmt_plain("winTitle1", &[CLIENT_VERSION])
        }
    }

    pub fn update_title(&self, extra: Option<&str>) {
        let title = self.format_window_title(extra);
        self.window.set_title(Some(&title));
    }

    pub fn apply_theme_and_css(&self) {
        let cfg = self.config.borrow();
        let iface = cfg.active_interface();
        let colors = &iface.colours;
        let dark = cfg.effective_theme_is_dark();
        let border = if dark { "#333333" } else { "#b5b5b5" };
        let font_face = iface.font.face.replace('"', "");
        let font_size = iface.font.size.max(8);

        let mut css = format!(
            "
            window.qcgc-main {{
                background-color: {win_bg};
                color: {fg};
            }}
            label.qcgc-pane-hdr {{
                font-size: 9pt;
                font-weight: 600;
                color: {fg};
                padding: 1px 2px;
            }}
            scrolledwindow.qcgc-pane {{
                border: 1px solid {border};
                background-color: {bg};
            }}
            textview.qcgc-history, textview.qcgc-history text {{
                color: {fg};
                background-color: {bg};
                font-family: \"{font_face}\", sans-serif;
                font-size: {font_size}pt;
            }}
            listbox.qcgc-menu {{
                background-color: {bg};
                color: {fg};
                font-family: \"{font_face}\", sans-serif;
                font-size: {font_size}pt;
                border: none;
            }}
            listbox.qcgc-menu row {{
                padding: 1px 4px;
                min-height: 0px;
                border: none;
                border-radius: 0px;
            }}
            listbox.qcgc-menu row:selected {{
                background-color: {bgsel};
                color: {fgsel};
            }}
            entry.qcgc-chat {{
                background-color: {bg};
                color: {fg};
                border: 1px solid {border};
                border-radius: 0px;
                padding: 2px 4px;
                min-height: 0px;
                font-family: \"{font_face}\", sans-serif;
                font-size: {font_size}pt;
            }}
            label.qcgc-live {{
                font-size: 1px;
                color: transparent;
                min-height: 0px;
                padding: 0px;
                margin: 0px;
            }}
            paned > separator {{
                min-width: 4px;
                min-height: 4px;
                background-color: {win_bg};
            }}
            ",
            win_bg = colors.win_bg_color,
            fg = colors.fg_color,
            bg = colors.bg_color,
            fgsel = colors.fg_sel_color,
            bgsel = colors.bg_sel_color,
        );

        // Per-item custom colors for the top menu (when enabled).
        if !iface.disable_menu_colors {
            if let Some(menu) = self.active_menu() {
                for (i, item) in menu.items.iter().enumerate() {
                    let mut rules = String::new();
                    if item.disabled {
                        rules.push_str(&format!("color: {};", colors.grayed_color));
                    } else if let Some(ref fg) = item.foreground_color {
                        rules.push_str(&format!("color: {fg};"));
                    }
                    if let Some(ref bg) = item.background_color {
                        rules.push_str(&format!("background-color: {bg};"));
                    }
                    if !rules.is_empty() {
                        css.push_str(&format!(
                            "listbox.qcgc-menu row.qcgc-item-{i} {{ {rules} }}\n"
                        ));
                    }
                }
            }
        }
        self.css_provider.load_from_string(&css);

        // Exact splitter orientation rule from qcgc_exact.exe (`FUN_140066110`):
        // "auto" splits left/right when width >= height, top/bottom when height > width.
        let orient = match iface.splitter.orientation.as_str() {
            "horizontal" => Orientation::Vertical,
            "vertical" => Orientation::Horizontal,
            _ => {
                let w = self.window.width().max(iface.window_width).max(1024);
                let h = self.window.height().max(iface.window_height).max(720);
                if h > w {
                    Orientation::Vertical
                } else {
                    Orientation::Horizontal
                }
            }
        };
        self.paned.set_orientation(orient);
    }

    fn scroll_history_to_line(&self, line_idx: usize) {
        let buf = self.history_view.buffer();
        let line_count = buf.line_count().max(1) as usize;
        let clamped = line_idx.min(line_count - 1) as i32;
        if let Some(mut iter) = buf.iter_at_line(clamped) {
            buf.place_cursor(&iter);
            self.history_view
                .scroll_to_iter(&mut iter, 0.0, false, 0.0, 1.0);
        }
    }

    pub fn render_history(&self) {
        let hist = self.history.borrow();
        let Some(view) = hist.active() else {
            return;
        };
        let tr = self.tr.borrow();
        let hist_lbl = tr.get_plain("history");
        let vname = {
            let clean = view.config.name.strip_prefix('$').unwrap_or(&view.config.name);
            let translated = tr.get_plain(clean);
            if translated.is_empty() || translated == clean {
                clean.to_string()
            } else {
                translated
            }
        };
        let unread = if view.unread > 0 {
            format!(" ({})", view.unread)
        } else {
            String::new()
        };
        self.view_label
            .set_text(&format!("{hist_lbl} — {vname}{unread}"));
        self.history_view
            .update_property(&[gtk4::accessible::Property::Label(&format!(
                "{hist_lbl}, {vname}"
            ))]);
        drop(tr);

        let buf = self.history_view.buffer();
        buf.set_text("");
        let disable_colors = self.config.borrow().active_interface().disable_rtf_colors;
        let tag_table = buf.tag_table();
        let mut iter = buf.start_iter();

        for (i, entry) in view.entries.iter().enumerate() {
            if i > 0 {
                buf.insert(&mut iter, "\n");
            }
            let tag_name = format!("ch_{}_{}_{}_{}_{}", entry.channel, entry.color, entry.bold as u8, entry.italic as u8, entry.strikeout as u8);
            let tag = tag_table.lookup(&tag_name).unwrap_or_else(|| {
                let t = gtk4::TextTag::new(Some(&tag_name));
                if !disable_colors && !entry.color.is_empty() {
                    t.set_foreground(Some(&entry.color));
                }
                if entry.bold {
                    t.set_weight(700);
                }
                if entry.italic {
                    t.set_style(gtk4::pango::Style::Italic);
                }
                if entry.underline {
                    t.set_underline(gtk4::pango::Underline::Single);
                }
                if entry.strikeout {
                    t.set_strikethrough(true);
                }
                tag_table.add(&t);
                t
            });
            buf.insert_with_tags(&mut iter, &entry.display_text, &[&tag]);
        }

        if !view.entries.is_empty() {
            let line_idx = view.cursor.min(view.entries.len() - 1);
            self.scroll_history_to_line(line_idx);
        }
    }

    pub fn focus_menu_selected(&self) {
        let sel = self
            .menu_stack
            .borrow()
            .last()
            .map(|m| m.selected)
            .unwrap_or(0);
        let prev = self.rebuilding_menu.get();
        self.rebuilding_menu.set(true);
        if let Some(row) = self.menu_list.row_at_index(sel as i32) {
            self.menu_list.select_row(Some(&row));
            row.grab_focus();
        } else {
            self.menu_list.grab_focus();
        }
        self.rebuilding_menu.set(prev);
    }

    pub fn render_menu(&self) {
        self.rebuilding_menu.set(true);
        while let Some(child) = self.menu_list.first_child() {
            self.menu_list.remove(&child);
        }

        let dark = self.config.borrow().effective_theme_is_dark();
        let base_lbl = self.tr.borrow().get_plain("menulbl");
        let stack_len = self.menu_stack.borrow().len();
        let col0_group = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
        if let Some(menu) = self.active_menu() {
            if stack_len > 1 && !menu.is_local {
                self.menu_label
                    .set_text(&format!("{base_lbl} ({stack_len}, Alt+Shift+M)"));
            } else {
                self.menu_label.set_text(&base_lbl);
            }
            for (idx, item) in menu.items.iter().enumerate() {
                let row = build_menu_row(&self.assets, dark, idx, item, &col0_group);
                self.menu_list.append(&row);
            }
            if let Some(row) = self.menu_list.row_at_index(menu.selected as i32) {
                self.menu_list.select_row(Some(&row));
            }
        } else {
            self.menu_label.set_text(&base_lbl);
        }
        self.apply_theme_and_css();
        self.rebuilding_menu.set(false);
    }

    pub fn cancel_tooltip_timer(&self) {
        if let Some(id) = self.tooltip_timer.borrow_mut().take() {
            id.remove();
        }
    }

    pub fn schedule_tooltip_speech(self: &Rc<Self>, tooltip: String) {
        self.cancel_tooltip_timer();
        let cfg = self.config.borrow();
        if !cfg.general.say_menu_tooltips || tooltip.trim().is_empty() {
            return;
        }
        let delay_ms = (cfg.general.say_tooltip_delay_sec * 1000.0).clamp(100.0, 5000.0) as u64;
        drop(cfg);

        let state = self.clone();
        let src =
            glib::timeout_add_local_once(std::time::Duration::from_millis(delay_ms), move || {
                state.tooltip_timer.borrow_mut().take();
                state.announce(&tooltip, false, false);
            });
        *self.tooltip_timer.borrow_mut() = Some(src);
    }

    pub fn announce_selected_menu_item(self: &Rc<Self>, play_sound: bool) {
        let Some(menu) = self.active_menu() else {
            return;
        };
        let Some(item) = menu.current() else {
            return;
        };
        if play_sound {
            // Match FUN_140072fa0: play "menuchecked" if checked focus cue, else "menumove".
            if item.checkable && item.checked {
                self.audio.play_ui("menuchecked");
            } else {
                self.audio.play_ui("menumove");
            }
            for s in &item.sounds {
                self.audio.play_sound(s, 0);
            }
        }
        // Exact FUN_1400721a0 parity: Windows QCGC notifies screen readers via accessibility events
        // (AT-SPI2 on Linux), NOT Prism, so menu rows are never double-spoken in Linda/Orca.
        if self.config.borrow().speech.speak_menus_via_prism {
            let pos = {
                let hist = self.history.borrow();
                let say_pos = hist
                    .active()
                    .map(|v| v.config.say_position)
                    .unwrap_or(false);
                if say_pos {
                    Some(self.tr.borrow().fmt_plain(
                        "posinfo",
                        &[
                            &(menu.selected + 1).to_string(),
                            &menu.items.len().to_string(),
                        ],
                    ))
                } else {
                    None
                }
            };
            let text = item.accessible_announcement(pos.as_deref());
            self.announce(&text, true, true);
        }
        if !item.tooltip.is_empty() {
            self.schedule_tooltip_speech(item.tooltip.clone());
        }
    }

    pub fn activate_selected_menu_item(self: &Rc<Self>) {
        let Some(menu) = self.active_menu() else {
            return;
        };
        let Some(item) = menu.current().cloned() else {
            return;
        };
        self.audio.play_ui(item.select_sound());
        if item.disabled {
            return;
        }
        if let Some(id_str) = item.value.strip_prefix("stackswap:") {
            if let Ok(target_id) = id_str.parse::<i32>() {
                {
                    let mut stack = self.menu_stack.borrow_mut();
                    stack.retain(|m| m.id != -1061);
                    if let Some(pos) = stack.iter().position(|m| m.id == target_id) {
                        let m = stack.remove(pos);
                        stack.push(m);
                    }
                }
                self.render_menu();
                self.focus_menu_selected();
            }
            return;
        }
        if menu.is_local {
            self.handle_local_menu_choice(&item.value);
            return;
        }
        self.send(ClientMsg::MenuSelect {
            id: menu.id,
            index: Some(menu.selected as i32),
            value: Some(item.value.clone()),
        });
        // Match FUN_140072fa0: pop non-persistent menus after activation!
        if !menu.persist {
            self.pop_top_menu_silent();
        }
    }

    fn pop_top_menu_silent(self: &Rc<Self>) {
        self.menu_stack.borrow_mut().pop();
        self.render_menu();
    }

    pub fn pop_top_menu(self: &Rc<Self>) {
        let popped = self.menu_stack.borrow_mut().pop().is_some();
        if popped {
            self.typeahead.borrow_mut().clear();
            self.audio.play_ui("menuclose");
            self.render_menu();
            self.focus_menu_selected();
            self.announce_selected_menu_item(false);
        }
    }

    /// Exact `closeMenu` stack semantics (`FUN_1405a5d80`):
    /// - `id < 0`: pop `|id|` menus from top (so `-1_000_000_000` clears entire stack).
    /// - `id >= 0`: remove menu with matching `id`.
    pub fn close_menu(self: &Rc<Self>, id: i32) {
        let changed = {
            let mut stack = self.menu_stack.borrow_mut();
            let before = stack.len();
            if id < 0 {
                let n = if id <= -1_000_000_000 {
                    stack.len()
                } else {
                    (-id as usize).min(stack.len())
                };
                for _ in 0..n {
                    stack.pop();
                }
            } else if let Some(pos) = stack.iter().position(|m| m.id == id) {
                stack.remove(pos);
            }
            stack.len() != before
        };
        if changed {
            self.typeahead.borrow_mut().clear();
            self.audio.play_ui("menuclose");
            self.render_menu();
        }
    }

    pub fn cycle_volume_bus(&self) {
        let next = (self.active_vol_bus.get() + 1) % 3;
        self.active_vol_bus.set(next);
        self.adjust_active_bus_volume(0.0);
    }

    /// Exact `FUN_1400106b0`: adjusts active volume bus (`0`=sound, `1`=notif, `2`=streams),
    /// clamped to `1..=100`, plays `menubounds` cue on channel 0/2, announces `sndsprc`/`sndnprc`/`sndvprc`.
    pub fn adjust_active_bus_volume(&self, delta: f32) {
        let bus = match self.active_vol_bus.get() % 3 {
            1 => AudioBus::Notification,
            2 => AudioBus::Stream,
            _ => AudioBus::Sound,
        };
        self.adjust_bus_volume(bus, delta);
    }

    pub fn adjust_bus_volume(&self, bus: AudioBus, delta: f32) {
        let mut cfg = self.config.borrow_mut();
        let (target, key, cue_bus) = match bus {
            AudioBus::Sound => (&mut cfg.audio.sound.volume, "sndsprc", Some(AudioBus::Sound)),
            AudioBus::Notification => (
                &mut cfg.audio.notifications.volume,
                "sndnprc",
                Some(AudioBus::Notification),
            ),
            AudioBus::Stream => (&mut cfg.audio.streams.volume, "sndvprc", None),
        };
        *target = (*target + delta).clamp(1.0, 100.0);
        let pct = *target as i32;
        let aud_cfg = cfg.audio.clone();
        let _ = cfg.save();
        drop(cfg);

        self.audio.update_config(aud_cfg);
        if let Some(cb) = cue_bus {
            self.audio.play_sound_on_bus("menubounds", -1, cb);
        }
        let msg = self.tr.borrow().fmt_plain(key, &[&pct.to_string()]);
        self.announce(&msg, true, false);
    }

    pub fn copy_current_view(self: &Rc<Self>) {
        let text = self.history.borrow().active_view_text();
        copy_to_clipboard(&self.window, &text);
        let msg = self.tr.borrow().get_plain("copied");
        self.announce(&msg, true, true);
    }

    pub fn handle_local_command_id(self: &Rc<Self>, id: i32) {
        match id {
            0x3ea => self.save_history_dialog(false),
            0x40b => self.save_history_dialog(true),
            0x3fc => { let _ = self.handle_accel(AccelAction::HistoryPrev); }
            0x3fd => { let _ = self.handle_accel(AccelAction::HistoryNext); }
            0x3fe => { let _ = self.handle_accel(AccelAction::HistoryFirst); }
            0x3ff => { let _ = self.handle_accel(AccelAction::HistoryLast); }
            0x400 => { let _ = self.handle_accel(AccelAction::ViewPrev); }
            0x401 => { let _ = self.handle_accel(AccelAction::ViewNext); }
            0x402 => self.cycle_volume_bus(),
            0x403 => self.adjust_active_bus_volume(1.0),
            0x404 => self.adjust_active_bus_volume(-1.0),
            0x442..=0x44a => { let _ = self.handle_accel(AccelAction::ViewSelect((id - 0x442) as usize)); }
            0x44b => { let _ = self.handle_accel(AccelAction::ViewSelect(9)); }
            0x7e9 => { let _ = self.handle_accel(AccelAction::CopyCurrentLine); }
            0x7ea => { let _ = self.handle_accel(AccelAction::OpenCurrentLineUrl); }
            0x7eb => self.copy_current_view(),
            0x7ee | 0xbbb => { let _ = self.handle_accel(AccelAction::ClearHistory); }
            0x7ef | 0x7f0 => {
                self.allow_quit.set(true);
                self.window.close();
            }
            0x7f1 | 0x7f2 => {
                let text = self.history.borrow().all_history_text();
                self.send(ClientMsg::HistoryReport { text });
            }
            0x7f3 => {
                let log_path = Config::data_dir().join("debug.log");
                let text = std::fs::read_to_string(log_path).unwrap_or_default();
                self.send(ClientMsg::HistoryReport { text });
            }
            0x82a => { let _ = self.handle_accel(AccelAction::HistoryLineAction); }
            0x82b => { let _ = self.handle_accel(AccelAction::FocusHistory); }
            0x82c => { let _ = self.handle_accel(AccelAction::FocusMenu); }
            0x82d => { let _ = self.handle_accel(AccelAction::FocusChat); }
            0x82e => { self.window.present(); self.focus_menu_selected(); }
            0x82f => { let _ = self.handle_accel(AccelAction::StopAllAudio); }
            0x830 => { let _ = self.handle_accel(AccelAction::ToggleSpeech); }
            0xbb0 => show_about_dialog(&self.window, &self.tr.borrow()),
            0x3f5..=0x3fb | 0x40c => self.push_local_menu(id),
            other => {
                debug_log(&format!("Unknown localCommand id={other} ({other:#x})"));
                log::debug!("Unknown localCommand id={other}");
            }
        }
    }

    pub fn handle_accel(self: &Rc<Self>, action: AccelAction) -> bool {
        match action {
            AccelAction::HistoryPrev
            | AccelAction::HistoryNext
            | AccelAction::HistoryFirst
            | AccelAction::HistoryLast => {
                let mv = match action {
                    AccelAction::HistoryPrev => CursorMove::Prev,
                    AccelAction::HistoryNext => CursorMove::Next,
                    AccelAction::HistoryFirst => CursorMove::First,
                    _ => CursorMove::Last,
                };
                let (spoken, hit_bound) = {
                    let mut hist = self.history.borrow_mut();
                    let prev_cursor = hist.active().map(|v| v.cursor).unwrap_or(0);
                    let say_pos = hist
                        .active()
                        .map(|v| v.config.say_position)
                        .unwrap_or(false);
                    let res = hist.move_cursor(mv).map(|(e, pos, total)| {
                        let line_idx = pos.saturating_sub(1);
                        let txt = if say_pos {
                            let p = self.tr.borrow().fmt_plain(
                                "posinfo",
                                &[&pos.to_string(), &total.to_string()],
                            );
                            format!("{}, {p}", e.display_text)
                        } else {
                            e.display_text.clone()
                        };
                        (txt, line_idx)
                    });
                    let bound = res.as_ref().map(|(_, i)| *i == prev_cursor).unwrap_or(true);
                    (res, bound)
                };
                if hit_bound {
                    self.audio.play_ui("menubounds");
                }
                if let Some((txt, line_idx)) = spoken {
                    self.scroll_history_to_line(line_idx);
                    self.announce(&txt, true, true);
                }
                true
            }
            AccelAction::ViewPrev | AccelAction::ViewNext => {
                let delta = if action == AccelAction::ViewPrev { -1 } else { 1 };
                let (label, hit_bound) = {
                    let mut hist = self.history.borrow_mut();
                    let len = hist.views.len();
                    if len == 0 {
                        (None, true)
                    } else {
                        let cur = hist.active_view as isize;
                        let target = (cur + delta).clamp(0, len as isize - 1) as usize;
                        let bound = target == hist.active_view;
                        let lbl = hist.switch_view(target).map(|v| {
                            let clean = v.config.name.strip_prefix('$').unwrap_or(&v.config.name);
                            let t = self.tr.borrow().get_plain(clean);
                            if t.is_empty() || t == clean { clean.to_string() } else { t }
                        });
                        (lbl, bound)
                    }
                };
                if hit_bound {
                    self.audio.play_ui("menubounds");
                }
                self.render_history();
                if let Some(l) = label {
                    self.announce(&l, true, true);
                }
                true
            }
            AccelAction::ViewSelect(idx) => {
                let label = self.history.borrow_mut().switch_view(idx).map(|v| {
                    let clean = v.config.name.strip_prefix('$').unwrap_or(&v.config.name);
                    let t = self.tr.borrow().get_plain(clean);
                    if t.is_empty() || t == clean { clean.to_string() } else { t }
                });
                if let Some(l) = label {
                    self.render_history();
                    self.announce(&l, true, true);
                }
                true
            }
            AccelAction::CopyCurrentLine => {
                if let Some(line) = self
                    .history
                    .borrow()
                    .current_line()
                    .map(|e| e.display_text.clone())
                {
                    copy_to_clipboard(&self.window, &line);
                    let msg = self.tr.borrow().get_plain("copied");
                    self.announce(&msg, true, true);
                }
                true
            }
            AccelAction::HistoryLineAction => {
                if let Some(line) = self.history.borrow().current_line().map(|e| e.text.clone()) {
                    self.send(ClientMsg::HistoryLineAction { data: line });
                }
                true
            }
            AccelAction::OpenCurrentLineUrl => {
                if let Some(line) = self.history.borrow().current_line().map(|e| e.text.clone()) {
                    if let Some(url) = extract_first_url(&line) {
                        open_browser_url(&url);
                    }
                }
                true
            }
            AccelAction::CycleVolumeBus => {
                self.cycle_volume_bus();
                true
            }
            AccelAction::ActiveVolUp => {
                self.adjust_active_bus_volume(1.0);
                true
            }
            AccelAction::ActiveVolDown => {
                self.adjust_active_bus_volume(-1.0);
                true
            }
            AccelAction::OpenAudioSettings => {
                self.push_local_menu(MENU_AUDIO);
                true
            }
            AccelAction::StopAllAudio => {
                // Match FUN_140005e80: stop and free all playing sounds & streams.
                self.audio.stop_all();
                true
            }
            AccelAction::ToggleSpeech => {
                let (now_on, mode) = {
                    let mut cfg = self.config.borrow_mut();
                    cfg.speech.enabled = !cfg.speech.enabled;
                    let now_on = cfg.speech.enabled;
                    let mode = cfg.speech.output_mode.clone();
                    let _ = cfg.save();
                    (now_on, mode)
                };
                let msg = self
                    .tr
                    .borrow()
                    .get_plain(if now_on { "speechNowOn" } else { "speechNowOff" });
                let use_prism = matches!(mode.as_str(), "prism" | "both")
                    || (mode == "auto" && self.speech.has_speech_backend());
                if use_prism {
                    self.speech.output(&msg, true, true);
                } else {
                    self.live_label.set_text(&msg);
                    self.live_label
                        .announce(&msg, gtk4::AccessibleAnnouncementPriority::Medium);
                }
                true
            }
            AccelAction::FocusHistory => {
                if let Some(m) = self.active_menu().filter(|m| !m.is_local && m.pass_keys) {
                    self.send(ClientMsg::KeyInMenu {
                        id: m.id,
                        index: m.selected as i32,
                        key: 0x48,
                        value: m.current().map(|i| i.value.clone()).unwrap_or_default(),
                    });
                } else {
                    self.history_view.grab_focus();
                }
                true
            }
            AccelAction::FocusMenu => {
                if let Some(m) = self.active_menu().filter(|m| !m.is_local && m.pass_keys) {
                    self.send(ClientMsg::KeyInMenu {
                        id: m.id,
                        index: m.selected as i32,
                        key: 0x4d,
                        value: m.current().map(|i| i.value.clone()).unwrap_or_default(),
                    });
                } else {
                    self.focus_menu_selected();
                }
                true
            }
            AccelAction::FocusChat => {
                if let Some(m) = self.active_menu().filter(|m| !m.is_local && m.pass_keys) {
                    self.send(ClientMsg::KeyInMenu {
                        id: m.id,
                        index: m.selected as i32,
                        key: 0x43,
                        value: m.current().map(|i| i.value.clone()).unwrap_or_default(),
                    });
                } else {
                    self.chat_entry.grab_focus();
                }
                true
            }
            AccelAction::ClearHistory => {
                self.history.borrow_mut().clear_active();
                self.render_history();
                true
            }
            AccelAction::SearchPane => {
                self.prompt_pane_search();
                true
            }
            AccelAction::SearchNext => {
                self.repeat_pane_search(true);
                true
            }
            AccelAction::SearchPrev => {
                self.repeat_pane_search(false);
                true
            }
            AccelAction::NextUnreadView => {
                let target = self.history.borrow().next_unread_view();
                if let Some(idx) = target {
                    let _ = self.handle_accel(AccelAction::ViewSelect(idx));
                } else {
                    self.audio.play_ui("menubounds");
                    self.announce("No unread messages", true, false);
                }
                true
            }
            AccelAction::CopyActiveView => {
                self.copy_current_view();
                true
            }
            AccelAction::Reconnect => {
                if !self.connected.get() && !self.connecting.get() {
                    let (u, p, rem, auto) = {
                        let c = self.config.borrow();
                        (
                            c.login.clone(),
                            c.password.clone(),
                            c.security.remember_password,
                            c.general.auto_login,
                        )
                    };
                    if !u.is_empty() && !p.is_empty() {
                        self.start_login(ConnectSubmission {
                            username: u,
                            password: p,
                            remember_password: rem,
                            auto_login: auto,
                        });
                    } else {
                        self.prompt_connect(None);
                    }
                }
                true
            }
            AccelAction::SwitchMenuStack => {
                self.open_menu_stack_switcher();
                true
            }
        }
    }

    pub fn open_menu_stack_switcher(self: &Rc<Self>) {
        let entries: Vec<(i32, String)> = {
            let stack = self.menu_stack.borrow();
            stack
                .iter()
                .rev()
                .map(|m| (m.id, m.stack_label()))
                .collect()
        };
        if entries.len() < 2 {
            self.announce("Only one menu is open", true, false);
            return;
        }
        let mut items: Vec<MenuItem> = entries
            .into_iter()
            .enumerate()
            .map(|(idx, (id, lbl))| MenuItem {
                label: if idx == 0 {
                    format!("{lbl} (current)")
                } else {
                    lbl
                },
                value: format!("stackswap:{id}"),
                ..Default::default()
            })
            .collect();
        items.push(MenuItem {
            label: "Back".into(),
            value: "back".into(),
            ..Default::default()
        });
        let m = MenuModel::from_local(-1061, crate::menu_model::LOCAL_MENU_FLAGS, items, 0);
        self.menu_stack.borrow_mut().retain(|x| x.id != -1061);
        self.menu_stack.borrow_mut().push(m);
        self.render_menu();
        self.focus_menu_selected();
    }

    pub fn prompt_pane_search(self: &Rc<Self>) {
        let in_menu = focus_is_within(&self.window, &self.menu_list);
        self.search_in_menu.set(in_menu);
        let cur = self.search_query.borrow().clone();
        let title = if in_menu { "Search menu" } else { "Search history" };
        let v = json!({ "title": title, "message": "Find text (F3 next, Shift+F3 prev):", "value": cur });
        let s = self.clone();
        show_prompt_dialog(
            &self.window,
            &v,
            self.dialog_speech(),
            Rc::new(move |res| {
                if let Some(q) = res.filter(|x| !x.trim().is_empty()) {
                    *s.search_query.borrow_mut() = q;
                    s.repeat_pane_search(true);
                }
            }),
        );
    }

    pub fn repeat_pane_search(self: &Rc<Self>, forward: bool) {
        let query = self.search_query.borrow().clone();
        if query.trim().is_empty() {
            self.prompt_pane_search();
            return;
        }
        if self.search_in_menu.get() {
            let target = {
                let stack = self.menu_stack.borrow();
                stack.last().and_then(|m| {
                    let matches = m.find_all_matching(&query);
                    if matches.is_empty() {
                        return None;
                    }
                    let cur = m.selected;
                    if forward {
                        matches.iter().copied().find(|&i| i > cur).or_else(|| matches.first().copied())
                    } else {
                        matches.iter().rev().copied().find(|&i| i < cur).or_else(|| matches.last().copied())
                    }
                })
            };
            if let Some(idx) = target {
                if let Some(m) = self.menu_stack.borrow_mut().last_mut() {
                    m.selected = idx;
                }
                self.rebuilding_menu.set(true);
                if let Some(row) = self.menu_list.row_at_index(idx as i32) {
                    self.menu_list.select_row(Some(&row));
                    row.grab_focus();
                }
                self.rebuilding_menu.set(false);
                self.announce_selected_menu_item(true);
            } else {
                self.audio.play_ui("menubounds");
                self.announce(&format!("No menu match for {query}"), true, false);
            }
        } else {
            let hit = self
                .history
                .borrow_mut()
                .find_in_active(&query, forward, true)
                .map(|(idx, e, _)| (idx, e.display_text.clone()));
            if let Some((idx, txt)) = hit {
                self.scroll_history_to_line(idx);
                self.announce(&txt, true, true);
            } else {
                self.audio.play_ui("menubounds");
                self.announce(&format!("No history match for {query}"), true, false);
            }
        }
    }

    pub fn show_debug_log_dialog(&self) {
        let path = Config::data_dir().join("debug.log");
        let raw = std::fs::read_to_string(&path).unwrap_or_else(|_| "(debug.log is empty)".into());
        let lines: Vec<&str> = raw.lines().collect();
        let start = lines.len().saturating_sub(200);
        let tail = lines[start..].join("\n");
        show_readonly_text_dialog(
            &self.window,
            "debug.log (last 200 lines)",
            &tail,
            self.dialog_speech(),
        );
    }

    pub fn restart_self(self: &Rc<Self>) {
        if let Ok(exe) = std::env::current_exe() {
            #[cfg(unix)]
            {
                let _ = std::process::Command::new("sh")
                    .args(["-c", "sleep 1; exec \"$1\"", "--"])
                    .arg(&exe)
                    .spawn();
            }
            #[cfg(not(unix))]
            {
                let _ = std::process::Command::new(&exe).spawn();
            }
        }
        self.allow_quit.set(true);
        self.window.close();
    }

    pub fn check_for_updates(self: &Rc<Self>, silent_if_current: bool) {
        if !silent_if_current {
            self.announce("Checking for client updates...", true, false);
        }
        let (tx, mut rx) = mpsc::unbounded_channel::<Result<Option<UpdateInfo>, String>>();
        check_github_update_async(
            env!("CARGO_PKG_VERSION").to_string(),
            true,
            move |res| {
                let _ = tx.send(res);
            },
        );
        let s = self.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            match rx.try_recv() {
                Ok(Ok(Some(info))) => {
                    let s_msg = s.clone();
                    let s_rs = s.clone();
                    show_update_dialog(
                        &s.window,
                        info,
                        Rc::new(move |msg| s_msg.push_system_message(&msg)),
                        Rc::new(move || s_rs.restart_self()),
                    );
                    glib::ControlFlow::Break
                }
                Ok(Ok(None)) => {
                    if !silent_if_current {
                        s.push_system_message(&format!(
                            "You are running the latest version ({}).",
                            env!("CARGO_PKG_VERSION")
                        ));
                    }
                    glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    if !silent_if_current {
                        s.push_system_message(&format!("Update check failed: {e}"));
                    } else {
                        log::debug!("Silent update check failed: {e}");
                    }
                    glib::ControlFlow::Break
                }
                Err(mpsc::error::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::error::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    pub fn copy_last_error(&self) {
        let err = self.last_error.borrow().clone();
        if err.is_empty() {
            self.announce("No error recorded", true, false);
            return;
        }
        copy_to_clipboard(&self.window, &err);
        self.announce("Last error copied", true, false);
    }

    pub fn open_offline_menu(self: &Rc<Self>) {
        self.menu_stack.borrow_mut().clear();
        self.push_local_menu(MENU_OFFLINE);
    }

    pub fn open_local_menu(self: &Rc<Self>, id: i32) {
        if id == 0 {
            self.push_local_menu(if self.connected.get() {
                MENU_ROOT_LOCAL
            } else {
                MENU_OFFLINE
            });
        } else {
            self.push_local_menu(id);
        }
    }

    pub fn save_history_dialog(self: &Rc<Self>, active_only: bool) {
        let dialog = gtk4::FileDialog::builder()
            .title(if active_only {
                self.tr.borrow().get_plain("saveView")
            } else {
                self.tr.borrow().get_plain("saveHistory")
            })
            .initial_name("history.txt")
            .build();
        let state = self.clone();
        dialog.save(
            Some(&self.window),
            gtk4::gio::Cancellable::NONE,
            move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        if let Err(e) = state.history.borrow().save_to_file(&path, active_only) {
                            state.push_system_message(&format!("Save failed: {e}"));
                        }
                    }
                }
            },
        );
    }

    pub fn prompt_connect(self: &Rc<Self>, err: Option<&str>) {
        let state = self.clone();
        let state_cancel = self.clone();
        show_connect_dialog(
            &self.window,
            self.config.clone(),
            self.tr.clone(),
            err,
            Rc::new(move |sub| {
                state.start_login(sub);
            }),
            Rc::new(move || {
                if !state_cancel.connected.get() {
                    state_cancel.open_offline_menu();
                }
            }),
        );
    }

    pub fn start_login(self: &Rc<Self>, sub: ConnectSubmission) {
        if let Some(old) = self.conn.borrow_mut().take() {
            old.disconnect();
        }
        let creds = {
            let mut cfg = self.config.borrow_mut();
            cfg.login = sub.username.clone();
            cfg.security.remember_password = sub.remember_password;
            cfg.general.auto_login = sub.auto_login;
            if sub.remember_password {
                cfg.password = sub.password.clone();
            } else {
                cfg.password.clear();
            }
            let lang = self.tr.borrow().lang.clone();
            let srn = self.speech.screen_reader_name();
            let srv = self.speech.screen_reader_version();
            let cache_key = Config::token_cache_key(&sub.username, "qcsalon.net", &srn, &lang);
            let cached_token = cfg
                .cached_token(&cache_key, unix_now())
                .map(|t| (t, cfg.tokens[&cache_key].expires));
            let secure_only = cfg.security.secure_only;
            let _ = cfg.save();
            LoginCredentials {
                username: sub.username,
                password: sub.password,
                lang,
                secure_only,
                cached_token,
                screen_reader_name: srn,
                screen_reader_version: srv,
            }
        };

        // Match Windows QCGC startup behavior: keep MenuListCtrl EMPTY while connecting!
        self.menu_stack.borrow_mut().clear();
        self.typeahead.borrow_mut().clear();
        self.render_menu();
        if self.config.borrow().audio.play_connecting_sound {
            self.audio.play_sound_on_bus("connecting", -1, AudioBus::Sound);
        }
        self.connecting.set(true);
        self.activity_spinner.start();
        *self.current_server_label.borrow_mut() = String::new();
        self.update_title(None);
        let handle = ConnectionHandle::start(creds, self.event_tx.clone());
        *self.conn.borrow_mut() = Some(handle);
    }

    pub fn push_system_message(&self, text: &str) {
        let (_, active_updated) = self.history.borrow_mut().push_message(0, text, false);
        if active_updated {
            self.render_history();
        }
        self.announce(text, false, true);
    }

    pub fn handle_server_event(self: &Rc<Self>, ev: ServerEvent) {
        match ev {
            ServerEvent::Connecting { server } => {
                self.connecting.set(true);
                self.activity_spinner.start();
                *self.current_server_label.borrow_mut() = server;
                self.update_title(None);
            }
            ServerEvent::TokenFetched {
                username,
                token,
                expires,
            } => {
                let mut cfg = self.config.borrow_mut();
                let srn = self.speech.screen_reader_name();
                let lang = self.tr.borrow().lang.clone();
                let cache_key = Config::token_cache_key(&username, "qcsalon.net", &srn, &lang);
                cfg.store_token(&cache_key, token, expires);
                let _ = cfg.save();
            }
            ServerEvent::Connected { server } => {
                self.connecting.set(false);
                self.connected.set(true);
                *self.connected_at.borrow_mut() = Some(Instant::now());
                self.activity_spinner.stop();
                *self.current_server_label.borrow_mut() = server;
                if self.config.borrow().audio.play_connected_sound {
                    self.audio.play_sound_on_bus("connected", -1, AudioBus::Sound);
                }
                self.update_title(None);
                // Ensure offline local menu is gone once server session begins.
                self.menu_stack.borrow_mut().retain(|m| !m.is_local || m.id != -MENU_OFFLINE);
                self.render_menu();
            }
            ServerEvent::Disconnected { reason } => {
                self.connecting.set(false);
                self.connected.set(false);
                *self.connected_at.borrow_mut() = None;
                *self.last_error.borrow_mut() = reason.clone();
                self.activity_spinner.stop();
                self.audio.stop_bus(AudioBus::Stream);
                if self.config.borrow().audio.play_disconnect_sound {
                    self.audio.play_sound_on_bus("disconnect", -1, AudioBus::Sound);
                }
                self.update_title(None);
                let msg = format!("{} ({reason})", self.tr.borrow().get_plain("connclose"));
                self.push_system_message(&msg);
            }
            ServerEvent::LoginRefused { message } => {
                self.connecting.set(false);
                self.connected.set(false);
                *self.connected_at.borrow_mut() = None;
                *self.last_error.borrow_mut() = message.clone();
                self.activity_spinner.stop();
                self.audio.play_sound_on_bus("error", -1, AudioBus::Sound);
                // Match FUN_1400474c0: clear cached token and disable autoLogin on refusal.
                {
                    let mut cfg = self.config.borrow_mut();
                    let u = cfg.login.clone();
                    cfg.clear_tokens_for(&u);
                    cfg.general.auto_login = false;
                    let _ = cfg.save();
                }
                self.prompt_connect(Some(&message));
            }
            ServerEvent::ConnectError { message } => {
                self.connecting.set(false);
                self.connected.set(false);
                *self.connected_at.borrow_mut() = None;
                *self.last_error.borrow_mut() = message.clone();
                self.activity_spinner.stop();
                self.audio.play_sound_on_bus("error", -1, AudioBus::Sound);
                let full = format!(
                    "{}\n{message}",
                    self.tr.borrow().get_plain("connecterrorprolog")
                );
                self.push_system_message(&full);
                self.prompt_connect(Some(&full));
            }
            ServerEvent::Say {
                text,
                channel,
                interrupt,
            } => {
                let arcade = self.lua_host.borrow().is_some();
                let (ch, active_updated) = self
                    .history
                    .borrow_mut()
                    .push_message(channel.max(0) as usize, &text, arcade);
                if active_updated {
                    self.render_history();
                }
                let win_active = self.window.is_active();
                if HistoryManager::should_play_sound(&ch, win_active, arcade) {
                    if ch.sound_type == "notification" {
                        self.audio.play_notification(&ch.sound);
                    } else {
                        self.audio.play_sound_on_bus(&ch.sound, channel, AudioBus::Sound);
                    }
                }
                if ch.desktop_notif && !win_active {
                    desktop_notify("QuentinC Gameroom", &text);
                }
                if HistoryManager::should_speak(&ch, win_active, arcade) {
                    self.announce(&text, interrupt, !ch.no_braille);
                }
            }
            ServerEvent::PlaySound { sound, channel } => {
                let base_name = sound
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if base_name == "connecting" && !self.config.borrow().audio.play_connecting_sound {
                    return;
                }
                if (base_name == "connected" || base_name == "connect")
                    && !self.config.borrow().audio.play_connected_sound
                {
                    return;
                }
                let is_notif = self
                    .history
                    .borrow()
                    .channel_cfg(channel.max(0) as usize)
                    .sound_type
                    == "notification";
                if sound.starts_with("http://")
                    || sound.starts_with("https://")
                    || sound.starts_with("ftp://")
                    || sound.starts_with("file://")
                {
                    self.audio.play_sound_on_bus(&sound, channel, AudioBus::Stream);
                } else if is_notif {
                    self.audio
                        .play_sound_on_bus(&sound, channel, AudioBus::Notification);
                } else {
                    self.audio.play_sound_on_bus(&sound, channel, AudioBus::Sound);
                }
            }
            ServerEvent::WebTip { message } => {
                if !message.is_empty() {
                    debug_log(&format!("webTip: {message}"));
                }
            }
            ServerEvent::ShowMenu(v) => {
                self.push_or_update_server_menu(&v, false);
            }
            ServerEvent::UpdateMenu(v) => {
                self.push_or_update_server_menu(&v, true);
            }
            ServerEvent::UpdateMenuItem { id, index, item } => {
                let is_top = {
                    let mut stack = self.menu_stack.borrow_mut();
                    if let Some(m) = stack.iter_mut().find(|m| m.id == id) {
                        m.update_item(index, &item);
                    }
                    stack.last().map(|m| m.id == id).unwrap_or(false)
                };
                if is_top {
                    self.render_menu();
                }
            }
            ServerEvent::DeleteMenuItem { id, index } => {
                let is_top = {
                    let mut stack = self.menu_stack.borrow_mut();
                    if let Some(m) = stack.iter_mut().find(|m| m.id == id) {
                        m.delete_item(index);
                    }
                    stack.last().map(|m| m.id == id).unwrap_or(false)
                };
                if is_top {
                    self.audio.play_ui("menumove");
                    self.render_menu();
                }
            }
            ServerEvent::MoveToMenuItem { id, pos } => {
                if pos < 0 {
                    return;
                }
                let is_top = {
                    let mut stack = self.menu_stack.borrow_mut();
                    if let Some(m) = stack.iter_mut().find(|m| m.id == id) {
                        m.jump_to(pos as usize);
                    }
                    stack.last().map(|m| m.id == id).unwrap_or(false)
                };
                if is_top {
                    self.render_menu();
                    self.announce_selected_menu_item(true);
                }
            }
            ServerEvent::CloseMenu { id } => {
                self.close_menu(id);
            }
            ServerEvent::Prompt(v) => {
                let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                let s = self.clone();
                show_prompt_dialog(
                    &self.window,
                    &v,
                    self.dialog_speech(),
                    Rc::new(move |val| {
                        if let Some(value) = val {
                            s.send(ClientMsg::PromptResponse { id, value });
                        }
                    }),
                );
            }
            ServerEvent::PromptNumber(v) => {
                let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                let s = self.clone();
                show_prompt_number_dialog(
                    &self.window,
                    &v,
                    self.dialog_speech(),
                    Rc::new(move |val| {
                        if let Some(value) = val {
                            s.send(ClientMsg::PromptNumberResponse { id, value });
                        }
                    }),
                );
            }
            ServerEvent::MessageBox(v) => {
                let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                let s = self.clone();
                show_message_box(
                    &self.window,
                    &v,
                    self.dialog_speech(),
                    Rc::new(move |result| {
                        s.send(ClientMsg::MessageBoxResponse { id, result });
                    }),
                );
            }
            ServerEvent::RequestAttention { count } => {
                if count >= 0 {
                    self.window.present();
                    self.audio.play_notification("ding");
                }
            }
            ServerEvent::OpenBrowser { url, internal } => {
                if self.config.borrow().security.allow_auto_links {
                    log::debug!("OpenBrowser (internal={internal}): {url}");
                    open_browser_url(&url);
                }
            }
            ServerEvent::OpenBrowserHtml { html, id } => {
                log::debug!("OpenBrowserHtml (id={id}, {} bytes)", html.len());
                open_browser_html(&html);
            }
            ServerEvent::OpenLocalMenu { id } => {
                self.open_local_menu(id);
            }
            ServerEvent::LocalCommand { id } => {
                self.handle_local_command_id(id);
            }
            ServerEvent::FocusChat { flags } => {
                self.chat_entry.grab_focus();
                if (flags & 1) != 0 {
                    self.chat_entry.select_region(0, -1);
                }
            }
            ServerEvent::ChatFieldAction { text, flags } => {
                if (flags & 4) != 0 {
                    let pos = self.chat_entry.position();
                    let mut pos_mut = pos;
                    self.chat_entry.insert_text(&text, &mut pos_mut);
                } else if (flags & 8) == 0 {
                    self.chat_entry.set_text(&text);
                }
                if (flags & 1) != 0 {
                    self.chat_entry.grab_focus();
                }
                if (flags & 2) != 0 {
                    self.chat_entry.select_region(0, -1);
                } else if (flags & 0x10) == 0 {
                    self.chat_entry.set_position(-1);
                }
            }
            ServerEvent::ClientPrivateData { data } => {
                let mut cfg = self.config.borrow_mut();
                cfg.client_private_data.insert("server".into(), data);
                let _ = cfg.save();
            }
            ServerEvent::BinaryData(bytes) => {
                if let Some(ref host) = *self.lua_host.borrow() {
                    host.input.push_reliable(bytes);
                }
            }
            ServerEvent::ArcadeGamePassword { password } => {
                *self.arcade_password.borrow_mut() = password;
            }
            ServerEvent::RunArcadeGame { name, mode } => {
                log::info!("Starting Lua arcade game '{name}' (mode={mode})");
                if let Some(mut old) = self.lua_host.borrow_mut().take() {
                    old.stop();
                }
                let pw = self.arcade_password.borrow().clone();
                let username = self.config.borrow().login.clone();
                let tx_h = self.event_tx.clone();
                let tx_c = self.event_tx.clone();
                let tx_e = self.event_tx.clone();
                let host = LuaGameHost::start(
                    name,
                    pw,
                    username,
                    self.assets.clone(),
                    self.speech.clone(),
                    self.audio.clone(),
                    Arc::new(move |text, ch| {
                        let _ = tx_h.send(ServerEvent::Say {
                            text,
                            channel: ch,
                            interrupt: true,
                        });
                    }),
                    Arc::new(move |cmd| {
                        let _ = tx_c.send(ServerEvent::RawUnknown(cmd));
                    }),
                    Arc::new(move || {
                        let _ = tx_e.send(ServerEvent::KillArcadeGame);
                    }),
                );
                *self.lua_host.borrow_mut() = Some(host);
            }
            ServerEvent::KillArcadeGame => {
                if let Some(mut host) = self.lua_host.borrow_mut().take() {
                    host.stop();
                }
                self.audio.set_arcade_mode(false);
            }
            ServerEvent::RequestSoundState { name, id } => {
                // Exact FUN_1405ab590 reply: `{"cmd":"promptResponse","id":id,"value":0|1}`
                let playing = if self.audio.is_playing(&name) { 1 } else { 0 };
                self.send(ClientMsg::PromptResponseInt { id, value: playing });
            }
            ServerEvent::Download {
                file,
                hash,
                time,
                id,
            } => {
                log::info!("Server requested download '{file}' (id={id}, time={time})");
                if !self.config.borrow().security.allow_auto_download {
                    return;
                }
                let title = self.tr.borrow().get_plain("Download");
                let (pwin, bar, lbl) = create_progress_dialog(&self.window, &title);
                let pwin_closed = Rc::new(Cell::new(false));
                {
                    let pc = pwin_closed.clone();
                    pwin.connect_close_request(move |_| {
                        pc.set(true);
                        glib::Propagation::Proceed
                    });
                }
                let (ptx, mut prx) =
                    mpsc::unbounded_channel::<(f64, String, Option<Result<(), String>>)>();
                let ptx_done = ptx.clone();
                download_file_async(
                    file,
                    hash,
                    move |frac, label| {
                        let _ = ptx.send((frac, label, None));
                    },
                    move |res| {
                        let _ = ptx_done.send((1.0, String::new(), Some(res.map(|_| ()))));
                    },
                );
                let s = self.clone();
                glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
                    while let Ok((frac, text, done)) = prx.try_recv() {
                        if !pwin_closed.get() {
                            bar.set_fraction(frac);
                            if !text.is_empty() {
                                lbl.set_text(&text);
                            }
                        }
                        if let Some(res) = done {
                            if !pwin_closed.get() {
                                pwin.close();
                            }
                            match res {
                                Ok(()) => {
                                    s.push_system_message(&s.tr.borrow().get_plain("DownloadSuccess"))
                                }
                                Err(e) => s.push_system_message(&format!("Download failed: {e}")),
                            }
                            return glib::ControlFlow::Break;
                        }
                    }
                    if pwin_closed.get() {
                        return glib::ControlFlow::Break;
                    }
                    glib::ControlFlow::Continue
                });
            }
            ServerEvent::RequestFileInfo { file, id } => {
                let hash = crate::assets::sanitize_rel_path(&file)
                    .map(|clean| Config::data_dir().join(clean))
                    .and_then(|path| std::fs::read(path).ok())
                    .map(|b| crate::assets::sha256_hex(&b))
                    .unwrap_or_default();
                self.send(ClientMsg::PromptResponse { id, value: hash });
            }
            ServerEvent::PlayConnect4 { data } => {
                let tx = self.event_tx.clone();
                std::thread::spawn(move || {
                    if let Some(mv) = handle_connect4_request(&data) {
                        let _ = tx.send(ServerEvent::RawUnknown(format!("__send_c4__:{mv}")));
                    }
                });
            }
            ServerEvent::PlayReversi { data } => {
                let tx = self.event_tx.clone();
                std::thread::spawn(move || {
                    if let Some(mv) = handle_reversi_request(&data) {
                        let _ = tx.send(ServerEvent::RawUnknown(format!("__send_rv__:{mv}")));
                    }
                });
            }
            ServerEvent::PlayChess { data } => {
                let tx = self.event_tx.clone();
                std::thread::spawn(move || {
                    if let Ok(mv) = games_ai::chess_uci_best_move(&data, None, 1000) {
                        let _ = tx.send(ServerEvent::RawUnknown(format!("__send_chess__:{mv}")));
                    }
                });
            }
            ServerEvent::PlayGo { data } => {
                let tx = self.event_tx.clone();
                std::thread::spawn(move || {
                    if let Ok(mv) = games_ai::go_gtp_genmove(9, 5, "white", &[]) {
                        let _ = tx.send(ServerEvent::RawUnknown(format!("__send_go__:{data}:{mv}")));
                    }
                });
            }
            ServerEvent::Inbox { kind, payload } => {
                show_readonly_text_dialog(&self.window, &kind, &payload, self.dialog_speech());
            }
            ServerEvent::ChangeLanguage { language } => {
                self.tr
                    .borrow_mut()
                    .reload(&self.assets.primary_dir(), &language);
                self.config.borrow_mut().general.locale = language;
                let _ = self.config.borrow().save();
                self.update_title(None);
                self.render_history();
            }
            ServerEvent::ProposeUpdate { mandatory, id } => {
                log::info!("Server update notice (id={id}, mandatory={mandatory})");
                let key = if mandatory { "DwnlMsg2" } else { "DwnlMsg1" };
                self.push_system_message(&self.tr.borrow().get_plain(key));
            }
            ServerEvent::RunUpdater { name } => {
                log::info!("Ignoring Windows updater request '{name}' on Linux");
                self.push_system_message(
                    "Automatic Windows updater is disabled on Linux. Pull/rebuild the Linux client to update.",
                );
            }
            ServerEvent::Quit => {
                self.allow_quit.set(true);
                self.window.close();
            }
            ServerEvent::RawUnknown(s) => {
                if let Some(mv) = s.strip_prefix("__send_c4__:") {
                    self.send(ClientMsg::RawJson(json!({ "cmd": "connect4Move", "move": mv })));
                } else if let Some(mv) = s.strip_prefix("__send_rv__:") {
                    self.send(ClientMsg::RawJson(json!({ "cmd": "reversiMove", "move": mv })));
                } else if let Some(mv) = s.strip_prefix("__send_chess__:") {
                    self.send(ClientMsg::RawJson(json!({ "cmd": "chessMove", "move": mv })));
                } else if let Some(rest) = s.strip_prefix("__send_go__:") {
                    self.send(ClientMsg::RawJson(json!({ "cmd": "goMove", "move": rest })));
                } else if let Some(b64) = s.strip_prefix("__send_bin__:") {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                        self.send(ClientMsg::Binary(bytes));
                    }
                } else if !s.starts_with("__") {
                    debug_log(&format!("Unhandled server frame: {s}"));
                }
            }
        }
    }

    fn push_or_update_server_menu(self: &Rc<Self>, raw: &Value, bring_to_top: bool) {
        let v = raw.get("menu").filter(|x| x.is_object()).unwrap_or(raw);
        let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        let prefer_main = self.config.borrow().general.prefer_main_menu_on_login;
        let in_login_burst = self
            .connected_at
            .borrow()
            .map(|t| t.elapsed().as_secs() < 6)
            .unwrap_or(false);
        let was_new;
        let is_top;
        {
            let mut stack = self.menu_stack.borrow_mut();
            if let Some(pos) = stack.iter().position(|m| m.id == id) {
                was_new = false;
                stack[pos].apply_update(v);
                if bring_to_top && pos + 1 != stack.len() {
                    let m = stack.remove(pos);
                    stack.push(m);
                }
            } else {
                was_new = true;
                let model = MenuModel::from_json(v);
                // Client enhancement: qcsalon.net sends 2800 (Main menu) then 2808 (Actions menu) at login.
                // Place lobby 2808 underneath 2800 so Create/Join/Options is immediately visible (Alt+Shift+M swaps!).
                let is_lobby_actions = id == 2808
                    && !model.items.iter().any(|i| i.value == "+10" || i.value == "+113");
                if prefer_main
                    && !bring_to_top
                    && in_login_burst
                    && is_lobby_actions
                    && stack.last().map(|m| m.id == 2800).unwrap_or(false)
                {
                    let idx = stack.len().saturating_sub(1);
                    stack.insert(idx, model);
                } else {
                    stack.push(model);
                }
            }
            is_top = stack.last().map(|m| m.id == id).unwrap_or(false);
        }
        if was_new && is_top {
            self.typeahead.borrow_mut().clear();
            self.audio.play_ui("menuopen");
        }
        self.render_menu();
        if is_top {
            self.focus_menu_selected();
            if was_new {
                self.announce_selected_menu_item(false);
            }
        }
    }
}

fn build_menu_row(
    assets: &AssetStore,
    dark: bool,
    idx: usize,
    item: &MenuItem,
    col0_group: &gtk4::SizeGroup,
) -> ListBoxRow {
    let row = ListBoxRow::new();
    row.add_css_class(&format!("qcgc-item-{idx}"));
    row.set_selectable(!item.skip);
    row.set_activatable(!item.disabled && !item.skip);
    if !item.tooltip.is_empty() {
        row.set_tooltip_text(Some(&item.tooltip));
    }

    let hbox = GtkBox::new(Orientation::Horizontal, 8);
    hbox.set_margin_top(0);
    hbox.set_margin_bottom(0);
    hbox.set_margin_start(4);
    hbox.set_margin_end(4);

    if let Some(img_name) = item.images.first() {
        if let Some(bytes) = assets.load_svg(img_name, dark) {
            let stream = gtk4::gio::MemoryInputStream::from_bytes(&glib::Bytes::from(&bytes));
            if let Ok(pixbuf) = gdk_pixbuf_from_stream(&stream, 20, 20) {
                let tex = gdk::Texture::for_pixbuf(&pixbuf);
                let img = Image::from_paintable(Some(&tex));
                img.set_pixel_size(20);
                hbox.append(&img);
            }
        }
    }

    let prefix = if item.checkable {
        if item.checked { "[x] " } else { "[ ] " }
    } else {
        ""
    };
    let cols = item.display_columns();
    if cols.len() <= 1 {
        let lbl = Label::new(Some(&format!("{prefix}{}", cols.first().map(String::as_str).unwrap_or(""))));
        lbl.set_xalign(0.0);
        lbl.set_hexpand(true);
        hbox.append(&lbl);
    } else {
        let left = Label::new(Some(&format!("{prefix}{}", cols[0])));
        left.set_xalign(0.0);
        col0_group.add_widget(&left);
        hbox.append(&left);
        let rest_txt = cols[1..].join("  ");
        let right = Label::new(Some(&rest_txt));
        right.set_xalign(0.0);
        right.set_hexpand(true);
        hbox.append(&right);
    }

    let accessible_name = item.accessible_announcement(None);
    row.update_property(&[gtk4::accessible::Property::Label(&accessible_name)]);
    row.set_child(Some(&hbox));
    row
}

/// Returns true when keyboard focus is on `container` itself or any descendant widget (needed for GTK4 `ListBoxRow`).
fn focus_is_within(window: &Window, container: &impl IsA<gtk4::Widget>) -> bool {
    let mut cur = GtkWindowExt::focus(window);
    let target = container.as_ref();
    while let Some(w) = cur {
        if w == *target {
            return true;
        }
        cur = w.parent();
    }
    false
}

fn gdk_pixbuf_from_stream(
    stream: &gtk4::gio::MemoryInputStream,
    w: i32,
    h: i32,
) -> Result<gtk4::gdk_pixbuf::Pixbuf, glib::Error> {
    gtk4::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        stream,
        w,
        h,
        true,
        gtk4::gio::Cancellable::NONE,
    )
}

fn copy_to_clipboard(window: &Window, text: &str) {
    let cb = WidgetExt::display(window).clipboard();
    cb.set_text(text);
}

fn handle_connect4_request(data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(data).ok()?;
    let rows = v.get("board")?.as_array()?;
    let mut board = [[0u8; 7]; 6];
    for (r, row) in rows.iter().take(6).enumerate() {
        for (c, cell) in row.as_array()?.iter().take(7).enumerate() {
            board[r][c] = cell.as_u64().unwrap_or(0) as u8;
        }
    }
    let player = v.get("player").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
    let depth = v.get("depth").and_then(|x| x.as_u64()).unwrap_or(4) as u8;
    games_ai::connect4_best_move(&board, player, depth).map(|col| col.to_string())
}

fn handle_reversi_request(data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(data).ok()?;
    let rows = v.get("board")?.as_array()?;
    let mut board = [[0u8; 8]; 8];
    for (r, row) in rows.iter().take(8).enumerate() {
        for (c, cell) in row.as_array()?.iter().take(8).enumerate() {
            board[r][c] = cell.as_u64().unwrap_or(0) as u8;
        }
    }
    let player = v.get("player").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
    let depth = v.get("depth").and_then(|x| x.as_u64()).unwrap_or(3) as u8;
    games_ai::reversi_best_move(&board, player, depth).map(|(r, c)| format!("{r},{c}"))
}

fn compute_default_window_size(app: &Application) -> (i32, i32) {
    if let Some(display) = gdk::Display::default() {
        let monitors = display.monitors();
        if let Some(obj) = monitors.item(0) {
            if let Ok(mon) = obj.downcast::<gdk::Monitor>() {
                let geom = mon.geometry();
                let w = ((geom.width() * 80) / 100).max(640);
                let h = ((geom.height() * 80) / 100).max(480);
                return (w, h);
            }
        }
    }
    let _ = app;
    (1024, 720)
}

pub fn build_ui(app: &Application, initial_config: Config) {
    let assets = AssetStore::discover();
    let lang = if initial_config.general.locale.trim().is_empty() {
        detect_system_lang()
    } else {
        initial_config.general.locale.clone()
    };
    let tr = Rc::new(RefCell::new(Translations::load(&assets.primary_dir(), &lang)));

    let speech = SpeechEngine::start(SpeechSettings {
        engine: initial_config.speech.engine.clone(),
        voice: initial_config.speech.voice.clone(),
        volume: initial_config.speech.volume,
        rate: initial_config.speech.rate,
        pitch: initial_config.speech.pitch,
        braille_enabled: initial_config.speech.braille,
    });
    let audio = AudioEngine::start(assets.clone(), initial_config.audio.clone());
    let history = Rc::new(RefCell::new(HistoryManager::from_config(&initial_config)));
    let config = Rc::new(RefCell::new(initial_config));

    let (event_tx, event_rx): (UnboundedSender<ServerEvent>, UnboundedReceiver<ServerEvent>) =
        mpsc::unbounded_channel();

    let (def_w, def_h) = compute_default_window_size(app);
    let tr_ref = tr.borrow();
    let cfg_ref = config.borrow();
    let iface = cfg_ref.active_interface();

    let init_w = if iface.window_width > 0 { iface.window_width.max(640) } else { def_w };
    let init_h = if iface.window_height > 0 { iface.window_height.max(480) } else { def_h };

    let window = Window::builder()
        .application(app)
        .title(tr_ref.fmt_plain("winTitle1", &[CLIENT_VERSION]))
        .default_width(init_w)
        .default_height(init_h)
        .build();
    window.add_css_class("qcgc-main");

    let css_provider = CssProvider::new();
    gtk4::style_context_add_provider_for_display(
        &WidgetExt::display(&window),
        &css_provider,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let root = GtkBox::new(Orientation::Vertical, 2);
    root.set_margin_top(2);
    root.set_margin_bottom(2);
    root.set_margin_start(2);
    root.set_margin_end(2);

    // Exact Windows QCGC MainWindow structure (`FUN_1400665c0`):
    // Splitter(History, Menu), horizontal(ChatEntry max_len=4095, ActivityIndicator), hidden Live region.
    let hist_box = GtkBox::new(Orientation::Vertical, 1);
    let view_label = Label::with_mnemonic(&tr_ref.get_gtk("history"));
    view_label.add_css_class("qcgc-pane-hdr");
    view_label.set_halign(Align::Start);
    view_label.set_xalign(0.0);
    let history_view = TextView::new();
    history_view.add_css_class("qcgc-history");
    history_view.set_editable(false);
    history_view.set_cursor_visible(true);
    history_view.set_wrap_mode(WrapMode::WordChar);
    history_view.set_left_margin(4);
    history_view.set_right_margin(4);
    history_view.set_top_margin(2);
    history_view.set_bottom_margin(2);
    history_view.update_property(&[gtk4::accessible::Property::Label(
        &tr_ref.get_plain("history"),
    )]);
    view_label.set_mnemonic_widget(Some(&history_view));
    let hist_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Automatic)
        .vscrollbar_policy(PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .child(&history_view)
        .build();
    hist_scroll.add_css_class("qcgc-pane");
    hist_box.append(&view_label);
    hist_box.append(&hist_scroll);

    let menu_box = GtkBox::new(Orientation::Vertical, 1);
    let menu_label = Label::with_mnemonic(&tr_ref.get_gtk("menulbl"));
    menu_label.add_css_class("qcgc-pane-hdr");
    menu_label.set_halign(Align::Start);
    menu_label.set_xalign(0.0);
    let menu_list = ListBox::new();
    menu_list.add_css_class("qcgc-menu");
    menu_list.set_selection_mode(SelectionMode::Single);
    menu_list.set_activate_on_single_click(false);
    menu_list.update_property(&[gtk4::accessible::Property::Label(
        &tr_ref.get_plain("menulbl"),
    )]);
    menu_label.set_mnemonic_widget(Some(&menu_list));
    let menu_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Automatic)
        .vscrollbar_policy(PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .child(&menu_list)
        .build();
    menu_scroll.add_css_class("qcgc-pane");
    menu_box.append(&menu_label);
    menu_box.append(&menu_scroll);

    let paned = Paned::new(Orientation::Horizontal);
    paned.set_vexpand(true);
    paned.set_hexpand(true);
    if iface.splitter.invert {
        paned.set_start_child(Some(&menu_box));
        paned.set_end_child(Some(&hist_box));
    } else {
        paned.set_start_child(Some(&hist_box));
        paned.set_end_child(Some(&menu_box));
    }
    let split_pos = if iface.splitter.position > 0 {
        iface.splitter.position.max(180)
    } else {
        init_w / 2
    };
    paned.set_position(split_pos);
    root.append(&paned);

    // Bottom Chat bar + ActivityIndicator spinner (matching `FUN_1400665c0`).
    let chat_row = GtkBox::new(Orientation::Horizontal, 4);
    let chat_lbl = Label::with_mnemonic(&tr_ref.get_gtk("chat"));
    chat_lbl.add_css_class("qcgc-pane-hdr");
    let chat_entry = Entry::new();
    chat_entry.add_css_class("qcgc-chat");
    chat_entry.set_hexpand(true);
    chat_entry.set_max_length(4095);
    chat_entry.update_property(&[gtk4::accessible::Property::Label(&tr_ref.get_plain("chat"))]);
    chat_lbl.set_mnemonic_widget(Some(&chat_entry));
    let activity_spinner = Spinner::new();
    activity_spinner.set_tooltip_text(Some("Connection activity"));
    chat_row.append(&chat_lbl);
    chat_row.append(&chat_entry);
    chat_row.append(&activity_spinner);
    root.append(&chat_row);

    // Visually hidden AT-SPI2 live region for Orca announcements
    let live_label = Label::new(Some(""));
    live_label.add_css_class("qcgc-live");
    live_label.set_height_request(1);
    live_label.set_opacity(0.0);
    live_label.set_can_focus(false);
    live_label.set_halign(Align::Start);
    live_label.update_property(&[gtk4::accessible::Property::Label("Live region")]);
    root.append(&live_label);

    let open_max = cfg_ref.general.open_maximized;
    let open_full = cfg_ref.general.open_fullscreen;
    let auto_login = cfg_ref.general.auto_login;
    let saved_login = cfg_ref.login.clone();
    let saved_pass = cfg_ref.password.clone();
    drop(tr_ref);
    drop(cfg_ref);

    window.set_child(Some(&root));
    if open_max {
        window.maximize();
    }
    if open_full {
        window.fullscreen();
    }

    let state = Rc::new(AppState {
        config,
        tr,
        assets,
        speech,
        audio,
        history,
        menu_stack: RefCell::new(Vec::new()),
        typeahead: RefCell::new(TypeaheadState::default()),
        active_vol_bus: Cell::new(0),
        conn: RefCell::new(None),
        event_tx,
        arcade_password: RefCell::new(String::new()),
        lua_host: RefCell::new(None),
        chat_sent_history: RefCell::new(Vec::new()),
        chat_hist_cursor: Cell::new(None),
        tooltip_timer: RefCell::new(None),
        rebuilding_menu: Cell::new(false),
        connected: Cell::new(false),
        connecting: Cell::new(false),
        connected_at: RefCell::new(None),
        last_error: RefCell::new(String::new()),
        search_query: RefCell::new(String::new()),
        search_in_menu: Cell::new(false),
        current_server_label: RefCell::new(String::new()),
        allow_quit: Cell::new(false),
        css_provider,
        window: window.clone(),
        paned,
        view_label,
        history_view: history_view.clone(),
        menu_label,
        menu_list: menu_list.clone(),
        chat_entry: chat_entry.clone(),
        activity_spinner,
        live_label,
    });

    // Persist window size / splitter changes cleanly on close.
    {
        let s = state.clone();
        chat_entry.connect_activate(move |entry| {
            let txt = entry.text().to_string();
            entry.set_text("");
            if txt.trim().is_empty() {
                return;
            }
            s.chat_sent_history.borrow_mut().push(txt.clone());
            s.chat_hist_cursor.set(None);
            if s.connected.get() {
                s.send(ClientMsg::Chat(txt));
            } else {
                s.push_system_message(&format!("(offline) {txt}"));
            }
        });
    }

    {
        let s = state.clone();
        menu_list.connect_row_selected(move |_, row| {
            if s.rebuilding_menu.get() {
                return;
            }
            if let Some(r) = row {
                let idx = r.index();
                if idx >= 0 {
                    if let Some(m) = s.menu_stack.borrow_mut().last_mut() {
                        m.selected = idx as usize;
                    }
                    s.announce_selected_menu_item(true);
                }
            }
        });
    }
    {
        let s = state.clone();
        menu_list.connect_row_activated(move |_, row| {
            let idx = row.index();
            if idx >= 0 {
                if let Some(m) = s.menu_stack.borrow_mut().last_mut() {
                    m.selected = idx as usize;
                }
                s.activate_selected_menu_item();
            }
        });
    }

    // Capture-phase keyboard handler: EXACT 31 accelerators + local menu inline keys + keyInMenu + 500ms typeahead.
    let key_ctrl = EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let s = state.clone();
        key_ctrl.connect_key_pressed(move |_, keyval, _keycode, mod_state| {
            let kv = keyval.into_glib();
            let mods = Modifiers {
                shift: mod_state.contains(gdk::ModifierType::SHIFT_MASK),
                ctrl: mod_state.contains(gdk::ModifierType::CONTROL_MASK),
                alt: mod_state.contains(gdk::ModifierType::ALT_MASK),
                meta: mod_state.contains(gdk::ModifierType::SUPER_MASK)
                    || mod_state.contains(gdk::ModifierType::META_MASK),
            };
            // Context / Menu key (`Menu` or `Shift+F10` or `Ctrl+Shift+O`) opens local menu.
            if kv == 0xFF67 || (mods.shift && !mods.ctrl && !mods.alt && kv == 0xFFC7) {
                s.open_local_menu(0);
                return glib::Propagation::Stop;
            }
            let Some(lkey) = logical_key_from_gdk_keyval(kv) else {
                return glib::Propagation::Proceed;
            };
            if mods.ctrl && mods.shift && !mods.alt && matches!(lkey, LogicalKey::Char('o' | 'O')) {
                s.open_local_menu(0);
                return glib::Propagation::Stop;
            }

            // Forward raw key presses into active Lua arcade game only when NOT typing in chat or navigating local menus.
            let typing_chat = focus_is_within(&s.window, &s.chat_entry);
            let in_local_menu = s.menu_stack.borrow().last().map(|m| m.id < 0).unwrap_or(false);
            if !typing_chat && !in_local_menu {
                if let Some(ref host) = *s.lua_host.borrow() {
                    if let Some(code) = encode_server_key(lkey, mods) {
                        host.input.key_down(code);
                    }
                }
            }

            // 1. Exact QCGC MainWindow accelerator table + non-conflicting client enhancements.
            if !mods.ctrl && !mods.alt && !mods.meta && lkey == LogicalKey::F(3)
                && !s.search_query.borrow().is_empty()
            {
                s.repeat_pane_search(!mods.shift);
                return glib::Propagation::Stop;
            }
            if let Some(accel) = match_accelerator(lkey, mods) {
                s.handle_accel(accel);
                return glib::Propagation::Stop;
            }

            // 1.5. Exact Windows QCGC Tab / Shift+Tab pane navigation (`FUN_1400733f0`):
            // History -> Menu -> Chat -> History (NEVER Tab row-by-row inside MenuListCtrl!).
            let in_menu = focus_is_within(&s.window, &s.menu_list);
            let in_chat = focus_is_within(&s.window, &s.chat_entry);
            let in_history = focus_is_within(&s.window, &s.history_view);
            if !mods.ctrl && !mods.alt && !mods.meta && lkey == LogicalKey::Tab {
                if mods.shift {
                    if in_menu {
                        s.history_view.grab_focus();
                    } else if in_chat {
                        s.focus_menu_selected();
                    } else {
                        s.chat_entry.grab_focus();
                    }
                } else if in_menu {
                    s.chat_entry.grab_focus();
                } else if in_chat {
                    s.history_view.grab_focus();
                } else {
                    s.focus_menu_selected();
                }
                return glib::Propagation::Stop;
            }

            // 2. Chat entry local recall (Up/Down/Escape).
            if in_chat {
                if mods.is_empty() && lkey == LogicalKey::Escape {
                    s.focus_menu_selected();
                    return glib::Propagation::Stop;
                }
                if mods.is_empty() && matches!(lkey, LogicalKey::Up | LogicalKey::Down) {
                    let hist = s.chat_sent_history.borrow();
                    if !hist.is_empty() {
                        let next_idx = match (lkey, s.chat_hist_cursor.get()) {
                            (LogicalKey::Up, None) => Some(hist.len() - 1),
                            (LogicalKey::Up, Some(i)) => Some(i.saturating_sub(1)),
                            (LogicalKey::Down, Some(i)) if i + 1 < hist.len() => Some(i + 1),
                            (LogicalKey::Down, _) => None,
                            _ => None,
                        };
                        s.chat_hist_cursor.set(next_idx);
                        let val = next_idx.map(|i| hist[i].as_str()).unwrap_or("");
                        s.chat_entry.set_text(val);
                        s.chat_entry.set_position(-1);
                        return glib::Propagation::Stop;
                    }
                }
                return glib::Propagation::Proceed;
            }

            // Keep unused warning quiet for in_history while documenting pane check.
            let _ = in_history;

            // 3. MenuListCtrl exact key handling (`FUN_1400733f0`, `FUN_140027700`, `FUN_140028050`, `FUN_140073dc0`).
            if in_menu {
                let top_opt = s.active_menu();
                if let Some(top) = top_opt {
                    // Local menu inline keys (Left/Right volumes/delays, Delete/Ctrl+Up/Down on Views).
                    if top.is_local
                        && s.handle_local_menu_key(top.id, top.selected, lkey, mods)
                    {
                        return glib::Propagation::Stop;
                    }

                    // Enter / Escape without modifiers.
                    if mods.is_empty() && matches!(lkey, LogicalKey::Return | LogicalKey::NumpadEnter) {
                        s.activate_selected_menu_item();
                        return glib::Propagation::Stop;
                    }
                    if mods.is_empty() && lkey == LogicalKey::Escape {
                        if top.is_local {
                            s.pop_top_menu();
                        } else if s.connected.get() {
                            s.send(ClientMsg::MenuSelect {
                                id: top.id,
                                index: Some(-1),
                                value: None,
                            });
                            if !top.persist {
                                s.pop_top_menu_silent();
                            }
                        }
                        return glib::Propagation::Stop;
                    }

                    // Arrow navigation (Up/Down + Shift=Home/End; Left/Right when cols > 1).
                    if !mods.alt && !mods.ctrl {
                        match lkey {
                            LogicalKey::Up | LogicalKey::Down | LogicalKey::Home | LogicalKey::End => {
                                let (new_idx, hit_bound) = {
                                    let mut stack = s.menu_stack.borrow_mut();
                                    if let Some(m) = stack.last_mut() {
                                        if mods.shift || lkey == LogicalKey::Home || lkey == LogicalKey::End {
                                            let target = if lkey == LogicalKey::Up || lkey == LogicalKey::Home {
                                                0
                                            } else {
                                                m.items.len().saturating_sub(1)
                                            };
                                            m.jump_to(target)
                                        } else {
                                            let cols = m.columns as isize;
                                            let d = if lkey == LogicalKey::Up { -cols } else { cols };
                                            m.move_selection(d)
                                        }
                                    } else {
                                        (0, true)
                                    }
                                };
                                if hit_bound {
                                    s.audio.play_ui("menubounds");
                                } else {
                                    s.rebuilding_menu.set(true);
                                    if let Some(row) = s.menu_list.row_at_index(new_idx as i32) {
                                        s.menu_list.select_row(Some(&row));
                                        row.grab_focus();
                                    }
                                    s.rebuilding_menu.set(false);
                                    s.announce_selected_menu_item(true);
                                }
                                return glib::Propagation::Stop;
                            }
                            LogicalKey::Left | LogicalKey::Right if top.columns > 1 => {
                                let d = if lkey == LogicalKey::Left { -1 } else { 1 };
                                let (new_idx, hit_bound) = s
                                    .menu_stack
                                    .borrow_mut()
                                    .last_mut()
                                    .map(|m| m.move_selection(d))
                                    .unwrap_or((0, true));
                                if hit_bound {
                                    s.audio.play_ui("menubounds");
                                } else {
                                    s.rebuilding_menu.set(true);
                                    if let Some(row) = s.menu_list.row_at_index(new_idx as i32) {
                                        s.menu_list.select_row(Some(&row));
                                        row.grab_focus();
                                    }
                                    s.rebuilding_menu.set(false);
                                    s.announce_selected_menu_item(true);
                                }
                                return glib::Propagation::Stop;
                            }
                            _ => {}
                        }
                    }

                    // 500ms multi-char typeahead letter navigation (`FUN_140073dc0`).
                    if mods.is_empty() && !top.pass_keys && top.letter_navigation {
                        if let LogicalKey::Char(ch) = lkey {
                            if top.quick_select && ('1'..='9').contains(&ch) {
                                let target = (ch as u8 - b'1') as usize;
                                let valid = top
                                    .items
                                    .get(target)
                                    .map(|it| !it.skip && !it.disabled)
                                    .unwrap_or(false);
                                if valid {
                                    if let Some(m) = s.menu_stack.borrow_mut().last_mut() {
                                        m.selected = target;
                                    }
                                    s.rebuilding_menu.set(true);
                                    if let Some(row) = s.menu_list.row_at_index(target as i32) {
                                        s.menu_list.select_row(Some(&row));
                                        row.grab_focus();
                                    }
                                    s.rebuilding_menu.set(false);
                                    s.activate_selected_menu_item();
                                    return glib::Propagation::Stop;
                                }
                            }
                            let prefix = {
                                let mut ta = s.typeahead.borrow_mut();
                                ta.push(ch, Instant::now()).to_string()
                            };
                            let prefer_cur = prefix.chars().count() > 1;
                            let found = s
                                .menu_stack
                                .borrow_mut()
                                .last_mut()
                                .and_then(|m| m.find_by_prefix(&prefix, prefer_cur));
                            if let Some(idx) = found {
                                s.rebuilding_menu.set(true);
                                if let Some(row) = s.menu_list.row_at_index(idx as i32) {
                                    s.menu_list.select_row(Some(&row));
                                    row.grab_focus();
                                }
                                s.rebuilding_menu.set(false);
                                s.announce_selected_menu_item(true);
                                return glib::Propagation::Stop;
                            }
                            if !top.is_local && s.connected.get() {
                                if let Some(code) = encode_server_key(lkey, mods) {
                                    if top.pass_keys {
                                        s.send(ClientMsg::KeyInMenu {
                                            id: top.id,
                                            index: top.selected as i32,
                                            key: code,
                                            value: top
                                                .current()
                                                .map(|i| i.value.clone())
                                                .unwrap_or_default(),
                                        });
                                    } else {
                                        s.send(ClientMsg::Key(code));
                                    }
                                    return glib::Propagation::Stop;
                                }
                            } else {
                                s.audio.play_ui("menubounds");
                                return glib::Propagation::Stop;
                            }
                        }
                    }

                    // Server key routing matching FUN_1400733f0:
                    // `passKeys == true` -> `keyInMenu`; `passKeys == false` -> `key`.
                    if !top.is_local
                        && s.connected.get()
                        && (top.pass_keys
                            || mods.ctrl
                            || mods.alt
                            || mods.shift
                            || matches!(
                                lkey,
                                LogicalKey::F(_)
                                    | LogicalKey::Left
                                    | LogicalKey::Right
                                    | LogicalKey::Space
                                    | LogicalKey::Backspace
                                    | LogicalKey::Delete
                            ))
                    {
                        if let Some(code) = encode_server_key(lkey, mods) {
                            let space_on_toggle = lkey == LogicalKey::Space
                                && top.current().map(|i| i.checkable).unwrap_or(false);
                            if top.pass_keys || space_on_toggle {
                                s.send(ClientMsg::KeyInMenu {
                                    id: top.id,
                                    index: top.selected as i32,
                                    key: code,
                                    value: top.current().map(|i| i.value.clone()).unwrap_or_default(),
                                });
                            } else {
                                s.send(ClientMsg::Key(code));
                            }
                            return glib::Propagation::Stop;
                        }
                    }
                } else if s.connected.get() {
                    // Exact FUN_1400733f0: when menu_stack is EMPTY (e.g. after closeMenu id=0 upon
                    // joining a table), forward ALL non-Tab keys (Enter, B, Shift+B, Alt+O, arrows,
                    // Space, F-keys) directly to the server as `{"cmd":"key","key":code}`.
                    if let Some(code) = encode_server_key(lkey, mods) {
                        s.send(ClientMsg::Key(code));
                        return glib::Propagation::Stop;
                    }
                }
            }

            // 4. Function keys from elsewhere in the window.
            if s.connected.get() && matches!(lkey, LogicalKey::F(_)) {
                if let Some(code) = encode_server_key(lkey, mods) {
                    s.send(ClientMsg::Key(code));
                    return glib::Propagation::Stop;
                }
            }

            glib::Propagation::Proceed
        });
    }
    {
        let s = state.clone();
        key_ctrl.connect_key_released(move |_, keyval, _keycode, mod_state| {
            let typing_chat = focus_is_within(&s.window, &s.chat_entry);
            let in_local_menu = s.menu_stack.borrow().last().map(|m| m.id < 0).unwrap_or(false);
            if !typing_chat && !in_local_menu {
                if let Some(ref host) = *s.lua_host.borrow() {
                    if let Some(lkey) = logical_key_from_gdk_keyval(keyval.into_glib()) {
                        let mods = Modifiers {
                            shift: mod_state.contains(gdk::ModifierType::SHIFT_MASK),
                            ctrl: mod_state.contains(gdk::ModifierType::CONTROL_MASK),
                            alt: mod_state.contains(gdk::ModifierType::ALT_MASK),
                            meta: mod_state.contains(gdk::ModifierType::SUPER_MASK),
                        };
                        if let Some(code) = encode_server_key(lkey, mods) {
                            host.input.key_up(code);
                        }
                    }
                }
            }
        });
    }
    window.add_controller(key_ctrl);

    // Close confirmation matching `confirmquit` + save window/splitter dimensions.
    {
        let s = state.clone();
        window.connect_close_request(move |win| {
            if s.allow_quit.get()
                || !s.connected.get()
                || !s.config.borrow().general.confirm_on_quit
            {
                {
                    let mut cfg = s.config.borrow_mut();
                    let iface = cfg.active_interface_mut();
                    if !win.is_maximized() && !win.is_fullscreen() {
                        iface.window_width = win.width();
                        iface.window_height = win.height();
                    }
                    iface.splitter.position = s.paned.position();
                    let _ = cfg.save();
                }
                if let Some(conn) = s.conn.borrow_mut().take() {
                    conn.disconnect();
                }
                if let Some(mut host) = s.lua_host.borrow_mut().take() {
                    host.stop();
                }
                s.audio.shutdown();
                s.speech.shutdown();
                return glib::Propagation::Proceed;
            }
            let s2 = s.clone();
            let v = json!({
                "title": s.tr.borrow().get_plain("winTitle1").replace("{}", CLIENT_VERSION),
                "message": s.tr.borrow().get_plain("confirmquit"),
                "flags": 0x0A,
            });
            show_message_box(
                win,
                &v,
                s.dialog_speech(),
                Rc::new(move |res| {
                    if res == 2 {
                        s2.allow_quit.set(true);
                        s2.window.close();
                    }
                }),
            );
            glib::Propagation::Stop
        });
    }

    // Pump ServerEvent channel onto GTK main thread (16ms tick)
    {
        let s = state.clone();
        let mut rx = event_rx;
        glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
            while let Ok(ev) = rx.try_recv() {
                s.handle_server_event(ev);
            }
            glib::ControlFlow::Continue
        });
    }

    state.apply_theme_and_css();
    state.render_history();
    // Leave MenuListCtrl EMPTY at startup/while connecting (exact Windows QCGC behavior).
    state.render_menu();
    window.present();

    if state.config.borrow().general.auto_check_updates {
        let s_upd = state.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || {
            s_upd.check_for_updates(true);
        });
    }

    if auto_login && !saved_login.is_empty() && !saved_pass.is_empty() {
        state.start_login(ConnectSubmission {
            username: saved_login,
            password: saved_pass,
            remember_password: true,
            auto_login: true,
        });
    } else {
        state.prompt_connect(None);
    }
}
