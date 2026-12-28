//! Accessible GTK4 dialogs matching Windows QCGC (`messageBox`, `prompt`, `promptNumber`,
//! `ReadOnlyTextDialog`, `ProgressDialog`, `AboutDialog`, `UpdateDialog`, and `openBrowser` / `notify-send`).

use crate::i18n::Translations;
use crate::protocol::CLIENT_VERSION;
use crate::speech::SpeechEngine;
use crate::updater::{InstallOutcome, UpdateInfo, download_and_install_update_async};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, EventControllerKey, Label, Orientation, ProgressBar,
    ScrolledWindow, SpinButton, TextView, Window, WrapMode,
};
use serde_json::Value;
use std::process::Command;
use std::rc::Rc;
use tokio::sync::mpsc;

/// Returns true only when Prism should explicitly announce modal dialogs
/// (in `"auto"` / `"atspi"` modes, GTK4/AT-SPI2 already announces modal focus once).
pub fn dialog_should_use_prism(enabled: bool, output_mode: &str) -> bool {
    enabled && matches!(output_mode, "prism" | "both")
}

/// Allow only `http://` and `https://` URLs before delegating to `xdg-open`.
pub fn is_safe_browser_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn attach_escape_close(win: &Window) {
    let ctrl = EventControllerKey::new();
    let win_c = win.clone();
    ctrl.connect_key_pressed(move |_, keyval, _, _| {
        if keyval == gdk::Key::Escape {
            win_c.close();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    win.add_controller(ctrl);
}

/// Open an HTTP(S) URL in the user's default browser (`xdg-open`).
pub fn open_browser_url(url: &str) {
    let trimmed = url.trim();
    if trimmed.is_empty() || !is_safe_browser_url(trimmed) {
        log::warn!("Refusing to open non-HTTP(S) URL: {trimmed}");
        return;
    }
    let _ = Command::new("xdg-open").arg(trimmed).spawn();
}

/// Write HTML to a private `0600` temporary file inside a `0700` per-user directory and open it.
pub fn open_browser_html(html: &str) {
    use std::io::Write;
    let uid = unsafe { libc::getuid() };
    let dir = std::env::temp_dir().join(format!("qcgc-linux-html-{uid}"));
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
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
            let _ = Command::new("xdg-open").arg(path).spawn();
        }
    }
}

/// Send a Linux desktop notification via `notify-send` (replaces Windows toast notifications).
pub fn desktop_notify(title: &str, body: &str) {
    let _ = Command::new("notify-send")
        .arg("--app-name=QuentinC Gameroom")
        .arg(title)
        .arg(body)
        .spawn();
}

/// Accessible `messageBox` dialog supporting OK/Cancel/Yes/No button flags.
pub fn show_message_box(
    parent: &Window,
    v: &Value,
    speech: Option<&SpeechEngine>,
    on_result: Rc<dyn Fn(i32)>,
) {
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

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(460)
        .build();
    win.update_property(&[
        gtk4::accessible::Property::Label(title),
        gtk4::accessible::Property::Description(&message),
    ]);
    attach_escape_close(&win);

    let vbox = GtkBox::new(Orientation::Vertical, 12);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);

    let label = Label::new(Some(&message));
    label.set_wrap(true);
    label.set_selectable(true);
    label.set_halign(Align::Start);
    label.set_xalign(0.0);
    vbox.append(&label);

    let btn_row = GtkBox::new(Orientation::Horizontal, 8);
    btn_row.set_halign(Align::End);

    let responded = Rc::new(std::cell::Cell::new(false));
    let add_btn = |text: &str, code: i32, is_default: bool| {
        let btn = Button::with_mnemonic(text);
        let win_c = win.clone();
        let cb = on_result.clone();
        let flag = responded.clone();
        btn.connect_clicked(move |_| {
            if !flag.replace(true) {
                cb(code);
            }
            win_c.close();
        });
        if is_default {
            btn.add_css_class("suggested-action");
        }
        btn_row.append(&btn);
        btn
    };

    // Match raw wxMessageBox return codes (FUN_14001c7f0): wxYES=2, wxOK=4, wxNO=8, wxCANCEL=16.
    let first_btn = if (flags & 0x0A) == 0x0A || (flags & 0x02) != 0 && (flags & 0x08) != 0 {
        let yes = add_btn("_Yes", 2, true);
        add_btn("_No", 8, false);
        if (flags & 0x10) != 0 {
            add_btn("_Cancel", 16, false);
        }
        yes
    } else if (flags & 0x10) != 0 {
        let ok = add_btn("_OK", 4, true);
        add_btn("_Cancel", 16, false);
        ok
    } else {
        add_btn("_OK", 4, true)
    };

    vbox.append(&btn_row);
    win.set_child(Some(&vbox));

    let cb_close = on_result;
    let flag_close = responded;
    win.connect_close_request(move |_| {
        if !flag_close.replace(true) {
            cb_close(16);
        }
        glib::Propagation::Proceed
    });

    win.present();
    first_btn.grab_focus();
}

