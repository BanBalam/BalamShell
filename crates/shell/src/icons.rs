//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
//!
//! App icons are stored in a single indexed binary cache (`iconcache.bin`, mirroring Windows
//! Explorer's `iconcache_*.db`): trimmed premultiplied BGRA pixels read directly with `seek_read`
//! in ~10 µs without per-file PNG/WIC overhead or Shell system image-list bloat.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, util, wins};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// Cloud-only OneDrive files: resolved via `SHGFI_USEFILEATTRIBUTES` without hydrating.
pub const CLOUD: &str = "cloud:";

/// Current Windows user account profile picture (Start menu footer avatar).
pub const USER_AVATAR: &str = "user:avatar";

/// Official Windows Recycle Bin stock icons (empty / full).
pub const RECYCLE_EMPTY: &str = "stock:recycle-empty";
pub const RECYCLE_FULL: &str = "stock:recycle-full";
/// Windows file-type small icons for `New >` (`ShellNew`) menus, e.g. `ext:.docx`, `ext:dir`.
pub const EXT: &str = "ext:";

const MAGIC: &[u8; 4] = b"BLIC";
const VERSION: u32 = 2;
const FILE_HEADER: u64 = 8;
const ENTRY_HEADER: usize = 20;
const CACHE_TTL_SECS: u64 = 14 * 24 * 60 * 60;
const MAX_DIM: u32 = 256;
const COMPACT_BYTES: u64 = 8 * 1024 * 1024;
const COMPACT_LIMIT: usize = 384;

#[derive(Clone, Copy, Debug)]
struct Slot {
    /// Byte offset of the raw BGRA pixel payload inside `iconcache.bin`.
    offset: u64,
    ts: u64,
    w: u16,
    h: u16,
}

struct IconCache {
    path: PathBuf,
    file: Option<File>,
    end: u64,
    slots: HashMap<u64, Slot>,
}

fn cache_key(key: &str, size: i32) -> Option<u64> {
    if key.is_empty()
        || key.starts_with("preview:")
        || key.starts_with(BIG)
        || key.starts_with(CLOUD)
        || key.starts_with("wall:")
        || key.starts_with(FACE)
        || key.starts_with("tray:")
        || key == USER_AVATAR
        || key.starts_with("stock:")
        || key.starts_with(EXT)
    {
        return None;
    }
    let ext = Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return None;
    }
    // 64-bit FNV-1a over size + key: zero allocation, deterministic across boots.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in (size as u32).to_le_bytes().into_iter().chain([0xff]).chain(key.as_bytes().iter().copied()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(h)
}

fn now_secs() -> u64 {
    util::now().max(0) as u64
}

impl IconCache {
    fn open(path: PathBuf) -> Self {
        let mut cache = IconCache { path, file: None, end: FILE_HEADER, slots: HashMap::new() };
        let Ok(mut f) = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&cache.path) else {
            return cache;
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let mut hdr = [0u8; 8];
        let valid_header = len >= FILE_HEADER && f.read_exact(&mut hdr).is_ok() && &hdr[..4] == MAGIC && u32::from_le_bytes(hdr[4..8].try_into().unwrap()) == VERSION;
        if !valid_header {
            let _ = f.set_len(0);
            let _ = f.seek(SeekFrom::Start(0));
            let mut init = [0u8; 8];
            init[..4].copy_from_slice(MAGIC);
            init[4..8].copy_from_slice(&VERSION.to_le_bytes());
            if f.write_all(&init).is_ok() {
                cache.end = FILE_HEADER;
                cache.file = Some(f);
            }
            return cache;
        }
        let mut pos = FILE_HEADER;
        let mut eh = [0u8; ENTRY_HEADER];
        while pos + ENTRY_HEADER as u64 <= len {
            if f.seek(SeekFrom::Start(pos)).is_err() || f.read_exact(&mut eh).is_err() {
                break;
            }
            let hash = u64::from_le_bytes(eh[0..8].try_into().unwrap());
            let ts = u64::from_le_bytes(eh[8..16].try_into().unwrap());
            let w = u16::from_le_bytes(eh[16..18].try_into().unwrap());
            let h = u16::from_le_bytes(eh[18..20].try_into().unwrap());
            if w == 0 || h == 0 || w as u32 > MAX_DIM || h as u32 > MAX_DIM {
                break;
            }
            let payload_len = w as u64 * h as u64 * 4;
            let data_off = pos + ENTRY_HEADER as u64;
            if data_off + payload_len > len {
                break;
            }
            cache.slots.insert(hash, Slot { offset: data_off, ts, w, h });
            pos = data_off + payload_len;
        }
        // Truncate any partial trailing record left by an abrupt power loss.
        if pos < len {
            let _ = f.set_len(pos);
        }
        cache.end = pos;
        cache.file = Some(f);
        cache
    }

