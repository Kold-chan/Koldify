use super::*;
use rust_glass::geometry::{lerp, smoothstep};
use rustify_core::dj::{self, URI};
use std::f32::consts::TAU;

mod mark;
mod thought;
use thought::{Action, Thought};

const MINT: Color = Color::hex(0x19e68c);
const ICE: Color = Color::hex(0xd2e6ff);
const BLUE: Color = Color::hex(0x2860ba);
const DEEP: Color = Color::hex(0x153f82);
const PICK: &str = "Let DJ pick";
const SEND_TIME: f64 = 0.48;
const SUGGESTIONS: &[&str] = &[
    "Melodic techno for a morning workout",
    "Play my old favorites",
    "Late night synthwave",
    "Find new artists I might like",
    "Chill jazz for cooking",
];

struct Job {
    rx: mpsc::Receiver<Result<dj::Page, &'static str>>,
    append: bool,
    revision: u64,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort()
    }
}

#[derive(Clone, PartialEq)]
enum Feed {
    Line(String),
    Thinking,
}

pub struct PanelState {
    pub open: bool,
    pub editing: bool,
    pub anchor: Rect,
    pub bounds: Rect,
    draft: String,
    job: Option<Job>,
    applying: Option<(u64, Option<usize>)>,
    next: Option<dj::Cursor>,
    refill_for: Option<(u64, String)>,
    advance_from: Option<(String, usize)>,
    skip_pending: bool,
    segment: Option<usize>,
    prompt: String,
    old_prompt: Option<String>,
    prompt_at: f64,
    feed: Feed,
    old_feed: Option<Feed>,
    feed_at: f64,
    thought: Option<Thought>,
    last_tick: f64,
    last_clip: String,
    suggestion: usize,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            open: false,
            editing: false,
            anchor: Rect::default(),
            bounds: Rect::default(),
            draft: String::new(),
            job: None,
            applying: None,
            next: None,
            refill_for: None,
            advance_from: None,
            skip_pending: false,
            segment: None,
            prompt: String::new(),
            old_prompt: None,
            prompt_at: -1.,
            feed: Feed::Line(tr("DJ X here. What can I play for you?").into()),
            old_feed: None,
            feed_at: -1.,
            thought: None,
            last_tick: 0.,
            last_clip: String::new(),
            suggestion: 0,
        }
    }
}