/// Accessible `prompt` dialog supporting single/multiline, password, readonly, maxlength.
pub fn show_prompt_dialog(
    parent: &Window,
    v: &Value,
    speech: Option<&SpeechEngine>,
    on_submit: Rc<dyn Fn(Option<String>)>,
) {
    let title = v
        .get("title")
        .and_then(|x| x.as_str())
        .unwrap_or("Input");
    let message = v
        .get("message")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .replace("\r\n", "\n");
    // Accept `"value"` (preferred) and fall back to `"prompt"` for older/server payloads.
    let initial = v
        .get("value")
        .and_then(|x| x.as_str())
        .or_else(|| v.get("prompt").and_then(|x| x.as_str()))
        .unwrap_or("");
    let multiline = v.get("multiline").and_then(|x| x.as_bool()).unwrap_or(false);
    let password = v.get("password").and_then(|x| x.as_bool()).unwrap_or(false);
    let readonly = v.get("readonly").and_then(|x| x.as_bool()).unwrap_or(false);
    let maxlength = v.get("maxlength").and_then(|x| x.as_i64()).unwrap_or(0) as i32;

    if let Some(sp) = speech {
        sp.output(&format!("{title}. {message}"), true, true);
    }

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(500)
        .default_height(if multiline { 320 } else { 180 })
        .build();
    win.update_property(&[
        gtk4::accessible::Property::Label(title),
        gtk4::accessible::Property::Description(&message),
    ]);
    attach_escape_close(&win);

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);

    let lbl = Label::new(Some(&message));
    lbl.set_wrap(true);
    lbl.set_halign(Align::Start);
    lbl.set_xalign(0.0);
    vbox.append(&lbl);

    let done = Rc::new(std::cell::Cell::new(false));
    let get_text: Rc<dyn Fn() -> String>;
    let focus_widget: gtk4::Widget;

    if multiline {
        let tv = TextView::new();
        tv.set_wrap_mode(WrapMode::WordChar);
        tv.set_editable(!readonly);
        tv.buffer().set_text(initial);
        tv.update_property(&[gtk4::accessible::Property::Label(&message)]);
        let sw = ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(&tv)
            .build();
        vbox.append(&sw);
        let tv_c = tv.clone();
        get_text = Rc::new(move || {
            let b = tv_c.buffer();
            b.text(&b.start_iter(), &b.end_iter(), false).to_string()
        });
        focus_widget = tv.upcast();
    } else {
        let entry = Entry::new();
        entry.set_text(initial);
        entry.set_visibility(!password);
        entry.set_editable(!readonly);
        if maxlength > 0 {
            entry.set_max_length(maxlength);
        }
        entry.update_property(&[gtk4::accessible::Property::Label(&message)]);
        let win_c = win.clone();
        let cb_c = on_submit.clone();
        let done_c = done.clone();
        let entry_c = entry.clone();
        entry.connect_activate(move |_| {
            if !done_c.replace(true) {
                cb_c(Some(entry_c.text().to_string()));
            }
            win_c.close();
        });
        vbox.append(&entry);
        let entry_c = entry.clone();
        get_text = Rc::new(move || entry_c.text().to_string());
        focus_widget = entry.upcast();
    }

    let btns = GtkBox::new(Orientation::Horizontal, 8);
    btns.set_halign(Align::End);
    let ok = Button::with_mnemonic("_OK");
    ok.add_css_class("suggested-action");
    let cancel = Button::with_mnemonic("_Cancel");

    {
        let win_c = win.clone();
        let cb_c = on_submit.clone();
        let done_c = done.clone();
        ok.connect_clicked(move |_| {
            if !done_c.replace(true) {
                cb_c(Some(get_text()));
            }
            win_c.close();
        });
    }
    {
        let win_c = win.clone();
        let cb_c = on_submit.clone();
        let done_c = done.clone();
        cancel.connect_clicked(move |_| {
            if !done_c.replace(true) {
                cb_c(None);
            }
            win_c.close();
        });
    }
    btns.append(&ok);
    btns.append(&cancel);
    vbox.append(&btns);
    win.set_child(Some(&vbox));

    let done_close = done;
    win.connect_close_request(move |_| {
        if !done_close.replace(true) {
            on_submit(None);
        }
        glib::Propagation::Proceed
    });

    win.present();
    focus_widget.grab_focus();
}

