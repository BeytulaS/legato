//! Made-up music for headless renders (`--snap out.png --scene album`), so the app can be
//! looked at without a network, an account or sound.

use crate::app::{App, Load, Playback, Route};
use crate::model::{Artist, Collection, Item, Kind, Library, SearchResults, Track};
use crate::theme::Palette;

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
        album: Some(album.to_string()),
        duration: duration.to_string(),
        thumb: None,
        liked: i % 4 == 1,
    }).collect()
}

fn item(kind: Kind, i: usize, title: &str, subtitle: &str) -> Item {
    Item { kind, id: format!("{kind:?}-{i}"), title: title.into(), subtitle: subtitle.into(), thumb: None }
}

fn albums() -> Vec<Item> {
    [("Harbour Lights", "Marlow & the Tide · 2023"), ("Slow Orbit", "Nine Violet · 2021"), ("Small Hours", "The Understudies · 2019"), ("Field Notes", "Imre Vasko · 2024")]
        .iter().enumerate().map(|(i, (t, s))| item(Kind::Album, i, t, s)).collect()
}

fn base(s: &mut App) {
    s.pal = Palette::fallback();
    s.signed_in = true;
    s.library = Load::Ready(Library {
        playlists: ["Morning coffee", "Deep focus", "Long drives", "Rainy day", "Kitchen dancing"]
            .iter().enumerate().map(|(i, t)| item(Kind::Playlist, i, t, "You · 42 songs")).collect(),
        albums: albums(),
        artists: ["Nine Violet", "Odile Faure", "Cedar Assembly"]
            .iter().enumerate().map(|(i, t)| item(Kind::Artist, i, t, "128K subscribers")).collect(),
    });
}

fn playing(s: &mut App) {
    s.queue.set(tracks(), 1);
    s.playback = Playback::Playing;
    s.position = 83.0;
    s.duration = 245.0;
}

pub fn search(s: &mut App) {
    base(s);
    playing(s);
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
        thumb: None,
        tracks: tracks(),
    });
}

pub fn artist(s: &mut App) {
    base(s);
    s.route = Route::Artist("Artist-0".into());
    s.back.push(Route::Search);
    s.artist = Load::Ready(Artist {
        id: "Artist-0".into(),
        name: "Marlow & the Tide".into(),
        subtitle: "412K subscribers".into(),
        thumb: None,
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
    s.pal = Palette::fallback();
    s.route = Route::SignIn;
}

pub fn help(s: &mut App) {
    search(s);
    s.show_help = true;
}

pub fn empty(s: &mut App) {
    s.pal = Palette::fallback();
}

/// The search scene in a light theme, to check that nothing assumes a dark one.
pub fn light(s: &mut App) {
    search(s);
    s.pal = Palette::from_toml("accent = \"#3b6ea5\"\nbackground = \"#f4f1ea\"\nforeground = \"#2b2a27\"", 0.0);
}
