//! The Spotify version of the window: a bar with the search on top, panels on black below it, and
//! the player along the bottom. Pages, menus and dialogs are shared with the glass version and look
//! at [`css::spotify`] where they differ.
use super::*;
use changes::Change;
use menus::Menu;
use pages::Head;
use rust_glass::{geometry::lerp, paint::Feather};
use shell::{PAGE_MIN, RAIL, SLIDE};

const TOP: f32 = 64.;
const BAR: f32 = 80.;
/// From the edge of the page panel to what is on it.
pub const SIDE: f32 = 24.;
const PANEL: Color = Color::hex(0x121212);
const RAISED: Color = Color::hex(0x1f1f1f);
const HOVERED: Color = Color::hex(0x2a2a2a);
const BLACK: Color = Color::hex(0);

/// Size of the cover in a page head that is `w` wide.
pub fn head_cover(w: f32) -> f32 {
    if w < 560. { 128. } else if w < 860. { 180. } else { 232. }
}
fn slab(id: &str, a: Rect) -> Panel {
    let plain = Material { tint: Some(PANEL), shadow: 0., ..Material::REGULAR };
    Panel::new(id, a).padding(0.).corner(8.).material(plain)
}

impl Desk {
    pub fn spotify_layout(&mut self, ctx: &mut Context) {
        let (t, s) = (self.look, ctx.screen);
        let gap = t.gap;
        self.v.library_typing = false;
        // Only Windows draws its title strip inside the window.
        let strip = if cfg!(windows) && !self.v.fullscreen { 34. } else { 0. };
        let song = self.audio.now_playing.clone();
        // Lyrics take the place of the page, everything else opens next to it.
        let side_open = !matches!(self.v.pane, Pane::None | Pane::Lyrics);
        if side_open {
            self.v.last_pane = self.v.pane;
        }
        let (edge, room) = self.fit_library(ctx, s.width() - 3. * gap - PAGE_MIN, side_open);
        let slide = |ctx: &mut Context, name: &str, on: bool| ctx.animate_bool(Id::new(name), on, SLIDE).clamp(0., 1.);
        let fold = slide(ctx, "library-fold", self.v.rail);
        let pane = slide(ctx, "inspector", side_open);
        let expand = slide(ctx, "expand", self.v.expanded);

        let (top, bottom) = (strip + TOP, s.bottom() - BAR);
        let h = bottom - top;
        let shelf = rect(gap, top, lerp(self.library_width(room), RAIL, fold), h);
        // Without room for a page next to it the side panel lies on top of the page.
        let covers = s.width() - RAIL - t.side - 4. * gap < PAGE_MIN;
        let side_top = lerp(top, strip + gap, expand);
        let side = Rect { min: vec2(s.right() - (t.side + gap) * pane, side_top), max: vec2(s.right() - (t.side + gap) * pane + t.side, lerp(bottom, s.bottom() - gap, expand)) };
        let right = if covers { s.right() } else { side.left() };
        let main = Rect { min: vec2(shelf.right() + gap, top), max: vec2(right - gap, bottom) };
        self.v.floating = [Rect { min: vec2(0., bottom), max: s.max }, if covers && side_open { side } else { Rect::default() }];

        if expand < 0.999 {
            self.top_bar(ctx, rect(0., strip, s.width(), TOP), 1. - expand);
            slab("library", shelf).presence(1. - expand).show(ctx, |ui| {
                ui.clip = ui.clip.intersect(shelf);
                if fold > 0.5 { self.spotify_rail(ui) } else { self.spotify_shelf(ui) }
            });
            self.library_edge(ctx, shelf, edge, room);
        } else {
            self.dj_button(rect(-99., -99., 32., 32.))
        }
        match song.as_ref().filter(|_| self.v.pane == Pane::Lyrics && expand < 0.999) {
            Some(song) => self.lyrics_page(ctx, main, song, 1. - expand),
            None => self.content(ctx, main.shrink2(vec2(SIDE, 0.)), (1. - expand * 2.).max(0.), (SIDE, 32.), (0., 0.), 1., 0.),
        }
        // After the page, whose scroll position it follows. It lies in the background all the same.
        self.page_panel(ctx, main, 1. - expand);
        self.v.page_targets = self.v.right_targets.len();
        if expand < 0.999 {
            let bar = self.v.floating[0];
            region(ctx, "player", bar, |ui| {
                ui.opacity = 1. - expand;
                self.spotify_bar(ui, bar)
            });
        }
        if expand > 0.001 {
            let color = self.cover_color(song.as_ref().map(|t| (&t.art, t.color)));
            ctx.background().gradient(s, 0., color.lerp(BLACK, 0.35).fade(expand), color.lerp(BLACK, 0.82).fade(expand), vec2(0., 1.));
            let right = if side_open { side.left() } else { s.right() };
            self.stage(ctx, Rect { min: vec2(SIDE, strip + 16.), max: vec2(right - SIDE, s.bottom() - 16.) }, expand)
        }
        if pane > 0.001 {
            slab("inspector", side).show(ctx, |ui| self.side_panel(ui));
        }
        self.recent_searches(ctx);
        self.library_menu(ctx);
        self.more_menu(ctx, f32::MAX)
    }
    /// The color Spotify picked for a cover, or its average, dark enough for white text.
    pub fn cover_color(&self, art: Option<(&ImageSet, Option<u32>)>) -> Color {
        let hex = art.and_then(|(art, color)| color.or_else(|| self.art.color(art))).unwrap_or(0x535353);
        let (hue, sat, value) = Color::hex(hex).to_hsv();
        Color::from_hsv(hue, sat, value.clamp(0.25, 0.62))
    }
    /// The panel under the page, tinted by the page down to where its songs begin.
    fn page_panel(&mut self, ctx: &mut Context, a: Rect, shown: f32) {
        let page = self.pages.get(&self.route).cloned();
        let art = match page.as_deref() {
            Some(Page::List(p)) => Some(&p.art),
            Some(Page::Album(p)) => Some(&p.art),
            Some(Page::Artist(p)) => Some(&p.art),
            Some(Page::Track(t)) => Some(&t.art),
            Some(Page::Show(p, _)) => Some(&p.show.art),
            Some(Page::Episode(e)) => Some(&e.art),
            Some(Page::User(p)) => Some(&p.image),
            _ => None,
        };
        let home = matches!(self.route, Route::Home(_));
        let (tint, head) = match (art, page.as_deref()) {
            (Some(_), Some(p)) if p.playback().is_some_and(|p| p.1 == LIKED) => (Color::hex(0x5038a0), SIDE * 2. + head_cover(a.width() - 2. * SIDE)),
            (Some(art), Some(p)) => (self.cover_color(Some((art, p.color()))), SIDE * 2. + head_cover(a.width() - 2. * SIDE)),
            _ if home => (self.cover_color(self.audio.now_playing.as_ref().map(|t| (&t.art, t.color))).lerp(PANEL, 0.45), 0.),
            _ => (PANEL, 0.),
        };
        let mut channel = |n: u8, v: f32| ctx.animate(Id::new(("page-tint", n)), v, Tuning::SMOOTH);
        let tint = Color::rgb(channel(0, tint.r), channel(1, tint.g), channel(2, tint.b));
        let scrolled = self.v.page_scroll;
        // In the background, which is below the page whichever of the two was drawn first.
        let mut p = ctx.background();
        p.fill(a, 8., PANEL.fade(shown));
        let inside = p.add_mask(a, 8., false, Feather::default());
        p.with_mask(inside, |p| {
            let mut shade = |y: f32, h: f32, from: Color, to: Color| {
                let b = sub(a, 0., y - scrolled, a.width(), h);
                if b.intersects(&a) {
                    p.gradient(b, 0., from.fade(shown), to.fade(shown), vec2(0., 1.))
                }
            };
            let half = tint.lerp(BLACK, 0.5);
            if head > 0. {
                shade(0., head, tint, half);
                shade(head, 232., half, PANEL)
            } else {
                shade(0., 332., tint, PANEL)
            }
        })
    }
    fn top_bar(&mut self, ctx: &mut Context, a: Rect, shown: f32) {
        region(ctx, "top-bar", a, |ui| {
            ui.opacity = shown;
            let w = a.width();
            self.history_buttons(ui, sub(a, 12., 16., 72., 32.));
            let field = (w * 0.36).clamp(220., 474.);
            let x = ((w - field - 56.) * 0.5).max(96.);
            let b = sub(a, x, 8., 48., 48.);
            let (r, h) = hit(ui, "Home", b, tr("Home"));
            let on = matches!(self.route, Route::Home(_));
            ui.painter().fill(b.expand(h), Corner::Capsule, RAISED.lerp(HOVERED, h));
            ui.painter().icon(b.center(), 24., Icon::Home, if on { text_color() } else { muted_color().lerp(text_color(), h) });
            if r.clicked() {
                self.visit(Route::home())
            }
            ui.in_rect("find", sub(a, x + 56., 8., field, 48.), |ui| {
                let usual = std::mem::replace(&mut ui.ctx.theme.control_height, 48.);
                self.search_box(ui, field, tr("What do you want to play?"));
                ui.ctx.theme.control_height = usual
            });
            let mut x = w - 44.;
            self.me(ui, sub(a, x, 16., 32., 32.));
            for (i, label, route) in [(Icon::Folder, "Local files", Route::Files), (Icon::Clock, "Recents", Route::Recents(0))] {
                x -= 40.;
                if icon(ui, label, sub(a, x, 14., 36., 36.), i, tr(label), self.route == route) {
                    self.visit(route)
                }
            }
            self.dj_button(sub(a, x - 42., 14., 36., 36.))
        })
    }
    fn spotify_shelf(&mut self, ui: &mut Ui) {
        let a = ui.available();
        let w = a.width() - 32.;
        let b = sub(a, 16., 12., w, 40.);
        let title = tr("Your Library");
        let name = ui.ctx.measure(title, 16., Weight::Bold).x + 36.;
        let (create, create_w) = (tr("Create"), ui.ctx.measure(tr("Create"), 14., Weight::Semibold).x + 48.);
        let words = w >= name + create_w + 8.;
        let size = if words { create_w } else { 32. };
        let (r, h) = hit(ui, "fold", sub(b, 0., 0., name.min(w - size - 8.), 40.), tr("Show covers only"));
        let c = muted_color().lerp(text_color(), h);
        ui.painter().icon(vec2(b.left() + 12., b.center().y), 24., Icon::Library, c);
        text(ui, sub(b, 32., 0., w - size - 40., 40.), title, 16., Weight::Bold, WHITE);
        if r.clicked() {
            self.fold_library(true)
        }
        let c = sub(b, w - size, 4., size, 32.);
        let pressed = if words { pill(ui, "create", c, create, Some(Icon::Plus), false) } else { icon(ui, "create", c, Icon::Plus, tr("Create playlist or folder"), false) };
        if pressed {
            self.popup(ui.ctx, Menu::Create)
        }
        let y = 72. + self.kinds(ui, sub(a, 16., 64., w, 28.));
        let c = sub(a, 16., y, w, 36.);
        if self.v.library_search {
            self.library_field(ui, sub(c, 0., 0., w - 76., 36.));
            if icon(ui, "close-search", sub(c, w - 68., 2., 32., 32.), Icon::Close, tr("Close"), false) {
                self.search_library(ui.ctx, false)
            }
        } else {
            if icon(ui, "search", sub(c, -4., 2., 32., 32.), Icon::Search, tr("Search in Library"), false) {
                self.search_library(ui.ctx, true)
            }
            let sort = LibrarySort::ALL[self.extra.library_sort as usize].1;
            right(ui, sub(c, 40., 0., w - 76., 36.), tr(sort), 14., Weight::Regular, MUTED)
        }
        self.sort_button(ui, sub(c, w - 32., 2., 32., 32.), tr("Sort and view"));
        self.items(ui, Rect { min: vec2(a.left(), a.top() + y + 40.), max: a.max }, false)
    }
    fn spotify_rail(&mut self, ui: &mut Ui) {
        let a = ui.available();
        let b = sub(a, a.width() * 0.5 - 20., 12., 40., 40.);
        if icon(ui, "unfold", b, Icon::Library, tr("Open library"), false) {
            self.fold_library(false)
        }
        self.items(ui, Rect { min: vec2(a.left(), a.top() + 60.), max: a.max }, true)
    }
    fn lyrics_page(&mut self, ctx: &mut Context, a: Rect, song: &Track, shown: f32) {
        let color = self.cover_color(Some((&song.art, song.color)));
        region(ctx, "lyrics-page", a, |ui| {
            ui.opacity = shown;
            ui.painter().fill(a, 8., color);
            let pad = if a.width() < 700. { 24. } else { 64. };
            self.verse(ui, a.shrink2(vec2(pad, 16.)), song, self.audio.position_ms, true, false);
            if icon(ui, "close-lyrics", sub(a, a.width() - 48., 12., 36., 36.), Icon::Close, tr("Close panel"), false) {
                self.v.pane = Pane::None
            }
        })
    }
    fn spotify_bar(&mut self, ui: &mut Ui, a: Rect) {
        let w = a.width();
        let speaking = self.audio.now_playing.as_ref().is_some_and(|t| t.narration.is_some());
        if speaking {
            self.v.seek = None;
        }
        let side = w * 0.3;
        let art = sub(a, 12., 12., 56., 56.);
        self.now_cover(ui, art);
        let r = hit(ui, "expand", art, tr("Expand player")).0;
        if r.clicked() {
            self.expand_player()
        } else if r.secondary_clicked {
            self.song_menu(ui.ctx)
        }
        self.track_line(ui, sub(a, 80., 20., side - 88., 42.), 14.);
        let mid = (w * 0.4).min(722.);
        self.transport(ui, vec2(a.center().x, a.top() + 27.), 0.78);
        if !speaking {
            self.progress(ui, sub(a, (w - mid) * 0.5, 45., mid, 32.));
        }
        // The volume slider takes 134 more pixels from the right-hand tools, so
        // only draw it when the timeline still clears them by a small gap.
        let loud = w - 348. - (w + mid) * 0.5 >= 8.;
        let mut x = w - 44.;
        self.more_button(ui, sub(a, x, 23., 34., 34.), loud);
        x -= 34.;
        if icon(ui, "full-screen", sub(a, x, 23., 34., 34.), Icon::ArrowsOut, tr("Full screen"), false) {
            self.full_screen()
        }
        if loud {
            x -= 134.;
            self.volume(ui, sub(a, x, 23., 128., 34.))
        }
        for (i, label, pane) in [(Icon::Connect, "Devices", Pane::Connect), (Icon::MusicQueue, "Queue", Pane::Queue), (Icon::Lyrics, "Lyrics", Pane::Lyrics), (Icon::TrackDetails, "Song details", Pane::Details)] {
            x -= 34.;
            if icon(ui, label, sub(a, x, 23., 34., 34.), i, tr(label), self.v.pane == pane) {
                self.flip(pane)
            }
        }
    }
    /// What is open next to the page: the song that plays, the queue, or devices.
    fn side_panel(&mut self, ui: &mut Ui) {
        let a = ui.available();
        ui.clip = ui.clip.intersect(a);
        let pane = self.v.last_pane;
        let title = match pane {
            Pane::Queue => tr("Queue").to_string(),
            Pane::Connect => tr("Devices").into(),
            Pane::AudioOutput => tr("Audio output").into(),
            _ if self.audio.context_label.is_empty() => tr("Now playing").into(),
            _ => self.audio.context_label.clone(),
        };
        let head = sub(a, 16., 12., a.width() - 32., 36.);
        text(ui, sub(head, 0., 0., head.width() - 40., 36.), &title, 16., Weight::Bold, WHITE);
        if icon(ui, "close", sub(head, head.width() - 32., 2., 32., 32.), Icon::Close, tr("Close panel"), false) {
            self.v.pane = Pane::None
        }
        ui.in_rect(("pane", pane as u8), Rect { min: a.min + vec2(16., 56.), max: a.max - vec2(16., 0.) }, |ui| {
            ui.spacing = 12.;
            match pane {
                Pane::Queue => self.queue(ui),
                Pane::Connect => self.connect_pane(ui),
                Pane::AudioOutput => self.devices(ui),
                _ => self.now_playing_view(ui),
            }
        })
    }
    fn now_playing_view(&mut self, ui: &mut Ui) {
        let Some(song) = self.audio.now_playing.clone() else {
            state(ui, Icon::Music, tr("Nothing playing"), tr("Details appear when a song plays"), None);
            return;
        };
        let lead = song.artists.iter().find(|a| a.uri.starts_with("spotify:artist:")).map(|a| Route::item(&a.uri));
        if let Some(r) = &lead {
            self.ensure(r)
        }
        ScrollArea::new().id("now").show(ui, |ui| {
            ui.spacing = 0.;
            let w = ui.available_width();
            let a = row(ui, w);
            self.now_art(ui, a);
            if hit(ui, "show", a, tr("Expand player")).0.clicked() {
                self.expand_player()
            }
            ui.space(16.);
            let l = clamp(ui, if song.title.is_empty() { tr("Untitled") } else { &song.title }, 24., Weight::Bold, w - 44., 2);
            let a = row(ui, l.size.y);
            ui.painter().text(a.min, &l, text_color());
            self.heart(ui, "like", sub(a, w - 34., a.height() * 0.5 - 17., 34., 34.), &song, 1.);
            let a = row(ui, 26.);
            self.artist_line(ui, ui.make_id("by"), a, &song, 16.);
            ui.space(24.);
            if let Some(Page::Artist(p)) = lead.and_then(|r| self.pages.get(&r).cloned()).as_deref() {
                self.artist_card(ui, p);
                ui.space(16.)
            }
            if !song.artists.is_empty() {
                let linked = song.uri.starts_with("spotify:track:") as u8 as f32;
                let a = row(ui, 60. + 44. * song.artists.len() as f32 + 26. * linked);
                ui.painter().fill(a, 8., RAISED);
                ui.in_rect("people", a.shrink(16.), |ui| {
                    ui.spacing = 0.;
                    self.people(ui, &song)
                });
                ui.space(16.)
            }
            if let Some(item) = self.audio.upcoming.first().cloned() {
                let a = row(ui, 116.);
                ui.painter().fill(a, 8., RAISED);
                text(ui, sub(a, 16., 12., w - 140., 24.), tr("Next in queue"), 16., Weight::Bold, WHITE);
                let more = ui.ctx.measure(tr("Open queue"), 14., Weight::Bold).x + 1.;
                if link_text_ex(ui, "open-queue", sub(a, w - 16. - more, 12., more, 24.), tr("Open queue"), 14., Weight::Bold, MUTED).0 {
                    self.v.pane = Pane::Queue
                }
                let b = sub(a, 8., 44., w - 16., 64.);
                let (r, h) = hit(ui, "next", b, &item.track.title);
                ui.painter().fill(b, 4., Color::white(0.1 * h));
                self.cover(ui, sub(b, 8., 8., 48., 48.), &item.track.art, false, Icon::Music);
                text(ui, sub(b, 68., 11., w - 100., 22.), &item.track.title, 16., Weight::Regular, WHITE);
                text(ui, sub(b, 68., 34., w - 100., 18.), i18n::label(&item.track.artist_names), 14., Weight::Regular, MUTED);
                if r.clicked() {
                    self.play_next_up(ui.ctx, 0)
                }
                ui.space(16.)
            }
        })
    }
    fn artist_card(&mut self, ui: &mut Ui, p: &ArtistPage) {
        let w = ui.available_width();
        let photo = w * 0.72;
        let bio = strip_html(&p.bio);
        let bio = (!bio.is_empty()).then(|| clamp(ui, &bio, 14., Weight::Regular, w - 32., 3));
        let a = row(ui, photo + 96. + bio.as_ref().map_or(0., |l| l.size.y + 8.));
        ui.painter().fill(a, 8., RAISED);
        let pic = sub(a, 0., 0., w, photo);
        self.cover(ui, pic, &p.art, false, Icon::User);
        ui.painter().gradient(sub(a, 0., 0., w, 72.), 8., Color::black(0.6), Color::black(0.), vec2(0., 1.));
        text(ui, sub(a, 16., 14., w - 32., 24.), tr("About the artist"), 16., Weight::Bold, WHITE);
        if hit(ui, "about", pic, tr("About the artist")).0.clicked() {
            self.open_artist_modal(&p.uri, ui.ctx.time)
        }
        let b = sub(a, 16., photo + 16., w - 32., 64.);
        let on = self.saved(&p.uri);
        let label = if on { tr("Following") } else { tr("Follow") };
        let size = ui.ctx.measure(label, 14., Weight::Bold).x + 32.;
        let listeners = tf("{count} monthly listeners", &[("count", &format_count(p.monthly_listeners))]);
        if link_text_ex(ui, "artist", sub(b, 0., 4., b.width() - size - 12., 24.), &p.name, 16., Weight::Bold, WHITE).0 {
            self.open(ui.ctx, &p.uri)
        }
        text(ui, sub(b, 0., 38., b.width(), 20.), &listeners, 14., Weight::Regular, MUTED);
        let c = sub(b, b.width() - size, 0., size, 32.);
        if outline(ui, "follow", c, label) {
            let item = LibraryItem { name: p.name.clone(), uri: p.uri.clone(), kind: LibraryKind::Artist, art: p.art.clone(), ..Default::default() };
            self.change(ui.ctx, Change::Save(item, !on))
        }
        if let Some(l) = bio {
            ui.painter().text(vec2(b.left(), b.bottom() + 4.), &l, muted_color())
        }
    }

