//! The Omarchy theme: colours from `colors.toml`, corner rounding from Hyprland, followed live.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use rune::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The window behind the main pane.
    pub bg: Color,
    /// The sidebar and the now-playing bar, a step darker than `bg`.
    pub panel: Color,
    /// Cards, fields and hovered rows, a step lighter than `bg`.
    pub raised: Color,
    pub line: Color,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub accent: Color,
    /// Ink that reads on `accent`.
    pub on_accent: Color,
    pub red: Color,
    /// Hyprland's `decoration:rounding`, in points.
    pub rounding: f32,
}

impl Palette {
    /// Omarchy's default look, for a machine without Omarchy and for headless renders.
    pub fn fallback() -> Palette {
        Palette::from_toml(FALLBACK, 8.0)
    }

    pub fn from_toml(src: &str, rounding: f32) -> Palette {
        let table: toml::Table = src.parse().unwrap_or_default();
        let get = |key: &str| table.get(key).and_then(|v| v.as_str()).and_then(hex);
        let bg = get("background").unwrap_or(rgb(0x28, 0x28, 0x28));
        let text = get("foreground").unwrap_or(rgb(0xeb, 0xdb, 0xb2));
        let accent = get("accent").unwrap_or(rgb(0xff, 0xd6, 0x0a));
        let dark = bg.luminance() < text.luminance();
        // Themes that leave a shade out get one mixed from the two colours every theme has.
        let step = |t: f32| bg.mix(if dark { Color::BLACK } else { text }, t);
        Palette {
            bg,
            panel: get("dark_background").unwrap_or(step(0.18)),
            raised: get("lighter_background").unwrap_or(bg.mix(text, 0.08)),
            line: text.alpha(0.08),
            text,
            dim: get("dark_foreground").unwrap_or(text.mix(bg, 0.35)),
            faint: text.mix(bg, 0.55),
            accent,
            on_accent: if accent.luminance() > 0.35 { rgb(0x14, 0x14, 0x14) } else { Color::WHITE },
            red: get("red").unwrap_or(rgb(0xea, 0x69, 0x62)),
            rounding,
        }
    }

    /// A corner radius no larger than `max`, sharp when the desktop's windows are sharp.
    pub fn r(&self, max: f32) -> f32 {
        self.rounding.min(max)
    }
}

const FALLBACK: &str = r##"
accent = "#7daea3"
background = "#282828"
dark_background = "#1e1e1e"
lighter_background = "#3c3836"
foreground = "#ebdbb2"
dark_foreground = "#a89984"
red = "#ea6962"
"##;

/// Rune's colours are linear light; themes write sRGB.
fn rgb(r: u8, g: u8, b: u8) -> Color {
    let linear = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    Color { r: linear(r), g: linear(g), b: linear(b), a: 1.0 }
}

fn hex(s: &str) -> Option<Color> {
    let s = s.trim().strip_prefix('#')?;
    if s.len() < 6 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
    Some(rgb(byte(0)?, byte(2)?, byte(4)?))
}

fn colors_path() -> Option<PathBuf> {
    Some(dirs::state_dir()?.join("omarchy/current/theme/colors.toml"))
}

fn rounding() -> f32 {
    let out = Command::new("hyprctl").args(["getoption", "decoration:rounding"]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.lines().find_map(|l| l.trim().strip_prefix("int:")?.trim().parse().ok()).unwrap_or(0.0)
}

pub fn load() -> Palette {
    match colors_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(src) => Palette::from_toml(&src, rounding()),
        None => Palette::fallback(),
    }
}

/// Sends a palette each time the theme on disk changes. A theme switch swaps symlinks and whole
/// directories, which file watchers lose track of, so this reads the small file once a second.
pub fn watch(wake: impl Fn() + Send + 'static) -> Receiver<Palette> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let Some(path) = colors_path() else { return };
        let mut last = std::fs::read_to_string(&path).ok();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = std::fs::read_to_string(&path).ok();
            if now == last {
                continue;
            }
            // Hyprland reloads its own config a moment after the colours land.
            std::thread::sleep(Duration::from_millis(400));
            if let Some(src) = &now {
                if tx.send(Palette::from_toml(src, rounding())).is_err() {
                    return;
                }
                wake();
            }
            last = now;
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_colours_a_theme_gives() {
        let p = Palette::from_toml("accent = \"#ff0000\"\nbackground = \"#000000\"\nforeground = \"#ffffff\"", 12.0);
        assert_eq!(p.accent, rgb(255, 0, 0));
        assert_eq!(p.on_accent, Color::WHITE);
        assert_eq!(p.r(8.0), 8.0);
    }

    #[test]
    fn sharp_desktops_get_sharp_corners() {
        assert_eq!(Palette::from_toml("", 0.0).r(8.0), 0.0);
    }
}
