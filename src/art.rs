//! Artwork: fetched by the API worker, decoded by Rune's image cache, and bounded in number.

use std::cell::Cell;
use std::collections::HashMap;

use rune::{Image, ImageCache, Pixels};

/// Decoded thumbnails kept at once. A long playlist scrolled end to end would otherwise hold
/// every cover it passed.
const KEEP: usize = 600;

enum Picture {
    /// Bytes from the network, decoded by Rune's image cache.
    Decoded(Image),
    /// Pixels made in the app, as the headless scenes' covers are.
    Made(Pixels),
}

struct Slot {
    /// None while the bytes are on their way, or when the fetch failed.
    image: Option<Picture>,
    /// How bright the picture is on average, 0 to 1 in linear light.
    brightness: Option<f32>,
    used: Cell<u64>,
}

#[derive(Default)]
pub struct Art {
    cache: Option<ImageCache>,
    slots: HashMap<String, Slot>,
    tick: Cell<u64>,
}

impl Art {
    pub fn start(&mut self, cache: ImageCache) {
        self.cache = Some(cache);
    }

    fn touch(&self) -> u64 {
        self.tick.set(self.tick.get() + 1);
        self.tick.get()
    }

    /// The picture for `url`, if it has arrived.
    pub fn pixels(&self, url: &str) -> Option<&Pixels> {
        let slot = self.slots.get(url)?;
        slot.used.set(self.touch());
        match slot.image.as_ref()? {
            Picture::Decoded(image) => image.error().is_none().then(|| image.pixels()),
            Picture::Made(pixels) => Some(pixels),
        }
    }

    /// How bright the picture for `url` is on average, 0 to 1 in linear light, once it has arrived.
    pub fn brightness(&self, url: &str) -> Option<f32> {
        self.slots.get(url)?.brightness
    }

    /// True the first time `url` is asked for, which is when to fetch it.
    pub fn claim(&mut self, url: &str) -> bool {
        if self.cache.is_none() || self.slots.contains_key(url) {
            return false;
        }
        self.slots.insert(url.to_string(), Slot { image: None, brightness: None, used: Cell::new(self.touch()) });
        true
    }

    pub fn land(&mut self, url: &str, bytes: Option<Vec<u8>>, brightness: Option<f32>) {
        let image = bytes.and_then(|b| Some(Picture::Decoded(self.cache.as_ref()?.load(b))));
        self.keep(url, image, brightness);
    }

    pub fn put(&mut self, url: &str, pixels: Pixels, brightness: f32) {
        self.keep(url, Some(Picture::Made(pixels)), Some(brightness));
    }

    fn keep(&mut self, url: &str, image: Option<Picture>, brightness: Option<f32>) {
        let used = Cell::new(self.touch());
        self.slots.insert(url.to_string(), Slot { image, brightness, used });
        if self.slots.len() > KEEP {
            let mut ages: Vec<u64> = self.slots.values().map(|s| s.used.get()).collect();
            ages.sort_unstable();
            let cutoff = ages[ages.len() - KEEP * 3 / 4];
            self.slots.retain(|_, s| s.used.get() >= cutoff);
        }
    }
}

/// The average brightness of an encoded picture, 0 to 1 in linear light, measured on a small
/// copy. The window's colour wash is made fainter for bright covers, so it stays dark.
pub fn brightness(bytes: &[u8]) -> Option<f32> {
    let small = image::load_from_memory(bytes).ok()?.thumbnail(24, 24).to_rgb8();
    Some(mean_brightness(small.as_raw()))
}

/// The average brightness of packed sRGB pixels, three or four bytes each per `stride`.
pub fn mean_brightness_of(rgb: &[u8], stride: usize) -> f32 {
    let linear = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let pixels = rgb.chunks_exact(stride);
    let count = pixels.len().max(1) as f32;
    pixels.map(|p| 0.2126 * linear(p[0]) + 0.7152 * linear(p[1]) + 0.0722 * linear(p[2])).sum::<f32>() / count
}

fn mean_brightness(rgb: &[u8]) -> f32 {
    mean_brightness_of(rgb, 3)
}

/// How strongly to lay a blurred cover over a dark ground so it comes out about as bright as
/// `target`, never stronger than `most`. Dark covers show at full strength and bright ones are
/// held back, so every song tints the window without lighting it up.
pub fn wash(brightness: Option<f32>, target: f32, most: f32) -> f32 {
    match brightness {
        Some(b) if b > 0.0 => (target / b).clamp(0.06, most),
        _ => most * 0.5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bright_covers_wash_fainter_than_dark_ones() {
        let white = mean_brightness(&[255; 30]);
        let dark = mean_brightness(&[30; 30]);
        assert!((white - 1.0).abs() < 1e-3);
        assert!(wash(Some(white), 0.03, 0.5) < 0.1);
        assert_eq!(wash(Some(dark), 0.03, 0.5), 0.5);
    }
}
