//! Zen: the cover, what is playing, and slim bars that move with the sound, over the cover's
//! colours. Nothing else, until Z or Esc brings the window back.

use rune::{Cx, El, SurfaceFit, col, el, icon, row, text};

use super::icons;
use super::now::TITLE;
use super::parts::{BODY, Effects, icon_button};
use crate::app::App;
use crate::player::BANDS;

/// Bars either side of the middle. The lowest band sits in the middle and the highest at the
/// ends, so the shape stays even as it moves.
const BARS: usize = 20;
const BAR: f32 = 4.0;
const BAR_GAP: f32 = 5.0;
const BARS_H: f32 = 72.0;

pub fn view(s: &App, cx: &Cx<App>) -> El {
    let p = &s.pal();
    // Under the macOS window buttons, the close button sits lower to clear them.
    let top = if cx.titlebar_inset() > 0.0 { 24.0 } else { 16.0 };
    let page = col().key("zen").w_full().grow(1.0).min_h(0.0).px(32.0).pt(top).pb(32.0);
    let close = icon_button(s, "zen-close", "Leave zen", &icons::DOWN, 22.0, p.faint).help_keys(["Z"]).on_press(|s: &mut App| s.set_zen(false));
    let page = page.child(row().w_full().child(close.ml(-8.0).opacity(0.6)));
    let Some(track) = s.queue.current() else {
        return page.child(col().w_full().grow(1.0).center().child(text("Nothing playing").font(TITLE).color(p.faint)));
    };
    // The cover takes what room the window has once the words and bars are under it.
    let [w, h] = cx.layout_size("zen").unwrap_or([1180.0, 760.0]);
    let side = (h - 300.0).min(w * 0.5).clamp(160.0, 520.0);
    // With the bars turned off nothing is measured, and the cover keeps still.
    let bass = if s.settings.bars { (s.meter.shown[0] + s.meter.shown[1]) / 2.0 } else { 0.0 };
    let mut middle = col().w_full().grow(1.0).min_h(0.0).center().gap(28.0)
        .child(cover(s, track, side, bass))
        .child(col().w(side.max(360.0)).gap(6.0).items_center()
            .child(text(track.title.clone()).key("zen-title").font(TITLE).color(p.text).wrap().max_lines(2).align(rune::Align::Center))
            .child(text(track.artist.clone()).font(BODY).color(p.dim).truncate()));
    if s.settings.bars {
        middle = middle.child(bars(s));
    }
    page.child(middle)
}

/// The cover, its glow and size swelling a little with the bass.
fn cover(s: &App, track: &crate::model::Track, side: f32, bass: f32) -> El {
    let p = &s.pal();
    let large = track.thumb.as_deref().map(crate::api::large);
    let pixels = large.as_deref().and_then(|u| s.art.pixels(u)).or_else(|| track.thumb.as_deref().and_then(|u| s.art.pixels(u)));
    let tile = col().key("zen-cover").size(side, side).radius(p.r(16.0)).fill(p.raised)
        .scale(1.0 + 0.018 * bass)
        .shade(s, 28.0, 90.0 + 40.0 * bass, p.accent.alpha(0.12 + 0.3 * bass));
    match pixels {
        Some(pixels) => tile.pixels_fit(pixels, SurfaceFit::Fill),
        None => tile.center().child(icon(&icons::NOTE, 64.0).color(p.faint.alpha(0.6))),
    }
}

/// The bars, mirrored about the middle.
fn bars(s: &App) -> El {
    let p = &s.pal();
    let heights: Vec<f32> = (0..BARS).map(|i| along(&s.meter.shown, i as f32 / (BARS - 1) as f32)).collect();
    let mut strip = row().key("zen-bars").h(BARS_H).gap(BAR_GAP).center_y();
    for &v in heights.iter().rev().chain(heights.iter()) {
        let h = 4.0 + (BARS_H - 4.0) * v;
        strip = strip.child(el().size(BAR, h).radius(BAR / 2.0).fill(p.accent.alpha(0.3 + 0.7 * v)));
    }
    strip
}

/// The level at `x` from the lowest band (0) to the highest (1), eased between the bands so
/// neighbouring bars flow into each other, and tapering at the ends.
fn along(bands: &[f32; BANDS], x: f32) -> f32 {
    let at = x * (BANDS - 1) as f32;
    let i = (at.floor() as usize).min(BANDS - 2);
    let t = at - i as f32;
    let t = t * t * (3.0 - 2.0 * t);
    let v = bands[i] + (bands[i + 1] - bands[i]) * t;
    v * (1.0 - 0.35 * x * x)
}

