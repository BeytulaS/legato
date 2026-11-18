//! The app's state and everything that changes it: navigation, the queue, playback, and the
//! replies that arrive from the API worker and from mpv.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Phase, TextEdit, Tx};

use crate::api::{Api, Reply, Request};
use crate::art::Art;
use crate::lyrics::Lyrics;
use crate::model::{Artist, Chip, Collection, Home, Item, Kind, LIKED, Library, SearchResults, Shelf, Track, seconds};
use crate::mpris::{Control, Mpris};
use crate::player::{Event, Player};
use crate::queue::Queue;
use crate::settings::{Quality, Settings, Switch};
use crate::theme::Palette;

pub enum Load<T> {
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(value) => Some(value),
            _ => None,
        }
    }

    fn ready_mut(&mut self) -> Option<&mut T> {
        match self {
            Load::Ready(value) => Some(value),
            _ => None,
        }
    }

    fn from(result: Result<T, String>) -> Load<T> {
        match result {
            Ok(value) => Load::Ready(value),
            Err(e) => Load::Failed(e),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Home,
    Search,
    Library,
    Collection(Kind, String),
    Artist(String),
    SignIn,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Playback {
    Stopped,
    /// Waiting for yt-dlp and the first audio.
    Loading,
    Playing,
    Paused,
}

/// The list a track row sits in, so pressing it queues its neighbours too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// A shelf of songs on the home page, by its place there.
    Home(usize),
    Search,
    Collection,
    Artist,
    Queue,
}

/// A row of an owned playlist held by its handle: dragged from its place `from` and over the
/// place `to`, `dy` points from where it was picked up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    pub from: usize,
    pub to: usize,
    pub dy: f32,
}

/// Points a handle travels before a press on it becomes a drag.
const SLOP: f32 = 4.0;

/// Playlist ids are written with or without the `VL` that browsing one takes.
fn same_playlist(a: &str, b: &str) -> bool {
    a.strip_prefix("VL").unwrap_or(a) == b.strip_prefix("VL").unwrap_or(b)
}

/// What only a real window has. Headless renders run without them.
pub struct Services {
    pub api: Api,
    pub player: Player,
    pub theme: Receiver<Palette>,
    pub mpris: Mpris,
}

pub struct App {
    /// The Omarchy theme, followed live; `None` without Omarchy.
    pub omarchy: Option<Palette>,
    /// What the interface draws with: `omarchy`, or the system palette for the window's light or
    /// dark appearance. Only the view knows that appearance, so `ui::view` sets this before
    /// anything reads it, and a change of appearance re-runs the view.
    pal: Cell<Palette>,
    pub route: Route,
    pub back: Vec<Route>,
    pub query: TextEdit,
    /// When to run the search the user is still typing.
    search_due: Option<Instant>,
    /// The query `search` holds or is loading results for.
    pub searched: String,
    searches: std::collections::HashMap<String, SearchResults>,
    pub search: Load<SearchResults>,
    pub signed_in: bool,
    pub home: Load<Home>,
    /// The chip the home page is filtered by, as the params YouTube Music is sent for it.
    pub home_chip: Option<String>,
    /// The moods and genres along the top of the home page, kept while a filtered page loads.
    pub home_chips: Vec<Chip>,
    /// More home shelves have been asked for and haven't arrived.
    home_loading_more: bool,
    /// The home page is scrolled to within a screen of its end, so more shelves are wanted.
    home_near_end: bool,
    pub library: Load<Library>,
    pub collection: Load<Collection>,
    pub artist: Load<Artist>,
    pub queue: Queue,
    pub playback: Playback,
    pub position: f64,
    pub duration: f64,
    /// Where the seek bar's knob is held while it is dragged, 0 to 1.
    pub scrub: Option<f64>,
    pub volume: f64,
    pub show_queue: bool,
    pub show_help: bool,
    /// The "Sign out?" question is open.
    pub confirm_sign_out: bool,
    /// The song the "Add to playlist" sheet is open for.
    pub adding: Option<Track>,
    /// The name typed for a new playlist in that sheet.
    pub new_playlist: TextEdit,
    /// A row of the open playlist being dragged to a new place.
    pub dragging: Option<Lift>,
    /// The now-playing view, with the cover large and the lyrics, is open over the pages.
    pub show_now: bool,
    /// Zen: only the cover, the title and artist, and a wave moving with the sound, over the
    /// whole window.
    pub zen: bool,
    pub meter: crate::meter::Meter,
    /// Seconds the wash behind the now-playing view and zen has drifted. It only runs while it
    /// moves, so a pause holds it where it was.
    pub drift: f64,
    /// The poll's clock when the drift last ran.
    drift_clock: Option<f64>,
    /// The poll's clock at which the wave and the drift next move.
    motion_at: Option<f64>,
    /// Lyrics by track id, kept for the session so going back to a song doesn't fetch again.
    pub lyrics: HashMap<String, Load<Option<Lyrics>>>,
    /// The lyric line the view last centred.
    pub lyric_line: Option<usize>,
    /// The next move to a lyric line lands at once rather than gliding.
    lyric_jump: bool,
    pub cookie: TextEdit,
    pub signing_in: bool,
    pub notice: Option<(String, Instant)>,
    /// The choices made on the settings page. A real window reads them from disk as it opens
    /// (`main::setup`) and saves each change; tests and headless renders start from the defaults
    /// and leave the file alone.
    pub settings: Settings,
    pub art: Art,
    pub services: Option<Services>,
}

const NOTICE: Duration = Duration::from_secs(6);
/// How often the wave in zen and the drifting wash move.
const MOTION_FRAME: Duration = Duration::from_millis(33);
/// How long typing must pause before a search goes out. Each one is four requests, so not
/// every letter; YouTube then takes about half a second to answer.
const SEARCH_PAUSE: Duration = Duration::from_millis(220);
/// Searches whose results are kept, so going back to one shows it at once.
const SEARCHES_KEPT: usize = 40;

impl App {
    /// Whether the wash drifts: behind the now-playing view and zen, while a song plays, and only
    /// when the wash and motion are on.
    pub fn wash_moves(&self) -> bool {
        (self.show_now || self.zen) && self.playback == Playback::Playing && self.settings.wash && self.settings.motion
    }

