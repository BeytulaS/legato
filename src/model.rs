//! What the app shows and plays, independent of the API that supplies it.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// YouTube's video id, which is what plays.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// "3:42", as YouTube Music writes it; empty when it doesn't say.
    pub duration: String,
    pub thumb: Option<String>,
    pub liked: bool,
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

/// An album's or playlist's page.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub thumb: Option<String>,
    pub tracks: Vec<Track>,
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub playlists: Vec<Item>,
    pub albums: Vec<Item>,
    pub artists: Vec<Item>,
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
}
