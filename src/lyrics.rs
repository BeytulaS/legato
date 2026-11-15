//! Lyrics for the playing song: timed lines from LRCLIB, an open lyrics database, or YouTube
//! Music's own untimed text when LRCLIB has none.

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq)]
pub struct Lyrics {
    /// In order. Untimed lyrics have every line at 0. No lines means an instrumental.
    pub lines: Vec<Line>,
    pub synced: bool,
    pub source: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds into the song where the line is sung.
    pub at: f64,
    pub text: String,
}

/// How early a line lights up. The position reaches the app a few times a second, and a line
/// that lights a moment before it is sung reads as on time; one that lights late reads as lag.
const LEAD: f64 = 0.25;

impl Lyrics {
    pub fn plain(text: &str, source: &'static str) -> Lyrics {
        let lines = text.lines().map(|t| Line { at: 0.0, text: t.trim().to_string() }).collect();
        Lyrics { lines, synced: false, source }
    }

    /// The line being sung at `position`, or None before the first one and for untimed lyrics.
    pub fn line_at(&self, position: f64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines.partition_point(|l| l.at <= position + LEAD).checked_sub(1)
    }
}

/// Timed lines from LRC text: `[01:02.50] words`, a line sung more than once carrying a stamp
/// for each time. Tags that aren't times (`[ar: …]`) are skipped.
pub fn parse_lrc(src: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in src.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some(at) = stamp(tag) else { break };
            times.push(at);
            rest = tail;
        }
        for at in times {
            lines.push(Line { at, text: rest.trim().to_string() });
        }
    }
    lines.sort_by(|a, b| a.at.total_cmp(&b.at));
    lines
}

fn stamp(tag: &str) -> Option<f64> {
    let (minutes, seconds) = tag.split_once(':')?;
    Some(minutes.trim().parse::<f64>().ok()? * 60.0 + seconds.trim().parse::<f64>().ok()?)
}

/// What LRCLIB is asked for.
pub struct Query {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Seconds; 0 when unknown.
    pub duration: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    duration: Option<f64>,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    #[serde(default)]
    instrumental: bool,
}

const LRCLIB: &str = "https://lrclib.net/api";
/// LRCLIB asks clients to name themselves.
const AGENT: &str = concat!("Groove/", env!("CARGO_PKG_VERSION"));

/// The song's lyrics from LRCLIB, timed when it has them. It is sent the song's title, artist,
/// album and length, nothing else.
pub async fn lrclib(http: &reqwest::Client, q: &Query) -> Result<Option<Lyrics>, String> {
    let artist = main_artist(&q.artist);
    let mut exact = vec![("track_name", q.title.clone()), ("artist_name", artist.to_string())];
    if let Some(album) = &q.album {
        exact.push(("album_name", album.clone()));
    }
    if q.duration > 0.0 {
        exact.push(("duration", format!("{}", q.duration.round())));
    }
    if let Some(body) = get(http, "get", &exact).await? {
        let record: Record = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if let Some(lyrics) = lyrics(record) {
            return Ok(Some(lyrics));
        }
    }
    // The exact lookup misses when YouTube's album or length differ from LRCLIB's, or the
    // title carries a video's "(Official Video)"; a search with a little slack finds those.
    let mut titles = vec![q.title.clone()];
    let bare = bare_title(&q.title);
    if bare != q.title && !bare.is_empty() {
        titles.push(bare);
    }
    for title in titles {
        let Some(body) = get(http, "search", &[("track_name", title), ("artist_name", artist.to_string())]).await? else { continue };
        let found: Vec<Record> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let close = |r: &Record| q.duration <= 0.0 || r.duration.is_some_and(|d| (d - q.duration).abs() <= 4.0);
        let mut candidates: Vec<Record> = found.into_iter().filter(close).collect();
        candidates.sort_by_key(|r| r.synced_lyrics.as_deref().is_none_or(str::is_empty));
        if let Some(lyrics) = candidates.into_iter().find_map(lyrics) {
            return Ok(Some(lyrics));
        }
    }
    Ok(None)
}