impl PanelState {
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.applying.is_some()
    }
    pub(crate) fn waiting(&self) -> bool {
        matches!(self.applying, Some((_, None))) || self.job.as_ref().is_some_and(|j| !j.append)
    }
    pub fn cancel(&mut self) {
        if self.feed == Feed::Thinking {
            // Playback can cancel a request outside the painter, without a Context.
            self.fail(self.last_tick.max(self.feed_at), tr("Request canceled."));
        }
        self.job = None;
        self.applying = None;
        self.next = None;
        self.refill_for = None;
        self.advance_from = None;
        self.skip_pending = false;
        self.segment = None;
    }
    fn begin(&mut self, now: f64, action: Action) {
        self.show_feed(now, Feed::Thinking);
        self.thought = Some(Thought::new(now, action));
    }
    fn fail(&mut self, now: f64, message: &str) {
        if let Some(thought) = &mut self.thought {
            thought.failed = true;
        }
        self.show_feed(now, Feed::Line(message.into()));
    }
    fn show_feed(&mut self, now: f64, feed: Feed) {
        if self.feed == feed {
            return;
        }
        if self.feed == Feed::Thinking {
            if let Some(thought) = &mut self.thought {
                thought.finish(now);
            }
        } else {
            self.thought = None;
        }
        self.old_feed = Some(std::mem::replace(&mut self.feed, feed));
        self.feed_at = now;
    }
    fn show_prompt(&mut self, now: f64, text: &str) {
        if text.is_empty() {
            return;
        }
        if text == tr(SUGGESTIONS[self.suggestion]) {
            self.suggestion = (self.suggestion + 1) % SUGGESTIONS.len();
        }
        let old = std::mem::replace(&mut self.prompt, text.to_owned());
        self.old_prompt =
            (!old.is_empty() && now - self.prompt_at >= SEND_TIME * 0.8).then_some(old);
        self.prompt_at = now;
    }
    fn spoken(&mut self, now: f64, track: &Track) {
        if let Some(clip) = &track.narration {
            if track.uri != self.last_clip || self.feed == Feed::Thinking {
                self.show_feed(now, Feed::Line(clip.text.to_string()));
                self.last_clip = track.uri.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liquid_lip_tracks_the_orb_on_both_sides() {
        for size in [18., 30., 54.] {
            for above in [true, false] {
                for x in [14., 220., 466. - size] {
                    let home = rect(x, 450., size, size);
                    let target = rect(14., if above { 116. } else { home.bottom() + 10. }, 452., 324.);
                    assert_eq!(liquid_panel(home, target, above, 0.).0, home);
                    assert_eq!(liquid_panel(home, target, above, 1.).0, target);
                    for step in 1..100 {
                        let t = step as f32 / 100.;
                        let (body, radius, fuse) = liquid_panel(home, target, above, t);
                        assert!(body.width().min(body.height()) >= 2. * radius);
                        assert!(body.left() >= 14. && body.right() <= 466.);
                        let gap = if above { home.top() - body.bottom() } else { body.top() - home.bottom() };
                        if t < 0.78 {
                            assert!(gap < fuse * 0.5);
                        }
                    }
                }
            }
        }
    }

    #[cfg(feature = "lab")]
    struct Demo(Desk, ImageId);
    #[cfg(feature = "lab")]
    impl App for Demo {
        fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
            background(ctx, self.1, 0x8056fa);
            self.0.dj_panel(ctx);
        }
    }

    #[cfg(feature = "lab")]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
    async fn thought_frames() {
        use rust_glass::{headless::Headless, input::Event as E};
        assert!(crate::lab::fixture::active());
        std::env::set_var("SPOTIFY_ACCESS_TOKEN", "fixture");
        let out = PathBuf::from(std::env::var_os("LAB_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        for (width, height, scale) in [(452, 600, 1), (340, 511, 1), (340, 600, 2)] {
            let (w, h) = ((width + 28) * scale, height * scale);
            let mut host = Headless::new(w, h, scale as f32).unwrap();
            host.ctx.theme.dark = true;
            host.ctx.set_accessibility(true);
            let mut app = Demo(Desk::new(AuthSession::from_default().await.unwrap()), glow(&mut host.ctx));
            let save = |host: &mut Headless, name: &str| {
                image::RgbaImage::from_raw(w, h, host.pixels()).unwrap()
                    .save(out.join(format!("dj-{width}-{scale}x-{name}.png"))).unwrap();
            };
            if scale == 2 {
                i18n::set(i18n::Language::Russian);
            }
            app.0.dj_button(rect(84., 32., 34., 34.));
            app.0.open_dj();
            host.settle(&mut app, 0.8);
            assert_eq!(app.0.dj.bounds.width().round(), width as f32);
            save(&mut host, "idle");
            let start = host.ctx.time;
            app.0.dj.show_prompt(start, tr("Late night synthwave"));
            app.0.dj.begin(start, Action::Request);
            app.0.dj.applying = Some((1, None));
            host.settle(&mut app, 1.25);
            save(&mut host, "working");
            let toggle = |host: &mut Headless, app: &mut Demo, open| {
                let button = host.ctx.access_nodes().iter().find(|n| n.expanded == Some(open)).unwrap();
                let point = button.rect.center();
                host.step(app, 0.05, &[E::PointerMoved(point)]);
                host.step(app, 0.05, &[E::PointerDown]);
                host.step(app, 0.05, &[E::PointerUp]);
                host.step(app, 0.05, &[E::PointerLeft]);
                host.settle(app, 0.45);
                assert!(host.ctx.access_nodes().iter().any(|n| n.expanded == Some(!open)));
            };
            toggle(&mut host, &mut app, true);
            save(&mut host, "folded");
            toggle(&mut host, &mut app, false);
            app.0.dj.applying = None;
            let reply = tr("Your set is ready.");
            app.0.dj.show_feed(host.ctx.time, Feed::Line(reply.into()));
            host.settle(&mut app, 0.6);
            assert_eq!(host.ctx.access_nodes().iter().filter(|n| n.label == reply).count(), 1);
            save(&mut host, "done");
            let (_tx, rx) = mpsc::channel();
            app.0.dj.job = Some(Job {
                rx, append: true, revision: 1, task: tokio::spawn(std::future::pending()),
            });
            host.step(&mut app, 0.3, &[]);
            let loading = tr("Loading more music from DJ…");
            assert_eq!(host.ctx.access_nodes().iter().filter(|n| n.label == loading).count(), 1);
            save(&mut host, "refill");
            app.0.dj.job = None;
            host.step(&mut app, 0.1, &[]);
            toggle(&mut host, &mut app, false);
            save(&mut host, "expanded");
            host.ctx.theme.reduce_motion = true;
            app.0.extra.reduce = true;
            app.0.dj.show_prompt(host.ctx.time, tr("Melodic techno for a morning workout"));
            app.0.dj.begin(host.ctx.time, Action::Request);
            app.0.dj.applying = Some((1, None));
            host.step(&mut app, 1.3, &[]);
            save(&mut host, "reduced");
            let still = host.pixels();
            host.step(&mut app, 0.4, &[]);
            let later = host.pixels();
            // Same mark and orbit, even as the timer advances.
            for y in 90 * scale..(height - 258) * scale {
                let range = ((y * w + 35 * scale) * 4) as usize..((y * w + 65 * scale) * 4) as usize;
                assert!(still[range.clone()] == later[range]);
            }
            app.0.dj.applying = None;
            let narration = "Let’s get moving. First up, a track you used to play on repeat. Then I’ve got a few new releases with that same pulsing bass and a slower finish for the way home.";
            app.0.dj.show_feed(host.ctx.time, Feed::Line(narration.into()));
            host.step(&mut app, 0.1, &[]);
            save(&mut host, "long");
            app.0.dj.show_prompt(host.ctx.time, tr(PICK));
            app.0.dj.begin(host.ctx.time, Action::Pick);
            host.step(&mut app, 0.8, &[]);
            app.0.dj.last_tick = host.ctx.time;
            app.0.dj.cancel();
            host.step(&mut app, 0.1, &[]);
            assert!(!host.ctx.access_nodes().iter().any(|n| n.expanded.is_some()));
            save(&mut host, "canceled");
            if width == 340 && scale == 1 {
                for lang in [i18n::Language::German, i18n::Language::Polish, i18n::Language::Spanish] {
                    i18n::set(lang);
                    app.0.dj.suggestion = 3;
                    app.0.dj.show_prompt(host.ctx.time, tr("Late night synthwave"));
                    app.0.dj.begin(host.ctx.time, Action::Request);
                    app.0.dj.applying = Some((1, None));
                    host.step(&mut app, 1.4, &[]);
                    save(&mut host, &format!("{lang:?}"));
                }
            }
        }
        i18n::set(i18n::Language::English);
    }

    #[cfg(feature = "lab")]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
    async fn liquid_frames() {
        use rust_glass::headless::Headless;
        assert!(crate::lab::fixture::active());
        std::env::set_var("SPOTIFY_ACCESS_TOKEN", "fixture");
        let out = PathBuf::from(std::env::var_os("LAB_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        for (w, h, x, y) in [(540, 540, 34., 30.), (480, 540, 430., 460.), (460, 540, 30., 270.)] {
            let mut host = Headless::new(w, h, 1.).unwrap();
            host.ctx.theme.dark = true;
            let mut app = Demo(Desk::new(AuthSession::from_default().await.unwrap()), glow(&mut host.ctx));
            app.0.dj_access = Some(true);
            app.0.dj_button(rect(x, y, 34., 34.));
            let save = |host: &mut Headless, name: &str| {
                image::RgbaImage::from_raw(w, h, host.pixels()).unwrap()
                    .save(out.join(format!("dj-{w}-{name}.png"))).unwrap();
            };
            for frame in 0..=96 {
                match frame {
                    1 => app.0.open_dj(),
                    40 => {
                        app.0.dj.show_prompt(host.ctx.time, "Late night synthwave");
                        app.0.dj.begin(host.ctx.time, Action::Request);
                    }
                    75 => app.0.dj_close(),
                    _ => {}
                }
                host.step(&mut app, 1. / 60., &[]);
                if matches!(frame, 4 | 8 | 12 | 44 | 50 | 57 | 73 | 81 | 87) {
                    save(&mut host, &frame.to_string());
                }
            }
            host.ctx.theme.reduce_motion = true;
            app.0.extra.reduce = true;
            app.0.open_dj();
            host.step(&mut app, 1. / 60., &[]);
            assert!(app.0.dj.bounds.width() >= 430.);
            app.0.dj_close();
            host.step(&mut app, 1. / 60., &[]);
            assert_eq!(host.ctx.get::<rust_glass::animation::Spring>(Id::new("dj-chat").with("split")).value, 0.);
        }
    }

    #[test]
    fn replacing_an_in_flight_prompt_doesnt_flash_it_in_the_final_slot() {
        let mut panel = PanelState::default();
        panel.show_prompt(1., PICK);
        panel.show_prompt(2., "Morning jazz");
        assert_eq!(panel.old_prompt.as_deref(), Some(PICK));
        panel.show_prompt(2.1, "Late night jazz");
        assert!(panel.old_prompt.is_none());
        assert_eq!(panel.prompt, "Late night jazz");
        assert_eq!(panel.prompt_at, 2.1);
    }

    #[test]
    fn sending_a_suggestion_replaces_it_without_repeating_the_prompt() {
        let mut panel = PanelState::default();
        let suggestion = tr(SUGGESTIONS[0]);
        panel.show_prompt(1., suggestion);
        assert_eq!(panel.prompt, suggestion);
        assert_ne!(tr(SUGGESTIONS[panel.suggestion]), suggestion);
    }

    #[test]
    fn cancel_clears_thinking_and_keeps_draft() {
        let mut panel = PanelState {
            draft: "Next request".into(),
            applying: Some((1, None)),
            ..Default::default()
        };
        panel.begin(1., Action::Request);
        panel.last_tick = 2.5;
        assert!(panel.waiting());
        panel.cancel();
        assert!(!panel.busy() && panel.feed != Feed::Thinking);
        assert_eq!(panel.draft, "Next request");
        assert!(panel.thought.as_ref().unwrap().failed);
        assert_eq!(panel.feed_at, 2.5);
        panel.show_feed(3., Feed::Line("New narration".into()));
        assert!(panel.thought.is_none());
    }
}

/// Keep the near lip inside the orb while the far edge stretches out.
/// The glass field blends both contours until the last few points of travel.
fn liquid_panel(home: Rect, target: Rect, above: bool, t: f32) -> (Rect, f32, f32) {
    let spread = smoothstep(0.10, 0.96, t);
    let reach = smoothstep(0., 0.94, t);
    let lift = smoothstep(0.28, 1., t);
    let release = smoothstep(0.78, 1., t);
    let mut body = home.lerp(&target, spread);
    body.min.y = lerp(home.top(), target.top(), if above { reach } else { lift });
    body.max.y = lerp(home.bottom(), target.bottom(), if above { lift } else { reach });
    let diameter = home.width().min(home.height());
    let cap = body.width().min(body.height()) * 0.5;
    let inset = (home.center().x - body.left()).min(body.right() - home.center().x);
    let radius = lerp(inset.max(diameter * 0.5).min(42.), 30., release).min(cap);
    let fuse = diameter.min(36.) * smoothstep(0., 0.42, t) * (1. - release);
    (body, radius, fuse)
}

impl Desk {
    fn dj_load(&mut self, ctx: &mut Context, more: bool, prompt: Option<String>) {
        let cursor = if more { self.dj.next.clone() } else { None };
        if !more {
            if prompt
                .as_ref()
                .is_some_and(|p| p.chars().count() > 500 || p.chars().any(char::is_control))
            {
                self.dj.show_feed(
                    ctx.time,
                    Feed::Line(tr("Enter a request of up to 500 characters.").into()),
                );
                return;
            }
            let shown = match prompt.as_deref() {
                Some(q) if SUGGESTIONS.contains(&q) => tr(q),
                Some(q) => q,
                None => tr(PICK),
            };
            self.dj.show_prompt(ctx.time, shown);
            if prompt.is_some() {
                self.dj.draft.clear();
            }
            self.dj.begin(ctx.time, if prompt.is_some() { Action::Request } else { Action::Pick });
            self.v.pending_play = None;
            self.v.restore = None;
            self.dj.skip_pending = false;
            self.dj.advance_from = None;
        }
        let api = self.jobs.api.clone();
        let market = self.v.market.clone();
        let (tx, rx) = mpsc::channel();
        let task = tokio::spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(40), async {
                if let Some(page) = cursor {
                    page.load(&api).await
                } else if let Some(q) = prompt {
                    dj::request(&api, &market, &q).await
                } else {
                    dj::start(&api).await
                }
            })
            .await
            .unwrap_or(Err(tr("Spotify DJ timed out. Try again.")));
            let _ = tx.send(result);
        });
        let revision = self
            .dj
            .applying
            .map_or(self.audio.context_revision, |(n, _)| n.wrapping_add(1));
        self.dj.job = Some(Job {
            rx,
            append: more,
            revision,
            task,
        });
    }

    pub fn dj_tick(&mut self, ctx: &mut Context) {
        self.dj.last_tick = ctx.time;
        let active = self.remote_target().is_none() && self.audio.context_uri == URI;
        if self.local.empty_next_serial != self.v.empty_next_serial {
            self.v.empty_next_serial = self.local.empty_next_serial;
            if active {
                let current = self
                    .audio
                    .now_playing
                    .as_ref()
                    .map(|t| (t.uri.clone(), self.audio.context_index));
                if !self.dj.waiting() && current.is_some() {
                    self.dj.advance_from = current.clone();
                    self.dj.refill_for = current.map(|(uri, _)| (self.audio.context_revision, uri));
                    self.dj_load(ctx, true, None);
                } else if self.dj.waiting() {
                    self.dj.advance_from = current;
                }
                if !self.dj.open || !self.dj.job.as_ref().is_some_and(|job| job.append) {
                    ctx.toast(Some(Icon::Info), tr("Loading more music from DJ…"));
                }
            } else if self.remote_target().is_none() {
                ctx.toast(Some(Icon::Info), tr("No more tracks in the queue."));
            }
        }
        // A fade can leave the previous queue visible for several UI frames.
        if let Some((revision, added)) = self.dj.applying {
            if revision == self.audio.context_revision {
                return;
            }
            self.dj.applying = None;
            if !active || self.audio.context_revision != revision.wrapping_add(1) {
                self.dj.cancel();
                return;
            }
            self.dj.segment = added.map(|n| self.audio.context_len.saturating_sub(n));
            if let Some((uri, index)) = self.dj.advance_from.take() {
                // A track that ended while the page loaded is already advancing
                // inside the player; only skip here if the current track is still playing.
                if self.audio.context_index == index
                    && self
                        .audio
                        .now_playing
                        .as_ref()
                        .is_some_and(|t| t.uri == uri)
                {
                    if self.audio.upcoming.is_empty() {
                        ctx.toast(Some(Icon::Info), tr("DJ found no playable tracks."));
                    } else {
                        self.player.next();
                    }
                }
            }
        }
        if active && !self.dj.waiting() {
            if let Some(t) = self.audio.now_playing.as_ref() {
                self.dj.spoken(ctx.time, t)
            }
        }
        if let Some(job) = &self.dj.job {
            if job.revision != self.audio.context_revision || (job.append && !active) {
                self.dj.cancel();
                return;
            }
            let result = match job.rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(tr("DJ stopped responding. Try again.")),
            };
            let append = job.append;
            let revision = job.revision;
            self.dj.job = None;
            match result {
                Ok(mut page) => {
                    for track in page.tracks.iter_mut().filter(|t| t.narration.is_some()) {
                        track.title = tr("DJ is speaking").into();
                    }
                    self.dj.applying = Some((revision, append.then_some(page.tracks.len())));
                    self.dj.next = page.next;
                    self.dj.refill_for = None;
                    if page.missed_voice && !self.extra.skip_dj_speech {
                        ctx.toast(
                            Some(Icon::Info),
                            tr("Some DJ speech is unavailable. Music will continue."),
                        )
                    }
                    if append {
                        self.player.send(PlayerCommand::AppendDj {
                            revision,
                            tracks: page.tracks,
                        });
                    } else {
                        self.v.started = true;
                        self.dj.segment = None;
                        if self.extra.skip_dj_speech {
                            if let Some(t) = page.tracks.iter().find(|t| t.narration.is_some()) {
                                self.dj.spoken(ctx.time, t);
                            }
                        }
                        if page.tracks.first().is_some_and(|t| t.narration.is_none()) {
                            self.dj
                                .show_feed(ctx.time, Feed::Line(tr("Your set is ready.").into()));
                        }
                        self.player.play_context(
                            tr("Spotify DJ").into(),
                            URI.into(),
                            page.tracks,
                            0,
                        );
                    }
                }
                Err(e) => {
                    // `rustify_core::dj` reports fixed English messages.
                    let message = tr(e);
                    if append {
                        self.dj.next = None
                    }
                    if e == dj::UNAVAILABLE {
                        self.set_dj_access(false);
                    }
                    self.dj.fail(ctx.time, message);
                    self.dj.skip_pending = false;
                    self.dj.advance_from = None;
                    if !self.dj.open {
                        ctx.toast(Some(Icon::Warning), message)
                    }
                }
            }
            return;
        }
        if !active {
            self.dj.cancel();
            return;
        }
        if self.dj.skip_pending
            && self
                .audio
                .upcoming
                .iter()
                .any(|u| u.track.narration.is_none())
        {
            self.dj.skip_pending = false;
            if self
                .audio
                .now_playing
                .as_ref()
                .is_some_and(|t| t.narration.is_some())
            {
                self.dj_skip_speech(ctx)
            }
        }
        // A transferred DJ queue has no local page cursor. Start one continuation
        // when it runs out, keeping the current track and any transferred songs.
        let current = self
            .audio
            .now_playing
            .as_ref()
            .map(|t| t.uri.clone())
            .unwrap_or_default();
        if self.dj.refill_for.as_ref().is_some_and(|(revision, uri)| {
            *revision != self.audio.context_revision || *uri != current
        }) {
            self.dj.refill_for = None;
        }
        let low = self
            .audio
            .context_len
            .saturating_sub(self.audio.context_index)
            <= 7;
        if self.dj.next.is_some() && self.audio.playing && low {
            self.dj_load(ctx, true, None);
        } else if self.dj.next.is_none()
            && self.dj.advance_from.is_none()
            && !self.dj.waiting()
            && !self.audio.paused
            && !self.audio.audio_loading
            && self.audio.now_playing.is_some()
            && self.audio.upcoming.is_empty()
            && self.dj.refill_for.is_none()
        {
            self.dj.refill_for = Some((self.audio.context_revision, current));
            self.dj_load(ctx, true, None);
        }
    }
    pub fn set_dj_access(&mut self, allowed: bool) {
        if self.dj_access == Some(allowed) {
            return;
        }
        if !allowed {
            self.dj_close();
        }
        self.dj_access = Some(allowed);
        self.extra.dj_access = Some(allowed);
        self.save();
    }
    pub fn open_dj(&mut self) {
        self.dj.open = true;
        self.v.search_history_open = false;
        self.v.menu = None;
    }
    /// A DJ card or link opens the DJ menu, or says why this account cannot use it.
    pub fn open_dj_checked(&mut self, ctx: &mut Context) {
        if self.dj_access == Some(true) {
            self.open_dj();
        } else {
            if self.dj_access.is_none() {
                self.jobs.dj_access();
            }
            ctx.toast(Some(Icon::Warning), tr(rustify_core::dj::UNAVAILABLE));
        }
    }
    fn dj_close(&mut self) {
        self.dj.open = false;
        self.dj.editing = false;
    }
    pub fn dj_escape(&mut self, ctx: &mut Context) {
        self.dj_close();
        ctx.set_focus(None);
    }
    pub fn dj_skip_speech(&mut self, ctx: &mut Context) {
        if let Some(i) = self
            .audio
            .upcoming
            .iter()
            .position(|u| u.track.narration.is_none())
        {
            self.player.play_upcoming(i)
        } else if self.dj.job.is_some() || self.dj.applying.is_some() || self.dj.next.is_some() {
            self.dj.skip_pending = true;
            if self.dj.job.is_none() && self.dj.applying.is_none() {
                self.dj_load(ctx, true, None)
            }
        } else {
            self.dj_load(ctx, false, None)
        }
    }
    pub fn dj_pick(&mut self, ctx: &mut Context) {
        if self.dj.waiting() {
            return;
        }
        if let Some(segment) = self
            .dj
            .segment
            .filter(|i| self.audio.context_uri == URI && *i > self.audio.context_index)
        {
            if let Some(index) = self.audio.upcoming.iter().position(
                |u| matches!(u.source,rustify_player::UpcomingSource::Context(n) if n>=segment),
            ) {
                let voice = self
                    .audio
                    .upcoming
                    .get(index)
                    .is_some_and(|u| u.track.narration.is_some());
                self.dj.show_prompt(ctx.time, tr(PICK));
                if voice {
                    self.dj.begin(ctx.time, Action::Queued);
                } else {
                    self.dj.thought = None;
                    self.dj.show_feed(ctx.time, Feed::Line(tr("Your set is ready.").into()));
                }
                self.player.play_upcoming(index);
                return;
            }
        }
        self.dj_load(ctx, false, None)
    }
    pub fn dj_button(&mut self, a: Rect) {
        self.dj.anchor = a.shrink(2.);
    }
    pub fn dj_panel(&mut self, ctx: &mut Context) {
        if self.dj_access != Some(true) {
            return;
        }
        let id = Id::new("dj-chat");
        let split = id.with("split");
        let t = if self.extra.reduce {
            let value = self.dj.open as u8 as f32;
            ctx.set(split, rust_glass::animation::Spring::new(value));
            value
        } else {
            let tuning = if self.dj.open {
                Tuning::new(0.60, 0.88)
            } else {
                Tuning::new(0.48, 0.90)
            };
            ctx.animate_bool(split, self.dj.open, tuning)
                .clamp(0., 1.)
        };
        let home = self.dj.anchor;
        let layer = ctx.layer(id, Order::Popover);
        let screen = ctx.screen;
        let margin = 14.;
        let gap = (home.height() * 0.36).clamp(5., 12.);
        let w = 452f32.min((screen.width() - 2. * margin).max(1.));
        let desired = (screen.height() - 171.).clamp(340., 404.);
        let above_room = (home.top() - gap - margin).max(0.);
        let below_room = (screen.bottom() - margin - home.bottom() - gap).max(0.);
        let above = if above_room >= desired {
            true
        } else if below_room >= desired {
            false
        } else {
            above_room >= below_room
        };
        let h = if above { above_room } else { below_room }.clamp(1., desired);
        let x = (home.center().x - w * 0.5)
            .clamp(margin, (screen.right() - w - margin).max(margin));
        let y = if above {
            home.top() - gap - h
        } else {
            home.bottom() + gap
        }
        .clamp(margin, (screen.bottom() - margin - h).max(margin));
        let target = rect(x, y, w, h);
        let (a, radius, fuse) = liquid_panel(home, target, above, t);
        let spread = smoothstep(0.24, 0.94, t);
        if self.dj.open {
            self.dj.bounds = a;
        }
        let speaks = self.audio.now_playing.as_ref().is_some_and(|t| t.narration.is_some());
        let over = ctx.input.pointer.is_some_and(|p| home.contains(p));
        let lit = ctx.animate_bool(id.with("lit"), self.dj.open || speaks || over, Tuning::SMOOTH).clamp(0., 1.).max(t);
        let tint = Color::hex(0x095bb5).fade(0.88 * lit);
        let flat = ctx.theme.flat.is_some();
        let panel_fade = smoothstep(0.0, 0.24, t);
        let mut shapes = vec![GlassShape::new(home, Corner::Capsule).tint(Some(tint))];
        if !flat && t > 0.001 {
            shapes.push(GlassShape::new(a, radius).tint(Some(tint.lerp(BLUE.fade(0.94), spread).fade(panel_fade))));
        }
        let mut glass = Glass::group(shapes, ctx.theme.regular).fuse(fuse);
        ctx.prepare_glass(id, &mut glass, false);
        let mut ui = Ui::new(ctx, layer, id, a);
        ui.surface = Surface::Glass { dark: 1. };
        ui.painter().glass(&glass);
        if flat && t > 0.001 {
            // Flat surfaces cannot fuse, so paint the panel as one rounded shape.
            // Otherwise its 8 px glass corner peeks out behind the larger gradient.
            ui.opacity = panel_fade;
            ui.painter().gradient(
                a,
                radius,
                BLUE,
                Color::hex(0x1e4f9b),
                vec2(0.24, 1.),
            );
            ui.opacity = 1.;
        }
        let speaking = speaks;
        let level = ui.ctx.animate(
            id.with("voice"),
            if speaking && !self.extra.reduce {
                self.audio.dj_level
            } else {
                0.
            },
            Tuning::new(0.095, 1.),
        );
        // At rest it would move by less than a pixel, and keep an idle window drawing for that.
        let moves = !self.extra.reduce && lit > 0.01;
        if moves {
            let ms = if self.extra.eco { 66 } else { 33 };
            ui.ctx.request_repaint_after(Duration::from_millis(ms));
        }
        let motion = if moves { ui.ctx.time as f32 } else { 0. };
        if t > 0.36 {
            ui.interact(id.with("block"), a, Sense::Hover);
            ui.opacity = smoothstep(0.36, 0.88, t);
            if !flat {
                ui.painter().gradient(
                    a,
                    radius,
                    BLUE.fade(0.66 * spread),
                    Color::hex(0x1e4f9b).fade(0.86 * spread),
                    vec2(0.24, 1.),
                );
            }
            // The content is already laid out inside the liquid; the moving glass
            // outline reveals it instead of crossfading the whole panel in.
            let edge = (1. - smoothstep(0.65, 1., t)) * 36.;
            let mask = ui.painter().add_mask(a, radius, false, rust_glass::paint::Feather {
                left: edge, top: edge, right: edge, bottom: edge,
            });
            ui.mask = mask;
            ui.enabled = self.dj.open;
            ui.clip = a.shrink(4.).intersect(target);
            let area = target;
            let head = sub(area, 18., 13., w - 36., 36.);
            mark::logo(
                &mut ui,
                vec2(head.left() + 18., head.center().y),
                31.,
                motion,
                level,
            );
            text(
                &mut ui,
                sub(head, 44., 0., 86., 36.),
                tr("DJ X"),
                17.,
                Weight::Bold,
                WHITE,
            );
            let label = tr("Auto-skip voice");
            let row = sub(head, head.width() - 226., 0., 172., 36.);
            let available = (row.left() + 114. - (head.left() + 92.)).max(1.);
            let width = available.min(ui.ctx.measure(label, 15., Weight::Medium).x.ceil().max(114.));
            let caption = sub(row, 114. - width, 0., width, 36.);
            let font = if width < 110. { 14. } else { 15. };
            let layout = fitted_label(&mut ui, caption, label, TextStyle::new(font).weight(Weight::Medium));
            ui.painter().text(vec2(caption.left(), (caption.center().y - layout.size.y / 2.).round()), &layout, WHITE);
            let clicked = hit(&mut ui, "auto-label", caption, label).0.clicked();
            if clicked {
                self.extra.skip_dj_speech = !self.extra.skip_dj_speech;
            }
            let toggle = ui.in_rect("auto", sub(row, 121., 4.5, 51., 27.), |ui| {
                ui.add(
                    Toggle::new(&mut self.extra.skip_dj_speech)
                        .tint(MINT)
                        .scale(0.85),
                )
            });
            ui.ctx.access_label(toggle.id, label);
            if clicked || toggle.changed() {
                if self.extra.skip_dj_speech && speaking {
                    self.dj_skip_speech(ui.ctx)
                }
                self.player
                    .send(PlayerCommand::SkipDjSpeech(self.extra.skip_dj_speech));
                self.save();
            }
            if icon(
                &mut ui,
                "fold",
                sub(head, head.width() - 36., 0., 36., 36.),
                Icon::ChevronDown,
                tr("Collapse DJ"),
                false,
            ) {
                self.dj_escape(ui.ctx)
            }
            let action_h = if h < 305. { 42. } else { 70. };
            let chat = sub(area, 20., 58., w - 40., (h - 151. - action_h).max(0.));
            let actions = sub(area, 18., (h - 81. - action_h).max(58.), w - 36., action_h);
            self.dj_actions(&mut ui, actions, speaking, motion);
            let input = sub(area, 12., (h - 66.).max(100.), w - 24., 54.);
            let send = sub(input, input.width() - 47., 7., 40., 40.);
            self.dj_input(&mut ui, input, send);
            self.dj_messages(&mut ui, chat, send.center());
            if !self.dj.open {
                // Content stays fully painted while the liquid recedes, but
                // blocks its own widgets so a hidden control cannot fire.
                ui.interact(id.with("closing"), a, Sense::Hover);
            }
        }
        // The anchor is the topmost, stable hit on the DJ layer. This keeps
        // rapid open/close clicks reliable throughout the liquid motion.
        ui.enabled = true;
        ui.clip = Rect::EVERYTHING;
        ui.mask = 0;
        ui.opacity = 1.;
        let (r, hov) = hit(&mut ui, "dj", home, tr("Spotify DJ"));
        let down = press(&mut ui, &r);
        let visual = home.shrink(down * 2.);
        ui.painter().gradient(
            visual,
            Corner::Capsule,
            Color::hex(0x398dff).fade(0.36 * lit * (1. - fuse / 36.)),
            Color::hex(0x0350aa).fade(0.55 * lit * (1. - fuse / 36.)),
            vec2(0.3, 1.),
        );
        if hov > 0.002 {
            ui.painter()
                .fill(visual, Corner::Capsule, Color::white(0.09 * hov));
        }
        mark::logo(
            &mut ui,
            visual.center(),
            visual.width() - 2.,
            motion,
            level,
        );
        ui.opacity = 1.;
        if r.hovered && !self.dj.open {
            tooltip(ui.ctx, r.id, home, tr("Spotify DJ"));
        }
        if r.clicked() {
            if self.dj.open {
                self.dj_escape(ui.ctx)
            } else {
                ui.ctx.set_focus(None);
                self.open_dj()
            }
        }
    }
    fn dj_messages(&mut self, ui: &mut Ui, a: Rect, origin: Vec2) {
        let now = ui.ctx.time;
        let reduce = ui.ctx.theme.reduce_motion;
        let prompt_x = if reduce || self.dj.prompt_at < 0. {
            1.
        } else {
            ((now - self.dj.prompt_at) / SEND_TIME).clamp(0., 1.) as f32
        };
        let feed_x = if reduce || self.dj.feed_at < 0. {
            1.
        } else {
            ((now - self.dj.feed_at) / 0.38).clamp(0., 1.) as f32
        };
        let prompt_out = smoothstep(0., 0.34, prompt_x);
        let feed_out = smoothstep(0., 0.64, feed_x);
        let feed_in = smoothstep(0.16, 0.94, feed_x) * smoothstep(0.38, 0.98, prompt_x);
        if prompt_x < 1. || feed_x < 1. {
            ui.ctx.request_repaint();
        }
        let has_prompt = !self.dj.prompt.is_empty() || self.dj.old_prompt.is_some();
        let compact = has_prompt && a.height() < 76.;
        let (reply, slot) = if compact {
            let split = (a.width() * 0.46).max(194.).min(a.width() * 0.65);
            (sub(a, 0., 0., split, a.height()),
             sub(a, split, (a.height() - 36.) * 0.5, a.width() - split, 36.))
        } else {
            let y = if has_prompt { 42. } else { 0. };
            (sub(a, 0., y, a.width(), a.height() - y), sub(a, 0., 1., a.width(), 36.))
        };
        ui.in_rect("messages", a, |ui| {
            ui.clip = ui.clip.intersect(a);
            if feed_out < 1. {
                if let Some(Feed::Line(old)) = &self.dj.old_feed {
                    let old_area = if self.dj.old_prompt.is_none() && self.dj.feed_at == self.dj.prompt_at {
                        a
                    } else {
                        reply
                    };
                    draw_line(ui, old_area, old, 1. - feed_out, -6. * feed_out);
                }
            }
            let refilling = self.dj.job.as_ref().is_some_and(|job| job.append)
                && matches!(self.dj.feed, Feed::Line(_)) && reply.height() >= 52.;
            let mut body = reply;
            if refilling {
                body.max.y -= 24.;
                thought::refill(ui, rect(body.left(), body.bottom(), body.width(), 24.));
            }
            if let Some(thought) = &mut self.dj.thought {
                let enter = if reduce { 1. } else {
                    smoothstep(0.38, 0.98, prompt_x)
                };
                body = thought.draw(ui, body, enter);
            }
            if let Feed::Line(s) = &self.dj.feed {
                draw_line(ui, body, s, feed_in, 7. * (1. - feed_in));
                if let Some(n) = ui.access(ui.make_id("reply"), rust_glass::accessibility::Role::Label, body) {
                    n.label(s);
                }
            }
        });
        // Paint above the input and action cards, still inside the panel mask.
        if prompt_out >= 1. {
            if feed_out >= 1. {
                self.dj.old_prompt = None;
            }
        } else if let Some(old) = &self.dj.old_prompt {
            let offset = if reduce { 0. } else { -7. * prompt_out };
            draw_prompt(
                ui,
                slot.translate(vec2(0., offset)),
                old,
                origin,
                1.,
                1. - prompt_out,
            );
        }
        if !self.dj.prompt.is_empty() {
            draw_prompt(ui, slot, &self.dj.prompt, origin, prompt_x, 1.);
            if let Some(n) = ui.access(ui.make_id("sent"), rust_glass::accessibility::Role::Label, slot) {
                n.label(&self.dj.prompt);
            }
        }
        if reduce || feed_x >= 1. {
            self.dj.old_feed = None;
        }
    }
    fn dj_actions(&mut self, ui: &mut Ui, a: Rect, speaking: bool, motion: f32) {
        let first = sub(a, 0., 0., 121., a.height());
        let skip = speaking && !self.extra.skip_dj_speech;
        let label = if skip { tr("Skip speech") } else { tr(PICK) };
        let (r, hover) = hit(ui, "pick", first, label);
        let d = press(ui, &r);
        ui.painter().fill(
            first.shrink(d * 2.),
            16.,
            Color::white(0.135 + hover * 0.09),
        );
        let compact = a.height() < 60.;
        if !compact {
            mark::logo(ui, vec2(first.center().x, first.top() + 21.), 23., motion, 0.);
        }
        let caption = if compact { first } else { sub(first, 0., 32., 121., 34.) };
        let style = TextStyle::new(14.).weight(Weight::Bold).align(TextAlign::Center);
        let layout = fitted_label(ui, caption.shrink(2.), label, style);
        ui.painter().text_centered(caption, &layout, WHITE, 1.);
        if r.clicked() {
            if skip {
                self.dj_skip_speech(ui.ctx)
            } else {
                self.dj_pick(ui.ctx)
            }
        }
        let next = sub(a, a.width() - 35., (a.height() - 38.) * 0.5, 36., 38.);
        if icon(
            ui,
            "suggestions",
            next,
            Icon::ChevronRight,
            tr("More requests"),
            false,
        ) {
            self.dj.suggestion = (self.dj.suggestion + 1) % SUGGESTIONS.len();
        }
        let card = sub(a, 131., 0., a.width() - 170., a.height());
        let raw = SUGGESTIONS[self.dj.suggestion];
        let query = tr(raw);
        let (r, h) = hit(ui, ("suggestion", self.dj.suggestion), card, query);
        let ease = ui.ctx.animate_bool(
            ui.make_id(("suggest", self.dj.suggestion)),
            true,
            Tuning::SMOOTH,
        );
        ui.painter().fill(card, 16., Color::white(0.035 + h * 0.08));
        ui.painter()
            .stroke(card, 16., 1., Color::white(0.24 + h * 0.16));
        let inset = if card.width() < 160. { 10. } else { 14. };
        let content = sub(card, inset, 5., card.width() - inset * 2., card.height() - 10.);
        let style = TextStyle::new(if compact { 13. } else { 15. }).weight(Weight::Medium);
        let layout = fitted_label(ui, content, query, style);
        ui.painter().text(
            vec2(
                (content.left() + (1. - ease) * 10.).round(),
                (card.center().y - layout.size.y / 2.).round(),
            ),
            &layout,
            ICE,
        );
        if r.clicked() && !self.dj.waiting() {
            self.dj_load(ui.ctx, false, Some(raw.into()))
        }
    }
    fn dj_input(&mut self, ui: &mut Ui, a: Rect, button: Rect) {
        let busy = self.dj.waiting();
        let enter = self.dj.open
            && self.dj.editing
            && !busy
            && ui.ctx.input.key(Key::Enter)
            && ui.ctx.input.preedit.is_none();
        ui.painter().fill(a, Corner::Capsule, DEEP.fade(0.96));
        let height = ui.ctx.theme.control_height;
        let field = sub(a, 7., (a.height() - height) * 0.5, a.width() - 61., height);
        let accent = ui.ctx.theme.accent;
        ui.ctx.theme.accent = MINT;
        let r = ui.in_rect("prompt", field, |ui| {
            ui.add(
                TextEdit::new(&mut self.dj.draft)
                    .hint(tr("Ask DJ for music…"))
                    .width(field.width()),
            )
        });
        ui.ctx.theme.accent = accent;
        self.dj.editing = self.dj.open && r.focused;
        let ready = !busy && !self.dj.draft.trim().is_empty();
        let t = ui
            .ctx
            .animate_bool(ui.make_id("to-send"), ready, Tuning::new(0.18, 0.87))
            .clamp(0., 1.);
        let label = if busy {
            tr("DJ is choosing music")
        } else {
            tr("Send request")
        };
        let (r, h) = hit(ui, "action", button, label);
        let d = press(ui, &r);
        let b = button.expand((h - 2. * d) * t);
        if busy {
            ui.painter().fill(b, Corner::Capsule, Color::white(0.15));
            ui.painter()
                .stroke(b, Corner::Capsule, 1., Color::white(0.16));
            let c = b.center();
            let spin = if ui.ctx.theme.reduce_motion {
                0.
            } else {
                ((ui.ctx.time * 1.65) % 1.) as f32 * TAU
            };
            ui.painter()
                .arc(c, 9.5, 2.4, 0., TAU, Color::white(0.16), Color::white(0.16));
            ui.painter()
                .arc(c, 9.5, 2.4, spin, 1.85, MINT, Color::hex(0xc1e7ff));
        } else {
            ui.painter()
                .fill(b, Corner::Capsule, Color::white(0.18).lerp(MINT, t));
            ui.painter().icon(
                b.center(),
                21. + h * t,
                Icon::ArrowUp,
                Color::white(0.65).lerp(DEEP, t),
            );
        }
        if ready && (enter || r.clicked()) {
            self.dj_load(ui.ctx, false, Some(self.dj.draft.trim().to_owned()));
        } else if r.hovered && (ready || busy) {
            tooltip(ui.ctx, r.id, button, label)
        }
    }
    /// Closes the panel when a click lands outside it. The click that hit a
    /// player control is allowed to complete first.
    pub fn dj_dismiss(&mut self, ctx: &mut Context) {
        if self.dj.open
            && ctx.input.released
            && ctx
                .input
                .pointer
                .is_some_and(|p| !self.dj.bounds.contains(p) && !self.dj.anchor.contains(p))
        {
            self.dj_close()
        }
    }
}

