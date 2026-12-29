//! Minimal Win32 FFI surface for `balam-boot.exe`.
//! Links ONLY kernel32, user32, advapi32, shell32, and dynamic ntdll/srclient lookups
//! (zero Direct2D, zero DirectComposition, zero WinRT, zero external crates).
#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;

pub type HANDLE = *mut c_void;
pub type HKEY = isize;
pub type HMODULE = *mut c_void;
pub type HWND = *mut c_void;
pub type BOOL = i32;
pub type DWORD = u32;
pub type LONG = i32;

pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001u32 as i32 as isize;
pub const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002u32 as i32 as isize;

pub const KEY_READ: DWORD = 0x0002_0019;
pub const KEY_WRITE: DWORD = 0x0002_0006;
pub const KEY_SET_VALUE: DWORD = 0x0002;
pub const REG_OPTION_VOLATILE: DWORD = 1;
pub const REG_SZ: DWORD = 1;
pub const REG_EXPAND_SZ: DWORD = 2;
pub const REG_BINARY: DWORD = 3;
pub const REG_DWORD: DWORD = 4;
pub const ERROR_SUCCESS: LONG = 0;
pub const ERROR_NO_MORE_ITEMS: LONG = 259;

pub const VK_SHIFT: i32 = 0x10;
pub const EVENT_MODIFY_STATE: DWORD = 0x0002;
pub const WAIT_OBJECT_0: DWORD = 0x0000_0000;
pub const WAIT_TIMEOUT: DWORD = 0x0000_0102;
pub const INFINITE: DWORD = 0xFFFF_FFFF;
pub const ATTACH_PARENT_PROCESS: DWORD = 0xFFFF_FFFF;
pub const SW_SHOWNORMAL: i32 = 1;
pub const STARTF_USESHOWWINDOW: DWORD = 0x0000_0001;
pub const SPI_GETANIMATION: DWORD = 0x0048;
pub const SPI_SETANIMATION: DWORD = 0x0049;
pub const SPIF_UPDATEINIFILE: DWORD = 0x01;
pub const SPIF_SENDCHANGE: DWORD = 0x02;

#[repr(C)]
pub struct STARTUPINFOW {
    pub cb: DWORD,
    pub lpReserved: *mut u16,
    pub lpDesktop: *mut u16,
    pub lpTitle: *mut u16,
    pub dwX: DWORD,
    pub dwY: DWORD,
    pub dwXSize: DWORD,
    pub dwYSize: DWORD,
    pub dwXCountChars: DWORD,
    pub dwYCountChars: DWORD,
    pub dwFillAttribute: DWORD,
    pub dwFlags: DWORD,
    pub wShowWindow: u16,
    pub cbReserved2: u16,
    pub lpReserved2: *mut u8,
    pub hStdInput: HANDLE,
    pub hStdOutput: HANDLE,
    pub hStdError: HANDLE,
}

#[repr(C)]
pub struct PROCESS_INFORMATION {
    pub hProcess: HANDLE,
    pub hThread: HANDLE,
    pub dwProcessId: DWORD,
    pub dwThreadId: DWORD,
}

#[repr(C)]
struct ANIMATIONINFO {
    cbSize: DWORD,
    iMinAnimate: i32,
}

