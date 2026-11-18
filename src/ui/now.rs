//! The now-playing view: the cover large on one side and the lyrics on the other, the line
//! being sung bright and centred, the rest fading back. Pressing a line plays from it.

use rune::tok::TextStyle;
use rune::{Color, Cursor, Cx, El, ScrollSpec, SurfaceFit, col, icon, row, spacer, text};

use super::icons;
use super::parts::{BODY, CAPS, Effects, H2, STRONG, byline, icon_button, track_list};
use crate::app::{App, Load, Source};
use crate::lyrics::Lyrics;
use crate::model::Track;

const LYRIC: TextStyle = TextStyle::new(30.0, 700.0).lh(40.0).tracking(-0.5);
const UNTIMED: TextStyle = TextStyle::new(19.0, 500.0).lh(30.0);
pub(super) const TITLE: TextStyle = TextStyle::new(28.0, 800.0).lh(34.0).tracking(-0.6);

/// The gap between lyric lines.
const GAP: f32 = 6.0;
/// The widest the cover and the lyrics together grow.
pub(super) const WIDEST: f32 = 1480.0;
/// Where the line being sung sits, as a fraction of the way down the lyrics.
const FOCUS: f32 = 0.38;

pub fn view(s: &App, cx: &Cx<App>) -> El {
    let p = &s.pal();
    let page = row().key("now").w_full().grow(1.0).min_h(0.0).px(48.0).pb(8.0).justify_center();
    let Some(track) = s.queue.current() else {
        return page.center().child(text("Nothing playing").font(H2).color(p.faint));
    };
    // On a wide window the cover and the words keep to a width that reads as one, in the
    // middle, rather than the words running on toward an empty right half.
    page.child(row().w_full().max_w(WIDEST).h_full().gap(56.0).child(about(s, cx, track)).child(side(s, cx, track)))
}

/// The cover as large as the column allows, with what is playing under it.
fn about(s: &App, cx: &Cx<App>, track: &Track) -> El {
    let p = &s.pal();
    // The cover is sized from the room the column really has, so a narrow or short window
    // shrinks it instead of letting it spill over the lyrics or push the title off.
    let [w, h] = cx.layout_size("now-left").unwrap_or([420.0, 640.0]);
    let side = w.min(h - 56.0 - 150.0).clamp(140.0, 560.0);
    let close = icon_button(s, "now-close", "Close", &icons::DOWN, 22.0, p.dim).help_keys(["F"]).on_press(|s: &mut App| s.toggle_now());
    // Under the macOS window buttons, a few points lower clears them and centres it on the tabs.
    let top = if cx.titlebar_inset() > 0.0 { 19.0 } else { 16.0 };
    col().key("now-left").w_frac(0.38).min_w(240.0).max_w(560.0).h_full().pt(top)
        .child(close.ml(-8.0))
        .child(col().w_full().grow(1.0).min_h(0.0).gap(20.0).justify_center()
            .child(cover(s, track, side))
            .child(col().w(side).gap(6.0)
                .child(text(track.title.clone()).key("now-view-title").font(TITLE).color(p.text).wrap().max_lines(2))
                .child(byline(s, track.artist.clone(), &track.artists, BODY, p.dim))
                .child(text(track.album.clone().unwrap_or_default().to_uppercase()).font(CAPS).color(p.faint).truncate())))
}

/// The cover at full size once it has arrived, the bar's small copy until then.
fn cover(s: &App, track: &Track, side: f32) -> El {
    let p = &s.pal();
    let large = track.thumb.as_deref().map(crate::api::large);
    let pixels = large.as_deref().and_then(|u| s.art.pixels(u)).or_else(|| track.thumb.as_deref().and_then(|u| s.art.pixels(u)));
    let tile = col().size(side, side).radius(p.r(14.0)).fill(p.raised).shade(s, 24.0, 72.0, Color::BLACK.alpha(0.5));
    match pixels {
        Some(pixels) => tile.pixels_fit(pixels, SurfaceFit::Fill),
        None => tile.center().child(icon(&icons::NOTE, 64.0).color(p.faint.alpha(0.6))),
    }
}

/// Lyrics or what's up next, as two tabs, so the queue never squeezes the view into a third
/// column.
fn side(s: &App, cx: &Cx<App>, track: &Track) -> El {
    let p = &s.pal();
    let tab = |key: &'static str, label: &str, on: bool, queue: bool| {
        row().key(key).role("tab").h(32.0).px(14.0).center_y().radius(16.0).cursor(Cursor::Pointer)
            .fill(if on { p.text.alpha(0.1) } else { Color::TRANSPARENT }).hover(p.text.alpha(0.06))
            .child(text(label.to_string()).font(STRONG).color(if on { p.text } else { p.dim }))
            .on_press(move |s: &mut App| s.show_queue = queue)
    };
    let mut head = row().w_full().h(44.0).gap(4.0).center_y().px(4.0)
        .child(tab("tab-lyrics", "Lyrics", !s.show_queue, false))
        .child(tab("tab-queue", "Up next", s.show_queue, true))
        .child(spacer())
        .child(icon_button(s, "zen-button", "Zen", &icons::ZEN, 16.0, p.dim).help_keys(["Z"]).on_press(|s: &mut App| s.set_zen(true)));
    let body = if s.show_queue {
        track_list(s, Source::Queue, "now-queue".into(), None)
    } else {
        if let Some(Load::Ready(Some(l))) = s.lyrics.get(&track.id) {
            let mut from = l.source.to_uppercase();
            if !l.synced {
                from.push_str(" · NOT TIMED");
            }
            head = head.child(text(from).font(CAPS).color(p.faint).pr(8.0));
        }
        lyrics(s, cx, track)
    };
    col().key("now-side").grow(1.0).min_w(0.0).h_full().pt(16.0).gap(8.0).child(head).child(body)
}

