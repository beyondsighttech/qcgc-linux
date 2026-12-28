//! Exact in-pane local Settings menu stack matching `qcgc_exact.exe`
//! (`FUN_14001ee80`, `FUN_140024a70`, `FUN_140026370`, `FUN_140027700`).
//!
//! Replaces the non-standard 4-tab popup `OptionsDialog` with native `MenuListCtrl`
//! menus navigated with Up/Down/Enter/Escape/Left/Right/Delete exactly like Windows QCGC.

#[allow(unused_imports)]
pub use qcgc_core::local_menus::{
    MENU_AUDIO, MENU_AUDIO_DEV_NOTIF, MENU_AUDIO_DEV_SOUND, MENU_AUDIO_DEV_STREAMS,
    MENU_CHANNEL_BASE, MENU_CHANNELS, MENU_COLOURS, MENU_ENHANCEMENTS, MENU_GENERAL,
    MENU_INTERFACE, MENU_JOYPAD, MENU_OFFLINE, MENU_PROFILES, MENU_ROOT_LOCAL, MENU_SECURITY,
    MENU_SPEECH, MENU_VIEW_BASE, MENU_VIEWS, build_local_menu_model,
};

use crate::audio::AudioBus;
use crate::config::{
    CHANNEL_COLORS_LIGHT, ColorScheme, Config, InterfaceConfig, PREDEF_COLORS_DARK,
    PREDEF_COLORS_LIGHT, ViewConfig,
};
use crate::ui::AppState;
use crate::ui::dialogs::{show_message_box, show_prompt_dialog};
use gtk4::prelude::*;
use serde_json::json;
use std::collections::HashMap;
use std::rc::Rc;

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
