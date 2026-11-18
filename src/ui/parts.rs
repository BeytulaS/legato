//! The pieces pages are made of: artwork, buttons, track rows, cards and sliders.

use std::borrow::Cow;

use rune::tok::TextStyle;
use rune::{Anim, Color, HelpLook, Shadow, Cursor, Drag, El, GrowthSpec, Icon, Link, LinkPaint, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};

use super::icons;
use crate::theme::Palette;
use crate::app::{App, Route, Source};
use crate::model::{Credit, Item, Kind, Track};

pub const H1: TextStyle = TextStyle::new(44.0, 800.0).lh(50.0).tracking(-1.4);
pub const H2: TextStyle = TextStyle::new(19.0, 700.0).lh(24.0).tracking(-0.3);
pub const BODY: TextStyle = TextStyle::new(13.5, 450.0).lh(18.0);
pub const STRONG: TextStyle = TextStyle::new(13.5, 600.0).lh(18.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 450.0).lh(16.0);
/// Labels and figures are set in the monospace face, as the rest of an Omarchy desktop is.
pub const CAPS: TextStyle = TextStyle::new(10.5, 600.0).lh(14.0).tracking(1.4).mono();
pub const FIGURE: TextStyle = TextStyle::new(11.5, 450.0).lh(16.0).mono().features("'tnum' 1");

/// The effects the settings page can turn off, each asked for through the settings so no view
/// draws one the user has switched off.
pub trait Effects {
    /// A drop shadow, as [`El::shadow`].
    fn shade(self, s: &App, y: f32, blur: f32, color: Color) -> Self;
    /// Frosted glass: `clear` over a blur of what lies behind. With glass off, `solid` alone.
    fn frost(self, s: &App, sigma: f32, clear: Color, solid: Color) -> Self;
    /// A fade at the ends of a strip that scrolls sideways, as [`El::scroll_edge_fade`].
    fn edge_fade(self, s: &App, width: f32) -> Self;
}

impl Effects for El {
    fn shade(self, s: &App, y: f32, blur: f32, color: Color) -> El {
        if s.settings.shadows { self.shadow(y, blur, color) } else { self }
    }

    fn frost(self, s: &App, sigma: f32, clear: Color, solid: Color) -> El {
        if s.settings.glass { self.backdrop_blur(sigma).fill(clear) } else { self.fill(solid) }
    }

    fn edge_fade(self, s: &App, width: f32) -> El {
        if s.settings.shadows { self.scroll_edge_fade(width) } else { self }
    }
}

/// A square of artwork, or a quiet placeholder until it arrives.
pub fn art(s: &App, url: &Option<String>, size: f32, radius: f32) -> El {
    let p = &s.pal();
    let tile = col().size(size, size).radius(radius).fill(p.raised);
    match url.as_deref().and_then(|u| s.art.pixels(u)) {
        Some(pixels) => tile.pixels_fit(pixels, SurfaceFit::Fill),
        None => tile.center().child(icon(&icons::NOTE, (size * 0.36).max(12.0)).color(p.faint.alpha(0.6))),
    }
}

/// Three bars that bounce while `playing`, in place of a number or over artwork. They move
/// with the playback position, so they rest when the music does. With motion off they stand
/// still at three heights while it plays.
pub fn equalizer(s: &App, playing: bool, color: Color) -> El {
    let t = s.position as f32 * 4.0;
    let mut bars = row().h(14.0).gap(2.0).items_end();
    for (i, phase) in [0.0f32, 2.1, 4.2].into_iter().enumerate() {
        let level = match playing {
            true if s.settings.motion => 0.35 + 0.65 * ((t * (1.0 + i as f32 * 0.37) + phase).sin() * 0.5 + 0.5),
            true => [0.55, 1.0, 0.75][i],
            false => 0.3,
        };
        bars = bars.child(el().w(3.0).h(14.0 * level).radius(1.5).fill(color));
    }
    bars
}

pub fn icon_button(s: &App, key: &'static str, label: &str, glyph: &'static Icon, size: f32, color: Color) -> El {
    let p = &s.pal();
    col().key(key).label(label.to_string()).help(label).role("button").size(size + 16.0, size + 16.0).center()
        .radius(p.r(8.0)).hover(p.text.alpha(0.08)).cursor(Cursor::Pointer)
        .child(icon(glyph, size).color(color))
}

