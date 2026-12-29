//! Minimal, zero-dependency Win32 FFI surface for `balam-launcher.exe`.
//! Never touches `Progman`, `WorkerW`, wallpaper, desktop icons, `SPI_SETWORKAREA`, or `HKLM\...\Winlogon`.
use crate::policy::{is_boot_trim_target, is_redundant_aux_process, render_scheduled_task_xml, winlogon_shell_altered, TASK_NAME};
use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub type Handle = *mut c_void;
pub type Hwnd = *mut c_void;
pub type Hkey = *mut c_void;

pub const INVALID_HANDLE: Handle = -1isize as Handle;
pub const HKEY_CURRENT_USER: Hkey = 0x8000_0001usize as Hkey;
pub const KEY_READ: u32 = 0x0002_0019;
pub const KEY_SET_VALUE: u32 = 0x0000_0002;
pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_ALREADY_EXISTS: u32 = 183;
pub const WAIT_OBJECT_0: u32 = 0;
pub const INFINITE: u32 = 0xFFFF_FFFF;
pub const EVENT_MODIFY_STATE: u32 = 0x0002;
pub const SYNCHRONIZE: u32 = 0x0010_0000;
pub const PROCESS_TERMINATE: u32 = 0x0001;
pub const PROCESS_SET_QUOTA: u32 = 0x0100;
pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
pub const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
pub const DETACHED_PROCESS: u32 = 0x0000_0008;
pub const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;
pub const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNA: i32 = 8;
pub const ABM_GETSTATE: u32 = 0x0000_0004;
pub const ABM_SETSTATE: u32 = 0x0000_000A;
pub const ABS_AUTOHIDE: usize = 0x0000_0001;
pub const ABS_ALWAYSONTOP: usize = 0x0000_0002;
pub const MONITOR_DEFAULTTONEAREST: u32 = 2;

const WINLOGON_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: u32,
}

#[repr(C)]
struct AppBarData {
    cb_size: u32,
    hwnd: Hwnd,
    callback_message: u32,
    edge: u32,
    rc: Rect,
    lparam: isize,
}

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[link(name = "kernel32")]
extern "system" {
    fn CloseHandle(h: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn GetCurrentProcessId() -> u32;
    fn GetLastError() -> u32;
    fn SetPriorityClass(h_process: Handle, dw_priority_class: u32) -> i32;
    fn SetProcessWorkingSetSize(h_process: Handle, min: usize, max: usize) -> i32;
    fn K32EmptyWorkingSet(h_process: Handle) -> i32;
    fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> Handle;
    fn CreateEventW(attrs: *const c_void, manual_reset: i32, initial_state: i32, name: *const u16) -> Handle;
    fn OpenEventW(desired_access: u32, inherit: i32, name: *const u16) -> Handle;
    fn SetEvent(h_event: Handle) -> i32;
    fn ResetEvent(h_event: Handle) -> i32;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: *const Handle, wait_all: i32, ms: u32) -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn TerminateProcess(h: Handle, exit_code: u32) -> i32;
    fn QueryFullProcessImageNameW(h: Handle, flags: u32, exe_name: *mut u16, size: *mut u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snap: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snap: Handle, entry: *mut ProcessEntry32W) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
    fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn ShowWindowAsync(hwnd: Hwnd, cmd: i32) -> i32;
    fn GetForegroundWindow() -> Hwnd;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    fn GetClassNameW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> Handle;
    fn GetMonitorInfoW(hmon: Handle, info: *mut MonitorInfo) -> i32;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn SHAppBarMessage(msg: u32, data: *mut AppBarData) -> usize;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(hkey: Hkey, subkey: *const u16, opts: u32, sam: u32, out: *mut Hkey) -> u32;
    fn RegQueryValueExW(hkey: Hkey, name: *const u16, reserved: *mut u32, kind: *mut u32, data: *mut u8, len: *mut u32) -> u32;
    fn RegDeleteValueW(hkey: Hkey, name: *const u16) -> u32;
    fn RegCloseKey(hkey: Hkey) -> u32;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BALAM_HOME") {
        return PathBuf::from(p);
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("BalamShell")
}

fn taskbar_note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

pub fn set_self_priority(above_normal: bool) {
    let class = if above_normal { ABOVE_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS };
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), class);
    }
}

