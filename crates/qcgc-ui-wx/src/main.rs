//! Cross-platform `wxDragon` (wxWidgets) client for QuentinC's Playroom (qcsalon.net).
//! Builds natively on Windows (Win32 + NVDA/JAWS), Linux (GTK3 + Orca/AT-SPI), and macOS
//! (Cocoa + VoiceOver) over the shared `qcgc-core` engine.

#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod dialogs;
mod wx_keys;

use crate::dialogs::{
    ConnectSubmission, desktop_notify, open_browser_html, open_browser_url, show_about_dialog,
    show_connect_dialog, show_message_box, show_prompt_dialog, show_prompt_number_dialog,
    show_readonly_text_dialog, show_update_dialog,
};
use crate::wx_keys::{logical_key_from_wx_event, modifiers_from_wx};

use base64::Engine as _;
use qcgc_core::assets::{AssetStore, sanitize_rel_path, sha256_hex};
use qcgc_core::audio::{AudioBus, AudioEngine};
use qcgc_core::config::{
    CHANNEL_COLORS_DARK, CHANNEL_COLORS_LIGHT, ColorScheme, Config, InterfaceConfig,
    PREDEF_COLORS_DARK, PREDEF_COLORS_LIGHT, ViewConfig,
};
use qcgc_core::games_ai;
use qcgc_core::history::{CursorMove, HistoryManager, extract_first_url};
use qcgc_core::i18n::{Translations, detect_system_lang};
use qcgc_core::keymap::{
    AccelAction, LogicalKey, chat_recall_selection, encode_server_key, match_accelerator,
    should_forward_text_key,
};
use qcgc_core::local_menus::{
    MENU_AUDIO, MENU_AUDIO_DEV_NOTIF, MENU_AUDIO_DEV_SOUND, MENU_AUDIO_DEV_STREAMS,
    MENU_CHANNEL_BASE, MENU_CHANNELS, MENU_COLOURS, MENU_INTERFACE, MENU_OFFLINE, MENU_PROFILES,
    MENU_ROOT_LOCAL, MENU_SPEECH, MENU_VIEW_BASE, MENU_VIEWS, build_local_menu_model,
};
use qcgc_core::lua_engine::LuaGameHost;
use qcgc_core::menu_model::{MenuItem, MenuModel, TypeaheadState, resolve_color_name};
use qcgc_core::protocol::{
    CLIENT_VERSION, ClientMsg, ConnectionHandle, LoginCredentials, ServerEvent, debug_log,
    unix_now,
};
use qcgc_core::speech::{SpeechEngine, SpeechSettings};
use qcgc_core::updater::{
    UpdateInfo, check_github_update_async, check_github_update_blocking, download_file_async,
};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use wxdragon::keycode::{WXK_MENU, WXK_WINDOWS_MENU};
use wxdragon::prelude::*;
use wxdragon::widgets::textctrl::TextAttr;

fn parse_hex_colour(hex: &str, fallback: Colour) -> Colour {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return fallback;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok();
    let g = u8::from_str_radix(&h[2..4], 16).ok();
    let b = u8::from_str_radix(&h[4..6], 16).ok();
    match (r, g, b) {
        (Some(r), Some(g), Some(b)) => Colour::new(r, g, b, 255),
        _ => fallback,
    }
}

fn copy_to_clipboard(text: &str) {
    let cb = Clipboard::get();
    let _ = cb.set_text(text);
}

/// On Linux (wxGTK3), `wxListBox::SetSelection` calls `gtk_tree_selection_select_iter`
/// without moving the `GtkTreeView` keyboard cursor, so AT-SPI2 never emits
/// `active-descendant-changed` / `state-changed:focused` to screen readers (Linda / Orca),
/// and `set_name` only labels the outer `GtkScrolledWindow` rather than the inner `table`.
#[cfg(target_os = "linux")]
mod linux_a11y {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::ptr;
    use wxdragon::prelude::{ListBox, WxWidget};

    unsafe extern "C" {
        fn wxd_Window_GetHandle(window: *mut c_void) -> *mut c_void;
        fn gtk_bin_get_child(bin: *mut c_void) -> *mut c_void;
        fn gtk_tree_view_get_type() -> usize;
        fn g_type_check_instance_is_a(instance: *mut c_void, iface_type: usize) -> c_int;
        fn gtk_tree_path_new_from_indices(first_index: c_int, ...) -> *mut c_void;
        fn gtk_tree_view_set_cursor(
            tree_view: *mut c_void,
            path: *mut c_void,
            focus_column: *mut c_void,
            start_editing: c_int,
        );
        fn gtk_tree_path_free(path: *mut c_void);
        fn gtk_widget_get_accessible(widget: *mut c_void) -> *mut c_void;
        fn atk_object_set_name(accessible: *mut c_void, name: *const c_char);
    }

    unsafe fn listbox_treeview(list: &ListBox) -> *mut c_void {
        let wx_ptr = list.handle_ptr() as *mut c_void;
        if wx_ptr.is_null() {
            return ptr::null_mut();
        }
        let scrolled = unsafe { wxd_Window_GetHandle(wx_ptr) };
        if scrolled.is_null() {
            return ptr::null_mut();
        }
        let child = unsafe { gtk_bin_get_child(scrolled) };
        if child.is_null() {
            return ptr::null_mut();
        }
        if unsafe { g_type_check_instance_is_a(child, gtk_tree_view_get_type()) } != 0 {
            child
        } else {
            ptr::null_mut()
        }
    }

    pub fn sync_listbox_cursor(list: &ListBox, idx: usize) {
        unsafe {
            let tv = listbox_treeview(list);
            if tv.is_null() {
                return;
            }
            let path = gtk_tree_path_new_from_indices(idx as c_int, -1 as c_int);
            if !path.is_null() {
                gtk_tree_view_set_cursor(tv, path, ptr::null_mut(), 0);
                gtk_tree_path_free(path);
            }
        }
    }

