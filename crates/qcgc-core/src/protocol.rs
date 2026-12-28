//! Complete QCGC network protocol implementation reverse-engineered from `qcgc.exe` (v2025.9.16).
//!
//! - Server list: `GET http://qcsalon.org/serverlist.php` (whitespace lines: `name host port flags delay`)
//! - Fallback servers: `game.qcsalon.net:1443` (SSL), `play.qcsalon.net:443` (SSL),
//!   `game.qcsalon.net:1321` (plain), `play.qcsalon.net:80` (plain), `game6.qcsalon.net:1443/1321`
//! - Auth token: `POST https://qcsalon.net/{lang}/auth`
//!   (`login=...&password=...&lang=...&mac=...&srn=...&srv=...&hds=...&osu=...&bit=64`)
//! - WebSocket: `GET /play?<TOKEN>` with `Sec-WebSocket-Version: 13` (SNI `game.qcsalon.net` / `play.qcsalon.net`)
//! - Full JSON + legacy text command decoder & client->server JSON encoder.

use base64::Engine as _;
use chrono::Local;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::io::Write as _;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{Connector, client_async_tls_with_config};

static DEBUG_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// Append a timestamped diagnostic line to `~/.local/share/qcgc-linux/debug.log`.
/// Callers must NEVER pass passwords or raw auth tokens to this function.
pub fn debug_log(msg: &str) {
    let lock = DEBUG_LOG_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_guard) = lock.lock() else {
        return;
    };
    let dir = crate::config::Config::data_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("debug.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let _ = std::fs::write(&path, "");
        }
    }
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

pub const CLIENT_VERSION: &str = "2025.9.16";
pub const SERVER_LIST_URL: &str = "http://qcsalon.org/serverlist.php";
pub const REGISTER_URL_FMT: &str = "https://qcsalon.net/{}/register";
pub const LOST_PASSWORD_URL_FMT: &str = "https://qcsalon.net/{}/lostpassword";
pub const STATUS_URL_FMT: &str = "http://qcsalon.org/{}/status";
#[allow(dead_code)]
pub const INET_CHECK_URL: &str = "http://qcsalon.org/";
pub const AUTODL_BASE_URL: &str = "https://qcsalon.net/autodl/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerEntry {
    pub name: String,
    pub host: String,
    pub sni_host: String,
    pub port: u16,
    pub secure: bool,
    pub delay_ms: u32,
}

impl ServerEntry {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self {
                name: "game.qcsalon.net-ssl".into(),
                host: "game.qcsalon.net".into(),
                sni_host: "game.qcsalon.net".into(),
                port: 1443,
                secure: true,
                delay_ms: 0,
            },
            Self {
                name: "alt.qcsalon.net-ssl".into(),
                host: "play.qcsalon.net".into(),
                sni_host: "play.qcsalon.net".into(),
                port: 443,
                secure: true,
                delay_ms: 0,
            },
            Self {
                name: "game.qcsalon.net-clear".into(),
                host: "game.qcsalon.net".into(),
                sni_host: "game.qcsalon.net".into(),
                port: 1321,
                secure: false,
                delay_ms: 500,
            },
            Self {
                name: "alt.qcsalon.net-clear".into(),
                host: "play.qcsalon.net".into(),
                sni_host: "play.qcsalon.net".into(),
                port: 80,
                secure: false,
                delay_ms: 500,
            },
            Self {
                name: "game6.qcsalon.net-ssl".into(),
                host: "game6.qcsalon.net".into(),
                sni_host: "game6.qcsalon.net".into(),
                port: 1443,
                secure: true,
                delay_ms: 0,
            },
            Self {
                name: "game6.qcsalon.net-clear".into(),
                host: "game6.qcsalon.net".into(),
                sni_host: "game6.qcsalon.net".into(),
                port: 1321,
                secure: false,
                delay_ms: 500,
            },
        ]
    }

    pub fn ws_url(&self, token: &str) -> String {
        let scheme = if self.secure { "wss" } else { "ws" };
        let host_fmt = if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("{scheme}://{host_fmt}:{}/play?{token}", self.port)
    }
}

/// Parse `http://qcsalon.org/serverlist.php` whitespace-separated lines:
/// `<name> <host_or_ip> <port> <flags_bitmask> <delay_ms>`
pub fn parse_server_list(body: &str) -> Vec<ServerEntry> {
    let mut out = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let name = cols[0].to_string();
        let host = cols[1].to_string();
        let Ok(port) = cols[2].parse::<u16>() else {
            continue;
        };
        let flags = if let Some(h) = cols[3].strip_prefix("0x").or_else(|| cols[3].strip_prefix("0X")) {
            u32::from_str_radix(h, 16).unwrap_or(0)
        } else {
            cols[3].parse::<u32>().unwrap_or(0)
        };
        let delay_ms = cols.get(4).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let secure = (flags & 1) != 0;

        // Derive valid TLS SNI hostname for *.qcsalon.net certs when serverlist supplies a raw IP.
        let sni_host = if host.parse::<std::net::IpAddr>().is_ok() {
            if name.starts_with("alt.") {
                "play.qcsalon.net".to_string()
            } else {
                name.trim_end_matches("-ssl")
                    .trim_end_matches("-clear")
                    .to_string()
            }
        } else {
            host.clone()
        };

        out.push(ServerEntry {
            name,
            host,
            sni_host,
            port,
            secure,
            delay_ms,
        });
    }
    out
}

