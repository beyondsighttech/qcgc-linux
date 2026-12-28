//! Native cross-platform `wxDragon` accessible dialogs matching Windows `qcgc.exe`:
//! ConnectDialog, messageBox (exact `2/4/8/16` codes), prompt, promptNumber,
//! ReadOnlyTextDialog, AboutDialog, UpdateDialog, safe browser launch & native notifications.

use qcgc_core::config::Config;
use qcgc_core::i18n::Translations;
use qcgc_core::protocol::{CLIENT_VERSION, LOST_PASSWORD_URL_FMT, REGISTER_URL_FMT, STATUS_URL_FMT};
use qcgc_core::speech::SpeechEngine;
use qcgc_core::updater::{InstallOutcome, UpdateInfo, download_and_install_update_async};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tokio::sync::mpsc;
use wxdragon::prelude::*;

#[derive(Debug, Clone)]
pub struct ConnectSubmission {
    pub username: String,
    pub password: String,
    pub remember_password: bool,
    pub auto_login: bool,
}

/// Only `http://` and `https://` URLs are allowed to open in the OS browser.
pub fn is_safe_browser_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

pub fn open_browser_url(url: &str) {
    let trimmed = url.trim();
    if !is_safe_browser_url(trimmed) {
        log::warn!("Refusing non-HTTP(S) URL: {trimmed}");
        return;
    }
    let _ = launch_default_browser(trimmed, BrowserLaunchFlags::Default);
}

