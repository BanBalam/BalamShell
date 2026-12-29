#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod clips;
mod desktop;
mod drop;
mod guard;
mod icons;
mod input;
mod install;
mod jobs;
mod layout;
mod overlay;
mod pick;
mod render;
mod search;
mod state;
mod surface;
mod take;
mod ui;
mod uia;
mod update;
mod views;
mod win;
mod win_anim;

use smooth_platform::{notify, taskbar, util, wins};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "balam-shell [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --desktop-preview  enable the Balam Desktop canvas in safe/trial mode
  --shell-mode  launched by balam-boot.exe as the user shell (signals Local\\BalamShellReady)
  --quit        end the running copy
  --restore     bring the Windows taskbar back
  --install     copy to your programs, with a shortcut (replaces any older copy cleanly)
  --update      download and install the latest GitHub release in place (--force to reinstall)
  --uninstall   remove that copy
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version" | "--update") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_language(util::system_look().language);
    match first {
        "" | "--try" | "--shell-mode" | "--desktop-preview" => {
            let trial = args.iter().any(|a| a == "--try");
            let shell_mode = args.iter().any(|a| a == "--shell-mode");
            let desktop_preview = args.iter().any(|a| a == "--desktop-preview");
            run(trial, shell_mode, desktop_preview);
        }
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => {
            notify::restore_banners();
            smooth_platform::backup::disable_default_file_manager();
            taskbar::restore();
            wins::restore_min_animate();
            wins::restore_minimized_windows();
        }
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        "--update" => {
            let force = args.iter().any(|a| a == "--force");
            let staging = args.iter().any(|a| a == "--staging");
            if let Err(e) = update::cli_update(force, staging) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool, shell_mode: bool, desktop_preview: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("BALAM_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, shell_mode, desktop_preview, hands_off: var("BALAM_TEST").is_some(), screens };
    if !how.hands_off {
        if shell_mode {
            // In True Shell Mode explorer.exe does not exist, so wait for DWM composition itself
            // before binding DesktopWindowTarget / HostBackdropBrush at cold boot.
            util::wait_dwm_ready(Duration::from_secs(8));
        } else {
            // Wait for Explorer/DWM at cold-boot logon so the initial DesktopWindowTarget never binds to a black backdrop.
            util::wait_shell_ready(Duration::from_secs(10));
        }
    }
    if !trial && !shell_mode {
        // A copy that did not end properly may have left the taskbar hidden or banners suppressed.
        notify::restore_banners();
        taskbar::give_back(PATIENCE);
        guard::start();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = sanitize_crash(&format!("{} {}\n{p}\n{}\n", smooth_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture()));
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            notify::restore_banners();
            if !shell_mode {
                taskbar::give_back(PATIENCE);
            }
            wins::restore_min_animate();
            wins::restore_minimized_windows();
            if !shell_mode {
                install::failed(&e);
            }
            std::process::exit(1);
        }
        Err(_) => {
            notify::restore_banners();
            if !shell_mode {
                taskbar::give_back(PATIENCE);
            }
            wins::restore_min_animate();
            wins::restore_minimized_windows();
            std::process::exit(guard::PANIC as i32);
        }
    }
}

fn sanitize_crash_with(text: &str, user_profile: Option<&str>, username: Option<&str>, computer_name: Option<&str>) -> String {
    smooth_core::boot::sanitize_log(text, user_profile, username, computer_name)
}

fn sanitize_crash(text: &str) -> String {
    let env = |k| std::env::var(k).ok();
    sanitize_crash_with(text, env("USERPROFILE").as_deref(), env("USERNAME").as_deref(), env("COMPUTERNAME").as_deref())
}

#[cfg(test)]
mod tests {
    use super::sanitize_crash_with;

    #[test]
    fn sanitizes_profile_username_and_host() {
        let raw = "panic at C:\\Users\\Alice\\AppData\\Local\\BalamShell\\config.toml\nuri: file:///c:/users/alice/docs\nuser=ALICE host=WORKSTATION-01 (workstation-01)\n";
        let clean = sanitize_crash_with(raw, Some(r"C:\Users\Alice\"), Some("Alice"), Some("WORKSTATION-01"));
        assert_eq!(clean, "panic at <USER>\\AppData\\Local\\BalamShell\\config.toml\nuri: file:///<USER>/docs\nuser=<USER> host=<HOST> (<HOST>)\n");
        assert!(!clean.to_lowercase().contains("alice"));
        assert!(!clean.to_lowercase().contains("workstation-01"));
    }

    #[test]
    fn ignores_empty_or_missing_env_values() {
        let raw = "Balam Shell 0.6.9\npanic at crates/shell/src/main.rs:1\n";
        assert_eq!(sanitize_crash_with(raw, None, Some(""), None), raw);
    }
}
