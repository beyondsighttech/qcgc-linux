//! Translation loader for QCGC `.tm` encrypted AES-256 ZIP archives
//! (password `#!client_{lang}.properties`, discovered from `qcgc.exe` at `0x14002e0ef`).

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

pub const SUPPORTED_LANGS: &[(&str, &str)] = &[
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("sr", "Srpski"),
];

#[derive(Debug, Clone)]
pub struct Translations {
    pub lang: String,
    entries: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

impl Translations {
    pub fn load(assets_dir: &Path, lang: &str) -> Self {
        let code = normalize_lang(lang);
        let fallback = load_lang_map(assets_dir, "en").unwrap_or_default();
        let entries = if code == "en" {
            fallback.clone()
        } else {
            load_lang_map(assets_dir, code).unwrap_or_else(|| fallback.clone())
        };
        Self {
            lang: code.to_string(),
            entries,
            fallback,
        }
    }

    pub fn reload(&mut self, assets_dir: &Path, lang: &str) {
        let code = normalize_lang(lang);
        if let Some(map) = load_lang_map(assets_dir, code) {
            self.entries = map;
            self.lang = code.to_string();
        } else {
            self.entries = self.fallback.clone();
            self.lang = "en".to_string();
        }
    }

    /// Look up raw string (preserving `&` mnemonics for GTK/labels).
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.entries
            .get(key)
            .or_else(|| self.fallback.get(key))
            .map(String::as_str)
            .unwrap_or(key)
    }

    /// Look up string with `&` mnemonic converted to `_` mnemonic for GTK4 labels/buttons.
    pub fn get_gtk(&self, key: &str) -> String {
        amp_to_underscore(self.get(key))
    }

    /// Look up string with `&` mnemonic stripped (for speech/braille/titles).
    pub fn get_plain(&self, key: &str) -> String {
        crate::menu_model::strip_mnemonic(self.get(key))
    }

    /// Simple `{}` positional formatting matching `fmt::format` used in `qcgc.exe`.
    pub fn fmt(&self, key: &str, args: &[&str]) -> String {
        let mut out = self.get(key).replace("\r\n", "\n");
        for arg in args {
            if let Some(idx) = out.find("{}") {
                out.replace_range(idx..idx + 2, arg);
            }
        }
        out
    }

    pub fn fmt_plain(&self, key: &str, args: &[&str]) -> String {
        crate::menu_model::strip_mnemonic(&self.fmt(key, args))
    }
}

pub fn normalize_lang(lang: &str) -> &'static str {
    let lower = lang.trim().to_ascii_lowercase();
    for &(code, _) in SUPPORTED_LANGS {
        if lower == code || lower.starts_with(&format!("{code}_")) || lower.starts_with(&format!("{code}-")) {
            return code;
        }
    }
    "en"
}

pub fn detect_system_lang() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            if !val.is_empty() {
                return normalize_lang(&val).to_string();
            }
        }
    }
    "en".to_string()
}

pub fn amp_to_underscore(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            out.push_str("__");
        } else if c == '&' {
            match chars.peek().copied() {
                Some('&') => {
                    out.push('&');
                    chars.next();
                }
                Some(next) if next.is_whitespace() => {
                    out.push('&');
                }
                None => {
                    out.push('&');
                }
                Some(_) => {
                    out.push('_');
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn parse_properties(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let val = v.replace("\\r\\n", "\n").replace("\\n", "\n").replace("\\t", "\t");
            map.insert(k.trim().to_string(), val);
        }
    }
    map
}

fn load_lang_map(assets_dir: &Path, lang: &str) -> Option<HashMap<String, String>> {
    // 1. Try unpacked properties file if present.
    let plain_path = assets_dir.join("lang").join(format!("client_{lang}.properties"));
    if let Ok(text) = std::fs::read_to_string(&plain_path) {
        return Some(parse_properties(&text));
    }

    // 2. Try encrypted `.tm` archive with password `#!client_{lang}.properties`.
    let tm_path = assets_dir.join("lang").join(format!("client_{lang}.tm"));
    let file = std::fs::File::open(&tm_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let entry_name = format!("client_{lang}.properties");
    let password = format!("#!{entry_name}");
    let mut entry = archive.by_name_decrypt(&entry_name, password.as_bytes()).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    Some(parse_properties(&text))
}
