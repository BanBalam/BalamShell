//! Native Windows filesystem, drive enumeration, OneDrive-safe icons/thumbnails,
//! reactive `ReadDirectoryChangesW` folder/config watchers, `fileindex.bin` search,
//! and async file operations (copy/move/ZIP) wired to `\\.\pipe\balam-transfers`.
use smooth_core::file_index::FileIndex;
use smooth_core::files_model::{is_cloud_placeholder, matches_search_query, ConflictChoice, FileEntry, RECYCLE_BIN, THIS_PC};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::transfers::TransferReporter;
use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, SIZE};
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED,
    FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

const DRIVE_REMOVABLE: u32 = 2;

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub letter: char,
    pub root: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

impl DriveInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.used() as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

#[derive(Clone, Debug)]
pub struct UserFolder {
    pub key: &'static str,
    pub label_key: &'static str,
    pub path: String,
}

pub fn user_folders() -> Vec<UserFolder> {
    [
        ("desktop", "Desktop", os::util::desktop_dir()),
        ("downloads", "Downloads", os::util::downloads_dir()),
        ("documents", "Documents", os::util::documents_dir()),
        ("pictures", "Pictures", os::util::pictures_dir()),
        ("videos", "Videos", os::util::videos_dir()),
        ("music", "Music", os::util::music_dir()),
    ]
    .into_iter()
    .filter_map(|(key, label_key, path)| path.map(|p| UserFolder { key, label_key, path: p.to_string_lossy().into_owned() }))
    .collect()
}

pub fn list_drives() -> Vec<DriveInfo> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for bit in 0..26u32 {
        if (mask & (1 << bit)) == 0 {
            continue;
        }
        let letter = (b'A' + bit as u8) as char;
        let root = format!("{letter}:\\");
        let wroot = HSTRING::from(&root);
        let dtype = unsafe { GetDriveTypeW(&wroot) };
        if dtype <= 1 {
            continue;
        }
        let mut vol_buf = [0u16; 128];
        let label = unsafe {
            if GetVolumeInformationW(&wroot, Some(&mut vol_buf), None, None, None, None).is_ok() {
                let len = vol_buf.iter().position(|&c| c == 0).unwrap_or(vol_buf.len());
                String::from_utf16_lossy(&vol_buf[..len])
            } else {
                String::new()
            }
        };
        let (mut free, mut total) = (0u64, 0u64);
        unsafe {
            let _ = GetDiskFreeSpaceExW(&wroot, None, Some(&mut total), Some(&mut free));
        }
        out.push(DriveInfo {
            letter,
            root,
            label: if label.is_empty() {
                if dtype == DRIVE_REMOVABLE {
                    "USB Drive".into()
                } else {
                    "Local Disk".into()
                }
            } else {
                label
            },
            total,
            free,
            removable: dtype == DRIVE_REMOVABLE,
        });
    }
    out
}

/// Lists a directory with strict OneDrive cloud-placeholder safety (reads metadata only, never opens files).
pub fn list_directory(path: &str, show_hidden: bool) -> Result<Vec<FileEntry>, String> {
    if path.eq_ignore_ascii_case(THIS_PC) {
        return Ok(vec![]);
    }
    if path.eq_ignore_ascii_case(RECYCLE_BIN) {
        return Ok(vec![]);
    }
    let rd = fs::read_dir(path).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(64);
    for item in rd.flatten() {
        let p = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        let Ok(meta) = item.metadata() else { continue };
        let attrs = meta.file_attributes();
        let is_dir = meta.is_dir();
        let hidden = (attrs & 0x2) != 0;
        let system = (attrs & 0x4) != 0;
        if system || (hidden && !show_hidden) {
            continue;
        }
        let modified_utc = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        let ext = if is_dir { String::new() } else { p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default() };
        out.push(FileEntry { name, path: p.to_string_lossy().into_owned(), is_dir, size: if is_dir { 0 } else { meta.len() }, modified_utc, ext, cloud_only: is_cloud_placeholder(attrs), hidden });
    }
    Ok(out)
}

