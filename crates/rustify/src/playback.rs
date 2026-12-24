use super::*;
use menus::Menu;
use rustify_player::{UpcomingItem, UpcomingSource};
use std::hash::{Hash, Hasher};
struct QueueEntry {
    snapshot: usize,
    key: String,
    item: UpcomingItem,
}
impl Hash for QueueEntry {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}
use worker::{FPS, VH, VW};
const CANVAS_RETRY_DELAYS: [f64; 3] = [1.5, 4., 10.];
pub fn localized_format(label: &str) -> String {
    let (base, rate) = match label.split_once(" · ") {
        Some((base, rate)) => (base, Some(rate)),
        None => (label, None),
    };
    let base = tr(base);
    match rate {
        Some(rate) => format!("{base} · {rate}"),
        None => base.to_owned(),
    }
}
pub fn stream_badge(format_label: &str) -> Option<&'static str> {
    if format_label.starts_with("FLAC ") {
        Some(tr("Lossless"))
    } else if format_label.starts_with("Ogg Vorbis 320") {
        Some(tr("320 kbps"))
    } else if format_label.starts_with("Ogg Vorbis 160") {
        Some(tr("160 kbps"))
    } else if format_label.starts_with("Ogg Vorbis 96") {
        Some(tr("96 kbps"))
    } else {
        None
    }
}
fn canvas_retry_delay(failures: u32) -> f64 {
    CANVAS_RETRY_DELAYS[(failures.saturating_sub(1) as usize).min(CANVAS_RETRY_DELAYS.len() - 1)]
}
#[derive(Default)]
pub struct Movie {
    pub uri: String,
    pub available: Option<bool>,
    pub info: Option<canvas::CanvasInfo>,
    pub meta_task: Option<tokio::task::JoinHandle<()>>,
    pub task: Option<tokio::task::JoinHandle<()>>,
    pub frames: Vec<Arc<Vec<u8>>>,
    pub start: f64,
    pub last_visible: f64,
    pub token: u64,
    pub meta_retry_at: f64,
    pub meta_failures: u32,
    pub video_retry_at: f64,
    pub video_failures: u32,
    tex: Option<ImageId>,
    last: usize,
}
impl Movie {
    pub fn busy(&self) -> bool {
        self.meta_task.is_some() || self.task.is_some()
    }
    pub fn clear(&mut self, ctx: &mut Context) {
        if let Some(t) = self.meta_task.take() {
            t.abort()
        }
        self.release_video(ctx);
        let token = self.token;
        *self = Self::default();
        self.token = token;
    }
    pub fn release_video(&mut self, ctx: &mut Context) {
        if let Some(t) = self.task.take() {
            t.abort()
        }
        if let Some(id) = self.tex.take() {
            ctx.remove_image(id)
        }
        self.frames.clear();
        self.last = 0;
        self.video_retry_at = 0.;
        self.video_failures = 0;
    }
    pub fn next_token(&mut self) -> u64 {
        self.token = self.token.wrapping_add(1).max(1);
        self.token
    }
    pub fn meta_due(&self, now: f64) -> bool {
        now >= self.meta_retry_at
    }
    pub fn video_due(&self, now: f64) -> bool {
        now >= self.video_retry_at
    }
    pub fn meta_loaded(&mut self, info: canvas::CanvasInfo) {
        self.info = Some(info);
        self.available = Some(true);
        self.meta_failures = 0;
        self.meta_retry_at = 0.;
    }
    pub fn meta_missing(&mut self) {
        self.info = None;
        self.available = Some(false);
        self.meta_failures = 0;
        self.meta_retry_at = 0.;
    }
    pub fn meta_failed(&mut self, now: f64) {
        self.info = None;
        self.available = None;
        self.meta_failures = self.meta_failures.saturating_add(1);
        self.meta_retry_at = now + canvas_retry_delay(self.meta_failures);
    }
    pub fn video_loaded(&mut self, now: f64, frames: Vec<Arc<Vec<u8>>>) {
        self.frames = frames;
        self.available = Some(true);
        self.video_failures = 0;
        self.video_retry_at = 0.;
        self.start = now;
        self.last = 0;
    }
    pub fn video_failed(&mut self, now: f64) {
        self.frames.clear();
        self.last = 0;
        self.video_failures = self.video_failures.saturating_add(1);
        if self.video_failures >= 3 {
            self.available = Some(false);
            self.video_retry_at = f64::INFINITY;
        } else {
            self.video_retry_at = now + canvas_retry_delay(self.video_failures);
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, a: Rect, playing: bool) {
        if self.frames.is_empty() {
            return;
        }
        if playing {
            let dt = (ui.ctx.time - self.start) * FPS;
            ui.ctx.request_repaint_after(Duration::from_secs_f64(
                ((1. - dt.fract()) / FPS).max(0.005),
            ))
        } else {
            self.start = ui.ctx.time - self.last as f64 / FPS
        }
        let idx = if playing {
            ((ui.ctx.time - self.start) * FPS) as usize % self.frames.len()
        } else {
            self.last
        };
        if idx != self.last || self.tex.is_none() {
            self.tex = ui
                .ctx
                .upload_nv12(self.tex, VW, VH, self.frames[idx].clone());
            self.last = idx
        }
        if let Some(id) = self.tex {
            let mut p = ui.painter();
            let mask = p.add_mask(a, 30., false, Default::default());
            p.with_mask(mask, |p| p.video_nv12(a, id, VW, VH))
        }
    }
}
fn displayed_progress(position_ms: u64, duration_ms: u64, seek: Option<f32>) -> f32 {
    if let Some(seek) = seek {
        return seek.clamp(0., 1.);
    }
    // Match the normal 8 Hz playback tick so a 60 fps lyric sweep does not
    // redraw the distant progress bar and its glass every frame.
    let ms = position_ms / 125 * 125;
    (ms as f32 / duration_ms.max(1) as f32).clamp(0., 1.)
}
pub fn active_line(l: &lyrics::Lyrics, ms: u64) -> Option<usize> {
    if l.sync_type == "UNSYNCED" {
        return None;
    }
    l.lines.partition_point(|x| x.start_ms <= ms).checked_sub(1)
}
impl Desk {
    pub fn progress(&mut self, ui: &mut Ui, a: Rect) {
        let duration = self.audio.duration_ms.max(1);
        let mut pos = displayed_progress(self.audio.position_ms, duration, self.v.seek);
        let pad = if duration >= 3600000 { 62. } else { 46. };
        let b = sub(a, pad, 0., a.width() - 2. * pad, 32.);
        let r = ui.in_rect("seek", b, |ui| {
            ui.add(
                Slider::new(&mut pos, 0.0..=1.0)
                    .tracking()
                    .scale(0.52)
                    .width(b.width())
                    .tint(WHITE)
                    .track_color(Color::white(0.18)),
            )
        });
        ui.ctx.access_label(r.id, tr("Seek"));
        if r.held {
            self.v.seek = Some(pos)
        }
        if r.released || r.changed && !r.held {
            self.v.seek = None;
            if duration > 0 {
                self.seek_active((duration as f32 * pos) as u64)
            }
        }
        center(
            ui,
            sub(a, 0., 0., pad, 32.),
            &format_ms((duration as f32 * pos) as u64),
            12.,
            Weight::Medium,
            MUTED,
        );
        center(
            ui,
            sub(a, a.width() - pad, 0., pad, 32.),
            &format_ms(duration),
            12.,
            Weight::Medium,
            MUTED,
        )
    }
    fn remote_volume_locked(&self) -> bool {
        self.remote_target().is_some_and(|id| {
            self.v
                .connect
                .cluster
                .as_ref()
                .and_then(|c| c.active())
                .is_some_and(|d| d.id == id && d.disable_volume)
        })
    }
    pub fn mute(&mut self) {
        if self.remote_volume_locked() {
            return;
        }
        let volume = self.extra.toggle_mute(self.audio.volume);
        self.set_volume_active(volume);
    }
    pub fn ab_available(&self) -> bool {
        self.audio.ab_repeat_available && !self.audio.audio_loading
            && (self.audio.playing || self.audio.paused)
            && (self.remote_target().is_none() || self.v.connect_pending.is_none())
    }