fn lyrics(s: &App, cx: &Cx<App>, track: &Track) -> El {
    let p = &s.pal();
    let quiet = |title: &str, detail: &str| {
        col().key("lyrics-quiet").w_full().grow(1.0).center().gap(6.0).pb(60.0)
            .child(icon(&icons::LYRICS, 26.0).color(p.accent.alpha(0.7)).mb(8.0))
            .child(text(title.to_string()).font(H2).color(p.dim))
            .child(text(detail.to_string()).font(BODY).color(p.faint).wrap().max_w(420.0))
    };
    match s.lyrics.get(&track.id) {
        None | Some(Load::Idle | Load::Loading) => quiet("Finding the words…", ""),
        Some(Load::Failed(e)) => quiet("Couldn't get the lyrics", e),
        Some(Load::Ready(None)) if s.settings.timed_lyrics => quiet("No lyrics for this one", "Neither LRCLIB nor YouTube Music has the words to it."),
        Some(Load::Ready(None)) => quiet("No lyrics for this one", "YouTube Music doesn't have the words to it, and timed lyrics are turned off in the settings."),
        Some(Load::Ready(Some(l))) if l.lines.is_empty() => quiet("Instrumental", "No words to this one; just listen."),
        Some(Load::Ready(Some(l))) if !l.synced => untimed(s, l),
        Some(Load::Ready(Some(l))) => timed(s, cx, l),
    }
}

/// Untimed words, to read at your own pace.
fn untimed(s: &App, lyrics: &Lyrics) -> El {
    let p = &s.pal();
    let mut list = col().w_full().px(12.0).pt(8.0).pb(48.0);
    for line in &lyrics.lines {
        list = list.child(text(line.text.clone()).font(UNTIMED).color(p.text.alpha(0.85)).wrap().min_h(30.0));
    }
    col().key("lyrics").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list)
}

/// Timed lines in a window that slides, rather than scrolls, to keep the line being sung a
/// little above the middle, gliding from line to line as the words fade.
fn timed(s: &App, cx: &Cx<App>, lyrics: &Lyrics) -> El {
    let p = &s.pal();
    let now = s.lyric_line;
    let focus = now.unwrap_or(0);
    // Heights alone, which don't change as the lines slide, place the focused line.
    let height = |i: usize| cx.layout_size(&format!("line-{i}")).map_or(52.0, |s| s[1]);
    let above: f32 = (0..focus).map(|i| height(i) + GAP).sum();
    let window = cx.layout_size("lyrics").map_or(600.0, |s| s[1]);
    let offset = above + height(focus) / 2.0 - window * FOCUS;

    // An offset, not a position: Rune springs it on its own curve and leaves layout alone.
    let mut list = col().key("lyrics-lines").pin(Some(0.0), Some(0.0), Some(0.0), None).gap(GAP)
        .offset(0.0, -offset).offset_motion(rune::Spring::new(0.8, 0.0));
    for (i, line) in lyrics.lines.iter().enumerate() {
        // Bright where it's sung, fading with distance, the lines already sung a step further.
        let ink = match now {
            Some(n) if n == i => p.text,
            Some(n) if i < n => p.text.alpha(if n - i == 1 { 0.36 } else { 0.22 }),
            Some(n) if i - n == 1 => p.text.alpha(0.5),
            _ => p.text.alpha(0.34),
        };
        // A gap between verses, or "♪" in LRCLIB's text, shows as a small note.
        let words = line.text.trim_matches(|c: char| c == '♪' || c.is_whitespace());
        let body = if words.is_empty() {
            row().h(40.0).center_y().child(icon(&icons::NOTE, 22.0).color(ink))
        } else {
            row().grow(1.0).min_w(0.0).child(text(words.to_string()).font(LYRIC).color(ink).wrap().grow(1.0).min_w(0.0))
        };
        let at = line.at;
        list = list.child(row().key(format!("line-{i}")).w_full().px(12.0).py(6.0).radius(p.r(10.0))
            .cursor(Cursor::Pointer).hover(p.text.alpha(0.05))
            .child(body)
            .on_press(move |s: &mut App| s.seek(at)));
    }
    col().key("lyrics").w_full().grow(1.0).min_h(0.0).clip_rounded(0.0).child(list)
}
