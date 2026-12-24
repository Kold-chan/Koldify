//! Best-effort A/B repeat using only the already supported remote seek operation.
//! A pending command has a bounded lifetime and is scoped to a single playback occurrence.
use super::{ConnectState, RemotePlayerView};
use rustify_player::{AbRepeat, AbRepeatAction, MIN_AB_GAP_MS};
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc};
use std::time::{Duration, Instant};

pub(super) const SEEK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AbKey {
    pub device: String,
    uri: String,
    uid: String,
    playback: String,
    session: String,
    context: String,
    index: u32,
    duration_ms: u64,
}

impl AbKey {
    pub(crate) fn current(state: &ConnectState, device: &str) -> Option<Self> {
        let cluster = state.cluster.as_ref()?;
        let p = &cluster.player;
        let d = cluster.active()?;
        let supported_track = ["spotify:track:", "spotify:episode:", "spotify:local:"]
            .iter().any(|prefix| p.track.uri.starts_with(*prefix));
        if !state.connected || !state.enabled || device.is_empty()
            || cluster.active_device_id != device || d.id != device || d.is_self
            || d.is_offline || !d.can_be_controlled || p.restrictions.remote_control || p.restrictions.seek
            || !supported_track || !(p.is_playing || p.is_paused || p.is_buffering)
            || p.duration_ms < MIN_AB_GAP_MS as i64
            // If the occurrence cannot be identified, do not risk seeking a different track.
            || (p.playback_id.is_empty() && (p.track.uid.is_empty() || p.session_id.is_empty()))
        {
            return None;
        }
        Some(Self {
            device: device.into(),
            uri: p.track.uri.clone(),
            uid: p.track.uid.clone(),
            playback: p.playback_id.clone(),
            session: p.session_id.clone(),
            context: p.context_uri.clone(),
            index: p.index_track,
            duration_ms: p.duration_ms as u64,
        })
    }
}

/// Cancellation flag is checked before dispatch. Already-sent seeks cannot be recalled.
pub(crate) struct SeekReceipt {
    pub(super) completion: mpsc::Receiver<Option<u64>>,
    pub(super) valid: Arc<AtomicBool>,
}

impl Drop for SeekReceipt {
    fn drop(&mut self) {
        self.valid.store(false, Ordering::Release);
    }
}

struct Pending {
    receipt: SeekReceipt,
    at: Instant,
    acknowledged: Option<u64>,
    target: u64,
}

#[derive(Default)]
pub(crate) struct RemoteAbRepeat {
    key: Option<AbKey>,
    markers: AbRepeat,
    pending: Option<Pending>,
}

impl RemoteAbRepeat {
    pub(crate) fn markers(&self) -> AbRepeat { self.markers }

    /// Markers never survive a device/track occurrence or capability change.
    pub(crate) fn clear(&mut self) {
        self.markers.clear();
        self.pending = None;
    }

    fn align(&mut self, key: Option<AbKey>) {
        if self.key != key {
            self.clear();
            self.key = key;
        }
    }

    pub(crate) fn action(
        &mut self, key: Option<AbKey>, action: AbRepeatAction, p: &RemotePlayerView, now_ms: u64,
    ) -> Option<(AbKey, u64)> {
        self.align(key);
        if action == AbRepeatAction::Clear {
            self.clear();
            return None;
        }
        if self.pending.is_some() || p.is_buffering {
            return None;
        }
        let key = self.key.clone()?;
        if self.markers.apply(action, p.position_at(now_ms), key.duration_ms) {
            return self.markers.bounds().map(|(start, _)| (key, start));
        }
        None
    }

    pub(crate) fn seek(&mut self, key: Option<AbKey>, target_ms: u64) -> Option<(AbKey, u64)> {
        self.align(key);
        if self.pending.is_some() {
            return None;
        }
        let key = self.key.clone()?;
        let target = self.markers.seek_target(target_ms.min(key.duration_ms));
        Some((key, target))
    }

    pub(crate) fn requested(&mut self, receipt: SeekReceipt, at: Instant, target: u64) {
        self.pending = Some(Pending { receipt, at, acknowledged: None, target });
    }