    pub fn ab_action(&mut self, action: rustify_player::AbRepeatAction) {
        if let Some(id) = self.remote_target().map(str::to_owned) {
            if self.v.connect_pending.is_some() {
                self.v.remote_ab.clear();
                return;
            }
            if let Some(cluster) = self.v.connect.cluster.as_ref() {
                let key = connect::AbKey::current(&self.v.connect, &id);
                if let Some((key, ms)) = self.v.remote_ab.action(key, action, &cluster.player, connect::ab_clock_ms()) {
                    let receipt = self.connect.seek_ab(key, ms);
                    self.v.remote_ab.requested(receipt, Instant::now(), ms);
                }
            } else {
                self.v.remote_ab.clear();
            }
        } else if self.ab_available() {
            self.player.send(PlayerCommand::SetAbRepeat {
                generation: self.audio.playback_generation,
                action,
            });
        }
    }

    pub(crate) fn change_volume(&mut self, remote: Option<String>, v: f32, now: f64) {
        if self.remote_volume_locked() {
            return;
        }
        if let Some(target) = remote {
            if let Some(rv) = self.v.connect_volume.as_mut() {
                rv.target = target;
                rv.value = v;
                rv.changed_at = now;
            } else {
                self.v.connect_volume = Some(RemoteVolume {
                    target, value: v, changed_at: now, sent_at: f64::NEG_INFINITY,
                });
            }
        } else {
            self.player.set_volume(v)
        }
    }
    pub fn volume(&mut self, ui: &mut Ui, a: Rect) {
        let remote = self.remote_target().map(str::to_owned);
        let locked = self.remote_volume_locked();
        let mut v = remote
            .as_deref()
            .and_then(|id| {
                self.v
                    .connect_volume
                    .as_ref()
                    .filter(|rv| rv.target == id)
                    .map(|rv| rv.value)
            })
            .unwrap_or(self.audio.volume);
        let (speaker, label) = if v == 0.0 {
            (Icon::VolumeX, tr("Unmute  ·  M"))
        } else if v < 0.5 {
            (Icon::VolumeLow, tr("Mute  ·  M"))
        } else {
            (Icon::Volume, tr("Mute  ·  M"))
        };
        let mute = ui.add_enabled(!locked, |ui| {
            icon(ui, "mute", sub(a, 0., 0., 34., 34.), speaker, label, false)
        });
        if mute {
            self.mute()
        }
        if a.width() <= 60. {
            return;
        }
        let b = sub(a, 36., 1., a.width() - 36., 32.);
        let changed = ui
            .in_rect("volume", b, |ui| {
                let r = ui.add_enabled(!locked, |ui| {
                    ui.add(
                        Slider::new(&mut v, 0.0..=1.0)
                            .scale(0.59)
                            .width(b.width())
                            .tint(WHITE)
                            .track_color(Color::white(0.18)),
                    )
                });
                ui.ctx.access_label(r.id, tr("Volume"));
                let mut changed = r.changed();
                if !locked {
                    let wheel = ui.scroll_wheel(ui.make_id("volume-wheel"), b, false, true);
                    if wheel.y != 0.0 {
                        let next = (v + wheel.y / 56.0 * 0.05).clamp(0.0, 1.0);
                        if next != v {
                            v = next;
                            changed = true;
                        }
                    }
                }
                changed
            });
        if changed {
            self.change_volume(remote, v, ui.ctx.time);
        }
    }
    /// Opens the big player, or closes it.
    pub fn expand_player(&mut self) {
        self.v.expanded ^= true;
        if !self.v.expanded {
            self.v.fullscreen = false
        } else if self.v.pane == Pane::Lyrics {
            // The lyrics that were open in the inspector move into the big player.
            self.show_mode(1)
        }
    }
    /// How far the change to the current track has come, from 0 to 1.
    fn track_change(&self, ui: &mut Ui) -> f32 {
        if self.extra.reduce || self.v.bar_old.is_none() {
            return 1.;
        }
        let x = stage::phase(ui.ctx.time, self.v.bar_since, 0.34);
        if x < 1. {
            ui.ctx.request_repaint()
        }
        x
    }
    /// Cover of the current track. The next one turns up from behind the old one.
    pub fn now_cover(&mut self, ui: &mut Ui, a: Rect) {
        let Some(t) = self.audio.now_playing.clone() else {
            return self.cover(ui, a, &ImageSet::default(), false, Icon::Heart);
        };
        let x = self.track_change(ui);
        let old = self.v.bar_old.clone().filter(|_| x < 0.5);
        if x >= 1. {
            return if t.narration.is_some() { dj::artwork(ui, a, &self.audio) } else { self.cover(ui, a, &t.art, false, Icon::Music) };
        }
        let angle = std::f32::consts::PI * if old.is_some() { x } else { 1. - x };
        let side = if old.is_some() { -self.v.bar_sign } else { self.v.bar_sign };
        let mid = a.center() + vec2(side * a.width() * 0.10 * angle.sin(), 0.);
        let b = Rect::from_center_size(mid, vec2(a.width() * angle.cos().max(0.03), a.height() * (1. - 0.05 * angle.sin())));
        self.cover_squashed(ui, b, &old.unwrap_or(t).art, false, Icon::Music, 1., angle.sin() * 0.4)
    }
    /// Title over artists for the current track. Without one it offers Liked Songs.
    pub fn track_line(&mut self, ui: &mut Ui, mut a: Rect, size: f32) {
        if a.width() < 24. {
            return;
        }
        let rows = |a: Rect| (sub(a, 0., 0., a.width(), size * 1.5), sub(a, 0., size * 1.5, a.width(), size * 1.35));
        let Some(t) = self.audio.now_playing.clone() else {
            let (top, low) = rows(a);
            text(ui, top, tr("Nothing playing"), size, Weight::Semibold, WHITE);
            text(ui, low, tr("Press play for Liked Songs"), size * 0.87, Weight::Regular, MUTED);
            return;
        };
        fn name(t: &Track) -> &str {
            if t.title.is_empty() {
                tr("Untitled")
            } else {
                item_title(&t.uri, &t.title)
            }
        }
        let by_size = size * 0.87;
        const GAP: f32 = 8.;
        const HEART: f32 = 34.;
        let show_heart = a.width() >= 72. + GAP + HEART && !local_files::is_local_uri(&t.uri) && t.narration.is_none();
        if show_heart {
            // artist_links lays out each name and separator independently.
            let title = ui.ctx.measure(name(&t), size, Weight::Semibold).x;
            let artists = if t.artists.is_empty() {
                ui.ctx.measure(i18n::label(&t.artist_names), by_size, Weight::Regular).x
            } else {
                let sep = ui.ctx.measure(", ", by_size, Weight::Regular).x;
                t.artists.iter().map(|ar| ui.ctx.measure(&ar.name, by_size, Weight::Regular).x).sum::<f32>()
                    + sep * (t.artists.len() - 1) as f32
            };
            let column = title.max(artists + if t.explicit { 24. } else { 0. }).ceil();
            a.max.x = (a.left() + column).min(a.right() - GAP - HEART);
        }
        let heart = rect(a.right() + GAP, a.center().y - HEART * 0.5, HEART, HEART);
        let (top, low) = rows(a);
        let x = self.track_change(ui);
        if x < 1. {
            let (clip, base, old) = (ui.clip, ui.opacity, self.v.bar_old.clone());
            ui.clip = clip.intersect(a);
            for (song, dx, alpha) in [(old.as_ref(), -26. * x, 1. - x), (Some(&t), 26. * (1. - x), x)] {
                let Some(s) = song else { continue };
                let by = vec2(dx * self.v.bar_sign, 0.);
                ui.opacity = base * alpha;
                text(ui, top.translate(by), name(s), size, Weight::Semibold, WHITE);
                let low = if s.explicit {
                    explicit_badge(ui, sub(low.translate(by), 0., 0., 17., low.height()));
                    sub(low, 24., 0., (low.width() - 24.).max(0.), low.height())
                } else {
                    low
                };
                text(ui, low.translate(by), i18n::label(&s.artist_names), size * 0.87, Weight::Regular, MUTED);
            }
            (ui.clip, ui.opacity) = (clip, base);
            if show_heart {
                self.heart(ui, "like", heart, &t, 1.);
            }
            return;
        }
        self.v.right_targets.push((a, Menu::track(t.clone(), None)));
        let (r, h) = hit(ui, "title", top, name(&t));
        text(ui, top, name(&t), size, Weight::Semibold, WHITE.lerp(accent_color(), h));
        if r.clicked() {
            self.expand_player()
        }
        let low = if t.explicit {
            explicit_badge(ui, sub(low, 0., 0., 17., low.height()));
            sub(low, 24., 0., (low.width() - 24.).max(0.), low.height())
        } else {
            low
        };
        let clip = ui.clip;
        ui.clip = clip.intersect(a);
        let menu = self.artist_line(ui, ui.make_id("by"), low, &t, by_size);
        ui.clip = clip;
        if show_heart {
            self.heart(ui, "like", heart, &t, 1.);
        }
        if r.secondary_clicked && !menu {
            self.popup(ui.ctx, Menu::track(t, None))
        }
    }
    /// Shuffle, previous, play, next, repeat around `mid`. `k` scales the buttons.
    pub fn transport(&mut self, ui: &mut Ui, mid: Vec2, k: f32) {
        let a = self.audio.clone();
        if play_in(ui, "play", Rect::from_center_size(mid, Vec2::splat(44. * k)), a.is_playing(), a.audio_loading || self.v.pending_play.is_some(), true) {
            self.toggle()
        }
        // The DJ decides the order of its set, and its speech can be skipped.
        let dj = a.context_uri == rustify_core::dj::URI;
        let speaks = a.now_playing.as_ref().is_some_and(|t| t.narration.is_some());
        let (repeat, repeats) = match a.repeat {
            _ if dj => (Icon::Music, tr("Skip speech")),
            RepeatMode::Off => (Icon::Repeat, tr("Repeat is off")),
            RepeatMode::Context => (Icon::Repeat, tr("Repeating all")),
            RepeatMode::Track => (Icon::RepeatOne, tr("Repeating this song")),
        };
        let flat = css::spotify();
        for (dx, i, label, on, shown) in [
            (-104f32, Icon::Shuffle, tr("Shuffle"), a.shuffle, !dj),
            (-54., Icon::Backward, tr("Previous"), false, true),
            (54., Icon::Forward, tr("Next"), false, true),
            (104., repeat, repeats, !dj && a.repeat != RepeatMode::Off, !dj || speaks),
        ] {
            let drawn = match i {
                Icon::Backward if flat => Icon::SkipBack,
                Icon::Forward if flat => Icon::SkipForward,
                i => i,
            };
            if shown && icon(ui, dx as i32, Rect::from_center_size(mid + vec2(dx * k, 0.), Vec2::splat(38. * k)), drawn, label, on) {
                match i {
                    Icon::Shuffle => self.toggle_shuffle_active(),
                    Icon::Backward => self.skip(-1),
                    Icon::Forward => self.skip(1),
                    Icon::Music => self.dj_skip_speech(ui.ctx),
                    _ => self.cycle_repeat_active(),
                }
            }
        }
    }
    /// The player that floats over the page. `small` puts the seek line on a row of its own.
    pub fn player_bar(&mut self, ui: &mut Ui, a: Rect, small: bool) {
        let w = a.width();
        let speaking = self.audio.now_playing.as_ref().is_some_and(|t| t.narration.is_some());
        if speaking {
            self.v.seek = None;
        }
        let art = sub(a, 14., if small { 10. } else { 14. }, 48., 48.);
        self.now_cover(ui, art);
        let (r, h) = hit(ui, "expand", art, tr("Expand player"));
        ui.painter().fill(art, 8., Color::black(0.5 * h));
        ui.painter().icon(art.center(), 20., Icon::ArrowsOut, WHITE.fade(h));
        if r.clicked() {
            self.expand_player()
        } else if r.secondary_clicked {
            self.song_menu(ui.ctx)
        }
        if small {
            let right = w - 44.;
            let mid = right - 62.;
            let room = mid - 57. - 8. - 74.;
            self.track_line(ui, sub(a, 74., 14., room, 42.), 14.5);
            self.steps(ui, vec2(a.left() + mid, a.top() + 34.));
            self.more_button(ui, sub(a, right, 17., 34., 34.), false);
            if !speaking {
                self.progress(ui, sub(a, 10., 64., w - 20., 32.));
            }
            return;
        }
        let panes = w >= 620.;
        let mid_w = (w * 0.36).clamp(220., 368.);
        // Keep room for at least a short track line, then centre the transport.
        // When the full tool row would squeeze it, let the transport give way
        // just enough instead of jumping to a breakpoint.
        let track_min = 150.;
        let needed = 74. + track_min + 12. + mid_w * 0.5;
        let volume_fits = needed <= w - 260. - 12. - mid_w * 0.5;
        let tools = if volume_fits { 260. } else if panes { 124. } else { 52. };
        let limit = w - tools - 12. - mid_w * 0.5;
        let mid = (w * 0.5).clamp(needed, limit.max(needed));
        let room = (mid - mid_w * 0.5 - 12. - 74.).max(0.);
        self.track_line(ui, sub(a, 74., 17., room, 42.), 14.5);
        self.transport(ui, vec2(a.left() + mid, a.top() + 27.), 0.82);
        if !speaking {
            self.progress(ui, sub(a, mid - mid_w * 0.5, 43., mid_w, 32.));
        }
        let x = w - 122.;
        if volume_fits {
            self.volume(ui, sub(a, x - 138., 21., 126., 34.))
        }
        if panes {
            for (n, i, label, pane) in [(0., Icon::Lyrics, "Lyrics", Pane::Lyrics), (1., Icon::MusicQueue, "Queue", Pane::Queue)] {
                if icon(ui, label, sub(a, x + n * 36., 20., 36., 36.), i, tr(label), self.v.pane == pane) {
                    self.flip(pane)
                }
            }
        }
        self.more_button(ui, sub(a, x + 72., 20., 36., 36.), volume_fits)
    }
    fn steps(&mut self, ui: &mut Ui, mid: Vec2) {
        let busy = self.audio.audio_loading || self.v.pending_play.is_some();
        if icon(ui, "prev", Rect::from_center_size(mid - vec2(40., 0.), vec2(34., 34.)), Icon::Backward, tr("Previous"), false) {
            self.skip(-1)
        }
        if play(ui, "play", Rect::from_center_size(mid, vec2(38., 38.)), self.audio.is_playing(), busy) {
            self.toggle()
        }
        if icon(ui, "next", Rect::from_center_size(mid + vec2(40., 0.), vec2(34., 34.)), Icon::Forward, tr("Next"), false) {
            self.skip(1)
        }
    }
    /// Opens `pane` in the inspector, or closes it when it is open already.
    pub fn flip(&mut self, pane: Pane) {
        self.v.pane = if self.v.pane == pane { Pane::None } else { pane };
        match self.v.pane {
            Pane::Connect => self.connect.refresh(),
            Pane::AudioOutput if self.v.outputs.is_none() => self.jobs.outputs(),
            _ => (),
        }
    }
    /// The menu of what is playing.
    pub fn song_menu(&mut self, ctx: &mut Context) {
        if let Some(t) = self.audio.now_playing.clone() {
            self.popup(ctx, Menu::track(t, None))
        }
    }
    /// Where the music comes from, as a line of its own.
    pub fn source_line(&self) -> String {
        let label = &self.audio.context_label;
        // Another device may not tell what it plays from. The label is then a phrase already.
        let on_device = tf("Playing on {device}", &[("device", "")]);
        if label.starts_with(&on_device)
            || (*label == tr("This computer"))
            || (*label == tr("Connect"))
        {
            label.clone()
        } else {
            tf("From {label}", &[("label", label)])
        }
    }
    pub fn more_id() -> Id {
        Id::new("player-menu")
    }
    pub fn more_button(&mut self, ui: &mut Ui, a: Rect, volume: bool) {
        self.v.more = a;
        self.v.more_has_volume = volume;
        let on = ui.ctx.popup_open(Self::more_id());
        if icon(ui, "more", a, Icon::Ellipsis, tr("More controls"), on) {
            ui.ctx.toggle_popup(Self::more_id())
        }
    }
    /// The rare controls, and in a player of this `width` also what its bar has no room for.
    pub fn more_menu(&mut self, ctx: &mut Context, width: f32) {
        let id = Self::more_id();
        let (mut close, mut song) = (false, false);
        let volume = self.v.more_has_volume;
        rust_glass::widgets::popup::popup(ctx, id, self.v.more, 232., |ui| {
            if !volume {
                let a = row(ui, 40.);
                self.volume(ui, sub(a, 6., 3., a.width() - 16., 34.))
            }
            let audio = self.audio.clone();
            if width < 560. && audio.context_uri != rustify_core::dj::URI {
                if ui.add(MenuItem::new(tr("Shuffle")).icon(Icon::Shuffle).checked(audio.shuffle)).clicked() {
                    self.toggle_shuffle_active()
                }
                let (i, label) = if audio.repeat == RepeatMode::Track { (Icon::RepeatOne, tr("Repeat this song")) } else { (Icon::Repeat, tr("Repeat")) };
                if ui.add(MenuItem::new(label).icon(i).checked(audio.repeat != RepeatMode::Off)).clicked() {
                    self.cycle_repeat_active()
                }
            }
            if let Some(t) = audio.now_playing.as_ref().filter(|t| width < 560. && t.narration.is_none() && !local_files::is_local_uri(&t.uri)) {
                if ui.add(MenuItem::new(tr("Liked")).icon(Icon::Heart).checked(self.saved(&t.uri))).clicked() {
                    self.like(ui.ctx, t)
                }
            }
            if audio.now_playing.as_ref().is_some_and(|t| t.narration.is_none()) && ui.add(MenuItem::new(tr("Song options")).icon(Icon::Music)).clicked() {
                (close, song) = (true, true)
            }
            if width < 620. {
                for (i, label, pane) in [(Icon::Lyrics, "Lyrics", Pane::Lyrics), (Icon::MusicQueue, "Queue", Pane::Queue)] {
                    if ui.add(MenuItem::new(tr(label)).icon(i).checked(self.v.pane == pane)).clicked() {
                        self.flip(pane);
                        close = true
                    }
                }
            }
            for (i, label, pane) in [(Icon::TrackDetails, "Song details", Pane::Details), (Icon::Connect, "Devices", Pane::Connect), (Icon::Volume, "Audio output", Pane::AudioOutput)] {
                if ui.add(MenuItem::new(tr(label)).icon(i).checked(self.v.pane == pane)).clicked() {
                    self.flip(pane);
                    close = true
                }
            }
            if self.movie.available == Some(true) && ui.add(MenuItem::new(tr("Canvas video")).icon(Icon::Photo).checked(self.extra.canvas)).clicked() {
                self.extra.canvas ^= true;
                self.save()
            }
            if self.can_mini_player()
                && ui.add(MenuItem::new(tr("Mini player")).icon(Icon::ArrowsIn).shortcut("Ctrl+Shift+M")).clicked()
            {
                self.v.mini_requested = true;
                close = true
            }
            let label = if self.v.fullscreen { tr("Leave full screen") } else { tr("Full screen") };
            if ui.add(MenuItem::new(label).icon(Icon::ArrowsOut).shortcut("F11")).clicked() {
                self.full_screen();
                close = true
            }
        });
        if close {
            ctx.set_popup(id, false)
        }
        if song {
            self.song_menu(ctx)
        }
    }
    pub fn full_screen(&mut self) {
        self.v.fullscreen ^= true;
        if self.v.fullscreen {
            self.v.searching = false;
            self.v.search_history_open = false;
            self.dj.open = false;
            self.dj.editing = false;
            if self.v.pane == Pane::Lyrics {
                self.show_mode(1)
            }
            self.v.pane = Pane::None;
            self.v.expanded = true
        }
    }
    /// The column on the right: queue, lyrics, song details, devices, audio output.
    pub fn inspector(&mut self, ui: &mut Ui) {
        ui.spacing = 12.;
        let pane = self.v.last_pane;
        let a = row(ui, 36.);
        let tabs = [Pane::Queue, Pane::Lyrics, Pane::Details];
        let w = a.width() - 44.;
        if let Some(at) = tabs.iter().position(|p| *p == pane) {
            let mut n = at;
            let tab_labels = [tr("Queue tab"), tr("Lyrics tab"), tr("Details tab")];
            let natural: f32 = tab_labels.iter().map(|l| ui.ctx.measure(l, 12.8, Weight::Semibold).x + 36.).sum();
            let scale = (w / natural.max(1.)).min(1.);
            ui.in_rect("tabs", sub(a, 0., 1., w, 34.), |ui| {
                ui.add(Segmented::new(&mut n, &tab_labels).width(w).scale(scale))
            });
            if n != at && self.v.pane != Pane::None {
                self.v.pane = tabs[n]
            }
        } else {
            text(ui, sub(a, 4., 0., w, 36.), if pane == Pane::Connect { tr("Devices") } else { tr("Audio output") }, 17., Weight::Bold, WHITE)
        }
        if icon(ui, "close", sub(a, a.width() - 34., 1., 34., 34.), Icon::Close, tr("Close panel"), false) {
            self.v.pane = Pane::None
        }
        match pane {
            Pane::Queue => self.queue(ui),
            Pane::Details => self.details(ui),
            Pane::Connect => self.connect_pane(ui),
            Pane::AudioOutput => self.devices(ui),
            _ => match self.audio.now_playing.clone() {
                Some(t) => self.verse(ui, ui.available(), &t, self.audio.position_ms, false, false),
                None => {
                    state(ui, Icon::Lyrics, tr("No lyrics yet"), tr("They appear when a song plays"), None);
                }
            },
        }
    }
    fn queue_group(
        &mut self,
        ui: &mut Ui,
        id: &'static str,
        label: &str,
        entries: &mut Vec<QueueEntry>,
        clear: bool,
    ) {
        let b = row(ui, 32.);
        if b.intersects(&ui.clip) {
            text(
                ui,
                sub(b, 4., 2., b.width() - 82., 26.),
                label,
                13.,
                Weight::Semibold,
                MUTED,
            );
            if clear
                && self.remote_target().is_none()
                && pill(
                    ui,
                    "clear",
                    sub(b, b.width() - 64., 0., 64., 28.),
                    tr("Clear"),
                    None,
                    false,
                )
            {
                self.player.send(PlayerCommand::ClearQueue)
            }
        }
        if entries.is_empty() {
            return;
        }
        let before: Vec<usize> = entries.iter().map(|e| e.snapshot).collect();
        let old_keys: Vec<String> = entries.iter().map(|e| e.key.clone()).collect();
        let (changed, responses) = ui.reorder_with_responses(id, entries, |ui, entry| {
            let b = row(ui, 48.);
            if !b.intersects(&ui.clip) {
                return;
            }
            let t = &entry.item.track;
            let hovered = ui
                .ctx
                .input
                .pointer
                .is_some_and(|p| b.contains(p) && ui.clip.contains(p));
            let h = ui
                .ctx
                .animate_bool(ui.make_id((id, &entry.key, "hover")), hovered, Tuning::SNAP);
            ui.painter().fill(b, 12., Color::white(0.085 * h));
            self.cover(ui, sub(b, 4., 5., 38., 38.), &t.art, false, Icon::Music);
            text(
                ui,
                sub(b, 54., 4., b.width() - 108., 22.),
                if t.title.is_empty() {
                    tr("Untitled")
                } else {
                    item_title(&t.uri, &t.title)
                },
                14.5,
                Weight::Semibold,
                WHITE,
            );
            let artist_x = if t.explicit {
                54. + explicit_badge(ui, sub(b, 54., 25., 17., 18.))
            } else {
                54.
            };
            text(
                ui,
                sub(b, artist_x, 25., (b.width() - artist_x - 52.).max(10.), 18.),
                i18n::label(&t.artist_names),
                13.5,
                Weight::Regular,
                MUTED,
            );
            right(
                ui,
                sub(b, b.width() - 52., 0., 46., 48.),
                &format_ms(t.duration_ms),
                13.5,
                Weight::Regular,
                MUTED,
            );
        });
        if changed {
            let mut from_local = 0usize;
            let mut to_local = 0usize;
            let mut best = 0usize;
            for (old_i, key) in old_keys.iter().enumerate() {
                if let Some(new_i) = entries.iter().position(|e| &e.key == key) {
                    let d = new_i.abs_diff(old_i);
                    if d > best {
                        best = d;
                        from_local = old_i;
                        to_local = new_i;
                    }
                }
            }
            if best > 0 {
                if self.remote_target().is_some() {
                    ui.ctx.toast(
                        Some(Icon::Info),
                        tr("Queue is controlled on the active device."),
                    );
                } else if let (Some(from), Some(to)) = (
                    before.get(from_local).copied(),
                    before.get(to_local).copied(),
                ) {
                    if from != to {
                        self.player.move_upcoming(from, to);
                    }
                }
            }
            return;
        }
        for (entry, r) in entries.iter().zip(responses.iter()) {
            let t = &entry.item.track;
            if r.rect.intersects(&ui.clip) {
                self.v
                    .right_targets
                    .push((r.rect, Menu::track(t.clone(), None)));
            }
            if r.clicked() {
                if self.remote_target().is_some() {
                    ui.ctx.toast(
                        Some(Icon::Info),
                        tr("Queue is controlled on the active device."),
                    );
                } else {
                    self.player.play_upcoming(entry.snapshot)
                }
            }
            if r.secondary_clicked {
                self.popup(ui.ctx, Menu::track(t.clone(), None))
            }
        }
    }
    /// What comes next. The current track stays out, the player already shows it.
    pub fn queue(&mut self, ui: &mut Ui) {
        let audio = self.audio.clone();
        if audio.upcoming.is_empty() {
            state(ui, Icon::Queue, tr("Nothing up next"), tr("Right-click a song to queue it"), None);
            return;
        }
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut entries = Vec::with_capacity(audio.upcoming.len());
        for (n, item) in audio.upcoming.iter().enumerate() {
            let count = counts.entry(item.track.uri.clone()).or_default();
            let key = format!("{}#{}", item.track.uri, *count);
            *count += 1;
            entries.push(QueueEntry {
                snapshot: n,
                key,
                item: item.clone(),
            });
        }
        let mut user = Vec::new();
        let mut context = Vec::new();
        let mut autoplay = Vec::new();
        for entry in entries {
            match entry.item.source {
                UpcomingSource::UserQueue(_) => user.push(entry),
                UpcomingSource::Context(_) => context.push(entry),
                UpcomingSource::Autoplay(_) => autoplay.push(entry),
            }
        }
        ScrollArea::new().id("next").fade(6., 28.).show(ui, |ui| {
            ui.spacing = 2.;
            if !user.is_empty() {
                self.queue_group(ui, "queue-user", tr("Added by you"), &mut user, true);
            }
            if !context.is_empty() {
                let label = self.source_line();
                self.queue_group(ui, "queue-context", &label, &mut context, false);
            }
            if !autoplay.is_empty() {
                self.queue_group(ui, "queue-autoplay", tr("Similar songs"), &mut autoplay, false);
            }
        })
    }
    pub fn play_next_up(&mut self, ctx: &mut Context, n: usize) {
        if self.remote_target().is_none() {
            self.player.play_upcoming(n)
        } else if n == 0 {
            self.skip(1)
        } else {
            ctx.toast(Some(Icon::Info), tr("The active device controls the queue."))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lyric_boundaries() {
        let mut l = lyrics::Lyrics::default();
        l.lines = vec![
            lyrics::LyricLine {
                start_ms: 600,
                ..Default::default()
            },
            lyrics::LyricLine {
                start_ms: 1400,
                ..Default::default()
            },
        ];
        assert_eq!(active_line(&l, 501), None);
        assert_eq!(active_line(&l, 600), Some(0));
        assert_eq!(active_line(&l, 1400), Some(1));
        l.sync_type = "UNSYNCED".into();
        assert_eq!(active_line(&l, 1400), None)
    }
    #[test]
    fn progress_updates_once_per_playback_tick() {
        assert_eq!(displayed_progress(124, 1000, None), 0.);
        assert_eq!(displayed_progress(125, 1000, None), 0.125);
        assert_eq!(displayed_progress(999, 1000, None), 0.875);
        assert_eq!(displayed_progress(999, 1000, Some(0.42)), 0.42);
    }
    #[test]
    fn canvas_metadata_errors_are_retried_not_cached_missing() {
        let mut m = Movie::default();
        m.meta_failed(10.);
        assert_eq!(m.available, None);
        assert!(!m.meta_due(11.4));
        assert!(m.meta_due(12.));
        m.meta_failed(12.);
        assert!(!m.meta_due(15.9));
        assert!(m.meta_due(16.));
        m.meta_loaded(canvas::CanvasInfo::default());
        assert_eq!(m.available, Some(true));
        assert!(m.info.is_some());
        assert!(m.meta_due(0.));
        m.meta_missing();
        assert_eq!(m.available, Some(false));
        assert!(m.info.is_none());
    }
    #[test]
    fn canvas_tokens_and_video_failures_keep_canvas_known() {
        let mut m = Movie::default();
        let first = m.next_token();
        let second = m.next_token();
        assert!(second > first);
        m.meta_loaded(canvas::CanvasInfo::default());
        m.video_failed(5.);
        assert_eq!(m.available, Some(true));
        assert!(!m.video_due(6.4));
        assert!(m.video_due(6.5));
        m.video_failed(7.);
        assert_eq!(m.available, Some(true));
        m.video_failed(12.);
        assert_eq!(m.available, Some(false));
        assert!(!m.video_due(100.));
        m.video_loaded(20., vec![Arc::new(vec![0; 16])]);
        assert_eq!(m.available, Some(true));
        assert_eq!(m.frames.len(), 1);
        assert!(m.video_due(20.));
    }
}
