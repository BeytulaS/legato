//! YouTube Music's catalogue and library through `ytmapi-rs`, on a worker thread. The window
//! sends a [`Request`] and later finds a [`Reply`] in `Api::replies`.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use futures::TryStreamExt;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{RwLock, Semaphore};
use ytmapi_rs::YtMusic;
use ytmapi_rs::auth::noauth::NoAuthToken;
use ytmapi_rs::auth::{AuthToken, BrowserToken};
use ytmapi_rs::common::{AlbumID, ArtistChannelID, LikeStatus, PlaylistID, Thumbnail, VideoID, YoutubeID};
use ytmapi_rs::parse::{ParsedSongArtist, PlaylistItem, SearchResultPlaylist};
use ytmapi_rs::query::GetPlaylistTracksQuery;

use crate::lyrics::{self as words, Lyrics};
use crate::model::{Artist, Collection, Credit, Home, Item, Kind, LIKED, Library, SearchResults, Track};

#[derive(Debug)]
pub enum Request {
    /// The `Cookie` header of a signed-in music.youtube.com request.
    SignIn(String),
    SignOut,
    Search(String),
    /// The home page, filtered by a chip's params; with a token, the shelves after those shown.
    Home { params: Option<String>, more: Option<String> },
    Library,
    Collection(Kind, String),
    Artist(String),
    /// The tracks YouTube Music would play after this one.
    Radio(String),
    Rate(String, bool),
    /// Adds a song to one of the account's playlists, named for the message that follows.
    AddTo { playlist: String, name: String, track: Track },
    /// Makes a playlist with this name, holding the song.
    NewPlaylist { name: String, track: Track },
    /// Takes an entry out of a playlist.
    Remove { playlist: String, entry: String, video: String },
    /// Moves an entry to before another, or to the end.
    Move { playlist: String, entry: String, before: Option<String> },
    Art(String),
    /// The words to a track, which plays for this many seconds (0 when unknown).
    /// A song's lyrics, given its length. The flag says whether LRCLIB may be asked.
    Lyrics(Track, f64, bool),
}

type Res<T> = Result<T, String>;

#[derive(Debug)]
pub enum Reply {
    /// Whether an account is signed in, at launch and after each sign-in or sign-out.
    Auth(Res<bool>),
    Search(String, Res<SearchResults>),
    /// Answers the `Home` request with the same params and token.
    Home { params: Option<String>, more: Option<String>, home: Res<Home> },
    Library(Res<Library>),
    Collection(String, Res<Collection>),
    Artist(String, Res<Artist>),
    Radio(String, Res<Vec<Track>>),
    Rated(String, bool, Res<()>),
    /// Whether the song went in (false: it was already there).
    Added { playlist: String, name: String, title: String, added: Res<bool> },
    Created { name: String, id: Res<String> },
    /// A removal or a move on this playlist.
    Edited { playlist: String, done: Res<()> },
    /// A cover's bytes, and what the washes of colour take from them.
    Art(String, Option<Vec<u8>>, Option<crate::art::Measured>),
    /// None when no one has the words to it.
    Lyrics(String, Res<Option<Lyrics>>),
}

pub struct Api {
    requests: UnboundedSender<Request>,
    pub replies: Receiver<Reply>,
}

impl Api {
    pub fn spawn(wake: impl Fn() + Send + Sync + 'static) -> Api {
        let (requests, mut request_rx) = unbounded_channel::<Request>();
        let (reply_tx, replies) = channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
            let Ok(runtime) = runtime else { return };
            runtime.block_on(async move {
                let worker = Arc::new(Worker {
                    client: RwLock::new(Client::None),
                    first_home: Mutex::new(None),
                    http: reqwest::Client::new(),
                    art: Semaphore::new(6),
                    replies: reply_tx,
                    wake: Box::new(wake),
                });
                worker.reply(Reply::Auth(worker.connect().await));
                while let Some(request) = request_rx.recv().await {
                    let worker = worker.clone();
                    tokio::spawn(async move { worker.handle(request).await });
                }
            });
        });
        Api { requests, replies }
    }

    pub fn send(&self, request: Request) {
        let _ = self.requests.send(request);
    }
}

#[derive(Clone)]
enum Client {
    None,
    Anonymous(YtMusic<NoAuthToken>),
    SignedIn(YtMusic<BrowserToken>),
}

/// Runs the same call on whichever client there is; almost every query works signed out.
macro_rules! with_client {
    ($client:expr, |$yt:ident| $call:expr) => {
        match $client {
            Client::SignedIn($yt) => $call,
            Client::Anonymous($yt) => $call,
            Client::None => Err("Not connected to YouTube Music. Check the network and restart.".to_string()),
        }
    };
}

