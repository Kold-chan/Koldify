//! The library: the column that is always there, its cover grid, track tables, local files and settings.
use super::*;
use menus::Menu;
use rust_glass::widgets::scroll::{scroll_offset, scroll_to, set_scroll_offset};
use std::rc::Rc;

/// Library filters. At most four choices; none selected means everything.
pub const KINDS: [&str; 6] = ["Playlists", "Albums", "Artists", "Podcasts", "Audiobooks", "Folders"];
/// Height of an entry in the column: with its cover, as a line of text, and as a cover in the rail.
const ITEM: f32 = 46.;
const LINE: f32 = 30.;
const RAIL_ITEM: f32 = 54.;
/// Widths that covers in the column come close to, with a name below them and without.
const COVER: f32 = 124.;
const SMALL_COVER: f32 = 80.;
const SHORTCUTS: [(&str, &str); 15] = [
    ("Space", "Play or pause"),
    ("Ctrl ← →", "Previous or next"),
    ("Shift ← →", "5 seconds back or ahead"),
    ("Ctrl S", "Shuffle"),
    ("Ctrl R", "Repeat"),
    ("Ctrl ↑ ↓", "Volume"),
    ("M", "Mute"),
    ("Ctrl K", "Search"),
    ("Alt ← →", "Back or forward"),
    ("L", "Lyrics"),
    ("Q", "Queue"),
    ("F11", "Full screen"),
    ("Esc", "Close"),
    ("Ctrl + −", "Zoom"),
    ("Ctrl 0", "Default size"),
];

/// A filtered and sorted library, kept until something it is made of changes.
pub struct Found {
    page: Arc<Page>,
    /// How many pages there were for a search. The folders it looks into are among them.
    pages: usize,
    kind: Option<usize>,
    sort: LibrarySort,
    q: String,
    items: Rc<Vec<LibraryItem>>,
}
/// How an entry is drawn: a line of text, a cover next to two lines, or just a cover this large.
#[derive(Clone, Copy)]
enum Shape {
    Line,
    Row,
    Cover(f32),
}
/// A track table.
pub struct Rows<'a> {
    pub name: &'a str,
    pub uri: &'a str,
    pub tracks: &'a [Track],
    /// Row order into `tracks`, when the listener sorted the list.
    pub order: Option<&'a [usize]>,
    /// Set for the listener's own playlist: its rows can be moved and removed from the menu.
    pub own: Option<&'a PlaylistPage>,
    pub limit: usize,
    /// Album pages leave covers out, they would all be the same.
    pub art: bool,
}
pub fn item_route(i: &LibraryItem) -> Option<Route> {
    match i.kind {
        LibraryKind::YourEpisodes => Some(Route::item(&format!("spotify:playlist:{YOUR_EPISODES_PLAYLIST_ID}"))),
        LibraryKind::Folder => Some(Route::Library(i.uri.clone())),
        _ => Route::link(&i.uri),
    }
}
/// "Album, Vera Lund": the kind first, then whatever is known.
pub fn item_line(i: &LibraryItem) -> String {
    use LibraryKind::*;
    let raw_kind = match i.kind {
        Playlist => "Playlist",
        Album => "Album",
        Artist => "Artist",
        Show | YourEpisodes | Episode => "Podcast",
        Audiobook => "Audiobook",
        Folder => "Folder",
        LikedSongs | Other => "",
    };
    let kind = tr(raw_kind);
    let count = i.count.filter(|_| i.kind == LikedSongs && i.subtitle.is_empty()).map(|n| {
        let count = n.to_string();
        if n == 1 {
            tf("{count} song", &[("count", &count)])
        } else {
            tf("{count} songs", &[("count", &count)])
        }
    });
    let more = count.as_deref().unwrap_or(&i.subtitle);
    // Spotify repeats the kind for artists, in English whichever language Rustify speaks.
    let more = if more == kind || more == raw_kind || !readable(more) { "" } else { i18n::label(more) };
    [kind, more].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(if css::spotify() { " • " } else { ", " })
}
/// Owners who never chose a name come as a generated id, which tells a reader nothing.
pub fn readable(name: &str) -> bool {
    let generated = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    !(name.len() >= 20 && name.bytes().all(generated) && name.bytes().any(|b| b.is_ascii_digit()))
}
fn item_icon(i: &LibraryItem) -> Icon {
    match i.kind {
        LibraryKind::LikedSongs => Icon::Heart,
        LibraryKind::Folder => Icon::Folder,
        LibraryKind::Artist => Icon::User,
        LibraryKind::Show | LibraryKind::YourEpisodes | LibraryKind::Episode => Icon::Mic,
        _ => Icon::Music,
    }
}
fn item_card(i: &LibraryItem) -> Card {
    let round = i.kind == LibraryKind::Artist;
    let uri = item_route(i).map_or_else(|| i.uri.clone(), |r| r.uri().to_owned());
    let title = item_title(&i.uri, &i.name).to_owned();
    Card { uri, kind: if round { EntityKind::Artist } else { EntityKind::Other }, title, subtitle: item_line(i), art: i.art.clone(), color: i.color, round, track: None }
}
/// Whether an entry belongs under `kind`, an index into [`KINDS`]. Folders hold playlists, so
/// they are under both.
fn fits(i: &LibraryItem, kind: usize) -> bool {
    use LibraryKind::*;
    match kind {
        0 => matches!(i.kind, Playlist | LikedSongs | Folder),
        1 => i.kind == Album,
        2 => i.kind == Artist,
        3 => matches!(i.kind, Show | YourEpisodes | Episode),
        4 => i.kind == Audiobook,
        _ => i.kind == Folder,
    }
}
/// The later of the days an entry was played and saved.
fn used(i: &LibraryItem) -> &str {
    if i.played_at > i.added_at { &i.played_at } else { &i.added_at }
}
/// Sorts by creator: what is yours, then everybody else by name, then what has no creator.
fn creator(i: &LibraryItem) -> (u8, String, String) {
    let by = match i.kind {
        LibraryKind::LikedSongs | LibraryKind::YourEpisodes => "You",
        LibraryKind::Artist => &i.name,
        LibraryKind::Folder => "",
        _ => Some(&*i.subtitle).filter(|s| readable(s)).unwrap_or_default(),
    };
    (if by == "You" { 0 } else if by.is_empty() { 2 } else { 1 }, by.to_lowercase(), i.name.to_lowercase())
}
/// Entries of one kind that match `q`, sorted, pinned ones first.
fn filter<'a>(all: impl Iterator<Item = &'a LibraryItem>, kind: Option<usize>, q: &str, sort: LibrarySort) -> Vec<LibraryItem> {
    let q = q.trim().to_lowercase();
    let mut seen = HashSet::new();
    let mut out: Vec<_> = all
        .filter(|i| {
            // Every artist has the subtitle "Artist", so it says nothing about a match.
            kind.is_none_or(|k| fits(i, k)) && (q.is_empty() || i.name.to_lowercase().contains(&q) || i.kind != LibraryKind::Artist && i.subtitle.to_lowercase().contains(&q))
        })
        .filter(|i| q.is_empty() || seen.insert(&i.uri))
        .cloned()
        .collect();
    // All of these are stable: what has no date keeps the order Spotify sent.
    match sort {
        LibrarySort::Recents => out.sort_by(|a, b| used(b).cmp(used(a))),
        LibrarySort::Added => out.sort_by(|a, b| b.added_at.cmp(&a.added_at)),
        LibrarySort::Name => out.sort_by_cached_key(|i| i.name.to_lowercase()),
        LibrarySort::Creator => out.sort_by_cached_key(creator),
    }
    // Liked Songs and Your Episodes were never saved on a day, and would end up last for it.
    let undated = |i: &LibraryItem| {
        matches!(i.kind, LibraryKind::LikedSongs | LibraryKind::YourEpisodes)
            && match sort {
                LibrarySort::Recents => used(i).is_empty(),
                LibrarySort::Added => i.added_at.is_empty(),
                _ => false,
            }
    };
    out.sort_by_key(|i| (!i.pinned, !undated(i)));
    out
}

