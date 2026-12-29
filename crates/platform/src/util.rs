//! Small helpers shared by the other modules.
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}
pub fn id(h: HWND) -> isize {
    h.0 as isize
}
/// Text of a fixed-size, zero-terminated buffer.
pub fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}
/// Take over a string allocated by COM.
pub fn take(p: PWSTR) -> String {
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// `%LOCALAPPDATA%\BalamShell`, or `BALAM_HOME` for tests and portable use.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BALAM_HOME") {
        return p.into();
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("BalamShell")
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
const EPOCH: i64 = 11_644_473_600;
/// Seconds of local time for a moment in UTC, daylight saving included.
pub fn to_local(utc: i64) -> i64 {
    unsafe {
        let t = ((utc + EPOCH) * 10_000_000) as u64;
        let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut s, mut l, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        if FileTimeToSystemTime(&ft, &mut s).is_err() || SystemTimeToTzSpecificLocalTime(None, &s, &mut l).is_err() || SystemTimeToFileTime(&l, &mut out).is_err() {
            return utc;
        }
        ((out.dwHighDateTime as u64) << 32 | out.dwLowDateTime as u64) as i64 / 10_000_000 - EPOCH
    }
}
pub fn local_now() -> i64 {
    to_local(now())
}

pub fn reg_u32(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.is_ok().then_some(v)
}
pub fn reg_bytes(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    unsafe {
        let mut n = 0u32;
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, None, Some(&mut n)).ok().ok()?;
        let mut v = vec![0u8; n as usize];
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, Some(v.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        v.truncate(n as usize);
        Some(v)
    }
}
/// The names of the keys under a key.
pub fn reg_keys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            // No key has a longer name.
            let (mut b, mut n) = ([0u16; 256], 256);
            while RegEnumKeyExW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = 256;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
pub fn reg_text(root: HKEY, path: &str, name: &str) -> Option<String> {
    let b = reg_bytes(root, path, name)?;
    Some(text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
}
/// Live host backdrop blur requires Windows 11 (build 22000+).
pub fn win11() -> bool {
    reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.parse::<u32>().ok()).is_some_and(|b| b >= 22000)
}
/// Wait until Windows' desktop shell and DWM finish initializing at sign-in (`Local\ShellReadyEvent`).
/// Returns immediately (~10 us) once Explorer is already running; avoids binding an early
/// `DesktopWindowTarget` to a dead black `HostBackdropBrush` during cold-boot logon.
pub fn wait_shell_ready(timeout: std::time::Duration) {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        unsafe {
            if let Ok(ev) = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\ShellReadyEvent")) {
                let left = deadline.saturating_duration_since(std::time::Instant::now()).as_millis().min(u32::MAX as u128) as u32;
                let _ = WaitForSingleObject(ev, left);
                let _ = CloseHandle(ev);
                return;
            }
            let dwm_ok = windows::Win32::Graphics::Dwm::DwmIsCompositionEnabled().is_ok_and(|b| b.as_bool());
            let tray_ok = FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|h| !h.0.is_null());
            if dwm_ok && tray_ok {
                return;
            }
        }
        if std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Wait until Desktop Window Manager composition is active at cold-boot logon in True Shell Mode
/// (where `explorer.exe` and `Shell_TrayWnd` do not exist yet).
pub fn wait_dwm_ready(timeout: std::time::Duration) {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if unsafe { windows::Win32::Graphics::Dwm::DwmIsCompositionEnabled().is_ok_and(|b| b.as_bool()) } {
            return;
        }
        if std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Resolves a Windows Known Folder (`FOLDERID_Desktop`, `FOLDERID_Documents`, etc.), automatically
/// honoring OneDrive Known Folder Move and user-relocated library paths.
pub fn known_folder(id: &windows::core::GUID) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        path.map(std::path::PathBuf::from).filter(|p| p.is_dir())
    }
}

