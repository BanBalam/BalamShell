//! `balam-boot.exe` — minimal, resilient session supervisor for Balam Shell.
//!
//! Security & reliability invariants:
//! - Zero Direct2D / DirectComposition / WinRT / external crate dependencies.
//! - Modifies ONLY `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` (never `HKLM`).
//! - Immediate `Shift` key bypass boots `C:\Windows\explorer.exe` directly.
//! - Signals `ShellDesktopSwitchEvent` so Windows logon finishes in < 1 s.
//! - 8-second `Local\BalamShellReady` watchdog + 2-crashes-in-60s rollback to `explorer.exe`
//!   with sanitized `crash-update.log`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod logic;
mod win32;

use logic::{
    is_self_startup, is_startup_approved_disabled, parse_startup_toml, render_backup_json, render_rescue_cmd, sanitize_log, RollbackReason, StartupRule, Watchdog, WatchdogDecision, READY_TIMEOUT_MS,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use win32::{
    create_named_event, create_restore_point, enable_per_monitor_dpi, get_min_animate, launch_explorer, mark_windows_startup_run, reg_delete_value, reg_enum_sz, reg_read_binary, reg_read_sz,
    reg_write_sz, set_min_animate, shell_open, shift_held, signal_shell_ready_events, spawn_command_line, trim_working_set, windows_build, AttachConsole, CloseHandle, GetExitCodeProcess, ResetEvent,
    TerminateProcess, WaitForMultipleObjects, WaitForSingleObject, ATTACH_PARENT_PROCESS, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, INFINITE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};

const WINLOGON_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const SHELL_VALUE: &str = "Shell";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const READY_EVENT: &str = r"Local\BalamShellReady";

const HELP: &str = "balam-boot [option]
  (nothing)         session supervisor: Shift bypass -> ShellDesktopSwitchEvent -> watchdog
  --enable-shell    create backup + rescue script + restore point and enable HKCU True Shell
  --disable-shell   remove HKCU Winlogon\\Shell override (return to explorer.exe)
  --restore-all     disable True Shell, restore animations/taskbar, and start explorer.exe
  --status          show current True Shell mode, Windows build, and safety-net status
  --simulate-hang   protected drill: test timeout rollback & sanitized crash-update.log (dry-run)
  --simulate-crash  protected drill: test double-crash rollback & crash-update.log (dry-run)
  --version";

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BALAM_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("BalamShell")
}

fn backup_path() -> PathBuf {
    data_dir().join("backups").join("balam-backup.json")
}

