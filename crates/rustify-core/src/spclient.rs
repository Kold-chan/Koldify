use crate::cache::AudioCache;
use crate::client::ApiClient;
use crate::error::SpotifyError;
use crate::playplay::{PlayPlayEngine, PLAYPLAY_TOKEN, PLAYPLAY_VERSION};
use crate::proto::{
    field_bytes, field_string, field_varint, first_bytes, first_varint, parse_fields,
};
use serde_json::Value;
use rustify_proto::endpoints::*;
use rustify_proto::{DESKTOP_VERSION, USER_AGENT as DESKTOP_USER_AGENT};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
const PLAYPLAY_APP_VERSION: &str = "130800620";
const PLAYPLAY_USER_AGENT: &str = "Spotify/130800620 Linux/0 (PC desktop)";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum AudioQuality {
    #[default]
    Auto = 0,
    Lossless = 1,
    High = 2,
    Normal = 3,
    Low = 4,
}

impl AudioQuality {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Lossless, Self::High, Self::Normal, Self::Low];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Auto)
    }

    pub fn cache_tag(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Lossless => "lossless",
            Self::High => "high",
            Self::Normal => "normal",
            Self::Low => "low",
        }
    }

    /// Audio file format ranks: 22 = FLAC 24-bit, 16 = FLAC, 2 = Ogg 320,
    /// 1 = Ogg 160, 0 = Ogg 96.
    pub fn rank(self, format: u32) -> Option<u8> {
        match self {
            Self::Auto => match format {
                22 => Some(0),
                16 => Some(1),
                2 => Some(2),
                1 => Some(3),
                0 => Some(4),
                _ => None,
            },
            Self::Lossless => match format {
                22 => Some(0),
                16 => Some(1),
                2 => Some(2),
                1 => Some(3),
                0 => Some(4),
                _ => None,
            },
            Self::High => match format {
                2 => Some(0),
                1 => Some(1),
                0 => Some(2),
                _ => None,
            },
            Self::Normal => match format {
                1 => Some(0),
                0 => Some(1),
                _ => None,
            },
            Self::Low => (format == 0).then_some(0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Lossless => "Lossless",
            Self::High => "High 320 kbps",
            Self::Normal => "Normal 160 kbps",
            Self::Low => "Low 96 kbps",
        }
    }
}

static AUDIO_QUALITY: AtomicU8 = AtomicU8::new(AudioQuality::Auto as u8);

pub fn audio_quality() -> AudioQuality {
    AudioQuality::from_index(AUDIO_QUALITY.load(Ordering::Relaxed) as usize)
}