pub fn open_browser_html(html: &str) {
    use std::io::Write;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join("qcgc-wx-html");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let path = dir.join(format!("page-{}-{nanos}.html", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut f) = opts.open(&path) {
        if f.write_all(html.as_bytes()).is_ok() {
            let _ = launch_default_application(&path.to_string_lossy());
        }
    }
}

pub fn desktop_notify(parent: &Frame, title: &str, body: &str) {
    if let Ok(notif) = NotificationMessage::builder()
        .with_title(title)
        .with_message(body)
        .with_parent(parent)
        .build()
    {
        let _ = notif.show(5);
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

pub fn show_connect_dialog(
    parent: &Frame,
    config: &Rc<RefCell<Config>>,
    tr: &Rc<RefCell<Translations>>,
    error_message: Option<&str>,
) -> Option<ConnectSubmission> {
    let (title, login_lbl_txt, pass_lbl_txt, rem_txt, auto_txt, conn_txt, cancel_txt, create_txt, lost_txt, status_txt, about_txt, lang) = {
        let t = tr.borrow();
        (
            tr_or(&t, "connTitle", "Connect"),
            t.get("login").to_string(),
            t.get("password").to_string(),
            t.get("rememberpassword").to_string(),
            t.get("useAutoLogin").to_string(),
            t.get("connection").to_string(),
            t.get("Cancel").to_string(),
            t.get("createaccount").to_string(),
            t.get("lostpassword").to_string(),
            t.get("serstatus").to_string(),
            t.get("about").to_string(),
            t.lang.clone(),
        )
    };
    let (init_login, init_pass, init_rem, init_auto) = {
        let c = config.borrow();
        (
            c.login.clone(),
            c.password.clone(),
            c.security.remember_password,
            c.general.auto_login,
        )
    };

    let dlg = Dialog::builder(parent, &title)
        .with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder)
        .with_size(460, 320)
        .build();

    let root = BoxSizer::builder(Orientation::Vertical).build();
    if let Some(err) = error_message {
        let err_lbl = StaticText::builder(&dlg).with_label(err).build();
        err_lbl.wrap(420);
        err_lbl.set_foreground_color(Colour::new(190, 0, 0, 255));
        root.add(&err_lbl, 0, SizerFlag::Expand | SizerFlag::All, 8);
    }

    let grid = FlexGridSizer::builder(2, 2).with_vgap(8).with_hgap(10).build();
    grid.add_growable_col(1, 1);
    let login_lbl = StaticText::builder(&dlg).with_label(&login_lbl_txt).build();
    let login_entry = TextCtrl::builder(&dlg)
        .with_value(&init_login)
        .with_style(TextCtrlStyle::ProcessEnter)
        .build();
    let pass_lbl = StaticText::builder(&dlg).with_label(&pass_lbl_txt).build();
    let pass_entry = TextCtrl::builder(&dlg)
        .with_value(&init_pass)
        .with_style(TextCtrlStyle::Password | TextCtrlStyle::ProcessEnter)
        .build();
    grid.add(&login_lbl, 0, SizerFlag::AlignCenterVertical, 0);
    grid.add(&login_entry, 1, SizerFlag::Expand, 0);
    grid.add(&pass_lbl, 0, SizerFlag::AlignCenterVertical, 0);
    grid.add(&pass_entry, 1, SizerFlag::Expand, 0);
    root.add_sizer(&grid, 0, SizerFlag::Expand | SizerFlag::All, 12);

    let rem_chk = CheckBox::builder(&dlg).with_label(&rem_txt).build();
    rem_chk.set_value(init_rem);
    let auto_chk = CheckBox::builder(&dlg).with_label(&auto_txt).build();
    auto_chk.set_value(init_auto);
    root.add(&rem_chk, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, 12);
    root.add(&auto_chk, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, 12);

    let status_lbl = StaticText::builder(&dlg).with_label("").build();
    root.add(&status_lbl, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, 12);

    let btns = BoxSizer::builder(Orientation::Horizontal).build();
    let ok_btn = Button::builder(&dlg).with_id(ID_OK).with_label(&conn_txt).build();
    let cancel_btn = Button::builder(&dlg).with_id(ID_CANCEL).with_label(&cancel_txt).build();
    btns.add(&ok_btn, 0, SizerFlag::All, 4);
    btns.add(&cancel_btn, 0, SizerFlag::All, 4);
    root.add_sizer(&btns, 0, SizerFlag::AlignRight | SizerFlag::All, 8);

    let links = BoxSizer::builder(Orientation::Horizontal).build();
    let create_btn = Button::builder(&dlg).with_label(&create_txt).build();
    let lost_btn = Button::builder(&dlg).with_label(&lost_txt).build();
    let srv_btn = Button::builder(&dlg).with_label(&status_txt).build();
    let about_btn = Button::builder(&dlg).with_label(&about_txt).build();
    links.add(&create_btn, 0, SizerFlag::All, 3);
    links.add(&lost_btn, 0, SizerFlag::All, 3);
    links.add(&srv_btn, 0, SizerFlag::All, 3);
    links.add(&about_btn, 0, SizerFlag::All, 3);
    root.add_sizer(&links, 0, SizerFlag::AlignCenterHorizontal | SizerFlag::Bottom, 8);

    let dlg_ok = dlg.clone();
    let login_ok = login_entry.clone();
    let pass_ok = pass_entry.clone();
    let status_ok = status_lbl.clone();
    let validate_and_accept = Rc::new(move || {
        if login_ok.get_value().trim().is_empty() {
            status_ok.set_label("Please enter your username.");
            login_ok.set_focus();
            return;
        }
        if pass_ok.get_value().is_empty() {
            status_ok.set_label("Please enter your password.");
            pass_ok.set_focus();
            return;
        }
        dlg_ok.end_modal(ID_OK);
    });

    {
        let f = validate_and_accept.clone();
        ok_btn.on_click(move |_| f());
    }
    {
        let f = validate_and_accept.clone();
        login_entry.on_enter_pressed(move |_| f());
    }
    {
        let f = validate_and_accept;
        pass_entry.on_enter_pressed(move |_| f());
    }
    {
        let dlg_c = dlg.clone();
        cancel_btn.on_click(move |_| dlg_c.end_modal(ID_CANCEL));
    }
    {
        let l = lang.clone();
        create_btn.on_click(move |_| open_browser_url(&REGISTER_URL_FMT.replace("{}", &l)));
    }
    {
        let l = lang.clone();
        lost_btn.on_click(move |_| open_browser_url(&LOST_PASSWORD_URL_FMT.replace("{}", &l)));
    }
    {
        let l = lang;
        srv_btn.on_click(move |_| open_browser_url(&STATUS_URL_FMT.replace("{}", &l)));
    }
    {
        let parent_c = parent.clone();
        let tr_c = tr.clone();
        about_btn.on_click(move |_| show_about_dialog(&parent_c, &tr_c.borrow()));
    }

    dlg.set_escape_id(ID_CANCEL);
    dlg.set_affirmative_id(ID_OK);
    dlg.set_sizer(root, true);
    dlg.centre();

    if init_login.is_empty() {
        login_entry.set_focus();
    } else if init_pass.is_empty() {
        pass_entry.set_focus();
    } else {
        ok_btn.set_focus();
    }

    if dlg.show_modal() == ID_OK {
        Some(ConnectSubmission {
            username: login_entry.get_value().trim().to_string(),
            password: pass_entry.get_value(),
            remember_password: rem_chk.get_value(),
            auto_login: auto_chk.get_value(),
        })
    } else {
        None
    }
}

/// Exact raw wxMessageBox return codes matching `FUN_14001c7f0`: wxYES=2, wxOK=4, wxNO=8, wxCANCEL=16.
pub fn show_message_box(parent: &Frame, v: &Value, speech: Option<&SpeechEngine>) -> i32 {
    let title = v
        .get("title")
        .and_then(|x| x.as_str())
        .unwrap_or("QuentinC Gameroom");
    let message = v
        .get("message")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .replace("\r\n", "\n");
    let flags = v.get("flags").and_then(|x| x.as_i64()).unwrap_or(0) as i32;

    if let Some(sp) = speech {
        sp.output(&format!("{title}. {message}"), true, true);
    }

    let style = if (flags & 0x0A) == 0x0A || ((flags & 0x02) != 0 && (flags & 0x08) != 0) {
        let mut s = MessageDialogStyle::YesNo | MessageDialogStyle::Centre;
        if (flags & 0x10) != 0 {
            s |= MessageDialogStyle::Cancel;
        }
        s
    } else if (flags & 0x10) != 0 {
        MessageDialogStyle::OK | MessageDialogStyle::Cancel | MessageDialogStyle::Centre
    } else {
        MessageDialogStyle::OK | MessageDialogStyle::Centre
    };

    let md = MessageDialog::builder(parent, &message, title)
        .with_style(style)
        .build();
    match md.show_modal() {
        x if x == ID_YES => 2,
        x if x == ID_OK => 4,
        x if x == ID_NO => 8,
        _ => 16,
    }
}

pub fn show_prompt_dialog(parent: &Frame, v: &Value, speech: Option<&SpeechEngine>) -> Option<String> {
    let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("Input");
    let message = v
        .get("message")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .replace("\r\n", "\n");
    let initial = v
        .get("value")
        .and_then(|x| x.as_str())
        .or_else(|| v.get("prompt").and_then(|x| x.as_str()))
        .unwrap_or("");
    let multiline = v.get("multiline").and_then(|x| x.as_bool()).unwrap_or(false);
    let password = v.get("password").and_then(|x| x.as_bool()).unwrap_or(false);
    let readonly = v.get("readonly").and_then(|x| x.as_bool()).unwrap_or(false);
    let maxlength = v.get("maxlength").and_then(|x| x.as_i64()).unwrap_or(0) as usize;

    if let Some(sp) = speech {
        sp.output(&format!("{title}. {message}"), true, true);
    }

    if !multiline && !readonly && maxlength == 0 {
        let mut builder = TextEntryDialog::builder(parent, &message, title)
            .with_default_value(initial);
        if password {
            builder = builder.password();
        }
        let dlg = builder.build();
        return if dlg.show_modal() == ID_OK {
            dlg.get_value()
        } else {
            None
        };
    }

    let dlg = Dialog::builder(parent, title)
        .with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder)
        .with_size(520, if multiline { 320 } else { 180 })
        .build();
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let lbl = StaticText::builder(&dlg).with_label(&message).build();
    lbl.wrap(480);
    root.add(&lbl, 0, SizerFlag::Expand | SizerFlag::All, 10);

    let mut style = if multiline {
        TextCtrlStyle::MultiLine
    } else {
        TextCtrlStyle::ProcessEnter
    };
    if password {
        style |= TextCtrlStyle::Password;
    }
    if readonly {
        style |= TextCtrlStyle::ReadOnly;
    }
    let tc = TextCtrl::builder(&dlg)
        .with_style(style)
        .with_value(initial)
        .build();
    if maxlength > 0 {
        tc.set_max_length(maxlength);
    }
    root.add(&tc, if multiline { 1 } else { 0 }, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, 10);

    let btns = BoxSizer::builder(Orientation::Horizontal).build();
    let ok = Button::builder(&dlg).with_id(ID_OK).with_label("&OK").build();
    let cancel = Button::builder(&dlg).with_id(ID_CANCEL).with_label("&Cancel").build();
    btns.add(&ok, 0, SizerFlag::All, 4);
    btns.add(&cancel, 0, SizerFlag::All, 4);
    root.add_sizer(&btns, 0, SizerFlag::AlignRight | SizerFlag::All, 8);

    let d1 = dlg.clone();
    ok.on_click(move |_| d1.end_modal(ID_OK));
    let d2 = dlg.clone();
    cancel.on_click(move |_| d2.end_modal(ID_CANCEL));
    if !multiline {
        let d3 = dlg.clone();
        tc.on_enter_pressed(move |_| d3.end_modal(ID_OK));
    }

    dlg.set_escape_id(ID_CANCEL);
    dlg.set_affirmative_id(ID_OK);
    dlg.set_sizer(root, true);
    dlg.centre();
    tc.set_focus();
    if dlg.show_modal() == ID_OK {
        Some(tc.get_value())
    } else {
        None
    }
}

pub fn show_prompt_number_dialog(parent: &Frame, v: &Value, speech: Option<&SpeechEngine>) -> Option<i64> {
    let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("Number");
    let message = v.get("message").and_then(|x| x.as_str()).unwrap_or("");
    let prompt_lbl = v.get("prompt").and_then(|x| x.as_str()).unwrap_or("");
    let label_text = if !prompt_lbl.is_empty() && !message.is_empty() {
        format!("{message}\n{prompt_lbl}")
    } else if !prompt_lbl.is_empty() {
        prompt_lbl.to_string()
    } else {
        message.to_string()
    };
    let min = v.get("min").and_then(|x| x.as_i64()).unwrap_or(0).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    let max = v.get("max").and_then(|x| x.as_i64()).unwrap_or(1_000_000_000).clamp(min as i64, i32::MAX as i64) as i32;
    let val = v.get("value").and_then(|x| x.as_i64()).unwrap_or(min as i64).clamp(min as i64, max as i64) as i32;

    if let Some(sp) = speech {
        sp.output(&format!("{title}. {label_text}"), true, true);
    }

    let dlg = Dialog::builder(parent, title)
        .with_style(DialogStyle::DefaultDialogStyle)
        .with_size(380, 180)
        .build();
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let lbl = StaticText::builder(&dlg).with_label(&label_text).build();
    lbl.wrap(340);
    root.add(&lbl, 0, SizerFlag::Expand | SizerFlag::All, 10);

    let spin = SpinCtrl::builder(&dlg)
        .with_range(min, max)
        .with_initial_value(val)
        .with_style(SpinCtrlStyle::Default | SpinCtrlStyle::ProcessEnter)
        .build();
    root.add(&spin, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, 10);

    let btns = BoxSizer::builder(Orientation::Horizontal).build();
    let ok = Button::builder(&dlg).with_id(ID_OK).with_label("&OK").build();
    let cancel = Button::builder(&dlg).with_id(ID_CANCEL).with_label("&Cancel").build();
    btns.add(&ok, 0, SizerFlag::All, 4);
    btns.add(&cancel, 0, SizerFlag::All, 4);
    root.add_sizer(&btns, 0, SizerFlag::AlignRight | SizerFlag::All, 8);

    let d1 = dlg.clone();
    ok.on_click(move |_| d1.end_modal(ID_OK));
    let d2 = dlg.clone();
    cancel.on_click(move |_| d2.end_modal(ID_CANCEL));
    {
        use wxdragon::keycode::{WXK_ESCAPE, WXK_NUMPAD_ENTER, WXK_RETURN};
        let d3 = dlg.clone();
        dlg.on_char_hook(move |ev| {
            let WindowEventData::Keyboard(kev) = ev else {
                return;
            };
            match kev.get_key_code().unwrap_or(0) {
                WXK_RETURN | WXK_NUMPAD_ENTER => {
                    kev.event.skip(false);
                    d3.end_modal(ID_OK);
                }
                WXK_ESCAPE => {
                    kev.event.skip(false);
                    d3.end_modal(ID_CANCEL);
                }
                _ => kev.event.skip(true),
            }
        });
    }

    dlg.set_escape_id(ID_CANCEL);
    dlg.set_affirmative_id(ID_OK);
    dlg.set_sizer(root, true);
    dlg.centre();
    spin.set_focus();
    if dlg.show_modal() == ID_OK {
        Some(spin.value() as i64)
    } else {
        None
    }
}

pub fn show_readonly_text_dialog(parent: &Frame, title: &str, text: &str, speech: Option<&SpeechEngine>) {
    if let Some(sp) = speech {
        sp.output(&format!("{title}. {text}"), true, true);
    }
    let dlg = Dialog::builder(parent, title)
        .with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder)
        .with_size(620, 440)
        .build();
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let tc = TextCtrl::builder(&dlg)
        .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly | TextCtrlStyle::WordWrap)
        .with_value(&text.replace("\r\n", "\n"))
        .build();
    root.add(&tc, 1, SizerFlag::Expand | SizerFlag::All, 10);

    let ok = Button::builder(&dlg).with_id(ID_OK).with_label("&OK").build();
    root.add(&ok, 0, SizerFlag::AlignRight | SizerFlag::All, 8);
    let d1 = dlg.clone();
    ok.on_click(move |_| d1.end_modal(ID_OK));

    dlg.set_escape_id(ID_OK);
    dlg.set_affirmative_id(ID_OK);
    dlg.set_sizer(root, true);
    dlg.centre();
    tc.set_focus();
    let _ = dlg.show_modal();
}

