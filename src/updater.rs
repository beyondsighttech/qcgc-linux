//! Auto-download helper for `https://qcsalon.net/autodl/` with SHA-256 hash verification.

use crate::assets::sha256_hex;
use crate::config::Config;
use crate::protocol::AUTODL_BASE_URL;
use futures_util::StreamExt;
use std::path::PathBuf;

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

async fn download_inner<F>(
    file: &str,
    expected_hash: &str,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: Fn(f64, String),
{
    // Sanitize relative path to prevent directory traversal.
    let clean = file
        .replace('\\', "/")
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != "." && *seg != "..")
        .collect::<Vec<_>>()
        .join("/");
    if clean.is_empty() {
        return Err("Invalid download path".into());
    }

    let dest = Config::data_dir().join(&clean);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    if dest.is_file() && !expected_hash.is_empty() {
        if let Ok(bytes) = std::fs::read(&dest) {
            if sha256_hex(&bytes).eq_ignore_ascii_case(expected_hash) {
                return Ok(dest);
            }
        }
    }

    let url = format!("{AUTODL_BASE_URL}{clean}");
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .header(reqwest::header::USER_AGENT, "QCSalon/QCGCWX30")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        buf.extend_from_slice(&chunk);
        if total > 0 {
            let frac = (buf.len() as f64 / total as f64).clamp(0.0, 1.0);
            let label = format!(
                "{:.2}M / {:.2}M",
                buf.len() as f64 / 1_048_576.0,
                total as f64 / 1_048_576.0
            );
            on_progress(frac, label);
        }
    }

    if !expected_hash.is_empty() {
        let actual = sha256_hex(&buf);
        if !actual.eq_ignore_ascii_case(expected_hash) {
            return Err(format!(
                "Hash mismatch: expected {expected_hash}, got {actual}"
            ));
        }
    }

    let tmp = dest.with_extension("part");
    std::fs::write(&tmp, &buf).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}
