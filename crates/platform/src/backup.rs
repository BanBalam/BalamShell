//! Transactional backup snapshot (`balam-backup.json`), native Windows Restore Point
//! (`SRSetRestorePointW`), standalone rescue script (`BalamRescue.cmd`), HKCU-only
//! `Winlogon\Shell` management, and Startup Manager enumeration (`startup.toml`).
//!
//! Security invariant: NEVER touches `HKLM\...\Winlogon\Shell` or any `System32` file.
use crate::util;
use smooth_core::boot::{is_self_startup, parse_startup_toml, render_rescue_cmd, render_startup_toml, BackupSnapshot, RestorePointRecord, StartupConfig, StartupEntry, StartupSource};
use std::path::{Path, PathBuf};
use windows::core::{s, w, Error, BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FreeLibrary, ERROR_ACCESS_DENIED, ERROR_BAD_ENVIRONMENT, ERROR_NO_MORE_ITEMS, ERROR_SERVICE_DISABLED, ERROR_SUCCESS, E_FAIL, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_READ, REG_BINARY, REG_EXPAND_SZ, REG_NOTIFY_CHANGE_LAST_SET,
    REG_NOTIFY_CHANGE_NAME, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{CreateEventW, GetExitCodeProcess, OpenEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, ANIMATIONINFO, SPI_GETANIMATION, SW_HIDE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

pub const WINLOGON_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
pub const SHELL_VALUE: &str = "Shell";
pub const READY_EVENT_NAME: &str = r"Local\BalamShellReady";
const DIR_SHELL_KEY: &str = r"Software\Classes\Directory\shell";
const DIR_OPEN_CMD_KEY: &str = r"Software\Classes\Directory\shell\open\command";
const DRIVE_SHELL_KEY: &str = r"Software\Classes\Drive\shell";
const DRIVE_OPEN_CMD_KEY: &str = r"Software\Classes\Drive\shell\open\command";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_ROOT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const APPROVED_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_RUN32_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
const APPROVED_FOLDER_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const CURRENT_VERSION_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestorePointResult {
    Created,
    NeedsElevation,
    Disabled,
    Unavailable,
    Failed(u32),
}

impl RestorePointResult {
    pub fn code(&self) -> &'static str {
        match self {
            RestorePointResult::Created => "created",
            RestorePointResult::NeedsElevation => "needs_elevation",
            RestorePointResult::Disabled => "disabled",
            RestorePointResult::Unavailable => "unavailable",
            RestorePointResult::Failed(_) => "failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnableReport {
    pub backup_path: PathBuf,
    pub rescue_path: PathBuf,
    pub restore_point: RestorePointResult,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemStatus {
    pub true_shell: bool,
    pub boot_exe_present: bool,
    pub windows_build: String,
    pub backup_exists: bool,
    pub rescue_exists: bool,
    pub restore_point_status: Option<String>,
}

/// Returns the true Windows OS version (`major.minor.build.ubr`) via `RtlGetVersion` + registry `UBR`.
pub fn windows_build() -> String {
    #[repr(C)]
    struct OsVersionInfoW {
        os_version_info_size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform_id: u32,
        csd_version: [u16; 128],
    }
    type RtlGetVersionFn = unsafe extern "system" fn(*mut OsVersionInfoW) -> i32;

    let mut info = OsVersionInfoW { os_version_info_size: size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform_id: 0, csd_version: [0; 128] };
    let ok = unsafe {
        GetModuleHandleW(w!("ntdll.dll")).ok().and_then(|m| GetProcAddress(m, s!("RtlGetVersion"))).is_some_and(|proc| {
            let f: RtlGetVersionFn = std::mem::transmute(proc);
            f(&mut info) == 0
        })
    };
    let ubr = util::reg_u32(HKEY_LOCAL_MACHINE, CURRENT_VERSION_KEY, "UBR").unwrap_or(0);
    if ok {
        format!("{}.{}.{}.{}", info.major, info.minor, info.build, ubr)
    } else {
        format!("unknown.{ubr}")
    }
}

/// Calls `SRSetRestorePointW` (`srclient.dll`) to create a native Windows System Restore Point.
/// Returns a structured status without failing silently if elevation is needed or System Restore is off.
pub fn create_restore_point(description: &str) -> RestorePointResult {
    const BEGIN_SYSTEM_CHANGE: u32 = 100;
    const APPLICATION_INSTALL: u32 = 0;
    const MAX_DESC_W: usize = 256;

    // Microsoft <srrestoreptapi.h> uses 1-byte struct packing (`#pragma pack(push, ..., 1)`).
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
        let Ok(lib) = LoadLibraryW(w!("srclient.dll")) else {
            return RestorePointResult::Unavailable;
        };
        let result = match GetProcAddress(lib, s!("SRSetRestorePointW")) {
            Some(proc) => {
                let f: SrSetRestorePointW = std::mem::transmute(proc);
                let mut desc = [0u16; MAX_DESC_W];
                for (i, ch) in description.encode_utf16().take(MAX_DESC_W - 1).enumerate() {
                    desc[i] = ch;
                }
                let info = RestorePointInfoW { event_type: BEGIN_SYSTEM_CHANGE, restore_pt_type: APPLICATION_INSTALL, sequence_number: 0, description: desc };
                let mut sm = StateMgrStatus { status: 0, sequence_number: 0 };
                let ok = f(&info, &mut sm).as_bool();
                let code = sm.status;
                if ok {
                    RestorePointResult::Created
                } else if code == ERROR_ACCESS_DENIED.0 {
                    RestorePointResult::NeedsElevation
                } else if code == ERROR_SERVICE_DISABLED.0 || code == ERROR_BAD_ENVIRONMENT.0 {
                    RestorePointResult::Disabled
                } else {
                    RestorePointResult::Failed(code)
                }
            }
            None => RestorePointResult::Unavailable,
        };
        let _ = FreeLibrary(lib);
        result
    }
}

pub fn backup_path() -> PathBuf {
    util::data_dir().join("backups").join("balam-backup.json")
}

pub fn rescue_script_path() -> PathBuf {
    if std::env::var_os("BALAM_HOME").is_some() {
        return util::data_dir().join("BalamRescue.cmd");
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\BalamShell\BalamRescue.cmd")
}

pub fn startup_config_path() -> PathBuf {
    util::data_dir().join("startup.toml")
}

/// Locates `balam-boot.exe` beside the running executable or in `%LOCALAPPDATA%\Programs\BalamShell`.
pub fn boot_exe_path() -> Option<PathBuf> {
    if let Ok(cur) = std::env::current_exe() {
        let sibling = cur.with_file_name("balam-boot.exe");
        if sibling.exists() {
            return Some(sibling);
        }
    }
    let installed = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\BalamShell\balam-boot.exe");
    installed.exists().then_some(installed)
}

/// Locates `balam-files.exe` beside the running executable or in `%LOCALAPPDATA%\Programs\BalamShell`.
pub fn files_exe_path() -> Option<PathBuf> {
    if let Ok(cur) = std::env::current_exe() {
        let sibling = cur.with_file_name("balam-files.exe");
        if sibling.exists() {
            return Some(sibling);
        }
    }
    let installed = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\BalamShell\balam-files.exe");
    installed.exists().then_some(installed)
}

/// Registers `balam-files.exe` as the current user's default folder & drive handler
/// (`HKCU\Software\Classes\Directory\shell` and `Drive\shell` only — never `HKLM` and never
/// virtual `Folder` CLSIDs so Control Panel and Windows Settings remain 100% intact).
pub fn enable_default_file_manager(files_exe: &Path) -> windows::core::Result<()> {
    if !files_exe.exists() {
        return Err(Error::new(E_FAIL, "balam-files.exe not found"));
    }
    let cmd = format!("\"{}\" \"%1\"", files_exe.display());
    for (shell_key, cmd_key) in [(DIR_SHELL_KEY, DIR_OPEN_CMD_KEY), (DRIVE_SHELL_KEY, DRIVE_OPEN_CMD_KEY)] {
        util::reg_set_text(HKEY_CURRENT_USER, shell_key, "", "open")?;
        util::reg_set_text(HKEY_CURRENT_USER, cmd_key, "", &cmd)?;
        util::reg_set_text(HKEY_CURRENT_USER, cmd_key, "DelegateExecute", "")?;
    }
    unsafe {
        windows::Win32::UI::Shell::SHChangeNotify(windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED, windows::Win32::UI::Shell::SHCNF_IDLIST, None, None);
    }
    Ok(())
}

/// Removes Balam Files' per-user folder & drive shell handler if it currently points to `balam-files.exe`.
pub fn disable_default_file_manager() {
    let mut changed = false;
    for (shell_key, cmd_key) in [(DIR_SHELL_KEY, DIR_OPEN_CMD_KEY), (DRIVE_SHELL_KEY, DRIVE_OPEN_CMD_KEY)] {
        if util::reg_text(HKEY_CURRENT_USER, cmd_key, "").is_some_and(|v| v.to_ascii_lowercase().contains("balam-files.exe")) {
            util::reg_delete_tree(HKEY_CURRENT_USER, cmd_key);
            if util::reg_text(HKEY_CURRENT_USER, shell_key, "").is_some_and(|v| v.eq_ignore_ascii_case("open")) {
                util::reg_delete(HKEY_CURRENT_USER, shell_key, "");
            }
            changed = true;
        }
    }
    if changed {
        unsafe {
            windows::Win32::UI::Shell::SHChangeNotify(windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED, windows::Win32::UI::Shell::SHCNF_IDLIST, None, None);
        }
    }
}

/// Reads the current user's `HKCU\...\Winlogon\Shell` value (never touches `HKLM`).
pub fn winlogon_shell() -> Option<String> {
    util::reg_text(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE).filter(|s| !s.trim().is_empty())
}

pub fn is_true_shell_enabled() -> bool {
    winlogon_shell().is_some_and(|s| s.to_ascii_lowercase().contains("balam-boot.exe"))
}

fn current_min_animate() -> Option<i32> {
    let mut anim = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
    unsafe { SystemParametersInfoW(SPI_GETANIMATION, anim.cbSize, Some((&mut anim as *mut ANIMATIONINFO).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok().map(|()| anim.iMinAnimate)
}

/// Captures or loads the immutable backup snapshot at `path`. Never overwrites an existing valid snapshot.
pub fn ensure_snapshot_at(path: &Path) -> windows::core::Result<BackupSnapshot> {
    if let Ok(raw) = std::fs::read_to_string(path) {
        if let Ok(existing) = BackupSnapshot::from_json(&raw) {
            return Ok(existing);
        }
    }
    let snap = BackupSnapshot::new(util::now(), windows_build(), winlogon_shell(), current_min_animate());
    let json = snap.to_json_pretty().map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    smooth_core::store::write_atomic(path, json.as_bytes()).map_err(Error::from)?;
    Ok(snap)
}

pub fn ensure_snapshot() -> windows::core::Result<(PathBuf, BackupSnapshot)> {
    let path = backup_path();
    let snap = ensure_snapshot_at(&path)?;
    Ok((path, snap))
}

fn record_restore_point(path: &Path, snap: &mut BackupSnapshot, record: RestorePointRecord) {
    snap.restore_point = Some(record);
    if let Ok(json) = snap.to_json_pretty() {
        let _ = smooth_core::store::write_atomic(path, json.as_bytes());
    }
}

pub fn write_rescue_script_at(path: &Path, snap: &BackupSnapshot) -> windows::core::Result<()> {
    let script = render_rescue_cmd(snap);
    smooth_core::store::write_atomic(path, script.as_bytes()).map_err(Error::from)
}

pub fn write_rescue_script(snap: &BackupSnapshot) -> windows::core::Result<PathBuf> {
    let path = rescue_script_path();
    write_rescue_script_at(&path, snap)?;
    Ok(path)
}

/// Enables True Shell mode safely:
/// 1. Captures immutable `balam-backup.json` (if not already present).
/// 2. Writes standalone `BalamRescue.cmd`.
/// 3. Attempts native `SRSetRestorePointW` on first enable.
/// 4. Sets `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` (NEVER `HKLM`).
pub fn enable_true_shell(boot_exe: &Path) -> windows::core::Result<EnableReport> {
    if !boot_exe.exists() {
        return Err(Error::new(E_FAIL, "balam-boot.exe not found"));
    }
    let (backup_file, mut snap) = ensure_snapshot()?;
    let rescue_file = write_rescue_script(&snap)?;
    let rp = if snap.restore_point.as_ref().is_some_and(|r| r.status == "created") {
        RestorePointResult::Created
    } else {
        let res = create_restore_point("Balam Shell True Shell");
        record_restore_point(&backup_file, &mut snap, RestorePointRecord { created_at_utc: util::now(), status: res.code().to_string(), description: "Balam Shell True Shell".into() });
        res
    };
    let value = format!("\"{}\"", boot_exe.display());
    util::reg_set_text(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE, &value)?;
    // Avoid a redundant HKCU\Run entry once balam-boot.exe owns session startup.
    util::reg_delete(HKEY_CURRENT_USER, RUN_KEY, "BalamShell");
    Ok(EnableReport { backup_path: backup_file, rescue_path: rescue_file, restore_point: rp })
}

/// Reverts `HKCU\...\Winlogon\Shell` back to its pre-Balam state (or deletes the HKCU override).
pub fn disable_true_shell() -> windows::core::Result<()> {
    let original = std::fs::read_to_string(backup_path())
        .ok()
        .and_then(|raw| BackupSnapshot::from_json(&raw).ok())
        .and_then(|s| s.winlogon_shell_original)
        .filter(|v| !v.trim().is_empty() && !v.to_ascii_lowercase().contains("balam-boot"));
    match original {
        Some(orig) => util::reg_set_text(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE, &orig),
        None => {
            util::reg_delete(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE);
            Ok(())
        }
    }
}

/// Full safety restore: disables True Shell (HKCU only), restores `system_diet` changes,
/// restores `iMinAnimate`, restores Explorer taskbar, and starts `explorer.exe` if needed.
pub fn restore_all() -> windows::core::Result<()> {
    disable_true_shell()?;
    disable_default_file_manager();
    if let Ok(raw) = std::fs::read_to_string(backup_path()) {
        if let Ok(snap) = BackupSnapshot::from_json(&raw) {
            crate::diet::restore_all_from_backup(&snap);
        }
    }
    crate::wins::restore_min_animate();
    crate::taskbar::restore();
    if crate::taskbar::explorer_bars().is_empty() {
        let explorer = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("explorer.exe");
        let _ = std::process::Command::new(explorer).spawn();
    }
    Ok(())
}

/// Signals `Local\BalamShellReady` so `balam-boot.exe` knows initial painting succeeded within 8 s.
pub fn signal_shell_ready() -> bool {
    unsafe {
        let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(READY_EVENT_NAME)) else {
            return false;
        };
        let ok = SetEvent(ev).is_ok();
        let _ = CloseHandle(ev);
        ok
    }
}

pub fn system_status() -> SystemStatus {
    let snap = std::fs::read_to_string(backup_path()).ok().and_then(|r| BackupSnapshot::from_json(&r).ok());
    SystemStatus {
        true_shell: is_true_shell_enabled(),
        boot_exe_present: boot_exe_path().is_some(),
        windows_build: windows_build(),
        backup_exists: snap.is_some(),
        rescue_exists: rescue_script_path().exists(),
        restore_point_status: snap.and_then(|s| s.restore_point).map(|r| r.status),
    }
}

const RUN32_KEY: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const MSIX_STARTUP_ROOT: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

fn hive_startup_enabled(hive: HKEY, key: &str, value_name: &str) -> bool {
    util::reg_bytes(hive, key, value_name).is_none_or(|b| !smooth_core::boot::is_startup_approved_disabled(&b))
}

fn startup_enabled_pair(hive: HKEY, key: &str, value_name: &str) -> (bool, bool) {
    let source_ok = hive_startup_enabled(hive, key, value_name);
    let hkcu_ok = hive == HKEY_CURRENT_USER || hive_startup_enabled(HKEY_CURRENT_USER, key, value_name);
    (source_ok && hkcu_ok, source_ok)
}

fn enum_run_key(hive: HKEY, subkey: &str, approved: &str, source: StartupSource, out: &mut Vec<StartupEntry>) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(hive, &HSTRING::from(subkey), Some(0), KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return;
        }
        let mut idx = 0u32;
        let mut name_buf = [0u16; 260];
        let mut data_buf = [0u8; 2048];
        loop {
            let mut name_len = name_buf.len() as u32;
            let mut data_len = data_buf.len() as u32;
            let mut kind = 0u32;
            let status = RegEnumValueW(hkey, idx, Some(PWSTR(name_buf.as_mut_ptr())), &mut name_len, None, Some(&mut kind), Some(data_buf.as_mut_ptr()), Some(&mut data_len));
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            idx += 1;
            if status != ERROR_SUCCESS {
                continue;
            }
            if REG_VALUE_TYPE(kind) != REG_SZ && REG_VALUE_TYPE(kind) != REG_EXPAND_SZ {
                continue;
            }
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let wide: Vec<u16> = data_buf[..data_len as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let command = String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string();
            if !name.is_empty() && !command.is_empty() && !is_self_startup(&name, &command) {
                let (mut windows_enabled, mut source_enabled) = startup_enabled_pair(hive, approved, &name);
                if approved != APPROVED_RUN32_KEY && hive != HKEY_CURRENT_USER {
                    let (w32, s32) = startup_enabled_pair(hive, APPROVED_RUN32_KEY, &name);
                    windows_enabled &= w32;
                    source_enabled &= s32;
                }
                out.push(StartupEntry { name, command, source, windows_enabled, source_enabled });
            }
        }
        let _ = RegCloseKey(hkey);
    }
}

fn friendly_msix_name(pkg: &str, task: &str) -> String {
    let base = pkg.split('_').next().unwrap_or(pkg);
    let short = base.rsplit('.').next().unwrap_or(base);
    if short.is_empty() || short.eq_ignore_ascii_case("app") {
        format!("{base} ({task})")
    } else {
        short.to_string()
    }
}

fn enum_msix_startup_tasks(out: &mut Vec<StartupEntry>) {
    for pkg in util::reg_keys(HKEY_CURRENT_USER, MSIX_STARTUP_ROOT) {
        let pkg_key = format!("{MSIX_STARTUP_ROOT}\\{pkg}");
        for task in util::reg_keys(HKEY_CURRENT_USER, &pkg_key) {
            let task_key = format!("{pkg_key}\\{task}");
            let Some(state) = util::reg_u32(HKEY_CURRENT_USER, &task_key, "State") else { continue };
            let name = friendly_msix_name(&pkg, &task);
            let windows_enabled = smooth_core::boot::is_msix_startup_enabled(state);
            out.push(StartupEntry { name, command: format!("msix:{task_key}"), source: StartupSource::MsixTask, windows_enabled, source_enabled: windows_enabled });
        }
    }
}

/// Enables or disables an MSIX/UWP `StartupTask` directly in HKCU (`State = 2` vs `1 = DisabledByUser`).
pub fn set_msix_startup_enabled(command: &str, enabled: bool) -> bool {
    let Some(subkey) = command.strip_prefix("msix:") else { return false };
    if !subkey.starts_with(MSIX_STARTUP_ROOT) {
        return false;
    }
    let state: u32 = if enabled { 2 } else { 1 };
    let ok = util::reg_set_u32(HKEY_CURRENT_USER, subkey, "State", state).is_ok();
    if ok && enabled {
        let _ = util::reg_set_u32(HKEY_CURRENT_USER, subkey, "UserEnabledStartupOnce", 1);
    }
    ok
}

fn startup_approved_bytes(enabled: bool) -> [u8; 12] {
    let mut bytes = [0u8; 12];
    if enabled {
        bytes[0] = 0x02;
    } else {
        bytes[0] = 0x03;
        let ft = unsafe { GetSystemTimeAsFileTime() };
        bytes[4..8].copy_from_slice(&ft.dwLowDateTime.to_le_bytes());
        bytes[8..12].copy_from_slice(&ft.dwHighDateTime.to_le_bytes());
    }
    bytes
}

/// Repairs disabled `HKCU\...\StartupApproved\{Run,Run32,StartupFolder}` blobs that have an
/// all-zero FILETIME (`03 00 00 00 00 00 00 00 00 00 00 00`). Windows' `ShellAppRuntime.exe`
/// ignores disabled entries with zero timestamps and launches them anyway.
pub fn repair_startup_approved_timestamps() {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    let lo = ft.dwLowDateTime.to_le_bytes();
    let hi = ft.dwHighDateTime.to_le_bytes();
    for subkey in [APPROVED_RUN_KEY, APPROVED_RUN32_KEY, APPROVED_FOLDER_KEY] {
        let mut to_fix: Vec<(String, [u8; 12])> = Vec::new();
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(subkey), Some(0), KEY_READ, &mut hkey) != ERROR_SUCCESS {
                continue;
            }
            let mut idx = 0u32;
            let mut name_buf = [0u16; 260];
            let mut data_buf = [0u8; 64];
            loop {
                let mut name_len = name_buf.len() as u32;
                let mut data_len = data_buf.len() as u32;
                let mut kind = 0u32;
                let status = RegEnumValueW(hkey, idx, Some(PWSTR(name_buf.as_mut_ptr())), &mut name_len, None, Some(&mut kind), Some(data_buf.as_mut_ptr()), Some(&mut data_len));
                if status == ERROR_NO_MORE_ITEMS {
                    break;
                }
                idx += 1;
                if status != ERROR_SUCCESS || REG_VALUE_TYPE(kind) != REG_BINARY || data_len != 12 {
                    continue;
                }
                let mut bytes = [0u8; 12];
                bytes.copy_from_slice(&data_buf[..12]);
                if smooth_core::boot::is_startup_approved_disabled(&bytes) && bytes[4..12].iter().all(|&b| b == 0) {
                    bytes[4..8].copy_from_slice(&lo);
                    bytes[8..12].copy_from_slice(&hi);
                    let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                    if !name.is_empty() {
                        to_fix.push((name, bytes));
                    }
                }
            }
            let _ = RegCloseKey(hkey);
        }
        for (name, bytes) in to_fix {
            let _ = util::reg_set_bytes(HKEY_CURRENT_USER, subkey, &name, &bytes);
        }
    }
}

fn quote_win32_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

fn approved_target(entry: &StartupEntry) -> Option<(&'static str, String)> {
    let subkey = match entry.source {
        StartupSource::HkcuRun | StartupSource::HklmRun => APPROVED_RUN_KEY,
        StartupSource::HklmRun32 => APPROVED_RUN32_KEY,
        StartupSource::UserStartup | StartupSource::CommonStartup => APPROVED_FOLDER_KEY,
        StartupSource::MsixTask => return None,
    };
    let value_name = match entry.source {
        StartupSource::UserStartup | StartupSource::CommonStartup => Path::new(&entry.command).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| entry.name.clone()),
        _ => entry.name.clone(),
    };
    Some((subkey, value_name))
}

/// Writes an `HKLM\...\StartupApproved\{Run,Run32,StartupFolder}` value so Task Manager reflects
/// machine-wide startup toggles made in Balam Shell. Tries direct write first; if running non-elevated,
/// invokes `reg.exe add` via UAC (`runas`) strictly for the allowlisted `StartupApproved` subkeys.
pub fn set_hklm_startup_approved(entry: &StartupEntry, enabled: bool) -> bool {
    if !entry.source.is_hklm() {
        return false;
    }
    let Some((subkey, value_name)) = approved_target(entry) else { return false };
    if value_name.is_empty() || value_name.contains('\0') {
        return false;
    }
    let bytes = startup_approved_bytes(enabled);
    if util::reg_set_bytes(HKEY_LOCAL_MACHINE, subkey, &value_name, &bytes).is_ok() {
        return true;
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
    let full_key = format!("HKLM\\{subkey}");
    let params = format!("add {} /v {} /t REG_BINARY /d {hex} /f", quote_win32_arg(&full_key), quote_win32_arg(&value_name));
    let reg_exe = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\reg.exe");
    let verb = HSTRING::from("runas");
    let file = HSTRING::from(reg_exe.as_os_str());
    let args = HSTRING::from(&params);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: windows::core::PCWSTR(verb.as_ptr()),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut sei).is_err() {
            return false;
        }
        if !sei.hProcess.is_invalid() && !sei.hProcess.0.is_null() {
            let _ = WaitForSingleObject(sei.hProcess, 15_000);
            let mut code = 1u32;
            let _ = GetExitCodeProcess(sei.hProcess, &mut code);
            let _ = CloseHandle(sei.hProcess);
            return code == 0;
        }
    }
    false
}

/// Persists a user's enable/disable decision into Windows' own per-user `StartupApproved`
/// (or MSIX `StartupTask`) so both `balam-boot.exe` AND Windows (`ShellAppRuntime` / `explorer.exe`)
/// strictly obey the user's startup choices.
pub fn set_windows_startup_approved(entry: &StartupEntry, enabled: bool) -> bool {
    match entry.source {
        StartupSource::MsixTask => set_msix_startup_enabled(&entry.command, enabled),
        StartupSource::HkcuRun | StartupSource::HklmRun | StartupSource::HklmRun32 | StartupSource::UserStartup | StartupSource::CommonStartup => {
            let Some((subkey, value_name)) = approved_target(entry) else { return false };
            let bytes = startup_approved_bytes(enabled);
            let ok = util::reg_set_bytes(HKEY_CURRENT_USER, subkey, &value_name, &bytes).is_ok();
            // For HKLM\Run entries, also mirror to Run32 if a legacy key exists so Windows never bypasses it.
            if entry.source == StartupSource::HklmRun && util::reg_bytes(HKEY_CURRENT_USER, APPROVED_RUN32_KEY, &value_name).is_some() {
                let _ = util::reg_set_bytes(HKEY_CURRENT_USER, APPROVED_RUN32_KEY, &value_name, &bytes);
            }
            ok
        }
    }
}

fn enum_startup_folder(dir: PathBuf, hive: HKEY, source: StartupSource, out: &mut Vec<StartupEntry>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if name.is_empty() || name.eq_ignore_ascii_case("desktop") {
            continue;
        }
        let command = path.to_string_lossy().into_owned();
        if !is_self_startup(&name, &command) {
            let (windows_enabled, source_enabled) = startup_enabled_pair(hive, APPROVED_FOLDER_KEY, &file_name);
            out.push(StartupEntry { name, command, source, windows_enabled, source_enabled });
        }
    }
}

