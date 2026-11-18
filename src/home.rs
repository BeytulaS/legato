//! YouTube Music's home page: shelves of songs and covers picked for the account. `ytmapi-rs`
//! has no call for it, so this asks for the page itself and reads the shelves out of it.
//!
//! YouTube reshapes this page more often than any other, so the reader is forgiving: a shelf,
//! card or row it doesn't recognise is left out rather than failing the page.

use std::borrow::Cow;

use serde_json::Value;
use ytmapi_rs::auth::AuthToken;
use ytmapi_rs::parse::{ParseFrom, ProcessedResult};
use ytmapi_rs::query::{PostMethod, PostQuery, Query};

use crate::api::{card_px, resized, row_px};
use crate::model::{Chip, Credit, Home, Item, Kind, Shelf, Tile, Track};

/// The home page, filtered by a chip's `params` when there is one; with `more`, the shelves
/// that follow the ones already shown.
pub struct HomeQuery {
    pub params: Option<String>,
    pub more: Option<String>,
}

/// Never parsed: the page is read with `raw_json_query`.
#[derive(Debug)]
pub struct Unparsed;

impl ParseFrom<HomeQuery> for Unparsed {
    fn parse_from(_: ProcessedResult<HomeQuery>) -> ytmapi_rs::Result<Self> {
        Ok(Unparsed)
    }
}

impl<A: AuthToken> Query<A> for HomeQuery {
    type Output = Unparsed;
    type Method = PostMethod;
}

impl PostQuery for HomeQuery {
    fn header(&self) -> serde_json::Map<String, Value> {
        let mut body = serde_json::Map::from_iter([("browseId".to_string(), Value::from("FEmusic_home"))]);
        if let Some(params) = &self.params {
            body.insert("params".into(), Value::from(params.as_str()));
        }
        body
    }
    fn params(&self) -> Vec<(&str, Cow<'_, str>)> {
        match &self.more {
            Some(token) => vec![("ctoken", token.into()), ("continuation", token.into()), ("type", "next".into())],
            None => Vec::new(),
        }
    }
    fn path(&self) -> &str {
        "browse"
    }
}

/// The shelves in a home page, or in a page of more of them.
pub fn read(page: &Value) -> Home {
    let first = page.pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer");
    let Some(list) = first.or_else(|| page.pointer("/continuationContents/sectionListContinuation")) else {
        return Home::default();
    };
    let chips = list.pointer("/header/chipCloudRenderer/chips").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|c| {
            let chip = c.get("chipCloudChipRenderer")?;
            let params = chip.pointer("/navigationEndpoint/browseEndpoint/params")?.as_str()?;
            Some(Chip { title: text(&chip["text"]), params: params.to_string() })
        })
        .collect();
    let shelves = list["contents"].as_array().into_iter().flatten().filter_map(shelf).collect();
    let more = list.pointer("/continuations/0/nextContinuationData/continuation").and_then(Value::as_str).map(str::to_string);
    Home { chips, shelves, more }
}

fn shelf(section: &Value) -> Option<Shelf> {
    let body = section.get("musicCarouselShelfRenderer").or_else(|| section.get("musicImmersiveCarouselShelfRenderer"))?;
    let header = body["header"].as_object()?.values().next()?;
    let title = text(&header["title"]);
    let items = body["contents"].as_array()?;
    if items.iter().all(|i| i.get("musicResponsiveListItemRenderer").is_some()) {
        let tracks: Vec<Track> = items.iter().filter_map(|i| song_row(&i["musicResponsiveListItemRenderer"])).collect();
        return (!tracks.is_empty()).then_some(Shelf::Songs { title, tracks });
    }
    let tiles: Vec<Tile> = items.iter().filter_map(|i| tile(i.get("musicTwoRowItemRenderer")?)).collect();
    (!tiles.is_empty()).then_some(Shelf::Cards { title, tiles })
}

