//! Platform transport controls: Windows SMTC, Linux MPRIS2 D-Bus and macOS
//! Now Playing / remote commands.
#[cfg(windows)]
use super::*;
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
use super::*;

#[cfg(windows)]
use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(windows)]
use std::sync::atomic::{AtomicI8, Ordering};
#[cfg(windows)]
use windows::{
    core::{factory, Result, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus as Status, MediaPlaybackType,
        PlaybackPositionChangeRequestedEventArgs as Seek, SystemMediaTransportControls as Controls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Press,
        SystemMediaTransportControlsTimelineProperties as Timeline,
    },
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
};

#[cfg(target_os = "linux")]
mod linux {
    use rust_glass::winit::window::Window;
    use rustify_player::{Player, PlayerState, RepeatMode};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicI8, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use zbus::blocking::Connection;
    use zbus::interface;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Str, Value};

    const BUS_NAME: &str = "org.mpris.MediaPlayer2.rustify";
    const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
    const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

    struct MprisRoot;

    #[interface(name = "org.mpris.MediaPlayer2")]
    impl MprisRoot {
        #[zbus(property)]
        fn can_quit(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_raise(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn has_track_list(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn identity(&self) -> String {
            "Koldify".into()
        }
        #[zbus(property)]
        fn desktop_entry(&self) -> String {
            "rustify".into()
        }
        #[zbus(property)]
        fn supported_uri_schemes(&self) -> Vec<String> {
            Vec::new()
        }
        #[zbus(property)]
        fn supported_mime_types(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct MprisState {
        status: &'static str,
        track_id: String,
        title: String,
        artists: Vec<String>,
        album: Option<String>,
        art_url: Option<String>,
        duration_ms: u64,
        shuffle: bool,
        loop_status: &'static str,
        volume: f64,
        pending_seek: Option<i64>,
    }

    impl Default for MprisState {
        fn default() -> Self {
            Self {
                status: "Stopped",
                track_id: String::new(),
                title: String::new(),
                artists: Vec::new(),
                album: None,
                art_url: None,
                duration_ms: 0,
                shuffle: false,
                loop_status: "None",
                volume: 0.0,
                pending_seek: None,
            }
        }
    }

    fn text_value(s: &str) -> OwnedValue {
        OwnedValue::from(Str::from(s.to_string()))
    }

    impl MprisState {
        fn metadata(&self) -> HashMap<String, OwnedValue> {
            let mut map = HashMap::new();
            if self.track_id.is_empty() {
                return map;
            }
            if let Ok(path) = OwnedObjectPath::try_from(self.track_id.clone()) {
                map.insert("mpris:trackid".into(), OwnedValue::from(path.into_inner()));
            }
            map.insert(
                "mpris:length".into(),
                OwnedValue::from(self.duration_ms.saturating_mul(1000) as i64),
            );
            map.insert("xesam:title".into(), text_value(&self.title));
            if !self.artists.is_empty() {
                if let Ok(v) = OwnedValue::try_from(Value::from(self.artists.clone())) {
                    map.insert("xesam:artist".into(), v);
                }
            }
            if let Some(album) = &self.album {
                if !album.is_empty() {
                    map.insert("xesam:album".into(), text_value(album));
                }
            }
            if let Some(art_url) = &self.art_url {
                if !art_url.is_empty() {
                    map.insert("mpris:artUrl".into(), text_value(art_url));
                }
            }
            map
        }
    }

    fn track_id(uri: &str) -> String {
        let mut hash = 0xcbf29ce484222325u64;
        for byte in uri.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("/org/rustify/track/{hash:016x}")
    }

    struct MprisPlayer {
        state: Arc<Mutex<MprisState>>,
        player: Player,
        direction: Arc<AtomicI8>,
    }

    impl MprisPlayer {
        fn with_state<R>(&self, f: impl FnOnce(&MprisState) -> R) -> R {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            f(&guard)
        }
        fn lock_state(&self) -> std::sync::MutexGuard<'_, MprisState> {
            self.state.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl MprisPlayer {
        #[zbus(property)]
        fn playback_status(&self) -> String {
            self.with_state(|s| s.status.to_string())
        }
        #[zbus(property)]
        fn loop_status(&self) -> String {
            self.with_state(|s| s.loop_status.to_string())
        }
        #[zbus(property)]
        fn set_loop_status(&self, value: String) {
            let (mode, name) = match value.as_str() {
                "Playlist" => (RepeatMode::Context, "Playlist"),
                "Track" => (RepeatMode::Track, "Track"),
                _ => (RepeatMode::Off, "None"),
            };
            self.lock_state().loop_status = name;
            self.player.set_repeat(mode);
        }
        #[zbus(property)]
        fn rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn shuffle(&self) -> bool {
            self.with_state(|s| s.shuffle)
        }
        #[zbus(property)]
        fn set_shuffle(&self, value: bool) {
            self.lock_state().shuffle = value;
            self.player.set_shuffle(value);
        }
        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, OwnedValue> {
            self.with_state(|s| s.metadata())
        }
        #[zbus(property)]
        fn volume(&self) -> f64 {
            self.with_state(|s| s.volume)
        }
        #[zbus(property)]
        fn set_volume(&self, value: f64) {
            if !value.is_finite() {
                return;
            }
            let volume = value.clamp(0.0, 1.0);
            self.lock_state().volume = volume;
            self.player.set_volume(volume as f32);
        }
        #[zbus(property)]
        fn position(&self) -> i64 {
            self.player.snapshot().position_ms.saturating_mul(1000) as i64
        }
        #[zbus(property)]
        fn can_play(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_pause(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_seek(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_go_next(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_go_previous(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_control(&self) -> bool {
            true
        }

        fn next(&self) {
            self.direction.store(1, Ordering::Relaxed);
            self.player.next();
        }
        fn previous(&self) {
            self.direction.store(-1, Ordering::Relaxed);
            self.player.previous();
        }
        fn pause(&self) {
            let a = self.player.snapshot();
            if a.is_playing() {
                self.player.toggle_pause();
            }
        }
        fn play(&self) {
            let a = self.player.snapshot();
            if !a.is_playing() && !a.audio_loading && a.now_playing.is_some() {
                self.player.toggle_pause();
            }
        }
        fn play_pause(&self) {
            let a = self.player.snapshot();
            if a.now_playing.is_some() {
                self.player.toggle_pause();
            }
        }
        fn stop(&self) {
            self.player.stop();
        }
        fn seek(&self, offset: i64) {
            let a = self.player.snapshot();
            let current = a.position_ms as i64;
            let maximum = a.duration_ms as i64;
            let target = current
                .saturating_add(offset / 1000)
                .clamp(0, maximum.max(0));
            self.player.seek_ms(target as u64);
            self.lock_state().pending_seek = Some(target.saturating_mul(1000));
        }
        fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
            let duration_ms = {
                let state = self.lock_state();
                if state.track_id != track_id.as_str() {
                    return;
                }
                state.duration_ms
            };
            let maximum = duration_ms.saturating_mul(1000) as i64;
            let target = position.clamp(0, maximum.max(0));
            self.player.seek_ms((target / 1000) as u64);
            self.lock_state().pending_seek = Some(target);
        }
    }

    pub struct Media {
        conn: Connection,
        state: Arc<Mutex<MprisState>>,
        last_uri: Option<String>,
        last_pos_ms: u64,
        last_at: Instant,
        pub direction: Arc<AtomicI8>,
    }

    impl Media {
        pub fn start(_w: &Window, player: &Player) -> Option<Self> {
            Self::attach(player)
        }

        fn attach(player: &Player) -> Option<Self> {
            let direction = Arc::new(AtomicI8::new(0));
            let mut initial = MprisState::default();
            initial.volume = f64::from(player.snapshot().volume.clamp(0.0, 1.0));
            let state = Arc::new(Mutex::new(initial));
            let iface = MprisPlayer {
                state: state.clone(),
                player: player.clone(),
                direction: direction.clone(),
            };
            let conn = zbus::blocking::connection::Builder::session()
                .ok()?
                .name(BUS_NAME)
                .ok()?
                .serve_at(OBJECT_PATH, MprisRoot)
                .ok()?
                .serve_at(OBJECT_PATH, iface)
                .ok()?
                .build()
                .ok()?;
            Some(Self {
                conn,
                state,
                last_uri: None,
                last_pos_ms: 0,
                last_at: Instant::now(),
                direction,
            })
        }

        fn notify(&self, props: &[&'static str]) -> Result<(), ()> {
            let iface_ref = self
                .conn
                .object_server()
                .interface::<_, MprisPlayer>(OBJECT_PATH)
                .map_err(|_| ())?;
            let iface = iface_ref.get();
            for name in props {
                let result = match *name {
                    "PlaybackStatus" => {
                        zbus::block_on(iface.playback_status_changed(iface_ref.signal_emitter()))
                    }
                    "Metadata" => {
                        zbus::block_on(iface.metadata_changed(iface_ref.signal_emitter()))
                    }
                    "LoopStatus" => {
                        zbus::block_on(iface.loop_status_changed(iface_ref.signal_emitter()))
                    }
                    "Shuffle" => zbus::block_on(iface.shuffle_changed(iface_ref.signal_emitter())),
                    "Volume" => zbus::block_on(iface.volume_changed(iface_ref.signal_emitter())),
                    _ => Ok(()),
                };
                result.map_err(|_| ())?;
            }
            Ok(())
        }

        pub fn sync(&mut self, a: &PlayerState) -> Result<(), ()> {
            let now = Instant::now();
            let elapsed_ms = now.duration_since(self.last_at).as_millis() as i64;
            let mut changed: Vec<&'static str> = Vec::new();
            let mut seek_signal: Option<i64> = None;
            let uri = a.now_playing.as_ref().map(|s| s.uri.clone());
            let track_changed = uri != self.last_uri;
            {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let status = if a.now_playing.is_none() {
                    "Stopped"
                } else if a.is_playing() || a.audio_loading {
                    "Playing"
                } else if a.paused {
                    "Paused"
                } else {
                    "Stopped"
                };
                if state.status != status {
                    state.status = status;
                    changed.push("PlaybackStatus");
                }
                let loop_status = match a.repeat {
                    RepeatMode::Off => "None",
                    RepeatMode::Context => "Playlist",
                    RepeatMode::Track => "Track",
                };
                if state.loop_status != loop_status {
                    state.loop_status = loop_status;
                    changed.push("LoopStatus");
                }
                if state.shuffle != a.shuffle {
                    state.shuffle = a.shuffle;
                    changed.push("Shuffle");
                }
                let volume = f64::from(a.volume.clamp(0.0, 1.0));
                if (state.volume - volume).abs() > 1e-6 {
                    state.volume = volume;
                    changed.push("Volume");
                }
                if track_changed {
                    state.track_id = uri.as_deref().map(track_id).unwrap_or_default();
                    if let Some(song) = &a.now_playing {
                        state.title = song.title.clone();
                        state.artists = if !song.artists.is_empty() {
                            song.artists.iter().map(|x| x.name.clone()).collect()
                        } else if !song.artist_names.is_empty() {
                            vec![song.artist_names.clone()]
                        } else {
                            Vec::new()
                        };
                        state.album = song.album.as_ref().map(|x| x.name.clone());
                        state.art_url = song.art.pick(640).filter(|u| !u.is_empty());
                        state.duration_ms = song.duration_ms;
                    } else {
                        state.title.clear();
                        state.artists.clear();
                        state.album = None;
                        state.art_url = None;
                        state.duration_ms = 0;
                    }
                    changed.push("Metadata");
                } else if let Some(song) = &a.now_playing {
                    let art_url = song.art.pick(640).filter(|u| !u.is_empty());
                    if state.duration_ms != song.duration_ms || state.art_url != art_url {
                        state.duration_ms = song.duration_ms;
                        state.art_url = art_url;
                        changed.push("Metadata");
                    }
                }
                if let Some(pos) = state.pending_seek.take() {
                    seek_signal = Some(pos);
                }
            }
            if seek_signal.is_none() && !track_changed {
                let actual = a.position_ms as i64 - self.last_pos_ms as i64;
                let expected = if a.is_playing() { elapsed_ms } else { 0 };
                if (actual - expected).abs() > 1500 {
                    seek_signal = Some(a.position_ms.saturating_mul(1000) as i64);
                }
            }
            self.last_uri = uri;
            self.last_pos_ms = a.position_ms;
            self.last_at = now;
            if !changed.is_empty() {
                self.notify(&changed)?;
            }
            if let Some(pos) = seek_signal {
                self.conn
                    .emit_signal(None::<&str>, OBJECT_PATH, PLAYER_IFACE, "Seeked", &(pos,))
                    .map_err(|_| ())?;
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn metadata_has_mpris_fields() {
            let state = MprisState {
                track_id: track_id("spotify:track:abc"),
                title: "Title".into(),
                artists: vec!["A".into(), "B".into()],
                album: Some("Album".into()),
                art_url: Some("https://i.scdn.co/image/abc".into()),
                duration_ms: 61_000,
                ..Default::default()
            };
            let m = state.metadata();
            assert!(m.contains_key("mpris:trackid"));
            assert!(m.contains_key("xesam:title"));
            assert!(m.contains_key("xesam:artist"));
            assert!(m.contains_key("xesam:album"));
            assert_eq!(
                String::try_from(m["mpris:artUrl"].try_clone().unwrap()).unwrap(),
                "https://i.scdn.co/image/abc"
            );
            assert!(m.contains_key("mpris:length"));

            let without_art = MprisState {
                art_url: None,
                ..state
            };
            assert!(!without_art.metadata().contains_key("mpris:artUrl"));
        }

        #[test]
        fn track_ids_are_object_paths_and_unique() {
            let a = track_id("spotify:track:abc");
            let b = track_id("spotify:track:def");
            assert!(a.starts_with("/org/rustify/track/"));
            assert_ne!(a, b);
            assert!(OwnedObjectPath::try_from(a).is_ok());
        }

        #[test]
        #[ignore = "requires a D-Bus session bus and a dummy token"]
        fn live_mpris_service() {
            use rustify_core::catalog::{AlbumRef, ArtistRef, ImageSource, Track};
            let data = std::env::temp_dir().join(format!("rustify-mpris-{}", std::process::id()));
            std::env::set_var("XDG_DATA_HOME", &data);
            std::env::set_var("SPOTIFY_ACCESS_TOKEN", "test-token");
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let session = rt
                .block_on(rustify_core::AuthSession::from_default())
                .expect("test session");
            let player = Player::spawn(session);
            let mut media = Media::attach(&player).expect("session bus");
            let mut state = PlayerState::default();
            let mut song = Track::default();
            song.uri = "spotify:track:rustifytest".into();
            song.title = "Test Title".into();
            song.artist_names = "Test Artist".into();
            song.artists = vec![ArtistRef {
                uri: "spotify:artist:1".into(),
                name: "Test Artist".into(),
            }];
            song.album = Some(AlbumRef {
                uri: "spotify:album:1".into(),
                name: "Test Album".into(),
            });
            song.art.sources.push(ImageSource {
                url: "https://i.scdn.co/image/testcover".into(),
                width: Some(640),
                height: Some(640),
            });
            song.duration_ms = 123_000;
            state.now_playing = Some(song);
            state.playing = true;
            state.duration_ms = 123_000;
            state.position_ms = 5_000;
            state.repeat = RepeatMode::Context;
            state.shuffle = true;
            media.sync(&state).unwrap();

            let conn = Connection::session().unwrap();
            let reply = conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "GetNameOwner",
                    &(BUS_NAME,),
                )
                .unwrap();
            let owner: String = reply.body().deserialize().unwrap();
            assert!(owner.starts_with(':'));

            let reply = conn
                .call_method(
                    Some(BUS_NAME),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &(PLAYER_IFACE,),
                )
                .unwrap();
            let props: HashMap<String, OwnedValue> = reply.body().deserialize().unwrap();
            let text = |v: &OwnedValue| String::try_from(v.try_clone().unwrap()).unwrap();
            assert_eq!(text(&props["PlaybackStatus"]), "Playing");
            assert!(bool::try_from(&props["Shuffle"]).unwrap());
            assert_eq!(text(&props["LoopStatus"]), "Playlist");
            let metadata: HashMap<String, OwnedValue> =
                HashMap::try_from(props["Metadata"].try_clone().unwrap()).unwrap();
            assert_eq!(text(&metadata["xesam:title"]), "Test Title");
            assert_eq!(
                text(&metadata["mpris:artUrl"]),
                "https://i.scdn.co/image/testcover"
            );
            assert_eq!(
                i64::try_from(&metadata["mpris:length"]).unwrap(),
                123_000_000
            );
            assert!(metadata.contains_key("mpris:trackid"));

            let reply = conn
                .call_method(
                    Some(BUS_NAME),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &("org.mpris.MediaPlayer2", "Identity"),
                )
                .unwrap();
            let identity: OwnedValue = reply.body().deserialize().unwrap();
            assert_eq!(String::try_from(identity).unwrap(), "Koldify");

            conn.call_method(
                Some(BUS_NAME),
                OBJECT_PATH,
                Some(PLAYER_IFACE),
                "PlayPause",
                &(),
            )
            .unwrap();
            state.playing = false;
            state.paused = true;
            media.sync(&state).unwrap();
            let reply = conn
                .call_method(
                    Some(BUS_NAME),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(PLAYER_IFACE, "PlaybackStatus"),
                )
                .unwrap();
            let status: OwnedValue = reply.body().deserialize().unwrap();
            assert_eq!(String::try_from(status).unwrap(), "Paused");

            conn.call_method(
                Some(BUS_NAME),
                OBJECT_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(PLAYER_IFACE, "Volume", Value::from(0.25_f64)),
            )
            .unwrap();
            let reply = conn
                .call_method(
                    Some(BUS_NAME),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(PLAYER_IFACE, "Volume"),
                )
                .unwrap();
            let volume: OwnedValue = reply.body().deserialize().unwrap();
            let volume = f64::try_from(volume).unwrap();
            assert!((volume - 0.25).abs() < 1e-6);
            assert!((player.snapshot().volume - 0.25).abs() < 1e-4);

            let _ = std::fs::remove_dir_all(&data);
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::Media;

#[cfg(target_os = "macos")]
mod macos {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSDictionary, NSNumber, NSString};
    use objc2_media_player::{
        MPChangePlaybackPositionCommandEvent, MPMediaItemPropertyAlbumTitle,
        MPMediaItemPropertyArtist, MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle,
        MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyElapsedPlaybackTime,
        MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState, MPRemoteCommand,
        MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
    };
    use rust_glass::winit::window::Window;
    use rustify_player::{Player, PlayerState};
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicI8, Ordering};
    use std::sync::Arc;

    type Event = NonNull<MPRemoteCommandEvent>;
    type Status = MPRemoteCommandHandlerStatus;

    struct CommandTarget {
        command: Retained<MPRemoteCommand>,
        target: Retained<AnyObject>,
    }

    pub struct Media {
        center: Retained<MPNowPlayingInfoCenter>,
        targets: Vec<CommandTarget>,
        last_uri: Option<String>,
        last_status: u8,
        last_duration_ms: u64,
        at: u64,
        pub direction: Arc<AtomicI8>,
    }

    impl Drop for Media {
        fn drop(&mut self) {
            for t in &self.targets {
                unsafe {
                    t.command.removeTarget(Some(&t.target));
                    t.command.setEnabled(false);
                }
            }
            unsafe {
                self.center.setNowPlayingInfo(None);
                self.center
                    .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            }
        }
    }

    impl Media {
        fn attach<F>(&mut self, command: Retained<MPRemoteCommand>, handler: F)
        where
            F: Fn(Event) -> Status + 'static,
        {
            let block: RcBlock<dyn Fn(Event) -> Status> = RcBlock::new(handler);
            unsafe {
                let target = command.addTargetWithHandler(&block);
                command.setEnabled(true);
                self.targets.push(CommandTarget { command, target });
            }
        }

        pub fn start(_w: &Window, player: &Player) -> Option<Self> {
            let center = unsafe { MPRemoteCommandCenter::sharedCommandCenter() };
            let info = unsafe { MPNowPlayingInfoCenter::defaultCenter() };
            let mut media = Self {
                center: info,
                targets: Vec::new(),
                last_uri: None,
                last_status: 0,
                last_duration_ms: 0,
                at: 0,
                direction: Arc::new(AtomicI8::new(0)),
            };

            let p = player.clone();
            media.attach(unsafe { center.playCommand() }, move |_| {
                let a = p.snapshot();
                if !a.is_playing() && !a.audio_loading && a.now_playing.is_some() {
                    p.toggle_pause();
                }
                Status::Success
            });

            let p = player.clone();
            media.attach(unsafe { center.pauseCommand() }, move |_| {
                let a = p.snapshot();
                if a.is_playing() {
                    p.toggle_pause();
                }
                Status::Success
            });

            let p = player.clone();
            media.attach(unsafe { center.togglePlayPauseCommand() }, move |_| {
                let a = p.snapshot();
                if a.now_playing.is_some() {
                    p.toggle_pause();
                }
                Status::Success
            });

            let p = player.clone();
            let dir = media.direction.clone();
            media.attach(unsafe { center.nextTrackCommand() }, move |_| {
                dir.store(1, Ordering::Relaxed);
                p.next();
                Status::Success
            });

            let p = player.clone();
            let dir = media.direction.clone();
            media.attach(unsafe { center.previousTrackCommand() }, move |_| {
                dir.store(-1, Ordering::Relaxed);
                p.previous();
                Status::Success
            });

            let p = player.clone();
            media.attach(
                unsafe { center.changePlaybackPositionCommand().into_super() },
                move |event| {
                    let event = unsafe { event.as_ref() };
                    let Some(event) = event.downcast_ref::<MPChangePlaybackPositionCommandEvent>()
                    else {
                        return Status::CommandFailed;
                    };
                    let duration = p.snapshot().duration_ms;
                    let target = (unsafe { event.positionTime() }.max(0.0) * 1000.0).round();
                    p.seek_ms(target.min(duration as f64) as u64);
                    Status::Success
                },
            );

            Some(media)
        }

        pub fn sync(&mut self, a: &PlayerState) -> Result<(), ()> {
            let Some(song) = &a.now_playing else {
                if self.last_status != 0 {
                    unsafe {
                        self.center.setNowPlayingInfo(None);
                        self.center
                            .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
                    }
                    self.last_uri = None;
                    self.last_status = 0;
                    self.last_duration_ms = 0;
                    self.at = 0;
                }
                return Ok(());
            };
            let status = if a.is_playing() || a.audio_loading {
                1u8
            } else if a.paused {
                2u8
            } else {
                0u8
            };
            if status == 0 {
                if self.last_status != 0 {
                    unsafe {
                        self.center.setNowPlayingInfo(None);
                        self.center
                            .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
                    }
                    self.last_uri = None;
                    self.last_status = 0;
                    self.last_duration_ms = 0;
                    self.at = 0;
                }
                return Ok(());
            }
            let changed_track = self.last_uri.as_deref() != Some(song.uri.as_str())
                || self.last_duration_ms != song.duration_ms;
            let changed_status = self.last_status != status;
            let position_drift = self.at.abs_diff(a.position_ms) >= 1000;
            if changed_track || changed_status || position_drift {
                let playing = status == 1;
                let title = NSString::from_str(&song.title);
                let artist = NSString::from_str(&song.artist_names);
                let duration = NSNumber::numberWithDouble(a.duration_ms as f64 / 1000.0);
                let elapsed =
                    NSNumber::numberWithDouble(a.position_ms.min(a.duration_ms) as f64 / 1000.0);
                let rate = NSNumber::numberWithDouble(if playing { 1.0 } else { 0.0 });
                let mut keys: Vec<&NSString> = unsafe {
                    vec![
                        &*MPMediaItemPropertyTitle,
                        &*MPMediaItemPropertyArtist,
                        &*MPMediaItemPropertyPlaybackDuration,
                        &*MPNowPlayingInfoPropertyElapsedPlaybackTime,
                        &*MPNowPlayingInfoPropertyPlaybackRate,
                    ]
                };
                let mut values: Vec<Retained<AnyObject>> = vec![
                    title.into(),
                    artist.into(),
                    duration.into(),
                    elapsed.into(),
                    rate.into(),
                ];
                if let Some(album) = &song.album {
                    if !album.name.is_empty() {
                        keys.push(unsafe { &*MPMediaItemPropertyAlbumTitle });
                        values.push(NSString::from_str(&album.name).into());
                    }
                }
                let info: Retained<NSDictionary<NSString, AnyObject>> =
                    NSDictionary::from_retained_objects(&keys, &values);
                unsafe {
                    self.center.setNowPlayingInfo(Some(&info));
                    self.center.setPlaybackState(if playing {
                        MPNowPlayingPlaybackState::Playing
                    } else {
                        MPNowPlayingPlaybackState::Paused
                    });
                }
                self.last_uri = Some(song.uri.clone());
                self.last_status = status;
                self.last_duration_ms = song.duration_ms;
                self.at = a.position_ms;
            }
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::Media;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub struct Media {
    pub direction: Arc<std::sync::atomic::AtomicI8>,
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
impl Media {
    pub fn start(_w: &Window, _player: &Player) -> Option<Self> {
        None
    }
    pub fn sync(&mut self, _a: &PlayerState) -> Result<(), ()> {
        Ok(())
    }
}

#[cfg(windows)]
pub struct Media {
    controls: Controls,
    keys: i64,
    seek: Option<i64>,
    last: Option<(String, Status)>,
    at: u64,
    pub direction: Arc<AtomicI8>,
}
#[cfg(windows)]
impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.keys);
        if let Some(token) = self.seek {
            let _ = self.controls.RemovePlaybackPositionChangeRequested(token);
        }
        let _ = self.controls.SetIsEnabled(false);
        if let Ok(d) = self.controls.DisplayUpdater() {
            let _ = d.ClearAll();
            let _ = d.Update();
        }
    }
}
#[cfg(windows)]
impl Media {
    pub fn start(w: &Window, player: &Player) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = w.window_handle().ok()?.as_raw() else {
            return None;
        };
        Self::attach(HWND(handle.hwnd.get() as _), player).ok()
    }
    fn attach(hwnd: HWND, player: &Player) -> Result<Self> {
        let api = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
        // The winit host owns this HWND for the entire media session.
        let controls: Controls = unsafe { api.GetForWindow(hwnd)? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        let p = player.clone();
        let direction = Arc::new(AtomicI8::new(0));
        let dir = direction.clone();
        let keys = controls.ButtonPressed(&TypedEventHandler::<Controls, Press>::new(
            move |_, args| {
                if let Some(event) = args.as_ref() {
                    if let Some(cmd) = command(event.Button()?, p.snapshot().is_playing()) {
                        match cmd {
                            PlayerCommand::Next => dir.store(1, Ordering::Relaxed),
                            PlayerCommand::Previous => dir.store(-1, Ordering::Relaxed),
                            _ => (),
                        }
                        p.send(cmd)
                    }
                }
                Ok(())
            },
        ))?;
        let p = player.clone();
        let seek = controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<Controls, Seek>::new(
                move |_, args| {
                    if let Some(e) = args.as_ref() {
                        p.seek_ms(
                            (e.RequestedPlaybackPosition()?.Duration.max(0) as u64 / 10000)
                                .min(p.snapshot().duration_ms),
                        )
                    }
                    Ok(())
                },
            ))
            .ok();
        Ok(Self {
            controls,
            keys,
            seek,
            last: None,
            at: 0,
            direction,
        })
    }
    pub fn sync(&mut self, a: &PlayerState) -> Result<()> {
        let Some(song) = &a.now_playing else {
            if self.last.take().is_some() {
                self.controls.SetPlaybackStatus(Status::Stopped)?;
                self.controls.SetIsEnabled(false)?
            }
            return Ok(());
        };
        let status = if a.is_playing() {
            Status::Playing
        } else {
            Status::Paused
        };
        let changed = self.last.as_ref().is_none_or(|(u, _)| u != &song.uri);
        if changed {
            let d = self.controls.DisplayUpdater()?;
            d.ClearAll()?;
            d.SetType(MediaPlaybackType::Music)?;
            let m = d.MusicProperties()?;
            m.SetTitle(&HSTRING::from(&song.title))?;
            m.SetArtist(&HSTRING::from(&song.artist_names))?;
            if let Some(album) = &song.album {
                m.SetAlbumTitle(&HSTRING::from(&album.name))?
            }
            d.Update()?;
            self.controls.SetIsEnabled(true)?;
        }
        if changed || self.last.as_ref().is_none_or(|(_, s)| *s != status) {
            self.controls.SetPlaybackStatus(status)?;
            self.last = Some((song.uri.clone(), status))
        } else if self.at.abs_diff(a.position_ms) < 1000 {
            return Ok(());
        }
        self.at = a.position_ms;
        let t = Timeline::new()?;
        let span = |n: u64| TimeSpan {
            Duration: n as i64 * 10000,
        };
        t.SetStartTime(span(0))?;
        t.SetMinSeekTime(span(0))?;
        t.SetEndTime(span(a.duration_ms))?;
        t.SetMaxSeekTime(span(a.duration_ms))?;
        t.SetPosition(span(a.position_ms.min(a.duration_ms)))?;
        self.controls.UpdateTimelineProperties(&t)
    }
}
#[cfg(windows)]
fn command(button: Button, running: bool) -> Option<PlayerCommand> {
    Some(match button {
        Button::Play if !running => PlayerCommand::TogglePause,
        Button::Pause if running => PlayerCommand::TogglePause,
        Button::Next => PlayerCommand::Next,
        Button::Previous => PlayerCommand::Previous,
        Button::Stop => PlayerCommand::Stop,
        _ => return None,
    })
}
#[cfg(windows)]
#[test]
fn transport_commands_are_idempotent() {
    use PlayerCommand::*;
    assert!(command(Button::Play, true).is_none());
    assert!(command(Button::Pause, false).is_none());
    assert!(matches!(command(Button::Pause, true), Some(TogglePause)));
    assert!(matches!(command(Button::Play, false), Some(TogglePause)));
    assert!(matches!(command(Button::Next, true), Some(Next)));
    assert!(matches!(command(Button::Previous, true), Some(Previous)));
    assert!(matches!(command(Button::Stop, true), Some(Stop)));
}