/// Enumerates Windows startup items across `HKCU\Run`, `HKLM\Run`, `HKLM\WOW6432Node\Run`,
/// both `Startup` folders, and MSIX `StartupTask` entries, preserving Windows Task Manager's exact state.
pub fn list_startup_entries() -> Vec<StartupEntry> {
    let mut out = Vec::new();
    enum_run_key(HKEY_CURRENT_USER, RUN_KEY, APPROVED_RUN_KEY, StartupSource::HkcuRun, &mut out);
    enum_run_key(HKEY_LOCAL_MACHINE, RUN_KEY, APPROVED_RUN_KEY, StartupSource::HklmRun, &mut out);
    enum_run_key(HKEY_LOCAL_MACHINE, RUN32_KEY, APPROVED_RUN32_KEY, StartupSource::HklmRun32, &mut out);
    if let Some(app_data) = std::env::var_os("APPDATA") {
        enum_startup_folder(PathBuf::from(app_data).join(r"Microsoft\Windows\Start Menu\Programs\Startup"), HKEY_CURRENT_USER, StartupSource::UserStartup, &mut out);
    }
    if let Some(prog_data) = std::env::var_os("ProgramData") {
        enum_startup_folder(PathBuf::from(prog_data).join(r"Microsoft\Windows\Start Menu\Programs\Startup"), HKEY_LOCAL_MACHINE, StartupSource::CommonStartup, &mut out);
    }
    enum_msix_startup_tasks(&mut out);
    // Show currently enabled Task Manager apps first, then disabled items alphabetically.
    out.sort_by(|a, b| b.windows_enabled.cmp(&a.windows_enabled).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())));
    out
}

