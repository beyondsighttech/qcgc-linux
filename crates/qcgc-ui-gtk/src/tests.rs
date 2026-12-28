//! Comprehensive unit & integration test suite verifying parity with `qcgc.exe`.

use crate::assets::{AssetStore, LUAGLIB_ARCHIVE_PASSWORD};
use crate::audio::{SoundSpec, decode_audio_bytes};
use crate::config::Config;
use crate::games_ai;
use crate::history::{CursorMove, HistoryManager, extract_first_url};
use crate::i18n::{SUPPORTED_LANGS, Translations, amp_to_underscore};
use crate::keymap::{
    AccelAction, LogicalKey, MOD_ALT, MOD_CTRL, MOD_SHIFT, Modifiers, chat_recall_selection,
    encode_server_key, key_name_to_code, logical_key_from_gdk_keyval, match_accelerator,
    should_forward_text_key,
};
use crate::menu_model::{MenuModel, resolve_color_name, strip_mnemonic};
use crate::protocol::{
    ClientMsg, ServerEntry, ServerEvent, extract_token_expiry, parse_server_frame,
    parse_server_list,
};
use serde_json::json;
use std::path::PathBuf;

fn assets_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

#[test]
fn keymap_exact_accelerators_and_server_encoding() {
    let none = Modifiers::default();
    let ctrl = Modifiers { ctrl: true, ..none };
    let alt = Modifiers { alt: true, ..none };
    let shift = Modifiers { shift: true, ..none };
    let cs = Modifiers { ctrl: true, shift: true, ..none };

    // Exact 31 Windows accelerators from qcgc_exact.exe (FUN_1400665c0 + FUN_140033490)
    assert_eq!(match_accelerator(LogicalKey::PageUp, none), Some(AccelAction::HistoryPrev));
    assert_eq!(match_accelerator(LogicalKey::PageDown, none), Some(AccelAction::HistoryNext));
    assert_eq!(match_accelerator(LogicalKey::PageUp, ctrl), Some(AccelAction::HistoryFirst));
    assert_eq!(match_accelerator(LogicalKey::PageUp, shift), Some(AccelAction::HistoryFirst));
    assert_eq!(match_accelerator(LogicalKey::PageDown, ctrl), Some(AccelAction::HistoryLast));
    assert_eq!(match_accelerator(LogicalKey::PageDown, shift), Some(AccelAction::HistoryLast));
    assert_eq!(match_accelerator(LogicalKey::Left, alt), Some(AccelAction::ViewPrev));
    assert_eq!(match_accelerator(LogicalKey::Right, alt), Some(AccelAction::ViewNext));
    assert_eq!(match_accelerator(LogicalKey::Char('1'), alt), Some(AccelAction::ViewSelect(0)));
    assert_eq!(match_accelerator(LogicalKey::Char('9'), alt), Some(AccelAction::ViewSelect(8)));
    assert_eq!(match_accelerator(LogicalKey::Char('0'), alt), Some(AccelAction::ViewSelect(9)));
    assert_eq!(match_accelerator(LogicalKey::Space, ctrl), Some(AccelAction::CopyCurrentLine));
    assert_eq!(match_accelerator(LogicalKey::Space, cs), Some(AccelAction::HistoryLineAction));
    assert_eq!(match_accelerator(LogicalKey::Return, ctrl), Some(AccelAction::OpenCurrentLineUrl));
    assert_eq!(match_accelerator(LogicalKey::F(6), none), Some(AccelAction::CycleVolumeBus));
    assert_eq!(match_accelerator(LogicalKey::F(7), none), Some(AccelAction::ActiveVolDown));
    assert_eq!(match_accelerator(LogicalKey::F(8), none), Some(AccelAction::ActiveVolUp));
    assert_eq!(match_accelerator(LogicalKey::F(6), shift), Some(AccelAction::OpenAudioSettings));
    assert_eq!(match_accelerator(LogicalKey::F(7), shift), Some(AccelAction::StopAllAudio));
    assert_eq!(match_accelerator(LogicalKey::F(8), shift), Some(AccelAction::ToggleSpeech));
    assert_eq!(match_accelerator(LogicalKey::F(7), ctrl), None);
    assert_eq!(match_accelerator(LogicalKey::F(8), ctrl), None);
    assert_eq!(match_accelerator(LogicalKey::Char('h'), alt), Some(AccelAction::FocusHistory));
    assert_eq!(match_accelerator(LogicalKey::Char('m'), alt), Some(AccelAction::FocusMenu));
    assert_eq!(match_accelerator(LogicalKey::Char('c'), alt), Some(AccelAction::FocusChat));
    assert_eq!(match_accelerator(LogicalKey::Delete, cs), Some(AccelAction::ClearHistory));

    // Exact command IDs matching FUN_1400665c0
    assert_eq!(AccelAction::CycleVolumeBus.command_id(), 0x402);
    assert_eq!(AccelAction::ActiveVolUp.command_id(), 0x403);
    assert_eq!(AccelAction::ActiveVolDown.command_id(), 0x404);
    assert_eq!(AccelAction::OpenAudioSettings.command_id(), 0x3f6);
    assert_eq!(AccelAction::StopAllAudio.command_id(), 0x82f);
    assert_eq!(AccelAction::ToggleSpeech.command_id(), 0x830);
    assert_eq!(AccelAction::HistoryLineAction.command_id(), 0x82a);
    assert_eq!(AccelAction::OpenCurrentLineUrl.command_id(), 0x7ea);
    assert_eq!(AccelAction::ViewSelect(9).command_id(), 0x44b);
    assert_eq!(AccelAction::ClearHistory.command_id(), 0xbbb);

    // Exact KEY_MAP + MOD_MAP encoding from qcgc.exe (0x6d3120 + 0x6d3340)
    assert_eq!(encode_server_key(LogicalKey::Char('u'), ctrl), Some('U' as i32 | MOD_CTRL));
    assert_eq!(encode_server_key(LogicalKey::F(3), shift), Some(114 | MOD_SHIFT));
    assert_eq!(encode_server_key(LogicalKey::F(9), none), Some(120));
    assert_eq!(encode_server_key(LogicalKey::F(10), none), Some(121));
    assert_eq!(encode_server_key(LogicalKey::F(11), none), Some(122));
    assert_eq!(encode_server_key(LogicalKey::Return, none), Some(13));
    assert_eq!(encode_server_key(LogicalKey::Left, none), Some(37));
    assert_eq!(encode_server_key(LogicalKey::F(4), alt), None);
    assert_eq!(MOD_SHIFT, 0x100);
    assert_eq!(MOD_CTRL, 0x200);
    assert_eq!(MOD_ALT, 0x400);

    // GDK keysyms & Lua key names
    assert_eq!(logical_key_from_gdk_keyval(0xFFC6), Some(LogicalKey::F(9)));
    assert_eq!(logical_key_from_gdk_keyval(0xFF55), Some(LogicalKey::PageUp));
    assert_eq!(key_name_to_code("NUMPAD_ENTER"), Some(13));
    assert_eq!(key_name_to_code("F10"), Some(121));
}