/// Searches `%LOCALAPPDATA%\BalamShell\fileindex.bin` (supporting `kind:` / `ext:` filters and falling back to current folder).
pub fn search_files(query: &str, current_entries: &[FileEntry]) -> Vec<FileEntry> {
    let q = query.trim();
    if q.is_empty() {
        return current_entries.to_vec();
    }
    let mut local: Vec<FileEntry> = current_entries.iter().filter(|e| matches_search_query(e, q)).cloned().collect();
    // When using structured filters (kind:/ext:) stay focused on current folder if we already matched items.
    let has_filter = q.split_whitespace().any(|t| t.to_ascii_lowercase().starts_with("kind:") || t.to_ascii_lowercase().starts_with("ext:"));
    if local.len() >= 20 || has_filter {
        return local;
    }
    let idx_path = os::util::data_dir().join("fileindex.bin");
    if let Ok(bytes) = fs::read(&idx_path) {
        if let Some(index) = FileIndex::decode(&bytes) {
            for hit in index.search(q, 120) {
                if local.iter().any(|e| e.path.eq_ignore_ascii_case(&hit.path)) {
                    continue;
                }
                let p = Path::new(&hit.path);
                let meta = fs::metadata(p).ok();
                let attrs = meta.as_ref().map_or(0, |m| m.file_attributes());
                let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                let size = if is_dir { 0 } else { meta.as_ref().map_or(0, |m| m.len()) };
                let modified_utc = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
                let ext = if is_dir { String::new() } else { p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default() };
                local.push(FileEntry { name: hit.name, path: hit.path, is_dir, size, modified_utc, ext, cloud_only: is_cloud_placeholder(attrs), hidden: false });
            }
        }
    }
    local
}

/// Extracts a native Windows thumbnail via `IShellItemImageFactory::GetImage` (must run on STA thread):
/// generates real Windows folder-with-contents thumbnails (clean transparent background, no white boxes)
/// and video frame thumbnails (even when VLC is default player), properly premultiplying BGRA for Direct2D.
pub fn load_shell_thumbnail(path: &str, px: i32, is_dir: bool) -> Option<Pixels> {
    unsafe {
        let wp = HSTRING::from(path);
        let item: IShellItem = SHCreateItemFromParsingName(&wp, None).ok()?;
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let sz = SIZE { cx: px, cy: px };
        let bmp = if is_dir {
            factory.GetImage(sz, SIIGBF_BIGGERSIZEOK).or_else(|_| factory.GetImage(sz, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)).ok()?
        } else {
            // Fast path: check Windows' persistent thumbnail cache first (< 1 ms for previously viewed
            // iPhone MOV/HEVC clips and photos), then fall back to full provider extraction.
            factory
                .GetImage(sz, SIIGBF_INCACHEONLY | SIIGBF_THUMBNAILONLY)
                .or_else(|_| factory.GetImage(sz, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK))
                .or_else(|_| factory.GetImage(sz, SIIGBF_THUMBNAILONLY))
                .ok()?
        };
        let mut pixels = os::image::from_hbitmap(bmp);
        let _ = DeleteObject(bmp.into());
        if let Some(p) = &mut pixels {
            let all_zero_alpha = p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0);
            if all_zero_alpha {
                if is_dir {
                    // Never promote an alpha-less folder DIB to opaque (causes white boxes behind folders).
                    return None;
                }
                if p.bgra.as_chunks::<4>().0.iter().any(|q| q[0] != 0 || q[1] != 0 || q[2] != 0) {
                    for q in p.bgra.as_chunks_mut::<4>().0 {
                        q[3] = 255;
                    }
                }
            } else {
                // Direct2D requires premultiplied BGRA; straight-alpha Shell DIBs with white RGB at a=0
                // would otherwise blend additively as white boxes around folders/icons.
                let straight = p.bgra.as_chunks::<4>().0.iter().any(|q| q[0] > q[3] || q[1] > q[3] || q[2] > q[3]);
                if straight {
                    for q in p.bgra.as_chunks_mut::<4>().0 {
                        let a = q[3] as u32;
                        q[0] = ((q[0] as u32 * a) / 255) as u8;
                        q[1] = ((q[1] as u32 * a) / 255) as u8;
                        q[2] = ((q[2] as u32 * a) / 255) as u8;
                    }
                }
            }
        }
        pixels
    }
}

