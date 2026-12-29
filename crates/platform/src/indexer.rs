//! Ultralight local Rust file indexer + reactive `ReadDirectoryChangesW` watcher (`0%` idle CPU).
//!
//! Replaces Windows `SearchHost` / `SearchIndexer` for user folders (`Desktop`, `Documents`,
//! `Downloads`, `Pictures`, `Videos`, `Music` + extra configured roots) without ever opening
//! file contents (100% OneDrive Files On-Demand safe).
use crate::files::Hit;
use smooth_core::file_index::{is_excluded_path, FileIndex};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, UNIX_EPOCH};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END};

const MAX_DEPTH: usize = 8;

#[derive(Clone)]
pub struct Indexer {
    inner: Arc<RwLock<FileIndex>>,
}

pub fn index_path() -> PathBuf {
    crate::util::data_dir().join("fileindex.bin")
}

pub fn roots(extra: &[String]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if p.is_dir() && !out.iter().any(|x| x.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            out.push(p);
        }
    };
    for known in
        [crate::util::desktop_dir(), crate::util::documents_dir(), crate::util::downloads_dir(), crate::util::pictures_dir(), crate::util::videos_dir(), crate::util::music_dir()].into_iter().flatten()
    {
        push_unique(known);
    }
    for e in extra {
        push_unique(PathBuf::from(e.trim()));
    }
    out
}

impl Indexer {
    /// Loads cached `fileindex.bin` on a background thread (0 ms UI-thread cost at logon),
    /// then waits briefly before running a low-priority disk refresh and subtree watchers (`0%` idle CPU).
    pub fn start(extra: Vec<String>) -> Self {
        let inner = Arc::new(RwLock::new(FileIndex::new()));
        let dirs = roots(&extra);

        let scan_ref = inner.clone();
        let scan_dirs = dirs.clone();
        crate::util::thread("file-indexer", move || {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
            }
            if let Some(cached) = std::fs::read(index_path()).ok().and_then(|b| FileIndex::decode(&b)) {
                if let Ok(mut guard) = scan_ref.write() {
                    *guard = cached;
                }
            }
            // Let Windows logon & first-paint finish before walking user folders on disk.
            std::thread::sleep(Duration::from_secs(6));
            let mut fresh = FileIndex::new();
            for dir in &scan_dirs {
                walk_dir(dir, 0, &mut fresh);
            }
            let bytes = fresh.encode();
            if let Ok(mut guard) = scan_ref.write() {
                *guard = fresh;
            }
            let _ = smooth_core::store::write_atomic(&index_path(), &bytes);
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
            }
        });

        for (i, dir) in dirs.into_iter().enumerate() {
            let watch_ref = inner.clone();
            crate::util::thread(&format!("file-watch-{i}"), move || watch_tree(&dir, watch_ref));
        }

        Self { inner }
    }

    /// Instant (< 2ms) fuzzy search against the in-memory index.
    pub fn search(&self, query: &str, max: usize) -> Vec<Hit> {
        let Ok(guard) = self.inner.read() else { return vec![] };
        guard.search(query, max).into_iter().map(|h| Hit { name: h.name, path: h.path, folder: h.folder }).collect()
    }
}

fn walk_dir(dir: &Path, depth: usize, idx: &mut FileIndex) {
    if depth > MAX_DEPTH || idx.len() >= smooth_core::file_index::MAX_ENTRIES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        let path_str = path.to_string_lossy().into_owned();
        if is_excluded_path(&path_str) {
            continue;
        }
        // Only inspect directory entry metadata (never opens file handles -> 100% OneDrive safe).
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let is_dir = ft.is_dir();
        let modified = entry.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        idx.upsert(path_str, is_dir, modified);
        if is_dir {
            walk_dir(&path, depth + 1, idx);
        }
    }
}

fn watch_tree(root: &Path, idx: Arc<RwLock<FileIndex>>) {
    let wpath = HSTRING::from(root.as_os_str());
    let Ok(h) = (unsafe { CreateFileW(&wpath, FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }) else {
        return;
    };
    if h == INVALID_HANDLE_VALUE || h.is_invalid() {
        return;
    }
    let mut buf = vec![0u8; 16384];
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
    loop {
        let mut bytes = 0u32;
        if unsafe { ReadDirectoryChangesW(h, buf.as_mut_ptr().cast(), buf.len() as u32, true, filter, Some(&mut bytes), None, None) }.is_err() {
            break;
        }
        if bytes < size_of::<FILE_NOTIFY_INFORMATION>() as u32 {
            continue;
        }
        let mut offset = 0usize;
        let mut dirty = false;
        while offset + size_of::<FILE_NOTIFY_INFORMATION>() <= bytes as usize {
            let info = unsafe { &*(buf.as_ptr().add(offset) as *const FILE_NOTIFY_INFORMATION) };
            let name_bytes = (info.FileNameLength as usize).min((bytes as usize).saturating_sub(offset + 12));
            let slice = unsafe { std::slice::from_raw_parts(info.FileName.as_ptr(), name_bytes / 2) };
            let rel = String::from_utf16_lossy(slice);
            let full = root.join(&rel);
            let full_str = full.to_string_lossy().into_owned();
            if !is_excluded_path(&full_str) {
                if let Ok(mut guard) = idx.write() {
                    match info.Action {
                        FILE_ACTION_REMOVED | FILE_ACTION_RENAMED_OLD_NAME => {
                            dirty |= guard.remove(&full_str);
                        }
                        FILE_ACTION_ADDED | FILE_ACTION_RENAMED_NEW_NAME | FILE_ACTION_MODIFIED => {
                            if let Ok(meta) = std::fs::metadata(&full) {
                                let m = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
                                dirty |= guard.upsert(full_str, meta.is_dir(), m);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            offset += info.NextEntryOffset as usize;
        }
        if dirty {
            // Brief coalesce before persisting incremental update; thread sleeps on ReadDirectoryChangesW otherwise.
            std::thread::sleep(Duration::from_millis(500));
            if let Ok(guard) = idx.read() {
                let bytes = guard.encode();
                drop(guard);
                let _ = smooth_core::store::write_atomic(&index_path(), &bytes);
            }
        }
    }
    unsafe {
        let _ = CloseHandle(HANDLE(h.0));
    }
}
