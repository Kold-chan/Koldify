//! Self-contained background player service: context/queue/shuffle/repeat state,
//! audio fetching/caching/decoding and output. UI layers only send commands and
//! read immutable snapshots.

mod ab_repeat;
pub use ab_repeat::{AbRepeat, AbRepeatAction, MIN_AB_GAP_MS};

use rustify_audio::{DecodedAudio, Player as AudioOutput, StreamDecoder};
pub use rustify_audio::{EQ_BANDS, EQ_FREQUENCIES, EQ_MAX_DB};
pub use rustify_audio::{Blend, EqBlend, FilterBlend, VolumeBlend};
pub use rustify_audio::{eq::{EqConfig, EqEffect, EqShared, BASIC, PRO_FREQ}, Spectrum};
use rustify_core::catalog::{self, Track};
use rustify_core::{ApiClient, AudioCache, AuthSession, SpClient, SpotifyError};

/// How many consecutive license-restricted tracks auto-advance may skip before
/// stopping with the last error.
const MAX_AUTO_SKIPS: u8 = 8;

/// How long before a blend the next song is fetched, and how long before its decoder starts.
const BLEND_FETCH_MS: u64 = 20_000;
const BLEND_OPEN_MS: u64 = 8_000;

/// What mixers show next to the volume of the stream.
fn stream_title(track: &Track) -> String {
    match track.artist_names.as_str() {
        "" => track.title.clone(),
        artists => format!("{artists} - {}", track.title),
    }
}

fn license_restricted(err: &SpotifyError) -> bool {
    matches!(err, SpotifyError::Status { status, .. } if *status == 403)
}

/// Typical tracks are decoded from memory so disk contention cannot stall the
/// playback worker; long files above the limit stay file-backed.
const CACHE_MEMORY_LIMIT: u64 = 64 * 1024 * 1024;

fn cached_decoder(mut file: std::fs::File) -> Result<StreamDecoder, String> {
    use std::io::{Read, Seek, SeekFrom};
    let len = file.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
    if len <= CACHE_MEMORY_LIMIT {
        let mut bytes = Vec::with_capacity(len as usize);
        if file.read_to_end(&mut bytes).is_ok() {
            return StreamDecoder::audio(Arc::new(bytes));
        }
        if file.seek(SeekFrom::Start(0)).is_err() {
            return Err("audio cache seek failed".into());
        }
    }
    StreamDecoder::cached(file)
}

fn relinked_uris() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<String, String>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn known_relink(uri: &str) -> Option<String> {
    relinked_uris().lock().ok()?.get(uri).cloned()
}

async fn resolve_track_uri(sp: &SpClient, uri: &str) -> String {
    if !uri.starts_with("spotify:track:") {
        return uri.to_string();
    }
    if let Some(resolved) = known_relink(uri) {
        return resolved;
    }
    let resolved = sp.resolved_track_uri(uri).await;
    if let Some(resolved) = resolved {
        if let Ok(mut guard) = relinked_uris().lock() {
            guard.insert(uri.to_string(), resolved.clone());
            guard.insert(resolved.clone(), resolved.clone());
        }
        return resolved;
    }
    uri.to_string()
}
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    Context,
    Track,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpcomingSource {
    /// Index in the user queue (`play next` / `add to queue`).
    UserQueue(usize),
    /// Index in the active playback context.
    Context(usize),
    /// Index in the autoplay continuation appended after the context.
    Autoplay(usize),
}

#[derive(Clone, Debug)]
pub struct UpcomingItem {
    pub source: UpcomingSource,
    pub track: Track,
}

#[derive(Clone)]
pub struct PlayerState {
    pub now_playing: Option<Track>,
    pub context_uri: String,
    pub context_label: String,
    pub context_len: usize,
    pub context_revision: u64,
    pub context_index: usize,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub auto_advance: bool,
    pub audio_loading: bool,
    pub playing: bool,
    pub paused: bool,
    /// Two songs sound, one going over into the other.
    pub mixing: bool,
    pub position_ms: u64,
    /// Changes on every track start, even for two occurrences of the same URI.
    pub playback_generation: u64,
    pub ab_repeat: AbRepeat,
    /// The current output supports the existing seek path.
    pub ab_repeat_available: bool,
    pub duration_ms: u64,
    pub volume: f32,
    pub finished_serial: u64,
    /// Manual Next reached the end without a playable continuation.
    pub empty_next_serial: u64,
    pub error_serial: u64,
    pub error: Option<String>,
    pub format_label: String,
    /// What the last track was played through. Empty before the first one.
    pub audio_backend: &'static str,
    pub dj_level: f32,
    pub upcoming: Arc<Vec<UpcomingItem>>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            now_playing: None,
            context_uri: String::new(),
            context_label: String::new(),
            context_len: 0,
            context_revision: 0,
            context_index: 0,
            shuffle: false,
            repeat: RepeatMode::Off,
            auto_advance: true,
            audio_loading: false,
            playing: false,
            paused: false,
            mixing: false,
            position_ms: 0,
            playback_generation: 0,
            ab_repeat: AbRepeat::Off,
            ab_repeat_available: false,
            duration_ms: 0,
            volume: 0.8,
            finished_serial: 0,
            empty_next_serial: 0,
            error_serial: 0,
            error: None,
            format_label: String::new(),
            audio_backend: "",
            dj_level: 0.,
            upcoming: Arc::new(Vec::new()),
        }
    }
}

impl PlayerState {
    pub fn is_playing(&self) -> bool {
        self.playing && !self.paused && self.now_playing.is_some()
    }

    fn ab_output_available(&self, duration_ms: u64) -> bool {
        duration_ms >= MIN_AB_GAP_MS && self.now_playing.as_ref().is_some_and(|t| t.narration.is_none())
    }

    pub fn is_context_active(&self, uri: &str) -> bool {
        self.context_uri == uri && self.now_playing.is_some()
    }
}

/// Commands accepted by the player service.
pub enum PlayerCommand {
    PlayContext {
        label: String,
        uri: String,
        tracks: Vec<Track>,
        start: usize,
    },
    PlayTrack(Track),
    Prefetch(String),
    TogglePause,
    SetPaused(bool),
    Transfer {
        label: String,
        uri: String,
        tracks: Vec<Track>,
        index: usize,
        position_ms: u64,
        paused: bool,
    },
    Next,
    Previous,
    SeekMs(u64),
    SetAbRepeat { generation: u64, action: AbRepeatAction },
    SetVolume(f32),
    SetEqualizer {
        enabled: bool,
        gains: [f32; EQ_BANDS],
    },
    ToggleShuffle,
    SetShuffle(bool),
    CycleRepeat,
    SetRepeat(RepeatMode),
    SetAutoAdvance(bool),
    /// How the songs of a context go over into each other, by the uris of the outgoing and the
    /// incoming one. An empty map turns it off.
    SetMix { context_uri: String, blends: HashMap<(String, String), Blend> },
    SetBlockedArtists(Vec<String>),
    SetOutput(Option<String>),
    ClearQueue,
    PlayNext(Track),
    AddToQueue(Track),
    /// Plays the item at this index of the published `upcoming` snapshot.
    PlayUpcoming(usize),
    /// Moves a track within the user queue, context order or autoplay tail.
    MoveUpcoming { from: usize, to: usize },
    AppendDj { revision: u64, tracks: Vec<Track> },
    SkipDjSpeech(bool),
    Stop,
    /// Replaces the context/volume without starting playback (used for restore).
    Restore {
        label: String,
        uri: String,
        tracks: Vec<Track>,
        index: usize,
        position_ms: u64,
        volume: f32,
    },
}

/// A handle to the background player service.
#[derive(Clone)]
pub struct Player {
    eq: Arc<EqShared>,
    tx: Sender<PlayerCommand>,
    shared: Arc<Mutex<Arc<PlayerState>>>,
}

impl Player {
    pub fn outputs() -> Vec<(String, String)> {
        AudioOutput::outputs()
    }
    pub fn spawn(session: AuthSession) -> Self {
        Self::spawn_with(session, AudioCache::default_dir())
    }

    pub fn spawn_with(session: AuthSession, cache: AudioCache) -> Self {
        let (tx, rx) = mpsc::channel::<PlayerCommand>();
        let shared = Arc::new(Mutex::new(Arc::new(PlayerState::default())));
        let shared2 = shared.clone();
        let eq = Arc::new(EqShared::new());
        let output_eq = eq.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("player runtime");
            let api = ApiClient::from_session(&session);
            let sp = SpClient::new(api);
            let engine = Engine::new(shared2, rx, sp, session, cache, rt, output_eq);
            engine.run();
        });
        Self { tx, shared, eq }
    }

    /// Cheap snapshot of the full player state.
    pub fn snapshot(&self) -> Arc<PlayerState> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn send(&self, cmd: PlayerCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn play_context(&self, label: String, uri: String, tracks: Vec<Track>, start: usize) {
        self.send(PlayerCommand::PlayContext {
            label,
            uri,
            tracks,
            start,
        });
    }

    pub fn play_track(&self, track: Track) {
        self.send(PlayerCommand::PlayTrack(track));
    }

    pub fn prefetch(&self, uri: &str) {
        if !uri.is_empty() {
            self.send(PlayerCommand::Prefetch(uri.to_string()));
        }
    }

    pub fn toggle_pause(&self) {
        self.send(PlayerCommand::TogglePause);
    }

    pub fn next(&self) {
        self.send(PlayerCommand::Next);
    }

    pub fn previous(&self) {
        self.send(PlayerCommand::Previous);
    }

    pub fn seek_ms(&self, ms: u64) {
        self.send(PlayerCommand::SeekMs(ms));
    }

    pub fn set_volume(&self, volume: f32) {
        self.send(PlayerCommand::SetVolume(volume));
    }

    pub fn set_equalizer(&self, enabled: bool, gains: [f32; EQ_BANDS]) {
        self.eq.set(enabled, &gains);
    }

    pub fn equalizer(&self) -> &EqShared {
        &self.eq
    }

    pub fn toggle_shuffle(&self) {
        self.send(PlayerCommand::ToggleShuffle);
    }

    pub fn set_shuffle(&self, on: bool) {
        self.send(PlayerCommand::SetShuffle(on));
    }

    pub fn cycle_repeat(&self) {
        self.send(PlayerCommand::CycleRepeat);
    }

    pub fn set_repeat(&self, mode: RepeatMode) {
        self.send(PlayerCommand::SetRepeat(mode));
    }

    pub fn set_auto_advance(&self, on: bool) {
        self.send(PlayerCommand::SetAutoAdvance(on));
    }

    pub fn set_blocked_artists(&self, artists: Vec<String>) {
        self.send(PlayerCommand::SetBlockedArtists(artists));
    }

    pub fn play_next(&self, track: Track) {
        self.send(PlayerCommand::PlayNext(track));
    }

    pub fn add_to_queue(&self, track: Track) {
        self.send(PlayerCommand::AddToQueue(track));
    }

    pub fn play_upcoming(&self, index: usize) {
        self.send(PlayerCommand::PlayUpcoming(index));
    }

    pub fn move_upcoming(&self, from: usize, to: usize) {
        self.send(PlayerCommand::MoveUpcoming { from, to });
    }

    pub fn stop(&self) {
        self.send(PlayerCommand::Stop);
    }
}

/// Pure queue/context state machine, independent of audio I/O.
pub struct QueueModel {
    pub context_tracks: Vec<Track>,
    pub context_label: String,
    pub context_uri: String,
    pub context_index: usize,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    shuffle_order: Vec<usize>,
    shuffle_pos: usize,
    pub up_next: Vec<Track>,
    pub auto_advance: bool,
    autoplay_tracks: Vec<Track>,
    autoplay_next: usize,
    autoplay_current: Option<usize>,
    seen_uris: HashSet<String>,
    before_dj: Option<(bool, RepeatMode, bool)>,
    revision: u64,
    skip_dj_speech: bool,
    blocked_artists: HashSet<String>,
    mix_context: String,
    blends: HashMap<(String, String), Blend>,
}