/// Extracts a native thumbnail (images, videos even with VLC, folders with content, PDFs) or OneDrive-safe icon.
pub fn load_thumbnail_or_icon(path: &str, is_dir: bool, cloud_only: bool, want_thumb: bool, thumb_px: i32) -> Option<Pixels> {
    if want_thumb && !cloud_only {
        if !is_dir && is_image_ext(path) {
            if let Ok(px) = os::image::load(path, thumb_px.max(128) as u32) {
                return Some(px);
            }
        }
        if is_dir || is_video_ext(path) || is_rich_thumb_ext(path) {
            if let Some(px) = load_shell_thumbnail(path, thumb_px.max(144), is_dir) {
                return Some(px);
            }
        }
    }
    let attrs = if is_dir { 0x10 } else { 0x80 };
    let mut info = SHFILEINFOW::default();
    let wp = HSTRING::from(path);
    let flags = if cloud_only || is_dir { SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES } else { SHGFI_ICON | SHGFI_LARGEICON };
    let ok = unsafe { SHGetFileInfoW(&wp, windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(attrs), Some(&mut info), size_of::<SHFILEINFOW>() as u32, flags) };
    if ok == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let px = os::image::from_hicon(info.hIcon);
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    px
}

pub fn is_image_ext(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico" | "heic" | "avif"))
}

pub fn is_video_ext(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" | "wmv" | "flv" | "3gp" | "ts"))
}

pub fn is_rich_thumb_ext(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "pdf" | "docx" | "pptx" | "xlsx" | "svg" | "psd"))
}

type ThumbJob = (String, bool, bool, bool, i32);

/// LIFO bounded 4-worker STA thumbnail/icon pool (parallel video/photo decoding with STA COM).
pub struct ThumbLoader {
    queue: Arc<(Mutex<VecDeque<ThumbJob>>, Condvar)>,
}

impl ThumbLoader {
    pub fn new(on_loaded: impl Fn(String, Option<Pixels>) + Send + Sync + 'static) -> Self {
        let queue = Arc::new((Mutex::new(VecDeque::<ThumbJob>::new()), Condvar::new()));
        let cb = Arc::new(on_loaded);
        for worker_idx in 0..4 {
            let q2 = queue.clone();
            let cb2 = cb.clone();
            let _ = std::thread::Builder::new().name(format!("files-thumbs-{worker_idx}")).stack_size(512 * 1024).spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                }
                loop {
                    let next = {
                        let mut g = q2.0.lock().unwrap();
                        while g.is_empty() {
                            g = q2.1.wait(g).unwrap();
                        }
                        g.pop_front()
                    };
                    if let Some((path, is_dir, cloud_only, want_thumb, thumb_px)) = next {
                        let px = load_thumbnail_or_icon(&path, is_dir, cloud_only, want_thumb, thumb_px);
                        cb2(path, px);
                    }
                }
            });
        }
        Self { queue }
    }

    pub fn request(&self, path: String, is_dir: bool, cloud_only: bool, want_thumb: bool, thumb_px: i32) {
        let mut g = self.queue.0.lock().unwrap();
        if let Some(pos) = g.iter().position(|x| x.0 == path) {
            g.remove(pos);
        }
        g.push_front((path, is_dir, cloud_only, want_thumb, thumb_px));
        if g.len() > 256 {
            g.truncate(256);
        }
        self.queue.1.notify_one();
    }
}

/// Reactive folder watcher (`ReadDirectoryChangesW`, `0%` CPU idle). Dropping replaces/stops the old watcher.
pub struct DirWatcher {
    stop: Arc<AtomicBool>,
    handle: isize,
}