    pub fn pal(&self) -> Palette {
        self.pal.get()
    }

    /// Picks the palette for this render; see `pal`.
    pub fn settle_palette(&self, system_dark: bool, system_accent: rune::Color) {
        self.pal.set(self.omarchy.unwrap_or_else(|| Palette::system(system_dark, system_accent)));
    }

    /// Tells the worker the display's scale, which it sizes thumbnails for. A headless render
    /// has no display and fetches nothing.
    pub fn settle_scale(&self, scale: f32) {
        if self.services.is_some() {
            crate::api::set_scale(scale);
        }
    }

    pub fn new() -> App {
        App {
            omarchy: crate::theme::load(),
            pal: Cell::new(Palette::system(true, rune::Color::WHITE)),
            route: Route::Home,
            back: Vec::new(),
            query: TextEdit::new(""),
            search_due: None,
            searched: String::new(),
            searches: Default::default(),
            search: Load::Idle,
            signed_in: false,
            home: Load::Idle,
            home_chip: None,
            home_chips: Vec::new(),
            home_loading_more: false,
            home_near_end: false,
            library: Load::Idle,
            collection: Load::Idle,
            artist: Load::Idle,
            queue: Queue::default(),
            playback: Playback::Stopped,
            position: 0.0,
            duration: 0.0,
            scrub: None,
            volume: crate::settings::load_volume(),
            show_queue: false,
            show_help: false,
            confirm_sign_out: false,
            adding: None,
            new_playlist: TextEdit::new(""),
            dragging: None,
            show_now: false,
            zen: false,
            meter: Default::default(),
            drift: 0.0,
            drift_clock: None,
            motion_at: None,
            lyrics: HashMap::new(),
            lyric_line: None,
            lyric_jump: false,
            cookie: TextEdit::new("").secure(),
            signing_in: false,
            notice: None,
            settings: Settings::default(),
            art: Art::default(),
            services: None,
        }
    }

    fn request(&self, request: Request) {
        if let Some(services) = &self.services {
            services.api.send(request);
        }
    }