pub fn desktop_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Desktop).or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Desktop")).filter(|p| p.is_dir()))
}
pub fn public_desktop_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_PublicDesktop).or_else(|| std::env::var_os("PUBLIC").map(|p| std::path::PathBuf::from(p).join("Desktop")).filter(|p| p.is_dir()))
}
pub fn downloads_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads).or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Downloads")).filter(|p| p.is_dir()))
}
pub fn documents_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Documents).or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Documents")).filter(|p| p.is_dir()))
}
pub fn pictures_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures).or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Pictures")).filter(|p| p.is_dir()))
}
pub fn videos_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Videos).or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Videos")).filter(|p| p.is_dir()))
}
pub fn music_dir() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Music).or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Music")).filter(|p| p.is_dir()))
}
pub fn reg_set_text(root: HKEY, path: &str, name: &str, value: &str) -> Result<()> {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2).ok() }
}
pub fn reg_set_u32(root: HKEY, path: &str, name: &str, value: u32) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const _ as _), 4).ok() }
}
pub fn reg_set_bytes(root: HKEY, path: &str, name: &str, value: &[u8]) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_BINARY.0, Some(value.as_ptr() as _), value.len() as u32).ok() }
}
pub fn reg_delete(root: HKEY, path: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name));
    }
}

/// Removes a key and everything in it.
pub fn reg_delete_tree(root: HKEY, path: &str) {
    unsafe {
        let _ = RegDeleteTreeW(root, &HSTRING::from(path));
    }
}
/// The old eight-letter form of a path, which has no spaces; the path itself where there is none.
pub fn short_path(p: &std::path::Path) -> String {
    let mut b = [0u16; 1024];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(p.as_os_str()), Some(&mut b)) } as usize;
    let long = p.to_string_lossy();
    if n == 0 || n >= b.len() || !long.contains(' ') {
        long.into_owned()
    } else {
        text(&b[..n])
    }
}

/// Whether decimals are written with a comma, as the region settings of Windows have it.
pub fn decimal_comma() -> bool {
    reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sDecimal").is_some_and(|d| d == ",")
}

/// Choices the user made in Windows that the shell follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLook {
    pub dark: bool,
    pub transparency: bool,
    pub animations: bool,
    pub h24: bool,
    /// The language Windows is in, one of `i18n::locales`.
    pub language: &'static str,
    /// The accent colour of Windows as `0xrrggbb`. Programs with moving wallpapers can keep it in step with the picture.
    pub accent: Option<u32>,
}
/// The language Windows shows itself in, such as `pl-PL`. The region is set on its own there and says nothing about it.
fn ui_language() -> String {
    language_name(unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() })
}
fn language_name(id: u16) -> String {
    let mut name = [0u16; 85];
    unsafe { windows::Win32::Globalization::LCIDToLocaleName(id as u32, Some(&mut name), 0) };
    text(&name)
}
/// The languages of the keyboards the user can switch between.
pub fn typed_languages() -> Vec<String> {
    let mut all = [windows::Win32::UI::Input::KeyboardAndMouse::HKL::default(); 32];
    let n = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(Some(&mut all)) };
    all.iter().take(n.max(0) as usize).map(|k| language_name(k.0 as usize as u16)).collect()
}

/// Active keyboard layout for `target` window (or foreground window if `0`), formatted as two short lines
/// matching Windows' classic taskbar tray indicator (e.g. `("ESP", "INTL")`, `("ENG", "US")`).
/// Called on focus/input-language events — never polled per frame.
pub fn keyboard_layout(target: isize) -> (String, String) {
    unsafe {
        let h = if target != 0 { hwnd(target) } else { GetForegroundWindow() };
        let tid = if !h.0.is_null() { GetWindowThreadProcessId(h, None) } else { 0 };
        let hkl = GetKeyboardLayout(tid);
        let raw = hkl.0 as usize;
        let lang_id = (raw & 0xFFFF) as u16;
        let layout_id = ((raw >> 16) & 0xFFFF) as u16;
        let locale = language_name(lang_id);
        format_keyboard_layout(&locale, layout_id)
    }
}

/// Ask the foreground window to cycle to the next installed keyboard layout.
pub fn cycle_keyboard_layout(target: isize) {
    unsafe {
        let h = if target != 0 { hwnd(target) } else { GetForegroundWindow() };
        if !h.0.is_null() {
            let _ = PostMessageW(Some(h), WM_INPUTLANGCHANGEREQUEST, WPARAM(2), LPARAM(0));
        }
    }
}

