//! Unofficial native Linux client for QuentinC's Playroom (qcsalon.net).
//! Built in Rust with GTK4 + AT-SPI2 accessibility, Prism speech/braille (`ethindp/prism`),
//! OpenAL/Symphonia 3-bus audio, full QCGC WebSocket protocol, AI engines, and Lua 5.4 runtime.

mod assets;
mod audio;
mod config;
mod games_ai;
mod history;
mod i18n;
mod keymap;
mod lua_engine;
mod menu_model;
mod protocol;
mod speech;
mod ui;
mod updater;

#[cfg(test)]
mod tests;

use config::Config;
use gtk4::Application;
use gtk4::prelude::*;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

const APP_ID: &str = "net.qcsalon.qcgc_linux";

fn ipc_socket_path() -> PathBuf {
    std::env::temp_dir().join("QCGCWX30.sock")
}

/// Single-instance IPC matching `qcgc.exe` (`QCGCWX30.sock` + `allowmultiinstance`).
fn try_focus_existing_instance(args: &[String]) -> bool {
    let sock = ipc_socket_path();
    let Ok(mut stream) = UnixStream::connect(&sock) else {
        return false;
    };
    let msg = if args.len() > 1 {
        args[1..].join(" ")
    } else {
        "foreground".to_string()
    };
    let _ = stream.write_all(msg.as_bytes());
    true
}

fn spawn_ipc_listener(ipc_tx: std::sync::mpsc::Sender<String>) {
    let sock = ipc_socket_path();
    let _ = std::fs::remove_file(&sock);
    let Ok(listener) = UnixListener::bind(&sock) else {
        return;
    };
    std::thread::Builder::new()
        .name("qcgc-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut s = stream;
                let mut buf = String::new();
                if s.read_to_string(&mut buf).is_ok() {
                    log::info!("IPC message received: {buf}");
                    let _ = ipc_tx.send(buf);
                }
            }
        })
        .ok();
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args: Vec<String> = std::env::args().collect();

    // Quick CLI self-check mode (useful for headless smoke tests).
    if args.iter().any(|a| a == "--version") {
        println!(
            "qcgc-linux {} (protocol {})",
            env!("CARGO_PKG_VERSION"),
            protocol::CLIENT_VERSION
        );
        return;
    }

    let cfg = Config::load();
    if !cfg.general.allow_multi_instance && try_focus_existing_instance(&args) {
        log::info!("Existing instance notified; exiting.");
        return;
    }
    let (ipc_tx, ipc_rx) = std::sync::mpsc::channel::<String>();
    spawn_ipc_listener(ipc_tx);
    let ipc_rx_cell = std::cell::RefCell::new(Some(ipc_rx));

    let app = Application::builder().application_id(APP_ID).build();
    let cfg_cell = std::cell::RefCell::new(Some(cfg));
    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let cfg = cfg_cell.borrow_mut().take().unwrap_or_else(Config::load);
        ui::build_ui(app, cfg);
        if let Some(rx) = ipc_rx_cell.borrow_mut().take() {
            let app_c = app.clone();
            gtk4::glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
                while let Ok(msg) = rx.try_recv() {
                    if msg.contains("foreground") || !msg.trim().is_empty() {
                        if let Some(win) = app_c.active_window() {
                            win.present();
                        }
                    }
                }
                gtk4::glib::ControlFlow::Continue
            });
        }
    });
    app.run();
}
