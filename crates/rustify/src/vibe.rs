//! The "Aesthetic" mode: the room takes the colour of the cover, a big clock, and huge words.
use super::*;
use crate::aurora::{choose_color, chosen, tone, BAR};

const THEMES: [(&str, u32); 14] = [("Auto", 0), ("Ascua", 0xff6a2b), ("Océano", 0x1fa2ff), ("Turquesa", 0x17c3a9), ("Violeta", 0x8b5cf6), ("Carmesí", 0xe8364f), ("Oro", 0xf2b92c), ("Plata", 0xaebdd6), ("Lima", 0x4fd12f), ("Cobre", 0xd98e78), ("Hora azul", 0x2f6fed), ("Nebulosa", 0xa23fd1), ("Perla", 0xd9defa), ("Degradado", 1)];
const STYLES: [(&str, &str); 3] = [("Clásico", "Carrusel y barra"), ("Cine", "Portada, cola y letra grande"), ("Escenario", "Reloj grande y controles flotantes")];

fn saved() -> std::path::PathBuf {
    rustify_core::user_data::data_dir().join("koldify").join("aesthetic")
}

/// The hour and date on this computer.
#[cfg(windows)]
fn now() -> (String, String) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut [u16; 8]);
    }
    let mut t = [0u16; 8];
    unsafe { GetLocalTime(&mut t) };
    let day = ["DOM", "LUN", "MAR", "MIÉ", "JUE", "VIE", "SÁB"][t[2] as usize % 7];
    let month = ["ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC"][(t[1] as usize + 11) % 12];
    (format!("{}:{:02}", t[4], t[5]), format!("{day} {} {month}", t[3]))
}
/// Elsewhere there is no clock to show without another library.
#[cfg(not(windows))]
fn now() -> (String, String) {
    (String::new(), String::new())
}

impl Desk {
    /// Whether the mode is on, and which colour it takes.
    pub fn vibe_choice(&mut self) -> (bool, usize) {
        *self.v.vibe.get_or_insert_with(|| {
            let s = std::fs::read_to_string(saved()).unwrap_or_default();
            let mut two = s.split(',');
            (two.next() == Some("1"), two.next().and_then(|n| n.trim().parse().ok()).unwrap_or(0))
        })
    }

    fn color_settings(&mut self, ui: &mut Ui) {
        let (mut hue, mut force) = chosen();
        section_title(ui, "Color de Koldify");
        let a = row(ui, 40.);
        let presets = [(0.743, 1.), (0.62, 1.), (0.52, 1.), (0.38, 0.8), (0.1, 1.), (0.99, 0.9), (0.91, 0.9), (0.74, 0.)];
        let (mut done, mut moving) = (false, false);
        for (n, (h, f)) in presets.into_iter().enumerate() {
            let b = sub(a, n as f32 * 42., 4., 32., 32.);
            let r = hit(ui, ("color", n), b, "Color").0;
            let old = (hue, force);
            choose_color(h, f, false);
            ui.painter().fill(b, Corner::Capsule, tone(0x8b2cf5));
            choose_color(old.0, old.1, false);
            if (hue - h).abs() < 0.005 && (force - f).abs() < 0.01 {
                ui.painter().stroke(b.expand(2.), Corner::Capsule, 2., WHITE);
            }
            if r.clicked() {
                (hue, force, done) = (h, f, true);
            }
        }
        for (name, value) in [("Tono", &mut hue), ("Intensidad", &mut force)] {
            let a = row(ui, 36.);
            text(ui, sub(a, 0., 8., 100., 20.), name, 13., Weight::Medium, WHITE);
            let w = (a.width() - 120.).min(360.);
            let r = ui.in_rect(name, sub(a, 110., 2., w, 32.), |ui| ui.add(Slider::new(value, 0.0..=1.0).width(w).tint(tone(0xa560ff))));
            moving |= r.held;
            done |= r.released || r.changed && !r.held;
        }
        choose_color(hue, force, done);
        // The art is painted again once the hand lets go.
        if done && !moving {
            self.v.pictures = None;
        }
    }

