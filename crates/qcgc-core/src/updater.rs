//! Auto-download helper (`https://qcsalon.net/autodl/`) AND GitHub Releases self-auto-updater
//! (`https://api.github.com/repos/beyondsighttech/qcgc-linux/releases`).
//!
//! Security:
//! - Uses bundled `qcsalon.net` TLS chain for `autodl` and standard rustls WebPKI for GitHub.
//! - Enforces streaming max byte caps before buffering (prevents OOM DoS).
//! - Verifies SHA-256 checksums (`SHA256SUMS.txt` is mandatory for client self-updates).
//! - Rejects symlinks, path traversal (`..`), and non-HTTPS release asset URLs.

use crate::assets::{sanitize_rel_path, sha256_hex};
use crate::config::Config;
use crate::protocol::{AUTODL_BASE_URL, build_rustls_config};
use futures_util::StreamExt;
use serde::Deserialize;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/beyondsighttech/qcgc-linux/releases?per_page=10";
pub const GITHUB_RELEASES_PAGE: &str =
    "https://github.com/beyondsighttech/qcgc-linux/releases";

const MAX_AUTODL_BYTES: usize = 64 * 1024 * 1024;
const MAX_UPDATE_BYTES: usize = 128 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: usize = 1024 * 1024;

// ============================================================================
// Game asset auto-download (`qcsalon.net/autodl/`)
// ============================================================================

pub fn download_file_async<F, D>(file: String, expected_hash: String, on_progress: F, on_done: D)
where
    F: Fn(f64, String) + Send + 'static,
    D: Fn(Result<PathBuf, String>) + Send + 'static,
{
    std::thread::Builder::new()
        .name("qcgc-download".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match rt {
                Ok(rt) => rt.block_on(download_inner(&file, &expected_hash, on_progress)),
                Err(e) => Err(e.to_string()),
            };
            on_done(result);
        })
        .expect("spawn download thread");
}

async fn stream_to_vec<F>(
    resp: reqwest::Response,
    max_bytes: usize,
    on_progress: &F,
) -> Result<Vec<u8>, String>
where
    F: Fn(f64, String),
{
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    if total > max_bytes as u64 {
        return Err(format!(
            "Download exceeds limit ({} > {} bytes)",
            total, max_bytes
        ));
    }
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::with_capacity((total as usize).min(256 * 1024));
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!("Download exceeded {max_bytes} byte safety limit"));
        }
        buf.extend_from_slice(&chunk);
        if total > 0 {
            let frac = (buf.len() as f64 / total as f64).clamp(0.0, 1.0);
            let label = format!(
                "{:.2}M / {:.2}M",
                buf.len() as f64 / 1_048_576.0,
                total as f64 / 1_048_576.0
            );
            on_progress(frac, label);
        } else {
            on_progress(0.0, format!("{:.2}M", buf.len() as f64 / 1_048_576.0));
        }
    }
    Ok(buf)
}

fn unique_tmp_path(dest: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let fname = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download");
    dest.with_file_name(format!(".{fname}.part.{}.{nanos}", std::process::id()))
}