    fn get(&self, hash: u64, now: u64) -> Option<Pixels> {
        let slot = *self.slots.get(&hash)?;
        if now.saturating_sub(slot.ts) >= CACHE_TTL_SECS {
            return None;
        }
        let f = self.file.as_ref()?;
        let len = slot.w as usize * slot.h as usize * 4;
        let mut bgra = vec![0u8; len];
        let mut read = 0usize;
        while read < len {
            match f.seek_read(&mut bgra[read..], slot.offset + read as u64) {
                Ok(0) | Err(_) => return None,
                Ok(n) => read += n,
            }
        }
        Some(Pixels { w: slot.w as u32, h: slot.h as u32, bgra })
    }

    fn put(&mut self, hash: u64, px: &Pixels, now: u64) {
        if px.w == 0 || px.h == 0 || px.w > MAX_DIM || px.h > MAX_DIM || px.bgra.len() != (px.w * px.h * 4) as usize {
            return;
        }
        let Some(f) = self.file.as_mut() else { return };
        let mut eh = [0u8; ENTRY_HEADER];
        eh[0..8].copy_from_slice(&hash.to_le_bytes());
        eh[8..16].copy_from_slice(&now.to_le_bytes());
        eh[16..18].copy_from_slice(&(px.w as u16).to_le_bytes());
        eh[18..20].copy_from_slice(&(px.h as u16).to_le_bytes());
        if f.seek(SeekFrom::Start(self.end)).is_err() || f.write_all(&eh).is_err() || f.write_all(&px.bgra).is_err() {
            return;
        }
        let data_off = self.end + ENTRY_HEADER as u64;
        self.slots.insert(hash, Slot { offset: data_off, ts: now, w: px.w as u16, h: px.h as u16 });
        self.end = data_off + px.bgra.len() as u64;
        if self.end > COMPACT_BYTES || self.slots.len() > COMPACT_LIMIT + 64 {
            self.compact(now);
        }
    }

    fn forget(&mut self, hash: u64) {
        self.slots.remove(&hash);
    }

    /// Rewrite the cache atomically keeping only the freshest `COMPACT_LIMIT` live icons.
    fn compact(&mut self, now: u64) {
        let mut live: Vec<(u64, Slot)> = self.slots.iter().filter(|(_, s)| now.saturating_sub(s.ts) < CACHE_TTL_SECS).map(|(&k, &s)| (k, s)).collect();
        live.sort_by_key(|a| std::cmp::Reverse(a.1.ts));
        live.truncate(COMPACT_LIMIT);
        let mut blobs = Vec::with_capacity(live.len());
        for (hash, slot) in live {
            if let Some(px) = self.get(hash, now) {
                blobs.push((hash, slot.ts, px));
            }
        }
        let tmp = self.path.with_extension("bin.tmp");
        let Ok(mut out) = File::create(&tmp) else { return };
        let mut init = [0u8; 8];
        init[..4].copy_from_slice(MAGIC);
        init[4..8].copy_from_slice(&VERSION.to_le_bytes());
        if out.write_all(&init).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return;
        }
        let mut new_slots = HashMap::with_capacity(blobs.len());
        let mut pos = FILE_HEADER;
        for (hash, ts, px) in &blobs {
            let mut eh = [0u8; ENTRY_HEADER];
            eh[0..8].copy_from_slice(&hash.to_le_bytes());
            eh[8..16].copy_from_slice(&ts.to_le_bytes());
            eh[16..18].copy_from_slice(&(px.w as u16).to_le_bytes());
            eh[18..20].copy_from_slice(&(px.h as u16).to_le_bytes());
            if out.write_all(&eh).is_err() || out.write_all(&px.bgra).is_err() {
                let _ = std::fs::remove_file(&tmp);
                return;
            }
            new_slots.insert(*hash, Slot { offset: pos + ENTRY_HEADER as u64, ts: *ts, w: px.w as u16, h: px.h as u16 });
            pos += ENTRY_HEADER as u64 + px.bgra.len() as u64;
        }
        drop(out);
        // Close our handle before replacing on Windows, then reopen cleanly.
        self.file = None;
        if std::fs::rename(&tmp, &self.path).is_ok() {
            if let Ok(f) = OpenOptions::new().read(true).write(true).open(&self.path) {
                self.file = Some(f);
                self.slots = new_slots;
                self.end = pos;
                return;
            }
        }
        let _ = std::fs::remove_file(&tmp);
        self.file = OpenOptions::new().read(true).write(true).open(&self.path).ok();
    }
}