    fn want_art<'a>(&mut self, urls: impl IntoIterator<Item = &'a Option<String>>) {
        for url in urls.into_iter().flatten() {
            if self.art.claim(url) {
                self.request(Request::Art(url.clone()));
            }
        }
    }

    pub fn tracks(&self, source: Source) -> &[Track] {
        match source {
            Source::Home(n) => match self.home.ready().and_then(|h| h.shelves.get(n)) {
                Some(Shelf::Songs { tracks, .. }) => tracks,
                _ => &[],
            },
            Source::Search => self.search.ready().map_or(&[], |r| &r.songs),
            Source::Collection => self.collection.ready().map_or(&[], |c| &c.tracks),
            Source::Artist => self.artist.ready().map_or(&[], |a| &a.songs),
            Source::Queue => &self.queue.tracks,
        }
    }

    /// Fetches artwork for the rows a list is showing, and a screenful either side.
    pub fn want_rows(&mut self, source: Source, rows: Range<usize>) {
        let tracks = self.tracks(source);
        let range = rows.start.saturating_sub(12)..(rows.end + 12).min(tracks.len());
        let urls: Vec<Option<String>> = tracks.get(range).unwrap_or_default().iter().map(|t| t.thumb.clone()).collect();
        self.want_art(&urls);
    }

    // Navigation.

    pub fn go(&mut self, route: Route) {
        self.show_now = false;
        if route == self.route {
            return;
        }
        let from = std::mem::replace(&mut self.route, route);
        self.back.push(from);
        self.back.truncate(50);
        self.load_route();
    }

    pub fn go_back(&mut self) {
        if self.show_now {
            self.show_now = false;
            return;
        }
        if let Some(route) = self.back.pop() {
            self.route = route;
            self.load_route();
        }
    }

    pub fn open(&mut self, item: &Item) {
        self.go(match item.kind {
            Kind::Artist => Route::Artist(item.id.clone()),
            kind => Route::Collection(kind, item.id.clone()),
        });
    }

    fn load_route(&mut self) {
        match self.route.clone() {
            Route::Collection(kind, id) => {
                if self.collection.ready().is_none_or(|c| c.id != id) {
                    self.collection = Load::Loading;
                    self.request(Request::Collection(kind, id));
                }
            }
            Route::Artist(id) => {
                if self.artist.ready().is_none_or(|a| a.id != id) {
                    self.artist = Load::Loading;
                    self.request(Request::Artist(id));
                }
            }
            Route::Home => self.load_home(),
            Route::Library => self.load_library(),
            Route::Search | Route::SignIn | Route::Settings => {}
        }
        self.want_page();
    }

    /// Asks for the covers of the page being opened, when it is one already loaded: the cache
    /// may have let them go while another page was shown (`Art::trim`). Covers it still holds
    /// aren't fetched again.
    fn want_page(&mut self) {
        let covers = match &self.route {
            Route::Home => self.home.ready().map(Home::covers),
            Route::Search => self.search.ready().map(SearchResults::covers),
            Route::Library => self.library.ready().map(Library::covers),
            Route::Collection(_, id) => self.collection.ready().filter(|c| c.id == *id).map(|c| vec![c.thumb.clone()]),
            Route::Artist(id) => self.artist.ready().filter(|a| a.id == *id).map(Artist::covers),
            Route::SignIn | Route::Settings => None,
        };
        self.want_art(&covers.unwrap_or_default());
    }

    /// Loads the home page unless it is loaded or loading.
    fn load_home(&mut self) {
        if matches!(self.home, Load::Idle | Load::Failed(_)) {
            self.home = Load::Loading;
            self.home_loading_more = false;
            self.request(Request::Home { params: self.home_chip.clone(), more: None });
        }
    }

    /// Filters the home page by a mood or genre, or shows it all again when that one is on.
    pub fn choose_chip(&mut self, params: &str) {
        self.home_chip = if self.home_chip.as_deref() == Some(params) { None } else { Some(params.to_string()) };
        self.home = Load::Idle;
        self.load_home();
    }

    /// Asks for the shelves after the ones shown, while the page is scrolled near its end.
    fn more_home(&mut self) {
        let Some(more) = self.home.ready().and_then(|h| h.more.clone()) else { return };
        if self.home_near_end && !self.home_loading_more {
            self.home_loading_more = true;
            self.request(Request::Home { params: self.home_chip.clone(), more: Some(more) });
        }
    }

    pub fn home_near_end(&mut self, near: bool) {
        self.home_near_end = near;
        self.more_home();
    }

    fn load_library(&mut self) {
        if self.signed_in && !matches!(self.library, Load::Ready(_) | Load::Loading) {
            self.library = Load::Loading;
            self.request(Request::Library);
        }
    }

    /// Fetches the library again behind what's shown, for new playlists and new counts.
    fn refresh_library(&mut self) {
        if self.signed_in && !matches!(self.library, Load::Loading) {
            if !matches!(self.library, Load::Ready(_)) {
                self.library = Load::Loading;
            }
            self.request(Request::Library);
        }
    }

    // Playlists.

    /// Opens the sheet that adds `track` to a playlist.
    pub fn add_to(&mut self, track: Track) {
        if !self.signed_in {
            return self.notify("Sign in to add songs to playlists.");
        }
        self.new_playlist.clear();
        self.adding = Some(track);
        self.load_library();
    }

    pub fn add_current(&mut self) {
        if let Some(track) = self.queue.current().cloned() {
            self.add_to(track);
        }
    }

    pub fn add_to_playlist(&mut self, playlist: &Item) {
        let Some(track) = self.adding.take() else { return };
        self.request(Request::AddTo { playlist: playlist.id.clone(), name: playlist.title.clone(), track });
    }

    /// Makes a playlist with the name typed in the sheet, holding its song.
    pub fn create_playlist(&mut self) {
        let name = self.new_playlist.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some(track) = self.adding.take() else { return };
        self.request(Request::NewPlaylist { name, track });
    }

    /// The open page, when it is a playlist the account owns, with its entry ids.
    fn own_collection(&mut self) -> Option<(&mut Collection, Vec<String>)> {
        let c = self.collection.ready_mut()?;
        let own = c.own.take()?;
        Some((c, own))
    }

    /// Takes a song out of the open playlist at once; a failure loads it back as it is.
    pub fn remove_entry(&mut self, index: usize) {
        let Some((c, mut own)) = self.own_collection() else { return };
        if index >= own.len() || index >= c.tracks.len() {
            c.own = Some(own);
            return;
        }
        let entry = own.remove(index);
        let track = c.tracks.remove(index);
        c.own = Some(own);
        let playlist = c.id.clone();
        self.request(Request::Remove { playlist, entry, video: track.id });
    }

    /// Moves a song of the open playlist from one place to another, at once.
    pub fn move_entry(&mut self, from: usize, to: usize) {
        let Some((c, mut own)) = self.own_collection() else { return };
        let len = own.len().min(c.tracks.len());
        if from == to || from >= len || to >= len {
            c.own = Some(own);
            return;
        }
        let entry = own.remove(from);
        own.insert(to, entry.clone());
        let track = c.tracks.remove(from);
        c.tracks.insert(to, track);
        let before = own.get(to + 1).cloned();
        c.own = Some(own);
        let playlist = c.id.clone();
        self.request(Request::Move { playlist, entry, before });
    }

    /// Follows a drag of row `index`'s handle; rows are `pitch` points apart. A drop on
    /// another place moves the song there.
    pub fn drag_row(&mut self, index: usize, phase: Phase, dy: f32, pitch: f32, cancelled: bool) {
        let count = self.collection.ready().map_or(0, |c| c.tracks.len());
        match phase {
            // A drag whose release never came (its row scrolled away) ends at the next press.
            Phase::Down => self.dragging = None,
            Phase::Move => {
                if self.dragging.is_none() && dy.abs() < SLOP {
                    return;
                }
                let to = (index as f32 + (dy / pitch).round()).clamp(0.0, count.saturating_sub(1) as f32) as usize;
                self.dragging = Some(Lift { from: index, to, dy });
            }
            Phase::Up => {
                if let Some(lift) = self.dragging.take().filter(|_| !cancelled) {
                    self.move_entry(lift.from, lift.to);
                }
            }
        }
    }

    /// How far row `index` sits from its place while a row is dragged: the dragged row with
    /// the pointer, and the rows it passed a step toward the gap it left.
    pub fn drag_shift(&self, index: usize, pitch: f32) -> f32 {
        let Some(Lift { from, to, dy }) = self.dragging else { return 0.0 };
        if index == from {
            dy
        } else if from < index && index <= to {
            -pitch
        } else if to <= index && index < from {
            pitch
        } else {
            0.0
        }
    }

    /// A playlist changed: the open page loads it again if it shows it, or forgets it.
    fn playlist_changed(&mut self, id: &str) {
        if self.collection.ready().is_none_or(|c| !same_playlist(&c.id, id)) {
            return;
        }
        match self.route.clone() {
            Route::Collection(kind, open) if same_playlist(&open, id) => self.request(Request::Collection(kind, open)),
            _ => self.collection = Load::Idle,
        }
    }

    pub fn search_changed(&mut self, tx: &mut Tx) {
        self.search_due = Some(Instant::now() + SEARCH_PAUSE);
        tx.wake_after(SEARCH_PAUSE + Duration::from_millis(10));
    }

    pub fn run_search(&mut self) {
        self.search_due = None;
        let query = self.query.text.trim().to_string();
        if self.route != Route::Search {
            self.go(Route::Search);
        }
        if query.is_empty() || query == self.searched {
            return;
        }
        self.searched = query.clone();
        if let Some(found) = self.searches.get(&query).cloned() {
            self.want_art(&found.covers());
            self.search = Load::Ready(found);
            return;
        }
        self.search = Load::Loading;
        self.request(Request::Search(query));
    }

    pub fn sign_in(&mut self) {
        let cookie = self.cookie.text.trim().to_string();
        if cookie.is_empty() || self.signing_in {
            return;
        }
        self.signing_in = true;
        self.request(Request::SignIn(cookie));
    }

    pub fn sign_out(&mut self) {
        self.confirm_sign_out = false;
        self.request(Request::SignOut);
    }

    // Settings.

    /// Turns one of the on-or-off settings the other way.
    pub fn flip(&mut self, setting: Switch) {
        let mut next = self.settings;
        let on = setting(&mut next);
        *on = !*on;
        self.set_settings(next);
    }

    /// Turns every effect off, or all of them back on when none is on.
    pub fn flip_effects(&mut self) {
        let mut next = self.settings;
        next.set_effects(!next.any_effect());
        self.set_settings(next);
    }

    pub fn set_quality(&mut self, quality: Quality) {
        self.set_settings(Settings { quality, ..self.settings });
    }

    /// Takes new settings, does what each change asks for now, and saves them.
    fn set_settings(&mut self, next: Settings) {
        let before = std::mem::replace(&mut self.settings, next);
        if next == before {
            return;
        }
        if next.bars != before.bars && self.zen {
            self.measure(next.bars);
        }
        if next.timed_lyrics != before.timed_lyrics {
            // What was found under the other choice is forgotten, so songs are looked up again.
            self.lyrics.clear();
            self.lyric_line = None;
            self.lyric_jump = true;
            if self.show_now || self.zen {
                self.want_now();
            }
        }
        if let Some(services) = &self.services {
            if next.quality != before.quality {
                services.player.set_quality(next.quality);
            }
            next.save();
        }
    }

    // Playback.

    /// Plays `source`'s list from `index`. A search result plays alone, with its radio queued
    /// behind it; a track on an album, playlist or artist page brings the rest of the page.
    /// Plays one song alone, with its radio queued behind it.
    pub fn play_track(&mut self, track: Track) {
        self.queue.set(vec![track], 0);
        self.start_current();
    }

    pub fn play_from(&mut self, source: Source, index: usize) {
        match source {
            Source::Queue => {
                self.queue.jump(index);
            }
            Source::Search => {
                let Some(track) = self.tracks(source).get(index).cloned() else { return };
                self.queue.set(vec![track], 0);
            }
            _ => self.queue.set(self.tracks(source).to_vec(), index),
        }
        self.start_current();
    }

    fn start_current(&mut self) {
        let Some(track) = self.queue.current().cloned() else { return };
        self.playback = Playback::Loading;
        self.position = 0.0;
        self.duration = seconds(&track.duration);
        self.scrub = None;
        self.want_art([&track.thumb]);
        self.lyric_line = None;
        self.lyric_jump = true;
        if self.show_now || self.zen {
            self.want_now();
        }
        // Like YouTube Music, keep going after the last queued track with what it would play next.
        if self.settings.autoplay && self.queue.current.is_some_and(|i| i + 1 >= self.queue.tracks.len()) {
            self.request(Request::Radio(track.id.clone()));
        }
        if let Some(services) = &self.services {
            services.player.play(&track.id);
            services.mpris.track(Some(&track), self.duration);
            services.mpris.playback(self.playback, 0.0);
        }
    }

    // The now-playing view.

    pub fn toggle_now(&mut self) {
        self.show_now = !self.show_now && self.queue.current().is_some();
        self.lyric_line = None;
        self.lyric_jump = true;
        if self.show_now {
            self.want_now();
        }
    }

    /// Opens or closes zen. It opens only with something to show, and asks the player for the
    /// sound's levels only while it is open.
    pub fn set_zen(&mut self, on: bool) {
        let on = on && self.queue.current().is_some();
        if on == self.zen {
            return;
        }
        self.zen = on;
        if on {
            self.want_now();
        }
        if self.settings.bars {
            self.measure(on);
        }
    }

    /// Starts or stops mpv measuring the sound for zen's bars, which start from rest. It
    /// measures only while zen is open with its bars turned on.
    fn measure(&mut self, on: bool) {
        self.meter.reset();
        if let Some(services) = &self.services {
            services.player.visualise(on);
        }
    }

    /// What the view needs for the current track: its lyrics and its cover at full size.
    fn want_now(&mut self) {
        let Some(track) = self.queue.current().cloned() else { return };
        let large = track.thumb.as_deref().map(crate::api::large);
        self.want_art([&large]);
        if !self.lyrics.contains_key(&track.id) {
            self.lyrics.insert(track.id.clone(), Load::Loading);
            let duration = if self.duration > 0.0 { self.duration } else { seconds(&track.duration) };
            self.request(Request::Lyrics(track, duration, self.settings.timed_lyrics));
        }
    }

    pub fn current_lyrics(&self) -> Option<&Load<Option<Lyrics>>> {
        self.lyrics.get(&self.queue.current()?.id)
    }

    pub fn toggle_pause(&mut self) {
        let paused = match self.playback {
            Playback::Playing => true,
            Playback::Paused => false,
            Playback::Stopped if self.queue.current().is_some() => return self.start_current(),
            _ => return,
        };
        self.set_paused(paused);
    }

    fn set_paused(&mut self, paused: bool) {
        if !matches!(self.playback, Playback::Playing | Playback::Paused) {
            return;
        }
        if let Some(services) = &self.services {
            services.player.set_paused(paused);
        }
        self.playback = if paused { Playback::Paused } else { Playback::Playing };
    }

    pub fn next(&mut self) {
        if self.queue.next(false).is_some() {
            self.start_current();
        }
    }

    /// Back to the start of the track, or to the track before when already near the start.
    pub fn previous(&mut self) {
        if self.position > 4.0 || self.queue.current == Some(0) {
            self.seek(0.0);
        } else if self.queue.previous().is_some() {
            self.start_current();
        }
    }

    pub fn seek(&mut self, to: f64) {
        if self.playback == Playback::Stopped || self.duration <= 0.0 {
            return;
        }
        self.position = to.clamp(0.0, self.duration - 1.0);
        if let Some(services) = &self.services {
            services.player.seek(self.position);
            services.mpris.seeked(self.position);
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.volume = volume.clamp(0.0, 100.0).round();
        if let Some(services) = &self.services {
            services.player.set_volume(self.volume);
            services.mpris.volume(self.volume);
        }
    }

    pub fn toggle_like(&mut self) {
        let Some(track) = self.queue.current() else { return };
        self.like(track.id.clone(), !track.liked);
    }

    pub fn like(&mut self, id: String, liked: bool) {
        if !self.signed_in {
            return self.notify("Sign in to like songs.");
        }
        // Show it at once; a failed request puts it back.
        self.set_liked(&id, liked);
        self.request(Request::Rate(id, liked));
    }

    fn set_liked(&mut self, id: &str, liked: bool) {
        self.queue.set_liked(id, liked);
        let lists = [
            self.search.ready_mut().map(|r| &mut r.songs),
            self.collection.ready_mut().map(|c| &mut c.tracks),
            self.artist.ready_mut().map(|a| &mut a.songs),
        ];
        for track in lists.into_iter().flatten().flatten().filter(|t| t.id == id) {
            track.liked = liked;
        }
    }

    /// Replaces what is queued after the current track with its radio.
    pub fn start_radio(&mut self) {
        let Some(track) = self.queue.current() else { return };
        let id = track.id.clone();
        self.queue.replace_upcoming([]);
        self.request(Request::Radio(id));
        self.notify("Radio started from this song.");
    }

    pub fn notify(&mut self, message: impl Into<String>) {
        self.notice = Some((message.into(), Instant::now() + NOTICE));
    }

    // Replies.

    fn on_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Auth(result) => {
                self.signing_in = false;
                match result {
                    Ok(signed_in) => {
                        let changed = signed_in != self.signed_in;
                        self.signed_in = signed_in;
                        self.cookie.clear();
                        if changed {
                            self.library = Load::Idle;
                            self.home = Load::Idle;
                        }
                        if signed_in {
                            self.load_library();
                            if self.route == Route::SignIn {
                                self.route = Route::Library;
                            }
                        } else if matches!(self.route, Route::Library) {
                            self.route = Route::Home;
                        }
                    }
                    Err(e) => self.notify(e),
                }
                // The first answer, at launch, is when the home page is first asked for:
                // then it comes back as the account that is signed in.
                if self.route == Route::Home {
                    self.load_home();
                }
            }
            Reply::Home { params, more, home } => {
                if params != self.home_chip {
                    return;
                }
                if let Ok(home) = &home {
                    self.want_art(&home.covers());
                }
                if more.is_none() {
                    if let Some(home) = home.as_ref().ok().filter(|h| !h.chips.is_empty()) {
                        self.home_chips = home.chips.clone();
                    }
                    self.home = Load::from(home);
                    self.more_home();
                    return;
                }
                let Some(shown) = self.home.ready_mut().filter(|h| h.more == more) else { return };
                self.home_loading_more = false;
                match home {
                    Ok(next) => {
                        shown.shelves.extend(next.shelves);
                        shown.more = next.more;
                        // Still near the end when what came was short: keep going.
                        self.more_home();
                    }
                    Err(e) => self.notify(format!("Couldn't load more of the home page: {e}")),
                }
            }
            Reply::Search(query, result) => {
                if let Ok(found) = &result {
                    if self.searches.len() >= SEARCHES_KEPT {
                        self.searches.clear();
                    }
                    self.searches.insert(query.clone(), found.clone());
                }
                if query != self.searched {
                    return;
                }
                if let Ok(found) = &result {
                    self.want_art(&found.covers());
                }
                self.search = Load::from(result);
            }
            Reply::Library(result) => {
                if let Ok(library) = &result {
                    self.want_art(&library.covers());
                }
                self.library = Load::from(result);
            }
            Reply::Collection(id, result) => {
                if !matches!(&self.route, Route::Collection(_, open) if *open == id) {
                    return;
                }
                if let Ok(collection) = &result {
                    let hero = collection.thumb.clone();
                    self.want_art([&hero]);
                }
                self.dragging = None;
                self.collection = Load::from(result);
            }
            Reply::Artist(id, result) => {
                if self.route != Route::Artist(id) {
                    return;
                }
                if let Ok(artist) = &result {
                    self.want_art(&artist.covers());
                }
                self.artist = Load::from(result);
            }
            Reply::Radio(seed, result) => {
                // Only extend the queue the radio was asked for: its seed must still be last.
                if self.queue.tracks.last().is_none_or(|t| t.id != seed) {
                    return;
                }
                match result {
                    Ok(tracks) => self.queue.append(tracks),
                    Err(e) => self.notify(format!("Couldn't load what plays next: {e}")),
                }
            }
            Reply::Rated(id, liked, result) => {
                if let Err(e) = result {
                    self.set_liked(&id, !liked);
                    self.notify(format!("Couldn't save that: {e}"));
                } else if self.collection.ready().is_some_and(|c| c.id == LIKED) && self.route != Route::Collection(Kind::Playlist, LIKED.into()) {
                    // The liked-songs page is out of date now; load it afresh next time.
                    self.collection = Load::Idle;
                }
            }
            Reply::Added { playlist, name, title, added } => match added {
                Ok(true) => {
                    self.notify(format!("Added “{title}” to {name}."));
                    self.playlist_changed(&playlist);
                    self.refresh_library();
                }
                Ok(false) => self.notify(format!("“{title}” is already in {name}.")),
                Err(e) => self.notify(format!("Couldn't add “{title}” to {name}: {e}")),
            },
            Reply::Created { name, id } => match id {
                Ok(_) => {
                    self.notify(format!("Made the playlist {name}."));
                    self.refresh_library();
                }
                Err(e) => self.notify(format!("Couldn't make the playlist {name}: {e}")),
            },
            Reply::Edited { playlist, done } => {
                if let Err(e) = done {
                    self.notify(format!("Couldn't change the playlist: {e}"));
                    // Show it as YouTube Music has it.
                    self.playlist_changed(&playlist);
                } else {
                    self.refresh_library();
                }
            }
            Reply::Lyrics(id, found) => {
                self.lyrics.insert(id, match found {
                    Ok(lyrics) => Load::Ready(lyrics),
                    Err(e) => Load::Failed(e),
                });
            }
            Reply::Art(url, bytes, measured) => self.art.land(&url, bytes, measured),
        }
    }

    fn on_player(&mut self, event: Event) {
        match event {
            Event::Started => {
                if self.playback == Playback::Loading {
                    self.playback = Playback::Playing;
                }
            }
            Event::Time(t) => {
                if self.scrub.is_none() && self.playback != Playback::Loading {
                    self.position = t;
                }
                if let Some(services) = &self.services {
                    services.mpris.position(t);
                }
                return;
            }
            Event::Duration(d) => {
                self.duration = d;
                if let (Some(services), Some(track)) = (&self.services, self.queue.current()) {
                    services.mpris.track(Some(track), d);
                }
                return;
            }
            Event::Paused(paused) => {
                if matches!(self.playback, Playback::Playing | Playback::Paused) {
                    self.playback = if paused { Playback::Paused } else { Playback::Playing };
                }
            }
            Event::Ended => {
                if self.queue.next(true).is_some() {
                    return self.start_current();
                }
                self.playback = Playback::Stopped;
                self.position = 0.0;
            }
            Event::Levels(levels) => {
                self.meter.hear(levels, Instant::now());
                return;
            }
            Event::Failed(why) => {
                self.playback = Playback::Stopped;
                self.notify(why);
            }
        }
        if let Some(services) = &self.services {
            services.mpris.playback(self.playback, self.position);
        }
    }

    fn on_control(&mut self, control: Control) {
        match control {
            Control::Play => {
                if self.playback != Playback::Playing {
                    self.toggle_pause();
                }
            }
            Control::Pause => self.set_paused(true),
            Control::PlayPause => self.toggle_pause(),
            Control::Next => self.next(),
            Control::Previous => self.previous(),
            Control::Stop => {
                if let Some(services) = &self.services {
                    services.player.stop();
                    services.mpris.playback(Playback::Stopped, 0.0);
                }
                self.playback = Playback::Stopped;
                self.position = 0.0;
            }
            Control::Seek(to) => self.seek(to),
            Control::SeekBy(by) => self.seek(self.position + by),
            Control::Volume(v) => self.set_volume(v),
        }
    }
}