pub fn set_audio_quality(quality: AudioQuality) {
    let previous = AUDIO_QUALITY.swap(quality as u8, Ordering::Relaxed);
    if previous != quality as u8 {
        if let Ok(mut hint) = shared_format_hint().lock() {
            *hint = None;
        }
        if let Ok(mut cache) = shared_memory_cache().lock() {
            cache.clear();
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioFileEntry {
    pub file_id: String,
    pub format: u32,
    pub size_hint: u64,
}

/// Resolved autoplay continuation for a playback context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutoplayContext {
    /// Context URI returned by context-resolve (playlist or station, may have query).
    pub uri: String,
    pub title: String,
    pub tracks: Vec<String>,
}

struct MemoryAudio {
    uri: String,
    format: u32,
    bytes: u64,
    data: Arc<Vec<u8>>,
}

#[derive(Clone)]
pub struct SpClient {
    api: ApiClient,
}

const MEMORY_CACHE_ENTRIES: usize = 3;
const MEMORY_CACHE_MAX_BYTES: u64 = 12 * 1024 * 1024;

// These caches are process-wide so the playback engine and background
// prefetch/autoplay workers share learned format hints, Client-Tokens,
// rate-limit cooldowns and pre-fetched audio even though each worker owns its
// own reqwest pool and tokio runtime.
fn shared_client_token() -> &'static Mutex<Option<(String, Instant)>> {
    static CACHE: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn shared_format_hint() -> &'static Mutex<Option<(u32, Instant)>> {
    static CACHE: OnceLock<Mutex<Option<(u32, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn shared_license_cooldown() -> &'static Mutex<Option<Instant>> {
    static CACHE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn shared_memory_cache() -> &'static Mutex<VecDeque<MemoryAudio>> {
    static CACHE: OnceLock<Mutex<VecDeque<MemoryAudio>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

// One PlayPlay VM copy at a time keeps background fetches from stacking
// several large decryption memory images.
fn shared_playplay() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

impl SpClient {
    pub fn new(api: ApiClient) -> Self {
        Self { api }
    }

    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    fn license_cooldown_remaining(&self) -> Option<Duration> {
        let guard = shared_license_cooldown().lock().ok()?;
        let until = (*guard)?;
        let now = Instant::now();
        (until > now).then(|| until - now)
    }

    fn license_rate_limited(&self) -> SpotifyError {
        if let Ok(mut guard) = shared_license_cooldown().lock() {
            *guard = Some(Instant::now() + Duration::from_secs(60));
        }
        SpotifyError::Status {
            status: 429,
            body: "PlayPlay license endpoint rate-limited this session; try again in a minute".into(),
        }
    }

    fn memory_get(&self, uri: &str) -> Option<(u32, Arc<Vec<u8>>)> {
        let mut guard = shared_memory_cache().lock().ok()?;
        let pos = guard.iter().position(|m| m.uri == uri)?;
        let item = guard.remove(pos)?;
        let out = (item.format, item.data.clone());
        guard.push_back(item);
        Some(out)
    }

    fn memory_put(&self, uri: &str, format: u32, data: &Arc<Vec<u8>>) {
        if data.len() < 64 || data.capacity() as u64 > MEMORY_CACHE_MAX_BYTES {
            return;
        }
        let Ok(mut guard) = shared_memory_cache().lock() else {
            return;
        };
        guard.retain(|m| m.uri != uri);
        guard.push_back(MemoryAudio {
            uri: uri.to_string(),
            format,
            bytes: data.capacity() as u64,
            data: data.clone(),
        });
        while guard.len() > MEMORY_CACHE_ENTRIES
            || guard.iter().map(|m| m.bytes).sum::<u64>() > MEMORY_CACHE_MAX_BYTES
        {
            guard.pop_front();
        }
    }

    fn clear_format_hint(&self) {
        if let Ok(mut guard) = shared_format_hint().lock() {
            *guard = None;
        }
    }

    /// `[verified]` GET /playlist/v2/playlist/{id}?format=json
    pub async fn playlist_v2_json(&self, playlist_id: &str) -> Result<Value, SpotifyError> {
        let id = playlist_id
            .strip_prefix("spotify:playlist:")
            .unwrap_or(playlist_id);
        let url = format!("{SPCLIENT_BASE}{PATH_PLAYLIST_V2}{id}?format=json");
        self.api.get_json(&url).await
    }

    /// `[verified]` GET /playlist/v2/user/{username}/rootlist?format=json
    pub async fn rootlist_v2_json(&self, username: &str) -> Result<Value, SpotifyError> {
        let encoded = encode_segment(username);
        let url = format!("{SPCLIENT_BASE}{PATH_ROOTLIST_V2}{encoded}/rootlist?format=json");
        self.api.get_json(&url).await
    }

    /// `[verified]` POST /playlist/v2/user/{username}/rootlist/changes
    pub async fn rootlist_changes_json(
        &self,
        username: &str,
        body: &Value,
    ) -> Result<Value, SpotifyError> {
        let encoded = encode_segment(username);
        let url =
            format!("{SPCLIENT_BASE}{PATH_ROOTLIST_V2}{encoded}{PATH_ROOTLIST_CHANGES}");
        self.api.post_json(&url, body).await
    }

    /// `[verified]` POST /playlist/v2/playlist -> `{uri, revision}`.
    pub async fn create_playlist_json(&self, body: &Value) -> Result<Value, SpotifyError> {
        let url = format!("{SPCLIENT_BASE}{PATH_PLAYLIST_CREATE}");
        self.api.post_json(&url, body).await
    }

    /// `[verified]` POST /playlist/v2/playlist/{id}/changes.
    pub async fn playlist_changes_json(
        &self,
        playlist_uri: &str,
        body: &Value,
    ) -> Result<Value, SpotifyError> {
        let id = playlist_uri
            .strip_prefix("spotify:playlist:")
            .unwrap_or(playlist_uri);
        let url = format!("{SPCLIENT_BASE}{PATH_PLAYLIST_V2}{}{PATH_PLAYLIST_CHANGES}", encode_segment(id));
        self.api.post_json(&url, body).await
    }

    /// `[verified]` POST /context-resolve/v1/autoplay with protobuf
    /// `AutoplayContextRequest{context_uri=1, recent_track_uri=2}` -> JSON.
    pub async fn autoplay_context(
        &self,
        context_uri: &str,
        recent_track_uri: &str,
    ) -> Result<AutoplayContext, SpotifyError> {
        let mut body = Vec::new();
        field_string(&mut body, 1, context_uri);
        field_string(&mut body, 2, recent_track_uri);
        let url = format!("{SPCLIENT_BASE}{PATH_CONTEXT_RESOLVE_AUTOPLAY}");
        let raw = self
            .api
            .post_bytes_with_headers(
                &url,
                body,
                &[
                    ("Content-Type", "application/x-protobuf"),
                    ("Accept", "application/json"),
                    ("App-Platform", "Win32"),
                ],
            )
            .await?;
        parse_autoplay_context(&raw)
    }

    /// `[verified]` GET /identity/v3/user/username/{username} -> protobuf bytes.
    pub async fn user_profile_proto(&self, username: &str) -> Result<Vec<u8>, SpotifyError> {
        let url = format!("{SPCLIENT_BASE}{PATH_IDENTITY_USER_USERNAME}{username}");
        self.api
            .get_bytes(&url, "application/protobuf")
            .await
    }

    /// `[verified]` GET /user-profile-view/v3/profile/{username}?playlist_limit=...
    /// -> protobuf profile (name, avatar, counts, follow state, playlists).
    pub async fn profile_view_proto(
        &self,
        username: &str,
        playlists: u32,
        artists: u32,
        episodes: u32,
    ) -> Result<Vec<u8>, SpotifyError> {
        let url = format!(
            "{SPCLIENT_BASE}{PATH_USER_PROFILE_V3}{}?playlist_limit={playlists}&artist_limit={artists}&episode_limit={episodes}",
            encode_segment(username)
        );
        self.api
            .get_bytes(&url, "application/x-protobuf")
            .await
    }

    /// `[verified]` GET /user-profile-view/v3/profile/{username}/followers -> protobuf people list.
    pub async fn profile_followers_proto(&self, username: &str) -> Result<Vec<u8>, SpotifyError> {
        let url = format!(
            "{SPCLIENT_BASE}{PATH_USER_PROFILE_V3}{}/followers",
            encode_segment(username)
        );
        self.api
            .get_bytes(&url, "application/x-protobuf")
            .await
    }

    /// `[verified]` GET /user-profile-view/v3/profile/{username}/following -> protobuf list (artists/users).
    pub async fn profile_following_proto(&self, username: &str) -> Result<Vec<u8>, SpotifyError> {
        let url = format!(
            "{SPCLIENT_BASE}{PATH_USER_PROFILE_V3}{}/following",
            encode_segment(username)
        );
        self.api
            .get_bytes(&url, "application/x-protobuf")
            .await
    }

    /// xpui playback helper: resolve audio file CDN URLs (legacy path).
    pub async fn storage_resolve_audio(
        &self,
        file_id_hex: &str,
        interactive: bool,
    ) -> Result<Value, SpotifyError> {
        let path = if interactive {
            format!("{PATH_STORAGE_RESOLVE_AUDIO}interactive/{file_id_hex}")
        } else {
            format!("{PATH_STORAGE_RESOLVE_AUDIO}{file_id_hex}")
        };
        let url = format!(
            "{SPCLIENT_BASE}{path}?version=10000000&product=9&platform=39&alt=json"
        );
        self.api.get_json(&url).await
    }

    /// `[verified]` GET storage-resolve for a concrete audio format and file id.
    pub async fn storage_resolve_audio_format(
        &self,
        format: u32,
        file_id_hex: &str,
    ) -> Result<Value, SpotifyError> {
        let url = format!(
            "{SPCLIENT_BASE}{PATH_STORAGE_RESOLVE_AUDIO}interactive/{format}/{file_id_hex}?version=10000000&product=9&platform=39&alt=json"
        );
        self.api.get_json(&url).await
    }

    /// Resolve and download an encrypted audio object from the CDN.
    pub async fn download_audio_interactive(
        &self,
        format: u32,
        file_id_hex: &str,
    ) -> Result<Vec<u8>, SpotifyError> {
        let js = self.storage_resolve_audio_format(format, file_id_hex).await?;
        let urls = js
            .get("cdnurl")
            .and_then(|v| v.as_array())
            .ok_or_else(|| SpotifyError::Status {
                status: 200,
                body: "storage-resolve response has no cdnurl array".into(),
            })?;
        let mut last = None;
        for url in urls.iter().filter_map(|u| u.as_str()) {
            match self
                .api
                .get_public_bytes(
                    url,
                    &[
                        ("User-Agent", DESKTOP_USER_AGENT),
                        ("Range", "bytes=0-"),
                    ],
                )
                .await
            {
                Ok(data) => return Ok(data),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| SpotifyError::Status {
            status: 404,
            body: "no CDN URL worked".into(),
        }))
    }

    /// Request a spclient Client-Token from clienttoken.spotify.com.
    pub async fn fetch_client_token(&self) -> Result<String, SpotifyError> {
        let device_id = crate::user_data::stable_device_id();

        let mut win = Vec::new();
        field_varint(&mut win, 1, 10);
        field_varint(&mut win, 3, 22631);
        field_varint(&mut win, 4, 2);
        field_varint(&mut win, 6, 9);
        field_varint(&mut win, 7, 34404);
        field_varint(&mut win, 8, 34404);
        field_varint(&mut win, 10, 1);

        let mut inner = Vec::new();
        field_bytes(&mut inner, 4, &win);
        let mut conn = Vec::new();
        field_bytes(&mut conn, 1, &inner);
        field_string(&mut conn, 2, &device_id);

        let mut client_data = Vec::new();
        field_string(&mut client_data, 1, DESKTOP_VERSION);
        field_string(&mut client_data, 2, CLIENT_ID);
        field_bytes(&mut client_data, 3, &conn);

        let mut req = Vec::new();
        field_varint(&mut req, 1, 1);
        field_bytes(&mut req, 2, &client_data);

        let url = "https://clienttoken.spotify.com/v1/clienttoken";
        let resp = self
            .api
            .post_bytes_with_headers(
                url,
                req,
                &[
                    ("Content-Type", "application/x-protobuf"),
                    ("Accept", "application/x-protobuf"),
                ],
            )
            .await?;
        let outer = parse_fields(&resp)?;
        let granted = first_bytes(&outer, 2).ok_or_else(|| SpotifyError::Status {
            status: 200,
            body: "clienttoken: no granted field".into(),
        })?;
        let fields = parse_fields(granted)?;
        let token = first_bytes(&fields, 1)
            .ok_or_else(|| SpotifyError::Status {
                status: 200,
                body: "clienttoken: no token field".into(),
            })
            .and_then(|b| {
                String::from_utf8(b.to_vec()).map_err(|_| SpotifyError::Status {
                    status: 200,
                    body: "clienttoken: token not utf8".into(),
                })
            })?;
        if token.is_empty() {
            return Err(SpotifyError::Status {
                status: 200,
                body: "clienttoken: empty token".into(),
            });
        }
        Ok(token)
    }

    /// Cached Client-Token lookup (valid for hours; refreshed on 401).
    pub async fn client_token_cached(&self) -> Result<String, SpotifyError> {
        if let Ok(guard) = shared_client_token().lock() {
            if let Some((token, at)) = guard.as_ref() {
                if at.elapsed() < Duration::from_secs(6 * 3600) {
                    return Ok(token.clone());
                }
            }
        }
        let token = self.fetch_client_token().await?;
        if let Ok(mut guard) = shared_client_token().lock() {
            *guard = Some((token.clone(), Instant::now()));
        }
        Ok(token)
    }

    fn invalidate_client_token(&self) {
        if let Ok(mut guard) = shared_client_token().lock() {
            *guard = None;
        }
    }

    pub(crate) async fn extended_metadata(&self, uris: &[impl AsRef<str>], kind: u64) -> Result<Vec<u8>, SpotifyError> {
        let mut query = Vec::new();
        field_varint(&mut query, 1, kind);
        let mut body = Vec::new();
        for uri in uris {
            let mut ent = Vec::new();
            field_string(&mut ent, 1, uri.as_ref());
            field_bytes(&mut ent, 2, &query);
            field_bytes(&mut body, 2, &ent);
        }
        self.api
            .post_bytes_with_headers(
                &format!("{SPCLIENT_BASE}{PATH_EXTENDED_METADATA_V0}"),
                body,
                &[
                    ("Content-Type", "application/protobuf"),
                    ("Accept", "application/protobuf"),
                    ("App-Platform", "Win32"),
                ],
            )
            .await
    }

    async fn alternative_tracks(&self, track_uri: &str) -> Result<Vec<String>, SpotifyError> {
        let raw = self.extended_metadata(&[track_uri], 10).await?;
        parse_alternatives(extension_value(&raw)?)
    }

    /// Fetch extended-metadata audio file entries (Ogg/FLAC/AAC formats).
    pub async fn audio_files_for_track(
        &self,
        track_uri: &str,
    ) -> Result<Vec<AudioFileEntry>, SpotifyError> {
        // Audio files = extension kind 5 (verified against live backend).
        let raw = self.extended_metadata(&[track_uri], 5).await?;
        let value_fields = parse_fields(extension_value(&raw)?)?;

        let mut out = Vec::new();
        for field in value_fields {
            if field.num != 1 || field.wire != 2 {
                continue;
            }
            let entry_fields = parse_fields(field.bytes)?;
            let audio_file = match first_bytes(&entry_fields, 1) {
                Some(b) => b,
                None => continue,
            };
            let af = parse_fields(audio_file)?;
            let file_id_bytes = match first_bytes(&af, 1) {
                Some(b) => b,
                None => continue,
            };
            let file_id: String = file_id_bytes.iter().map(|b| format!("{b:02x}")).collect();
            let format = first_varint(&af, 2).unwrap_or(0) as u32;
            let size_hint = first_varint(&entry_fields, 4).unwrap_or(0);
            out.push(AudioFileEntry {
                file_id,
                format,
                size_hint,
            });
        }
        if out.is_empty() {
            return Err(metadata_error("xmeta: no audio files found"));
        }
        Ok(out)
    }

    /// `[verified]` POST /playplay/v1/key/{file_id} -> 24-byte raw response.
    pub async fn playplay_license(
        &self,
        file_id_hex: &str,
        client_token: &str,
    ) -> Result<Vec<u8>, SpotifyError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut body = Vec::new();
        field_varint(&mut body, 1, PLAYPLAY_VERSION as u64);
        field_bytes(&mut body, 2, &PLAYPLAY_TOKEN);
        field_varint(&mut body, 4, 1); // INTERACTIVE (accepted for free accounts)
        field_varint(&mut body, 5, 1); // AUDIO_TRACK
        field_varint(&mut body, 6, now);
        let url = format!("{SPCLIENT_BASE}/playplay/v1/key/{file_id_hex}");
        let raw = self
            .api
            .post_bytes_with_headers(
                url.as_str(),
                body,
                &[
                    ("Client-Token", client_token),
                    ("App-Platform", "Linux"),
                    ("Spotify-App-Version", PLAYPLAY_APP_VERSION),
                    ("User-Agent", PLAYPLAY_USER_AGENT),
                    ("Content-Type", "application/x-www-form-urlencoded"),
                    ("Origin", SPCLIENT_BASE),
                ],
            )
            .await?;
        if raw.len() != 24 {
            return Err(SpotifyError::Status {
                status: 200,
                body: format!("playplay: expected 24 bytes, got {}", raw.len()),
            });
        }
        Ok(raw)
    }

    /// Full audio pipeline for one track: extended metadata -> client token ->
    /// PlayPlay license (Ogg 320 -> 160 -> 96 fallback) -> CDN -> decrypt.
    /// Withdrawn or replaced releases that refuse every format fall back to
    /// Spotify's alternative track versions from extended metadata.
    pub async fn fetch_decrypted_ogg(
        &self,
        track_uri: &str,
    ) -> Result<(u32, Vec<u8>), SpotifyError> {
        let refused = match self.fetch_release(track_uri).await {
            Err(e) if is_forbidden(&e) => e,
            result => return result,
        };
        for uri in self.alternative_tracks(track_uri).await.unwrap_or_default() {
            match self.fetch_release(&uri).await {
                Ok(audio) => return Ok(audio),
                Err(e @ SpotifyError::Status { status: 429, .. }) => return Err(e),
                Err(_) => {}
            }
        }
        Err(refused)
    }

    async fn fetch_release(
        &self,
        track_uri: &str,
    ) -> Result<(u32, Vec<u8>), SpotifyError> {
        if let Some(remaining) = self.license_cooldown_remaining() {
            return Err(SpotifyError::Status {
                status: 429,
                body: format!(
                    "PlayPlay license rate-limited; retry in {}s",
                    remaining.as_secs().max(1)
                ),
            });
        }
        crate::playplay::preload();
        let files = self.audio_files_for_track(track_uri).await?;
        let quality = audio_quality();
        let mut candidates: Vec<&AudioFileEntry> = files
            .iter()
            .filter(|f| quality.rank(f.format).is_some())
            .collect();
        candidates.sort_by_key(|f| quality.rank(f.format).unwrap_or(99));
        if candidates.is_empty() {
            return Err(SpotifyError::Status {
                status: 200,
                body: "no supported audio format for the selected streaming quality".into(),
            });
        }
        // Remember the last playable format (free accounts only license 160/96).
        // Move it to the front and overlap its license request with the CDN
        // download; on a fresh session the first track still probes 320 -> 160.
        let preferred = shared_format_hint()
            .lock()
            .ok()
            .and_then(|g| *g)
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(6 * 3600))
            .map(|(f, _)| f);
        if let Some(pref) = preferred {
            if let Some(pos) = candidates.iter().position(|c| c.format == pref) {
                let c = candidates.remove(pos);
                candidates.insert(0, c);
            }
        }
        let mut retried_client_token = false;
        let mut retried_auth = false;
        let (chosen, license, predownloaded) = loop {
            let mut order: Vec<&AudioFileEntry> = candidates.clone();
            let mut picked = None;
            let mut last_err = None;
            let mut all_forbidden = true;
            let mut retry_token = false;
            while !order.is_empty() {
                let candidate = order[0];
                let fast = preferred == Some(candidate.format);
                let client_token = self.client_token_cached().await?;
                let (license_res, predownload) = if fast {
                    let (license_res, download_res) = tokio::join!(
                        self.playplay_license(&candidate.file_id, &client_token),
                        self.download_audio_interactive(candidate.format, &candidate.file_id)
                    );
                    (license_res, Some(download_res))
                } else {
                    (
                        self.playplay_license(&candidate.file_id, &client_token)
                            .await,
                        None,
                    )
                };
                match license_res {
                    Ok(license) => {
                        let predownloaded = match predownload {
                            Some(Ok(bytes)) => Some(bytes),
                            Some(Err(e)) => {
                                self.clear_format_hint();
                                all_forbidden = false;
                                last_err = Some(e);
                                order.remove(0);
                                continue;
                            }
                            None => None,
                        };
                        picked = Some((candidate, license, predownloaded));
                        break;
                    }
                    Err(e) => {
                        let status = match &e {
                            SpotifyError::Status { status, .. } => *status,
                            _ => 0,
                        };
                        if status == 429 {
                            return Err(self.license_rate_limited());
                        }
                        if status == 403 {
                            self.clear_format_hint();
                            last_err = Some(e);
                            order.remove(0);
                            continue;
                        }
                        if status == 401 {
                            self.invalidate_client_token();
                            if !retried_client_token {
                                retried_client_token = true;
                                retry_token = true;
                                last_err = Some(e);
                                break;
                            }
                        }
                        all_forbidden = false;
                        last_err = Some(e);
                        order.remove(0);
                        break;
                    }
                }
            }
            if let Some(selected) = picked {
                break selected;
            }
            if retry_token {
                continue;
            }
            // A token invalidated by another Spotify process can come back as
            // 403 on every format. Refresh once and retry all formats before
            // reporting the track as restricted.
            if all_forbidden && !retried_auth && self.api.force_refresh().await {
                retried_auth = true;
                continue;
            }
            let err = last_err.unwrap_or_else(|| SpotifyError::Status {
                status: 200,
                body: "no playable Ogg format".into(),
            });
            return Err(err);
        };
        let mut enc = match predownloaded {
            Some(bytes) => bytes,
            None => {
                self.download_audio_interactive(chosen.format, &chosen.file_id)
                    .await?
            }
        };
        {
            let _playplay = shared_playplay()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut engine = PlayPlayEngine::new()
                .map_err(|e| SpotifyError::Io(std::io::Error::other(e.to_string())))?;
            let key = engine
                .derive(&license)
                .map_err(|e| SpotifyError::Io(std::io::Error::other(e.to_string())))?;
            engine
                .init_cipher(&key)
                .map_err(|e| SpotifyError::Io(std::io::Error::other(e.to_string())))?;
            engine
                .decrypt(0, &mut enc)
                .map_err(|e| SpotifyError::Io(std::io::Error::other(e.to_string())))?;
        }
        if let Ok(mut guard) = shared_format_hint().lock() {
            *guard = Some((chosen.format, Instant::now()));
        }
        // Some Spotify Ogg objects carry trailing container padding; decode
        // handles trimming, but keep decryption output byte-exact here.
        Ok((chosen.format, enc))
    }

    /// Keep a small shared fallback for callers without a writable disk cache.
    pub async fn fetch_decrypted_ogg_cached(
        &self,
        track_uri: &str,
        cache: Option<&AudioCache>,
    ) -> Result<(u32, Arc<Vec<u8>>), SpotifyError> {
        if let Some(hit) = self.memory_get(track_uri) {
            return Ok(hit);
        }
        if let Some(cache) = cache {
            if let Some((format, data)) = cache.get(track_uri) {
                return Ok((format, Arc::new(data)));
            }
        }
        let (format, data) = self.fetch_decrypted_ogg(track_uri).await?;
        let data = Arc::new(data);
        if !cache.is_some_and(|c| c.put(track_uri, format, &data).is_ok()) {
            self.memory_put(track_uri, format, &data);
        }
        Ok((format, data))
    }

    /// Official track relinking. Returns the playable audio track URI when
    /// Spotify maps a track to another edition (e.g. explicit -> clean), or
    /// provides a separate video version alongside the audio track.
    pub async fn resolved_track_uri(&self, uri: &str) -> Option<String> {
        if !uri.starts_with("spotify:track:") {
            return None;
        }
        let url = format!(
            "{SPCLIENT_BASE}{PATH_TRACK_PLAYBACK_MEDIA}{}?manifestFileFormat=file_ids_mp3",
            encode_segment(uri)
        );
        let v = self.api.get_json(&url).await.ok()?;
        playback_audio_uri(&v, uri)
    }
}

fn is_forbidden(e: &SpotifyError) -> bool {
    matches!(e, SpotifyError::Status { status: 403, .. })
}

fn metadata_error(msg: &'static str) -> SpotifyError {
    SpotifyError::Status {
        status: 200,
        body: msg.into(),
    }
}

fn extension_value(raw: &[u8]) -> Result<&[u8], SpotifyError> {
    let mut value = raw;
    for (field, missing) in [
        (2, "xmeta: no outer field2"),
        (3, "xmeta: no extension field3"),
        (3, "xmeta: no extension payload"),
        (2, "xmeta: no value field2"),
    ] {
        value = first_bytes(&parse_fields(value)?, field).ok_or_else(|| metadata_error(missing))?;
    }
    Ok(value)
}

fn parse_alternatives(track: &[u8]) -> Result<Vec<String>, SpotifyError> {
    let mut out = Vec::new();
    for field in parse_fields(track)? {
        if field.num != 13 || field.wire != 2 {
            continue;
        }
        if let Some(uri) = first_bytes(&parse_fields(field.bytes)?, 1).and_then(track_uri_from_gid) {
            out.push(uri);
        }
    }
    Ok(out)
}

fn track_uri_from_gid(gid: &[u8]) -> Option<String> {
    const DIGITS: &[u8; 62] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut n = u128::from_be_bytes(gid.try_into().ok()?);
    let mut id = [0u8; 22];
    for c in id.iter_mut().rev() {
        *c = DIGITS[(n % 62) as usize];
        n /= 62;
    }
    Some(format!("spotify:track:{}", std::str::from_utf8(&id).ok()?))
}

/// Picks the audio track from a track-playback media response. Video versions
/// (music videos) sit next to the audio track with `track_type: "VIDEO"` and
/// must never be selected for playback; their audio can have extra intro/outro.
fn playback_audio_uri(v: &Value, uri: &str) -> Option<String> {
    let media = v.get("media")?.as_object()?;
    // A linked music video can have a longer intro/outro even when its
    // own item omits track_type. Check both the map key and resolved URI.
    let videos: std::collections::HashSet<_> = media.values()
        .filter_map(|entry| entry.get("video_version_uri")?.as_str())
        .collect();
    let mut audio = None;
    let mut fallback = None;
    for (key, entry) in media {
        let item = entry.get("item").unwrap_or(entry);
        let kind = item.get("track_type").and_then(Value::as_str).unwrap_or("");
        if kind == "VIDEO" {
            continue;
        }
        let resolved = item
            .pointer("/metadata/uri")
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
            .unwrap_or(key.as_str());
        if videos.contains(key.as_str()) || videos.contains(resolved) {
            continue;
        }
        if kind == "AUDIO" {
            if resolved == uri {
                return None;
            }
            audio.get_or_insert(resolved);
        } else if fallback.is_none() || resolved == uri {
            fallback = Some(resolved);
        }
    }
    audio.or(fallback).filter(|r| *r != uri).map(str::to_string)
}

/// Parses the JSON returned by `/context-resolve/v1/autoplay`.
pub fn parse_autoplay_context(raw: &[u8]) -> Result<AutoplayContext, SpotifyError> {
    let v: Value = serde_json::from_slice(raw)?;
    let uri = v
        .get("uri")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let title = v
        .pointer("/metadata/context_description")
        .and_then(Value::as_str)
        .or_else(|| {
            v.pointer("/metadata/context_long_description")
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_string();
    let mut tracks = Vec::new();
    if let Some(pages) = v.get("pages").and_then(Value::as_array) {
        for page in pages {
            let Some(items) = page.get("tracks").and_then(Value::as_array) else {
                continue;
            };
            for item in items {
                let Some(t) = item.get("uri").and_then(Value::as_str) else {
                    continue;
                };
                if t.starts_with("spotify:track:") && !tracks.iter().any(|u| u == t) {
                    tracks.push(t.to_string());
                }
            }
        }
    }
    if tracks.is_empty() {
        return Err(SpotifyError::Status {
            status: 200,
            body: "autoplay context returned no tracks".into(),
        });
    }
    Ok(AutoplayContext { uri, title, tracks })
}

fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_autoplay_context_tracks_in_order() {
        let raw = br#"{
            "uri": "spotify:playlist:pl?prev_uris=t0&autoplay=true",
            "metadata": {"context_description": "Autoplay Mix"},
            "pages": [
                {"tracks": [
                    {"uri": "spotify:track:t1"},
                    {"uri": "spotify:episode:e1"},
                    {"uri": "spotify:track:t2"},
                    {"uri": "spotify:track:t1"}
                ]},
                {"tracks": [{"uri": "spotify:track:t3"}]}
            ]
        }"#;
        let ctx = parse_autoplay_context(raw).expect("autoplay");
        assert_eq!(ctx.uri, "spotify:playlist:pl?prev_uris=t0&autoplay=true");
        assert_eq!(ctx.title, "Autoplay Mix");
        assert_eq!(
            ctx.tracks,
            vec!["spotify:track:t1", "spotify:track:t2", "spotify:track:t3"]
        );
    }

    #[test]
    fn rejects_empty_autoplay_context() {
        let raw = br#"{"uri": "spotify:station:track:x", "pages": [{"tracks": []}]}"#;
        assert!(parse_autoplay_context(raw).is_err());
    }

    #[test]
    fn playback_media_prefers_audio_over_video_version() {
        let v = serde_json::json!({
            "media": {
                "spotify:track:video": {
                    "item": {
                        "track_type": "VIDEO",
                        "metadata": {"uri": "spotify:track:video"}
                    },
                    "video_version_uri": null
                },
                "spotify:track:audio": {
                    "item": {
                        "track_type": "AUDIO",
                        "metadata": {"uri": "spotify:track:audio"}
                    },
                    "video_version_uri": "spotify:track:video"
                }
            }
        });
        assert_eq!(playback_audio_uri(&v, "spotify:track:audio"), None);
        assert_eq!(
            playback_audio_uri(&v, "spotify:track:relinked"),
            Some("spotify:track:audio".into())
        );
        let video_only = serde_json::json!({
            "media": {
                "spotify:track:video": {
                    "item": {
                        "track_type": "VIDEO",
                        "metadata": {"uri": "spotify:track:video"}
                    }
                }
            }
        });
        assert_eq!(playback_audio_uri(&video_only, "spotify:track:video"), None);
    }

    #[test]
    fn playback_media_skips_untyped_video_by_key_or_metadata() {
        let v = serde_json::json!({
            "media": {
                "spotify:track:a": {"item": {"metadata": {"uri": "spotify:track:clip"}}},
                "spotify:track:b": {"item": {"metadata": {"uri": "spotify:track:a"}}},
                "spotify:track:song": {"video_version_uri": "spotify:track:a"}
            }
        });
        assert_eq!(
            playback_audio_uri(&v, "spotify:track:original").as_deref(),
            Some("spotify:track:song")
        );
    }

    #[test]
    fn playback_media_keeps_requested_audio_among_multiple_versions() {
        let v = serde_json::json!({
            "media": {
                "spotify:track:alternate": {"track_type": "AUDIO"},
                "spotify:track:song": {"track_type": "AUDIO"}
            }
        });
        assert_eq!(playback_audio_uri(&v, "spotify:track:song"), None);
        assert_eq!(playback_audio_uri(&v, "spotify:track:alternate"), None);
    }

    #[test]
    fn reads_alternative_releases_from_track_metadata() {
        let gid = |id: &str| {
            let digits = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
            id.chars()
                .fold(0u128, |n, c| n * 62 + digits.find(c).unwrap() as u128)
                .to_be_bytes()
        };
        let mut alternative = Vec::new();
        field_bytes(&mut alternative, 1, &gid("4UgQtwlW2Kd6fyv3y6DQ3e"));
        let mut invalid = Vec::new();
        field_bytes(&mut invalid, 1, &[1, 2, 3]);
        let mut track = Vec::new();
        field_bytes(&mut track, 1, &gid("2LtCEKs68u3RpNh4wybCF8"));
        field_string(&mut track, 2, "Hotel");
        field_bytes(&mut track, 13, &invalid);
        field_bytes(&mut track, 13, &alternative);
        assert_eq!(
            parse_alternatives(&track).unwrap(),
            vec!["spotify:track:4UgQtwlW2Kd6fyv3y6DQ3e"]
        );
        assert_eq!(track_uri_from_gid(&[0; 16]).unwrap(), format!("spotify:track:{}", "0".repeat(22)));
    }

    #[test]
    fn quality_format_ranks() {
        assert_eq!(AudioQuality::Auto.rank(22), Some(0));
        assert_eq!(AudioQuality::Auto.rank(0), Some(4));
        assert_eq!(AudioQuality::Lossless.rank(16), Some(1));
        assert_eq!(AudioQuality::Lossless.rank(2), Some(2));
        assert_eq!(AudioQuality::Lossless.rank(0), Some(4));
        assert_eq!(AudioQuality::High.rank(2), Some(0));
        assert_eq!(AudioQuality::High.rank(16), None);
        assert_eq!(AudioQuality::Normal.rank(0), Some(1));
        assert_eq!(AudioQuality::Low.rank(0), Some(0));
        assert_eq!(AudioQuality::Low.rank(1), None);
        assert_eq!(AudioQuality::from_index(2), AudioQuality::High);
        assert_eq!(AudioQuality::High.cache_tag(), "high");
    }

    #[tokio::test]
    async fn pinned_download_is_read_without_network_or_auth() {
        let dir = std::env::temp_dir().join(format!(
            "rustify-spclient-pin-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = AudioCache::new(&dir, 1024);
        let uri = "spotify:track:pinned-offline";
        let data = vec![6u8; 256];
        cache.put_pinned(uri, 2, &data).unwrap();
        let sp = SpClient::new(ApiClient::new(""));
        let (format, out) = sp
            .fetch_decrypted_ogg_cached(uri, Some(&cache))
            .await
            .expect("pinned audio");
        assert_eq!(format, 2);
        assert_eq!(&*out, &data);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