pub fn format_keyboard_layout(locale: &str, layout_id: u16) -> (String, String) {
    let mut parts = locale.split('-');
    let lang = parts.next().unwrap_or("").to_ascii_lowercase();
    let region = parts.next_back().unwrap_or("").to_ascii_uppercase();
    let top = match lang.as_str() {
        "es" => "ESP",
        "en" => "ENG",
        "fr" => "FRA",
        "de" => "DEU",
        "pt" => "POR",
        "it" => "ITA",
        "pl" => "POL",
        "ru" => "RUS",
        "ja" => "JPN",
        "ko" => "KOR",
        "zh" => "CHN",
        "tr" => "TUR",
        "vi" => "VIE",
        "cs" => "CES",
        "hu" => "HUN",
        "" => "ENG",
        other => return (other.chars().take(3).collect::<String>().to_ascii_uppercase(), region),
    }
    .to_string();
    // Common Windows keyboard layout identifiers (high word of HKL).
    let sub = match layout_id {
        0x0409 => "US".to_string(),
        0x080A => "LATAM".to_string(),
        0x040A | 0x0C0A => "ES".to_string(),
        0x0809 => "UK".to_string(),
        0x0416 => "ABNT".to_string(),
        0xF001 => "INTL".to_string(),
        _ if region == "419" => "LATAM".to_string(),
        _ if region == "US" => "US".to_string(),
        _ if region == "ES" => "ES".to_string(),
        _ if !region.is_empty() && region.len() <= 4 => region,
        _ => "INTL".to_string(),
    };
    (top, sub)
}
pub fn system_look() -> SystemLook {
    const P: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    unsafe {
        let mut anim = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anim as *mut _ as _), Default::default());
        let h24 = reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sShortTime").is_none_or(|f| f.contains('H'));
        let reg_transparency = reg_u32(HKEY_CURRENT_USER, P, "EnableTransparency") != Some(0);
        // WinRT UISettings::AdvancedEffectsEnabled reflects Energy Saver, RDP, High Contrast, and GPU/DWM policy.
        let advanced_effects = windows::UI::ViewManagement::UISettings::new().and_then(|u| u.AdvancedEffectsEnabled()).unwrap_or(true);
        SystemLook {
            dark: reg_u32(HKEY_CURRENT_USER, P, "SystemUsesLightTheme") != Some(1),
            transparency: reg_transparency && advanced_effects,
            animations: anim.as_bool(),
            h24,
            language: smooth_core::i18n::detect(&ui_language()),
            // Kept as 0xaabbggrr.
            accent: reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\DWM", "AccentColor").map(|c| c.swap_bytes() >> 8),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: isize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub primary: bool,
}
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<Monitor>);
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, &mut i as *mut _ as _).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let r = i.monitorInfo.rcMonitor;
                out.push(Monitor {
                    id: m.0 as isize,
                    name: text(&i.szDevice),
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    scale: dx as f32 / 96.0,
                    primary: i.monitorInfo.dwFlags & 1 != 0,
                });
            }
            true.into()
        }
    }
    let mut v: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|m| (!m.primary, m.x, m.y));
    v
}
pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
/// Whether a key was pressed since this was last asked, whoever has the keyboard.
pub fn pressed(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) != 0 }
}
pub fn monitor_at(x: i32, y: i32) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST).0 as isize }
}

