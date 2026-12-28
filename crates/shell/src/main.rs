#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod clips;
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

use smooth_platform::{taskbar, util, wins};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "balam-shell [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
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
        "" | "--try" => run(first == "--try"),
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
            taskbar::restore();
            wins::restore_min_animate();
        }
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        "--update" => {
            if let Err(e) = update::cli_update(arg(1) == "--force") {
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

fn run(trial: bool) {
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
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("SMOOTH_TEST").is_some(), screens };
    if !how.hands_off {
        // Wait for Explorer/DWM at cold-boot logon so the initial DesktopWindowTarget never binds to a black backdrop.
        util::wait_shell_ready(Duration::from_secs(10));
    }
    if !trial {
        // A copy that did not end properly may have left the taskbar hidden.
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
            taskbar::give_back(PATIENCE);
            wins::restore_min_animate();
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            wins::restore_min_animate();
            std::process::exit(guard::PANIC as i32);
        }
    }
}

fn replace_ignore_case(text: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let target: Vec<String> = needle.chars().map(|c| c.to_lowercase().collect()).collect();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    if target.len() > chars.len() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let (mut i, mut last) = (0, 0);
    while i + target.len() <= chars.len() {
        let matches = target.iter().enumerate().all(|(k, t)| chars[i + k].1.to_lowercase().eq(t.chars()));
        if matches {
            out.push_str(&text[last..chars[i].0]);
            out.push_str(replacement);
            i += target.len();
            last = chars.get(i).map_or(text.len(), |&(b, _)| b);
        } else {
            i += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

fn sanitize_crash_with(text: &str, user_profile: Option<&str>, username: Option<&str>, computer_name: Option<&str>) -> String {
    let mut out = text.to_string();
    // Replace USERPROFILE before USERNAME so full profile paths collapse to <USER> instead of leaking C:\Users\.
    if let Some(profile) = user_profile.map(|s| s.trim_end_matches(['\\', '/'])).filter(|s| !s.is_empty()) {
        out = replace_ignore_case(&out, profile, "<USER>");
        let slash = profile.replace('\\', "/");
        if slash != profile {
            out = replace_ignore_case(&out, &slash, "<USER>");
        }
    }
    if let Some(user) = username.filter(|s| !s.is_empty()) {
        out = replace_ignore_case(&out, user, "<USER>");
    }
    if let Some(host) = computer_name.filter(|s| !s.is_empty()) {
        out = replace_ignore_case(&out, host, "<HOST>");
    }
    out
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
