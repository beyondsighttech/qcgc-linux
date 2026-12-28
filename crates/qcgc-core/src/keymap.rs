//! Exact keyboard translation (`KEY_MAP` + `MOD_MAP`) and all 31 `MainWindow` accelerators
//! reverse-engineered from `qcgc.exe` (v2025.9.16).

use std::fmt;

/// QCGC server modifier bitmask OR'd into the virtual key code (`MOD_MAP` at `0x6d3340`).
pub const MOD_SHIFT: i32 = 0x100;
pub const MOD_CTRL: i32 = 0x200;
pub const MOD_ALT: i32 = 0x400;
pub const MOD_META: i32 = 0x800;

/// Exact 31 `MainWindow` accelerator actions verified from `qcgc_exact.exe` (`FUN_1400665c0` + `FUN_140033490`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccelAction {
    /// `PageUp` (cmd `0x3fc` / 1020) — previous history message.
    HistoryPrev,
    /// `PageDown` (cmd `0x3fd` / 1021) — next history message.
    HistoryNext,
    /// `Ctrl+PageUp` or `Shift+PageUp` (cmd `0x3fe` / 1022) — first history message.
    HistoryFirst,
    /// `Ctrl+PageDown` or `Shift+PageDown` (cmd `0x3ff` / 1023) — last history message.
    HistoryLast,
    /// `Alt+Left` (cmd `0x400` / 1024) — previous view.
    ViewPrev,
    /// `Alt+Right` (cmd `0x401` / 1025) — next view.
    ViewNext,
    /// `Alt+1`..`Alt+9` (cmds `0x442..0x44a`), `Alt+0` (cmd `0x44b` / 1099).
    ViewSelect(usize),
    /// `Ctrl+Space` (cmd `0x7e9` / 2025) — copy current history line.
    CopyCurrentLine,
    /// `Ctrl+Shift+Space` (cmd `0x82a` / 2090) — send `historyLineAction` to server.
    HistoryLineAction,
    /// `Ctrl+Return` (cmd `0x7ea` / 2026) — open URL in current history line.
    OpenCurrentLineUrl,
    /// `F6` (cmd `0x402` / 1026) — cycle active volume bus (`sound` / `notifications` / `streams`).
    CycleVolumeBus,
    /// `F8` (cmd `0x403` / 1027) — increase active volume bus by 1%.
    ActiveVolUp,
    /// `F7` (cmd `0x404` / 1028) — decrease active volume bus by 1%.
    ActiveVolDown,
    /// `Shift+F6` (cmd `0x3f6` / 1014) — open local Audio Settings menu.
    OpenAudioSettings,
    /// `Shift+F7` (cmd `0x82f` / 2095) — stop and free all playing sounds & streams (`FUN_140005e80`).
    StopAllAudio,
    /// `Shift+F8` (cmd `0x830` / 2096) — toggle speech ON/OFF (`speechNowOn` / `speechNowOff`).
    ToggleSpeech,
    /// `Alt+H` (cmd `0x82b` / 2091) — focus history view (or pass key `0x48` if menu `passKeys`).
    FocusHistory,
    /// `Alt+M` (cmd `0x82c` / 2092) — focus menu list (or pass key `0x4d` if menu `passKeys`).
    FocusMenu,
    /// `Alt+C` (cmd `0x82d` / 2093) — focus chat input (or pass key `0x43` if menu `passKeys`).
    FocusChat,
    /// `Ctrl+Shift+Delete` (cmd `0xbbb` / 3003) — clear current view history.
    ClearHistory,
    // --- Client-side enhancements (grouped on Alt+Shift / Alt+U so ALL Ctrl+letter and
    //     Ctrl+Shift+letter keys remain 100% free for qcsalon.net server shortcuts!) ---
    /// `Alt+Shift+F` — search in focused pane (History or Menu).
    SearchPane,
    /// `F3` — next match in active search.
    SearchNext,
    /// `Shift+F3` — previous match in active search.
    SearchPrev,
    /// `Alt+U` — jump to next view/buffer with unread messages.
    NextUnreadView,
    /// `Alt+Shift+C` — copy active history view.
    CopyActiveView,
    /// `Alt+Shift+R` — reconnect when disconnected.
    Reconnect,
    /// `Alt+Shift+M` — switch between stacked menus (e.g. `2800` Main menu ↔ `2808` Actions).
    SwitchMenuStack,
}