fn write_atomic_no_symlink(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(meta) = std::fs::symlink_metadata(dest) {
        if meta.file_type().is_symlink() {
            return Err("Refusing to overwrite symlink destination".into());
        }
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = unique_tmp_path(dest);
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    if let Err(e) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

async fn download_inner<F>(
    file: &str,
    expected_hash: &str,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: Fn(f64, String),
{
    let Some(clean) = sanitize_rel_path(file) else {
        return Err("Invalid download path".into());
    };
    let dest = Config::data_dir().join(&clean);

    if dest.is_file() && !expected_hash.is_empty() {
        if let Ok(bytes) = std::fs::read(&dest) {
            if sha256_hex(&bytes).eq_ignore_ascii_case(expected_hash) {
                return Ok(dest);
            }
        }
    }

    let url = format!("{AUTODL_BASE_URL}{clean}");
    let tls_cfg = build_rustls_config();
    let client = reqwest::Client::builder()
        .use_preconfigured_tls((*tls_cfg).clone())
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .header(reqwest::header::USER_AGENT, "QCSalon/QCGCWX30")
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let buf = stream_to_vec(resp, MAX_AUTODL_BYTES, &on_progress).await?;
    if !expected_hash.is_empty() {
        let actual = sha256_hex(&buf);
        if !actual.eq_ignore_ascii_case(expected_hash) {
            return Err(format!(
                "Hash mismatch: expected {expected_hash}, got {actual}"
            ));
        }
    } else {
        log::warn!("Autodl '{clean}' arrived without expected SHA-256 hash");
    }

    write_atomic_no_symlink(&dest, &buf)?;
    Ok(dest)
}

// ============================================================================
// GitHub Releases self-auto-updater
// ============================================================================

#[derive(Debug, Clone, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Clone)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub release_name: String,
    pub notes: String,
    pub html_url: String,
    pub prerelease: bool,
    pub download_asset: Option<ReleaseAsset>,
    pub deb_asset: Option<ReleaseAsset>,
    pub checksums_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum InstallOutcome {
    RestartRequired { new_version: String, exe_path: PathBuf },
    ManualInstallRequired { new_version: String, file_path: PathBuf, command: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Vec<String>,
}

fn parse_semver_tag(tag: &str) -> Option<ParsedVersion> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core_and_pre = trimmed.split('+').next()?;
    let (nums, pre) = match core_and_pre.split_once('-') {
        Some((n, p)) => (n, Some(p)),
        None => (core_and_pre, None),
    };
    let mut it = nums.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().unwrap_or("0").parse().ok()?;
    let patch = it.next().unwrap_or("0").parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    let prerelease = match pre {
        Some(p) if !p.is_empty() => p.split('.').map(str::to_string).collect(),
        _ => Vec::new(),
    };
    Some(ParsedVersion {
        major,
        minor,
        patch,
        prerelease,
    })
}

fn cmp_versions(a: &ParsedVersion, b: &ParsedVersion) -> Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(|| match (a.prerelease.is_empty(), b.prerelease.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater, // stable > prerelease
            (false, true) => Ordering::Less,
            (false, false) => {
                for (ia, ib) in a.prerelease.iter().zip(b.prerelease.iter()) {
                    let ord = match (ia.parse::<u64>(), ib.parse::<u64>()) {
                        (Ok(na), Ok(nb)) => na.cmp(&nb),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => ia.cmp(ib),
                    };
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                a.prerelease.len().cmp(&b.prerelease.len())
            }
        })
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver_tag(current), parse_semver_tag(candidate)) else {
        return false;
    };
    cmp_versions(&cand, &cur) == Ordering::Greater
}

pub fn parse_sha256sums(text: &str, asset_name: &str) -> Option<String> {
    let norm = |s: &str| s.replace('~', ".");
    let want_norm = norm(asset_name);
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        let base = name.rsplit('/').next().unwrap_or(name);
        // Normalize '~' <-> '.' because GitHub Releases rewrites '~' in uploaded .deb filenames to '.'.
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (name == asset_name || base == asset_name || norm(base) == want_norm)
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn is_allowed_update_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://github.com/")
        || lower.starts_with("https://objects.githubusercontent.com/")
        || lower.starts_with("https://api.github.com/")
        || lower.starts_with("https://release-assets.githubusercontent.com/")
}

fn github_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("qcgc-linux/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

fn select_best_release(
    releases: Vec<GhRelease>,
    current_version: &str,
    include_prereleases: bool,
) -> Option<UpdateInfo> {
    let mut best: Option<(ParsedVersion, GhRelease)> = None;
    for r in releases {
        if r.draft || (r.prerelease && !include_prereleases) {
            continue;
        }
        let Some(parsed) = parse_semver_tag(&r.tag_name) else {
            continue;
        };
        if !is_newer_version(current_version, &r.tag_name) {
            continue;
        }
        let replace = match &best {
            None => true,
            Some((prev, _)) => cmp_versions(&parsed, prev) == Ordering::Greater,
        };
        if replace {
            best = Some((parsed, r));
        }
    }
    let (_, rel) = best?;
    let mut wx_tarball = None;
    let mut legacy_tarball = None;
    let mut wx_deb = None;
    let mut legacy_deb = None;
    let mut win_setup = None;
    let mut win_zip = None;
    let mut checksums = None;

    for a in rel.assets {
        if !is_allowed_update_url(&a.browser_download_url) {
            continue;
        }
        if a.name.eq_ignore_ascii_case("SHA256SUMS.txt") {
            checksums = Some(a.browser_download_url);
        } else if a.name.starts_with("qcgc-wx-") && a.name.ends_with("-linux-x86_64.tar.gz") {
            wx_tarball = Some(ReleaseAsset {
                name: a.name,
                url: a.browser_download_url,
                size: a.size,
            });
        } else if a.name.starts_with("qcgc-linux-") && a.name.ends_with("-linux-x86_64.tar.gz") {
            legacy_tarball = Some(ReleaseAsset {
                name: a.name,
                url: a.browser_download_url,
                size: a.size,
            });
        } else if a.name.starts_with("qcgc-wx_") && a.name.ends_with("_amd64.deb") {
            wx_deb = Some(ReleaseAsset {
                name: a.name,
                url: a.browser_download_url,
                size: a.size,
            });
        } else if a.name.starts_with("qcgc-linux_") && a.name.ends_with("_amd64.deb") {
            legacy_deb = Some(ReleaseAsset {
                name: a.name,
                url: a.browser_download_url,
                size: a.size,
            });
        } else if a.name.starts_with("qcgc-setup-") && a.name.ends_with(".exe") {
            win_setup = Some(ReleaseAsset {
                name: a.name,
                url: a.browser_download_url,
                size: a.size,
            });
        } else if a.name.ends_with("-windows-x86_64.zip") {
            win_zip = Some(ReleaseAsset {
                name: a.name,
                url: a.browser_download_url,
                size: a.size,
            });
        }
    }

    let download_asset = if cfg!(windows) {
        win_setup.or(win_zip)
    } else {
        wx_tarball.or(legacy_tarball)
    };
    let deb = wx_deb.or(legacy_deb);
    Some(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: rel.tag_name,
        release_name: if rel.name.is_empty() {
            "New release".into()
        } else {
            rel.name
        },
        notes: rel.body,
        html_url: if is_allowed_update_url(&rel.html_url) {
            rel.html_url
        } else {
            GITHUB_RELEASES_PAGE.to_string()
        },
        prerelease: rel.prerelease,
        download_asset,
        deb_asset: deb,
        checksums_url: checksums,
    })
}

pub fn check_github_update_blocking(
    current_version: &str,
    include_prereleases: bool,
) -> Result<Option<UpdateInfo>, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(check_github_update(current_version, include_prereleases))
}

pub async fn check_github_update(
    current_version: &str,
    include_prereleases: bool,
) -> Result<Option<UpdateInfo>, String> {
    let client = github_client(15)?;
    let resp = client
        .get(GITHUB_RELEASES_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status()));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if text.len() > 2 * 1024 * 1024 {
        return Err("GitHub API response unexpectedly large".into());
    }
    let releases: Vec<GhRelease> =
        serde_json::from_str(&text).map_err(|e| format!("Invalid release JSON: {e}"))?;
    Ok(select_best_release(releases, current_version, include_prereleases))
}

