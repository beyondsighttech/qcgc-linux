//! Menu and MenuItem data model matching `MenuListCtrl` in `qcgc_exact.exe` (`FUN_14006e750`, `FUN_1400283c0`, `FUN_140073dc0`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Instant;

pub const FLAG_PERSIST: u32 = 1;
pub const FLAG_LETTER_NAV: u32 = 2;
pub const FLAG_QUICK_SELECT: u32 = 4;
pub const FLAG_PASS_KEYS: u32 = 8;
pub const LOCAL_MENU_FLAGS: u32 = 0x13; // persist | letterNavigation | 0x10 (FUN_14006e750)

/// Multi-character typeahead navigation buffer with 500ms reset matching `FUN_140073dc0`.
#[derive(Debug, Default)]
pub struct TypeaheadState {
    pub buf: String,
    pub last_key: Option<Instant>,
}

impl TypeaheadState {
    pub fn push(&mut self, ch: char, now: Instant) -> &str {
        let reset = match self.last_key {
            Some(prev) => now.duration_since(prev).as_millis() > 500,
            None => true,
        };
        if reset {
            self.buf.clear();
        }
        self.last_key = Some(now);
        for lc in ch.to_lowercase() {
            self.buf.push(lc);
        }
        &self.buf
    }

    pub fn clear(&mut self) {
        self.buf.clear();
        self.last_key = None;
    }
}

/// Exact 16 predefined named colors from `qcgc.exe` (`0x6d4ad8..0x6d4b41`).
pub fn resolve_color_name(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('#') && (trimmed.len() == 7 || trimmed.len() == 4) {
        return Some(trimmed.to_string());
    }
    let hex = match trimmed.to_ascii_uppercase().as_str() {
        "BLACK" => "#000000",
        "VIOLET" => "#8b00ff",
        "MAGENTA" => "#ff00ff",
        "PINK" => "#ff69b4",
        "RED" => "#e60000",
        "BROWN" => "#8b4513",
        "ORANGE" => "#ff8c00",
        "YELLOW" => "#ffd700",
        "GREEN" => "#008000",
        "YELLOWGREEN" => "#9acd32",
        "AZUR" => "#007fff",
        "BLUE" => "#0000ff",
        "NAVY" => "#000080",
        "SKYBLUE" => "#87ceeb",
        "LIGHTGRAY" => "#d3d3d3",
        "DARKGRAY" => "#555555",
        "WHITE" => "#ffffff",
        _ => {
            if trimmed.len() == 6 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(format!("#{trimmed}"));
            }
            return None;
        }
    };
    Some(hex.to_string())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub value: String,
    pub tooltip: String,
    pub foreground_color: Option<String>,
    pub background_color: Option<String>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub checkable: bool,
    pub checked: bool,
    pub disabled: bool,
    pub skip: bool,
    pub images: Vec<String>,
    pub sounds: Vec<String>,
}

impl MenuItem {
    /// Parse a `MenuItem` from a QCGC JSON object (`showMenu` / `updateMenu` / `updateMenuItem`).
    pub fn from_json(v: &Value) -> Self {
        let obj = match v.as_object() {
            Some(o) => o,
            None => {
                let s = v.as_str().unwrap_or_default().to_string();
                return Self {
                    label: s.clone(),
                    value: s,
                    ..Default::default()
                };
            }
        };

        let label = obj
            .get("label")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        let value = obj
            .get("value")
            .map(|x| match x {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => String::new(),
            })
            .unwrap_or_else(|| label.clone());
        let tooltip = obj
            .get("tooltip")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        let fg = obj
            .get("foregroundColor")
            .and_then(parse_color_value);
        let bg = obj
            .get("backgroundColor")
            .and_then(parse_color_value);
        let images = parse_string_list(obj.get("images"));
        let sounds = parse_string_list(obj.get("sounds"));

        Self {
            label,
            value,
            tooltip,
            foreground_color: fg,
            background_color: bg,
            x: obj.get("x").and_then(|x| x.as_i64()).map(|n| n as i32),
            y: obj.get("y").and_then(|x| x.as_i64()).map(|n| n as i32),
            width: obj.get("width").and_then(|x| x.as_i64()).map(|n| n as i32),
            height: obj.get("height").and_then(|x| x.as_i64()).map(|n| n as i32),
            checkable: obj.get("checkable").and_then(|x| x.as_bool()).unwrap_or(false),
            checked: obj.get("checked").and_then(|x| x.as_bool()).unwrap_or(false),
            disabled: obj.get("disabled").and_then(|x| x.as_bool()).unwrap_or(false),
            skip: obj.get("skip").and_then(|x| x.as_bool()).unwrap_or(false),
            images,
            sounds,
        }
    }