impl AccelAction {
    #[allow(dead_code)]
    pub fn command_id(self) -> i32 {
        match self {
            Self::HistoryPrev => 0x3fc,
            Self::HistoryNext => 0x3fd,
            Self::HistoryFirst => 0x3fe,
            Self::HistoryLast => 0x3ff,
            Self::ViewPrev => 0x400,
            Self::ViewNext => 0x401,
            Self::ViewSelect(9) => 0x44b,
            Self::ViewSelect(n) => 0x442 + n as i32,
            Self::CopyCurrentLine => 0x7e9,
            Self::HistoryLineAction => 0x82a,
            Self::OpenCurrentLineUrl => 0x7ea,
            Self::CycleVolumeBus => 0x402,
            Self::ActiveVolUp => 0x403,
            Self::ActiveVolDown => 0x404,
            Self::OpenAudioSettings => 0x3f6,
            Self::StopAllAudio => 0x82f,
            Self::ToggleSpeech => 0x830,
            Self::FocusHistory => 0x82b,
            Self::FocusMenu => 0x82c,
            Self::FocusChat => 0x82d,
            Self::ClearHistory => 0xbbb,
            Self::SearchPane
            | Self::SearchNext
            | Self::SearchPrev
            | Self::NextUnreadView
            | Self::CopyActiveView
            | Self::Reconnect
            | Self::SwitchMenuStack => 0,
        }
    }
}

/// Abstract platform-independent key representation (mapped from GDK4 keyvals).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogicalKey {
    Char(char),
    Return,
    Escape,
    Backspace,
    Tab,
    Delete,
    Insert,
    Space,
    Pause,
    Home,
    End,
    Left,
    Up,
    Right,
    Down,
    PageUp,
    PageDown,
    F(u8),
    NumpadDigit(u8),
    NumpadAdd,
    NumpadMultiply,
    NumpadSeparator,
    NumpadSubtract,
    NumpadDecimal,
    NumpadDivide,
    NumpadEnter,
    NumpadHome,
    NumpadLeft,
    NumpadUp,
    NumpadRight,
    NumpadDown,
    NumpadPageUp,
    NumpadPageDown,
    NumpadEnd,
    NumpadInsert,
    NumpadF(u8),
    #[allow(dead_code)]
    Unknown(u32),
}

impl fmt::Display for LogicalKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

impl Modifiers {
    pub fn to_server_mask(self) -> i32 {
        let mut mask = 0;
        if self.shift {
            mask |= MOD_SHIFT;
        }
        if self.ctrl {
            mask |= MOD_CTRL;
        }
        if self.alt {
            mask |= MOD_ALT;
        }
        if self.meta {
            mask |= MOD_META;
        }
        mask
    }

    pub fn is_empty(self) -> bool {
        !self.shift && !self.ctrl && !self.alt && !self.meta
    }
}

/// Exact `FUN_14005f0b0` (`04_ui_mainwindow_menu_dialogs.c`) filter deciding which key presses
/// from the Chat input or History log are forwarded directly to the server via `cmd=key`.
/// Keeps `Ctrl+C`/`Ctrl+V` local for clipboard and `Alt+C`/`Alt+H`/`Alt+M` for pane focus.
pub fn should_forward_text_key(key: LogicalKey, mods: Modifiers) -> bool {
    if !mods.alt && matches!(key, LogicalKey::F(1..=4) | LogicalKey::F(9..=11)) {
        return true;
    }
    let LogicalKey::Char(ch) = key else {
        return false;
    };
    if !ch.is_ascii_alphabetic() {
        return false;
    }
    let up = ch.to_ascii_uppercase();
    if mods.ctrl {
        !matches!(up, 'C' | 'V')
    } else if mods.alt || mods.meta {
        !matches!(up, 'C' | 'H' | 'M')
    } else {
        false
    }
}

/// Exact `FUN_140061310` selection range when recalling sent chat messages with `Up`/`Down`.
/// Messages starting with `#`, `/`, or `@` select everything after the first space so the user
/// can immediately type a reply to the same recipient/command; all others select all (`-1, -1`).
pub fn chat_recall_selection(text: &str) -> (i64, i64) {
    if matches!(text.as_bytes().first(), Some(b'#' | b'/' | b'@')) {
        if let Some(sp_char_idx) = text.chars().position(|c| c == ' ') {
            let total_chars = text.chars().count();
            return ((sp_char_idx + 1) as i64, total_chars as i64);
        }
    }
    (-1, -1)
}

