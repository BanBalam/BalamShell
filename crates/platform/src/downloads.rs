//! Native download & transfer monitor combining 3 zero-extension sources:
//! 1. `ReadDirectoryChangesW` on `%USERPROFILE%\Downloads` (+ read-only browser SQLite `History` lookup).
//! 2. `ReadDirectoryChangesW` on Steam `steamapps` (`appmanifest_*.acf`).
//! 3. `ITaskbarList3` progress updates forwarded from Win32 installers.
//!
//! Uses 0% CPU when no downloads or transfers are active.
use crate::Post;
use smooth_core::activity::{
    clean_download_name, parse_steam_content_log, parse_steam_manifest_raw, parse_steam_manifest_with_log, Source, SteamLogState, Tracker, Transfer, TransferUpdate, STALE_TIMEOUT_MS,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows::core::HSTRING;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{GetProcessIoCounters, OpenProcess, IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION};

#[derive(Clone, Debug)]
pub enum Cmd {
    /// Progress reported by a Win32 installer via `ITaskbarList3` (`None` clears it).
    TaskbarProgress { hwnd: isize, title: String, progress: Option<f32> },
    /// Enable or pause reporting when the user toggles the downloads island Off/On.
    Enabled(bool),
}

enum Ev {
    Cmd(Cmd),
    DownloadsChanged,
    SteamChanged,
}

fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")).filter(|p| p.is_dir())
}

fn is_temp_download(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".crdownload") || lower.ends_with(".part") || lower.ends_with(".tmp") || lower.ends_with(".download")
}

fn watch_directory(dir: PathBuf, filter: fn(&str) -> bool, notify: Sender<Ev>, ev: fn() -> Ev) {
    crate::util::thread("dir-watch", move || unsafe {
        let Ok(h) = CreateFileW(&HSTRING::from(dir.as_os_str()), FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None)
        else {
            return;
        };
        let mut buf = [0u8; 8192];
        loop {
            let mut bytes = 0u32;
            let ok = ReadDirectoryChangesW(
                h,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE,
                Some(&mut bytes),
                None,
                None,
            );
            if ok.is_err() {
                break;
            }
            if bytes == 0 {
                continue;
            }
            let mut hit = false;
            let mut off = 0usize;
            while off + size_of::<FILE_NOTIFY_INFORMATION>() <= bytes as usize {
                let info = &*(buf.as_ptr().add(off) as *const FILE_NOTIFY_INFORMATION);
                let _action: FILE_ACTION = info.Action;
                let len = (info.FileNameLength as usize / 2).min(260);
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(info.FileName.as_ptr(), len));
                if filter(&name) {
                    hit = true;
                    break;
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                off += info.NextEntryOffset as usize;
            }
            if hit && notify.send(ev()).is_err() {
                break;
            }
        }
        let _ = CloseHandle(h);
    });
}

