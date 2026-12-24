//! Scripted walks through the app: fixtures in, PNGs out. `LAB_OUT` names the folder.
//!
//! Widgets are found by their accessible name, so the scripts survive changes of layout, and
//! a control that loses its name fails them.
use super::*;
use rustify_player::{EqBlend, FilterBlend, VolumeBlend};
use fixture::{BAD_EMPTY, BAD_ENDLESS, BAD_FIELDS, BAD_HUGE, BAD_OFFLINE};
use rust_glass::{accessibility::Node, headless::Headless, input::{Event as E, Modifiers}};

const NORMAL: (u32, u32) = (1340, 844);
const SMALL: (u32, u32) = (760, 540);
const WIDE: (u32, u32) = (1904, 1026);

/// The app, its glow, and the most zoom its window has room for.
struct Demo(Desk, ImageId, f32);
impl App for Demo {
    fn zoom(&self) -> f32 {
        zoom(self.0.extra.zoom).min(self.2)
    }
    fn update(&mut self, ctx: &mut Context, info: &FrameInfo) {
        self.0.tick(ctx);
        self.0.shell(ctx, self.1);
        self.0.copy_debug_info(ctx, None, info);
    }
}
struct Walk {
    host: Headless,
    app: Demo,
    size: (u32, u32),
    out: PathBuf,
}
fn list(id: &str) -> Route {
    Route::item(&format!("spotify:playlist:{id}"))
}
impl Walk {
    async fn new(size: (u32, u32)) -> Self {
        Self::scaled(size, 1.).await
    }
    /// Walks count in points, so the interface is a little smaller there than in the app. This
    /// one is drawn with as many pixels per point as asked for.
    async fn scaled(size: (u32, u32), ppp: f32) -> Self {
        std::env::set_var("SPOTIFY_ACCESS_TOKEN", "fixture");
        assert!(fixture::active(), "set RUSTIFY_FIXTURE, or this test would sign in for real");
        let mut host = Headless::new(size.0, size.1, ppp).expect("a GPU");
        // The same look as `Rustify::setup`.
        host.ctx.theme.dark = true;
        host.ctx.theme.accent = ACCENT;
        host.ctx.theme.body_size = 15.;
        host.ctx.theme.scroll_bars = false;
        host.ctx.set_accessibility(true);
        let mut desk = Desk::new(AuthSession::from_default().await.expect("fixture session"));
        desk.v.restore = None;
        desk.news = None;
        desk.player.set_volume(0.);
        let glow = glow(&mut host.ctx);
        let out = PathBuf::from(std::env::var("LAB_OUT").unwrap_or("target/ui-lab/shots".into()));
        std::fs::create_dir_all(&out).expect("output folder");
        let mut walk = Self { host, app: Demo(desk, glow, f32::MAX), size, out };
        walk.events(&[E::Focus(true)]);
        walk.wait().await;
        walk
    }
    /// A window with the second song of an album paused at 1:14.
    async fn playing(size: (u32, u32)) -> Self {
        let mut w = Self::new(size).await;
        w.play("water", 1, 74_000, true).await;
        w
    }
    fn desk(&mut self) -> &mut Desk {
        &mut self.app.0
    }
    fn events(&mut self, events: &[E]) {
        self.host.step(&mut self.app, 1. / 60., events);
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.events(&[]);
        }
    }
    /// Steps until pages and covers have arrived and motion has settled.
    async fn wait(&mut self) {
        let start = Instant::now();
        loop {
            self.frames(3);
            tokio::time::sleep(Duration::from_millis(15)).await;
            let d = &self.app.0;
            let loading = d.loading.keys().any(|r| r.uri() != BAD_ENDLESS);
            if start.elapsed().as_millis() > 450 && !loading && d.art.idle() && !d.audio.audio_loading {
                break;
            }
            assert!(start.elapsed().as_secs() < 20, "still loading: {:?}", d.loading.keys());
        }
        self.host.settle(&mut self.app, 1.2);
    }
    async fn go(&mut self, r: Route) {
        self.app.0.go(r);
        self.wait().await;
    }
    /// Plays a fixture album and freezes it at `ms`, so the seek line is the same on every run.
    async fn play(&mut self, album: &str, index: usize, ms: u64, paused: bool) {
        let r = Route::item(&format!("spotify:album:{album}"));
        self.app.0.ensure(&r);
        self.wait().await;
        let page = self.app.0.pages[&r].clone();
        let (label, uri, tracks) = page.playback().expect("a playable page");
        self.app.0.start(label, uri, tracks, index);
        self.wait().await;
        self.app.0.player.seek_ms(ms);
        self.wait().await;
        assert!(self.app.0.audio.now_playing.is_some(), "playback did not start: {:?}", self.app.0.audio.error);
        if paused {
            self.app.0.player.send(PlayerCommand::SetPaused(true));
            self.wait().await;
        }
    }
    fn node(&self, label: &str) -> Option<&Node> {
        self.host.ctx.access_nodes().iter().rev().find(|n| n.label == label && self.host.ctx.screen.contains(n.rect.center()))
    }
    /// Center of the topmost widget with this accessible name. The player is drawn after the page.
    fn find(&self, label: &str) -> Option<Vec2> {
        self.node(label).map(|n| n.rect.center())
    }
    /// Center of the uppermost widget with this name.
    fn top(&self, label: &str) -> Vec2 {
        let all = self.host.ctx.access_nodes().iter().filter(|n| n.label == label);
        all.map(|n| n.rect.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no widget named {label:?}"))
    }
    fn at(&mut self, p: Vec2) {
        self.events(&[E::PointerMoved(p)]);
    }
    fn press(&mut self, p: Vec2) {
        self.at(p);
        self.events(&[E::PointerDown]);
        self.events(&[E::PointerUp]);
    }
    fn right_press(&mut self, p: Vec2) {
        self.at(p);
        self.events(&[E::SecondaryDown]);
        self.frames(2);
    }
    fn click(&mut self, label: &str) {
        let p = self.find(label).unwrap_or_else(|| panic!("no widget named {label:?}"));
        self.press(p);
    }
    fn key(&mut self, key: Key, command: bool, shift: bool) {
        self.events(&[E::Modifiers(Modifiers { ctrl: command, command, shift, ..Default::default() }), E::Key(key)]);
        self.events(&[E::Modifiers(Modifiers::default())]);
    }
    fn tap(&mut self, key: Key) {
        self.key(key, false, false)
    }
    /// Drags the edge of the library by `dx`, bit by bit like a hand does.
    async fn pull(&mut self, dx: f32) {
        let p = self.find("Library width").expect("an edge to drag");
        self.at(p);
        self.events(&[E::PointerDown]);
        for n in 1..=12 {
            self.at(p + vec2(dx * n as f32 / 12., 0.))
        }
        self.events(&[E::PointerUp]);
        self.wait().await;
    }
    /// Names in the library column, in reading order.
    fn shelf(&mut self) -> Vec<String> {
        let names: HashSet<String> = self.desk().library().iter().map(|i| i.name.clone()).collect();
        let edge = self.desk().v.library_edge;
        let mut out: Vec<_> = self.host.ctx.access_nodes().iter().filter(|n| n.rect.right() <= edge.right() && names.contains(&n.label)).map(|n| (n.rect.top() as i32, n.rect.left() as i32, n.label.clone())).collect();
        out.sort();
        out.dedup();
        out.into_iter().map(|n| n.2).collect()
    }
    /// Scrolls the page until the control is `y` below the top of the window.
    async fn scroll_to(&mut self, label: &str, y: f32) {
        let nodes = self.host.ctx.access_nodes();
        let top = nodes.iter().rev().find(|n| n.label == label).unwrap_or_else(|| panic!("no widget named {label:?}")).rect.top();
        // At the edge of the page, where no slider takes the wheel.
        let at = self.app.0.v.floating[0].left() + 2.;
        self.at(vec2(at, 200.));
        self.events(&[E::Scroll(vec2(0., y - top))]);
        self.wait().await;
        self.at(Vec2::ZERO);
        self.wait().await;
    }
    fn text(&mut self, s: &str) {
        self.events(&[E::Text(s.into())]);
    }
    fn uri(&mut self) -> String {
        self.desk().route.uri().to_owned()
    }
    fn save(&self, name: &str) {
        let image = image::RgbaImage::from_raw(self.size.0, self.size.1, self.host.pixels()).expect("a full frame");
        image.save(self.out.join(format!("{name}.png"))).expect("a writable folder");
    }
    /// Named rows that start left of `x` and react to the pointer at both their top and bottom
    /// edge, so a row that is cut off, or lies under the player, does not count.
    fn seen(&mut self, labels: &HashSet<String>, x: f32) -> usize {
        let nodes = self.host.ctx.access_nodes();
        let rows: HashMap<i32, Rect> = nodes
            .iter()
            .filter(|n| labels.contains(&n.label) && n.rect.left() < x && n.rect.height() > 30.)
            .map(|n| (n.rect.top() as i32, n.rect))
            .collect();
        let player = self.app.0.v.floating[0];
        rows.into_values()
            .filter(|r| !r.intersects(&player))
            .filter(|r| {
                [r.top() + 3., r.bottom() - 3.].into_iter().all(|y| {
                    self.at(vec2(r.left() + 20., y));
                    self.frames(2);
                    self.host.ctx.cursor == rust_glass::context::Cursor::Pointer
                })
            })
            .count()
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn every_page() {
    let mut w = Walk::new(NORMAL).await;
    w.save("00-idle");
    w.play("water", 1, 74_000, true).await;
    for (name, route) in [
        ("01-home", Route::home()),
        ("02-playlist", list("m_road")),
        ("03-album", Route::item("spotify:album:water")),
        ("04-artist", Route::item("spotify:artist:juno")),
        ("05-library", Route::library()),
        ("06-search", Route::Search("ода".into())),
        ("07-no-results", Route::Search("zzzz".into())),
        ("08-error", Route::item(BAD_OFFLINE)),
        ("09-loading", Route::item(BAD_ENDLESS)),
        ("10-empty", Route::item(BAD_EMPTY)),
        ("11-broken", Route::item(BAD_FIELDS)),
        ("12-show", Route::item("spotify:show:pod_city")),
        ("13-episode", Route::item("spotify:episode:pod_city0")),
        ("14-song", Route::item("spotify:track:arcade1")),
        ("15-browse", Route::Search(String::new())),
        ("16-recents", Route::Recents(0)),
        ("17-folder", Route::Library("spotify:user:mira:folder:trips".into())),
        ("18-listener", Route::User("spotify:user:loop".into())),
        ("19-files", Route::Files),
        ("20-settings", Route::Settings),
        ("21-no-category", Route::Home("audiobooks".into())),
    ] {
        w.go(route).await;
        w.save(name);
        let mut ids = HashSet::new();
        let twice = w.host.ctx.access_nodes().iter().find(|n| !ids.insert(n.id)).map(|n| n.label.clone());
        assert!(twice.is_none(), "{name}: two widgets share the state of {twice:?}");
    }
    w.go(Route::home()).await;
    for (name, pane) in [("22-queue", Pane::Queue), ("23-lyrics", Pane::Lyrics), ("24-details", Pane::Details), ("25-devices", Pane::Connect), ("26-output", Pane::AudioOutput)] {
        w.desk().v.pane = pane;
        w.wait().await;
        w.save(name);
    }
    w.desk().v.pane = Pane::None;
    w.play("harbor", 1, 74_000, true).await;
    w.save("27-light-cover");
    // Everything that can be pressed has a name for a screen reader.
    let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
    assert!(nameless.is_empty(), "controls without a name at {nameless:?}");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn every_size() {
    let titles: HashSet<String> = fixture::all_tracks().into_iter().map(|t| t.title).collect();
    for (size, tag, rows) in [(SMALL, "small", 5), ((1000, 640), "medium", 6), (NORMAL, "normal", 11), (WIDE, "wide", 15), ((2560, 1400), "huge", 22)] {
        let mut w = Walk::playing(size).await;
        w.save(&format!("30-{tag}-home"));
        w.go(list("m_road")).await;
        let seen = w.seen(&titles, f32::MAX);
        assert!(seen >= rows, "{tag}: {seen} tracks are in view, {rows} have to be");
        w.at(Vec2::ZERO);
        w.save(&format!("31-{tag}-playlist"));
        w.desk().v.pane = Pane::Queue;
        w.wait().await;
        w.save(&format!("32-{tag}-queue"));
        // Somebody else's playlist has the most buttons in its head.
        w.go(list("m_rain")).await;
        let more = w.node("More options").expect("the menu of the page").rect;
        assert!(more.right() <= size.0 as f32 - w.desk().look.side - w.desk().look.gap, "{tag}: the menu of the page is under the queue");
        w.save(&format!("39-{tag}-someones-playlist"));
        w.desk().v.pane = Pane::None;
        w.go(Route::item("spotify:artist:juno")).await;
        w.save(&format!("33-{tag}-artist"));
        w.go(Route::Search("vera".into())).await;
        w.save(&format!("34-{tag}-search"));
        w.go(Route::Settings).await;
        w.save(&format!("35-{tag}-settings"));
        w.desk().expand_player();
        w.wait().await;
        w.save(&format!("36-{tag}-stage"));
        w.tap(Key::Char('l'));
        w.wait().await;
        w.save(&format!("37-{tag}-stage-lyrics"));
        w.tap(Key::F11);
        w.wait().await;
        w.save(&format!("38-{tag}-full-screen"));
        w.tap(Key::Escape);
        w.tap(Key::Escape);
        w.wait().await;
        assert!(!w.desk().v.expanded && !w.desk().v.fullscreen);
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn songs_are_mixed() {
    for (skin, size, tag) in [(Skin::Spotify, NORMAL, "sp"), (Skin::Glass, NORMAL, "glass"), (Skin::Spotify, SMALL, "sp-small"), (Skin::Glass, SMALL, "glass-small")] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.go(list("m_road")).await;
        w.click("Mix");
        w.wait().await;
        w.save(&format!("mix-40-{tag}-list"));
        if size == SMALL {
            w.at(vec2(size.0 as f32 * 0.6, 200.));
            w.events(&[E::Scroll(vec2(0., -240.))]);
            w.wait().await;
        }
        let first = w.top("Transition: Auto");
        w.press(first);
        w.wait().await;
        w.save(&format!("mix-41-{tag}-editor"));
        let chosen = |w: &mut Walk| w.desk().extra.mixes.values().next().unwrap().pairs.values().next().copied();
        assert_eq!(chosen(&mut w), None);
        // The same word names an equalizer further down.
        let rise = w.top("Rise");
        w.press(rise);
        w.wait().await;
        let t = chosen(&mut w).unwrap();
        assert_eq!((t.volume, t.eq, t.filter, t.shift), (VolumeBlend::Overlap, EqBlend::Rise, FilterBlend::HighPass, [0, 0]));
        w.save(&format!("mix-43-{tag}-rise"));
        // The first song leaves four beats earlier, moved by keys instead of the hand.
        let lane = w.host.ctx.access_nodes().iter().find(|n| n.role == rust_glass::accessibility::Role::Slider && (60. ..90.).contains(&n.rect.height())).expect("a waveform").rect.center();
        w.press(lane);
        for _ in 0..4 {
            w.tap(Key::Right)
        }
        w.wait().await;
        assert_eq!(chosen(&mut w).unwrap().shift, [-4, 0]);
        w.save(&format!("mix-42-{tag}-custom"));
        let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
        assert!(nameless.is_empty(), "{tag}: controls without a name at {nameless:?}");
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.find("Transition: Custom").is_some() && w.desk().route == list("m_road"), "{tag}: only the dialog closes");
        let custom = w.top("Transition: Custom");
        w.press(custom);
        w.wait().await;
        let auto = w.top("Auto");
        w.press(auto);
        w.wait().await;
        assert_eq!(chosen(&mut w), None, "{tag}: nothing is kept for an automatic transition");
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.find("Transition: Auto").is_some());
        w.desk().toggle_mix("spotify:playlist:m_road");
        w.wait().await;
        assert!(w.find("Transition: Auto").is_none());
    }
}
/// The whole way: a list with Mix on, the tempos, the plan, and the player that follows it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn a_mix_plays_through() {
    let mut w = Walk::new(NORMAL).await;
    let route = list("m_road");
    w.go(route.clone()).await;
    let page = w.desk().pages[&route].clone();
    let (label, uri, tracks) = page.playback().expect("a playable page");
    w.desk().toggle_mix(uri);
    let short = rustify_core::mix::Transition { bars: 2, ..Default::default() };
    w.desk().extra.mixes.get_mut(uri).unwrap().pairs.insert(format!("{} {}", tracks[0].uri, tracks[1].uri), short);
    w.desk().start(label, uri, tracks, 0);
    w.wait().await;
    let (_, songs, blend) = w.desk().mixer.sent.clone().expect("the player knows how the first song ends");
    assert_eq!(songs, [tracks[0].uri.clone(), tracks[1].uri.clone()]);
    assert!(blend.length_ms > 3_000 && blend.length_ms < 4_500, "{blend:?}");
    w.desk().player.seek_ms(blend.leave_ms - 3_000);
    let (start, mut mixed) = (Instant::now(), false);
    loop {
        w.frames(1);
        tokio::time::sleep(Duration::from_millis(10)).await;
        let a = w.desk().local.clone();
        mixed |= a.mixing;
        assert!(!a.audio_loading || !mixed, "the next song has to be there already");
        if a.now_playing.as_ref().is_some_and(|t| t.uri == tracks[1].uri) {
            assert!(mixed, "the songs were never heard together");
            let half = blend.enter_ms + (blend.length_ms as f32 * blend.speed * 0.5) as u64;
            assert!(a.position_ms.abs_diff(half) < 400, "at {} instead of {half}", a.position_ms);
            break;
        }
        assert!(start.elapsed().as_secs() < 15, "still at {} of the first song, blend {blend:?}", a.position_ms);
    }
    w.save("mix-50-playing");
    w.wait().await;
    let next = w.desk().mixer.sent.clone().expect("and how the second one does").1;
    assert_eq!(next, [tracks[1].uri.clone(), tracks[2].uri.clone()]);
    // Whoever wants to fall asleep at the end of a song gets to hear that.
    w.desk().v.sleep = Some(SleepTimer::EndOfTrack { uri: tracks[1].uri.clone() });
    w.wait().await;
    assert!(w.desk().mixer.sent.is_none());
}
/// The choice of the first start, on its own.
struct Choice(Option<Skin>);
impl App for Choice {
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        let all = ctx.screen;
        ctx.background().fill(all, 0., Color::hex(0x15131f));
        self.0 = self.0.or(skin::choose(ctx));
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn spotify_version() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Spotify);
    for (name, route) in [
        ("01-home", Route::home()),
        ("02-playlist", list("m_road")),
        ("03-album", Route::item("spotify:album:water")),
        ("04-artist", Route::item("spotify:artist:juno")),
        ("05-library", Route::library()),
        ("06-search", Route::Search("ода".into())),
        ("07-liked", Route::item(LIKED)),
        ("08-error", Route::item(BAD_OFFLINE)),
        ("10-empty", Route::item(BAD_EMPTY)),
        ("11-broken", Route::item(BAD_FIELDS)),
        ("12-show", Route::item("spotify:show:pod_city")),
        ("13-episode", Route::item("spotify:episode:pod_city0")),
        ("15-browse", Route::Search(String::new())),
        ("16-recents", Route::Recents(0)),
        ("18-listener", Route::User("spotify:user:loop".into())),
        ("20-settings", Route::Settings),
    ] {
        w.go(route).await;
        w.save(&format!("sp-{name}"));
        let mut ids = HashSet::new();
        let twice = w.host.ctx.access_nodes().iter().find(|n| !ids.insert(n.id)).map(|n| n.label.clone());
        assert!(twice.is_none(), "{name}: two widgets share the state of {twice:?}");
    }
    w.go(list("m_road")).await;
    for (name, pane) in [("22-queue", Pane::Queue), ("23-lyrics", Pane::Lyrics), ("24-details", Pane::Details), ("25-devices", Pane::Connect), ("26-output", Pane::AudioOutput)] {
        w.desk().v.pane = pane;
        w.wait().await;
        w.save(&format!("sp-{name}"));
    }
    let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
    assert!(nameless.is_empty(), "controls without a name at {nameless:?}");
    // Opening a page closes the lyrics that lie over it.
    w.desk().v.pane = Pane::Lyrics;
    w.go(Route::home()).await;
    assert!(w.desk().v.pane == Pane::None);
    // And back, with everything that belongs to the glass.
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    w.wait().await;
    assert!(w.host.ctx.theme.flat.is_none() && w.desk().look == Look::default());
    w.save("sp-29-back-to-glass");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn spotify_version_at_every_size() {
    let titles: HashSet<String> = fixture::all_tracks().into_iter().map(|t| t.title).collect();
    for (size, tag, rows) in [(SMALL, "small", 1), ((1000, 640), "medium", 2), (WIDE, "wide", 7), ((2560, 1400), "huge", 14)] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Spotify);
        w.wait().await;
        w.save(&format!("sp-30-{tag}-home"));
        w.go(list("m_rain")).await;
        w.save(&format!("sp-31-{tag}-playlist"));
        let seen = w.seen(&titles, f32::MAX);
        assert!(seen >= rows, "{tag}: {seen} tracks are in view, {rows} have to be");
        w.at(Vec2::ZERO);
        w.desk().v.pane = Pane::Details;
        w.wait().await;
        w.save(&format!("sp-32-{tag}-now-playing"));
        w.desk().v.pane = Pane::Lyrics;
        w.wait().await;
        w.save(&format!("sp-33-{tag}-lyrics"));
        w.desk().v.pane = Pane::None;
        w.go(Route::Settings).await;
        w.save(&format!("sp-34-{tag}-settings"));
        w.desk().expand_player();
        w.wait().await;
        w.save(&format!("sp-35-{tag}-stage"));
        w.tap(Key::Char('l'));
        w.wait().await;
        w.save(&format!("sp-36-{tag}-stage-lyrics"));
        let screen = w.host.ctx.screen;
        let outside: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && !screen.expand(1.).contains(n.rect.max) && n.rect.top() < screen.bottom() && n.rect.right() > screen.right() + 1.).map(|n| n.label.clone()).collect();
        assert!(outside.is_empty(), "{tag}: {outside:?} are cut off");
    }
}
#[test]
#[ignore = "needs a GPU"]
fn the_first_start_asks_for_a_version() {
    for (size, tag) in [(SMALL, "small"), (NORMAL, "normal")] {
        let mut host = Headless::new(size.0, size.1, 1.).expect("a GPU");
        host.ctx.theme.dark = true;
        host.ctx.set_accessibility(true);
        let mut app = Choice(None);
        host.settle(&mut app, 0.5);
        let image = image::RgbaImage::from_raw(size.0, size.1, host.pixels()).expect("a full frame");
        let out = PathBuf::from(std::env::var("LAB_OUT").unwrap_or("target/ui-lab/shots".into()));
        image.save(out.join(format!("sp-00-{tag}-choice.png"))).expect("a writable folder");
        let card = host.ctx.access_nodes().iter().find(|n| n.label == "Spotify").expect("a card").rect;
        assert!(host.ctx.screen.contains(card.min) && host.ctx.screen.contains(card.max), "{tag}: {card:?}");
        for e in [E::PointerMoved(card.center()), E::PointerDown, E::PointerUp] {
            host.step(&mut app, 1. / 60., &[e]);
        }
        host.step(&mut app, 1. / 60., &[]);
        assert_eq!(app.0, Some(Skin::Spotify));
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn search_answers_twice() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    w.desk().extra.local_recent = vec![recent_item_from_track(&fixture::all_tracks()[0])];
    w.click("Search");
    w.wait().await;
    assert!(w.desk().v.search_history_open);
    w.save("40-recent-searches");
    // Typing filters the library at once and searches Spotify a moment later.
    w.text("ve");
    w.frames(4);
    assert!(!w.desk().v.search_history_open, "a query replaces the recent searches");
    assert!(w.desk().found(false).is_some_and(|f| f.len() < 10), "the library filters before the search runs");
    assert_eq!(w.uri(), "spotify:playlist:m_rain");
    w.text("ra");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("vera".into()));
    w.save("41-typed");
    // Two matches in a row, without typing again.
    for name in ["Long Way Down to Water", "Vera Lund"] {
        let p = w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.left() < 320.).expect("a match in the library").rect.center();
        w.press(p);
        w.wait().await;
    }
    assert_eq!(w.uri(), "spotify:artist:vera");
    assert_eq!(w.desk().v.query, "vera");
    w.tap(Key::Escape);
    w.wait().await;
    assert_eq!(w.desk().v.query, "");
    assert_eq!(w.uri(), "spotify:artist:vera", "Esc clears the filter and leaves the page alone");
    // Ctrl+K keeps the page until something is typed, and Esc on the results returns to it.
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    assert_eq!(w.uri(), "spotify:artist:vera");
    w.text("ода");
    w.wait().await;
    w.click("Songs");
    w.wait().await;
    w.save("42-only-songs");
    assert!(w.find("Artists").is_some_and(|p| p.x > 320.), "found kinds stay in reach");
    w.click("All");
    w.key(Key::Char('k'), true, false);
    w.tap(Key::Escape);
    w.wait().await;
    assert_eq!(w.uri(), "spotify:artist:vera");
    // A pasted link opens at once.
    w.click("Search");
    w.text("https://open.spotify.com/album/oda?si=x");
    w.wait().await;
    assert_eq!(w.uri(), "spotify:album:oda");
    assert!(w.desk().v.query.is_empty() && !w.desk().v.searching);
    // The rail has no field, so the shortcut leads to the page that has one.
    let mut w = Walk::playing(SMALL).await;
    w.key(Key::Char('k'), true, false);
    w.text("ода");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("ода".into()), "the field keeps the focus while results change");
    w.save("43-small-search");
    // Esc returns to the page, and then closes other things again: the field is gone with its focus.
    w.tap(Key::Escape);
    w.wait().await;
    assert!(!matches!(w.desk().route, Route::Search(_)) && !w.desk().v.searching);
    w.tap(Key::Char('q'));
    w.wait().await;
    w.tap(Key::Escape);
    assert!(w.desk().v.pane == Pane::None, "Esc closes the queue after a search");
    // The shortcut leaves the big player, which hides the field.
    w.go(Route::Search("vera".into())).await;
    w.desk().expand_player();
    w.wait().await;
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    assert!(!w.desk().v.expanded && w.desk().v.searching);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn pointer_and_menus() {
    let mut w = Walk::playing(NORMAL).await;
    w.at(vec2(500., 164.));
    w.wait().await;
    w.save("50-hover-entry");
    w.at(vec2(600., 340.));
    w.wait().await;
    w.save("51-hover-tile");
    w.go(list("m_rain")).await;
    w.at(vec2(600., 382.));
    w.wait().await;
    w.save("52-hover-row");
    // A row under the player does not react to a pointer that is over the player.
    let bar = w.desk().v.floating[0];
    w.at(vec2(bar.left() + 300., bar.top() + 6.));
    w.wait().await;
    w.save("53-pointer-over-player");
    // The menu closes on Esc and keeps the panel open behind it.
    w.desk().v.pane = Pane::Details;
    w.wait().await;
    w.click("More controls");
    w.wait().await;
    w.save("54-player-menu");
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().v.pane == Pane::Details && w.find("Full screen").is_none());
    w.click("More controls");
    w.wait().await;
    w.click("Devices");
    w.wait().await;
    assert!(w.desk().v.pane == Pane::Connect);
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().v.pane == Pane::None);
    // Three thousand rows.
    w.go(Route::item(BAD_HUGE)).await;
    w.at(vec2(800., 500.));
    w.events(&[E::Scroll(vec2(0., -90_000.))]);
    w.wait().await;
    w.save("55-three-thousand");
    // With a menu open, a press on the player reaches the player and not the row behind it.
    let bar = w.desk().v.floating[0];
    w.right_press(vec2(800., 300.));
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Song(..))));
    w.wait().await;
    w.right_press(vec2(bar.right() - 250., bar.center().y));
    w.wait().await;
    assert!(w.desk().v.menu.is_none(), "the menu of a hidden row opened");
    // A playlist in a folder has the menu it has in the column, not the short one of a card.
    w.go(Route::Library("spotify:user:mira:folder:trips".into())).await;
    let tile = w.host.ctx.access_nodes().iter().find(|n| n.rect.left() > 320. && n.rect.height() > 150.).expect("a playlist in the folder").rect.center();
    w.right_press(tile);
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Library(_))));
    w.save("58-folder-menu");
    w.tap(Key::Escape);
    w.wait().await;
    // The big player: a press on the cover plays or pauses, and the song has its menu there.
    w.click("Expand player");
    w.wait().await;
    let art = w.host.ctx.access_nodes().iter().filter(|n| n.label == "Play" || n.label == "Pause").max_by(|a, b| a.rect.height().total_cmp(&b.rect.height())).expect("the cover").rect.center();
    let playing = w.desk().audio.is_playing();
    w.press(art);
    w.wait().await;
    assert_ne!(w.desk().audio.is_playing(), playing);
    w.press(art);
    w.wait().await;
    w.right_press(art);
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Song(..))));
    w.save("59-song-menu");
    w.tap(Key::Escape);
    w.wait().await;
    w.click("More controls");
    w.wait().await;
    w.click("Song options");
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Song(..))), "the same menu without a mouse");
    w.tap(Key::Escape);
    w.wait().await;
    w.tap(Key::Escape);
    w.wait().await;
    w.go(Route::item(BAD_HUGE)).await;
    // The library folds to covers and back, and remembers it.
    w.click("Show covers only");
    w.wait().await;
    assert!(w.desk().extra.compact && w.desk().v.rail);
    w.save("56-rail");
    w.go(Route::library()).await;
    w.save("56-rail-library");
    w.click("Library width");
    w.wait().await;
    assert!(!w.desk().extra.compact && !w.desk().v.rail);
    // The DJ button is at the top, so its panel opens downwards and stays on screen.
    for i in 0..4 {
        let p = w.desk().dj.anchor.center();
        w.press(p);
        w.frames(3);
        assert_eq!(w.desk().dj.open, i % 2 == 0, "rapid DJ press {i}");
    }
    w.desk().open_dj();
    w.wait().await;
    let b = w.desk().dj.bounds;
    assert!(b.top() >= 0. && b.bottom() <= 844. && b.left() >= 0., "{b:?}");
    w.save("57-dj");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn the_library_resizes() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    let usual = w.desk().look.side;
    w.at(w.find("Library width").expect("an edge to drag"));
    w.wait().await;
    w.save("64-library-edge");
    assert!(w.host.ctx.cursor == rust_glass::context::Cursor::ResizeHorizontal);
    w.pull(140.).await;
    assert_eq!(w.desk().extra.library_width, usual + 140., "it follows the pointer");
    w.save("65-library-wider");
    w.pull(1200.).await;
    assert_eq!(w.desk().v.floating[0].width(), 420., "and leaves the page its share");
    w.pull(-1200.).await;
    assert!(w.desk().extra.compact && w.desk().v.rail, "far to the left it folds to covers");
    w.pull(60.).await;
    assert!(w.desk().extra.compact, "a nudge is not enough to open it");
    w.pull(160.).await;
    assert!(!w.desk().extra.compact && w.desk().extra.library_width == 280.);
    // Folded there is nothing but places and covers. A press on the edge opens it as wide as it was.
    w.desk().extra.library_width = 360.;
    w.wait().await;
    w.click("Show covers only");
    w.wait().await;
    assert!(w.desk().v.rail && ["Profile and settings", "Back", "Forward"].iter().all(|n| w.find(n).is_none()));
    w.at(w.find("Library width").expect("an edge to press"));
    w.wait().await;
    w.save("66-library-folded");
    w.click("Library width");
    w.wait().await;
    assert!(!w.desk().v.rail && w.desk().extra.library_width == 360.);
    // The same without a mouse.
    w.desk().extra.library_width = 280.;
    w.wait().await;
    let edge = w.node("Library width").expect("an edge").id;
    w.host.ctx.set_focus(Some(edge));
    for (key, compact, width) in [(Key::Right, false, 300.), (Key::Left, false, 280.), (Key::Left, true, 280.), (Key::Right, false, 280.)] {
        w.tap(key);
        w.frames(2);
        assert_eq!((w.desk().extra.compact, w.desk().extra.library_width), (compact, width), "{key:?}");
    }
    // With a side panel the page still keeps its share.
    let mut w = Walk::playing((1100, 700)).await;
    w.desk().v.pane = Pane::Queue;
    w.desk().extra.library_width = 420.;
    w.wait().await;
    w.pull(200.).await;
    assert!(w.desk().v.floating[0].width() >= 420., "{:?}", w.desk().v.floating[0]);
    w.save("66-library-and-queue");
    // A small window folds it by itself. It opens there too, but that is not what a wide one remembers.
    let mut w = Walk::playing(SMALL).await;
    w.desk().extra.library_width = 450.;
    assert!(w.desk().v.rail);
    w.click("Library width");
    w.wait().await;
    assert!(!w.desk().v.rail && w.find("Profile and settings").is_some() && w.desk().v.floating[0].width() >= 420.);
    assert_eq!(w.desk().extra.library_width, 450.);
    w.save("67-small-library");
    w.tap(Key::Char('q'));
    w.wait().await;
    assert!(w.desk().v.rail && w.find("Library width").is_none(), "the queue takes the room, so there is nothing to drag");
    w.tap(Key::Char('q'));
    w.wait().await;
    w.click("Show covers only");
    w.wait().await;
    assert!(w.desk().v.rail && !w.desk().extra.compact);
    // A tile that never has room for it keeps the way to Settings and back in the rail.
    let mut w = Walk::playing((632, 900)).await;
    assert!(w.find("Library width").is_none());
    w.click("Profile and settings");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Settings);
    w.save("67-narrow-tile");
    w.click("Back");
    w.wait().await;
    assert_eq!(w.desk().route, Route::home());
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn the_library_sorts_and_searches() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    let pins = ["Liked Songs", "Your Episodes", "Дорога домой"];
    let lower = |names: &[String]| names.iter().map(|n| n.to_lowercase()).collect::<Vec<_>>();
    let recent = w.shelf();
    assert_eq!(&recent[..5], [pins[0], pins[1], pins[2], "Long Way Down to Water", "Rain on the window"], "what plays comes first, then what played last");
    w.click("Sort and view");
    w.wait().await;
    w.save("68-library-menu");
    w.click("Alphabetical");
    w.wait().await;
    let names = w.shelf();
    assert_eq!(names[..3], pins, "pins stay on top");
    assert!(lower(&names[3..]).is_sorted(), "{names:?}");
    w.click("Creator");
    w.wait().await;
    assert_eq!(&w.shelf()[3..5], ["Kitchen radio", "Новый плейлист"], "your own come first");
    w.click("Recently added");
    w.wait().await;
    assert_ne!(w.shelf(), recent);
    // The menu stays open, so views can be compared.
    for (n, view) in ["Compact list", "Compact grid", "Default grid", "Default list"].into_iter().enumerate() {
        w.click(view);
        w.wait().await;
        assert_eq!(w.shelf()[..3], pins, "{view}");
        w.save(&format!("68-library-view-{n}"));
    }
    w.click("Recents");
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.find("Alphabetical").is_none() && w.shelf() == recent);
    // Covers alone are walked with four arrows, and wrap to more in a line when there is room.
    w.desk().extra.library_view = LibraryView::CompactGrid;
    w.desk().extra.library_width = 520.;
    w.wait().await;
    w.save("69-wide-compact-grid");
    let top = w.host.ctx.access_nodes().iter().find(|n| n.label == pins[0] && n.rect.left() < 320.).expect("the first cover").id;
    w.host.ctx.set_focus(Some(top));
    for (key, at) in [(Key::Right, 1), (Key::Down, 7), (Key::Left, 6), (Key::Up, 0)] {
        w.tap(key);
        w.frames(2);
        assert_eq!(w.desk().v.shelf_row, at, "{key:?}");
    }
    w.desk().extra.library_view = LibraryView::Grid;
    w.wait().await;
    w.save("69-wide-grid");
    // The search of the library leaves the page alone, and stays while its matches are opened.
    w.desk().extra.library_view = LibraryView::List;
    w.desk().extra.library_width = 0.;
    w.wait().await;
    w.click("Search in Library");
    w.wait().await;
    w.text("vera");
    w.wait().await;
    assert_eq!(w.uri(), "spotify:playlist:m_rain", "it does not search Spotify");
    assert_eq!(w.shelf(), ["Long Way Down to Water", "Vera Lund"], "names and creators match");
    w.save("69-library-search");
    let p = w.host.ctx.access_nodes().iter().find(|n| n.label == "Vera Lund" && n.rect.right() < 320.).expect("a match").rect.center();
    w.press(p);
    w.wait().await;
    assert_eq!((w.uri().as_str(), w.shelf().len()), ("spotify:artist:vera", 2));
    // Folded there is no field, so nothing may stay filtered by it.
    w.click("Show covers only");
    w.wait().await;
    assert!(w.desk().found(false).is_some_and(|f| f.len() > 10));
    w.click("Library width");
    w.wait().await;
    // Closed and opened again it starts empty.
    w.click("Search in Library");
    w.wait().await;
    w.click("Search in Library");
    w.wait().await;
    // Playing an entry moves it to the front of Recents.
    w.tap(Key::Escape);
    w.wait().await;
    assert!(!w.desk().v.library_search && w.shelf() == recent, "Esc shows everything again");
    w.play("mikro", 0, 1_000, false).await;
    assert_eq!(w.shelf()[3], "Études for Small Rooms");
    // Spotify learns that later, so a load in between must not undo it. A like brings one, for example.
    w.desk().reload(Route::library());
    w.wait().await;
    assert_eq!(w.shelf()[3], "Études for Small Rooms");
    // What was just saved is the latest of all, before Spotify has answered.
    let new = LibraryItem { uri: "spotify:album:lime".into(), name: "LOOP 04".into(), kind: LibraryKind::Album, ..Default::default() };
    w.app.0.change(&mut w.host.ctx, crate::changes::Change::Save(new, true));
    w.events(&[]);
    assert_eq!(w.shelf()[3], "LOOP 04");
    w.wait().await;
    // Lists in folders are found, and only once.
    w.click("Search in Library");
    w.text("rain");
    w.wait().await;
    assert_eq!(w.shelf().iter().filter(|n| *n == "Rain on the window").count(), 1);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn zoom_by_keys() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    for (key, scale) in [('+', 1.1), ('=', 1.2), ('+', 1.3), ('+', 1.3)] {
        w.key(Key::Char(key), true, key == '+');
        w.frames(2);
        assert_eq!(w.host.ctx.pixels_per_point, scale);
    }
    w.wait().await;
    w.save("76-zoom-in");
    // It works while something is typed, and types nothing.
    w.key(Key::Char('0'), true, false);
    w.wait().await;
    assert_eq!(w.host.ctx.pixels_per_point, 1.);
    w.click("Search");
    for _ in 0..4 {
        w.key(Key::Char('-'), true, false);
    }
    w.frames(2);
    assert_eq!((w.host.ctx.pixels_per_point, w.desk().v.query.as_str()), (0.7, ""), "and stops at the smallest size");
    w.tap(Key::Escape);
    w.wait().await;
    w.save("77-zoom-out");
    // What an older version saved is as small as it gets, and one press leads away from it.
    w.desk().extra.zoom = -5;
    w.frames(2);
    assert_eq!(w.host.ctx.pixels_per_point, 0.7);
    w.key(Key::Char('+'), true, true);
    w.frames(2);
    assert_eq!(w.host.ctx.pixels_per_point, 0.8);
    // Another step would leave less than the smallest window.
    let mut w = Walk::playing((900, 640)).await;
    for scale in [1.1, 1.1] {
        w.key(Key::Char('+'), true, true);
        w.frames(2);
        assert_eq!(w.host.ctx.pixels_per_point, scale);
    }
    assert!(w.host.ctx.screen.width() >= MIN_SIZE.0 && w.host.ctx.screen.height() >= MIN_SIZE.1);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn keyboard_alone() {
    let mut w = Walk::playing(NORMAL).await;
    // Back and Forward are off, so: avatar, search, three places, four buttons, six kinds, list.
    for _ in 0..16 {
        w.tap(Key::Tab);
    }
    for _ in 0..16 {
        w.tap(Key::Down);
        w.frames(2);
    }
    w.wait().await;
    w.save("60-list-by-key");
    w.tap(Key::Enter);
    w.wait().await;
    assert!(w.uri().starts_with("spotify:"), "Enter opens the entry");
    for _ in 0..6 {
        w.tap(Key::Tab);
    }
    w.wait().await;
    w.save("61-tab-in-page");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn a_song_in_the_history_pauses() {
    let mut w = Walk::new(NORMAL).await;
    w.play("water", 1, 74_000, false).await;
    w.go(Route::Recents(0)).await;
    w.save("62-recents-playing");
    // The song is there three times. The pointer wakes only the one below it.
    let song = |w: &Walk, n: usize| w.host.ctx.access_nodes().iter().filter(|n| n.label == "Long Way Down to Water" && n.rect.left() > 320. && n.rect.height() > 50.).nth(n).expect("the song and its album").rect;
    let last = song(&w, 0);
    w.at(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    w.save("63-recents-hover");
    let list = w.desk().audio.context_uri.clone();
    w.press(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    let audio = w.desk().audio.clone();
    assert!(audio.paused && audio.context_uri == list, "the button says Pause");
    w.press(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    assert!(w.desk().audio.is_playing() && w.desk().audio.context_uri == list && w.desk().audio.position_ms > 70_000);
}
/// Fast and out-of-order input. Nothing here waits for motion or loading to finish.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn impatient() {
    let mut w = Walk::new(NORMAL).await;
    w.play("water", 0, 1_000, false).await;
    for n in 0..6 {
        w.click("Next");
        if n == 3 {
            w.frames(5);
            w.save("70-cover-turns");
        }
    }
    w.wait().await;
    assert_eq!(w.desk().audio.now_playing.as_ref().map(|t| t.uri.as_str()), Some("spotify:track:water6"), "six presses, six songs");
    // Panels, faster than they open.
    for key in ['q', 'l', 'q', 'q', 'l', 'l', 'q'] {
        w.tap(Key::Char(key));
    }
    assert!(w.desk().v.pane == Pane::Queue, "the last key wins");
    w.wait().await;
    w.tap(Key::Escape);
    assert!(w.desk().v.pane == Pane::None);
    // Pages, before the previous one has loaded.
    for r in ["spotify:album:oda", "spotify:artist:teo", "spotify:playlist:m_gym"] {
        w.desk().go(Route::item(r));
        w.frames(1);
    }
    w.desk().history_back();
    w.frames(1);
    w.desk().history_back();
    w.desk().history_forward();
    w.wait().await;
    assert_eq!(w.uri(), "spotify:artist:teo");
    // The cover flies from the card to the head, there and back, also when interrupted.
    w.go(Route::home()).await;
    w.click("Daily Mix 3");
    w.frames(6);
    w.save("71-cover-flies");
    w.desk().history_back();
    w.frames(4);
    w.save("72-cover-returns");
    w.desk().history_forward();
    w.wait().await;
    w.save("73-cover-landed");
    assert!(w.desk().v.cover_morph.is_none(), "the flight ends");
    // An artist is square in the top grid and a circle on the page.
    w.go(Route::home()).await;
    let tile = w.host.ctx.access_nodes().iter().find(|n| n.label == "Juno Vale" && n.rect.left() > 320.).expect("an artist in the grid").rect.center();
    w.press(tile);
    w.frames(5);
    w.save("75-artist-flies");
    w.wait().await;
    // A query typed letter by letter, replaced and submitted before any answer.
    w.key(Key::Char('k'), true, false);
    for s in ["н", "о", "ч", "ь"] {
        w.text(s);
    }
    w.key(Key::Char('a'), true, false);
    w.text("glass");
    w.tap(Key::Enter);
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("glass".into()));
    // The big player in and out.
    for _ in 0..3 {
        w.tap(Key::F11);
        w.frames(4);
    }
    for _ in 0..3 {
        w.tap(Key::Escape);
    }
    w.wait().await;
    assert!(!w.desk().v.expanded);
    w.save("74-after-all");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn tuner_changes_the_layout_while_it_runs() {
    let mut w = Walk::playing(NORMAL).await;
    assert!(w.find("Glass blur").is_none(), "closed until asked for");
    w.key(Key::Char('t'), true, true);
    w.wait().await;
    w.save("80-tuner");
    let row = w.find("Row height").expect("a named slider");
    w.at(row);
    w.events(&[E::PointerDown]);
    w.at(row + vec2(60., 0.));
    w.events(&[E::PointerUp]);
    w.wait().await;
    assert!(w.desk().look.row > Look::default().row);
    w.click("Reset");
    w.frames(2);
    assert_eq!(w.desk().look, Look::default());
    // The far ends of the sliders still give a usable window.
    w.key(Key::Char('t'), true, true);
    w.desk().look = Look { side: 240., gap: 28., row: 64., card: 260., radius: 40., ..Default::default() };
    w.go(list("m_rain")).await;
    w.save("81-loose");
    w.desk().look = Look { side: 420., gap: 4., row: 38., card: 120., radius: 8., ..Default::default() };
    w.go(Route::home()).await;
    w.save("82-tight");
}
/// What people see on Full HD, QHD and 4K without scaling, in a full screen window.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn every_monitor() {
    for (size, tag) in [((1920, 1080), "full-hd"), ((2560, 1440), "qhd"), ((3840, 2160), "4k")] {
        let mut w = Walk::scaled(size, USUAL * display_scale(size.1 as f32)).await;
        w.play("water", 1, 74_000, true).await;
        w.go(Route::home()).await;
        w.save(&format!("78-{tag}-home"));
        w.go(list("m_road")).await;
        w.save(&format!("78-{tag}-playlist"));
    }
}
/// Plays noise and a few tones under the cover of an album: the songs of the fixture are silent,
/// and nothing but sound moves the bars.
async fn play_sound(w: &mut Walk, album: &str) {
    let uri = "spotify:local:sound";
    let path = local_files::registry_path().with_file_name("sound.wav");
    let (rate, len) = (44_100u32, 44_100 * 300u32);
    let mut wav = Vec::with_capacity(len as usize * 2 + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend((len * 2 + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend([rate, rate * 2].map(u32::to_le_bytes).concat());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend((len * 2).to_le_bytes());
    let (mut seed, mut low) = (1u32, 0f32);
    for n in 0..len {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = seed as f32 / u32::MAX as f32 - 0.5;
        low = low * 0.985 + noise * 0.05;
        let t = n as f64 / rate as f64;
        let tones: f64 = [(55., 0.2), (110., 0.12), (330., 0.05), (880., 0.03), (2_640., 0.012)].map(|(hz, k)| k * (t * hz * std::f64::consts::TAU).sin()).iter().sum();
        wav.extend((((low + noise * 0.03 + tones as f32) * 24_000.) as i16).to_le_bytes());
    }
    std::fs::write(&path, wav).expect("a profile to write to");
    let r = Route::item(&format!("spotify:album:{album}"));
    w.desk().ensure(&r);
    w.wait().await;
    let page = w.desk().pages[&r].clone();
    let mut track = page.playback().expect("a playable page").2[1].clone();
    (track.uri, track.duration_ms) = (uri.into(), len as u64 * 1000 / rate as u64);
    let file = local_files::LocalFile { uri: uri.into(), path, title: track.title.clone(), artist: String::new(), album: String::new(), duration_ms: track.duration_ms };
    local_files::save_registry(&[file]).expect("a profile to write to");
    w.desk().start("Sound", uri, &[track], 0);
    w.wait().await;
    assert!(w.desk().audio.is_playing(), "{:?}", w.desk().audio.error);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn player_bar_columns() {
    struct Bar(Desk, ImageId, f32);
    impl App for Bar {
        fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
            background(ctx, self.1, 0x8056fa);
            let a = rect(8., 8., self.2, if self.2 < 560. { 96. } else { 76. });
            Panel::new("bar", a).padding(0.).show(ctx, |ui| self.0.player_bar(ui, a, self.2 < 560.));
        }
    }
    let Walk { mut host, app: Demo(desk, glow, _), out, .. } = Walk::new((1060, 540)).await;
    let mut bar = Bar(desk, glow, 0.);
    for (case, title, second) in [
        ("artists", "8 миля", "VILLIAN"),
        ("long", "8 миля — a very long title with a featured artist and a remix", "The very long second artist name"),
    ] {
        Arc::make_mut(&mut bar.0.audio).now_playing = Some(Track {
            uri: "spotify:track:fixture".into(), title: title.into(), explicit: true,
            artist_names: "E madk1d".into(),
            artists: ["E madk1d", second].into_iter().map(|name| ArtistRef {
                name: name.into(), uri: format!("spotify:artist:{name}"),
            }).collect(),
            ..Default::default()
        });
        for width in [340, 400, 559, 560, 620, 859, 860, 1040] {
            bar.2 = width as f32;
            host.step(&mut bar, 0.05, &[]);
            let find = |s: &str| host.ctx.access_nodes().iter().find(|n| n.label == s).map(|n| n.rect);
            let heart = find("Add to Liked Songs");
            if width == 340 {
                assert!(heart.is_none());
                continue;
            }
            let heart = heart.expect("heart");
            assert!(heart.right() < find(if width < 560 { "Previous" } else { "Shuffle" }).unwrap().left());
            for label in [title, "E madk1d", second] {
                if let Some(column) = find(label) {
                    assert!(column.right() + 7. <= heart.left(), "{width}: {label}");
                }
            }
            if width == 1040 && case == "artists" {
                assert!((heart.left() - find(second).unwrap().right() - 8.).abs() < 1.);
            }
            let image = image::RgbaImage::from_raw(1060, 540, host.pixels()).unwrap();
            image::imageops::crop_imm(&image, 0, 0, width + 16, 112).to_image()
                .save(out.join(format!("bar-{case}-{width}.png"))).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn equalizer() {
    let band = |w: &Walk, hz: u32| w.node(&format!("{hz} Hz equalizer")).expect("a band").rect;
    let mut w = Walk::new(NORMAL).await;
    play_sound(&mut w, "water").await;
    w.go(Route::Settings).await;
    w.at(vec2(780., 300.));
    w.events(&[E::Scroll(vec2(0., -370.))]);
    w.wait().await;
    let rest = vec2(330., 40.);
    w.at(rest);
    w.wait().await;
    w.save("90-equalizer-off");
    assert!(w.desk().v.eq.levels.iter().any(|v| *v > 0.3), "the bars move at volume 0");
    w.click("Equalizer");
    w.click("Flat");
    w.wait().await;
    w.click("Bass Booster");
    w.at(rest);
    w.wait().await;
    assert!(w.desk().extra.eq_enabled && w.desk().extra.eq_gains[0] > 0.);
    w.save("91-equalizer-basic");
    // One band by hand: drag, arrows, double click, undo.
    let a = band(&w, 1000);
    w.at(a.center());
    w.wait().await;
    w.save("92-equalizer-hover");
    w.events(&[E::PointerDown]);
    w.at(vec2(a.center().x, a.top() + 30.));
    w.wait().await;
    w.save("93-equalizer-drag");
    w.events(&[E::PointerUp]);
    let gain = w.desk().extra.eq_gains[3];
    assert!(gain > 3., "{gain}");
    let id = w.node("1000 Hz equalizer").expect("a band").id;
    w.host.ctx.set_focus(Some(id));
    w.tap(Key::Down);
    assert_eq!(w.desk().extra.eq_gains[3], gain - 0.5);
    w.wait().await;
    w.press(a.center() + vec2(0., 30.));
    w.press(a.center() + vec2(0., 30.));
    w.frames(2);
    assert_eq!(w.desk().extra.eq_gains[3], 0., "a double click resets");
    w.click("Undo");
    w.frames(2);
    assert_ne!(w.desk().extra.eq_gains[3], 0.);
    // Pro, with the preamp by hand and a name.
    w.click("Pro");
    w.wait().await;
    for (hz, dy) in [(30, -50.), (95, 24.), (250, -14.), (630, 40.), (4800, -36.), (8000, 60.)] {
        let p = band(&w, hz).center() + vec2(0., dy);
        w.press(p);
        w.frames(2);
    }
    w.click("Auto preamp");
    w.at(rest);
    w.wait().await;
    w.save("94-equalizer-pro");
    w.click("Equalizer");
    w.wait().await;
    w.save("94-equalizer-pro-off");
    w.click("Equalizer");
    w.click("Save as preset");
    w.wait().await;
    w.click("Preset name");
    w.text("Kitchen");
    w.wait().await;
    w.save("95-equalizer-naming");
    w.tap(Key::Enter);
    w.wait().await;
    assert_eq!(w.desk().extra.eq_name.as_deref(), Some("Kitchen"));
    // The response, by pointer and by key.
    w.click("Response");
    w.wait().await;
    let line = w.node("Frequency response").expect("the response").clone();
    w.at(line.rect.center() + vec2(-40., 0.));
    w.wait().await;
    w.save("96-equalizer-response");
    w.click("Equalizer");
    w.wait().await;
    w.save("96-equalizer-response-off");
    w.click("Equalizer");
    w.at(rest);
    w.click("Edit bands");
    w.frames(2);
    w.click("Response");
    w.frames(2);
    w.tap(Key::Tab);
    let mut presses = 0;
    while !w.host.ctx.shows_focus(line.id) {
        w.tap(Key::Tab);
        w.frames(1);
        presses += 1;
        assert!(presses < 80, "Tab never gets to the response");
    }
    w.wait().await;
    let before = w.node("Frequency response").and_then(|n| n.value.clone());
    w.tap(Key::Left);
    w.frames(2);
    assert_ne!(w.node("Frequency response").and_then(|n| n.value.clone()), before);
    w.save("97-equalizer-response-by-key");
    // Paused, the bars rest.
    w.click("Edit bands");
    w.desk().player.send(PlayerCommand::SetPaused(true));
    w.at(rest);
    w.wait().await;
    w.save("98-equalizer-paused");
    // The hardest backdrop there is.
    play_sound(&mut w, "harbor").await;
    w.save("99-equalizer-light-cover");
}
/// The smallest window, and the narrowest card with everything it can hold.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn equalizer_in_small_windows() {
    let mut w = Walk::new(SMALL).await;
    play_sound(&mut w, "harbor").await;
    let extra = &mut w.desk().extra;
    (extra.eq_enabled, extra.eq_preamp, extra.eq_gains) = (true, Some(-3.5), [4.5, -2.5, 0., 1.5, -6., 6.]);
    (extra.eq_preset, extra.eq_effect) = (EQ_CUSTOM, 2);
    w.go(Route::Settings).await;
    w.at(vec2(400., 200.));
    w.events(&[E::Scroll(vec2(0., -390.))]);
    w.at(Vec2::ZERO);
    w.wait().await;
    w.save("9a-equalizer-small");
    for (width, tag) in [(856, "narrow"), (760, "narrowest")] {
        let mut w = Walk::new((width, 900)).await;
        play_sound(&mut w, "harbor").await;
        let extra = &mut w.desk().extra;
        (extra.eq_enabled, extra.eq_pro, extra.eq_preamp, extra.eq_gains) = (true, true, Some(-3.5), [4.5, -2.5, 0., 1.5, -5.5, 6.]);
        (extra.eq_detail, extra.eq_preset, extra.eq_effect) = ([-1.5, 3.5, -4.5, 2.5, -3.5, 5.5], EQ_CUSTOM, 2);
        w.desk().v.pane = Pane::Queue;
        w.go(Route::Settings).await;
        w.at(vec2(300., 300.));
        w.events(&[E::Scroll(vec2(0., -390.))]);
        w.at(Vec2::ZERO);
        w.wait().await;
        w.click("Save as preset");
        w.frames(2);
        w.click("Preset name");
        w.text("A name of 24 letters, ok");
        w.tap(Key::Enter);
        w.wait().await;
        w.save(&format!("9b-equalizer-{tag}"));
        w.click("Response");
        w.at(vec2(300., 300.));
        w.wait().await;
        w.save(&format!("9c-equalizer-{tag}-response"));
        w.click("Edit bands");
        // Another device plays: there are no samples to show, so there is a way to get them.
        w.desk().player.send(PlayerCommand::SetPaused(true));
        w.wait().await;
        w.desk().extra.no_connect = false;
        let device = crate::connect::DeviceView { id: "tv".into(), name: "Living room".into(), is_active: true, ..Default::default() };
        let cluster = crate::connect::ClusterView { active_device_id: "tv".into(), devices: vec![device], ..Default::default() };
        w.desk().v.connect = crate::connect::ConnectState { enabled: true, connected: true, cluster: Some(cluster), ..Default::default() };
        w.wait().await;
        w.save(&format!("9d-equalizer-{tag}-remote"));
        w.click("Play on Koldify to see the spectrum");
        assert!(w.desk().v.pane == Pane::Connect);
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn zoom_in_settings() {
    let scale = |w: &Walk| w.host.ctx.pixels_per_point;
    let mut w = Walk::playing(NORMAL).await;
    w.go(Route::Settings).await;
    w.scroll_to("100%", 420.).await;
    for (label, expected) in [("120%", 1.2), ("70%", 0.7), ("Spacious zoom", 1.3), ("Dense zoom", 0.7), ("Default zoom", 1.), ("90%", 0.9)] {
        w.scroll_to("100%", 300.).await;
        w.click(label);
        w.wait().await;
        assert_eq!(scale(&w), expected, "{label}");
    }
    w.click("Reset zoom level");
    w.wait().await;
    assert_eq!((scale(&w), w.desk().extra.zoom), (1., 0));
    // One Tab stop, and the arrows move on from there. The focus follows the choice.
    let stop = |w: &Walk, label: &str| w.host.ctx.access_nodes().iter().find(|n| n.label == label).expect("a stop").id;
    let id = stop(&w, "100%");
    w.host.ctx.set_focus(Some(id));
    for (key, expected) in [(Key::Right, 1.1), (Key::Right, 1.2), (Key::Left, 1.1), (Key::Left, 1.), (Key::Left, 0.9)] {
        w.tap(key);
        w.frames(3);
        assert_eq!(scale(&w), expected, "{key:?}");
    }
    w.tap(Key::Tab);
    w.key(Key::Tab, false, true);
    w.wait().await;
    let id = stop(&w, "90%");
    assert!(w.host.ctx.shows_focus(id), "Tab returns to the chosen stop");
    w.save("78-zoom-focus");
    // A step the window has no room for changes nothing and says why.
    let mut w = Walk::playing(SMALL).await;
    w.go(Route::Settings).await;
    w.scroll_to("100%", 300.).await;
    w.click("130%");
    w.frames(20);
    assert_eq!((scale(&w), w.desk().extra.zoom), (1., 0));
    w.save("79-zoom-no-room");
    // The same when the window became too small after the choice.
    let mut w = Walk::playing(SMALL).await;
    w.app.2 = 1.;
    w.desk().extra.zoom = 3;
    w.go(Route::Settings).await;
    w.scroll_to("100%", 300.).await;
    w.click("120%");
    w.frames(20);
    assert_eq!((scale(&w), w.desk().extra.zoom), (1., 2));
    w.save("79-zoom-shrunk-window");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn settings_at_every_size() {
    const CLOSE: &str = "Close button should minimize the Koldify window";
    for (size, tag) in [(SMALL, "small"), (NORMAL, "normal"), (WIDE, "wide"), ((2560, 1400), "huge")] {
        let mut w = Walk::playing(size).await;
        w.go(Route::Settings).await;
        w.save(&format!("90-{tag}-settings"));
        for (pane, zoom, also) in [(Pane::None, 0, ""), (Pane::Queue, 0, "-queue"), (Pane::None, 3, "-130")] {
            // The smallest window has no room to zoom in.
            if size == SMALL && zoom > 0 {
                continue;
            }
            w.desk().v.pane = pane;
            w.desk().extra.zoom = zoom;
            w.wait().await;
            w.scroll_to("100%", 260.).await;
            let (a, bar) = (w.node("100%").expect("the usual size").rect, w.desk().v.floating[0]);
            assert!((a.center().x - bar.center().x).abs() <= 1., "{tag}{also}: the settings are not in the middle of the page");
            assert!(a.width() >= 30. && a.height() >= 30.);
            let first = w.node("Dense zoom").expect("a picture").rect;
            assert!(first.left() >= bar.left(), "{tag}{also}: the pictures leave the page");
            w.save(&format!("91-{tag}{also}-zoom"));
            w.scroll_to(CLOSE, 200.).await;
            w.save(&format!("92-{tag}{also}-window"));
        }
    }
    let mut w = Walk::playing(NORMAL).await;
    w.go(Route::Settings).await;
    w.scroll_to(CLOSE, 300.).await;
    let before = w.desk().extra.close_behavior;
    w.click(CLOSE);
    w.wait().await;
    assert_ne!(w.desk().extra.close_behavior, before);
    w.save("93-window-switched");
    w.scroll_to("Check for updates", 500.).await;
    w.save("94-shortcuts");
}
/// Never applies what it enters: that would write to the profile.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn proxy_in_settings() {
    const APPLY: &str = "Apply and reconnect";
    for (size, tag) in [(SMALL, "small"), (NORMAL, "normal")] {
        let mut w = Walk::playing(size).await;
        w.go(Route::Settings).await;
        w.scroll_to("Auto", 160.).await;
        w.save(&format!("97-{tag}-proxy-auto"));
        w.click("Auto");
        w.wait().await;
        w.save(&format!("97-{tag}-proxy-types"));
        w.click("SOCKS5");
        w.wait().await;
        w.save(&format!("97-{tag}-proxy-empty"));
        assert!(w.find(APPLY).is_none(), "there is no address yet");
        let volume = w.desk().audio.volume;
        w.click("Host");
        w.tap(Key::Char('m'));
        w.text("m.example.com");
        w.wait().await;
        assert_eq!(w.desk().audio.volume, volume, "M is a letter here");
        for (label, text) in [("Port", "1080"), ("Username", "listener"), ("Password", "secret")] {
            w.click(label);
            w.text(text);
            w.wait().await;
        }
        assert_eq!(w.node("Host").and_then(|n| n.value.clone()).as_deref(), Some("m.example.com"));
        assert!(w.find(APPLY).is_some());
        w.save(&format!("97-{tag}-proxy-filled"));
        // SOCKS4 has no login. What was typed there comes back with SOCKS5.
        w.click("SOCKS5");
        w.wait().await;
        w.click("SOCKS4");
        w.wait().await;
        assert!(w.find("Username").is_none());
        w.save(&format!("97-{tag}-proxy-socks4"));
        w.click("SOCKS4");
        w.wait().await;
        w.click("SOCKS5");
        w.wait().await;
        assert_eq!(w.node("Username").and_then(|n| n.value.clone()).as_deref(), Some("listener"));
        assert!(!w.desk().v.reconnect);
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn playback_shortcuts() {
    let mut w = Walk::playing(NORMAL).await;
    let near = |w: &mut Walk, ms: u64| {
        let at = w.desk().audio.position_ms;
        assert!(at.abs_diff(ms) < 200, "{at} instead of {ms}")
    };
    let start = w.desk().audio.position_ms;
    // Faster than the player reports where it is.
    for _ in 0..3 {
        w.key(Key::Right, false, true);
    }
    w.wait().await;
    near(&mut w, start + 15_000);
    w.key(Key::Left, false, true);
    w.wait().await;
    near(&mut w, start + 10_000);
    // A seek by other means in between counts.
    w.key(Key::Right, false, true);
    let line = w.node("Seek").expect("the seek line").rect;
    w.press(vec2(line.center().x, line.center().y));
    w.frames(4);
    tokio::time::sleep(Duration::from_millis(80)).await;
    w.frames(2);
    let middle = w.desk().audio.position_ms;
    w.key(Key::Right, false, true);
    w.wait().await;
    near(&mut w, middle + 5000);
    // In the big player and in full screen, and never out of the song.
    w.desk().expand_player();
    w.wait().await;
    let song = w.desk().audio.now_playing.clone().map(|t| t.uri);
    for _ in 0..60 {
        w.key(Key::Right, false, true);
    }
    w.wait().await;
    let end = w.desk().audio.duration_ms;
    near(&mut w, end - 1000);
    w.tap(Key::F11);
    w.wait().await;
    for _ in 0..60 {
        w.key(Key::Left, false, true);
    }
    w.wait().await;
    near(&mut w, 0);
    assert_eq!(w.desk().audio.now_playing.clone().map(|t| t.uri), song);
    w.key(Key::Char('s'), true, false);
    w.wait().await;
    assert!(w.desk().audio.shuffle, "Ctrl S in full screen");
    w.tap(Key::Escape);
    w.tap(Key::Escape);
    w.wait().await;
    for mode in [RepeatMode::Context, RepeatMode::Track, RepeatMode::Off] {
        w.key(Key::Char('r'), true, false);
        w.wait().await;
        assert_eq!(w.desk().audio.repeat, mode);
    }
    // A text field keeps its keys.
    w.click("Search");
    w.text("ve");
    w.frames(3);
    let at = w.desk().audio.position_ms;
    w.key(Key::Char('s'), true, false);
    w.key(Key::Char('r'), true, false);
    w.key(Key::Left, false, true);
    w.key(Key::Right, false, true);
    w.wait().await;
    let audio = w.desk().audio.clone();
    assert!(audio.shuffle && audio.repeat == RepeatMode::Off && audio.position_ms == at);
    assert_eq!(w.desk().v.query, "ve");
    w.tap(Key::Escape);
    w.wait().await;
    // A focused slider keeps its plain arrows.
    let volume = w.node("Volume").expect("the volume").id;
    w.host.ctx.set_focus(Some(volume));
    w.tap(Key::Right);
    w.wait().await;
    assert!(w.desk().audio.volume > 0. && w.desk().audio.position_ms == at);
    w.desk().player.set_volume(0.);
    // Back and Forward have no button while the library is folded.
    let page = w.desk().route.clone();
    w.go(list("m_rain")).await;
    for (key, route) in [(Key::Left, page), (Key::Right, list("m_rain"))] {
        w.events(&[E::Modifiers(Modifiers { alt: true, ..Default::default() }), E::Key(key)]);
        w.events(&[E::Modifiers(Modifiers::default())]);
        w.wait().await;
        assert_eq!(w.desk().route, route, "{key:?}");
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn covers_and_debug_info_in_settings() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(Route::Settings).await;
    w.scroll_to("Blurred artwork", 200.).await;
    for quality in [ArtworkQuality::Low, ArtworkQuality::Highest, ArtworkQuality::Default] {
        w.click(quality.label());
        w.wait().await;
        assert_eq!(w.desk().extra.artwork, quality);
        assert!(w.desk().art.idle(), "covers have arrived again");
        w.save(&format!("95-covers-{}", quality.label().to_lowercase()));
    }
    w.scroll_to("Copy debug info", 420.).await;
    w.host.ctx.host_commands.clear();
    w.click("Copy debug info");
    w.frames(12);
    w.save("96-debug-info");
    let copied: Vec<_> = w.host.ctx.host_commands.iter().filter_map(|c| if let rust_glass::context::HostCommand::Copy(s) = c { Some(s.clone()) } else { None }).collect();
    let [text] = &copied[..] else { panic!("copied {} times", copied.len()) };
    assert!(text.starts_with(&format!("**Koldify** {}", debug_info::build())) && text.contains("- RAM: ") && !text.contains("Mira"), "{text}");
}
