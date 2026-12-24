//! Mix: songs of a playlist go over into each other in time. What the listener chooses is kept on
//! this computer, by playlist and pair of songs; tempo, key and beats come from Spotify.
use super::*;
use rustify_core::mix::{plan, Grid, Song, Tempo, Transition, PRESETS};
use rustify_player::{Blend, EqBlend, FilterBlend, VolumeBlend};

/// Height a transition takes under its song.
pub const GAP: f32 = 36.;
/// Beats and waveforms are only needed around what plays and what is edited.
const MAX_GRIDS: usize = 8;
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Mix {
    pub on: bool,
    /// Transitions somebody chose, by [`pair`]. All others are automatic.
    pub pairs: HashMap<String, Transition>,
}
fn pair(a: &str, b: &str) -> String {
    format!("{a} {b}")
}
pub enum Loaded {
    Tempos(Option<HashMap<String, Tempo>>),
    Grid(String, Option<Grid>),
}
struct Editor {
    list: String,
    songs: [Track; 2],
    opened: f64,
    closing: Option<f64>,
}
pub struct Mixer {
    tempos: HashMap<String, Tempo>,
    /// What tempos were asked for, by list and length.
    asked: HashSet<(String, usize)>,
    grids: HashMap<String, Option<Arc<Grid>>>,
    retry: Option<Instant>,
    /// Context, both songs and the transition the player knows about.
    pub sent: Option<(String, [String; 2], Blend)>,
    editor: Option<Editor>,
    /// Wakes the app while there is something to plan, see [`App::woken`].
    ticking: Option<tokio::task::JoinHandle<()>>,
    /// A channel of its own, because a minimized window reads no other events.
    tx: mpsc::Sender<Loaded>,
    rx: mpsc::Receiver<Loaded>,
}
impl Default for Mixer {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tempos: HashMap::new(), asked: HashSet::new(), grids: HashMap::new(), retry: None, sent: None, editor: None, ticking: None, tx, rx }
    }
}
impl Drop for Mixer {
    fn drop(&mut self) {
        if let Some(t) = self.ticking.take() {
            t.abort()
        }
    }
}
/// Loudness of the song that leaves (0) or comes (1) when `u` of the transition is over.
fn gain(which: usize, volume: VolumeBlend, u: f32) -> f32 {
    let u = if which == 0 { 1. - u } else { u }.clamp(0., 1.);
    match volume {
        VolumeBlend::Smooth => (u * std::f32::consts::FRAC_PI_2).sin(),
        VolumeBlend::Linear => u,
        VolumeBlend::Overlap => (u * 3.).min(1.),
        VolumeBlend::Cut => (u >= 0.5) as u8 as f32,
    }
}
fn preset(t: Option<&Transition>) -> &'static str {
    let Some(t) = t else { return "Auto" };
    PRESETS.iter().find(|p| (p.1, p.2, p.3) == (t.volume, t.eq, t.filter) && t.shift == [0; 2]).map_or("Custom", |p| p.0)
}
/// The key of a song on the Camelot wheel, in the color of its place there.
pub fn key_chip(ui: &mut Ui, a: Rect, t: &Tempo) {
    if t.key.is_empty() {
        return;
    }
    let place = t.key.trim_end_matches(['A', 'B']).parse::<f32>().unwrap_or(0.);
    let color = t.color.map_or_else(|| Color::from_hsv(place / 12., 0.45, 1.), Color::hex);
    let b = sub(a, 0., (a.height() - 17.) * 0.5, ui.ctx.measure(&t.key, 11., Weight::Bold).x + 10., 17.);
    ui.painter().fill(b, 4., color);
    let l = ui.layout_text(&t.key, &TextStyle::new(11.).weight(Weight::Bold));
    ui.painter().text(b.center() - l.size * 0.5, &l, Color::BLACK)
}