fn browser_history_hints() -> Vec<(String, u64, Source)> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return vec![] };
    let candidates = [
        (local.join(r"Microsoft\Edge\User Data\Default\History"), Source::Edge),
        (local.join(r"BraveSoftware\Brave-Browser\User Data\Default\History"), Source::Brave),
        (local.join(r"Google\Chrome\User Data\Default\History"), Source::Chrome),
    ];
    let mut out = vec![];
    for (path, source) in candidates {
        if !path.is_file() {
            continue;
        }
        if let Some(db) = crate::sqlite::Db::open(&path) {
            if let Some(rows) = db.rows(c"SELECT current_path, target_path, total_bytes FROM downloads WHERE state = 0 ORDER BY start_time DESC LIMIT 8", 0) {
                for r in rows {
                    if r.len() >= 3 {
                        let total = r[2].parse::<u64>().unwrap_or(0);
                        for p in [&r[0], &r[1]] {
                            if let Some(name) = Path::new(p).file_name().and_then(|s| s.to_str()) {
                                out.push((name.to_ascii_lowercase(), total, source));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

fn scan_downloads_folder(dir: &Path, tracker: &mut Tracker, now_ms: u64) {
    let mut live_ids = vec![];
    let mut active_files = vec![];
    let now_sys = SystemTime::now();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_temp_download(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let fresh = meta.modified().ok().and_then(|m| now_sys.duration_since(m).ok()).is_none_or(|d| d.as_secs() <= 15);
        if !fresh {
            continue;
        }
        active_files.push((name, meta.len()));
    }
    if active_files.is_empty() {
        tracker.retain_prefix("dl:", &[]);
        return;
    }
    let hints = browser_history_hints();
    for (name, len) in active_files {
        let lower = name.to_ascii_lowercase();
        let clean = clean_download_name(&name);
        let clean_lower = clean.to_ascii_lowercase();
        let hint = hints.iter().find(|(h, _, _)| *h == lower || *h == clean_lower);
        let source = hint.map(|h| h.2).unwrap_or_else(|| {
            if lower.ends_with(".part") {
                Source::Firefox
            } else if lower.ends_with(".crdownload") {
                Source::Edge
            } else {
                Source::Other
            }
        });
        let total = hint.map(|h| h.1).filter(|&t| t > 0);
        let id = format!("dl:{clean_lower}");
        live_ids.push(id.clone());
        tracker.upsert(TransferUpdate { id, title: clean, source, done: len, total, speed_bps: None, progress: None, finished: false }, now_ms);
    }
    tracker.retain_prefix("dl:", &live_ids);
}

/// Real-time interpolation anchor for one active Steam AppID between `appmanifest_*.acf` flushes.
struct SteamAnchor {
    base_done: u64,
    total: u64,
    base_write_io: u64,
    write_to_dl_ratio: f64,
    last_write_io: u64,
    last_ms: u64,
    shown_done: u64,
}

/// Checks if `steam.exe` is currently running and sums its total `WriteTransferCount` bytes.
/// Returns `None` when Steam is not running, guaranteeing downloads clear immediately on close.
fn steam_process_write_io() -> Option<u64> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut total_write = 0u64;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("steam.exe") {
                    found = true;
                    if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID) {
                        let mut io = IO_COUNTERS::default();
                        if GetProcessIoCounters(h, &mut io).is_ok() {
                            total_write = total_write.saturating_add(io.WriteTransferCount);
                        }
                        let _ = CloseHandle(h);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found.then_some(total_write)
    }
}

fn read_steam_content_log(libs: &[PathBuf]) -> Option<SteamLogState> {
    use std::io::{Read, Seek, SeekFrom};
    for lib in libs {
        let log = lib.join("logs").join("content_log.txt");
        let Ok(mut f) = std::fs::File::open(&log) else { continue };
        let Ok(meta) = f.metadata() else { continue };
        let len = meta.len();
        let start = len.saturating_sub(65_536);
        if f.seek(SeekFrom::Start(start)).is_ok() {
            let mut buf = Vec::with_capacity((len - start) as usize);
            if f.read_to_end(&mut buf).is_ok() {
                return Some(parse_steam_content_log(&String::from_utf8_lossy(&buf)));
            }
        }
    }
    None
}

fn scan_steam_libs(libs: &[PathBuf], tracker: &mut Tracker, anchors: &mut HashMap<String, SteamAnchor>, now_ms: u64) {
    let Some(write_io) = steam_process_write_io() else {
        anchors.clear();
        tracker.retain_prefix("steam:", &[]);
        return;
    };
    let log_state = read_steam_content_log(libs);
    let log_rate = log_state.as_ref().and_then(|s| s.rate_bps);
    let mut live_ids = vec![];
    for lib in libs {
        let dir = lib.join("steamapps");
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            let appid = name.strip_prefix("appmanifest_").and_then(|s| s.strip_suffix(".acf")).unwrap_or("");
            let log_app = log_state.as_ref().and_then(|s| s.apps.get(appid));
            let Some(mut upd) = parse_steam_manifest_with_log(&text, log_app, log_rate) else {
                continue;
            };
            let total = upd.total.unwrap_or(0);
            if total == 0 {
                continue;
            }
            let raw = parse_steam_manifest_raw(&text);
            let default_ratio = match raw.as_ref() {
                Some(m) if m.dl_total > 0 && m.dl_done < m.dl_total && m.stage_total > 0 => (m.dl_total as f64 / m.stage_total as f64).clamp(0.15, 1.0),
                _ => 1.0,
            };
            let preallocating = log_app.is_some_and(|l| l.preallocating);

            let anchor = anchors.entry(upd.id.clone()).or_insert_with(|| SteamAnchor {
                base_done: upd.done,
                total,
                base_write_io: write_io,
                write_to_dl_ratio: default_ratio,
                last_write_io: write_io,
                last_ms: now_ms,
                shown_done: upd.done,
            });

            if anchor.total != total {
                // Phase switched (e.g., Download -> Staging) or new update size: re-anchor cleanly.
                *anchor = SteamAnchor { base_done: upd.done, total, base_write_io: write_io, write_to_dl_ratio: default_ratio, last_write_io: write_io, last_ms: now_ms, shown_done: upd.done };
            } else if upd.done > anchor.base_done {
                // Steam flushed a fresh real BytesDownloaded checkpoint to .acf: re-calibrate ratio & snap!
                let acf_delta = (upd.done - anchor.base_done) as f64;
                let io_delta = write_io.saturating_sub(anchor.base_write_io) as f64;
                if io_delta >= 1_048_576.0 {
                    let measured = (acf_delta / io_delta).clamp(0.10, 1.25);
                    anchor.write_to_dl_ratio = anchor.write_to_dl_ratio * 0.4 + measured * 0.6;
                }
                anchor.base_done = upd.done;
                anchor.base_write_io = write_io;
                anchor.shown_done = anchor.shown_done.max(upd.done).min(total.saturating_sub(1));
            }

            let dt_ms = now_ms.saturating_sub(anchor.last_ms);
            let step_io = write_io.saturating_sub(anchor.last_write_io);
            let live_speed = if !preallocating && dt_ms >= 250 {
                let io_speed = (step_io as f64 * anchor.write_to_dl_ratio) * 1000.0 / dt_ms as f64;
                if io_speed > 1024.0 {
                    Some(io_speed)
                } else {
                    log_rate.or(Some(0.0))
                }
            } else {
                log_rate
            };

            if !preallocating {
                let since_anchor_io = write_io.saturating_sub(anchor.base_write_io);
                let est_delta = (since_anchor_io as f64 * anchor.write_to_dl_ratio) as u64;
                let est_done = anchor.base_done.saturating_add(est_delta).min(total.saturating_sub(1));
                anchor.shown_done = anchor.shown_done.max(est_done).min(total.saturating_sub(1));
            }
            anchor.last_write_io = write_io;
            anchor.last_ms = now_ms;

            upd.done = anchor.shown_done;
            upd.speed_bps = live_speed;
            live_ids.push(upd.id.clone());
            tracker.upsert(upd, now_ms);
        }
    }
    anchors.retain(|id, _| live_ids.contains(id));
    tracker.retain_prefix("steam:", &live_ids);
}

/// Starts the background downloads & transfers monitor. Sleeps at 0% CPU when idle.
pub fn start(post: Post<Vec<Transfer>>) -> Sender<Cmd> {
    let (cmd_tx, cmd_rx) = channel::<Cmd>();
    let (ev_tx, ev_rx) = channel::<Ev>();

    // Forward Cmds into the unified event loop.
    let fwd = ev_tx.clone();
    crate::util::thread("dl-cmd", move || {
        while let Ok(c) = cmd_rx.recv() {
            if fwd.send(Ev::Cmd(c)).is_err() {
                break;
            }
        }
    });

    // Source 1: %USERPROFILE%\Downloads watcher.
    let dl_dir = downloads_dir();
    if let Some(dir) = dl_dir.clone() {
        watch_directory(dir, is_temp_download, ev_tx.clone(), || Ev::DownloadsChanged);
    }

    // Source 2: Steam steamapps & logs watchers.
    let steam_libs = crate::apps::steam_libs();
    for lib in &steam_libs {
        let dir = lib.join("steamapps");
        if dir.is_dir() {
            watch_directory(dir, |n| n.starts_with("appmanifest_") && n.ends_with(".acf"), ev_tx.clone(), || Ev::SteamChanged);
        }
        let logs = lib.join("logs");
        if logs.is_dir() {
            watch_directory(logs, |n| n.eq_ignore_ascii_case("content_log.txt"), ev_tx.clone(), || Ev::SteamChanged);
        }
    }

    // Coordinator loop: blocks indefinitely when idle, refreshes every 900ms only while transfers are active.
    crate::util::thread("downloads", move || {
        let origin = Instant::now();
        let now_ms = || origin.elapsed().as_millis() as u64;
        let mut tracker = Tracker::new();
        let mut steam_anchors: HashMap<String, SteamAnchor> = HashMap::new();
        let mut enabled = true;
        let mut last: Vec<Transfer> = vec![];
        if !steam_libs.is_empty() {
            scan_steam_libs(&steam_libs, &mut tracker, &mut steam_anchors, now_ms());
            let initial = tracker.list();
            if !initial.is_empty() {
                last = initial.clone();
                post(initial);
            }
        }
        loop {
            let msg = if tracker.is_empty() { ev_rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { ev_rx.recv_timeout(Duration::from_millis(900)) };
            let t = now_ms();
            match msg {
                Ok(Ev::Cmd(Cmd::Enabled(on))) => {
                    enabled = on;
                    if !on {
                        tracker = Tracker::new();
                        steam_anchors.clear();
                    }
                }
                Ok(Ev::Cmd(Cmd::TaskbarProgress { hwnd, title, progress })) => {
                    if enabled {
                        let id = format!("tb:{hwnd}");
                        match progress {
                            Some(p) if p < 0.999 => tracker
                                .upsert(TransferUpdate { id, title, source: Source::Installer, done: (p * 1000.0) as u64, total: Some(1000), speed_bps: None, progress: Some(p), finished: false }, t),
                            _ => tracker.remove(&id),
                        }
                    }
                }
                Ok(Ev::DownloadsChanged) if enabled => {
                    if let Some(dir) = &dl_dir {
                        scan_downloads_folder(dir, &mut tracker, t);
                    }
                }
                Ok(Ev::SteamChanged) if enabled => scan_steam_libs(&steam_libs, &mut tracker, &mut steam_anchors, t),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) if enabled => {
                    if let Some(dir) = &dl_dir {
                        scan_downloads_folder(dir, &mut tracker, t);
                    }
                    if !steam_libs.is_empty() {
                        scan_steam_libs(&steam_libs, &mut tracker, &mut steam_anchors, t);
                    }
                    tracker.prune(t, STALE_TIMEOUT_MS);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let current = if enabled { tracker.list() } else { vec![] };
            if current != last {
                last = current.clone();
                post(current);
            }
        }
    });

    cmd_tx
}