pub fn load_startup_config() -> StartupConfig {
    std::fs::read_to_string(startup_config_path()).map(|s| parse_startup_toml(&s)).unwrap_or_default()
}

pub fn save_startup_config(cfg: &StartupConfig) -> windows::core::Result<()> {
    let text = render_startup_toml(cfg);
    smooth_core::store::write_atomic(&startup_config_path(), text.as_bytes()).map_err(Error::from)
}

/// Watches Windows Task Manager startup keys (`StartupApproved` in HKCU/HKLM, MSIX `SystemAppData`,
/// and `Run` keys) and notifies `post` whenever Windows changes startup apps (0% idle CPU).
pub fn watch_startup(post: crate::Post<()>) {
    util::thread("startup-watch", move || unsafe {
        let targets = [
            (HKEY_CURRENT_USER, APPROVED_ROOT_KEY, true),
            (HKEY_LOCAL_MACHINE, APPROVED_ROOT_KEY, true),
            (HKEY_CURRENT_USER, MSIX_STARTUP_ROOT, true),
            (HKEY_CURRENT_USER, RUN_KEY, false),
            (HKEY_LOCAL_MACHINE, RUN_KEY, false),
            (HKEY_LOCAL_MACHINE, RUN32_KEY, false),
        ];
        let filter = REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET;
        let mut items: Vec<(HKEY, HANDLE, bool)> = Vec::new();
        for (hive, path, subtree) in targets {
            let mut key = HKEY::default();
            if RegOpenKeyExW(hive, &HSTRING::from(path), Some(0), KEY_NOTIFY | KEY_READ, &mut key) != ERROR_SUCCESS {
                continue;
            }
            let Ok(ev) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(key);
                continue;
            };
            if RegNotifyChangeKeyValue(key, subtree, filter, Some(ev), true) == ERROR_SUCCESS {
                items.push((key, ev, subtree));
            } else {
                let _ = RegCloseKey(key);
                let _ = CloseHandle(ev);
            }
        }
        while !items.is_empty() {
            let handles: Vec<HANDLE> = items.iter().map(|(_, ev, _)| *ev).collect();
            let r = WaitForMultipleObjects(&handles, false, INFINITE);
            let idx = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            if idx >= items.len() {
                break;
            }
            let (key, ev, subtree) = items[idx];
            if RegNotifyChangeKeyValue(key, subtree, filter, Some(ev), true) != ERROR_SUCCESS {
                let _ = RegCloseKey(key);
                let _ = CloseHandle(ev);
                items.remove(idx);
            }
            post(());
        }
        for (key, ev, _) in items {
            let _ = RegCloseKey(key);
            let _ = CloseHandle(ev);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_build_reads_real_version() {
        let b = windows_build();
        let parts: Vec<_> = b.split('.').collect();
        assert_eq!(parts.len(), 4, "expected major.minor.build.ubr, got {b}");
        assert!(parts[0].parse::<u32>().unwrap() >= 10);
    }

    #[test]
    fn snapshot_is_immutable_and_rescue_cmd_writes_cleanly() {
        let dir = std::env::temp_dir().join(format!("balam-backup-test-{}", std::process::id()));
        let snap_path = dir.join("backups").join("balam-backup.json");
        let rescue_path = dir.join("BalamRescue.cmd");

        let first = ensure_snapshot_at(&snap_path).expect("initial snapshot");
        assert!(snap_path.exists());
        // Calling again must preserve the original snapshot verbatim (idempotent & immutable).
        let second = ensure_snapshot_at(&snap_path).expect("second snapshot");
        assert_eq!(first, second);

        write_rescue_script_at(&rescue_path, &first).expect("write rescue cmd");
        let cmd = std::fs::read_to_string(&rescue_path).expect("read rescue cmd");
        assert!(cmd.contains("HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon"));
        assert!(!cmd.to_ascii_uppercase().contains("HKLM\\"));
        assert!(cmd.contains("explorer.exe"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn win32_arg_quoting_and_startup_approved_bytes_are_valid() {
        assert_eq!(quote_win32_arg("SecurityHealth"), "\"SecurityHealth\"");
        assert_eq!(quote_win32_arg(r#"Foo "Bar"\"#), r#""Foo \"Bar\"\\""#);
        let en = startup_approved_bytes(true);
        assert_eq!(en, [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(!smooth_core::boot::is_startup_approved_disabled(&en));
        let dis = startup_approved_bytes(false);
        assert_eq!(dis[0], 0x03);
        assert!(smooth_core::boot::is_startup_approved_disabled(&dis));
        assert!(dis[4..12].iter().any(|&b| b != 0), "disabled blob carries Windows FILETIME");
    }
}