    pub fn set_listbox_accessible_name(list: &ListBox, name: &str) {
        let Ok(c_name) = CString::new(name) else {
            return;
        };
        unsafe {
            let tv = listbox_treeview(list);
            if tv.is_null() {
                return;
            }
            let atk = gtk_widget_get_accessible(tv);
            if !atk.is_null() {
                atk_object_set_name(atk, c_name.as_ptr());
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod linux_a11y {
    use wxdragon::prelude::ListBox;
    pub fn sync_listbox_cursor(_list: &ListBox, _idx: usize) {}
    pub fn set_listbox_accessible_name(_list: &ListBox, _name: &str) {}
}

struct AppState {
    config: Rc<RefCell<Config>>,
    tr: Rc<RefCell<Translations>>,
    assets: AssetStore,
    speech: SpeechEngine,
    audio: AudioEngine,
    history: Rc<RefCell<HistoryManager>>,
    menu_stack: RefCell<Vec<MenuModel>>,
    typeahead: RefCell<TypeaheadState>,
    active_vol_bus: Cell<u8>,
    conn: RefCell<Option<ConnectionHandle>>,
    event_tx: UnboundedSender<ServerEvent>,
    arcade_password: RefCell<String>,
    lua_host: RefCell<Option<LuaGameHost>>,
    chat_sent_history: RefCell<Vec<String>>,
    chat_hist_cursor: Cell<Option<usize>>,
    rebuilding_menu: Cell<bool>,
    connected: Cell<bool>,
    connecting: Cell<bool>,
    window_active: Cell<bool>,
    connected_at: RefCell<Option<Instant>>,
    last_error: RefCell<String>,
    search_query: RefCell<String>,
    search_in_menu: Cell<bool>,
    current_server_label: RefCell<String>,
    allow_quit: Cell<bool>,
    rendered_view_idx: Cell<Option<usize>>,
    rendered_count: Cell<usize>,
    rendered_first_text: RefCell<String>,
    rendered_disable_colors: Cell<bool>,
    theme_rev: Cell<u64>,
    rendered_theme_rev: Cell<u64>,

    // Native wxWidgets controls matching FUN_1400665c0 hierarchy
    frame: Frame,
    main_panel: Panel,
    splitter: SplitterWindow,
    view_label: StaticText,
    history_ctrl: TextCtrl,
    menu_label: StaticText,
    menu_list: ListBox,
    chat_label: StaticText,
    chat_ctrl: TextCtrl,
    pumping: Cell<bool>,
}

impl AppState {
    fn active_menu(&self) -> Option<MenuModel> {
        self.menu_stack.borrow().last().cloned()
    }

    fn dialog_speech(&self) -> Option<&SpeechEngine> {
        let cfg = self.config.borrow();
        if cfg.speech.enabled && matches!(cfg.speech.output_mode.as_str(), "prism" | "both") {
            Some(&self.speech)
        } else {
            None
        }
    }

    fn announce(&self, text: &str, interrupt: bool, braille: bool) {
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
        if use_prism {
            self.speech.output(text, interrupt, braille);
        }
    }

    fn send(&self, msg: ClientMsg) {
        if let Some(ref conn) = *self.conn.borrow() {
            conn.send(msg);
        }
    }

    fn server_title_key(server_addr: &str) -> &'static str {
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

    fn update_title(&self) {
        let tr = self.tr.borrow();
        let user = self.config.borrow().login.clone();
        let title = if (self.connected.get() || self.connecting.get()) && !user.is_empty() {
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
        };
        self.frame.set_title(&title);
    }

    fn apply_theme(&self) {
        let cfg = self.config.borrow();
        let iface = cfg.active_interface();
        let c = &iface.colours;
        let bg = parse_hex_colour(&c.bg_color, Colour::new(255, 255, 255, 255));
        let fg = parse_hex_colour(&c.fg_color, Colour::new(0, 0, 0, 255));
        let win_bg = parse_hex_colour(&c.win_bg_color, Colour::new(240, 240, 240, 255));

        self.frame.set_background_color(win_bg);
        self.main_panel.set_background_color(win_bg);
        self.history_ctrl.set_background_color(bg);
        self.history_ctrl.set_foreground_color(fg);
        self.menu_list.set_background_color(bg);
        self.menu_list.set_foreground_color(fg);
        self.chat_ctrl.set_background_color(bg);
        self.chat_ctrl.set_foreground_color(fg);
        self.view_label.set_foreground_color(fg);
        self.menu_label.set_foreground_color(fg);
        self.chat_label.set_foreground_color(fg);
        // Refresh exact localized labels with '&' mnemonics matching FUN_1400665c0 ("history", "menulbl", "chat").
        let tr = self.tr.borrow();
        self.chat_label.set_label(tr.get("chat"));
        self.chat_ctrl.set_name(&tr.get_plain("chat"));
        drop(tr);
        self.theme_rev.set(self.theme_rev.get().wrapping_add(1));

        let sz = (iface.font.size.max(8)) as i32;
        let font = Font::builder()
            .with_point_size(sz)
            .with_face_name(&iface.font.face)
            .build();
        if let Some(f) = font {
            self.history_ctrl.set_font(&f);
            self.menu_list.set_font(&f);
            self.chat_ctrl.set_font(&f);
        }
    }

    fn tr_view_name(&self, raw: &str) -> String {
        let tr = self.tr.borrow();
        let clean = raw.strip_prefix('$').unwrap_or(raw);
        let translated = tr.get_plain(clean);
        if translated.is_empty() || translated == clean {
            clean.to_string()
        } else {
            translated
        }
    }

    fn line_char_offset(view: &qcgc_core::history::ViewState, line_idx: usize) -> i64 {
        let mut off: i64 = 0;
        for (i, e) in view.entries.iter().take(line_idx).enumerate() {
            if i > 0 {
                off += 1;
            }
            off += e.display_text.chars().count() as i64;
        }
        if line_idx > 0 && !view.entries.is_empty() {
            off += 1;
        }
        off
    }

    fn apply_entry_style(&self, offset: i64, entry: &qcgc_core::history::HistoryEntry) {
        let len = entry.display_text.chars().count() as i64;
        if len <= 0 {
            return;
        }
        let mut attr = TextAttr::new();
        if !entry.color.is_empty() {
            attr.set_text_colour(parse_hex_colour(&entry.color, Colour::new(0, 0, 0, 255)));
        }
        if entry.bold {
            attr.set_font_weight(FontWeight::Bold);
        }
        if entry.italic {
            attr.set_font_style(FontStyle::Italic);
        }
        if entry.underline {
            attr.set_font_underlined(true);
        }
        if entry.strikeout {
            attr.set_font_strikethrough(true);
        }
        self.history_ctrl.set_style(offset, offset + len, &attr);
    }

    fn render_history(&self) {
        let hist = self.history.borrow();
        let Some(view) = hist.active() else {
            return;
        };
        let active_idx = hist.active_view;
        let vname = self.tr_view_name(&view.config.name);
        let tr = self.tr.borrow();
        let hist_mnem = tr.get("history");
        let hist_lbl = tr.get_plain("history");
        let unread = if view.unread > 0 {
            format!(" ({})", view.unread)
        } else {
            String::new()
        };
        self.view_label
            .set_label(&format!("{hist_mnem} — {vname}{unread}"));
        self.history_ctrl.set_name(&format!("{hist_lbl}, {vname}"));
        drop(tr);

        let disable_colors = self.config.borrow().active_interface().disable_rtf_colors;
        let theme_rev = self.theme_rev.get();
        let prev_count = self.rendered_count.get();
        let cur_first = view
            .entries
            .first()
            .map(|e| e.display_text.as_str())
            .unwrap_or("");
        let can_append = self.rendered_view_idx.get() == Some(active_idx)
            && self.rendered_disable_colors.get() == disable_colors
            && self.rendered_count.get() > 0
            && view.entries.len() > prev_count
            && self.rendered_first_text.borrow().as_str() == cur_first
            && self.rendered_theme_rev.get() == theme_rev
            && self.history_ctrl.get_last_position() > 0;

        if can_append {
            let mut offset = Self::line_char_offset(view, prev_count);
            for (rel, entry) in view.entries[prev_count..].iter().enumerate() {
                if prev_count + rel > 0 {
                    self.history_ctrl.append_text("\n");
                }
                self.history_ctrl.append_text(&entry.display_text);
                if !disable_colors {
                    self.apply_entry_style(offset, entry);
                }
                offset += entry.display_text.chars().count() as i64 + 1;
            }
        } else {
            let full_text: String = view
                .entries
                .iter()
                .map(|e| e.display_text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            self.history_ctrl.change_value(&full_text);

            if !disable_colors {
                let mut offset: i64 = 0;
                for (i, entry) in view.entries.iter().enumerate() {
                    if i > 0 {
                        offset += 1;
                    }
                    self.apply_entry_style(offset, entry);
                    offset += entry.display_text.chars().count() as i64;
                }
            }
        }

        self.rendered_view_idx.set(Some(active_idx));
        self.rendered_count.set(view.entries.len());
        *self.rendered_first_text.borrow_mut() = cur_first.to_string();
        self.rendered_disable_colors.set(disable_colors);
        self.rendered_theme_rev.set(theme_rev);

        if !view.entries.is_empty() {
            let line_idx = view.cursor.min(view.entries.len() - 1);
            let pos = Self::line_char_offset(view, line_idx);
            self.history_ctrl.set_insertion_point(pos);
        }
    }

    fn select_menu_row(&self, idx: usize) {
        let was_rebuilding = self.rebuilding_menu.replace(true);
        self.menu_list.set_selection(idx as u32, true);
        self.menu_list.ensure_visible(idx as i32);
        linux_a11y::sync_listbox_cursor(&self.menu_list, idx);
        self.rebuilding_menu.set(was_rebuilding);
    }

    fn render_menu(&self) {
        self.rebuilding_menu.set(true);
        let top_opt = self.active_menu();
        let tr = self.tr.borrow();
        let menu_mnem = tr.get("menulbl");
        let menu_lbl = tr.get_plain("menulbl");
        if let Some(ref model) = top_opt {
            let full_lbl = format!("{menu_mnem} — {}", model.stack_label());
            let plain_lbl = format!("{menu_lbl} — {}", model.stack_label());
            self.menu_label.set_label(&full_lbl);
            self.menu_list.set_name(&plain_lbl);
            linux_a11y::set_listbox_accessible_name(&self.menu_list, &plain_lbl);
            let items: Vec<String> = model
                .items
                .iter()
                .map(|it| {
                    let prefix = if it.checkable {
                        if it.checked { "[x] " } else { "[ ] " }
                    } else {
                        ""
                    };
                    format!("{prefix}{}", it.spoken_label())
                })
                .collect();
            let refs: Vec<&str> = items.iter().map(String::as_str).collect();
            self.menu_list.set_items(&refs);
            if !model.items.is_empty() {
                let sel = model.selected.min(model.items.len() - 1);
                self.menu_list.set_selection(sel as u32, true);
                self.menu_list.ensure_visible(sel as i32);
                linux_a11y::sync_listbox_cursor(&self.menu_list, sel);
            }
        } else {
            self.menu_label.set_label(menu_mnem);
            self.menu_list.set_name(&menu_lbl);
            linux_a11y::set_listbox_accessible_name(&self.menu_list, &menu_lbl);
            self.menu_list.clear();
        }
        self.rebuilding_menu.set(false);
    }

    fn focus_menu_selected(&self) {
        self.menu_list.set_focus();
        if let Some(m) = self.active_menu() {
            if !m.items.is_empty() {
                let sel = m.selected.min(m.items.len() - 1);
                self.select_menu_row(sel);
            }
        }
    }

    fn announce_selected_menu_item(&self, force: bool) {
        let speak_prism = self.config.borrow().speech.speak_menus_via_prism;
        if !force && !speak_prism {
            return;
        }
        if let Some(m) = self.active_menu() {
            if let Some(item) = m.current() {
                self.announce(&item.accessible_announcement(None), true, true);
            }
        }
    }

    fn push_system_message(&self, text: &str) {
        let (_, active_updated) = self.history.borrow_mut().push_message(0, text, false);
        if active_updated {
            self.render_history();
        }
        self.announce(text, false, true);
    }

    fn apply_speech_config(&self, cfg: &Config) {
        self.speech.apply_settings(SpeechSettings {
            engine: cfg.speech.engine.clone(),
            voice: cfg.speech.voice.clone(),
            volume: cfg.speech.volume,
            rate: cfg.speech.rate,
            pitch: cfg.speech.pitch,
            braille_enabled: cfg.speech.braille,
        });
    }

    fn push_local_menu(self: &Rc<Self>, positive_id: i32) {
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

    fn refresh_top_local_menu(&self) {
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
        if let Some(mut model) = model_opt {
            let mut stack = self.menu_stack.borrow_mut();
            if let Some(last) = stack.last_mut() {
                model.selected = last.selected.min(model.items.len().saturating_sub(1));
                *last = model;
            }
            drop(stack);
            self.render_menu();
        }
    }

    fn pop_top_menu_silent(&self) {
        self.menu_stack.borrow_mut().pop();
        self.typeahead.borrow_mut().clear();
        self.render_menu();
        self.focus_menu_selected();
    }

    fn pop_top_menu(&self) {
        let mut stack = self.menu_stack.borrow_mut();
        if stack.len() > 1 {
            stack.pop();
        } else if stack.last().map(|m| m.id != -MENU_OFFLINE && m.is_local).unwrap_or(false) {
            stack.pop();
        }
        drop(stack);
        self.typeahead.borrow_mut().clear();
        self.audio.play_ui("menuclose");
        self.render_menu();
        self.focus_menu_selected();
    }

    fn close_menu(&self, id: i32) {
        {
            let mut stack = self.menu_stack.borrow_mut();
            if id <= -1_000_000_000 {
                stack.retain(|m| m.is_local);
            } else if id < 0 {
                let n = (-id as usize).min(stack.len());
                for _ in 0..n {
                    stack.pop();
                }
            } else {
                stack.retain(|m| m.id != id);
            }
        }
        self.render_menu();
        self.focus_menu_selected();
    }

    fn show_history_context_menu(&self) {
        const ID_HIST_COPY: i32 = 9001;
        const ID_HIST_SELECT_ALL: i32 = 9002;
        const ID_HIST_CLEAR: i32 = 9003;
        let (copy_lbl, sel_lbl, clr_lbl) = {
            let t = self.tr.borrow();
            let pick = |k: &str, fb: &str| {
                let s = t.get_plain(k);
                if s.is_empty() || s == k { fb.to_string() } else { s }
            };
            (
                pick("copy", "Copy"),
                pick("selectAll", "Select all"),
                pick("clearHistory", "Clear history"),
            )
        };
        let mut menu = Menu::builder()
            .append_item(ID_HIST_COPY, &copy_lbl, "")
            .append_item(ID_HIST_SELECT_ALL, &sel_lbl, "")
            .append_separator()
            .append_item(ID_HIST_CLEAR, &clr_lbl, "")
            .build();
        self.frame.popup_menu(&mut menu, None);
    }

    fn open_local_menu(self: &Rc<Self>, id: i32) {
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

    fn open_menu_stack_switcher(self: &Rc<Self>) {
        let stack = self.menu_stack.borrow();
        if stack.is_empty() {
            return;
        }
        let mut items: Vec<MenuItem> = stack
            .iter()
            .enumerate()
            .rev()
            .map(|(idx, m)| MenuItem {
                label: m.stack_label(),
                value: format!("stack:{idx}"),
                ..Default::default()
            })
            .collect();
        items.push(MenuItem {
            label: "Back".into(),
            value: "back".into(),
            ..Default::default()
        });
        let m = MenuModel::from_local(-1061, qcgc_core::menu_model::LOCAL_MENU_FLAGS, items, 0);
        drop(stack);
        self.menu_stack.borrow_mut().retain(|x| x.id != -1061);
        self.menu_stack.borrow_mut().push(m);
        self.render_menu();
        self.focus_menu_selected();
    }

    fn prompt_connect(self: &Rc<Self>, err: Option<&str>) {
        if let Some(sub) = show_connect_dialog(&self.frame, &self.config, &self.tr, err) {
            self.start_login(sub);
        } else if !self.connected.get() {
            self.menu_stack.borrow_mut().clear();
            self.push_local_menu(MENU_OFFLINE);
        }
    }

    fn start_login(self: &Rc<Self>, sub: ConnectSubmission) {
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
        // Exact Windows QCGC behavior: leave MenuListBox empty while connecting.
        self.menu_stack.borrow_mut().clear();
        self.typeahead.borrow_mut().clear();
        self.render_menu();
        if self.config.borrow().audio.play_connecting_sound {
            self.audio.play_sound_on_bus("connecting", -1, AudioBus::Sound);
        }
        self.connecting.set(true);
        *self.current_server_label.borrow_mut() = String::new();
        self.update_title();
        let handle = ConnectionHandle::start(creds, self.event_tx.clone());
        *self.conn.borrow_mut() = Some(handle);
    }

    fn restart_self(self: &Rc<Self>) {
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
        self.frame.close(true);
    }

    fn check_for_updates(self: &Rc<Self>, silent_if_current: bool) {
        if !silent_if_current {
            self.announce("Checking for client updates...", true, false);
        }
        let (tx, mut rx) = mpsc::unbounded_channel::<Result<Option<UpdateInfo>, String>>();
        check_github_update_async(env!("CARGO_PKG_VERSION").to_string(), true, move |res| {
            let _ = tx.send(res);
        });
        let s = self.clone();
        let timer_holder: Rc<RefCell<Option<Timer<Frame>>>> = Rc::new(RefCell::new(None));
        let timer = Timer::new(&self.frame);
        let holder_tick = Rc::clone(&timer_holder);
        timer.on_tick(move |_| match rx.try_recv() {
            Ok(Ok(Some(info))) => {
                if let Some(t) = holder_tick.borrow_mut().take() {
                    t.stop();
                }
                let s_msg = s.clone();
                let s_rs = s.clone();
                show_update_dialog(
                    &s.frame,
                    info,
                    Rc::new(move |msg| s_msg.push_system_message(&msg)),
                    Rc::new(move || s_rs.restart_self()),
                );
            }
            Ok(Ok(None)) => {
                if let Some(t) = holder_tick.borrow_mut().take() {
                    t.stop();
                }
                if !silent_if_current {
                    s.push_system_message(&format!(
                        "You are running the latest version ({}).",
                        env!("CARGO_PKG_VERSION")
                    ));
                }
            }
            Ok(Err(e)) => {
                if let Some(t) = holder_tick.borrow_mut().take() {
                    t.stop();
                }
                if !silent_if_current {
                    s.push_system_message(&format!("Update check failed: {e}"));
                }
            }
            Err(mpsc::error::TryRecvError::Empty) => {}
            Err(mpsc::error::TryRecvError::Disconnected) => {
                if let Some(t) = holder_tick.borrow_mut().take() {
                    t.stop();
                }
            }
        });
        timer.start(100, false);
        *timer_holder.borrow_mut() = Some(timer);
    }

    fn toggle_cfg<F: FnOnce(&mut Config)>(&self, f: F) {
        {
            let mut cfg = self.config.borrow_mut();
            f(&mut cfg);
            let _ = cfg.save();
        }
        self.refresh_top_local_menu();
        self.announce_selected_menu_item(false);
    }

    /// Exact inline keyboard adjustments inside local Settings menus (`FUN_140027700`).
    fn handle_local_menu_key(
        self: &Rc<Self>,
        menu_id: i32,
        row_idx: usize,
        key: LogicalKey,
        mods: qcgc_core::keymap::Modifiers,
    ) -> bool {
        let pos_id = -menu_id;

        // Audio menu (1014): Left/Right adjust bus volume by ±1% (`FUN_1400106b0`).
        if pos_id == MENU_AUDIO && mods.is_empty() && matches!(key, LogicalKey::Left | LogicalKey::Right) {
            let delta = if key == LogicalKey::Right { 1.0 } else { -1.0 };
            let bus = match row_idx {
                0 | 1 => Some(0u8),
                2 | 3 => Some(1u8),
                4 | 5 => Some(2u8),
                _ => None,
            };
            if let Some(b) = bus {
                self.active_vol_bus.set(b);
                self.adjust_vol(b, delta);
                return true;
            }
        }

        // Interface menu (1015): Left/Right adjust tooltip delays by ±0.1s.
        if pos_id == MENU_INTERFACE && mods.is_empty() && matches!(key, LogicalKey::Left | LogicalKey::Right) {
            let step = if key == LogicalKey::Right { 0.1 } else { -0.1 };
            let msg = match row_idx {
                7 => {
                    let mut cfg = self.config.borrow_mut();
                    cfg.general.tooltip_delay_sec =
                        (((cfg.general.tooltip_delay_sec + step) * 10.0).round() / 10.0).clamp(0.1, 10.0);
                    let v = cfg.general.tooltip_delay_sec;
                    let _ = cfg.save();
                    Some(format!("{v:.1}s"))
                }
                9 => {
                    let mut cfg = self.config.borrow_mut();
                    cfg.general.say_tooltip_delay_sec =
                        (((cfg.general.say_tooltip_delay_sec + step) * 10.0).round() / 10.0).clamp(0.1, 10.0);
                    let v = cfg.general.say_tooltip_delay_sec;
                    let _ = cfg.save();
                    Some(format!("{v:.1}s"))
                }
                _ => None,
            };
            if let Some(m) = msg {
                self.refresh_top_local_menu();
                self.announce(&m, true, true);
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
            if let Some(m) = updated {
                self.refresh_top_local_menu();
                self.announce(&m, true, true);
                return true;
            }
        }

        // Channel submenu (1190+i): Left/Right cycle speak_mode / sndplay_mode.
        if (MENU_CHANNEL_BASE..MENU_CHANNEL_BASE + 32).contains(&pos_id)
            && mods.is_empty()
            && matches!(key, LogicalKey::Left | LogicalKey::Right)
        {
            let ci = (pos_id - MENU_CHANNEL_BASE) as usize;
            let delta: i8 = if key == LogicalKey::Right { 1 } else { 3 };
            if row_idx == 0 {
                {
                    let mut cfg = self.config.borrow_mut();
                    if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                        ch.speak_mode = (ch.speak_mode + delta as u8) % 4;
                        ch.speak = ch.speak_mode != 0;
                    }
                    let _ = cfg.save();
                    self.history.borrow_mut().sync_config(&cfg);
                }
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(true);
                return true;
            }
            if row_idx == 1 {
                {
                    let mut cfg = self.config.borrow_mut();
                    if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                        ch.sndplay_mode = (ch.sndplay_mode + delta as u8) % 4;
                    }
                    let _ = cfg.save();
                    self.history.borrow_mut().sync_config(&cfg);
                }
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(true);
                return true;
            }
        }

        // Views menu (1018): Delete removes view >= 1; Ctrl/Shift+Up/Down reorders.
        if pos_id == MENU_VIEWS {
            let view_count = self.config.borrow().active_interface().views.len();
            if row_idx < view_count {
                if mods.is_empty() && key == LogicalKey::Delete && row_idx >= 1 {
                    let msg = self.tr.borrow().get_plain("nodelview2");
                    let v = json!({ "title": msg, "message": msg, "flags": 0x0A });
                    if show_message_box(&self.frame, &v, self.dialog_speech()) == 2 {
                        {
                            let mut cfg = self.config.borrow_mut();
                            let views = &mut cfg.active_interface_mut().views;
                            if row_idx >= 1 && row_idx < views.len() {
                                views.remove(row_idx);
                            }
                            let _ = cfg.save();
                            self.history.borrow_mut().sync_config(&cfg);
                        }
                        self.refresh_top_local_menu();
                        self.render_history();
                    }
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

    fn activate_selected_menu(self: &Rc<Self>, idx: usize) {
        let Some(top) = self.active_menu() else {
            return;
        };
        let Some(item) = top.items.get(idx).cloned() else {
            return;
        };
        if item.disabled || item.skip {
            self.audio.play_ui("menudisabled");
            return;
        }
        self.audio.play_ui("menuenter");
        if top.id == -1061 {
            if let Some(target_idx) = item.value.strip_prefix("stack:").and_then(|s| s.parse::<usize>().ok()) {
                let mut stack = self.menu_stack.borrow_mut();
                stack.retain(|x| x.id != -1061);
                if target_idx < stack.len() {
                    let chosen = stack.remove(target_idx);
                    stack.push(chosen);
                }
                drop(stack);
                self.render_menu();
                self.focus_menu_selected();
            } else {
                self.pop_top_menu();
            }
            return;
        }
        if top.is_local {
            self.handle_local_menu_choice(&item.value);
            return;
        }
        self.send(ClientMsg::MenuSelect {
            id: top.id,
            index: Some(idx as i32),
            value: Some(item.value),
        });
        if !top.persist {
            self.menu_stack.borrow_mut().retain(|m| m.id != top.id);
            self.render_menu();
        }
    }

    fn handle_local_menu_choice(self: &Rc<Self>, choice: &str) {
        if let Some(id_s) = choice.strip_prefix("open:") {
            if let Ok(id) = id_s.parse::<i32>() {
                self.push_local_menu(id);
            }
            return;
        }
        if let Some(cid) = choice.strip_prefix("ch:").and_then(|s| s.parse::<i32>().ok()) {
            self.push_local_menu(MENU_CHANNEL_BASE + cid);
            return;
        }
        if let Some(vi) = choice.strip_prefix("view:").and_then(|s| s.parse::<i32>().ok()) {
            self.push_local_menu(MENU_VIEW_BASE + vi);
            return;
        }
        if let Some(code) = choice.strip_prefix("lang:") {
            self.tr.borrow_mut().reload(&self.assets.primary_dir(), code);
            self.config.borrow_mut().general.locale = code.to_string();
            let _ = self.config.borrow().save();
            self.update_title();
            self.apply_theme();
            self.render_history();
            self.refresh_top_local_menu();
            return;
        }
        if let Some(idx_s) = choice.strip_prefix("predefcol:") {
            let Ok(idx) = idx_s.parse::<usize>() else { return };
            let dark = self.config.borrow().effective_theme_is_dark();
            let cur = if dark {
                PREDEF_COLORS_DARK[idx.min(PREDEF_COLORS_DARK.len() - 1)]
            } else {
                PREDEF_COLORS_LIGHT[idx.min(PREDEF_COLORS_LIGHT.len() - 1)]
            };
            let v = json!({ "title": "Color (e.g. #ff0000)", "message": "Enter #RRGGBB color:", "value": cur });
            if let Some(raw) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                if resolve_color_name(&raw).is_some() {
                    self.push_system_message(
                        "Per-index palette colors are applied dynamically from the active theme.",
                    );
                }
            }
            return;
        }
        if let Some(prof) = choice.strip_prefix("prof:") {
            self.config.borrow_mut().active_profile = prof.to_string();
            let _ = self.config.borrow().save();
            self.apply_theme();
            self.render_history();
            self.refresh_top_local_menu();
            return;
        }
        if let Some(rest) = choice.strip_prefix("dev:") {
            if let Some((pid_s, dev)) = rest.split_once(':') {
                if let Ok(pid) = pid_s.parse::<i32>() {
                    let aud_cfg = {
                        let mut cfg = self.config.borrow_mut();
                        match pid {
                            MENU_AUDIO_DEV_SOUND => cfg.audio.sound.device = dev.to_string(),
                            MENU_AUDIO_DEV_NOTIF => cfg.audio.notifications.device = dev.to_string(),
                            _ => cfg.audio.streams.device = dev.to_string(),
                        }
                        let _ = cfg.save();
                        cfg.audio.clone()
                    };
                    self.audio.update_config(aud_cfg);
                    self.refresh_top_local_menu();
                }
            }
            return;
        }
        if let Some(rest) = choice.strip_prefix("vch:") {
            let mut parts = rest.split(':');
            if let (Some(vi_s), Some(cid_s)) = (parts.next(), parts.next()) {
                if let (Ok(vi), Ok(cid)) = (vi_s.parse::<usize>(), cid_s.parse::<usize>()) {
                    {
                        let mut cfg = self.config.borrow_mut();
                        if let Some(vw) = cfg.active_interface_mut().views.get_mut(vi) {
                            let cur = vw.channels.get(&cid).copied().unwrap_or(3);
                            vw.channels.insert(cid, if cur == 0 { 3 } else { 0 });
                        }
                        let _ = cfg.save();
                        self.history.borrow_mut().sync_config(&cfg);
                    }
                    self.render_history();
                    self.refresh_top_local_menu();
                }
            }
            return;
        }
        if let Some((prefix, idx_s)) = choice.split_once(':') {
            if let Ok(ci) = idx_s.parse::<usize>() {
                match prefix {
                    "vrename" => {
                        let cur = self.config.borrow().active_interface().views.get(ci).map(|v| v.name.clone()).unwrap_or_default();
                        let v = json!({ "title": "Rename view", "message": "View name:", "value": cur });
                        if let Some(name) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                            if !name.trim().is_empty() {
                                {
                                    let mut cfg = self.config.borrow_mut();
                                    if let Some(vw) = cfg.active_interface_mut().views.get_mut(ci) {
                                        vw.name = name.trim().to_string();
                                    }
                                    let _ = cfg.save();
                                    self.history.borrow_mut().sync_config(&cfg);
                                }
                                self.render_history();
                                self.refresh_top_local_menu();
                            }
                        }
                        return;
                    }
                    "vpriv" => {
                        self.toggle_cfg(|c| {
                            if let Some(vw) = c.active_interface_mut().views.get_mut(ci) {
                                vw.private_cursor = !vw.private_cursor;
                            }
                        });
                        return;
                    }
                    "vsaypos" => {
                        self.toggle_cfg(|c| {
                            if let Some(vw) = c.active_interface_mut().views.get_mut(ci) {
                                vw.say_position = !vw.say_position;
                            }
                        });
                        return;
                    }
                    "c_speak" => {
                        {
                            let mut cfg = self.config.borrow_mut();
                            if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                                ch.speak_mode = (ch.speak_mode + 1) % 4;
                                ch.speak = ch.speak_mode != 0;
                            }
                            let _ = cfg.save();
                            self.history.borrow_mut().sync_config(&cfg);
                        }
                        self.refresh_top_local_menu();
                        return;
                    }
                    "c_sndplay" => {
                        {
                            let mut cfg = self.config.borrow_mut();
                            if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                                ch.sndplay_mode = (ch.sndplay_mode + 1) % 4;
                            }
                            let _ = cfg.save();
                            self.history.borrow_mut().sync_config(&cfg);
                        }
                        self.refresh_top_local_menu();
                        return;
                    }
                    "c_sndtype" => {
                        self.toggle_cfg(|c| {
                            if let Some(ch) = c.active_interface_mut().channels.get_mut(ci) {
                                ch.sound_type = if ch.sound_type == "notification" { "normal" } else { "notification" }.into();
                            }
                        });
                        return;
                    }
                    "c_nolog" => {
                        self.toggle_ch(ci, |ch| ch.no_log = !ch.no_log);
                        return;
                    }
                    "c_bold" => {
                        self.toggle_ch(ci, |ch| ch.bold = !ch.bold);
                        return;
                    }
                    "c_italic" => {
                        self.toggle_ch(ci, |ch| ch.italic = !ch.italic);
                        return;
                    }
                    "c_strike" => {
                        self.toggle_ch(ci, |ch| ch.strikeout = !ch.strikeout);
                        return;
                    }
                    "c_nobraille" => {
                        self.toggle_ch(ci, |ch| ch.no_braille = !ch.no_braille);
                        return;
                    }
                    "c_noarcade" => {
                        self.toggle_ch(ci, |ch| ch.no_arcade = !ch.no_arcade);
                        return;
                    }
                    "c_ts" => {
                        self.toggle_ch(ci, |ch| ch.show_timestamp = !ch.show_timestamp);
                        return;
                    }
                    "c_notif" => {
                        self.toggle_ch(ci, |ch| ch.desktop_notif = !ch.desktop_notif);
                        return;
                    }
                    "c_color" => {
                        let cur = self.config.borrow().active_interface().channels.get(ci).map(|c| c.text_color.clone()).unwrap_or_default();
                        let v = json!({ "title": "Channel text color", "message": "Enter #RRGGBB:", "value": cur });
                        if let Some(raw) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                            if let Some(hex) = resolve_color_name(&raw) {
                                self.theme_rev.set(self.theme_rev.get().wrapping_add(1));
                                self.toggle_ch(ci, |ch| ch.text_color = hex);
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
        }

        match choice {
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
                let cur = self.config.borrow().effective_log_dir().display().to_string();
                let dlg = DirDialog::builder(&self.frame, "Select log folder", &cur)
                    .with_style(DirDialogStyle::Default.bits() | DirDialogStyle::MustExist.bits())
                    .build();
                if dlg.show_modal() == ID_OK {
                    if let Some(path) = dlg.get_path() {
                        let mut cfg = self.config.borrow_mut();
                        cfg.userlog.dir = path;
                        let _ = cfg.save();
                        self.history.borrow_mut().sync_config(&cfg);
                        drop(cfg);
                        self.refresh_top_local_menu();
                    }
                }
            }
            "soundvolume" => self.adjust_vol(0, 5.0),
            "notifvolume" => self.adjust_vol(1, 5.0),
            "streamsvolume" => self.adjust_vol(2, 5.0),
            "sounddevice" => self.push_local_menu(MENU_AUDIO_DEV_SOUND),
            "notifdevice" => self.push_local_menu(MENU_AUDIO_DEV_NOTIF),
            "streamsdevice" => self.push_local_menu(MENU_AUDIO_DEV_STREAMS),
            "duke" => {
                let aud = {
                    let mut c = self.config.borrow_mut();
                    let next = !c.audio.sound.duck_in_arcade;
                    c.audio.sound.duck_in_arcade = next;
                    c.audio.notifications.duck_in_arcade = next;
                    c.audio.streams.duck_in_arcade = next;
                    let _ = c.save();
                    c.audio.clone()
                };
                self.audio.update_config(aud);
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(false);
            }
            "interfaceSounds" => {
                let aud = {
                    let mut c = self.config.borrow_mut();
                    c.audio.sound.interface_sounds = !c.audio.sound.interface_sounds;
                    let _ = c.save();
                    c.audio.clone()
                };
                self.audio.update_config(aud);
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(false);
            }
            "usedsound" => self.toggle_cfg(|c| c.audio.use_direct_sound = !c.audio.use_direct_sound),
            "profile" => self.push_local_menu(MENU_PROFILES),
            "channels" => self.push_local_menu(MENU_CHANNELS),
            "views" => self.push_local_menu(MENU_VIEWS),
            "colours" => self.push_local_menu(MENU_COLOURS),
            "font" => {
                let dlg = FontDialog::builder(&self.frame)
                    .with_title("Choose font")
                    .build();
                if dlg.show_modal() == ID_OK {
                    if let Some(font) = dlg.get_font() {
                        let face = font.get_face_name();
                        let size = font.get_point_size().max(8) as u32;
                        {
                            let mut cfg = self.config.borrow_mut();
                            let iface = cfg.active_interface_mut();
                            if !face.is_empty() {
                                iface.font.face = face;
                            }
                            iface.font.size = size;
                            let _ = cfg.save();
                        }
                        self.apply_theme();
                        self.refresh_top_local_menu();
                    }
                }
            }
            "visualTheme" => {
                {
                    let mut c = self.config.borrow_mut();
                    let next = match c.active_interface().theme.as_str() {
                        "auto" => "light",
                        "light" => "dark",
                        "dark" => "classic",
                        _ => "auto",
                    };
                    let iface = c.active_interface_mut();
                    iface.theme = next.into();
                    iface.colours = if next == "dark" { ColorScheme::dark() } else { ColorScheme::light() };
                    let _ = c.save();
                }
                self.apply_theme();
                self.render_history();
                self.refresh_top_local_menu();
                self.announce_selected_menu_item(false);
            }
            "usetooltips" => self.toggle_cfg(|c| c.general.tooltips_on = !c.general.tooltips_on),
            "tooltipdelay" => self.toggle_cfg(|c| {
                let next = c.general.tooltip_delay_sec + 0.1;
                c.general.tooltip_delay_sec = if next > 5.0 { 0.2 } else { (next * 10.0).round() / 10.0 };
            }),
            "usesaytooltips" => self.toggle_cfg(|c| c.general.say_menu_tooltips = !c.general.say_menu_tooltips),
            "saytooltipdelay" => self.toggle_cfg(|c| {
                let next = c.general.say_tooltip_delay_sec + 0.1;
                c.general.say_tooltip_delay_sec = if next > 5.0 { 0.2 } else { (next * 10.0).round() / 10.0 };
            }),
            "usewebview" => self.toggle_cfg(|c| c.general.use_webview = !c.general.use_webview),
            "fgcolor" | "bgcolor" | "fgselcolor" | "bgselcolor" | "grayedcolor" => {
                let (title, cur) = {
                    let cfg = self.config.borrow();
                    let cols = &cfg.active_interface().colours;
                    match choice {
                        "fgcolor" => ("Text color (#RRGGBB)", cols.fg_color.clone()),
                        "bgcolor" => ("Background color (#RRGGBB)", cols.bg_color.clone()),
                        "fgselcolor" => ("Selected text color (#RRGGBB)", cols.fg_sel_color.clone()),
                        "bgselcolor" => ("Selected background color (#RRGGBB)", cols.bg_sel_color.clone()),
                        _ => ("Disabled text color (#RRGGBB)", cols.grayed_color.clone()),
                    }
                };
                let v = json!({ "title": title, "message": "Enter #RRGGBB color:", "value": cur });
                if let Some(raw) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                    if let Some(hex) = resolve_color_name(&raw) {
                        {
                            let mut cfg = self.config.borrow_mut();
                            let cols = &mut cfg.active_interface_mut().colours;
                            match choice {
                                "fgcolor" => cols.fg_color = hex,
                                "bgcolor" => cols.bg_color = hex,
                                "fgselcolor" => cols.fg_sel_color = hex,
                                "bgselcolor" => cols.bg_sel_color = hex,
                                _ => cols.grayed_color = hex,
                            }
                            let _ = cfg.save();
                        }
                        self.apply_theme();
                        self.render_history();
                        self.refresh_top_local_menu();
                    }
                }
            }
            "resetLightModel" => {
                {
                    let mut c = self.config.borrow_mut();
                    let iface = c.active_interface_mut();
                    iface.theme = "light".into();
                    iface.colours = ColorScheme::light();
                    for (i, ch) in iface.channels.iter_mut().enumerate() {
                        if let Some(hex) = CHANNEL_COLORS_LIGHT.get(i) {
                            ch.text_color = (*hex).to_string();
                        }
                    }
                    let _ = c.save();
                    self.history.borrow_mut().sync_config(&c);
                }
                self.apply_theme();
                self.render_history();
                self.refresh_top_local_menu();
            }
            "resetDarkModel" => {
                {
                    let mut c = self.config.borrow_mut();
                    let iface = c.active_interface_mut();
                    iface.theme = "dark".into();
                    iface.colours = ColorScheme::dark();
                    for (i, ch) in iface.channels.iter_mut().enumerate() {
                        if let Some(hex) = CHANNEL_COLORS_DARK.get(i) {
                            ch.text_color = (*hex).to_string();
                        }
                    }
                    let _ = c.save();
                    self.history.borrow_mut().sync_config(&c);
                }
                self.apply_theme();
                self.render_history();
                self.refresh_top_local_menu();
            }
            "addview" => {
                let v = json!({ "title": "Add view", "message": "View name:", "value": "Custom" });
                if let Some(name) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                    if !name.trim().is_empty() {
                        {
                            let mut cfg = self.config.borrow_mut();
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
                            self.history.borrow_mut().sync_config(&cfg);
                        }
                        self.render_history();
                        self.refresh_top_local_menu();
                    }
                }
            }
            "newProfile" => {
                let v = json!({ "title": "New profile", "message": "Profile name:", "value": "" });
                if let Some(name) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                    let clean = name.trim().to_string();
                    if !clean.is_empty() {
                        let mut cfg = self.config.borrow_mut();
                        let base: InterfaceConfig = cfg.active_interface().clone();
                        cfg.profiles.insert(clean.clone(), base);
                        cfg.active_profile = clean;
                        let _ = cfg.save();
                        drop(cfg);
                        self.refresh_top_local_menu();
                    }
                }
            }
            "renProfile" => {
                let cur = self.config.borrow().active_profile.clone();
                let v = json!({ "title": "Rename profile", "message": "New name:", "value": cur });
                if let Some(name) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                    let clean = name.trim().to_string();
                    if !clean.is_empty() {
                        let mut cfg = self.config.borrow_mut();
                        let old = cfg.active_profile.clone();
                        if old != clean {
                            if let Some(p) = cfg.profiles.remove(&old) {
                                cfg.profiles.insert(clean.clone(), p);
                                cfg.active_profile = clean;
                                let _ = cfg.save();
                            }
                        }
                        drop(cfg);
                        self.refresh_top_local_menu();
                    }
                }
            }
            "delProfile" => {
                let mut cfg = self.config.borrow_mut();
                if cfg.profiles.len() > 1 {
                    let old = cfg.active_profile.clone();
                    cfg.profiles.remove(&old);
                    cfg.active_profile = cfg
                        .profiles
                        .keys()
                        .next()
                        .cloned()
                        .unwrap_or_else(|| "default".into());
                    let _ = cfg.save();
                    drop(cfg);
                    self.apply_theme();
                    self.refresh_top_local_menu();
                } else {
                    drop(cfg);
                    self.audio.play_ui("menudisabled");
                }
            }
            "menujoypad" => {
                self.push_system_message(
                    "Joypad support uses system gamepads automatically when available.",
                );
            }
            "secureonly" => self.toggle_cfg(|c| c.security.secure_only = !c.security.secure_only),
            "rememberpassword2" => self.toggle_cfg(|c| {
                c.security.remember_password = !c.security.remember_password;
                if !c.security.remember_password {
                    c.password.clear();
                }
            }),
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
                    .into();
                });
                self.apply_speech_config(&self.config.borrow());
            }
            "sp_outmode" => self.toggle_cfg(|c| {
                c.speech.output_mode = match c.speech.output_mode.as_str() {
                    "auto" => "prism",
                    "prism" => "atspi",
                    "atspi" => "both",
                    _ => "auto",
                }
                .into();
            }),
            "sp_menuprism" => self.toggle_cfg(|c| c.speech.speak_menus_via_prism = !c.speech.speak_menus_via_prism),
            "enh_mainmenu" => self.toggle_cfg(|c| c.general.prefer_main_menu_on_login = !c.general.prefer_main_menu_on_login),
            "enh_auto_update" => self.toggle_cfg(|c| c.general.auto_check_updates = !c.general.auto_check_updates),
            "enh_check_update" => self.check_for_updates(false),
            "enh_conn_ing" => self.toggle_cfg(|c| c.audio.play_connecting_sound = !c.audio.play_connecting_sound),
            "enh_conn_ed" => self.toggle_cfg(|c| c.audio.play_connected_sound = !c.audio.play_connected_sound),
            "enh_disconn" => self.toggle_cfg(|c| c.audio.play_disconnect_sound = !c.audio.play_disconnect_sound),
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
                self.handle_accel(AccelAction::NextUnreadView);
            }
            "enh_reconnect" => {
                self.pop_top_menu();
                self.handle_accel(AccelAction::Reconnect);
            }
            "enh_debuglog" => {
                let path = Config::data_dir().join("debug.log");
                let raw = std::fs::read_to_string(&path).unwrap_or_else(|_| "(debug.log is empty)".into());
                let lines: Vec<&str> = raw.lines().collect();
                let tail = lines[lines.len().saturating_sub(200)..].join("\n");
                show_readonly_text_dialog(&self.frame, "debug.log (last 200 lines)", &tail, self.dialog_speech());
            }
            "enh_copyerr" => {
                let err = self.last_error.borrow().clone();
                if !err.is_empty() {
                    copy_to_clipboard(&err);
                    self.announce("Last error copied", true, false);
                } else {
                    self.announce("No error recorded", true, false);
                }
            }
            "connect" => self.prompt_connect(None),
            "disconnect" => {
                if let Some(c) = self.conn.borrow_mut().take() {
                    c.disconnect();
                }
                self.connected.set(false);
                self.menu_stack.borrow_mut().clear();
                self.push_local_menu(MENU_OFFLINE);
            }
            "copy_view" => {
                let text = self.history.borrow().active_view_text();
                copy_to_clipboard(&text);
                self.announce("View copied", true, false);
            }
            "clear_history" => {
                self.handle_accel(AccelAction::ClearHistory);
            }
            "save_history" | "save_view" => {
                let active_only = choice == "save_view";
                let dlg = FileDialog::builder(&self.frame)
                    .with_message(if active_only { "Save view" } else { "Save history" })
                    .with_default_file("history.txt")
                    .with_style(FileDialogStyle::Save | FileDialogStyle::OverwritePrompt)
                    .build();
                if dlg.show_modal() == ID_OK {
                    if let Some(path) = dlg.get_path() {
                        if let Err(e) = self.history.borrow().save_to_file(std::path::Path::new(&path), active_only) {
                            self.push_system_message(&format!("Save failed: {e}"));
                        }
                    }
                }
            }
            "history_report" => {
                let text = self.history.borrow().all_history_text();
                self.send(ClientMsg::HistoryReport { text });
            }
            "about" => show_about_dialog(&self.frame, &self.tr.borrow()),
            "quit" => {
                self.allow_quit.set(true);
                self.frame.close(true);
            }
            "back" => self.pop_top_menu(),
            _ => {}
        }
    }

    fn toggle_ch<F: FnOnce(&mut qcgc_core::config::ChannelConfig)>(&self, ci: usize, f: F) {
        {
            let mut cfg = self.config.borrow_mut();
            if let Some(ch) = cfg.active_interface_mut().channels.get_mut(ci) {
                f(ch);
            }
            let _ = cfg.save();
            self.history.borrow_mut().sync_config(&cfg);
        }
        self.theme_rev.set(self.theme_rev.get().wrapping_add(1));
        self.render_history();
        self.refresh_top_local_menu();
    }

    fn adjust_vol(&self, bus: u8, delta: f32) {
        let (aud_cfg, label, val) = {
            let mut c = self.config.borrow_mut();
            let (lbl, v) = match bus {
                1 => {
                    c.audio.notifications.volume = (c.audio.notifications.volume + delta).clamp(0.0, 100.0);
                    ("Notifications volume", c.audio.notifications.volume as i32)
                }
                2 => {
                    c.audio.streams.volume = (c.audio.streams.volume + delta).clamp(0.0, 100.0);
                    ("Music/streams volume", c.audio.streams.volume as i32)
                }
                _ => {
                    c.audio.sound.volume = (c.audio.sound.volume + delta).clamp(0.0, 100.0);
                    ("Sound volume", c.audio.sound.volume as i32)
                }
            };
            let _ = c.save();
            (c.audio.clone(), lbl, v)
        };
        self.audio.update_config(aud_cfg);
        self.refresh_top_local_menu();
        self.announce(&format!("{label}: {val}%"), true, false);
    }

    fn prompt_pane_search(self: &Rc<Self>) {
        let in_menu = self.menu_list.has_focus();
        self.search_in_menu.set(in_menu);
        let cur = self.search_query.borrow().clone();
        let v = json!({
            "title": if in_menu { "Search menu" } else { "Search history" },
            "message": "Find text (F3 next, Shift+F3 prev):",
            "value": cur,
        });
        if let Some(q) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
            if !q.trim().is_empty() {
                *self.search_query.borrow_mut() = q;
                self.repeat_pane_search(true);
            }
        }
    }