impl DirWatcher {
    pub fn watch(dir: &str, on_change: impl Fn() + Send + 'static) -> Option<Self> {
        if dir.is_empty() || dir.eq_ignore_ascii_case(THIS_PC) || dir.eq_ignore_ascii_case(RECYCLE_BIN) {
            return None;
        }
        let wpath = HSTRING::from(dir);
        let h = unsafe { CreateFileW(&wpath, FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }.ok()?;
        if h.is_invalid() || h == INVALID_HANDLE_VALUE {
            return None;
        }
        let raw = h.0 as isize;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        os::util::thread("dir-watch", move || {
            let mut buf = vec![0u8; 8192];
            let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            while !stop2.load(Ordering::Relaxed) {
                let mut bytes = 0u32;
                let ok = unsafe { ReadDirectoryChangesW(HANDLE(raw as _), buf.as_mut_ptr().cast(), buf.len() as u32, false, filter, Some(&mut bytes), None, None) };
                if ok.is_err() || stop2.load(Ordering::Relaxed) {
                    break;
                }
                if bytes >= size_of::<FILE_NOTIFY_INFORMATION>() as u32 {
                    let info = unsafe { &*(buf.as_ptr() as *const FILE_NOTIFY_INFORMATION) };
                    if matches!(info.Action, FILE_ACTION_ADDED | FILE_ACTION_REMOVED | FILE_ACTION_MODIFIED | FILE_ACTION_RENAMED_OLD_NAME | FILE_ACTION_RENAMED_NEW_NAME) {
                        std::thread::sleep(Duration::from_millis(160));
                        if !stop2.load(Ordering::Relaxed) {
                            on_change();
                        }
                    }
                }
            }
            unsafe {
                let _ = CloseHandle(HANDLE(raw as _));
            }
        });
        Some(Self { stop, handle: raw })
    }
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        unsafe {
            let _ = windows::Win32::System::IO::CancelIoEx(HANDLE(self.handle as _), None);
        }
    }
}

/// Watches `%LOCALAPPDATA%\BalamShell` for `config.toml` changes so theme/finish/language reload live.
pub fn watch_config(on_change: impl Fn() + Send + 'static) {
    let dir = os::util::data_dir();
    let _ = fs::create_dir_all(&dir);
    let wpath = HSTRING::from(dir.as_os_str());
    os::util::thread("cfg-watch", move || {
        let Ok(h) = (unsafe { CreateFileW(&wpath, FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }) else {
            return;
        };
        if h.is_invalid() || h == INVALID_HANDLE_VALUE {
            return;
        }
        let mut buf = vec![0u8; 4096];
        loop {
            let mut bytes = 0u32;
            let ok = unsafe { ReadDirectoryChangesW(h, buf.as_mut_ptr().cast(), buf.len() as u32, false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME, Some(&mut bytes), None, None) };
            if ok.is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
            on_change();
        }
        unsafe {
            let _ = CloseHandle(h);
        }
    });
}

#[derive(Clone, Debug)]
pub enum UndoAction {
    Rename { from: String, to: String },
    Move { items: Vec<(String, String)> },
}

/// Async copy or move with live progress reported to `\\.\pipe\balam-transfers` and the UI thread.
pub fn spawn_paste(sources: Vec<String>, dest_dir: String, is_move: bool, on_done: impl Fn(Option<UndoAction>, String) + Send + 'static) {
    os::util::thread("files-paste", move || {
        let total = compute_total_bytes(&sources);
        let label = if sources.len() == 1 { Path::new(&sources[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into()) } else { format!("{} items", sources.len()) };
        let op_id = format!("op-{}", os::util::now());
        let mut reporter = TransferReporter::start(op_id, format!("{} {label}", if is_move { "Moving" } else { "Copying" }));
        let mut done = 0u64;
        let mut moved_pairs = Vec::new();
        let mut errors = 0usize;

        for src_str in &sources {
            let src = Path::new(src_str);
            let Some(fname) = src.file_name() else { continue };
            let Some(target) = resolve_paste_target(Path::new(&dest_dir), &fname.to_string_lossy(), ConflictChoice::KeepBoth) else { continue };
            if is_move && fs::rename(src, &target).is_ok() {
                moved_pairs.push((src_str.clone(), target.to_string_lossy().into_owned()));
                done = done.saturating_add(compute_total_bytes(std::slice::from_ref(src_str)));
                reporter.progress(done, total.max(1));
                continue;
            }
            match copy_recursive(src, &target, &mut done, total.max(1), &mut reporter) {
                Ok(()) => {
                    if is_move {
                        let _ = if src.is_dir() { fs::remove_dir_all(src) } else { fs::remove_file(src) };
                        moved_pairs.push((src_str.clone(), target.to_string_lossy().into_owned()));
                    }
                }
                Err(_) => errors += 1,
            }
        }
        reporter.finish(total.max(1));
        let undo = (!moved_pairs.is_empty()).then_some(UndoAction::Move { items: moved_pairs });
        let msg = if errors > 0 { format!("Completed with {errors} error(s)") } else { String::new() };
        on_done(undo, msg);
    });
}

/// Compresses selected paths into `<name>.zip` natively in Rust, streaming progress to `\\.\pipe\balam-transfers`.
pub fn spawn_compress_zip(sources: Vec<String>, dest_dir: String, on_done: impl Fn(String) + Send + 'static) {
    os::util::thread("files-zip", move || {
        let paths: Vec<PathBuf> = sources.iter().map(PathBuf::from).collect();
        let stem = paths.first().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Archive".into());
        let zip_path = unique_target(Path::new(&dest_dir), &format!("{stem}.zip"));
        let zip_name = zip_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive.zip".into());
        let mut reporter = TransferReporter::start(format!("zip-{}", os::util::now()), zip_name);
        let res = smooth_core::zip::compress_paths(&paths, &zip_path, |done, total| reporter.progress(done, total));
        reporter.finish(1);
        let msg = res.err().map(|e| format!("ZIP failed: {e}")).unwrap_or_default();
        on_done(msg);
    });
}

/// Extracts a `.zip` archive natively in Rust with anti-Zip-Slip protection and live progress over `\\.\pipe\balam-transfers`.
pub fn spawn_extract_zip(zip_file: String, on_done: impl Fn(String) + Send + 'static) {
    os::util::thread("files-unzip", move || {
        let zp = PathBuf::from(&zip_file);
        let stem = zp.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Extracted".into());
        let parent = zp.parent().unwrap_or_else(|| Path::new("."));
        let dest = unique_target(parent, &stem);
        let mut reporter = TransferReporter::start(format!("unzip-{}", os::util::now()), format!("Extracting {stem}.zip"));
        let res = smooth_core::zip::extract_zip(&zp, &dest, |done, total| reporter.progress(done, total));
        reporter.finish(1);
        let msg = res.err().map(|e| format!("Extract blocked: {e}")).unwrap_or_default();
        on_done(msg);
    });
}

fn compute_total_bytes(sources: &[String]) -> u64 {
    let mut sum = 0u64;
    for s in sources {
        let p = Path::new(s);
        if let Ok(m) = fs::symlink_metadata(p) {
            if m.is_file() {
                sum = sum.saturating_add(m.len());
            } else if m.is_dir() {
                sum = sum.saturating_add(dir_bytes(p, 0));
            }
        }
    }
    sum
}

fn dir_bytes(dir: &Path, depth: usize) -> u64 {
    if depth > 12 {
        return 0;
    }
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    let mut sum = 0u64;
    for e in rd.flatten() {
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                sum = sum.saturating_add(m.len());
            } else if m.is_dir() {
                sum = sum.saturating_add(dir_bytes(&e.path(), depth + 1));
            }
        }
    }
    sum
}