fn fitted_label(
    ui: &mut Ui,
    a: Rect,
    label: &str,
    style: TextStyle,
) -> std::rc::Rc<rust_glass::text::TextLayout> {
    let style = style.wrap(a.width().max(1.));
    for font in (13..=style.size as u32).rev() {
        let layout = ui.layout_text(label, &TextStyle { size: font as f32, ..style });
        if layout.size.y <= a.height() {
            return layout;
        }
    }
    bounded_text(ui, label, TextStyle { size: 12., ..style }, a.height())
}

fn bounded_text(
    ui: &mut Ui,
    s: &str,
    style: TextStyle,
    height: f32,
) -> std::rc::Rc<rust_glass::text::TextLayout> {
    let layout = ui.layout_text(s, &style);
    if layout.size.y <= height {
        return layout;
    }
    let line = layout.caret(0).2;
    let rows = (height / line).floor().max(1.);
    let width = style.wrap.unwrap_or(layout.size.x);
    let ellipsis = ui.ctx.measure("…", style.size, style.weight).x;
    let end = layout.hit(vec2(width - ellipsis - 4., (rows - 0.5) * line));
    ui.layout_text(&format!("{}…", s[..end].trim_end()), &style)
}

fn draw_prompt(ui: &mut Ui, area: Rect, s: &str, origin: Vec2, t: f32, alpha: f32) {
    if alpha <= 0.002 || area.width() < 1. {
        return;
    }
    let style = TextStyle::new(15.).weight(Weight::Medium);
    let layout = ui.layout_text(s, &style);
    let width = (layout.size.x.ceil() + 30.).clamp(44., (area.width() - 42.).max(44.));
    // The leading edge lifts first. The tail catches up as the message unfurls.
    let lead = smoothstep(0., 0.69, t);
    let tail = smoothstep(0.13, 0.79, t);
    let open = smoothstep(0.45, 0.95, t);
    let w = lerp(40. - 16. * (lead - tail), width, open);
    let right = lerp(origin.x + 20., area.right(), lead);
    let top = lerp(origin.y - 20., area.top(), lead);
    let bottom = lerp(origin.y + 20., area.bottom(), tail);
    let h = lerp(40., 36., lead);
    let bubble = rect(right - w, top, w, h);
    let y = bubble.center().y;
    let base = ui.opacity;
    ui.opacity = base * alpha;
    let mut p = ui.painter();
    let stretch = (bottom - bubble.bottom()).max(0.);
    if stretch > 0.5 {
        let pull = (stretch / 48.).min(1.);
        let head = vec2(right - h * 0.5, y);
        let point = |u: f32| head + vec2(5. * pull * (u * TAU * 0.5).sin(), stretch * u);
        for i in (1..=24).rev() {
            let u = i as f32 / 24.;
            let neck = 1. - pull * (0.62 * (u * TAU * 0.5).sin() + 0.28 * u);
            p.line(point(u), point(u - 1. / 24.), w.min(h) * neck,
                MINT.lerp(Color::hex(0x2466cd), lead * (1. - u)));
        }
    }
    p.gradient(
        bubble,
        Corner::Capsule,
        MINT.lerp(Color::hex(0x397de2), open),
        MINT.lerp(Color::hex(0x2466cd), lead),
        vec2(0.4, 1.),
    );
    p.stroke(bubble, Corner::Capsule, 1., ICE.fade(0.26 * open));
    ui.opacity *= smoothstep(0.60, 0.94, t);
    let clip = ui.clip;
    ui.clip = clip.intersect(bubble.shrink(5.));
    text(
        ui,
        rect(right - width + 15., y - 18., width - 30., 36.),
        s,
        15.,
        Weight::Medium,
        WHITE,
    );
    ui.clip = clip;
    ui.opacity = base;
}

