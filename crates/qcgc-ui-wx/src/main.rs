//! Cross-platform `wxDragon` (`AllenDang/wxDragon`) PoC frontend for QuentinC's Playroom.
//! Shares 100% of networking, audio, Prism speech/braille, i18n, history, keymap, AI,
//! sandboxed Lua 5.4, and self-auto-updater logic via `qcgc-core`.
//!
//! Build prerequisites on Linux:
//!   sudo apt install cmake libclang-dev pkg-config libgtk-3-dev libpng-dev libjpeg-dev \
//!     libgl1-mesa-dev libglu1-mesa-dev libxkbcommon-dev libexpat1-dev libtiff-dev
//!   cargo build --manifest-path crates/qcgc-ui-wx/Cargo.toml
//!
//! On Windows (MSVC, native NVDA/JAWS/Win32 controls + `prism.dll`):
//!   cargo build --release --manifest-path crates/qcgc-ui-wx/Cargo.toml

use qcgc_core::assets::AssetStore;
use qcgc_core::audio::AudioEngine;
use qcgc_core::config::Config;
use qcgc_core::history::HistoryManager;
use qcgc_core::i18n::{Translations, detect_system_lang};
use qcgc_core::menu_model::MenuModel;
use qcgc_core::protocol::{CLIENT_VERSION, ClientMsg, ConnectionHandle, ServerEvent};
use qcgc_core::speech::{SpeechEngine, SpeechSettings};
use qcgc_core::updater::check_github_update_blocking;
use std::cell::RefCell;
use std::rc::Rc;
use tokio::sync::mpsc;
use wxdragon::prelude::*;

struct WxAppState {
    config: Config,
    tr: Translations,
    _assets: AssetStore,
    speech: SpeechEngine,
    audio: AudioEngine,
    history: HistoryManager,
    menu_stack: Vec<MenuModel>,
    conn: Option<ConnectionHandle>,
    _event_rx: mpsc::UnboundedReceiver<ServerEvent>,
    _event_tx: mpsc::UnboundedSender<ServerEvent>,
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    if std::env::args().any(|a| a == "--version") {
        println!(
            "qcgc-wx {} (protocol {})",
            env!("CARGO_PKG_VERSION"),
            CLIENT_VERSION
        );
        return;
    }
    if std::env::args().any(|a| a == "--check-update") {
        match check_github_update_blocking(env!("CARGO_PKG_VERSION"), true) {
            Ok(Some(info)) => println!("UPDATE_AVAILABLE {}", info.latest_version),
            Ok(None) => println!("UP_TO_DATE {}", env!("CARGO_PKG_VERSION")),
            Err(e) => {
                eprintln!("UPDATE_CHECK_ERROR {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let _ = wxdragon::main(|_| {
        let cfg = Config::load();
        let assets = AssetStore::discover();
        let lang = if cfg.general.locale.is_empty() {
            detect_system_lang()
        } else {
            cfg.general.locale.clone()
        };
        let tr = Translations::load(&assets.primary_dir(), &lang);
        let speech = SpeechEngine::start(SpeechSettings {
            engine: cfg.speech.engine.clone(),
            voice: cfg.speech.voice.clone(),
            volume: cfg.speech.volume,
            rate: cfg.speech.rate,
            pitch: cfg.speech.pitch,
            braille_enabled: cfg.speech.braille,
        });
        let audio = AudioEngine::start(assets.clone(), cfg.audio.clone());
        let history = HistoryManager::from_config(&cfg);
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        let title = tr.fmt_plain("winTitle1", &[CLIENT_VERSION]);
        let frame = Frame::builder()
            .with_title(&title)
            .with_size(Size::new(1024, 680))
            .build();

        let root_sizer = BoxSizer::builder(Orientation::Vertical).build();
        let panes_sizer = BoxSizer::builder(Orientation::Horizontal).build();

        // Native Win32/GTK/Cocoa controls matching Windows QCGC 3-pane workflow:
        // 1. History (read-only multiline text)
        let history_ctrl = TextCtrl::builder(&frame)
            .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly)
            .with_value("")
            .build();

        // 2. Menu list (empty at startup until connected, matching qcgc.exe)
        let menu_list = ListBox::builder(&frame).build();

        // 3. Chat input
        let chat_ctrl = TextCtrl::builder(&frame)
            .with_style(TextCtrlStyle::ProcessEnter)
            .build();

        panes_sizer.add(&history_ctrl, 3, SizerFlag::Expand | SizerFlag::All, 4);
        panes_sizer.add(&menu_list, 2, SizerFlag::Expand | SizerFlag::All, 4);
        root_sizer.add_sizer(&panes_sizer, 1, SizerFlag::Expand, 0);
        root_sizer.add(&chat_ctrl, 0, SizerFlag::Expand | SizerFlag::All, 4);

        let state = Rc::new(RefCell::new(WxAppState {
            config: cfg,
            tr,
            _assets: assets,
            speech,
            audio,
            history,
            menu_stack: Vec::new(),
            conn: None,
            _event_rx: event_rx,
            _event_tx: event_tx,
        }));

        // Wire chat submit
        {
            let st = state.clone();
            let chat_c = chat_ctrl.clone();
            let hist_c = history_ctrl.clone();
            chat_ctrl.bind(EventType::COMMAND_TEXT_ENTER, move |_| {
                let text = chat_c.get_value();
                if text.trim().is_empty() {
                    return;
                }
                chat_c.set_value("");
                let mut s = st.borrow_mut();
                if let Some(ref conn) = s.conn {
                    conn.send(ClientMsg::Chat(text.clone()));
                } else {
                    s.history.push_message(0, &format!("Offline: {text}"), false);
                    hist_c.set_value(&s.history.active_view_text());
                    s.speech.output("Not connected", true, false);
                }
            });
        }

        // Wire menu activation
        {
            let st = state.clone();
            menu_list.bind(EventType::COMMAND_LISTBOX_DOUBLECLICKED, move |event| {
                let s = st.borrow();
                if let Some(top) = s.menu_stack.last() {
                    if let Some(idx) = event.get_int() {
                        let i = idx as usize;
                        if let Some(item) = top.items.get(i) {
                            if let Some(ref conn) = s.conn {
                                conn.send(ClientMsg::MenuSelect {
                                    id: top.id,
                                    index: Some(i as i32),
                                    value: Some(item.value.clone()),
                                });
                            }
                        }
                    }
                }
            });
        }

        frame.on_close({
            let st = state.clone();
            move |_| {
                let mut s = st.borrow_mut();
                if let Some(c) = s.conn.take() {
                    c.disconnect();
                }
                s.audio.shutdown();
                s.speech.shutdown();
            }
        });

        frame.set_sizer(root_sizer, true);
        frame.show(true);
        frame.centre();
        log::info!("qcgc-wx PoC initialized (shared qcgc-core ready)");
    });
}