/// Runs before every frame: lands whatever the workers sent. True when the view must rebuild.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let (mut replies, mut events, mut controls, mut palette) = (Vec::new(), Vec::new(), Vec::new(), None);
    if let Some(services) = &s.services {
        replies.extend(services.api.replies.try_iter());
        events.extend(services.player.events.try_iter());
        controls.extend(services.mpris.controls.try_iter());
        palette = services.theme.try_iter().last();
    }
    // A reading of the sound shows only once it is heard, which the motion frames below see to,
    // so on its own it draws nothing: mpv sends some thirty a second, out of step with them.
    let shows = |e: &Event| !matches!(e, Event::Levels(_));
    changed |= !replies.is_empty() || events.iter().any(shows) || !controls.is_empty();
    replies.into_iter().for_each(|r| s.on_reply(r));
    events.into_iter().for_each(|e| s.on_player(e));
    controls.into_iter().for_each(|c| s.on_control(c));
    if let Some(palette) = palette.filter(|p| s.omarchy != Some(*p)) {
        s.omarchy = Some(palette);
        changed = true;
    }
    // Keep the line being sung in the middle of the lyrics as the song plays.
    if s.show_now {
        let line = match s.current_lyrics() {
            Some(Load::Ready(Some(lyrics))) => lyrics.line_at(s.position),
            _ => None,
        };
        if line != s.lyric_line {
            // The words glide to the next line and fade as they go, slowly enough to follow;
            // opening the view or changing songs lands on the line at once.
            // A window lands at once any change no input caused, and the playback clock is no
            // input, so the glide has to be asked for: `animated`, not `motion`, which only
            // picks the spring of a change that would animate anyway.
            if std::mem::take(&mut s.lyric_jump) || !s.settings.motion {
                tx.instant();
            } else {
                tx.animated();
                tx.color_motion(rune::Spring::new(0.6, 0.0));
            }
            s.lyric_line = line;
            changed = true;
        }
    }
    // The wave and the drift move together, thirty frames a second: smooth enough for both, and
    // half what the wave cost at sixty. A poll between two frames, for the position say, leaves
    // them where they are.
    let wave = s.zen && s.settings.bars;
    let drifts = s.wash_moves();
    if wave || drifts {
        let due = s.motion_at.is_none_or(|at| clock >= at - 0.002);
        let mut moving = drifts;
        if due {
            s.motion_at = Some(clock + MOTION_FRAME.as_secs_f64());
            if drifts {
                // A long gap, a suspend say, moves it on as if a moment had passed, not with a jump.
                s.drift += s.drift_clock.map_or(0.0, |last| (clock - last).clamp(0.0, 0.1));
                s.drift_clock = Some(clock);
                changed = true;
            }
            if wave && s.meter.step(Instant::now(), s.playback != Playback::Playing) {
                // The wave follows the sound exactly; the meter does its own easing.
                tx.instant();
                changed = true;
                moving = true;
            }
        } else {
            moving |= wave;
        }
        if moving {
            let left = s.motion_at.map_or(0.0, |at| (at - clock).max(0.0));
            tx.wake_after(Duration::from_secs_f64(left));
        }
    } else {
        s.motion_at = None;
    }
    if !drifts {
        s.drift_clock = None;
    }
    if s.search_due.is_some_and(|due| due <= Instant::now()) {
        s.run_search();
        changed = true;
    }
    match &s.notice {
        Some((_, until)) if *until <= Instant::now() => {
            s.notice = None;
            changed = true;
        }
        Some((_, until)) => tx.wake_after(until.saturating_duration_since(Instant::now()) + Duration::from_millis(20)),
        None => {}
    }
    changed
}