/// Open anything the shell can open: a path, a link, `ms-settings:` pages.
pub fn open(target: &str) -> bool {
    run(target, "", false)
}
pub fn run(target: &str, args: &str, admin: bool) -> bool {
    let dir = std::path::Path::new(target).parent().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    unsafe {
        let r = ShellExecuteW(None, if admin { w!("runas") } else { w!("open") }, &HSTRING::from(target), &HSTRING::from(args), &HSTRING::from(dir), SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}
/// Runs a raw Windows Registry command line via `CreateProcessW` (never routes through `cmd.exe`).
pub fn run_command_line(cmdline: &str) -> bool {
    use windows::Win32::System::Threading::{CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW};
    let mut wide: Vec<u16> = cmdline.encode_utf16().chain([0]).collect();
    let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_USESHOWWINDOW, wShowWindow: SW_SHOWNORMAL.0 as u16, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    let ok = unsafe { CreateProcessW(None, Some(PWSTR(wide.as_mut_ptr())), None, None, false, PROCESS_CREATION_FLAGS(0), None, None, &si, &mut pi).is_ok() };
    if ok {
        unsafe {
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
        }
    }
    ok
}
/// Open a file with the program that changes such files.
pub fn edit(path: &str) -> bool {
    unsafe { ShellExecuteW(None, w!("edit"), &HSTRING::from(path), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}
/// Show a file selected in its folder using the native shell API (avoids command-line quoting hazards).
pub fn reveal(path: &str) {
    unsafe {
        let pidl = ILCreateFromPathW(&HSTRING::from(path));
        if !pidl.is_null() {
            let _ = SHOpenFolderAndSelectItems(pidl, None, 0);
            ILFree(Some(pidl));
            return;
        }
    }
    if !path.contains('"') {
        run("explorer.exe", &format!("/select,\"{path}\""), false);
    }
}

/// Moves a file or folder safely to the Windows Recycle Bin (`FOF_ALLOWUNDO`, never permanent delete).
pub fn recycle(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING).0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() }
}

/// Bring a window to the front and give it the keyboard.
pub fn foreground(w: HWND) {
    unsafe {
        // Windows grants the right to do so to whoever sent the last input. While some games run it takes no input from
        // programs; then only the way Alt+Tab goes is open.
        let nothing = [INPUT { r#type: INPUT_MOUSE, ..Default::default() }];
        if SendInput(&nothing, size_of::<INPUT>() as i32) == 1 && SetForegroundWindow(w).as_bool() {
            return;
        }
        let fg = GetForegroundWindow();
        if !fg.is_invalid() && fg != w {
            let fg_tid = GetWindowThreadProcessId(fg, None);
            let my_tid = GetCurrentThreadId();
            if fg_tid != 0 && fg_tid != my_tid && AttachThreadInput(fg_tid, my_tid, true).as_bool() {
                let _ = SetForegroundWindow(w);
                let _ = BringWindowToTop(w);
                let _ = AttachThreadInput(fg_tid, my_tid, false);
                if GetForegroundWindow() == w {
                    return;
                }
            }
        }
        SwitchToThisWindow(w, true);
    }
}

pub fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    let r = std::thread::Builder::new().name(name.into()).stack_size(256 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        f();
    });
    if let Err(e) = r {
        eprintln!("cannot start a thread: {e}");
    }
}

/// Spawns a COM STA (`COINIT_APARTMENTTHREADED`) worker thread, required by `ShellExecuteW`
/// on virtual shell namespaces (`shell:AppsFolder`) and `IApplicationActivationManager`.
pub fn thread_sta(name: &str, f: impl FnOnce() + Send + 'static) {
    let r = std::thread::Builder::new().name(name.into()).stack_size(256 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        f();
        CoUninitialize();
    });
    if let Err(e) = r {
        eprintln!("cannot start a thread: {e}");
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// SHA-256 in small hexadecimal letters; empty if Windows cannot say.
pub fn sha256(b: &[u8]) -> String {
    use windows::Win32::Security::Cryptography::*;
    let mut sum = [0u8; 32];
    let ok = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut sum) }.is_ok();
    sum.iter().filter(|_| ok).map(|b| format!("{b:02x}")).collect()
}
pub fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Seconds since the last key press or mouse move.
pub fn idle_seconds() -> u32 {
    unsafe {
        let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let _ = GetLastInputInfo(&mut i);
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) / 1000
    }
}

pub fn user_name() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    unsafe {
        let (mut b, mut n) = ([0u16; 256], 256u32);
        if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) && n > 0 {
            let s = text(&b);
            if !s.trim().is_empty() {
                return s;
            }
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}

/// Returns the current user's SID string (e.g. `S-1-5-21-...`) using the process token.
pub fn current_user_sid() -> Option<String> {
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
        let mut need = 0u32;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut need);
        if need == 0 || need > 4096 {
            let _ = CloseHandle(tok);
            return None;
        }
        let mut buf = vec![0u8; need as usize];
        let ok = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr().cast()), need, &mut need).is_ok();
        let _ = CloseHandle(tok);
        if !ok {
            return None;
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut pstr = PWSTR::null();
        if ConvertSidToStringSidW(tu.User.Sid, &mut pstr).is_err() || pstr.is_null() {
            return None;
        }
        let sid = pstr.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(pstr.0 as *mut _)));
        sid
    }
}