    pub fn vibe_settings(&mut self, ui: &mut Ui) {
        self.color_settings(ui);
        let (mut on, mut theme) = self.vibe_choice();
        let before = (on, theme);
        if self.setting_switch(ui, "Aesthetic", on) {
            on = !on;
        }
        if on {
            let a = row(ui, 72.);
            let w = (a.width() / 7.).min(104.);
            for (n, (name, _)) in THEMES.iter().enumerate() {
                if chip(ui, ("vibe", n), sub(a, (n % 7) as f32 * w, 2. + (n / 7) as f32 * 36., w - 6., 32.), name, 12., theme == n) {
                    theme = n;
                }
            }
        }
        if (on, theme) == before {
            return;
        }
        self.v.vibe = Some((on, theme));
        let _ = std::fs::create_dir_all(saved().parent().unwrap());
        let _ = std::fs::write(saved(), format!("{},{theme}", on as u8));
    }

    pub fn vibe(&mut self, ctx: &mut Context, g: ImageId) {
        let s = ctx.screen;
        let song = self.audio.now_playing.clone();
        let choice = self.vibe_choice().1;
        let tint = match THEMES.get(choice).map(|t| t.1) {
            // The last one walks slowly around the colours.
            Some(1) => {
                let turn = ctx.time as f32 * 0.05;
                let part = |shift: f32| (140. + 100. * (turn + shift).sin()) as u32;
                part(0.) << 16 | part(2.1) << 8 | part(4.2)
            }
            Some(color) if color != 0 => color,
            _ => song.as_ref().and_then(|t| t.color.or_else(|| self.art.color(&t.art))).unwrap_or(0xff6a2b),
        };
        let tint = Color::hex(tint);
        let (style, dimmed, photo) = self.room();
        let cover = song.as_ref().filter(|_| photo).and_then(|t| self.art.picture(ctx, &self.jobs, &t.art, 300., self.extra.artwork));
        if ctx.input.key(Key::Escape) {
            self.v.immersive = false;
        }
        let t = ctx.time as f32 * 0.25;
        let mut p = ctx.background();
        p.fill(s, 0., Color::hex(0x0c0c10));
        if let Some((id, _, _)) = cover {
            let side = s.width().max(s.height()) + 60.;
            let full = Rect::from_center_size(s.center(), Vec2::splat(side));
            // Copies a little apart, each weighing as much as the others, soften it.
            for k in 0..24 {
                let (turn, far) = (k as f32 * 2.4, 14. * (k as f32 / 23.).sqrt());
                p.image(full.translate(vec2(turn.cos() * far, turn.sin() * far)), 0., id, rect(0., 0., 1., 1.), Color::white(1. / (k + 1) as f32));
            }
        }
        let wash = if photo { 0.3 } else { 0.75 };
        p.gradient(s, 0., tint.fade(wash), Color::black(0.6), vec2(0.2, 1.));
        // Two lights that drift slowly behind everything.
        for (x, y, k) in [(0.25, 0.35, 1.), (0.8, 0.6, -1.)] {
            let at = vec2(s.width() * (x + 0.08 * (t * k).sin()), s.height() * (y + 0.08 * (t * k).cos()));
            p.image(Rect::from_center_size(at, Vec2::splat(s.width() * 0.6)), 0., g, rect(0., 0., 1., 1.), tint.fade(0.28));
        }
        let top = if cfg!(windows) && !self.v.immersive { 40. } else { 14. };
        let width = (s.width() - 40.).min(760.);
        let slim = (s.width() - 40.).min(660.);
        let nav = rect(s.center().x - width * 0.5, top, width, 52.);
        let player = rect(s.center().x - slim * 0.5, s.bottom() - BAR - 6., slim, 68.);
        for a in [nav, player] {
            p.shadow(a, Corner::Capsule, 30., Color::black(0.4));
            p.fill(a, Corner::Capsule, tint.fade(0.4));
            p.stroke(a, Corner::Capsule, 1.2, Color::white(0.3));
        }
        region(ctx, "vibe-nav", nav, |ui| {
            if icon(ui, "vibe-menu", sub(nav, 12., 8., 36., 36.), Icon::Palette, "Opciones", self.v.room_menu) {
                self.v.room_menu ^= true
            }
            self.history_buttons(ui, sub(nav, 52., 9., 68., 34.));
            if icon(ui, "vibe-full", sub(nav, nav.width() - 50., 8., 36., 36.), Icon::Expand, "Pantalla completa", self.v.immersive) {
                self.v.immersive ^= true
            }
            for (n, i, label, route) in [(0, Icon::Home, "Home", Route::home()), (1, Icon::Library, "Library", Route::library()), (2, Icon::Sliders, "Settings", Route::Settings)] {
                if icon(ui, label, sub(nav, nav.width() - 170. + n as f32 * 40., 8., 36., 36.), i, tr(label), false) {
                    self.v.expanded = false;
                    self.v.kind = None;
                    self.go(route)
                }
            }
        });
        let field = sub(nav, 128., 6., nav.width() - 306., 40.);
        region(ctx, "vibe-search", field, |ui| {
            self.v.bare_search = true;
            self.search_box(ui, field.width(), "Buscar en Koldify");
            self.v.bare_search = false;
        });
        // Typing leaves for the results, whose field takes over the cursor.
        if !self.v.expanded && matches!(self.route, Route::Search(_)) {
            self.v.focus_search = true;
        }

        if let Some(t) = &song {
            let played = &mut self.v.played;
            if played.last().is_none_or(|last| last.uri != t.uri) {
                let first = played.is_empty();
                // Going back to the song before turns the row the other way.
                let back = played.len() >= 2 && played[played.len() - 2].uri == t.uri;
                if back {
                    played.pop();
                } else {
                    played.push(Track::clone(t));
                    if played.len() > 12 {
                        played.remove(0);
                    }
                }
                if !first && !self.extra.reduce {
                    self.v.vibe_turn = (ctx.time, if back { -1. } else { 1. });
                }
            }
        }
        let passed = ((ctx.time - self.v.vibe_turn.0) / 0.55).clamp(0., 1.) as f32;
        let offset = self.v.vibe_turn.1 * (1. - passed).powi(3);
        if offset != 0. {
            ctx.request_repaint();
        }
        let area = Rect { min: vec2(30., nav.bottom() + 8.), max: vec2(s.right() - 30., player.top() - 16.) };
        let (clock, date) = now();
        let stage = Rect { min: vec2(area.left(), area.top() + 112.), max: area.max };
        let lyrics = self.v.vibe_lyrics;
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        region(ctx, "vibe-room", area, |ui| {
            center(ui, rect(s.center().x - 150., area.top(), 300., 18.), &date, 13., Weight::Bold, Color::white(0.8));
            center(ui, rect(s.center().x - 200., area.top() + 18., 400., 80.), &clock, 72., Weight::Bold, Color::white(0.72));
            let Some(t) = &song else {
                center(ui, stage, tr("Nothing playing"), 30., Weight::Bold, WHITE);
                return;
            };
            if style == 2 {
                self.vibe_stage(ui, stage, t, tint, lyrics);
                return;
            }
            if lyrics || style == 1 {
                let side = (area.width() * 0.24).min(stage.height() * 0.72);
                let card = rect(area.left() + 20., stage.center().y - side * 0.6, side, side * 1.2);
                if self.vibe_card(ui, ("vibe-now", 0), card, t, 0., tint) {
                    self.v.vibe_lyrics = false
                }
                // A ring of fine marks breathes behind the cover.
                let beat = (ui.ctx.time as f32 * 2.2).sin() * 0.5 + 0.5;
                let mut p = ui.painter();
                for n in 0..90 {
                    let turn = n as f32 / 90. * std::f32::consts::TAU;
                    let way = vec2(turn.cos(), turn.sin());
                    let long = 6. + 10. * ((n * 7 % 11) as f32 / 11.) * beat;
                    let from = card.center() + way * (side * 0.72);
                    p.line(from, from + way * long, 1.5, Color::white(0.14));
                }
                self.vibe_card(ui, ("vibe-ring", 0), card, t, 0., tint);
                if hit(ui, "vibe-back", card, tr("Back")).0.clicked() {
                    self.v.vibe_lyrics = false
                }
                let next: Vec<_> = self.audio.upcoming.iter().take(3).map(|e| e.track.clone()).collect();
                let rail = if style == 1 { (area.width() * 0.13).min(150.) } else { 0. };
                let words = Rect { min: vec2(card.right() + 56., stage.top()), max: stage.max - vec2(rail + 20., 0.) };
                if style == 1 {
                    for (n, song) in next.iter().enumerate() {
                        let z = rail * 0.82;
                        let b = rect(area.right() - z - 10., stage.top() + 20. + n as f32 * (z + 14.), z, z);
                        if b.bottom() < stage.bottom() && self.vibe_card(ui, ("vibe-rail", n), b, song, if dimmed { 0.55 } else { 0.15 }, tint) {
                            self.play_next_up(ui.ctx, n)
                        }
                    }
                } else {
                    // The songs to come, faintly behind the words.
                    for (n, song) in next.iter().take(2).enumerate() {
                        let z = stage.height() * (0.46 - 0.08 * n as f32);
                        let b = rect(words.center().x + n as f32 * z * 0.95 - z * 0.1, words.center().y - z * 0.62, z * 0.72, z);
                        if b.right() < area.right() {
                            self.cover(ui, b, &song.art, false, Icon::Music);
                            ui.painter().fill(b, cover_radius(b.width()), tint.lerp(Color::hex(0x000000), 0.6).fade(if dimmed { 0.9 } else { 0.74 }));
                        }
                    }
                }
                return self.vibe_words(ui, words, t, tint);
            }
            let h = (stage.height() * 0.94).min(area.width() * 0.4);
            let w = h * 0.68;
            // Songs before at the left; until there are some, later songs take their places.
            let next: Vec<_> = self.audio.upcoming.iter().take(4).map(|e| e.track.clone()).collect();
            let shown = |uri: &str| uri == t.uri || next.iter().take(2).any(|n| n.uri == uri);
            let mut before: Vec<(Track, Option<usize>)> = self.v.played.iter().rev().filter(|p| !shown(&p.uri)).take(2).map(|p| (p.clone(), None)).collect();
            before.extend(next.iter().enumerate().skip(2).map(|(i, n)| (n.clone(), Some(i))).take(2 - before.len()));
            // Where each card belongs: its place in the row, the song, and what a press plays.
            let mut cards: Vec<(i32, Track, Option<usize>)> = vec![(0, Track::clone(t), None)];
            cards.extend(before.into_iter().enumerate().map(|(n, (t, at))| (-(n as i32) - 1, t, at)));
            cards.extend(next.iter().take(2).enumerate().map(|(n, t)| (n as i32 + 1, t.clone(), Some(n))));
            cards.sort_by_key(|c| -c.0.abs());
            let place = |slot: f32| {
                let far = slot.abs().min(3.);
                let low = (far.floor() as usize).min(2);
                let mix = |v: [f32; 4]| v[low] + (v[low + 1] - v[low]) * (far - low as f32);
                let scale = mix([1., 0.82, 0.68, 0.55]);
                let x = stage.center().x + slot.signum() * w * mix([0., 0.92, 1.62, 2.2]);
                rect(x - w * scale * 0.5, stage.center().y - h * scale * 0.5, w * scale, h * scale)
            };
            for (slot, song, at) in cards {
                let moving = slot as f32 + offset;
                let key = ("vibe-card", (slot + 2) as usize);
                let pressed = if moving.abs() < 0.002 {
                    self.vibe_card(ui, key, place(0.), &song, 0., tint)
                } else {
                    let pressed = self.bent_card(ui, key, place(moving), &song, moving);
                    if dimmed && slot != 0 {
                        ui.painter().fill(place(moving).shrink(10.), 18., Color::black(0.4));
                    }
                    pressed
                };
                if !pressed {
                    continue;
                }
                match (slot, at) {
                    (0, _) => self.v.vibe_lyrics = true,
                    (_, Some(i)) => self.play_next_up(ui.ctx, i),
                    _ => self.skip(-1),
                }
            }
        });

        self.v.floating = [player, nav];
        Panel::new("player", player).padding(0.).corner(Corner::Capsule).show(ctx, |ui| self.vibe_bar(ui, player));
        if self.v.room_menu {
            let h = (s.height() - nav.bottom() - 16.).min(560.);
            let a = rect(nav.left(), nav.bottom() + 8., 290., h);
            Panel::new("vibe-options", a).padding(0.).corner(20.).show(ctx, |ui| self.room_options(ui, a, tint));
        }
        self.recent_searches(ctx);
        self.more_menu(ctx, width)
    }