impl Desk {
    /// What the column and the library page show, or the `whole` library for the rail.
    pub fn found(&mut self, whole: bool) -> Option<Rc<Vec<LibraryItem>>> {
        // Folded, the field of the library is gone, and so is what it filtered.
        let q = if whole { "" } else { self.library_filter() }.to_owned();
        self.sorted(whole as usize, &Route::library(), self.v.kind.filter(|_| !whole), q)
    }
    /// What the library is searched for. The field on top of the Spotify version leaves it alone.
    fn library_filter(&self) -> &str {
        match () {
            _ if self.v.library_search && !self.v.rail => &self.v.library_query,
            _ if css::spotify() => "",
            _ => &self.v.query,
        }
    }
    fn sorted(&mut self, slot: usize, route: &Route, kind: Option<usize>, q: String) -> Option<Rc<Vec<LibraryItem>>> {
        let page = self.pages.get(route)?.clone();
        let sort = self.extra.library_sort;
        let search = !q.trim().is_empty();
        let pages = if search { self.pages.len() } else { 0 };
        if let Some(f) = self.v.found[slot].as_ref().filter(|f| Arc::ptr_eq(&f.page, &page) && (f.pages, f.kind, f.sort) == (pages, kind, sort) && f.q == q) {
            return Some(f.items.clone());
        }
        // A search looks into folders too. Those that are not loaded yet join in when they arrive.
        let (mut lists, mut n, mut seen) = (vec![page.clone()], 0, HashSet::new());
        while search && n < lists.len() {
            if let Page::Library(l) = &*lists[n].clone() {
                for i in l.items.iter().filter(|i| i.kind == LibraryKind::Folder && seen.insert(i.uri.clone())) {
                    let folder = Route::Library(i.uri.clone());
                    if self.errors.contains_key(&folder) && !self.loading.contains_key(&folder) {
                        self.errors.remove(&folder);
                        self.reload(folder.clone());
                    } else {
                        self.ensure(&folder);
                    }
                    lists.extend(self.pages.get(&folder).cloned())
                }
            }
            n += 1
        }
        let all = lists.iter().flat_map(|p| match &**p {
            Page::Library(l) => &l.items[..],
            _ => &[],
        });
        let items = Rc::new(filter(all, kind, &q, sort));
        self.v.found[slot] = Some(Found { page, pages, kind, sort, q, items: items.clone() });
        Some(items)
    }
    fn places(&self) -> [(Icon, &'static str, Route, bool); 3] {
        [
            (Icon::Home, "Home", Route::home(), matches!(self.route, Route::Home(_))),
            (Icon::Clock, "Recents", Route::Recents(0), matches!(self.route, Route::Recents(_))),
            (Icon::Folder, "Local files", Route::Files, self.route == Route::Files),
        ]
    }
    pub fn visit(&mut self, route: Route) {
        let index = sidebar_index(&route).unwrap_or_default();
        self.navigate_side(route, index)
    }
    pub fn fold_library(&mut self, fold: bool) {
        if self.v.library_narrow {
            self.v.library_open = !fold;
        }
        if fold {
            self.v.searching = false;
        }
        if self.extra.compact != fold {
            self.extra.compact = fold;
            self.save()
        }
    }
    /// The library column: search, places, and everything saved.
    pub fn shelf(&mut self, ui: &mut Ui) {
        let a = ui.available();
        let w = a.width() - 32.;
        self.history_buttons(ui, sub(a, 8., 12., 68., 36.));
        let dj = self.dj_access == Some(true);
        self.dj_button(sub(a, a.width() - 90., 13., 34., 34.));
        if self.can_mini_player()
            && icon(
                ui,
                "mini",
                sub(a, a.width() - if dj { 124. } else { 90. }, 13., 34., 34.),
                Icon::ArrowsIn,
                tr("Mini player"),
                false,
            )
        {
            self.v.mini_requested = true;
        }
        self.me(ui, sub(a, a.width() - 46., 15., 30., 30.));
        ui.in_rect("find", sub(a, 16., 60., w, 36.), |ui| {
            let hint = if w < 250. { tr("Search") } else { tr("Search library and Spotify") };
            self.search_box(ui, w, hint)
        });
        let b = sub(a, 16., 108., w, 48.);
        let cell = (w - 8.) / 3.;
        for (n, (i, label, route, on)) in self.places().into_iter().enumerate() {
            let c = sub(b, n as f32 * (cell + 4.), 0., cell, 48.);
            let (r, h) = hit(ui, label, c, tr(label));
            let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SNAP);
            let color = muted_color().lerp(WHITE, h.max(t));
            ui.painter().fill(c, 14., Color::white(0.13 * t + 0.07 * h * (1. - t)));
            ui.painter().icon(vec2(c.center().x, c.top() + 17.), 18., i, color);
            center(ui, sub(c, 0., 27., cell, 16.), tr(label), 12., Weight::Medium, color);
            if r.clicked() {
                self.visit(route)
            }
        }
        let b = sub(a, 16., 172., w, 28.);
        let library = tr("Library");
        let name = ui.ctx.measure(library, 17., Weight::Bold).x;
        text(ui, sub(b, 0., 0., name + 4., 28.), library, 17., Weight::Bold, WHITE);
        if icon(ui, "fold", sub(b, name + 4., 0., 28., 28.), Icon::Sidebar, tr("Show covers only"), false) {
            self.fold_library(true)
        }
        if icon(ui, "search", sub(b, w - 92., 0., 28., 28.), Icon::Search, tr("Search in Library"), self.v.library_search) {
            self.search_library(ui.ctx, !self.v.library_search)
        }
        self.sort_button(ui, sub(b, w - 60., 0., 28., 28.), tr("Sort and view"));
        if icon(ui, "create", sub(b, w - 28., 0., 28., 28.), Icon::Plus, tr("Create playlist or folder"), false) {
            self.popup(ui.ctx, Menu::Create)
        }
        let mut y = 208.;
        if self.v.library_search {
            self.library_field(ui, sub(a, 16., y, w, 36.));
            y += 46.
        }
        let kinds = self.kinds(ui, sub(a, 16., y, w, 28.));
        self.items(ui, Rect { min: vec2(a.left(), a.top() + y + 8. + kinds), max: a.max }, false)
    }
    /// The search field of the library alone.
    pub fn library_field(&mut self, ui: &mut Ui, a: Rect) {
        let r = ui.in_rect("library-find", a, |ui| ui.add(TextEdit::new(&mut self.v.library_query).search().hint(tr("Name or creator")).width(a.width())));
        ui.ctx.access_label(r.id, tr("Library search"));
        if std::mem::take(&mut self.v.library_focus) {
            ui.ctx.set_focus(Some(r.id))
        }
        self.v.library_typing = r.focused;
        self.v.editing |= r.focused
    }
    /// Opens or closes the search of the library alone. It leaves the page next to it as it is.
    pub fn search_library(&mut self, ctx: &mut Context, on: bool) {
        self.v.library_search = on;
        self.v.library_focus = on;
        // It looks into folders, and gets another chance with those that did not load.
        self.errors.retain(|r, _| !matches!(r, Route::Library(u) if !u.is_empty()));
        self.v.library_query.clear();
        self.v.found = Default::default();
        if !on && std::mem::take(&mut self.v.library_typing) {
            ctx.set_focus(None)
        }
    }
    pub fn sort_id() -> Id {
        Id::new("library-sort")
    }
    pub fn sort_button(&mut self, ui: &mut Ui, a: Rect, label: &str) {
        self.v.library_sort = a;
        let on = ui.ctx.popup_open(Self::sort_id());
        if icon(ui, "sort", a, Icon::Sort, label, on) {
            ui.ctx.toggle_popup(Self::sort_id())
        }
    }
    /// Sort orders, and views of the column. It stays open, so they can be tried one after another.
    pub fn library_menu(&mut self, ctx: &mut Context) {
        let anchor = std::mem::take(&mut self.v.library_sort);
        if anchor.width() < 1. && ctx.popup_open(Self::sort_id()) {
            ctx.set_popup(Self::sort_id(), false)
        }
        // Next to the column, or it would cover what it sorts.
        let at = (!self.v.rail).then(|| vec2(self.v.library_edge.right(), anchor.top()));
        rust_glass::widgets::popup::popup_at(ctx, Self::sort_id(), anchor, at, 208., |ui| {
            let title = |ui: &mut Ui, s: &str| {
                let a = row(ui, 28.);
                text(ui, sub(a, 12., 2., a.width() - 24., 26.), s, 12.5, Weight::Semibold, MUTED)
            };
            let before = (self.extra.library_sort, self.extra.library_view);
            title(ui, tr("Sort by"));
            for (sort, label) in LibrarySort::ALL {
                if ui.add(MenuItem::new(tr(label)).checked(sort == before.0)).clicked() {
                    self.extra.library_sort = sort
                }
            }
            // The page of the library is always a grid.
            if !self.v.rail {
                title(ui, tr("View as"));
                for (view, label, i) in LibraryView::ALL {
                    if ui.add(MenuItem::new(tr(label)).icon(i).checked(view == before.1)).clicked() {
                        self.extra.library_view = view
                    }
                }
            }
            if before != (self.extra.library_sort, self.extra.library_view) {
                self.save()
            }
        })
    }
    /// Filters for the kinds the library has, in as many lines as they need. Returns their height.
    pub fn kinds(&mut self, ui: &mut Ui, a: Rect) -> f32 {
        let size = 12.5;
        // The chosen one stays even when nothing is left of its kind, so it can be turned off.
        let all = self.library();
        let shown: Vec<usize> = (0..KINDS.len()).filter(|k| self.v.kind == Some(*k) || all.iter().any(|i| fits(i, *k))).collect();
        let words: Vec<f32> = shown.iter().map(|k| ui.ctx.measure(tr(KINDS[*k]), size, Weight::Semibold).x).collect();
        let spare = (a.width() + 4. - words.iter().map(|w| w + 4.).sum::<f32>()) / words.len().max(1) as f32;
        let pad = if spare < 14. { 22. } else { spare.min(28.) };
        let widths: Vec<f32> = words.iter().map(|w| w + pad).collect();
        let at = flow(&widths, 4., a.width());
        for (n, i) in shown.into_iter().enumerate() {
            let on = self.v.kind == Some(i);
            if chip(ui, ("kind", i), sub(a, at[n].0, at[n].1 as f32 * 32., widths[n], 28.), tr(KINDS[i]), size, on) {
                self.v.kind = (!on).then_some(i)
            }
        }
        28. + 32. * at.last().map_or(0, |p| p.1) as f32
    }
    pub fn items(&mut self, ui: &mut Ui, a: Rect, rail: bool) {
        let route = Route::library();
        let line = sub(a, 16., 4., a.width() - 32., 36.);
        let Some(items) = self.found(rail) else {
            if self.errors.contains_key(&route) {
                if !rail {
                    text(ui, line, tr("Couldn’t load your library"), 13., Weight::Regular, MUTED);
                }
                if icon(ui, "again", sub(a, a.width() * 0.5 - 18., 40., 36., 36.), Icon::Repeat, tr("Try again"), false) {
                    self.reload(route)
                }
            } else {
                ui.in_rect("wait", a.shrink2(vec2(16., 4.)), |ui| {
                    spinner(ui, sub(a, 16., 18., 22., 22.).center(), 1.)
                });
            }
            return;
        };
        if items.is_empty() {
            let q = self.library_filter().trim();
            let what = match self.v.kind {
                None => tr("Nothing").to_string(),
                Some(k) => {
                    let kind = tr(KINDS[k]);
                    let kind = if i18n::current() == Language::English { kind.to_lowercase() } else { kind.to_string() };
                    tf("No {kind}", &[("kind", &kind)])
                }
            };
            let s = if q.is_empty() {
                tf("{what} in your library yet", &[("what", &what)])
            } else {
                tf("{what} in your library for “{q}”", &[("what", &what), ("q", q)])
            };
            text(ui, line, &s, 13., Weight::Regular, MUTED);
            return;
        }
        let (sort, view) = (self.extra.library_sort, self.extra.library_view);
        let (item, rail_item) = if css::spotify() { (64., 64.) } else { (ITEM, RAIL_ITEM) };
        // A wider column than the folded library gets covers as wide as itself.
        let rail_item = if rail && a.width() > 100. { a.width() - 24. } else { rail_item };
        let (shape, h, cols) = match view {
            _ if rail => (Shape::Cover(rail_item - if css::spotify() { 16. } else { 8. }), rail_item, 1),
            LibraryView::CompactList => (Shape::Line, LINE, 1),
            LibraryView::CompactGrid => {
                let w = a.width() - 24.;
                let cols = (w / (SMALL_COVER + 8.)).round().max(2.) as usize;
                (Shape::Cover(w / cols as f32 - 8.), w / cols as f32, cols)
            }
            _ => (Shape::Row, item, 1),
        };
        self.v.shelf_row = self.v.shelf_row.min(items.len() - 1);
        let mut moved = None;
        ui.in_rect("list", a, |ui| {
            ui.spacing = 0.;
            let grid = !rail && view == LibraryView::Grid;
            let key = ui.make_id("filter");
            let now = if rail { Id::new(sort) } else { Id::new((self.v.kind, &self.v.query, &self.v.library_query, sort, view)) };
            if ui.ctx.try_get::<Id>(key) != Some(now) {
                ui.ctx.set(key, now);
                set_scroll_offset(ui, if grid { "covers" } else { "items" }, Vec2::ZERO);
                self.v.shelf_row = 0
            }
            if grid {
                // The filter stays, so several matches can be opened in a row.
                let q = self.v.query.clone();
                ScrollArea::new().id("covers").content_width(a.width() - 32.).fade(8., 24.).insets(6., 16.).show(ui, |ui| self.covers(ui, &items, COVER));
                self.v.query = q;
                return;
            }
            ScrollArea::new().id("items").fade(8., 24.).insets(0., 12.).show_rows(ui, h, items.len().div_ceil(cols), |ui, range| {
                for line in range {
                    let b = row(ui, h);
                    for n in line * cols..((line + 1) * cols).min(items.len()) {
                        let c = if cols > 1 { sub(b, 12. + (n % cols) as f32 * h, 0., h, h) } else { b.shrink2(vec2(8., 0.)) };
                        if let Some(step) = self.item(ui, c, &items[n], n, shape, cols) {
                            let next = n.saturating_add_signed(step).min(items.len() - 1);
                            self.v.shelf_row = next;
                            ui.ctx.set_focus(Some(ui.make_id(("item", &items[next].uri))));
                            moved = Some((next / cols) as f32 * h)
                        }
                    }
                }
            });
            if let Some(y) = moved {
                let at = scroll_offset(ui, "items").y;
                let lo = (y + h * 2. - a.height()).max(0.).min(y);
                scroll_to(ui, "items", vec2(0., at.clamp(lo, y)))
            }
        })
    }
    /// One library entry in `c`, with `cols` of them in a line. Returns a step when the arrow keys
    /// leave it.
    fn item(&mut self, ui: &mut Ui, c: Rect, i: &LibraryItem, n: usize, shape: Shape, cols: usize) -> Option<isize> {
        let id = ui.make_id(("item", &i.uri));
        let display = item_title(&i.uri, &i.name);
        self.v.right_targets.push((c, Menu::library_item(i)));
        let r = ui.interact(id, c, Sense::Click);
        if let Some(node) = ui.access(id, rust_glass::accessibility::Role::Button, c) {
            node.label(display);
        }
        if n == self.v.shelf_row {
            ui.ctx.focusable(id)
        }
        let h = ui.ctx.animate_bool(id.with("hover"), r.hovered, Tuning::SNAP);
        let route = item_route(i);
        let open = route.as_ref().is_some_and(|x| x.uri() == self.route.uri());
        let t = ui.ctx.animate_bool(id.with("on"), open, Tuning::SNAP);
        let plays = self.audio.is_context_active(route.as_ref().map_or(&i.uri, |r| r.uri()));
        let flat = css::spotify();
        ui.painter().fill(c, if flat { 6. } else { 12. }, Color::white(0.14 * t + 0.07 * h * (1. - t)));
        let color = if plays { accent_color() } else { WHITE };
        let line = item_line(i);
        match shape {
            Shape::Cover(z) => {
                let art = Rect::from_center_size(c.center(), Vec2::splat(z));
                self.item_art(ui, art, i);
                if plays {
                    let m = Rect::from_center_size(art.max - vec2(9., 9.), vec2(20., 20.));
                    ui.painter().fill(m, 6., ink_color().fade(0.9));
                    bars(ui, m.center(), 11., self.audio.is_playing())
                }
                if r.hovered && cols > 1 {
                    tooltip(ui.ctx, id, c, display)
                } else if r.hovered {
                    beside(ui, id, c, display)
                }
            }
            Shape::Row => {
                let (z, x, name, weight, small) = if flat { (48., 68., 16., Weight::Regular, 14.) } else { (36., 54., 14.5, Weight::Semibold, 12.5) };
                let mid = c.height() * 0.5;
                self.item_art(ui, sub(c, 8., mid - z * 0.5, z, z), i);
                let w = c.width() - x - if plays { 32. } else { 8. };
                // Without a second line the name sits in the middle.
                let y = if line.is_empty() && !i.pinned { mid - 11. } else { mid - 19. };
                text(ui, sub(c, x, y, w, 21.), display, name, weight, color);
                let pin = if i.pinned { 16. } else { 0. };
                if i.pinned {
                    ui.painter().icon(vec2(c.left() + x + 6., c.top() + mid + 10.), 13., Icon::Pin, accent_color())
                }
                text(ui, sub(c, x + pin, mid + 1., w - pin, 18.), &line, small, Weight::Regular, MUTED)
            }
            Shape::Line => {
                let w = c.width() - 16. - if plays || i.pinned { 24. } else { 0. };
                let name = ui.ctx.measure(display, 14., Weight::Semibold).x + 10.;
                text(ui, sub(c, 8., 0., w, c.height()), display, 14., Weight::Semibold, color);
                // Less than this holds no word.
                if w - name > 40. {
                    text(ui, sub(c, 8. + name, 0.5, w - name, c.height()), &line, 12.5, Weight::Regular, MUTED)
                }
                if i.pinned && !plays {
                    ui.painter().icon(vec2(c.right() - 16., c.center().y), 13., Icon::Pin, accent_color())
                }
            }
        }
        if plays && !matches!(shape, Shape::Cover(_)) {
            bars(ui, vec2(c.right() - 18., c.center().y), 14., self.audio.is_playing())
        }
        ui.focus_ring(id, c.shrink(3.), 10.);
        if r.hovered {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer
        }
        if r.clicked() {
            self.v.shelf_row = n;
            match route {
                Some(route) => {
                    // The filter stays, so several matches can be opened in a row.
                    let q = self.v.query.clone();
                    self.navigate_side(route, 5 + n);
                    self.v.query = q
                }
                None => self.open(ui.ctx, &i.uri),
            }
        } else if r.secondary_clicked {
            self.popup(ui.ctx, Menu::library_item(i))
        }
        if !r.focused {
            return None;
        }
        let line = cols as isize;
        let keys = [(Key::Down, line), (Key::Up, -line), (Key::Right, 1), (Key::Left, -1)];
        let keys = &keys[..if cols > 1 { 4 } else { 2 }];
        keys.iter().find(|(k, _)| ui.ctx.input.take_key(*k)).map(|(_, step)| *step)
    }
    fn item_art(&mut self, ui: &mut Ui, a: Rect, i: &LibraryItem) {
        if i.kind == LibraryKind::Folder {
            folder_art(ui, a)
        } else {
            self.cover(ui, a, &i.art, i.kind == LibraryKind::Artist, item_icon(i))
        }
    }
    /// The library folded to covers. A press on its edge opens it again.
    pub fn rail(&mut self, ui: &mut Ui, history: bool) {
        let a = ui.available();
        let find = (Icon::Search, "Search", Route::Search(String::new()), matches!(self.route, Route::Search(_)));
        let all = (Icon::Library, "Library", Route::library(), matches!(self.route, Route::Library(_)));
        let places = std::iter::once(find).chain(self.places()).chain([all]);
        let mut y = 16.;
        self.me(ui, sub(a, a.width() * 0.5 - 15., y, 30., 30.));
        if history {
            self.history_buttons(ui, sub(a, a.width() * 0.5 - 28., y + 34., 56., 30.));
            y += 70.;
        } else {
            y += 42.;
        }
        for (n, (i, label, route, on)) in places.enumerate() {
            let b = sub(a, a.width() * 0.5 - 22., y + n as f32 * 36., 44., 34.);
            let (r, h) = hit(ui, label, b, tr(label));
            let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SNAP);
            ui.painter().fill(b, 12., Color::white(0.14 * t + 0.07 * h * (1. - t)));
            ui.painter().icon(b.center(), 19., i, muted_color().lerp(WHITE, h.max(t)));
            if r.hovered {
                beside(ui, r.id, b, tr(label))
            }
            if r.clicked() {
                self.v.focus_search = i == Icon::Search;
                self.visit(route)
            }
        }
        y += 180.;
        self.dj_button(sub(a, a.width() * 0.5 - 17., y + 2., 34., 34.));
        if self.dj_access == Some(true) {
            y += 40.
        }
        self.items(ui, Rect { min: vec2(a.left(), a.top() + y + 8.), max: a.max }, true)
    }
    /// The library as covers, for people who search by eye. It follows the filters of the column.
    pub fn library_page(&mut self, ui: &mut Ui, route: &Route) {
        ui.spacing = 0.;
        let root = route.uri().is_empty();
        let name = self.library().iter().find(|i| i.uri == route.uri()).map_or_else(|| tr("Library").to_string(), |i| item_title(&i.uri, &i.name).to_string());
        page_title(ui, &name);
        ui.space(12.);
        if root && self.v.rail {
            let a = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), 32.));
            let kinds = self.kinds(ui, sub(a, 0., 0., (a.width() - 80.).min(480.), 28.));
            row(ui, kinds);
            self.sort_button(ui, sub(a, a.width() - 68., -2., 32., 32.), tr("Sort"));
            if icon(ui, "create", sub(a, a.width() - 32., -2., 32., 32.), Icon::Plus, tr("Create playlist or folder"), false) {
                self.popup(ui.ctx, Menu::Create)
            }
            ui.space(16.);
        }
        let items = if root { self.found(false) } else { self.sorted(2, route, None, String::new()) }.unwrap_or_default();
        if items.is_empty() {
            let (title, hint) = if root {
                (tr("Nothing here"), tr("Choose another filter, or clear the search"))
            } else {
                (tr("This folder is empty"), tr("Move playlists here from their menu"))
            };
            state(ui, if root { Icon::Library } else { Icon::Folder }, title, hint, None);
            return;
        }
        self.covers(ui, &items, self.look.card)
    }
    /// Covers about `wish` wide with their names below, as many in a line as fit.
    fn covers(&mut self, ui: &mut Ui, items: &[LibraryItem], wish: f32) {
        let w = ui.available_width();
        let gap = self.look.space;
        let cols = ((w + gap) / (wish + gap)).round().max(2.) as usize;
        let z = (w + gap) / cols as f32 - gap;
        for (n, b) in cells(ui, items.len(), cols, vec2(gap, gap + 2.), z + 46.) {
            let i = &items[n];
            if i.kind != LibraryKind::Folder {
                self.tile(ui, ("tile", &i.uri), b, &item_card(i), Menu::library_item(i));
                continue;
            }
            let title = item_title(&i.uri, &i.name);
            let (r, h) = hit(ui, ("tile", &i.uri), b, title);
            self.v.right_targets.push((b, Menu::library_item(i)));
            folder_art(ui, sub(b, 0., 0., z, z));
            text(ui, sub(b, 1., z + 7., z - 2., 21.), title, 14.5, Weight::Semibold, WHITE.lerp(accent_color(), h));
            text(ui, sub(b, 1., z + 27., z - 2., 19.), &item_line(i), 13., Weight::Regular, MUTED);
            if r.clicked() {
                self.go(Route::Library(i.uri.clone()))
            } else if r.secondary_clicked {
                self.popup(ui.ctx, Menu::library_item(i))
            }
        }
    }
    pub fn current(&self, u: &str) -> bool {
        self.audio.now_playing.as_ref().is_some_and(|t| t.uri == u)
    }
    pub fn playing(&self, u: &str) -> bool {
        self.audio.is_playing() && (self.current(u) || self.audio.is_context_active(u))
    }
    /// Pressing this row pauses or resumes instead of starting over.
    fn is_here(&self, u: &str, t: &Track, _idx: usize) -> bool {
        self.current(&t.uri) && self.audio.context_uri == u
    }
    pub fn play_index(&mut self, name: &str, u: &str, ts: &[Track], idx: usize, now: f64) {
        if ts.get(idx).is_none_or(|t| self.track_blocked(t)) {
            return;
        }
        if self.is_here(u, &ts[idx], idx) {
            if self.v.recent_start.as_ref().is_some_and(|(uri, at)| uri == &ts[idx].uri && now - *at < 0.45) {
                return;
            }
            self.toggle()
        } else {
            self.v.recent_start = Some((ts[idx].uri.clone(), now));
            self.start(name, u, ts, idx)
        }
    }
    pub fn rows(&mut self, ui: &mut Ui, list: Rows) {
        let (w, h) = (ui.available_width(), self.look.row);
        let ts = list.tracks;
        let len = list.order.map_or(ts.len(), |o| o.len().min(ts.len()));
        let album = w > 640.
            && !list.uri.starts_with("spotify:album:")
            && ts.iter().take(30).any(|t| t.album.as_ref().is_some_and(|a| !a.name.is_empty()));
        let mix = self.mixes(list.uri);
        if mix {
            self.want_tempos(list.uri, ts.len(), ts.iter().map(|t| t.uri.as_str()))
        }
        // Tempo and key take the place of how often a song was played.
        let tempo_w = if mix && w > 520. { 150. } else { 0. };
        let plays = !mix && w > 860. && ts.iter().take(30).any(|t| t.playcount.is_some());
        let flat = css::spotify();
        let liked_page = list.uri == LIKED || list.uri == LIKED_SONGS_URI || self.route.uri() == LIKED;
        let added = w > 760. && (liked_page || flat && ts.iter().take(30).any(|t| !t.added_at.is_empty()));
        const DATE_W: f32 = 132.;
        let time_x = w - 92.;
        let cols_right = time_x - 40.;
        let date_x = if added { cols_right - DATE_W } else { cols_right };
        let plays_x = if plays { date_x - if flat && added { 28. } else { 8. } - 96. } else { date_x };
        let text_x = if list.art { 46. + h } else { 46. };
        let free = plays_x - text_x - 8. - tempo_w;
        let title_w = (if album { free * 0.57 } else { free }).max(60.);
        let tempo_x = text_x + title_w + 18.;
        let album_x = tempo_x + tempo_w;
        // Spotify leaves the popular songs of an artist without one.
        let names = if flat { !list.uri.starts_with("spotify:artist:") } else { album || plays || added || mix };
        if names {
            let a = row(ui, if flat { 36. } else { 26. });
            let size = if flat { 14. } else { 12. };
            let a = sub(a, 0., 0., w, if flat { 32. } else { 26. });
            if flat {
                center(ui, sub(a, 0., 0., 42., 26.), "#", size, Weight::Regular, MUTED);
                ui.painter().fill(sub(a, 0., 31., w, 1.), 0., Color::white(0.1))
            }
            text(ui, sub(a, if flat { 46. } else { text_x }, 0., 120., 26.), tr("Title"), size, Weight::Medium, MUTED);
            if tempo_w > 0. {
                text(ui, sub(a, tempo_x, 0., 60., 26.), tr("BPM"), size, Weight::Medium, MUTED);
                text(ui, sub(a, tempo_x + 76., 0., 70., 26.), tr("Key"), size, Weight::Medium, MUTED)
            }
            if album {
                text(ui, sub(a, album_x, 0., 120., 26.), tr("Album"), size, Weight::Medium, MUTED);
            }
            if added {
                text(ui, sub(a, date_x, 0., DATE_W, 26.), tr("Date added"), size, Weight::Medium, MUTED);
            }
            if plays {
                right(ui, sub(a, plays_x, 0., 92., 26.), tr("Plays"), size, Weight::Medium, MUTED);
            }
            if flat {
                ui.painter().icon(vec2(a.left() + time_x + 42., a.top() + 13.), 17., Icon::Clock, muted_color())
            } else {
                right(ui, sub(a, time_x, 0., 50., 26.), tr("Time"), size, Weight::Medium, MUTED)
            }
        }
        let n = list.limit.min(len);
        // Between two songs there is their transition.
        let step = h + if mix { mixer::GAP } else { 0. };
        let area = row(ui, step * n as f32);
        // Only rows in view are laid out, so three thousand cost the same as twenty.
        let first = ((ui.clip.top() - area.top()) / step).floor().max(0.) as usize;
        let last = (((ui.clip.bottom() - area.top()) / step).ceil().max(0.) as usize).min(n);
        for i in first..last {
            let src = list.order.map_or(i, |o| o.get(i).copied().unwrap_or(i));
            let Some(t) = ts.get(src) else { continue };
            let b = sub(area, 0., step * i as f32, w, if flat { h } else { h - 2. });
            let mid = |x: f32, w: f32| sub(b, x, 0., w, b.height());
            let id = ui.make_id(("row", list.limit, i, &t.uri));
            let source = list.own.and_then(|l| l.uids.get(src).filter(|x| !x.is_empty()).map(|x| (list.uri.to_owned(), x.clone())));
            self.v.right_targets.push((b, Menu::track(t.clone(), source.clone())));
            let name = if t.title.is_empty() {
                tr("Untitled")
            } else {
                item_title(&t.uri, &t.title)
            };
            let (r, _) = hit(ui, id, b, name);
            let menu_open = matches!(&self.v.menu, Some(Menu::Song(song, _)) if song.uri == t.uri);
            let inside = r.hovered || self.over(ui, b) || menu_open;
            let hover = ui.ctx.animate_bool(id.with("inside"), inside, Tuning::SNAP);
            let on = self.current(&t.uri);
            if flat {
                ui.painter().fill(b, 4., Color::white(0.1 * hover))
            } else {
                ui.painter().fill(b, h * 0.24, Color::white(0.075 * hover).lerp(accent_color().fade(0.13), if on { 1. } else { 0. }))
            }
            let index = mid(0., 42.);
            if hover > 0.01 {
                let glyph = if self.audio.is_playing() && self.is_here(list.uri, t, i) { Icon::Pause } else { Icon::Play };
                ui.painter().icon(index.center(), 17., glyph, WHITE.fade(hover));
            }
            if on && hover < 0.99 {
                let old = ui.opacity;
                ui.opacity *= 1. - hover;
                bars(ui, index.center(), 15., self.audio.is_playing());
                ui.opacity = old;
            } else if hover < 0.99 {
                center(ui, index, &(i + 1).to_string(), if flat { 16. } else { 13. }, Weight::Regular, muted_color().fade(1. - hover));
            }
            if list.art {
                let z = if flat { 40. } else { h - 10. };
                self.cover(ui, sub(b, if flat { 46. } else { 42. }, (b.height() - z) * 0.5, z, z), &t.art, false, Icon::Music);
            }
            let artists = !t.artist_names.is_empty();
            let y = b.height() * 0.5;
            let title = sub(b, text_x, if artists { y - 20. } else { y - 11. }, title_w, 22.);
            let (size, weight) = if flat { (16., Weight::Regular) } else { (14.5, Weight::Semibold) };
            text(ui, title, name, size, weight, if on { accent_color() } else { WHITE });
            let mut on_artist = false;
            if artists {
                let artists_x = if t.explicit {
                    text_x + explicit_badge(ui, sub(b, text_x, y, 17., 18.))
                } else {
                    text_x
                };
                let artists_w = (title_w - (artists_x - text_x)).max(10.);
                on_artist = self.artist_line(ui, id.with("by"), sub(b, artists_x, y, artists_w, 18.), t, 13.5);
            }
            if let Some(tempo) = self.tempo(&t.uri).filter(|_| tempo_w > 0.).cloned() {
                text(ui, mid(tempo_x, 60.), &format!("{:.0}", tempo.bpm), 14., Weight::Regular, MUTED);
                mixer::key_chip(ui, mid(tempo_x + 76., 60.), &tempo)
            }
            // The player passes over what it cannot play.
            let later = (i + 1..n).filter(|_| mix && t.is_playable()).filter_map(|n| ts.get(list.order.map_or(n, |o| o[n])));
            if let Some(next) = later.into_iter().find(|t| t.is_playable() && !self.track_blocked(t)) {
                self.transition_chip(ui, id.with("transition"), sub(area, if flat { 46. } else { 42. }, step * i as f32 + h, w - 46., mixer::GAP), list.uri, [t, next])
            }
            if let Some(al) = t.album.as_ref().filter(|_| album) {
                let a = mid(album_x, date_x - album_x - 14.);
                if link_text_ex(ui, id.with("album"), a, &al.name, 13.5, Weight::Regular, MUTED).0 && !al.uri.is_empty() {
                    self.open(ui.ctx, &al.uri)
                }
            }
            if added {
                let when = format_added_at(&t.added_at);
                if !when.is_empty() {
                    text(ui, mid(date_x, DATE_W), &when, 13.5, Weight::Regular, MUTED);
                }
            }
            if let Some(n) = t.playcount.filter(|_| plays) {
                right(ui, mid(plays_x, 92.), &format_count(n), 13.5, Weight::Regular, MUTED);
            }
            self.heart(ui, id.with("like"), sub(b, time_x - 34., y - 17., 34., 34.), t, hover);
            let time = if t.duration_ms == 0 { "–".into() } else { format_ms(t.duration_ms) };
            right(ui, mid(time_x, 50.), &time, 13.5, Weight::Regular, MUTED);
            let old = ui.opacity;
            ui.opacity *= hover;
            let dots = icon(ui, id.with("dots"), sub(b, w - 38., y - 17., 34., 34.), Icon::Ellipsis, tr("Song options"), false);
            ui.opacity = old;
            if dots || r.secondary_clicked && !on_artist {
                self.popup(ui.ctx, Menu::track(t.clone(), source))
            } else if r.clicked() {
                if self.track_blocked(t) {
                    ui.ctx.toast(Some(Icon::Warning), tr("This artist is blocked."))
                } else {
                    if let Route::Search(q) = &self.route {
                        let q = q.clone();
                        self.extra.remember(&q);
                        self.remember_history(recent_item_from_track(t));
                    }
                    let ordered: Vec<Track>;
                    let play_ts: &[Track] = if let Some(o) = list.order {
                        ordered = o.iter().filter_map(|&j| ts.get(j).cloned()).collect();
                        &ordered
                    } else {
                        ts
                    };
                    self.play_index(list.name, list.uri, play_ts, i, ui.ctx.time)
                }
            }
        }
    }
    pub fn files(&mut self, ui: &mut Ui, ts: &[Track]) {
        ui.spacing = 0.;
        page_title(ui, tr("Local files"));
        let folders = self.prefs.local_folders.clone();
        if folders.is_empty() && ts.is_empty() {
            if state(ui, Icon::Folder, tr("No music folders yet"), tr("Add one or drop it here: MP3, M4A, AAC, FLAC, Ogg, WAV"), Some((tr("Add folder"), Icon::Plus))) {
                self.jobs.pick_folder()
            }
            return;
        }
        ui.space(12.);
        for (i, path) in folders.iter().enumerate() {
            let a = row(ui, 36.);
            let (_, h) = hit(ui, ("folder", i), a, path);
            ui.painter().fill(a, 10., Color::white(0.05 * h));
            ui.painter().icon(vec2(a.left() + 14., a.center().y), 17., Icon::Folder, muted_color());
            text(ui, sub(a, 34., 0., a.width() - 76., 36.), path, 14., Weight::Regular, muted_color().lerp(WHITE, h));
            if !self.v.scanning && icon(ui, ("remove", i), sub(a, a.width() - 34., 1., 34., 34.), Icon::Close, tr("Remove folder"), false) {
                self.forget_folder(path)
            }
        }
        ui.space(8.);
        let a = row(ui, 36.);
        if pill(ui, "add", sub(a, 0., 0., 126., 36.), tr("Add folder"), Some(Icon::Plus), false) {
            self.jobs.pick_folder()
        }
        if pill(ui, "rescan", sub(a, 134., 0., 118., 36.), if self.v.scanning { tr("Scanning…") } else { tr("Rescan") }, Some(Icon::Repeat), false) {
            self.scan()
        }
        let w = (a.width() - 268.).clamp(120., 320.);
        self.v.editing |= ui.in_rect("local-filter", sub(a, a.width() - w, 0., w, 36.), |ui| ui.add(TextEdit::new(&mut self.v.local_filter).search().hint(tr("Filter")).width(w)).focused);
        ui.space(12.);
        let q = self.v.local_filter.trim().to_lowercase();
        let filter: Vec<Track> = if q.is_empty() {
            vec![]
        } else {
            ts.iter().filter(|t| t.title.to_lowercase().contains(&q) || t.artist_names.to_lowercase().contains(&q)).cloned().collect()
        };
        let songs = if q.is_empty() { ts } else { &filter };
        if songs.is_empty() {
            let (title, hint) = if q.is_empty() {
                (tr("No songs in these folders"), tr("Add another one, or rescan after copying music here"))
            } else {
                (tr("No songs match the filter"), tr("Try part of a title or an artist"))
            };
            state(ui, Icon::Music, title, hint, None);
        } else {
            self.rows(ui, Rows { name: tr("Local files"), uri: LOCAL, tracks: songs, order: None, own: None, limit: usize::MAX, art: ui.available_width() >= pages::TIGHT })
        }
    }
    fn forget_folder(&mut self, path: &str) {
        self.prefs.local_folders.retain(|p| p != path);
        self.save();
        let root = PathBuf::from(path);
        let jobs = self.jobs.clone();
        self.v.scanning = true;
        let keep: Vec<_> = self.prefs.local_folders.iter().map(PathBuf::from).collect();
        tokio::task::spawn_blocking(move || {
            let mut files = local_files::load_registry();
            files.retain(|f| !f.path.starts_with(&root) || keep.iter().any(|k| f.path.starts_with(k)));
            jobs.send(Event::Scanned(local_files::save_registry(&files).is_ok()))
        });
    }
    pub fn settings(&mut self, ui: &mut Ui) {
        page_title(ui, tr("Settings"));
        let b = self.setting(ui, tr("Language"));
        let current = self.extra.language.unwrap_or_else(i18n::current);
        let mut selected = current.index();
        let names: Vec<&str> = Language::ALL.iter().map(|l| l.native_name()).collect();
        let picked = ui.in_rect("language", b, |ui| {
            ComboBox::new(&mut selected, &names)
                .width(b.width())
                .max_height(220.)
                .show(ui)
        });
        if picked {
            let next = Language::from_index(selected);
            if next != current {
                self.extra.language = Some(next);
                i18n::set(next);
                self.v.lang_at = ui.ctx.time.max(0.001);
                self.save();
                crate::tray::refresh_language();
                ui.ctx.request_repaint();
            }
        }
        ui.space(8.);
        let a = row(ui, 94.);
        surface(ui, a, 23., 0.);
        if let Some(p) = self.pages.get(&Route::Profile).cloned() {
            if let Page::Profile(user) = p.as_ref() {
                self.cover(
                    ui,
                    sub(a, 15., 14., 66., 66.),
                    &user.avatar,
                    true,
                    Icon::User,
                );
                text(
                    ui,
                    sub(a, 98., 14., a.width() - 255., 36.),
                    &user.display_name,
                    22.,
                    Weight::Bold,
                    WHITE,
                );
                let status = if self.v.plan.is_empty() {
                    tr("Signed in with Spotify").into()
                } else {
                    format!("Spotify {}, {}", self.v.plan, self.v.market)
                };
                text(
                    ui,
                    sub(a, 98., 49., a.width() - 255., 25.),
                    &status,
                    14.,
                    Weight::Regular,
                    MUTED,
                )
            }
        } else {
            text(
                ui,
                a.shrink(18.),
                tr("Spotify account"),
                19.,
                Weight::Semibold,
                WHITE,
            )
        }
        if pill(
            ui,
            "exit",
            sub(a, a.width() - 137., 28., 118., 38.),
            tr("Sign out"),
            None,
            false,
        ) {
            self.popup(ui.ctx, Menu::Logout)
        }
        group(ui, tr("Playback"));
        let a = self.setting(ui, tr("Volume"));
        self.volume(ui, a);
        let b = self.setting(ui, tr("Audio output"));
        if pill(ui, "output", b, tr("Choose device"), Some(Icon::Devices), false) {
            self.v.pane = Pane::AudioOutput;
            self.jobs.outputs()
        }
        let b = self.setting(ui, tr("Streaming quality"));
        let mut quality = self.extra.audio_quality.index();
        let labels: Vec<&str> = AudioQuality::ALL.iter().map(|q| tr(q.label())).collect();
        let picked = ui.in_rect("streaming-quality", b, |ui| {
            ComboBox::new(&mut quality, &labels)
                .width(b.width())
                .max_height(220.)
                .show(ui)
        });
        if picked {
            self.extra.audio_quality = AudioQuality::from_index(quality);
            rustify_core::spclient::set_audio_quality(self.extra.audio_quality);
            self.save();
        }
        let format = &self.audio.format_label;
        let badge = playback::stream_badge(format).filter(|_| self.audio.now_playing.is_some());
        let display_format = playback::localized_format(format);
        let a = row(ui, 28.);
        if let Some(badge) = badge {
            let line = tf("Currently playing: {format}", &[("format", &display_format)]);
            let text_w = ui.ctx.measure(&line, 14., Weight::Regular).x;
            text(
                ui,
                rect(a.left(), a.top(), (text_w + 2.).min(a.width()), a.height()),
                &line,
                14.,
                Weight::Regular,
                MUTED,
            );
            let badge_w = ui.ctx.measure(badge, 11.5, Weight::Semibold).x + 22.;
            let bx = (a.left() + text_w + 10.).min((a.right() - badge_w).max(a.left()));
            let b = rect(bx, a.center().y - 11., badge_w, 22.);
            ui.painter().fill(b, Corner::Capsule, Color::hex(0x3b82f6));
            center(ui, b, badge, 11.5, Weight::Semibold, WHITE);
        } else {
            para(
                ui,
                tr("Auto picks the best quality available. Lossless prefers FLAC and falls back to 320 kbps; requires Spotify Premium."),
            );
        }
        self.equalizer(ui);
        let enabled = ui.enabled;
        if self.audio.context_uri == rustify_core::dj::URI {
            para(ui, tr("DJ controls the order of this set. Your playback settings return when you play something else."));
            ui.enabled = false;
        }
        let mut mode = match self.audio.repeat {
            RepeatMode::Off => 0,
            RepeatMode::Context => 1,
            RepeatMode::Track => 2,
        };
        let b = self.setting(ui, tr("Repeat"));
        let repeat_labels = [tr("Off"), tr("All"), tr("One")];
        if ui
            .in_rect("rep", b, |ui| {
                ui.add(Segmented::new(&mut mode, &repeat_labels).width(b.width()))
            })
            .changed()
        {
            self.set_repeat_active(
                [RepeatMode::Off, RepeatMode::Context, RepeatMode::Track][mode],
            )
        }
        if self.setting_switch(ui, tr("Shuffle"), self.audio.shuffle) {
            self.toggle_shuffle_active()
        }
        if self.setting_switch(ui, tr("Auto-advance"), self.audio.auto_advance) {
            self.player.set_auto_advance(!self.audio.auto_advance)
        }
        ui.enabled = enabled;
        if self.setting_switch(ui, tr("Canvas in Now Playing"), self.extra.canvas) {
            self.extra.canvas ^= true;
            self.save()
        }
        if self.setting_switch(ui, tr("Media keys"), !self.extra.no_keys) {
            self.extra.no_keys ^= true;
            self.save()
        }
        if !self.extra.no_keys {
            para(
                ui,
                if self.media.is_some() && !self.v.media_error {
                    tr("Media session ready")
                } else {
                    tr("Media session unavailable. Toggle to retry.")
                },
            )
        }
        if self.setting_switch(ui, tr("Spotify Connect (beta)"), !self.extra.no_connect) {
            self.extra.no_connect ^= true;
            self.connect.enable(!self.extra.no_connect);
            self.save();
        }
        if !self.extra.no_connect {
            para(ui, tr(&self.connect.status()));
            para(
                ui,
                tr("Connect uses a private Spotify session, so Discord shows only Koldify."),
            );
        }
        group(ui, tr("Appearance"));
        let a = row(ui, skin::cards_height(ui.available_width()));
        if let Some(skin) = skin::cards(ui, a, self.extra.skin.or(Some(Skin::Glass))) {
            self.set_skin(ui.ctx, skin)
        }
        self.zoom_level(ui);
        self.vibe_settings(ui);
        if !css::spotify() && self.setting_switch(ui, tr("Blurred artwork"), !self.extra.plain) {
            self.extra.plain ^= true;
            self.save()
        }
        let b = self.setting(ui, tr("Artwork quality"));
        let mut quality = self.extra.artwork as usize;
        let labels = ArtworkQuality::ALL.map(|q| tr(q.label()));
        if ui.in_rect("artwork-quality", b, |ui| ui.add(Segmented::new(&mut quality, &labels).width(b.width()))).changed() {
            self.set_artwork(ui.ctx, ArtworkQuality::ALL[quality])
        }
        para(
            ui,
            match self.extra.artwork {
                ArtworkQuality::Low => tr("Loads the smallest covers. Saves traffic and memory, but looks soft."),
                ArtworkQuality::Default => tr("Loads covers as large as they are shown."),
                ArtworkQuality::Highest => tr("Loads the original of large covers, up to 700 KB each."),
            },
        );
        let b = self.setting(ui, tr("Frame rate limit"));
        let mut limit = match self.extra.fps_limit {
            FpsLimit::Fps60 => 0,
            FpsLimit::Fps90 => 1,
            FpsLimit::Adaptive => 2,
        };
        let fps_labels = [tr("60 fps"), tr("90 fps"), tr("Adaptive")];
        if ui
            .in_rect("fps-limit", b, |ui| {
                ui.add(Segmented::new(&mut limit, &fps_labels).width(b.width()))
            })
            .changed()
        {
            self.extra.fps_limit = match limit {
                0 => FpsLimit::Fps60,
                1 => FpsLimit::Fps90,
                _ => FpsLimit::Adaptive,
            };
            self.save();
        }
        para(ui, tr("Adaptive follows the display refresh rate."));
        if self.setting_switch(ui, tr("Energy saver, 30 fps"), self.extra.eco) {
            self.extra.eco ^= true;
            self.save()
        }
        if self.setting_switch(ui, tr("Reduce motion"), self.extra.reduce) {
            self.extra.reduce ^= true;
            self.save()
        }
        if self.setting_switch(ui, tr("Library as covers only"), self.extra.compact) {
            let next = !self.extra.compact;
            self.fold_library(next)
        }
        if self.setting_switch(ui, tr("Custom CSS (hot-reload)"), self.extra.custom_css) {
            self.extra.custom_css ^= true;
            self.save();
        }
        if self.extra.custom_css {
            let css_path = css::default_css_path();
            para(
                ui,
                &tf(
                    "CSS file: {path}",
                    &[("path", &css_path.display().to_string())],
                ),
            );
            ui.horizontal(|ui| {
                if action(ui, tr("Open folder"), Icon::Folder, false) {
                    css::open_folder(&css_path);
                }
                if action(ui, tr("Open file"), Icon::Pencil, false) {
                    css::open_file(&css_path);
                }
            });
        }
        #[cfg(windows)]
        {
            group(ui, tr("Startup and window behavior"));
            self.startup_setting(ui);
        }
        #[cfg(not(windows))]
        group(ui, tr("Window"));
        let minimize = self.extra.close_behavior == CloseBehavior::MinimizeToTray;
        if self.setting_switch(ui, tr("Close button should minimize the Koldify window"), minimize) {
            self.extra.close_behavior = if minimize { CloseBehavior::Quit } else { CloseBehavior::MinimizeToTray };
            self.save();
        }
        para(
            ui,
            match (tray::enabled(), minimize) {
                (false, _) => tr("This desktop has no tray, so closing the window quits Koldify."),
                (true, true) => tr("Koldify keeps playing and waits in the tray."),
                (true, false) => tr("Closing the window quits Koldify."),
            },
        );
        group(ui, tr("Lyrics"));
        let b = self.setting(ui, tr("Text size"));
        let lyric_sizes = [tr("Small"), tr("Normal"), tr("Large")];
        if ui
            .in_rect("text-size", b, |ui| {
                ui.add(
                    Segmented::new(&mut self.extra.lyric_size, &lyric_sizes)
                        .width(b.width()),
                )
            })
            .changed()
        {
            self.save()
        }
        let b = self.setting(ui, tr("Highlight"));
        let mut mode = self.extra.lyric_mode as usize;
        let modes = LyricMode::ALL.map(|(_, label)| tr(label));
        if ui.in_rect("lyric-mode", b, |ui| ui.add(Segmented::new(&mut mode, &modes).width(b.width()))).changed() {
            self.extra.lyric_mode = LyricMode::ALL[mode].0;
            self.save()
        }
        let b = self.setting(ui, tr("Timing adjustment"));
        if icon(
            ui,
            "earlier",
            sub(b, 0., 0., 34., 34.),
            Icon::Minus,
            tr("Delay by 100 ms"),
            false,
        ) {
            self.extra.offset = (self.extra.offset - 100).max(-5000);
            self.save()
        }
        if icon(
            ui,
            "later",
            sub(b, b.width() - 34., 0., 34., 34.),
            Icon::Plus,
            tr("Advance by 100 ms"),
            false,
        ) {
            self.extra.offset = (self.extra.offset + 100).min(5000);
            self.save()
        }
        if pill(
            ui,
            "offset-reset",
            b.shrink2(vec2(42., 0.)),
            &format!("{:+} ms", self.extra.offset),
            None,
            false,
        ) {
            self.extra.offset = 0;
            self.save()
        }
        group(ui, tr("Discord Rich Presence"));
        if self.setting_switch(ui, tr("Share listening activity"), self.extra.discord) {
            self.extra.discord ^= true;
            if self.extra.discord {
                self.presence = discord::spawn()
            } else if let Some(p) = self.presence.take() {
                p.clear()
            }
            self.v.last_presence = None;
            self.save();
        }
        para(
            ui,
            if let Some(p) = &self.presence {
                if self.v.last_presence.is_none() {
                    tr("Ready to share when you play music.")
                } else if p.connected() {
                    tr("Discord accepted your listening activity.")
                } else {
                    tr("Waiting for the Discord desktop app.")
                }
            } else if self.extra.discord {
                tr("Waiting for the Discord desktop app.")
            } else {
                tr("Sharing is off.")
            },
        );
        para(
            ui,
            tr("Uses the Koldify Discord application. The GitHub button is visible to other viewers; Discord hides it from your own profile."),
        );
        group(ui, tr("Storage"));
        let a = self.setting(ui, tr("Cache limit after restart"));
        let limits = [128, 256, 512, 1024, 2048];
        let mut i = limits
            .iter()
            .position(|v| *v == self.prefs.audio_cache_limit_mb)
            .unwrap_or(2);
        if ui
            .in_rect("limit", a, |ui| {
                ui.add(Segmented::new(&mut i, &["128", "256", "512", "1G", "2G"]).width(a.width()))
            })
            .changed()
        {
            self.prefs.audio_cache_limit_mb = limits[i];
            self.save()
        }
        ui.horizontal(|ui| {
            let size = (self.v.cache_bytes.unwrap_or(0) / 1048576).to_string();
            if action(
                ui,
                &tf("Clear cache, {size} MB", &[("size", &size)]),
                Icon::Trash,
                false,
            ) {
                self.popup(ui.ctx, Menu::Clear)
            }
        });
        group(ui, tr("Proxy"));
        let a = self.setting(ui, tr("Proxy type"));
        self.v.proxy.mode(ui, a);
        self.v.proxy.fields(ui);
        self.v.editing |= self.v.proxy.typing;
        if self.v.proxy.ready() && action(ui, tr("Apply and reconnect"), Icon::Check, true) {
            self.v.reconnect = self.v.proxy.apply(ui.ctx)
        }
        group(ui, tr("Keyboard"));
        let columns = if ui.available_width() < 560. { 1 } else { 2 };
        let half = ui.available_width() / columns as f32;
        for pair in SHORTCUTS.chunks(columns) {
            let a = row(ui, 26.);
            for (n, (key, what)) in pair.iter().enumerate() {
                let x = n as f32 * half;
                text(ui, sub(a, x, 0., 98., 26.), key, 14., Weight::Medium, WHITE);
                text(ui, sub(a, x + 102., 0., half - 110., 26.), tr(what), 14., Weight::Regular, MUTED);
            }
        }
        group(ui, tr("About Koldify"));
        let about = tf(
            "Koldify {version} is independent of Spotify AB.",
            &[("version", updater::CURRENT_VERSION)],
        );
        para(ui, &about);
        para(ui, tr("PlayPlay resources by SpotiRip-Lossless, CC BY-NC-SA 4.0."));
        let u = row(ui, 42.);
        text(ui, sub(u, 0., 0., u.width() - 200., 42.), &debug_info::build(), 14., Weight::Medium, MUTED);
        if pill(ui, "copy-debug-info", sub(u, u.width() - 176., 2., 176., 38.), tr("Copy debug info"), Some(Icon::Copy), false) {
            self.v.copy_debug_info = true
        }
        para(ui, tr("For bug reports: this build, your system and how playback does. No account, file or song names."));
        let u = row(ui, 42.);
        let checking = self.updater.checking();
        let spinning = checking && !self.extra.reduce;
        if spinning {
            sized_spinner(ui, u.min + vec2(10., 21.), 0.9, 8.);
        }
        let x = if spinning { 26. } else { 0. };
        text(
            ui,
            sub(u, x, 0., u.width() - 180. - x, 42.),
            &self.updater.summary(),
            14.,
            Weight::Medium,
            MUTED,
        );
        if pill(
            ui,
            "check-update",
            sub(u, u.width() - 176., 2., 176., 38.),
            tr("Check for updates"),
            Some(Icon::Download),
            false,
        ) && !checking
        {
            self.updater.check_now();
        }
        #[cfg(windows)]
        crate::setup::portable_action(ui, &mut self.setup_child);
        ui.hyperlink(
            tr("View license"),
            "https://creativecommons.org/licenses/by-nc-sa/4.0/",
        );
    }
    /// The interface size: a line of stops, and above three of them how much fits a page then.
    fn zoom_level(&mut self, ui: &mut Ui) {
        let now = self.extra.zoom.clamp(-ZOOM_STEPS, ZOOM_STEPS);
        let w = ui.available_width();
        let hint = ui.layout_text(tr("Ctrl + and Ctrl − change it anywhere, Ctrl 0 goes back to 100%."), &TextStyle::new(13.).wrap(w - 122.));
        let a = row(ui, hint.size.y + 224.);
        ui.painter().fill(a, 13., Color::white(0.044));
        text(ui, sub(a, 15., 12., w - 122., 22.), tr("Zoom level"), 15., Weight::Medium, WHITE);
        ui.painter().text(vec2(a.left() + 15., a.top() + 36.), &hint, MUTED);
        let mut to = None;
        if ui.add_enabled(now != 0, |ui| pill(ui, "zoom-reset", sub(a, w - 92., 12., 78., 34.), tr("Reset"), None, false)) {
            to = Some(0)
        }
        ui.ctx.access_label(ui.make_id("zoom-reset"), tr("Reset zoom level"));
        // Next to a side panel in the smallest window the pictures shrink, so the outer ones stay inside.
        let k = if w < 380. { 0.75 } else { 1. };
        let step = ((w - 30.) / 7.).min((w - 30. - 84. * k) / 6.);
        let x = |n: i8| a.center().x + n as f32 * step;
        let color = |h: f32, t: f32| muted_color().lerp(WHITE, h).lerp(accent_color(), t);
        let top = a.top() + hint.size.y + 56.;
        for (n, raw_name, (cols, lines, tall), covers) in [(-3, "Dense", (3, 3, 4.), 6), (0, "Default", (2, 2, 7.), 4), (3, "Spacious", (2, 2, 13.), 3)] {
            let name = tr(raw_name);
            let b = rect(x(n) - 42. * k, top + 66. * (1. - k), 84. * k, 66. * k).snap(ui.ctx.pixels_per_point);
            let zoom_name = tf("{name} zoom", &[("name", name)]);
            let (r, h, t) = choice(ui, raw_name, sub(b, 0., 0., b.width(), b.height() + 26.), &zoom_name, n == now);
            let c = color(h, t);
            let mut p = ui.painter();
            p.fill(b, 9., Color::black(0.2));
            p.stroke(b, 9., 1., c.fade(0.45 + 0.55 * t));
            let c = c.fade(0.5 + 0.5 * t);
            let mut tile = |x: f32, y: f32, w: f32, h: f32| p.fill(sub(b, x * k, y * k, w * k, h * k), 2. * k, c);
            let wide = 72. / cols as f32;
            for i in 0..cols * lines {
                tile(7. + (i % cols) as f32 * wide, 7. + (i / cols) as f32 * (tall + 2.), wide - 2., tall)
            }
            let (z, y) = (72. / covers as f32, 7. + lines as f32 * (tall + 2.));
            for i in 0..covers * ((61. - y) / z).round() as i32 {
                tile(7. + (i % covers) as f32 * z, y + (i / covers) as f32 * z, z - 2., z - 2.)
            }
            center(ui, rect(x(n) - 42., b.bottom() + 4., 84., 22.), name, 13., Weight::Medium, WHITE.lerp(accent_color(), t));
            if r.clicked() {
                to = Some(n)
            }
        }
        for n in -ZOOM_STEPS..=ZOOM_STEPS {
            let name = format!("{:.0}%", zoom(n) * 100.);
            let b = rect(x(n) - step * 0.5, top + 104., step, 50.);
            let (r, h, t) = choice(ui, ("zoom", n), b, &name, n == now);
            // Only its place goes to whole pixels: rounding the size too would make it oval.
            let dot = Rect::from_min_size(rect(x(n) - 8., b.top() + 7., 16., 16.).snap(ui.ctx.pixels_per_point).min, vec2(16., 16.));
            let mut p = ui.painter();
            if n < ZOOM_STEPS {
                p.fill(rect(dot.right() + 4., dot.center().y - 1., step - 24., 2.), 1., Color::white(0.14))
            }
            p.stroke(dot, Corner::Capsule, 1.5, color(h, t));
            p.fill(dot.shrink(8. - 4. * t), Corner::Capsule, accent_color().fade(t));
            ui.focus_ring(r.id, dot, Corner::Capsule);
            center(ui, sub(b, 0., 28., step, 20.), &name, 12.5, Weight::Medium, color(h, t));
            // One Tab stop for all of them: the chosen one.
            if n == now {
                ui.ctx.focusable(r.id)
            } else if r.focused {
                ui.ctx.set_focus(Some(ui.make_id(("zoom", now))))
            }
            if r.clicked() {
                to = Some(n)
            } else if r.focused {
                let by = ui.ctx.input.take_key(Key::Right) as i8 - ui.ctx.input.take_key(Key::Left) as i8;
                to = to.or((by != 0).then_some((n + by).clamp(-ZOOM_STEPS, ZOOM_STEPS)))
            }
        }
        if let Some(n) = to.filter(|n| *n != now) {
            self.rescale(ui.ctx, if n == 0 { 0 } else { n - now })
        }
    }
    #[cfg(windows)]
    fn startup_setting(&mut self, ui: &mut Ui) {
        use crate::autostart::Mode;
        let modes = [Mode::Off, Mode::Normal, Mode::Minimized];
        let labels = [tr("No"), tr("Yes"), tr("Minimized")];
        let b = self.setting_with(ui, tr("Launch Koldify on Windows startup"), 158.);
        // Refresh external changes without querying the registry every frame.
        let current = match self.startup {
            Some((at, mode)) if at.elapsed() < Duration::from_secs(1) => mode,
            _ => {
                let mode = Mode::current().unwrap_or_default();
                self.startup = Some((Instant::now(), mode));
                mode
            }
        };
        let mut selected = current as usize;
        let picked = ui.in_rect("windows-startup", b, |ui| {
            ComboBox::new(&mut selected, &labels)
                .width(b.width())
                .show(ui)
        });
        let next = modes.get(selected).copied().unwrap_or(current);
        if picked && next != current {
            if next.apply().is_err() {
                ui.ctx.toast(
                    Some(Icon::Warning),
                    tr("Couldn’t change Windows startup settings."),
                );
            }
            self.startup = None;
        }
    }
    fn setting(&self, ui: &mut Ui, label: &str) -> Rect {
        // Three choices next to each other need the lower limit. The label wraps then.
        let size = (ui.available_width() * 0.47).clamp(190., 266.);
        self.setting_with(ui, label, size)
    }
    /// A line with a control of width `size` at its end. A label without enough room wraps.
    fn setting_with(&self, ui: &mut Ui, label: &str, size: f32) -> Rect {
        let w = ui.available_width();
        let l = ui.layout_text(label, &TextStyle::new(15.).weight(Weight::Medium).wrap(w - size - 35.));
        let a = row(ui, (l.size.y + 24.).max(48.).round());
        let mut p = ui.painter();
        let theme = css::active();
        let bg = theme.surface_bg.unwrap_or_else(|| Color::white(0.044));
        let fg = theme.text.unwrap_or(WHITE);
        p.fill(a, 13., bg.fade(theme.surface_opacity.unwrap_or(1.0)));
        p.text(vec2(a.left() + 15., (a.center().y - l.size.y * 0.5).round()), &l, fg);
        sub(a, w - size - 14., (a.height() * 0.5 - 17.).round(), size, 34.)
    }
    pub(crate) fn setting_switch(&self, ui: &mut Ui, label: &str, mut value: bool) -> bool {
        let a = self.setting_with(ui, label, 52.);
        let r = ui.in_rect(label, sub(a, 0., 3., 52., 32.), |ui| ui.add(Toggle::new(&mut value).scale(0.86).tint(accent_color())));
        ui.ctx.access_label(r.id, label);
        r.changed()
    }
}
/// One of several choices. Returns how far it is pointed at, and how far it is chosen.
fn choice(ui: &mut Ui, key: impl std::hash::Hash, a: Rect, label: &str, on: bool) -> (Response, f32, f32) {
    let id = ui.make_id(key);
    let r = ui.interact(id, a, Sense::Click);
    if let Some(n) = ui.access(id, rust_glass::accessibility::Role::RadioButton, a) {
        n.label(label).toggled(on);
    }
    if r.hovered {
        ui.ctx.cursor = rust_glass::context::Cursor::Pointer
    }
    let h = ui.ctx.animate_bool(id.with("hover"), r.hovered, Tuning::SNAP);
    let t = ui.ctx.animate_bool(id.with("on"), on, Tuning::SNAP);
    (r, h, t.clamp(0., 1.))
}