struct Worker {
    client: RwLock<Client>,
    /// The home page that came with the launch's sign-in check, until the window asks for it.
    first_home: Mutex<Option<Home>>,
    http: reqwest::Client,
    art: Semaphore,
    replies: Sender<Reply>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Worker {
    fn reply(&self, reply: Reply) {
        if self.replies.send(reply).is_ok() {
            (self.wake)();
        }
    }

    /// Signs in with the saved cookie when there is one, otherwise connects signed out.
    async fn connect(&self) -> Res<bool> {
        let saved = cookie_path().and_then(|p| std::fs::read_to_string(p).ok()).filter(|c| !c.trim().is_empty());
        let Some(cookie) = saved.as_deref().map(with_consent) else {
            return self.connect_anonymous().await.map(|_| false);
        };
        // The quick way in is one request: the home page, asked for with the client version the
        // last launch saved. Its answer also says whether YouTube saw an account.
        if let Some(yt) = remembered(&cookie) {
            let query = crate::home::HomeQuery { params: None, more: None };
            let page = yt.raw_json_query::<crate::home::HomeQuery>(&query).await.ok();
            let page = page.and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
            if let Some(page) = page.filter(reports_signed_in) {
                *self.first_home.lock().unwrap() = Some(crate::home::read(&page));
                *self.client.write().await = Client::SignedIn(yt);
                if version_is_old() {
                    tokio::spawn(async move { fresh(&cookie).await.map(drop) });
                }
                return Ok(true);
            }
        }
        let signed_in = match fresh(&cookie).await {
            Ok(yt) => signed_in(&yt).await.map(|ok| ok.then_some(yt)),
            Err(e) => Err(text(e)),
        };
        match signed_in {
            Ok(Some(yt)) => {
                *self.client.write().await = Client::SignedIn(yt);
                Ok(true)
            }
            Ok(None) => {
                self.connect_anonymous().await?;
                Err("Your YouTube Music sign-in has expired. Sign in again to see your library.".into())
            }
            Err(e) => {
                self.connect_anonymous().await?;
                Err(format!("Couldn't check your sign-in ({e}), so you're signed out for now."))
            }
        }
    }

    async fn connect_anonymous(&self) -> Res<()> {
        let yt = anonymous().await.map_err(|e| format!("Couldn't reach YouTube Music: {e}"))?;
        *self.client.write().await = Client::Anonymous(yt);
        Ok(())
    }

    async fn sign_in(&self, cookie: String) -> Res<bool> {
        let yt = fresh(&with_consent(&cookie)).await.map_err(|e| format!("That cookie didn't work: {e}"))?;
        // A stale or signed-out cookie parses fine and even returns an empty library, so ask
        // YouTube whether it sees an account.
        if !signed_in(&yt).await.map_err(|e| format!("Couldn't check that cookie: {e}"))? {
            return Err("YouTube Music doesn't see a signed-in account with that cookie. Copy it again, from a private window as the steps say.".into());
        }
        save_cookie(&cookie).map_err(|e| format!("Signed in, but couldn't save the cookie: {e}"))?;
        *self.client.write().await = Client::SignedIn(yt);
        Ok(true)
    }

    async fn handle(&self, request: Request) {
        let client = self.client.read().await.clone();
        if matches!(request, Request::SignIn(_) | Request::SignOut) {
            *self.first_home.lock().unwrap() = None;
        }
        let reply = match request {
            Request::SignIn(cookie) => Reply::Auth(self.sign_in(cookie).await),
            Request::SignOut => {
                if let Some(path) = cookie_path() {
                    let _ = std::fs::remove_file(path);
                }
                Reply::Auth(self.connect_anonymous().await.map(|_| false))
            }
            Request::Search(query) => {
                let found = with_client!(&client, |yt| search(yt, &query).await);
                Reply::Search(query, found)
            }
            Request::Home { params, more } => {
                let query = crate::home::HomeQuery { params: params.clone(), more: more.clone() };
                let waiting = self.first_home.lock().unwrap().take().filter(|_| params.is_none() && more.is_none());
                let home = match waiting {
                    Some(home) => Ok(home),
                    None => with_client!(&client, |yt| home(yt, &query).await),
                };
                Reply::Home { params, more, home }
            }
            Request::Library => Reply::Library(match &client {
                Client::SignedIn(yt) => library(yt).await,
                _ => Err("Sign in to see your library.".into()),
            }),
            Request::Collection(Kind::Album, id) => {
                let album = with_client!(&client, |yt| album(yt, &id).await);
                Reply::Collection(id, album)
            }
            Request::Collection(_, id) => {
                let playlist = with_client!(&client, |yt| playlist(yt, &id).await);
                Reply::Collection(id, playlist)
            }
            Request::Artist(id) => {
                let artist = with_client!(&client, |yt| artist(yt, &id).await);
                Reply::Artist(id, artist)
            }
            Request::Radio(id) => {
                let tracks = with_client!(&client, |yt| radio(yt, &id).await);
                Reply::Radio(id, tracks)
            }
            Request::Rate(id, liked) => {
                let status = if liked { LikeStatus::Liked } else { LikeStatus::Indifferent };
                let done = match &client {
                    Client::SignedIn(yt) => yt.rate_song(VideoID::from_raw(id.as_str()), status).await.map_err(text),
                    _ => Err("Sign in to like songs.".into()),
                };
                Reply::Rated(id, liked, done)
            }
            Request::AddTo { playlist, name, track } => {
                let added = match &client {
                    Client::SignedIn(yt) => edit(yt, &playlist, vec![crate::edit::add(&track.id)]).await,
                    _ => Err(SIGN_IN_TO_EDIT.into()),
                };
                Reply::Added { playlist, name, title: track.title, added }
            }
            Request::NewPlaylist { name, track } => {
                let id = match &client {
                    Client::SignedIn(yt) => {
                        let query = ytmapi_rs::query::CreatePlaylistQuery::new(&name, None, ytmapi_rs::query::playlist::PrivacyStatus::Private)
                            .with_video_ids([VideoID::from_raw(track.id.as_str())]);
                        yt.create_playlist(query).await.map(|id| id.get_raw().to_string()).map_err(text)
                    }
                    _ => Err(SIGN_IN_TO_EDIT.into()),
                };
                Reply::Created { name, id }
            }
            Request::Remove { playlist, entry, video } => {
                let done = match &client {
                    Client::SignedIn(yt) => edit(yt, &playlist, vec![crate::edit::remove(&entry, &video)]).await.map(|_| ()),
                    _ => Err(SIGN_IN_TO_EDIT.into()),
                };
                Reply::Edited { playlist, done }
            }
            Request::Move { playlist, entry, before } => {
                let done = match &client {
                    Client::SignedIn(yt) => edit(yt, &playlist, vec![crate::edit::move_before(&entry, before.as_deref())]).await.map(|_| ()),
                    _ => Err(SIGN_IN_TO_EDIT.into()),
                };
                Reply::Edited { playlist, done }
            }
            Request::Lyrics(track, duration, timed) => {
                let query = words::Query { title: track.title.clone(), artist: track.artist.clone(), album: track.album.clone(), duration };
                // LRCLIB first, since it has the timings; YouTube Music's own words are untimed.
                // With timed lyrics turned off, LRCLIB is never told what is playing.
                let timed = if timed { words::lrclib(&self.http, &query).await } else { Ok(None) };
                let found = match timed {
                    Ok(Some(lyrics)) => Ok(Some(lyrics)),
                    missed => match with_client!(&client, |yt| youtube_lyrics(yt, &track.id).await) {
                        Ok(Some(lyrics)) => Ok(Some(lyrics)),
                        _ => missed,
                    },
                };
                Reply::Lyrics(track.id, found)
            }
            Request::Art(url) => {
                let bytes = self.fetch(&url).await;
                let measured = bytes.as_deref().and_then(crate::art::measure);
                Reply::Art(url, bytes, measured)
            }
        };
        self.reply(reply);
    }

    async fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        let _permit = self.art.acquire().await.ok()?;
        let response = self.http.get(url).send().await.ok()?.error_for_status().ok()?;
        Some(response.bytes().await.ok()?.to_vec())
    }
}

