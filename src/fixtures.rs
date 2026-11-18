//! Made-up music for headless renders (`--snap out.png --scene album`), so the app can be
//! looked at without a network, an account or sound.

use crate::app::{App, Load, Playback, Route};
use crate::model::{Artist, Chip, Collection, Credit, Home, Item, Kind, Library, SearchResults, Shelf, Tile, Track};
use crate::theme::Palette;

/// Two colours per made-up cover, top-left to bottom-right.
const COVERS: [([u8; 3], [u8; 3]); 14] = [
    ([0x1f, 0x4e, 0x5f], [0xe8, 0xa8, 0x7c]), // Harbour Lights
    ([0x2b, 0x1d, 0x4a], [0xc9, 0x6f, 0xb0]), // Slow Orbit
    ([0x6b, 0x3a, 0x1e], [0xf2, 0xc1, 0x4e]), // Small Hours
    ([0x23, 0x45, 0x2c], [0xb8, 0xd4, 0x8a]), // Field Notes
    ([0x16, 0x1c, 0x3a], [0x5f, 0x8f, 0xd6]), // Timetables
    ([0x3c, 0x2a, 0x21], [0x9c, 0xb3, 0x7a]), // Understory
    ([0x4a, 0x14, 0x2a], [0xf0, 0x8a, 0x6c]),
    ([0x12, 0x33, 0x40], [0x7f, 0xd1, 0xc4]),
    ([0x38, 0x2e, 0x5c], [0xe6, 0xb8, 0xd8]),
    ([0x5a, 0x40, 0x10], [0xe9, 0x6f, 0x3a]),
    ([0x1d, 0x2b, 0x24], [0xd9, 0xcf, 0xa0]),
    ([0x30, 0x10, 0x10], [0xd8, 0x50, 0x48]),
    ([0x10, 0x26, 0x4a], [0xa0, 0xc4, 0xf0]),
    ([0x2a, 0x2a, 0x2a], [0xc8, 0xbc, 0xa8]),
];

const ALBUMS: [&str; 6] = ["Harbour Lights", "Slow Orbit", "Small Hours", "Field Notes", "Timetables", "Understory"];

fn cover(n: usize) -> Option<String> {
    Some(format!("fixture:{}", n % COVERS.len()))
}

const SIZE: u32 = 96;

/// A soft two-colour gradient with a pale disc, so renders show artwork and the glow it casts.
fn paint(n: usize) -> Vec<u8> {
    let (a, b) = COVERS[n];
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let (cx, cy) = (0.3 + 0.4 * ((n * 37 % 10) as f32 / 10.0), 0.35 + 0.3 * ((n * 53 % 10) as f32 / 10.0));
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (u, v) = (x as f32 / SIZE as f32, y as f32 / SIZE as f32);
            let t = ((u + v) / 2.0).clamp(0.0, 1.0);
            let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt();
            let disc = (1.0 - ((d - 0.22) / 0.02).clamp(0.0, 1.0)) * 0.35;
            for c in 0..3 {
                let base = a[c] as f32 + (b[c] as f32 - a[c] as f32) * t;
                rgba.push((base + (255.0 - base) * disc) as u8);
            }
            rgba.push(255);
        }
    }
    rgba
}

const SONGS: [(&str, &str, &str, &str); 10] = [
    ("Paper Lanterns", "Marlow & the Tide", "Harbour Lights", "3:42"),
    ("Slow Orbit", "Nine Violet", "Slow Orbit", "4:05"),
    ("Kitchen Radio", "The Understudies", "Small Hours", "2:58"),
    ("Goldenrod", "Imre Vasko", "Field Notes", "5:17"),
    ("Half a Summer", "Marlow & the Tide", "Harbour Lights", "3:21"),
    ("Night Bus North", "Odile Faure", "Timetables", "4:44"),
    ("Hollow Pine", "Cedar Assembly", "Understory", "3:09"),
    ("Glass Weather", "Nine Violet", "Slow Orbit", "3:55"),
    ("Tin Roof Rain", "The Understudies", "Small Hours", "2:47"),
    ("Last Light on the Pier", "Marlow & the Tide", "Harbour Lights", "6:02"),
];