    /// A tall cover with its name at the foot. True when pressed.
    fn vibe_card(&mut self, ui: &mut Ui, key: (&'static str, usize), a: Rect, t: &Track, dim: f32, tint: Color) -> bool {
        let (r, h) = hit(ui, key, a, &t.title);
        // It comes forward a little under the pointer.
        let a = a.expand(5. * h);
        ui.painter().shadow(a, 22., 40., if dim == 0. { tint.fade(0.85) } else { Color::black(0.55) });
        self.cover(ui, a, &t.art, false, Icon::Music);
        ui.painter().gradient(a, 22., Color::TRANSPARENT, Color::black(0.85), vec2(0., 1.));
        ui.painter().fill(a, 22., Color::black(dim * (1. - h)));
        ui.painter().stroke(a, 22., 1.5, Color::white(0.45));
        let by = t.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
        text(ui, sub(a, 14., a.height() - 52., a.width() - 28., 22.), &t.title, 16., Weight::Bold, WHITE);
        text(ui, sub(a, 14., a.height() - 28., a.width() - 28., 18.), &by, 12., Weight::Regular, Color::white(0.8));
        r.clicked()
    }

    /// A cover bent like a page of a curved row: taller at its outer edge.
    fn bent_card(&mut self, ui: &mut Ui, key: (&'static str, usize), a: Rect, t: &Track, side: f32) -> bool {
        let (r, h) = hit(ui, key, a, &t.title);
        let Some((id, _, _)) = self.art.picture(ui.ctx, &self.jobs, &t.art, a.height(), self.extra.artwork) else {
            ui.painter().fill(a, 18., Color::white(0.1));
            return r.clicked();
        };
        // The middle of a square cover, as tall and narrow as the card.
        let uw = (a.width() / a.height()).min(1.);
        let far = side.abs();
        let light = 1. - 0.28 * far.min(1.) - 0.14 * (far - 1.).max(0.) + 0.28 * h;
        let bend = far.min(1.);
        let tint = Color::hex(0x000000).lerp(WHITE, light.min(1.));
        ui.painter().shadow(a, 18., 34., Color::black(0.55));
        let count = (a.width() / 2.).ceil() as usize;
        let step = a.width() / count as f32;
        let edge = |x: f32| {
            let u = (x / a.width()).clamp(0., 1.);
            let out = if side > 0. { u } else { 1. - u };
            let tall = a.height() * (1. - 0.1 * bend + 0.2 * bend * out.powf(1.6));
            let near = x.min(a.width() - x).clamp(0., 18.);
            let round = 18. - (18f32 * 18. - (18. - near) * (18. - near)).max(0.).sqrt();
            (tall, round)
        };
        let mut p = ui.painter();
        for n in 0..count {
            let x = n as f32 * step;
            let (tall, round) = edge(x + step * 0.5);
            let part = rect(a.left() + x, a.center().y - tall * 0.5 + round, step + 0.8, tall - 2. * round);
            let uv = rect((1. - uw) * 0.5 + uw * x / a.width(), round / tall, uw * step / a.width(), 1. - 2. * round / tall);
            p.image(part, 0., id, uv, tint);
        }
        // A fine light around the shape, which also smooths its steps.
        let points: Vec<(f32, f32, f32)> = (0..=36).map(|n| {
            let x = a.width() * n as f32 / 36.;
            let (tall, round) = edge(x);
            (a.left() + x, a.center().y - tall * 0.5 + round, a.center().y + tall * 0.5 - round)
        }).collect();
        for two in points.windows(2) {
            p.line(vec2(two[0].0, two[0].1), vec2(two[1].0, two[1].1), 1.5, Color::white(0.4));
            p.line(vec2(two[0].0, two[0].2), vec2(two[1].0, two[1].2), 1.5, Color::white(0.4));
        }
        for end in [points[0], points[36]] {
            p.line(vec2(end.0, end.1), vec2(end.0, end.2), 1.5, Color::white(0.4));
        }
        let by = t.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
        for (dy, size, words, weight) in [(52., 14., t.title.as_str(), Weight::Bold), (30., 11.5, by.as_str(), Weight::Medium)] {
            let b = sub(a, 12., a.height() * 0.97 - dy, a.width() - 24., 20.);
            text(ui, b.translate(vec2(1., 1.5)), words, size, weight, Color::black(0.9));
            text(ui, b, words, size, weight, WHITE);
        }
        r.clicked()
    }

    /// The bar of the Aesthetic mode: transport, the song in its own capsule, three tools.
    fn vibe_bar(&mut self, ui: &mut Ui, a: Rect) {
        let w = a.width();
        if icon(ui, "vb-prev", sub(a, 18., 16., 36., 36.), Icon::Backward, tr("Previous"), false) {
            self.skip(-1)
        }
        let on = self.audio.is_playing();
        if icon(ui, "vb-play", sub(a, 58., 14., 40., 40.), if on { Icon::Pause } else { Icon::Play }, tr("Play"), false) {
            self.toggle()
        }
        if icon(ui, "vb-next", sub(a, 102., 16., 36., 36.), Icon::Forward, tr("Next"), false) {
            self.skip(1)
        }
        let song = sub(a, 150., 6., w - 290., 56.);
        ui.painter().fill(song, 14., Color::black(0.5));
        ui.painter().stroke(song, 14., 1., Color::white(0.18));
        let art = sub(song, 7., 7., 42., 42.);
        self.now_cover(ui, art);
        if hit(ui, "vb-art", art, tr("Lyrics")).0.clicked() {
            self.v.vibe_lyrics ^= true
        }
        if let Some(t) = self.audio.now_playing.clone() {
            let by = t.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
            text(ui, sub(song, 58., 3., song.width() - 68., 17.), &t.title, 12.5, Weight::Bold, WHITE);
            text(ui, sub(song, 58., 19., song.width() - 68., 15.), &by, 10.5, Weight::Regular, Color::white(0.7));
            if t.narration.is_none() {
                self.progress(ui, sub(song, 54., 30., song.width() - 60., 26.));
            }
        }
        let words = self.v.vibe_lyrics;
        for (n, i, label, pane) in [(0, Icon::Lyrics, "Lyrics", Pane::Lyrics), (1, Icon::Queue, "Queue", Pane::Queue), (2, Icon::Sliders, "Audio output", Pane::AudioOutput)] {
            if icon(ui, label, sub(a, w - 130. + n as f32 * 38., 16., 36., 36.), i, tr(label), n == 0 && words) {
                if n == 0 {
                    self.v.vibe_lyrics ^= true
                } else {
                    // These open in the column that the pages have.
                    self.v.expanded = false;
                    if matches!(self.route, Route::Home(_)) {
                        self.go(Route::library())
                    }
                    self.flip(pane)
                }
            }
        }
    }

    /// The line being sung, huge, each in its own style, between its neighbours.
    fn vibe_words(&mut self, ui: &mut Ui, a: Rect, song: &Track, tint: Color) {
        let key = Route::Lyrics(song.uri.clone());
        self.ensure(&key);
        let page = self.pages.get(&key).cloned();
        let lines = match page.as_deref() {
            Some(Page::Lyrics(l)) if l.sync_type != "UNSYNCED" && !l.lines.is_empty() => l,
            // Words without times, or none: the usual view says what there is.
            _ => return self.verse(ui, a, song, self.audio.position_ms, true, false),
        };
        let now = self.audio.position_ms.saturating_add_signed(self.extra.offset as i64 + crate::verse::LYRIC_LEAD_MS);
        let at = playback::active_line(lines, now);
        let i = at.unwrap_or(0);
        let line = &lines.lines[i];
        // Each new line rises into place.
        let t = if at.is_none() { 1. } else { (now.saturating_sub(line.start_ms) as f32 / 320.).min(1.) };
        let size = (a.width() * 0.09).clamp(30., 82.);
        let style = |size: f32, face: Option<&'static str>| TextStyle { face, ..TextStyle::new(size).weight(Weight::Bold).wrap(a.width()) };
        // Each line takes one of three looks.
        let mut parts = Vec::new();
        match i % 3 {
            0 => {
                let upper = line.words.to_uppercase();
                let (most, last) = upper.rsplit_once(' ').map_or((upper.clone(), None), |(m, _)| (m.to_owned(), line.words.rsplit(' ').next()));
                parts.push((most, style(size, Some("Impact")), Color::hex(0xffd84a)));
                if let Some(last) = last {
                    parts.push((last.to_owned(), style(size * 1.08, None), WHITE));
                }
            }
            1 => parts.push((line.words.clone(), style(size * 0.9, None), WHITE)),
            _ => parts.push((line.words.clone(), style(size * 0.96, Some("Georgia")), tint.lerp(WHITE, 0.8))),
        }
        let layouts: Vec<_> = parts.iter().map(|(words, style, color)| (ui.layout_text(words, style), *color)).collect();
        let high: f32 = layouts.iter().map(|(l, _)| l.size.y).sum();
        let small = |n: usize| lines.lines.get(n).map_or("", |l| l.words.as_str());
        let mut y = a.center().y - high * 0.5;
        if i > 0 {
            text(ui, rect(a.left(), y - 36., a.width(), 26.), small(i - 1), 20., Weight::Semibold, Color::white(0.6));
        }
        for (n, (layout, color)) in layouts.iter().enumerate() {
            // The parts come one after the other, rising.
            let t = ((t - n as f32 * 0.25) / 0.75).clamp(0., 1.);
            let pos = vec2(a.left(), y + (1. - t) * 28.);
            ui.painter().text(pos + vec2(0., 4.), layout, Color::black(0.45 * t));
            ui.painter().text(pos, layout, color.fade(t));
            y += layout.size.y;
        }
        text(ui, rect(a.left(), y + 10., a.width(), 26.), small(i + 1), 20., Weight::Semibold, Color::white(0.6));
    }

    fn room(&mut self) -> (u8, bool, bool) {
        if let Some(room) = self.v.room {
            return room;
        }
        let s = std::fs::read_to_string(saved().with_file_name("room")).unwrap_or_default();
        let n: Vec<u8> = s.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let room = (n.first().copied().unwrap_or(0), n.get(1) == Some(&1), n.get(2) != Some(&0));
        self.v.vibe_lyrics = n.get(3) == Some(&1);
        self.v.room = Some(room);
        room
    }

    /// The options of the mode: style, layout, other songs, colour and backdrop.
    fn room_options(&mut self, ui: &mut Ui, a: Rect, tint: Color) {
        ui.clip = ui.clip.intersect(a);
        ui.painter().fill(a, 20., tint.lerp(Color::hex(0x000000), 0.55).fade(0.95));
        ui.painter().stroke(a, 20., 1.2, Color::white(0.28));
        let (mut style, mut dimmed, mut photo) = self.room();
        let (on, mut theme) = self.vibe_choice();
        let before = (style, dimmed, photo, self.v.vibe_lyrics, theme);
        let w = a.width() - 28.;
        let head = |ui: &mut Ui, y: f32, s: &str| text(ui, sub(a, 14., y, w, 18.), s, 12., Weight::Bold, Color::white(0.75));
        head(ui, 12., "ESTILO DEL REPRODUCTOR");
        if icon(ui, "vibe-close", sub(a, a.width() - 38., 6., 28., 28.), Icon::Close, tr("Close"), false) {
            self.v.room_menu = false
        }
        for (n, (name, what)) in STYLES.iter().enumerate() {
            let b = sub(a, 14., 36. + n as f32 * 46., w, 42.);
            let (r, h) = hit(ui, ("vibe-style", n), b, name);
            ui.painter().fill(b, 12., Color::white(if style == n as u8 { 0.24 } else { 0.07 + 0.07 * h }));
            text(ui, sub(b, 12., 4., w - 20., 18.), name, 13., Weight::Bold, WHITE);
            text(ui, sub(b, 12., 22., w - 20., 16.), what, 11., Weight::Regular, Color::white(0.7));
            if r.clicked() {
                style = n as u8
            }
        }
        head(ui, 184., "Distribución");
        for (n, name) in ["Estándar", "Letras"].iter().enumerate() {
            if chip(ui, ("vibe-layout", n), sub(a, 118. + n as f32 * 80., 178., 76., 28.), name, 12., self.v.vibe_lyrics == (n == 1)) {
                self.v.vibe_lyrics = n == 1
            }
        }
        head(ui, 220., "Otras canciones");
        for (n, name) in ["Visibles", "Atenuadas"].iter().enumerate() {
            if chip(ui, ("vibe-others", n), sub(a, 118. + n as f32 * 80., 214., 76., 28.), name, 12., dimmed == (n == 1)) {
                dimmed = n == 1
            }
        }
        head(ui, 254., "Tema de color");
        let cell = w / 4.;
        for (n, (name, color)) in THEMES.iter().enumerate() {
            let b = sub(a, 14. + (n % 4) as f32 * cell, 276. + (n / 4) as f32 * 58., cell - 6., 52.);
            let (r, h) = hit(ui, ("vibe-theme", n), b, name);
            ui.painter().fill(b, 12., Color::black(0.3 - 0.15 * h));
            if theme == n {
                ui.painter().stroke(b, 12., 2., WHITE);
            }
            let dot = rect(b.center().x - 11., b.top() + 7., 22., 22.);
            if *color > 1 {
                ui.painter().fill(dot, Corner::Capsule, Color::hex(*color));
            } else {
                ui.painter().gradient(dot, Corner::Capsule, Color::hex(0xff5a5f), Color::hex(0x2f9bff), vec2(1., 1.));
            }
            center(ui, sub(b, 0., 33., b.width(), 14.), name, 9.5, Weight::Medium, WHITE);
            if r.clicked() {
                theme = n
            }
        }
        if chip(ui, "vibe-photo", sub(a, 14., 514., w, 32.), if photo { "Fondo con la portada: sí" } else { "Fondo con la portada: no" }, 12., photo) {
            photo = !photo
        }
        if (style, dimmed, photo, self.v.vibe_lyrics, theme) == before {
            return;
        }
        self.v.room = Some((style, dimmed, photo));
        self.v.vibe = Some((on, theme));
        let _ = std::fs::create_dir_all(saved().parent().unwrap());
        let _ = std::fs::write(saved(), format!("{},{theme}", on as u8));
        let _ = std::fs::write(saved().with_file_name("room"), format!("{style},{},{},{}", dimmed as u8, photo as u8, self.v.vibe_lyrics as u8));
    }

    /// The big clock, the song under it, and its words when asked for.
    fn vibe_stage(&mut self, ui: &mut Ui, a: Rect, t: &Track, tint: Color, lyrics: bool) {
        if lyrics {
            return self.vibe_words(ui, a.shrink2(vec2(a.width() * 0.16, 0.)), t, tint);
        }
        let z = (a.height() * 0.66).min(a.width() * 0.34);
        let card = rect(a.center().x - z * 0.5, a.center().y - z * 0.5, z, z);
        if self.vibe_card(ui, ("vibe-stage", 0), card, t, 0., tint) {
            self.v.vibe_lyrics = true
        }
    }
}
