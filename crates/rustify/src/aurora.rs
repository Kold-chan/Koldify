//! The "Aurora" layout of the glass interface: a slim sidebar, a notched cover with the words
//! beside it, what comes next tucked into the cover, and one floating player.
use super::*;
use rust_glass::paint::Feather;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const SIDE: f32 = 200.;
const RIGHT: f32 = 290.;
const LYRICS: f32 = 221.;
const ROUND: f32 = 18.;
pub(crate) const BAR: f32 = 84.;
const PURPLE: u32 = 0x8b2cf5;

/// The chosen hue (0 to 1) and strength, as bits of floats.
static HUE: AtomicU32 = AtomicU32::new(0);
static FORCE: AtomicU32 = AtomicU32::new(0);

pub(crate) fn chosen() -> (f32, f32) {
    (f32::from_bits(HUE.load(Relaxed)), f32::from_bits(FORCE.load(Relaxed)))
}
fn saved_color() -> std::path::PathBuf {
    rustify_core::user_data::data_dir().join("koldify").join("color")
}
pub(crate) fn choose_color(hue: f32, force: f32, keep: bool) {
    HUE.store(hue.to_bits(), Relaxed);
    FORCE.store(force.to_bits(), Relaxed);
    if keep {
        let _ = std::fs::create_dir_all(saved_color().parent().unwrap());
        let _ = std::fs::write(saved_color(), format!("{hue},{force}"));
    }
}
fn load_color() {
    let s = std::fs::read_to_string(saved_color()).unwrap_or_default();
    let mut two = s.split(',').filter_map(|n| n.trim().parse::<f32>().ok());
    choose_color(two.next().unwrap_or(0.743), two.next().unwrap_or(1.), false)
}

