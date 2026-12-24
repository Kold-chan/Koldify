//! On-disk LRU cache for remote cover art. Keeps reloads fast without holding
//! decoded RGBA images in RAM.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const DISK_BUDGET: u64 = 256 * 1024 * 1024;
const MAX_ENTRY: u64 = 16 * 1024 * 1024;
static WRITES: AtomicU64 = AtomicU64::new(0);

fn cache_root() -> PathBuf {
    if let Ok(p) = std::env::var("RUSTIFY_CACHE") {
        PathBuf::from(p)
    } else {
        rustify_core::user_data::data_dir().join("cache")
    }
}

pub fn dir() -> PathBuf {
    cache_root().join("covers")
}

fn key(url: &str) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}.img")
}

fn load_at(dir: &Path, url: &str) -> Option<Vec<u8>> {
    let path = dir.join(key(url));
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ENTRY {
        return None;
    }
    fs::read(path).ok()
}

fn store_at(dir: &Path, url: &str, bytes: &[u8], do_prune: bool) {
    if bytes.is_empty() || bytes.len() as u64 > MAX_ENTRY || fs::create_dir_all(dir).is_err() {
        return;
    }
    let name = key(url);
    let tmp = dir.join(format!("{name}.tmp-{}", std::process::id()));
    let path = dir.join(name);
    if fs::write(&tmp, bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if do_prune {
        prune_at(dir, DISK_BUDGET);
    }
}

pub fn load(url: &str) -> Option<Vec<u8>> {
    load_at(&dir(), url)
}

pub fn store(url: &str, bytes: &[u8]) {
    let prune_now = WRITES.fetch_add(1, Ordering::Relaxed) % 8 == 7;
    store_at(&dir(), url, bytes, prune_now);
}

fn entries(dir: &Path) -> Vec<(SystemTime, u64, PathBuf)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("img") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            out.push((meta.modified().unwrap_or(UNIX_EPOCH), meta.len(), path));
        }
    }
    out
}

fn prune_at(dir: &Path, budget: u64) {
    let mut list = entries(dir);
    let mut total = list.iter().map(|(_, len, _)| *len).sum::<u64>();
    if total <= budget {
        return;
    }
    list.sort_by_key(|(time, _, _)| *time);
    for (_, len, path) in list {
        if total <= budget * 9 / 10 {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

fn bytes_in(dir: &Path) -> std::io::Result<u64> {
    let mut total = 0u64;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("img") {
            total = total.saturating_add(entry.metadata()?.len());
        }
    }
    Ok(total)
}

fn clear_in(dir: &Path) -> std::io::Result<u64> {
    let mut removed = 0u64;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if ext == "img" || ext.starts_with("tmp-") {
            removed = removed.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            let _ = fs::remove_file(path);
        }
    }
    Ok(removed)
}

pub fn bytes() -> std::io::Result<u64> {
    bytes_in(&dir())
}

pub fn clear() -> std::io::Result<u64> {
    clear_in(&dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_cache_roundtrip_and_clear() {
        let dir = std::env::temp_dir().join(format!(
            "rustify-cover-cache-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(load_at(&dir, "https://example.invalid/a.jpg").is_none());
        store_at(&dir, "https://example.invalid/a.jpg", b"cover-a", false);
        store_at(&dir, "https://example.invalid/b.jpg", b"cover-b", false);
        assert_eq!(
            load_at(&dir, "https://example.invalid/a.jpg").as_deref(),
            Some(&b"cover-a"[..])
        );
        assert_eq!(bytes_in(&dir).unwrap(), 14);
        prune_at(&dir, 10);
        assert!(bytes_in(&dir).unwrap() <= 9);
        clear_in(&dir).unwrap();
        assert_eq!(bytes_in(&dir).unwrap(), 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
