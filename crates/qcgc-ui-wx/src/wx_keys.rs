//! Cross-platform `wxDragon` (`WXK_*`) key code mapper into `qcgc_core::keymap::LogicalKey`.

use qcgc_core::keymap::{LogicalKey, Modifiers};
use wxdragon::keycode::*;
use wxdragon::event::KeyboardEvent;

pub fn modifiers_from_wx(ev: &KeyboardEvent) -> Modifiers {
    Modifiers {
        shift: ev.shift_down(),
        ctrl: ev.control_down(),
        alt: ev.alt_down(),
        meta: ev.meta_down(),
    }
}

pub fn logical_key_from_wx(code: i32) -> Option<LogicalKey> {
    let key = match code {
        WXK_BACK => LogicalKey::Backspace,
        WXK_TAB | WXK_NUMPAD_TAB => LogicalKey::Tab,
        WXK_RETURN | WXK_NUMPAD_ENTER => LogicalKey::Return,
        WXK_ESCAPE => LogicalKey::Escape,
        WXK_SPACE | WXK_NUMPAD_SPACE => LogicalKey::Space,
        WXK_DELETE | WXK_NUMPAD_DELETE => LogicalKey::Delete,
        WXK_INSERT | WXK_NUMPAD_INSERT => LogicalKey::Insert,
        WXK_HOME | WXK_NUMPAD_HOME => LogicalKey::Home,
        WXK_END | WXK_NUMPAD_END => LogicalKey::End,
        WXK_PAGEUP | WXK_NUMPAD_PAGEUP => LogicalKey::PageUp,
        WXK_PAGEDOWN | WXK_NUMPAD_PAGEDOWN => LogicalKey::PageDown,
        WXK_LEFT | WXK_NUMPAD_LEFT => LogicalKey::Left,
        WXK_RIGHT | WXK_NUMPAD_RIGHT => LogicalKey::Right,
        WXK_UP | WXK_NUMPAD_UP => LogicalKey::Up,
        WXK_DOWN | WXK_NUMPAD_DOWN => LogicalKey::Down,
        WXK_PAUSE => LogicalKey::Pause,
        c if (WXK_F1..=WXK_F12).contains(&c) => LogicalKey::F((c - WXK_F1 + 1) as u8),
        c if (WXK_NUMPAD0..=WXK_NUMPAD9).contains(&c) => {
            LogicalKey::Char((b'0' + (c - WXK_NUMPAD0) as u8) as char)
        }
        WXK_NUMPAD_ADD | WXK_ADD => LogicalKey::Char('+'),
        WXK_NUMPAD_SUBTRACT | WXK_SUBTRACT => LogicalKey::Char('-'),
        WXK_NUMPAD_MULTIPLY | WXK_MULTIPLY => LogicalKey::Char('*'),
        WXK_NUMPAD_DIVIDE | WXK_DIVIDE => LogicalKey::Char('/'),
        WXK_NUMPAD_DECIMAL | WXK_DECIMAL => LogicalKey::Char('.'),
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
