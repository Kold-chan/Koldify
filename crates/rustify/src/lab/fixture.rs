//! An offline catalog: invented artists, plus data that is broken on purpose.
//!
//! Active only while `RUSTIFY_FIXTURE` names a folder with `art/*.jpg` in it, so a `lab`
//! build without the variable still talks to Spotify. Paste one of the `BAD_*` links into
//! search to open a failing, endless, empty, malformed or very long page.
use super::*;

pub const BAD_OFFLINE: &str = "spotify:album:offline";
pub const BAD_ENDLESS: &str = "spotify:album:endless";
pub const BAD_EMPTY: &str = "spotify:playlist:empty";
pub const BAD_FIELDS: &str = "spotify:album:broken";
pub const BAD_HUGE: &str = "spotify:playlist:huge";
/// A page of the catalog shows up after this long, so loading states can be seen.
const LATENCY: Duration = Duration::from_millis(320);
const LONG: &str = "The Unreasonably Long Name of an Interlude That Became the Closing Track (Live at the Old Observatory, 2025 Remaster)";

/// Id, name, portrait, monthly listeners.
const ARTISTS: &[(&str, &str, &str, u64)] = &[
    ("vera", "Vera Lund", "p_vera", 4_218_604),
    ("ferry", "Night Ferry", "ferry", 911_020),
    ("oda", "Ода", "p_ode", 386_114),
    ("harbor", "Pale Harbor", "p_teo", 152_877),
    ("mikro", "Mikro Sonata", "p_kess", 64_310),
    ("quiet", "Тихий час", "p_mint", 1_204_551),
    ("juno", "Juno Vale", "p_juno", 9_840_233),
    ("teo", "Teo Marsh", "p_teo", 730_412),
    ("rain", "雨宿り", "rain", 88_401),
    ("loop", "Loop Collective", "lime", 2_013_998),
];
type Record = (&'static str, &'static str, &'static str, u32, &'static str, &'static [&'static str]);
/// Id (also the cover), title, artist id, color, year, tracks.
const ALBUMS: &[Record] = &[
    ("water", "Long Way Down to Water", "vera", 0xb06a4e, "2026", &["Low Sun", "Long Way Down to Water", "Harbour Glass", "Salt on the Door", "Everything We Kept", "Tidal Year", "Slow Machines", "A Room Facing East", "Undertow", "Evening, Finally"]),
    ("ferry", "Last Crossing", "ferry", 0x1b5a63, "2025", &["Deck Lights", "Cabin 412", "Fog Signal", "The Other Shore", "Engines Below", "Passengers", "Return Ticket", LONG]),
    ("oda", "Ода", "oda", 0xc2352b, "2026", &["Громче", "Ключи под ковриком", "Двор", "Никому не говори", "Пока не рассвело", "Последняя электричка", "Север", "Ода"]),
    ("harbor", "Contour Lines", "harbor", 0x8b8a86, "2024", &["Isobar", "Paper Coast", "Elevation", "Soft Edges", "Blue Ink", "Survey"]),
    ("mikro", "Études for Small Rooms", "mikro", 0x7f6a3c, "2023", &["Étude for Kettle and Window", "Étude for Two Chairs", "Radiator", "Stairwell, 4 a.m.", "Étude for a Door Left Open"]),
    ("quiet", "Тихий час", "quiet", 0xb7768a, "2025", &["Комната", "Плед", "Половина шестого", "Не звони", "Сонный трамвай", "Тише воды"]),
    ("arcade", "Glass Arcade", "juno", 0x5c4bb8, "2026", &["Coin Slot", "Glass Arcade", "Second Player", "High Score", "Continue?", "Attract Mode", "Insert Name"]),
    ("towers", "Violet Towers", "juno", 0x55309c, "2024", &["Lift", "Violet Towers", "Nobody on the Roof", "Antenna", "Late Checkout"]),
    ("hills", "Ochre", "teo", 0xb8702f, "2025", &["Dry Season", "Gravel", "Ochre", "Water Tower", "Two Dogs", "Porch Light"]),
    ("rain", "雨宿り", "rain", 0x2a3478, "2022", &["雨宿り", "傘の下", "窓", "三月の駅", "さよなら信号"]),
    ("lime", "LOOP 04", "loop", 0x9aad2a, "2026", &["Loop A", "Loop B", "Loop C (Extended)", "Locked Groove"]),
    ("ember", "Ember, Ember", "vera", 0x8c1220, "2023", &["Match", "Ember, Ember", "Red Room", "Smoke Signals", "Ash Wednesday"]),
];
/// Id (also the cover), title, owner, description.
const PLAYLISTS: &[(&str, &str, &str, &str)] = &[
    ("m_road", "Дорога домой", "You", "Электричка, наушники, последний свет за окном."),
    ("m_rain", "Rain on the window", "Spotify", "Slow guitars, soft drums and nowhere to be. Cover: Amayadori."),
    ("m_kitchen", "Kitchen radio", "You", ""),
    ("m_gym", "No skips, no drops", "Loop Collective", "Forty minutes at 132 BPM."),
    ("m_late", "Past midnight", "Spotify", "For when the building has gone quiet."),
];
const LYRICS: &[&str] = &[
    "The kettle clicks, the windows shine", "I leave the hallway light behind", "The road is thin, the hour is late",
    "The river doesn't mind the wait", "", "It's a long way down to water", "A long way down to you",
    "I count the steps, I lose the number", "And start again from two", "", "Your coat still hangs behind the door",
    "The salt has drawn a map on the floor", "I fold it small and take it along", "In case the tide has got it wrong", "",
    "It's a long way down to water", "A long way down to you", "And every lamp along the harbour", "Is burning halfway through",
    "", "So leave the gate, I know the way", "I've walked it every night this year",
];