fn cache() -> &'static Mutex<IconCache> {
    static CACHE: OnceLock<Mutex<IconCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let dir = util::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        // Remove the legacy loose-PNG folder once when upgrading to the single-file binary cache.
        let legacy = dir.join("icons");
        if legacy.is_dir() {
            let _ = std::fs::remove_dir_all(&legacy);
        }
        Mutex::new(IconCache::open(dir.join("iconcache.bin")))
    })
}

/// Instant cache-only lookup (~10 µs `seek_read`, zero WIC/COM, zero disk I/O on a miss).
/// Safe to call from the UI thread so cached dock & Start icons render on frame #1.
pub fn cached(key: &str) -> Option<Pixels> {
    let hash = cache_key(key, SIZE.load(Relaxed))?;
    cache().lock().ok()?.get(hash, now_secs())
}

/// Remove a cached app icon (for example when the app is uninstalled).
pub fn forget(key: &str) {
    if let Some(hash) = cache_key(key, SIZE.load(Relaxed)) {
        if let Ok(mut c) = cache().lock() {
            c.forget(hash);
        }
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
    if let Some(p) = key.strip_prefix(CLOUD) {
        return smooth_platform::desktop_fs::safe_cloud_icon(p, Path::new(p).is_dir());
    }
    if key == USER_AVATAR {
        return util::user_picture_path().and_then(|p| image::load(&p.to_string_lossy(), 96).ok());
    }
    if key == RECYCLE_EMPTY {
        return smooth_platform::desktop_fs::recycle_bin_icon(false);
    }
    if key == RECYCLE_FULL {
        return smooth_platform::desktop_fs::recycle_bin_icon(true);
    }
    if let Some(ext) = key.strip_prefix(EXT) {
        return smooth_platform::shell_new::icon_for_ext(ext);
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let ext = Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, 96).ok();
    }
    let size = SIZE.load(Relaxed);
    let hash = cache_key(key, size);
    // When an executable has no embedded icon (e.g. javaw.exe / pythonw.exe) and is now open,
    // prefer the live window's icon over any previously cached blank placeholder.
    let window_preferred = window.filter(|_| ext == "exe" && !apps::has_icon(key)).and_then(wins::icon);
    if let Some(px) = window_preferred {
        if let Some(h) = hash {
            if let Ok(mut c) = cache().lock() {
                c.put(h, &px, now_secs());
            }
        }
        return Some(px);
    }
    if let Some(h) = hash {
        if let Some(px) = cache().lock().ok().and_then(|c| c.get(h, now_secs())) {
            return Some(px);
        }
    }
    let loaded = apps::icon(key, size).or_else(|| apps::sender_icon(key)).or_else(|| window.and_then(wins::icon));
    if let (Some(px), Some(h)) = (&loaded, hash) {
        if let Ok(mut c) = cache().lock() {
            c.put(h, px, now_secs());
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_cache_round_trips_recovers_truncation_and_compacts() {
        assert!(cache_key("", 64).is_none());
        assert!(cache_key("tray:0", 64).is_none());
        assert!(cache_key("preview:C:\\a.png", 64).is_none());
        assert!(cache_key("wall:C:\\w.jpg", 64).is_none());
        assert!(cache_key("C:\\custom.png", 64).is_none());
        let k64 = cache_key("Brave", 64).unwrap();
        let k96 = cache_key("Brave", 96).unwrap();
        assert_ne!(k64, k96);

        let path = std::env::temp_dir().join(format!("balam_iconcache_test_{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let px = Pixels { w: 2, h: 2, bgra: vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255] };
        let px2 = Pixels { w: 2, h: 2, bgra: vec![99; 16] };
        {
            let mut c = IconCache::open(path.clone());
            c.put(k64, &px, 1_000_000);
            c.put(k96, &px2, 1_000_000);
            assert_eq!(c.get(k64, 1_000_010), Some(px.clone()));
            // Expired entry returns None.
            assert_eq!(c.get(k64, 1_000_000 + CACHE_TTL_SECS + 1), None);
        }
        // Append trailing garbage to simulate power loss mid-write; reopen must recover cleanly.
        {
            let mut f = OpenOptions::new().append(true).open(&path).unwrap();
            f.write_all(&[0xde, 0xad, 0xbe, 0xef, 1, 2, 3]).unwrap();
        }
        {
            let mut c = IconCache::open(path.clone());
            assert_eq!(c.get(k64, 1_000_010), Some(px.clone()));
            assert_eq!(c.get(k96, 1_000_010), Some(px2.clone()));
            c.forget(k96);
            c.compact(1_000_010);
            assert_eq!(c.get(k64, 1_000_010), Some(px));
            assert_eq!(c.get(k96, 1_000_010), None);
        }
        let _ = std::fs::remove_file(&path);
    }
}