#[link(name = "kernel32")]
extern "system" {
    pub fn AttachConsole(dwProcessId: DWORD) -> BOOL;
    pub fn OpenEventW(dwDesiredAccess: DWORD, bInheritHandle: BOOL, lpName: *const u16) -> HANDLE;
    pub fn CreateEventW(lpEventAttributes: *const c_void, bManualReset: BOOL, bInitialState: BOOL, lpName: *const u16) -> HANDLE;
    pub fn SetEvent(hEvent: HANDLE) -> BOOL;
    pub fn ResetEvent(hEvent: HANDLE) -> BOOL;
    pub fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: DWORD) -> DWORD;
    pub fn WaitForMultipleObjects(nCount: DWORD, lpHandles: *const HANDLE, bWaitAll: BOOL, dwMilliseconds: DWORD) -> DWORD;
    pub fn GetExitCodeProcess(hProcess: HANDLE, lpExitCode: *mut DWORD) -> BOOL;
    pub fn TerminateProcess(hProcess: HANDLE, uExitCode: DWORD) -> BOOL;
    pub fn CloseHandle(hObject: HANDLE) -> BOOL;
    pub fn GetCurrentProcess() -> HANDLE;
    fn GetCurrentProcessId() -> DWORD;
    fn ProcessIdToSessionId(dwProcessId: DWORD, pSessionId: *mut DWORD) -> BOOL;
    pub fn SetProcessWorkingSetSize(hProcess: HANDLE, dwMinimumWorkingSetSize: usize, dwMaximumWorkingSetSize: usize) -> BOOL;
    pub fn CreateProcessW(
        lpApplicationName: *const u16,
        lpCommandLine: *mut u16,
        lpProcessAttributes: *const c_void,
        lpThreadAttributes: *const c_void,
        bInheritHandles: BOOL,
        dwCreationFlags: DWORD,
        lpEnvironment: *const c_void,
        lpCurrentDirectory: *const u16,
        lpStartupInfo: *const STARTUPINFOW,
        lpProcessInformation: *mut PROCESS_INFORMATION,
    ) -> BOOL;
    fn GetModuleHandleW(lpModuleName: *const u16) -> HMODULE;
    fn LoadLibraryW(lpLibFileName: *const u16) -> HMODULE;
    fn FreeLibrary(hLibModule: HMODULE) -> BOOL;
    fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> *const c_void;
    fn ExpandEnvironmentStringsW(lpSrc: *const u16, lpDst: *mut u16, nSize: DWORD) -> DWORD;
}

#[link(name = "user32")]
extern "system" {
    pub fn GetAsyncKeyState(vKey: i32) -> i16;
    fn SystemParametersInfoW(uiAction: DWORD, uiParam: DWORD, pvParam: *mut c_void, fWinIni: DWORD) -> BOOL;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(hKey: HKEY, lpSubKey: *const u16, ulOptions: DWORD, samDesired: DWORD, phkResult: *mut HKEY) -> LONG;
    fn RegCreateKeyExW(
        hKey: HKEY,
        lpSubKey: *const u16,
        Reserved: DWORD,
        lpClass: *const u16,
        dwOptions: DWORD,
        samDesired: DWORD,
        lpSecurityAttributes: *const c_void,
        phkResult: *mut HKEY,
        lpdwDisposition: *mut DWORD,
    ) -> LONG;
    fn RegQueryValueExW(hKey: HKEY, lpValueName: *const u16, lpReserved: *mut DWORD, lpType: *mut DWORD, lpData: *mut u8, lpcbData: *mut DWORD) -> LONG;
    fn RegSetValueExW(hKey: HKEY, lpValueName: *const u16, Reserved: DWORD, dwType: DWORD, lpData: *const u8, cbData: DWORD) -> LONG;
    fn RegDeleteValueW(hKey: HKEY, lpValueName: *const u16) -> LONG;
    fn RegEnumValueW(hKey: HKEY, dwIndex: DWORD, lpValueName: *mut u16, lpcchValueName: *mut DWORD, lpReserved: *mut DWORD, lpType: *mut DWORD, lpData: *mut u8, lpcbData: *mut DWORD) -> LONG;
    fn RegCloseKey(hKey: HKEY) -> LONG;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(hwnd: HWND, lpOperation: *const u16, lpFile: *const u16, lpParameters: *const u16, lpDirectory: *const u16, nShowCmd: i32) -> isize;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn shift_held() -> bool {
    unsafe { GetAsyncKeyState(VK_SHIFT) < 0 }
}

/// Signals `ShellDesktopSwitchEvent`, `msgina: ShellReadyEvent`, and `Local\ShellReadyEvent`
/// so Winlogon smoothly transitions straight from the sign-in screen into the painted desktop.
pub fn signal_shell_ready_events() -> bool {
    let mut any = false;
    for ev_name in ["msgina: ShellReadyEvent", "ShellDesktopSwitchEvent"] {
        let name = wide(ev_name);
        unsafe {
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
            if !h.is_null() {
                if SetEvent(h) != 0 {
                    any = true;
                }
                let _ = CloseHandle(h);
            }
        }
    }
    // Keep Local\ShellReadyEvent signaled for apps waiting on standard Windows shell readiness.
    let local_ready = wide(r"Local\ShellReadyEvent");
    unsafe {
        let h = CreateEventW(ptr::null(), 1, 1, local_ready.as_ptr());
        if !h.is_null() {
            let _ = SetEvent(h);
            // Intentionally keep handle open for session lifetime so wait_shell_ready() sees it.
        }
    }
    any
}

/// Marks `HKCU\...\Explorer\SessionInfo\<SessionId>\{RunStuffHasBeenRun,StartupHasBeenRun}` as
/// volatile keys so `ShellAppRuntime.exe` or a later `explorer.exe` launch skips re-running
/// Windows startup items after `balam-boot.exe` has already handled session startup.
pub fn mark_windows_startup_run() {
    let mut sid: DWORD = 0;
    unsafe {
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) == 0 {
            return;
        }
        let mut h_info: HKEY = 0;
        let info = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo");
        if RegCreateKeyExW(HKEY_CURRENT_USER, info.as_ptr(), 0, ptr::null(), 0, KEY_WRITE, ptr::null(), &mut h_info, ptr::null_mut()) != ERROR_SUCCESS {
            return;
        }
        let mut h_sess: HKEY = 0;
        let sid_w = wide(&sid.to_string());
        let ok = RegCreateKeyExW(h_info, sid_w.as_ptr(), 0, ptr::null(), REG_OPTION_VOLATILE, KEY_WRITE, ptr::null(), &mut h_sess, ptr::null_mut()) == ERROR_SUCCESS;
        let _ = RegCloseKey(h_info);
        if !ok {
            return;
        }
        for marker in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
            let mut h_sub: HKEY = 0;
            let mw = wide(marker);
            if RegCreateKeyExW(h_sess, mw.as_ptr(), 0, ptr::null(), REG_OPTION_VOLATILE, KEY_WRITE, ptr::null(), &mut h_sub, ptr::null_mut()) == ERROR_SUCCESS {
                let _ = RegCloseKey(h_sub);
            }
        }
        let _ = RegCloseKey(h_sess);
    }
}