fn group(ui: &mut Ui, s: &str) {
    ui.space(14.);
    section_title(ui, s)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_lines_say_each_thing_once_and_hide_generated_names() {
        let line = |kind, subtitle: &str| item_line(&LibraryItem { kind, subtitle: subtitle.into(), ..Default::default() });
        assert_eq!(line(LibraryKind::Artist, "Artist"), "Artist");
        assert_eq!(line(LibraryKind::Playlist, "31abcdefghijklmnopqrstuvw0xy"), "Playlist");
        assert_eq!(line(LibraryKind::Playlist, "Loop Collective"), "Playlist, Loop Collective");
        assert_eq!(line(LibraryKind::Album, "Vera Lund"), "Album, Vera Lund");
        let counted = |kind| item_line(&LibraryItem { kind, count: Some(4), ..Default::default() });
        assert_eq!(counted(LibraryKind::LikedSongs), "4 songs");
        assert_eq!(counted(LibraryKind::Folder), "Folder");
    }
    #[test]
    fn filters_by_kind_and_text_and_keeps_pins_on_top() {
        let item = |name: &str, kind, pinned| LibraryItem { name: name.into(), uri: name.into(), kind, pinned, ..Default::default() };
        let all = [item("Ochre", LibraryKind::Album, false), item("Road", LibraryKind::Playlist, false), item("Дорога", LibraryKind::Playlist, true)];
        let names = |kind, q| filter(all.iter(), kind, q, LibrarySort::Recents).into_iter().map(|i| i.name).collect::<Vec<_>>();
        assert_eq!(names(None, ""), ["Дорога", "Ochre", "Road"], "without dates the order stays as it came");
        assert_eq!(names(Some(0), ""), ["Дорога", "Road"]);
        assert_eq!(names(None, " дОРо "), ["Дорога"]);
        assert!(names(Some(2), "").is_empty());
        let vera = LibraryItem { subtitle: "Artist".into(), ..item("Vera", LibraryKind::Artist, false) };
        assert!(filter([vera].iter(), None, "artist", LibrarySort::Name).is_empty(), "every artist is an Artist");
        let twice = [item("Road", LibraryKind::Playlist, false), item("Road", LibraryKind::Playlist, false)];
        assert_eq!(filter(twice.iter(), None, "road", LibrarySort::Name).len(), 1, "a list and its folder both have it");
    }
    #[test]
    fn sorts_the_library_four_ways() {
        let item = |name: &str, kind, by: &str, added: &str, played: &str| LibraryItem { name: name.into(), kind, subtitle: by.into(), added_at: added.into(), played_at: played.into(), ..Default::default() };
        let all = [
            item("Mix", LibraryKind::Playlist, "You", "2026-01-05T00:00:00Z", ""),
            item("Trips", LibraryKind::Folder, "", "", ""),
            item("ember", LibraryKind::Album, "Vera Lund", "2026-01-01T00:00:00Z", "2026-02-01T00:00:00Z"),
            item("Night Ferry", LibraryKind::Artist, "Artist", "2026-01-09T00:00:00Z", ""),
            item("Liked Songs", LibraryKind::LikedSongs, "", "", ""),
            item("Coast", LibraryKind::Playlist, "31abcdefghijklmnopqrstuvw0xy", "2026-01-03T00:00:00Z", "2025-12-01T00:00:00Z"),
        ];
        let names = |sort| filter(all.iter(), None, "", sort).into_iter().map(|i| i.name).collect::<Vec<_>>();
        assert_eq!(names(LibrarySort::Recents), ["Liked Songs", "ember", "Night Ferry", "Mix", "Coast", "Trips"]);
        assert_eq!(names(LibrarySort::Added), ["Liked Songs", "Night Ferry", "Mix", "Coast", "ember", "Trips"]);
        assert_eq!(names(LibrarySort::Name), ["Coast", "ember", "Liked Songs", "Mix", "Night Ferry", "Trips"]);
        assert_eq!(names(LibrarySort::Creator), ["Liked Songs", "Mix", "Night Ferry", "ember", "Coast", "Trips"], "a generated name is no creator");
    }
}