/// Keys no field took. Letters only act while nothing is being typed.
pub fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('k') {
        s.set_zen(false);
        s.show_now = false;
        s.query.focused = true;
        return true;
    }
    if ev.is_command(',') {
        s.set_zen(false);
        s.go(Route::Settings);
        return true;
    }
    if ev.is_command('q') {
        tx.quit();
        return true;
    }
    if ev.key == Key::Escape {
        if s.confirm_sign_out {
            s.confirm_sign_out = false;
        } else if s.adding.is_some() {
            s.adding = None;
        } else if s.show_help {
            s.show_help = false;
        } else if s.zen {
            s.set_zen(false);
        } else if s.show_now && tx.focused().is_none() {
            s.show_now = false;
        } else {
            tx.blur();
        }
        return true;
    }
    if ev.key == Key::Left && ev.mods.alt {
        s.go_back();
        return true;
    }
    if tx.focused().is_some() || ev.mods.cmd || ev.mods.alt {
        return false;
    }
    match &ev.key {
        Key::Text(t) => match t.as_str() {
            " " => s.toggle_pause(),
            "/" => {
                s.set_zen(false);
                s.show_now = false;
                s.query.focused = true;
            }
            "f" if s.zen => {
                s.set_zen(false);
                s.show_now = false;
                s.toggle_now();
            }
            "f" => s.toggle_now(),
            "z" => s.set_zen(!s.zen),
            "n" => s.next(),
            "p" => s.previous(),
            "l" => s.toggle_like(),
            "a" => s.add_current(),
            "s" => s.queue.shuffle_upcoming(),
            "r" => s.queue.cycle_repeat(),
            "q" => s.show_queue = !s.show_queue,
            "?" => s.show_help = !s.show_help,
            "+" | "=" => adjust_volume(s, 5.0),
            "-" => adjust_volume(s, -5.0),
            _ => return false,
        },
        Key::Right => s.seek(s.position + 5.0),
        Key::Left => s.seek(s.position - 5.0),
        Key::Backspace => s.go_back(),
        _ => return false,
    }
    true
}

