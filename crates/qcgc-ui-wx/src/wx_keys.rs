//! Cross-platform `wxDragon` (`WXK_*`) key code mapper into `qcgc_core::keymap::LogicalKey`.
//! Handles wxGTK3, Win32, and Cocoa quirks (`WXK_CONTROL_*`, `Ctrl+Enter` as `WXK_CONTROL_J`,
//! `Ctrl+Space` fallback via unicode/raw key, numpad aliases, and F1..F12).

use qcgc_core::keymap::{LogicalKey, Modifiers};
use wxdragon::event::KeyboardEvent;
use wxdragon::keycode::*;

pub fn modifiers_from_wx(ev: &KeyboardEvent) -> Modifiers {
    Modifiers {
        shift: ev.shift_down(),
        ctrl: ev.control_down(),
        alt: ev.alt_down(),
        meta: ev.meta_down(),
    }
}

pub fn logical_key_from_wx_event(ev: &KeyboardEvent) -> Option<LogicalKey> {
    let mods = modifiers_from_wx(ev);
    let kc = ev.get_key_code().unwrap_or(0);
    // wxGTK3 sometimes sends Ctrl+Return as LF (10 / WXK_CONTROL_J).
    if mods.ctrl && kc == WXK_CONTROL_J {
        return Some(LogicalKey::Return);
    }
    // wxGTK3 can emit key_code=0 (WXK_NONE) for Ctrl+Space or IME-composed keys.
    if kc == WXK_NONE || kc == 0 {
        if let Some(uk) = ev.get_unicode_key().filter(|&u| u > 0) {
            return logical_key_from_wx(uk);
        }
        if let Some(raw) = ev.get_raw_key_code() {
            if raw == 0x20 {
                return Some(LogicalKey::Space);
            }
            if let Some(k) = qcgc_core::keymap::logical_key_from_gdk_keyval(raw) {
                return Some(k);
            }
        }
        return None;
    }
    logical_key_from_wx(kc)
}

pub fn logical_key_from_wx(code: i32) -> Option<LogicalKey> {
    let key = match code {
        WXK_BACK => LogicalKey::Backspace,
        WXK_TAB | WXK_NUMPAD_TAB => LogicalKey::Tab,
        WXK_RETURN => LogicalKey::Return,
        WXK_NUMPAD_ENTER => LogicalKey::NumpadEnter,
        WXK_ESCAPE => LogicalKey::Escape,
        WXK_SPACE | WXK_NUMPAD_SPACE => LogicalKey::Space,
        WXK_DELETE | WXK_NUMPAD_DELETE => LogicalKey::Delete,
        WXK_INSERT | WXK_NUMPAD_INSERT => LogicalKey::Insert,
        WXK_HOME => LogicalKey::Home,
        WXK_NUMPAD_HOME => LogicalKey::NumpadHome,
        WXK_END => LogicalKey::End,
        WXK_NUMPAD_END => LogicalKey::NumpadEnd,
        WXK_PAGEUP => LogicalKey::PageUp,
        WXK_NUMPAD_PAGEUP => LogicalKey::NumpadPageUp,
        WXK_PAGEDOWN => LogicalKey::PageDown,
        WXK_NUMPAD_PAGEDOWN => LogicalKey::NumpadPageDown,
        WXK_LEFT => LogicalKey::Left,
        WXK_NUMPAD_LEFT => LogicalKey::NumpadLeft,
        WXK_RIGHT => LogicalKey::Right,
        WXK_NUMPAD_RIGHT => LogicalKey::NumpadRight,
        WXK_UP => LogicalKey::Up,
        WXK_NUMPAD_UP => LogicalKey::NumpadUp,
        WXK_DOWN => LogicalKey::Down,
        WXK_NUMPAD_DOWN => LogicalKey::NumpadDown,
        WXK_PAUSE => LogicalKey::Pause,
        c if (WXK_F1..=WXK_F12).contains(&c) => LogicalKey::F((c - WXK_F1 + 1) as u8),
        c if (WXK_NUMPAD_F1..=WXK_NUMPAD_F4).contains(&c) => {
            LogicalKey::NumpadF((c - WXK_NUMPAD_F1 + 1) as u8)
        }
        c if (WXK_NUMPAD0..=WXK_NUMPAD9).contains(&c) => {
            LogicalKey::NumpadDigit((c - WXK_NUMPAD0) as u8)
        }
        WXK_NUMPAD_ADD | WXK_ADD => LogicalKey::NumpadAdd,
        WXK_NUMPAD_SUBTRACT | WXK_SUBTRACT => LogicalKey::NumpadSubtract,
        WXK_NUMPAD_MULTIPLY | WXK_MULTIPLY => LogicalKey::NumpadMultiply,
        WXK_NUMPAD_DIVIDE | WXK_DIVIDE => LogicalKey::NumpadDivide,
        WXK_NUMPAD_DECIMAL | WXK_DECIMAL => LogicalKey::NumpadDecimal,
        WXK_NUMPAD_SEPARATOR | WXK_SEPARATOR => LogicalKey::NumpadSeparator,
        WXK_CONTROL_A..=WXK_CONTROL_Z => {
            LogicalKey::Char((b'a' + (code - WXK_CONTROL_A) as u8) as char)
        }
        c if (33..=126).contains(&c) => {
            let ch = char::from_u32(c as u32)?;
            LogicalKey::Char(ch.to_ascii_lowercase())
        }
        _ => return None,
    };
    Some(key)
}