pub fn create_named_event(name: &str) -> Option<HANDLE> {
    let w = wide(name);
    let h = unsafe { CreateEventW(ptr::null(), 1, 0, w.as_ptr()) };
    if h.is_null() {
        None
    } else {
        Some(h)
    }
}

pub fn reg_read_sz(hive: HKEY, subkey: &str, value: &str) -> Option<String> {
    let sub = wide(subkey);
    let val = wide(value);
    unsafe {
        let mut hkey: HKEY = 0;
        if RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let mut kind: DWORD = 0;
        let mut len: DWORD = 0;
        let ok = RegQueryValueExW(hkey, val.as_ptr(), ptr::null_mut(), &mut kind, ptr::null_mut(), &mut len) == ERROR_SUCCESS && (kind == REG_SZ || kind == REG_EXPAND_SZ) && len > 0;
        let out = if ok {
            let mut buf = vec![0u8; len as usize];
            if RegQueryValueExW(hkey, val.as_ptr(), ptr::null_mut(), &mut kind, buf.as_mut_ptr(), &mut len) == ERROR_SUCCESS {
                let words: Vec<u16> = buf[..len as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                Some(String::from_utf16_lossy(&words).trim_end_matches('\0').to_string())
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        out
    }
}

pub fn reg_read_u32(hive: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let sub = wide(subkey);
    let val = wide(value);
    unsafe {
        let mut hkey: HKEY = 0;
        if RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let mut kind: DWORD = 0;
        let mut data: u32 = 0;
        let mut len: DWORD = 4;
        let ok = RegQueryValueExW(hkey, val.as_ptr(), ptr::null_mut(), &mut kind, (&mut data as *mut u32).cast(), &mut len) == ERROR_SUCCESS && kind == REG_DWORD;
        let _ = RegCloseKey(hkey);
        ok.then_some(data)
    }
}

pub fn reg_read_binary(hive: HKEY, subkey: &str, value: &str) -> Option<Vec<u8>> {
    let sub = wide(subkey);
    let val = wide(value);
    unsafe {
        let mut hkey: HKEY = 0;
        if RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let mut kind: DWORD = 0;
        let mut len: DWORD = 0;
        let ok = RegQueryValueExW(hkey, val.as_ptr(), ptr::null_mut(), &mut kind, ptr::null_mut(), &mut len) == ERROR_SUCCESS && kind == REG_BINARY && len > 0 && len <= 4096;
        let out = if ok {
            let mut buf = vec![0u8; len as usize];
            if RegQueryValueExW(hkey, val.as_ptr(), ptr::null_mut(), &mut kind, buf.as_mut_ptr(), &mut len) == ERROR_SUCCESS {
                buf.truncate(len as usize);
                Some(buf)
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        out
    }
}

pub fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Ensures `balam-boot.exe` runs as Per-Monitor DPI Aware v2 so launched startup apps
/// inherit real monitor coordinates on HiDPI displays.
pub fn enable_per_monitor_dpi() {
    type SetDpiCtxFn = unsafe extern "system" fn(isize) -> BOOL;
    unsafe {
        let u32_mod = GetModuleHandleW(wide("user32.dll").as_ptr());
        if !u32_mod.is_null() {
            let p = GetProcAddress(u32_mod, c"SetProcessDpiAwarenessContext".as_ptr().cast());
            if !p.is_null() {
                let f: SetDpiCtxFn = std::mem::transmute(p);
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                let _ = f(-4);
            }
        }
    }
}

pub fn reg_write_sz(hive: HKEY, subkey: &str, value: &str, data: &str) -> Result<(), LONG> {
    let sub = wide(subkey);
    let val = wide(value);
    let wdata = wide(data);
    unsafe {
        let mut hkey: HKEY = 0;
        let rc = RegCreateKeyExW(hive, sub.as_ptr(), 0, ptr::null(), 0, KEY_SET_VALUE, ptr::null(), &mut hkey, ptr::null_mut());
        if rc != ERROR_SUCCESS {
            return Err(rc);
        }
        let rc2 = RegSetValueExW(hkey, val.as_ptr(), 0, REG_SZ, wdata.as_ptr().cast(), (wdata.len() * 2) as DWORD);
        let _ = RegCloseKey(hkey);
        if rc2 == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(rc2)
        }
    }
}

pub fn reg_delete_value(hive: HKEY, subkey: &str, value: &str) {
    let sub = wide(subkey);
    let val = wide(value);
    unsafe {
        let mut hkey: HKEY = 0;
        if RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) == ERROR_SUCCESS {
            let _ = RegDeleteValueW(hkey, val.as_ptr());
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn reg_enum_sz(hive: HKEY, subkey: &str) -> Vec<(String, String)> {
    let sub = wide(subkey);
    let mut out = Vec::new();
    unsafe {
        let mut hkey: HKEY = 0;
        if RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return out;
        }
        let mut idx = 0u32;
        let mut name_buf = [0u16; 260];
        let mut data_buf = [0u8; 2048];
        loop {
            let mut name_len = name_buf.len() as DWORD;
            let mut data_len = data_buf.len() as DWORD;
            let mut kind: DWORD = 0;
            let rc = RegEnumValueW(hkey, idx, name_buf.as_mut_ptr(), &mut name_len, ptr::null_mut(), &mut kind, data_buf.as_mut_ptr(), &mut data_len);
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            idx += 1;
            if rc != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
                continue;
            }
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let words: Vec<u16> = data_buf[..data_len as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let val = String::from_utf16_lossy(&words).trim_end_matches('\0').to_string();
            if !name.is_empty() && !val.is_empty() {
                out.push((name, val));
            }
        }
        let _ = RegCloseKey(hkey);
    }
    out
}

pub fn windows_build() -> String {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform_id: u32,
        csd: [u16; 128],
    }
    type RtlGetVersionFn = unsafe extern "system" fn(*mut OsVersionInfoW) -> i32;
    let mut info = OsVersionInfoW { size: size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform_id: 0, csd: [0; 128] };
    let ok = unsafe {
        let ntdll = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        if !ntdll.is_null() {
            let p = GetProcAddress(ntdll, c"RtlGetVersion".as_ptr().cast());
            if !p.is_null() {
                let f: RtlGetVersionFn = std::mem::transmute(p);
                f(&mut info) == 0
            } else {
                false
            }
        } else {
            false
        }
    };
    let ubr = reg_read_u32(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "UBR").unwrap_or(0);
    if ok {
        format!("{}.{}.{}.{}", info.major, info.minor, info.build, ubr)
    } else {
        format!("unknown.{ubr}")
    }
}

pub fn get_min_animate() -> Option<i32> {
    let mut anim = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as DWORD, iMinAnimate: 0 };
    let ok = unsafe { SystemParametersInfoW(SPI_GETANIMATION, anim.cbSize, (&mut anim as *mut ANIMATIONINFO).cast(), 0) != 0 };
    ok.then_some(anim.iMinAnimate)
}

pub fn set_min_animate(val: i32) {
    let mut anim = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as DWORD, iMinAnimate: val };
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETANIMATION, anim.cbSize, (&mut anim as *mut ANIMATIONINFO).cast(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
    }
}

/// Calls `SRSetRestorePointW` (`srclient.dll`) dynamically. Returns status code string.
pub fn create_restore_point(description: &str) -> &'static str {
    const BEGIN_SYSTEM_CHANGE: u32 = 100;
    const APPLICATION_INSTALL: u32 = 0;
    const MAX_DESC_W: usize = 256;
    const ERR_ACCESS_DENIED: u32 = 5;
    const ERR_SERVICE_DISABLED: u32 = 1058;
    const ERR_BAD_ENV: u32 = 10;

    #[repr(C, packed(1))]
    struct RestorePointInfoW {
        event_type: u32,
        restore_pt_type: u32,
        sequence_number: i64,
        description: [u16; MAX_DESC_W],
    }
    #[repr(C, packed(1))]
    struct StateMgrStatus {
        status: u32,
        sequence_number: i64,
    }
    type SrSetRestorePointW = unsafe extern "system" fn(*const RestorePointInfoW, *mut StateMgrStatus) -> BOOL;

    unsafe {
        let lib = LoadLibraryW(wide("srclient.dll").as_ptr());
        if lib.is_null() {
            return "unavailable";
        }
        let p = GetProcAddress(lib, c"SRSetRestorePointW".as_ptr().cast());
        let res = if !p.is_null() {
            let f: SrSetRestorePointW = std::mem::transmute(p);
            let mut desc = [0u16; MAX_DESC_W];
            for (i, ch) in description.encode_utf16().take(MAX_DESC_W - 1).enumerate() {
                desc[i] = ch;
            }
            let info = RestorePointInfoW { event_type: BEGIN_SYSTEM_CHANGE, restore_pt_type: APPLICATION_INSTALL, sequence_number: 0, description: desc };
            let mut sm = StateMgrStatus { status: 0, sequence_number: 0 };
            let ok = f(&info, &mut sm) != 0;
            let code = sm.status;
            if ok {
                "created"
            } else if code == ERR_ACCESS_DENIED {
                "needs_elevation"
            } else if code == ERR_SERVICE_DISABLED || code == ERR_BAD_ENV {
                "disabled"
            } else {
                "failed"
            }
        } else {
            "unavailable"
        };
        let _ = FreeLibrary(lib);
        res
    }
}

pub fn expand_env(input: &str) -> String {
    let src = wide(input);
    let mut dst = vec![0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), dst.as_mut_ptr(), dst.len() as DWORD) };
    if n > 0 && (n as usize) <= dst.len() {
        String::from_utf16_lossy(&dst[..(n as usize - 1)])
    } else {
        input.to_string()
    }
}

