//! Artwork: fetched by the API worker, decoded by Rune's image cache, and bounded in number.
//! Each cover also keeps a small copy blurred once, which the washes of colour behind the window
//! and the open page draw as they are: blurring a cover across the window on the GPU every frame
//! cost more than everything else the window draws.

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
    /// The picture small and blurred, for a wash of its colours.
    blurred: Option<Pixels>,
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
        self.slots.insert(url.to_string(), Slot { image: None, blurred: None, brightness: None, used: Cell::new(self.touch()) });
        true
    }

    pub fn land(&mut self, url: &str, bytes: Option<Vec<u8>>, measured: Option<Measured>) {
        let image = bytes.and_then(|b| Some(Picture::Decoded(self.cache.as_ref()?.load(b))));
        self.keep(url, image, measured);
    }

    /// Keeps a picture made in the app, from packed RGBA.
    pub fn put(&mut self, url: &str, width: u32, height: u32, rgba: Vec<u8>) {
        let measured = Measured { brightness: mean_brightness_of(&rgba, 4), blurred: blur(&rgba, 4, width, height) };
        self.keep(url, Some(Picture::Made(made(width, height, rgba))), Some(measured));
    }

    fn keep(&mut self, url: &str, image: Option<Picture>, measured: Option<Measured>) {
        let used = Cell::new(self.touch());
        let (brightness, blurred) = match measured {
            Some(Measured { brightness, blurred: Blurred { width, height, rgba } }) => (Some(brightness), Some(made(width, height, rgba))),
            None => (None, None),
        };
        self.slots.insert(url.to_string(), Slot { image, blurred, brightness, used });
        if self.slots.len() > KEEP {
            let mut ages: Vec<u64> = self.slots.values().map(|s| s.used.get()).collect();
            ages.sort_unstable();
            let cutoff = ages[ages.len() - KEEP * 3 / 4];
            self.slots.retain(|_, s| s.used.get() >= cutoff);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn bright_covers_wash_fainter_than_dark_ones() {
        let white = mean_brightness(&[255; 30]);
        let dark = mean_brightness(&[30; 30]);
        assert!((white - 1.0).abs() < 1e-3);
        assert!(wash(Some(white), 0.03, 0.5) < 0.1);
        assert_eq!(wash(Some(dark), 0.03, 0.5), 0.5);
    }
}