#[test]
fn protocol_serverlist_token_and_frames() {
    let live_sample = "\
game.qcsalon.net-ssl 147.135.223.87 1443 1 0
alt.qcsalon.net-ssl 178.32.213.197 443 1 0
game.qcsalon.net-clear 147.135.223.87 1321 0 0
alt.qcsalon.net-clear 178.32.213.197 80 0 0";
    let list = parse_server_list(live_sample);
    assert_eq!(list.len(), 4);
    assert_eq!(list[0].port, 1443);
    assert!(list[0].secure);
    assert_eq!(list[0].sni_host, "game.qcsalon.net");
    assert_eq!(list[1].port, 443);
    assert_eq!(list[1].sni_host, "play.qcsalon.net");
    assert!(!list[2].secure);
    assert_eq!(list[2].port, 1321);

    let defaults = ServerEntry::defaults();
    assert_eq!(defaults[0].port, 1443);
    assert_eq!(defaults[0].ws_url("TOK123"), "wss://game.qcsalon.net:1443/play?TOK123");

    // JWT expiry parsing (`"exp":1900000000`)
    let fake_jwt = "eyJhbGciOiJIUzI1NiJ9.eyJleHAiOjE5MDAwMDAwMDB9.sig";
    assert_eq!(extract_token_expiry(fake_jwt), 1_900_000_000);

    // JSON & legacy command decoding
    match parse_server_frame(r#"{"cmd":"say","text":"Welcome","channel":2,"interrupt":true}"#) {
        ServerEvent::Say { text, channel, interrupt } => {
            assert_eq!(text, "Welcome");
            assert_eq!(channel, 2);
            assert!(interrupt);
        }
        other => panic!("unexpected event: {other:?}"),
    }
    match parse_server_frame("sai Hello table!") {
        ServerEvent::Say { text, interrupt, .. } => {
            assert_eq!(text, "Hello table!");
            assert!(interrupt);
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // Ghidra-verified protocol defaults and command semantics (FUN_14004dd60 / FUN_1405ab590)
    match parse_server_frame(r#"{"cmd":"localCommand","id":1014}"#) {
        ServerEvent::LocalCommand { id } => assert_eq!(id, 1014),
        other => panic!("unexpected: {other:?}"),
    }
    match parse_server_frame(r#"{"cmd":"closeMenu","id":0}"#) {
        ServerEvent::CloseMenu { id } => assert_eq!(id, -1_000_000_000),
        other => panic!("unexpected: {other:?}"),
    }
    match parse_server_frame(r#"{"cmd":"closeMenu"}"#) {
        ServerEvent::CloseMenu { id } => assert_eq!(id, -1_000_000_000),
        other => panic!("unexpected: {other:?}"),
    }
    match parse_server_frame(r#"{"cmd":"playSound","sound":"ding"}"#) {
        ServerEvent::PlaySound { sound, channel } => {
            assert_eq!(sound, "ding");
            assert_eq!(channel, 1);
        }
        other => panic!("unexpected: {other:?}"),
    }
    match parse_server_frame(r#"{"cmd":"requestAttention"}"#) {
        ServerEvent::RequestAttention { count } => assert_eq!(count, 3),
        other => panic!("unexpected: {other:?}"),
    }
    match parse_server_frame(r#"{"cmd":"moveToMenuItem","id":5}"#) {
        ServerEvent::MoveToMenuItem { id, pos } => {
            assert_eq!(id, 5);
            assert_eq!(pos, -1);
        }
        other => panic!("unexpected: {other:?}"),
    }
    match parse_server_frame(r#"{"cmd":"fail","message":"Banned"}"#) {
        ServerEvent::LoginRefused { message } => assert_eq!(message, "Banned"),
        other => panic!("unexpected: {other:?}"),
    }

    // Outgoing wire encoding
    let sel = ClientMsg::MenuSelect {
        id: 7,
        index: Some(2),
        value: Some("uno".into()),
    };
    let parsed: serde_json::Value = serde_json::from_str(&sel.to_wire()).unwrap();
    assert_eq!(parsed["cmd"], "menuSelect");
    assert_eq!(parsed["id"], 7);
    assert_eq!(parsed["index"], 2);
    assert_eq!(parsed["value"], "uno");

    let cancel: serde_json::Value = serde_json::from_str(
        &ClientMsg::MenuSelect {
            id: 7,
            index: Some(-1),
            value: None,
        }
        .to_wire(),
    )
    .unwrap();
    assert_eq!(cancel["index"], -1);
    assert_eq!(cancel["value"], -1);

    let kim: serde_json::Value = serde_json::from_str(
        &ClientMsg::KeyInMenu {
            id: 9,
            index: 1,
            key: 0x48,
            value: "row1".into(),
        }
        .to_wire(),
    )
    .unwrap();
    assert_eq!(kim["cmd"], "keyInMenu");
    assert_eq!(kim["key"], 0x48);
    assert_eq!(kim["value"], "row1");

    let snd_state: serde_json::Value = serde_json::from_str(
        &ClientMsg::PromptResponseInt { id: 42, value: 1 }.to_wire(),
    )
    .unwrap();
    assert_eq!(snd_state["cmd"], "promptResponse");
    assert_eq!(snd_state["id"], 42);
    assert_eq!(snd_state["value"], 1);

    assert_eq!(ClientMsg::Chat("hi".into()).to_wire(), r#"{"cmd":"chat","msg":"hi"}"#);
    assert_eq!(ClientMsg::Key(597).to_wire(), r#"{"cmd":"key","key":597}"#);
}

#[test]
fn assets_and_all_8_languages_decrypt_cleanly() {
    let dir = assets_path();
    let store = AssetStore::from_dir(&dir);

    let sounds = store.list_sounds();
    assert_eq!(sounds.len(), 120, "expected 120 sounds in sounds.dat");
    let chat_ogg = store.load_sound("chat").expect("decrypt sounds/chat.ogg");
    let pcm = decode_audio_bytes(&chat_ogg, Some("ogg")).expect("decode chat.ogg with symphonia");
    assert!(!pcm.samples.is_empty());
    assert!(pcm.sample_rate > 0);

    let images = store.list_images();
    assert_eq!(images.len(), 254, "expected 254 SVGs in gfx.dat");
    let svg = store.load_svg("backgammon-dark-bottom-arrow", false).expect("decrypt SVG");
    let svg_str = String::from_utf8_lossy(&svg);
    assert!(svg_str.contains("<svg"), "expected SVG markup");

    let lua_util = store
        .load_game_file("luaglib", "class.lua", Some(LUAGLIB_ARCHIVE_PASSWORD))
        .expect("decrypt luaglib.game/class.lua");
    assert!(!lua_util.is_empty());

    for &(code, _) in SUPPORTED_LANGS {
        let tr = Translations::load(&dir, code);
        assert_eq!(tr.get("isocode"), code, "language {code} failed to decrypt");
    }
    assert_eq!(amp_to_underscore("&Connect"), "_Connect");
    assert_eq!(strip_mnemonic("Re&member my password"), "Remember my password");
    assert_eq!(strip_mnemonic("Interface & reading options"), "Interface & reading options");
}

#[test]
fn sound_spec_menu_history_config_and_ai() {
    let spec = SoundSpec::parse("100km fx vol 50 pan -40 pitch 125 loop lpf 3000 echo 150");
    assert_eq!(spec.target, "100km");
    assert!((spec.volume - 0.5).abs() < 0.01);
    assert!((spec.pan + 0.4).abs() < 0.01);
    assert!((spec.pitch - 1.25).abs() < 0.01);
    assert!(spec.looping);
    assert_eq!(spec.lpf_hz, Some(3000.0));
    assert_eq!(spec.echo_delay_ms, Some(150.0));

    assert_eq!(resolve_color_name("AZUR").as_deref(), Some("#007fff"));
    let mut m = MenuModel::from_json(&json!({
        "id": 1,
        "items": [
            { "label": "Alpha", "value": "a" },
            { "label": "Divider", "value": "d", "skip": true },
            { "label": "Beta", "value": "b", "checkable": true, "checked": true }
        ]
    }));
    let (idx, bound) = m.move_selection(1);
    assert_eq!(idx, 2, "must skip divider item");
    assert!(!bound);
    assert_eq!(m.find_by_letter('a'), Some(0));

    let mut cfg = Config::default();
    cfg.login = "tester".into();
    cfg.store_token("tester", "tok".into(), 9_999_999_999);
    let tmp = std::env::temp_dir().join(format!("qcgc-test-cfg-{}.json", std::process::id()));
    cfg.save_to(&tmp).unwrap();
    let loaded = Config::load_from(&tmp);
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(loaded.login, "tester");
    assert_eq!(loaded.cached_token("tester", 1_000_000).as_deref(), Some("tok"));

    let mut hist = HistoryManager::from_config(&loaded);
    // Verify exact default buffer bitmasks extracted from qcgc.exe (0x14067da12..0x14067dcdd)
    let expected_masks: [u32; 7] = [0x3ff, 0x83, 0x33d, 0x308, 0x311, 0x301, 0x325];
    assert_eq!(hist.views.len(), 7);
    for (v_idx, mask) in expected_masks.iter().enumerate() {
        let vc = &hist.views[v_idx].config;
        for ch in 0..10 {
            let expected_mode = if (mask & (1 << ch)) != 0 { 3 } else { 0 };
            assert_eq!(vc.channels.get(&ch).copied(), Some(expected_mode), "view{v_idx} ch{ch}");
        }
    }
    hist.push_message(2, "Check https://qcsalon.net/ now!", false);
    assert_eq!(
        extract_first_url("Check https://qcsalon.net/ now!").as_deref(),
        Some("https://qcsalon.net/")
    );
    let (_, pos, total) = hist.move_cursor(CursorMove::Last).unwrap();
    assert_eq!((pos, total), (1, 1));
    assert!(hist.switch_view(6).is_some()); // Public chat view (0x325) contains ch 2
    assert_eq!(hist.active().unwrap().entries.len(), 1);
    assert!(hist.switch_view(1).is_some()); // Game view (0x83) excludes ch 2
    assert_eq!(hist.active().unwrap().entries.len(), 0);
    assert!(hist.switch_view(2).is_some()); // Discussions view (0x33d) contains ch 2
    assert_eq!(hist.active().unwrap().entries.len(), 1);

    // Verify bundled public CA intermediates for qcsalon.net:443 load and TLS config builds
    assert_eq!(crate::protocol::load_qcsalon_intermediates().len(), 2);
    let _tls = crate::protocol::build_rustls_config();

    // Connect4 immediate win detection
    let mut c4 = [[0u8; 7]; 6];
    c4[5][0] = 1;
    c4[5][1] = 1;
    c4[5][2] = 1;
    assert_eq!(games_ai::connect4_best_move(&c4, 1, 3), Some(3));

    // Reversi standard starting position
    let mut rv = [[0u8; 8]; 8];
    rv[3][3] = 2;
    rv[3][4] = 1;
    rv[4][3] = 1;
    rv[4][4] = 2;
    let mv = games_ai::reversi_best_move(&rv, 1, 2).expect("reversi move");
    assert!(games_ai::reversi_valid_moves(&rv, 1).contains(&mv));
}

#[test]
fn ghidra_exact_colors_channels_typeahead_and_local_menus() {
    use crate::config::{CHANNEL_COLORS_LIGHT, CHANNEL_DEFAULT_FLAGS, ChannelConfig, ColorScheme};
    use crate::menu_model::TypeaheadState;
    use crate::ui::local_menus::{
        MENU_AUDIO, MENU_CHANNEL_BASE, MENU_CHANNELS, MENU_COLOURS, MENU_GENERAL, MENU_INTERFACE,
        MENU_JOYPAD, MENU_SECURITY, MENU_VIEW_BASE, MENU_VIEWS, build_local_menu_model,
    };
    use std::time::{Duration, Instant};

    // Exact light/dark palettes from FUN_14067d850
    let light = ColorScheme::light();
    assert_eq!(light.fg_color, "#000000");
    assert_eq!(light.win_bg_color, "#f0f0f0");
    assert_eq!(light.bg_color, "#ffffff");
    assert_eq!(light.bg_sel_color, "#0078d7");
    assert_eq!(light.grayed_color, "#6d6d6d");
    let dark = ColorScheme::dark();
    assert_eq!(dark.fg_color, "#f0f0f0");
    assert_eq!(dark.win_bg_color, "#0f0f0f");
    assert_eq!(dark.bg_color, "#000000");
    assert_eq!(dark.bg_sel_color, "#ff8728");
    assert_eq!(dark.grayed_color, "#929292");

    // Exact 10 default channel colors & flags [0x4f, 0x05, 0x15, 0x1f, 0x1f, 0x1d, 0x15, 0x1b, 0x1f, 0x4f]
    let chs = ChannelConfig::defaults();
    assert_eq!(chs.len(), 10);
    for (i, ch) in chs.iter().enumerate() {
        assert_eq!(ch.text_color, CHANNEL_COLORS_LIGHT[i]);
        let f = CHANNEL_DEFAULT_FLAGS[i];
        assert_eq!(ch.bold, (f & 0x40) != 0);
        assert_eq!(ch.speak_mode, (f & 3) as u8);
        assert_eq!(ch.sndplay_mode, ((f >> 2) & 3) as u8);
        assert_eq!(ch.sound_type == "notification", (f & 0x10) != 0);
    }

    // Menu update with initial=-2 preserves selected item by value
    let mut m = MenuModel::from_json(&json!({
        "id": 10,
        "initial": 1,
        "items": [
            { "label": "Alpha", "value": "a" },
            { "label": "Beta", "value": "b" },
            { "label": "Gamma", "value": "g" }
        ]
    }));
    m.apply_update(&json!({
        "id": 10,
        "initial": -2,
        "items": [
            { "label": "Gamma", "value": "g" },
            { "label": "Alpha", "value": "a" },
            { "label": "Beta", "value": "b" }
        ]
    }));
    assert_eq!(m.selected, 2);
    assert_eq!(m.current().unwrap().value, "b");

    // 500ms typeahead buffer matching FUN_140073dc0
    let mut ta = TypeaheadState::default();
    let t0 = Instant::now();
    assert_eq!(ta.push('G', t0), "g");
    assert_eq!(ta.push('a', t0 + Duration::from_millis(200)), "ga");
    assert_eq!(m.find_by_prefix("ga", true), Some(0));
    assert_eq!(ta.push('B', t0 + Duration::from_millis(900)), "b");

    // Exact local settings menu item counts matching FUN_14001ee80
    let cfg = Config::default();
    let tr = Translations::load(&assets_path(), "en");
    let devs = vec!["Default".to_string()];
    let check_local = |id: i32, expected_len: usize| {
        let model = build_local_menu_model(id, &cfg, &tr, &devs).expect("menu must build");
        assert_eq!(model.id, -id);
        assert!(model.is_local);
        assert!(model.persist);
        assert!(model.letter_navigation);
        assert_eq!(model.items.len(), expected_len, "menu {id} length");
        assert_eq!(model.items.last().unwrap().value, "back", "menu {id} ends with back");
        for it in &model.items {
            assert!(!it.label.contains("{}"), "leaked placeholder in menu {id}: {:?}", it.label);
            assert!(!it.spoken_label().contains('\t'), "raw tab in spoken_label of menu {id}: {:?}", it.spoken_label());
        }
    };
    check_local(MENU_GENERAL, 8);
    check_local(MENU_AUDIO, 10);
    check_local(MENU_INTERFACE, 12);
    check_local(MENU_SECURITY, 4);
    check_local(MENU_CHANNELS, 11);
    check_local(MENU_VIEWS, 9);
    check_local(MENU_COLOURS, 24);
    check_local(MENU_JOYPAD, 2);
    check_local(MENU_VIEW_BASE, 14);
    check_local(MENU_CHANNEL_BASE, 13);

    // "Disable interface sounds" checkbox must be inverted relative to interface_sounds=true.
    let aud_m = build_local_menu_model(MENU_AUDIO, &cfg, &tr, &devs).unwrap();
    assert_eq!(aud_m.items[0].spoken_label(), "Sound volume: 80%");
    assert!(!aud_m.items[7].checked, "Disable interface sounds must be unchecked when enabled");

    // Exact live qcsalon.net nested showMenu payload verified from game.qcsalon.net:1443
    let live_menu = json!({
        "cmd": "showMenu",
        "menu": {
            "columns": 1,
            "flags": 3,
            "id": 2808,
            "initial": -1,
            "items": [
                { "label": "Who is online?", "value": "+597" },
                { "label": "Friends list", "value": "+582" }
            ]
        }
    });
    let parsed_live = MenuModel::from_json(&live_menu);
    assert_eq!(parsed_live.id, 2808);
    assert!(parsed_live.persist);
    assert!(parsed_live.letter_navigation);
    assert_eq!(parsed_live.selected, 0);
    assert_eq!(parsed_live.items.len(), 2);
    assert_eq!(parsed_live.items[0].value, "+597");

    // Tab normalization for screen readers (Linda/Orca) and visual 2-column splitting
    let tab_item = crate::menu_model::MenuItem {
        label: "Spectator mode:\tdisabled".into(),
        value: "114".into(),
        ..Default::default()
    };
    assert_eq!(tab_item.spoken_label(), "Spectator mode: disabled");
    assert!(!tab_item.accessible_announcement(None).contains('\t'));
    assert_eq!(tab_item.display_columns(), vec!["Spectator mode:", "disabled"]);
}

#[test]
fn live_sound_objects_speech_gating_and_enhancements() {
    use crate::config::ChannelConfig;
    use crate::ui::local_menus::{MENU_ENHANCEMENTS, MENU_SPEECH, build_local_menu_model};

    // Real qcsalon.net playSound uses a JSON object (FUN_140082cf0)
    match parse_server_frame(r#"{"cmd":"playSound","channel":3,"sound":{"effects":[],"name":"pm","volume":1}}"#) {
        ServerEvent::PlaySound { sound, channel } => {
            assert_eq!(sound, "pm");
            assert_eq!(channel, 3);
        }
        other => panic!("unexpected: {other:?}"),
    }
    let parsed_fx = crate::protocol::parse_sound_field(Some(&json!({
        "name": "dice",
        "volume": 0.5,
        "pan": -0.4,
        "semitones": 12.0,
        "count": 3
    })));
    assert_eq!(parsed_fx, "dice fx vol 50 pan -40 pitch 200 loop 3");
    assert_eq!(
        crate::protocol::parse_sound_field(Some(&json!({ "name": "bg", "volume": 0.0 }))),
        "stop"
    );
    match parse_server_frame(r#"{"cmd":"webTip","message":"hello"}"#) {
        ServerEvent::WebTip { message } => assert_eq!(message, "hello"),
        other => panic!("unexpected: {other:?}"),
    }

    // Defaults honor user preferences: connecting/connected OFF, single-speech auto, main menu on login
    let cfg = Config::default();
    assert!(!cfg.audio.play_connecting_sound);
    assert!(!cfg.audio.play_connected_sound);
    assert!(cfg.audio.play_disconnect_sound);
    assert_eq!(cfg.speech.output_mode, "auto");
    assert!(!cfg.speech.speak_menus_via_prism);
    assert!(cfg.general.prefer_main_menu_on_login);

    // FUN_14000af10 speak_mode focus gating
    let mut ch = ChannelConfig::default();
    ch.speak_mode = 0;
    assert!(!HistoryManager::should_speak(&ch, true, false));
    assert!(!HistoryManager::should_speak(&ch, false, false));
    ch.speak_mode = 1; // active only
    assert!(HistoryManager::should_speak(&ch, true, false));
    assert!(!HistoryManager::should_speak(&ch, false, false));
    ch.speak_mode = 2; // inactive only
    assert!(!HistoryManager::should_speak(&ch, true, false));
    assert!(HistoryManager::should_speak(&ch, false, false));
    ch.speak_mode = 3; // always
    ch.no_arcade = true;
    assert!(HistoryManager::should_speak(&ch, true, false));
    assert!(!HistoryManager::should_speak(&ch, true, true));

    // Enhancement menus build cleanly with no leaked placeholders or tabs in spoken_label
    let tr = Translations::load(&assets_path(), "en");
    let devs = vec!["Default".to_string()];
    for id in [MENU_SPEECH, MENU_ENHANCEMENTS] {
        let model = build_local_menu_model(id, &cfg, &tr, &devs).expect("enhancement menu");
        assert_eq!(model.items.last().unwrap().value, "back");
        for it in &model.items {
            assert!(!it.label.contains("{}"));
            assert!(!it.spoken_label().contains('\t'));
        }
    }

    // History search + next unread view
    let mut hist = HistoryManager::from_config(&cfg);
    hist.push_message(3, "Alice says: hello world", false);
    hist.push_message(2, "Bob says: hi there", false);
    let hit = hist.find_in_active("alice", true, false).unwrap();
    assert_eq!(hit.0, 0);
    assert!(hit.1.display_text.contains("Alice"));
    assert_eq!(hist.next_unread_view(), Some(2));

    // Menu search + stack labels
    let m2800 = MenuModel::from_json(&json!({
        "id": 2800,
        "flags": 1,
        "items": [
            { "label": "Create a new table", "value": "create" },
            { "label": "Options", "value": "options" }
        ]
    }));
    assert_eq!(m2800.find_all_matching("table"), vec![0]);
    assert!(m2800.stack_label().contains("Main menu"));
    let m2808_lobby = MenuModel::from_json(&json!({
        "id": 2808,
        "flags": 3,
        "items": [{ "label": "Who is online?", "value": "+597" }]
    }));
    assert!(m2808_lobby.stack_label().contains("Playroom actions"));
    let m2808_table = MenuModel::from_json(&json!({
        "id": 2808,
        "flags": 3,
        "items": [{ "label": "Start the game", "value": "+10" }]
    }));
    assert!(m2808_table.stack_label().contains("Table menu"));

    // Non-conflicting enhancement accelerators (ALL Ctrl/Ctrl+Shift letter keys stay free for Playroom server:
    // Ctrl+F Friends, Ctrl+Shift+F Forum, Ctrl+R Reply, etc.!)
    let ctrl = Modifiers { ctrl: true, ..Default::default() };
    let alt = Modifiers { alt: true, ..Default::default() };
    let cs = Modifiers { ctrl: true, shift: true, ..Default::default() };
    let als = Modifiers { alt: true, shift: true, ..Default::default() };
    assert_eq!(match_accelerator(LogicalKey::Char('f'), ctrl), None);
    assert_eq!(match_accelerator(LogicalKey::Char('f'), cs), None);
    assert_eq!(match_accelerator(LogicalKey::Char('r'), ctrl), None);
    assert_eq!(match_accelerator(LogicalKey::Char('r'), cs), None);
    assert_eq!(match_accelerator(LogicalKey::Char('c'), cs), None);
    assert_eq!(match_accelerator(LogicalKey::Char('f'), als), Some(AccelAction::SearchPane));
    assert_eq!(match_accelerator(LogicalKey::Char('u'), alt), Some(AccelAction::NextUnreadView));
    assert_eq!(match_accelerator(LogicalKey::Char('c'), als), Some(AccelAction::CopyActiveView));
    assert_eq!(match_accelerator(LogicalKey::Char('r'), als), Some(AccelAction::Reconnect));
    assert_eq!(match_accelerator(LogicalKey::Char('m'), als), Some(AccelAction::SwitchMenuStack));
    assert_eq!(match_accelerator(LogicalKey::Char('o'), cs), None);

    // Exact FUN_14005f0b0 text-pane forwarding (Chat & History)
    let shift = Modifiers { shift: true, ..Default::default() };
    assert!(should_forward_text_key(LogicalKey::Char('f'), ctrl));
    assert!(should_forward_text_key(LogicalKey::Char('f'), cs));
    assert!(should_forward_text_key(LogicalKey::Char('r'), ctrl));
    assert!(should_forward_text_key(LogicalKey::Char('u'), ctrl));
    assert!(should_forward_text_key(LogicalKey::F(1), Modifiers::default()));
    assert!(should_forward_text_key(LogicalKey::F(4), shift));
    assert!(should_forward_text_key(LogicalKey::F(10), shift));
    assert!(should_forward_text_key(LogicalKey::Char('d'), alt));
    assert!(!should_forward_text_key(LogicalKey::Char('c'), ctrl));
    assert!(!should_forward_text_key(LogicalKey::Char('v'), ctrl));
    assert!(!should_forward_text_key(LogicalKey::Char('c'), alt));
    assert!(!should_forward_text_key(LogicalKey::Char('h'), alt));
    assert!(!should_forward_text_key(LogicalKey::Char('m'), alt));
    assert!(!should_forward_text_key(LogicalKey::F(4), alt));
    assert!(!should_forward_text_key(LogicalKey::F(6), Modifiers::default()));
    assert!(!should_forward_text_key(LogicalKey::Char('a'), Modifiers::default()));

    // Exact FUN_140061310 chat recall selection
    assert_eq!(chat_recall_selection("#alice hello there"), (7, 18));
    assert_eq!(chat_recall_selection("/join lobby"), (6, 11));
    assert_eq!(chat_recall_selection("@bob hi"), (5, 7));
    assert_eq!(chat_recall_selection("regular message"), (-1, -1));
    assert_eq!(chat_recall_selection("#nospace"), (-1, -1));

    // Exact original Windows QCGC window title server key mapping (`02_app_actions_localmenu.c:3727..3759`)
    assert_eq!(crate::ui::AppState::server_title_key("game.qcsalon.net:1443"), "servernamessl");
    assert_eq!(crate::ui::AppState::server_title_key("play.qcsalon.net:443"), "servernamealtssl");
    assert_eq!(crate::ui::AppState::server_title_key("game.qcsalon.net:1321"), "servername");
    assert_eq!(crate::ui::AppState::server_title_key("play.qcsalon.net:80"), "servernamealt");
    assert_eq!(crate::ui::AppState::server_title_key("127.0.0.1:1321"), "servernamelocal");
    assert_eq!(tr.fmt_plain("winTitle1", &[crate::protocol::CLIENT_VERSION]), "QuentinC Gameroom 2025.9.16");
    assert_eq!(tr.fmt_plain("winTitle2", &[&tr.get_plain("servernamessl"), "TestPlayer"]), "QuentinC Gameroom [TestPlayer]");
    assert_eq!(tr.fmt_plain("winTitle2", &[&tr.get_plain("servernamealtssl"), "TestPlayer"]), "QuentinC Gameroom, alternate connection [TestPlayer]");
}

#[test]
fn audit_security_parity_and_self_updater() {
    use crate::assets::sanitize_rel_path;
    use crate::config::ChannelConfig;
    use crate::i18n::amp_to_underscore;
    use crate::ui::dialogs::{dialog_should_use_prism, is_safe_browser_url};
    use crate::ui::local_menus::{MENU_CHANNEL_BASE, build_local_menu_model};
    use crate::updater::{is_newer_version, parse_sha256sums};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    // Path traversal sanitization
    assert_eq!(sanitize_rel_path("games/test.lua").as_deref(), Some("games/test.lua"));
    assert_eq!(sanitize_rel_path("../etc/passwd"), None);
    assert_eq!(sanitize_rel_path("/etc/passwd"), None);
    assert_eq!(sanitize_rel_path("foo\\..\\bar"), None);
    assert_eq!(sanitize_rel_path("C:/windows/win.ini"), None);
    assert_eq!(sanitize_rel_path("bad\0name"), None);

    // AI command injection guards
    assert!(games_ai::sanitize_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").is_ok());
    assert!(games_ai::sanitize_fen("8/8/8/8/8/8/8/8 w - - 0 1\nquit").is_err());
    assert_eq!(games_ai::sanitize_gtp_color("W").unwrap(), "white");
    assert!(games_ai::sanitize_gtp_color("white\nquit").is_err());
    assert_eq!(games_ai::sanitize_gtp_coord("D4").unwrap(), "d4");
    assert_eq!(games_ai::sanitize_gtp_coord("pass").unwrap(), "pass");
    assert!(games_ai::sanitize_gtp_coord("D4\nquit").is_err());

    // ampersand preservation before whitespace
    assert_eq!(amp_to_underscore("Interface & reading options"), "Interface & reading options");
    assert_eq!(amp_to_underscore("&Connect"), "_Connect");
    assert_eq!(amp_to_underscore("A && B"), "A & B");

    // Browser URL scheme allowlist & dialog double-speech guard
    assert!(is_safe_browser_url("https://qcsalon.net/"));
    assert!(is_safe_browser_url("http://example.com"));
    assert!(!is_safe_browser_url("file:///etc/passwd"));
    assert!(!is_safe_browser_url("javascript:alert(1)"));
    assert!(!dialog_should_use_prism(true, "auto"));
    assert!(!dialog_should_use_prism(true, "atspi"));
    assert!(!dialog_should_use_prism(false, "prism"));
    assert!(dialog_should_use_prism(true, "prism"));
    assert!(dialog_should_use_prism(true, "both"));

    // SoundSpec preserves URLs containing " fx " when not followed by an fx keyword
    let url_spec = SoundSpec::parse("https://example.com/audio fx mix.ogg");
    assert_eq!(url_spec.target, "https://example.com/audio fx mix.ogg");
    let url_fx = SoundSpec::parse("https://example.com/a.ogg fx vol 50");
    assert_eq!(url_fx.target, "https://example.com/a.ogg");
    assert!((url_fx.volume - 0.5).abs() < 0.01);

    // Channel sound focus gating matches speak_mode bitmask
    let mut ch = ChannelConfig::default();
    ch.sound = "chat".into();
    ch.sndplay_mode = 1;
    assert!(HistoryManager::should_play_sound(&ch, true, false));
    assert!(!HistoryManager::should_play_sound(&ch, false, false));
    ch.sndplay_mode = 2;
    assert!(!HistoryManager::should_play_sound(&ch, true, false));
    assert!(HistoryManager::should_play_sound(&ch, false, false));
    ch.sndplay_mode = 3;
    ch.no_arcade = true;
    assert!(!HistoryManager::should_play_sound(&ch, true, true));

    // local_menus speak_mode labels match runtime polarity (0=Never, 1=Active only, 2=Inactive only, 3=Always)
    let mut cfg = Config::default();
    cfg.active_interface_mut().channels[0].speak_mode = 1;
    cfg.active_interface_mut().channels[0].sndplay_mode = 2;
    let tr = Translations::load(&assets_path(), "en");
    let m = build_local_menu_model(MENU_CHANNEL_BASE, &cfg, &tr, &["Default".into()]).unwrap();
    assert!(m.items[0].label.ends_with("Active only"), "got {:?}", m.items[0].label);
    assert!(m.items[1].label.ends_with("Inactive only"), "got {:?}", m.items[1].label);

    // Lua sandbox blocks io/debug/dofile/loadfile/package.loadlib/os.execute & stop hook aborts infinite loop
    let lua = mlua::Lua::new();
    crate::lua_engine::sandbox_lua(&lua).unwrap();
    let blocked: bool = lua
        .load("return io == nil and debug == nil and dofile == nil and loadfile == nil and package.loadlib == nil and os.execute == nil and os.remove == nil and type(os.time) == 'function'")
        .eval()
        .unwrap();
    assert!(blocked, "Lua sandbox leaked unsafe globals");
    let bc_rejected: bool = lua
        .load("local f = load('\\x1bLua'); return f == nil")
        .eval()
        .unwrap();
    assert!(bc_rejected, "Lua sandbox must reject bytecode chunks");

    let stop_flag = Arc::new(AtomicBool::new(true));
    crate::lua_engine::install_stop_hook(&lua, stop_flag).unwrap();
    let err = lua.load("local i=0; while true do i=i+1 end").exec().unwrap_err();
    assert!(err.to_string().contains("__qcgc_stop__"), "unexpected err: {err}");

    // Self-updater semver ordering & SHA256SUMS parsing
    assert!(is_newer_version("0.1.0-alpha.1", "v0.1.0-alpha.2"));
    assert!(is_newer_version("v0.1.0-alpha.2", "v0.1.0-beta.1"));
    assert!(is_newer_version("v0.1.0-beta.1", "v0.1.0"));
    assert!(is_newer_version("0.1.0", "0.1.1"));
    assert!(!is_newer_version("0.1.0-alpha.2", "v0.1.0-alpha.2"));
    assert!(!is_newer_version("0.1.0", "v0.1.0-alpha.9"));
    let fake_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let sums = format!(
        "{fake_hash}  qcgc-linux-v0.1.0-alpha.2-linux-x86_64.tar.gz\n{fake_hash}  qcgc-linux_0.1.0~alpha.2-1_amd64.deb\n"
    );
    assert_eq!(
        parse_sha256sums(&sums, "qcgc-linux-v0.1.0-alpha.2-linux-x86_64.tar.gz").as_deref(),
        Some(fake_hash)
    );
    // GitHub Releases sanitizes '~' -> '.' in uploaded .deb names.
    assert_eq!(
        parse_sha256sums(&sums, "qcgc-linux_0.1.0.alpha.2-1_amd64.deb").as_deref(),
        Some(fake_hash)
    );
    assert_eq!(parse_sha256sums(&sums, "other.tar.gz"), None);

    // Config save_to uses 0o600 permissions on Unix
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let tmp = std::env::temp_dir().join(format!("qcgc-perm-test-{}.json", std::process::id()));
        cfg.save_to(&tmp).unwrap();
        let mode = std::fs::metadata(&tmp).unwrap().permissions().mode() & 0o777;
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(mode, 0o600, "config file must be mode 0600");
    }
}

#[test]
#[ignore = "requires network"]
fn live_auth_tls_handshake_reaches_server() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let tls_cfg = crate::protocol::build_rustls_config();
        let http = reqwest::Client::builder()
            .use_preconfigured_tls((*tls_cfg).clone())
            .build()
            .unwrap();
        let resp = http
            .post("https://qcsalon.net/en/auth")
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(reqwest::header::USER_AGENT, "QCSalon/QCGCWX30")
            .body("login=dummy_check_nonexistent&password=x&lang=en&mac=&srn=None&srv=0&hds=0&osu=Linux&bit=64")
            .send()
            .await
            .expect("TLS handshake and HTTP POST to qcsalon.net/en/auth must succeed");
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap();
        println!("LIVE AUTH STATUS={status} BODY={body}");
        assert_eq!(status, 484, "expected 484 Invalid credentials for dummy user");
        assert!(body.contains("incorrect"), "expected clean server rejection message");
    });
}