fn rescue_path() -> PathBuf {
    if std::env::var_os("BALAM_HOME").is_some() {
        return data_dir().join("BalamRescue.cmd");
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\BalamShell\BalamRescue.cmd")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    let _ = std::fs::remove_file(path);
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

fn sibling_shell_exe() -> Option<PathBuf> {
    if let Ok(cur) = std::env::current_exe() {
        let sib = cur.with_file_name("balam-shell.exe");
        if sib.exists() {
            return Some(sib);
        }
    }
    let installed = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\BalamShell\balam-shell.exe");
    installed.exists().then_some(installed)
}

fn is_true_shell_enabled() -> bool {
    reg_read_sz(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE).is_some_and(|s| s.to_ascii_lowercase().contains("balam-boot.exe"))
}

fn enable_shell() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let build = windows_build();
    let orig_shell = reg_read_sz(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE).filter(|s| !s.trim().is_empty() && !s.to_ascii_lowercase().contains("balam-boot"));
    let orig_anim = get_min_animate();
    let bp = backup_path();
    let rp_status = if bp.exists() {
        "existing"
    } else {
        let st = create_restore_point("Balam Shell True Shell");
        let json = render_backup_json(now_secs(), &build, orig_shell.as_deref(), orig_anim, Some(st));
        write_atomic(&bp, json.as_bytes()).map_err(|e| e.to_string())?;
        st
    };
    let cmd = render_rescue_cmd(&build, orig_shell.as_deref(), orig_anim);
    let rp = rescue_path();
    write_atomic(&rp, cmd.as_bytes()).map_err(|e| e.to_string())?;
    let value = format!("\"{}\"", exe.display());
    reg_write_sz(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE, &value).map_err(|rc| format!("registry error {rc}"))?;
    println!("True Shell enabled (HKCU only).");
    println!("  Backup:        {}", bp.display());
    println!("  Rescue script: {}", rp.display());
    println!("  Restore point: {rp_status}");
    Ok(())
}

fn disable_shell() {
    reg_delete_value(HKEY_CURRENT_USER, WINLOGON_KEY, SHELL_VALUE);
}

fn restore_all() {
    disable_shell();
    let anim_file = data_dir().join("anim.txt");
    let anim_val = std::fs::read_to_string(&anim_file).ok().and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(1);
    set_min_animate(anim_val);
    let _ = std::fs::remove_file(&anim_file);
    let _ = std::fs::remove_file(data_dir().join("taskbar.txt"));
    launch_explorer();
}

fn print_status() {
    let mode = if is_true_shell_enabled() { "True Shell (balam-boot)" } else { "Safe Mode (explorer.exe)" };
    println!("Mode:          {mode}");
    println!("Windows build: {}", windows_build());
    println!("Backup JSON:   {} ({})", backup_path().display(), if backup_path().exists() { "ok" } else { "not created" });
    println!("Rescue script: {} ({})", rescue_path().display(), if rescue_path().exists() { "ok" } else { "not created" });
    println!("Startup TOML:  {}", data_dir().join("startup.toml").display());
}

fn write_crash_update_log(reason: RollbackReason, exit_code: Option<u32>, dry_run: bool) {
    let dir = data_dir();
    let crash_tail = std::fs::read_to_string(dir.join("crash.txt")).ok().map(|raw| {
        let lines: Vec<&str> = raw.lines().collect();
        let start = lines.len().saturating_sub(40);
        let excerpt = lines[start..].join("\n");
        let max_bytes = 4096;
        if excerpt.len() > max_bytes {
            excerpt[excerpt.len() - max_bytes..].to_string()
        } else {
            excerpt
        }
    });
    let mut report = format!(
        "Balam Boot Rollback Report\n\
         version: {}\n\
         timestamp_utc: {}\n\
         windows_build: {}\n\
         dry_run: {}\n\
         reason: {}\n",
        env!("CARGO_PKG_VERSION"),
        now_secs(),
        windows_build(),
        dry_run,
        reason.describe()
    );
    if let Some(code) = exit_code {
        report.push_str(&format!("exit_code: {code} (0x{code:08x})\n"));
    }
    if let Some(excerpt) = crash_tail {
        report.push_str("\n--- last crash.txt excerpt ---\n");
        report.push_str(&excerpt);
        report.push('\n');
    }
    let clean = sanitize_log(&report);
    let _ = write_atomic(&dir.join("crash-update.log"), clean.as_bytes());
}

fn rollback(reason: RollbackReason, exit_code: Option<u32>, dry_run: bool) {
    if !dry_run {
        disable_shell();
        let anim_file = data_dir().join("anim.txt");
        if let Ok(raw) = std::fs::read_to_string(&anim_file) {
            let val = raw.trim().parse::<i32>().unwrap_or(1);
            set_min_animate(val);
            let _ = std::fs::remove_file(&anim_file);
        }
        let _ = signal_shell_ready_events();
        launch_explorer();
    }
    write_crash_update_log(reason, exit_code, dry_run);
}

enum LaunchTarget {
    Command(String),
    File(PathBuf),
}

const APPROVED_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_RUN32_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
const APPROVED_FOLDER_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const RUN32_KEY: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";

fn windows_startup_enabled(hive: HKEY, key: &str, name: &str) -> bool {
    // Check both the source hive AND per-user HKCU override (Task Manager disables HKLM items in either).
    let hive_ok = reg_read_binary(hive, key, name).is_none_or(|b| !is_startup_approved_disabled(&b));
    let hkcu_ok = hive == HKEY_CURRENT_USER || reg_read_binary(HKEY_CURRENT_USER, key, name).is_none_or(|b| !is_startup_approved_disabled(&b));
    hive_ok && hkcu_ok
}

fn launch_startup_items() {
    // Tell Windows this session's startup items are owned by Balam so ShellAppRuntime/Explorer never re-run them.
    mark_windows_startup_run();
    let cfg_text = std::fs::read_to_string(data_dir().join("startup.toml")).unwrap_or_default();
    let cfg = parse_startup_toml(&cfg_text);
    let mut immediate: Vec<LaunchTarget> = Vec::new();
    let mut delayed: Vec<(u32, LaunchTarget)> = Vec::new();

    for (hive, subkey, approved) in [(HKEY_CURRENT_USER, RUN_KEY, APPROVED_RUN_KEY), (HKEY_LOCAL_MACHINE, RUN_KEY, APPROVED_RUN_KEY), (HKEY_LOCAL_MACHINE, RUN32_KEY, APPROVED_RUN32_KEY)] {
        for (name, cmd) in reg_enum_sz(hive, subkey) {
            if is_self_startup(&name, &cmd) {
                continue;
            }
            let win_enabled =
                windows_startup_enabled(hive, approved, &name) && (approved == APPROVED_RUN32_KEY || hive == HKEY_CURRENT_USER || windows_startup_enabled(hive, APPROVED_RUN32_KEY, &name));
            match cfg.effective_rule_with_windows(&name, &cmd, win_enabled) {
                StartupRule::Allow => immediate.push(LaunchTarget::Command(cmd)),
                StartupRule::Delay(secs) => delayed.push((secs, LaunchTarget::Command(cmd))),
                StartupRule::Block => {}
            }
        }
    }

    let mut folders = Vec::new();
    if let Some(app_data) = std::env::var_os("APPDATA") {
        folders.push((HKEY_CURRENT_USER, PathBuf::from(app_data).join(r"Microsoft\Windows\Start Menu\Programs\Startup")));
    }
    if let Some(prog_data) = std::env::var_os("ProgramData") {
        folders.push((HKEY_LOCAL_MACHINE, PathBuf::from(prog_data).join(r"Microsoft\Windows\Start Menu\Programs\Startup")));
    }
    for (hive, dir) in folders {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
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
            let cmd = path.to_string_lossy().into_owned();
            if is_self_startup(&name, &cmd) {
                continue;
            }
            let win_enabled = windows_startup_enabled(hive, APPROVED_FOLDER_KEY, &file_name);
            match cfg.effective_rule_with_windows(&name, &cmd, win_enabled) {
                StartupRule::Allow => immediate.push(LaunchTarget::File(path)),
                StartupRule::Delay(secs) => delayed.push((secs, LaunchTarget::File(path))),
                StartupRule::Block => {}
            }
        }
    }

    if immediate.is_empty() && delayed.is_empty() {
        trim_working_set();
        return;
    }

    delayed.sort_by_key(|(s, _)| *s);
    let _ = std::thread::Builder::new().name("balam-startup".into()).spawn(move || {
        // Wait briefly so the painted desktop settles and SPI_SETWORKAREA propagates before startup windows launch.
        std::thread::sleep(Duration::from_millis(1200));
        let fire = |target: &LaunchTarget| match target {
            LaunchTarget::Command(cmd) => {
                let _ = spawn_command_line(cmd, false);
            }
            LaunchTarget::File(path) => shell_open(path),
        };
        for item in &immediate {
            fire(item);
            std::thread::sleep(Duration::from_millis(200));
        }
        let mut elapsed = 0u32;
        for (secs, target) in delayed {
            let wait = secs.saturating_sub(elapsed);
            if wait > 0 {
                std::thread::sleep(Duration::from_secs(wait as u64));
                elapsed = secs;
            }
            fire(&target);
            std::thread::sleep(Duration::from_millis(150));
        }
        trim_working_set();
    });
}