impl Default for QueueModel {
    fn default() -> Self {
        Self {
            context_tracks: Vec::new(),
            context_label: String::new(),
            context_uri: String::new(),
            context_index: 0,
            shuffle: false,
            repeat: RepeatMode::Off,
            shuffle_order: Vec::new(),
            shuffle_pos: 0,
            up_next: Vec::new(),
            auto_advance: true,
            autoplay_tracks: Vec::new(),
            autoplay_next: 0,
            autoplay_current: None,
            seen_uris: HashSet::new(),
            before_dj: None,
            revision: 0,
            skip_dj_speech: false,
            blocked_artists: HashSet::new(),
            mix_context: String::new(),
            blends: HashMap::new(),
        }
    }
}

fn time_seed(extra: usize) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    nanos ^ ((extra as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) ^ 0xA5A5_5A5A_1234_5678
}

fn shuffle_with_seed(len: usize, first: usize, mut seed: u64) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let first = first.min(len - 1);
    let mut rest: Vec<usize> = (0..len).filter(|i| *i != first).collect();
    for i in (1..rest.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let j = (seed as usize) % (i + 1);
        rest.swap(i, j);
    }
    let mut order = Vec::with_capacity(len);
    order.push(first);
    order.extend(rest);
    order
}

impl QueueModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_blocked_artists(&mut self, artists: Vec<String>) {
        self.blocked_artists = artists.into_iter().collect();
    }

    fn is_blocked(&self, track: &Track) -> bool {
        track
            .artists
            .iter()
            .any(|a| !a.uri.is_empty() && self.blocked_artists.contains(&a.uri))
    }

    pub fn set_context(&mut self, label: String, uri: String, tracks: Vec<Track>, start: usize) {
        if tracks.is_empty() {
            return;
        }
        let len = tracks.len();
        let mut start = start.min(len - 1);
        if uri == rustify_core::dj::URI {
            if self.skip_dj_speech {
                start = (start..len).find(|i| tracks[*i].narration.is_none()).unwrap_or(start);
            }
            self.before_dj.get_or_insert((self.shuffle, self.repeat, self.auto_advance));
            self.shuffle = false;
            self.repeat = RepeatMode::Off;
            self.auto_advance = true;
        } else if let Some((shuffle, repeat, advance)) = self.before_dj.take() {
            self.shuffle = shuffle;
            self.repeat = repeat;
            self.auto_advance = advance;
        }
        self.revision = self.revision.wrapping_add(1);
        self.context_tracks = tracks;
        self.context_label = label;
        self.context_uri = uri;
        self.context_index = start;
        self.up_next.clear();
        self.autoplay_tracks.clear();
        self.autoplay_next = 0;
        self.autoplay_current = None;
        self.seen_uris.clear();
        for t in &self.context_tracks {
            if !t.uri.is_empty() {
                self.seen_uris.insert(t.uri.clone());
            }
        }
        self.reset_shuffle(start);
    }

    pub fn set_single(&mut self, track: Track) {
        self.set_context("Single".into(), String::new(), vec![track], 0);
    }

    fn append_dj(&mut self, revision: u64, tracks: Vec<Track>) {
        if self.context_uri != rustify_core::dj::URI || self.revision != revision {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        // Keep a short rewind history without retaining hours of narration.
        let drop_count = self.context_index.saturating_sub(32);
        self.context_tracks.drain(..drop_count);
        self.context_index -= drop_count;
        self.context_tracks.extend(tracks);
    }

    /// Appends an autoplay continuation, skipping tracks already seen in this
    /// context/continuation. Returns the number of newly added tracks.
    pub fn append_autoplay(&mut self, tracks: Vec<Track>) -> usize {
        let mut added = 0;
        for t in tracks {
            if t.uri.is_empty() || self.is_blocked(&t) || !self.seen_uris.insert(t.uri.clone()) {
                continue;
            }
            self.autoplay_tracks.push(t);
            added += 1;
        }
        added
    }

    fn reset_shuffle(&mut self, first: usize) {
        if self.shuffle && !self.context_tracks.is_empty() {
            self.shuffle_order =
                shuffle_with_seed(self.context_tracks.len(), first, time_seed(first));
            self.shuffle_pos = 0;
        } else {
            self.shuffle_order.clear();
            self.shuffle_pos = 0;
        }
    }

    pub fn current_track(&self) -> Option<Track> {
        if let Some(t) = self
            .autoplay_current
            .and_then(|i| self.autoplay_tracks.get(i))
        {
            return Some(t.clone());
        }
        self.context_tracks.get(self.context_index).cloned()
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }
        self.shuffle = on;
        self.reset_shuffle(self.context_index);
    }

    pub fn toggle_shuffle(&mut self) {
        self.set_shuffle(!self.shuffle);
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat = match self.repeat {
            RepeatMode::Off => RepeatMode::Context,
            RepeatMode::Context => RepeatMode::Track,
            RepeatMode::Track => RepeatMode::Off,
        };
        self.repeat
    }

    fn next_context_index(&mut self, _auto: bool) -> Option<usize> {
        let len = self.context_tracks.len();
        if len == 0 {
            return None;
        }
        if self.shuffle {
            if self.shuffle_order.len() != len {
                self.shuffle_order = shuffle_with_seed(len, self.context_index.min(len - 1), time_seed(1));
                self.shuffle_pos = 0;
            }
            let mut n = self.shuffle_pos + 1;
            while n < self.shuffle_order.len() {
                let idx = self.shuffle_order[n];
                if idx < len {
                    self.shuffle_pos = n;
                    return Some(idx);
                }
                n += 1;
            }
            if self.repeat == RepeatMode::Context {
                let start = (time_seed(2) as usize) % len;
                self.shuffle_order = shuffle_with_seed(len, start, time_seed(start));
                self.shuffle_pos = 0;
                return Some(start);
            }
            None
        } else {
            let n = self.context_index + 1;
            if n < len {
                Some(n)
            } else if self.repeat == RepeatMode::Context {
                Some(0)
            } else {
                None
            }
        }
    }

    /// Returns the next playable track, taking the user queue first.
    pub fn next_track(&mut self, auto: bool) -> Option<Track> {
        while let Some(track) = self.up_next.first().cloned() {
            self.up_next.remove(0);
            if track.is_playable() && !self.is_blocked(&track) {
                return Some(track);
            }
        }
        let len = self.context_tracks.len();
        for _ in 0..len.max(1) {
            let Some(idx) = self.next_context_index(auto) else {
                break;
            };
            self.context_index = idx;
            if let Some(track) = self.context_tracks.get(idx) {
                if track.is_playable()
                    && !self.is_blocked(track)
                    && !(self.skip_dj_speech && track.narration.is_some())
                {
                    self.autoplay_current = None;
                    return Some(track.clone());
                }
            }
        }
        while self.autoplay_next < self.autoplay_tracks.len() {
            let idx = self.autoplay_next;
            self.autoplay_next += 1;
            if let Some(track) = self.autoplay_tracks.get(idx).cloned() {
                if track.is_playable() && !self.is_blocked(&track) {
                    self.autoplay_current = Some(idx);
                    return Some(track);
                }
            }
        }
        None
    }

    /// What `next_track` is about to return. `None` also when that is up to chance, as when a
    /// shuffled context starts over.
    fn peek_next(&self) -> Option<&Track> {
        let plays = |t: &&Track| t.is_playable() && !self.is_blocked(t);
        if let Some(track) = self.up_next.iter().find(plays) {
            return Some(track);
        }
        let len = self.context_tracks.len();
        let wraps = self.repeat == RepeatMode::Context;
        let song = |i: usize| {
            self.context_tracks.get(i).filter(plays).filter(|t| !(self.skip_dj_speech && t.narration.is_some()))
        };
        let next = if self.shuffle {
            let next = self.shuffle_order.iter().skip(self.shuffle_pos + 1).find_map(|&i| song(i));
            if next.is_none() && wraps || self.shuffle_order.len() != len {
                return None;
            }
            next
        } else {
            let again = if wraps { 0..len.min(self.context_index + 1) } else { 0..0 };
            (self.context_index + 1..len).chain(again).find_map(song)
        };
        next.or_else(|| self.autoplay_tracks.iter().skip(self.autoplay_next).find(plays))
    }

    /// The song `current` is to be blended into, and how.
    fn next_blend(&self, current: &Track) -> Option<(&Track, Blend)> {
        if !self.auto_advance || self.repeat == RepeatMode::Track
            || self.blends.is_empty() || self.context_uri != self.mix_context {
            return None;
        }
        let next = self.peek_next().filter(|t| t.narration.is_none())?;
        let blend = self.blends.get(&(current.uri.clone(), next.uri.clone()))?;
        Some((next, *blend))
    }

    /// Advances to a song that already plays. The queue may have changed since it was chosen.
    fn advance_to(&mut self, uri: &str) {
        if self.peek_next().is_some_and(|t| t.uri == uri) {
            self.next_track(true);
        } else if let Some(i) = self.upcoming(usize::MAX).iter().position(|u| u.track.uri == uri) {
            self.select_upcoming(i);
        }
    }

    /// Returns the previous track (caller handles >3s restart behavior itself).
    pub fn previous_track(&mut self) -> Option<Track> {
        let len = self.context_tracks.len();
        if len == 0 {
            return None;
        }
        if let Some(mut cur) = self.autoplay_current {
            while cur > 0 {
                cur -= 1;
                if let Some(t) = self.autoplay_tracks.get(cur) {
                    if t.is_playable() && !self.is_blocked(t) {
                        self.autoplay_current = Some(cur);
                        self.autoplay_next = cur + 1;
                        return Some(t.clone());
                    }
                }
            }
            self.autoplay_current = None;
            self.autoplay_next = 0;
            if let Some(t) = self.context_tracks.get(self.context_index) {
                if t.is_playable() && !self.is_blocked(t) {
                    return Some(t.clone());
                }
            }
        }
        if self.shuffle {
            if self.shuffle_order.len() != len {
                self.reset_shuffle(self.context_index.min(len - 1));
                return None;
            }
            while self.shuffle_pos > 0 {
                self.shuffle_pos -= 1;
                let idx = self.shuffle_order[self.shuffle_pos];
                if let Some(t) = self.context_tracks.get(idx) {
                    if t.is_playable() && !self.is_blocked(t) {
                        self.context_index = idx;
                        return Some(t.clone());
                    }
                }
            }
            None
        } else if self.skip_dj_speech && self.before_dj.is_some() {
            let idx = (0..self.context_index).rev().find(|i| {
                let t = &self.context_tracks[*i];
                t.narration.is_none() && !self.is_blocked(t)
            })?;
            self.context_index = idx;
            self.context_tracks.get(idx).cloned()
        } else {
            if self.context_index > 0 {
                for idx in (0..self.context_index).rev() {
                    if let Some(t) = self.context_tracks.get(idx) {
                        if t.is_playable() && !self.is_blocked(t) {
                            self.context_index = idx;
                            return Some(t.clone());
                        }
                    }
                }
            }
            if self.repeat == RepeatMode::Context {
                for idx in (0..len).rev() {
                    if let Some(t) = self.context_tracks.get(idx) {
                        if t.is_playable() && !self.is_blocked(t) {
                            self.context_index = idx;
                            return Some(t.clone());
                        }
                    }
                }
            }
            None
        }
    }

    pub fn play_context_index(&mut self, idx: usize) -> Option<Track> {
        let track = self.context_tracks.get(idx)?.clone();
        self.context_index = idx;
        self.autoplay_current = None;
        if self.shuffle {
            self.reset_shuffle(idx);
        }
        Some(track)
    }

    pub fn add_to_queue(&mut self, track: Track) {
        self.up_next.push(track);
    }

    pub fn play_next(&mut self, track: Track) {
        self.up_next.insert(0, track);
    }

    /// Upcoming list: user queue first, then context order (respecting shuffle
    /// and repeat-context wrapping).
    pub fn upcoming(&self, limit: usize) -> Vec<UpcomingItem> {
        let mut out = Vec::new();
        for (i, t) in self.up_next.iter().enumerate() {
            if self.is_blocked(t) {
                continue;
            }
            if out.len() >= limit {
                return out;
            }
            out.push(UpcomingItem {
                source: UpcomingSource::UserQueue(i),
                track: t.clone(),
            });
        }
        let len = self.context_tracks.len();
        if len == 0 {
            return out;
        }
        if self.shuffle && self.shuffle_order.len() == len {
            let mut n = self.shuffle_pos + 1;
            while n < len && out.len() < limit {
                let idx = self.shuffle_order[n];
                if let Some(t) = self.context_tracks.get(idx) {
                    if !self.is_blocked(t) {
                        out.push(UpcomingItem {
                            source: UpcomingSource::Context(idx),
                            track: t.clone(),
                        });
                    }
                }
                n += 1;
            }
            if self.repeat == RepeatMode::Context {
                let mut n = 0;
                while n < len && out.len() < limit {
                    let idx = self.shuffle_order[n];
                    if let Some(t) = self.context_tracks.get(idx) {
                        if !self.is_blocked(t) {
                            out.push(UpcomingItem {
                                source: UpcomingSource::Context(idx),
                                track: t.clone(),
                            });
                        }
                    }
                    n += 1;
                }
            }
        } else {
            for idx in self.context_index + 1..len {
                if self.skip_dj_speech && self.context_tracks[idx].narration.is_some() {
                    continue;
                }
                if self.is_blocked(&self.context_tracks[idx]) {
                    continue;
                }
                if out.len() >= limit {
                    return out;
                }
                out.push(UpcomingItem {
                    source: UpcomingSource::Context(idx),
                    track: self.context_tracks[idx].clone(),
                });
            }
            if self.repeat == RepeatMode::Context {
                for idx in 0..=self.context_index.min(len - 1) {
                    if out.len() >= limit {
                        break;
                    }
                    if let Some(t) = self.context_tracks.get(idx) {
                        if self.is_blocked(t) {
                            continue;
                        }
                        out.push(UpcomingItem {
                            source: UpcomingSource::Context(idx),
                            track: t.clone(),
                        });
                    }
                }
            }
        }
        if self.repeat != RepeatMode::Context {
            let mut idx = self.autoplay_next;
            while idx < self.autoplay_tracks.len() && out.len() < limit {
                if let Some(t) = self.autoplay_tracks.get(idx) {
                    if !self.is_blocked(t) {
                        out.push(UpcomingItem {
                            source: UpcomingSource::Autoplay(idx),
                            track: t.clone(),
                        });
                    }
                }
                idx += 1;
            }
        }
        out
    }

    /// Reorders an item inside the current upcoming snapshot. Tracks can move
    /// within the user queue, the context order or the autoplay tail.
    pub fn move_upcoming(&mut self, from: usize, to: usize) -> bool {
        if from == to {
            return false;
        }
        let items = self.upcoming(usize::MAX);
        let (Some(a), Some(b)) = (items.get(from), items.get(to)) else {
            return false;
        };
        match (a.source, b.source) {
            (UpcomingSource::UserQueue(fi), UpcomingSource::UserQueue(ti)) => {
                if fi >= self.up_next.len() || ti >= self.up_next.len() {
                    return false;
                }
                let track = self.up_next.remove(fi);
                self.up_next.insert(ti, track);
                true
            }
            (UpcomingSource::Context(fi), UpcomingSource::Context(ti)) => {
                if fi == ti {
                    return false;
                }
                if self.shuffle {
                    let Some(fp) = self.shuffle_order.iter().position(|x| *x == fi) else {
                        return false;
                    };
                    let Some(tp) = self.shuffle_order.iter().position(|x| *x == ti) else {
                        return false;
                    };
                    if fp <= self.shuffle_pos || tp <= self.shuffle_pos {
                        return false;
                    }
                    let idx = self.shuffle_order.remove(fp);
                    self.shuffle_order.insert(tp, idx);
                    true
                } else {
                    if fi >= self.context_tracks.len()
                        || ti >= self.context_tracks.len()
                        || fi == self.context_index
                        || ti == self.context_index
                    {
                        return false;
                    }
                    let current = self.context_index;
                    let track = self.context_tracks.remove(fi);
                    self.context_tracks.insert(ti, track);
                    let mut c = current;
                    if fi < c {
                        c -= 1;
                    }
                    if ti <= c {
                        c += 1;
                    }
                    self.context_index = c.min(self.context_tracks.len().saturating_sub(1));
                    true
                }
            }
            (UpcomingSource::Autoplay(fi), UpcomingSource::Autoplay(ti)) => {
                if fi >= self.autoplay_tracks.len()
                    || ti >= self.autoplay_tracks.len()
                    || fi == ti
                    || self.autoplay_current == Some(fi)
                    || self.autoplay_current == Some(ti)
                {
                    return false;
                }
                let track = self.autoplay_tracks.remove(fi);
                self.autoplay_tracks.insert(ti, track);
                if let Some(cur) = self.autoplay_current {
                    let mut c = cur;
                    if fi < c {
                        c -= 1;
                    }
                    if ti <= c {
                        c += 1;
                    }
                    self.autoplay_current = Some(c);
                }
                true
            }
            _ => false,
        }
    }

    /// Selects an item from the current upcoming snapshot by index.
    pub fn select_upcoming(&mut self, upcoming_index: usize) -> Option<Track> {
        let items = self.upcoming(usize::MAX);
        let item = items.get(upcoming_index)?;
        match item.source {
            UpcomingSource::UserQueue(i) => {
                if i < self.up_next.len() {
                    let track = self.up_next.remove(i);
                    Some(track)
                } else {
                    None
                }
            }
            UpcomingSource::Context(idx) => self.play_context_index(idx),
            UpcomingSource::Autoplay(idx) => {
                if idx >= self.autoplay_tracks.len() {
                    return None;
                }
                self.autoplay_current = Some(idx);
                self.autoplay_next = idx + 1;
                self.autoplay_tracks.get(idx).cloned()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Background engine

struct AutoplayJob {
    key: (String, String),
    rx: Receiver<Result<Vec<Track>, String>>,
}

struct PrefetchJob {
    uri: String,
    cache: AudioCache,
    prefetching: Arc<Mutex<HashSet<String>>>,
}

/// The song that is to be mixed into the end of the current one.
struct ComingSong {
    track: Track,
    blend: Blend,
    stage: ComingStage,
}

enum ComingStage {
    /// Waits for its time, or for the download.
    Fetching,
    Opening(Receiver<Result<(u32, StreamDecoder), String>>),
    /// The output has it. Holds the format label.
    Ready(String),
    /// The current song ends the normal way.
    Failed,
}

struct Engine {
    output: Option<String>,
    shared: Arc<Mutex<Arc<PlayerState>>>,
    rx: Receiver<PlayerCommand>,
    sp: SpClient,
    session: AuthSession,
    cache: AudioCache,
    rt: tokio::runtime::Runtime,
    queue: QueueModel,
    state: PlayerState,
    player: Option<AudioOutput>,
    pending: Option<Track>,
    pending_seek: Option<u64>,
    transfer_sync: Option<(Instant, u64, String)>,
    stop_requested: bool,
    prefetching: Arc<Mutex<HashSet<String>>>,
    prefetch_tx: Sender<PrefetchJob>,
    autoplay: Option<AutoplayJob>,
    autoplay_suppress: Option<(String, String)>,
    eq: Arc<EqShared>,
    /// The pending track was chosen by playback finishing, not by a user action.
    pending_auto: bool,
    auto_skips: u8,
    dj_levels: Vec<f32>,
    device_losses: Vec<Instant>,
    coming: Option<ComingSong>,
}

impl Engine {
    fn new(
        shared: Arc<Mutex<Arc<PlayerState>>>,
        rx: Receiver<PlayerCommand>,
        sp: SpClient,
        session: AuthSession,
        cache: AudioCache,
        rt: tokio::runtime::Runtime,
        eq: Arc<EqShared>,
    ) -> Self {
        let state = PlayerState {
            auto_advance: true,
            ..Default::default()
        };
        let (prefetch_tx, prefetch_rx) = mpsc::channel::<PrefetchJob>();
        let prefetch_session = session.clone();
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            else {
                return;
            };
            let _guard = rt.enter();
            let sp = SpClient::new(ApiClient::from_session(&prefetch_session));
            let permits = Arc::new(tokio::sync::Semaphore::new(2));
            let handle = rt.handle().clone();
            while let Ok(job) = prefetch_rx.recv() {
                let sp = sp.clone();
                let permits = permits.clone();
                handle.spawn(async move {
                    let Ok(permit) = permits.acquire_owned().await else {
                        return;
                    };
                    let resolved = if job.cache.open(&job.uri).is_some() {
                        None
                    } else {
                        Some(resolve_track_uri(&sp, &job.uri).await)
                    };
                    if let Some(resolved) = resolved {
                        if job.cache.open(&resolved).is_none() {
                            let _ = sp.fetch_decrypted_ogg_cached(&resolved, Some(&job.cache)).await;
                        }
                    }
                    drop(permit);
                    if let Ok(mut guard) = job.prefetching.lock() {
                        guard.remove(&job.uri);
                    }
                });
            }
        });
        Self {
            output: None,
            shared,
            rx,
            sp,
            session,
            cache,
            rt,
            queue: QueueModel::new(),
            state,
            player: None,
            pending: None,
            pending_seek: None,
            transfer_sync: None,
            stop_requested: false,
            prefetching: Arc::new(Mutex::new(HashSet::new())),
            prefetch_tx,
            autoplay: None,
            autoplay_suppress: None,
            eq,
            pending_auto: false,
            auto_skips: 0,
            dj_levels: Vec::new(),
            device_losses: Vec::new(),
            coming: None,
        }
    }

    fn can_autoplay(&self) -> bool {
        self.queue.before_dj.is_none() && self.queue.auto_advance && self.queue.repeat == RepeatMode::Off
    }

    /// Playback context used for autoplay resolution: the real context URI,
    /// or the track itself for single-track playback.
    fn autoplay_seed(&self) -> Option<(String, String)> {
        let seed = self.state.now_playing.as_ref()?;
        if !seed.uri.starts_with("spotify:track:") {
            return None;
        }
        let context = if self.queue.context_uri.is_empty() {
            seed.uri.clone()
        } else {
            self.queue.context_uri.clone()
        };
        if !context.starts_with("spotify:") || rustify_core::local_files::is_local_uri(&context) {
            return None;
        }
        let context = if context == catalog::COLLECTION_TRACKS_URI {
            catalog::LIKED_SONGS_URI.to_string()
        } else {
            context
        };
        Some((context, seed.uri.clone()))
    }

    /// Fetch the autoplay continuation in the background while the last
    /// context track is still playing, so the transition stays gapless.
    fn maybe_prefetch_autoplay(&mut self) {
        if !self.can_autoplay() || !self.queue.upcoming(1).is_empty() {
            return;
        }
        let Some((context, recent)) = self.autoplay_seed() else {
            return;
        };
        let key = (context.clone(), recent.clone());
        if self.autoplay_suppress.as_ref() == Some(&key) {
            return;
        }
        if self.autoplay.as_ref().is_some_and(|j| j.key == key) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let session = self.session.clone();
        std::thread::spawn(move || {
            let res = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt.block_on(async {
                    let api = ApiClient::from_session(&session);
                    let sp = SpClient::new(api.clone());
                    catalog::load_autoplay(&sp, &api, &context, &recent)
                        .await
                        .map_err(|e| e.to_string())
                }),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(res);
        });
        self.autoplay = Some(AutoplayJob { key, rx });
    }

    /// Moves a finished autoplay prefetch into the queue while the last context
    /// track is still playing. This makes manual Next work at the end and lets
    /// `upcoming` show the continuation immediately.
    fn absorb_autoplay(&mut self) {
        let fetched = match self.autoplay.as_ref() {
            Some(job) => Some((job.key.clone(), job.rx.try_recv())),
            None => None,
        };
        let Some((key, res)) = fetched else {
            return;
        };
        match res {
            Ok(Ok(tracks)) => {
                self.autoplay = None;
                if self.queue.append_autoplay(tracks) > 0 {
                    self.sync_queue_state();
                    self.publish();
                    if self.state.playing && self.queue.auto_advance {
                        self.prefetch_next();
                    }
                }
            }
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                self.autoplay = None;
                self.autoplay_suppress = Some(key);
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn empty_next(&mut self) {
        self.state.empty_next_serial = self.state.empty_next_serial.wrapping_add(1);
        self.publish();
    }

    /// Manual Next at the end of a context: fetch/attach autoplay and start it.
    fn next_from_autoplay(&mut self) -> bool {
        if !self.can_autoplay() || self.autoplay_seed().is_none() {
            self.empty_next();
            return false;
        }
        self.state.playing = false;
        self.state.paused = false;
        self.state.audio_loading = true;
        self.state.format_label = "Finding more music…".into();
        self.publish();
        self.fade_player();
        self.player = None;
        self.maybe_prefetch_autoplay();
        if let Some(tracks) = self.wait_for_autoplay() {
            if self.stop_requested || self.pending.is_some() {
                return true;
            }
            if self.queue.append_autoplay(tracks) > 0 {
                if let Some(t) = self.queue.next_track(true) {
                    self.sync_queue_state();
                    self.pending = Some(t);
                    self.pending_seek = None;
                    self.pending_auto = false;
                    self.auto_skips = 0;
                    return true;
                }
            }
        }
        if self.pending.is_some() || self.stop_requested {
            return true;
        }
        self.state.audio_loading = false;
        self.state.format_label.clear();
        self.empty_next();
        true
    }

    /// Waits for the prefetched autoplay batch while keeping player commands
    /// responsive. Returns `None` on stop/context change/error.
    fn wait_for_autoplay(&mut self) -> Option<Vec<Track>> {
        let started = Instant::now();
        loop {
            while let Ok(cmd) = self.rx.try_recv() {
                match cmd {
                    PlayerCommand::Stop => {
                        self.pending = None;
                        self.pending_seek = None;
                        self.stop_requested = true;
                        self.state.playing = false;
                        self.state.paused = false;
                        self.state.audio_loading = false;
                        self.state.position_ms = 0;
                        self.state.format_label.clear();
                        self.autoplay = None;
                        self.publish();
                        return None;
                    }
                    PlayerCommand::TogglePause => {}
                    other => {
                        let changes = self.apply_meta_command(other);
                        if changes {
                            self.autoplay = None;
                            self.state.audio_loading = false;
                            self.state.format_label.clear();
                            return None;
                        }
                    }
                }
            }
            let result = match self.autoplay.as_ref() {
                Some(job) => match job.rx.try_recv() {
                    Ok(res) => Some(res),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => {
                        Some(Err("autoplay worker stopped".to_string()))
                    }
                },
                None => return None,
            };
            if let Some(res) = result {
                self.autoplay = None;
                return match res {
                    Ok(tracks) if !tracks.is_empty() => Some(tracks),
                    _ => None,
                };
            }
            if started.elapsed() > Duration::from_secs(20) {
                self.autoplay = None;
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn prefetch_uri(&mut self, uri: &str) {
        if uri.is_empty() || rustify_core::local_files::is_local_uri(uri) {
            return;
        }
        if self.state.is_playing()
            && self.state.now_playing.as_ref().is_some_and(|t| t.uri == uri)
        {
            return;
        }
        if self
            .prefetching
            .lock()
            .map(|g| g.contains(uri))
            .unwrap_or(false)
            || self.cache.open(uri).is_some()
        {
            return;
        }
        if let Ok(mut guard) = self.prefetching.lock() {
            if !guard.insert(uri.to_string()) {
                return;
            }
        }
        let job = PrefetchJob {
            uri: uri.to_string(),
            cache: self.cache.clone(),
            prefetching: self.prefetching.clone(),
        };
        if self.prefetch_tx.send(job).is_err() {
            if let Ok(mut guard) = self.prefetching.lock() {
                guard.remove(uri);
            }
        }
    }

    /// Warm the shared in-memory/disk cache for the next queue item in the
    /// background so auto-advance can start without a network round trip.
    fn prefetch_next(&mut self) {
        if !self.queue.auto_advance || self.queue.repeat == RepeatMode::Track {
            return;
        }
        let Some(next) = self.queue.upcoming(4).into_iter().map(|u| u.track).find(|t| t.narration.is_none()) else {
            return;
        };
        if next.uri.is_empty()
            || rustify_core::local_files::is_local_uri(&next.uri)
            || next.duration_ms > 10 * 60 * 1000
            || self
                .state
                .now_playing
                .as_ref()
                .map(|t| t.uri == next.uri)
                .unwrap_or(false)
        {
            return;
        }
        {
            let Ok(mut guard) = self.prefetching.lock() else {
                return;
            };
            if !guard.insert(next.uri.clone()) {
                return;
            }
        }
        let uri = next.uri;
        let job = PrefetchJob {
            uri: uri.clone(),
            cache: self.cache.clone(),
            prefetching: self.prefetching.clone(),
        };
        if self.prefetch_tx.send(job).is_err() {
            if let Ok(mut guard) = self.prefetching.lock() {
                guard.remove(&uri);
            }
        }
    }

    fn publish(&self) {
        let mut g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        *g = Arc::new(self.state.clone());
    }

    fn sync_queue_state(&mut self) {
        self.state.context_uri = self.queue.context_uri.clone();
        self.state.context_label = self.queue.context_label.clone();
        self.state.context_len = self.queue.context_tracks.len();
        self.state.context_revision = self.queue.revision;
        self.state.context_index = self.queue.context_index;
        self.state.shuffle = self.queue.shuffle;
        self.state.repeat = self.queue.repeat;
        self.state.auto_advance = self.queue.auto_advance;
        self.state.upcoming = Arc::new(self.queue.upcoming(64));
    }

    fn fade_player(&mut self) {
        if self.state.ab_repeat_available || self.state.ab_repeat != AbRepeat::Off {
            self.state.ab_repeat_available = false;
            self.state.ab_repeat.clear();
            self.publish();
        }
        if let Some(player) = self.player.take() {
            player.fade_out(Duration::from_millis(190));
        }
        self.end_blend();
    }

    /// Forgets the coming song once the output that was to play it is gone.
    fn end_blend(&mut self) {
        self.coming = None;
        if self.state.mixing {
            self.state.mixing = false;
            self.publish();
        }
    }

    /// Gets the next song ready for its blend, and takes it back when that is no longer wanted.
    fn prepare_blend(&mut self, pos: u64) {
        let Some(player) = &self.player else { return };
        if self.state.mixing {
            return;
        }
        let wanted = self.state.now_playing.as_ref()
            .filter(|_| self.state.ab_repeat == AbRepeat::Off)
            .and_then(|current| self.queue.next_blend(current))
            // At `leave_ms` itself the output is just about to begin.
            .filter(|(_, blend)| pos <= blend.leave_ms && blend.leave_ms - pos <= BLEND_FETCH_MS);
        let same = match (&self.coming, &wanted) {
            (Some(coming), Some((track, blend))) => coming.track.uri == track.uri && coming.blend == *blend,
            (None, None) => true,
            _ => false,
        };
        if !same {
            let wanted = wanted.map(|(track, blend)| (track.clone(), blend));
            if !player.drop_next() {
                // It began just now, and runs to its end.
                return;
            }
            self.coming = None;
            if let Some((track, blend)) = wanted {
                self.prefetch_uri(&track.uri);
                self.coming = Some(ComingSong { track, blend, stage: ComingStage::Fetching });
            }
        }
        let (Some(coming), Some(player)) = (&mut self.coming, &self.player) else { return };
        match &coming.stage {
            ComingStage::Fetching if coming.blend.leave_ms - pos <= BLEND_OPEN_MS => {
                let uri = coming.track.uri.clone();
                let cached = self.cache.open(&uri).or_else(|| self.cache.open(&known_relink(&uri)?));
                if cached.is_none() && !rustify_core::local_files::is_local_uri(&uri) {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let opened = match cached {
                        Some((format, file)) => cached_decoder(file).map(|audio| (format, audio)),
                        None => rustify_core::local_files::path_for_uri(&uri)
                            .ok_or_else(|| "local file is not registered".to_string())
                            .and_then(|path| StreamDecoder::file(&path))
                            .map(|audio| (100, audio)),
                    };
                    let _ = tx.send(opened);
                });
                coming.stage = ComingStage::Opening(rx);
            }
            ComingStage::Opening(rx) => match rx.try_recv() {
                Ok(Ok((format, audio))) => {
                    let label = Self::audio_format_label(format, audio.sample_rate());
                    coming.stage = if player.blend_into(audio, coming.track.duration_ms, coming.blend) {
                        ComingStage::Ready(label)
                    } else {
                        ComingStage::Failed
                    };
                }
                Err(TryRecvError::Empty) => {}
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => coming.stage = ComingStage::Failed,
            },
            _ => {}
        }
    }

    /// Keeps up with a blend in the output. `true` when the incoming song has become the current one.
    fn follow_blend(&mut self) -> bool {
        let Some(player) = &self.player else { return false };
        let mixing = player.is_mixing();
        let coming = if player.take_handover() { self.coming.take() } else { None };
        let mut changed = self.state.mixing != mixing;
        if !mixing && self.state.mixing {
            // A seek ended it, and the way there may lead to it once more.
            self.coming = None;
        }
        self.state.mixing = mixing;
        let handed_over = coming.is_some();
        if let Some(ComingSong { track, stage: ComingStage::Ready(format_label), .. }) = coming {
            self.queue.advance_to(&track.uri);
            self.auto_skips = 0;
            self.state.playback_generation = self.state.playback_generation.wrapping_add(1);
            self.state.finished_serial = self.state.finished_serial.wrapping_add(1);
            self.state.position_ms = player.position_ms();
            self.state.duration_ms = if track.duration_ms == 0 { player.total_ms() } else { track.duration_ms };
            self.state.now_playing = Some(track);
            self.state.ab_repeat.clear();
            self.state.ab_repeat_available = self.state.ab_output_available(self.state.duration_ms);
            self.state.format_label = format_label;
            self.state.error = None;
            self.sync_queue_state();
            changed = true;
        }
        if changed {
            self.publish();
        }
        handed_over
    }

    fn fail(&mut self, message: String) {
        self.state.ab_repeat_available = false;
        self.state.ab_repeat.clear();
        self.state.audio_loading = false;
        self.state.playing = false;
        self.state.paused = false;
        self.state.error = Some(message);
        self.state.error_serial = self.state.error_serial.wrapping_add(1);
        self.player = None;
        self.publish();
    }

    /// Takes a track queued by a command received while the previous load was
    /// in flight. Returns `false` when loading should stop.
    fn take_loaded_pending(&mut self, track: &mut Track, auto: &mut bool) -> bool {
        match self.pending.take() {
            Some(next) => {
                *auto = self.pending_auto;
                self.pending_auto = false;
                *track = next;
                true
            }
            None => false,
        }
    }

    fn start_pending(&mut self, mut track: Track) {
        // Load/decrypt/decode with command draining between blocking stages.
        let mut auto = self.pending_auto;
        self.pending_auto = false;
        'load: loop {
            track = self.begin_track(track);
            if let Some(clip) = &track.narration {
                match clip.decode() {
                    Ok(audio) => {
                        let window = (audio.sample_rate as usize / 40 * audio.channels as usize).max(1);
                        self.dj_levels = audio.samples.chunks(window).map(|samples| {
                            let energy = samples.iter().map(|s| s*s).sum::<f32>() / samples.len() as f32;
                            (energy.sqrt() * 5.).min(1.)
                        }).collect();
                        self.play_audio(track, 101, audio)
                    }
                    Err(_) => {
                        if let Some(next) = self.queue.next_track(true) {
                            self.sync_queue_state();
                            track = next;
                            continue 'load;
                        }
                        self.fail("DJ voice unavailable".into());
                    }
                }
                return;
            }
            if rustify_core::local_files::is_local_uri(&track.uri) {
                self.state.format_label = "Decoding local file…".into();
                self.publish();
                let decoded = match rustify_core::local_files::path_for_uri(&track.uri) {
                    Some(path) => StreamDecoder::file(&path),
                    None => Err("local file is not registered (run local-scan)".into()),
                };
                if self.drain_during_load() {
                    if self.take_loaded_pending(&mut track, &mut auto) {
                        continue 'load;
                    }
                    return;
                }
                match decoded {
                    Ok(audio) => self.play_stream(track, 100, audio),
                    Err(e) => self.fail(format!("Decode error: {e}")),
                }
                return;
            }
            let fetched = if let Some((format, file)) = self.cache.open(&track.uri) {
                // Pinned downloads and cached audio are playable without a
                // network relink lookup or token refresh.
                Ok((format, cached_decoder(file)))
            } else {
                let play_uri = self.rt.block_on(resolve_track_uri(&self.sp, &track.uri));
                if let Some((format, file)) = self.cache.open(&play_uri) {
                    Ok((format, cached_decoder(file)))
                } else {
                    self.rt
                        .block_on(self.sp.fetch_decrypted_ogg_cached(&play_uri, Some(&self.cache)))
                        .map(|(format, data)| {
                            // Typical songs are decoded straight from memory so a busy
                            // disk cannot starve the playback worker mid-track.
                            let decoder = if data.len() as u64 <= CACHE_MEMORY_LIMIT {
                                StreamDecoder::audio(data)
                            } else {
                                match self.cache.open(&play_uri) {
                                    Some((f, file)) if f == format => cached_decoder(file),
                                    _ => StreamDecoder::audio(data),
                                }
                            };
                            (format, decoder)
                        })
                }
            };
            if self.drain_during_load() {
                if self.take_loaded_pending(&mut track, &mut auto) {
                    continue 'load;
                }
                return;
            }
            let (format, decoded) = match fetched {
                Ok(v) => v,
                Err(e) => {
                    // A license-restricted track must not halt auto-advance:
                    // skip it and try the following queue/autoplay entry.
                    if auto
                        && self.queue.auto_advance
                        && license_restricted(&e)
                        && self.auto_skips < MAX_AUTO_SKIPS
                    {
                        if let Some(next) = self.queue.next_track(true) {
                            self.auto_skips = self.auto_skips.saturating_add(1);
                            self.sync_queue_state();
                            track = next;
                            continue 'load;
                        }
                    }
                    self.fail(format!("Playback error: {e}"));
                    return;
                }
            };
            match decoded {
                Ok(audio) => self.play_stream(track, format, audio),
                Err(e) => self.fail(format!("Decode error: {e}")),
            }
            return;
        }
    }

    fn audio_format_label(format: u32, sample_rate: u32) -> String {
        let label = match format {
            0 => "Ogg Vorbis 96 kbps",
            1 => "Ogg Vorbis 160 kbps",
            2 => "Ogg Vorbis 320 kbps",
            16 => "FLAC 16-bit",
            22 => "FLAC 24-bit",
            100 => "Local file",
            101 => "Spotify DJ",
            _ => "Audio",
        };
        if sample_rate > 0 {
            format!("{} · {:.1} kHz", label, sample_rate as f32 / 1000.0)
        } else {
            label.to_string()
        }
    }

    fn play_stream(&mut self, track: Track, format: u32, audio: StreamDecoder) {
        let sample_rate = audio.sample_rate();
        let output = AudioOutput::play_decoder(
            audio, track.duration_ms, self.output.as_deref(), self.eq.clone(), self.state.volume, &stream_title(&track),
        );
        self.start_output(output, track.duration_ms, format, sample_rate);
    }

    fn start_output(&mut self, output: Result<AudioOutput, String>, duration_ms: u64, format: u32, sample_rate: u32) {
        let player = match output {
            Ok(p) => p,
            Err(e) => {
                self.fail(format!("Audio output error: {e}"));
                return;
            }
        };
        let duration_ms = if duration_ms == 0 { player.total_ms() } else { duration_ms };
        self.auto_skips = 0;
        self.state.audio_loading = false;
        self.state.playing = true;
        self.state.paused = false;
        self.state.position_ms = 0;
        self.state.duration_ms = duration_ms;
        // Actual playable outputs share the existing seek API, regardless of source.
        // Spoken DJ transitions are not tracks, and unknown/short durations cannot form A/B.
        self.state.ab_repeat_available = self.state.ab_output_available(duration_ms);
        self.state.format_label = Self::audio_format_label(format, sample_rate);
        self.state.audio_backend = player.backend();
        self.state.error = None;
        if let Some((at, base, uri)) = self.transfer_sync.take() {
            if self.state.now_playing.as_ref().is_some_and(|t| t.uri == uri)
                && self.pending_seek.unwrap_or(0) == base
            {
                self.pending_seek = Some(
                    base.saturating_add(at.elapsed().as_millis() as u64)
                        .min(duration_ms),
                );
            }
        }
        if let Some(ms) = self.pending_seek.take() {
            let target = ms.min(duration_ms);
            let _ = player.seek_ms(target);
            self.state.position_ms = target;
        }
        self.publish();
        self.player = Some(player);
        self.run_active(duration_ms);
        self.end_blend();
    }

    fn begin_track(&mut self, track: Track) -> Track {
        self.state.playback_generation = self.state.playback_generation.wrapping_add(1);
        self.state.ab_repeat_available = false;
        self.state.ab_repeat.clear();
        self.dj_levels.clear();
        self.state.dj_level = 0.;
        self.state.now_playing = Some(track.clone());
        self.state.audio_loading = true;
        self.state.playing = false;
        self.state.paused = false;
        self.state.position_ms = self.pending_seek.unwrap_or_default().min(track.duration_ms);
        self.state.duration_ms = track.duration_ms;
        self.state.error = None;
        self.state.format_label.clear();
        self.stop_requested = false;
        self.publish();
        track
    }

    /// Drains commands while a track is loading. Returns `true` if the current
    /// load was superseded by a new playback request or a stop.
    fn drain_during_load(&mut self) -> bool {
        let mut interrupted = false;
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                PlayerCommand::PlayContext {
                    label,
                    uri,
                    tracks,
                    start,
                } => {
                    self.queue.set_context(label, uri, tracks, start);
                    self.autoplay = None;
                    self.autoplay_suppress = None;
                    self.auto_skips = 0;
                    self.pending_auto = false;
                    self.sync_queue_state();
                    if let Some(t) = self.queue.current_track() {
                        self.pending = Some(t);
                        self.pending_seek = None;
                        interrupted = true;
                    }
                }
                PlayerCommand::PlayTrack(t) => {
                    self.queue.set_single(t.clone());
                    self.autoplay = None;
                    self.autoplay_suppress = None;
                    self.auto_skips = 0;
                    self.pending_auto = false;
                    self.sync_queue_state();
                    self.pending = Some(t);
                    self.pending_seek = None;
                    interrupted = true;
                }
                PlayerCommand::Next => {
                    if let Some(t) = self.queue.next_track(false) {
                        self.sync_queue_state();
                        self.pending = Some(t);
                        self.pending_seek = None;
                        self.auto_skips = 0;
                        self.pending_auto = false;
                        interrupted = true;
                    } else {
                        self.empty_next();
                    }
                }
                PlayerCommand::Previous => {
                    if let Some(t) = self.queue.previous_track() {
                        self.sync_queue_state();
                        self.pending = Some(t);
                        self.pending_seek = None;
                        self.auto_skips = 0;
                        self.pending_auto = false;
                        interrupted = true;
                    }
                }
                PlayerCommand::PlayUpcoming(i) => {
                    if let Some(t) = self.queue.select_upcoming(i) {
                        self.sync_queue_state();
                        self.pending = Some(t);
                        self.pending_seek = None;
                        self.auto_skips = 0;
                        self.pending_auto = false;
                        interrupted = true;
                    }
                }
                PlayerCommand::TogglePause => {}
                cmd @ PlayerCommand::Transfer { .. } => {
                    self.apply_meta_command(cmd);
                    interrupted = true;
                }
                PlayerCommand::SetPaused(true) => {
                    self.pending = None;
                    self.state.paused = true;
                    self.state.audio_loading = false;
                    self.state.position_ms = self.pending_seek.unwrap_or_default();
                    interrupted = true;
                }
                PlayerCommand::Stop => {
                    self.pending = None;
                    self.pending_seek = None;
                    self.autoplay = None;
                    self.state.audio_loading = false;
                    self.state.playing = false;
                    self.state.paused = false;
                    self.stop_requested = true;
                    self.publish();
                    interrupted = true;
                }
                PlayerCommand::SeekMs(ms) => {
                    self.pending_seek = Some(ms);
                }
                other => {
                    self.apply_meta_command(other);
                }
            }
        }
        if interrupted {
            self.publish();
        }
        interrupted
    }

    /// Applies commands that don't need an active audio stream. Returns true if
    /// the command changed playback context / requested a new track.
    fn apply_meta_command(&mut self, cmd: PlayerCommand) -> bool {
        if !matches!(&cmd, PlayerCommand::Transfer { .. }) {
            self.transfer_sync = None;
        }
        match cmd {
            PlayerCommand::Prefetch(uri) => self.prefetch_uri(&uri),
            PlayerCommand::SkipDjSpeech(skip) => {
                self.queue.skip_dj_speech = skip;
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::AppendDj { revision, tracks } => {
                if self.queue.revision != revision || self.queue.before_dj.is_none() {
                    return false;
                }
                self.queue.append_dj(revision, tracks);
                self.sync_queue_state();
                self.publish();
                if self.player.is_none() && self.pending.is_none() && !self.state.paused
                    && !self.state.audio_loading && self.state.duration_ms > 0
                    && self.state.position_ms >= self.state.duration_ms {
                    return self.apply_meta_command(PlayerCommand::Next);
                }
            }
            PlayerCommand::ToggleShuffle | PlayerCommand::SetShuffle(_)
            | PlayerCommand::SetRepeat(_) | PlayerCommand::CycleRepeat | PlayerCommand::SetAutoAdvance(_)
                if self.queue.before_dj.is_some() => {}
            PlayerCommand::SetBlockedArtists(artists) => {
                self.queue.set_blocked_artists(artists);
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::SetVolume(v) => {
                self.state.volume = v.clamp(0.0, 1.5);
                self.publish();
            }
            PlayerCommand::SetEqualizer { enabled, gains } => {
                self.eq.set(enabled, &gains);
            }
            PlayerCommand::ToggleShuffle => {
                self.queue.toggle_shuffle();
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::SetShuffle(on) => {
                self.queue.set_shuffle(on);
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::CycleRepeat => {
                self.queue.cycle_repeat();
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::SetRepeat(mode) => {
                self.queue.repeat = mode;
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::ClearQueue => {
                self.queue.up_next.clear();
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::SetOutput(id) => {
                if self.output == id { return false; }
                self.output = id;
                if let Some(stream) = self.player.take() {
                    self.pending_seek = Some(stream.position_ms());
                    stream.fade_out(Duration::from_millis(120));
                    if self.state.playing {
                        self.pending = self.state.now_playing.clone();
                        self.pending_auto = false;
                    }
                    return true;
                }
            }
            PlayerCommand::SetMix { context_uri, mut blends } => {
                // NaN equals nothing, so it would look like a change all the time.
                blends.values_mut().filter(|b| b.speed.is_nan()).for_each(|b| b.speed = 1.);
                self.queue.mix_context = context_uri;
                self.queue.blends = blends;
            }
            PlayerCommand::SetAutoAdvance(on) => {
                self.queue.auto_advance = on;
                self.state.auto_advance = on;
                self.publish();
            }
            PlayerCommand::AddToQueue(t) => {
                self.queue.add_to_queue(t);
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::PlayNext(t) => {
                self.queue.play_next(t);
                self.sync_queue_state();
                self.publish();
            }
            PlayerCommand::PlayContext {
                label,
                uri,
                tracks,
                start,
            } => {
                self.queue.set_context(label, uri, tracks, start);
                self.autoplay = None;
                self.autoplay_suppress = None;
                self.auto_skips = 0;
                self.pending_auto = false;
                self.sync_queue_state();
                self.pending = self.queue.current_track();
                self.pending_seek = None;
                return true;
            }
            PlayerCommand::PlayTrack(t) => {
                self.queue.set_single(t.clone());
                self.autoplay = None;
                self.autoplay_suppress = None;
                self.auto_skips = 0;
                self.pending_auto = false;
                self.sync_queue_state();
                self.pending = Some(t);
                self.pending_seek = None;
                return true;
            }
            PlayerCommand::Next => {
                if let Some(t) = self.queue.next_track(false) {
                    self.sync_queue_state();
                    self.pending = Some(t);
                    self.pending_seek = None;
                    self.auto_skips = 0;
                    self.pending_auto = false;
                    return true;
                }
            }
            PlayerCommand::Previous => {
                if let Some(t) = self.queue.previous_track() {
                    self.sync_queue_state();
                    self.pending = Some(t);
                    self.pending_seek = None;
                    self.auto_skips = 0;
                    self.pending_auto = false;
                    return true;
                }
            }
            PlayerCommand::PlayUpcoming(i) => {
                if let Some(t) = self.queue.select_upcoming(i) {
                    self.sync_queue_state();
                    self.pending = Some(t);
                    self.pending_seek = None;
                    self.auto_skips = 0;
                    self.pending_auto = false;
                    return true;
                }
            }
            PlayerCommand::MoveUpcoming { from, to } => {
                if self.queue.move_upcoming(from, to) {
                    self.sync_queue_state();
                    self.publish();
                }
            }
            PlayerCommand::Stop => {
                self.pending = None;
                self.pending_seek = None;
                self.autoplay = None;
                self.stop_requested = true;
                self.state.ab_repeat_available = false;
                self.state.ab_repeat.clear();
                self.state.playing = false;
                self.state.paused = false;
                self.state.audio_loading = false;
                self.state.position_ms = 0;
                self.publish();
            }
            PlayerCommand::SetPaused(false) if !self.state.playing && !self.state.audio_loading => {
                self.pending = self.state.now_playing.clone();
                self.pending_auto = false;
                return self.pending.is_some();
            }
            PlayerCommand::TogglePause | PlayerCommand::SetPaused(_) => {
                // Handled by the active/idle loops.
            }
            PlayerCommand::SeekMs(_) | PlayerCommand::SetAbRepeat { .. } => {}
            PlayerCommand::Transfer { label, uri, tracks, index, position_ms, paused } => {
                if tracks.is_empty() {
                    return false;
                }
                self.state.playing = false;
                self.state.paused = paused;
                self.state.audio_loading = !paused;
                self.state.error = None;
                self.state.format_label.clear();
                self.apply_meta_command(PlayerCommand::Restore {
                    label, uri, tracks, index, position_ms, volume: self.state.volume,
                });
                self.pending = if paused { None } else { self.queue.current_track() };
                if !paused {
                    if let Some(uri) = self.queue.current_track().map(|t| t.uri) {
                        self.transfer_sync = Some((Instant::now(), position_ms, uri));
                    }
                }
                return true;
            }
            PlayerCommand::Restore {
                label,
                uri,
                tracks,
                index,
                position_ms,
                volume,
            } => {
                self.queue.set_context(label, uri, tracks, index);
                self.queue.up_next.clear();
                self.autoplay = None;
                self.autoplay_suppress = None;
                self.auto_skips = 0;
                self.pending_auto = false;
                self.state.volume = volume.clamp(0.0, 1.5);
                self.state.position_ms = position_ms;
                self.state.now_playing = self.queue.current_track();
                self.state.duration_ms = self.state.now_playing.as_ref().map_or(0, |t| t.duration_ms);
                self.state.ab_repeat_available = false;
                self.state.ab_repeat.clear();
                self.state.playback_generation = self.state.playback_generation.wrapping_add(1);
                self.pending_seek = (position_ms > 0).then_some(position_ms);
                self.sync_queue_state();
                self.publish();
            }
        }
        false
    }

    fn play_audio(&mut self, track: Track, format: u32, mut audio: DecodedAudio) {
        // Level DJ narration before master volume, outside music EQ/effects.
        level_narration(&mut audio.samples);
        let output = AudioOutput::play_owned(audio.samples, audio.sample_rate, audio.channels,
            self.output.as_deref(), Arc::new(EqShared::new()), self.state.volume, &stream_title(&track));
        self.start_output(output, track.duration_ms, format, audio.sample_rate);
    }

    fn run_active(&mut self, mut duration_ms: u64) {
        let mut warmed = false;
        loop {
            // Drain pending commands.
            loop {
                let cmd = match self.rx.try_recv() {
                    Ok(cmd) => cmd,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.fade_player();
                        return;
                    }
                };
                if self.follow_blend() {
                    duration_ms = self.state.duration_ms;
                    warmed = false;
                }
                match cmd {
                    PlayerCommand::SetPaused(paused) => {
                        if let Some(player) = self.player.as_ref() {
                            if paused { player.pause(); } else { player.resume(); }
                            self.state.paused = paused;
                            self.state.playing = !paused;
                            self.publish();
                        }
                    }
                    PlayerCommand::TogglePause => {
                        let toggled = if let Some(player) = self.player.as_ref() {
                            Some(player.toggle_pause())
                        } else {
                            None
                        };
                        if let Some(running) = toggled {
                            self.state.paused = !running;
                            self.state.playing = running;
                            self.publish();
                        }
                    }
                    PlayerCommand::SetVolume(v) => {
                        self.state.volume = v.clamp(0.0, 1.5);
                        if let Some(player) = self.player.as_ref() {
                            player.set_volume(self.state.volume);
                        }
                        self.publish();
                    }
                    PlayerCommand::SetAbRepeat { generation, action } => {
                        if generation == self.state.playback_generation && self.state.ab_repeat_available {
                            if let Some(player) = self.player.as_ref() {
                                let position = player.position_ms();
                                if self.state.ab_repeat.apply(action, position, duration_ms) {
                                    // Apply B immediately, even while paused. Don't toggle playback.
                                    if let Some((start, _)) = self.state.ab_repeat.bounds() {
                                        if player.seek_ms(start).is_ok() {
                                            self.state.position_ms = start;
                                        } else {
                                            self.state.ab_repeat.clear();
                                        }
                                    }
                                    self.publish();
                                }
                            }
                        }
                    }
                    PlayerCommand::SeekMs(ms) => {
                        let target = self.state.ab_repeat.seek_target(ms.min(duration_ms));
                        if let Some(player) = self.player.as_ref() {
                            if player.seek_ms(target).is_err() && self.state.ab_repeat != AbRepeat::Off {
                                self.state.ab_repeat.clear();
                                self.publish();
                                continue;
                            }
                        }
                        self.state.position_ms = target;
                        self.publish();
                    }
                    PlayerCommand::Stop => {
                        self.stop_requested = true;
                        self.autoplay = None;
                        self.state.playing = false;
                        self.state.paused = false;
                        self.state.audio_loading = false;
                        self.state.position_ms = 0;
                        self.state.format_label.clear();
                        self.state.ab_repeat_available = false;
                        self.state.ab_repeat.clear();
                        self.publish();
                        self.fade_player();
                        return;
                    }
                    PlayerCommand::Next => {
                        if let Some(t) = self.queue.next_track(false) {
                            self.sync_queue_state();
                            self.pending = Some(t);
                            self.pending_seek = None;
                            self.auto_skips = 0;
                            self.pending_auto = false;
                            self.fade_player();
                            return;
                        } else if self.next_from_autoplay() {
                            return;
                        }
                    }
                    PlayerCommand::Previous => {
                        self.state.ab_repeat.clear();
                        let pos = self
                            .player
                            .as_ref()
                            .map(|p| p.position_ms())
                            .unwrap_or(0);
                        if pos > 3000 {
                            if let Some(player) = self.player.as_ref() {
                                let _ = player.seek_ms(0);
                            }
                            self.state.position_ms = 0;
                            self.publish();
                        } else if let Some(t) = self.queue.previous_track() {
                            self.sync_queue_state();
                            self.pending = Some(t);
                            self.pending_seek = None;
                            self.auto_skips = 0;
                            self.pending_auto = false;
                            self.fade_player();
                            return;
                        } else {
                            if let Some(player) = self.player.as_ref() {
                                let _ = player.seek_ms(0);
                            }
                            self.state.position_ms = 0;
                            self.publish();
                        }
                    }
                    other => {
                        let changes_track = self.apply_meta_command(other);
                        if changes_track {
                            self.fade_player();
                            return;
                        }
                    }
                }
            }
            if self.stop_requested || self.pending.is_some() {
                self.fade_player();
                return;
            }
            self.absorb_autoplay();
            self.maybe_prefetch_autoplay();
            let Some(player) = self.player.as_ref() else {
                return;
            };
            let mut pos = player.position_ms();
            if self.follow_blend() {
                duration_ms = self.state.duration_ms;
                warmed = false;
                pos = self.state.position_ms;
            }
            self.prepare_blend(pos);
            let Some(player) = self.player.as_ref() else {
                return;
            };
            // Open the output again at the same place: now, or on the next press of play.
            if player.is_lost() {
                self.reopen_output(pos);
                return;
            }
            let finished = player.is_finished();
            if self.state.ab_repeat != AbRepeat::Off && player.stream_error().is_some() {
                self.state.ab_repeat.clear();
                self.state.ab_repeat_available = false;
                self.publish();
            }
            if let Some(target) = self.state.ab_repeat.loop_target(pos, duration_ms, self.state.is_playing(), finished) {
                if player.stream_error().is_none() && player.seek_ms(target).is_ok() {
                    player.resume();
                    self.state.position_ms = target;
                    self.publish();
                    std::thread::sleep(Duration::from_millis(25));
                    continue;
                }
                // Failed loop seeks must not trap the player in a retry cycle.
                self.state.ab_repeat.clear();
                self.publish();
            }
            if finished {
                if let Some(error) = player.stream_error() {
                    self.fail(format!("Decode error: {error}"));
                    return;
                }
                // Repeat-one restarts in place.
                if self.queue.auto_advance && self.queue.repeat == RepeatMode::Track {
                    let _ = player.seek_ms(0);
                    player.resume();
                    self.state.position_ms = 0;
                    self.state.playing = true;
                    self.state.paused = false;
                    self.state.finished_serial = self.state.finished_serial.wrapping_add(1);
                    self.publish();
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                let next = if self.queue.auto_advance {
                    self.queue.next_track(true)
                } else {
                    None
                };
                let want_autoplay =
                    next.is_none() && self.can_autoplay() && self.autoplay_seed().is_some();
                self.state.ab_repeat_available = false;
                self.state.ab_repeat.clear();
                self.state.playing = false;
                self.state.paused = false;
                self.state.position_ms = duration_ms;
                self.state.duration_ms = duration_ms;
                self.state.finished_serial = self.state.finished_serial.wrapping_add(1);
                if want_autoplay {
                    self.state.audio_loading = true;
                    self.state.format_label = "Finding more music…".into();
                    self.publish();
                    self.player = None;
                    self.maybe_prefetch_autoplay();
                    if let Some(tracks) = self.wait_for_autoplay() {
                        if self.stop_requested || self.pending.is_some() {
                            return;
                        }
                        if self.queue.append_autoplay(tracks) > 0 {
                            if let Some(t) = self.queue.next_track(true) {
                                self.sync_queue_state();
                                self.pending = Some(t);
                                self.pending_auto = true;
                                return;
                            }
                        }
                    }
                    if self.pending.is_some() || self.stop_requested {
                        return;
                    }
                    self.state.audio_loading = false;
                    self.state.format_label.clear();
                    self.publish();
                    return;
                }
                self.publish();
                if let Some(t) = next {
                    self.sync_queue_state();
                    self.pending = Some(t);
                    self.pending_auto = true;
                }
                self.player = None;
                return;
            }
            let changed = self.state.position_ms != pos;
            self.state.position_ms = pos;
            if !self.dj_levels.is_empty() {
                self.state.dj_level = self.dj_levels.get((pos / 25) as usize).copied().unwrap_or_default();
            }
            self.state.duration_ms = duration_ms;
            // Wait out rapid skips, then warm the next track early enough to
            // cover slower links (especially Linux/WSL) before this one ends.
            if !warmed && self.state.playing && self.queue.auto_advance
                && self.queue.repeat != RepeatMode::Track
                && (pos >= 1500 || duration_ms.saturating_sub(pos) <= 12000) {
                warmed = true;
                self.prefetch_next();
            }
            if changed {
                self.publish();
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Continues on the device that is there now after the output was unplugged
    /// or reconfigured, while refusing to loop on a device that keeps vanishing.
    fn reopen_output(&mut self, position_ms: u64) {
        const WINDOW: Duration = Duration::from_secs(15);
        self.player = None;
        self.pending_seek = Some(position_ms);
        self.device_losses.retain(|at| at.elapsed() < WINDOW);
        self.device_losses.push(Instant::now());
        if !self.state.playing {
            // Paused: the next resume opens the output again.
            return;
        }
        if self.device_losses.len() > 4 {
            self.fail("Audio output error: the output device keeps disconnecting".into());
            return;
        }
        // Mostly it was a restart, which takes the server a moment.
        if !cfg!(test) {
            std::thread::sleep(Duration::from_secs(1));
        }
        self.pending = self.state.now_playing.clone();
        self.pending_auto = false;
    }

    fn run(mut self) {
        loop {
            // Wait for work while idle.
            if self.player.is_none() && self.pending.is_none() {
                match self.rx.recv() {
                    Ok(PlayerCommand::TogglePause) => {
                        if let Some(track) = self.state.now_playing.clone() {
                            self.pending = Some(track);
                        } else if let Some(track) = self.queue.current_track() {
                            self.pending = Some(track);
                        }
                        self.auto_skips = 0;
                        self.pending_auto = false;
                        continue;
                    }
                    Ok(PlayerCommand::SeekMs(ms)) if self.state.paused => {
                        self.state.position_ms = ms.min(self.state.duration_ms);
                        self.pending_seek = Some(self.state.position_ms);
                        self.publish();
                        continue;
                    }
                    Ok(PlayerCommand::SeekMs(ms)) => {
                        // If a track is loaded but currently idle (e.g. finished),
                        // restart it from the requested position.
                        if let Some(track) = self.state.now_playing.clone() {
                            self.pending = Some(track);
                            self.pending_seek = Some(ms);
                        }
                        self.auto_skips = 0;
                        self.pending_auto = false;
                        continue;
                    }
                    Ok(PlayerCommand::Next) => {
                        // Advance the existing queue first; only ask autoplay for
                        // a continuation when the queue is exhausted.
                        let changes = self.apply_meta_command(PlayerCommand::Next);
                        if !changes {
                            let _ = self.next_from_autoplay();
                        }
                        continue;
                    }
                    Ok(cmd) => {
                        let changes = self.apply_meta_command(cmd);
                        if !changes && self.pending.is_none() {
                            continue;
                        }
                    }
                    Err(_) => return,
                }
            }
            // Start pending tracks; commands received during loading can queue
            // another pending track.
            while let Some(track) = self.pending.take() {
                self.stop_requested = false;
                self.start_pending(track);
            }
        }
    }
}

fn level_narration(samples: &mut [f32]) {
    // One gain per clip avoids pumping between words. Target -16 dBFS RMS,
    // with at most +12 dB of boost for very quiet recordings.
    const TARGET: f32 = 0.1585;
    let energy = samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>();
    if energy == 0.0 {
        return;
    }
    let rms = (energy / samples.len() as f64).sqrt() as f32;
    if rms >= TARGET {
        return;
    }
    let gain = (TARGET / rms).min(4.0);
    for sample in samples {
        let x = *sample * gain;
        // Soft-limit only the peaks above 80% of full scale.
        *sample = if x.abs() > 0.8 {
            x.signum() * (0.8 + 0.2 * ((x.abs() - 0.8) / 0.2).tanh())
        } else {
            x
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustify_core::catalog::Track;

    #[test]
    fn narration_levels_quiet_clips_and_limits_peaks() {
        let mut speech = [0.08, -0.08];
        level_narration(&mut speech);
        assert!((speech[0] - 0.1585).abs() < 1e-5);
        assert_eq!(speech[0], -speech[1]);

        let mut quiet = [0.01; 1024];
        quiet[0] = -0.75;
        level_narration(&mut quiet);
        assert_eq!(quiet[1], 0.04);
        assert!((-1.0..-0.8).contains(&quiet[0]));
    }

    #[test]
    fn narration_preserves_silence_and_loud_clips() {
        level_narration(&mut []);
        for mut clip in [[0.0; 2], [0.95, -0.3]] {
            let original = clip;
            level_narration(&mut clip);
            assert_eq!(clip, original);
        }
    }

    fn track(id: &str) -> Track {
        Track {
            uri: format!("spotify:track:{id}"),
            title: id.into(),
            artist_names: "Artist".into(),
            playable: true,
            ..Default::default()
        }
    }

    fn artist_track(id: &str, artist: &str) -> Track {
        let mut t = track(id);
        t.artists = vec![rustify_core::catalog::ArtistRef {
            uri: format!("spotify:artist:{artist}"),
            name: artist.into(),
        }];
        t
    }

    #[test]
    fn blocked_artists_are_skipped_everywhere() {
        let mut q = QueueModel::new();
        q.set_blocked_artists(vec!["spotify:artist:a".into()]);
        let tracks = vec![
            artist_track("1", "a"),
            artist_track("2", "b"),
            artist_track("3", "a"),
            artist_track("4", "c"),
        ];
        q.set_context("Mix".into(), "spotify:playlist:1".into(), tracks, 1);
        q.add_to_queue(artist_track("q1", "a"));
        q.add_to_queue(artist_track("q2", "c"));
        let up: Vec<_> = q.upcoming(10).into_iter().map(|u| u.track.title).collect();
        assert_eq!(up, ["q2", "4"]);
        assert_eq!(q.next_track(true).unwrap().title, "q2");
        assert_eq!(q.next_track(true).unwrap().title, "4");
        assert!(q.next_track(true).is_none());
        assert_eq!(q.previous_track().unwrap().title, "2");
        assert!(q.previous_track().is_none());
        q.set_single(artist_track("5", "b"));
        assert_eq!(q.append_autoplay(vec![artist_track("x", "a"), artist_track("y", "b")]), 1);
        assert_eq!(q.next_track(true).unwrap().title, "y");
        q.set_blocked_artists(vec![]);
        q.set_context("Mix".into(), "spotify:playlist:1".into(), vec![artist_track("1", "a"), artist_track("2", "b")], 0);
        assert_eq!(q.next_track(true).unwrap().title, "2");
    }

    #[test]
    fn dj_auto_skip_applies_to_start_paging_and_rewind() {
        let mut q = QueueModel::new();
        let mut voice = track("intro");
        voice.narration = Some(rustify_core::dj::Clip::from_mp3(vec![], "Hello".into()));
        q.skip_dj_speech = true;
        let set = vec![voice.clone(), voice.clone(), track("a")];
        q.set_context("DJ".into(), rustify_core::dj::URI.into(), set.clone(), 0);
        let old = q.revision;
        q.set_context("DJ".into(), rustify_core::dj::URI.into(), set, 0);
        q.append_dj(old, vec![track("stale")]);
        assert_eq!(q.current_track().unwrap().title, "a");
        assert!(q.previous_track().is_none());
        q.append_dj(q.revision, vec![voice, track("b")]);
        assert_eq!(q.upcoming(10).len(), 1);
        assert_eq!(q.next_track(true).unwrap().title, "b");
        assert_eq!(q.previous_track().unwrap().title, "a");
        q.skip_dj_speech = false;
        assert_eq!(q.next_track(true).unwrap().title, "intro");
    }

    #[test]
    fn dj_pages_keep_order_and_restore_playback_options() {
        let mut q = QueueModel::new();
        q.repeat = RepeatMode::Track;
        q.set_shuffle(true);
        q.auto_advance = false;
        q.set_context("DJ".into(), rustify_core::dj::URI.into(), vec![track("speech"), track("a")], 0);
        assert!(q.auto_advance && !q.shuffle);
        assert_eq!(q.repeat, RepeatMode::Off);
        let revision = q.revision;
        q.append_dj(revision, vec![track("b")]);
        q.append_dj(revision, vec![track("stale")]);
        assert_eq!(q.current_track().unwrap().title, "speech");
        assert_eq!(q.select_upcoming(0).unwrap().title, "a");
        assert_eq!(q.next_track(true).unwrap().title, "b");
        assert!(q.next_track(true).is_none());
        q.set_single(track("other"));
        q.append_dj(q.revision, vec![track("stale")]);
        assert_eq!(q.context_tracks.len(), 1);
        assert!(q.shuffle && !q.auto_advance);
        assert_eq!(q.repeat, RepeatMode::Track);
    }

    #[test]
    fn license_restricted_is_only_403() {
        let status = |code| SpotifyError::Status {
            status: code,
            body: String::new(),
        };
        assert!(license_restricted(&status(403)));
        assert!(!license_restricted(&status(401)));
        assert!(!license_restricted(&status(429)));
        assert!(!license_restricted(&SpotifyError::MissingToken));
    }

    #[test]
    fn context_next_previous_and_repeat() {
        let mut q = QueueModel::new();
        let tracks: Vec<Track> = (0..3).map(|i| track(&i.to_string())).collect();
        q.set_context("ctx".into(), "spotify:playlist:p".into(), tracks, 0);
        assert_eq!(q.next_track(true).unwrap().uri, "spotify:track:1");
        assert_eq!(q.next_track(true).unwrap().uri, "spotify:track:2");
        assert!(q.next_track(true).is_none());
        q.repeat = RepeatMode::Context;
        assert_eq!(q.next_track(true).unwrap().uri, "spotify:track:0");
        assert_eq!(q.previous_track().unwrap().uri, "spotify:track:2");
        assert_eq!(q.previous_track().unwrap().uri, "spotify:track:1");
        let up = q.upcoming(10);
        assert_eq!(up.len(), 3);
        assert_eq!(up[0].track.uri, "spotify:track:2");
        assert_eq!(up[1].track.uri, "spotify:track:0");
        assert_eq!(up[2].track.uri, "spotify:track:1");
    }

    #[test]
    fn user_queue_wins_over_context() {
        let mut q = QueueModel::new();
        q.set_context("ctx".into(), "c".into(), vec![track("a"), track("b")], 0);
        q.play_next(track("q1"));
        q.add_to_queue(track("q2"));
        let up = q.upcoming(10);
        assert_eq!(up[0].track.title, "q1");
        assert_eq!(up[1].track.title, "q2");
        assert_eq!(up[2].track.title, "b");
        assert_eq!(q.next_track(true).unwrap().title, "q1");
        assert_eq!(q.next_track(true).unwrap().title, "q2");
        assert_eq!(q.next_track(true).unwrap().title, "b");
        assert_eq!(q.context_index, 1);
    }

    #[test]
    fn shuffle_visits_every_track_once() {
        let mut q = QueueModel::new();
        q.set_shuffle(true);
        let tracks: Vec<Track> = (0..8).map(|i| track(&i.to_string())).collect();
        q.set_context("ctx".into(), "c".into(), tracks, 3);
        let mut seen = vec![3usize];
        for _ in 0..7 {
            let t = q.next_track(true).unwrap();
            let idx: usize = t.title.parse().unwrap();
            assert!(!seen.contains(&idx), "duplicate {idx}");
            seen.push(idx);
        }
        assert!(q.next_track(true).is_none());
        seen.sort();
        assert_eq!(seen, (0..8).collect::<Vec<_>>());
    }

    #[test]
    fn select_upcoming_user_and_context() {
        let mut q = QueueModel::new();
        q.set_context("ctx".into(), "c".into(), vec![track("a"), track("b"), track("c")], 0);
        q.add_to_queue(track("u"));
        let up = q.upcoming(10);
        assert_eq!(up.len(), 3); // u, b, c (context index 0 => next b)
        let picked = q.select_upcoming(0).unwrap();
        assert_eq!(picked.title, "u");
        assert!(q.up_next.is_empty());
        let picked = q.select_upcoming(1).unwrap(); // after removal upcoming = b, c
        assert_eq!(picked.title, "c");
        assert_eq!(q.context_index, 2);
    }

    #[test]
    fn autoplay_continues_after_context_end() {
        let mut q = QueueModel::new();
        q.set_context("ctx".into(), "spotify:playlist:p".into(), vec![track("a"), track("b")], 0);
        assert_eq!(q.next_track(true).unwrap().title, "b");
        assert!(q.next_track(true).is_none());
        assert_eq!(q.append_autoplay(vec![track("x"), track("y")]), 2);
        assert_eq!(q.append_autoplay(vec![track("x"), track("z")]), 1);
        let up = q.upcoming(10);
        assert_eq!(up.len(), 3);
        assert_eq!(up[0].track.title, "x");
        assert!(matches!(up[0].source, UpcomingSource::Autoplay(0)));
        assert_eq!(q.next_track(true).unwrap().title, "x");
        assert_eq!(q.current_track().unwrap().title, "x");
        assert_eq!(q.next_track(true).unwrap().title, "y");
        assert_eq!(q.previous_track().unwrap().title, "x");
        assert_eq!(q.previous_track().unwrap().title, "b");
        assert_eq!(q.current_track().unwrap().title, "b");
        assert_eq!(q.next_track(true).unwrap().title, "x");
        assert_eq!(q.next_track(true).unwrap().title, "y");
        assert_eq!(q.next_track(true).unwrap().title, "z");
        assert!(q.next_track(true).is_none());
    }

    #[test]
    fn shuffle_then_autoplay_keeps_context_order_intact() {
        let mut q = QueueModel::new();
        q.set_shuffle(true);
        let tracks: Vec<Track> = (0..4).map(|i| track(&i.to_string())).collect();
        q.set_context("ctx".into(), "spotify:playlist:p".into(), tracks, 0);
        for _ in 0..3 {
            assert!(q.next_track(true).is_some());
        }
        assert!(q.next_track(true).is_none());
        assert_eq!(q.append_autoplay(vec![track("x"), track("y")]), 2);
        let up = q.upcoming(10);
        assert_eq!(up.len(), 2);
        assert_eq!(up[0].track.title, "x");
        assert!(matches!(up[0].source, UpcomingSource::Autoplay(0)));
        assert_eq!(q.next_track(true).unwrap().title, "x");
        assert_eq!(q.next_track(true).unwrap().title, "y");
        assert!(q.next_track(true).is_none());
    }

    #[test]
    fn select_upcoming_autoplay_track() {
        let mut q = QueueModel::new();
        q.set_context("ctx".into(), "spotify:playlist:p".into(), vec![track("a")], 0);
        q.append_autoplay(vec![track("x"), track("y"), track("z")]);
        let up = q.upcoming(10);
        assert_eq!(up[0].track.title, "x");
        assert_eq!(up[1].track.title, "y");
        let picked = q.select_upcoming(1).unwrap();
        assert_eq!(picked.title, "y");
        assert_eq!(q.current_track().unwrap().title, "y");
        assert_eq!(q.next_track(true).unwrap().title, "z");
        assert_eq!(q.previous_track().unwrap().title, "y");
    }
}

#[cfg(test)]
mod blends {
    use super::*;

    const CONTEXT: &str = "spotify:playlist:p";

    fn blend(leave_ms: u64) -> Blend {
        Blend {
            leave_ms, enter_ms: 500, length_ms: 800, speed: 1.,
            volume: VolumeBlend::Smooth, eq: EqBlend::None, filter: FilterBlend::None,
        }
    }
    fn pairs(tracks: &[Track]) -> HashMap<(String, String), Blend> {
        tracks.windows(2).map(|t| ((t[0].uri.clone(), t[1].uri.clone()), blend(1500))).collect()
    }
    fn mix(tracks: &[Track]) -> PlayerCommand {
        PlayerCommand::SetMix { context_uri: CONTEXT.into(), blends: pairs(tracks) }
    }
    fn track(id: &str) -> Track {
        Track { uri: format!("spotify:track:{id}"), title: id.into(), playable: true, ..Default::default() }
    }

    #[test]
    fn a_blend_needs_auto_advance_its_context_and_a_known_pair() {
        let tracks: Vec<Track> = ["a", "b", "c", "d"].map(track).into();
        let a = tracks[0].clone();
        let queue = || {
            let mut q = QueueModel::new();
            q.set_context("Mix".into(), CONTEXT.into(), tracks.clone(), 0);
            q.mix_context = CONTEXT.into();
            q.blends = pairs(&tracks);
            q
        };
        let next = |q: &QueueModel, current: &Track| q.next_blend(current).map(|(t, _)| t.title.clone());
        let mut q = queue();
        assert_eq!(next(&q, &a).as_deref(), Some("b"));
        assert_eq!(next(&q, &tracks[1]), None, "not the current song");
        q.auto_advance = false;
        assert_eq!(next(&q, &a), None);
        q.auto_advance = true;
        q.repeat = RepeatMode::Track;
        assert_eq!(next(&q, &a), None);
        q.repeat = RepeatMode::Context;
        assert_eq!(next(&q, &a).as_deref(), Some("b"));
        q.mix_context = "spotify:playlist:other".into();
        assert_eq!(next(&q, &a), None);
        let mut q = queue();
        q.blends.clear();
        assert_eq!(next(&q, &a), None);
        let mut q = queue();
        q.play_next(track("x"));
        assert_eq!(next(&q, &a), None, "the user queue comes first");
        q.blends.insert((a.uri.clone(), "spotify:track:x".into()), blend(1500));
        assert_eq!(next(&q, &a).as_deref(), Some("x"));
        let mut q = queue();
        q.context_tracks[1].playable = false;
        assert_eq!(next(&q, &a), None, "c comes next, and nothing is known about that");
        q.blends.insert((a.uri.clone(), tracks[2].uri.clone()), blend(1500));
        assert_eq!(next(&q, &a).as_deref(), Some("c"));
    }

    #[test]
    fn the_queue_knows_what_comes_next() {
        for shuffle in [false, true] {
            for repeat in [RepeatMode::Off, RepeatMode::Context] {
                let mut q = QueueModel::new();
                q.repeat = repeat;
                q.set_shuffle(shuffle);
                let mut tracks: Vec<Track> = ["a", "b", "c", "d", "e", "f"].map(track).into();
                tracks[2].playable = false;
                tracks[4].artists = vec![catalog::ArtistRef { uri: "spotify:artist:x".into(), name: "X".into() }];
                q.set_blocked_artists(vec!["spotify:artist:x".into()]);
                q.set_context("Mix".into(), CONTEXT.into(), tracks.clone(), 1);
                q.add_to_queue(tracks[2].clone());
                q.add_to_queue(track("queued"));
                q.append_autoplay(vec![track("more"), tracks[4].clone(), track("and more")]);
                for _ in 0..12 {
                    let expected = q.peek_next().map(|t| t.title.clone());
                    let wraps = shuffle && repeat == RepeatMode::Context && expected.is_none();
                    let next = q.next_track(true).map(|t| t.title);
                    assert!(wraps || next == expected, "{next:?} instead of {expected:?}");
                }
            }
        }
    }

    #[test]
    fn the_queue_follows_a_song_that_already_plays() {
        let mut q = QueueModel::new();
        let tracks: Vec<Track> = ["a", "b", "c"].map(track).into();
        q.set_context("Mix".into(), CONTEXT.into(), tracks.clone(), 0);
        q.advance_to(&tracks[1].uri);
        assert_eq!(q.context_index, 1);
        // Queued while c was already mixed in.
        q.play_next(track("x"));
        q.advance_to(&tracks[2].uri);
        assert_eq!((q.context_index, q.peek_next().unwrap().title.as_str()), (2, "x"));
    }

    /// Four local songs of three seconds, and a player that is neither heard nor signed in.
    fn play(start: usize) -> (Player, Vec<Track>) {
        static SONGS: std::sync::LazyLock<Vec<Track>> = std::sync::LazyLock::new(|| {
            let dir = std::env::current_exe().unwrap().with_extension("songs");
            for name in ["HOME", "XDG_DATA_HOME", "LOCALAPPDATA", "SPOTIFY_DBRTS"] {
                std::env::set_var(name, &dir);
            }
            std::env::set_var("SPOTIFY_ACCESS_TOKEN", "none");
            std::env::set_var("RUSTIFY_FIXTURE", &dir);
            std::fs::create_dir_all(&dir).unwrap();
            let files: Vec<_> = ["a", "b", "c", "d"].map(|title| {
                let path = dir.join(format!("{title}.wav"));
                let mut wav = b"RIFF\xa4\xbb\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
                wav.extend([8000u32, 16_000].map(u32::to_le_bytes).concat());
                wav.extend(b"\x02\0\x10\0data\x80\xbb\0\0");
                wav.extend((0..24_000).flat_map(|n| ((n % 80 - 40) as i16 * 200).to_le_bytes()));
                std::fs::write(&path, wav).unwrap();
                rustify_core::local_files::LocalFile {
                    uri: format!("spotify:local:x:x:{title}:3"), path, title: title.into(),
                    artist: String::new(), album: String::new(), duration_ms: 3000,
                }
            }).into();
            rustify_core::local_files::save_registry(&files).unwrap();
            files.iter().map(|f| f.as_track()).collect()
        });
        let tracks = SONGS.clone();
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let session = rt.block_on(AuthSession::from_default()).unwrap();
        let player = Player::spawn_with(session, AudioCache::new(std::env::current_exe().unwrap().with_extension("no-cache"), 0));
        player.play_context("Mix".into(), CONTEXT.into(), tracks.clone(), start);
        until(&player, "the start", |s| s.playing);
        assert_eq!(player.snapshot().audio_backend, "silent lab output");
        (player, tracks)
    }
    fn until(player: &Player, what: &str, done: impl Fn(&PlayerState) -> bool) -> Arc<PlayerState> {
        let start = Instant::now();
        loop {
            let state = player.snapshot();
            if done(&state) {
                return state;
            }
            assert!(state.error.is_none(), "{:?}", state.error);
            assert!(start.elapsed() < Duration::from_secs(10), "waited in vain: {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn title(state: &PlayerState) -> &str {
        &state.now_playing.as_ref().unwrap().title
    }

    #[test]
    fn a_blend_ends_in_the_state_of_a_normal_advance() {
        let (player, tracks) = play(0);
        player.send(mix(&tracks[..2]));
        let before = until(&player, "the blend", |s| {
            assert!(!s.audio_loading && title(s) == "a");
            s.mixing
        });
        assert!((1500..1700).contains(&before.position_ms), "{}", before.position_ms);
        let after = until(&player, "the middle", |s| {
            assert!(!s.audio_loading && s.playing && s.mixing);
            title(s) == "b"
        });
        assert!((900..1100).contains(&after.position_ms), "{}", after.position_ms);
        assert_eq!(after.playback_generation, before.playback_generation + 1);
        assert_eq!(after.finished_serial, before.finished_serial + 1);
        assert_eq!((after.context_index, after.upcoming.len(), after.duration_ms), (1, 2, 3000));
        assert_eq!(after.format_label, "Local file · 8.0 kHz");
        assert!(after.ab_repeat_available);
        until(&player, "the end of the blend", |s| {
            assert!(!s.audio_loading && title(s) == "b");
            !s.mixing
        });
        // Nothing is known about b and c.
        let end = until(&player, "the next song", |s| {
            assert!(!s.mixing);
            title(s) == "c" && s.playing
        });
        assert_eq!(end.playback_generation, after.playback_generation + 1);
        assert_eq!(end.finished_serial, after.finished_serial + 1);
    }

    #[test]
    fn a_seek_another_output_or_next_ends_a_blend() {
        let (player, tracks) = play(0);
        player.send(mix(&tracks));
        until(&player, "the blend", |s| s.mixing);
        player.seek_ms(200);
        let state = until(&player, "the seek", |s| !s.mixing);
        assert!(title(&state) == "a" && state.position_ms < 500);
        until(&player, "the blend again", |s| s.mixing);
        until(&player, "the middle", |s| title(s) == "b" && s.mixing);
        player.send(PlayerCommand::SetOutput(Some("Speakers".into())));
        let state = until(&player, "the other output", |s| !s.mixing && s.playing && !s.audio_loading);
        assert!(title(&state) == "b" && state.position_ms > 850, "{}", state.position_ms);
        until(&player, "the next blend", |s| s.mixing);
        until(&player, "the middle", |s| title(s) == "c");
        player.next();
        let state = until(&player, "next", |s| title(s) == "d" && s.playing);
        assert!(!state.mixing && state.position_ms < 500);
    }

    #[test]
    fn a_blend_can_be_called_off_until_it_begins() {
        let (player, tracks) = play(0);
        // It is ready by then.
        let ready = |player: &Player| until(player, "a second", |s| s.position_ms > 1000);
        let no_blend = |player: &Player, next: &str| {
            let state = until(player, "the next song", |s| {
                assert!(!s.mixing);
                title(s) == next && s.playing
            });
            assert!(state.position_ms < 500, "from its start");
        };
        player.send(mix(&tracks));
        ready(&player);
        player.send(PlayerCommand::SetMix { context_uri: CONTEXT.into(), blends: HashMap::new() });
        no_blend(&player, "b");
        // A file that is not there.
        let mut gone = tracks[2].clone();
        gone.uri.push('x');
        player.play_next(gone.clone());
        player.send(mix(&[tracks[1].clone(), gone, tracks[3].clone()]));
        ready(&player);
        until(&player, "the end", |s| {
            assert!(!s.mixing);
            s.position_ms > 2500
        });
        player.send(PlayerCommand::ClearQueue);
        no_blend(&player, "c");
        player.send(mix(&tracks));
        ready(&player);
        let generation = player.snapshot().playback_generation;
        player.send(PlayerCommand::SetAbRepeat { generation, action: AbRepeatAction::SetStart });
        no_blend(&player, "d");
    }
}
