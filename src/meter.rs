//! What the zen view moves to: the loudness of each band as mpv measures it, held back until the
//! sound is heard and eased so the wave rises with a beat and settles after it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::player::BANDS;

/// mpv measures the sound as it fills its output buffer, about this long before it is heard.
const LAG: Duration = Duration::from_millis(200);
/// The quietest a band shows and the loudest it is expected to be, in dB: below the first a
/// band is at rest. A loud master goes past the second, so levels are read up to [`OVER`] times
/// that range and then scaled down by the loudest heard lately, rather than pinned at full.
const FLOOR: f32 = -40.0;
const CEILING: f32 = -9.0;
const OVER: f32 = 2.0;
/// How much of that scale is given back each second once the music is quieter.
const EASE_OFF: f32 = 0.05;
/// Added to each band before that, in dB. Music carries far more bass than treble: on a typical
/// pop master the 60 Hz band sits around -20 dB and the 8 kHz one near -40, so without this the
/// middle stays full and the ends barely stir. Measured from a real track's medians.
const TILT: [f32; BANDS] = [0.0, -3.0, 4.0, 10.0, 15.0, 17.0, 17.0, 18.0];
/// The seconds a band takes to cover most of the way to a louder level, and to a quieter one.
const RISE: f32 = 0.06;
const FALL: f32 = 0.3;
/// The same for the swell the cover breathes with. It is much slower than the bands and eased
/// twice: readings come some thirty times a second, and a cover that followed each one trembled.
const SWELL_RISE: f32 = 0.16;
const SWELL_FALL: f32 = 0.7;
const SWELL_EASE: f32 = 0.1;

#[derive(Default)]
pub struct Meter {
    /// Each band from 0 (at rest) to 1 (full).
    pub shown: [f32; BANDS],
    /// The bass, slowly: 0 at rest to 1.
    pub swell: f32,
    /// Seconds the meter has run, for motion that drifts whatever the sound does.
    pub drift: f32,
    /// Measurements waiting for their sound to be heard, oldest first.
    heard: VecDeque<(Instant, [f32; BANDS])>,
    target: [f32; BANDS],
    /// The loudest band lately, where over 1: what the levels are scaled down by.
    loudest: f32,
    /// The swell before its second easing.
    bass: f32,
    last: Option<Instant>,
}

impl Meter {
    pub fn hear(&mut self, levels: [f32; BANDS], at: Instant) {
        self.heard.push_back((at, levels));
        // Should frames stop, keep only about a second.
        while self.heard.len() > 60 {
            self.heard.pop_front();
        }
    }

    /// Moves the meter on to `now`. With `quiet` it falls to rest. True while it still moves.
    pub fn step(&mut self, now: Instant, quiet: bool) -> bool {
        let dt = self.last.map_or(1.0 / 60.0, |l| now.saturating_duration_since(l).as_secs_f32().min(0.1));
        self.last = Some(now);
        self.drift += dt;
        self.loudest = (self.loudest - EASE_OFF * dt).max(1.0);
        while let Some(&(at, levels)) = self.heard.front() {
            if at + LAG > now {
                break;
            }
            let raw: [f32; BANDS] = std::array::from_fn(|i| level(levels[i] + TILT[i]));
            self.loudest = raw.iter().fold(self.loudest, |a, &b| a.max(b));
            // Eased so quiet passages still stir it.
            self.target = raw.map(|v| (v / self.loudest).powf(1.3));
            self.heard.pop_front();
        }
        if quiet {
            self.target = [0.0; BANDS];
            self.heard.clear();
        }
        for (shown, &target) in self.shown.iter_mut().zip(&self.target) {
            follow(shown, target, RISE, FALL, dt);
        }
        follow(&mut self.bass, (self.target[0] + self.target[1]) / 2.0, SWELL_RISE, SWELL_FALL, dt);
        follow(&mut self.swell, self.bass, SWELL_EASE, SWELL_EASE, dt);
        self.shown.iter().any(|&v| v > 0.0) || self.swell > 0.0 || !self.heard.is_empty()
    }

    pub fn reset(&mut self) {
        *self = Meter::default();
    }
}

/// Moves `value` towards `target` over about `rise` or `fall` seconds, landing on it once close.
fn follow(value: &mut f32, target: f32, rise: f32, fall: f32, dt: f32) {
    let time = if target > *value { rise } else { fall };
    *value += (target - *value) * (1.0 - (-dt / time).exp());
    if (*value - target).abs() < 0.002 {
        *value = target;
    }
}

/// A level in dB as a share of the range from [`FLOOR`] to [`CEILING`], up to [`OVER`].
fn level(db: f32) -> f32 {
    ((db - FLOOR) / (CEILING - FLOOR)).clamp(0.0, OVER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_wait_for_the_sound_rise_to_it_and_settle_when_quiet() {
        let mut m = Meter::default();
        let t0 = Instant::now();
        let loud = std::array::from_fn(|i| CEILING - TILT[i]);
        m.hear(loud, t0);
        assert!(m.step(t0 + Duration::from_millis(100), false));
        assert_eq!(m.shown[0], 0.0, "not heard yet");
        let mut t = t0 + LAG;
        for _ in 0..30 {
            t += Duration::from_millis(16);
            m.step(t, false);
        }
        assert!(m.shown[0] > 0.95, "{}", m.shown[0]);
        assert!(m.swell > 0.5, "{}", m.swell);
        for _ in 0..400 {
            t += Duration::from_millis(16);
            m.step(t, true);
        }
        assert_eq!((m.shown[0], m.swell), (0.0, 0.0));
        assert!(!m.step(t + Duration::from_millis(16), true), "at rest, nothing moves");
    }

    #[test]
    fn a_loud_master_is_scaled_down_rather_than_pinned_at_full() {
        let mut m = Meter::default();
        let t0 = Instant::now();
        let mut levels = [CEILING + 8.0; BANDS];
        levels[7] = CEILING - 10.0;
        (0..BANDS).for_each(|i| levels[i] -= TILT[i]);
        m.hear(levels, t0);
        let mut t = t0 + LAG;
        for _ in 0..60 {
            t += Duration::from_millis(16);
            m.step(t, false);
        }
        assert!(m.shown[0] > 0.95, "the loudest band is full: {}", m.shown[0]);
        assert!(m.shown[7] > 0.2 && m.shown[7] < 0.6, "a quieter one keeps its place under it: {}", m.shown[7]);
    }

    #[test]
    fn the_swell_moves_slower_than_the_bands() {
        let mut m = Meter::default();
        let t0 = Instant::now();
        m.hear(std::array::from_fn(|i| CEILING - TILT[i]), t0);
        let mut t = t0 + LAG;
        for _ in 0..5 {
            t += Duration::from_millis(16);
            m.step(t, false);
        }
        assert!(m.shown[4] > 0.6 && m.swell < 0.2, "{} {}", m.shown[4], m.swell);
    }

    #[test]
    fn levels_map_from_silence_to_past_full() {
        assert_eq!(level(-120.0), 0.0);
        assert_eq!(level(FLOOR), 0.0);
        assert_eq!(level(CEILING), 1.0);
        assert_eq!(level(60.0), OVER);
        assert!(level(-32.0) > 0.0 && level(-32.0) < 1.0);
    }
}
