//! Native Desktop filesystem provider:
//! - Combines `%USERPROFILE%\Desktop` + `%PUBLIC%\Desktop` + dynamic Recycle Bin (`SHQueryRecycleBinW`)
//! - OneDrive-safe attribute checks (`FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` / `OFFLINE`) so cloud files
//!   never get hydrated when scanning or extracting icons
//! - Reactive `ReadDirectoryChangesW` watcher (`0%` idle CPU)
//! - Safe file actions: new folder, new text file, validated inline rename, ZIP compression, properties, empty Recycle Bin
use crate::image::{self, Pixels};
use crate::Post;
use smooth_core::desktop::{clean_entry_name, is_cloud_only, DesktopEntry, DesktopLayout, EntryKind, RECYCLE_BIN_ID};
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHGetFileInfoW, SHGetStockIconInfo, SHQueryRecycleBinW, ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_USEFILEATTRIBUTES, SHGSI_ICON, SHGSI_LARGEICON, SHQUERYRBINFO, SHSTOCKICONINFO, SIID_RECYCLER, SIID_RECYCLERFULL,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, SW_SHOWNORMAL};

pub fn user_desktop_dir() -> Option<PathBuf> {
    crate::util::desktop_dir()
}

pub fn public_desktop_dir() -> Option<PathBuf> {
    crate::util::public_desktop_dir()
}

pub fn layout_path() -> PathBuf {
    crate::util::data_dir().join("desktop.json")
}

pub fn load_layout() -> DesktopLayout {
    std::fs::read_to_string(layout_path()).ok().and_then(|s| DesktopLayout::from_json(&s).ok()).unwrap_or_default()
}

pub fn save_layout(layout: &DesktopLayout) {
    if let Ok(json) = layout.to_json_pretty() {
        let _ = smooth_core::store::write_atomic(&layout_path(), json.as_bytes());
    }
}

/// Queries the Windows Recycle Bin (`SHQueryRecycleBinW`) without touching disk files.
pub fn recycle_bin_full() -> bool {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info).is_ok() && info.i64NumItems > 0 }
}

/// Scans `%USERPROFILE%\Desktop` + `%PUBLIC%\Desktop` + dynamic Recycle Bin entry.
/// Never reads file contents (100% OneDrive cloud-placeholder safe).
pub fn scan_desktop() -> Vec<DesktopEntry> {
    let mut out = vec![DesktopEntry {
        id: RECYCLE_BIN_ID.into(),
        name: smooth_core::i18n::tr("Recycle Bin").into(),
        path: String::new(),
        kind: EntryKind::RecycleBin { full: recycle_bin_full() },
        size_bytes: 0,
        modified_utc: 0,
        cloud_only: false,
    }];

    let mut seen = HashSet::new();
    let mut dirs = Vec::new();
    if let Some(u) = user_desktop_dir() {
        dirs.push(u);
    }
    if let Some(p) = public_desktop_dir() {
        if !dirs.iter().any(|d| d.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            dirs.push(p);
        }
    }

    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let attrs = meta.file_attributes();
            // Skip hidden + system OS files (`FILE_ATTRIBUTE_HIDDEN = 0x2`, `FILE_ATTRIBUTE_SYSTEM = 0x4`).
            if (attrs & 0x2) != 0 || (attrs & 0x4) != 0 {
                continue;
            }
            let path_str = path.to_string_lossy().into_owned();
            let id = path_str.to_ascii_lowercase();
            if !seen.insert(id.clone()) {
                continue;
            }
            let is_dir = meta.is_dir();
            let is_link = !is_dir && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url"));
            let kind = if is_dir {
                EntryKind::Folder
            } else if is_link {
                EntryKind::Shortcut
            } else {
                EntryKind::File
            };
            let modified_utc = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            out.push(DesktopEntry {
                id,
                name: clean_entry_name(&file_name, is_dir),
                path: path_str,
                kind,
                size_bytes: if is_dir { 0 } else { meta.len() },
                modified_utc,
                cloud_only: is_cloud_only(attrs),
            });
        }
    }
    out
}

/// Extracts the official Windows Recycle Bin stock icon (empty or full) via `SHGetStockIconInfo`.
pub fn recycle_bin_icon(full: bool) -> Option<Pixels> {
    let mut info = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
    let id = if full { SIID_RECYCLERFULL } else { SIID_RECYCLER };
    if unsafe { SHGetStockIconInfo(id, SHGSI_ICON | SHGSI_LARGEICON, &mut info) }.is_err() || info.hIcon.is_invalid() {
        return None;
    }
    let px = image::from_hicon(info.hIcon);
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    px
}