/// Extract JWT `"exp": <unix>` timestamp (matches `0x48488` in `qcgc.exe`).
pub fn extract_token_expiry(token: &str) -> u64 {
    let fallback = unix_now() + 3600;
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() >= 2 {
        let b64 = parts[1].replace('-', "+").replace('_', "/");
        let pad = (4 - (b64.len() % 4)) % 4;
        let padded = format!("{b64}{}", "=".repeat(pad));
        if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(padded) {
            if let Ok(v) = serde_json::from_slice::<Value>(&decoded) {
                if let Some(exp) = v.get("exp").and_then(|x| x.as_u64()) {
                    return exp;
                }
            }
        }
    }
    if let Some(pos) = token.find("\"exp\":") {
        let rest = token[pos + 6..].trim_start();
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(exp) = digits.parse::<u64>() {
            return exp;
        }
    }
    fallback
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct LoginCredentials {
    pub username: String,
    pub password: String,
    pub lang: String,
    pub secure_only: bool,
    pub cached_token: Option<(String, u64)>,
    pub screen_reader_name: String,
    pub screen_reader_version: String,
}

/// All events delivered from the server (or connection supervisor) to the UI.
#[derive(Debug, Clone)]
pub enum ServerEvent {
    Connecting {
        server: String,
    },
    TokenFetched {
        username: String,
        token: String,
        expires: u64,
    },
    Connected {
        server: String,
    },
    Disconnected {
        reason: String,
    },
    LoginRefused {
        message: String,
    },
    ConnectError {
        message: String,
    },
    Say {
        text: String,
        channel: i32,
        interrupt: bool,
    },
    PlaySound {
        sound: String,
        channel: i32,
    },
    WebTip {
        message: String,
    },
    ShowMenu(Value),
    UpdateMenu(Value),
    UpdateMenuItem {
        id: i32,
        index: usize,
        item: Value,
    },
    DeleteMenuItem {
        id: i32,
        index: usize,
    },
    MoveToMenuItem {
        id: i32,
        pos: i32,
    },
    CloseMenu {
        id: i32,
    },
    Prompt(Value),
    PromptNumber(Value),
    MessageBox(Value),
    RequestAttention {
        count: i32,
    },
    OpenBrowser {
        url: String,
        internal: bool,
    },
    OpenBrowserHtml {
        html: String,
        id: i32,
    },
    LocalCommand {
        id: i32,
    },
    OpenLocalMenu {
        id: i32,
    },
    ClientPrivateData {
        data: String,
    },
    BinaryData(Vec<u8>),
    ArcadeGamePassword {
        password: String,
    },
    RunArcadeGame {
        name: String,
        mode: String,
    },
    KillArcadeGame,
    RequestSoundState {
        name: String,
        id: i32,
    },
    ChatFieldAction {
        text: String,
        flags: i32,
    },
    Download {
        file: String,
        hash: String,
        time: u64,
        id: i32,
    },
    RequestFileInfo {
        file: String,
        id: i32,
    },
    PlayConnect4 {
        data: String,
    },
    PlayReversi {
        data: String,
    },
    PlayChess {
        data: String,
    },
    PlayGo {
        data: String,
    },
    ChangeLanguage {
        language: String,
    },
    ProposeUpdate {
        mandatory: bool,
        id: i32,
    },
    RunUpdater {
        name: String,
    },
    FocusChat {
        flags: i32,
    },
    Inbox {
        kind: String,
        payload: String,
    },
    Quit,
    RawUnknown(String),
}

/// Outgoing messages sent from the UI/game engines to the server.
#[derive(Debug, Clone)]
pub enum ClientMsg {
    Chat(String),
    Key(i32),
    MenuSelect {
        id: i32,
        index: Option<i32>,
        value: Option<String>,
    },
    KeyInMenu {
        id: i32,
        index: i32,
        key: i32,
        value: String,
    },
    #[allow(dead_code)]
    MenuDragDrop {
        src_id: i32,
        src_index: i32,
        src_value: String,
        dst_id: i32,
        dst_index: i32,
        dst_value: String,
    },
    PromptResponse {
        id: i32,
        value: String,
    },
    PromptResponseInt {
        id: i32,
        value: i64,
    },
    PromptNumberResponse {
        id: i32,
        value: i64,
    },
    MessageBoxResponse {
        id: i32,
        result: i32,
    },
    HistoryLineAction {
        data: String,
    },
    HistoryReport {
        text: String,
    },
    RawJson(Value),
    #[allow(dead_code)]
    RawText(String),
    Binary(Vec<u8>),
    Quit,
}

impl ClientMsg {
    pub fn to_wire(&self) -> String {
        match self {
            Self::Chat(msg) => json!({ "cmd": "chat", "msg": msg }).to_string(),
            Self::Key(code) => json!({ "cmd": "key", "key": code }).to_string(),
            Self::MenuSelect { id, index, value } => match index {
                Some(i) if *i >= 0 => {
                    let mut obj = json!({ "cmd": "menuSelect", "id": id, "index": i });
                    if let Some(v) = value {
                        obj["value"] = json!(v);
                    }
                    obj.to_string()
                }
                _ => json!({ "cmd": "menuSelect", "id": id, "index": -1, "value": -1 }).to_string(),
            },
            Self::KeyInMenu {
                id,
                index,
                key,
                value,
            } => json!({
                "cmd": "keyInMenu",
                "id": id,
                "index": index,
                "key": key,
                "value": value,
            })
            .to_string(),
            Self::MenuDragDrop {
                src_id,
                src_index,
                src_value,
                dst_id,
                dst_index,
                dst_value,
            } => json!({
                "cmd": "menuDragDrop",
                "srcId": src_id,
                "srcIndex": src_index,
                "srcValue": src_value,
                "dstId": dst_id,
                "dstIndex": dst_index,
                "dstValue": dst_value,
            })
            .to_string(),
            Self::PromptResponse { id, value } => {
                let val = if value.len() > 0xffff {
                    let mut end = 0xffff;
                    while end > 0 && !value.is_char_boundary(end) {
                        end -= 1;
                    }
                    &value[..end]
                } else {
                    value.as_str()
                };
                json!({ "cmd": "promptResponse", "id": id, "value": val }).to_string()
            }
            Self::PromptResponseInt { id, value } => {
                json!({ "cmd": "promptResponse", "id": id, "value": value }).to_string()
            }
            Self::PromptNumberResponse { id, value } => {
                json!({ "cmd": "promptNumberResponse", "id": id, "value": value }).to_string()
            }
            Self::MessageBoxResponse { id, result } => {
                json!({ "cmd": "messageBoxResponse", "id": id, "result": result }).to_string()
            }
            Self::HistoryLineAction { data } => {
                json!({ "cmd": "historyLineAction", "data": data }).to_string()
            }
            Self::HistoryReport { text } => {
                json!({ "cmd": "HistoryReport", "text": text }).to_string()
            }
            Self::RawJson(v) => v.to_string(),
            Self::RawText(s) => s.clone(),
            Self::Binary(_) => String::new(),
            Self::Quit => json!({ "cmd": "quit" }).to_string(),
        }
    }
}

/// Decode `playSound`'s `"sound"` field (plain string OR Ghidra `FUN_140082cf0` JSON object
/// `{name, volume, pan, pitch, semitones, speed, delay, count, position, effects}`).
pub fn parse_sound_field(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    let Some(obj) = v.as_object() else {
        return String::new();
    };
    let name = obj
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .trim();
    if name.is_empty() {
        return String::new();
    }
    let vol = obj.get("volume").and_then(|x| x.as_f64()).unwrap_or(1.0);
    if vol <= 0.0 {
        return "stop".to_string();
    }
    let mut fx = Vec::new();
    if (vol - 1.0).abs() > 0.001 {
        fx.push(format!("vol {}", (vol * 100.0).clamp(0.0, 250.0).round() as i32));
    }
    if let Some(pan) = obj.get("pan").and_then(|x| x.as_f64()) {
        if (-1.0..=1.0).contains(&pan) && pan.abs() > 0.001 {
            fx.push(format!("pan {}", (pan * 100.0).round() as i32));
        }
    }
    if let Some(speed) = obj.get("speed").and_then(|x| x.as_f64()) {
        if speed > 0.0 && (speed - 1.0).abs() > 0.001 {
            fx.push(format!("speed {}", (speed * 100.0).clamp(10.0, 400.0).round() as i32));
        }
    } else if let Some(semi) = obj.get("semitones").and_then(|x| x.as_f64()) {
        if (-60.0..=60.0).contains(&semi) && semi.abs() > 0.001 {
            let ratio = 2.0_f64.powf(semi / 12.0);
            fx.push(format!("pitch {}", (ratio * 100.0).clamp(10.0, 400.0).round() as i32));
        }
    } else if let Some(pitch) = obj.get("pitch").and_then(|x| x.as_f64()) {
        if (-60.0..=60.0).contains(&pitch) && pitch.abs() > 0.001 {
            let ratio = 2.0_f64.powf(pitch / 12.0);
            fx.push(format!("pitch {}", (ratio * 100.0).clamp(10.0, 400.0).round() as i32));
        }
    }
    if let Some(pos) = obj.get("position").and_then(|x| x.as_f64()) {
        if pos > 0.0 {
            fx.push(format!("pos {}", (pos * 1000.0).round() as i64));
        }
    }
    if let Some(cnt) = obj.get("count").and_then(|x| x.as_i64()) {
        if cnt > 1 {
            fx.push(format!("loop {cnt}"));
        }
    }
    if fx.is_empty() {
        name.to_string()
    } else {
        format!("{name} fx {}", fx.join(" "))
    }
}

/// Parse an incoming WebSocket text frame (JSON or legacy space-delimited line command).
pub fn parse_server_frame(raw: &str) -> ServerEvent {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            return parse_json_command(&v, raw);
        }
    }
    parse_legacy_command(trimmed)
}

