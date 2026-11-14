//! The pieces pages are made of: artwork, buttons, track rows, cards and sliders.

use std::borrow::Cow;

use rune::tok::TextStyle;
use rune::{Color, Cursor, Drag, El, GrowthSpec, Icon, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};

use super::icons;
use crate::app::{App, Source};
use crate::model::{Item, Kind, Track};

pub const H1: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.4);
pub const H2: TextStyle = TextStyle::new(17.0, 650.0).lh(22.0);
pub const BODY: TextStyle = TextStyle::new(13.5, 450.0).lh(18.0);
pub const STRONG: TextStyle = TextStyle::new(13.5, 600.0).lh(18.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 450.0).lh(16.0);
pub const CAPS: TextStyle = TextStyle::new(10.5, 650.0).lh(14.0).tracking(0.8);

/// A square of artwork, or a quiet placeholder until it arrives.
pub fn art(s: &App, url: &Option<String>, size: f32, radius: f32) -> El {
    let p = &s.pal;
    let tile = col().size(size, size).radius(radius).fill(p.raised);
    match url.as_deref().and_then(|u| s.art.pixels(u)) {
        Some(pixels) => tile.pixels_fit(pixels, SurfaceFit::Fill),
        None => tile.center().child(icon(&icons::NOTE, (size * 0.36).max(12.0)).color(p.faint.alpha(0.6))),
    }
}

pub fn icon_button(s: &App, key: &'static str, label: &str, glyph: &'static Icon, size: f32, color: Color) -> El {
    let p = &s.pal;
    col().key(key).label(label.to_string()).role("button").size(size + 16.0, size + 16.0).center()
        .radius(p.r(8.0)).hover(p.text.alpha(0.08)).cursor(Cursor::Pointer)
        .child(icon(glyph, size).color(color))
}

/// A filled button with a label, for the one main action on a page.
pub fn button(s: &App, key: &'static str, label: &str, glyph: Option<&'static Icon>, primary: bool) -> El {
    let p = &s.pal;
    let (fill, ink) = if primary { (p.accent, p.on_accent) } else { (p.text.alpha(0.09), p.text) };
    let mut b = row().key(key).role("button").h(36.0).px(16.0).gap(8.0).center_y().radius(p.r(18.0)).fill(fill)
        .cursor(Cursor::Pointer).press_scale(0.97);
    if let Some(glyph) = glyph {
        b = b.child(icon(glyph, 15.0).color(ink));
    }
    b.child(text(label.to_string()).font(STRONG).color(ink))
}

pub fn is_current(s: &App, track: &Track) -> bool {
    s.queue.current().is_some_and(|c| c.id == track.id)
}

/// One track. Pressing it plays it with the rest of its list; the heart likes it.
pub fn track_row(s: &App, source: Source, index: usize, track: &Track) -> El {
    let p = &s.pal;
    let current = match source {
        Source::Queue => s.queue.current == Some(index),
        _ => is_current(s, track),
    };
    let compact = source == Source::Queue;
    let ink = if current { p.accent } else { p.text };

    let names = col().grow(3.0).min_w(0.0).gap(1.0)
        .child(text(track.title.clone()).font(STRONG).color(ink).truncate())
        .child(text(track.artist.clone()).font(SMALL).color(p.dim).truncate());
    let mut line = row().w_full().h(52.0).px(10.0).gap(12.0).center_y().radius(p.r(8.0)).cursor(Cursor::Pointer)
        .fill(if current { p.accent.alpha(0.10) } else { Color::TRANSPARENT })
        .hover(p.text.alpha(0.06))
        .child(art(s, &track.thumb, 38.0, p.r(5.0)))
        .child(names);
    // On an album's own page every row would name the same album.
    let on_album = source == Source::Collection && s.collection.ready().is_some_and(|c| c.kind == Kind::Album);
    if !compact {
        if let Some(album) = track.album.as_ref().filter(|_| !on_album) {
            line = line.child(text(album.clone()).font(SMALL).color(p.faint).truncate().grow(2.0).min_w(0.0));
        }
        let id = track.id.clone();
        let liked = track.liked;
        let heart = if liked { icon(&icons::HEART_FULL, 15.0).color(p.accent) } else { icon(&icons::HEART, 15.0).color(p.faint.alpha(0.5)) };
        line = line.child(col().size(30.0, 30.0).center().radius(p.r(8.0)).hover(p.text.alpha(0.08))
            .label(if liked { "Unlike" } else { "Like" }.to_string()).role("button")
            .child(heart)
            .on_press(move |s: &mut App| s.like(id.clone(), !liked)));
    }
    line = line.child(text(track.duration.clone()).font(SMALL).color(p.faint).w(40.0).align(rune::Align::End));
    // The row's padding sits inside it, as virtual lists need.
    col().w_full().py(1.0).child(line.on_press(move |s: &mut App| s.play_from(source, index)))
}

