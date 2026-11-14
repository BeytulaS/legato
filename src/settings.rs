//! The one thing remembered between runs: the volume.

use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("ytm-native/volume"))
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