fn dir() -> Option<PathBuf> {
    std::env::var_os("RUSTIFY_FIXTURE").map(PathBuf::from)
}
pub fn active() -> bool {
    dir().is_some()
}
/// Bytes of a cover named by a `fixture:` url. `None` leaves the url to the network.
pub fn image(url: &str) -> Option<Vec<u8>> {
    std::fs::read(dir()?.join("art").join(url.strip_prefix("fixture:")?)).ok()
}
fn art(name: &str) -> ImageSet {
    let url = format!("fixture:{name}.jpg");
    ImageSet { sources: vec![ImageSource { url, width: Some(640), height: Some(640) }] }
}
fn artist_ref(id: &str) -> ArtistRef {
    let name = ARTISTS.iter().find(|a| a.0 == id).map_or("", |a| a.1);
    ArtistRef { uri: format!("spotify:artist:{id}"), name: name.into() }
}
fn album_tracks(a: &Record) -> Vec<Track> {
    let by = artist_ref(a.2);
    a.5.iter()
        .enumerate()
        .map(|(i, title)| {
            // A fixed scramble keeps durations and play counts varied but identical on every run.
            let n = a.0.bytes().map(u64::from).sum::<u64>() * 7919 + i as u64 * 104_729;
            let mut artists = vec![by.clone()];
            if i % 5 == 3 {
                artists.push(artist_ref(ARTISTS[(n % 10) as usize].0));
            }
            artists.dedup();
            Track {
                uri: format!("spotify:track:{}{i}", a.0),
                title: title.to_string(),
                artist_names: artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
                artists,
                album: Some(AlbumRef { uri: format!("spotify:album:{}", a.0), name: a.1.into() }),
                duration_ms: 131_000 + n % 190_000,
                art: art(a.0),
                color: Some(a.3),
                playable: true,
                explicit: i == 2,
                track_number: i as u32 + 1,
                playcount: Some(48_000 + n * 131 % 31_000_000),
                ..Default::default()
            }
        })
        .collect()
}
pub fn all_tracks() -> Vec<Track> {
    ALBUMS.iter().flat_map(album_tracks).collect()
}
/// Every `step`-th track, so each playlist mixes albums in its own order.
fn mix(step: usize, len: usize) -> Vec<Track> {
    let all = all_tracks();
    (0..len).map(|i| all[(i * step + step) % all.len()].clone()).collect()
}
fn card(uri: String, kind: EntityKind, title: &str, subtitle: &str, cover: &str) -> Card {
    Card { uri, kind, title: title.into(), subtitle: subtitle.into(), art: art(cover), color: None, round: kind == EntityKind::Artist, track: None }
}
fn album_card(a: &Record) -> Card {
    card(format!("spotify:album:{}", a.0), EntityKind::Album, a.1, &artist_ref(a.2).name, a.0)
}
fn artist_card(a: &(&str, &str, &str, u64)) -> Card {
    card(format!("spotify:artist:{}", a.0), EntityKind::Artist, a.1, "Artist", a.2)
}
fn list_card(p: &(&str, &str, &str, &str)) -> Card {
    card(format!("spotify:playlist:{}", p.0), EntityKind::Playlist, p.1, if p.2 == "You" { "Playlist" } else { p.2 }, p.0)
}
fn show_card(id: &str, name: &str, by: &str) -> Card {
    card(format!("spotify:show:{id}"), EntityKind::Other, name, by, id)
}
fn home(facet: &str) -> HomeData {
    let chips = [("", "All"), ("music", "Music"), ("podcasts", "Podcasts"), ("audiobooks", "Audiobooks")]
        .map(|(id, label)| HomeChip { id: id.into(), label: label.into() })
        .to_vec();
    let section = |title: &str, cards: Vec<Card>| HomeSection { title: title.into(), subtitle: String::new(), cards };
    let shows = vec![show_card("pod_city", "Город говорит", "Студия на Лесной"), show_card("pod_slow", "Медленно", "Анна Рейн"), show_card("book", "The Lighthouse Inventory", "Read by Tom Ashe")];
    let sections = match facet {
        "podcasts" => vec![section("Your shows", shows)],
        "audiobooks" => Vec::new(),
        _ => vec![
            section("", vec![
                Card { art: ImageSet::default(), ..card(LIKED.into(), EntityKind::Playlist, "Liked Songs", "64 songs", "") },
                list_card(&PLAYLISTS[0]), album_card(&ALBUMS[0]), artist_card(&ARTISTS[6]), list_card(&PLAYLISTS[1]),
                shows[0].clone(), album_card(&ALBUMS[1]), list_card(&PLAYLISTS[2]),
            ]),
            section("Made for you", (0..7).map(|i| {
                let cover = ["m_late", "m_road", "p_juno", "m_kitchen", "badge", "m_gym", "p_vera"][i];
                card(format!("spotify:playlist:mix{i}"), EntityKind::Playlist, &format!("Daily Mix {}", i + 1), "Vera Lund, Ода, Juno Vale and more", cover)
            }).collect()),
            section("Jump back in", ALBUMS.iter().rev().map(album_card).collect()),
            section("New releases for you", ALBUMS.iter().filter(|a| a.4 == "2026").map(album_card).collect()),
            section("Your favorite artists", ARTISTS.iter().map(artist_card).collect()),
            section("Shows to try", shows),
        ],
    };
    HomeData { greeting: "Good evening".into(), chips, sections }
}
fn library() -> LibraryV3 {
    let item = |uri: String, kind, name: &str, subtitle: &str, cover: &str, pinned| LibraryItem { uri, kind, name: name.into(), subtitle: subtitle.into(), art: if cover.is_empty() { ImageSet::default() } else { art(cover) }, pinned, ..Default::default() };
    let mut items = vec![
        item(LIKED_SONGS_URI.into(), LibraryKind::LikedSongs, "Liked Songs", "64 songs", "", true),
        item("spotify:your-episodes".into(), LibraryKind::YourEpisodes, "Your Episodes", "3 new", "pod_city", true),
        item("spotify:user:mira:folder:trips".into(), LibraryKind::Folder, "Поездки", "4 playlists", "", false),
    ];
    for p in PLAYLISTS {
        items.push(item(format!("spotify:playlist:{}", p.0), LibraryKind::Playlist, p.1, p.2, p.0, p.0 == "m_road"));
    }
    for (album, artist) in ALBUMS.iter().zip(ARTISTS) {
        items.push(item(format!("spotify:album:{}", album.0), LibraryKind::Album, album.1, &artist_ref(album.2).name, album.0, false));
        items.push(item(format!("spotify:artist:{}", artist.0), LibraryKind::Artist, artist.1, "", artist.2, false));
    }
    items.push(item("spotify:show:pod_slow".into(), LibraryKind::Show, "Медленно", "Анна Рейн", "pod_slow", false));
    items.push(item("spotify:show:book".into(), LibraryKind::Audiobook, "The Lighthouse Inventory", "Tom Ashe", "book", false));
    items.push(item(BAD_EMPTY.into(), LibraryKind::Playlist, "Новый плейлист", "You", "", false));
    // Played in the order they stand in and saved in another. Folders and what is pinned have no dates.
    for (n, i) in items.iter_mut().enumerate().filter(|(_, i)| !i.pinned && i.kind != LibraryKind::Folder) {
        i.played_at = format!("2026-{:02}-{:02}T19:00:00Z", 11 - n / 28, 28 - n % 28);
        i.added_at = format!("2025-{:02}-11T08:00:00Z", 1 + n * 5 % 12);
    }
    LibraryV3 { total_count: items.len() as u64, items }
}
fn list(uri: &str, title: &str, owner: &str, description: &str, cover: Option<&str>, tracks: Vec<Track>) -> Page {
    Page::List(PlaylistPage {
        uri: uri.into(),
        title: title.into(),
        owner: owner.into(),
        owner_id: owner.to_lowercase(),
        description: description.into(),
        art: cover.map(art).unwrap_or_default(),
        color: tracks.first().and_then(|t| t.color),
        uids: (0..tracks.len()).map(|i| format!("uid{i}")).collect(),
        total_tracks: tracks.len() as u64,
        total_ms: tracks.iter().map(|t| t.duration_ms).sum(),
        tracks,
    })
}
fn album(id: &str) -> Option<Page> {
    let a = ALBUMS.iter().find(|a| a.0 == id)?;
    let tracks = album_tracks(a);
    let by = artist_ref(a.2);
    Some(Page::Album(AlbumPage {
        uri: format!("spotify:album:{id}"),
        title: a.1.into(),
        artist_names: by.name.clone(),
        artists: vec![by],
        art: art(id),
        color: Some(a.3),
        total_ms: tracks.iter().map(|t| t.duration_ms).sum(),
        tracks,
        year: a.4.into(),
        album_type: "ALBUM".into(),
        copyright: format!("© {} Small Hours Records", a.4),
        ..Default::default()
    }))
}
fn artist(id: &str) -> Option<Page> {
    let a = ARTISTS.iter().find(|a| a.0 == id)?;
    let own: Vec<&Record> = ALBUMS.iter().filter(|r| r.2 == id).collect();
    let mut top: Vec<Track> = own.iter().flat_map(|r| album_tracks(r)).collect();
    top.sort_by_key(|t| std::cmp::Reverse(t.playcount));
    top.truncate(10);
    let bio = format!("{} records at home, mostly at night, and releases an album when there is one. The live band is five people and a borrowed organ.", a.1);
    Some(Page::Artist(ArtistPage {
        uri: format!("spotify:artist:{id}"),
        name: a.1.into(),
        bio_html: bio.clone(),
        bio,
        monthly_listeners: a.3,
        followers: a.3 / 3,
        art: art(a.2),
        header_art: art(own.first().map_or(a.2, |r| r.0)),
        color: own.first().map(|r| r.3),
        top_tracks: top,
        albums: own.iter().map(|r| album_card(r)).collect(),
        singles: ALBUMS.iter().take(4).map(album_card).collect(),
        verified: a.3 > 500_000,
        ..Default::default()
    }))
}
fn show(id: &str) -> Page {
    let (name, by, book) = match id {
        "pod_slow" => ("Медленно", "Анна Рейн", false),
        "book" => ("The Lighthouse Inventory", "Tom Ashe", true),
        _ => ("Город говорит", "Студия на Лесной", false),
    };
    let topics = ["Кто рисует схемы метро", "Почему дворы звучат по-разному", "Ночная смена в пекарне", "Архив забытых вывесок", "Река подо льдом", "Последний трамвайный диспетчер"];
    let uri = format!("spotify:show:{id}");
    let episodes: Vec<_> = topics.iter().enumerate().map(|(i, t)| podcast::Episode {
        uri: format!("spotify:episode:{id}{i}"),
        name: if book { format!("Chapter {}", i + 1) } else { t.to_string() },
        show_uri: uri.clone(),
        show_name: name.into(),
        publisher: by.into(),
        description: "Разговор с людьми, которые держат город на своих местах.".into(),
        duration_ms: 1_500_000 + i as u64 * 377_000,
        release_date: format!("2026-1{}-0{}T06:00:00Z", i % 3, i + 1),
        art: art(id),
        playable: true,
        ..Default::default()
    }).collect();
    let tracks = episodes.iter().map(|e| e.as_track()).collect();
    let show = podcast::Show { uri, name: name.into(), publisher: by.into(), description: "Каждую среду одна история про город: кто его чинит, рисует, озвучивает и включает по утрам.".into(), art: art(id), playable: true, is_audiobook: book, is_podcast: !book, ..Default::default() };
    Page::Show(ShowPage { show, total_episodes: episodes.len() as u64, episodes, next_offset: None }, tracks)
}
fn search(q: &str) -> Page {
    let q = q.to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&q);
    let tracks: Vec<Track> = all_tracks().into_iter().filter(|t| has(&t.title) || has(&t.artist_names)).collect();
    let artists: Vec<Card> = ARTISTS.iter().filter(|a| has(a.1)).map(artist_card).collect();
    let data = SearchData {
        query: q.clone(),
        top: artists.first().cloned().map(TopResult::Card).or_else(|| tracks.first().cloned().map(TopResult::Track)),
        albums: ALBUMS.iter().filter(|a| has(a.1) || has(&artist_ref(a.2).name)).map(album_card).collect(),
        playlists: if tracks.is_empty() { Vec::new() } else { PLAYLISTS.iter().map(list_card).collect() },
        artists,
        tracks,
        ..Default::default()
    };
    Page::Search(data)
}
fn browse() -> Page {
    Page::Browse(
        [("Indie", 0xb06a4e, "water"), ("Electronic", 0x5c4bb8, "arcade"), ("Ambient", 0x4f8f7c, "mint"), ("Русский рок", 0xc2352b, "oda"), ("Jazz", 0xb8702f, "hills"), ("Focus", 0x1b5a63, "ferry"), ("Sleep", 0x55309c, "towers"), ("City pop", 0x2a3478, "rain")]
            .map(|(t, color, c)| BrowseCard { uri: format!("spotify:genre:{c}"), title: t.into(), color, art: art(c) })
            .to_vec(),
    )
}
fn recents() -> Page {
    let cards = ALBUMS.iter().map(album_card).chain(PLAYLISTS.iter().map(list_card)).chain(ARTISTS.iter().map(artist_card));
    let mut items: Vec<RecentItem> = cards.map(|c| recent_item_from_card(&c)).collect();
    // One song on repeat, and the album it is from.
    let (song, album) = (recent_item_from_track(&all_tracks()[1]), items[0].clone());
    for (at, item) in [(0, &song), (3, &song), (4, &album), (8, &song)] {
        items.insert(at, item.clone())
    }
    for (i, item) in items.iter_mut().enumerate() {
        item.added_at = format!("2026-12-{:02}T19:00:00Z", 22 - i as u32 / 3)
    }
    Page::Recent(RecentsPage { total_count: items.len() as u64, items, next_offset: None })
}
fn words(uri: &str) -> Page {
    let timed = uri.ends_with("water1");
    let line = |(i, w): (usize, &&str)| {
        let start_ms = 9_000 + i as u64 * 5_400;
        let begins = w.char_indices().filter(|(at, _)| *at == 0 || w[..*at].ends_with(' '));
        let syllables = begins.enumerate().filter(|_| timed).map(|(n, (start, _))| lyrics::Syllable { start, start_ms: start_ms + n as u64 * 560, end_ms: None }).collect();
        lyrics::LyricLine { start_ms, words: w.to_string(), syllables, ..Default::default() }
    };
    let lines = LYRICS.iter().enumerate().map(line).collect();
    Page::Lyrics(lyrics::Lyrics { sync_type: if timed { "LINE_SYNCED" } else { "UNSYNCED" }.into(), lines, provider_display_name: Some("Koldify fixtures".into()), ..Default::default() })
}
fn build(r: &Route) -> Option<Page> {
    let item = |u: &str| -> Option<Page> {
        let id = u.rsplit(':').next()?;
        match u {
            LIKED => return Some(list(LIKED, "Liked Songs", "You", "", None, mix(11, 64))),
            BAD_EMPTY => return Some(list(u, "Новый плейлист", "You", "", None, Vec::new())),
            BAD_HUGE => return Some(list(u, "Everything, shuffled", "You", "", Some("m_late"), mix(17, 3000))),
            BAD_FIELDS => {
                let blank = Track { uri: "spotify:track:blank".into(), playable: true, ..Default::default() };
                return Some(Page::Album(AlbumPage { uri: u.into(), tracks: vec![blank.clone(), Track { title: LONG.into(), ..blank }], ..Default::default() }));
            }
            _ => (),
        }
        match u.split(':').nth(1)? {
            "album" => album(id),
            "artist" => artist(id),
            "show" => Some(show(id)),
            "episode" => match show("pod_city") { Page::Show(s, _) => s.episodes.into_iter().next().map(Page::Episode), _ => None },
            "track" => all_tracks().into_iter().find(|t| t.uri == u).map(Page::Track),
            _ => match PLAYLISTS.iter().find(|p| p.0 == id) {
                Some(p) => Some(list(u, p.1, p.2, p.3, Some(p.0), mix(5 + id.len(), 34))),
                None => Some(list(u, "Daily Mix", "Spotify", "Vera Lund, Ода, Juno Vale and more", Some("m_late"), mix(13, 50))),
            },
        }
    };
    match r {
        Route::Home(f) => Some(Page::Home(home(f))),
        Route::Search(q) if q.is_empty() => Some(browse()),
        Route::Search(q) => Some(search(q)),
        Route::Library(f) if f.is_empty() => Some(Page::Library(library())),
        Route::Library(_) => Some(Page::Library(LibraryV3 { items: library().items.into_iter().filter(|i| i.kind == LibraryKind::Playlist).collect(), total_count: 4 })),
        Route::Item(u, _) => item(u),
        Route::Recents(_) => Some(recents()),
        Route::Profile | Route::Settings => Some(Page::Profile(actions::UserProfile { uri: "spotify:user:mira".into(), username: "mira".into(), display_name: "Mira".into(), avatar: art("avatar"), ..Default::default() })),
        Route::Lyrics(u) => Some(words(u)),
        Route::User(u) => Some(Page::User(UserProfileView {
            uri: u.clone(),
            username: "loop".into(),
            display_name: "Loop Collective".into(),
            image: art("lime"),
            followers: 1_204,
            following: 38,
            location: "Tbilisi".into(),
            bio: "Four people, two drum machines. New loops on Fridays.".into(),
            public_playlists: PLAYLISTS.iter().map(list_card).collect(),
            total_public_playlists: PLAYLISTS.len() as u64,
            recent_artists: ARTISTS.iter().take(6).map(artist_card).collect(),
            ..Default::default()
        })),
        Route::Files => None,
    }
}
/// A tempo between 118 and 133 and some key for each song, the same on every run.
pub fn tempos(uris: &[String]) -> HashMap<String, rustify_core::mix::Tempo> {
    let of = |u: &String| {
        let n = u.bytes().fold(7u32, |n, b| n.wrapping_mul(31).wrapping_add(b as u32));
        rustify_core::mix::Tempo { bpm: 118. + (n % 16) as f32, key: format!("{}{}", n / 16 % 12 + 1, if n % 2 == 0 { "A" } else { "B" }), color: None }
    };
    uris.iter().map(|u| (u.clone(), of(u))).collect()
}
pub fn grid(uri: &str) -> rustify_core::mix::Grid {
    let beat = 60_000. / tempos(&[uri.into()])[uri].bpm;
    let length = all_tracks().iter().find(|t| t.uri == uri).map_or(180_000, |t| t.duration_ms) as f32;
    let beats = (0..(length / beat) as usize).map(|n| ((n as f32 * beat) as u32, n % 4 == 0)).collect();
    let wave = (0..(length / 25.) as usize).map(|n| {
        let (kick, slow) = (1. - (n as f32 * 25. / beat).fract(), 0.6 + 0.4 * (n as f32 * 0.004).sin());
        [(230. * kick * slow) as u8, (120. * slow) as u8, 60]
    });
    rustify_core::mix::Grid { beats, wave: wave.collect() }
}
/// Answers a route from the fixtures. `None` means fixtures are off and the network applies.
pub async fn page(r: &Route) -> Option<Result<Page, SpotifyError>> {
    if !active() || *r == Route::Files {
        return None;
    }
    if r.uri() == BAD_ENDLESS {
        std::future::pending::<()>().await;
    }
    tokio::time::sleep(LATENCY).await;
    let offline = || SpotifyError::Io(std::io::Error::other("fixture: offline"));
    Some(if r.uri() == BAD_OFFLINE { Err(offline()) } else { build(r).ok_or_else(offline) })
}

#[test]
fn every_linked_page_exists() {
    let Page::Home(h) = build(&Route::home()).unwrap() else { panic!("home") };
    for c in h.sections.iter().flat_map(|s| &s.cards) {
        let route = Route::link(&c.uri).unwrap_or_else(|| panic!("no route for {}", c.uri));
        assert!(build(&route).is_some(), "{}", c.uri);
    }
    let uris: HashSet<_> = all_tracks().into_iter().map(|t| t.uri).collect();
    assert_eq!(uris.len(), all_tracks().len());
}
