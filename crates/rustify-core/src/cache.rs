//! On-disk cache for decrypted Ogg audio files.

use crate::error::SpotifyError;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DEFAULT_MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct AudioCache {
    dir: PathBuf,
    max_bytes: u64,
}

impl AudioCache {
    /// Default cache directory: `%LOCALAPPDATA%\rustify\cache\audio`
    /// (or `$RUSTIFY_CACHE/audio` when set).
    pub fn default_dir() -> Self {
        let base = if let Ok(p) = std::env::var("RUSTIFY_CACHE") {
            PathBuf::from(p)
        } else {
            crate::user_data::data_dir().join("cache")
        };
        Self {
            dir: base.join("audio"),
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }

    pub fn new(dir: impl Into<PathBuf>, max_bytes: u64) -> Self {
        Self {
            dir: dir.into(),
            max_bytes,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    fn sanitize(uri: &str) -> String {
        let raw = uri.strip_prefix("spotify:track:").unwrap_or(uri);
        let clean: String = raw
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        clean
    }

    fn key(uri: &str) -> String {
        format!("{}.{}", Self::sanitize(uri), crate::spclient::audio_quality().cache_tag())
    }

    /// Stable key for pinned audio, independent of the streaming quality setting.
    pub fn pin_key(uri: &str) -> String {
        Self::sanitize(uri)
    }

    fn data_path(&self, uri: &str) -> PathBuf {
        self.dir.join(format!("{}.ogg", Self::key(uri)))
    }

    fn format_path(&self, uri: &str) -> PathBuf {
        self.dir.join(format!("{}.fmt", Self::key(uri)))
    }

    pub fn pinned_dir(&self) -> PathBuf {
        self.dir.join("pinned")
    }

    fn pinned_data_path(&self, uri: &str) -> PathBuf {
        self.pinned_dir()
            .join(format!("{}.ogg", Self::pin_key(uri)))
    }

    fn pinned_format_path(&self, uri: &str) -> PathBuf {
        self.pinned_dir()
            .join(format!("{}.fmt", Self::pin_key(uri)))
    }

    fn read_entry(data_path: &Path, format_path: &Path) -> Option<(u32, fs::File)> {
        let file = fs::File::open(data_path).ok()?;
        if file.metadata().ok()?.len() < 64 {
            return None;
        }
        let format = fs::read_to_string(format_path)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(1);
        Some((format, file))
    }

    /// Keep a handle to the same file even if the cache is pruned during playback.
    /// Pinned downloads take priority and live outside the streaming cache limit.
    pub fn open(&self, uri: &str) -> Option<(u32, fs::File)> {
        Self::read_entry(&self.pinned_data_path(uri), &self.pinned_format_path(uri))
            .or_else(|| Self::read_entry(&self.data_path(uri), &self.format_path(uri)))
    }

    pub fn get(&self, uri: &str) -> Option<(u32, Vec<u8>)> {
        use std::io::Read;
        let (format, mut file) = self.open(uri)?;
        let mut data = Vec::new();
        file.read_to_end(&mut data).ok()?;
        Some((format, data))
    }

    /// Writes the decrypted file atomically and prunes old entries above the
    /// configured cache limit.
    pub fn put(&self, uri: &str, format: u32, data: &[u8]) -> Result<(), SpotifyError> {
        if data.len() < 64 {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let data_path = self.data_path(uri);
        let fmt_path = self.format_path(uri);
        let tmp = data_path.with_extension("ogg.tmp");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &data_path)?;
        let fmt_tmp = fmt_path.with_extension("fmt.tmp");
        fs::write(&fmt_tmp, format.to_string())?;
        fs::rename(&fmt_tmp, &fmt_path)?;
        self.prune();
        Ok(())
    }

    pub fn remove(&self, uri: &str) {
        let _ = fs::remove_file(self.data_path(uri));
        let _ = fs::remove_file(self.format_path(uri));
    }

    pub fn is_pinned(&self, uri: &str) -> bool {
        fs::metadata(self.pinned_data_path(uri))
            .is_ok_and(|m| m.is_file() && m.len() >= 64)
    }

    /// Writes decrypted audio into the pinned store. Pinned files are never
    /// pruned by the cache limit or cache clearing.
    pub fn put_pinned(&self, uri: &str, format: u32, data: &[u8]) -> Result<(), SpotifyError> {
        if data.len() < 64 {
            return Err(SpotifyError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "audio download is too small",
            )));
        }
        let dir = self.pinned_dir();
        fs::create_dir_all(&dir)?;
        let data_path = self.pinned_data_path(uri);
        let fmt_path = self.pinned_format_path(uri);
        let tmp = data_path.with_extension("ogg.tmp");
        let fmt_tmp = fmt_path.with_extension("fmt.tmp");
        let write = || -> Result<(), SpotifyError> {
            fs::write(&tmp, data)?;
            fs::rename(&tmp, &data_path)?;
            fs::write(&fmt_tmp, format.to_string())?;
            fs::rename(&fmt_tmp, &fmt_path)?;
            Ok(())
        };
        if let Err(e) = write() {
            let _ = fs::remove_file(&tmp);
            let _ = fs::remove_file(&fmt_tmp);
            // Do not leave a half-written pin behind.
            let _ = fs::remove_file(&data_path);
            let _ = fs::remove_file(&fmt_path);
            return Err(e);
        }
        Ok(())
    }

    pub fn remove_pin(&self, uri: &str) {
        let _ = fs::remove_file(self.pinned_data_path(uri));
        let _ = fs::remove_file(self.pinned_format_path(uri));
    }

    /// Removes pinned entries whose stable key is not in `keep`.
    pub fn remove_pins_not_in(&self, keep: &std::collections::HashSet<String>) -> usize {
        let dir = self.pinned_dir();
        let Ok(read) = fs::read_dir(&dir) else {
            return 0;
        };
        let mut removed = 0;
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("ogg") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if keep.contains(stem) {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                removed += 1;
                let _ = fs::remove_file(path.with_extension("fmt"));
            }
        }
        removed
    }