fn tracks() -> Vec<Track> {
    SONGS.iter().enumerate().map(|(i, (title, artist, album, duration))| Track {
        id: format!("fixture-{i}"),
        title: title.to_string(),
        artist: artist.to_string(),
        artists: vec![Credit { name: artist.to_string(), id: format!("artist-{artist}") }],
        album: Some(album.to_string()),
        album_id: Some(format!("album-{album}")),
        duration: duration.to_string(),
        thumb: cover(ALBUMS.iter().position(|a| a == album).unwrap_or(0)),
        liked: i % 4 == 1,
    }).collect()
}

fn item(kind: Kind, i: usize, title: &str, subtitle: &str) -> Item {
    let first = match kind {
        Kind::Album => 0,
        Kind::Artist => 6,
        Kind::Playlist => 9,
    };
    Item { kind, id: format!("{kind:?}-{i}"), title: title.into(), subtitle: subtitle.into(), thumb: cover(first + i) }
}

fn albums() -> Vec<Item> {
    [("Harbour Lights", "Marlow & the Tide · 2023"), ("Slow Orbit", "Nine Violet · 2021"), ("Small Hours", "The Understudies · 2019"), ("Field Notes", "Imre Vasko · 2024")]
        .iter().enumerate().map(|(i, (t, s))| item(Kind::Album, i, t, s)).collect()
}

fn base(s: &mut App) {
    s.omarchy = None;
    for n in 0..COVERS.len() {
        s.art.put(&format!("fixture:{n}"), SIZE, SIZE, paint(n));
    }
    s.signed_in = true;
    s.library = Load::Ready(Library {
        playlists: ["Morning coffee", "Deep focus", "Long drives", "Rainy day", "Kitchen dancing"]
            .iter().enumerate().map(|(i, t)| item(Kind::Playlist, i, t, "You · 42 songs")).collect(),
        albums: albums(),
        artists: ["Nine Violet", "Odile Faure", "Cedar Assembly"]
            .iter().enumerate().map(|(i, t)| item(Kind::Artist, i, t, "128K subscribers")).collect(),
        // The first three playlists are the account's own.
        own: (0..3).map(|i| format!("{:?}-{i}", Kind::Playlist)).collect(),
    });
}

fn playing(s: &mut App) {
    s.queue.set(tracks(), 1);
    s.playback = Playback::Playing;
    s.position = 83.0;
    s.duration = 245.0;
}

pub fn home(s: &mut App) {
    base(s);
    playing(s);
    s.route = Route::Home;
    s.home_chips = ["Relax", "Energize", "Focus", "Feel good", "Workout", "Commute", "Sleep"]
        .iter().map(|t| Chip { title: t.to_string(), params: t.to_lowercase() }).collect();
    let mixes = ["My Supermix", "Discover Mix", "New Release Mix", "Replay Mix", "Archive Mix"]
        .iter().enumerate().map(|(i, t)| Tile::Open(item(Kind::Playlist, i, t, "Marlow & the Tide, Nine Violet and more"))).collect();
    let again = albums().into_iter().map(Tile::Open)
        .chain(tracks().into_iter().skip(5).take(3).map(Tile::Play))
        .collect();
    s.home = Load::Ready(Home {
        chips: Vec::new(),
        shelves: vec![
            Shelf::Songs { title: "Quick picks".into(), tracks: tracks() },
            Shelf::Cards { title: "Listen again".into(), tiles: again },
            Shelf::Cards { title: "Mixed for you".into(), tiles: mixes },
        ],
        more: Some("more".into()),
    });
}

pub fn search(s: &mut App) {
    base(s);
    playing(s);
    s.route = Route::Search;
    s.query.replace_text("marlow");
    s.searched = "marlow".into();
    s.search = Load::Ready(SearchResults {
        songs: tracks(),
        albums: albums(),
        artists: vec![item(Kind::Artist, 0, "Marlow & the Tide", "412K subscribers"), item(Kind::Artist, 1, "Marlowe Quartet", "18K subscribers")],
        playlists: vec![item(Kind::Playlist, 9, "This is Marlow & the Tide", "YouTube Music · 50 songs")],
    });
}

pub fn album(s: &mut App) {
    base(s);
    playing(s);
    s.route = Route::Collection(Kind::Album, "Album-0".into());
    s.back.push(Route::Search);
    s.collection = Load::Ready(Collection {
        kind: Kind::Album,
        id: "Album-0".into(),
        title: "Harbour Lights".into(),
        subtitle: "Marlow & the Tide · 2023 · 10 songs · 41 minutes".into(),
        artists: vec![Credit { name: "Marlow & the Tide".into(), id: "artist-Marlow & the Tide".into() }],
        thumb: cover(0),
        tracks: tracks(),
        own: None,
    });
}