/// Resolves the current Windows account profile picture path without relying on `explorer.exe`.
/// Checks `HKLM\...\AccountPicture\Users\<SID>` first, then `shell32.dll` ordinal 261, then user temp/AccountPictures.
pub fn user_picture_path() -> Option<PathBuf> {
    if let Some(sid) = current_user_sid() {
        let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\{sid}");
        for val in ["Image192", "Image448", "Image96", "Image240", "Image208", "Image1080", "Image64", "Image40"] {
            if let Some(p) = reg_text(HKEY_LOCAL_MACHINE, &key, val) {
                let pb = PathBuf::from(p.trim());
                if pb.is_file() {
                    return Some(pb);
                }
            }
        }
    }
    // Fallback 1: shell32.dll ordinal 261 (`SHGetUserPicturePathW` / `SHGetUserPicturePathEx`).
    unsafe {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        if let Ok(lib) = LoadLibraryW(w!("shell32.dll")) {
            if let Some(proc) = GetProcAddress(lib, PCSTR(261 as *const u8)) {
                type GetPicFn = unsafe extern "system" fn(PCWSTR, u32, PWSTR, u32) -> HRESULT;
                let f: GetPicFn = std::mem::transmute(proc);
                let mut buf = [0u16; 520];
                if f(PCWSTR::null(), 0x8000_0000, PWSTR(buf.as_mut_ptr()), buf.len() as u32).is_ok() {
                    let s = text(&buf);
                    let pb = PathBuf::from(s.trim());
                    if pb.is_file() {
                        return Some(pb);
                    }
                }
            }
        }
    }
    // Fallback 2: `%LOCALAPPDATA%\Temp\<USERNAME>.bmp` or `%APPDATA%\Microsoft\Windows\AccountPictures`.
    if let (Some(local), Ok(user)) = (std::env::var_os("LOCALAPPDATA"), std::env::var("USERNAME")) {
        let bmp = PathBuf::from(local).join("Temp").join(format!("{user}.bmp"));
        if bmp.is_file() {
            return Some(bmp);
        }
    }
    if let Some(roaming) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(roaming).join(r"Microsoft\Windows\AccountPictures");
        if let Ok(rd) = std::fs::read_dir(dir) {
            let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()).is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "bmp")) {
                    if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                        if best.as_ref().is_none_or(|(bt, _)| t > *bt) {
                            best = Some((t, p));
                        }
                    }
                }
            }
            if let Some((_, p)) = best {
                return Some(p);
            }
        }
    }
    None
}

pub mod session {
    //! Lock, sleep, sign out, restart, shut down.
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Power::*;
    use windows::Win32::System::Shutdown::*;
    use windows::Win32::System::Threading::*;

    pub fn lock() {
        unsafe {
            let _ = LockWorkStation();
        }
    }
    pub fn sign_out() {
        unsafe {
            let _ = ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    fn allow() -> Result<()> {
        unsafe {
            let mut t = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t)?;
            let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid)?;
            p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let r = AdjustTokenPrivileges(t, false, Some(&p), 0, None, None);
            let _ = CloseHandle(t);
            r
        }
    }
    pub fn sleep() {
        let _ = allow();
        std::thread::spawn(|| unsafe { SetSuspendState(false, false, false) });
    }
    pub fn restart() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_REBOOT | EWX_RESTARTAPPS, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    pub fn shut_down() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED);
        }
    }
}

