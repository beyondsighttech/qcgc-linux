//! Accessible `ConnectDialog` matching `qcgc.exe` (`0x6cde24..0x6cdf14`):
//! Username, Password, Remember password, Auto login, Connect, Create account...,
//! Lost password?, Service status, About.

use crate::config::Config;
use crate::i18n::Translations;
use crate::protocol::{LOST_PASSWORD_URL_FMT, REGISTER_URL_FMT, STATUS_URL_FMT};
use crate::ui::dialogs::{open_browser_url, show_about_dialog};
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, Entry, Grid, Label, Orientation, Window,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub struct ConnectSubmission {
    pub username: String,
    pub password: String,
    pub remember_password: bool,
    pub auto_login: bool,
}

pub fn show_connect_dialog(
    parent: &Window,
    config: Rc<RefCell<Config>>,
    tr: Rc<RefCell<Translations>>,
    error_message: Option<&str>,
    on_connect: Rc<dyn Fn(ConnectSubmission)>,
    on_cancel: Rc<dyn Fn()>,
) {
    let tr_ref = tr.borrow();
    let cfg_ref = config.borrow();

    let win = Window::builder()
        .transient_for(parent)
        .modal(true)
        .title(tr_ref.get_plain("connTitle"))
        .default_width(440)
        .build();

    let vbox = GtkBox::new(Orientation::Vertical, 12);
    vbox.set_margin_top(18);
    vbox.set_margin_bottom(18);
    vbox.set_margin_start(18);
    vbox.set_margin_end(18);

    if let Some(err) = error_message {
        let err_lbl = Label::new(Some(err));
        err_lbl.set_wrap(true);
        err_lbl.set_xalign(0.0);
        err_lbl.add_css_class("error");
        vbox.append(&err_lbl);
    }

    let grid = Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(12);

    let login_lbl = Label::with_mnemonic(&tr_ref.get_gtk("login"));
    login_lbl.set_halign(Align::Start);
    let login_entry = Entry::new();
    login_entry.set_hexpand(true);
    login_entry.set_text(&cfg_ref.login);
    login_lbl.set_mnemonic_widget(Some(&login_entry));
    login_entry.update_property(&[gtk4::accessible::Property::Label(&tr_ref.get_plain("login"))]);

    let pass_lbl = Label::with_mnemonic(&tr_ref.get_gtk("password"));
    pass_lbl.set_halign(Align::Start);
    let pass_entry = Entry::new();
    pass_entry.set_hexpand(true);
    pass_entry.set_visibility(false);
    pass_entry.set_text(&cfg_ref.password);
    pass_lbl.set_mnemonic_widget(Some(&pass_entry));
    pass_entry.update_property(&[gtk4::accessible::Property::Label(&tr_ref.get_plain("password"))]);

    grid.attach(&login_lbl, 0, 0, 1, 1);
    grid.attach(&login_entry, 1, 0, 1, 1);
    grid.attach(&pass_lbl, 0, 1, 1, 1);
    grid.attach(&pass_entry, 1, 1, 1, 1);
    vbox.append(&grid);

    let remember_chk = CheckButton::with_mnemonic(&tr_ref.get_gtk("rememberpassword"));
    remember_chk.set_active(cfg_ref.security.remember_password);
    let auto_chk = CheckButton::with_mnemonic(&tr_ref.get_gtk("useAutoLogin"));
    auto_chk.set_active(cfg_ref.general.auto_login);
    vbox.append(&remember_chk);
    vbox.append(&auto_chk);

    let status_lbl = Label::new(None);
    status_lbl.set_xalign(0.0);
    status_lbl.set_wrap(true);
    vbox.append(&status_lbl);

    let action_row = GtkBox::new(Orientation::Horizontal, 8);
    action_row.set_halign(Align::End);
    let connect_btn = Button::with_mnemonic(&tr_ref.get_gtk("connection"));
    connect_btn.add_css_class("suggested-action");
    let cancel_btn = Button::with_mnemonic(&tr_ref.get_gtk("Cancel"));
    action_row.append(&connect_btn);
    action_row.append(&cancel_btn);
    vbox.append(&action_row);

    let links_row = GtkBox::new(Orientation::Horizontal, 6);
    links_row.set_halign(Align::Center);
    let create_btn = Button::with_mnemonic(&tr_ref.get_gtk("createaccount"));
    let lost_btn = Button::with_mnemonic(&tr_ref.get_gtk("lostpassword"));
    let status_btn = Button::with_mnemonic(&tr_ref.get_gtk("serstatus"));
    let about_btn = Button::with_mnemonic(&tr_ref.get_gtk("about"));
    links_row.append(&create_btn);
    links_row.append(&lost_btn);
    links_row.append(&status_btn);
    links_row.append(&about_btn);
    vbox.append(&links_row);

    let submitted = Rc::new(std::cell::Cell::new(false));
    let do_submit = {
        let win_c = win.clone();
        let login_e = login_entry.clone();
        let pass_e = pass_entry.clone();
        let rem_c = remember_chk.clone();
        let auto_c = auto_chk.clone();
        let status_c = status_lbl.clone();
        let sub_flag = submitted.clone();
        let cb = on_connect.clone();
        Rc::new(move || {
            let username = login_e.text().trim().to_string();
            let password = pass_e.text().to_string();
            if username.is_empty() {
                status_c.set_text("Please enter your username.");
                login_e.grab_focus();
                return;
            }
            if password.is_empty() {
                status_c.set_text("Please enter your password.");
                pass_e.grab_focus();
                return;
            }
            if !sub_flag.replace(true) {
                cb(ConnectSubmission {
                    username,
                    password,
                    remember_password: rem_c.is_active(),
                    auto_login: auto_c.is_active(),
                });
            }
            win_c.close();
        })
    };

    {
        let s = do_submit.clone();
        connect_btn.connect_clicked(move |_| s());
    }
    {
        let s = do_submit.clone();
        login_entry.connect_activate(move |_| s());
    }
    {
        let s = do_submit;
        pass_entry.connect_activate(move |_| s());
    }
    {
        let win_c = win.clone();
        let sub_flag = submitted.clone();
        let cb = on_cancel.clone();
        cancel_btn.connect_clicked(move |_| {
            if !sub_flag.replace(true) {
                cb();
            }
            win_c.close();
        });
    }

    let lang = tr_ref.lang.clone();
    drop(tr_ref);
    drop(cfg_ref);

    {
        let l = lang.clone();
        create_btn.connect_clicked(move |_| {
            open_browser_url(&REGISTER_URL_FMT.replace("{}", &l));
        });
    }
    {
        let l = lang.clone();
        lost_btn.connect_clicked(move |_| {
            open_browser_url(&LOST_PASSWORD_URL_FMT.replace("{}", &l));
        });
    }
    {
        let l = lang;
        status_btn.connect_clicked(move |_| {
            open_browser_url(&STATUS_URL_FMT.replace("{}", &l));
        });
    }
    {
        let win_c = win.clone();
        let tr_c = tr.clone();
        about_btn.connect_clicked(move |_| {
            show_about_dialog(&win_c, &tr_c.borrow());
        });
    }

    win.connect_close_request(move |_| {
        if !submitted.replace(true) {
            on_cancel();
        }
        gtk4::glib::Propagation::Proceed
    });

    // Match Windows dialog behavior: Escape closes/cancels the Connect dialog.
    let esc_ctrl = gtk4::EventControllerKey::new();
    {
        let cancel_c = cancel_btn.clone();
        esc_ctrl.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gtk4::gdk::Key::Escape {
                cancel_c.emit_clicked();
                return gtk4::glib::Propagation::Stop;
            }
            gtk4::glib::Propagation::Proceed
        });
    }
    win.add_controller(esc_ctrl);

    win.set_child(Some(&vbox));
    win.present();
    if login_entry.text().is_empty() {
        login_entry.grab_focus();
    } else if pass_entry.text().is_empty() {
        pass_entry.grab_focus();
    } else {
        connect_btn.grab_focus();
    }
}