fn copy_recursive(src: &Path, dst: &Path, done: &mut u64, total: u64, reporter: &mut TransferReporter) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)?.flatten() {
            let child_dst = dst.join(entry.file_name());
            copy_recursive(&entry.path(), &child_dst, done, total, reporter)?;
        }
        return Ok(());
    }
    let mut reader = fs::File::open(src)?;
    let mut writer = fs::File::create(dst)?;
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        *done = done.saturating_add(n as u64);
        reporter.progress(*done, total);
    }
    Ok(())
}

pub fn unique_target(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.into());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 2..=999 {
        let cand = dir.join(format!("{stem} ({i}){ext}"));
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{stem}_copy{ext}"))
}

pub fn create_new_folder(dir: &str, base_name: &str) -> Option<PathBuf> {
    let target = unique_target(Path::new(dir), base_name);
    fs::create_dir_all(&target).ok()?;
    Some(target)
}

pub fn rename_path(old_path: &str, new_name: &str) -> Option<PathBuf> {
    let clean = new_name.trim();
    if clean.is_empty() || clean.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || clean == "." || clean == ".." {
        return None;
    }
    let old = Path::new(old_path);
    let parent = old.parent()?;
    let new_p = parent.join(clean);
    if new_p.exists() && !old_path.eq_ignore_ascii_case(&new_p.to_string_lossy()) {
        return None;
    }
    fs::rename(old, &new_p).ok()?;
    Some(new_p)
}