impl Desk {
    pub fn mixes(&self, list: &str) -> bool {
        self.extra.mixes.get(list).is_some_and(|m| m.on)
    }
    pub fn toggle_mix(&mut self, list: &str) {
        self.extra.mixes.entry(list.into()).or_default().on ^= true;
        self.save()
    }
    pub fn tempo(&self, uri: &str) -> Option<&Tempo> {
        self.mixer.tempos.get(uri)
    }
    fn chosen(&self, list: &str, a: &str, b: &str) -> Option<&Transition> {
        self.extra.mixes.get(list)?.pairs.get(&pair(a, b))
    }
    /// Asks once for the tempos of the `len` songs of `list`, and again some time after a failure.
    pub fn want_tempos<'a>(&mut self, list: &str, len: usize, uris: impl Iterator<Item = &'a str>) {
        let m = &mut self.mixer;
        if m.asked.iter().any(|(l, n)| l == list && *n == len) || m.retry.is_some_and(|at| at.elapsed() < RETRY) {
            return;
        }
        m.asked.insert((list.into(), len));
        let missing: HashSet<&str> = uris.filter(|u| u.starts_with("spotify:track:") && !m.tempos.contains_key(*u)).collect();
        if !missing.is_empty() {
            self.jobs.tempos(missing.into_iter().map(String::from).collect(), m.tx.clone())
        }
    }
    fn grid(&mut self, uri: &str) -> Option<Arc<Grid>> {
        if let Some(grid) = self.mixer.grids.get(uri) {
            return grid.clone();
        }
        if !uri.starts_with("spotify:track:") || self.mixer.retry.is_some_and(|at| at.elapsed() < RETRY) {
            return None;
        }
        let m = &mut self.mixer;
        if m.grids.len() >= MAX_GRIDS {
            let (sent, editor) = (&m.sent, &m.editor);
            m.grids.retain(|u, _| sent.as_ref().is_some_and(|s| s.1.contains(u)) || editor.as_ref().is_some_and(|e| e.songs.iter().any(|t| t.uri == *u)))
        }
        m.grids.insert(uri.into(), None);
        self.jobs.grid(uri.into(), m.tx.clone());
        None
    }
    fn blend(&mut self, list: &str, [a, b]: [&Track; 2]) -> Option<Blend> {
        let chosen = self.chosen(list, &a.uri, &b.uri).copied();
        self.planned([a, b], chosen.as_ref())
    }
    fn planned(&mut self, [a, b]: [&Track; 2], chosen: Option<&Transition>) -> Option<Blend> {
        let grids = [a, b].map(|t| self.grid(&t.uri));
        let song = |t: &Track, n: usize| Song {
            duration_ms: t.duration_ms,
            bpm: self.tempo(&t.uri).map_or(0., |t| t.bpm),
            grid: grids[n].as_deref().filter(|g| !g.beats.is_empty()),
        };
        plan(&song(a, 0), &song(b, 1), chosen)
    }
    /// Tells the player how the current song goes over into the next. Also runs while the window
    /// is minimized.
    pub fn mix_tick(&mut self) {
        while let Ok(loaded) = self.mixer.rx.try_recv() {
            let m = &mut self.mixer;
            match loaded {
                Loaded::Tempos(Some(all)) => m.tempos.extend(all),
                Loaded::Tempos(None) => {
                    m.asked.clear();
                    m.retry = Some(Instant::now())
                }
                Loaded::Grid(uri, Some(grid)) => {
                    m.grids.insert(uri, Some(Arc::new(grid)));
                }
                Loaded::Grid(uri, None) => {
                    m.grids.remove(&uri);
                    m.retry = Some(Instant::now())
                }
            }
        }
        let audio = self.local.clone();
        // The timer waits for the end of a song, which a mixed one never reaches.
        let whole = matches!(self.v.sleep, Some(SleepTimer::EndOfTrack { .. }));
        let next = audio.upcoming.iter().map(|i| &i.track).find(|t| t.is_playable());
        let next = audio.now_playing.as_ref().zip(next).filter(|_| !whole).filter(|(a, b)| self.mixes(&audio.context_uri) && a.narration.is_none() && b.narration.is_none());
        let context = &audio.context_uri;
        let blend = next.and_then(|(a, b)| {
            if self.tempo(&a.uri).is_none() || self.tempo(&b.uri).is_none() {
                let ahead = audio.upcoming.iter().map(|i| i.track.uri.as_str());
                self.want_tempos(&a.uri, audio.upcoming.len(), ahead.chain([a.uri.as_str()]))
            }
            Some(([a.uri.clone(), b.uri.clone()], self.blend(context, [a, b])?))
        });
        let known = self.mixer.sent.as_ref().map(|s| (&s.0, &s.1, &s.2));
        if known == blend.as_ref().map(|(songs, blend)| (context, songs, blend)) {
            return;
        }
        let blends = blend.iter().map(|([a, b], blend)| ((a.clone(), b.clone()), *blend)).collect();
        self.player.send(PlayerCommand::SetMix { context_uri: context.clone(), blends });
        self.mixer.sent = blend.map(|(songs, blend)| (context.clone(), songs, blend));
        let m = &mut self.mixer;
        if m.sent.is_none() {
            if let Some(t) = m.ticking.take() {
                t.abort()
            }
        } else if m.ticking.is_none() {
            m.ticking = Some(tokio::spawn(async {
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    crate::tray::wake()
                }
            }))
        }
    }

    // ----- in the playlist -----

    /// Turns Mix on and off, next to what else changes the whole list.
    pub fn mix_tools(&mut self, ui: &mut Ui, l: &PlaylistPage, own: bool) {
        let on = self.mixes(&l.uri);
        if !css::spotify() {
            let a = self.v.head_actions;
            let w = ui.ctx.measure(tr("Mix"), 14., Weight::Semibold).x + 51.;
            if pill(ui, "mix", sub(a, a.width() - w, 1., w, 36.), tr("Mix"), Some(Icon::Sliders), on) {
                self.toggle_mix(&l.uri)
            }
            return;
        }
        let a = row(ui, 32.);
        let mut x = 0.;
        for (n, (i, label, shown)) in [(Icon::Plus, tr("Add"), own), (Icon::Sliders, tr("Mix"), true), (Icon::Pencil, tr("Name & details"), own)].into_iter().enumerate() {
            if !shown {
                continue;
            }
            let w = ui.ctx.measure(label, 14., Weight::Semibold).x + 51.;
            if pill(ui, ("tool", n), sub(a, x, 0., w, 32.), label, Some(i), n == 1 && on) {
                match n {
                    0 => {
                        self.v.focus_search = true;
                        self.go(Route::Search(String::new()))
                    }
                    1 => self.toggle_mix(&l.uri),
                    _ => self.popup(ui.ctx, menus::Menu::Edit { uri: l.uri.clone(), name: l.title.clone(), desc: l.description.clone(), folder: false }),
                }
            }
            x += w + 8.
        }
        ui.space(12.)
    }
    /// The transition between two rows of the table, `GAP` high.
    pub fn transition_chip(&mut self, ui: &mut Ui, id: Id, a: Rect, list: &str, [from, to]: [&Track; 2]) {
        if !a.intersects(&ui.clip) {
            return;
        }
        let label = tr(preset(self.chosen(list, &from.uri, &to.uri)));
        let w = ui.ctx.measure(label, 13., Weight::Semibold).x + 40.;
        let b = sub(a, 0., 5., w, 26.);
        let mixing = self.local.mixing && self.local.context_uri == list && [from, to].iter().any(|t| self.current(&t.uri));
        let line = |y: f32| sub(a, 19., y, 1., 5.);
        ui.painter().fill(line(0.), 0., Color::white(0.2));
        ui.painter().fill(line(31.), 0., Color::white(0.2));
        let (r, h) = hit(ui, id, b, &tf("Transition: {name}", &[("name", label)]));
        ui.painter().fill(b, 6., Color::white(0.1 + 0.08 * h));
        let c = if mixing { accent_color() } else { text_color() };
        ui.painter().icon(vec2(b.left() + 17., b.center().y), 14., Icon::Wave, c);
        let l = ui.layout_text(label, &TextStyle::new(13.).weight(Weight::Semibold));
        ui.painter().text(vec2(b.left() + 30., (b.center().y - l.size.y * 0.5).round()), &l, c);
        if r.clicked() {
            let songs = [from.clone(), to.clone()];
            // So that it is there when the listener wants to hear it.
            self.player.prefetch(&to.uri);
            self.mixer.editor = Some(Editor { list: list.into(), songs, opened: ui.ctx.time, closing: None })
        }
    }

    // ----- one transition -----

    pub fn editing_mix(&self) -> bool {
        self.mixer.editor.is_some()
    }
    pub fn mix_editor(&mut self, ctx: &mut Context) {
        let Some(mut e) = self.mixer.editor.take() else { return };
        let t = match e.closing {
            Some(_) if self.extra.reduce => 0.,
            Some(at) => 1. - stage::phase(ctx.time, at, 0.2),
            None if self.extra.reduce => 1.,
            None => stage::phase(ctx.time, e.opened, 0.24),
        };
        if e.closing.is_some() && t <= 0.001 {
            return;
        }
        if t < 1. {
            ctx.request_repaint()
        }
        let screen = ctx.screen;
        let area = Rect::from_center_size(screen.center(), vec2((screen.width() - 48.).min(720.), (screen.height() - 32.).min(504.)));
        let scrim = ctx.layer(Id::new("mix-scrim"), Order::Modal);
        ctx.interact(Id::new("mix-block"), screen, screen, scrim, Sense::Click);
        ctx.painter(scrim, screen).fill(screen, 0., Color::black(0.5 * t));
        let mut close = e.closing.is_none() && (ctx.pressed_outside(area) || ctx.input.take_key(Key::Escape));
        ctx.clear_focus_list();
        Panel::new("mix-editor", area.scale_from_center(0.96 + 0.04 * t, 0.96 + 0.04 * t)).presence(t).order(Order::Popup).padding(24.).corner(26.).show(ctx, |ui| {
            ui.opacity = t;
            ui.enabled = e.closing.is_none();
            ui.spacing = 0.;
            close |= self.transition(ui, &e)
        });
        if close && e.closing.is_none() {
            e.closing = Some(ctx.time);
            self.save()
        }
        self.mixer.editor = Some(e)
    }
    /// Returns whether it is done.
    fn transition(&mut self, ui: &mut Ui, e: &Editor) -> bool {
        let [a, b] = [&e.songs[0], &e.songs[1]];
        let head = row(ui, 40.);
        text(ui, sub(head, 0., 0., head.width() - 44., 34.), tr("Transition"), 22., Weight::Bold, WHITE);
        let close = icon(ui, "close", sub(head, head.width() - 34., 0., 34., 34.), Icon::Close, tr("Close"), false);
        let Some(blend) = self.blend(&e.list, [a, b]) else {
            state(ui, Icon::Warning, tr("These songs are too short to mix"), tr("They play one after the other"), None);
            return close;
        };
        let before = self.chosen(&e.list, &a.uri, &b.uri).copied();
        let mut now = before;
        for (n, song) in e.songs.iter().enumerate() {
            let lane = row(ui, 72.);
            let beats = self.lane(ui, lane, n, song, &blend);
            if beats != 0 {
                let mut moved = now.unwrap_or_else(|| self.automatic(&blend));
                moved.shift[n] += beats;
                // At the end of the song there is nowhere further to go.
                if self.planned([a, b], Some(&moved)).is_some_and(|p| (p.leave_ms, p.enter_ms) != (blend.leave_ms, blend.enter_ms)) {
                    now = Some(moved)
                }
            }
            ui.space(8.)
        }
        ui.space(4.);
        let line = row(ui, 32.);
        let mut x = 0.;
        let shown = preset(now.as_ref());
        for name in ["Auto"].into_iter().chain(PRESETS.iter().map(|p| p.0)) {
            let w = ui.ctx.measure(tr(name), 14., Weight::Semibold).x + 32.;
            if chip(ui, ("preset", name), sub(line, x, 0., w, 32.), tr(name), 14., shown == name) {
                now = PRESETS.iter().find(|p| p.0 == name).map(|p| {
                    let usual = self.automatic(&blend);
                    Transition { volume: p.1, eq: p.2, filter: p.3, shift: [0; 2], ..now.unwrap_or(usual) }
                })
            }
            x += w + 8.
        }
        ui.space(12.);
        let mut t = now.unwrap_or_else(|| self.automatic(&blend));
        let usual = t;
        let bars = [2, 4, 8, 16];
        let lengths = bars.map(|n| n.to_string());
        let mut n = bars.iter().position(|n| *n == t.bars).unwrap_or(2);
        setting(ui, tr("Length in bars"), &lengths.each_ref().map(String::as_str), &mut n);
        t.bars = bars[n];
        let mut n = t.volume as usize;
        setting(ui, tr("Volume"), &["Smooth", "Linear", "Overlap", "Cut"].map(tr), &mut n);
        t.volume = VolumeBlend::ALL[n];
        let mut n = t.eq as usize;
        setting(ui, tr("Equalizer"), &["None", "Bass swap", "Rise"].map(tr), &mut n);
        t.eq = EqBlend::ALL[n];
        let mut n = t.filter as usize;
        setting(ui, tr("Filter"), &["None", "Low-pass", "High-pass"].map(tr), &mut n);
        t.filter = FilterBlend::ALL[n];
        if t != usual {
            now = Some(t)
        }
        ui.space(6.);
        let line = row(ui, 36.);
        let w = ui.ctx.measure(tr("Listen"), 14., Weight::Semibold).x + 58.;
        if pill(ui, "listen", sub(line, 0., 0., w, 36.), tr("Listen"), Some(Icon::Play), true) {
            self.listen(e, &blend)
        }
        text(ui, sub(line, w + 16., 0., line.width() - w - 16., 36.), tr("Drag the waves to choose where the songs meet."), 13., Weight::Regular, MUTED);
        if now != before {
            let pairs = &mut self.extra.mixes.entry(e.list.clone()).or_default().pairs;
            match now {
                Some(t) => pairs.insert(pair(&a.uri, &b.uri), t),
                None => pairs.remove(&pair(&a.uri, &b.uri)),
            };
        }
        close
    }
    /// What an automatic transition does, as a start for changes.
    fn automatic(&self, blend: &Blend) -> Transition {
        Transition { bars: if blend.speed == 1. && blend.eq == EqBlend::None { 4 } else { 8 }, volume: blend.volume, eq: blend.eq, filter: blend.filter, shift: [0; 2] }
    }
    /// Plays the last seconds before the transition, and then it.
    fn listen(&mut self, e: &Editor, blend: &Blend) {
        let from = blend.leave_ms.saturating_sub(4_000);
        let page = self.pages.values().find(|p| matches!(&***p, Page::List(l) if l.uri == e.list)).cloned();
        let Some(Page::List(l)) = page.as_deref() else { return };
        let tracks = self.playlist_tracks_ordered(l);
        let at = tracks.windows(2).position(|w| w[0].uri == e.songs[0].uri && w[1].uri == e.songs[1].uri);
        if let Some(n) = at {
            // Otherwise the second song would not follow the first.
            self.player.set_shuffle(false);
            self.player.set_auto_advance(true);
            if self.local.repeat == RepeatMode::Track {
                self.player.set_repeat(RepeatMode::Off)
            }
            self.start(item_title(&l.uri, &l.title), &l.uri, &tracks, n);
            self.player.seek_ms(from)
        }
    }
    /// One song around the transition: its waveform, beats and loudness. Returns how many beats it
    /// was dragged by.
    fn lane(&mut self, ui: &mut Ui, a: Rect, which: usize, song: &Track, blend: &Blend) -> i16 {
        let info = 168.;
        self.cover(ui, sub(a, 0., 12., 48., 48.), &song.art, false, Icon::Music);
        text(ui, sub(a, 58., 12., info - 66., 22.), &song.title, 14., Weight::Semibold, WHITE);
        let tempo = self.tempo(&song.uri).cloned();
        if let Some(t) = &tempo {
            let bpm = format!("{:.0} BPM", t.bpm);
            let w = ui.ctx.measure(&bpm, 12.5, Weight::Regular).x;
            text(ui, sub(a, 58., 36., w + 2., 20.), &bpm, 12.5, Weight::Regular, MUTED);
            if 58. + w + 36. < info {
                key_chip(ui, sub(a, 58. + w + 8., 36., 30., 20.), t)
            }
        }
        let b = Rect { min: vec2(a.left() + info, a.top()), max: a.max };
        let id = ui.make_id(("lane", which));
        let r = ui.interact(id, b, Sense::Drag);
        ui.ctx.focusable(id);
        if r.pressed {
            ui.ctx.set_focus(Some(id))
        }
        if let Some(n) = ui.access(id, rust_glass::accessibility::Role::Slider, b) {
            n.label(&song.title);
        }
        if r.hovered || r.held {
            ui.ctx.cursor = rust_glass::context::Cursor::ResizeHorizontal
        }
        // Half a transition before it, the transition, and half of one after it.
        let length = blend.length_ms as f32;
        let speed = if which == 1 { blend.speed } else { 1. };
        let start = [blend.leave_ms, blend.enter_ms][which] as f32;
        let x = |t: f32| b.left() + (t / length + 0.5) * 0.5 * b.width();
        let grid = self.grid(&song.uri);
        ui.painter().fill(b, 8., Color::white(0.05));
        ui.painter().fill(Rect { min: vec2(x(0.), b.top()), max: vec2(x(length), b.bottom()) }, 0., Color::white(0.06));
        let color = if which == 0 { text_color() } else { accent_color() };
        let heard = |t: f32| gain(which, blend.volume, t / length);
        if let Some(wave) = grid.as_ref().map(|g| &g.wave).filter(|w| !w.is_empty()) {
            let (step, n) = (3., (b.width() / 3.) as usize);
            let mut p = ui.painter();
            for i in 0..n {
                let t = ((i as f32 + 0.5) / n as f32 * 2. - 0.5) * length;
                let at = (start + t * speed) / song.duration_ms.max(1) as f32;
                if !(0. ..1.).contains(&at) {
                    continue;
                }
                let bands = wave[((at * wave.len() as f32) as usize).min(wave.len() - 1)];
                let tall = bands.into_iter().max().unwrap_or(0) as f32 / 255. * (b.height() - 16.);
                let bar = Rect::from_center_size(vec2(b.left() + (i as f32 + 0.5) * step, b.center().y), vec2(1.8, tall.max(2.)));
                p.fill(bar, 1., color.fade(0.2 + 0.7 * heard(t)))
            }
        }
        if let Some(g) = &grid {
            let ms = |t: f32| (start + t * speed).max(0.) as u32;
            let (from, to) = (g.beats.partition_point(|b| b.0 < ms(-0.5 * length)), g.beats.partition_point(|b| b.0 < ms(1.5 * length)));
            let mut p = ui.painter();
            for (at, first) in &g.beats[from..to] {
                let line = vec2(x((*at as f32 - start) / speed), b.bottom() - if *first { 12. } else { 6. });
                p.line(line, vec2(line.x, b.bottom()), 1., Color::white(if *first { 0.55 } else { 0.25 }))
            }
        }
        let y = |t: f32| b.bottom() - 6. - heard(t) * (b.height() - 12.);
        let mut last = vec2(b.left(), y(-0.5 * length));
        for i in 1..=48 {
            let t = (i as f32 / 24. - 0.5) * length;
            let next = vec2(x(t), y(t));
            ui.painter().line(last, next, 1.5, color);
            last = next
        }
        ui.focus_ring(id, b, 8.);
        // A beat is as far as the hand has to go for the next one.
        let beat = 60_000. / tempo.map_or(120., |t| t.bpm) / speed / length * 0.5 * b.width();
        let pulled = id.with("pulled");
        let mut far: f32 = if r.held { ui.ctx.get(pulled) } else { 0. };
        far += if r.held { r.delta.x } else { 0. };
        let beats = (far / beat).trunc();
        ui.ctx.set(pulled, far - beats * beat);
        let keys = if r.focused { ui.ctx.input.take_key(Key::Left) as i16 - ui.ctx.input.take_key(Key::Right) as i16 } else { 0 };
        keys - beats as i16
    }
}
/// A line with a few choices at its end.
fn setting(ui: &mut Ui, label: &str, choices: &[&str], on: &mut usize) {
    let a = row(ui, 40.);
    text(ui, sub(a, 0., 0., 168., 40.), label, 14., Weight::Medium, WHITE);
    let w = a.width() - 168.;
    ui.in_rect(label, sub(a, 168., 3., w, 34.), |ui| ui.add(Segmented::new(on, choices).width(w)));
}

#[test]
fn a_transition_is_named_by_what_it_does() {
    assert_eq!(preset(None), "Auto");
    let (_, volume, eq, filter) = PRESETS[0];
    let mut t = Transition { volume, eq, filter, ..Default::default() };
    assert_eq!(preset(Some(&t)), "Fade");
    t.shift = [0, 4];
    assert_eq!(preset(Some(&t)), "Custom");
}
#[test]
fn songs_cross_in_the_middle() {
    for volume in VolumeBlend::ALL {
        assert_eq!((gain(0, volume, 0.), gain(1, volume, 1.)), (1., 1.), "{volume:?}");
        assert!((gain(0, volume, 0.4999) - gain(1, volume, 0.5001)).abs() < 0.01, "{volume:?} is the same for both");
    }
}
