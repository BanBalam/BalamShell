//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, util, wins};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::time::Duration;

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

const CACHE_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn cache_path(key: &str, size: i32) -> Option<PathBuf> {
    if key.is_empty() || key.starts_with("preview:") || key.starts_with(BIG) || key.starts_with("wall:") || key.starts_with(FACE) || key.starts_with("tray:") {
        return None;
    }
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return None;
    }
    let hash = util::sha256(format!("{size}:{key}").as_bytes());
    if hash.len() < 16 {
        return None;
    }
    Some(util::data_dir().join("icons").join(format!("{}.png", &hash[..16])))
}

/// Remove a cached app icon (for example when the app is uninstalled).
pub fn forget(key: &str) {
    if let Some(p) = cache_path(key, SIZE.load(Relaxed)) {
        let _ = std::fs::remove_file(p);
    }
}

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<isize>) -> Option<Pixels> {
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, crate::jobs::BIG).ok().or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, 96).ok();
    }
    let size = SIZE.load(Relaxed);
    let cached_at = cache_path(key, size);
    if let Some(path) = &cached_at {
        let fresh = std::fs::metadata(path).and_then(|m| m.modified()).and_then(|t| t.elapsed().map_err(std::io::Error::other)).is_ok_and(|age| age < CACHE_TTL);
        if fresh {
            if let Ok(px) = image::load(&path.to_string_lossy(), 0) {
                return Some(px);
            }
        }
    }
    // Without an icon in the program Windows would only give a blank one.
    let own = window.filter(|_| ext == "exe" && !apps::has_icon(key)).and_then(wins::icon);
    let loaded = own.or_else(|| apps::icon(key, size)).or_else(|| apps::sender_icon(key));
    if let (Some(px), Some(path)) = (&loaded, &cached_at) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = image::save_png(path, px);
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_cache_only_stores_app_icons() {
        assert!(cache_path("", 64).is_none());
        assert!(cache_path("tray:0", 64).is_none());
        assert!(cache_path("preview:C:\\a.png", 64).is_none());
        assert!(cache_path("wall:C:\\w.jpg", 64).is_none());
        assert!(cache_path("C:\\custom.png", 64).is_none());
        let a = cache_path("C:\\Program Files\\Brave\\brave.exe", 64).unwrap();
        let b = cache_path("C:\\Program Files\\Brave\\brave.exe", 96).unwrap();
        assert_ne!(a, b);
        assert!(a.to_string_lossy().ends_with(".png"));
    }
}