fn parse_json_command(v: &Value, raw: &str) -> ServerEvent {
    let cmd = v
        .get("cmd")
        .and_then(|x| x.as_str())
        .unwrap_or("none");
    let get_str = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let get_i32 = |k: &str| v.get(k).and_then(|x| x.as_i64()).unwrap_or(0) as i32;
    let get_u64 = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let get_bool = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);

    match cmd {
        "ping" => ServerEvent::RawUnknown("__ping__".into()),
        "ok" | "connected" => ServerEvent::RawUnknown("__ok__".into()),
        "fail" => ServerEvent::LoginRefused {
            message: get_str("message"),
        },
        "say" => ServerEvent::Say {
            text: get_str("text"),
            channel: get_i32("channel"),
            interrupt: get_bool("interrupt"),
        },
        "playSound" => ServerEvent::PlaySound {
            sound: parse_sound_field(v.get("sound")),
            channel: v.get("channel").and_then(|x| x.as_i64()).unwrap_or(1) as i32,
        },
        "webTip" => ServerEvent::WebTip {
            message: get_str("message"),
        },
        "showMenu" => ServerEvent::ShowMenu(v.clone()),
        "updateMenu" => ServerEvent::UpdateMenu(v.clone()),
        "updateMenuItem" => ServerEvent::UpdateMenuItem {
            id: get_i32("id"),
            index: get_i32("index").max(0) as usize,
            item: v.get("item").cloned().unwrap_or_else(|| v.clone()),
        },
        "deleteMenuItem" => ServerEvent::DeleteMenuItem {
            id: get_i32("id"),
            index: v.get("index").and_then(|x| x.as_i64()).unwrap_or(-1).max(0) as usize,
        },
        "moveToMenuItem" => ServerEvent::MoveToMenuItem {
            id: get_i32("id"),
            pos: v.get("pos").and_then(|x| x.as_i64()).unwrap_or(-1) as i32,
        },
        "closeMenu" => {
            let raw_id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(-1_000_000_000) as i32;
            ServerEvent::CloseMenu {
                id: if raw_id == 0 { -1_000_000_000 } else { raw_id },
            }
        }
        "prompt" => ServerEvent::Prompt(v.clone()),
        "promptNumber" => ServerEvent::PromptNumber(v.clone()),
        "messageBox" => ServerEvent::MessageBox(v.clone()),
        "requestAttention" => ServerEvent::RequestAttention {
            count: v.get("count").and_then(|x| x.as_i64()).unwrap_or(3) as i32,
        },
        "openBrowser" => ServerEvent::OpenBrowser {
            url: get_str("url"),
            internal: get_bool("internal"),
        },
        "openBrowserHTML" => ServerEvent::OpenBrowserHtml {
            html: get_str("html"),
            id: get_i32("id"),
        },
        "localCommand" => ServerEvent::LocalCommand {
            id: get_i32("id"),
        },
        "openLocalMenu" => ServerEvent::OpenLocalMenu { id: get_i32("id") },
        "clientPrivateData" => ServerEvent::ClientPrivateData {
            data: get_str("data"),
        },
        "arcadeGamePassword" => ServerEvent::ArcadeGamePassword {
            password: get_str("password"),
        },
        "runArcadeGame" => ServerEvent::RunArcadeGame {
            name: get_str("name"),
            mode: get_str("mode"),
        },
        "killArcadeGame" => ServerEvent::KillArcadeGame,
        "requestSoundState" => ServerEvent::RequestSoundState {
            name: get_str("name"),
            id: get_i32("id"),
        },
        "chatFieldAction" => ServerEvent::ChatFieldAction {
            text: get_str("text"),
            flags: get_i32("flags"),
        },
        "download" => ServerEvent::Download {
            file: get_str("file"),
            hash: get_str("hash"),
            time: get_u64("time"),
            id: get_i32("id"),
        },
        "requestFileInfo" => ServerEvent::RequestFileInfo {
            file: get_str("file"),
            id: get_i32("id"),
        },
        "playConnect4" => ServerEvent::PlayConnect4 {
            data: get_str("data"),
        },
        "playReversi" => ServerEvent::PlayReversi {
            data: get_str("data"),
        },
        "playChess" => ServerEvent::PlayChess {
            data: get_str("data"),
        },
        "playGo" => ServerEvent::PlayGo {
            data: get_str("data"),
        },
        "changeLanguage" => ServerEvent::ChangeLanguage {
            language: get_str("language"),
        },
        "proposeUpdate" => ServerEvent::ProposeUpdate {
            mandatory: get_bool("mandatory"),
            id: get_i32("id"),
        },
        "runUpdater" => ServerEvent::RunUpdater {
            name: get_str("name"),
        },
        "quit" => ServerEvent::Quit,
        _ => ServerEvent::RawUnknown(raw.to_string()),
    }
}