/// Hand memory that was freed, plus idle resident pages, back to Windows when the shell is resting.
pub fn give_back() {
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::SystemServices::*;
    let how = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    unsafe {
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some(&how as *const _ as _), size_of_val(&how));
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

const NIGHT_LIGHT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

fn inner_bond_header(data: &[u8]) -> Option<usize> {
    if data.len() < 26 {
        return None;
    }
    data[15..].windows(4).position(|w| w == [0x43, 0x42, 0x01, 0x00]).map(|i| i + 15)
}

fn parse_night_light(data: &[u8]) -> Option<bool> {
    let hdr = inner_bond_header(data)?;
    let body = data.get(hdr + 4..hdr + 6)?;
    Some(body == [0x10, 0x00])
}

fn toggle_night_light_blob(data: &[u8], on: bool) -> Option<Vec<u8>> {
    let hdr = inner_bond_header(data)?;
    let was_on = parse_night_light(data)?;
    let mut out = data.to_vec();
    if on != was_on {
        let len_at = hdr.checked_sub(1)?;
        if on {
            out[len_at] = out[len_at].checked_add(2)?;
            out.splice(hdr + 4..hdr + 4, [0x10, 0x00]);
        } else {
            out[len_at] = out[len_at].checked_sub(2)?;
            out.drain(hdr + 4..hdr + 6);
        }
    }
    // Bump the CloudStore LEB128 timestamp varint at bytes 10..15 so Windows applies the new state immediately.
    if out.len() > 15 && out[8] == 0x2A && out[9] == 0x06 {
        let mut ts = 0u64;
        let mut shift = 0u32;
        let mut i = 10usize;
        while i < 15 {
            let b = out[i];
            ts |= ((b & 0x7F) as u64) << shift;
            i += 1;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        let next = ts.wrapping_add(1);
        let mut cur = next;
        for slot in &mut out[10..i] {
            let low = (cur & 0x7F) as u8;
            cur >>= 7;
            *slot = if cur != 0 { low | 0x80 } else { low };
        }
    }
    Some(out)
}

/// Whether Windows Night Light is currently active (`None` when the CloudStore record does not exist yet).
pub fn night_light() -> Option<bool> {
    let data = reg_bytes(HKEY_CURRENT_USER, NIGHT_LIGHT_KEY, "Data")?;
    parse_night_light(&data)
}

/// Switches Windows Night Light directly via its CloudStore state record without opening Settings.
pub fn set_night_light(on: bool) -> bool {
    let Some(data) = reg_bytes(HKEY_CURRENT_USER, NIGHT_LIGHT_KEY, "Data") else { return false };
    let Some(next) = toggle_night_light_blob(&data, on) else { return false };
    reg_set_bytes(HKEY_CURRENT_USER, NIGHT_LIGHT_KEY, "Data", &next).is_ok()
}

/// Multi-display projection topology (`Win+P`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Internal,
    Clone,
    Extend,
    External,
}

pub fn display_mode() -> Option<DisplayMode> {
    use windows::Win32::Devices::Display::*;
    unsafe {
        let (mut paths, mut modes) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut paths, &mut modes) != ERROR_SUCCESS {
            return None;
        }
        let mut p = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut m = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let mut topo = DISPLAYCONFIG_TOPOLOGY_ID::default();
        if QueryDisplayConfig(QDC_DATABASE_CURRENT, &mut paths, p.as_mut_ptr(), &mut modes, m.as_mut_ptr(), Some(&mut topo)) != ERROR_SUCCESS {
            return None;
        }
        match topo {
            DISPLAYCONFIG_TOPOLOGY_INTERNAL => Some(self::DisplayMode::Internal),
            DISPLAYCONFIG_TOPOLOGY_CLONE => Some(self::DisplayMode::Clone),
            DISPLAYCONFIG_TOPOLOGY_EXTEND => Some(self::DisplayMode::Extend),
            DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Some(self::DisplayMode::External),
            _ => None,
        }
    }
}

pub fn set_display_mode(mode: DisplayMode) -> bool {
    use windows::Win32::Devices::Display::*;
    let flag = match mode {
        self::DisplayMode::Internal => SDC_TOPOLOGY_INTERNAL,
        self::DisplayMode::Clone => SDC_TOPOLOGY_CLONE,
        self::DisplayMode::Extend => SDC_TOPOLOGY_EXTEND,
        self::DisplayMode::External => SDC_TOPOLOGY_EXTERNAL,
    };
    unsafe { SetDisplayConfig(None, None, SDC_APPLY | flag) == ERROR_SUCCESS.0 as i32 }
}