    fn prune(&self) {
        let mut entries: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let Ok(read) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut total = 0u64;
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("ogg") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total = total.saturating_add(meta.len());
            entries.push((modified, meta.len(), path));
        }
        if total <= self.max_bytes {
            return;
        }
        entries.sort_by_key(|(t, _, _)| *t);
        for (_, len, path) in entries {
            if total <= self.max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
                let fmt = path.with_extension("fmt");
                let _ = fs::remove_file(fmt);
            }
        }
    }
}

#[allow(dead_code)]
pub fn cache_age(path: &Path) -> Option<Duration> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    modified.elapsed().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_prune() {
        let dir = std::env::temp_dir().join(format!(
            "rustify-cache-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cache = AudioCache::new(&dir, 1024);
        let uri = "spotify:track:abc123";
        let data = vec![7u8; 512];
        cache.put(uri, 1, &data).unwrap();
        assert_eq!(cache.get(uri).map(|(f, d)| (f, d.len())), Some((1, 512)));
        let (_, mut reader) = cache.open(uri).unwrap();
        cache.remove(uri);
        assert!(cache.open(uri).is_none());
        let mut read = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut read).unwrap();
        assert_eq!(read, data);
        drop(reader);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_audio_survives_prune_and_unpin() {
        let dir = std::env::temp_dir().join(format!(
            "rustify-cache-pin-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cache = AudioCache::new(&dir, 256);
        let uri = "spotify:track:pinned";
        let data = vec![9u8; 700];
        cache.put_pinned(uri, 2, &data).unwrap();
        assert!(cache.is_pinned(uri));
        assert_eq!(cache.get(uri).map(|(f, d)| (f, d.len())), Some((2, 700)));
        // Fill and prune the ordinary cache well past its byte limit.
        for i in 0..8 {
            let other = format!("spotify:track:fill{i}");
            cache.put(&other, 1, &vec![3u8; 600]).unwrap();
            let _ = cache.open(&other);
        }
        assert!(cache.is_pinned(uri));
        assert_eq!(cache.get(uri).map(|(f, d)| (f, d.len())), Some((2, 700)));
        // Removing the regular cache name must not touch the pinned copy.
        cache.remove(uri);
        assert!(cache.open(uri).is_some());
        cache.remove_pin(uri);
        assert!(!cache.is_pinned(uri));
        assert!(cache.open(uri).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pin_cleanup_keeps_referenced_files() {
        let dir = std::env::temp_dir().join(format!(
            "rustify-cache-pin-clean-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cache = AudioCache::new(&dir, 1024);
        let data = vec![5u8; 128];
        cache.put_pinned("spotify:track:keep", 1, &data).unwrap();
        cache.put_pinned("spotify:track:drop", 1, &data).unwrap();
        let mut keep = std::collections::HashSet::new();
        keep.insert(AudioCache::pin_key("spotify:track:keep"));
        assert_eq!(cache.remove_pins_not_in(&keep), 1);
        assert!(cache.is_pinned("spotify:track:keep"));
        assert!(!cache.is_pinned("spotify:track:drop"));
        assert!(cache.put_pinned("spotify:track:short", 1, &[0u8; 8]).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
