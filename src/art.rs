//! Artwork: fetched by the API worker, decoded by Rune's image cache, and bounded in number and
//! in the memory its decoded pixels take.
//! Each cover also keeps a small copy blurred once, which the washes of colour behind the window
//! and the open page draw as they are: blurring a cover across the window on the GPU every frame
//! cost more than everything else the window draws.

use std::cell::Cell;
use std::collections::HashMap;

use rune::{Image, ImageCache, Pixels};

/// Covers kept at once. A long playlist scrolled end to end would otherwise hold every cover
/// it passed.
const KEEP: usize = 600;
/// Bytes of decoded pixels kept at once. A count alone lets large covers add up: one for the
/// now-playing view is 2.7 MB decoded, and a card's on a 2x display 0.7 MB, so 600 of those
/// came to about 450 MB.
const BUDGET: u64 = 256 * 1024 * 1024;

enum Picture {
    /// Bytes from the network, decoded by Rune's image cache.
    Decoded(Image),
    /// Pixels made in the app, as the headless scenes' covers are.
    Made(Pixels),
}

struct Slot {
    /// None while the bytes are on their way, or when the fetch failed.
    image: Option<Picture>,
    /// The picture small and blurred, for a wash of its colours.
    blurred: Option<Pixels>,
    /// How bright the picture is on average, 0 to 1 in linear light.
    brightness: Option<f32>,
    /// Bytes of the pixels the app made itself: the blurred copy, and a made picture.
    made: u64,
    used: Cell<u64>,
}

impl Slot {
    /// The memory its pixels take. A picture still decoding counts once it has.
    fn bytes(&self) -> u64 {
        // Rune keeps a decoded picture with its smaller copies, a third as much again.
        let decoded = |image: &Image| image.size().map_or(0, |[w, h]| w as u64 * h as u64 * 4 * 4 / 3);
        self.made + match &self.image {
            Some(Picture::Decoded(image)) => decoded(image),
            _ => 0,
        }
    }
}

pub struct Art {
    cache: Option<ImageCache>,
    slots: HashMap<String, Slot>,
    tick: Cell<u64>,
    /// Where `tick` stood when each of the view's last two runs began.
    passes: Cell<[u64; 2]>,
    keep: usize,
    budget: u64,
}

impl Default for Art {
    fn default() -> Art {
        Art { cache: None, slots: HashMap::new(), tick: Cell::new(0), passes: Cell::new([0; 2]), keep: KEEP, budget: BUDGET }
    }
}

impl Art {
    pub fn start(&mut self, cache: ImageCache) {
        self.cache = Some(cache);
    }

