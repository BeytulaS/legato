//! Where Groove keeps its files, and the one setting remembered between runs: the volume.

use std::path::PathBuf;

/// `~/.config/groove`, which holds the volume and the sign-in cookie.
pub fn dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("groove"))
}

/// Groove was called ytm before it had a name, and kept its files in `ytm-native`. Moving the
/// folder once keeps the user signed in across the rename.
pub fn move_old_config() {
    let (Some(base), Some(new)) = (dirs::config_dir(), dir()) else { return };
    let old = base.join("ytm-native");
    if old.is_dir() && !new.exists() {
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