fn parse_legacy_command(line: &str) -> ServerEvent {
    if line == "ping" {
        return ServerEvent::RawUnknown("__ping_legacy__".into());
    }
    if line == "quit" {
        return ServerEvent::Quit;
    }
    if line == "flsh" {
        return ServerEvent::RequestAttention { count: 3 };
    }
    if line == "mcla" {
        return ServerEvent::CloseMenu { id: -1_000_000_000 };
    }
    if line == "killscript" {
        return ServerEvent::KillArcadeGame;
    }
    if let Some(rest) = line.strip_prefix("sai ") {
        return ServerEvent::Say {
            text: rest.to_string(),
            channel: 0,
            interrupt: true,
        };
    }
    if let Some(rest) = line.strip_prefix("say ") {
        return ServerEvent::Say {
            text: rest.to_string(),
            channel: 0,
            interrupt: false,
        };
    }
    if let Some(rest) = line.strip_prefix("sndl ") {
        return ServerEvent::PlaySound {
            sound: rest.to_string(),
            channel: 1,
        };
    }
    if let Some(rest) = line.strip_prefix("menu ") {
        let model = crate::menu_model::MenuModel::from_legacy(rest);
        return ServerEvent::ShowMenu(serde_json::to_value(model).unwrap_or(Value::Null));
    }
    if let Some(rest) = line.strip_prefix("mupd ") {
        let model = crate::menu_model::MenuModel::from_legacy(rest);
        return ServerEvent::UpdateMenu(serde_json::to_value(model).unwrap_or(Value::Null));
    }
    if let Some(rest) = line.strip_prefix("mcls ") {
        let raw_id = rest.trim().parse().unwrap_or(-1_000_000_000);
        return ServerEvent::CloseMenu {
            id: if raw_id == 0 { -1_000_000_000 } else { raw_id },
        };
    }
    if let Some(rest) = line.strip_prefix("mmve ") {
        let mut p = rest.split_whitespace();
        let id = p.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let pos = p.next().and_then(|s| s.parse().ok()).unwrap_or(-1);
        return ServerEvent::MoveToMenuItem { id, pos };
    }
    if let Some(rest) = line.strip_prefix("focuschat ") {
        return ServerEvent::FocusChat {
            flags: rest.trim().parse().unwrap_or(0),
        };
    }
    if let Some(rest) = line.strip_prefix("webu ") {
        return ServerEvent::OpenBrowser {
            url: rest.trim().to_string(),
            internal: false,
        };
    }
    if let Some(rest) = line.strip_prefix("webi ") {
        return ServerEvent::OpenBrowser {
            url: rest.trim().to_string(),
            internal: true,
        };
    }
    if let Some(rest) = line.strip_prefix("lcmd ") {
        return ServerEvent::LocalCommand {
            id: rest.trim().parse().unwrap_or(0),
        };
    }
    if let Some(rest) = line.strip_prefix("lmnu ") {
        return ServerEvent::OpenLocalMenu {
            id: rest.trim().parse().unwrap_or(0),
        };
    }
    if let Some(rest) = line.strip_prefix("clng ") {
        return ServerEvent::ChangeLanguage {
            language: rest.trim().to_string(),
        };
    }
    if let Some(rest) = line.strip_prefix("cn4m ") {
        return ServerEvent::PlayConnect4 {
            data: rest.to_string(),
        };
    }
    if let Some(rest) = line.strip_prefix("rv1m ") {
        return ServerEvent::PlayReversi {
            data: rest.to_string(),
        };
    }
    if let Some(rest) = line.strip_prefix("chess ") {
        return ServerEvent::PlayChess {
            data: rest.to_string(),
        };
    }
    if let Some(rest) = line.strip_prefix("go1m ") {
        return ServerEvent::PlayGo {
            data: rest.to_string(),
        };
    }
    for prefix in ["inbx ", "inbm ", "inbp ", "inbn "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return ServerEvent::Inbox {
                kind: prefix.trim().to_string(),
                payload: rest.to_string(),
            };
        }
    }
    if let Some(rest) = line.strip_prefix("msgb ").or_else(|| line.strip_prefix("msbm ")) {
        let mut p = rest.splitn(3, '\x7f');
        let id = p.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let title = p.next().unwrap_or("QuentinC Gameroom");
        let message = p.next().unwrap_or(rest);
        return ServerEvent::MessageBox(json!({
            "id": id,
            "title": title,
            "message": message,
            "flags": 0
        }));
    }
    if let Some(rest) = line.strip_prefix("soundstate ") {
        return ServerEvent::RequestSoundState {
            name: rest.trim().to_string(),
            id: 0,
        };
    }
    if let Some(rest) = line.strip_prefix("script ") {
        return ServerEvent::RunArcadeGame {
            name: rest.trim().to_string(),
            mode: String::new(),
        };
    }
    ServerEvent::RawUnknown(line.to_string())
}