/// Extracts an icon for a cloud-only OneDrive file using `SHGFI_USEFILEATTRIBUTES` so Windows
/// resolves the file-type icon strictly from its extension without ever hydrating the file.
pub fn safe_cloud_icon(path: &str, is_dir: bool) -> Option<Pixels> {
    let attrs = if is_dir { 0x10 } else { 0x80 }; // FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_NORMAL
    let mut info = SHFILEINFOW::default();
    let wp = HSTRING::from(path);
    let ok = unsafe {
        SHGetFileInfoW(
            &wp,
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(attrs),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if ok == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let px = image::from_hicon(info.hIcon);
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    px
}

/// Starts reactive `ReadDirectoryChangesW` watchers on user and public Desktop directories (`0%` idle CPU).
pub fn watch(post: Post<()>) {
    let mut dirs = Vec::new();
    if let Some(u) = user_desktop_dir() {
        dirs.push(u);
    }
    if let Some(p) = public_desktop_dir() {
        if !dirs.iter().any(|d| d.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            dirs.push(p);
        }
    }
    for (idx, dir) in dirs.into_iter().enumerate() {
        let post = post.clone();
        crate::util::thread(&format!("desktop-watch-{idx}"), move || watch_dir(&dir, post));
    }
}

fn watch_dir(dir: &Path, post: Post<()>) {
    let wpath = HSTRING::from(dir.as_os_str());
    let handle = unsafe { CreateFileW(&wpath, FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) };
    let Ok(h) = handle else { return };
    if h == INVALID_HANDLE_VALUE || h.is_invalid() {
        return;
    }
    let mut buf = vec![0u8; 8192];
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_LAST_WRITE;
    loop {
        let mut bytes = 0u32;
        let ok = unsafe { ReadDirectoryChangesW(h, buf.as_mut_ptr().cast(), buf.len() as u32, false, filter, Some(&mut bytes), None, None) };
        if ok.is_err() {
            break;
        }
        if bytes >= size_of::<FILE_NOTIFY_INFORMATION>() as u32 {
            let info = unsafe { &*(buf.as_ptr() as *const FILE_NOTIFY_INFORMATION) };
            let relevant = matches!(info.Action, FILE_ACTION_ADDED | FILE_ACTION_REMOVED | FILE_ACTION_MODIFIED | FILE_ACTION_RENAMED_OLD_NAME | FILE_ACTION_RENAMED_NEW_NAME);
            if relevant {
                // Coalesce burst writes briefly without polling.
                std::thread::sleep(Duration::from_millis(200));
                post(());
            }
        }
    }
    unsafe {
        let _ = CloseHandle(HANDLE(h.0));
    }
}

/// Opens Recycle Bin via `balam-files.exe shell:RecycleBinFolder` when Balam Files is enabled,
/// avoiding accidentally re-launching `explorer.exe` in True Shell Mode.
pub fn open_recycle_bin(use_balam_files: bool) {
    if use_balam_files {
        if let Some(exe) = crate::backup::files_exe_path() {
            let _ = std::process::Command::new(exe).arg("shell:RecycleBinFolder").spawn();
            return;
        }
    }
    crate::util::open("shell:RecycleBinFolder");
}

/// Pastes clipboard files (`CF_HDROP`) onto the user's Desktop (respecting Cut/Move vs Copy).
pub fn paste_files_to_desktop(owner_hwnd: isize) -> usize {
    let Some(dest_dir) = user_desktop_dir() else { return 0 };
    let Some((paths, is_cut)) = crate::clipboard::read_file_drop(owner_hwnd) else { return 0 };
    paste_paths_into_desktop(&paths, is_cut, &dest_dir)
}

/// Copies or moves `paths` into `dest_dir` (reused for clipboard paste and external drag & drop).
pub fn paste_paths_into_desktop(paths: &[String], is_cut: bool, dest_dir: &Path) -> usize {
    let mut pasted = 0usize;
    for src_s in paths {
        let src = Path::new(src_s);
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone());
        let ext = Path::new(&name).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let target = if src.is_dir() { unique_path(dest_dir, &name, "") } else { crate::shell_new::unique_new_path(dest_dir, &stem, &ext) };
        if src == target {
            continue;
        }
        let ok = if is_cut { std::fs::rename(src, &target).is_ok() || (copy_path_recursive(src, &target).is_ok() && remove_path_any(src).is_ok()) } else { copy_path_recursive(src, &target).is_ok() };
        if ok {
            pasted += 1;
        }
    }
    pasted
}

fn copy_path_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)?.flatten() {
            copy_path_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, dst).map(|_| ())
    }
}