/// Accessible `promptNumber` dialog matching `FUN_1405a22e0` (`title`, `message`, `prompt`, `value`, `min`, `max`).
pub fn show_prompt_number_dialog(
    parent: &Window,
    v: &Value,
    speech: Option<&SpeechEngine>,
    on_submit: Rc<dyn Fn(Option<i64>)>,
) {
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
    let min = v.get("min").and_then(|x| x.as_i64()).unwrap_or(0) as f64;
    let max = v.get("max").and_then(|x| x.as_i64()).unwrap_or(1_000_000_000) as f64;
    let val = v.get("value").and_then(|x| x.as_i64()).unwrap_or(min as i64) as f64;

    if let Some(sp) = speech {
        sp.output(&format!("{title}. {label_text}"), true, true);
    }

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(380)
        .build();
    win.update_property(&[
        gtk4::accessible::Property::Label(title),
        gtk4::accessible::Property::Description(&label_text),
    ]);
    attach_escape_close(&win);

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);

    let lbl = Label::new(Some(&label_text));
    lbl.set_wrap(true);
    lbl.set_halign(Align::Start);
    vbox.append(&lbl);

    let spin = SpinButton::with_range(min, max.max(min), 1.0);
    spin.set_value(val.clamp(min, max.max(min)));
    spin.update_property(&[gtk4::accessible::Property::Label(&label_text)]);
    vbox.append(&spin);

    let done = Rc::new(std::cell::Cell::new(false));
    {
        let win_c = win.clone();
        let spin_c = spin.clone();
        let cb = on_submit.clone();
        let done_c = done.clone();
        spin.connect_activate(move |_| {
            spin_c.update();
            if !done_c.replace(true) {
                cb(Some(spin_c.value() as i64));
            }
            win_c.close();
        });
    }

    let btns = GtkBox::new(Orientation::Horizontal, 8);
    btns.set_halign(Align::End);
    let ok = Button::with_mnemonic("_OK");
    ok.add_css_class("suggested-action");
    let cancel = Button::with_mnemonic("_Cancel");

    {
        let win_c = win.clone();
        let spin_c = spin.clone();
        let cb = on_submit.clone();
        let done_c = done.clone();
        ok.connect_clicked(move |_| {
            spin_c.update();
            if !done_c.replace(true) {
                cb(Some(spin_c.value() as i64));
            }
            win_c.close();
        });
    }
    {
        let win_c = win.clone();
        let cb = on_submit.clone();
        let done_c = done.clone();
        cancel.connect_clicked(move |_| {
            if !done_c.replace(true) {
                cb(None);
            }
            win_c.close();
        });
    }
    btns.append(&ok);
    btns.append(&cancel);
    vbox.append(&btns);
    win.set_child(Some(&vbox));

    win.connect_close_request(move |_| {
        if !done.replace(true) {
            on_submit(None);
        }
        glib::Propagation::Proceed
    });

    win.present();
    spin.grab_focus();
}

/// Accessible `ReadOnlyTextDialog` for inbox messages or detailed text output.
pub fn show_readonly_text_dialog(
    parent: &Window,
    title: &str,
    text: &str,
    speech: Option<&SpeechEngine>,
) {
    if let Some(sp) = speech {
        sp.output(&format!("{title}. {text}"), true, true);
    }
    let win = Window::builder()
        .transient_for(parent)
        .title(title)
        .default_width(600)
        .default_height(420)
        .build();
    win.update_property(&[gtk4::accessible::Property::Label(title)]);
    attach_escape_close(&win);

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);

    let tv = TextView::new();
    tv.set_editable(false);
    tv.set_cursor_visible(true);
    tv.set_wrap_mode(WrapMode::WordChar);
    tv.buffer().set_text(&text.replace("\r\n", "\n"));
    let sw = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&tv)
        .build();
    vbox.append(&sw);

    let close = Button::with_mnemonic("_OK");
    close.set_halign(Align::End);
    let win_c = win.clone();
    close.connect_clicked(move |_| win_c.close());
    vbox.append(&close);

    win.set_child(Some(&vbox));
    win.present();
    tv.grab_focus();
}