pub fn check_github_update_async<D>(current_version: String, include_prereleases: bool, on_done: D)
where
    D: Fn(Result<Option<UpdateInfo>, String>) + Send + 'static,
{
    std::thread::Builder::new()
        .name("qcgc-update-check".into())
        .spawn(move || {
            let res = check_github_update_blocking(&current_version, include_prereleases);
            on_done(res);
        })
        .ok();
}

pub fn download_and_install_update_async<F, D>(info: UpdateInfo, on_progress: F, on_done: D)
where
    F: Fn(f64, String) + Send + 'static,
    D: Fn(Result<InstallOutcome, String>) + Send + 'static,
{
    std::thread::Builder::new()
        .name("qcgc-self-update".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let res = match rt {
                Ok(rt) => rt.block_on(download_and_install_inner(&info, on_progress)),
                Err(e) => Err(e.to_string()),
            };
            on_done(res);
        })
        .ok();
}

fn dir_is_writable(dir: &Path) -> bool {
    let probe = unique_tmp_path(&dir.join("probe"));
    let ok = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if ok {
        let _ = std::fs::remove_file(&probe);
    }
    ok
}

fn validate_tar_entries(tarball: &Path) -> Result<String, String> {
    let out = Command::new("tar")
        .args(["-tzf"])
        .arg(tarball)
        .output()
        .map_err(|e| format!("Failed to invoke tar: {e}"))?;
    if !out.status.success() {
        return Err("Downloaded archive is invalid or corrupted".into());
    }
    let listing = String::from_utf8_lossy(&out.stdout);
    let mut top_dir: Option<String> = None;
    for line in listing.lines() {
        let entry = line.trim();
        if entry.is_empty() {
            continue;
        }
        if entry.starts_with('/') || entry.split('/').any(|s| s == "..") {
            return Err(format!("Refusing unsafe archive entry: {entry}"));
        }
        let first = entry.split('/').next().unwrap_or("");
        if !first.is_empty() && top_dir.is_none() {
            top_dir = Some(first.to_string());
        }
    }
    top_dir.ok_or_else(|| "Downloaded archive is empty".into())
}