fn draw_line(ui: &mut Ui, a: Rect, s: &str, alpha: f32, dy: f32) {
    if alpha <= 0.002 || a.height() < 18. {
        return;
    }
    let base = ui.opacity;
    ui.opacity = base * alpha;
    let style = TextStyle::new(16.).weight(Weight::Bold).wrap((a.width() - 22.).max(10.));
    let layout = [27., 25., 23., 21., 19., 18., 17.]
        .into_iter()
        .map(|size| ui.layout_text(s, &TextStyle { size, ..style }))
        .find(|l| l.size.y <= a.height())
        .unwrap_or_else(|| bounded_text(ui, s, style, a.height()));
    let old_clip = ui.clip;
    ui.clip = ui.clip.intersect(a);
    let y = (a.center().y - layout.size.y * 0.5 + dy).round();
    ui.painter().text(vec2((a.left() + 3.).round(), y), &layout, WHITE);
    ui.clip = old_clip;
    ui.opacity = base;
}

pub fn artwork(ui: &mut Ui, a: Rect, audio: &PlayerState) {
    let size = a.width().min(a.height());
    ui.painter().fill(a, size * 0.09, Color::hex(0x0b59b4));
    let (time, level) = if ui.ctx.theme.reduce_motion {
        (0., 0.)
    } else {
        (
            ui.ctx.time as f32,
            ui.ctx.animate(
                ui.make_id("dj-amplitude"),
                audio.dj_level,
                Tuning::new(0.10, 1.),
            ),
        )
    };
    mark::logo(ui, a.center(), size * 0.74, time, level);
}
