//! Full accessible 4-tab Options dialog matching Windows QCGC:
//! 1. General (`genOpt`): language, confirm quit, maximize, fullscreen, tray, auto login, tooltips, userlog, multi-instance
//! 2. Audio & TTS (`audioOpt`): OpenAL devices + SFX/Notif/Streams volumes + ducking + interface sounds + Prism backend/voice/volume/rate/pitch/braille
//! 3. Reading & Appearance (`chanOpt`): visual theme (auto/light/dark/classic), splitter orientation/invert, font, disable colors, preset light/dark colors, per-channel speech/sound/timestamp/notification/braille/arcade toggles
//! 4. Security (`secuOpt`): secure-only, remember password, auto links, auto download, profiles, restore defaults

use crate::audio::AudioEngine;
use crate::config::{ColorScheme, Config};
use crate::i18n::{SUPPORTED_LANGS, Translations};
use crate::speech::SpeechEngine;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, DropDown, Entry, Grid, Label, Notebook,
    Orientation, Scale, ScrolledWindow, SpinButton, StringList, Window,
};
use std::cell::RefCell;
use std::rc::Rc;

pub fn show_options_dialog(
    parent: &Window,
    config: Rc<RefCell<Config>>,
    tr: Rc<RefCell<Translations>>,
    speech: SpeechEngine,
    audio: AudioEngine,
    on_applied: Rc<dyn Fn()>,
) {
    let tr_ref = tr.borrow();
    let cfg_snap = config.borrow().clone();
    let iface = cfg_snap.active_interface().clone();

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(tr_ref.get_plain("genOpt"))
        .default_width(680)
        .default_height(560)
        .build();

    let root = GtkBox::new(Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let notebook = Notebook::new();
    notebook.set_vexpand(true);

    // ------------------------------------------------------------------------
    // Tab 1: General
    // ------------------------------------------------------------------------
    let gen_box = GtkBox::new(Orientation::Vertical, 8);
    gen_box.set_margin_top(10);
    gen_box.set_margin_bottom(10);
    gen_box.set_margin_start(10);
    gen_box.set_margin_end(10);

    let lang_items: Vec<&str> = SUPPORTED_LANGS.iter().map(|(_, name)| *name).collect();
    let lang_dd = DropDown::from_strings(&lang_items);
    let cur_lang_idx = SUPPORTED_LANGS
        .iter()
        .position(|(code, _)| *code == tr_ref.lang)
        .unwrap_or(0);
    lang_dd.set_selected(cur_lang_idx as u32);
    let lang_row = labeled_row("Language:", &lang_dd);
    gen_box.append(&lang_row);

    let chk_confirm = CheckButton::with_label(&tr_ref.get_plain("askconfbq"));
    chk_confirm.set_active(cfg_snap.general.confirm_on_quit);
    let chk_max = CheckButton::with_label(&tr_ref.get_plain("openMaximized"));
    chk_max.set_active(cfg_snap.general.open_maximized);
    let chk_full = CheckButton::with_label(&tr_ref.get_plain("openFullScreen"));
    chk_full.set_active(cfg_snap.general.open_fullscreen);
    let chk_tray = CheckButton::with_label(&tr_ref.get_plain("useTrayIcon"));
    chk_tray.set_active(cfg_snap.general.tray_icon);
    let chk_auto = CheckButton::with_label(&tr_ref.get_plain("useAutoLogin"));
    chk_auto.set_active(cfg_snap.general.auto_login);
    let chk_tt = CheckButton::with_label(&tr_ref.get_plain("usetooltips"));
    chk_tt.set_active(cfg_snap.general.tooltips_on);
    let chk_say_tt = CheckButton::with_label(&tr_ref.get_plain("usesaytooltips"));
    chk_say_tt.set_active(cfg_snap.general.say_menu_tooltips);
    let spin_tt_delay = SpinButton::with_range(0.1, 5.0, 0.1);
    spin_tt_delay.set_digits(1);
    spin_tt_delay.set_value(cfg_snap.general.tooltip_delay_sec as f64);
    let spin_say_tt_delay = SpinButton::with_range(0.1, 5.0, 0.1);
    spin_say_tt_delay.set_digits(1);
    spin_say_tt_delay.set_value(cfg_snap.general.say_tooltip_delay_sec as f64);
    let chk_autolog = CheckButton::with_label(&tr_ref.get_plain("autolog"));
    chk_autolog.set_active(cfg_snap.userlog.enabled);
    let log_dir_entry = Entry::new();
    log_dir_entry.set_text(&cfg_snap.userlog.dir);
    let log_dir_row = labeled_row(&tr_ref.get_plain("logfolder"), &log_dir_entry);

    for w in [
        &chk_confirm,
        &chk_max,
        &chk_full,
        &chk_tray,
        &chk_auto,
        &chk_tt,
        &chk_say_tt,
        &chk_autolog,
    ] {
        gen_box.append(w);
    }
    gen_box.append(&labeled_row(&tr_ref.get_plain("tooltipdelay"), &spin_tt_delay));
    gen_box.append(&labeled_row(&tr_ref.get_plain("saytooltipdelay"), &spin_say_tt_delay));
    gen_box.append(&log_dir_row);
    notebook.append_page(&gen_box, Some(&Label::new(Some(&tr_ref.get_plain("genOpt")))));

    // ------------------------------------------------------------------------
    // Tab 2: Audio & Prism TTS
    // ------------------------------------------------------------------------
    let aud_scroll = ScrolledWindow::new();
    let aud_box = GtkBox::new(Orientation::Vertical, 8);
    aud_box.set_margin_top(10);
    aud_box.set_margin_bottom(10);
    aud_box.set_margin_start(10);
    aud_box.set_margin_end(10);

    let vol_sound = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 5.0);
    vol_sound.set_value(cfg_snap.audio.sound.volume as f64);
    vol_sound.set_hexpand(true);
    let vol_notif = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 5.0);
    vol_notif.set_value(cfg_snap.audio.notifications.volume as f64);
    vol_notif.set_hexpand(true);
    let vol_stream = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 5.0);
    vol_stream.set_value(cfg_snap.audio.streams.volume as f64);
    vol_stream.set_hexpand(true);

    aud_box.append(&labeled_row("Sound volume (%):", &vol_sound));
    aud_box.append(&labeled_row("Notifications volume (%):", &vol_notif));
    aud_box.append(&labeled_row("Music/streams volume (%):", &vol_stream));

    let devices = audio.devices();
    let dev_refs: Vec<&str> = devices.iter().map(String::as_str).collect();
    let dd_dev_sfx = DropDown::from_strings(&dev_refs);
    if let Some(i) = devices.iter().position(|d| d == &cfg_snap.audio.sound.device) {
        dd_dev_sfx.set_selected(i as u32);
    }
    let dd_dev_notif = DropDown::from_strings(&dev_refs);
    if let Some(i) = devices.iter().position(|d| d == &cfg_snap.audio.notifications.device) {
        dd_dev_notif.set_selected(i as u32);
    }
    let dd_dev_stream = DropDown::from_strings(&dev_refs);
    if let Some(i) = devices.iter().position(|d| d == &cfg_snap.audio.streams.device) {
        dd_dev_stream.set_selected(i as u32);
    }
    aud_box.append(&labeled_row(&tr_ref.get_plain("sounddevice"), &dd_dev_sfx));
    aud_box.append(&labeled_row(&tr_ref.get_plain("notifdevice"), &dd_dev_notif));
    aud_box.append(&labeled_row(&tr_ref.get_plain("streamsdevice"), &dd_dev_stream));

    let chk_duck = CheckButton::with_label(&tr_ref.get_plain("duke"));
    chk_duck.set_active(cfg_snap.audio.notifications.duck_in_arcade);
    let chk_no_ui_snd = CheckButton::with_label(&tr_ref.get_plain("interfaceSounds"));
    chk_no_ui_snd.set_active(!cfg_snap.audio.sound.interface_sounds);
    aud_box.append(&chk_duck);
    aud_box.append(&chk_no_ui_snd);

    // Prism screen reader / TTS controls
    let sr_status = speech.status();
    let sr_header = Label::new(Some(&format!(
        "Prism TTS / Screen Reader (v{} — active: {})",
        sr_status.prism_version,
        if sr_status.active_backend.is_empty() {
            "none"
        } else {
            &sr_status.active_backend
        }
    )));
    sr_header.set_halign(Align::Start);
    sr_header.add_css_class("heading");
    aud_box.append(&sr_header);

    let mut engine_names = vec!["auto".to_string(), "none".to_string()];
    for b in &sr_status.available_backends {
        if !engine_names.contains(&b.name) {
            engine_names.push(b.name.clone());
        }
    }
    let eng_refs: Vec<&str> = engine_names.iter().map(String::as_str).collect();
    let dd_sr_engine = DropDown::from_strings(&eng_refs);
    if let Some(i) = engine_names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(&cfg_snap.speech.engine))
    {
        dd_sr_engine.set_selected(i as u32);
    }
    aud_box.append(&labeled_row(&tr_ref.get_plain("screenreader"), &dd_sr_engine));

    let mut voice_names = vec!["(default)".to_string()];
    for v in &sr_status.voices {
        voice_names.push(v.name.clone());
    }
    let voice_model = StringList::new(&voice_names.iter().map(String::as_str).collect::<Vec<_>>());
    let dd_sr_voice = DropDown::new(Some(voice_model), gtk4::Expression::NONE);
    if let Some(i) = voice_names.iter().position(|n| n == &cfg_snap.speech.voice) {
        dd_sr_voice.set_selected(i as u32);
    }
    aud_box.append(&labeled_row(&tr_ref.get_plain("srvoice"), &dd_sr_voice));

    let sr_vol = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 5.0);
    sr_vol.set_value(cfg_snap.speech.volume as f64);
    sr_vol.set_hexpand(true);
    let sr_rate = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 5.0);
    sr_rate.set_value(cfg_snap.speech.rate as f64);
    sr_rate.set_hexpand(true);
    let sr_pitch = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 5.0);
    sr_pitch.set_value(cfg_snap.speech.pitch as f64);
    sr_pitch.set_hexpand(true);
    let chk_braille = CheckButton::with_label("Enable Prism braille output");
    chk_braille.set_active(cfg_snap.speech.braille);

    aud_box.append(&labeled_row(&tr_ref.get_plain("srvolume"), &sr_vol));
    aud_box.append(&labeled_row(&tr_ref.get_plain("srrate"), &sr_rate));
    aud_box.append(&labeled_row(&tr_ref.get_plain("srpitch"), &sr_pitch));
    aud_box.append(&chk_braille);

    let test_speech_btn = Button::with_label("Test Prism speech");
    let speech_test = speech.clone();
    test_speech_btn.connect_clicked(move |_| {
        speech_test.output("Prism speech test from QuentinC Gameroom Linux.", true, true);
    });
    test_speech_btn.set_halign(Align::Start);
    aud_box.append(&test_speech_btn);

    aud_scroll.set_child(Some(&aud_box));
    notebook.append_page(&aud_scroll, Some(&Label::new(Some(&tr_ref.get_plain("audioOpt")))));

    // ------------------------------------------------------------------------
    // Tab 3: Reading & Appearance
    // ------------------------------------------------------------------------
    let app_scroll = ScrolledWindow::new();
    let app_box = GtkBox::new(Orientation::Vertical, 8);
    app_box.set_margin_top(10);
    app_box.set_margin_bottom(10);
    app_box.set_margin_start(10);
    app_box.set_margin_end(10);

    let mut profile_names: Vec<String> = cfg_snap.profiles.keys().cloned().collect();
    profile_names.sort();
    let prof_refs: Vec<&str> = profile_names.iter().map(String::as_str).collect();
    let dd_profile = DropDown::from_strings(&prof_refs);
    if let Some(i) = profile_names.iter().position(|p| p == &cfg_snap.active_profile) {
        dd_profile.set_selected(i as u32);
    }
    let prof_name_entry = Entry::new();
    prof_name_entry.set_placeholder_text(Some(&tr_ref.get_plain("profileNameL")));
    let prof_btns = GtkBox::new(Orientation::Horizontal, 6);
    let btn_prof_new = Button::with_label(&tr_ref.get_plain("newProfile"));
    let btn_prof_ren = Button::with_label("Rename");
    let btn_prof_del = Button::with_label("Delete");
    prof_btns.append(&prof_name_entry);
    prof_btns.append(&btn_prof_new);
    prof_btns.append(&btn_prof_ren);
    prof_btns.append(&btn_prof_del);
    app_box.append(&labeled_row(&tr_ref.get_plain("profile"), &dd_profile));
    app_box.append(&prof_btns);

    {
        let cfg_p = config.clone();
        let prof_e = prof_name_entry.clone();
        let cb_p = on_applied.clone();
        let win_p = win.clone();
        btn_prof_new.connect_clicked(move |_| {
            let name = prof_e.text().trim().to_string();
            if name.is_empty() {
                return;
            }
            let mut c = cfg_p.borrow_mut();
            let base = c.active_interface().clone();
            c.profiles.entry(name.clone()).or_insert(base);
            c.active_profile = name;
            let _ = c.save();
            drop(c);
            cb_p();
            win_p.close();
        });
    }
    {
        let cfg_p = config.clone();
        let prof_e = prof_name_entry.clone();
        let cb_p = on_applied.clone();
        let win_p = win.clone();
        btn_prof_ren.connect_clicked(move |_| {
            let new_name = prof_e.text().trim().to_string();
            if new_name.is_empty() {
                return;
            }
            let mut c = cfg_p.borrow_mut();
            let old = c.active_profile.clone();
            if old == "default" || new_name == old {
                return;
            }
            if let Some(val) = c.profiles.remove(&old) {
                c.profiles.insert(new_name.clone(), val);
                c.active_profile = new_name;
                let _ = c.save();
                drop(c);
                cb_p();
                win_p.close();
            }
        });
    }
    {
        let cfg_p = config.clone();
        let cb_p = on_applied.clone();
        let win_p = win.clone();
        btn_prof_del.connect_clicked(move |_| {
            let mut c = cfg_p.borrow_mut();
            if c.profiles.len() <= 1 || c.active_profile == "default" {
                return;
            }
            let old = c.active_profile.clone();
            c.profiles.remove(&old);
            c.active_profile = "default".to_string();
            let _ = c.save();
            drop(c);
            cb_p();
            win_p.close();
        });
    }

    let themes = ["auto", "light", "dark", "classic"];
    let dd_theme = DropDown::from_strings(&themes);
    if let Some(i) = themes.iter().position(|&t| t == iface.theme) {
        dd_theme.set_selected(i as u32);
    }
    app_box.append(&labeled_row(&tr_ref.get_plain("visualTheme"), &dd_theme));

    let preset_row = GtkBox::new(Orientation::Horizontal, 8);
    let btn_light_preset = Button::with_label(&tr_ref.get_plain("resetLightModel"));
    let btn_dark_preset = Button::with_label(&tr_ref.get_plain("resetDarkModel"));
    {
        let cfg_c = config.clone();
        let cb_c = on_applied.clone();
        btn_light_preset.connect_clicked(move |_| {
            let mut c = cfg_c.borrow_mut();
            c.active_interface_mut().colours = ColorScheme::light();
            let _ = c.save();
            drop(c);
            cb_c();
        });
    }
    {
        let cfg_c = config.clone();
        let cb_c = on_applied.clone();
        btn_dark_preset.connect_clicked(move |_| {
            let mut c = cfg_c.borrow_mut();
            c.active_interface_mut().colours = ColorScheme::dark();
            let _ = c.save();
            drop(c);
            cb_c();
        });
    }
    preset_row.append(&btn_light_preset);
    preset_row.append(&btn_dark_preset);
    app_box.append(&preset_row);

    let splits = ["auto", "vertical", "horizontal"];
    let dd_split = DropDown::from_strings(&splits);
    if let Some(i) = splits.iter().position(|&s| s == iface.splitter.orientation) {
        dd_split.set_selected(i as u32);
    }
    app_box.append(&labeled_row("Layout split:", &dd_split));

    let chk_invert = CheckButton::with_label("Swap menu and history panes");
    chk_invert.set_active(iface.splitter.invert);
    app_box.append(&chk_invert);

    let font_entry = Entry::new();
    font_entry.set_text(&iface.font.face);
    let font_size_entry = Entry::new();
    font_size_entry.set_text(&iface.font.size.to_string());
    app_box.append(&labeled_row("Font family:", &font_entry));
    app_box.append(&labeled_row("Font size:", &font_size_entry));

    let chk_no_hist_col = CheckButton::with_label(&tr_ref.get_plain("disablertfcolors"));
    chk_no_hist_col.set_active(iface.disable_rtf_colors);
    let chk_no_menu_col = CheckButton::with_label(&tr_ref.get_plain("disablemcolors"));
    chk_no_menu_col.set_active(iface.disable_menu_colors);
    app_box.append(&chk_no_hist_col);
    app_box.append(&chk_no_menu_col);

    // Active view cursor & position options
    let first_view = iface.views.first();
    let chk_priv_cursor = CheckButton::with_label(&tr_ref.get_plain("vPrivateCursor"));
    chk_priv_cursor.set_active(first_view.map(|v| v.private_cursor).unwrap_or(true));
    let chk_say_pos = CheckButton::with_label(&tr_ref.get_plain("vSayPos"));
    chk_say_pos.set_active(first_view.map(|v| v.say_position).unwrap_or(false));
    app_box.append(&chk_priv_cursor);
    app_box.append(&chk_say_pos);

    // Per-channel customization grid
    let ch_grid = Grid::new();
    ch_grid.set_row_spacing(4);
    ch_grid.set_column_spacing(8);
    ch_grid.attach(&Label::new(Some("Channel")), 0, 0, 1, 1);
    ch_grid.attach(&Label::new(Some("Speak")), 1, 0, 1, 1);
    ch_grid.attach(&Label::new(Some("Timestamp")), 2, 0, 1, 1);
    ch_grid.attach(&Label::new(Some("No log")), 3, 0, 1, 1);
    ch_grid.attach(&Label::new(Some("No braille")), 4, 0, 1, 1);
    ch_grid.attach(&Label::new(Some("No arcade")), 5, 0, 1, 1);
    ch_grid.attach(&Label::new(Some("Desktop notif")), 6, 0, 1, 1);

    let mut ch_widgets = Vec::new();
    for (idx, ch) in iface.channels.iter().enumerate() {
        let row = idx as i32 + 1;
        let lbl = Label::new(Some(&tr_ref.get_plain(&ch.name)));
        lbl.set_halign(Align::Start);
        let c_speak = CheckButton::new();
        c_speak.set_active(ch.speak);
        let c_ts = CheckButton::new();
        c_ts.set_active(ch.show_timestamp);
        let c_nolog = CheckButton::new();
        c_nolog.set_active(ch.no_log);
        let c_nobr = CheckButton::new();
        c_nobr.set_active(ch.no_braille);
        let c_noarc = CheckButton::new();
        c_noarc.set_active(ch.no_arcade);
        let c_notif = CheckButton::new();
        c_notif.set_active(ch.desktop_notif);

        ch_grid.attach(&lbl, 0, row, 1, 1);
        ch_grid.attach(&c_speak, 1, row, 1, 1);
        ch_grid.attach(&c_ts, 2, row, 1, 1);
        ch_grid.attach(&c_nolog, 3, row, 1, 1);
        ch_grid.attach(&c_nobr, 4, row, 1, 1);
        ch_grid.attach(&c_noarc, 5, row, 1, 1);
        ch_grid.attach(&c_notif, 6, row, 1, 1);
        ch_widgets.push((ch.id, c_speak, c_ts, c_nolog, c_nobr, c_noarc, c_notif));
    }
    app_box.append(&ch_grid);

    app_scroll.set_child(Some(&app_box));
    notebook.append_page(&app_scroll, Some(&Label::new(Some(&tr_ref.get_plain("chanOpt")))));

    // ------------------------------------------------------------------------
    // Tab 4: Security
    // ------------------------------------------------------------------------
    let sec_box = GtkBox::new(Orientation::Vertical, 8);
    sec_box.set_margin_top(10);
    sec_box.set_margin_bottom(10);
    sec_box.set_margin_start(10);
    sec_box.set_margin_end(10);

    let chk_secure = CheckButton::with_label(&tr_ref.get_plain("secureonly"));
    chk_secure.set_active(cfg_snap.security.secure_only);
    let chk_rem_pw = CheckButton::with_label(&tr_ref.get_plain("rememberpassword2"));
    chk_rem_pw.set_active(cfg_snap.security.remember_password);
    let chk_links = CheckButton::with_label(&tr_ref.get_plain("enablelinks"));
    chk_links.set_active(cfg_snap.security.allow_auto_links);
    let chk_dl = CheckButton::with_label(&tr_ref.get_plain("enabledownload"));
    chk_dl.set_active(cfg_snap.security.allow_auto_download);
    let chk_multi = CheckButton::with_label("Allow multiple instances");
    chk_multi.set_active(cfg_snap.general.allow_multi_instance);

    let reset_btn = Button::with_label(&tr_ref.get_plain("restoredefaults"));
    reset_btn.set_halign(Align::Start);
    {
        let cfg_r = config.clone();
        let cb_r = on_applied.clone();
        let win_r = win.clone();
        reset_btn.connect_clicked(move |_| {
            *cfg_r.borrow_mut() = Config::default();
            let _ = cfg_r.borrow().save();
            cb_r();
            win_r.close();
        });
    }

    sec_box.append(&chk_secure);
    sec_box.append(&chk_rem_pw);
    sec_box.append(&chk_links);
    sec_box.append(&chk_dl);
    sec_box.append(&chk_multi);
    sec_box.append(&reset_btn);
    notebook.append_page(&sec_box, Some(&Label::new(Some(&tr_ref.get_plain("secuOpt")))));

    root.append(&notebook);

    // OK / Cancel buttons
    let btn_row = GtkBox::new(Orientation::Horizontal, 8);
    btn_row.set_halign(Align::End);
    let ok = Button::with_mnemonic(&tr_ref.get_gtk("OK"));
    ok.add_css_class("suggested-action");
    let cancel = Button::with_mnemonic(&tr_ref.get_gtk("Cancel"));
    btn_row.append(&ok);
    btn_row.append(&cancel);
    root.append(&btn_row);

    drop(tr_ref);

    {
        let win_c = win.clone();
        cancel.connect_clicked(move |_| win_c.close());
    }
    {
        let win_c = win.clone();
        let cfg_c = config.clone();
        let tr_c = tr.clone();
        let speech_c = speech.clone();
        let audio_c = audio.clone();
        ok.connect_clicked(move |_| {
            let mut c = cfg_c.borrow_mut();
            let lang_idx = lang_dd.selected() as usize;
            if let Some((code, _)) = SUPPORTED_LANGS.get(lang_idx) {
                c.general.locale = (*code).to_string();
                tr_c.borrow_mut()
                    .reload(&crate::assets::AssetStore::discover().primary_dir(), code);
            }
            c.general.confirm_on_quit = chk_confirm.is_active();
            c.general.open_maximized = chk_max.is_active();
            c.general.open_fullscreen = chk_full.is_active();
            c.general.tray_icon = chk_tray.is_active();
            c.general.auto_login = chk_auto.is_active();
            c.general.tooltips_on = chk_tt.is_active();
            c.general.tooltip_delay_sec = spin_tt_delay.value() as f32;
            c.general.say_menu_tooltips = chk_say_tt.is_active();
            c.general.say_tooltip_delay_sec = spin_say_tt_delay.value() as f32;
            c.general.allow_multi_instance = chk_multi.is_active();
            c.userlog.enabled = chk_autolog.is_active();
            c.userlog.dir = log_dir_entry.text().to_string();

            c.audio.sound.volume = vol_sound.value() as f32;
            c.audio.notifications.volume = vol_notif.value() as f32;
            c.audio.streams.volume = vol_stream.value() as f32;
            if let Some(dev) = devices.get(dd_dev_sfx.selected() as usize) {
                c.audio.sound.device = dev.clone();
            }
            if let Some(dev) = devices.get(dd_dev_notif.selected() as usize) {
                c.audio.notifications.device = dev.clone();
            }
            if let Some(dev) = devices.get(dd_dev_stream.selected() as usize) {
                c.audio.streams.device = dev.clone();
            }
            c.audio.notifications.duck_in_arcade = chk_duck.is_active();
            c.audio.sound.interface_sounds = !chk_no_ui_snd.is_active();

            if let Some(eng) = engine_names.get(dd_sr_engine.selected() as usize) {
                c.speech.engine = eng.clone();
            }
            if let Some(vname) = voice_names.get(dd_sr_voice.selected() as usize) {
                c.speech.voice = if vname == "(default)" {
                    String::new()
                } else {
                    vname.clone()
                };
            }
            c.speech.volume = sr_vol.value() as f32;
            c.speech.rate = sr_rate.value() as f32;
            c.speech.pitch = sr_pitch.value() as f32;
            c.speech.braille = chk_braille.is_active();

            if let Some(prof) = profile_names.get(dd_profile.selected() as usize) {
                if c.profiles.contains_key(prof) {
                    c.active_profile = prof.clone();
                }
            }

            let theme_val = themes
                .get(dd_theme.selected() as usize)
                .copied()
                .unwrap_or("auto");
            let split_val = splits
                .get(dd_split.selected() as usize)
                .copied()
                .unwrap_or("auto");
            let iface_m = c.active_interface_mut();
            let old_theme = iface_m.theme.clone();
            iface_m.theme = theme_val.to_string();
            if old_theme != theme_val {
                iface_m.colours = if theme_val == "dark" {
                    ColorScheme::dark()
                } else {
                    ColorScheme::light()
                };
            }
            iface_m.splitter.orientation = split_val.to_string();
            iface_m.splitter.invert = chk_invert.is_active();
            iface_m.font.face = font_entry.text().to_string();
            if let Ok(sz) = font_size_entry.text().parse::<u32>() {
                iface_m.font.size = sz.clamp(7, 48);
            }
            iface_m.disable_rtf_colors = chk_no_hist_col.is_active();
            iface_m.disable_menu_colors = chk_no_menu_col.is_active();

            for v in &mut iface_m.views {
                v.private_cursor = chk_priv_cursor.is_active();
                v.say_position = chk_say_pos.is_active();
            }

            for (cid, c_sp, c_ts, c_nl, c_nb, c_na, c_dn) in &ch_widgets {
                if let Some(ch) = iface_m.channels.iter_mut().find(|x| x.id == *cid) {
                    ch.speak = c_sp.is_active();
                    ch.show_timestamp = c_ts.is_active();
                    ch.no_log = c_nl.is_active();
                    ch.no_braille = c_nb.is_active();
                    ch.no_arcade = c_na.is_active();
                    ch.desktop_notif = c_dn.is_active();
                }
            }

            c.security.secure_only = chk_secure.is_active();
            c.security.remember_password = chk_rem_pw.is_active();
            c.security.allow_auto_links = chk_links.is_active();
            c.security.allow_auto_download = chk_dl.is_active();
            if !c.security.remember_password {
                c.password.clear();
            }

            let sp_settings = crate::speech::SpeechSettings {
                engine: c.speech.engine.clone(),
                voice: c.speech.voice.clone(),
                volume: c.speech.volume,
                rate: c.speech.rate,
                pitch: c.speech.pitch,
                braille_enabled: c.speech.braille,
            };
            let aud_cfg = c.audio.clone();
            let _ = c.save();
            drop(c);

            speech_c.apply_settings(sp_settings);
            audio_c.update_config(aud_cfg);
            on_applied();
            win_c.close();
        });
    }

    win.set_child(Some(&root));
    win.present();
    notebook.grab_focus();
}

fn labeled_row(label_text: &str, widget: &impl IsA<gtk4::Widget>) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 10);
    let lbl = Label::new(Some(label_text));
    lbl.set_width_chars(24);
    lbl.set_halign(Align::Start);
    lbl.set_xalign(0.0);
    row.append(&lbl);
    row.append(widget);
    row
}