/// A cover: an album, playlist or artist opens; a song or video plays.
fn tile(item: &Value) -> Option<Tile> {
    let title = text(&item["title"]);
    let subtitle = runs(&item["subtitle"]);
    let thumb = thumb(item.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"), card_px());
    let to = &item["navigationEndpoint"];
    if let Some(id) = to.pointer("/watchEndpoint/videoId").and_then(Value::as_str) {
        return Some(Tile::Play(Track {
            id: id.to_string(),
            title,
            artist: artist(subtitle),
            artists: credits(subtitle),
            album: None,
            album_id: None,
            duration: String::new(),
            thumb,
            liked: false,
        }));
    }
    let browse = to.get("browseEndpoint")?;
    let id = browse["browseId"].as_str()?;
    let kind = match browse.pointer("/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")?.as_str()? {
        "MUSIC_PAGE_TYPE_ALBUM" => Kind::Album,
        "MUSIC_PAGE_TYPE_PLAYLIST" => Kind::Playlist,
        "MUSIC_PAGE_TYPE_ARTIST" => Kind::Artist,
        // Podcasts, audiobooks and whatever comes next have no page here yet.
        _ => return None,
    };
    let id = if kind == Kind::Playlist { id.trim_start_matches("VL") } else { id };
    let subtitle = groups(subtitle).iter().map(|g| joined(g)).collect::<Vec<_>>().join(" · ");
    Some(Tile::Open(Item { kind, id: id.to_string(), title, subtitle, thumb }))
}

/// A song in a list shelf: its title, then its artists and plays, then its album.
fn song_row(row: &Value) -> Option<Track> {
    let column = |n: usize| row.pointer(&format!("/flexColumns/{n}/musicResponsiveListItemFlexColumnRenderer/text"));
    let first = column(0)?;
    let id = row.pointer("/playlistItemData/videoId")
        .or_else(|| first.pointer("/runs/0/navigationEndpoint/watchEndpoint/videoId"))?
        .as_str()?;
    // Only an album links to a page; anything else in that column is a count.
    let album = column(2).and_then(|c| Some((text(c), c.pointer("/runs/0/navigationEndpoint/browseEndpoint/browseId")?.as_str()?)));
    let by = column(1).map(runs).unwrap_or_default();
    Some(Track {
        id: id.to_string(),
        title: text(first),
        artist: artist(by),
        artists: credits(by),
        album_id: album.as_ref().map(|(_, id)| id.to_string()),
        album: album.map(|(name, _)| name),
        duration: String::new(),
        thumb: thumb(row.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails"), row_px()),
        liked: false,
    })
}

fn runs(text: &Value) -> &[Value] {
    text["runs"].as_array().map_or(&[], Vec::as_slice)
}

fn text(t: &Value) -> String {
    runs(t).iter().filter_map(|r| r["text"].as_str()).collect()
}

/// A line's parts between its " • " separators.
fn groups(runs: &[Value]) -> Vec<&[Value]> {
    runs.split(|r| r["text"].as_str().is_some_and(|t| t.trim() == "•"))
        .filter(|g| !joined(g).is_empty())
        .collect()
}

fn joined(runs: &[Value]) -> String {
    runs.iter().filter_map(|r| r["text"].as_str()).collect::<String>().trim().to_string()
}

/// Who a song is by, from a line like "Song • Tame Impala" or "Justice & Tame Impala • 19M
/// plays": the part that links to an artist, else the first part.
fn artist(runs: &[Value]) -> String {
    let parts = groups(runs);
    let links = |g: &&&[Value]| g.iter().any(|r| r.pointer("/navigationEndpoint/browseEndpoint").is_some());
    parts.iter().find(links).or(parts.first()).map(|g| joined(g)).unwrap_or_default()
}

/// The runs that link to an artist's channel, whose ids start "UC".
fn credits(runs: &[Value]) -> Vec<Credit> {
    runs.iter().filter_map(|r| {
        let id = r.pointer("/navigationEndpoint/browseEndpoint/browseId")?.as_str()?;
        let name = r["text"].as_str()?;
        id.starts_with("UC").then(|| Credit { name: name.to_string(), id: id.to_string() })
    }).collect()
}

/// The smallest picture at least `want` wide, else the largest.
fn thumb(thumbnails: Option<&Value>, want: u64) -> Option<String> {
    let all: Vec<(u64, &str)> = thumbnails?.as_array()?.iter()
        .filter_map(|t| Some((t["width"].as_u64()?, t["url"].as_str()?)))
        .collect();
    let enough = all.iter().filter(|(w, _)| *w >= want).min_by_key(|(w, _)| *w);
    enough.or_else(|| all.iter().max_by_key(|(w, _)| *w)).map(|(_, url)| resized(url, want))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(t: &str) -> Value {
        json!({ "text": t })
    }

    fn link(t: &str, id: &str) -> Value {
        json!({ "text": t, "navigationEndpoint": { "browseEndpoint": { "browseId": id } } })
    }

    fn pics() -> Value {
        json!({ "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/a=w226-h226-l90-rj", "width": 226 },
            { "url": "https://lh3.googleusercontent.com/a=w544-h544-l90-rj", "width": 544 },
        ] })
    }

    fn card(title: &str, subtitle: Vec<Value>, to: Value) -> Value {
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [run(title)] },
            "subtitle": { "runs": subtitle },
            "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": pics() } },
            "navigationEndpoint": to,
        } })
    }

    fn page_to(id: &str, kind: &str) -> Value {
        json!({ "browseEndpoint": { "browseId": id, "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": kind } } } })
    }

    fn song(id: &str, title: &str, by: Vec<Value>, album: Option<Value>) -> Value {
        let column = |runs: Vec<Value>| json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } });
        let mut columns = vec![column(vec![run(title)]), column(by)];
        if let Some(album) = album {
            columns.push(column(vec![album]));
        }
        json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": columns,
            "playlistItemData": { "videoId": id },
            "thumbnail": { "musicThumbnailRenderer": { "thumbnail": pics() } },
        } })
    }

    fn shelf(title: &str, contents: Vec<Value>) -> Value {
        json!({ "musicCarouselShelfRenderer": {
            "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [run(title)] } } },
            "contents": contents,
        } })
    }

    /// A made-up page shaped like YouTube Music's, with the kinds of shelf and card it sends.
    fn page() -> Value {
        let dot = || run(" • ");
        json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": { "sectionListRenderer": {
            "header": { "chipCloudRenderer": { "chips": [
                { "chipCloudChipRenderer": { "text": { "runs": [run("Relax")] }, "navigationEndpoint": { "browseEndpoint": { "browseId": "FEmusic_home", "params": "relax" } } } },
            ] } },
            "contents": [
                shelf("Listen again", vec![
                    card("Harbour Lights", vec![run("Album"), dot(), link("Marlow & the Tide", "UCmarlow")], page_to("MPREb_1", "MUSIC_PAGE_TYPE_ALBUM")),
                    card("Paper Lanterns", vec![run("Song"), dot(), link("Marlow & the Tide", "UCmarlow")], json!({ "watchEndpoint": { "videoId": "v1" } })),
                    card("Deep focus", vec![link("You", "UCyou"), dot(), run("42 tracks")], page_to("VLPL1", "MUSIC_PAGE_TYPE_PLAYLIST")),
                    card("Nine Violet", vec![run("128K subscribers")], page_to("UCviolet", "MUSIC_PAGE_TYPE_ARTIST")),
                    card("A podcast", vec![run("Podcast")], page_to("MPSP1", "MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE")),
                ]),
                shelf("Quick picks", vec![
                    song("v2", "Slow Orbit", vec![link("Nine Violet", "UCviolet"), run(" & "), link("Odile Faure", "UCodile"), dot(), run("19M plays")], Some(link("Slow Orbit", "MPREb_2"))),
                    song("v3", "Kitchen Radio", vec![link("The Understudies", "UCu"), dot(), run("2M plays")], Some(run("2M views"))),
                ]),
                shelf("Only podcasts", vec![card("A podcast", vec![], page_to("MPSP1", "MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE"))]),
                json!({ "musicTastebuilderShelfRenderer": {} }),
            ],
            "continuations": [{ "nextContinuationData": { "continuation": "next-page" } }],
        } } } }] } } })
    }

    #[test]
    fn reads_shelves_of_covers_and_of_songs() {
        let home = read(&page());
        assert_eq!(home.chips, [Chip { title: "Relax".into(), params: "relax".into() }]);
        assert_eq!(home.more.as_deref(), Some("next-page"));
        let titles: Vec<&str> = home.shelves.iter().map(Shelf::title).collect();
        assert_eq!(titles, ["Listen again", "Quick picks"], "an empty shelf and an unknown one are left out");

        let Shelf::Cards { tiles, .. } = &home.shelves[0] else { panic!("covers") };
        assert_eq!(tiles.len(), 4, "the podcast is left out");
        let Tile::Open(album) = &tiles[0] else { panic!("album") };
        assert_eq!((album.kind, album.id.as_str(), album.subtitle.as_str()), (Kind::Album, "MPREb_1", "Album · Marlow & the Tide"));
        assert_eq!(album.thumb.as_deref(), Some("https://lh3.googleusercontent.com/a=w360-h360-l90-rj"));
        let Tile::Play(song) = &tiles[1] else { panic!("song") };
        assert_eq!((song.id.as_str(), song.artist.as_str()), ("v1", "Marlow & the Tide"));
        let Tile::Open(playlist) = &tiles[2] else { panic!("playlist") };
        assert_eq!((playlist.kind, playlist.id.as_str()), (Kind::Playlist, "PL1"));
        assert!(matches!(&tiles[3], Tile::Open(Item { kind: Kind::Artist, .. })));

        let Shelf::Songs { tracks, .. } = &home.shelves[1] else { panic!("songs") };
        assert_eq!(tracks[0].artist, "Nine Violet & Odile Faure");
        assert_eq!(tracks[0].album.as_deref(), Some("Slow Orbit"));
        assert_eq!(tracks[0].album_id.as_deref(), Some("MPREb_2"));
        let ids: Vec<&str> = tracks[0].artists.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["UCviolet", "UCodile"]);
        assert_eq!(tracks[1].album, None, "a count is not an album");
    }

    #[test]
    fn reads_a_page_of_more_shelves() {
        let more = json!({ "continuationContents": { "sectionListContinuation": {
            "contents": [shelf("New releases", vec![card("Field Notes", vec![run("Single")], page_to("MPREb_3", "MUSIC_PAGE_TYPE_ALBUM"))])],
        } } });
        let home = read(&more);
        assert_eq!(home.shelves.len(), 1);
        assert_eq!(home.more, None, "the last page says there are no more");
        assert_eq!(read(&json!({})), Home::default());
    }

    /// Reads the signed-in home page and every page after it, printing only shelf titles and
    /// sizes: `cargo test -- --ignored live_home`. With `HOME_DUMP` set to a folder, it also
    /// saves the raw pages there to study.
    #[test]
    #[ignore = "needs the network and a saved sign-in"]
    fn live_home() {
        let dump = std::env::var("HOME_DUMP").ok().map(std::path::PathBuf::from);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let cookie = std::fs::read_to_string(crate::settings::dir().unwrap().join("cookie")).expect("no saved sign-in");
            let yt = ytmapi_rs::YtMusic::from_cookie(crate::api::with_consent(&cookie)).await.unwrap();
            let mut more = None;
            let mut total = 0;
            for page in 0..12 {
                let raw = yt.raw_json_query(HomeQuery { params: None, more: more.take() }).await.unwrap();
                if let Some(dir) = &dump {
                    std::fs::write(dir.join(format!("home-{page}.json")), &raw).unwrap();
                }
                let home = read(&serde_json::from_str(&raw).unwrap());
                if page == 0 {
                    println!("chips: {}", home.chips.len());
                }
                for shelf in &home.shelves {
                    let size = match shelf { Shelf::Cards { tiles, .. } => tiles.len(), Shelf::Songs { tracks, .. } => tracks.len() };
                    println!("{page}: {} ({size})", shelf.title());
                }
                total += home.shelves.len();
                more = home.more;
                if more.is_none() {
                    break;
                }
            }
            assert!(total > 3);
        });
    }
}
