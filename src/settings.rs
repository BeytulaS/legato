//! Where Legato keeps its files, and the one setting remembered between runs: the volume.

use std::path::PathBuf;

/// `~/.config/legato`, which holds the volume and the sign-in cookie.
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