/// Live state of the Windows Accessibility quick toggles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accessibility {
    pub magnifier: bool,
    pub narrator: bool,
    pub keyboard: bool,
    pub high_contrast: bool,
    pub color_filters: bool,
}
impl Accessibility {
    pub fn any(self) -> bool {
        self.magnifier || self.narrator || self.keyboard || self.high_contrast || self.color_filters
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessTool {
    Magnifier,
    Narrator,
    Keyboard,
    HighContrast,
    ColorFilters,
}

fn find_class(class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowW(class, PCWSTR::null()).ok().filter(|h| !h.is_invalid()) }
}

fn high_contrast() -> bool {
    use windows::Win32::UI::Accessibility::*;
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() && (hc.dwFlags & HCF_HIGHCONTRASTON).0 != 0 }
}

pub fn accessibility() -> Accessibility {
    Accessibility {
        magnifier: find_class(w!("MagUIClass")).is_some(),
        narrator: find_class(w!("NarratorHelperWindow")).is_some(),
        keyboard: find_class(w!("OSKMainClass")).is_some(),
        high_contrast: high_contrast(),
        color_filters: reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\ColorFiltering", "Active").unwrap_or(0) != 0,
    }
}

fn send_hotkey(keys: &[VIRTUAL_KEY]) {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    let mut seq = Vec::with_capacity(keys.len() * 2);
    for &vk in keys {
        seq.push(key(vk, false));
    }
    for &vk in keys.iter().rev() {
        seq.push(key(vk, true));
    }
    unsafe {
        SendInput(&seq, size_of::<INPUT>() as i32);
    }
}