/// Simple download progress window matching `openProgress` in `qcgc.exe`.
pub fn create_progress_dialog(parent: &Window, title: &str) -> (Window, ProgressBar, Label) {
    let win = Window::builder()
        .transient_for(parent)
        .title(title)
        .default_width(420)
        .build();
    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);
    let bar = ProgressBar::new();
    let lbl = Label::new(Some("0%"));
    vbox.append(&bar);
    vbox.append(&lbl);
    win.set_child(Some(&vbox));
    win.present();
    (win, bar, lbl)
}

/// Accessible self-updater dialog for GitHub Releases (`Update now` / `Open page` / `Later`).
pub fn show_update_dialog(
    parent: &Window,
    info: UpdateInfo,
    on_status: Rc<dyn Fn(String)>,
    on_restart: Rc<dyn Fn()>,
) {
    let title = format!("Update available: {}", info.latest_version);
    let notes_preview: String = if info.notes.trim().is_empty() {
        "(No release notes)".to_string()
    } else {
        info.notes.chars().take(2000).collect()
    };
    let summary = format!(
        "Current version: {}\nLatest version: {} ({})\n\n{}",
        info.current_version, info.latest_version, info.release_name, notes_preview
    );

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(&title)
        .default_width(540)
        .default_height(360)
        .build();
    win.update_property(&[
        gtk4::accessible::Property::Label(&title),
        gtk4::accessible::Property::Description(&summary),
    ]);
    attach_escape_close(&win);

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);

    let tv = TextView::new();
    tv.set_editable(false);
    tv.set_cursor_visible(true);
    tv.set_wrap_mode(WrapMode::WordChar);
    tv.buffer().set_text(&summary);
    let sw = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&tv)
        .build();
    vbox.append(&sw);

    let bar = ProgressBar::new();
    bar.set_visible(false);
    let status_lbl = Label::new(None);
    status_lbl.set_wrap(true);
    status_lbl.set_xalign(0.0);
    vbox.append(&bar);
    vbox.append(&status_lbl);

    let btns = GtkBox::new(Orientation::Horizontal, 8);
    btns.set_halign(Align::End);
    let btn_update = Button::with_mnemonic("_Update now");
    btn_update.add_css_class("suggested-action");
    let btn_open = Button::with_mnemonic("_Open release page");
    let btn_later = Button::with_mnemonic("_Later");
    btns.append(&btn_update);
    btns.append(&btn_open);
    btns.append(&btn_later);
    vbox.append(&btns);
    win.set_child(Some(&vbox));

    {
        let url = info.html_url.clone();
        btn_open.connect_clicked(move |_| open_browser_url(&url));
    }
    {
        let win_c = win.clone();
        btn_later.connect_clicked(move |_| win_c.close());
    }
    {
        let win_c = win.clone();
        let parent_c = parent.clone();
        let bar_c = bar.clone();
        let lbl_c = status_lbl.clone();
        let btn_u = btn_update.clone();
        let btn_l = btn_later.clone();
        let on_st = on_status;
        let on_rs = on_restart;
        let info_c = info.clone();
        btn_update.connect_clicked(move |_| {
            btn_u.set_sensitive(false);
            btn_l.set_sensitive(false);
            bar_c.set_visible(true);
            bar_c.set_fraction(0.0);
            lbl_c.set_text("Starting verified download...");

            let (tx, mut rx) =
                mpsc::unbounded_channel::<(f64, String, Option<Result<InstallOutcome, String>>)>();
            let tx_done = tx.clone();
            download_and_install_update_async(
                info_c.clone(),
                move |frac, text| {
                    let _ = tx.send((frac, text, None));
                },
                move |res| {
                    let _ = tx_done.send((1.0, String::new(), Some(res)));
                },
            );

            let closed = Rc::new(std::cell::Cell::new(false));
            let closed_sig = closed.clone();
            win_c.connect_close_request(move |_| {
                closed_sig.set(true);
                glib::Propagation::Proceed
            });

            let win_p = win_c.clone();
            let parent_p = parent_c.clone();
            let bar_p = bar_c.clone();
            let lbl_p = lbl_c.clone();
            let btn_u_p = btn_u.clone();
            let btn_l_p = btn_l.clone();
            let on_st_p = on_st.clone();
            let on_rs_p = on_rs.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
                if closed.get() {
                    return glib::ControlFlow::Break;
                }
                while let Ok((frac, text, done)) = rx.try_recv() {
                    bar_p.set_fraction(frac);
                    if !text.is_empty() {
                        lbl_p.set_text(&text);
                    }
                    if let Some(res) = done {
                        match res {
                            Ok(InstallOutcome::RestartRequired { new_version, .. }) => {
                                win_p.close();
                                let v = serde_json::json!({
                                    "title": "Update installed",
                                    "message": format!("Updated to {new_version}. Restart now to use the new version?"),
                                    "flags": 0x0A,
                                });
                                let on_rs2 = on_rs_p.clone();
                                show_message_box(
                                    &parent_p,
                                    &v,
                                    None,
                                    Rc::new(move |code| {
                                        if code == 2 {
                                            on_rs2();
                                        }
                                    }),
                                );
                            }
                            Ok(InstallOutcome::ManualInstallRequired {
                                new_version,
                                file_path,
                                command,
                            }) => {
                                win_p.close();
                                let msg = format!(
                                    "Verified package for {new_version} downloaded to:\n{}\n\nRun this command to complete the system install:\n{command}",
                                    file_path.display()
                                );
                                on_st_p(format!("Update {new_version} downloaded; manual install command shown."));
                                show_readonly_text_dialog(
                                    &parent_p,
                                    "Install downloaded update",
                                    &msg,
                                    None,
                                );
                            }
                            Err(e) => {
                                btn_u_p.set_sensitive(true);
                                btn_l_p.set_sensitive(true);
                                lbl_p.set_text(&format!("Update failed: {e}"));
                                on_st_p(format!("Update failed: {e}"));
                            }
                        }
                        return glib::ControlFlow::Break;
                    }
                }
                glib::ControlFlow::Continue
            });
        });
    }

    win.present();
    btn_update.grab_focus();
}