/// A filled button with a label, for the one main action on a page.
pub fn button(s: &App, key: &'static str, label: &str, glyph: Option<&'static Icon>, primary: bool) -> El {
    let p = &s.pal();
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

/// Whether `source`'s rows can be moved and removed: the open page is a playlist the account owns.
pub fn editable(s: &App, source: Source) -> bool {
    source == Source::Collection && s.collection.ready().is_some_and(|c| c.own.is_some())
}

/// Tooltips in the theme's colours: a raised card like the app's sheets, its edge and corners
/// theirs, with a shortcut's key as a quiet chip after the words.
pub fn tooltip(p: &Palette, shadows: bool) -> HelpLook {
    let shadow = |y: f32, blur: f32, a: f32| Shadow { x: 0.0, y, blur, spread: 0.0, color: Color::BLACK.alpha(a), inset: false };
    let shadows = if shadows { vec![shadow(2.0, 6.0, 0.18), shadow(8.0, 24.0, 0.28)] } else { Vec::new() };
    HelpLook::system(true)
        .fill(p.raised)
        .ink(p.text)
        .ring(1.0, p.text.alpha(0.12))
        .radius(p.r(8.0))
        .padding(10.0, 6.0)
        .font(TextStyle::new(12.5, 500.0).lh(16.0))
        .gap(8.0)
        .delay(0.45)
        .skip_delay(0.6)
        .fade(0.14, 0.1, 0.96)
        .shadows(shadows)
        .keycaps(p.text.alpha(0.08), p.dim, FIGURE, false)
        .keycap_shape(18.0, 5.0, p.r(4.0), 3.0, 8.0)
}

/// A small button in a row that shows while the row is hovered.
fn row_button(s: &App, label: &str, glyph: &'static Icon) -> El {
    let p = &s.pal();
    col().size(HEART, 30.0).center().radius(p.r(8.0)).hover(p.text.alpha(0.08)).cursor(Cursor::Pointer)
        .label(label.to_string()).help(label).role("button").group_opacity(0.0, 1.0)
        .child(icon(glyph, 15.0).color(p.dim))
}

/// One track. Pressing it plays it with the rest of its list; the heart likes it, and the
/// button beside it adds it to a playlist. On a playlist the account owns, a handle drags it
/// to another place and a cross takes it out.
pub fn track_row(s: &App, source: Source, index: usize, track: &Track) -> El {
    let p = &s.pal();
    let current = match source {
        Source::Queue => s.queue.current == Some(index),
        _ => is_current(s, track),
    };
    let compact = source == Source::Queue;
    let ink = if current { p.accent } else { p.text };
    let playing = current && s.playback == crate::app::Playback::Playing;
    // On an album's own page every row has the same cover, so the rows are numbered instead.
    let on_album = source == Source::Collection && s.collection.ready().is_some_and(|c| c.kind == Kind::Album);

    let lead = if on_album {
        let mark = if current { equalizer(s, playing, p.accent) } else { text(format!("{}", index + 1)).font(FIGURE).color(p.faint) };
        row().w(LEAD).h(38.0).center_y().justify_end().child(mark)
    } else if current {
        col().size(LEAD, LEAD)
            .child(art(s, &track.thumb, LEAD, p.r(6.0)).absolute(0.0, 0.0))
            .child(col().absolute(0.0, 0.0).size(LEAD, LEAD).radius(p.r(6.0)).center().fill(Color::BLACK.alpha(0.5))
                .child(equalizer(s, playing, Color::WHITE)))
    } else {
        art(s, &track.thumb, LEAD, p.r(6.0))
    };
    let names = col().grow(3.0).min_w(0.0).gap(1.0)
        .child(text(track.title.clone()).font(STRONG).color(ink).truncate())
        .child(byline(s, track.artist.clone(), &track.artists, SMALL, p.dim));
    let editable = editable(s, source);
    let dragged = editable && s.dragging.is_some_and(|d| d.from == index);
    let mut line = row().w_full().h(52.0).px(10.0).gap(14.0).center_y().radius(p.r(8.0)).cursor(Cursor::Pointer)
        .fill(if dragged { p.raised } else if current { p.accent.alpha(0.09) } else { Color::TRANSPARENT })
        .hover(p.text.alpha(0.05))
        .hover_group();
    if editable {
        line = line.pl(0.0).gap(8.0).child(grip(s, index));
    }
    line = line.child(lead).child(names);
    if !compact {
        if let Some(album) = track.album.as_ref().filter(|_| !on_album) {
            let mut name = text(album.clone()).font(SMALL).color(p.faint).truncate().grow(2.0).min_w(0.0);
            if let Some(id) = &track.album_id {
                name = name.link(link(s, 0..album.len(), format!("album:{id}"), "Open the album"))
                    .on_link(|s: &mut App, to: &str, _: &mut Tx| follow(s, to));
            }
            line = line.child(name);
        }
        let id = track.id.clone();
        let liked = track.liked;
        let heart = if liked { icon(&icons::HEART_FULL, 15.0).color(p.accent) } else { icon(&icons::HEART, 15.0).color(p.faint.alpha(0.5)) };
        if s.signed_in {
            let add = track.clone();
            line = line.child(row_button(s, "Add to playlist", &icons::ADD_TO).key(format!("add-{index}"))
                .on_press(move |s: &mut App| s.add_to(add.clone())));
        }
        line = line.child(col().size(HEART, 30.0).center().radius(p.r(8.0)).hover(p.text.alpha(0.08))
            .label(if liked { "Unlike" } else { "Like" }.to_string()).help(if liked { "Remove from liked songs" } else { "Add to liked songs" }).role("button")
            .child(heart)
            .on_press(move |s: &mut App| s.like(id.clone(), !liked)));
        if editable {
            line = line.child(row_button(s, "Remove from playlist", &icons::REMOVE).key(format!("remove-{index}"))
                .on_press(move |s: &mut App| s.remove_entry(index)));
        }
    }
    line = line.child(text(track.duration.clone()).font(FIGURE).color(p.faint).w(TIME).align(rune::Align::End));
    // The row's padding sits inside it, as virtual lists need.
    let mut slot = col().w_full().py(1.0).child(line.on_press(move |s: &mut App| s.play_from(source, index)));
    if editable {
        slot = slot.offset(0.0, s.drag_shift(index, PITCH));
        if dragged {
            // It follows the pointer exactly; on the drop it springs into its new place.
            slot = slot.raise().offset_motion(Anim::INSTANT).shade(s, 10.0, 28.0, Color::BLACK.alpha(0.3));
        }
    }
    slot
}

/// A line naming artists, such as "Justice & Tame Impala" or "Tame Impala · 2015", each of
/// `credits` in it a link to their page, except on that artist's own page.
pub fn byline(s: &App, line: String, credits: &[Credit], font: TextStyle, color: Color) -> El {
    let here = match &s.route {
        Route::Artist(id) => Some(id.as_str()),
        _ => None,
    };
    let mut el = text(line.clone()).font(font).color(color).truncate();
    for artist in credits.iter().filter(|a| Some(a.id.as_str()) != here) {
        if let Some(at) = crate::model::name_at(&line, &artist.name) {
            el = el.link(link(s, at..at + artist.name.len(), format!("artist:{}", artist.id), "Open the artist"));
        }
    }
    el.on_link(|s: &mut App, to: &str, _: &mut Tx| follow(s, to))
}

/// A name that opens its page, lighting and underlining under the pointer.
fn link(s: &App, range: std::ops::Range<usize>, to: String, help: &str) -> Link {
    let p = &s.pal();
    Link::new(range, to).help(help).hover(LinkPaint::new().color(p.text).underline(p.text.alpha(0.5)))
}

/// Opens the page a [`link`] names: "artist:ID" or "album:ID".
fn follow(s: &mut App, to: &str) {
    match to.split_once(':') {
        Some(("artist", id)) => s.go(Route::Artist(id.to_string())),
        Some(("album", id)) => s.go(Route::Collection(Kind::Album, id.to_string())),
        _ => {}
    }
}

/// The handle a playlist's row is dragged by to a new place.
fn grip(s: &App, index: usize) -> El {
    let p = &s.pal();
    col().key(format!("grip-{index}")).w(GRIP).h(52.0).center().cursor(Cursor::Grab).label("Move".to_string()).help("Drag to move")
        .group_opacity(0.35, 1.0)
        .child(icon(&icons::GRIP, 15.0).color(p.dim))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            // The rows it passes spring aside; it follows the pointer exactly.
            tx.animated();
            s.drag_row(index, d.phase, d.dy, PITCH, d.cancelled());
        })
}

