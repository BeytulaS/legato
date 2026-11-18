//! The home page: YouTube Music's shelves for the account, under a row of moods and genres.

use rune::{Color, Cursor, El, col, row, text};

use super::pages::scroll_page;
use super::parts::{CARD, Effects, SMALL, STRONG, art, byline, card, card_frame, equalizer, heading, is_current, message};
use crate::app::{App, Load, Playback, Source};
use crate::model::{Shelf, Tile, Track};

/// Songs per column in a shelf of songs, as YouTube Music lays out Quick picks.
const ROWS: usize = 4;
const PICK: f32 = 340.0;

pub fn view(s: &App) -> El {
    let body = match &s.home {
        Load::Idle | Load::Loading => return with_chips(s, message(s, "Loading your home page…", "")),
        Load::Failed(e) => return with_chips(s, message(s, "Couldn't load the home page", e)),
        Load::Ready(home) if home.shelves.is_empty() => return with_chips(s, message(s, "Nothing here yet", "YouTube Music has no shelves for this right now.")),
        Load::Ready(home) => home,
    };
    let mut page = col();
    if let Some(chips) = chips(s) {
        page = page.child(chips);
    }
    for (n, shelf) in body.shelves.iter().enumerate() {
        page = page.child(match shelf {
            Shelf::Cards { title, tiles } => covers(s, n, title, tiles),
            Shelf::Songs { title, tracks } => songs(s, n, title, tracks),
        });
    }
    let key = format!("home-{}", s.home_chip.as_deref().unwrap_or("all"));
    // Within a screen of the end, the next shelves are asked for, so they are there by the
    // time the page is scrolled to them.
    scroll_page(key, page).on_far_from_bottom(0.0, |s: &mut App, far| s.home_near_end(!far))
}

/// A message under the chips, so a filter can be changed while its page loads or fails.
fn with_chips(s: &App, message: El) -> El {
    match chips(s) {
        Some(chips) => col().w_full().grow(1.0).min_h(0.0)
            .child(chips.px(22.0).pt(super::pages::TOP))
            .child(message.pt(40.0)),
        None => message,
    }
}

/// The moods and genres, in a strip that scrolls sideways.
fn chips(s: &App) -> Option<El> {
    if s.home_chips.is_empty() {
        return None;
    }
    let p = &s.pal();
    let mut strip = row().gap(8.0).py(2.0);
    for (i, chip) in s.home_chips.iter().enumerate() {
        let on = s.home_chip.as_deref() == Some(chip.params.as_str());
        let params = chip.params.clone();
        let (fill, ink) = if on { (p.text, p.bg) } else { (p.text.alpha(0.08), p.text) };
        strip = strip.child(row().key(format!("chip-{i}")).role("button").label(chip.title.clone())
            .h(32.0).px(14.0).center_y().radius(p.r(8.0)).fill(fill).cursor(Cursor::Pointer).press_scale(0.97)
            .hover(if on { Color::TRANSPARENT } else { p.text.alpha(0.06) })
            .border_gradient(1.0, p.text.alpha(if on { 0.0 } else { 0.1 }), p.text.alpha(0.03))
            .child(text(chip.title.clone()).font(STRONG).color(ink))
            .on_press(move |s: &mut App| s.choose_chip(&params)));
    }
    Some(row().key("chips").w_full().mt(16.0).scroll_x().edge_fade(s, 24.0).child(strip))
}

/// A strip of covers that scrolls sideways.
fn covers(s: &App, n: usize, title: &str, tiles: &[Tile]) -> El {
    let p = &s.pal();
    let mut strip = row().gap(4.0);
    for (i, tile) in tiles.iter().enumerate() {
        let key = format!("home-{n}-{i}");
        strip = strip.child(match tile {
            Tile::Open(item) => card(s, key, item),
            Tile::Play(track) => {
                let cover = playing_over(s, track, art(s, &track.thumb, CARD, p.r(8.0)), CARD, p.r(8.0));
                let play = track.clone();
                let by = byline(s, track.artist.clone(), &track.artists, SMALL, p.dim);
                card_frame(s, key, cover, &track.title, by).on_press(move |s: &mut App| s.play_track(play.clone()))
            }
        });
    }
    col().w_full().gap(10.0)
        .child(heading(s, title))
        .child(row().key(format!("home-shelf-{n}")).w_full().scroll_x().edge_fade(s, 24.0).child(strip))
}

/// Songs in columns of four that scroll sideways. A song plays with the rest of its shelf
/// after it.
fn songs(s: &App, n: usize, title: &str, tracks: &[Track]) -> El {
    let mut columns = row().gap(12.0);
    for (c, chunk) in tracks.chunks(ROWS).enumerate() {
        let mut column = col().w(PICK).gap(2.0);
        for (r, track) in chunk.iter().enumerate() {
            column = column.child(pick(s, n, c * ROWS + r, track));
        }
        columns = columns.child(column);
    }
    col().w_full().gap(10.0)
        .child(heading(s, title))
        .child(row().key(format!("home-shelf-{n}")).w_full().scroll_x().edge_fade(s, 24.0).child(columns))
}

fn pick(s: &App, n: usize, i: usize, track: &Track) -> El {
    let p = &s.pal();
    let current = is_current(s, track);
    let cover = playing_over(s, track, art(s, &track.thumb, 44.0, p.r(6.0)), 44.0, p.r(6.0));
    let by = match &track.album {
        Some(album) => format!("{} · {album}", track.artist),
        None => track.artist.clone(),
    };
    row().key(format!("home-{n}-{i}")).role("button").label(track.title.clone())
        .w_full().h(58.0).px(8.0).gap(12.0).center_y().radius(p.r(8.0)).cursor(Cursor::Pointer)
        .fill(if current { p.accent.alpha(0.09) } else { Color::TRANSPARENT })
        .hover(p.text.alpha(0.05))
        .child(cover)
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(track.title.clone()).font(STRONG).color(if current { p.accent } else { p.text }).truncate())
            .child(byline(s, by, &track.artists, SMALL, p.dim)))
        .on_press(move |s: &mut App| s.play_from(Source::Home(n), i))
}

/// The cover, with the bouncing bars over it while its song is the one playing.
fn playing_over(s: &App, track: &Track, cover: El, size: f32, radius: f32) -> El {
    if !is_current(s, track) {
        return cover;
    }
    let playing = s.playback == Playback::Playing;
    col().size(size, size)
        .child(cover.absolute(0.0, 0.0))
        .child(col().absolute(0.0, 0.0).size(size, size).radius(radius).center().fill(Color::BLACK.alpha(0.5))
            .child(equalizer(s, playing, Color::WHITE)))
}