/// A signed-out client. In Europe YouTube sends a browser with no consent cookie to its consent
/// page instead of the site; `SOCS=CAI` is the cookie that page sets for "reject all".
async fn anonymous() -> ytmapi_rs::Result<YtMusic<NoAuthToken>> {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(reqwest::header::COOKIE, reqwest::header::HeaderValue::from_static("SOCS=CAI"));
    let http = reqwest::Client::builder().default_headers(headers).http2_max_header_list_size(64 * 1024).build()?;
    ytmapi_rs::YtMusicBuilder::new_with_client(ytmapi_rs::Client::new_from_reqwest_client(http)).build().await
}

/// YouTube Music's untimed lyrics, or None when it has none for this track.
async fn youtube_lyrics<A: AuthToken>(yt: &YtMusic<A>, id: &str) -> Res<Option<Lyrics>> {
    let Ok(lyrics_id) = yt.get_lyrics_id(VideoID::from_raw(id)).await else { return Ok(None) };
    let lyrics = yt.get_lyrics(lyrics_id).await.map_err(text)?;
    Ok((!lyrics.lyrics.trim().is_empty()).then(|| Lyrics::plain(&lyrics.lyrics, "YouTube Music")))
}

/// The same artwork at a size that draws sharp across a large cover: the now-playing view's is
/// up to 560 points wide. Never more than 720 pixels, which a 2x display has always been given.
pub fn large(url: &str) -> String {
    resized(url, pixels(560.0, scale()).min(720))
}

fn text(e: ytmapi_rs::Error) -> String {
    e.to_string()
}

fn cookie_path() -> Option<PathBuf> {
    Some(crate::settings::dir()?.join("cookie"))
}

/// The cookie is the account, so only the user may read the file.
fn save_cookie(cookie: &str) -> std::io::Result<()> {
    let path = cookie_path().ok_or_else(|| std::io::Error::other("no config directory"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, cookie.trim())?;
    std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))?;
    std::fs::rename(temp, path)
}

/// The smallest thumbnail at least `want` pixels wide, else the largest there is.
fn thumb(thumbnails: &[Thumbnail], want: u64) -> Option<String> {
    let enough = thumbnails.iter().filter(|t| t.width >= want).min_by_key(|t| t.width);
    enough.or_else(|| thumbnails.iter().max_by_key(|t| t.width)).map(|t| resized(&t.url, want))
}

/// Google's image host sizes a picture by a `=w60-h60` suffix; ask for the size that draws sharp.
pub fn resized(url: &str, want: u64) -> String {
    match url.rsplit_once("=w") {
        Some((base, size)) if url.contains("googleusercontent.com") && size.contains("-h") => {
            let rest = size.split_once('-').and_then(|(_, h)| h.split_once('-')).map_or(String::new(), |(_, r)| format!("-{r}"));
            format!("{base}=w{want}-h{want}{rest}")
        }
        _ => url.to_string(),
    }
}

/// The display's pixels per point, as bits of an `f32`. Thumbnails are asked for at the size
/// they draw at on it: a 1x display shows a cover with a quarter of the pixels a 2x one needs,
/// and each pixel asked for is fetched, decoded and kept in memory. It starts at 2, so what is
/// asked for before the window has said is never soft.
static SCALE: AtomicU32 = AtomicU32::new(2.0f32.to_bits());

/// Tells the worker the display's scale. Pictures already fetched keep the size they have.
pub fn set_scale(scale: f32) {
    if scale.is_finite() {
        SCALE.store(scale.clamp(1.0, 3.0).to_bits(), Ordering::Relaxed);
    }
}

fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

fn pixels(points: f32, scale: f32) -> u64 {
    (points * scale).ceil() as u64
}

/// A track's cover in a row or the bar, drawn up to 56 points wide.
pub fn row_px() -> u64 {
    pixels(60.0, scale())
}

/// A card's cover, drawn 164 points wide.
pub fn card_px() -> u64 {
    pixels(180.0, scale())
}

/// The cover at the top of an album's, playlist's or artist's page, drawn 212 points wide.
fn hero_px() -> u64 {
    pixels(272.0, scale())
}