    /// At most one automatic seek is in flight. A rejected/expired seek disarms the
    /// loop rather than repeating requests or controlling a new playback occurrence.
    pub(crate) fn tick(
        &mut self, state: &ConnectState, device: Option<&str>, now_ms: u64, now: Instant,
    ) -> Option<(AbKey, u64)> {
        self.align(device.and_then(|id| AbKey::current(state, id)));
        let key = self.key.clone()?;
        let p = &state.cluster.as_ref()?.player;
        if let Some(pending) = self.pending.as_mut() {
            if now.saturating_duration_since(pending.at) >= SEEK_TIMEOUT {
                self.clear();
                return None;
            }
            if pending.acknowledged.is_none() {
                match pending.receipt.completion.try_recv() {
                    Ok(Some(revision)) => pending.acknowledged = Some(revision),
                    Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                        self.clear();
                        return None;
                    }
                    Err(mpsc::TryRecvError::Empty) => return None,
                }
            }
            if !pending.acknowledged.is_some_and(|revision| state.revision >= revision) {
                return None;
            }
            // If a stale/contradictory snapshot has replaced the optimistic seek
            // position, stop the loop instead of repeatedly sending commands.
            let target = pending.target;
            let pos = p.position_at(now_ms);
            let elapsed = now.saturating_duration_since(pending.at).as_millis() as u64;
            if pos.abs_diff(target) > elapsed.saturating_add(300) {
                self.clear();
            } else {
                self.pending = None;
            }
            // Wait for another tick after acknowledgement; no back-to-back seeks.
            return None;
        }
        if p.is_buffering {
            return None;
        }
        self.markers.loop_target(p.position_at(now_ms), key.duration_ms, p.is_active_playing(), false)
            .map(|target| (key, target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connect::{ClusterView, DeviceView, RemotePlayerView, RemoteTrackView};
    use AbRepeatAction::*;

    fn fixture() -> ConnectState {
        ConnectState {
            enabled: true,
            connected: true,
            revision: 1,
            cluster: Some(ClusterView {
                active_device_id: "device".into(),
                devices: vec![DeviceView { id: "device".into(), can_be_controlled: true, ..Default::default() }],
                player: RemotePlayerView {
                    track: RemoteTrackView { uri: "spotify:track:synthetic".into(), ..Default::default() },
                    playback_id: "occurrence".into(),
                    duration_ms: 8000,
                    position_ms: 1000,
                    is_playing: true,
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn receipt() -> (SeekReceipt, mpsc::Sender<Option<u64>>, Arc<AtomicBool>) {
        let (tx, rx) = mpsc::channel();
        let flag = Arc::new(AtomicBool::new(true));
        (SeekReceipt { completion: rx, valid: flag.clone() }, tx, flag)
    }

    #[test]
    fn remote_ab_seeks_once_then_waits_and_resets_on_occurrence_change() {
        let mut state = fixture();
        let mut ab = RemoteAbRepeat::default();
        let now = Instant::now();
        let key = AbKey::current(&state, "device");
        assert!(ab.action(key.clone(), SetStart, &state.cluster.as_ref().unwrap().player, 0).is_none());
        state.cluster.as_mut().unwrap().player.position_ms = 3500;
        assert_eq!(ab.action(key.clone(), SetEnd, &state.cluster.as_ref().unwrap().player, 0).map(|x| x.1), Some(1000));
        let (r, tx, flag) = receipt();
        ab.requested(r, now, 1000);
        assert!(ab.tick(&state, Some("device"), 0, now).is_none());
        tx.send(Some(2)).unwrap();
        assert!(ab.tick(&state, Some("device"), 0, now).is_none());
        state.revision = 2;
        state.cluster.as_mut().unwrap().player.position_ms = 1000;
        assert!(ab.tick(&state, Some("device"), 0, now).is_none());
        assert!(!flag.load(Ordering::Acquire));
        state.cluster.as_mut().unwrap().player.position_ms = 1000;
        assert!(ab.tick(&state, Some("device"), 0, now).is_none());
        state.cluster.as_mut().unwrap().player.position_ms = 3500;
        assert_eq!(ab.tick(&state, Some("device"), 0, now).map(|x| x.1), Some(1000));
        let (r, _, flag) = receipt();
        ab.requested(r, now, 1000);
        state.cluster.as_mut().unwrap().player.playback_id = "same-uri-new-occurrence".into();
        assert!(ab.tick(&state, Some("device"), 0, now).is_none());
        assert_eq!(ab.markers(), AbRepeat::Off);
        assert!(!flag.load(Ordering::Acquire));
    }

    #[test]
    fn remote_ab_failed_seek_clears_markers_without_retry() {
        let state = fixture();
        let mut ab = RemoteAbRepeat::default();
        let now = Instant::now();
        let key = AbKey::current(&state, "device");
        ab.action(key, SetStart, &state.cluster.as_ref().unwrap().player, 0);
        let (r, tx, flag) = receipt();
        ab.requested(r, now, 1000);
        tx.send(None).unwrap();
        assert!(ab.tick(&state, Some("device"), 0, now).is_none());
        assert_eq!(ab.markers(), AbRepeat::Off);
        assert!(!flag.load(Ordering::Acquire));
    }

    #[test]
    fn remote_ab_restrictions_pause_and_timeout() {
        let mut state = fixture();
        let mut ab = RemoteAbRepeat::default();
        let now = Instant::now();
        let key = AbKey::current(&state, "device");
        ab.action(key.clone(), SetStart, &state.cluster.as_ref().unwrap().player, 0);
        state.cluster.as_mut().unwrap().player.position_ms = 2000;
        ab.action(key.clone(), SetEnd, &state.cluster.as_ref().unwrap().player, 0);
        state.cluster.as_mut().unwrap().player.is_paused = true;
        assert!(ab.tick(&state, Some("device"), 0, now).is_none());
        let (r, _tx, flag) = receipt();
        ab.requested(r, now, 1000);
        assert!(ab.tick(&state, Some("device"), 0, now + SEEK_TIMEOUT).is_none());
        assert_eq!(ab.markers(), AbRepeat::Off);
        assert!(!flag.load(Ordering::Acquire));
        state.cluster.as_mut().unwrap().player.restrictions.seek = true;
        assert!(AbKey::current(&state, "device").is_none());
        state.cluster.as_mut().unwrap().player.restrictions.seek = false;
        state.cluster.as_mut().unwrap().devices[0].can_be_controlled = false;
        assert!(AbKey::current(&state, "device").is_none());
    }
}
