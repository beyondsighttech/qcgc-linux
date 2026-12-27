//! Accessible GTK4 dialogs matching Windows QCGC (`messageBox`, `prompt`, `promptNumber`,
//! `ReadOnlyTextDialog`, `ProgressDialog`, `AboutDialog`, and `openBrowser` / `notify-send`).

use crate::i18n::Translations;
use crate::protocol::CLIENT_VERSION;
use crate::speech::SpeechEngine;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Label, Orientation, ProgressBar, ScrolledWindow,
    SpinButton, TextView, Window, WrapMode,
};
use serde_json::Value;
use std::process::Command;
use std::rc::Rc;

/// Open a URL in the user's default Linux browser (`xdg-open`).
pub fn open_browser_url(url: &str) {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return;
    }
    let _ = Command::new("xdg-open").arg(trimmed).spawn();
}

/// Write HTML to a private temporary file and open it in the default browser.
pub fn open_browser_html(html: &str) {
    let dir = std::env::temp_dir().join("qcgc-linux");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("page-{}.html", std::process::id()));
    if std::fs::write(&path, html).is_ok() {
        let _ = Command::new("xdg-open").arg(path).spawn();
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
    speech: &SpeechEngine,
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

    speech.output(&format!("{title}. {message}"), true, true);

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(460)
        .build();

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

    // Match wxWidgets message box flags loosely: wxOK=4, wxCANCEL=16, wxYES_NO=2|8.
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
        gtk4::glib::Propagation::Proceed
    });

    win.present();
    first_btn.grab_focus();
}

/// Accessible text `prompt` dialog supporting `multiline`, `password`, `readonly`, `maxlength`.
pub fn show_prompt_dialog(
    parent: &Window,
    v: &Value,
    speech: &SpeechEngine,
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
    let initial = v
        .get("value")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let multiline = v.get("multiline").and_then(|x| x.as_bool()).unwrap_or(false);
    let password = v.get("password").and_then(|x| x.as_bool()).unwrap_or(false);
    let readonly = v.get("readonly").and_then(|x| x.as_bool()).unwrap_or(false);
    let maxlength = v.get("maxlength").and_then(|x| x.as_i64()).unwrap_or(0) as i32;

    speech.output(&format!("{title}. {message}"), true, true);

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(500)
        .default_height(if multiline { 320 } else { 180 })
        .build();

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
        gtk4::glib::Propagation::Proceed
    });

    win.present();
    focus_widget.grab_focus();
}

/// Accessible `promptNumber` dialog supporting `min`, `max`, and initial value.
pub fn show_prompt_number_dialog(
    parent: &Window,
    v: &Value,
    speech: &SpeechEngine,
    on_submit: Rc<dyn Fn(Option<i64>)>,
) {
    let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("Number");
    let message = v.get("message").and_then(|x| x.as_str()).unwrap_or("");
    let min = v.get("min").and_then(|x| x.as_i64()).unwrap_or(0) as f64;
    let max = v.get("max").and_then(|x| x.as_i64()).unwrap_or(1_000_000) as f64;
    let val = v.get("value").and_then(|x| x.as_i64()).unwrap_or(min as i64) as f64;

    speech.output(&format!("{title}. {message}"), true, true);

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(title)
        .default_width(380)
        .build();

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);

    let lbl = Label::new(Some(message));
    lbl.set_wrap(true);
    lbl.set_halign(Align::Start);
    vbox.append(&lbl);

    let spin = SpinButton::with_range(min, max.max(min), 1.0);
    spin.set_value(val.clamp(min, max.max(min)));
    spin.update_property(&[gtk4::accessible::Property::Label(message)]);
    vbox.append(&spin);

    let done = Rc::new(std::cell::Cell::new(false));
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
        gtk4::glib::Propagation::Proceed
    });

    win.present();
    spin.grab_focus();
}

/// Accessible `ReadOnlyTextDialog` for inbox messages or detailed text output.
pub fn show_readonly_text_dialog(parent: &Window, title: &str, text: &str, speech: &SpeechEngine) {
    speech.output(&format!("{title}. {text}"), true, true);
    let win = Window::builder()
        .transient_for(parent)
        .title(title)
        .default_width(600)
        .default_height(420)
        .build();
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

/// Accessible About dialog matching `qcgc.exe`'s credits and links.
pub fn show_about_dialog(parent: &Window, tr: &Translations) {
    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(tr.get_plain("about2"))
        .default_width(520)
        .build();

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);

    let body = format!(
        "QuentinC Gameroom (Unofficial Linux Client)\n\
         Protocol Version: {CLIENT_VERSION}\n\
         \n\
         {}\n\
         Website: https://qcsalon.net/\n\
         \n\
         Built in Rust with:\n\
         - GTK4 & AT-SPI2 accessibility\n\
         - Prism (ethindp/prism) universal speech & braille library\n\
         - OpenAL & Symphonia 3-bus audio engine\n\
         - Lua 5.4 (mlua) arcade runtime\n\
         - Rustls / Tokio-Tungstenite WebSocket TLS client\n\
         \n\
         {}",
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