pub fn trim_self_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn acquire_singleton(name: &str) -> Option<Handle> {
    let wn = wide(name);
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, wn.as_ptr());
        if h.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return None;
        }
        Some(h)
    }
}

pub fn create_event(name: &str, manual_reset: bool) -> Option<Handle> {
    let wn = wide(name);
    let h = unsafe { CreateEventW(std::ptr::null(), i32::from(manual_reset), 0, wn.as_ptr()) };
    (!h.is_null()).then_some(h)
}

pub fn reset_event(h: Handle) {
    unsafe {
        let _ = ResetEvent(h);
    }
}

pub fn signal_named_event(name: &str) -> bool {
    let wn = wide(name);
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wn.as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = SetEvent(h) != 0;
        let _ = CloseHandle(h);
        ok
    }
}

pub fn wait_single(h: Handle, timeout_ms: u32) -> u32 {
    unsafe { WaitForSingleObject(h, timeout_ms) }
}

pub fn wait_either(a: Handle, b: Handle, timeout_ms: u32) -> u32 {
    let pair = [a, b];
    unsafe { WaitForMultipleObjects(2, pair.as_ptr(), 0, timeout_ms) }
}

pub fn close_handle(h: Handle) {
    if !h.is_null() && h != INVALID_HANDLE {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

fn reg_read_sz(root: Hkey, subkey: &str, value: &str) -> Option<String> {
    let wk = wide(subkey);
    let wv = wide(value);
    let mut hk: Hkey = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(root, wk.as_ptr(), 0, KEY_READ, &mut hk) != ERROR_SUCCESS {
            return None;
        }
        let mut kind = 0u32;
        let mut bytes = 0u32;
        if RegQueryValueExW(hk, wv.as_ptr(), std::ptr::null_mut(), &mut kind, std::ptr::null_mut(), &mut bytes) != ERROR_SUCCESS || bytes == 0 || bytes > 16_384 {
            let _ = RegCloseKey(hk);
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
        let ok = RegQueryValueExW(hk, wv.as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr().cast(), &mut bytes) == ERROR_SUCCESS;
        let _ = RegCloseKey(hk);
        if !ok {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn reg_delete_value(root: Hkey, subkey: &str, value: &str) -> bool {
    let wk = wide(subkey);
    let wv = wide(value);
    let mut hk: Hkey = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(root, wk.as_ptr(), 0, KEY_SET_VALUE, &mut hk) != ERROR_SUCCESS {
            return false;
        }
        let ok = RegDeleteValueW(hk, wv.as_ptr()) == ERROR_SUCCESS;
        let _ = RegCloseKey(hk);
        ok
    }
}

/// Ensures `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` is NOT overridden
/// (so Windows boots native `explorer.exe` cleanly with zero grey screen). Never touches `HKLM`.
pub fn ensure_winlogon_native() -> bool {
    let current = reg_read_sz(HKEY_CURRENT_USER, WINLOGON_KEY, "Shell");
    if winlogon_shell_altered(current.as_deref()) {
        return reg_delete_value(HKEY_CURRENT_USER, WINLOGON_KEY, "Shell");
    }
    true
}

fn process_image_path(pid: u32) -> Option<String> {
    if pid <= 4 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Finds Explorer's native taskbars (`Shell_TrayWnd` and `Shell_SecondaryTrayWnd`), ignoring Balam's own proxy.
pub fn explorer_taskbars() -> Vec<Hwnd> {
    let mut out = Vec::new();
    let self_pid = unsafe { GetCurrentProcessId() };
    for cls in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let wcls = wide(cls);
        let mut after: Hwnd = std::ptr::null_mut();
        loop {
            let h = unsafe { FindWindowExW(std::ptr::null_mut(), after, wcls.as_ptr(), std::ptr::null()) };
            if h.is_null() {
                break;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if pid != 0 && pid != self_pid && process_image_path(pid).is_some_and(|p| p.to_ascii_lowercase().ends_with(r"\explorer.exe")) {
                out.push(h);
            }
            after = h;
        }
    }
    out
}

fn appbar_data(hwnd: Hwnd, lparam: isize) -> AppBarData {
    AppBarData { cb_size: size_of::<AppBarData>() as u32, hwnd, callback_message: 0, edge: 0, rc: Rect::default(), lparam }
}

/// Hides `Shell_TrayWnd` and `Shell_SecondaryTrayWnd` immediately at startup to prevent taskbar flicker,
/// recording the original AppBar state in `taskbar.txt` so it can always be restored cleanly.
pub fn hide_native_taskbars_now() -> bool {
    let bars = explorer_taskbars();
    if bars.is_empty() {
        return false;
    }
    let note = taskbar_note();
    if !note.exists() {
        let mut d = appbar_data(std::ptr::null_mut(), 0);
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) } as u32;
        if let Some(parent) = note.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&note, state.to_string());
    }
    for &h in &bars {
        unsafe {
            if IsWindowVisible(h) != 0 {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
    if let Some(&first) = bars.first() {
        let mut d = appbar_data(first, ABS_AUTOHIDE as isize);
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut d);
        }
    }
    for &h in &bars {
        unsafe {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
    true
}

/// Restores `Shell_TrayWnd` and `Shell_SecondaryTrayWnd` cleanly to their saved (or default always-on-top) state.
pub fn restore_native_taskbars() {
    let bars = explorer_taskbars();
    if bars.is_empty() {
        return;
    }
    let note = taskbar_note();
    let saved_state = std::fs::read_to_string(&note).ok().and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(ABS_ALWAYSONTOP);
    for &h in &bars {
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNA);
        }
    }
    if let Some(&first) = bars.first() {
        let mut d = appbar_data(first, saved_state as isize);
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut d);
        }
    }
    let _ = std::fs::remove_file(&note);
    for &h in &bars {
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNA);
        }
    }
}