/// Match a key press against the exact 31-entry `qcgc_exact.exe` `MainWindow` accelerator table (`FUN_1400665c0`).
pub fn match_accelerator(key: LogicalKey, mods: Modifiers) -> Option<AccelAction> {
    if mods.meta {
        return None;
    }
    match (mods.ctrl, mods.alt, mods.shift, key) {
        (false, false, false, LogicalKey::PageUp) => Some(AccelAction::HistoryPrev),
        (false, false, false, LogicalKey::PageDown) => Some(AccelAction::HistoryNext),
        (true, false, false, LogicalKey::PageUp) | (false, false, true, LogicalKey::PageUp) => {
            Some(AccelAction::HistoryFirst)
        }
        (true, false, false, LogicalKey::PageDown)
        | (false, false, true, LogicalKey::PageDown) => Some(AccelAction::HistoryLast),
        (false, true, false, LogicalKey::Left) => Some(AccelAction::ViewPrev),
        (false, true, false, LogicalKey::Right) => Some(AccelAction::ViewNext),
        (false, true, false, LogicalKey::Char('0')) => Some(AccelAction::ViewSelect(9)),
        (false, true, false, LogicalKey::Char(c @ '1'..='9')) => {
            Some(AccelAction::ViewSelect((c as u8 - b'1') as usize))
        }
        (true, false, false, LogicalKey::Space) => Some(AccelAction::CopyCurrentLine),
        (true, false, true, LogicalKey::Space) => Some(AccelAction::HistoryLineAction),
        (true, false, false, LogicalKey::Return | LogicalKey::NumpadEnter) => {
            Some(AccelAction::OpenCurrentLineUrl)
        }
        (false, false, false, LogicalKey::F(6)) => Some(AccelAction::CycleVolumeBus),
        (false, false, false, LogicalKey::F(8)) => Some(AccelAction::ActiveVolUp),
        (false, false, false, LogicalKey::F(7)) => Some(AccelAction::ActiveVolDown),
        (false, false, true, LogicalKey::F(6)) => Some(AccelAction::OpenAudioSettings),
        (false, false, true, LogicalKey::F(7)) => Some(AccelAction::StopAllAudio),
        (false, false, true, LogicalKey::F(8)) => Some(AccelAction::ToggleSpeech),
        (false, true, false, LogicalKey::Char('h' | 'H')) => Some(AccelAction::FocusHistory),
        (false, true, false, LogicalKey::Char('m' | 'M')) => Some(AccelAction::FocusMenu),
        (false, true, false, LogicalKey::Char('c' | 'C')) => Some(AccelAction::FocusChat),
        (true, false, true, LogicalKey::Delete) => Some(AccelAction::ClearHistory),
        (false, true, true, LogicalKey::Char('f' | 'F')) => Some(AccelAction::SearchPane),
        (false, true, false, LogicalKey::Char('u' | 'U')) => Some(AccelAction::NextUnreadView),
        (false, true, true, LogicalKey::Char('c' | 'C')) => Some(AccelAction::CopyActiveView),
        (false, true, true, LogicalKey::Char('r' | 'R')) => Some(AccelAction::Reconnect),
        (false, true, true, LogicalKey::Char('m' | 'M')) => Some(AccelAction::SwitchMenuStack),
        _ => None,
    }
}