    /// Clean label with `&` mnemonic stripped and tabs normalized for screen readers.
    pub fn spoken_label(&self) -> String {
        strip_mnemonic(&self.label)
            .split('\t')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Raw label with `&` mnemonic stripped while preserving `\t` column separators for visual layout.
    pub fn display_columns(&self) -> Vec<String> {
        strip_mnemonic(&self.label)
            .split('\t')
            .map(|s| s.trim().to_string())
            .collect()
    }

    /// Full announcement including checkable/disabled state and optional position.
    pub fn accessible_announcement(&self, pos_info: Option<&str>) -> String {
        let mut parts = vec![self.spoken_label()];
        if self.checkable {
            parts.push(if self.checked {
                "checked".to_string()
            } else {
                "not checked".to_string()
            });
        }
        if self.disabled {
            parts.push("unavailable".to_string());
        }
        if let Some(pos) = pos_info {
            if !pos.is_empty() {
                parts.push(pos.to_string());
            }
        }
        parts.join(", ")
    }

    /// Which interface sound corresponds to activating this item (from `qcgc.exe` `0x6d4ea8..0x6d4ede`).
    pub fn select_sound(&self) -> &'static str {
        if self.disabled {
            "menudisabled"
        } else if self.checkable {
            if self.checked {
                "menuunchecked"
            } else {
                "menuchecked"
            }
        } else {
            "menuselect"
        }
    }
}

fn parse_color_value(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => resolve_color_name(s),
        Value::Number(n) => {
            let rgb = n.as_u64()? & 0xFFFFFF;
            Some(format!("#{rgb:06x}"))
        }
        _ => None,
    }
}