fn replace_file_atomic(src: &Path, dst: &Path) -> Result<(), String> {
    let tmp = unique_tmp_path(dst);
    std::fs::copy(src, &tmp).map_err(|e| format!("Copy failed: {e}"))?;
    #[cfg(unix)]
    if let Ok(meta) = std::fs::metadata(src) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = std::fs::rename(&tmp, dst) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Rename failed: {e}"));
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        if ty.is_symlink() {
            continue;
        }
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else if ty.is_file() {
            replace_file_atomic(&entry.path(), &dst_path)?;
        }
    }
    Ok(())
}

async fn download_and_install_inner<F>(
    info: &UpdateInfo,
    on_progress: F,
) -> Result<InstallOutcome, String>
where
    F: Fn(f64, String),
{
    let checksums_url = info
        .checksums_url
        .as_deref()
        .ok_or_else(|| "Release is missing SHA256SUMS.txt; refusing unverified update".to_string())?;
    if !is_allowed_update_url(checksums_url) {
        return Err("Refusing untrusted checksums URL".into());
    }

    let exe_path = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_dir = exe_path
        .parent()
        .ok_or_else(|| "Unable to determine executable directory".to_string())?;
    let can_self_replace = !cfg!(windows)
        && exe_dir.join("lib").join("libprism.so").exists()
        && dir_is_writable(exe_dir);

    let asset = if cfg!(windows) {
        info.download_asset
            .as_ref()
            .ok_or_else(|| "No matching Windows installer or archive in release".to_string())?
    } else if can_self_replace {
        info.download_asset
            .as_ref()
            .ok_or_else(|| "No matching Linux tarball asset in release".to_string())?
    } else {
        info.deb_asset
            .as_ref()
            .or(info.download_asset.as_ref())
            .ok_or_else(|| "No installable package asset found in release".to_string())?
    };

    if !is_allowed_update_url(&asset.url) {
        return Err("Refusing untrusted asset download URL".into());
    }
    let Some(safe_name) = sanitize_rel_path(&asset.name) else {
        return Err("Invalid release asset filename".into());
    };
    if safe_name.contains('/') {
        return Err("Invalid release asset filename".into());
    }

    let client = github_client(120)?;

    on_progress(0.02, "Fetching SHA256SUMS.txt...".into());
    let sums_resp = client
        .get(checksums_url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let sums_bytes = stream_to_vec(sums_resp, MAX_CHECKSUMS_BYTES, &|_, _| {}).await?;
    let sums_text = String::from_utf8(sums_bytes).map_err(|e| e.to_string())?;
    let expected_hash = parse_sha256sums(&sums_text, &safe_name)
        .ok_or_else(|| format!("No SHA-256 entry for {safe_name} in SHA256SUMS.txt"))?;

    on_progress(0.05, format!("Downloading {safe_name}..."));
    let resp = client
        .get(&asset.url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let bytes = stream_to_vec(resp, MAX_UPDATE_BYTES, &on_progress).await?;
    let actual_hash = sha256_hex(&bytes);
    if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
        return Err(format!(
            "SHA-256 mismatch for {safe_name}: expected {expected_hash}, got {actual_hash}"
        ));
    }

    let updates_dir = Config::data_dir().join("updates");
    std::fs::create_dir_all(&updates_dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&updates_dir, std::fs::Permissions::from_mode(0o700));
    }
    let archive_path = updates_dir.join(&safe_name);
    write_atomic_no_symlink(&archive_path, &bytes)?;

    if !can_self_replace {
        let cmd = if safe_name.ends_with(".exe") {
            format!("\"{}\"", archive_path.display())
        } else if safe_name.ends_with(".deb") {
            format!("sudo dpkg -i '{}'", archive_path.display())
        } else if safe_name.ends_with(".zip") {
            format!("Extract '{}' to your qcgc-wx folder", archive_path.display())
        } else {
            format!(
                "tar -xzf '{}' -C /tmp && /tmp/{}/install.sh --system",
                archive_path.display(),
                safe_name.trim_end_matches(".tar.gz")
            )
        };
        return Ok(InstallOutcome::ManualInstallRequired {
            new_version: info.latest_version.clone(),
            file_path: archive_path,
            command: cmd,
        });
    }

    on_progress(0.95, "Verifying and installing update...".into());
    let top_dir = validate_tar_entries(&archive_path)?;
    let extract_dir = updates_dir.join(format!("extract-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;

    let status = Command::new("tar")
        .args(["-xzf"])
        .arg(&archive_path)
        .arg("-C")
        .arg(&extract_dir)
        .status()
        .map_err(|e| format!("Failed to extract update: {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&extract_dir);
        return Err("tar extraction failed".into());
    }

    let staged = extract_dir.join(top_dir);
    let new_bin = if staged.join("qcgc-wx").is_file() {
        staged.join("qcgc-wx")
    } else {
        staged.join("qcgc-linux")
    };
    let new_prism = staged.join("lib").join("libprism.so");
    if !new_bin.is_file() || !new_prism.is_file() {
        let _ = std::fs::remove_dir_all(&extract_dir);
        return Err("Update archive is missing client binary or lib/libprism.so".into());
    }

    let install_res = (|| -> Result<(), String> {
        let dst_lib = exe_dir.join("lib");
        std::fs::create_dir_all(&dst_lib).map_err(|e| e.to_string())?;
        replace_file_atomic(&new_prism, &dst_lib.join("libprism.so"))?;
        let new_assets = staged.join("assets");
        if new_assets.is_dir() {
            copy_dir_recursive(&new_assets, &exe_dir.join("assets"))?;
        }
        replace_file_atomic(&new_bin, &exe_path)?;
        Ok(())
    })();

    let _ = std::fs::remove_dir_all(&extract_dir);
    install_res?;

    Ok(InstallOutcome::RestartRequired {
        new_version: info.latest_version.clone(),
        exe_path,
    })
}