fn supervise(cmdline: &str, timeout_ms: u32, dry_run: bool, run_startup: bool) -> i32 {
    let Some(ready_ev) = create_named_event(READY_EVENT) else {
        rollback(RollbackReason::SpawnFailed, None, dry_run);
        return 1;
    };
    let mut watchdog = Watchdog::default();
    let mut startup_done = !run_startup;

    let exit_status = loop {
        unsafe {
            let _ = ResetEvent(ready_ev);
        }
        let Some(child) = spawn_command_line(cmdline, true) else {
            if let WatchdogDecision::Rollback(reason) = watchdog.on_spawn_failed() {
                rollback(reason, None, dry_run);
            }
            break 1;
        };
        let handles = [ready_ev, child];
        let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout_ms) };
        if wait == WAIT_OBJECT_0 {
            if !startup_done {
                startup_done = true;
                // Signal Winlogon ONLY after balam-shell has painted its wallpaper & Liquid Glass bar
                // so the sign-in screen fades directly into the ready desktop with zero grey flash.
                if !dry_run {
                    let _ = signal_shell_ready_events();
                }
                launch_startup_items();
            }
            // Drop working set to < 2 MB while sleeping with 0% CPU until balam-shell exits.
            trim_working_set();
            unsafe {
                let _ = WaitForSingleObject(child, INFINITE);
            }
        } else if wait == WAIT_TIMEOUT {
            unsafe {
                let _ = TerminateProcess(child, 1);
                let _ = CloseHandle(child);
            }
            if let WatchdogDecision::Rollback(reason) = watchdog.on_timeout() {
                rollback(reason, Some(1), dry_run);
            }
            break if dry_run { 0 } else { 1 };
        }
        // Either child exited before ready (WAIT_OBJECT_0 + 1) or exited after running.
        let mut code: u32 = 1;
        unsafe {
            let _ = GetExitCodeProcess(child, &mut code);
            let _ = CloseHandle(child);
        }
        match watchdog.on_exit(now_secs(), code) {
            WatchdogDecision::ExitClean => break 0,
            WatchdogDecision::Restart => continue,
            WatchdogDecision::Rollback(reason) => {
                rollback(reason, Some(code), dry_run);
                break if dry_run { 0 } else { 1 };
            }
        }
    };

    unsafe {
        let _ = CloseHandle(ready_ev);
    }
    exit_status
}