/// Waits briefly for Explorer's `Shell_TrayWnd` at cold-boot logon and hides it the millisecond it appears.
pub fn wait_and_hide_native_taskbar(timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if hide_native_taskbars_now() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Sends a graceful Quit message (`Call::Quit = 2`) to any running `balam-shell.exe` host window.
pub fn quit_running_balam_shell() -> Option<u32> {
    let wcls = wide("BalamShellHost");
    let h = unsafe { FindWindowExW(std::ptr::null_mut(), std::ptr::null_mut(), wcls.as_ptr(), std::ptr::null()) };
    if h.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    let msg_name = wide("BalamShellCall");
    let msg = unsafe { RegisterWindowMessageW(msg_name.as_ptr()) };
    if msg != 0 {
        unsafe {
            let _ = PostMessageW(h, msg, 2, 0);
        }
    }
    (pid != 0).then_some(pid)
}

pub fn wait_pid_exit(pid: u32, timeout: Duration) -> bool {
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return true;
        }
        let done = WaitForSingleObject(h, timeout.as_millis().min(u32::MAX as u128) as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(h);
        done
    }
}

/// Returns `true` when a foreground user app or game covers its entire monitor (anti-stutter guard).
pub fn is_fullscreen_app_active() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || IsWindowVisible(fg) == 0 {
            return false;
        }
        let mut cls_buf = [0u16; 128];
        let len = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32).max(0) as usize;
        let cls = String::from_utf16_lossy(&cls_buf[..len]);
        if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "BalamShell" | "BalamShellHost") {
            return false;
        }
        let mut wr = Rect::default();
        if GetWindowRect(fg, &mut wr) == 0 {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if hmon.is_null() {
            return false;
        }
        let mut mi = MonitorInfo { cb_size: size_of::<MonitorInfo>() as u32, rc_monitor: Rect::default(), rc_work: Rect::default(), dw_flags: 0 };
        if GetMonitorInfoW(hmon, &mut mi) == 0 {
            return false;
        }
        let m = mi.rc_monitor;
        wr.left <= m.left && wr.top <= m.top && wr.right >= m.right && wr.bottom >= m.bottom
    }
}

struct ProcRow {
    pid: u32,
    ppid: u32,
    exe: String,
}