/// The same lightness as `hex`, in the chosen colour.
pub(crate) fn tone(hex: u32) -> Color {
    let (r, g, b) = ((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let [r, g, b] = recolor([r, g, b]);
    Color::hex((r as u32) << 16 | (g as u32) << 8 | b as u32)
}
fn recolor(c: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = c.map(|v| v as f32 / 255.);
    let (top, low) = (r.max(g).max(b), r.min(g).min(b));
    let light = (top + low) * 0.5;
    let (hue, force) = chosen();
    let strength = if top == low { 0. } else { (top - low) / (1. - (2. * light - 1.).abs()) };
    let spread = (1. - (2. * light - 1.).abs()) * (strength * force).min(1.);
    [0., 4., 2.].map(|n| {
        let k = ((hue * 6. + n) % 6. - 3.).abs() - 1.;
        ((light + spread * (k.clamp(0., 1.) - 0.5)) * 255.).round().clamp(0., 255.) as u8
    })
}

fn surface(p: &mut rust_glass::paint::Painter, a: Rect) {
    p.shadow(a, ROUND, 24., Color::black(0.35));
    p.fill(a, ROUND, tone(0x140826).fade(0.76));
    p.gradient(a, ROUND, tone(PURPLE).fade(0.14), Color::TRANSPARENT, vec2(0.3, 1.));
    p.stroke(a, ROUND, 1.2, tone(0xa560ff).fade(0.4));
}

/// Reads `koldify/<name>.png` or `.jpg` from the data folder.
fn picture(ctx: &mut Context, name: &str, bundled: &[u8]) -> Option<(ImageId, f32)> {
    let dir = rustify_core::user_data::data_dir().join("koldify");
    let own = ["png", "jpg"].iter().find_map(|e| std::fs::read(dir.join(format!("{name}.{e}"))).ok());
    let mut img = image::load_from_memory(own.as_deref().unwrap_or(bundled)).ok()?.thumbnail(1600, 1600).to_rgba8();
    if own.is_none() {
        for px in img.pixels_mut() {
            let [r, g, b] = recolor([px[0], px[1], px[2]]);
            px.0 = [r, g, b, px[3]];
        }
    }
    let (w, h) = img.dimensions();
    Some((ctx.add_image(w, h, img.into_raw()), w as f32 / h as f32))
}

/// Fills `a` with the picture, cropping what does not fit.
fn fill_picture(p: &mut rust_glass::paint::Painter, a: Rect, corner: f32, (id, aspect): (ImageId, f32), alpha: f32) {
    let ratio = a.width() / a.height();
    let (w, h) = if aspect > ratio { (ratio / aspect, 1.) } else { (1., aspect / ratio) };
    p.image(a, corner, id, rect((1. - w) * 0.5, (1. - h) * 0.5, w, h), Color::white(alpha));
}

impl Desk {
    /// Narrow windows keep the original layout.
    pub fn aurora_fits(&self, s: Rect) -> bool {
        s.width() >= 1000. && s.height() >= 640. && !self.v.fullscreen
    }

    pub fn aurora(&mut self, ctx: &mut Context, g: ImageId) {
        let s = ctx.screen;
        if self.v.pictures.is_none() {
            if FORCE.load(Relaxed) == 0 && HUE.load(Relaxed) == 0 {
                load_color();
            }
            self.v.pictures = Some([
                picture(ctx, "hero", include_bytes!("../../../assets/koldify/hero.jpg")),
                picture(ctx, "sidebar", include_bytes!("../../../assets/koldify/sidebar.png")),
                picture(ctx, "wall", include_bytes!("../../../assets/koldify/wall.jpg")),
            ]);
        }
        if self.vibe_choice().0 && self.v.expanded {
            self.v.library_typing = false;
            self.v.library_edge = Rect::default();
            return self.vibe(ctx, g);
        }
        self.v.immersive = false;
        let mut theme = css::active();
        if theme.accent != Some(tone(PURPLE)) {
            theme.accent = Some(tone(PURPLE));
            theme.play_bg = Some(tone(PURPLE));
            theme.play_color = Some(WHITE);
            css::set_active(theme);
        }
        self.v.library_typing = false;
        self.v.rail = false;
        self.v.library_edge = Rect::default();

        let mut p = ctx.background();
        p.fill(s, 0., tone(0x0e061c));
        if let Some(image) = self.v.pictures.and_then(|x| x[2]) {
            fill_picture(&mut p, s, 0., image, 1.);
        }
        p.image(Rect::from_center_size(vec2(0., s.height()), Vec2::splat(s.width() * 0.6)), 0., g, rect(0., 0., 1., 1.), tone(PURPLE).fade(0.25));
        // Only Windows draws its title strip inside the window.
        let top = if cfg!(windows) { 40. } else { 12. };
        let bar = rect(10., s.bottom() - BAR - 10., s.width() - 20., BAR);
        let side = Rect { min: vec2(12., top), max: vec2(12. + (s.width() * 0.125).clamp(SIDE, 250.), bar.top() - 10.) };
        let main = Rect { min: vec2(side.right() + 18., top), max: vec2(s.right() - 16., bar.top() - 10.) };

        surface(&mut p, side);
        region(ctx, "aurora-side", side, |ui| self.aurora_side(ui, side));

        let home = matches!(self.route, Route::Home(_));
        if self.v.expanded {
            self.aurora_cover(ctx, main);
        } else if home {
            self.aurora_home(ctx, main);
        } else {
            let open = self.v.pane != Pane::None;
            let col = if open { self.look.side + 12. } else { 0. };
            let page = Rect { min: main.min, max: vec2(main.right() - col, s.bottom()) };
            let fw = page.width().min(520.);
            let field = rect(page.center().x - fw * 0.5, main.top(), fw, 44.);
            self.aurora_finder(ctx, field);
            self.content(ctx, page, 1., (field.bottom() + 16., BAR + 40.), (28., 72.), 1., 0.);
            self.v.page_targets = self.v.right_targets.len();
            if open {
                let a = rect(main.right() - self.look.side, main.top(), self.look.side, main.height());
                Panel::new("inspector", a).padding(16.).corner(ROUND).show(ctx, |ui| self.inspector(ui));
            }
        }
        self.v.floating = [bar, Rect::default()];
        let dense = Material { dark_range: (0.05, 0.2), ..ctx.theme.thick };
        Panel::new("player", bar).padding(0.).corner(ROUND).material(dense).show(ctx, |ui| {
            surface(&mut ui.painter(), bar);
            self.aurora_bar(ui, bar)
        });

        self.recent_searches(ctx);
        self.library_menu(ctx);
        self.more_menu(ctx, bar.width())
    }

    /// Banner and two shelves, with the words and the library at the right.
    fn aurora_home(&mut self, ctx: &mut Context, a: Rect) {
        let page = self.pages.get(&self.route).cloned();
        let route = self.route.clone();
        self.ensure(&route);
        let sections = match page.as_deref() {
            Some(Page::Home(h)) => &h.sections[..],
            _ => &[],
        };
        let library = self.found(true);
        let library = library.as_ref().map_or(&[][..], |l| &l[..]);

        let right = (a.width() * 0.24).clamp(RIGHT, 440.);
        let w = a.width() - right - 16.;
        let field = rect(a.left(), a.top(), w.min(620.), 44.);
        self.aurora_finder(ctx, field);
        let hero = rect(a.left(), field.bottom() + 12., w, (a.height() * 0.4).clamp(200., 460.));
        let words = rect(a.right() - right, a.top() + 52., right, (a.height() * 0.48).clamp(220., 520.));
        let shelf = Rect { min: vec2(words.left(), words.bottom() + 14.), max: a.max };
        let lower = Rect { min: vec2(a.left(), hero.bottom() + 12.), max: vec2(hero.right(), a.bottom()) };

        let mut p = ctx.background();
        surface(&mut p, hero);
        if let Some(image) = self.v.pictures.and_then(|x| x[0]) {
            fill_picture(&mut p, hero, ROUND, image, 1.);
        }
        p.gradient(hero, ROUND, tone(0x0c0518).fade(0.9), Color::TRANSPARENT, vec2(1., 0.));
        surface(&mut p, words);
        surface(&mut p, shelf);

        region(ctx, "aurora-home", a, |ui| {
            self.me(ui, rect(a.right() - 40., a.top() + 4., 36., 36.));
            let y = hero.height() * 0.5 - 92.;
            text(ui, sub(hero, 32., y, 300., 20.), "BIENVENIDO A", 14., Weight::Semibold, WHITE);
            text(ui, sub(hero, 30., y + 24., 420., 84.), "Koldify", 66., Weight::Bold, tone(0xc9a4ff));
            text(ui, sub(hero, 32., y + 112., 320., 22.), "Tu música. A tu manera.", 16., Weight::Regular, WHITE);
            let go = sub(hero, 32., y + 148., 150., 42.);
            let playing = self.audio.is_playing();
            if pill(ui, "hero-play", go, if playing { "Pausar" } else { "Reproducir" }, Some(if playing { Icon::Pause } else { Icon::Play }), true) {
                self.toggle()
            }
            if icon(ui, "hero-more", rect(go.right() + 12., go.top(), 42., 42.), Icon::Ellipsis, tr("Song details"), false) {
                self.song_menu(ui.ctx)
            }

            // First shelf: what Spotify puts first on the home page.
            let cards: Vec<_> = sections.iter().flat_map(|s| &s.cards).filter(|c| !c.round).collect();
            let tile = (lower.width() / 7.).clamp(144., 200.);
            let fit = ((lower.width() + 14.) / tile).floor().max(1.) as usize;
            let z = ((lower.width() + 14.) / fit as f32 - 14.).min(lower.height() - 200.).max(70.);
            let title = sections.first().map_or("Cargando…", |s| &s.title);
            text(ui, sub(lower, 4., 2., lower.width() - 100., 26.), title, 18., Weight::Bold, WHITE);
            if pill(ui, "all-recent", sub(lower, lower.width() - 90., 0., 90., 30.), "Ver todo", None, false) {
                self.go(Route::Recents(0))
            }
            for (n, c) in cards.iter().take(fit).enumerate() {
                let b = sub(lower, n as f32 * (z + 14.), 38., z, z + 46.);
                let (r, h) = hit(ui, ("recent", n), b, &c.title);
                ui.painter().fill(b, 12., tone(PURPLE).fade(0.08 + 0.14 * h));
                self.cover(ui, sub(b, 0., 0., z, z), &c.art, false, Icon::Music);
                text(ui, sub(b, 8., z + 5., z - 12., 18.), &c.title, 13., Weight::Semibold, WHITE);
                text(ui, sub(b, 8., z + 25., z - 12., 16.), &c.subtitle, 11.5, Weight::Regular, MUTED);
                if r.clicked() {
                    self.choose(ui.ctx, c, false)
                }
            }

            let y = 38. + z + 46. + 16.;
            text(ui, sub(lower, 4., y, 200., 26.), "Artistas", 18., Weight::Bold, WHITE);
            let mut artists: Vec<(String, ImageSet, String)> = library.iter().filter(|i| library::item_route(i).is_some() && i.kind == LibraryKind::Artist).map(|i| (i.name.clone(), i.art.clone(), i.uri.clone())).collect();
            if artists.is_empty() {
                artists = sections.iter().flat_map(|s| &s.cards).filter(|c| c.round).map(|c| (c.title.clone(), c.art.clone(), c.uri.clone())).collect();
            }
            let d = (lower.height() - y - 54.).clamp(48., 128.);
            let fit = (lower.width() / (d + 36.)).floor().max(1.) as usize;
            let cell = lower.width() / fit as f32;
            for (n, (name, art, uri)) in artists.iter().take(fit).enumerate() {
                let b = sub(lower, n as f32 * cell, y + 30., cell, d + 22.);
                let r = hit(ui, ("artist", n), b, name).0;
                self.cover(ui, sub(b, (cell - d) * 0.5, 0., d, d), art, true, Icon::User);
                center(ui, sub(b, 2., d + 4., cell - 4., 18.), name, 12., Weight::Medium, WHITE);
                if r.clicked() {
                    self.open(ui.ctx, uri)
                }
            }

            text(ui, sub(words, 20., 14., 180., 28.), "Letras", 18., Weight::Bold, WHITE);
            if icon(ui, "song", sub(words, words.width() - 46., 12., 32., 32.), Icon::Expand, tr("Expand player"), false) {
                self.v.expanded = true
            }
            let body = Rect { min: words.min + vec2(16., 52.), max: words.max - vec2(12., 8.) };
            match self.audio.now_playing.clone() {
                Some(t) => ui.in_rect("home-words", body, |ui| {
                    ui.clip = ui.clip.intersect(body);
                    self.verse(ui, body, &t, self.audio.position_ms, false, false)
                }),
                None => center(ui, body, tr("Nothing playing"), 15., Weight::Medium, MUTED),
            }

            text(ui, sub(shelf, 20., 14., 200., 24.), "Tu Biblioteca", 16., Weight::Bold, WHITE);
            let step = ((shelf.height() - 52.) / 4.).clamp(36., 84.);
            let rows = [("Canciones", LibraryKind::LikedSongs, None), ("Álbumes", LibraryKind::Album, Some(1)), ("Artistas", LibraryKind::Artist, Some(2)), ("Playlists", LibraryKind::Playlist, Some(0))];
            for (n, (label, kind, filter)) in rows.into_iter().enumerate() {
                let b = sub(shelf, 8., 46. + n as f32 * step, shelf.width() - 16., step - 4.);
                let first = library.iter().find(|i| i.kind == kind);
                let count = library.iter().filter(|i| i.kind == kind).count();
                let line = match (filter, first) {
                    (None, Some(i)) => library::item_line(i),
                    (None, None) => String::new(),
                    _ => format!("{count} guardados"),
                };
                let (r, h) = hit(ui, ("shelf", n), b, label);
                ui.painter().fill(b, 10., tone(PURPLE).fade(0.2 * h));
                let z = b.height() - 6.;
                self.cover(ui, sub(b, 6., 3., z, z), &first.map(|i| i.art.clone()).unwrap_or_default(), false, Icon::Library);
                text(ui, sub(b, z + 18., b.height() * 0.5 - 17., 180., 18.), label, 13.5, Weight::Semibold, WHITE);
                text(ui, sub(b, z + 18., b.height() * 0.5 + 2., 180., 16.), &line, 11.5, Weight::Regular, MUTED);
                ui.painter().icon(vec2(b.right() - 14., b.center().y), 16., Icon::ChevronRight, WHITE);
                if r.clicked() {
                    match (filter, first.and_then(library::item_route)) {
                        (None, Some(route)) => self.go(route),
                        _ => {
                            self.v.kind = filter;
                            self.go(Route::library())
                        }
                    }
                }
            }
        });
    }

    pub(crate) fn aurora_finder(&mut self, ctx: &mut Context, field: Rect) {
        ctx.background().shadow(field, Corner::Capsule, 20., Color::black(0.25));
        Panel::new("finder", field).padding(4.).corner(Corner::Capsule).show(ctx, |ui| {
            ui.painter().fill(field, Corner::Capsule, tone(0x140826).fade(0.8));
            ui.painter().stroke(field, Corner::Capsule, 1.2, tone(0xa560ff).fade(0.45));
            self.search_box(ui, field.width() - 8., "Buscar en Koldify")
        });
    }

    fn aurora_side(&mut self, ui: &mut Ui, a: Rect) {
        if let Some(image) = self.v.pictures.and_then(|x| x[1]) {
            let art = Rect { min: vec2(a.left(), a.bottom() - (a.height() - 420.).clamp(180., 340.)), max: a.max };
            fill_picture(&mut ui.painter(), art, ROUND, image, 0.95);
        }
        // A crown over the name, with a brush stroke under it.
        let top = vec2(a.center().x, a.top() + 14.);
        let points = [vec2(-22., 18.), vec2(-24., 2.), vec2(-10., 11.), vec2(0., -2.), vec2(10., 11.), vec2(24., 2.), vec2(22., 18.), vec2(-22., 18.)];
        for two in points.windows(2) {
            ui.painter().line(top + two[0], top + two[1], 2.5, tone(0xa560ff));
        }
        center(ui, sub(a, 0., 36., a.width(), 40.), "Koldify", 34., Weight::Bold, tone(0xc9a4ff));
        ui.painter().line(vec2(a.left() + 44., a.top() + 84.), vec2(a.right() - 36., a.top() + 77.), 3., tone(PURPLE));
        let kind = self.v.kind;
        let shown = !self.v.expanded;
        let library = shown && matches!(self.route, Route::Library(_));
        let entries = [
            (Icon::Home, "Home", shown && matches!(self.route, Route::Home(_))),
            (Icon::Search, "Search", shown && matches!(self.route, Route::Search(_))),
            (Icon::Library, "Library", library && kind.is_none()),
            (Icon::Grid, "Playlists", library && kind == Some(0)),
            (Icon::Mic, "Artists", library && kind == Some(2)),
            (Icon::Layers, "Albums", library && kind == Some(1)),
            (Icon::Sliders, "Settings", shown && self.route == Route::Settings),
        ];
        for (n, (i, label, on)) in entries.into_iter().enumerate() {
            let step = if a.height() < 700. { 40. } else { 46. };
            let b = sub(a, 14., 100. + n as f32 * step, a.width() - 28., step - 6.);
            let (r, h) = hit(ui, ("nav", n), b, tr(label));
            if on {
                ui.painter().shadow(b, 14., 18., tone(PURPLE).fade(0.7));
                ui.painter().gradient(b, 14., tone(0x7b22e0), tone(0x3b1272), vec2(1., 0.2));
                ui.painter().fill(rect(b.left(), b.top() + 9., 3.5, b.height() - 18.), Corner::Capsule, tone(0xe0c8ff));
            } else {
                ui.painter().fill(b, 14., tone(PURPLE).fade(0.22 * h));
            }
            let tone = if on { WHITE } else { tone(0xb99be8).lerp(WHITE, h) };
            ui.painter().icon(vec2(b.left() + 24. + 3. * h, b.center().y), 19., i, tone);
            let name = if n == 3 { "Playlists" } else { tr(label) };
            text(ui, sub(b, 52. + 3. * h, (b.height() - 20.) * 0.5, b.width() - 56., 20.), name, 14., if on { Weight::Bold } else { Weight::Medium }, tone);
            if !r.clicked() {
                continue;
            }
            self.v.expanded = false;
            match n {
                0 => self.go(Route::home()),
                1 => {
                    self.v.focus_search = true;
                    self.visit(Route::Search(String::new()))
                }
                6 => self.go(Route::Settings),
                _ => {
                    self.v.kind = [None, Some(0), Some(2), Some(1)][n - 2];
                    self.go(Route::library())
                }
            }
        }
        // Who is listening.
        let card = sub(a, 12., a.height() - 62., a.width() - 24., 50.);
        ui.painter().fill(card, 14., tone(0x0e061c).fade(0.82));
        ui.painter().stroke(card, 14., 1., tone(0xa560ff).fade(0.35));
        self.me(ui, sub(card, 10., 8., 34., 34.));
        let name = match self.pages.get(&Route::Profile).map(AsRef::as_ref) {
            Some(Page::Profile(p)) => p.display_name.clone(),
            _ => "Koldify".into(),
        };
        text(ui, sub(card, 54., 7., card.width() - 94., 18.), &name, 13., Weight::Semibold, WHITE);
        ui.painter().fill(sub(card, 54., 32., 7., 7.), Corner::Capsule, Color::hex(0x3ddc84));
        text(ui, sub(card, 66., 27., 90., 16.), "En línea", 11., Weight::Regular, MUTED);
        self.dj_button(sub(card, card.width() - 40., 9., 32., 32.));
    }

    /// The big cover, the words and the next song. Returns where the cover starts.
    fn aurora_cover(&mut self, ctx: &mut Context, area: Rect) -> f32 {
        let song = self.audio.now_playing.clone();
        let h = area.height();
        // How far the cover reaches under the words.
        let under = 84.;
        let z = h.min(area.width() - (LYRICS - under));
        let spare = area.width() - z - (LYRICS - under);
        let side_w = LYRICS + spare.clamp(0., 340.);
        let left = area.left() + ((area.width() - z - (side_w - under)) * 0.5).max(0.);
        let cover = rect(left, area.top(), z, h);
        let open = self.v.pane != Pane::None && self.v.pane != Pane::Lyrics;
        let column = cover.right() - under;
        let field = rect(column, area.top(), side_w, 44.);
        let words = rect(column, field.bottom() + 12., side_w, if open { h - 56. } else { (h * 0.42).clamp(200., 440.) });
        let next = rect(cover.left(), cover.bottom() - 48., (z * 0.48).min(290.), 48.);
        let cut_x = words.left() - 22.;
        let cut_y = if open { cover.top() + 276. } else { words.bottom() + 16. };
        let notch = vec2(next.right() + 14., next.top() - 12.);

        let later = Rect { min: vec2(cover.right() + 16., cut_y), max: vec2(words.right(), cover.bottom()) };
        let mut p = ctx.background();
        for part in [Rect { min: cover.min, max: vec2(cut_x, notch.y) }, Rect { min: vec2(notch.x, cut_y), max: cover.max }] {
            p.shadow(part, ROUND, 36., Color::black(0.4));
        }
        p.shadow(words, ROUND, 30., Color::black(0.3));
        self.aurora_finder(ctx, field);
        if !open {
            self.aurora_later(ctx, later);
        }

        region(ctx, "aurora-cover", area.expand(12.), |ui| {
            match &song {
                Some(t) => self.notched_art(ui, cover, &t.art, cut_x, cut_y, notch),
                None => {
                    ui.painter().fill(cover, ROUND, Color::white(0.08));
                    center(ui, cover, tr("Nothing playing"), 22., Weight::Bold, WHITE);
                }
            }
            // Away from the notches, a press plays or pauses.
            let touch = Rect { min: cover.min, max: vec2(cut_x, notch.y) };
            if song.is_some() && hit(ui, "art", touch, tr("Play")).0.clicked() {
                self.toggle()
            }
            self.aurora_next(ui, next)
        });
        Panel::new("aurora-words", words).padding(0.).corner(ROUND).show(ctx, |ui| {
            ui.clip = ui.clip.intersect(words);
            surface(&mut ui.painter(), words);
            if open {
                self.inspector(ui);
                return;
            }
            text(ui, sub(words, 22., 16., words.width() - 70., 32.), tr("Lyrics"), 26., Weight::Bold, WHITE);
            if icon(ui, "grow", sub(words, words.width() - 46., 16., 32., 32.), Icon::Expand, tr("Expand player"), false) {
                self.v.fullscreen = true;
                self.show_mode(1)
            }
            if let Some(t) = &song {
                let body = Rect { min: words.min + vec2(18., 60.), max: words.max - vec2(14., 10.) };
                ui.clip = ui.clip.intersect(body);
                self.verse(ui, body, t, self.audio.position_ms, words.width() >= 440., false)
            }
        });
        left
    }

    /// The songs after the next one. A press plays that one.
    fn aurora_later(&mut self, ctx: &mut Context, a: Rect) {
        let fit = ((a.height() - 52.) / 48.).max(0.) as usize;
        let songs: Vec<_> = self.audio.upcoming.iter().skip(1).take(fit).map(|e| e.track.clone()).collect();
        if a.width() < 120. || songs.is_empty() {
            return;
        }
        let a = rect(a.left(), a.top(), a.width(), 52. + songs.len() as f32 * 48.);
        ctx.background().shadow(a, ROUND, 30., Color::black(0.3));
        Panel::new("aurora-later", a).padding(0.).corner(ROUND).show(ctx, |ui| {
            surface(&mut ui.painter(), a);
            text(ui, sub(a, 16., 14., a.width() - 32., 24.), tr("Queue"), 17., Weight::Bold, WHITE);
            for (n, t) in songs.iter().enumerate() {
                let b = sub(a, 8., 44. + n as f32 * 48., a.width() - 16., 46.);
                let (r, h) = hit(ui, ("later", n), b, &t.title);
                ui.painter().fill(b, 12., Color::white(0.08 * h));
                self.cover(ui, sub(b, 6., 4., 38., 38.), &t.art, false, Icon::Music);
                let by = t.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
                text(ui, sub(b, 52., 5., b.width() - 56., 18.), &t.title, 12.5, Weight::Semibold, WHITE);
                text(ui, sub(b, 52., 25., b.width() - 56., 16.), &by, 11., Weight::Regular, MUTED);
                if r.clicked() {
                    // The list starts at the second song in line.
                    self.play_next_up(ui.ctx, n + 1)
                }
            }
        });
    }

    /// The artwork with its upper right and lower left corners cut out.
    fn notched_art(&mut self, ui: &mut Ui, a: Rect, art: &ImageSet, cut_x: f32, cut_y: f32, notch: Vec2) {
        let loaded = self.art.picture(ui.ctx, &self.jobs, art, a.width().max(a.height()), self.extra.artwork);
        let Some((id, _, aspect)) = loaded else {
            ui.painter().fill(a, ROUND, Color::white(0.1));
            ui.ctx.request_repaint();
            return;
        };
        // Cropped like any cover, then each part takes its share of the picture.
        let ratio = a.width() / a.height();
        let aspect = aspect.max(0.01);
        let (uw, uh) = if aspect > ratio { (ratio / aspect, 1.) } else { (1., aspect / ratio) };
        let uv = |b: Rect| {
            rect(
                (1. - uw) * 0.5 + (b.left() - a.left()) / a.width() * uw,
                (1. - uh) * 0.5 + (b.top() - a.top()) / a.height() * uh,
                b.width() / a.width() * uw,
                b.height() / a.height() * uh,
            )
        };
        let tall = Rect { min: a.min, max: vec2(cut_x, notch.y) };
        let wide = Rect { min: vec2(notch.x, cut_y), max: a.max };
        let mut p = ui.painter();
        p.image(tall, ROUND, id, uv(tall), WHITE);
        p.image(wide, ROUND, id, uv(wide), WHITE);
        // Rounds the two inner corners: a square with a circle taken out of it.
        let r = 22.;
        // The squares reach a little into both parts, or their soft edges leave a hairline.
        let lap = 2.;
        let corners = [
            (rect(cut_x - lap, cut_y - r, r + lap, r + lap), vec2(cut_x + r, cut_y - r)),
            (rect(notch.x - r, notch.y - lap, r + lap, r + lap), vec2(notch.x - r, notch.y + r)),
        ];
        for (square, middle) in corners {
            let circle = Rect::from_center_size(middle, Vec2::splat(r * 2.));
            let mask = p.add_mask(circle, Corner::Capsule, true, Feather::default());
            p.with_mask(mask, |p| p.image(square, 0., id, uv(square), WHITE));
        }
    }

    fn aurora_next(&mut self, ui: &mut Ui, a: Rect) {
        let Some(t) = self.audio.upcoming.first().map(|e| e.track.clone()) else { return };
        let (r, h) = hit(ui, "next-up", a, tr("Next"));
        ui.painter().fill(a, Corner::Capsule, tone(0x1c0c36).fade(0.94));
        ui.painter().stroke(a, Corner::Capsule, 1.2, tone(0xa560ff).fade(0.4 + 0.5 * h));
        self.cover(ui, sub(a, 6., 6., 36., 36.), &t.art, true, Icon::Music);
        let room = (a.width() - 50. - 100.).max(40.);
        let by = t.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
        ui.in_rect("next-words", sub(a, 50., 0., room, a.height()), |ui| {
            ui.clip = ui.clip.intersect(sub(a, 50., 0., room, a.height()));
            text(ui, sub(a, 50., 6., room, 18.), &t.title, 13., Weight::Semibold, WHITE);
            text(ui, sub(a, 50., 26., room, 16.), &by, 11., Weight::Regular, MUTED);
        });
        text(ui, sub(a, a.width() - 90., 14., 66., 20.), tr("Next"), 13., Weight::Semibold, tone(0xc9a4ff));
        ui.painter().icon(vec2(a.right() - 16., a.center().y), 16., Icon::ChevronRight, WHITE);
        if r.clicked() {
            self.skip(1)
        }
    }

    /// The song at the left, the tools at the right, and the transport in the true middle.
    pub(crate) fn aurora_bar(&mut self, ui: &mut Ui, a: Rect) {
        let w = a.width();
        let mid = w * 0.5;
        let span = (w * 0.44).min(w - 640.).max(280.);
        let art = sub(a, 16., 14., 56., 56.);
        self.now_cover(ui, art);
        if hit(ui, "expand", art, tr("Expand player")).0.clicked() {
            self.expand_player()
        }
        self.track_line(ui, sub(a, 86., 21., (mid - span * 0.5 - 100.).min(300.), 42.), 14.5);
        self.transport(ui, vec2(a.left() + mid, a.top() + 30.), 0.95);
        if !self.audio.now_playing.as_ref().is_some_and(|t| t.narration.is_some()) {
            self.progress(ui, sub(a, mid - span * 0.5, 48., span, 30.));
        }
        let room = mid - span * 0.5 - 24.;
        let mut x = w - 50.;
        for (i, label, pane) in [(Icon::Queue, "Queue", Pane::Queue), (Icon::Connect, "Devices", Pane::Connect), (Icon::Lyrics, "Lyrics", Pane::Lyrics)] {
            if icon(ui, label, sub(a, x, 24., 36., 36.), i, tr(label), self.v.pane == pane) {
                if pane == Pane::Lyrics {
                    if self.v.expanded {
                        self.v.vibe_lyrics ^= true;
                    }
                    self.v.expanded = true
                } else {
                    // The page has the column that these open in.
                    self.v.expanded = false;
                    if matches!(self.route, Route::Home(_)) {
                        self.go(Route::library())
                    }
                    self.flip(pane)
                }
            }
            x -= 40.;
        }
        if room >= 250. {
            self.volume(ui, sub(a, x - 96., 25., 126., 34.))
        }
    }
}