/// Checks if a path is a `.zip` file.
pub fn is_zip_file(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

pub fn open_properties(path: String) {
    os::util::thread("file-props", move || {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let file = HSTRING::from(&path);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            lpVerb: w!("properties"),
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        unsafe {
            let _ = ShellExecuteExW(&mut info);
        }
    });
}

pub fn open_default(path: String) {
    os::util::thread("file-open", move || {
        os::util::open(&path);
    });
}

/// Launches an executable/shortcut elevated via UAC (`runas`).
pub fn run_as_admin(path: String) {
    os::util::thread("file-admin", move || {
        let _ = os::util::run(&path, "", true);
    });
}

/// Safely ejects a removable USB volume via `IOCTL_STORAGE_EJECT_MEDIA`.
pub fn eject_removable_drive(letter: char) -> Result<(), String> {
    const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;
    const GENERIC_READ: u32 = 0x8000_0000;
    let vol = HSTRING::from(format!(r"\\.\{letter}:"));
    let h = unsafe { CreateFileW(&vol, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) }.map_err(|e| format!("Cannot open {letter}: ({e})"))?;
    let mut returned = 0u32;
    let res = unsafe { DeviceIoControl(h, IOCTL_STORAGE_EJECT_MEDIA, None, 0, None, 0, Some(&mut returned), None) };
    unsafe {
        let _ = CloseHandle(h);
    }
    res.map_err(|e| format!("Eject {letter}: failed ({e})"))
}

/// Autocompletes the next matching directory prefix for address-bar `Tab` completion.
pub fn autocomplete_path(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.len() < 3 {
        return None;
    }
    let p = Path::new(trimmed);
    let (parent, prefix) = if trimmed.ends_with('\\') || trimmed.ends_with('/') { (p, String::new()) } else { (p.parent()?, p.file_name()?.to_string_lossy().to_ascii_lowercase()) };
    let rd = fs::read_dir(parent).ok()?;
    let mut matches: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_dir()))
        .filter(|e| prefix.is_empty() || e.file_name().to_string_lossy().to_ascii_lowercase().starts_with(&prefix))
        .map(|e| e.path())
        .collect();
    matches.sort();
    matches.first().map(|m| m.to_string_lossy().into_owned())
}

/// Resolves destination path according to a paste `ConflictChoice`.
pub fn resolve_paste_target(dest_dir: &Path, name: &str, choice: ConflictChoice) -> Option<PathBuf> {
    let direct = dest_dir.join(name);
    if !direct.exists() {
        return Some(direct);
    }
    match choice {
        ConflictChoice::Replace => Some(direct),
        ConflictChoice::Skip => None,
        ConflictChoice::KeepBoth => Some(unique_target(dest_dir, name)),
    }
}

/// Opens the native Windows "Open with…" app chooser dialog for any file extension.
pub fn open_with(path: String) {
    os::util::thread("file-open-with", move || {
        let clean = path.replace('"', "");
        let _ = os::util::run("rundll32.exe", &format!("shell32.dll,OpenAs_RunDLL {clean}"), false);
    });
}

#[derive(Clone, Debug)]
pub struct RecycleItem {
    pub name: String,
    pub original_path: String,
    pub i_file: PathBuf,
    pub r_file: PathBuf,
    pub size: u64,
    pub deleted_utc: i64,
    pub is_dir: bool,
}