fn remove_path_any(p: &Path) -> std::io::Result<()> {
    if p.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// Permanently deletes paths (`Shift+Delete` on Desktop).
pub fn delete_permanently(paths: &[String]) -> usize {
    let mut n = 0;
    for s in paths {
        if remove_path_any(Path::new(s)).is_ok() {
            n += 1;
        }
    }
    n
}

pub fn empty_recycle_bin() -> bool {
    unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 0).is_ok() }
}

fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let candidate = if ext.is_empty() { dir.join(stem) } else { dir.join(format!("{stem}.{ext}")) };
    if !candidate.exists() {
        return candidate;
    }
    for n in 2..=999 {
        let p = if ext.is_empty() { dir.join(format!("{stem} ({n})")) } else { dir.join(format!("{stem} ({n}).{ext}")) };
        if !p.exists() {
            return p;
        }
    }
    candidate
}

pub fn create_new_folder(base_name: &str) -> Option<PathBuf> {
    let dir = user_desktop_dir()?;
    let target = unique_path(&dir, base_name, "");
    std::fs::create_dir(&target).ok()?;
    Some(target)
}

pub fn create_new_text_file(base_name: &str) -> Option<PathBuf> {
    let dir = user_desktop_dir()?;
    let target = unique_path(&dir, base_name, "txt");
    std::fs::write(&target, b"").ok()?;
    Some(target)
}

/// Validates a new filename (no path traversal or invalid Windows filename characters) and renames in place.
pub fn rename_entry(old_path: &str, new_name: &str) -> Result<PathBuf, &'static str> {
    let clean = new_name.trim();
    if clean.is_empty() || clean == "." || clean == ".." || clean.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return Err("invalid file name");
    }
    let old = Path::new(old_path);
    let parent = old.parent().ok_or("missing parent directory")?;
    // Preserve `.lnk` extension when renaming desktop shortcuts.
    let final_name = if old.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) && !clean.to_ascii_lowercase().ends_with(".lnk") { format!("{clean}.lnk") } else { clean.to_string() };
    let target = parent.join(final_name);
    if target == old {
        return Ok(target);
    }
    if target.exists() {
        return Err("target already exists");
    }
    std::fs::rename(old, &target).map_err(|_| "rename failed")?;
    Ok(target)
}

pub fn show_properties(path: &str) -> bool {
    let file = HSTRING::from(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: w!("properties"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).is_ok() }
}

/// Compresses `path` into a sibling `.zip` archive using PowerShell `Compress-Archive` with strict `-LiteralPath` escaping.
pub fn compress_to_zip(path: &str) -> Option<PathBuf> {
    let src = Path::new(path);
    if !src.exists() {
        return None;
    }
    let parent = src.parent()?;
    let stem = src.file_stem()?.to_string_lossy();
    let dest = unique_path(parent, &stem, "zip");
    // Pass paths via environment variables to completely eliminate PowerShell string/command injection.
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "Compress-Archive -LiteralPath $env:BALAM_ZIP_SRC -DestinationPath $env:BALAM_ZIP_DST -Force"])
        .env("BALAM_ZIP_SRC", src)
        .env("BALAM_ZIP_DST", &dest)
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .ok()?;
    status.success().then_some(dest)
}

/// Extracts a `.zip` archive into a sibling folder using the pure-Rust Zip-Slip-safe extractor.
pub fn extract_zip_here(path: &str) -> Option<PathBuf> {
    let src = Path::new(path);
    if !src.exists() {
        return None;
    }
    let parent = src.parent()?;
    let stem = src.file_stem()?.to_string_lossy();
    let dest = unique_path(parent, &stem, "");
    std::fs::create_dir_all(&dest).ok()?;
    smooth_core::zip::extract_zip(src, &dest, |_, _| {}).ok()?;
    Some(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_entry_validates_filenames_and_rejects_traversal() {
        let dir = std::env::temp_dir().join(format!("balam-desktop-fs-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let orig = dir.join("hello.txt");
        std::fs::write(&orig, b"hi").unwrap();

        for bad in ["", "..", "../escape.txt", r"sub\file.txt", "a:b", "bad*name"] {
            assert!(rename_entry(&orig.to_string_lossy(), bad).is_err(), "{bad}");
        }
        let moved = rename_entry(&orig.to_string_lossy(), "renamed.txt").expect("valid rename");
        assert!(moved.exists());
        assert!(!orig.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