/// Column widths shared by the rows and the header over them.
pub const LEAD: f32 = 40.0;
pub const HEART: f32 = 30.0;
pub const TIME: f32 = 40.0;
pub const GRIP: f32 = 22.0;
/// Rows of a track list, from the top of one to the top of the next.
const PITCH: f32 = 54.0;

/// A scrolling list of `source`'s tracks, building only the rows on screen. `header` scrolls
/// away with the first rows.
pub fn track_list(s: &App, source: Source, key: String, header: Option<fn(&App) -> El>) -> El {
    let lead = header.is_some() as usize;
    let count = s.tracks(source).len() + lead;
    let rows = col().key(format!("{key}-rows")).w_full().px(if source == Source::Queue { 10.0 } else { 22.0 }).pb(16.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            PITCH,
            move |s: &App, i| -> Cow<'_, str> {
                // A playlist's own entry ids stay with their songs when one is moved, so the
                // rows a drop shifts slide into place instead of being built again.
                let own = s.collection.ready().and_then(|c| c.own.as_ref()).filter(|_| source == Source::Collection);
                match (s.tracks(source).get(i.wrapping_sub(lead)), own.and_then(|o| o.get(i.wrapping_sub(lead)))) {
                    (Some(_), Some(entry)) if i >= lead => entry.as_str().into(),
                    (Some(track), _) if i >= lead => format!("{i}-{}", track.id).into(),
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
    let p = &s.pal();
    let round = if item.kind == Kind::Artist { CARD / 2.0 } else { p.r(8.0) };
    let open = item.clone();
    // Liked songs has no cover of its own, so it gets one in the theme's accent.
    let cover = if item.id == crate::model::LIKED && item.thumb.is_none() {
        col().size(CARD, CARD).radius(round).center().fill(p.accent)
            .linear_gradient(std::f32::consts::PI * 0.75, [(0.0, Color::WHITE.alpha(0.18)), (1.0, Color::BLACK.alpha(0.35))])
            .child(icon(&icons::HEART_FULL, 48.0).color(p.on_accent))
    } else {
        art(s, &item.thumb, CARD, round)
    };
    card_frame(s, key, cover, &item.title, text(item.subtitle.clone()).font(SMALL).color(s.pal().dim).truncate()).on_press(move |s: &mut App| s.open(&open))
}

/// A cover with two lines under it, for a card to give a press to.
pub fn card_frame(s: &App, key: String, cover: El, title: &str, subtitle: El) -> El {
    let p = &s.pal();
    col().key(key).w(CARD + 16.0).padding(8.0).gap(10.0).radius(p.r(12.0)).hover(p.text.alpha(0.05)).cursor(Cursor::Pointer)
        .press_scale(0.98)
        .child(cover.shade(s, 10.0, 28.0, Color::BLACK.alpha(0.28)))
        .child(col().gap(2.0)
            .child(text(title.to_string()).font(STRONG).color(p.text).truncate())
            .child(subtitle))
}

/// A section's title.
pub fn heading(s: &App, title: &str) -> El {
    text(title.to_string()).font(H2).color(s.pal().text).px(8.0)
}

pub fn shelf(s: &App, title: &str, key: &str, items: &[Item]) -> El {
    let mut grid = row().flex_wrap().gap(4.0);
    for (i, item) in items.iter().enumerate() {
        grid = grid.child(card(s, format!("{key}-{i}"), item));
    }
    col().w_full().gap(10.0)
        .child(heading(s, title))
        .child(grid)
}

/// A thin bar that fills to `fraction` and reports where it is pressed or dragged, 0 to 1.
pub fn slider(s: &App, key: &'static str, label: &str, fraction: f64, on_change: fn(&mut App, f64, rune::Phase)) -> El {
    let p = &s.pal();
    let fraction = fraction.clamp(0.0, 1.0) as f32;
    let knob = el().size(12.0, 12.0).radius(6.0).fill(p.text).ml(-6.0).shade(s, 1.0, 4.0, Color::BLACK.alpha(0.4));
    row().key(key).role("slider").label(label.to_string()).h(18.0).center_y().cursor(Cursor::Pointer)
        .on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| {
            if d.w > 0.0 {
                on_change(s, (d.x / d.w).clamp(0.0, 1.0) as f64, d.phase);
            }
        })
        .child(row().w_full().h(4.0).radius(2.0).center_y().fill(p.text.alpha(0.12))
            .child(el().key("fill").w_frac(fraction).h(4.0).radius(2.0).fill(p.accent))
            .child(knob))
}

pub fn message(s: &App, title: &str, detail: &str) -> El {
    let p = &s.pal();
    col().w_full().grow(1.0).center().gap(6.0).padding(40.0).pt(40.0 + super::pages::TOP)
        .child(icon(&icons::NOTE, 28.0).color(p.accent.alpha(0.7)).mb(8.0))
        .child(text(title.to_string()).font(H2).color(p.dim))
        .child(text(detail.to_string()).font(BODY).color(p.faint).wrap().max_w(480.0))
}