fn adjust_volume(s: &mut App, by: f64) {
    s.set_volume(s.volume + by);
    crate::settings::save_volume(s.volume);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track { id: id.into(), title: id.into(), duration: "3:00".into(), ..Track::default() }
    }

    #[test]
    fn zen_moves_thirty_times_a_second_however_often_it_is_woken() {
        let mut s = App::new();
        let mut tx = Tx::default();
        s.playback = Playback::Playing;
        s.zen = true;
        s.meter.hear([-10.0; crate::player::BANDS], Instant::now() - Duration::from_secs(1));
        // Woken four times a frame, as mpv's readings and the position do between them.
        let drawn = (0..240).filter(|i| poll(&mut s, *i as f64 / 240.0, &mut tx)).count();
        assert!((29..=31).contains(&drawn), "{drawn}");
        assert!(s.meter.shown.iter().any(|&v| v > 0.0), "the wave moved");
    }

    #[test]
    fn the_wash_drifts_only_while_a_song_plays_in_the_now_view_or_zen() {
        let mut s = App::new();
        let mut tx = Tx::default();
        let run = |s: &mut App, tx: &mut Tx, from: f64| {
            for i in 0..=30 {
                poll(s, from + i as f64 / 30.0, tx);
            }
        };
        s.playback = Playback::Playing;
        run(&mut s, &mut tx, 0.0);
        assert_eq!(s.drift, 0.0, "the pages keep still");
        s.show_now = true;
        run(&mut s, &mut tx, 10.0);
        assert!((s.drift - 1.0).abs() < 1e-6, "a second of the clock is a second of drift: {}", s.drift);
        // Paused, it holds where it was, and starting again carries on from there with no jump
        // for the time it was held.
        s.playback = Playback::Paused;
        run(&mut s, &mut tx, 20.0);
        s.playback = Playback::Playing;
        run(&mut s, &mut tx, 300.0);
        assert!((s.drift - 2.0).abs() < 1e-6, "{}", s.drift);
        s.settings.motion = false;
        run(&mut s, &mut tx, 400.0);
        assert!((s.drift - 2.0).abs() < 1e-6, "no motion, no drift");
    }

    fn app() -> App {
        let mut s = App::new();
        s.omarchy = None;
        s
    }

    #[test]
    fn follows_the_system_appearance_unless_omarchy_has_a_theme() {
        let mut s = app();
        let accent = rune::Color::WHITE;
        s.settle_palette(true, accent);
        assert_eq!(s.pal(), Palette::system(true, accent));
        s.settle_palette(false, accent);
        assert_eq!(s.pal(), Palette::system(false, accent));
        let omarchy = Palette::from_toml("background = \"#282828\"", 8.0);
        s.omarchy = Some(omarchy);
        s.settle_palette(false, accent);
        assert_eq!(s.pal(), omarchy);
    }

    fn shelf(title: &str) -> Shelf {
        Shelf::Songs { title: title.into(), tracks: vec![track(title)] }
    }

    #[test]
    fn more_home_shelves_join_the_page_they_were_asked_for() {
        let mut s = app();
        s.home = Load::Ready(Home { chips: Vec::new(), shelves: vec![shelf("a")], more: Some("t1".into()) });
        let reply = |more: &str, shelves, next: Option<&str>| Reply::Home {
            params: None,
            more: Some(more.into()),
            home: Ok(Home { chips: Vec::new(), shelves, more: next.map(Into::into) }),
        };
        s.on_reply(reply("stale", vec![shelf("x")], None));
        s.on_reply(reply("t1", vec![shelf("b")], Some("t2")));
        s.on_reply(Reply::Home { params: Some("relax".into()), more: None, home: Ok(Home::default()) });
        let home = s.home.ready().unwrap();
        let titles: Vec<&str> = home.shelves.iter().map(Shelf::title).collect();
        assert_eq!(titles, ["a", "b"], "a stale page and another chip's page are dropped");
        assert_eq!(home.more.as_deref(), Some("t2"));
        assert_eq!(s.tracks(Source::Home(1))[0].id, "b");
    }

    #[test]
    fn a_search_made_before_shows_at_once() {
        let mut s = app();
        let found = SearchResults { songs: vec![track("x")], ..SearchResults::default() };
        s.query.text = "daft".into();
        s.run_search();
        assert!(matches!(s.search, Load::Loading));
        s.on_reply(Reply::Search("daft".into(), Ok(found.clone())));
        s.query.text = "daft punk".into();
        s.run_search();
        assert!(matches!(s.search, Load::Loading));
        s.query.text = "daft".into();
        s.run_search();
        assert_eq!(s.search.ready(), Some(&found));
    }

    #[test]
    fn a_page_track_queues_its_whole_page_and_a_search_result_plays_alone() {
        let mut s = app();
        s.collection = Load::Ready(Collection {
            kind: Kind::Album,
            id: "a".into(),
            title: "A".into(),
            subtitle: String::new(),
            artists: Vec::new(),
            thumb: None,
            tracks: vec![track("1"), track("2"), track("3")],
            own: None,
        });
        s.play_from(Source::Collection, 1);
        assert_eq!(s.queue.tracks.len(), 3);
        assert_eq!(s.queue.current().unwrap().id, "2");
        assert_eq!(s.playback, Playback::Loading);
        assert_eq!(s.duration, 180.0);

        s.search = Load::Ready(SearchResults { songs: vec![track("x"), track("y")], ..SearchResults::default() });
        s.play_from(Source::Search, 1);
        assert_eq!(s.queue.tracks.len(), 1);
        assert_eq!(s.queue.current().unwrap().id, "y");
    }

    #[test]
    fn radio_only_extends_the_queue_it_was_asked_for() {
        let mut s = app();
        s.queue.set(vec![track("seed")], 0);
        s.on_reply(Reply::Radio("other".into(), Ok(vec![track("z")])));
        assert_eq!(s.queue.tracks.len(), 1);
        s.on_reply(Reply::Radio("seed".into(), Ok(vec![track("seed"), track("a"), track("b")])));
        assert_eq!(s.queue.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["seed", "a", "b"]);
    }

    #[test]
    fn the_end_of_a_track_starts_the_next_and_the_end_of_the_queue_stops() {
        let mut s = app();
        s.queue.set(vec![track("1"), track("2")], 0);
        s.playback = Playback::Playing;
        s.on_player(Event::Ended);
        assert_eq!(s.queue.current().unwrap().id, "2");
        assert_eq!(s.playback, Playback::Loading);
        s.on_player(Event::Started);
        assert_eq!(s.playback, Playback::Playing);
        s.on_player(Event::Ended);
        assert_eq!(s.playback, Playback::Stopped);
    }

    #[test]
    fn a_like_that_fails_to_save_is_put_back() {
        let mut s = app();
        s.signed_in = true;
        s.queue.set(vec![track("1")], 0);
        s.toggle_like();
        assert!(s.queue.current().unwrap().liked);
        s.on_reply(Reply::Rated("1".into(), true, Err("offline".into())));
        assert!(!s.queue.current().unwrap().liked);
        assert!(s.notice.is_some());
    }

    #[test]
    fn stale_search_results_are_dropped() {
        let mut s = app();
        s.searched = "new".into();
        s.search = Load::Loading;
        s.on_reply(Reply::Search("old".into(), Ok(SearchResults::default())));
        assert!(matches!(s.search, Load::Loading));
    }

    fn owned(titles: &[&str]) -> Collection {
        Collection {
            kind: Kind::Playlist,
            id: "VLPLx".into(),
            title: "Mine".into(),
            subtitle: String::new(),
            artists: Vec::new(),
            thumb: None,
            tracks: titles.iter().map(|t| track(t)).collect(),
            own: Some(titles.iter().map(|t| format!("e{t}")).collect()),
        }
    }

    #[test]
    fn moving_and_removing_keep_songs_and_entries_together() {
        let mut s = app();
        s.collection = Load::Ready(owned(&["a", "b", "c", "d"]));
        s.move_entry(0, 2);
        s.move_entry(3, 0);
        s.remove_entry(1);
        let c = s.collection.ready().unwrap();
        assert_eq!(c.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["d", "c", "a"]);
        assert_eq!(c.own.as_deref().unwrap(), ["ed", "ec", "ea"]);
        s.move_entry(0, 9);
        s.remove_entry(9);
        assert_eq!(s.collection.ready().unwrap().tracks.len(), 3, "out of range does nothing");
    }

    #[test]
    fn a_failed_edit_says_so_and_an_add_says_where_it_went() {
        let mut s = app();
        s.route = Route::Collection(Kind::Playlist, "PLx".into());
        s.collection = Load::Ready(owned(&["a"]));
        s.on_reply(Reply::Edited { playlist: "PLx".into(), done: Err("offline".into()) });
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("offline")));
        s.on_reply(Reply::Added { playlist: "PLy".into(), name: "Road".into(), title: "a".into(), added: Ok(false) });
        assert_eq!(s.notice.as_ref().unwrap().0, "“a” is already in Road.");
        s.on_reply(Reply::Added { playlist: "PLy".into(), name: "Road".into(), title: "a".into(), added: Ok(true) });
        assert_eq!(s.notice.as_ref().unwrap().0, "Added “a” to Road.");
    }

    #[test]
    fn adding_needs_a_sign_in() {
        let mut s = app();
        s.add_to(track("a"));
        assert!(s.adding.is_none() && s.notice.is_some());
        s.signed_in = true;
        s.add_to(track("a"));
        assert!(s.adding.is_some());
    }

    #[test]
    fn coming_back_to_a_page_asks_again_for_the_covers_the_cache_let_go() {
        let mut s = app();
        s.art.start(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        let song = Track { thumb: Some("cover".into()), ..track("a") };
        s.home = Load::Ready(Home { chips: Vec::new(), shelves: vec![Shelf::Songs { title: "Picks".into(), tracks: vec![song] }], more: None });
        s.go(Route::Search);
        assert!(!s.art.holds("cover"), "nothing asked for it yet");
        s.go_back();
        assert!(s.art.holds("cover"));
    }

    #[test]
    fn changing_where_lyrics_come_from_forgets_the_ones_found() {
        let mut s = app();
        s.queue.set(vec![track("1")], 0);
        s.lyrics.insert("1".into(), Load::Ready(None));
        s.flip(|x| &mut x.autoplay);
        assert!(s.lyrics.contains_key("1"), "another setting leaves them");
        s.flip(|x| &mut x.timed_lyrics);
        assert!(!s.settings.timed_lyrics && s.lyrics.is_empty());
        // With the view open, the song playing is looked up again at once.
        s.show_now = true;
        s.flip(|x| &mut x.timed_lyrics);
        assert!(matches!(s.lyrics.get("1"), Some(Load::Loading)));
    }

    #[test]
    fn back_returns_to_the_page_before() {
        let mut s = app();
        s.go(Route::Artist("x".into()));
        s.go(Route::Collection(Kind::Album, "y".into()));
        s.go_back();
        assert_eq!(s.route, Route::Artist("x".into()));
        s.go_back();
        assert_eq!(s.route, Route::Home);
    }
}