    /// The view is about to run. What it asks for in this run and asked for in the one before
    /// is what the window shows, and is kept whatever the cache holds.
    pub fn begin_pass(&self) {
        self.passes.set([self.passes.get()[1], self.tick.get()]);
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

    /// The picture for `url` small and blurred, if it has arrived and could be measured.
    pub fn blurred(&self, url: &str) -> Option<&Pixels> {
        let slot = self.slots.get(url)?;
        slot.used.set(self.touch());
        slot.blurred.as_ref()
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
        self.slots.insert(url.to_string(), Slot { image: None, blurred: None, brightness: None, made: 0, used: Cell::new(self.touch()) });
        true
    }

    pub fn land(&mut self, url: &str, bytes: Option<Vec<u8>>, measured: Option<Measured>) {
        let image = bytes.and_then(|b| Some(Picture::Decoded(self.cache.as_ref()?.load(b))));
        self.keep(url, image, measured, 0);
    }

    /// Keeps a picture made in the app, from packed RGBA.
    pub fn put(&mut self, url: &str, width: u32, height: u32, rgba: Vec<u8>) {
        let measured = Measured { brightness: mean_brightness_of(&rgba, 4), blurred: blur(&rgba, 4, width, height) };
        let bytes = rgba.len() as u64;
        self.keep(url, Some(Picture::Made(made(width, height, rgba))), Some(measured), bytes);
    }

    fn keep(&mut self, url: &str, image: Option<Picture>, measured: Option<Measured>, bytes: u64) {
        let used = Cell::new(self.touch());
        let (brightness, blurred, soft) = match measured {
            Some(Measured { brightness, blurred: Blurred { width, height, rgba } }) => {
                let soft = rgba.len() as u64;
                (Some(brightness), Some(made(width, height, rgba)), soft)
            }
            None => (None, None, 0),
        };
        self.slots.insert(url.to_string(), Slot { image, blurred, brightness, made: bytes + soft, used });
        self.trim();
    }

    /// Past either bound, lets go of the covers asked for longest ago until the cache is three
    /// quarters full, but never of one the window shows (`begin_pass`): a page with more covers
    /// than the bounds allow keeps them all while it is open. The app asks again for a page's
    /// covers when it comes back to it.
    fn trim(&mut self) {
        let mut bytes: u64 = self.slots.values().map(Slot::bytes).sum();
        let mut count = self.slots.len();
        if count <= self.keep && bytes <= self.budget {
            return;
        }
        let shown = self.passes.get()[0];
        let mut old: Vec<(u64, u64)> = self.slots.values().filter(|s| s.used.get() < shown).map(|s| (s.used.get(), s.bytes())).collect();
        old.sort_unstable();
        // Every `used` is a different tick, so one of them marks where the letting go stops.
        let mut last = None;
        for (used, weight) in old {
            if count <= self.keep * 3 / 4 && bytes <= self.budget / 4 * 3 {
                break;
            }
            last = Some(used);
            count -= 1;
            bytes -= weight;
        }
        if let Some(last) = last {
            self.slots.retain(|_, s| s.used.get() > last);
        }
    }

    /// Whether `url` has a place in the cache, fetched or on its way.
    #[cfg(test)]
    pub fn holds(&self, url: &str) -> bool {
        self.slots.contains_key(url)
    }
}

fn made(width: u32, height: u32, rgba: Vec<u8>) -> Pixels {
    let pixels = Pixels::new();
    pixels.set(width, height, rgba);
    pixels
}

/// The longer side of the blurred copy, in pixels. A wash stretches it across the window, and
/// the blur leaves nothing finer than a few of its pixels to lose.
const SOFT: u32 = 96;
/// The blur's standard deviation, as a share of the copy's longer side. It is about what a
/// 64 pixel blur was to a cover stretched over a 1920 point window.
const SPREAD: f32 = 3.0 / SOFT as f32;

/// A cover small and blurred, as opaque packed RGBA.
#[derive(Debug)]
pub struct Blurred {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What the washes need from a cover, taken once from its bytes.
#[derive(Debug)]
pub struct Measured {
    /// How bright it is on average, 0 to 1 in linear light. A wash is made fainter for bright
    /// covers, so the window stays dark.
    pub brightness: f32,
    pub blurred: Blurred,
}

/// Measures an encoded picture on a small copy of it.
pub fn measure(bytes: &[u8]) -> Option<Measured> {
    let small = image::load_from_memory(bytes).ok()?.thumbnail(SOFT, SOFT).to_rgb8();
    let (width, height) = small.dimensions();
    Some(Measured { brightness: mean_brightness(small.as_raw()), blurred: blur(small.as_raw(), 3, width, height) })
}

fn linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// A Gaussian blur of packed sRGB pixels, `stride` bytes each, in linear light as the GPU blurs.
/// The edges repeat outward, so the copy keeps its colours right up to them.
fn blur(pixels: &[u8], stride: usize, width: u32, height: u32) -> Blurred {
    let (w, h) = (width as usize, height as usize);
    let sigma = (SPREAD * w.max(h) as f32).max(0.5);
    let reach = (sigma * 3.0).ceil() as usize;
    let kernel: Vec<f32> = (0..=2 * reach).map(|i| (-(i as f32 - reach as f32).powi(2) / (2.0 * sigma * sigma)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    let to_linear: [f32; 256] = std::array::from_fn(|v| linear(v as u8));
    let mut from: Vec<f32> = pixels.chunks_exact(stride).take(w * h).flat_map(|p| [to_linear[p[0] as usize], to_linear[p[1] as usize], to_linear[p[2] as usize]]).collect();
    from.resize(w * h * 3, 0.0);
    let mut to = vec![0.0; from.len()];
    // Across, then down.
    for (across, step, count, lines) in [(true, 3, w, h), (false, 3 * w, h, w)] {
        for line in 0..lines {
            let start = if across { line * 3 * w } else { line * 3 };
            for i in 0..count {
                let mut sum = [0.0f32; 3];
                for (k, weight) in kernel.iter().enumerate() {
                    let at = start + (i + k).saturating_sub(reach).min(count - 1) * step;
                    for c in 0..3 {
                        sum[c] += weight * from[at + c];
                    }
                }
                for c in 0..3 {
                    to[start + i * step + c] = sum[c] / total;
                }
            }
        }
        std::mem::swap(&mut from, &mut to);
    }
    // Back to sRGB through a table: thousands of pixels would each take a `powf` otherwise.
    const STEPS: usize = 4096;
    let encoded: Vec<u8> = (0..=STEPS).map(|i| {
        let c = i as f32 / STEPS as f32;
        let v = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    }).collect();
    let rgba = from.chunks_exact(3).flat_map(|p| {
        let byte = |c: f32| encoded[(c.clamp(0.0, 1.0) * STEPS as f32).round() as usize];
        [byte(p[0]), byte(p[1]), byte(p[2]), 255]
    }).collect();
    Blurred { width, height, rgba }
}

/// The average brightness of packed sRGB pixels, three or four bytes each per `stride`.
pub fn mean_brightness_of(rgb: &[u8], stride: usize) -> f32 {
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

/// The side of the grain's tile, in pixels.
pub const GRAIN: u32 = 512;

/// Noise that dithers a faint wash over `ground`, an sRGB colour, when the tile is drawn at
/// the returned opacity, one texel to a device pixel. A window holds 8 bits a channel, so a
/// wash a few percent strong spans only a few steps of it across the window, and each step
/// shows as a band. The grain moves each pixel up or down by up to one step, so the edges
/// between them break up. Seen through the opacity, each texel is the ground plus that much,
/// and so the ground shows through unchanged on average. A wash under it loses `opacity` of
/// its strength, which its own opacity makes up.
pub fn grain(ground: [f32; 3]) -> (Vec<u8>, f32) {
    let srgb = |c: f32| if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let base = ground.map(|c| lin(c.clamp(0.0, 1.0)));
    let step = ground.map(|c| lin((c + 1.0 / 255.0).min(1.0)) - lin(c.clamp(0.0, 1.0)));
    // The faintest opacity that leaves room for a step either way of the ground; over black or
    // white there is none, and the grain only moves away from it.
    let opacity = (0..3).map(|c| step[c] / base[c].min(1.0 - base[c]).max(1e-6)).fold(0.04, f32::max).min(0.25);
    let mut seed = 0x9E37_79B9u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let rgba = (0..GRAIN * GRAIN).flat_map(|_| {
        // Two draws summed: the triangular noise that dithers without leaving its own pattern.
        let u = next() + next() - 1.0;
        let texel = |c: usize| (srgb((base[c] + step[c] * u / opacity).clamp(0.0, 1.0)) * 255.0).round() as u8;
        [texel(0), texel(1), texel(2), 255]
    }).collect();
    (rgba, opacity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grain_shifts_the_ground_by_a_step_and_keeps_it_on_average() {
        let lin = |v: u8| linear(v);
        for ground in [[0.11f32, 0.105, 0.12], [0.93, 0.93, 0.92]] {
            let (rgba, opacity) = grain(ground);
            assert_eq!(rgba.len(), (GRAIN * GRAIN * 4) as usize);
            assert!(opacity > 0.0 && opacity <= 0.25, "{opacity}");
            let base = ((ground[0] + 0.055) / 1.055).powf(2.4);
            let step = (((ground[0] + 1.0 / 255.0 + 0.055) / 1.055).powf(2.4)) - base;
            // What a texel adds to the ground once drawn at its opacity, in steps.
            let shifts: Vec<f32> = rgba.chunks_exact(4).map(|p| opacity * (lin(p[0]) - base) / step).collect();
            let mean = shifts.iter().sum::<f32>() / shifts.len() as f32;
            let reach = shifts.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(mean.abs() < 0.05, "the ground stays where it was: {mean}");
            assert!(reach > 0.8 && reach < 1.2, "about one step either way: {reach}");
        }
    }

    #[test]
    fn a_blurred_cover_keeps_its_colours_and_loses_its_edges() {
        // Flat grey stays the same grey, opaque.
        let flat = blur(&[128; 16 * 16 * 3], 3, 16, 16);
        assert_eq!((flat.width, flat.height, flat.rgba.len()), (16, 16, 16 * 16 * 4));
        assert!(flat.rgba.chunks_exact(4).all(|p| p[3] == 255 && p[..3].iter().all(|&v| (v as i32 - 128).abs() <= 1)), "{:?}", &flat.rgba[..8]);
        // Black beside white becomes a ramp: dark at one end, light at the other, grey between.
        let (w, h) = (96usize, 8usize);
        let halves: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
        let soft = blur(&halves, 4, w as u32, h as u32);
        let row: Vec<u8> = soft.rgba.chunks_exact(4).skip(w * 4).take(w).map(|p| p[0]).collect();
        assert!(row[0] < 5 && row[w - 1] > 250, "{row:?}");
        assert!(row.windows(2).all(|p| p[0] <= p[1]), "the ramp only rises: {row:?}");
        assert!(row[w / 2 - 2] > 40 && row[w / 2 + 1] < 235, "the edge is gone: {row:?}");
    }

    #[test]
    fn a_cover_is_measured_from_its_bytes_on_a_small_copy() {
        let mut png = Vec::new();
        let wide = image::RgbImage::from_pixel(400, 200, image::Rgb([255, 255, 255]));
        image::DynamicImage::ImageRgb8(wide).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let measured = measure(&png).expect("a png is read");
        assert!((measured.brightness - 1.0).abs() < 1e-3);
        assert_eq!((measured.blurred.width, measured.blurred.height), (96, 48), "it keeps its shape");
        assert!(measure(b"not a picture").is_none());
    }

    /// A cache holding 16 by 16 covers named a, b, c and so on, `covers` of them: 1 KiB of
    /// pixels each and as much again for the blurred copy.
    fn full(covers: u8) -> Art {
        let mut art = Art::default();
        for name in (b'a'..).take(covers as usize) {
            art.put(&(name as char).to_string(), 16, 16, vec![0; 16 * 16 * 4]);
        }
        art
    }

    fn held(art: &Art) -> String {
        let mut names: Vec<&str> = art.slots.keys().map(String::as_str).collect();
        names.sort_unstable();
        names.concat()
    }

    #[test]
    fn past_its_bytes_the_cache_lets_go_of_the_covers_drawn_longest_ago() {
        let mut art = full(8);
        assert_eq!(art.slots.values().map(Slot::bytes).sum::<u64>(), 8 * 2048);
        // Two runs of the view that draw only `a`: the rest are no longer on show.
        for _ in 0..2 {
            art.begin_pass();
            assert!(art.pixels("a").is_some());
        }
        art.budget = 8 * 2048;
        art.put("z", 16, 16, vec![0; 16 * 16 * 4]);
        // Nine covers are over eight covers' worth, so it goes down to six: three quarters.
        assert_eq!(held(&art), "aefghz", "b, c and d were drawn longest ago");
        assert!(art.slots.values().map(Slot::bytes).sum::<u64>() <= art.budget * 3 / 4);
    }

    #[test]
    fn past_its_count_the_cache_does_the_same() {
        let mut art = full(8);
        art.begin_pass();
        art.begin_pass();
        art.keep = 8;
        art.put("z", 16, 16, vec![0; 16 * 16 * 4]);
        assert_eq!(held(&art), "defghz");
    }

    #[test]
    fn covers_on_show_are_kept_whatever_the_cache_holds() {
        let mut art = full(8);
        art.budget = 2048;
        // The view has run since they came, and drew every one of them.
        art.begin_pass();
        for name in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            assert!(art.pixels(name).is_some());
        }
        art.begin_pass();
        art.put("z", 16, 16, vec![0; 16 * 16 * 4]);
        assert_eq!(held(&art), "abcdefghz");
    }

    #[test]
    fn bright_covers_wash_fainter_than_dark_ones() {
        let white = mean_brightness(&[255; 30]);
        let dark = mean_brightness(&[30; 30]);
        assert!((white - 1.0).abs() < 1e-3);
        assert!(wash(Some(white), 0.03, 0.5) < 0.1);
        assert_eq!(wash(Some(dark), 0.03, 0.5), 0.5);
    }
}