    fn repeat_pane_search(self: &Rc<Self>, forward: bool) {
        let query = self.search_query.borrow().clone();
        if query.trim().is_empty() {
            self.prompt_pane_search();
            return;
        }
        if self.search_in_menu.get() {
            let found = {
                let mut stack = self.menu_stack.borrow_mut();
                if let Some(m) = stack.last_mut() {
                    let hits = m.find_all_matching(&query);
                    if !hits.is_empty() {
                        let next = if forward {
                            hits.iter().copied().find(|&i| i > m.selected).unwrap_or(hits[0])
                        } else {
                            hits.iter().rev().copied().find(|&i| i < m.selected).unwrap_or(*hits.last().unwrap())
                        };
                        m.selected = next;
                        Some(next)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(idx) = found {
                self.select_menu_row(idx);
                self.announce_selected_menu_item(true);
            } else {
                self.audio.play_ui("menubounds");
                self.announce(&format!("No menu match for {query}"), true, false);
            }
        } else {
            let hit = self
                .history
                .borrow_mut()
                .find_in_active(&query, forward, false)
                .map(|(idx, e, _)| (idx, e.display_text.clone()));
            if let Some((idx, txt)) = hit {
                let pos = self
                    .history
                    .borrow()
                    .active()
                    .map(|v| Self::line_char_offset(v, idx))
                    .unwrap_or(0);
                self.history_ctrl.set_insertion_point(pos);
                self.announce(&txt, true, true);
            } else {
                self.audio.play_ui("menubounds");
                self.announce(&format!("No history match for {query}"), true, false);
            }
        }
    }

    fn handle_accel(self: &Rc<Self>, action: AccelAction) -> bool {
        match action {
            AccelAction::HistoryPrev | AccelAction::HistoryNext | AccelAction::HistoryFirst | AccelAction::HistoryLast => {
                let mv = match action {
                    AccelAction::HistoryPrev => CursorMove::Prev,
                    AccelAction::HistoryNext => CursorMove::Next,
                    AccelAction::HistoryFirst => CursorMove::First,
                    _ => CursorMove::Last,
                };
                if let Some((entry, pos, total)) = self.history.borrow_mut().move_cursor(mv) {
                    let (say_pos, line_pos) = {
                        let h = self.history.borrow();
                        let v = h.active();
                        (
                            v.map(|vw| vw.config.say_position).unwrap_or(false),
                            v.map(|vw| Self::line_char_offset(vw, pos - 1)).unwrap_or(0),
                        )
                    };
                    self.history_ctrl.set_insertion_point(line_pos);
                    let msg = if say_pos {
                        format!("{} ({pos}/{total})", entry.display_text)
                    } else {
                        entry.display_text.clone()
                    };
                    self.announce(&msg, true, true);
                } else {
                    self.audio.play_ui("menubounds");
                }
                true
            }
            AccelAction::ViewPrev => {
                if self.history.borrow_mut().step_view(-1).is_some() {
                    self.render_history();
                    let name = self.history.borrow().active().map(|v| v.config.name.clone());
                    if let Some(n) = name {
                        self.announce(&self.tr_view_name(&n), true, true);
                    }
                }
                true
            }
            AccelAction::ViewNext => {
                if self.history.borrow_mut().step_view(1).is_some() {
                    self.render_history();
                    let name = self.history.borrow().active().map(|v| v.config.name.clone());
                    if let Some(n) = name {
                        self.announce(&self.tr_view_name(&n), true, true);
                    }
                }
                true
            }
            AccelAction::ViewSelect(i) => {
                if self.history.borrow_mut().switch_view(i).is_some() {
                    self.render_history();
                    let name = self.history.borrow().active().map(|v| v.config.name.clone());
                    if let Some(n) = name {
                        self.announce(&self.tr_view_name(&n), true, true);
                    }
                }
                true
            }
            AccelAction::CopyCurrentLine => {
                if let Some(e) = self.history.borrow().active().and_then(|v| v.entries.get(v.cursor)) {
                    copy_to_clipboard(&e.display_text);
                    self.announce("Copied", true, false);
                }
                true
            }
            AccelAction::CopyActiveView => {
                copy_to_clipboard(&self.history.borrow().active_view_text());
                self.announce("View copied", true, false);
                true
            }
            AccelAction::HistoryLineAction => {
                if let Some(e) = self.history.borrow().active().and_then(|v| v.entries.get(v.cursor)) {
                    self.send(ClientMsg::HistoryLineAction {
                        data: e.text.clone(),
                    });
                }
                true
            }
            AccelAction::OpenCurrentLineUrl => {
                if let Some(url) = self
                    .history
                    .borrow()
                    .active()
                    .and_then(|v| v.entries.get(v.cursor))
                    .and_then(|e| extract_first_url(&e.display_text))
                {
                    open_browser_url(&url);
                }
                true
            }
            AccelAction::CycleVolumeBus => {
                let next = (self.active_vol_bus.get() + 1) % 3;
                self.active_vol_bus.set(next);
                let name = match next {
                    1 => "Notifications volume",
                    2 => "Music/streams volume",
                    _ => "Sound volume",
                };
                self.announce(name, true, false);
                true
            }
            AccelAction::ActiveVolDown => {
                self.adjust_vol(self.active_vol_bus.get(), -1.0);
                true
            }
            AccelAction::ActiveVolUp => {
                self.adjust_vol(self.active_vol_bus.get(), 1.0);
                true
            }
            AccelAction::OpenAudioSettings => {
                self.push_local_menu(MENU_AUDIO);
                true
            }
            AccelAction::StopAllAudio => {
                self.audio.stop_all();
                true
            }
            AccelAction::ToggleSpeech => {
                let (now_on, mode) = {
                    let mut cfg = self.config.borrow_mut();
                    cfg.speech.enabled = !cfg.speech.enabled;
                    let on = cfg.speech.enabled;
                    let m = cfg.speech.output_mode.clone();
                    let _ = cfg.save();
                    (on, m)
                };
                let msg = self.tr.borrow().get_plain(if now_on { "speechNowOn" } else { "speechNowOff" });
                if matches!(mode.as_str(), "prism" | "both") || (mode == "auto" && self.speech.has_speech_backend()) {
                    self.speech.output(&msg, true, true);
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
                    self.history_ctrl.set_focus();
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
                    self.chat_ctrl.set_focus();
                }
                true
            }
            AccelAction::ClearHistory => {
                self.history.borrow_mut().clear_active();
                self.render_history();
                self.announce("History cleared", true, false);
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
                if let Some(idx) = self.history.borrow().next_unread_view() {
                    self.history.borrow_mut().switch_view(idx);
                    self.render_history();
                    let name = self.history.borrow().active().map(|v| v.config.name.clone());
                    if let Some(n) = name {
                        self.announce(&self.tr_view_name(&n), true, true);
                    }
                }
                true
            }
            AccelAction::Reconnect => {
                if !self.connected.get() && !self.connecting.get() {
                    let cfg = self.config.borrow();
                    if !cfg.login.is_empty() && !cfg.password.is_empty() {
                        let sub = ConnectSubmission {
                            username: cfg.login.clone(),
                            password: cfg.password.clone(),
                            remember_password: cfg.security.remember_password,
                            auto_login: cfg.general.auto_login,
                        };
                        drop(cfg);
                        self.start_login(sub);
                    } else {
                        drop(cfg);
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

    fn handle_server_event(self: &Rc<Self>, ev: ServerEvent) {
        match ev {
            ServerEvent::Connecting { server } => {
                self.connecting.set(true);
                *self.current_server_label.borrow_mut() = server;
                self.update_title();
            }
            ServerEvent::TokenFetched { username, token, expires } => {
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
                *self.current_server_label.borrow_mut() = server;
                if self.config.borrow().audio.play_connected_sound {
                    self.audio.play_sound_on_bus("connected", -1, AudioBus::Sound);
                }
                self.update_title();
                self.menu_stack.borrow_mut().retain(|m| !m.is_local || m.id != -MENU_OFFLINE);
                self.render_menu();
            }
            ServerEvent::Disconnected { reason } => {
                self.connecting.set(false);
                self.connected.set(false);
                *self.connected_at.borrow_mut() = None;
                *self.last_error.borrow_mut() = reason.clone();
                self.audio.stop_bus(AudioBus::Stream);
                if self.config.borrow().audio.play_disconnect_sound {
                    self.audio.play_sound_on_bus("disconnect", -1, AudioBus::Sound);
                }
                self.update_title();
                let msg = format!("{} ({reason})", self.tr.borrow().get_plain("connclose"));
                self.push_system_message(&msg);
            }
            ServerEvent::LoginRefused { message } => {
                self.connecting.set(false);
                self.connected.set(false);
                *self.connected_at.borrow_mut() = None;
                *self.last_error.borrow_mut() = message.clone();
                self.audio.play_sound_on_bus("error", -1, AudioBus::Sound);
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
                self.audio.play_sound_on_bus("error", -1, AudioBus::Sound);
                let full = format!("{}\n{message}", self.tr.borrow().get_plain("connecterrorprolog"));
                self.push_system_message(&full);
                self.prompt_connect(Some(&full));
            }
            ServerEvent::Say { text, channel, interrupt } => {
                let arcade = self.lua_host.borrow().is_some();
                let (ch, active_updated) = self
                    .history
                    .borrow_mut()
                    .push_message(channel.max(0) as usize, &text, arcade);
                if active_updated {
                    self.render_history();
                }
                let win_active = self.window_active.get();
                if HistoryManager::should_play_sound(&ch, win_active, arcade) {
                    if ch.sound_type == "notification" {
                        self.audio.play_notification(&ch.sound);
                    } else {
                        self.audio.play_sound_on_bus(&ch.sound, channel, AudioBus::Sound);
                    }
                }
                if ch.desktop_notif && !win_active {
                    desktop_notify(&self.frame, "QuentinC Gameroom", &text);
                }
                if HistoryManager::should_speak(&ch, win_active, arcade) {
                    self.announce(&text, interrupt, !ch.no_braille);
                }
            }
            ServerEvent::PlaySound { sound, channel } => {
                let base_name = sound.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
                if base_name == "connecting" && !self.config.borrow().audio.play_connecting_sound {
                    return;
                }
                if (base_name == "connected" || base_name == "connect")
                    && !self.config.borrow().audio.play_connected_sound
                {
                    return;
                }
                self.audio.play_sound(&sound, channel);
            }
            ServerEvent::WebTip { message } => {
                if !message.is_empty() {
                    debug_log(&format!("webTip: {message}"));
                }
            }
            ServerEvent::ShowMenu(v) => self.push_or_update_server_menu(&v, false),
            ServerEvent::UpdateMenu(v) => self.push_or_update_server_menu(&v, true),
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
            ServerEvent::CloseMenu { id } => self.close_menu(id),
            ServerEvent::Prompt(v) => {
                let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                if let Some(value) = show_prompt_dialog(&self.frame, &v, self.dialog_speech()) {
                    self.send(ClientMsg::PromptResponse { id, value });
                }
            }
            ServerEvent::PromptNumber(v) => {
                let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                if let Some(value) = show_prompt_number_dialog(&self.frame, &v, self.dialog_speech()) {
                    self.send(ClientMsg::PromptNumberResponse { id, value });
                }
            }
            ServerEvent::MessageBox(v) => {
                let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                let result = show_message_box(&self.frame, &v, self.dialog_speech());
                self.send(ClientMsg::MessageBoxResponse { id, result });
            }
            ServerEvent::RequestAttention { count } => {
                if count >= 0 {
                    self.frame.request_user_attention(UserAttentionFlag::Info);
                    self.audio.play_notification("ding");
                }
            }
            ServerEvent::OpenBrowser { url, .. } => {
                if self.config.borrow().security.allow_auto_links {
                    open_browser_url(&url);
                }
            }
            ServerEvent::OpenBrowserHtml { html, .. } => open_browser_html(&html),
            ServerEvent::OpenLocalMenu { id } => self.open_local_menu(id),
            ServerEvent::LocalCommand { id } => {
                if id == 0x830 {
                    self.handle_accel(AccelAction::ToggleSpeech);
                } else if id >= 1013 && id <= 1199 {
                    self.push_local_menu(id);
                }
            }
            ServerEvent::FocusChat { flags } => {
                self.chat_ctrl.set_focus();
                if (flags & 1) != 0 {
                    self.chat_ctrl.select_all();
                }
            }
            ServerEvent::ChatFieldAction { text, flags } => {
                if (flags & 4) != 0 {
                    self.chat_ctrl.write_text(&text);
                } else if (flags & 8) == 0 {
                    self.chat_ctrl.set_value(&text);
                }
                if (flags & 1) != 0 {
                    self.chat_ctrl.set_focus();
                }
                if (flags & 2) != 0 {
                    self.chat_ctrl.select_all();
                } else if (flags & 0x10) == 0 {
                    self.chat_ctrl.set_insertion_point_end();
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
            ServerEvent::RunArcadeGame { name, .. } => {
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
                        let _ = tx_h.send(ServerEvent::Say { text, channel: ch, interrupt: true });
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
                let playing = if self.audio.is_playing(&name) { 1 } else { 0 };
                self.send(ClientMsg::PromptResponseInt { id, value: playing });
            }
            ServerEvent::Download { file, hash, .. } => {
                if !self.config.borrow().security.allow_auto_download {
                    return;
                }
                let tx = self.event_tx.clone();
                download_file_async(
                    file,
                    hash,
                    |_, _| {},
                    move |res| {
                        let msg = match res {
                            Ok(_) => "Download complete.".to_string(),
                            Err(e) => format!("Download failed: {e}"),
                        };
                        let _ = tx.send(ServerEvent::Say { text: msg, channel: 0, interrupt: false });
                    },
                );
            }
            ServerEvent::RequestFileInfo { file, id } => {
                let hash = sanitize_rel_path(&file)
                    .map(|clean| Config::data_dir().join(clean))
                    .and_then(|p| std::fs::read(p).ok())
                    .map(|b| sha256_hex(&b))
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
                show_readonly_text_dialog(&self.frame, &kind, &payload, self.dialog_speech());
            }
            ServerEvent::ChangeLanguage { language } => {
                self.tr.borrow_mut().reload(&self.assets.primary_dir(), &language);
                self.config.borrow_mut().general.locale = language;
                let _ = self.config.borrow().save();
                self.update_title();
                self.apply_theme();
                self.render_history();
            }
            ServerEvent::ProposeUpdate { mandatory, .. } => {
                let key = if mandatory { "DwnlMsg2" } else { "DwnlMsg1" };
                self.push_system_message(&self.tr.borrow().get_plain(key));
            }
            ServerEvent::RunUpdater { .. } => {
                self.check_for_updates(false);
            }
            ServerEvent::Quit => {
                self.allow_quit.set(true);
                self.frame.close(true);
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
                }
            }
        }
    }

    fn push_or_update_server_menu(self: &Rc<Self>, raw: &Value, bring_to_top: bool) {
        let v = raw.get("menu").filter(|x| x.is_object()).unwrap_or(raw);
        let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        let prefer_main = self.config.borrow().general.prefer_main_menu_on_login;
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
                // qcsalon.net sends 2800 (Main menu: Create/Join/Options) then 2808 (Actions/spectator)
                // both at login AND after `closeMenu id=0` on table exit. Keep 2800 on top!
                let is_lobby_actions = id == 2808 && !model.items.iter().any(|i| i.value == "+10" || i.value == "+113");
                if prefer_main
                    && !bring_to_top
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

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    if std::env::args().any(|a| a == "--version") {
        println!(
            "qcgc-wx {} (protocol {}, wxDragon)",
            env!("CARGO_PKG_VERSION"),
            CLIENT_VERSION
        );
        return;
    }
    if std::env::args().any(|a| a == "--check-update") {
        match check_github_update_blocking(env!("CARGO_PKG_VERSION"), true) {
            Ok(Some(info)) => println!("UPDATE_AVAILABLE {} -> {}", info.current_version, info.latest_version),
            Ok(None) => println!("UP_TO_DATE {}", env!("CARGO_PKG_VERSION")),
            Err(e) => {
                eprintln!("UPDATE_CHECK_ERROR {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let _ = wxdragon::main(|_| {
        let initial_cfg = Config::load();
        let _instance_guard = if !initial_cfg.general.allow_multi_instance {
            let checker = SingleInstanceChecker::new("QCGCWX30-wx", None);
            if checker.as_ref().map(|c| c.is_another_running()).unwrap_or(false) {
                log::info!("Existing qcgc-wx instance already running; exiting.");
                return;
            }
            checker
        } else {
            None
        };

        let assets = AssetStore::discover();
        let lang = if initial_cfg.general.locale.trim().is_empty() {
            detect_system_lang()
        } else {
            initial_cfg.general.locale.clone()
        };
        let tr = Rc::new(RefCell::new(Translations::load(&assets.primary_dir(), &lang)));
        let speech = SpeechEngine::start(SpeechSettings {
            engine: initial_cfg.speech.engine.clone(),
            voice: initial_cfg.speech.voice.clone(),
            volume: initial_cfg.speech.volume,
            rate: initial_cfg.speech.rate,
            pitch: initial_cfg.speech.pitch,
            braille_enabled: initial_cfg.speech.braille,
        });
        let audio = AudioEngine::start(assets.clone(), initial_cfg.audio.clone());
        let history = Rc::new(RefCell::new(HistoryManager::from_config(&initial_cfg)));
        let (event_tx, event_rx): (UnboundedSender<ServerEvent>, UnboundedReceiver<ServerEvent>) =
            mpsc::unbounded_channel();

        let auto_login = initial_cfg.general.auto_login;
        let saved_login = initial_cfg.login.clone();
        let saved_pass = initial_cfg.password.clone();
        let auto_upd = initial_cfg.general.auto_check_updates;
        let init_max = initial_cfg.general.open_maximized;
        let init_full = initial_cfg.general.open_fullscreen;
        let init_w = initial_cfg.active_interface().window_width.max(640);
        let init_h = initial_cfg.active_interface().window_height.max(480);
        let init_sash = initial_cfg.active_interface().splitter.position;
        let invert = initial_cfg.active_interface().splitter.invert;
        let config = Rc::new(RefCell::new(initial_cfg));

        let title = tr.borrow().fmt_plain("winTitle1", &[CLIENT_VERSION]);
        let frame = Frame::builder()
            .with_title(&title)
            .with_size(Size::new(init_w, init_h))
            .build();

        // Exact FUN_1400665c0 hierarchy: Frame -> main_panel -> (SplitterWindow + chat_label "&Chat :" + chat_ctrl)
        let main_panel = Panel::builder(&frame).build();
        let root_sizer = BoxSizer::builder(Orientation::Vertical).build();
        let splitter = SplitterWindow::builder(&main_panel).build();
        splitter.set_minimum_pane_size(120);

        let (hist_mnem, hist_plain, menu_mnem, menu_plain, chat_mnem, chat_plain) = {
            let t = tr.borrow();
            (
                t.get("history").to_string(),
                t.get_plain("history"),
                t.get("menulbl").to_string(),
                t.get_plain("menulbl"),
                t.get("chat").to_string(),
                t.get_plain("chat"),
            )
        };

        let hist_panel = Panel::builder(&splitter).build();
        let hist_sizer = BoxSizer::builder(Orientation::Vertical).build();
        let view_label = StaticText::builder(&hist_panel).with_label(&hist_mnem).build();
        // Match FUN_1400665c0 History wxTextCtrl style (`0x80c0b430`: MultiLine | ReadOnly | Rich2 | AutoUrl | ProcessEnter).
        let history_ctrl = TextCtrl::builder(&hist_panel)
            .with_style(
                TextCtrlStyle::MultiLine
                    | TextCtrlStyle::ReadOnly
                    | TextCtrlStyle::Rich2
                    | TextCtrlStyle::AutoUrl
                    | TextCtrlStyle::ProcessEnter
                    | TextCtrlStyle::WordWrap,
            )
            .with_value("")
            .build();
        history_ctrl.set_name(&hist_plain);
        hist_sizer.add(&view_label, 0, SizerFlag::Expand | SizerFlag::All, 2);
        hist_sizer.add(&history_ctrl, 1, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, 2);
        hist_panel.set_sizer(hist_sizer, true);

        let menu_panel = Panel::builder(&splitter).build();
        let menu_sizer = BoxSizer::builder(Orientation::Vertical).build();
        let menu_label = StaticText::builder(&menu_panel).with_label(&menu_mnem).build();
        let menu_list = ListBox::builder(&menu_panel).build();
        menu_list.set_name(&menu_plain);
        menu_sizer.add(&menu_label, 0, SizerFlag::Expand | SizerFlag::All, 2);
        menu_sizer.add(&menu_list, 1, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, 2);
        menu_panel.set_sizer(menu_sizer, true);

        let sash_pos = if init_sash > 120 { init_sash } else { (init_w * 55) / 100 };
        if invert {
            splitter.split_vertically(&menu_panel, &hist_panel, sash_pos);
        } else {
            splitter.split_vertically(&hist_panel, &menu_panel, sash_pos);
        }

        // Exact FUN_1400665c0 Chat StaticText ("&Chat :") immediately preceding Chat wxTextCtrl on main_panel.
        // In wxGTK3 ATK and Win32 MSAA/UIA, the immediately preceding StaticText sets the edit box's accessible label!
        let chat_row = BoxSizer::builder(Orientation::Horizontal).build();
        let chat_label = StaticText::builder(&main_panel).with_label(&chat_mnem).build();
        // Match FUN_1400665c0 chat input max length (`0xfff` = 4095).
        let chat_ctrl = TextCtrl::builder(&main_panel)
            .with_style(TextCtrlStyle::ProcessEnter)
            .build();
        chat_ctrl.set_max_length(0xfff);
        chat_ctrl.set_name(&chat_plain);
        chat_row.add(&chat_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left | SizerFlag::Right, 4);
        chat_row.add(&chat_ctrl, 1, SizerFlag::Expand | SizerFlag::Right, 4);

        root_sizer.add(&splitter, 1, SizerFlag::Expand | SizerFlag::All, 2);
        root_sizer.add_sizer(&chat_row, 0, SizerFlag::Expand | SizerFlag::Top | SizerFlag::Bottom, 4);
        main_panel.set_sizer(root_sizer, true);

        let frame_sizer = BoxSizer::builder(Orientation::Vertical).build();
        frame_sizer.add(&main_panel, 1, SizerFlag::Expand, 0);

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
            rebuilding_menu: Cell::new(false),
            connected: Cell::new(false),
            connecting: Cell::new(false),
            window_active: Cell::new(true),
            connected_at: RefCell::new(None),
            last_error: RefCell::new(String::new()),
            search_query: RefCell::new(String::new()),
            search_in_menu: Cell::new(false),
            current_server_label: RefCell::new(String::new()),
            allow_quit: Cell::new(false),
            rendered_view_idx: Cell::new(None),
            rendered_count: Cell::new(0),
            rendered_first_text: RefCell::new(String::new()),
            rendered_disable_colors: Cell::new(false),
            theme_rev: Cell::new(0),
            rendered_theme_rev: Cell::new(0),
            frame: frame.clone(),
            main_panel,
            splitter,
            view_label,
            history_ctrl: history_ctrl.clone(),
            menu_label,
            menu_list: menu_list.clone(),
            chat_label,
            chat_ctrl: chat_ctrl.clone(),
            pumping: Cell::new(false),
        });

        // Track window active state for exact speak_mode / sndplay_mode focus gating.
        {
            let s = state.clone();
            frame.on_activate(move |ev| {
                if let WindowEventData::Activate(a) = ev {
                    s.window_active.set(a.is_active());
                }
            });
        }

        // History context menu actions (FUN_140061ed0: Copy, Select all, Clear history).
        {
            let s = state.clone();
            frame.on_menu_selected(move |ev| {
                match ev.get_id() {
                    9001 => {
                        let sel = s.history_ctrl.get_string_selection();
                        if !sel.is_empty() {
                            copy_to_clipboard(&sel);
                        } else if let Some(e) = s.history.borrow().active().and_then(|v| v.entries.get(v.cursor)) {
                            copy_to_clipboard(&e.display_text);
                        }
                    }
                    9002 => {
                        s.history_ctrl.set_selection(-1, -1);
                    }
                    9003 => {
                        s.handle_accel(AccelAction::ClearHistory);
                    }
                    _ => ev.skip(true),
                }
            });
        }

        // Chat submit + history recall
        {
            let s = state.clone();
            chat_ctrl.on_enter_pressed(move |_| {
                let text = s.chat_ctrl.get_value();
                if text.trim().is_empty() {
                    return;
                }
                s.chat_ctrl.set_value("");
                s.chat_sent_history.borrow_mut().push(text.clone());
                s.chat_hist_cursor.set(None);
                s.send(ClientMsg::Chat(text));
            });
        }

        // Menu selection sync + double-click activation
        let debug_keys = std::env::var_os("QCGC_DEBUG_KEYS").is_some();
        {
            let s = state.clone();
            menu_list.on_selection_changed(move |ev| {
                if s.rebuilding_menu.get() {
                    return;
                }
                if let Some(sel) = ev.get_selection().filter(|&i| i >= 0) {
                    let mut stack = s.menu_stack.borrow_mut();
                    if let Some(top) = stack.last_mut() {
                        top.selected = sel as usize;
                    }
                    drop(stack);
                    s.audio.play_ui("menumove");
                    s.announce_selected_menu_item(false);
                }
            });
        }
        {
            let s = state.clone();
            menu_list.on_item_double_clicked(move |ev| {
                if let Some(sel) = ev.get_selection().filter(|&i| i >= 0) {
                    s.activate_selected_menu(sel as usize);
                }
            });
        }

        // Global CHAR_HOOK: exact 31 QCGC accelerators (`FUN_1400665c0`), 3-pane Tab cycle,
        // local menu inline keys (`FUN_140027700`), MenuListCtrl exact nav (`FUN_1400733f0`),
        // 500ms typeahead (`FUN_140073dc0`), `keyInMenu` / `passKeys`, and empty-stack `ClientMsg::Key`!
        // Note: wxDragon resets `event.Skip(true)` before invoking every callback, so consumed
        // keys MUST explicitly call `kev.event.skip(false)` or GTK3/Win32 will also process them!
        {
            let s = state.clone();
            frame.on_char_hook(move |ev| {
                let WindowEventData::Keyboard(kev) = ev else {
                    return;
                };
                let kc = kev.get_key_code().unwrap_or(0);
                let mods = modifiers_from_wx(&kev);
                let typing_chat = s.chat_ctrl.has_focus();
                let in_menu = s.menu_list.has_focus();
                let in_hist = s.history_ctrl.has_focus();
                let consumed = (|| -> bool {
                    // Context / Menu key (`Menu` / `WindowsMenu`) opens local Settings.
                    if matches!(kc, WXK_MENU | WXK_WINDOWS_MENU) {
                        s.open_local_menu(0);
                        return true;
                    }
                    let Some(lkey) = logical_key_from_wx_event(&kev) else {
                        return false;
                    };

                    if mods.shift && !mods.ctrl && !mods.alt && lkey == LogicalKey::F(10) {
                        if in_hist {
                            // Exact FUN_140062280: Shift+F10 inside History opens Copy / Select all / Clear history.
                            s.show_history_context_menu();
                        } else {
                            s.open_local_menu(0);
                        }
                        return true;
                    }
                    if mods.alt && mods.shift && !mods.ctrl && matches!(lkey, LogicalKey::Char('o')) {
                        s.open_local_menu(0);
                        return true;
                    }

                    let in_local_menu = s.menu_stack.borrow().last().map(|m| m.id < 0).unwrap_or(false);

                    if !typing_chat && !in_local_menu {
                        if let Some(ref host) = *s.lua_host.borrow() {
                            if let Some(code) = encode_server_key(lkey, mods) {
                                host.input.key_down(code);
                            }
                        }
                    }

                    // F3 / Shift+F3 search repeat
                    if !mods.ctrl && !mods.alt && !mods.meta && lkey == LogicalKey::F(3)
                        && !s.search_query.borrow().is_empty()
                    {
                        s.repeat_pane_search(!mods.shift);
                        return true;
                    }

                    // 1. Exact 31 QCGC MainWindow accelerators + non-conflicting enhancements
                    if let Some(accel) = match_accelerator(lkey, mods) {
                        s.handle_accel(accel);
                        return true;
                    }

                    // 1.5. Strict 3-pane Tab / Shift+Tab cycling (`FUN_1400733f0`)
                    if !mods.ctrl && !mods.alt && !mods.meta && lkey == LogicalKey::Tab {
                        if mods.shift {
                            if in_menu {
                                s.history_ctrl.set_focus();
                            } else if typing_chat {
                                s.focus_menu_selected();
                            } else {
                                s.chat_ctrl.set_focus();
                            }
                        } else if in_menu {
                            s.chat_ctrl.set_focus();
                        } else if typing_chat {
                            s.history_ctrl.set_focus();
                        } else {
                            s.focus_menu_selected();
                        }
                        return true;
                    }

                    // 2. Chat edit box local Escape, sent-history recall (`FUN_140061310`),
                    //    and server shortcut forwarding (`FUN_14005f0b0`: Ctrl+F/Shift+F/R/..., F1..F4, F9..F11).
                    if typing_chat {
                        if mods.is_empty() && lkey == LogicalKey::Escape {
                            s.focus_menu_selected();
                            return true;
                        }
                        if mods.is_empty() && matches!(lkey, LogicalKey::Up | LogicalKey::Down) {
                            let hist = s.chat_sent_history.borrow();
                            if !hist.is_empty() {
                                let next_cur = match (s.chat_hist_cursor.get(), lkey) {
                                    (None, LogicalKey::Up) => Some(hist.len() - 1),
                                    (Some(i), LogicalKey::Up) => Some(i.saturating_sub(1)),
                                    (Some(i), LogicalKey::Down) if i + 1 < hist.len() => Some(i + 1),
                                    _ => None,
                                };
                                s.chat_hist_cursor.set(next_cur);
                                match next_cur {
                                    Some(i) => {
                                        let txt = &hist[i];
                                        s.chat_ctrl.set_value(txt);
                                        let (from, to) = chat_recall_selection(txt);
                                        s.chat_ctrl.set_selection(from, to);
                                    }
                                    None => s.chat_ctrl.set_value(""),
                                }
                                return true;
                            }
                        }
                        if s.connected.get() && should_forward_text_key(lkey, mods) {
                            if let Some(code) = encode_server_key(lkey, mods) {
                                s.send(ClientMsg::Key(code));
                                return true;
                            }
                        }
                        return false;
                    }

                    // 3. MenuListBox exact parity (`FUN_1400733f0`, `FUN_140027700`, `FUN_140028050`, `FUN_140073dc0`)
                    if in_menu {
                        if let Some(top) = s.active_menu() {
                            // Local menu inline Left/Right/Delete/Ctrl+Up/Down adjustments
                            if top.is_local && s.handle_local_menu_key(top.id, top.selected, lkey, mods) {
                                return true;
                            }

                            // Enter / NumpadEnter
                            if mods.is_empty() && matches!(lkey, LogicalKey::Return | LogicalKey::NumpadEnter) {
                                let sel = s.menu_list.get_selection().map(|i| i as usize).unwrap_or(top.selected);
                                s.activate_selected_menu(sel);
                                return true;
                            }

                            // Escape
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
                                return true;
                            }

                            // Up/Down/Home/End (+ Shift=Home/End) & multi-column Left/Right, skipping dividers
                            if !mods.alt && !mods.ctrl {
                                match lkey {
                                    LogicalKey::Up
                                    | LogicalKey::Down
                                    | LogicalKey::Home
                                    | LogicalKey::End
                                    | LogicalKey::NumpadUp
                                    | LogicalKey::NumpadDown
                                    | LogicalKey::NumpadHome
                                    | LogicalKey::NumpadEnd => {
                                        let is_home_end = mods.shift
                                            || matches!(
                                                lkey,
                                                LogicalKey::Home
                                                    | LogicalKey::End
                                                    | LogicalKey::NumpadHome
                                                    | LogicalKey::NumpadEnd
                                            );
                                        let is_up = matches!(
                                            lkey,
                                            LogicalKey::Up
                                                | LogicalKey::Home
                                                | LogicalKey::NumpadUp
                                                | LogicalKey::NumpadHome
                                        );
                                        let (prev_idx, new_idx, hit_bound, cols, len) = {
                                            let stack = s.menu_stack.borrow();
                                            if let Some(m) = stack.last() {
                                                let mut probe = m.clone();
                                                let (ni, hb) = if is_home_end {
                                                    let target = if is_up {
                                                        0
                                                    } else {
                                                        probe.items.len().saturating_sub(1)
                                                    };
                                                    probe.jump_to(target)
                                                } else {
                                                    let c = probe.columns as isize;
                                                    probe.move_selection(if is_up { -c } else { c })
                                                };
                                                (m.selected, ni, hb, m.columns, m.items.len())
                                            } else {
                                                (0, 0, true, 1, 0)
                                            }
                                        };
                                        if hit_bound {
                                            s.audio.play_ui("menubounds");
                                            return true;
                                        }
                                        // Let native GtkTreeView / Win32 ListBox handle normal single-column
                                        // moves when no divider is skipped so AT-SPI2 / MSAA / UIA emit genuine
                                        // focus/active-descendant events to Linda, Orca, NVDA, and JAWS!
                                        let expected_native = if is_home_end {
                                            if is_up { 0 } else { len.saturating_sub(1) }
                                        } else if is_up {
                                            prev_idx.saturating_sub(1)
                                        } else {
                                            (prev_idx + 1).min(len.saturating_sub(1))
                                        };
                                        if cols == 1 && !mods.shift && new_idx == expected_native {
                                            return false;
                                        }
                                        if let Some(m) = s.menu_stack.borrow_mut().last_mut() {
                                            m.selected = new_idx;
                                        }
                                        s.select_menu_row(new_idx);
                                        s.audio.play_ui("menumove");
                                        s.announce_selected_menu_item(false);
                                        return true;
                                    }
                                    LogicalKey::Left
                                    | LogicalKey::Right
                                    | LogicalKey::NumpadLeft
                                    | LogicalKey::NumpadRight
                                        if top.columns > 1 =>
                                    {
                                        let d = if matches!(lkey, LogicalKey::Left | LogicalKey::NumpadLeft) {
                                            -1
                                        } else {
                                            1
                                        };
                                        let (new_idx, hit_bound) = s
                                            .menu_stack
                                            .borrow_mut()
                                            .last_mut()
                                            .map(|m| m.move_selection(d))
                                            .unwrap_or((0, true));
                                        if hit_bound {
                                            s.audio.play_ui("menubounds");
                                        } else {
                                            s.select_menu_row(new_idx);
                                            s.audio.play_ui("menumove");
                                            s.announce_selected_menu_item(false);
                                        }
                                        return true;
                                    }
                                    _ => {}
                                }
                            }

                            // 500ms multi-char typeahead + quick_select (`FUN_140073dc0`, `FUN_1400733f0`).
                            if mods.is_empty() && !top.pass_keys && (top.letter_navigation || top.quick_select) {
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
                                            s.menu_list.set_selection(target as u32, true);
                                            s.menu_list.ensure_visible(target as i32);
                                            s.activate_selected_menu(target);
                                            return true;
                                        }
                                    }
                                    if top.letter_navigation {
                                        let prefix = s.typeahead.borrow_mut().push(ch, Instant::now()).to_string();
                                        let prefer_cur = prefix.chars().count() > 1;
                                        let found = {
                                            let mut stack = s.menu_stack.borrow_mut();
                                            stack.last_mut().and_then(|m| {
                                                let idx = m.find_by_prefix(&prefix, prefer_cur)?;
                                                m.selected = idx;
                                                Some(idx)
                                            })
                                        };
                                        if let Some(idx) = found {
                                            s.select_menu_row(idx);
                                            s.announce_selected_menu_item(false);
                                            return true;
                                        }
                                    }
                                    // Exact FUN_1400733f0: do NOT leak plain chars to the server when
                                    // !pass_keys && (letterNavigation || quickSelect).
                                    s.audio.play_ui("menubounds");
                                    return true;
                                }
                            }

                            // Server key routing matching FUN_1400733f0 / FUN_140028050:
                            // `passKeys` -> `keyInMenu` (falling back to `key` if menu empty/out-of-range), else `key`.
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
                                            | LogicalKey::NumpadLeft
                                            | LogicalKey::NumpadRight
                                            | LogicalKey::Space
                                            | LogicalKey::Backspace
                                            | LogicalKey::Delete
                                            | LogicalKey::Char(_)
                                            | LogicalKey::NumpadDigit(_)
                                    ))
                            {
                                if let Some(code) = encode_server_key(lkey, mods) {
                                    let space_on_toggle = lkey == LogicalKey::Space
                                        && top.current().map(|i| i.checkable).unwrap_or(false);
                                    if (top.pass_keys || space_on_toggle) && top.selected < top.items.len() {
                                        s.send(ClientMsg::KeyInMenu {
                                            id: top.id,
                                            index: top.selected as i32,
                                            key: code,
                                            value: top.current().map(|i| i.value.clone()).unwrap_or_default(),
                                        });
                                    } else {
                                        s.send(ClientMsg::Key(code));
                                    }
                                    return true;
                                }
                            }
                            // Suppress GTK3 GtkTreeView's built-in `start-interactive-search` popup on Ctrl+F
                            // when offline or inside local Settings menus (connected server menus already
                            // forwarded Ctrl+F -> 0x246 Friends list above).
                            if mods.ctrl && !mods.alt && !mods.shift && lkey == LogicalKey::Char('f') {
                                return true;
                            }
                        } else if s.connected.get() {
                            // Exact FUN_1400733f0: when menu_stack is EMPTY (e.g. after closeMenu id=0 upon
                            // joining a table!), forward ALL non-Tab keys straight to the server as `cmd=key`!
                            if let Some(code) = encode_server_key(lkey, mods) {
                                s.send(ClientMsg::Key(code));
                                return true;
                            }
                        }
                    }

                    // 4. Exact FUN_14005f0b0 forwarding from History (and remaining window controls) + F-keys.
                    if s.connected.get()
                        && (should_forward_text_key(lkey, mods) || matches!(lkey, LogicalKey::F(_)))
                    {
                        if let Some(code) = encode_server_key(lkey, mods) {
                            s.send(ClientMsg::Key(code));
                            return true;
                        }
                    }

                    false
                })();

                if debug_keys {
                    debug_log(&format!(
                        "WX CHAR_HOOK kc={kc} raw={:?} uni={:?} ctrl={} alt={} shift={} in_menu={in_menu} in_chat={typing_chat} in_hist={in_hist} consumed={consumed}",
                        kev.get_raw_key_code(),
                        kev.get_unicode_key(),
                        mods.ctrl,
                        mods.alt,
                        mods.shift,
                    ));
                }
                kev.event.skip(!consumed);
            });
        }

        // Lua key release tracking
        {
            let s = state.clone();
            frame.on_key_up(move |ev| {
                let WindowEventData::Keyboard(kev) = ev else {
                    return;
                };
                if !s.chat_ctrl.has_focus() && s.menu_stack.borrow().last().map(|m| m.id >= 0).unwrap_or(true) {
                    if let Some(ref host) = *s.lua_host.borrow() {
                        if let Some(lkey) = logical_key_from_wx_event(&kev) {
                            if let Some(code) = encode_server_key(lkey, modifiers_from_wx(&kev)) {
                                host.input.key_up(code);
                            }
                        }
                    }
                }
                kev.event.skip(true);
            });
        }

        // Close confirmation + clean shutdown + save geometry
        {
            let s = state.clone();
            frame.on_close(move |ev| {
                let should_confirm = !s.allow_quit.get()
                    && s.connected.get()
                    && s.config.borrow().general.confirm_on_quit;
                if should_confirm {
                    let v = json!({
                        "title": s.tr.borrow().fmt_plain("winTitle1", &[CLIENT_VERSION]),
                        "message": s.tr.borrow().get_plain("confirmquit"),
                        "flags": 0x0A,
                    });
                    if show_message_box(&s.frame, &v, s.dialog_speech()) != 2 {
                        if let WindowEventData::General(raw) = ev {
                            raw.veto();
                            raw.skip(false);
                        }
                        return;
                    }
                }
                {
                    let mut cfg = s.config.borrow_mut();
                    let sz = s.frame.get_size();
                    let sash = s.splitter.sash_position();
                    let iface = cfg.active_interface_mut();
                    iface.window_width = sz.width.max(400);
                    iface.window_height = sz.height.max(300);
                    if sash > 100 {
                        iface.splitter.position = sash;
                    }
                    let _ = cfg.save();
                }
                if let Some(c) = s.conn.borrow_mut().take() {
                    c.disconnect();
                }
                if let Some(mut host) = s.lua_host.borrow_mut().take() {
                    host.stop();
                }
                s.audio.shutdown();
                s.speech.shutdown();
                if let WindowEventData::General(raw) = ev {
                    raw.skip(true);
                }
            });
        }

        // 16ms ServerEvent pump timer with modal re-entrancy guard
        let rx_cell = Rc::new(RefCell::new(event_rx));
        let pump_timer = Box::leak(Box::new(Timer::new(&frame)));
        {
            let s = state.clone();
            let rx_c = rx_cell;
            pump_timer.on_tick(move |_| {
                if s.pumping.replace(true) {
                    return;
                }
                let mut batch = Vec::new();
                if let Ok(mut rx) = rx_c.try_borrow_mut() {
                    while let Ok(ev) = rx.try_recv() {
                        batch.push(ev);
                    }
                }
                for ev in batch {
                    s.handle_server_event(ev);
                }
                s.pumping.set(false);
            });
        }
        pump_timer.start(16, false);

        // Silent startup update check (2s one-shot)
        if auto_upd {
            let upd_timer = Box::leak(Box::new(Timer::new(&frame)));
            let s = state.clone();
            upd_timer.on_tick(move |_| {
                s.check_for_updates(true);
            });
            upd_timer.start(2000, true);
        }

        frame.set_sizer(frame_sizer, true);
        state.apply_theme();
        state.render_history();
        state.render_menu();
        if init_max {
            frame.maximize(true);
        }
        if init_full {
            frame.show_full_screen(true);
        }
        frame.show(true);
        frame.centre();

        // Keep single-instance guard alive for the lifetime of the wx event loop
        if let Some(guard) = _instance_guard {
            let _ = Box::leak(Box::new(guard));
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
    });
}
