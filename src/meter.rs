//! What the zen view's bars show: the loudness of each band as mpv measures it, held back until
//! the sound is heard and eased so the bars rise with a beat and settle after it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::player::BANDS;

/// mpv measures the sound as it fills its output buffer, about this long before it is heard.
const LAG: Duration = Duration::from_millis(200);
/// The quietest and loudest a band shows, in dB: below the first a bar is at rest, from the
/// second it is full.
const FLOOR: f32 = -40.0;
const CEILING: f32 = -9.0;
/// Added to each band before that, in dB. Music carries far more bass than treble: on a typical
/// pop master the 60 Hz band sits around -20 dB and the 8 kHz one near -40, so without this the
/// middle bars stay full and the outer ones barely stir. Measured from a real track's medians.
const TILT: [f32; BANDS] = [0.0, -3.0, 4.0, 10.0, 15.0, 17.0, 17.0, 18.0];
/// How much of the way to a louder level a bar rises each frame at 60 fps, and how much of its
/// height it falls each second.
const RISE: f32 = 0.55;
const FALL: f32 = 2.2;

#[derive(Default)]
pub struct Meter {
    /// Each bar from 0 (at rest) to 1 (full).
    pub shown: [f32; BANDS],
    /// Measurements waiting for their sound to be heard, oldest first.
    heard: VecDeque<(Instant, [f32; BANDS])>,
    target: [f32; BANDS],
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

    /// Moves the bars on to `now`. With `quiet` they fall to rest. True while they still move.
    pub fn step(&mut self, now: Instant, quiet: bool) -> bool {
        let dt = self.last.map_or(1.0 / 60.0, |l| now.saturating_duration_since(l).as_secs_f32().min(0.1));
        self.last = Some(now);
        while let Some(&(at, levels)) = self.heard.front() {
            if at + LAG > now {
                break;
            }
            self.target = std::array::from_fn(|i| level(levels[i] + TILT[i]));
            self.heard.pop_front();
        }
        if quiet {
            self.target = [0.0; BANDS];
            self.heard.clear();
        }
        let rise = 1.0 - (1.0 - RISE).powf(dt * 60.0);
        for (shown, &target) in self.shown.iter_mut().zip(&self.target) {
            *shown = if target > *shown { *shown + (target - *shown) * rise } else { (*shown - FALL * dt).max(target) };
        }
        self.shown.iter().any(|&v| v > 0.001) || !self.heard.is_empty()
    }

    pub fn reset(&mut self) {
        *self = Meter::default();
    }
}

/// A level in dB as a bar's height from 0 to 1, eased so quiet passages still stir it.
fn level(db: f32) -> f32 {
    ((db - FLOOR) / (CEILING - FLOOR)).clamp(0.0, 1.0).powf(1.3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_wait_for_the_sound_rise_to_it_and_settle_when_quiet() {
        let mut m = Meter::default();
        let t0 = Instant::now();
        let loud = [CEILING; BANDS];
        m.hear(loud, t0);
        assert!(m.step(t0 + Duration::from_millis(100), false));
        assert_eq!(m.shown[0], 0.0, "not heard yet");
        let mut t = t0 + LAG;
        for _ in 0..30 {
            t += Duration::from_millis(16);
            m.step(t, false);
        }
        assert!(m.shown[0] > 0.95, "{}", m.shown[0]);
        for _ in 0..40 {
            t += Duration::from_millis(16);
            m.step(t, true);
        }
        assert_eq!(m.shown[0], 0.0);
        assert!(!m.step(t + Duration::from_millis(16), true), "at rest, nothing moves");
    }

    #[test]
    fn levels_map_from_silence_to_full() {
        assert_eq!(level(-120.0), 0.0);
        assert_eq!(level(FLOOR), 0.0);
        assert_eq!(level(0.0), 1.0);
        assert!(level(-32.0) > 0.0 && level(-32.0) < 1.0);
    }
}
