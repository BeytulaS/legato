//! Zen: the cover, what is playing, and a soft wave that moves with the sound, over the cover's
//! colours. Nothing else, until Z or Esc brings the window back.

use rune::{Cx, El, Shape, SurfaceFit, canvas, col, el, icon, row, text};

use super::icons;
use super::now::TITLE;
use super::parts::{BODY, Effects, icon_button};
use crate::app::App;
use crate::player::BANDS;

/// The wave's height, and the points along each of its strands.
const WAVE_H: f32 = 64.0;
const POINTS: usize = 120;

/// One strand of the wave: a line that swings with some of the bands.
struct Strand {
    /// The bands it follows, lowest first.
    bands: std::ops::Range<usize>,
    /// Swings across the width, and how fast they travel along it, in radians a second.
    waves: f32,
    speed: f32,
    width: f32,
    strength: f32,
}

/// Back to front: the treble quick and faint, the bass slow and bold.
const STRANDS: [Strand; 3] = [
    Strand { bands: 5..8, waves: 4.5, speed: 2.3, width: 1.5, strength: 0.28 },
    Strand { bands: 2..5, waves: 3.0, speed: -1.6, width: 1.5, strength: 0.5 },
    Strand { bands: 0..2, waves: 1.75, speed: 1.1, width: 2.0, strength: 0.95 },
];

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
    // The cover takes what room the window has once the words and the wave are under it.
    let [w, h] = cx.layout_size("zen").unwrap_or([1180.0, 760.0]);
    let side = (h - 300.0).min(w * 0.5).clamp(160.0, 520.0);
    // With the wave turned off nothing is measured, and the cover keeps still.
    let swell = if s.settings.bars { s.meter.swell } else { 0.0 };
    // A long title gets more width than the cover before it is cut: it stays still, and whole
    // more often than not.
    let words = (side * 1.6).min(w - 64.0).max(side.min(360.0));
    let mut middle = col().w_full().grow(1.0).min_h(0.0).center().gap(28.0)
        .child(cover(s, track, side, swell))
        .child(col().w(words).gap(6.0).items_center()
            .child(text(track.title.clone()).key("zen-title").font(TITLE).color(p.text).wrap().max_lines(2).align(rune::Align::Center))
            .child(text(track.artist.clone()).font(BODY).color(p.dim).truncate()));
    if s.settings.bars {
        middle = middle.child(wave(s, side.max(360.0).min(w - 64.0)));
    }
    page.child(middle)
}

/// The cover, its glow and size swelling a little with the bass.
fn cover(s: &App, track: &crate::model::Track, side: f32, swell: f32) -> El {
    let p = &s.pal();
    let large = track.thumb.as_deref().map(crate::api::large);
    let pixels = large.as_deref().and_then(|u| s.art.pixels(u)).or_else(|| track.thumb.as_deref().and_then(|u| s.art.pixels(u)));
    // It swells past the edges of a box that keeps its place, rather than by `scale`: Rune
    // redraws a scale that keeps changing at the display's full rate, where this follows the
    // meter's own frames. Each step lands as it is; the meter does the easing.
    let grow = side * 0.007 * swell;
    let tile = col().key("zen-cover").pin(Some(-grow), Some(-grow), Some(-grow), Some(-grow)).radius(p.r(16.0)).fill(p.raised)
        .shade(s, 28.0, 90.0 + 30.0 * swell, p.accent.alpha(0.12 + 0.22 * swell));
    let tile = match pixels {
        Some(pixels) => tile.pixels_fit(pixels, SurfaceFit::Fill),
        None => tile.center().child(icon(&icons::NOTE, 64.0).color(p.faint.alpha(0.6))),
    };
    el().size(side, side).instant_changes().child(tile)
}

/// The wave: three strands held at both ends, each swinging as far as its bands are loud, and
/// travelling slowly so they cross and part. At rest they lie together as one line.
fn wave(s: &App, width: f32) -> El {
    let mut strands = el().key("zen-wave").size(width, WAVE_H);
    for strand in &STRANDS {
        let points: Vec<[f32; 2]> = (0..POINTS).map(|i| {
            let x = i as f32 / (POINTS - 1) as f32;
            [x * width, WAVE_H / 2.0 + offset(strand, &s.meter.shown, x * 2.0 - 1.0, s.meter.drift)]
        }).collect();
        // Faded as a whole: a see-through line would show a bead at each of its joints.
        let line = Shape::new().stroke(points, strand.width, s.pal().text);
        strands = strands.child(canvas(line).absolute(0.0, 0.0).size(width, WAVE_H).opacity(strand.strength));
    }
    strands
}

/// How far a strand is from the middle line at `x`, from -1 at its left end to 1 at its right,
/// `drift` seconds in.
fn offset(strand: &Strand, bands: &[f32; BANDS], x: f32, drift: f32) -> f32 {
    let heard = &bands[strand.bands.clone()];
    let level = heard.iter().sum::<f32>() / heard.len() as f32;
    // Held at the ends, and fullest in the middle.
    let hold = (1.0 - x * x).powi(2);
    let swing = (std::f32::consts::PI * strand.waves * x + strand.speed * drift).sin();
    (WAVE_H / 2.0 - 2.0) * level * hold * swing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strand_swings_with_its_own_bands_and_is_held_at_the_ends() {
        let bass = &STRANDS[2];
        let reach = |bands: &[f32; BANDS]| (0..=200).map(|i| offset(bass, bands, i as f32 / 100.0 - 1.0, 0.7).abs()).fold(0.0, f32::max);
        let mut bands = [0.0; BANDS];
        assert_eq!(reach(&bands), 0.0, "a flat line at rest");
        bands[7] = 1.0;
        assert_eq!(reach(&bands), 0.0, "the treble is another strand's");
        bands[0] = 1.0;
        bands[1] = 1.0;
        assert!(reach(&bands) > WAVE_H * 0.3 && reach(&bands) <= WAVE_H / 2.0, "{}", reach(&bands));
        assert_eq!(offset(bass, &bands, -1.0, 0.7), 0.0);
        assert_eq!(offset(bass, &bands, 1.0, 0.7), 0.0);
    }
}
