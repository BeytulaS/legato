//! Where Legato keeps its files, and what it remembers between runs: the volume, and the
//! choices made on the settings page.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// `~/.config/legato`, which holds the settings, the volume and the sign-in cookie.
pub fn dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("legato"))
}

/// Legato was called ytm and then Groove before it had this name, and kept its files under
/// those. Moving the newest old folder once keeps the user signed in across the renames.
pub fn move_old_config() {
    let (Some(base), Some(new)) = (dirs::config_dir(), dir()) else { return };
    if new.exists() {
        return;
    }
    if let Some(old) = ["groove", "ytm-native"].map(|n| base.join(n)).into_iter().find(|p| p.is_dir()) {
        let _ = std::fs::rename(old, new);
    }
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("volume"))
}

pub fn load_volume() -> f64 {
    let saved = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse::<f64>().ok());
    saved.map_or(80.0, |v| v.clamp(0.0, 100.0))
}

pub fn save_volume(volume: f64) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, format!("{volume}"));
}

/// The stream mpv asks yt-dlp for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Quality {
    /// The best audio YouTube has for the song, about 130 kbit/s.
    #[default]
    Best,
    /// The best under 96 kbit/s, which is YouTube's 60 to 70 kbit/s stream: half the data.
    Saver,
}

impl Quality {
    /// What mpv's `ytdl-format` takes. Each falls back to whatever audio there is, so a song
    /// YouTube serves in one quality only still plays.
    pub fn format(self) -> &'static str {
        match self {
            Quality::Best => "bestaudio/best",
            Quality::Saver => "bestaudio[abr<=96]/bestaudio/best",
        }
    }
}

/// What the settings page changes. Everything is on until it is turned off, so a file from an
/// older Legato, or one with a line missing, reads as the defaults for what it leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    /// The playing cover's colours behind the window, and an album's or artist's behind its page.
    pub wash: bool,
    /// Panes the wash shows through, and the blur behind the top bar and the dialogs.
    pub glass: bool,
    /// Shadows under covers and panes, and the fade at the ends of a row that scrolls sideways.
    pub shadows: bool,
    /// Movement: lyrics gliding, rows sliding, buttons sinking, the bars beside a playing song.
    pub motion: bool,
    /// The wave in zen that follow the sound, and the cover swelling with the bass.
    pub bars: bool,
    /// Carry on with what YouTube Music would play next when the queue runs out.
    pub autoplay: bool,
    /// Ask LRCLIB for lyrics timed to the song before falling back to YouTube Music's own.
    pub timed_lyrics: bool,
    pub quality: Quality,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { wash: true, glass: true, shadows: true, motion: true, bars: true, autoplay: true, timed_lyrics: true, quality: Quality::Best }
    }
}

/// One of the settings that is on or off, by its place in [`Settings`].
pub type Switch = fn(&mut Settings) -> &mut bool;

impl Settings {
    /// The settings that only change how Legato looks.
    pub const EFFECTS: [Switch; 5] = [|s| &mut s.wash, |s| &mut s.glass, |s| &mut s.shadows, |s| &mut s.motion, |s| &mut s.bars];

    /// Whether any effect is on.
    pub fn any_effect(mut self) -> bool {
        Settings::EFFECTS.iter().any(|effect| *effect(&mut self))
    }

    pub fn set_effects(&mut self, on: bool) {
        for effect in Settings::EFFECTS {
            *effect(self) = on;
        }
    }

    /// Settings as the file writes them. A file that doesn't parse reads as the defaults.
    fn parse(src: &str) -> Settings {
        toml::from_str(src).unwrap_or_default()
    }

    pub fn file() -> Option<PathBuf> {
        Some(dir()?.join("settings.toml"))
    }

    pub fn load() -> Settings {
        Settings::file().map_or_else(Settings::default, |path| Settings::read(&path))
    }

    pub fn save(&self) {
        if let Some(path) = Settings::file() {
            self.write(&path);
        }
    }

    /// The settings in the file at `path`, or the defaults when there is none.
    fn read(path: &Path) -> Settings {
        std::fs::read_to_string(path).map_or_else(|_| Settings::default(), |src| Settings::parse(&src))
    }

    fn write(&self, path: &Path) {
        let Ok(text) = toml::to_string(self) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_file_leaves_out_stays_as_it_was_by_default() {
        assert_eq!(Settings::parse(""), Settings::default());
        let some = Settings::parse("glass = false\nquality = \"saver\"\nfrom-a-newer-legato = 3");
        assert_eq!(some, Settings { glass: false, quality: Quality::Saver, ..Settings::default() });
        assert_eq!(Settings::parse("glass = maybe"), Settings::default(), "a file that doesn't parse changes nothing");
    }

    #[test]
    fn settings_read_back_as_they_were_written() {
        let chosen = Settings { wash: false, motion: false, autoplay: false, timed_lyrics: false, quality: Quality::Saver, ..Settings::default() };
        // In a folder that isn't there yet, as on the first change after installing.
        let folder = std::env::temp_dir().join(format!("legato-settings-test-{}", std::process::id()));
        let path = folder.join("legato/settings.toml");
        assert_eq!(Settings::read(&path), Settings::default(), "no file yet");
        chosen.write(&path);
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(Settings::read(&path), chosen, "{written}");
        assert!(written.contains("timed-lyrics = false") && written.contains("quality = \"saver\""), "{written}");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_effects_turn_off_and_on_together_and_leave_the_rest() {
        let mut s = Settings { autoplay: false, ..Settings::default() };
        s.set_effects(false);
        assert!(!s.any_effect() && !s.autoplay && s.timed_lyrics);
        s.bars = true;
        assert!(s.any_effect());
        s.set_effects(true);
        assert_eq!(s, Settings { autoplay: false, ..Settings::default() });
    }
}
