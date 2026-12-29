//! `balam-launcher.exe` — Ultralight instant-start launcher, crash watchdog, and one-shot
//! post-boot RAM optimizer for Balam Shell on native Windows 11 (`explorer.exe` intact).
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod policy;
mod win32;

use crate::policy::{WatchDecision, Watchdog};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

const SINGLETON_MUTEX: &str = r"Local\BalamLauncherSingleton";
const STOP_EVENT: &str = r"Local\BalamLauncherStop";
const UI_READY_EVENT: &str = r"Local\BalamShellUiReady";

const HELP: &str = "balam-launcher [option]
  (nothing) | --daemon  start Balam Shell immediately, hide native taskbar, trim boot RAM once, and watch for crashes
  --restore-default     stop Balam Shell + watchdog, restore native taskbar & Winlogon, and remove scheduled task
  --restore             stop Balam Shell + watchdog and restore native taskbar (keeps scheduled task)
  --register-task       register zero-delay AtLogOn Scheduled Task (Priority = 4) and verify Winlogon
  --unregister-task     remove the BalamShellAutostart Scheduled Task
  --version";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map_or("", |s| s.as_str());
    match first {
        "" | "--daemon" => run_daemon(),
        "--restore-default" => restore_default(true),
        "--restore" => restore_default(false),
        "--register-task" => {
            let exe = std::env::current_exe().unwrap_or_default();
            if let Err(e) = win32::register_logon_task(&exe) {
                eprintln!("register-task failed: {e}");
                std::process::exit(1);
            }
        }
        "--unregister-task" => {
            let _ = win32::unregister_logon_task();
        }
        "--version" => println!("balam-launcher {}", env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn find_shell_exe() -> Option<PathBuf> {
    if let Ok(cur) = std::env::current_exe() {
        let sibling = cur.with_file_name("balam-shell.exe");
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    let installed = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\BalamShell\balam-shell.exe");
    installed.is_file().then_some(installed)
}

fn run_daemon() {
    let Some(_singleton) = win32::acquire_singleton(SINGLETON_MUTEX) else {
        return;
    };
    let Some(shell_exe) = find_shell_exe() else {
        return;
    };

    // Boost briefly during logon startup, then return to normal priority once settled.
    win32::set_self_priority(true);
    win32::ensure_winlogon_native();

    let stop_ev = win32::create_event(STOP_EVENT, true);
    if let Some(ev) = stop_ev {
        win32::reset_event(ev);
    }
    let ready_ev = win32::create_event(UI_READY_EVENT, true);

    // 1. Hide native Explorer taskbars on the very first millisecond they exist (zero flicker).
    win32::wait_and_hide_native_taskbar(Duration::from_secs(5));

    let started = Instant::now();
    let mut watchdog = Watchdog::default();
    let mut boot_cleanup_done = false;

    loop {
        if let Some(ev) = stop_ev {
            if win32::wait_single(ev, 0) == win32::WAIT_OBJECT_0 {
                break;
            }
        }
        if let Some(ev) = ready_ev {
            win32::reset_event(ev);
        }

        // 2. Spawn balam-shell.exe in `--managed` mode (skips duplicate guard process).
        let mut child = match Command::new(&shell_exe).arg("--managed").creation_flags(win32::CREATE_NEW_PROCESS_GROUP).spawn() {
            Ok(c) => c,
            Err(_) => {
                win32::restore_native_taskbars();
                break;
            }
        };

        // 3. One-shot post-boot selective cleanup & RAM trim ONCE after Balam Shell renders.
        if !boot_cleanup_done {
            boot_cleanup_done = true;
            if let Some(ev) = ready_ev {
                let _ = win32::wait_single(ev, 6000);
            } else {
                std::thread::sleep(Duration::from_millis(1200));
            }
            // Brief settle so Explorer and Balam Shell finish initial logon I/O, then trim ONCE.
            std::thread::sleep(Duration::from_millis(800));
            let _ = win32::close_redundant_aux_processes();
            let _ = win32::trim_native_shell_once();
            win32::set_self_priority(false);
            win32::trim_self_working_set();
        }

        // 4. Zero-CPU wait on child process exit OR external stop signal.
        let child_handle = child.as_raw_handle() as win32::Handle;
        let stop_signaled = match stop_ev {
            Some(ev) => win32::wait_either(child_handle, ev, win32::INFINITE) == win32::WAIT_OBJECT_0 + 1,
            None => {
                let _ = win32::wait_single(child_handle, win32::INFINITE);
                false
            }
        };

        if stop_signaled {
            if let Some(pid) = win32::quit_running_balam_shell() {
                let _ = win32::wait_pid_exit(pid, Duration::from_secs(5));
            }
            let _ = child.kill();
            let _ = child.wait();
            win32::restore_native_taskbars();
            break;
        }

        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1) as u32;
        match watchdog.on_exit(started.elapsed().as_secs(), code) {
            WatchDecision::ExitClean => {
                // Controlled exit (`--quit` or Settings > Quit): restore native taskbar cleanly.
                win32::restore_native_taskbars();
                break;
            }
            WatchDecision::Restart => {
                // Unexpected crash: keep native taskbar hidden and relaunch immediately.
                let _ = win32::hide_native_taskbars_now();
                std::thread::sleep(Duration::from_millis(50));
            }
            WatchDecision::RestoreAndExit => {
                // Crash loop safeguard: always return native Windows taskbar cleanly.
                win32::restore_native_taskbars();
                break;
            }
        }
    }

    if let Some(ev) = ready_ev {
        win32::close_handle(ev);
    }
    if let Some(ev) = stop_ev {
        win32::close_handle(ev);
    }
}

fn restore_default(remove_task: bool) {
    // 1. Signal watchdog to stop so it will not relaunch Balam Shell.
    let _ = win32::signal_named_event(STOP_EVENT);

    // 2. Gracefully quit running Balam Shell.
    if let Some(pid) = win32::quit_running_balam_shell() {
        let _ = win32::wait_pid_exit(pid, Duration::from_secs(5));
    }

    // 3. Restore native Windows taskbar, verify Winlogon\Shell is explorer.exe, ensure Explorer is running.
    win32::ensure_winlogon_native();
    win32::restore_native_taskbars();
    win32::ensure_explorer_running();

    // 4. Optionally unregister the Scheduled Task to return to factory state.
    if remove_task {
        let _ = win32::unregister_logon_task();
    }
}