/// Spawns a command line via `CreateProcessW` and returns the process handle if `keep_handle`.
pub fn spawn_command_line(cmdline: &str, keep_handle: bool) -> Option<HANDLE> {
    let expanded = expand_env(cmdline);
    let mut wcmd = wide(&expanded);
    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = size_of::<STARTUPINFOW>() as DWORD;
    si.dwFlags = STARTF_USESHOWWINDOW;
    si.wShowWindow = SW_SHOWNORMAL as u16;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { CreateProcessW(ptr::null(), wcmd.as_mut_ptr(), ptr::null(), ptr::null(), 0, 0, ptr::null(), ptr::null(), &si, &mut pi) != 0 };
    if !ok {
        return None;
    }
    unsafe {
        if !pi.hThread.is_null() {
            let _ = CloseHandle(pi.hThread);
        }
        if keep_handle {
            Some(pi.hProcess)
        } else {
            if !pi.hProcess.is_null() {
                let _ = CloseHandle(pi.hProcess);
            }
            Some(ptr::null_mut())
        }
    }
}

pub fn shell_open(path: &Path) {
    let verb = wide("open");
    let target = wide(&path.to_string_lossy());
    unsafe {
        let _ = ShellExecuteW(ptr::null_mut(), verb.as_ptr(), target.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL);
    }
}

pub fn launch_explorer() {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let explorer = PathBuf::from(root).join("explorer.exe");
    let _ = spawn_command_line(&format!("\"{}\"", explorer.display()), false);
}