/// Enumerates real deleted items from the current user's `$Recycle.Bin\<SID>\$I*` metadata files across drives.
pub fn list_recycle_items() -> Vec<RecycleItem> {
    let mut out = Vec::new();
    for drive in list_drives() {
        let rb = PathBuf::from(&drive.root).join("$Recycle.Bin");
        let Ok(sids) = fs::read_dir(&rb) else { continue };
        for sid in sids.flatten() {
            let sid_dir = sid.path();
            if !sid_dir.is_dir() {
                continue;
            }
            let Ok(files) = fs::read_dir(&sid_dir) else { continue };
            for f in files.flatten() {
                let fname = f.file_name().to_string_lossy().into_owned();
                let Some(suffix) = fname.strip_prefix("$I") else { continue };
                let r_file = sid_dir.join(format!("$R{suffix}"));
                if !r_file.exists() {
                    continue;
                }
                let Ok(bytes) = fs::read(f.path()) else { continue };
                let Some((size, deleted_utc, original_path)) = smooth_core::files_model::parse_recycle_i_file(&bytes) else { continue };
                let name = Path::new(&original_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| original_path.clone());
                let is_dir = r_file.is_dir();
                out.push(RecycleItem { name, original_path, i_file: f.path(), r_file, size, deleted_utc, is_dir });
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.deleted_utc));
    out
}

/// Restores a deleted item from `$Recycle.Bin` back to its original path (with collision-safe naming).
pub fn restore_recycle_item(item: RecycleItem, on_done: impl Fn(String) + Send + 'static) {
    os::util::thread("recycle-restore", move || {
        let orig = PathBuf::from(&item.original_path);
        let parent = orig.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(r"C:\"));
        let _ = fs::create_dir_all(&parent);
        let target = unique_target(&parent, &item.name);
        let res = fs::rename(&item.r_file, &target);
        let msg = match res {
            Ok(()) => {
                let _ = fs::remove_file(&item.i_file);
                format!("Restored {}", item.name)
            }
            Err(e) => format!("Restore failed: {e}"),
        };
        on_done(msg);
    });
}

pub fn recycle_paths(paths: Vec<String>, on_done: impl Fn() + Send + 'static) {
    os::util::thread("file-recycle", move || {
        for p in paths {
            os::util::recycle(&p);
        }
        on_done();
    });
}

pub fn prefs_path() -> PathBuf {
    os::util::data_dir().join("files.json")
}

pub fn load_prefs() -> smooth_core::files_model::FilesPrefs {
    fs::read_to_string(prefs_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_prefs(prefs: &smooth_core::files_model::FilesPrefs) {
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = smooth_core::store::write_atomic(&prefs_path(), json.as_bytes());
    }
}

pub fn open_terminal_here(dir: &str) {
    let d = dir.to_string();
    os::util::thread("file-term", move || {
        if !os::util::run("wt.exe", &format!("-d \"{d}\""), false) {
            let _ = os::util::run("powershell.exe", &format!("-NoExit -Command Set-Location -LiteralPath '{d}'"), false);
        }
    });
}

/// Launches `cmd`, `wt`, `powershell`, or `pwsh` typed directly into the address bar (Windows Explorer parity).
pub fn open_shell_in_dir(dir: &str, shell_cmd: &str) {
    let d = dir.to_string();
    let cmd = shell_cmd.to_ascii_lowercase();
    os::util::thread("addr-shell", move || match cmd.as_str() {
        "wt" | "wt.exe" => {
            let _ = os::util::run("wt.exe", &format!("-d \"{d}\""), false);
        }
        "powershell" | "powershell.exe" => {
            let _ = os::util::run("powershell.exe", &format!("-NoExit -Command Set-Location -LiteralPath '{d}'"), false);
        }
        "pwsh" | "pwsh.exe" => {
            let _ = os::util::run("pwsh.exe", &format!("-NoExit -Command Set-Location -LiteralPath '{d}'"), false);
        }
        _ => {
            let _ = os::util::run("cmd.exe", &format!("/K cd /d \"{d}\""), false);
        }
    });
}

pub fn empty_recycle_bin(on_done: impl Fn() + Send + 'static) {
    os::util::thread("empty-bin", move || {
        unsafe {
            let _ = windows::Win32::UI::Shell::SHEmptyRecycleBinW(None, PCWSTR::null(), 0);
        }
        on_done();
    });
}

pub fn recycle_bin_info() -> (u64, u64) {
    let mut info = windows::Win32::UI::Shell::SHQUERYRBINFO { cbSize: size_of::<windows::Win32::UI::Shell::SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
    let ok = unsafe { windows::Win32::UI::Shell::SHQueryRecycleBinW(PCWSTR::null(), &mut info).is_ok() };
    if ok {
        (info.i64NumItems.max(0) as u64, info.i64Size.max(0) as u64)
    } else {
        (0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_conflict_resolution_handles_replace_skip_and_keep_both() {
        let dir = std::env::temp_dir().join(format!("balam-conflict-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("clip.mp4");
        fs::write(&existing, b"v1").unwrap();
        assert_eq!(resolve_paste_target(&dir, "clip.mp4", ConflictChoice::Replace), Some(existing.clone()));
        assert_eq!(resolve_paste_target(&dir, "clip.mp4", ConflictChoice::Skip), None);
        let kept = resolve_paste_target(&dir, "clip.mp4", ConflictChoice::KeepBoth).unwrap();
        assert_ne!(kept, existing);
        let _ = fs::remove_dir_all(&dir);
    }
}
