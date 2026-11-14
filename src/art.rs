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

    /// True the first time `url` is asked for, which is when to fetch it.
    pub fn claim(&mut self, url: &str) -> bool {
        if self.cache.is_none() || self.slots.contains_key(url) {
            return false;
        }
        self.slots.insert(url.to_string(), Slot { image: None, used: Cell::new(self.touch()) });
        true
    }

    pub fn land(&mut self, url: &str, bytes: Option<Vec<u8>>) {
        let image = bytes.and_then(|b| Some(Picture::Decoded(self.cache.as_ref()?.load(b))));
        self.keep(url, image);
    }

    pub fn put(&mut self, url: &str, pixels: Pixels) {
        self.keep(url, Some(Picture::Made(pixels)));
    }

    fn keep(&mut self, url: &str, image: Option<Picture>) {
        let used = Cell::new(self.touch());
        self.slots.insert(url.to_string(), Slot { image, used });
        if self.slots.len() > KEEP {
            let mut ages: Vec<u64> = self.slots.values().map(|s| s.used.get()).collect();
            ages.sort_unstable();
            let cutoff = ages[ages.len() - KEEP * 3 / 4];
            self.slots.retain(|_, s| s.used.get() >= cutoff);
        }
    }
}
