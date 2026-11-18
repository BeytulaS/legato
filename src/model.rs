//! What the app shows and plays, independent of the API that supplies it.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// YouTube's video id, which is what plays.
    pub id: String,
    pub title: String,
    pub artist: String,
    /// The artists in `artist` that have a page, each named there as written here.
    pub artists: Vec<Credit>,
    pub album: Option<String>,
    /// The album's page, when the API names it.
    pub album_id: Option<String>,
    /// "3:42", as YouTube Music writes it; empty when it doesn't say.
    pub duration: String,
    pub thumb: Option<String>,
    pub liked: bool,
}

/// An artist a track credits, with the id of their page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credit {
    pub name: String,
    pub id: String,
}

/// Where `name` stands whole in a line of artists, as YouTube Music joins them: "Justice &
/// Tame Impala", "Nine Violet, Odile Faure", "Tame Impala · 2015". It starts and ends where the line's names do, so
/// "Marlow & the Tide" is found whole and "Tame" is not found in "Tame Impala".
pub fn name_at(line: &str, name: &str) -> Option<usize> {
    let mut starts = vec![0];
    let mut ends = vec![line.len()];
    for sep in [", ", " & ", " · "] {
        for (at, _) in line.match_indices(sep) {
            ends.push(at);
            starts.push(at + sep.len());
        }
    }
    line.match_indices(name).map(|(at, _)| at)
        .find(|&at| !name.is_empty() && starts.contains(&at) && ends.contains(&(at + name.len())))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Album,
    Playlist,
    Artist,
}

/// A card that opens a page: an album, a playlist or an artist.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub thumb: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchResults {
    pub songs: Vec<Track>,
    pub albums: Vec<Item>,
    pub artists: Vec<Item>,
    pub playlists: Vec<Item>,
}

impl SearchResults {
    /// The pictures the page shows, to fetch.
    pub fn covers(&self) -> Vec<Option<String>> {
        let cards = self.albums.iter().chain(&self.artists).chain(&self.playlists).map(|i| &i.thumb);
        self.songs.iter().map(|t| &t.thumb).chain(cards).cloned().collect()
    }
}

/// An album's or playlist's page.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// The artists `subtitle` names that have a page: an album's own.
    pub artists: Vec<Credit>,
    pub thumb: Option<String>,
    pub tracks: Vec<Track>,
    /// For a playlist the account owns, the id of each of its entries, beside `tracks`: what
    /// removing or moving a song names. None for anything it can't change.
    pub own: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub thumb: Option<String>,
    pub songs: Vec<Track>,
    pub albums: Vec<Item>,
    pub singles: Vec<Item>,
}

impl Artist {
    /// The pictures the page shows, to fetch.
    pub fn covers(&self) -> Vec<Option<String>> {
        let cards = self.albums.iter().chain(&self.singles).map(|i| &i.thumb);
        self.songs.iter().map(|t| &t.thumb).chain(cards).chain([&self.thumb]).cloned().collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub playlists: Vec<Item>,
    pub albums: Vec<Item>,
    pub artists: Vec<Item>,
    /// The ids of the playlists the account owns, which songs can be added to.
    pub own: Vec<String>,
}

impl Library {
    /// The pictures the library and the sidebar show, to fetch.
    pub fn covers(&self) -> Vec<Option<String>> {
        self.playlists.iter().chain(&self.albums).chain(&self.artists).map(|i| i.thumb.clone()).collect()
    }

    /// The playlists songs can be added to, in the library's order.
    pub fn own_playlists(&self) -> impl Iterator<Item = &Item> {
        self.playlists.iter().filter(|p| self.own.iter().any(|id| id == p.id.strip_prefix("VL").unwrap_or(&p.id)))
    }
}

/// Something on a home shelf: a page to open, or a song or video that plays when pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Tile {
    Open(Item),
    Play(Track),
}

/// One row of the home page, under YouTube Music's own title for it ("Quick picks").
#[derive(Clone, Debug, PartialEq)]
pub enum Shelf {
    /// A strip of covers.
    Cards { title: String, tiles: Vec<Tile> },
    /// Songs in rows, drawn in columns.
    Songs { title: String, tracks: Vec<Track> },
}

#[cfg(test)]
impl Shelf {
    pub fn title(&self) -> &str {
        match self {
            Shelf::Cards { title, .. } | Shelf::Songs { title, .. } => title,
        }
    }
}

/// A mood or genre that filters the home page ("Relax", "Energize").
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub title: String,
    /// What YouTube Music is sent to filter by it.
    pub params: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Home {
    pub chips: Vec<Chip>,
    pub shelves: Vec<Shelf>,
    /// Where the shelves after these are asked for; None once there are no more.
    pub more: Option<String>,
}

impl Home {
    /// The pictures the page shows, to fetch.
    pub fn covers(&self) -> Vec<Option<String>> {
        self.shelves.iter().flat_map(|shelf| -> Vec<Option<String>> {
            match shelf {
                Shelf::Songs { tracks, .. } => tracks.iter().map(|t| t.thumb.clone()).collect(),
                Shelf::Cards { tiles, .. } => tiles.iter().map(|t| match t {
                    Tile::Open(item) => item.thumb.clone(),
                    Tile::Play(track) => track.thumb.clone(),
                }).collect(),
            }
        }).collect()
    }
}

/// The playlist id YouTube Music gives a signed-in account's liked songs.
pub const LIKED: &str = "LM";

/// "3:42" or "1:02:03" as seconds; 0 for anything else.
pub fn seconds(duration: &str) -> f64 {
    duration.split(':').try_fold(0.0, |acc, part| part.trim().parse::<f64>().map(|n| acc * 60.0 + n)).unwrap_or(0.0)
}

pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_round_trip() {
        assert_eq!(seconds("3:42"), 222.0);
        assert_eq!(seconds("1:02:03"), 3723.0);
        assert_eq!(seconds(""), 0.0);
        assert_eq!(clock(222.4), "3:42");
        assert_eq!(clock(3723.0), "1:02:03");
    }

    #[test]
    fn a_name_stands_whole_in_a_line_of_artists() {
        let line = "Justice & Tame Impala";
        assert_eq!(name_at(line, "Tame Impala"), Some(10));
        assert_eq!(name_at(line, "Justice"), Some(0));
        assert_eq!(name_at(line, "Tame"), None, "a name inside a longer one");
        assert_eq!(name_at(line, "Impal"), None);
        assert_eq!(name_at("Tame Impala, Tame", "Tame"), Some(13), "the whole one after a partial one");
        assert_eq!(name_at("Marlow & the Tide, Odile Faure", "Marlow & the Tide"), Some(0), "a name with an ampersand in it");
        assert_eq!(name_at("Marlow & the Tide", "the Tide"), Some(9));
        assert_eq!(name_at("Tame Impala · Currents", "Tame Impala"), Some(0), "before an album or a year");
        assert_eq!(name_at(line, ""), None);
    }
}
