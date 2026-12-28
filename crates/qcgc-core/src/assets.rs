//! Asset loader supporting official encrypted QCGC `.dat` / `.tm` / `.game` archives
//! (`sounds.dat` password `sounds/{}`, `gfx.dat` password `images/{}`, `luaglib.game` password `luaglib/src/{}`).

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const SOUNDS_ARCHIVE_PASSWORD: &[u8] = b"sounds/{}";
pub const GFX_ARCHIVE_PASSWORD: &[u8] = b"images/{}";
pub const LUAGLIB_ARCHIVE_PASSWORD: &[u8] = b"luaglib/src/{}";

#[derive(Clone)]
pub struct AssetStore {
    root_dirs: Vec<PathBuf>,
    sounds_cache: Arc<Mutex<HashMap<String, Option<Vec<u8>>>>>,
    gfx_cache: Arc<Mutex<HashMap<String, Option<Vec<u8>>>>>,
}

/// Validate and normalize a relative archive/file path (rejects absolute paths, `..`, and NUL).
pub fn sanitize_rel_path(raw: &str) -> Option<String> {
    if raw.contains('\0') {
        return None;
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// Maximum bytes extracted from any single zip entry (prevents zip-bomb OOM).
const MAX_ZIP_ENTRY_BYTES: u64 = 32 * 1024 * 1024;

impl AssetStore {
    pub fn discover() -> Self {
        let mut dirs = Vec::new();
        if let Ok(env_dir) = std::env::var("QCGC_ASSETS_DIR") {
            dirs.push(PathBuf::from(env_dir));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(p) = exe.parent() {
                dirs.push(p.join("assets"));
                dirs.push(p.join("../../assets"));
                dirs.push(p.join("../../../assets"));
                dirs.push(p.join("../../../../assets"));
            }
        }
        dirs.push(PathBuf::from("assets"));
        dirs.push(PathBuf::from("/opt/qcgc-linux/assets"));
        dirs.push(PathBuf::from("/usr/share/qcgc-linux/assets"));
        if let Ok(exe) = std::env::current_exe() {
            if let Some(p) = exe.parent() {
                dirs.push(p.to_path_buf());
            }
        }
        dirs.push(crate::config::Config::data_dir());
        dirs.retain(|p| p.exists());

        Self {
            root_dirs: dirs,
            sounds_cache: Arc::new(Mutex::new(HashMap::new())),
            gfx_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn from_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dirs: vec![dir.into()],
            sounds_cache: Arc::new(Mutex::new(HashMap::new())),
            gfx_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn primary_dir(&self) -> PathBuf {
        self.root_dirs
            .iter()
            .find(|d| d.join("lang").is_dir() || d.join("sounds.dat").is_file())
            .or_else(|| self.root_dirs.first())
            .cloned()
            .unwrap_or_else(|| PathBuf::from("assets"))
    }

    pub fn find_file(&self, rel: &str) -> Option<PathBuf> {
        for dir in &self.root_dirs {
            let candidate = dir.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    /// Load an `.ogg` sound effect by logical name (e.g. `"menumove"` -> `sounds/menumove.ogg`).
    pub fn load_sound(&self, name: &str) -> Option<Vec<u8>> {
        let key = name
            .trim()
            .trim_start_matches("sounds/")
            .trim_end_matches(".ogg")
            .to_string();
        if key.is_empty() {
            return None;
        }
        if let Ok(cache) = self.sounds_cache.lock() {
            if let Some(entry) = cache.get(&key) {
                return entry.clone();
            }
        }

        let entry_name = format!("sounds/{key}.ogg");
        let loaded = self.load_from_disk_or_zip(&entry_name, "sounds.dat", SOUNDS_ARCHIVE_PASSWORD);
        if let Ok(mut cache) = self.sounds_cache.lock() {
            cache.insert(key, loaded.clone());
        }
        loaded
    }

    /// Load an `.svg` image by logical name and theme (`"light"` or `"dark"`).
    pub fn load_svg(&self, name: &str, dark: bool) -> Option<Vec<u8>> {
        let clean = name.trim().trim_end_matches(".svg");
        let theme = if dark { "dark" } else { "light" };
        let cache_key = format!("{theme}/{clean}");
        if let Ok(cache) = self.gfx_cache.lock() {
            if let Some(entry) = cache.get(&cache_key) {
                return entry.clone();
            }
        }

        let primary = format!("images/{theme}/{clean}.svg");
        let fallback = format!(
            "images/{}/{clean}.svg",
            if dark { "light" } else { "dark" }
        );
        let loaded = self
            .load_from_disk_or_zip(&primary, "gfx.dat", GFX_ARCHIVE_PASSWORD)
            .or_else(|| self.load_from_disk_or_zip(&fallback, "gfx.dat", GFX_ARCHIVE_PASSWORD));

        if let Ok(mut cache) = self.gfx_cache.lock() {
            cache.insert(cache_key, loaded.clone());
        }
        loaded
    }

    /// Load a file from `games/luaglib.game` or a game archive `games/<game>.game`.
    pub fn load_game_file(&self, archive_base: &str, inner_path: &str, password: Option<&[u8]>) -> Option<Vec<u8>> {
        let safe_base = sanitize_rel_path(archive_base)?;
        if safe_base.contains('/') {
            return None;
        }
        let safe_inner = sanitize_rel_path(inner_path)?;
        let rel_zip = format!("games/{safe_base}.game");
        let pw = password.unwrap_or_else(|| {
            if safe_base == "luaglib" {
                LUAGLIB_ARCHIVE_PASSWORD
            } else {
                b""
            }
        });
        for dir in &self.root_dirs {
            let unpacked = dir.join("games").join(&safe_base).join(&safe_inner);
            if unpacked.is_file() {
                if let Ok(bytes) = std::fs::read(unpacked) {
                    return Some(bytes);
                }
            }
            let zpath = dir.join(&rel_zip);
            if zpath.is_file() {
                if let Some(bytes) = read_zip_entry(&zpath, &safe_inner, pw) {
                    return Some(bytes);
                }
            }
        }
        None
    }

    /// List entry names inside `sounds.dat`.
    pub fn list_sounds(&self) -> Vec<String> {
        let Some(path) = self.find_file("sounds.dat") else {
            return Vec::new();
        };
        let Ok(file) = File::open(path) else {
            return Vec::new();
        };
        let Ok(archive) = zip::ZipArchive::new(file) else {
            return Vec::new();
        };
        archive.file_names().map(str::to_string).collect()
    }

    /// List entry names inside `gfx.dat`.
    pub fn list_images(&self) -> Vec<String> {
        let Some(path) = self.find_file("gfx.dat") else {
            return Vec::new();
        };
        let Ok(file) = File::open(path) else {
            return Vec::new();
        };
        let Ok(archive) = zip::ZipArchive::new(file) else {
            return Vec::new();
        };
        archive.file_names().map(str::to_string).collect()
    }

    fn load_from_disk_or_zip(&self, entry_name: &str, archive_file: &str, password: &[u8]) -> Option<Vec<u8>> {
        for dir in &self.root_dirs {
            // Check downloaded override directory or unpacked asset first.
            let loose = dir.join(entry_name);
            if loose.is_file() {
                if let Ok(bytes) = std::fs::read(&loose) {
                    return Some(bytes);
                }
            }
            // Check encrypted archive.
            let zpath = dir.join(archive_file);
            if zpath.is_file() {
                if let Some(bytes) = read_zip_entry(&zpath, entry_name, password) {
                    return Some(bytes);
                }
            }
        }
        None
    }
}

pub fn read_zip_entry(zip_path: &Path, entry_name: &str, password: &[u8]) -> Option<Vec<u8>> {
    let file = File::open(zip_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut buf = Vec::new();
    let read_capped = |reader: &mut dyn Read, declared: u64, dst: &mut Vec<u8>| -> bool {
        if declared > MAX_ZIP_ENTRY_BYTES {
            log::warn!("Refusing oversized zip entry '{entry_name}' ({declared} bytes)");
            return false;
        }
        dst.reserve(declared.min(1024 * 1024) as usize);
        if reader.take(MAX_ZIP_ENTRY_BYTES + 1).read_to_end(dst).is_err() {
            return false;
        }
        if dst.len() as u64 > MAX_ZIP_ENTRY_BYTES {
            log::warn!("Zip entry '{entry_name}' exceeded {MAX_ZIP_ENTRY_BYTES} byte limit");
            dst.clear();
            return false;
        }
        true
    };
    if !password.is_empty() {
        let decrypted_ok = match archive.by_name_decrypt(entry_name, password) {
            Ok(mut entry) => {
                let sz = entry.size();
                read_capped(&mut entry, sz, &mut buf)
            }
            Err(_) => false,
        };
        if decrypted_ok {
            return Some(buf);
        }
        buf.clear();
    }
    let mut entry = archive.by_name(entry_name).ok()?;
    let sz = entry.size();
    read_capped(&mut entry, sz, &mut buf).then_some(buf)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