/// Encode a key press to the exact integer keycode sent in `{"cmd":"key","key":<i32>}`
/// matching `encodeKey` at `0x140005b00` (`KEY_MAP` at `0x6d3120` + `MOD_MAP` at `0x6d3340`).
///
/// Returns `None` for OS-reserved combinations that `qcgc.exe` deliberately suppresses (`Alt+F4`).
pub fn encode_server_key(key: LogicalKey, mods: Modifiers) -> Option<i32> {
    // Windows client ignores Alt+F4 in MenuListCtrl so window close works normally.
    if mods.alt && !mods.ctrl && matches!(key, LogicalKey::F(4)) {
        return None;
    }

    let base: i32 = match key {
        LogicalKey::Return | LogicalKey::NumpadEnter => 13,
        LogicalKey::Escape => 27,
        LogicalKey::Backspace => 8,
        LogicalKey::Space => 32,
        LogicalKey::Tab => 9,
        LogicalKey::Pause => 19,
        LogicalKey::Left => 37,
        LogicalKey::Up => 38,
        LogicalKey::Right => 39,
        LogicalKey::Down => 40,
        LogicalKey::Home => 36,
        LogicalKey::End => 35,
        LogicalKey::Delete => 46,
        LogicalKey::Insert => 45,
        LogicalKey::PageUp => 33,
        LogicalKey::PageDown => 34,
        LogicalKey::F(n @ 1..=12) => 111 + n as i32,
        LogicalKey::NumpadDigit(d @ 0..=9) => 96 + d as i32,
        LogicalKey::NumpadMultiply => 106,
        LogicalKey::NumpadAdd => 107,
        LogicalKey::NumpadSeparator => 108,
        LogicalKey::NumpadSubtract => 109,
        LogicalKey::NumpadDecimal => 110,
        LogicalKey::NumpadDivide => 111,
        // Exact mappings from qcgc.exe's KEY_MAP table (0x6d3120):
        LogicalKey::NumpadHome => 37,
        LogicalKey::NumpadLeft => 38,
        LogicalKey::NumpadUp => 39,
        LogicalKey::NumpadRight => 40,
        LogicalKey::NumpadDown => 33,
        LogicalKey::NumpadPageUp => 34,
        LogicalKey::NumpadPageDown => 35,
        LogicalKey::NumpadEnd => 36,
        LogicalKey::NumpadInsert => 46,
        LogicalKey::NumpadF(1) => 113,
        LogicalKey::NumpadF(2) => 114,
        LogicalKey::NumpadF(3) => 115,
        LogicalKey::NumpadF(4) => 116,
        LogicalKey::Char(c) => {
            if c.is_ascii_lowercase() {
                c.to_ascii_uppercase() as i32
            } else {
                c as i32
            }
        }
        LogicalKey::F(_) | LogicalKey::NumpadDigit(_) | LogicalKey::NumpadF(_) => return None,
        LogicalKey::Unknown(code) => code as i32,
    };

    Some(base | mods.to_server_mask())
}

/// Parse a `LogicalKey` from a GDK4 keyval (`gdk::Key::into_glib()`).
/// Kept as a pure `u32` function so it is unit-testable without initializing GTK.
pub fn logical_key_from_gdk_keyval(keyval: u32) -> Option<LogicalKey> {
    // GDK / X11 keysyms (stable X11 keysymdefs).
    match keyval {
        0xFF08 => Some(LogicalKey::Backspace),
        0xFF09 | 0xFE20 => Some(LogicalKey::Tab),
        0xFF0D => Some(LogicalKey::Return),
        0xFF13 => Some(LogicalKey::Pause),
        0xFF1B => Some(LogicalKey::Escape),
        0xFFFF => Some(LogicalKey::Delete),
        0xFF63 => Some(LogicalKey::Insert),
        0xFF50 => Some(LogicalKey::Home),
        0xFF51 => Some(LogicalKey::Left),
        0xFF52 => Some(LogicalKey::Up),
        0xFF53 => Some(LogicalKey::Right),
        0xFF54 => Some(LogicalKey::Down),
        0xFF55 => Some(LogicalKey::PageUp),
        0xFF56 => Some(LogicalKey::PageDown),
        0xFF57 => Some(LogicalKey::End),
        0x0020 => Some(LogicalKey::Space),
        0xFFBE..=0xFFC9 => Some(LogicalKey::F((keyval - 0xFFBE + 1) as u8)),
        // Keypad
        0xFF8D => Some(LogicalKey::NumpadEnter),
        0xFF80 => Some(LogicalKey::Space),
        0xFFAA => Some(LogicalKey::NumpadMultiply),
        0xFFAB => Some(LogicalKey::NumpadAdd),
        0xFFAC => Some(LogicalKey::NumpadSeparator),
        0xFFAD => Some(LogicalKey::NumpadSubtract),
        0xFFAE => Some(LogicalKey::NumpadDecimal),
        0xFFAF => Some(LogicalKey::NumpadDivide),
        0xFFB0..=0xFFB9 => Some(LogicalKey::NumpadDigit((keyval - 0xFFB0) as u8)),
        0xFF95 => Some(LogicalKey::NumpadHome),
        0xFF96 => Some(LogicalKey::NumpadLeft),
        0xFF97 => Some(LogicalKey::NumpadUp),
        0xFF98 => Some(LogicalKey::NumpadRight),
        0xFF99 => Some(LogicalKey::NumpadDown),
        0xFF9A => Some(LogicalKey::NumpadPageUp),
        0xFF9B => Some(LogicalKey::NumpadPageDown),
        0xFF9C => Some(LogicalKey::NumpadEnd),
        0xFF9E => Some(LogicalKey::NumpadInsert),
        0xFF9F => Some(LogicalKey::Delete),
        0xFF91..=0xFF94 => Some(LogicalKey::NumpadF((keyval - 0xFF91 + 1) as u8)),
        // Pure modifier keys should not emit server key events.
        0xFFE1..=0xFFEE | 0xFF7F | 0xFF14 | 0xFF15 | 0xFE03 | 0xFE01..=0xFE11 => None,
        // Printable ASCII & Unicode
        0x0021..=0x007E => Some(LogicalKey::Char(char::from_u32(keyval)?)),
        v if (v & 0x0100_0000) != 0 => {
            let cp = v & 0x00FF_FFFF;
            Some(LogicalKey::Char(char::from_u32(cp)?))
        }
        0x00A0..=0x00FF => Some(LogicalKey::Char(char::from_u32(keyval)?)),
        _ => None,
    }
}