/// One of the account's own playlists, whose songs can be moved and taken out.
pub fn playlist(s: &mut App) {
    base(s);
    playing(s);
    s.route = Route::Collection(Kind::Playlist, "Playlist-0".into());
    s.back.push(Route::Library);
    let tracks = tracks();
    s.collection = Load::Ready(Collection {
        kind: Kind::Playlist,
        id: "Playlist-0".into(),
        title: "Morning coffee".into(),
        subtitle: "You · 10 songs · 38 minutes".into(),
        artists: Vec::new(),
        thumb: cover(9),
        own: Some((0..tracks.len()).map(|i| format!("entry-{i}")).collect()),
        tracks,
    });
}

/// The sheet that adds the playing song to a playlist.
pub fn add(s: &mut App) {
    album(s);
    s.adding = s.queue.current().cloned();
}

pub fn artist(s: &mut App) {
    base(s);
    s.route = Route::Artist("Artist-0".into());
    s.back.push(Route::Search);
    s.artist = Load::Ready(Artist {
        id: "Artist-0".into(),
        name: "Marlow & the Tide".into(),
        subtitle: "412K subscribers".into(),
        thumb: cover(7),
        songs: tracks(),
        albums: albums(),
        singles: albums().into_iter().take(2).collect(),
    });
}

pub fn library(s: &mut App) {
    base(s);
    playing(s);
    s.route = Route::Library;
}

pub fn queue(s: &mut App) {
    album(s);
    s.show_queue = true;
}

pub fn sign_in(s: &mut App) {
    s.omarchy = None;
    s.route = Route::SignIn;
}

pub fn help(s: &mut App) {
    search(s);
    s.show_help = true;
}

/// Made-up words, timed every few seconds from the song's start.
const WORDS: [&str; 16] = [
    "Streetlights hum a slower tune",
    "Out past the harbour wall",
    "",
    "We count the boats that never came",
    "And name them one and all",
    "Slow orbit, slow orbit",
    "Round a light we cannot see",
    "Slow orbit, slow orbit",
    "Pulling you back to me",
    "",
    "The kettle sings, the radio's low",
    "The kitchen window fogs",
    "You trace a planet on the glass",
    "And wipe it with your cuff",
    "Slow orbit, slow orbit",
    "Round a light we cannot see",
];

/// Zen, caught mid-song: the wave as a loud bar of music with a strong bass leaves it.
pub fn zen(s: &mut App) {
    base(s);
    playing(s);
    s.zen = true;
    s.meter.shown = [0.92, 0.85, 0.62, 0.7, 0.55, 0.48, 0.36, 0.22];
    s.meter.swell = 0.7;
    s.meter.drift = 3.0;
}

pub fn now(s: &mut App) {
    base(s);
    playing(s);
    s.show_now = true;
    // Early enough that the line being sung is on screen without scrolling.
    s.position = 42.0;
    let lines = WORDS.iter().enumerate().map(|(i, w)| crate::lyrics::Line { at: 12.0 + i as f64 * 7.5, text: w.to_string() }).collect();
    let lyrics = crate::lyrics::Lyrics { lines, synced: true, source: "LRCLIB" };
    s.lyric_line = lyrics.line_at(s.position);
    let id = s.queue.current().unwrap().id.clone();
    s.lyrics.insert(id, Load::Ready(Some(lyrics)));
}

pub fn now_queue(s: &mut App) {
    now(s);
    s.show_queue = true;
}

pub fn sign_out(s: &mut App) {
    library(s);
    s.confirm_sign_out = true;
}

pub fn empty(s: &mut App) {
    s.omarchy = None;
}

/// The search scene in a light theme, to check that nothing assumes a dark one.
pub fn light(s: &mut App) {
    search(s);
    s.omarchy = Some(Palette::from_toml("accent = \"#3b6ea5\"\nbackground = \"#f4f1ea\"\nforeground = \"#2b2a27\"", 0.0));
}

pub fn settings(s: &mut App) {
    base(s);
    playing(s);
    s.route = Route::Settings;
}

/// The album page with every effect turned off, as the settings page's "Turn all off" leaves it.
pub fn plain(s: &mut App) {
    album(s);
    s.settings.set_effects(false);
}