/// Handle controlling the background Tokio network task.
pub struct ConnectionHandle {
    out_tx: UnboundedSender<ClientMsg>,
    shutdown_tx: tokio::sync::oneshot::Sender<()>,
}

impl ConnectionHandle {
    pub fn start(
        creds: LoginCredentials,
        event_tx: UnboundedSender<ServerEvent>,
    ) -> Self {
        let (out_tx, out_rx) = mpsc::unbounded_channel::<ClientMsg>();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

        std::thread::Builder::new()
            .name("qcgc-net".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("tokio net runtime");
                rt.block_on(run_connection(creds, out_rx, event_tx, shutdown_rx));
            })
            .expect("spawn net thread");

        Self {
            out_tx,
            shutdown_tx,
        }
    }

    pub fn send(&self, msg: ClientMsg) {
        let _ = self.out_tx.send(msg);
    }

    pub fn disconnect(self) {
        let _ = self.out_tx.send(ClientMsg::Quit);
        let _ = self.shutdown_tx.send(());
    }
}

async fn fetch_server_list(client: &reqwest::Client, secure_only: bool) -> Vec<ServerEntry> {
    let mut servers = match client
        .get(SERVER_LIST_URL)
        .timeout(Duration::from_secs(4))
        .send()
        .await
    {
        Ok(resp) => match resp.text().await {
            Ok(txt) => parse_server_list(&txt),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    };

    if servers.is_empty() {
        servers = ServerEntry::defaults();
    } else {
        for def in ServerEntry::defaults() {
            if !servers
                .iter()
                .any(|s| s.host == def.host && s.port == def.port && s.secure == def.secure)
            {
                servers.push(def);
            }
        }
    }

    if secure_only {
        servers.retain(|s| s.secure);
    }
    servers
}

async fn fetch_auth_token(
    client: &reqwest::Client,
    creds: &LoginCredentials,
) -> anyhow::Result<(String, u64)> {
    let now = unix_now();
    if let Some((tok, exp)) = &creds.cached_token {
        if !tok.is_empty() && *exp > now + 60 {
            let msg = format!(
                "Using cached token for {} (expires in {}s)",
                creds.username,
                exp - now
            );
            log::info!("{msg}");
            debug_log(&msg);
            return Ok((tok.clone(), *exp));
        }
    }

    let url = format!("https://qcsalon.net/{}/auth", creds.lang);
    let osu = read_os_string();
    let hds = read_machine_id_hash();
    let body = format!(
        "login={}&password={}&lang={}&mac=0&srn={}&srv={}&hds={}&osu={}&bit=64",
        urlencoding::encode(&creds.username),
        urlencoding::encode(&creds.password),
        urlencoding::encode(&creds.lang),
        urlencoding::encode(&creds.screen_reader_name),
        urlencoding::encode(&creds.screen_reader_version),
        urlencoding::encode(&hds),
        urlencoding::encode(&osu),
    );

    let msg = format!(
        "Fetching connection token for {} from {} (srn={})",
        creds.username, url, creds.screen_reader_name
    );
    log::info!("{msg}");
    debug_log(&msg);
    let resp = client
        .post(&url)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded; charset=utf-8",
        )
        .header(reqwest::header::USER_AGENT, "QCSalon/QCGCWX30")
        .body(body)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Auth request failed: {e:#}"))?;

    let status = resp.status();
    let text = resp.text().await?;
    let trimmed = text.trim();
    debug_log(&format!(
        "Auth response HTTP {} ({} bytes)",
        status.as_u16(),
        trimmed.len()
    ));
    if !status.is_success() || trimmed.is_empty() {
        if !trimmed.is_empty() && !trimmed.starts_with('<') {
            debug_log(&format!("Auth rejected: {trimmed}"));
            anyhow::bail!("{trimmed}");
        }
        anyhow::bail!("Auth failed (HTTP {status})");
    }

    // Response may be JSON `{"token":"...","expires":...}` or raw token string.
    if trimmed.starts_with('{') {
        let v: Value = serde_json::from_str(trimmed)?;
        if let Some(err) = v.get("error").and_then(|x| x.as_str()) {
            anyhow::bail!("{err}");
        }
        let tok = v
            .get("token")
            .and_then(|x| x.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing token in auth response"))?
            .to_string();
        let exp = v
            .get("expires")
            .and_then(|x| x.as_u64())
            .unwrap_or_else(|| extract_token_expiry(&tok));
        Ok((tok, exp))
    } else {
        let exp = extract_token_expiry(trimmed);
        Ok((trimmed.to_string(), exp))
    }
}

/// Parse PEM-encoded public intermediate certificates bundled from `game.qcsalon.net:1443`
/// (`Let's Encrypt YR1` and `ISRG Root YR`). `qcsalon.net:443` omits these intermediates on Apache,
/// which Windows SChannel resolves via AIA, while Linux `rustls`/`curl` reject with UnknownIssuer.
pub fn load_qcsalon_intermediates() -> Vec<rustls::pki_types::CertificateDer<'static>> {
    const PEM: &str = include_str!("../../../vendor/tls/qcsalon_intermediates.pem");
    let mut certs = Vec::new();
    let mut in_cert = false;
    let mut b64 = String::new();
    for line in PEM.lines() {
        let t = line.trim();
        if t == "-----BEGIN CERTIFICATE-----" {
            in_cert = true;
            b64.clear();
        } else if t == "-----END CERTIFICATE-----" {
            in_cert = false;
            if let Ok(der) = base64::engine::general_purpose::STANDARD.decode(&b64) {
                certs.push(rustls::pki_types::CertificateDer::from(der));
            }
        } else if in_cert {
            b64.push_str(t);
        }
    }
    certs
}

/// Strict `ServerCertVerifier` wrapper that falls back to public Let's Encrypt / ISRG intermediates
/// when the peer omits them (`UnknownIssuer`), while still enforcing full cryptographic verification
/// against `webpki_roots::TLS_SERVER_ROOTS`, hostname SAN, validity dates, and signatures.
#[derive(Debug)]
struct QcgcCertVerifier {
    inner: Arc<rustls::client::WebPkiServerVerifier>,
    extra_intermediates: Vec<rustls::pki_types::CertificateDer<'static>>,
}

impl rustls::client::danger::ServerCertVerifier for QcgcCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        intermediates: &[rustls::pki_types::CertificateDer<'_>],
        server_name: &rustls::pki_types::ServerName<'_>,
        ocsp_response: &[u8],
        now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        match self
            .inner
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
        {
            Ok(ok) => Ok(ok),
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer))
                if !self.extra_intermediates.is_empty() =>
            {
                let mut combined = Vec::with_capacity(
                    intermediates.len() + self.extra_intermediates.len(),
                );
                combined.extend_from_slice(intermediates);
                combined.extend_from_slice(&self.extra_intermediates);
                self.inner.verify_server_cert(
                    end_entity,
                    &combined,
                    server_name,
                    ocsp_response,
                    now,
                )
            }
            Err(e) => Err(e),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

pub fn build_rustls_config() -> Arc<rustls::ClientConfig> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let webpki_verifier =
        rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(root_store), provider.clone())
            .build()
            .expect("webpki verifier");
    let verifier = Arc::new(QcgcCertVerifier {
        inner: webpki_verifier,
        extra_intermediates: load_qcsalon_intermediates(),
    });
    let mut cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("rustls TLS protocol versions")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Arc::new(cfg)
}