pub fn show_about_dialog(parent: &Frame, tr: &Translations) {
    let body = format!(
        "QuentinC Gameroom (Cross-Platform wxDragon Client v{})\n\
         Protocol Version: {CLIENT_VERSION}\n\n\
         {}\n\
         Website: https://qcsalon.net/\n\n\
         Built in Rust with wxDragon (native Win32/GTK/Cocoa), Prism (ethindp/prism),\n\
         OpenAL/Symphonia audio, sandboxed Lua 5.4, and Rustls.\n\n{}",
        env!("CARGO_PKG_VERSION"),
        tr.get_plain("aboutFull1"),
        tr.get_plain("aboutFull3"),
    );
    show_readonly_text_dialog(parent, &tr_or(tr, "about2", "About"), &body, None);
}

pub fn show_update_dialog(
    parent: &Frame,
    info: UpdateInfo,
    on_status: Rc<dyn Fn(String)>,
    on_restart: Rc<dyn Fn()>,
) {
    let title = format!("Update available: {}", info.latest_version);
    let notes: String = if info.notes.trim().is_empty() {
        "(No release notes)".into()
    } else {
        info.notes.chars().take(2000).collect()
    };
    let summary = format!(
        "Current version: {}\nLatest version: {} ({})\n\n{}",
        info.current_version, info.latest_version, info.release_name, notes
    );

    let dlg = Dialog::builder(parent, &title)
        .with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder)
        .with_size(560, 380)
        .build();
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let tc = TextCtrl::builder(&dlg)
        .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly | TextCtrlStyle::WordWrap)
        .with_value(&summary)
        .build();
    root.add(&tc, 1, SizerFlag::Expand | SizerFlag::All, 10);

    let status = StaticText::builder(&dlg).with_label("").build();
    root.add(&status, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, 10);

    let btns = BoxSizer::builder(Orientation::Horizontal).build();
    let btn_update = Button::builder(&dlg).with_label("&Update now").build();
    let btn_open = Button::builder(&dlg).with_label("&Open release page").build();
    let btn_later = Button::builder(&dlg).with_id(ID_CANCEL).with_label("&Later").build();
    btns.add(&btn_update, 0, SizerFlag::All, 4);
    btns.add(&btn_open, 0, SizerFlag::All, 4);
    btns.add(&btn_later, 0, SizerFlag::All, 4);
    root.add_sizer(&btns, 0, SizerFlag::AlignRight | SizerFlag::All, 8);

    {
        let url = info.html_url.clone();
        btn_open.on_click(move |_| open_browser_url(&url));
    }
    {
        let d = dlg.clone();
        btn_later.on_click(move |_| d.end_modal(ID_CANCEL));
    }

    let timer = Rc::new(Timer::new(&dlg));
    let outcome_cell: Rc<RefCell<Option<InstallOutcome>>> = Rc::new(RefCell::new(None));
    let rx_cell: Rc<RefCell<Option<mpsc::UnboundedReceiver<(f64, String, Option<Result<InstallOutcome, String>>)>>>> =
        Rc::new(RefCell::new(None));
    let done_flag = Rc::new(Cell::new(false));

    {
        let status_c = status.clone();
        let btn_u = btn_update.clone();
        let btn_l = btn_later.clone();
        let info_c = info.clone();
        let rx_c = rx_cell.clone();
        let timer_c = Rc::clone(&timer);
        btn_update.on_click(move |_| {
            btn_u.enable(false);
            btn_l.enable(false);
            status_c.set_label("Starting verified download...");
            let (tx, rx) = mpsc::unbounded_channel();
            let tx_done = tx.clone();
            *rx_c.borrow_mut() = Some(rx);
            download_and_install_update_async(
                info_c.clone(),
                move |frac, text| {
                    let _ = tx.send((frac, text, None));
                },
                move |res| {
                    let _ = tx_done.send((1.0, String::new(), Some(res)));
                },
            );
            timer_c.start(80, false);
        });
    }
    {
        let d = dlg.clone();
        let status_c = status.clone();
        let btn_u = btn_update.clone();
        let btn_l = btn_later.clone();
        let rx_c = rx_cell;
        let out_c = outcome_cell.clone();
        let done_c = done_flag;
        let on_st = on_status.clone();
        timer.on_tick(move |_| {
            if done_c.get() {
                return;
            }
            let mut finished = None;
            if let Some(ref mut rx) = *rx_c.borrow_mut() {
                while let Ok((frac, text, done)) = rx.try_recv() {
                    if !text.is_empty() {
                        status_c.set_label(&format!("{}% — {text}", (frac * 100.0) as i32));
                    }
                    if let Some(res) = done {
                        finished = Some(res);
                        break;
                    }
                }
            }
            if let Some(res) = finished {
                done_c.set(true);
                match res {
                    Ok(out) => {
                        *out_c.borrow_mut() = Some(out);
                        d.end_modal(ID_OK);
                    }
                    Err(e) => {
                        btn_u.enable(true);
                        btn_l.enable(true);
                        status_c.set_label(&format!("Update failed: {e}"));
                        on_st(format!("Update failed: {e}"));
                    }
                }
            }
        });
    }

    dlg.set_escape_id(ID_CANCEL);
    dlg.set_sizer(root, true);
    dlg.centre();
    btn_update.set_focus();
    let rc = dlg.show_modal();
    timer.stop();

    if rc == ID_OK {
        if let Some(out) = outcome_cell.borrow_mut().take() {
            match out {
                InstallOutcome::RestartRequired { new_version, .. } => {
                    let v = serde_json::json!({
                        "title": "Update installed",
                        "message": format!("Updated to {new_version}. Restart now?"),
                        "flags": 0x0A,
                    });
                    if show_message_box(parent, &v, None) == 2 {
                        on_restart();
                    }
                }
                InstallOutcome::ManualInstallRequired {
                    new_version,
                    file_path,
                    command,
                } => {
                    let msg = format!(
                        "Verified package for {new_version} downloaded to:\n{}\n\nRun this command to install:\n{command}",
                        file_path.display()
                    );
                    on_status(format!("Update {new_version} downloaded; manual install command shown."));
                    show_readonly_text_dialog(parent, "Install downloaded update", &msg, None);
                }
            }
        }
    }
}