/// The body of a successful request, None for "not found", or why it failed.
async fn get(http: &reqwest::Client, path: &str, params: &[(&str, String)]) -> Result<Option<String>, String> {
    let url = reqwest::Url::parse_with_params(&format!("{LRCLIB}/{path}"), params).map_err(|e| e.to_string())?;
    let response = http.get(url).header(reqwest::header::USER_AGENT, AGENT).send().await
        .map_err(|e| format!("Couldn't reach LRCLIB: {e}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status().map_err(|e| format!("LRCLIB said no: {e}"))?;
    response.text().await.map(Some).map_err(|e| e.to_string())
}

fn lyrics(record: Record) -> Option<Lyrics> {
    if record.instrumental {
        return Some(Lyrics { lines: Vec::new(), synced: false, source: "LRCLIB" });
    }
    let timed = record.synced_lyrics.as_deref().map(parse_lrc).filter(|l| !l.is_empty());
    match timed {
        Some(lines) => Some(Lyrics { lines, synced: true, source: "LRCLIB" }),
        None => record.plain_lyrics.filter(|t| !t.trim().is_empty()).map(|t| Lyrics::plain(&t, "LRCLIB")),
    }
}

/// "Justice, Tame Impala" and "A & B" are filed under their first artist.
fn main_artist(artist: &str) -> &str {
    let cut = [", ", " & ", " feat", " ft.", " x "].iter().filter_map(|sep| artist.find(sep)).min();
    artist[..cut.unwrap_or(artist.len())].trim()
}

/// The title without anything in brackets: "Song (Official Video) [HD]" is "Song".
fn bare_title(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_timed_lines_and_skips_tags() {
        let lines = parse_lrc("[ar: Tame Impala]\n[00:28.46] It's always around me\n[01:02.00][00:45.23] Let it happen\n[00:51.44] ♪\n");
        let at: Vec<f64> = lines.iter().map(|l| l.at).collect();
        assert_eq!(at, [28.46, 45.23, 51.44, 62.0]);
        assert_eq!(lines[1].text, "Let it happen");
        assert_eq!(lines[3].text, "Let it happen");
    }

    #[test]
    fn finds_the_line_being_sung() {
        let lyrics = Lyrics { lines: parse_lrc("[00:10.00] one\n[00:20.00] two\n[00:30.00] three"), synced: true, source: "" };
        assert_eq!(lyrics.line_at(5.0), None);
        assert_eq!(lyrics.line_at(9.9), Some(0), "a line lights a moment early");
        assert_eq!(lyrics.line_at(25.0), Some(1));
        assert_eq!(lyrics.line_at(300.0), Some(2));
        assert_eq!(Lyrics::plain("a\nb", "").line_at(25.0), None);
    }

    #[test]
    fn looks_songs_up_by_their_first_artist_and_bare_title() {
        assert_eq!(main_artist("Justice, Tame Impala"), "Justice");
        assert_eq!(main_artist("Simon & Garfunkel"), "Simon");
        assert_eq!(main_artist("Empire Of The Sun"), "Empire Of The Sun");
        assert_eq!(bare_title("Neverender (Official Video) [HD]"), "Neverender");
    }

    #[tokio::test]
    #[ignore = "talks to lrclib.net"]
    async fn live_finds_timed_lyrics() {
        let http = reqwest::Client::new();
        let q = Query { title: "Let It Happen".into(), artist: "Tame Impala".into(), album: Some("Currents".into()), duration: 467.0 };
        let lyrics = lrclib(&http, &q).await.unwrap().expect("lyrics");
        assert!(lyrics.synced && lyrics.lines.len() > 20);
        let q = Query { title: "Neverender (Official Video)".into(), artist: "Justice, Tame Impala".into(), album: None, duration: 266.0 };
        assert!(lrclib(&http, &q).await.unwrap().expect("lyrics").synced);
    }
}