async fn run_connection(
    creds: LoginCredentials,
    mut out_rx: UnboundedReceiver<ClientMsg>,
    event_tx: UnboundedSender<ServerEvent>,
    mut shutdown_rx: tokio::sync::oneshot::Receiver<()>,
) {
    let tls_cfg = build_rustls_config();
    let http = match reqwest::Client::builder()
        .use_preconfigured_tls((*tls_cfg).clone())
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = event_tx.send(ServerEvent::ConnectError {
                message: format!("{e:#}"),
            });
            return;
        }
    };

    let (token, expires) = match fetch_auth_token(&http, &creds).await {
        Ok(pair) => pair,
        Err(e) => {
            let _ = event_tx.send(ServerEvent::LoginRefused {
                message: e.to_string(),
            });
            return;
        }
    };

    let _ = event_tx.send(ServerEvent::TokenFetched {
        username: creds.username.clone(),
        token: token.clone(),
        expires,
    });

    let servers = fetch_server_list(&http, creds.secure_only).await;
    if servers.is_empty() {
        let _ = event_tx.send(ServerEvent::ConnectError {
            message: "No servers available.".into(),
        });
        return;
    }

    let mut connected_once = false;
    let mut attempt: u32 = 0;

    'outer: loop {
        for srv in &servers {
            if shutdown_rx.try_recv().is_ok() {
                break 'outer;
            }
            if srv.delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(srv.delay_ms as u64)).await;
            }
            let _ = event_tx.send(ServerEvent::Connecting {
                server: format!("{}:{}", srv.host, srv.port),
            });

            let ws_uri = if srv.secure {
                let host_fmt = if srv.sni_host.contains(':') && !srv.sni_host.starts_with('[') {
                    format!("[{}]", srv.sni_host)
                } else {
                    srv.sni_host.clone()
                };
                format!("wss://{host_fmt}:{}/play?{token}", srv.port)
            } else {
                srv.ws_url(&token)
            };
            let req = match tokio_tungstenite::tungstenite::http::Request::builder()
                .uri(&ws_uri)
                .header("Host", format!("{}:{}", srv.sni_host, srv.port))
                .header("Connection", "upgrade")
                .header("Upgrade", "websocket")
                .header("Sec-WebSocket-Version", "13")
                .header(
                    "Sec-WebSocket-Key",
                    tokio_tungstenite::tungstenite::handshake::client::generate_key(),
                )
                .header("User-Agent", "QCSalon/QCGCWX30")
                .body(())
            {
                Ok(r) => r,
                Err(e) => {
                    log::warn!("Request build error for {}: {e}", srv.name);
                    continue;
                }
            };

            let addr = format!("{}:{}", srv.host, srv.port);
            let tcp = match tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(&addr)).await {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    log::warn!("TCP connect {addr} failed: {e}");
                    continue;
                }
                Err(_) => {
                    log::warn!("TCP connect {addr} timed out");
                    continue;
                }
            };
            let _ = tcp.set_nodelay(true);

            let connector = if srv.secure {
                Connector::Rustls(tls_cfg.clone())
            } else {
                Connector::Plain
            };
            let ws_result = client_async_tls_with_config(req, tcp, None, Some(connector))
                .await
                .map(|(ws, _)| ws);

            let ws = match ws_result {
                Ok(ws) => ws,
                Err(e) => {
                    log::warn!("WebSocket handshake {addr} failed: {e}");
                    continue;
                }
            };

            let (mut write, mut read) = ws.split();
            let server_label = format!("{}:{}", srv.sni_host, srv.port);
            debug_log(&format!("WS upgrade 101 succeeded on {addr} (SNI {}); awaiting ok/fail", srv.sni_host));

            // Real qcsalon.net server can delay its initial {"cmd":"ok"} frame by ~20s.
            let mut login_ok = false;
            let mut deferred_event: Option<ServerEvent> = None;
            loop {
                let first = tokio::select! {
                    _ = &mut shutdown_rx => {
                        debug_log("Shutdown requested during login handshake");
                        let _ = write.send(Message::Text(ClientMsg::Quit.to_wire().into())).await;
                        let _ = write.close().await;
                        break 'outer;
                    }
                    msg = tokio::time::timeout(Duration::from_secs(45), read.next()) => msg,
                };
                match first {
                    Ok(Some(Ok(Message::Text(txt)))) => {
                        let ev = parse_server_frame(&txt);
                        let summary = summarize_frame(&txt);
                        debug_log(&format!("WS handshake <- {summary}"));
                        match &ev {
                            ServerEvent::RawUnknown(s) if s == "__ping__" => {
                                let _ = write.send(Message::Text(r#"{"cmd":"pong"}"#.into())).await;
                            }
                            ServerEvent::RawUnknown(s) if s == "__ping_legacy__" => {
                                let _ = write.send(Message::Text("pong".into())).await;
                            }
                            ServerEvent::RawUnknown(s) if s == "__ok__" => {
                                login_ok = true;
                                break;
                            }
                            ServerEvent::LoginRefused { message } => {
                                debug_log(&format!("WS login refused: {message}"));
                                let _ = event_tx.send(ev);
                                let _ = write.close().await;
                                break 'outer;
                            }
                            _ => {
                                login_ok = true;
                                deferred_event = Some(ev);
                                break;
                            }
                        }
                    }
                    Ok(Some(Ok(Message::Ping(payload)))) => {
                        let _ = write.send(Message::Pong(payload)).await;
                    }
                    Ok(Some(Ok(Message::Close(frame)))) => {
                        let desc = format_close_frame(frame.as_ref());
                        debug_log(&format!("WS closed during login handshake on {addr}: {desc}"));
                        break;
                    }
                    Ok(Some(Err(e))) => {
                        debug_log(&format!("WS error during login handshake on {addr}: {e}"));
                        break;
                    }
                    Ok(None) => {
                        debug_log(&format!("WS EOF during login handshake on {addr}"));
                        break;
                    }
                    Err(_) => {
                        debug_log(&format!("WS login handshake timed out on {addr}"));
                        break;
                    }
                    Ok(Some(Ok(Message::Binary(b)))) => {
                        debug_log(&format!("WS handshake <- binary {} bytes", b.len()));
                    }
                    _ => {}
                }
            }

            if !login_ok {
                continue;
            }

            let session_start = std::time::Instant::now();
            connected_once = true;
            debug_log(&format!("Login successful on {server_label}"));
            let _ = event_tx.send(ServerEvent::Connected {
                server: server_label,
            });
            if let Some(ev) = deferred_event.take() {
                let _ = event_tx.send(ev);
            }

            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        debug_log("Shutdown requested; sending quit");
                        let _ = write.send(Message::Text(ClientMsg::Quit.to_wire().into())).await;
                        let _ = write.close().await;
                        break 'outer;
                    }
                    outgoing = out_rx.recv() => {
                        match outgoing {
                            Some(ClientMsg::Binary(bytes)) => {
                                debug_log(&format!("WS -> binary {} bytes", bytes.len()));
                                if let Err(e) = write.send(Message::Binary(bytes.into())).await {
                                    let reason = format!("Send binary failed: {e}");
                                    debug_log(&reason);
                                    let _ = event_tx.send(ServerEvent::Disconnected { reason });
                                    break;
                                }
                            }
                            Some(msg) => {
                                let quit = matches!(msg, ClientMsg::Quit);
                                let wire = msg.to_wire();
                                debug_log(&format!("WS -> {}", summarize_frame(&wire)));
                                if let Err(e) = write.send(Message::Text(wire.into())).await {
                                    let reason = format!("Send failed: {e}");
                                    debug_log(&reason);
                                    let _ = event_tx.send(ServerEvent::Disconnected { reason });
                                    break;
                                }
                                if quit {
                                    let _ = write.close().await;
                                    break 'outer;
                                }
                            }
                            None => break 'outer,
                        }
                    }
                    incoming = read.next() => {
                        match incoming {
                            Some(Ok(Message::Text(txt))) => {
                                let ev = parse_server_frame(&txt);
                                let is_ping = matches!(&ev, ServerEvent::RawUnknown(s) if s == "__ping__" || s == "__ping_legacy__");
                                if !is_ping {
                                    debug_log(&format!("WS <- {}", summarize_frame(&txt)));
                                }
                                match &ev {
                                    ServerEvent::RawUnknown(s) if s == "__ping__" => {
                                        let _ = write.send(Message::Text(r#"{"cmd":"pong"}"#.into())).await;
                                    }
                                    ServerEvent::RawUnknown(s) if s == "__ping_legacy__" => {
                                        let _ = write.send(Message::Text("pong".into())).await;
                                    }
                                    ServerEvent::RawUnknown(s) if s == "__ok__" => {}
                                    ServerEvent::LoginRefused { .. } | ServerEvent::Quit => {
                                        let _ = event_tx.send(ev);
                                        break 'outer;
                                    }
                                    _ => {
                                        let _ = event_tx.send(ev);
                                    }
                                }
                            }
                            Some(Ok(Message::Binary(bytes))) => {
                                debug_log(&format!("WS <- binary {} bytes", bytes.len()));
                                let _ = event_tx.send(ServerEvent::BinaryData(bytes.to_vec()));
                            }
                            Some(Ok(Message::Ping(payload))) => {
                                let _ = write.send(Message::Pong(payload)).await;
                            }
                            Some(Ok(Message::Close(frame))) => {
                                let reason = format_close_frame(frame.as_ref());
                                debug_log(&format!("WS closed on {addr}: {reason}"));
                                let _ = event_tx.send(ServerEvent::Disconnected { reason });
                                break;
                            }
                            None => {
                                debug_log(&format!("WS EOF on {addr}"));
                                let _ = event_tx.send(ServerEvent::Disconnected {
                                    reason: "Connection closed by server".into(),
                                });
                                break;
                            }
                            Some(Err(e)) => {
                                let reason = e.to_string();
                                debug_log(&format!("WS error on {addr}: {reason}"));
                                let _ = event_tx.send(ServerEvent::Disconnected { reason });
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
            if session_start.elapsed() >= Duration::from_secs(10) {
                attempt = 0;
            }
        }

        if !connected_once && attempt == 0 {
            debug_log("Unable to connect to any server on initial attempt");
            let _ = event_tx.send(ServerEvent::ConnectError {
                message: "Unable to connect to any server.".into(),
            });
            break;
        }
        attempt += 1;
        if attempt > 6 {
            debug_log("Reconnect attempts exhausted");
            let _ = event_tx.send(ServerEvent::Disconnected {
                reason: "Reconnect attempts exhausted".into(),
            });
            break;
        }
        let backoff = (1000u64 * (1u64 << attempt.min(4))).min(15_000);
        debug_log(&format!("Reconnect attempt {attempt} in {backoff}ms"));
        tokio::select! {
            _ = &mut shutdown_rx => break 'outer,
            _ = tokio::time::sleep(Duration::from_millis(backoff)) => {}
        }
    }
}

fn format_close_frame(
    frame: Option<&tokio_tungstenite::tungstenite::protocol::CloseFrame>,
) -> String {
    match frame {
        Some(f) if !f.reason.is_empty() => format!("Close code={} reason={}", f.code, f.reason),
        Some(f) => format!("Close code={}", f.code),
        None => "Connection closed (no close frame)".to_string(),
    }
}

fn summarize_frame(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("?");
            let id = v.get("id").and_then(|x| x.as_i64());
            let ch = v.get("channel").and_then(|x| x.as_i64());
            let msg = v.get("message").and_then(|x| x.as_str());
            let mut s = format!("cmd={cmd} ({} bytes)", raw.len());
            if let Some(i) = id {
                s.push_str(&format!(" id={i}"));
            }
            if let Some(c) = ch {
                s.push_str(&format!(" ch={c}"));
            }
            if let Some(m) = msg {
                s.push_str(&format!(" message={m:?}"));
            }
            return s;
        }
    }
    let head: String = trimmed.chars().take(48).collect();
    format!("text={head:?} ({} bytes)", raw.len())
}

fn read_os_string() -> String {
    #[cfg(target_os = "windows")]
    {
        return "Windows".to_string();
    }
    #[cfg(target_os = "macos")]
    {
        return "macOS".to_string();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(os_release) = std::fs::read_to_string("/etc/os-release") {
            for line in os_release.lines() {
                if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
                    return val.trim_matches('"').to_string();
                }
            }
        }
        "Linux".to_string()
    }
}

fn read_machine_id_hash() -> String {
    use sha2::{Digest, Sha256};
    let raw = std::fs::read_to_string("/etc/machine-id")
        .or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id"))
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    if raw.trim().is_empty() {
        return String::new();
    }
    let mut h = Sha256::new();
    h.update(raw.trim().as_bytes());
    hex::encode(h.finalize())[..16].to_string()
}