/// A scrolling list of `source`'s tracks, building only the rows on screen. `header` scrolls
/// away with the first rows.
pub fn track_list(s: &App, source: Source, key: String, header: Option<fn(&App) -> El>) -> El {
    let lead = header.is_some() as usize;
    let count = s.tracks(source).len() + lead;
    let rows = col().key(format!("{key}-rows")).w_full().px(if source == Source::Queue { 10.0 } else { 22.0 }).pb(16.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            54.0,
            move |s: &App, i| -> Cow<'_, str> {
                match s.tracks(source).get(i.wrapping_sub(lead)) {
                    Some(track) if i >= lead => format!("{i}-{}", track.id).into(),
                    _ => "header".into(),
                }
            },
            move |s: &App, i| match (header, s.tracks(source).get(i.wrapping_sub(lead))) {
                (Some(header), _) if i < lead => header(s),
                (_, Some(track)) => track_row(s, source, i - lead, track),
                _ => el(),
            },
        )
        .on_visible_rows(move |s: &mut App, rows| {
            s.want_rows(source, rows.start.saturating_sub(lead)..rows.end.saturating_sub(lead));
            false
        });
    col().key(key).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows)
}

pub const CARD: f32 = 164.0;

/// An album, playlist or artist as a tile that opens its page.
pub fn card(s: &App, key: String, item: &Item) -> El {
    let p = &s.pal;
    let round = if item.kind == Kind::Artist { CARD / 2.0 } else { p.r(8.0) };
    let open = item.clone();
    col().key(key).w(CARD + 16.0).padding(8.0).gap(8.0).radius(p.r(10.0)).hover(p.text.alpha(0.06)).cursor(Cursor::Pointer)
        .child(art(s, &item.thumb, CARD, round))
        .child(col().gap(2.0)
            .child(text(item.title.clone()).font(STRONG).color(p.text).truncate())
            .child(text(item.subtitle.clone()).font(SMALL).color(p.dim).truncate()))
        .on_press(move |s: &mut App| s.open(&open))
}

pub fn shelf(s: &App, title: &str, key: &str, items: &[Item]) -> El {
    let p = &s.pal;
    let mut grid = row().flex_wrap().gap(4.0);
    for (i, item) in items.iter().enumerate() {
        grid = grid.child(card(s, format!("{key}-{i}"), item));
    }
    col().w_full().gap(8.0)
        .child(text(title.to_string()).font(H2).color(p.text).px(8.0))
        .child(grid)
}

/// A thin bar that fills to `fraction` and reports where it is pressed or dragged, 0 to 1.
pub fn slider(s: &App, key: &'static str, label: &str, fraction: f64, on_change: fn(&mut App, f64, rune::Phase)) -> El {
    let p = &s.pal;
    let fraction = fraction.clamp(0.0, 1.0) as f32;
    row().key(key).role("slider").label(label.to_string()).h(18.0).center_y().cursor(Cursor::Pointer)
        .on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| {
            if d.w > 0.0 {
                on_change(s, (d.x / d.w).clamp(0.0, 1.0) as f64, d.phase);
            }
        })
        .child(row().w_full().h(4.0).radius(2.0).fill(p.text.alpha(0.14))
            .child(el().key("fill").w_frac(fraction).h(4.0).radius(2.0).fill(p.accent)))
}

pub fn message(s: &App, title: &str, detail: &str) -> El {
    let p = &s.pal;
    col().w_full().grow(1.0).center().gap(6.0).padding(40.0)
        .child(text(title.to_string()).font(H2).color(p.dim))
        .child(text(detail.to_string()).font(BODY).color(p.faint))
}