    // ----- page heads -----

    /// Cover, kind and name of a page, the name as large as it fits. Returns the `below` points
    /// under the name.
    pub fn poster(&mut self, ui: &mut Ui, (art, round, fallback): (&ImageSet, bool, Icon), kind: &str, title: &str, verified: bool, below: f32) -> Rect {
        let z = head_cover(ui.available_width());
        let a = row(ui, z);
        self.hero_cover(ui, sub(a, 0., 0., z, z), art, round, fallback);
        let b = Rect { min: vec2(a.left() + z + 24., a.top()), max: a.max };
        let w = b.width();
        let sizes = if z > 200. { [96., 72., 48.] } else if z > 140. { [64., 48., 32.] } else { [40., 32., 24.] };
        let one = sizes.into_iter().find(|s| ui.ctx.measure(title, *s, Weight::Black).x <= w);
        let l = clamp(ui, title, one.unwrap_or(sizes[2]), Weight::Black, w, if one.is_some() { 1 } else { 2 });
        let y = a.bottom() - below - l.size.y;
        ui.painter().text(vec2(b.left(), y.round()), &l, text_color());
        let mut x = 0.;
        if verified {
            verified_badge(ui, vec2(b.left() + 11., y - 12.), 22.);
            x = 30.
        }
        text(ui, rect(b.left() + x, y - 24., w - x, 24.), kind, 14., Weight::Medium, WHITE);
        rect(b.left(), a.bottom() - below, w, below)
    }
    pub fn spotify_head(&mut self, ui: &mut Ui, h: &Head, order: Option<&[usize]>) {
        let uri = h.rows.uri;
        let kind = match uri.split(':').nth(1) {
            Some("album") => tr("Album"),
            Some("artist") => tr("Artist"),
            Some("show") => tr("Podcast"),
            Some("track") => tr("Song"),
            _ => tr("Playlist"),
        };
        let w = ui.available_width() - head_cover(ui.available_width()) - 24.;
        let about = (!h.text.is_empty() && kind == tr("Playlist")).then(|| clamp(ui, &h.text, 14., Weight::Regular, w, 2));
        let tall = about.as_ref().map_or(0., |l| l.size.y + 6.);
        let icon = if h.liked { Icon::Heart } else { Icon::Music };
        let b = self.poster(ui, (h.art, h.round, icon), kind, h.title, h.verified, 32. + tall);
        if let Some(l) = about {
            ui.painter().text(b.min + vec2(0., 4.), &l, muted_color())
        }
        let line = sub(b, 0., b.height() - 26., w, 24.);
        let mut x = 0.;
        if !h.artists.is_empty() {
            let names: Vec<_> = h.artists.iter().map(|a| a.name.as_str()).collect();
            x = ui.ctx.measure(&names.join(", "), 14., Weight::Bold).x.min(w * 0.6);
            let t = Track { artists: h.artists.to_vec(), ..Default::default() };
            self.artist_line_in(ui, ui.make_id("by"), sub(line, 0., 0., x + 2., 24.), &t, 14., Weight::Bold, WHITE);
        } else if !h.owner.is_empty() {
            x = ui.ctx.measure(h.owner, 14., Weight::Bold).x.min(w * 0.6);
            if link_text_ex(ui, "owner", sub(line, 0., 0., x + 1., 24.), h.owner, 14., Weight::Bold, WHITE).0 {
                self.go(Route::User(format!("spotify:user:{}", h.owner_id)))
            }
        }
        let more = if x > 0. && !h.facts.is_empty() { " • " } else { "" };
        text(ui, sub(line, x, 0., w - x, 24.), &format!("{more}{}", h.facts.join(" • ")), 14., Weight::Regular, WHITE);
        ui.space(SIDE * 2.);
        let a = row(ui, 56.);
        self.v.head_actions = a;
        self.actions(ui, a, h, order);
        ui.space(12.)
    }
}