fn run_session() -> i32 {
    // 1. Immediate Shift bypass -> launch Explorer directly and exit cleanly.
    if shift_held() {
        let _ = signal_shell_ready_events();
        launch_explorer();
        return 0;
    }

    // 2. Locate balam-shell.exe and supervise with 8-second watchdog; Winlogon switch events
    //    are signaled the exact millisecond Local\BalamShellReady fires after first paint.
    let Some(shell) = sibling_shell_exe() else {
        rollback(RollbackReason::SpawnFailed, None, false);
        return 1;
    };
    let cmd = format!("\"{}\" --shell-mode", shell.display());
    supervise(&cmd, READY_TIMEOUT_MS, false, true)
}

fn main() {
    enable_per_monitor_dpi();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map_or("", |s| s.as_str());
    if !first.is_empty() && !matches!(first, "--drill-sleep" | "--drill-crash") {
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    match first {
        "" => std::process::exit(run_session()),
        "--enable-shell" => {
            if let Err(e) = enable_shell() {
                eprintln!("Failed to enable True Shell: {e}");
                std::process::exit(1);
            }
        }
        "--disable-shell" => {
            disable_shell();
            println!("True Shell disabled (HKCU Winlogon\\Shell cleared).");
        }
        "--restore-all" => {
            restore_all();
            println!("Restored Windows shell, animations, and started explorer.exe.");
        }
        "--status" => print_status(),
        "--version" => println!("Balam Boot {}", env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        "--simulate-hang" => {
            let ms = args.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(READY_TIMEOUT_MS).clamp(100, 15_000);
            let self_exe = std::env::current_exe().unwrap_or_default();
            let cmd = format!("\"{}\" --drill-sleep", self_exe.display());
            let code = supervise(&cmd, ms, true, false);
            println!("Simulated hang rollback finished (dry-run, log={})", data_dir().join("crash-update.log").display());
            std::process::exit(code);
        }
        "--simulate-crash" => {
            let self_exe = std::env::current_exe().unwrap_or_default();
            let cmd = format!("\"{}\" --drill-crash", self_exe.display());
            let code = supervise(&cmd, READY_TIMEOUT_MS, true, false);
            println!("Simulated crash-loop rollback finished (dry-run, log={})", data_dir().join("crash-update.log").display());
            std::process::exit(code);
        }
        "--drill-sleep" => {
            std::thread::sleep(Duration::from_secs(30));
        }
        "--drill-crash" => {
            std::process::exit(101);
        }
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}