fn snapshot_processes() -> Vec<ProcRow> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE {
            return out;
        }
        let mut entry: ProcessEntry32W = std::mem::zeroed();
        entry.dw_size = size_of::<ProcessEntry32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(entry.sz_exe_file.len());
                let exe = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
                out.push(ProcRow { pid: entry.th32_process_id, ppid: entry.th32_parent_process_id, exe });
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Closes ONLY safe redundant auxiliary Windows processes replaced by Balam Shell (`Widgets.exe`,
/// `WidgetService.exe`, `CrossDeviceResume.exe`, and Widgets-owned `msedgewebview2.exe`).
/// Never touches `explorer.exe`, desktop icons, shortcuts, or Windows Security.
pub fn close_redundant_aux_processes() -> usize {
    let procs = snapshot_processes();
    let by_pid: HashMap<u32, &str> = procs.iter().map(|p| (p.pid, p.exe.as_str())).collect();
    let mut closed = 0usize;
    for p in &procs {
        if p.pid <= 4 {
            continue;
        }
        let parent = by_pid.get(&p.ppid).copied();
        if is_redundant_aux_process(&p.exe, parent) {
            unsafe {
                let h = OpenProcess(PROCESS_TERMINATE, 0, p.pid);
                if !h.is_null() {
                    if TerminateProcess(h, 0) != 0 {
                        closed += 1;
                    }
                    let _ = CloseHandle(h);
                }
            }
        }
    }
    closed
}

/// Executes a single gentle `EmptyWorkingSet` pass across resident native shell hosts
/// (`explorer.exe`, `StartMenuExperienceHost.exe`, `ShellExperienceHost.exe`, `SearchHost.exe`,
/// `TextInputHost.exe`) right after startup settles. Automatically skipped if a fullscreen app
/// or game is active to guarantee zero micro-stutters.
pub fn trim_native_shell_once() -> usize {
    if is_fullscreen_app_active() {
        return 0;
    }
    let procs = snapshot_processes();
    let mut trimmed = 0usize;
    for p in &procs {
        if p.pid <= 4 || !is_boot_trim_target(&p.exe) {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, 0, p.pid);
            if !h.is_null() {
                if K32EmptyWorkingSet(h) != 0 {
                    trimmed += 1;
                }
                let _ = CloseHandle(h);
            }
        }
    }
    trim_self_working_set();
    trimmed
}

fn current_user_id() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    if domain.is_empty() || domain.eq_ignore_ascii_case(&user) {
        user
    } else {
        format!(r"{domain}\{user}")
    }
}

/// Registers the zero-delay `AtLogOn` Scheduled Task (`Priority = 4`, no time limit) for `launcher_exe`,
/// removes legacy delayed `HKCU\...\Run` entries, and guarantees `HKCU\...\Winlogon\Shell` is native.
pub fn register_logon_task(launcher_exe: &Path) -> Result<(), String> {
    ensure_winlogon_native();
    // Remove legacy Run entries so Windows does not launch Balam Shell twice with Startup delay.
    for val in ["Balam Shell", "BalamShell"] {
        reg_delete_value(HKEY_CURRENT_USER, RUN_KEY, val);
        reg_delete_value(HKEY_CURRENT_USER, APPROVED_RUN_KEY, val);
    }
    let xml = render_scheduled_task_xml(&launcher_exe.to_string_lossy(), &current_user_id());
    let mut utf16: Vec<u8> = Vec::with_capacity(2 + xml.len() * 2);
    utf16.extend_from_slice(&[0xFF, 0xFE]); // UTF-16 LE BOM required by schtasks /XML
    for u in xml.encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    let tmp = std::env::temp_dir().join(format!("balam-task-{}.xml", std::process::id()));
    std::fs::write(&tmp, &utf16).map_err(|e| format!("write task xml: {e}"))?;
    let out = Command::new("schtasks.exe").args(["/Create", "/TN", TASK_NAME, "/XML"]).arg(&tmp).arg("/F").creation_flags(CREATE_NO_WINDOW).output();
    let _ = std::fs::remove_file(&tmp);
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Removes the `BalamShellAutostart` Scheduled Task cleanly.
pub fn unregister_logon_task() -> bool {
    Command::new("schtasks.exe").args(["/Delete", "/TN", TASK_NAME, "/F"]).creation_flags(CREATE_NO_WINDOW).status().is_ok_and(|s| s.success())
}

/// Ensures `explorer.exe` is running (never kills it; only starts it if absent during emergency restore).
pub fn ensure_explorer_running() {
    if !explorer_taskbars().is_empty() {
        return;
    }
    let explorer = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("explorer.exe");
    let _ = Command::new(explorer).creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS).spawn();
}
