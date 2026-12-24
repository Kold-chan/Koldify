//! Offline playlists: pinned decrypted audio plus a saved playlist snapshot.
//!
//! The audio files live in [`AudioCache`]'s pinned directory, which is never
//! pruned by the streaming cache limit or cleared with the cache. The snapshot
//! is a small JSON file in the app data directory, used to show the playlist
//! and its tracks when the network is unavailable.

use crate::cache::AudioCache;
use crate::catalog::{
    ImageSet, LibraryItem, LibraryKind, LibraryV3, PlaylistPage, Track, COLLECTION_TRACKS_URI,
    LIKED_SONGS_PLAYLIST_ID, LIKED_SONGS_URI,
};
use crate::error::SpotifyError;
use crate::user_data;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub fn canonical_uri(uri: &str) -> String {
    if uri == LIKED_SONGS_URI || uri == LIKED_SONGS_PLAYLIST_ID {
        COLLECTION_TRACKS_URI.to_string()
    } else {
        uri.to_string()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OfflinePlaylist {
    pub uri: String,
    pub title: String,
    pub description: String,
    pub owner: String,
    pub owner_id: String,
    pub art: ImageSet,
    pub color: Option<u32>,
    pub tracks: Vec<Track>,
    pub uids: Vec<String>,
    pub total_tracks: u64,
    pub total_ms: u64,
}

impl From<&PlaylistPage> for OfflinePlaylist {
    fn from(p: &PlaylistPage) -> Self {
        Self {
            uri: canonical_uri(&p.uri),
            title: p.title.clone(),
            description: p.description.clone(),
            owner: p.owner.clone(),
            owner_id: p.owner_id.clone(),
            art: p.art.clone(),
            color: p.color,
            tracks: p.tracks.clone(),
            uids: p.uids.clone(),
            total_tracks: p.total_tracks,
            total_ms: p.total_ms,
        }
    }
}

impl OfflinePlaylist {
    pub fn to_page(&self) -> PlaylistPage {
        PlaylistPage {
            uri: self.uri.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            owner: self.owner.clone(),
            owner_id: self.owner_id.clone(),
            art: self.art.clone(),
            color: self.color,
            tracks: self.tracks.clone(),
            uids: self.uids.clone(),
            total_tracks: self.total_tracks.max(self.tracks.len() as u64),
            total_ms: if self.total_ms > 0 {
                self.total_ms
            } else {
                self.tracks.iter().map(|t| t.duration_ms).sum()
            },
        }
    }

    /// Playable track URIs in playlist order, without duplicates or local files.
    pub fn download_uris(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for t in &self.tracks {
            if !t.playable
                || t.uri.is_empty()
                || !t.uri.starts_with("spotify:")
                || crate::local_files::is_local_uri(&t.uri)
            {
                continue;
            }
            if seen.insert(t.uri.clone()) {
                out.push(t.uri.clone());
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OfflineManifest {
    pub playlists: HashMap<String, OfflinePlaylist>,
}

impl OfflineManifest {
    pub fn default_path() -> PathBuf {
        user_data::data_dir().join("downloads.json")
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn load_default() -> Self {
        Self::load(&Self::default_path())
    }

    pub fn save(&self, path: &Path) -> Result<(), SpotifyError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn save_default(&self) -> Result<(), SpotifyError> {
        self.save(&Self::default_path())
    }

    pub fn is_empty(&self) -> bool {
        self.playlists.is_empty()
    }

    pub fn get(&self, uri: &str) -> Option<&OfflinePlaylist> {
        let key = canonical_uri(uri);
        self.playlists
            .get(&key)
            .or_else(|| self.playlists.get(uri))
    }

    pub fn insert(&mut self, mut playlist: OfflinePlaylist) {
        playlist.uri = canonical_uri(&playlist.uri);
        self.playlists.insert(playlist.uri.clone(), playlist);
    }

    pub fn remove_playlist_and_unpin(
        &mut self,
        uri: &str,
        cache: &AudioCache,
    ) -> Option<OfflinePlaylist> {
        let key = canonical_uri(uri);
        let removed = self
            .playlists
            .remove(&key)
            .or_else(|| self.playlists.remove(uri))?;
        let keep = self.referenced_pin_keys();
        for track in &removed.tracks {
            if track.uri.is_empty() {
                continue;
            }
            if !keep.contains(&AudioCache::pin_key(&track.uri)) {
                cache.remove_pin(&track.uri);
            }
        }
        Some(removed)
    }

    fn referenced_pin_keys(&self) -> HashSet<String> {
        let mut keep = HashSet::new();
        for playlist in self.playlists.values() {
            for track in &playlist.tracks {
                if !track.uri.is_empty() {
                    keep.insert(AudioCache::pin_key(&track.uri));
                }
            }
        }
        keep
    }

    /// Removes pinned audio files that no saved playlist references any more.
    pub fn cleanup_orphans(&self, cache: &AudioCache) -> usize {
        cache.remove_pins_not_in(&self.referenced_pin_keys())
    }

    /// Drops saved playlists whose pinned audio is incomplete or missing.
    pub fn prune_missing(&mut self, cache: &AudioCache) -> bool {
        let before = self.playlists.len();
        self.playlists.retain(|_, playlist| {
            let uris = playlist.download_uris();
            !uris.is_empty() && uris.iter().all(|u| cache.is_pinned(u))
        });
        self.playlists.len() != before
    }

    /// Playlist entries shown in the library when Spotify cannot be reached.
    pub fn library(&self) -> LibraryV3 {
        let mut items: Vec<LibraryItem> = self
            .playlists
            .values()
            .map(|p| {
                let liked = p.uri == COLLECTION_TRACKS_URI;
                LibraryItem {
                    uri: p.uri.clone(),
                    kind: if liked {
                        LibraryKind::LikedSongs
                    } else {
                        LibraryKind::Playlist
                    },
                    name: p.title.clone(),
                    subtitle: if liked {
                        String::new()
                    } else {
                        p.owner.clone()
                    },
                    art: p.art.clone(),
                    color: p.color,
                    pinned: true,
                    count: Some(p.tracks.len() as u64),
                    added_at: String::new(),
                    played_at: String::new(),
                }
            })
            .collect();
        items.sort_by_cached_key(|i| i.name.to_lowercase());
        LibraryV3 {
            total_count: items.len() as u64,
            items,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::ArtistRef;

    fn track(id: &str, title: &str) -> Track {
        Track {
            uri: format!("spotify:track:{id}"),
            title: title.into(),
            artist_names: "Artist".into(),
            artists: vec![ArtistRef {
                uri: "spotify:artist:a".into(),
                name: "Artist".into(),
            }],
            duration_ms: 123_000,
            playable: true,
            ..Default::default()
        }
    }

    fn page(uri: &str, title: &str, tracks: Vec<Track>) -> PlaylistPage {
        PlaylistPage {
            uri: uri.into(),
            title: title.into(),
            owner: "You".into(),
            owner_id: "me".into(),
            uids: (0..tracks.len()).map(|i| format!("uid{i}")).collect(),
            total_tracks: tracks.len() as u64,
            total_ms: tracks.iter().map(|t| t.duration_ms).sum(),
            tracks,
            ..Default::default()
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rustify-downloads-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn roundtrip_and_library_fallback() {
        let dir = temp("roundtrip");
        let path = dir.join("downloads.json");
        let mut manifest = OfflineManifest::default();
        let p = page(
            "spotify:playlist:one",
            "Road",
            vec![track("a", "A"), track("b", "B")],
        );
        let offline = OfflinePlaylist::from(&p);
        assert_eq!(offline.download_uris().len(), 2);
        manifest.insert(offline);
        manifest.save(&path).unwrap();

        let loaded = OfflineManifest::load(&path);
        let got = loaded.get("spotify:playlist:one").expect("saved playlist");
        assert_eq!(got.title, "Road");
        let back = got.to_page();
        assert_eq!(back.tracks.len(), 2);
        assert_eq!(back.uids, vec!["uid0", "uid1"]);
        assert_eq!(back.total_tracks, 2);
        let library = loaded.library();
        assert_eq!(library.items.len(), 1);
        assert_eq!(library.items[0].name, "Road");
        assert_eq!(library.items[0].kind, LibraryKind::Playlist);
        assert!(library.items[0].pinned);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn liked_alias_and_corrupt_manifest() {
        let dir = temp("liked");
        let mut manifest = OfflineManifest::default();
        manifest.insert(OfflinePlaylist::from(&page(
            LIKED_SONGS_URI,
            "Liked Songs",
            vec![track("a", "A")],
        )));
        assert!(manifest.get(COLLECTION_TRACKS_URI).is_some());
        assert!(manifest.get(LIKED_SONGS_URI).is_some());
        assert_eq!(
            manifest.library().items[0].kind,
            LibraryKind::LikedSongs
        );
        let path = dir.join("downloads.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, b"{not json").unwrap();
        assert!(OfflineManifest::load(&path).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_playlist_keeps_shared_pins_and_cleans_orphans() {
        let dir = temp("shared");
        let cache = AudioCache::new(dir.join("audio"), 1024);
        let data = vec![4u8; 128];
        for id in ["shared", "unique", "orphan"] {
            cache
                .put_pinned(&format!("spotify:track:{id}"), 1, &data)
                .unwrap();
        }
        let mut manifest = OfflineManifest::default();
        manifest.insert(OfflinePlaylist::from(&page(
            "spotify:playlist:one",
            "One",
            vec![track("shared", "S"), track("unique", "U")],
        )));
        manifest.insert(OfflinePlaylist::from(&page(
            "spotify:playlist:two",
            "Two",
            vec![track("shared", "S")],
        )));
        assert_eq!(manifest.cleanup_orphans(&cache), 1);
        assert!(!cache.is_pinned("spotify:track:orphan"));

        manifest
            .remove_playlist_and_unpin("spotify:playlist:one", &cache)
            .expect("removed");
        assert!(cache.is_pinned("spotify:track:shared"));
        assert!(!cache.is_pinned("spotify:track:unique"));
        manifest
            .remove_playlist_and_unpin("spotify:playlist:two", &cache)
            .expect("removed");
        assert!(!cache.is_pinned("spotify:track:shared"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_missing_drops_incomplete_playlists() {
        let dir = temp("missing");
        let cache = AudioCache::new(dir.join("audio"), 1024);
        cache
            .put_pinned("spotify:track:a", 1, &vec![1u8; 128])
            .unwrap();
        let mut manifest = OfflineManifest::default();
        manifest.insert(OfflinePlaylist::from(&page(
            "spotify:playlist:good",
            "Good",
            vec![track("a", "A")],
        )));
        manifest.insert(OfflinePlaylist::from(&page(
            "spotify:playlist:bad",
            "Bad",
            vec![track("a", "A"), track("missing", "M")],
        )));
        assert!(manifest.prune_missing(&cache));
        assert!(manifest.get("spotify:playlist:good").is_some());
        assert!(manifest.get("spotify:playlist:bad").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
