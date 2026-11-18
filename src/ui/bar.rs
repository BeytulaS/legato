//! The now-playing bar: what is playing, the transport, the seek bar and the volume.

use rune::{Color, Cursor, El, Phase, SurfaceFit, col, el, icon, row, text};

use super::icons;
use super::parts::{Effects, FIGURE, SMALL, STRONG, art, byline, icon_button, slider};
use crate::app::{App, Playback};
use crate::model::clock;
use crate::queue::Repeat;

pub fn view(s: &App) -> El {
    let mut inner = row().w_full().h_full().gap(16.0).center_y();
    if s.show_now {
        // Under the now-playing view it keeps to the view's column, so its ends line up with the
        // cover and the words instead of reaching the window's edges.
        inner = inner.max_w(super::now::WIDEST);
    }
    row().key("bar").w_full().h(88.0).px(16.0).justify_center()
        .child(inner.child(now_playing(s)).child(transport(s)).child(extras(s)))
}

fn now_playing(s: &App) -> El {
    let p = &s.pal();
    let side = row().key("now-playing").w_frac(0.28).min_w(200.0).gap(12.0).center_y();
    let Some(track) = s.queue.current() else {
        return side.child(text("Nothing playing").font(SMALL).color(p.faint));
    };
    let liked = track.liked;
    let (glyph, ink) = if liked { (&icons::HEART_FULL, p.accent) } else { (&icons::HEART, p.dim) };
    // The cover's colours spill softly around it, as the open page's do.
    let mut cover = col().size(56.0, 56.0);
    if let Some(pixels) = track.thumb.as_deref().and_then(|u| s.art.pixels(u)).filter(|_| s.settings.wash) {
        cover = cover.child(el().absolute(-14.0, -14.0).size(84.0, 84.0).pixels_fit(pixels, SurfaceFit::Fill).blur(18.0).opacity(0.45));
    }
    cover = cover.child(art(s, &track.thumb, 56.0, p.r(8.0)).absolute(0.0, 0.0));
    // The cover and title open the now-playing view.
    let opener = row().key("open-now").role("button").label("Now playing and lyrics").grow(1.0).min_w(0.0).gap(12.0).center_y()
        .cursor(Cursor::Pointer)
        .child(cover)
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(track.title.clone()).key("now-title").font(STRONG).color(p.text).truncate())
            .child(byline(s, track.artist.clone(), &track.artists, SMALL, p.dim).key("now-artist")))
        .on_press(|s: &mut App| s.toggle_now());
    let mut side = side.child(opener);
    if s.signed_in {
        side = side.child(icon_button(s, "add-current", "Add to playlist", &icons::ADD_TO, 16.0, p.dim).help_keys(["A"]).help_above()
            .on_press(|s: &mut App| s.add_current()));
    }
    side.child(icon_button(s, "like", if liked { "Unlike" } else { "Like" }, glyph, 16.0, ink).help_keys(["L"]).help_above()
            .on_press(|s: &mut App| s.toggle_like()))
}

fn transport(s: &App) -> El {
    let p = &s.pal();
    let active = s.queue.current().is_some();
    let ink = if active { p.text } else { p.faint };
    let (repeat_glyph, repeat_ink, repeat_help) = match s.queue.repeat {
        Repeat::Off => (&icons::REPEAT, p.dim, "Repeat: off"),
        Repeat::All => (&icons::REPEAT, p.accent, "Repeat: all"),
        Repeat::One => (&icons::REPEAT_ONE, p.accent, "Repeat: this song"),
    };
    let playing = matches!(s.playback, Playback::Playing | Playback::Loading);
    let play = col().key("play").role("button").label(if playing { "Pause" } else { "Play" }.to_string())
        .help(if playing { "Pause" } else { "Play" }).help_keys(["Space"]).help_above()
        .size(40.0, 40.0).radius(20.0).center().cursor(Cursor::Pointer).press_scale(0.92)
        .fill(if active { p.accent } else { p.text.alpha(0.12) })
        .shade(s, 4.0, 18.0, if active { p.accent.alpha(0.35) } else { Color::TRANSPARENT })
        .opacity(if s.playback == Playback::Loading { 0.6 } else { 1.0 })
        .child(icon(if playing { &icons::PAUSE } else { &icons::PLAY }, 16.0).color(if active { p.on_accent } else { p.faint }))
        .on_press(|s: &mut App| s.toggle_pause());
    let buttons = row().gap(10.0).center_y()
        .child(icon_button(s, "shuffle", "Shuffle the queue", &icons::SHUFFLE, 16.0, p.dim).help_keys(["S"]).help_above()
            .on_press(|s: &mut App| s.queue.shuffle_upcoming()))
        .child(icon_button(s, "previous", "Previous", &icons::PREVIOUS, 17.0, ink).help_keys(["P"]).help_above().on_press(|s: &mut App| s.previous()))
        .child(play)
        .child(icon_button(s, "next", "Next", &icons::NEXT, 17.0, ink).help_keys(["N"]).help_above().on_press(|s: &mut App| s.next()))
        .child(icon_button(s, "repeat", repeat_help, repeat_glyph, 16.0, repeat_ink).help_keys(["R"]).help_above()
            .on_press(|s: &mut App| s.queue.cycle_repeat()));

    let fraction = s.scrub.unwrap_or(if s.duration > 0.0 { s.position / s.duration } else { 0.0 });
    let shown = s.scrub.map_or(s.position, |f| f * s.duration);
    let seek = row().w_full().gap(10.0).center_y()
        .child(text(clock(shown)).key("elapsed").font(FIGURE).color(p.faint).w(40.0).align(rune::Align::End))
        .child(slider(s, "seek", "Seek", fraction, |s, f, phase| match phase {
            Phase::Up => {
                s.scrub = None;
                s.seek(f * s.duration);
            }
            _ => s.scrub = Some(f),
        }).grow(1.0))
        .child(text(clock(s.duration)).key("length").font(FIGURE).color(p.faint).w(40.0));
    // The column is capped, so a growing row around it keeps the right-hand controls at the edge.
    row().grow(1.0).min_w(0.0).justify_center()
        .child(col().key("transport").grow(1.0).min_w(0.0).max_w(640.0).gap(4.0).items_center().child(buttons).child(seek))
}

fn extras(s: &App) -> El {
    let p = &s.pal();
    row().key("extras").w_frac(0.28).min_w(200.0).gap(4.0).center_y().justify_end()
        .child(icon_button(s, "lyrics-button", "Now playing and lyrics", &icons::LYRICS, 16.0, if s.show_now { p.accent } else { p.dim }).help_keys(["F"]).help_above()
            .on_press(|s: &mut App| s.toggle_now()))
        .child(icon_button(s, "radio", "Start radio from this song", &icons::RADIO, 16.0, p.dim).help_above()
            .on_press(|s: &mut App| s.start_radio()))
        .child(icon_button(s, "queue-button", "Queue", &icons::QUEUE, 16.0, if s.show_queue { p.accent } else { p.dim }).help_keys(["Q"]).help_above()
            .on_press(|s: &mut App| s.show_queue = !s.show_queue))
        .child(icon(&icons::VOLUME, 16.0).color(p.dim).ml(6.0))
        .child(slider(s, "volume", "Volume", s.volume / 100.0, |s, f, phase| {
            s.set_volume(f * 100.0);
            if phase == Phase::Up {
                crate::settings::save_volume(s.volume);
            }
        }).w(96.0).ml(6.0))
}