fn parse_string_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn strip_mnemonic(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if let Some(&next) = chars.peek() {
                if next == '&' {
                    out.push('&');
                    chars.next();
                    continue;
                }
                if next.is_whitespace() {
                    out.push('&');
                    continue;
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MenuModel {
    pub id: i32,
    pub columns: usize,
    pub displacement: usize,
    pub initial: usize,
    pub persist: bool,
    pub pass_keys: bool,
    pub quick_select: bool,
    pub letter_navigation: bool,
    pub absolute_positioning: bool,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub items: Vec<MenuItem>,
    pub selected: usize,
    pub is_local: bool,
}

impl MenuModel {
    pub fn from_json(raw: &Value) -> Self {
        // Real server wraps menu object inside `{"cmd":"showMenu","menu":{...}}` (FUN_1400283c0).
        let v = raw.get("menu").filter(|x| x.is_object()).unwrap_or(raw);
        let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        let flags = v.get("flags").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let columns = v
            .get("columns")
            .and_then(|x| x.as_u64())
            .unwrap_or(1)
            .max(1) as usize;
        let displacement = v
            .get("displacement")
            .and_then(|x| x.as_u64())
            .unwrap_or(0) as usize;
        let items = v
            .get("items")
            .and_then(|x| x.as_array())
            .map(|arr| arr.iter().map(MenuItem::from_json).collect::<Vec<_>>())
            .unwrap_or_default();
        let initial_raw = v.get("initial").and_then(|x| x.as_i64()).unwrap_or(-1);
        let initial = if initial_raw >= 0 {
            initial_raw as usize
        } else {
            0
        };
        let selected = initial.min(items.len().saturating_sub(1));

        Self {
            id,
            columns,
            displacement,
            initial,
            persist: v
                .get("persist")
                .and_then(|x| x.as_bool())
                .unwrap_or((flags & FLAG_PERSIST) != 0),
            pass_keys: v
                .get("passKeys")
                .and_then(|x| x.as_bool())
                .unwrap_or((flags & FLAG_PASS_KEYS) != 0),
            quick_select: v
                .get("quickSelect")
                .and_then(|x| x.as_bool())
                .unwrap_or((flags & FLAG_QUICK_SELECT) != 0),
            letter_navigation: v
                .get("letterNavigation")
                .and_then(|x| x.as_bool())
                .unwrap_or(if flags != 0 {
                    (flags & FLAG_LETTER_NAV) != 0
                } else {
                    true
                }),
            absolute_positioning: v
                .get("absolutePositionning")
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
            width: v.get("width").and_then(|x| x.as_i64()).map(|n| n as i32),
            height: v.get("height").and_then(|x| x.as_i64()).map(|n| n as i32),
            items,
            selected,
            is_local: false,
        }
    }

    pub fn from_local(id: i32, flags: u32, items: Vec<MenuItem>, selected: usize) -> Self {
        let clamped = selected.min(items.len().saturating_sub(1));
        Self {
            id,
            columns: 1,
            displacement: 0,
            initial: clamped,
            persist: (flags & FLAG_PERSIST) != 0,
            letter_navigation: (flags & FLAG_LETTER_NAV) != 0,
            quick_select: (flags & FLAG_QUICK_SELECT) != 0,
            pass_keys: (flags & FLAG_PASS_KEYS) != 0,
            absolute_positioning: false,
            width: None,
            height: None,
            items,
            selected: clamped,
            is_local: true,
        }
    }

    /// Update menu in-place from `updateMenu`/`showMenu` JSON (`FUN_1400283c0`).
    /// When `initial` is `-2` or omitted, preserves selection by matching `value`.
    pub fn apply_update(&mut self, raw: &Value) {
        let v = raw.get("menu").filter(|x| x.is_object()).unwrap_or(raw);
        let old_selected = self.selected;
        let old_value = self.items.get(old_selected).map(|i| i.value.clone());
        let updated = Self::from_json(v);
        let has_flags = v.get("flags").is_some();
        if v.get("id").is_some() {
            self.id = updated.id;
        }
        if v.get("columns").is_some() {
            self.columns = updated.columns;
        }
        if v.get("displacement").is_some() {
            self.displacement = updated.displacement;
        }
        if v.get("persist").is_some() || has_flags {
            self.persist = updated.persist;
        }
        if v.get("passKeys").is_some() || has_flags {
            self.pass_keys = updated.pass_keys;
        }
        if v.get("quickSelect").is_some() || has_flags {
            self.quick_select = updated.quick_select;
        }
        if v.get("letterNavigation").is_some() || has_flags {
            self.letter_navigation = updated.letter_navigation;
        }
        if v.get("absolutePositionning").is_some() {
            self.absolute_positioning = updated.absolute_positioning;
        }
        if v.get("width").is_some() {
            self.width = updated.width;
        }
        if v.get("height").is_some() {
            self.height = updated.height;
        }
        if v.get("items").is_some() {
            self.items = updated.items;
            let raw_initial = v.get("initial").and_then(|x| x.as_i64());
            if let Some(pos) = raw_initial.filter(|&p| p >= 0) {
                self.selected = (pos as usize).min(self.items.len().saturating_sub(1));
            } else if let Some(prev) = old_value {
                if let Some(idx) = self.items.iter().position(|i| i.value == prev) {
                    self.selected = idx;
                } else {
                    self.selected = old_selected.min(self.items.len().saturating_sub(1));
                }
            } else {
                self.selected = old_selected.min(self.items.len().saturating_sub(1));
            }
        }
    }

    pub fn update_item(&mut self, index: usize, item_val: &Value) {
        let item = MenuItem::from_json(item_val);
        if index < self.items.len() {
            self.items[index] = item;
        } else {
            self.items.push(item);
        }
    }

    pub fn delete_item(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
            if self.selected >= self.items.len() {
                self.selected = self.items.len().saturating_sub(1);
            }
        }
    }

    /// Move selection by `delta`, skipping items with `skip == true`. Returns `(new_idx, hit_boundary)`.
    pub fn move_selection(&mut self, delta: isize) -> (usize, bool) {
        if self.items.is_empty() {
            return (0, true);
        }
        let len = self.items.len() as isize;
        let mut idx = self.selected as isize;
        let step = if delta >= 0 { 1 } else { -1 };
        let steps = delta.unsigned_abs();
        let mut moved = false;

        for _ in 0..steps {
            let mut next = idx + step;
            while next >= 0 && next < len && self.items[next as usize].skip {
                next += step;
            }
            if next < 0 || next >= len {
                return (self.selected, !moved);
            }
            idx = next;
            moved = true;
        }
        self.selected = idx as usize;
        (self.selected, !moved)
    }

    pub fn jump_to(&mut self, target: usize) -> (usize, bool) {
        if self.items.is_empty() {
            return (0, true);
        }
        let clamped = target.min(self.items.len() - 1);
        let changed = clamped != self.selected;
        self.selected = clamped;
        (self.selected, !changed)
    }

    /// Letter navigation (single char wrapper).
    #[allow(dead_code)]
    pub fn find_by_letter(&mut self, ch: char) -> Option<usize> {
        let mut s = String::new();
        for lc in ch.to_lowercase() {
            s.push(lc);
        }
        self.find_by_prefix(&s, false)
    }

    /// Multi-char prefix navigation matching `FUN_140073dc0`.
    /// When `prefix.chars().count() == 1` or `!prefer_current`, starts searching from `selected + 1` wrapping around.
    pub fn find_by_prefix(&mut self, prefix: &str, prefer_current: bool) -> Option<usize> {
        if !self.letter_navigation || self.items.is_empty() || prefix.is_empty() {
            return None;
        }
        let needle = prefix.to_lowercase();
        let len = self.items.len();
        let start_offset = if prefer_current && needle.chars().count() > 1 {
            0
        } else {
            1
        };
        for offset in start_offset..(start_offset + len) {
            let idx = (self.selected + offset) % len;
            let item = &self.items[idx];
            if item.skip {
                continue;
            }
            let lbl = item.spoken_label().trim_start().to_lowercase();
            if lbl.starts_with(&needle) {
                self.selected = idx;
                return Some(idx);
            }
        }
        None
    }

    pub fn current(&self) -> Option<&MenuItem> {
        self.items.get(self.selected)
    }

    /// Return all non-skip item indices whose spoken label contains `query` (case-insensitive).
    pub fn find_all_matching(&self, query: &str) -> Vec<usize> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.items
            .iter()
            .enumerate()
            .filter(|(_, it)| !it.skip && it.spoken_label().to_lowercase().contains(&needle))
            .map(|(i, _)| i)
            .collect()
    }

    /// Friendly label for the client-side Menu Stack Switcher (`Alt+Shift+M`).
    pub fn stack_label(&self) -> String {
        if self.is_local {
            match -self.id {
                100 => "Offline menu".into(),
                101 => "Local menu".into(),
                1013 => "General options".into(),
                1014 => "Audio options".into(),
                1015 => "Interface options".into(),
                1016 => "Security options".into(),
                1017 => "Channels".into(),
                1018 => "Views".into(),
                1019 => "Colours".into(),
                1055 => "Speech & braille".into(),
                1056 => "Language".into(),
                _ => format!("Settings ({})", -self.id),
            }
        } else {
            match self.id {
                2800 => "Main menu (Create / Join / Options)".into(),
                2801 => "Choose a game".into(),
                2808 => {
                    if self.items.iter().any(|i| i.value == "+10" || i.value == "+113") {
                        "Table menu".into()
                    } else {
                        "Playroom actions (Who is online / Friends)".into()
                    }
                }
                1 => format!("Game board ({} cols)", self.columns),
                id => format!("Menu {id} ({} items)", self.items.len()),
            }
        }
    }

    /// Parse legacy space/0x7f-delimited `menu ` line format (`menu <id> <flags> <item1>\x7f<item2>...`).
    pub fn from_legacy(rest: &str) -> Self {
        let mut parts = rest.splitn(3, ' ');
        let id = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let flags: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let body = parts.next().unwrap_or("");
        let items = if body.is_empty() {
            Vec::new()
        } else {
            body.split('\x7f')
                .map(|raw| {
                    let mut segs = raw.splitn(2, ':');
                    let first = segs.next().unwrap_or(raw);
                    if let Some(lbl) = segs.next() {
                        MenuItem {
                            label: lbl.to_string(),
                            value: first.to_string(),
                            ..Default::default()
                        }
                    } else {
                        MenuItem {
                            label: raw.to_string(),
                            value: raw.to_string(),
                            ..Default::default()
                        }
                    }
                })
                .collect()
        };
        Self {
            id,
            columns: 1,
            displacement: 0,
            initial: 0,
            persist: (flags & 1) != 0,
            pass_keys: (flags & 2) != 0,
            quick_select: (flags & 4) != 0,
            letter_navigation: true,
            absolute_positioning: false,
            width: None,
            height: None,
            items,
            selected: 0,
            is_local: false,
        }
    }
}
