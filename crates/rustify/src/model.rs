use super::*;
pub use crate::i18n::Language;
pub use rustify_core::spclient::AudioQuality;

pub const LIKED: &str = COLLECTION_TRACKS_URI;
pub const LOCAL: &str = "rustify:files";
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Route {
    Home(String),
    Search(String),
    Library(String),
    Item(String, u64),
    Recents(u64),
    Files,
    Settings,
    Profile,
    Lyrics(String),
    User(String),
}
impl Route {
    pub fn home() -> Self {
        Self::Home(String::new())
    }
    pub fn library() -> Self {
        Self::Library(String::new())
    }
    pub fn item(u: &str) -> Self {
        Self::Item(if u == LIKED_SONGS_URI { LIKED } else { u }.into(), 0)
    }
    pub fn uri(&self) -> &str {
        match self {
            Self::Item(u, _) | Self::Library(u) => u,
            Self::Files => LOCAL,
            _ => "",
        }
    }
    pub fn link(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let uri = if let Some(link) = raw.strip_prefix("https://open.spotify.com/") {
            let mut parts = link
                .split(['?', '#'])
                .next()?
                .trim_matches('/')
                .split('/')
                .rev();
            let id = parts.next()?;
            format!("spotify:{}:{id}", parts.next()?)
        } else {
            raw.to_owned()
        };
        if rustify_core::dj::is_uri(&uri) {
            return Some(Self::item(rustify_core::dj::URI));
        }
        let mut parts = uri.split(':');
        if parts.next() != Some("spotify") {
            return None;
        }
        let k = parts.next()?;
        let id = parts.next()?;
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        {
            return None;
        }
        if k == "user" && parts.next() == Some("folder") {
            return Some(Self::Library(uri));
        }
        if k == "user" {
            return Some(Self::User(uri));
        }
        matches!(
            k,
            "track"
                | "playlist"
                | "artist"
                | "album"
                | "episode"
                | "show"
                | "collection"
                | "audiobook"
                | "chapter"
        )
        .then(|| {
            Self::item(
                &uri.replace("spotify:audiobook:", "spotify:show:")
                    .replace("spotify:chapter:", "spotify:episode:"),
            )
        })
    }
}

#[derive(Clone)]
pub enum Page {
    Home(HomeData),
    Browse(Vec<BrowseCard>),
    Search(SearchData),
    Library(LibraryV3),
    List(PlaylistPage),
    Album(AlbumPage),
    Artist(ArtistPage),
    Show(ShowPage, Vec<Track>),
    Episode(podcast::Episode),
    Track(Track),
    Recent(RecentsPage),
    Files(Vec<Track>),
    Profile(actions::UserProfile),
    Lyrics(lyrics::Lyrics),
    User(UserProfileView),
}
impl Page {
    pub fn playback(&self) -> Option<(&str, &str, &[Track])> {
        Some(match self {
            Self::List(p) => (item_title(&p.uri, &p.title), &p.uri, &p.tracks),
            Self::Album(p) => (&p.title, &p.uri, &p.tracks),
            Self::Artist(p) => (&p.name, &p.uri, &p.top_tracks),
            Self::Show(p, ts) => (&p.show.name, &p.show.uri, ts),
            Self::Track(t) => (&t.title, &t.uri, std::slice::from_ref(t)),
            Self::Files(ts) => (tr("Local Files"), LOCAL, ts),
            Self::Search(s) => (tr("Search"), "", &s.tracks),
            _ => return None,
        })
    }
    pub fn color(&self) -> Option<u32> {
        match self {
            Self::List(p) => p.color,
            Self::Album(p) => p.color,
            Self::Artist(p) => p.color,
            Self::Show(p, _) => p.show.color,
            Self::Episode(e) => e.color,
            Self::Track(t) => t.color,
            Self::User(p) => p.color,
            _ => None,
        }
    }
}

/// Local playlist cover art, keyed by the playlist URI. The image is copied
/// into the app's data dir and loaded by the worker without network requests.
pub fn playlist_cover_art(path: &str) -> ImageSet {
    ImageSet {
        sources: vec![ImageSource {
            url: format!("rustify-cover:{path}"),
            width: Some(640),
            height: Some(640),
        }],
    }
}