/// Accessible About dialog matching `qcgc.exe`'s credits and links.
pub fn show_about_dialog(parent: &Window, tr: &Translations) {
    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(tr.get_plain("about2"))
        .default_width(520)
        .build();
    attach_escape_close(&win);

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);

    let body = format!(
        "QuentinC Gameroom (Unofficial Linux Client v{})\n\
         Protocol Version: {CLIENT_VERSION}\n\
         \n\
         {}\n\
         Website: https://qcsalon.net/\n\
         \n\
         Built in Rust with:\n\
         - GTK4 & AT-SPI2 accessibility\n\
         - Prism (ethindp/prism) universal speech & braille library\n\
         - OpenAL & Symphonia 3-bus audio engine\n\
         - Sandboxed Lua 5.4 (mlua) arcade runtime\n\
         - Rustls / Tokio-Tungstenite WebSocket TLS client\n\
         \n\
         {}",
        env!("CARGO_PKG_VERSION"),
        tr.get_plain("aboutFull1"),
        tr.get_plain("aboutFull3"),
    );

    let lbl = Label::new(Some(&body));
    lbl.set_wrap(true);
    lbl.set_selectable(true);
    lbl.set_xalign(0.0);
    vbox.append(&lbl);

    let btns = GtkBox::new(Orientation::Horizontal, 8);
    btns.set_halign(Align::End);
    let site = Button::with_mnemonic("_Website");
    site.connect_clicked(|_| open_browser_url("https://qcsalon.net/"));
    let ok = Button::with_mnemonic(&tr.get_gtk("OK"));
    ok.add_css_class("suggested-action");
    let win_c = win.clone();
    ok.connect_clicked(move |_| win_c.close());
    btns.append(&site);
    btns.append(&ok);
    vbox.append(&btns);

    win.set_child(Some(&vbox));
    win.present();
    ok.grab_focus();
}