/// Convert a QCGC virtual-key string (used by Lua arcade scripts) to our server key code.
pub fn key_name_to_code(name: &str) -> Option<i32> {
    let upper = name.to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return Some(b as i32);
        }
    }
    match upper.as_str() {
        "SPACE" => Some(32),
        "ENTER" | "RETURN" => Some(13),
        "ESCAPE" | "ESC" => Some(27),
        "BACK" | "BACKSPACE" => Some(8),
        "TAB" => Some(9),
        "DELETE" | "DEL" => Some(46),
        "INSERT" | "INS" => Some(45),
        "HOME" => Some(36),
        "END" => Some(35),
        "PAGEUP" | "PGUP" => Some(33),
        "PAGEDOWN" | "PGDN" => Some(34),
        "LEFT" => Some(37),
        "UP" => Some(38),
        "RIGHT" => Some(39),
        "DOWN" => Some(40),
        "PAUSE" => Some(19),
        "F1" => Some(112),
        "F2" => Some(113),
        "F3" => Some(114),
        "F4" => Some(115),
        "F5" => Some(116),
        "F6" => Some(117),
        "F7" => Some(118),
        "F8" => Some(119),
        "F9" => Some(120),
        "F10" => Some(121),
        "F11" => Some(122),
        "F12" => Some(123),
        "NUMPAD0" | "NUM0" => Some(96),
        "NUMPAD1" | "NUM1" => Some(97),
        "NUMPAD2" | "NUM2" => Some(98),
        "NUMPAD3" | "NUM3" => Some(99),
        "NUMPAD4" | "NUM4" => Some(100),
        "NUMPAD5" | "NUM5" => Some(101),
        "NUMPAD6" | "NUM6" => Some(102),
        "NUMPAD7" | "NUM7" => Some(103),
        "NUMPAD8" | "NUM8" => Some(104),
        "NUMPAD9" | "NUM9" => Some(105),
        "NUMPAD_ENTER" => Some(13),
        "MULTIPLY" | "NUMPAD_STAR" => Some(106),
        "ADD" | "NUMPAD_PLUS" => Some(107),
        "SUBTRACT" | "NUMPAD_MINUS" => Some(109),
        "DECIMAL" | "NUMPAD_DOT" => Some(110),
        "DIVIDE" | "NUMPAD_SLASH" => Some(111),
        "SEMICOLON" => Some(186),
        "EQUAL" => Some(187),
        "COMMA" => Some(188),
        "DASH" => Some(189),
        "PERIOD" => Some(190),
        "SLASH" => Some(191),
        "GRAVE" => Some(192),
        "LBRACKET" => Some(219),
        "BACKSLASH" => Some(220),
        "RBRACKET" => Some(221),
        "APOS" => Some(222),
        "SHIFT" | "SHIFT_MASK" => Some(MOD_SHIFT),
        "CTRL" | "CTRL_MASK" => Some(MOD_CTRL),
        "ALT" | "ALT_MASK" => Some(MOD_ALT),
        "NONE_MASK" => Some(0),
        _ => None,
    }
}