pub fn toggle_accessibility(tool: AccessTool) {
    match tool {
        AccessTool::Magnifier => {
            if let Some(h) = find_class(w!("MagUIClass")) {
                unsafe {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            } else {
                open("Magnify.exe");
            }
        }
        AccessTool::Narrator => {
            if let Some(h) = find_class(w!("NarratorHelperWindow")) {
                unsafe {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            } else {
                open("Narrator.exe");
            }
        }
        AccessTool::Keyboard => {
            if let Some(h) = find_class(w!("OSKMainClass")) {
                unsafe {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            } else {
                open("osk.exe");
            }
        }
        AccessTool::HighContrast => {
            use windows::Win32::UI::Accessibility::*;
            let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
            unsafe {
                if SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() {
                    if (hc.dwFlags & HCF_HIGHCONTRASTON).0 != 0 {
                        hc.dwFlags &= !HCF_HIGHCONTRASTON;
                    } else {
                        hc.dwFlags |= HCF_HIGHCONTRASTON;
                    }
                    let _ = SystemParametersInfoW(SPI_SETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
                }
            }
        }
        AccessTool::ColorFilters => {
            let _ = reg_set_u32(HKEY_CURRENT_USER, r"Software\Microsoft\ColorFiltering", "HotkeyEnabled", 1);
            send_hotkey(&[VK_LWIN, VK_LCONTROL, VK_C]);
        }
    }
}

/// Expands Windows environment variables such as `%APPDATA%`, `%LOCALAPPDATA%`, `%USERPROFILE%`.
pub fn expand_env_vars(input: &str) -> String {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    if !input.contains('%') {
        return input.to_string();
    }
    let src = HSTRING::from(input);
    let needed = unsafe { ExpandEnvironmentStringsW(&src, None) };
    if needed == 0 || needed > 32_768 {
        return input.to_string();
    }
    let mut buf = vec![0u16; needed as usize];
    let written = unsafe { ExpandEnvironmentStringsW(&src, Some(&mut buf)) };
    if written == 0 {
        return input.to_string();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Marks Windows' per-session volatile `Explorer\SessionInfo\<SessionId>` startup flags
/// (`RunStuffHasBeenRun` and `StartupHasBeenRun`) so starting `ShellAppRuntime.exe` (or
/// `explorer.exe`) later in a True Shell session does not re-launch `HKLM/HKCU\Run`,
/// `RunOnce`, Startup folders, or MSIX `StartupTask` apps.
pub fn mark_windows_startup_run() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn ProcessIdToSessionId(dw_process_id: u32, p_session_id: *mut u32) -> i32;
    }
    let mut sid = 0u32;
    unsafe {
        if ProcessIdToSessionId(std::process::id(), &mut sid) == 0 {
            return false;
        }
        let mut h_info = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo"),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut h_info,
            None,
        )
        .is_err()
        {
            return false;
        }
        let mut h_sess = HKEY::default();
        let ok = RegCreateKeyExW(h_info, &HSTRING::from(sid.to_string()), None, None, REG_OPTION_VOLATILE, KEY_WRITE, None, &mut h_sess, None).is_ok();
        let _ = RegCloseKey(h_info);
        if !ok {
            return false;
        }
        let mut all_ok = true;
        for marker in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
            let mut h_sub = HKEY::default();
            if RegCreateKeyExW(h_sess, &HSTRING::from(marker), None, None, REG_OPTION_VOLATILE, KEY_WRITE, None, &mut h_sub, None).is_ok() {
                let _ = RegCloseKey(h_sub);
            } else {
                all_ok = false;
            }
        }
        let _ = RegCloseKey(h_sess);
        all_ok
    }
}

/// Ensures Windows 11's lightweight `ShellAppRuntime.exe` immersive broker is running when
/// `explorer.exe` is absent (True Shell Mode), enabling native `ms-settings:` (`Win+I`),
/// instant `ms-screenclip:` (`Win+Shift+S`), and `Win+Tab` Virtual Desktops without launching Explorer.
pub fn ensure_shell_app_runtime() -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    if !crate::taskbar::explorer_bars().is_empty() {
        return true;
    }
    let exe = std::path::Path::new(r"C:\Windows\System32\ShellAppRuntime.exe");
    if !exe.is_file() {
        return false;
    }
    let running = unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut pe = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut found = false;
            if Process32FirstW(snap, &mut pe).is_ok() {
                loop {
                    let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                    if String::from_utf16_lossy(&pe.szExeFile[..len]).eq_ignore_ascii_case("ShellAppRuntime.exe") {
                        found = true;
                        break;
                    }
                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            found
        } else {
            false
        }
    };
    if running {
        return true;
    }
    // Mark Windows' volatile session startup flags before starting ShellAppRuntime so it skips
    // its logon Run/StartupTask runner (balam-boot already executed the user's startup.toml).
    let _ = mark_windows_startup_run();
    crate::backup::repair_startup_approved_timestamps();
    let ok = run_command_line(r#""C:\Windows\System32\ShellAppRuntime.exe""#);
    if ok {
        std::thread::sleep(std::time::Duration::from_millis(900));
    }
    ok
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_the_language_of_windows() {
        let name = super::ui_language();
        assert!(name.len() >= 2 && name.is_ascii(), "{name}");
    }
    #[test]
    fn sums() {
        assert_eq!(super::sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    #[test]
    fn night_light_blob_round_trips_on_and_off() {
        let off: [u8; 41] = [
            0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0xEE, 0xB5, 0xC2, 0xD9, 0x06, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0xB9, 0xA5, 0xDD,
            0xA7, 0xEE, 0xB7, 0xE5, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(super::parse_night_light(&off), Some(false));
        let on = super::toggle_night_light_blob(&off, true).unwrap();
        assert_eq!(on.len(), 43);
        assert_eq!(on[18], 0x15);
        assert_eq!(super::parse_night_light(&on), Some(true));
        let back = super::toggle_night_light_blob(&on, false).unwrap();
        assert_eq!(back.len(), 41);
        assert_eq!(back[18], 0x13);
        assert_eq!(super::parse_night_light(&back), Some(false));
    }
    #[test]
    fn marks_windows_session_startup_run_flags() {
        assert!(super::mark_windows_startup_run());
        #[link(name = "kernel32")]
        extern "system" {
            fn ProcessIdToSessionId(dw_process_id: u32, p_session_id: *mut u32) -> i32;
        }
        let mut sid = 0u32;
        assert_ne!(unsafe { ProcessIdToSessionId(std::process::id(), &mut sid) }, 0);
        for marker in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
            let path = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{sid}\{marker}");
            let mut hk = super::HKEY::default();
            let opened = unsafe { super::RegOpenKeyExW(super::HKEY_CURRENT_USER, &super::HSTRING::from(&path), None, super::KEY_READ, &mut hk) }.is_ok();
            if opened {
                let _ = unsafe { super::RegCloseKey(hk) };
            }
            assert!(opened, "missing volatile session marker: {path}");
        }
    }
}