pub fn apply_playlist_covers(page: &mut Page, covers: &HashMap<String, String>) {
    let mut card = |c: &mut Card| {
        if let Some(path) = covers.get(&c.uri) {
            c.art = playlist_cover_art(path);
        }
    };
    match page {
        Page::List(l) => {
            if let Some(path) = covers.get(&l.uri) {
                l.art = playlist_cover_art(path);
            }
        }
        Page::Library(l) => {
            for item in &mut l.items {
                if item.kind == LibraryKind::Playlist {
                    if let Some(path) = covers.get(&item.uri) {
                        item.art = playlist_cover_art(path);
                    }
                }
            }
        }
        Page::Home(h) => {
            for section in &mut h.sections {
                for c in &mut section.cards {
                    card(c);
                }
            }
        }
        Page::Search(s) => {
            if let Some(TopResult::Card(c)) = s.top.as_mut() {
                card(c);
            }
            for c in &mut s.playlists {
                card(c);
            }
        }
        Page::Recent(r) => {
            for item in &mut r.items {
                if let Some(path) = covers.get(&item.uri) {
                    item.art = playlist_cover_art(path);
                }
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Pane {
    #[default]
    None,
    Queue,
    Lyrics,
    Connect,
    AudioOutput,
    Details,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Transition {
    #[default]
    None,
    Reveal,
    Slide(f32),
    SlideX(f32),
    Morph,
}
pub const MORPH_DURATION: f64 = 0.26;
pub const PAGE_FADE: f64 = 0.26;
pub const SPINNER_FADE: f64 = 0.26;
#[derive(Clone)]
pub struct CoverMorph {
    pub art: ImageSet,
    /// Whether the cover is a circle where the flight starts and where it ends.
    pub round: [bool; 2],
    pub fallback: Icon,
    pub from: Rect,
    pub to: Rect,
    pub dest_route: Route,
    pub at: f64,
    pub reverse: bool,
}
#[derive(Clone)]
pub struct MorphBack {
    pub origin: Route,
    pub dest: Route,
    pub art: ImageSet,
    /// Whether the cover is a circle in the card and on the page.
    pub round: [bool; 2],
    pub fallback: Icon,
    pub card: Rect,
    pub hero: Option<Rect>,
}
#[derive(Clone)]
pub struct ArtistModal {
    pub uri: String,
    pub gallery: usize,
    pub pending: Option<usize>,
    pub dir: f32,
    pub at: f64,
    pub opened: f64,
    pub closing_at: Option<f64>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FpsLimit {
    Fps60,
    Fps90,
    #[default]
    #[serde(alias = "Monitor")]
    Adaptive,
}
impl FpsLimit {
    pub fn interval(self) -> Option<std::time::Duration> {
        match self {
            Self::Fps60 => Some(std::time::Duration::from_micros(16_666)),
            Self::Fps90 => Some(std::time::Duration::from_micros(11_111)),
            Self::Adaptive => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ArtworkQuality {
    Low,
    #[default]
    Default,
    Highest,
}
impl ArtworkQuality {
    pub const ALL: [Self; 3] = [Self::Low, Self::Default, Self::Highest];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Default => "Default",
            Self::Highest => "Highest",
        }
    }
}
/// The two versions of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Skin {
    #[default]
    Glass,
    Spotify,
}
impl Skin {
    pub const ALL: [(Self, &'static str); 2] = [(Self::Spotify, "Spotify"), (Self::Glass, "Liquid Glass")];
}
/// How the line that is being sung lights up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LyricMode {
    Word,
    Line,
    #[default]
    Fill,
}
impl LyricMode {
    pub const ALL: [(Self, &'static str); 3] = [(Self::Word, "By word"), (Self::Line, "By line"), (Self::Fill, "Fill")];
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloseBehavior {
    #[default]
    MinimizeToTray,
    Quit,
}
/// How the library column shows what is saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LibraryView {
    CompactList,
    #[default]
    List,
    CompactGrid,
    Grid,
}
impl LibraryView {
    pub const ALL: [(Self, &'static str, Icon); 4] = [
        (Self::CompactList, "Compact list", Icon::ListCompact),
        (Self::List, "Default list", Icon::List),
        (Self::CompactGrid, "Compact grid", Icon::GridSmall),
        (Self::Grid, "Default grid", Icon::Grid),
    ];
}
/// Order of the library. Pinned entries stay on top in all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LibrarySort {
    #[default]
    Recents,
    Added,
    Name,
    Creator,
}
impl LibrarySort {
    pub const ALL: [(Self, &'static str); 4] = [(Self::Recents, "Recents"), (Self::Added, "Recently added"), (Self::Name, "Alphabetical"), (Self::Creator, "Creator")];
}
/// Sizes of the interface, the same steps as in Spotify. The usual one is in the middle.
const ZOOM: [f32; 7] = [0.7, 0.8, 0.9, 1., 1.1, 1.2, 1.3];
/// Steps there are in either direction.
pub const ZOOM_STEPS: i8 = 3;
/// The factor `steps` away from the usual size.
pub fn zoom(steps: i8) -> f32 {
    ZOOM[(ZOOM_STEPS + steps.clamp(-ZOOM_STEPS, ZOOM_STEPS)) as usize]
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistSort {
    #[default]
    Custom,
    Title,
    Artist,
    Album,
    Added,
    Duration,
}
impl PlaylistSort {
    pub fn default_desc(self) -> bool {
        matches!(self, Self::Added)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PlaylistSortSetting {
    pub key: PlaylistSort,
    pub desc: bool,
}
impl PlaylistSortSetting {
    pub fn new(key: PlaylistSort) -> Self {
        Self {
            key,
            desc: key.default_desc(),
        }
    }
}
pub const PLAYLIST_SORTS: [PlaylistSort; 6] = [
    PlaylistSort::Custom,
    PlaylistSort::Title,
    PlaylistSort::Artist,
    PlaylistSort::Album,
    PlaylistSort::Added,
    PlaylistSort::Duration,
];
pub const LIKED_SORTS: [PlaylistSort; 5] = [
    PlaylistSort::Added,
    PlaylistSort::Title,
    PlaylistSort::Artist,
    PlaylistSort::Album,
    PlaylistSort::Duration,
];
pub fn playlist_sort_label(key: PlaylistSort, liked: bool) -> &'static str {
    match key {
        PlaylistSort::Custom => tr("Custom order"),
        PlaylistSort::Title => tr("Title"),
        PlaylistSort::Artist => tr("Artist"),
        PlaylistSort::Album => tr("Album"),
        PlaylistSort::Added if liked => tr("Recently added"),
        PlaylistSort::Added => tr("Added to playlist"),
        PlaylistSort::Duration => tr("Duration"),
    }
}
pub fn playlist_sort_order(tracks: &[Track], setting: PlaylistSortSetting) -> Vec<usize> {
    let mut order: Vec<usize> = (0..tracks.len()).collect();
    if setting.key == PlaylistSort::Custom || tracks.len() < 2 {
        return order;
    }
    let desc = setting.desc;
    order.sort_by(|&ia, &ib| {
        let a = &tracks[ia];
        let b = &tracks[ib];
        let cmp = match setting.key {
            PlaylistSort::Custom => std::cmp::Ordering::Equal,
            PlaylistSort::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            PlaylistSort::Artist => a
                .artist_names
                .to_lowercase()
                .cmp(&b.artist_names.to_lowercase()),
            PlaylistSort::Album => {
                let an = a.album.as_ref().map_or("", |x| x.name.as_str());
                let bn = b.album.as_ref().map_or("", |x| x.name.as_str());
                an.to_lowercase().cmp(&bn.to_lowercase())
            }
            PlaylistSort::Added => {
                return match (a.added_at.is_empty(), b.added_at.is_empty()) {
                    (true, true) => std::cmp::Ordering::Equal,
                    (true, false) => std::cmp::Ordering::Greater,
                    (false, true) => std::cmp::Ordering::Less,
                    _ if desc => b.added_at.cmp(&a.added_at),
                    _ => a.added_at.cmp(&b.added_at),
                };
            }
            PlaylistSort::Duration => a.duration_ms.cmp(&b.duration_ms),
        };
        if desc {
            cmp.reverse()
        } else {
            cmp
        }
    });
    order
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Extras {
    /// Version of the interface. `None` until the listener has chosen one.
    pub skin: Option<Skin>,
    pub last_volume: Option<f32>,
    pub history: Vec<String>,
    pub discord: bool,
    pub discord_migrated: bool,
    pub canvas: bool,
    pub reduce: bool,
    /// The library is folded to covers.
    pub compact: bool,
    pub library_view: LibraryView,
    pub library_sort: LibrarySort,
    /// Width the listener gave the library. 0 is the usual one.
    pub library_width: f32,
    /// Steps larger or smaller than usual, for [`zoom`].
    pub zoom: i8,
    pub eco: bool,
    pub fps_limit: FpsLimit,
    pub close_behavior: CloseBehavior,
    pub plain: bool,
    pub output: Option<String>,
    pub audio_quality: AudioQuality,
    /// Change it with [`Desk::set_artwork`].
    pub artwork: ArtworkQuality,
    #[serde(default)]
    pub language: Option<Language>,
    pub no_keys: bool,
    pub no_connect: bool,
    pub custom_css: bool,
    pub skip_dj_speech: bool,
    #[serde(default)]
    pub dj_access: Option<bool>,
    pub connect_id: String,
    #[serde(default = "normal_size")]
    pub lyric_size: usize,
    pub offset: i32,
    pub lyric_mode: LyricMode,
    /// From before there were modes. [`Desk::new`] turns it into one.
    #[serde(skip_serializing)]
    pub no_sweep: bool,
    /// Offline cache of search-history entities; listening history is separate.
    #[serde(default)]
    pub local_recent: Vec<RecentItem>,
    #[serde(default)]
    pub search_history_v2: bool,
    #[serde(default)]
    pub hidden_recent: Vec<String>,
    #[serde(default)]
    pub blocked_artists: Vec<String>,
    pub eq_enabled: bool,
    #[serde(default = "flat_eq")]
    pub eq_gains: [f32; EQ_BANDS],
    pub eq_preset: usize,
    pub eq_pro: bool,
    pub eq_detail: [f32; 6],
    pub eq_preamp: Option<f32>,
    pub eq_no_spectrum: bool,
    #[serde(
        default,
        alias = "eq_underwater",
        deserialize_with = "crate::equalizer::deserialize_effect_index"
    )]
    pub eq_effect: u8,
    pub eq_saved: Vec<(String, equalizer::Curve)>,
    pub eq_devices: HashMap<String, equalizer::Profile>,
    pub eq_name: Option<String>,
    #[serde(default)]
    pub playlist_sort: HashMap<String, PlaylistSortSetting>,
    /// Playlists whose songs go over into each other, by URI.
    pub mixes: HashMap<String, mixer::Mix>,
    /// Local cover images (playlist URI -> file path inside the data dir).
    #[serde(default)]
    pub playlist_covers: HashMap<String, String>,
}
fn normal_size() -> usize {
    1
}
fn flat_eq() -> [f32; EQ_BANDS] {
    [0.0; EQ_BANDS]
}
pub const EQ_CUSTOM: usize = EQ_PRESETS.len();
pub const EQ_PRESETS: &[(&str, [f32; EQ_BANDS])] = &[
    ("Flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Acoustic", [4.0, 3.0, 1.0, 1.5, 2.5, 2.0]),
    ("Bass Booster", [5.0, 4.0, 3.0, 1.0, 0.0, 0.0]),
    ("Bass Reducer", [-3.0, -3.0, -1.0, 0.0, 0.0, 0.0]),
    ("Classical", [4.0, 3.0, 0.0, 0.0, 0.0, 3.0]),
    ("Dance", [5.0, 3.0, 0.0, 1.0, 3.0, 4.0]),
    ("Deep", [4.0, 2.0, 0.0, 1.0, 3.0, 2.0]),
    ("Electronic", [4.0, 2.0, 0.0, 0.0, 3.0, 5.0]),
    ("Hip-Hop", [5.0, 3.0, 0.0, 1.0, 2.0, 1.0]),
    ("Jazz", [3.0, 1.0, 0.0, 1.0, 2.0, 3.0]),
    ("Latin", [3.0, 0.0, 0.0, 1.0, 3.0, 4.0]),
    ("Loudness", [5.0, 3.0, 0.0, 0.0, 3.0, 4.0]),
    ("Lounge", [3.0, 0.0, 0.0, 0.0, 2.0, 3.0]),
    ("Piano", [3.0, 1.0, 0.0, 1.0, 2.0, 3.0]),
    ("Pop", [-1.0, -1.0, 2.0, 3.0, 2.0, 0.0]),
    ("R&B", [4.0, 2.0, 0.0, 1.0, 2.0, 1.0]),
    ("Rock", [4.0, 2.0, 0.0, 1.0, 3.0, 4.0]),
    ("Small Speakers", [4.0, 2.0, 0.0, -1.0, -2.0, -2.0]),
    ("Spoken Word", [-2.0, -1.0, 0.0, 2.0, 3.0, 1.0]),
    ("Treble Booster", [0.0, 0.0, 0.0, 1.0, 3.0, 5.0]),
    ("Treble Reducer", [0.0, 0.0, 0.0, -2.0, -3.0, -3.0]),
    ("Vocal Booster", [-1.0, -2.0, 0.0, 3.0, 3.0, 2.0]),
];
impl Extras {
    /// Rich Presence is on by default now that Rustify ships a built-in Discord
    /// application. Existing configs predate the marker and migrate once;
    /// turning the toggle off afterwards is preserved.
    pub fn migrate_discord_default(&mut self) -> bool {
        if self.discord_migrated {
            return false;
        }
        self.discord_migrated = true;
        self.discord = true;
        true
    }
    pub fn toggle_mute(&mut self, current: f32) -> f32 {
        if current > 0.0 {
            self.last_volume = Some(current);
            0.0
        } else {
            self.last_volume.unwrap_or(0.3)
        }
    }

    pub fn remember(&mut self, q: &str) {
        if q.trim().is_empty() {
            return;
        }
        self.history.retain(|s| !s.eq_ignore_ascii_case(q));
        self.history.insert(0, q.into());
        self.history.truncate(10)
    }
}
pub type Pages = HashMap<Route, Arc<Page>>;
#[derive(Default)]
pub struct View {
    pub eq: equalizer::Editor,
    pub plan: String,
    pub market: String,
    pub edit_when_ready: Option<String>,
    pub membership: HashMap<String, bool>,
    pub revision: u64,
    pub radio_seq: u64,
    pub remote_ab: connect::RemoteAbRepeat,
    pub mini_requested: bool,
    pub mini_artwork: mini::MiniArtwork,
    pub mini_lyrics: mini::MiniLyricsCache,
    pub recent_start: Option<(String, f64)>,
    pub past: Vec<Route>,
    pub forward: Vec<Route>,
    pub entered: f64,
    pub query: String,
    pub search_at: Option<f64>,
    pub focus_search: bool,
    /// Some text field has the keyboard, so letters are not shortcuts.
    pub editing: bool,
    /// The search field has it.
    pub searching: bool,
    /// Library filter, an index into `library::KINDS`. `None` shows everything.
    pub kind: Option<usize>,
    /// The library entry Tab lands on. Up and Down move it, so the list is one stop, not forty.
    pub shelf_row: usize,
    /// The filtered library, the whole one and the open folder, in order. Kept until something
    /// they depend on changes.
    pub found: [Option<library::Found>; 3],
    /// The search of the library alone: whether it is open, has the keyboard, and what it says.
    pub library_search: bool,
    pub library_typing: bool,
    pub library_focus: bool,
    pub library_query: String,
    /// The button that the menu of sort orders and views grows from.
    pub library_sort: Rect,
    /// The list that played last, and since when which ones did. Spotify learns that later.
    pub library_last: String,
    pub library_played: HashMap<String, String>,
    /// The library shows covers only.
    pub rail: bool,
    /// The window is narrow enough to fold the library by itself, and the listener opened it.
    pub library_narrow: bool,
    pub library_open: bool,
    /// The window is too narrow for the library to open at all, as in a small tile.
    pub library_stuck: bool,
    /// Where the edge of the library was drawn, and how far it is dragged, past limits too.
    pub library_edge: Rect,
    pub library_pull: f32,
    /// Lists and texts that were asked to show everything.
    pub opened: HashSet<String>,
    /// Home categories stay in place while the next one loads.
    pub chips: Vec<HomeChip>,
    /// The Home facet that is sliding out while another one slides in.
    pub home_prev: Option<HomeData>,
    pub home_dir: f32,
    pub home_at: f64,
    /// Glass that floats over the page: the player, and the search field of the rail.
    pub floating: [Rect; 2],
    /// How far the page is scrolled.
    pub page_scroll: f32,
    /// The line of buttons in the head of a list, where the Spotify version puts its sort order.
    pub head_actions: Rect,
    /// The button the player menu grows from, and whether volume is in reach without it.
    pub more: Rect,
    pub more_has_volume: bool,
    pub local_filter: String,
    pub pane: Pane,
    pub last_pane: Pane,
    pub expanded: bool,
    pub seek: Option<f32>,
    pub menu: Option<menus::Menu>,
    pub menu_pos: Vec2,
    pub menu_time: f64,
    pub menu_focus: bool,
    pub menu_exit: Option<menus::MenuExit>,
    pub submenu: Option<menus::Submenu>,
    pub submenu_pos: Vec2,
    pub submenu_time: f64,
    pub right_targets: Vec<(Rect, menus::Menu)>,
    /// How many of them belong to the page, and so lie under the player.
    pub page_targets: usize,
    pub create_add_track: Option<Track>,
    pub sleep: Option<SleepTimer>,
    pub credits: Option<credits::Modal>,
    pub logout: bool,
    pub proxy: proxy::Form,
    /// The proxy changed, so the session has to be built again.
    pub reconnect: bool,
    /// Settings asked for it. `Rustify::update` has the window and the timings it needs.
    pub copy_debug_info: bool,
    pub cache_bytes: Option<u64>,
    pub scanning: bool,
    pub rescan: bool,
    pub error_serial: u64,
    pub empty_next_serial: u64,
    pub finished: u64,
    pub saved_at: f64,
    pub snapshot_ready: bool,
    pub last_presence: Option<(String, bool, i64)>,
    pub pending_play: Option<Route>,
    pub restore: Option<Route>,
    pub started: bool,
    pub outputs: Option<Vec<(String, String)>>,
    pub fullscreen: bool,
    /// The window was maximized before it filled the screen.
    pub was_maximized: bool,
    pub media_tried: bool,
    pub media_error: bool,
    pub stage: stage::Stage,
    pub loading_done: Option<f64>,
    pub loading_out_from: f32,
    pub loading_since: Option<f64>,
    pub page_in_at: f64,
    pub cover_morph: Option<CoverMorph>,
    pub morph_back: Option<MorphBack>,
    pub hero_current: Option<(Route, Rect)>,
    pub rendering_old: bool,
    pub search_history_open: bool,
    pub search_rect: Rect,
    pub history_searches: Vec<RecentItem>,
    pub history_loading: bool,
    pub history_at: f64,
    /// Kind of results the search page is narrowed to.
    pub search_kind: &'static str,
    pub search_filter: usize,
    /// When the current UI language was picked, for the fade/slide swap.
    pub lang_at: f64,
    /// The big cover has been shown once.
    pub showcased: bool,
    /// The Aesthetic mode and its colour, read once.
    pub vibe: Option<(bool, usize)>,
    /// The mode shows the words; otherwise the row of covers.
    pub vibe_lyrics: bool,
    /// When the row of covers last moved, and which way.
    pub vibe_turn: (f64, f32),
    /// The search field has no background of its own.
    pub bare_search: bool,
    /// Style of the Aesthetic mode, other songs dimmed, and the cover behind; read once.
    pub room: Option<(u8, bool, bool)>,
    pub room_menu: bool,
    /// The Aesthetic mode fills the whole screen.
    pub immersive: bool,
    /// The songs heard in this run, the latest last.
    pub played: Vec<Track>,
    /// Pictures of one's own for the banner and the sidebar, read once.
    pub pictures: Option<[Option<(ImageId, f32)>; 3]>,
    /// Scroll position of each search page and filter. The state of a scroll
    /// area is forgotten when it is not drawn for a while.
    pub search_scroll: HashMap<(Route, usize), Place>,
    /// Where the endless list of the search page drawn last starts on screen.
    pub search_list: Option<(ListKind, f32)>,
    pub search_loading: HashSet<(Route, SearchGroup)>,
    pub search_errors: HashMap<(Route, SearchGroup), &'static str>,
    pub transition: Transition,
    pub transition_at: f64,
    pub next_transition: Option<Transition>,
    pub side_index: usize,
    pub prev_route: Option<Route>,
    pub prev_page: Option<Arc<Page>>,
    pub artist_modal: Option<ArtistModal>,
    pub artist_years: HashMap<String, Option<u32>>,
    pub bar_old: Option<Track>,
    pub bar_since: f64,
    pub bar_sign: f32,
    pub player_more: Option<Rect>,
    pub connect: connect::ConnectState,
    pub remote_tracks: HashMap<String, Track>,
    pub connect_fetching: HashSet<String>,
    pub connect_skipped: HashSet<String>,
    pub connect_fetch_at: f64,
    pub connect_remote: String,
    pub connect_prefetched: String,
    pub connect_pending: Option<(String, f64)>,
    pub connect_volume: Option<RemoteVolume>,
    pub connect_active: Option<connect::DeviceView>,
    pub connect_prev_active: Option<connect::DeviceView>,
    pub connect_switch_at: f64,
}
/// An endless list on the search page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListKind {
    Tracks,
    Cards,
}
impl ListKind {
    /// Items in a row and the height of a row, in a list this wide.
    pub fn rows(self, width: f32) -> (usize, f32) {
        match self {
            Self::Tracks => (1, 60.),
            Self::Cards => {
                let (count, gap, w) = card_columns(width);
                (count, w + 59. + gap)
            }
        }
    }
}
/// Number of cards in a row of this width, the gap and the width of a card.
pub fn card_columns(width: f32) -> (usize, f32, f32) {
    let count = (width / 166.).floor().clamp(3., 10.) as usize;
    let gap = 18.;
    (count, gap, (width + gap) / count as f32 - gap)
}
/// A scroll position that stays at the same item when the width changes, and
/// with it the number of cards in a row.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    pub y: f32,
    /// The list, and where it starts in the content.
    list: Option<(ListKind, f32)>,
    width: f32,
    /// The item at the top, and how much of its row is scrolled away. There is
    /// none while the page is above the list.
    pub item: Option<usize>,
    part: f32,
}
impl Place {
    /// Takes over a position the reader scrolled to. The item stays the same
    /// if the position did, so going through several widths adds up to nothing.
    pub fn scrolled(&mut self, y: f32) {
        if (y - self.y).abs() <= 0.5 {
            return;
        }
        self.y = y;
        self.item = None;
        if let Some((kind, top)) = self.list.filter(|(_, top)| y > *top) {
            let (count, height) = kind.rows(self.width);
            let row = ((y - top) / height).round();
            self.item = Some(row as usize * count);
            self.part = (y - top) / height - row;
        }
    }
    /// Notes the layout of this frame. Returns `true` if the position moved.
    pub fn laid_out(&mut self, list: Option<(ListKind, f32)>, width: f32) -> bool {
        let same = self.width == width
            && match (self.list, list) {
                (Some((a, x)), Some((b, y))) => a == b && (x - y).abs() <= 1.,
                (a, b) => a == b,
            };
        if same {
            return false;
        }
        let old = self.y;
        let first = self.list.is_none();
        (self.list, self.width) = (list, width);
        if first {
            self.y = f32::NEG_INFINITY;
            self.scrolled(old);
        } else if let (Some(item), Some((kind, top))) = (self.item, list) {
            let (count, height) = kind.rows(width);
            self.y = (top + ((item / count) as f32 + self.part) * height).max(0.);
        }
        (self.y - old).abs() > 0.5
    }
    pub fn resized(&mut self, width: f32) -> bool {
        self.laid_out(self.list, width)
    }
}
#[derive(Clone)]
pub struct RemoteVolume {
    pub target: String,
    pub value: f32,
    pub changed_at: f64,
    pub sent_at: f64,
}
pub enum SleepTimer {
    Minutes {
        until: std::time::Instant,
        minutes: u64,
    },
    EndOfTrack {
        uri: String,
    },
}

pub fn friendly(e: &str) -> &'static str {
    if e.contains("http status 429") {
        tr("Spotify rate limit reached. Wait a minute and try again.")
    } else if e.contains("http status 403") {
        tr("This track can’t be played on your account. It may be restricted by explicit-content settings, unavailable in your region, or require Premium.")
    } else if e.contains("http status 401")
        || e.contains("token refresh failed")
        || e.contains("no access token")
    {
        tr("Session expired. Sign in again from Settings.")
    } else if e.contains("output") {
        tr("Check your audio output device and try again.")
    } else if e.contains("local file") {
        tr("File unavailable. Rescan your music folders.")
    } else {
        tr("Couldn’t load this item. Check your connection and try again.")
    }
}
/// Order of the places in the library column. Pages slide in from the side they are on.

fn parse_iso_seconds(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |start: usize, len: usize| -> Option<i64> {
        std::str::from_utf8(&b[start..start + len]).ok()?.parse().ok()
    };
    let (y, m, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hh, mm, ss) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400 + hh * 3_600 + mm * 60 + ss)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m, d)
}

fn ago_key(lang: Language, n: i64, unit: &str) -> String {
    let one = match lang {
        Language::Russian => n % 10 == 1 && n % 100 != 11,
        _ => n == 1,
    };
    let few = matches!(lang, Language::Russian | Language::Polish) && {
        let last = n % 10;
        let last2 = n % 100;
        (2..=4).contains(&last) && !(12..=14).contains(&last2)
    };
    if one {
        format!("{{count}} {unit} ago")
    } else if few {
        format!("{{count}} {unit}s few ago")
    } else if matches!(lang, Language::Russian | Language::Polish) {
        format!("{{count}} {unit}s many ago")
    } else {
        format!("{{count}} {unit}s ago")
    }
}

pub fn format_added_at(iso: &str) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let Some(ts) = parse_iso_seconds(iso) else {
        return String::new();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let diff = (now - ts).max(0);
    if diff < 60 {
        return tr("Just now").into();
    }
    let lang = i18n::current();
    let (n, unit) = if diff < 3_600 {
        (diff / 60, "minute")
    } else if diff < 86_400 {
        (diff / 3_600, "hour")
    } else if diff < 7 * 86_400 {
        (diff / 86_400, "day")
    } else if diff < 28 * 86_400 {
        (diff / (7 * 86_400), "week")
    } else {
        let (y, m, d) = civil_from_days(ts.div_euclid(86_400));
        if lang == Language::English {
            const MONTHS: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            return format!("{} {}, {}", MONTHS[(m - 1) as usize], d, y);
        }
        if lang == Language::Spanish {
            return format!("{d:02}/{m:02}/{y}");
        }
        return format!("{d:02}.{m:02}.{y}");
    };
    tf(&ago_key(lang, n, unit), &[("count", &n.to_string())])
}

pub fn sidebar_index(route: &Route) -> Option<usize> {
    match route {
        Route::Search(_) => Some(0),
        Route::Home(_) => Some(1),
        Route::Recents(_) => Some(2),
        Route::Files => Some(3),
        Route::Library(_) => Some(4),
        _ => None,
    }
}
/// Name of a list or track, with Spotify's built-in ones translated.
pub fn item_title<'a>(uri: &str, title: &'a str) -> &'a str {
    if matches!(uri, COLLECTION_TRACKS_URI | LIKED_SONGS_URI) {
        tr("Liked Songs")
    } else if matches!(title, "Your Episodes" | "Unavailable track") {
        tr(title)
    } else {
        title
    }
}
pub fn as_card(t: &Track) -> Card {
    Card {
        uri: t.uri.clone(),
        kind: EntityKind::Track,
        title: t.title.clone(),
        subtitle: t.artist_names.clone(),
        art: t.art.clone(),
        color: t.color,
        round: false,
        track: Some(t.clone()),
    }
}
pub fn recent_item_from_card(c: &Card) -> RecentItem {
    RecentItem {
        uri: c.uri.clone(),
        kind: c.kind,
        title: c.title.clone(),
        subtitle: strip_html(&c.subtitle),
        art: c.art.clone(),
        color: c.color,
        added_at: String::new(),
    }
}
pub fn recent_item_from_track(t: &Track) -> RecentItem {
    RecentItem {
        uri: t.uri.clone(),
        kind: if t.uri.starts_with("spotify:episode:") {
            EntityKind::Other
        } else {
            EntityKind::Track
        },
        title: t.title.clone(),
        subtitle: t.artist_names.clone(),
        art: t.art.clone(),
        color: t.color,
        added_at: String::new(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_place_stays_at_its_item_through_widths() {
        let list = Some((ListKind::Cards, 57.));
        let mut p = Place::default();
        p.scrolled(4000.);
        p.laid_out(list, 1076.);
        let (y, item) = (p.y, p.item.unwrap());
        assert!(y == 4000. && item > 0 && item % 6 == 0);
        // A drawer slides open and shut: every width on the way is drawn.
        for w in (500..=1076).rev().chain(500..=1076) {
            p.resized(w as f32);
            p.scrolled(p.y);
            p.laid_out(list, w as f32);
            let (count, height) = ListKind::Cards.rows(w as f32);
            let top = 57. + (item / count) as f32 * height;
            assert!((p.y - top).abs() <= height * 0.51, "width {w}");
            assert_eq!(p.item, Some(item));
        }
        assert!((p.y - y).abs() < 0.5);

        // Songs keep their row when the shelves above them grow.
        let mut p = Place::default();
        p.scrolled(3000.);
        p.laid_out(Some((ListKind::Tracks, 2000.)), 1076.);
        assert!(p.laid_out(Some((ListKind::Tracks, 2150.)), 900.));
        assert!((p.y - 3150.).abs() < 0.5);
    }

    #[test]
    fn mute_preserves_quiet_volume_across_restart() {
        let mut prefs: Extras = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs.toggle_mute(0.0), 0.3);
        assert_eq!(prefs.toggle_mute(0.02), 0.0);
        let mut restored: Extras =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(restored.toggle_mute(0.0), 0.02);
    }
    #[test]
    fn equalizer_prefs_roundtrip_and_defaults() {
        let mut prefs = Extras::default();
        assert!(!prefs.eq_enabled);
        assert_eq!(prefs.eq_gains, [0.0; EQ_BANDS]);
        assert_eq!(prefs.eq_preset, 0);
        prefs.eq_enabled = true;
        prefs.eq_gains = EQ_PRESETS[2].1;
        prefs.eq_preset = 2;
        let restored: Extras =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert!(restored.eq_enabled);
        assert_eq!(restored.eq_gains, prefs.eq_gains);
        assert_eq!(restored.eq_preset, 2);
        let legacy: Extras = serde_json::from_str("{\"history\":[]}").unwrap();
        assert!(!legacy.eq_enabled);
        assert_eq!(legacy.eq_gains, [0.0; EQ_BANDS]);
        assert_eq!(legacy.eq_preset, 0);
        for (name, gains) in EQ_PRESETS {
            assert!(
                gains.iter().all(|g| g.abs() <= EQ_MAX_DB),
                "preset {name} out of range"
            );
        }
    }
    #[test]
    fn discord_defaults_on_with_one_time_opt_out() {
        let mut fresh = Extras::default();
        assert!(!fresh.discord_migrated);
        assert!(fresh.migrate_discord_default());
        assert!(fresh.discord);
        assert!(!fresh.migrate_discord_default());
        fresh.discord = false;
        let mut restored: Extras =
            serde_json::from_slice(&serde_json::to_vec(&fresh).unwrap()).unwrap();
        assert!(!restored.migrate_discord_default());
        assert!(!restored.discord);
        let mut legacy: Extras = serde_json::from_str("{\"discord\":false}").unwrap();
        assert!(legacy.migrate_discord_default());
        assert!(legacy.discord);
    }
    #[test]
    fn links() {
        assert_eq!(
            Route::link("https://open.spotify.com/intl-de/album/abcdef?si=x"),
            Some(Route::item("spotify:album:abcdef"))
        );
        assert_eq!(
            Route::link("spotify:playlist:37i9dQZF1F5p3rmiWPIYgZ"),
            Some(Route::item(LIKED))
        );
        assert_eq!(Route::link("other:track:abc"), None);
        assert_eq!(
            Route::link("spotify:user:a:folder:b"),
            Some(Route::Library("spotify:user:a:folder:b".into()))
        );
    }
    #[test]
    fn frame_rate_limit_defaults_to_adaptive() {
        let extras: Extras = serde_json::from_str("{}").unwrap();
        assert_eq!(extras.fps_limit, FpsLimit::Adaptive);
        assert_eq!(extras.close_behavior, CloseBehavior::MinimizeToTray);
        assert_eq!(extras.audio_quality, AudioQuality::Auto);
        assert_eq!(extras.artwork, ArtworkQuality::Default);
        assert_eq!(extras.language, None);
        assert!(!extras.custom_css);
        assert_eq!(
            FpsLimit::Fps60.interval(),
            Some(std::time::Duration::from_micros(16_666))
        );
        assert_eq!(
            FpsLimit::Fps90.interval(),
            Some(std::time::Duration::from_micros(11_111))
        );
        assert_eq!(FpsLimit::Adaptive.interval(), None);
    }
    #[test]
    fn history() {
        let mut x = Extras::default();
        for n in 0..15 {
            x.remember(&n.to_string())
        }
        x.remember("12");
        assert_eq!(x.history.len(), 10);
        assert_eq!(x.history[0], "12");
    }
}