fn names(artists: &[ParsedSongArtist]) -> String {
    artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// The artists among `artists` that have a page.
fn credits(artists: &[ParsedSongArtist]) -> Vec<Credit> {
    artists.iter().filter_map(|a| Some(Credit { name: a.name.clone(), id: a.id.as_ref()?.get_raw().to_string() })).collect()
}

/// A search's songs name their artists only as a line of text, so a song credits the artists
/// the same search found whose names stand whole in that line.
fn found_in(line: &str, artists: &[Item]) -> Vec<Credit> {
    artists.iter()
        .filter(|a| crate::model::name_at(line, &a.title).is_some())
        .map(|a| Credit { name: a.title.clone(), id: a.id.clone() })
        .collect()
}

fn joined(parts: &[&str]) -> String {
    parts.iter().filter(|p| !p.trim().is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

async fn search<A: AuthToken>(yt: &YtMusic<A>, query: &str) -> Res<SearchResults> {
    let (songs, albums, artists, playlists) =
        tokio::join!(yt.search_songs(query), yt.search_albums(query), yt.search_artists(query), yt.search_playlists(query));
    // One failed section shouldn't hide the others; only a search with nothing to show is an error.
    let songs = songs.map_err(text);
    let artists: Vec<Item> = artists.unwrap_or_default().into_iter().map(|a| Item {
        kind: Kind::Artist,
        id: a.browse_id.get_raw().to_string(),
        title: a.artist,
        subtitle: a.subscribers.unwrap_or_default(),
        thumb: thumb(&a.thumbnails, card_px()),
    }).collect();
    let results = SearchResults {
        songs: songs.clone().unwrap_or_default().into_iter().map(|s| Track {
            id: s.video_id.get_raw().to_string(),
            title: s.title,
            artists: found_in(&s.artist, &artists),
            artist: s.artist,
            album_id: s.album.as_ref().map(|a| a.id.get_raw().to_string()),
            album: s.album.map(|a| a.name),
            duration: s.duration,
            thumb: thumb(&s.thumbnails, row_px()),
            liked: false,
        }).collect(),
        albums: albums.unwrap_or_default().into_iter().map(|a| Item {
            kind: Kind::Album,
            id: a.album_id.get_raw().to_string(),
            subtitle: joined(&[&a.artist, &a.year]),
            title: a.title,
            thumb: thumb(&a.thumbnails, card_px()),
        }).collect(),
        artists,
        playlists: playlists.unwrap_or_default().into_iter().filter_map(|p| match p {
            SearchResultPlaylist::Featured(p) => Some((p.playlist_id, p.title, joined(&[&p.author, &p.songs]), p.thumbnails)),
            SearchResultPlaylist::Community(p) => Some((p.playlist_id, p.title, joined(&[&p.author, &p.views]), p.thumbnails)),
            _ => None,
        }).map(|(id, title, subtitle, thumbs)| Item {
            kind: Kind::Playlist,
            id: id.get_raw().to_string(),
            title,
            subtitle,
            thumb: thumb(&thumbs, card_px()),
        }).collect(),
    };
    match songs {
        Err(e) if results == SearchResults::default() => Err(e),
        _ => Ok(results),
    }
}

/// A browser's cookies rarely include the EU consent cookie for music.youtube.com, without which
/// every request lands on the consent page and is served signed out.
pub fn with_consent(cookie: &str) -> String {
    let cookie = cookie.trim().trim_end_matches(';');
    if cookie.split(';').any(|c| c.trim_start().starts_with("SOCS=")) { cookie.to_string() } else { format!("{cookie}; SOCS=CAI") }
}

async fn home<A: AuthToken>(yt: &YtMusic<A>, query: &crate::home::HomeQuery) -> Res<Home> {
    let raw = yt.raw_json_query::<crate::home::HomeQuery>(query).await.map_err(text)?;
    let page: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(crate::home::read(&page))
}

const SIGN_IN_TO_EDIT: &str = "Sign in to change playlists.";

/// Sends edits to one playlist. False when an add was turned down because the song was
/// already there.
async fn edit(yt: &YtMusic<BrowserToken>, playlist: &str, actions: Vec<serde_json::Value>) -> Res<bool> {
    use crate::edit::Outcome;
    let query = crate::edit::EditQuery { playlist: playlist.to_string(), actions };
    let raw = yt.raw_json_query::<crate::edit::EditQuery>(query).await.map_err(text)?;
    let answer: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    match crate::edit::outcome(&answer) {
        Outcome::Done => Ok(true),
        Outcome::AlreadyThere => Ok(false),
        Outcome::Failed => Err("YouTube Music turned the change down.".into()),
    }
}

/// Whether YouTube served a request as a signed-in account, from the `logged_in` flag it
/// reports with every response.
async fn signed_in(yt: &YtMusic<BrowserToken>) -> Res<bool> {
    let raw = yt.raw_json_query(ytmapi_rs::query::GetLibraryPlaylistsQuery).await.map_err(text)?;
    let json: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(reports_signed_in(&json))
}

/// A signed-in client the way ytmapi makes one: it loads the site's front page to read the
/// client version out of it. That takes about a second, so the version is saved for
/// [`remembered`] to use at the next launch.
async fn fresh(cookie: &str) -> ytmapi_rs::Result<YtMusic<BrowserToken>> {
    let client = ytmapi_rs::Client::new()?;
    let token = BrowserToken::from_str(cookie, &client).await?;
    if let Some(path) = version_path() {
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(path, token.client_version().as_bytes());
    }
    ytmapi_rs::YtMusicBuilder::new_with_client(client).with_auth_token(token).build()
}

/// A signed-in client made without asking YouTube for anything, from the saved client version.
fn remembered(cookie: &str) -> Option<YtMusic<BrowserToken>> {
    let version = std::fs::read_to_string(version_path()?).ok()?;
    ytmapi_rs::YtMusicBuilder::new().with_auth_token(token(cookie, &version)?).build().ok()
}

/// What ytmapi's own sign-in makes of a cookie and the site's client version.
fn token(cookie: &str, version: &str) -> Option<BrowserToken> {
    let sapisid = cookie.split_once("SAPISID=")?.1.split(';').next()?;
    let version = Some(version.trim()).filter(|v| !v.is_empty())?;
    serde_json::from_value(serde_json::json!({ "sapisid": sapisid, "client_version": version, "cookies": cookie })).ok()
}

fn version_path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("legato/client-version"))
}

/// The site's client version moves on every few days. YouTube takes old ones for a long while,
/// so a day-old one is only read again behind a launch that already has its home page.
fn version_is_old() -> bool {
    let written = version_path().and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
    written.and_then(|at| at.elapsed().ok()).is_none_or(|age| age > std::time::Duration::from_secs(24 * 60 * 60))
}

fn reports_signed_in(json: &serde_json::Value) -> bool {
    let services = json.pointer("/responseContext/serviceTrackingParams").and_then(|v| v.as_array());
    services.into_iter().flatten()
        .filter_map(|s| s.get("params")?.as_array())
        .flatten()
        .any(|p| p.get("key").and_then(|k| k.as_str()) == Some("logged_in") && p.get("value").and_then(|v| v.as_str()) == Some("1"))
}

/// Playlists are browsed as `VL` and their id; the liked-songs list is `VLLM`.
fn browse_id(id: &str) -> String {
    if id.starts_with("VL") { id.to_string() } else { format!("VL{id}") }
}

async fn library(yt: &YtMusic<BrowserToken>) -> Res<Library> {
    let (playlists, albums, artists, page) = tokio::join!(
        yt.get_library_playlists(),
        yt.get_library_albums(),
        yt.get_library_artist_subscriptions(),
        yt.raw_json_query(ytmapi_rs::query::GetLibraryPlaylistsQuery)
    );
    // Which playlists are the account's own only shows in the page itself.
    let own = page.ok().and_then(|raw| serde_json::from_str(&raw).ok()).map_or(Vec::new(), |page| crate::edit::owned(&page));
    Ok(Library {
        own,
        playlists: playlists.map_err(text)?.into_iter().filter(|p| p.playlist_id.get_raw().trim_start_matches("VL") != LIKED).map(|p| Item {
            kind: Kind::Playlist,
            id: p.playlist_id.get_raw().to_string(),
            title: p.title,
            subtitle: joined(&[&p.author, &p.tracks]),
            thumb: thumb(&p.thumbnails, card_px()),
        }).collect(),
        albums: albums.unwrap_or_default().into_iter().map(|a| Item {
            kind: Kind::Album,
            id: a.album_id.get_raw().to_string(),
            subtitle: joined(&[&a.artist, &a.year]),
            title: a.title,
            thumb: thumb(&a.thumbnails, card_px()),
        }).collect(),
        artists: artists.unwrap_or_default().into_iter().map(|a| Item {
            kind: Kind::Artist,
            id: a.channel_id.get_raw().to_string(),
            title: a.name,
            subtitle: a.subscribers,
            thumb: thumb(&a.thumbnails, card_px()),
        }).collect(),
    })
}

async fn album<A: AuthToken>(yt: &YtMusic<A>, id: &str) -> Res<Collection> {
    let album = yt.get_album(AlbumID::from_raw(id)).await.map_err(text)?;
    let artist = names(&album.artists);
    let credited = credits(&album.artists);
    let art = thumb(&album.thumbnails, row_px());
    let tracks = album.tracks.into_iter().map(|t| Track {
        id: t.video_id.get_raw().to_string(),
        title: t.title,
        artist: artist.clone(),
        artists: credited.clone(),
        album: Some(album.title.clone()),
        album_id: Some(id.to_string()),
        duration: t.duration,
        thumb: art.clone(),
        liked: t.like_status == LikeStatus::Liked,
    }).collect();
    Ok(Collection {
        kind: Kind::Album,
        id: id.to_string(),
        subtitle: joined(&[&artist, &album.year, album.track_count_text.as_deref().unwrap_or(""), &album.duration]),
        artists: credited,
        title: album.title,
        thumb: thumb(&album.thumbnails, hero_px()),
        tracks,
        own: None,
    })
}

fn playlist_track(item: PlaylistItem) -> Option<Track> {
    match item {
        PlaylistItem::Song(s) if s.is_available => Some(Track {
            id: s.video_id.get_raw().to_string(),
            title: s.title,
            artist: names(&s.artists),
            artists: credits(&s.artists),
            album_id: Some(s.album.id.get_raw().to_string()),
            album: Some(s.album.name),
            duration: s.duration,
            thumb: thumb(&s.thumbnails, row_px()),
            liked: s.like_status == LikeStatus::Liked,
        }),
        PlaylistItem::Video(v) if v.is_available => Some(Track {
            id: v.video_id.get_raw().to_string(),
            title: v.title,
            artist: v.channel_name,
            artists: Vec::new(),
            album: None,
            album_id: None,
            duration: v.duration,
            thumb: thumb(&v.thumbnails, row_px()),
            liked: v.like_status == LikeStatus::Liked,
        }),
        PlaylistItem::UploadSong(u) => Some(Track {
            id: u.video_id.get_raw().to_string(),
            title: u.title,
            artist: u.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
            artists: Vec::new(),
            album: u.album.map(|a| a.name),
            album_id: None,
            duration: u.duration,
            thumb: thumb(&u.thumbnails, row_px()),
            liked: u.like_status == LikeStatus::Liked,
        }),
        _ => None,
    }
}

/// Every page of a playlist, up to a size no one scrolls past, and for one the account owns,
/// the entry id of each track.
async fn playlist_tracks<A: AuthToken>(yt: &YtMusic<A>, id: &str) -> Res<(Vec<Track>, Option<Vec<String>>)> {
    let browse = browse_id(id);
    let query = GetPlaylistTracksQuery::new(PlaylistID::from_raw(&browse));
    // The pages are read raw, because the entry ids are in them but not in what ytmapi-rs
    // parses out of them; each is then parsed as ytmapi-rs would.
    let mut pages = std::pin::pin!(yt.raw_json_stream(&query));
    let (mut tracks, mut entries, mut own, mut first) = (Vec::new(), Vec::new(), false, true);
    while tracks.len() < 5000 {
        let raw = match pages.try_next().await {
            Ok(Some(raw)) => raw,
            Ok(None) => break,
            // A later page failing still leaves the pages that loaded.
            Err(_) if !tracks.is_empty() => break,
            Err(e) => return Err(text(e)),
        };
        let page: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
        let items = if std::mem::take(&mut first) {
            own = crate::edit::editable(&page);
            ytmapi_rs::process_json::<GetPlaylistTracksQuery, A>(raw, &query)
        } else {
            // The continuation's own token only matters for asking; reading ignores it.
            let more = ytmapi_rs::query::GetContinuationsQuery::new_mock_unchecked(&query);
            ytmapi_rs::process_json::<ytmapi_rs::query::GetContinuationsQuery<GetPlaylistTracksQuery>, A>(raw, more)
        };
        let items = match items {
            Ok(items) => items,
            Err(_) if !tracks.is_empty() => break,
            Err(e) => return Err(text(e)),
        };
        // Unavailable songs are left out of the tracks, so each track takes the next entry
        // with its video id.
        let mut found = crate::edit::entries(&page).into_iter();
        for track in items.into_iter().filter_map(playlist_track) {
            match found.by_ref().find(|(video, _)| *video == track.id) {
                Some((_, entry)) => entries.push(entry),
                // Without every entry, an edit could name the wrong one.
                None => own = false,
            }
            tracks.push(track);
        }
    }
    Ok((tracks, own.then_some(entries)))
}

async fn playlist<A: AuthToken>(yt: &YtMusic<A>, id: &str) -> Res<Collection> {
    let browse = browse_id(id);
    let (details, tracks) = tokio::join!(yt.get_playlist_details(PlaylistID::from_raw(&browse)), playlist_tracks(yt, id));
    let (tracks, own) = tracks?;
    let (title, subtitle, art) = match details {
        Ok(d) => (d.title, joined(&[&d.author, &d.track_count_text, &d.duration]), thumb(&d.thumbnails, hero_px())),
        // The liked-songs playlist has tracks but no details page.
        Err(_) if id == LIKED => ("Liked songs".to_string(), format!("{} songs", tracks.len()), None),
        Err(_) => ("Playlist".to_string(), format!("{} songs", tracks.len()), None),
    };
    Ok(Collection { kind: Kind::Playlist, id: id.to_string(), title, subtitle, artists: Vec::new(), thumb: art, tracks, own })
}

async fn artist<A: AuthToken>(yt: &YtMusic<A>, id: &str) -> Res<Artist> {
    let artist = yt.get_artist(ArtistChannelID::from_raw(id)).await.map_err(text)?;
    let releases = artist.top_releases;
    // The artist page lists its top songs without artwork or durations; the playlist behind
    // "Show all" has both.
    let mut songs = Vec::new();
    if let Some(top) = &releases.songs {
        let all = yt.get_playlist_tracks(PlaylistID::from_raw(top.browse_id.get_raw())).await;
        songs = all.unwrap_or_default().into_iter().filter_map(playlist_track).collect();
        if songs.is_empty() {
            songs = top.results.iter().map(|s| Track {
                id: s.video_id.get_raw().to_string(),
                title: s.title.clone(),
                artist: names(&s.artists),
                artists: credits(&s.artists),
                album: Some(s.album.name.clone()),
                album_id: Some(s.album.id.get_raw().to_string()),
                duration: String::new(),
                thumb: None,
                liked: s.like_status == LikeStatus::Liked,
            }).collect();
        }
    }
    let items = |albums: Option<ytmapi_rs::parse::GetArtistAlbums>| -> Vec<Item> {
        albums.map(|a| a.results).unwrap_or_default().into_iter().map(|a| Item {
            kind: Kind::Album,
            id: a.album_id.get_raw().to_string(),
            title: a.title,
            subtitle: a.year,
            thumb: thumb(&a.thumbnails, card_px()),
        }).collect()
    };
    Ok(Artist {
        id: id.to_string(),
        name: artist.name,
        subtitle: artist.subscribers.map(|s| format!("{s} subscribers")).unwrap_or_default(),
        thumb: thumb(&artist.thumbnails, hero_px()),
        songs,
        albums: items(releases.albums),
        singles: items(releases.singles),
    })
}

async fn radio<A: AuthToken>(yt: &YtMusic<A>, id: &str) -> Res<Vec<Track>> {
    let tracks = yt.get_watch_playlist_from_video_id(VideoID::from_raw(id)).await.map_err(text)?;
    Ok(tracks.into_iter().map(|t| Track {
        id: t.video_id.get_raw().to_string(),
        title: t.title,
        artist: t.author,
        artists: Vec::new(),
        album: None,
        album_id: None,
        duration: t.duration,
        thumb: thumb(&t.thumbnails, row_px()),
        liked: false,
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(width: u64, url: &str) -> Thumbnail {
        Thumbnail { width, height: width, url: url.to_string() }
    }

    #[test]
    fn picks_the_smallest_thumbnail_that_is_big_enough() {
        let thumbs = [t(60, "a"), t(120, "b"), t(544, "c")];
        assert_eq!(thumb(&thumbs, 100).as_deref(), Some("b"));
        assert_eq!(thumb(&thumbs, 1000).as_deref(), Some("c"));
        assert_eq!(thumb(&[], 100), None);
    }

    #[test]
    fn adds_the_consent_cookie_once() {
        assert_eq!(with_consent("SID=a; HSID=b;\n"), "SID=a; HSID=b; SOCS=CAI");
        assert_eq!(with_consent("SID=a; SOCS=xyz"), "SID=a; SOCS=xyz");
    }

    #[test]
    fn browses_playlists_by_their_vl_id() {
        assert_eq!(browse_id(LIKED), "VLLM");
        assert_eq!(browse_id("PLabc"), "VLPLabc");
        assert_eq!(browse_id("VLPLabc"), "VLPLabc");
    }

    #[test]
    fn makes_a_sign_in_from_a_cookie_and_a_saved_version() {
        let made = token("a=1; SAPISID=abc; b=2", "1.20261101.01.00\n").unwrap();
        assert_eq!(made.client_version(), "1.20261101.01.00");
        assert!(token("a=1; SAPISID=abc", "1.2").is_some());
        assert!(token("a=1", "1.2").is_none(), "no SAPISID");
        assert!(token("SAPISID=abc", " ").is_none(), "no version");
    }

    #[test]
    fn reads_the_signed_in_flag() {
        let flag = |v: &str| serde_json::json!({"responseContext": {"serviceTrackingParams": [
            {"service": "GFEEDBACK", "params": [{"key": "logged_in", "value": v}]}]}});
        assert!(reports_signed_in(&flag("1")));
        assert!(!reports_signed_in(&flag("0")));
        assert!(!reports_signed_in(&serde_json::json!({})));
    }

    #[test]
    fn thumbnails_are_sized_for_the_display() {
        assert_eq!((pixels(60.0, 1.0), pixels(180.0, 1.0), pixels(272.0, 1.0)), (60, 180, 272));
        assert_eq!((pixels(60.0, 2.0), pixels(180.0, 2.0), pixels(272.0, 2.0)), (120, 360, 544));
        assert_eq!(pixels(180.0, 1.5), 270);
        // Before the window has said, they are sized for a 2x display.
        assert_eq!((row_px(), card_px(), hero_px()), (120, 360, 544));
        assert_eq!(large("https://lh3.googleusercontent.com/abc=w60-h60-l90-rj"), "https://lh3.googleusercontent.com/abc=w720-h720-l90-rj");
    }

    #[test]
    fn asks_googles_image_host_for_the_size_it_draws() {
        let url = "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj";
        assert_eq!(resized(url, 120), "https://lh3.googleusercontent.com/abc=w120-h120-l90-rj");
        assert_eq!(resized("https://i.ytimg.com/vi/x/hq720.jpg", 120), "https://i.ytimg.com/vi/x/hq720.jpg");
    }

    /// Talks to YouTube Music itself, signed out: `cargo test -- --ignored live`.
    #[test]
    #[ignore = "needs the network"]
    fn live_search_album_artist_and_radio() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let yt = anonymous().await.unwrap();
            let front = home(&yt, &crate::home::HomeQuery { params: None, more: None }).await.unwrap();
            println!("home signed out: {} shelves, {} chips", front.shelves.len(), front.chips.len());
            assert!(!front.shelves.is_empty());
            let found = search(&yt, "daft punk discovery").await.unwrap();
            println!("songs {} albums {} artists {} playlists {}", found.songs.len(), found.albums.len(), found.artists.len(), found.playlists.len());
            assert!(!found.songs.is_empty() && !found.albums.is_empty() && !found.artists.is_empty());
            println!("first song: {:?}", found.songs[0]);

            let album = album(&yt, &found.albums[0].id).await.unwrap();
            println!("album: {} / {} / {} tracks / {:?}", album.title, album.subtitle, album.tracks.len(), album.thumb);
            assert!(!album.tracks.is_empty());

            let artist = artist(&yt, &found.artists[0].id).await.unwrap();
            println!("artist: {} / {} / {} songs / {} albums / {} singles", artist.name, artist.subtitle, artist.songs.len(), artist.albums.len(), artist.singles.len());
            println!("artist song: {:?}", artist.songs.first());

            let radio = radio(&yt, &found.songs[0].id).await.unwrap();
            println!("radio: {} tracks, second: {:?}", radio.len(), radio.get(1));
            assert!(radio.len() > 5);

            if let Some(p) = found.playlists.first() {
                let playlist = playlist(&yt, &p.id).await;
                println!("playlist {}: {:?}", p.id, playlist.map(|c| (c.title, c.subtitle, c.tracks.len())));
            }
        });
    }

    /// Talks to YouTube Music with the saved sign-in: `cargo test -- --ignored live_signed_in`.
    /// It prints counts and errors only, never the cookie.
    #[test]
    #[ignore = "needs the network and a saved sign-in"]
    fn live_signed_in_library_and_liked_songs() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let cookie = std::fs::read_to_string(cookie_path().unwrap()).expect("no saved sign-in");
            let yt = YtMusic::from_cookie(with_consent(&cookie)).await.unwrap();
            let ok = signed_in(&yt).await;
            println!("signed in: {ok:?}");
            assert_eq!(ok, Ok(true), "the saved cookie is not signed in");
            let lib = library(&yt).await;
            println!("library: {:?}", lib.as_ref().map(|l| (l.playlists.len(), l.albums.len(), l.artists.len())));
            let liked = playlist(&yt, LIKED).await;
            println!("liked: {:?}", liked.as_ref().map(|c| (&c.title, c.tracks.len())));
            if let Ok(first) = lib.as_ref().map(|l| l.playlists.first()) {
                if let Some(p) = first {
                    let pl = playlist(&yt, &p.id).await;
                    println!("playlist {}: {:?}", p.id, pl.map(|c| (c.title, c.tracks.len())));
                }
            }
            assert!(lib.is_ok_and(|l| !l.playlists.is_empty()) && liked.is_ok());
        });
    }

    /// The home page's chips filter it, and its albums, playlists and mixes open:
    /// `cargo test -- --ignored live_home_opens`. Prints titles and counts only.
    #[test]
    #[ignore = "needs the network and a saved sign-in"]
    fn live_home_opens() {
        use crate::model::{Shelf, Tile};
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let cookie = std::fs::read_to_string(cookie_path().unwrap()).expect("no saved sign-in");
            let yt = YtMusic::from_cookie(with_consent(&cookie)).await.unwrap();
            let mut first = home(&yt, &crate::home::HomeQuery { params: None, more: None }).await.unwrap();
            let mut more = first.more.clone();
            while let Some(token) = more.take() {
                let next = home(&yt, &crate::home::HomeQuery { params: None, more: Some(token) }).await.unwrap();
                first.shelves.extend(next.shelves);
                more = next.more;
            }
            let chip = first.chips.get(1).expect("chips");
            let filtered = home(&yt, &crate::home::HomeQuery { params: Some(chip.params.clone()), more: None }).await.unwrap();
            println!("{}: {} shelves, {} chips, more {}", chip.title, filtered.shelves.len(), filtered.chips.len(), filtered.more.is_some());
            assert!(!filtered.shelves.is_empty());
            let mut tried = std::collections::HashSet::new();
            for shelf in &first.shelves {
                let Shelf::Cards { title, tiles } = shelf else { continue };
                for tile in tiles {
                    let Tile::Open(item) = tile else { continue };
                    let kind_prefix = (item.kind, item.id.chars().take(4).collect::<String>());
                    if !tried.insert(kind_prefix.clone()) {
                        continue;
                    }
                    let opened = match item.kind {
                        Kind::Album => album(&yt, &item.id).await.map(|c| c.tracks.len()),
                        Kind::Playlist => playlist(&yt, &item.id).await.map(|c| c.tracks.len()),
                        Kind::Artist => artist(&yt, &item.id).await.map(|a| a.songs.len()),
                    };
                    println!("{title} / {:?} {}…: {:?}", item.kind, kind_prefix.1, opened);
                }
            }
        });
    }

    /// Makes a private playlist, edits it the ways the app does, and deletes it:
    /// `cargo test -- --ignored live_playlist_edits`. It touches no other playlist, except to
    /// delete one with the same name an earlier run left behind.
    #[test]
    #[ignore = "needs the network and a saved sign-in"]
    fn live_playlist_edits() {
        const NAME: &str = "Legato test (safe to delete)";
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let cookie = std::fs::read_to_string(cookie_path().unwrap()).expect("no saved sign-in");
            let yt = YtMusic::from_cookie(with_consent(&cookie)).await.unwrap();
            for left in library(&yt).await.unwrap().own_playlists().filter(|p| p.title == NAME) {
                println!("deleting a playlist an earlier run left");
                yt.delete_playlist(PlaylistID::from_raw(left.id.trim_start_matches("VL"))).await.unwrap();
            }
            let songs = search(&yt, "daft punk discovery").await.unwrap().songs;
            let ids: Vec<&str> = songs.iter().take(3).map(|t| t.id.as_str()).collect();
            let create = ytmapi_rs::query::CreatePlaylistQuery::new(NAME, None, ytmapi_rs::query::playlist::PrivacyStatus::Private)
                .with_video_ids([VideoID::from_raw(ids[0])]);
            let id = yt.create_playlist(create).await.unwrap().get_raw().to_string();
            // Checks return errors rather than panic, so the playlist is deleted whatever happens.
            macro_rules! check {
                ($left:expr, $right:expr, $what:literal) => {
                    let (l, r) = ($left, $right);
                    if l != r { return Err(format!("{}: {:?} != {:?}", $what, l, r)); }
                };
            }
            let result = async {
                let order = |c: &Collection| c.tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
                check!(edit(&yt, &id, vec![crate::edit::add(ids[1])]).await, Ok(true), "add");
                check!(edit(&yt, &id, vec![crate::edit::add(ids[2])]).await, Ok(true), "add");
                check!(edit(&yt, &id, vec![crate::edit::add(ids[0])]).await, Ok(false), "a duplicate is turned down");
                let c = playlist(&yt, &id).await?;
                check!(order(&c), ids.clone(), "three songs, the duplicate skipped");
                let own = c.own.clone().ok_or("the account should own its new playlist")?;
                // The first to the end, then back before the second.
                edit(&yt, &id, vec![crate::edit::move_before(&own[0], None)]).await?;
                check!(order(&playlist(&yt, &id).await?), [ids[1], ids[2], ids[0]], "moved to the end");
                edit(&yt, &id, vec![crate::edit::move_before(&own[0], Some(&own[1]))]).await?;
                check!(order(&playlist(&yt, &id).await?), [ids[0], ids[1], ids[2]], "moved back");
                edit(&yt, &id, vec![crate::edit::remove(&own[1], ids[1])]).await?;
                check!(order(&playlist(&yt, &id).await?), [ids[0], ids[2]], "removed");
                let lib = library(&yt).await?;
                check!(lib.own.iter().any(|o| *o == id), true, "the library knows it's ours");
                check!(lib.own_playlists().any(|p| p.id == LIKED), false, "liked songs isn't offered");
                println!("owned playlists: {}", lib.own.len());
                Ok::<_, String>(())
            }.await;
            yt.delete_playlist(PlaylistID::from_raw(id.as_str())).await.unwrap();
            result.unwrap();
        });
    }


}
