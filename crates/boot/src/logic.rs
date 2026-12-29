//! Pure, zero-dependency supervisor logic for `balam-boot.exe`:
//! - Watchdog state machine (8 s ready timeout + 2 crashes in < 60 s)
//! - `startup.toml` parser and filter (with Edge AutoLaunch preset)
//! - Log sanitization (`%USERPROFILE%`, `%USERNAME%`, `%COMPUTERNAME%` -> `<USER>` / `<HOST>`)
//! - Minimal JSON snapshot & `BalamRescue.cmd` generation

pub const READY_TIMEOUT_MS: u32 = 8_000;
pub const CRASH_WINDOW_SECS: u64 = 60;
pub const MAX_CRASHES_IN_WINDOW: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollbackReason {
    ReadyTimeout,
    CrashLoop { count: usize, exit_code: u32 },
    SpawnFailed,
}

impl RollbackReason {
    pub fn describe(self) -> String {
        match self {
            RollbackReason::ReadyTimeout => "ready_timeout (balam-shell did not signal Local\\BalamShellReady within 8s)".into(),
            RollbackReason::CrashLoop { count, exit_code } => format!("crash_loop ({count} crashes within <60s, last exit_code=0x{exit_code:08x} / {exit_code})"),
            RollbackReason::SpawnFailed => "spawn_failed (could not start balam-shell.exe)".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchdogDecision {
    ExitClean,
    Restart,
    Rollback(RollbackReason),
}

#[derive(Clone, Debug, Default)]
pub struct Watchdog {
    crashes: Vec<u64>,
}

impl Watchdog {
    pub fn on_timeout(&mut self) -> WatchdogDecision {
        WatchdogDecision::Rollback(RollbackReason::ReadyTimeout)
    }

    pub fn on_spawn_failed(&mut self) -> WatchdogDecision {
        WatchdogDecision::Rollback(RollbackReason::SpawnFailed)
    }

    pub fn on_exit(&mut self, now_secs: u64, exit_code: u32) -> WatchdogDecision {
        if exit_code == 0 {
            return WatchdogDecision::ExitClean;
        }
        self.crashes.retain(|&t| now_secs.saturating_sub(t) < CRASH_WINDOW_SECS);
        self.crashes.push(now_secs);
        if self.crashes.len() >= MAX_CRASHES_IN_WINDOW {
            WatchdogDecision::Rollback(RollbackReason::CrashLoop { count: self.crashes.len(), exit_code })
        } else {
            WatchdogDecision::Restart
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupRule {
    Allow,
    Delay(u32),
    Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupConfig {
    pub block_edge_autolaunch: bool,
    pub rules: Vec<(String, StartupRule)>,
}

impl Default for StartupConfig {
    fn default() -> Self {
        Self { block_edge_autolaunch: true, rules: Vec::new() }
    }
}

/// Interprets Windows Task Manager's `StartupApproved` binary record:
/// odd first byte (`0x01`, `0x03`, `0x07`, …) means disabled in Windows.
pub fn is_startup_approved_disabled(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|b| (b & 1) != 0)
}

impl StartupConfig {
    #[cfg(test)]
    pub fn effective_rule(&self, name: &str, command: &str) -> StartupRule {
        self.effective_rule_with_windows(name, command, true)
    }

    pub fn effective_rule_with_windows(&self, name: &str, command: &str, windows_enabled: bool) -> StartupRule {
        let lower = name.trim().to_ascii_lowercase();
        for (pat_raw, rule) in &self.rules {
            let pat = pat_raw.trim().to_ascii_lowercase();
            if pat.is_empty() {
                continue;
            }
            let matched = if let Some(prefix) = pat.strip_suffix('*') { lower.starts_with(prefix) } else { lower == pat };
            if matched {
                return *rule;
            }
        }
        if !windows_enabled {
            return StartupRule::Block;
        }
        if self.block_edge_autolaunch && (lower.starts_with("microsoftedgeautolaunch") || command.to_ascii_lowercase().contains("msedge.exe\" --no-startup-window")) {
            return StartupRule::Block;
        }
        StartupRule::Allow
    }
}

pub fn is_self_startup(name: &str, command: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    let c = command.to_ascii_lowercase();
    n == "balam shell" || n == "balamshell" || n == "balam-boot" || c.contains("balam-shell.exe") || c.contains("balam-boot.exe")
}

fn unquote(v: &str) -> String {
    let s = v.trim();
    if let Some(inner) = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        inner.replace("\\\"", "\"").replace("\\\\", "\\")
    } else if let Some(inner) = s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        inner.to_string()
    } else {
        s.to_string()
    }
}

pub fn parse_startup_toml(raw: &str) -> StartupConfig {
    let mut cfg = StartupConfig::default();
    let mut in_rule = false;
    let mut name = String::new();
    let mut mode = String::new();
    let mut delay = 10u32;

    let flush = |cfg: &mut StartupConfig, in_rule: bool, name: &mut String, mode: &mut String, delay: &mut u32| {
        if in_rule && !name.is_empty() {
            let rule = match mode.to_ascii_lowercase().as_str() {
                "block" => StartupRule::Block,
                "delay" => StartupRule::Delay((*delay).clamp(1, 300)),
                _ => StartupRule::Allow,
            };
            if let Some(existing) = cfg.rules.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                existing.1 = rule;
            } else {
                cfg.rules.push((name.clone(), rule));
            }
        }
        name.clear();
        mode.clear();
        *delay = 10;
    };

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t == "[[rule]]" {
            flush(&mut cfg, in_rule, &mut name, &mut mode, &mut delay);
            in_rule = true;
            continue;
        }
        if t.starts_with('[') {
            flush(&mut cfg, in_rule, &mut name, &mut mode, &mut delay);
            in_rule = false;
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if !in_rule {
            if k == "block_edge_autolaunch" {
                cfg.block_edge_autolaunch = matches!(v, "true" | "1");
            }
        } else {
            match k {
                "name" => name = unquote(v),
                "mode" => mode = unquote(v),
                "delay_secs" => {
                    if let Ok(n) = v.parse::<u32>() {
                        delay = n;
                    }
                }
                _ => {}
            }
        }
    }
    flush(&mut cfg, in_rule, &mut name, &mut mode, &mut delay);
    cfg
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
        if target.iter().enumerate().all(|(k, t)| chars[i + k].1.to_lowercase().eq(t.chars())) {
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

pub fn sanitize_log_with(text: &str, user_profile: Option<&str>, username: Option<&str>, computer_name: Option<&str>) -> String {
    let mut out = text.to_string();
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

pub fn sanitize_log(text: &str) -> String {
    let env = |k| std::env::var(k).ok();
    sanitize_log_with(text, env("USERPROFILE").as_deref(), env("USERNAME").as_deref(), env("COMPUTERNAME").as_deref())
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Renders a schema-v1 `balam-backup.json` compatible with `smooth_core::boot::BackupSnapshot`.
pub fn render_backup_json(created_at_utc: u64, windows_build: &str, winlogon_shell_original: Option<&str>, min_animate_original: Option<i32>, restore_point_status: Option<&str>) -> String {
    let orig_shell = match winlogon_shell_original {
        Some(s) => format!("\"{}\"", json_escape(s)),
        None => "null".into(),
    };
    let orig_anim = match min_animate_original {
        Some(v) => v.to_string(),
        None => "null".into(),
    };
    let rp = match restore_point_status {
        Some(st) => format!("{{\n    \"created_at_utc\": {created_at_utc},\n    \"status\": \"{}\",\n    \"description\": \"Balam Shell True Shell\"\n  }}", json_escape(st)),
        None => "null".into(),
    };
    format!(
        "{{\n  \"schema_version\": 1,\n  \"created_at_utc\": {created_at_utc},\n  \"windows_build\": \"{}\",\n  \"winlogon_shell_original\": {orig_shell},\n  \"min_animate_original\": {orig_anim},\n  \"restore_point\": {rp},\n  \"system_diet\": {{\n    \"registry_values\": [],\n    \"services\": []\n  }}\n}}\n",
        json_escape(windows_build)
    )
}

fn batch_safe(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '"' | '\r' | '\n' | '\0'))
}

pub fn render_rescue_cmd(windows_build: &str, winlogon_shell_original: Option<&str>, min_animate_original: Option<i32>) -> String {
    let shell_cmd = match winlogon_shell_original {
        Some(orig) if batch_safe(orig) && !orig.to_ascii_lowercase().contains("balam-boot") => {
            format!("reg add \"HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\" /v Shell /t REG_SZ /d \"{orig}\" /f >nul 2>&1")
        }
        _ => "reg delete \"HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\" /v Shell /f >nul 2>&1".to_string(),
    };
    let min_anim = if min_animate_original.unwrap_or(1) != 0 { 1 } else { 0 };
    format!(
        "@echo off\r\n\
         setlocal\r\n\
         rem Balam Shell Rescue Script (standalone, zero dependencies)\r\n\
         rem Captured on Windows build: {}\r\n\
         echo Restoring Windows default shell (HKCU only)...\r\n\
         {}\r\n\
         reg add \"HKCU\\Control Panel\\Desktop\\WindowMetrics\" /v MinAnimate /t REG_SZ /d \"{}\" /f >nul 2>&1\r\n\
         reg delete \"HKCU\\Software\\Classes\\Directory\\shell\\open\\command\" /f >nul 2>&1\r\n\
         reg delete \"HKCU\\Software\\Classes\\Drive\\shell\\open\\command\" /f >nul 2>&1\r\n\
         if exist \"%LOCALAPPDATA%\\BalamShell\\taskbar.txt\" del /q \"%LOCALAPPDATA%\\BalamShell\\taskbar.txt\" >nul 2>&1\r\n\
         if exist \"%LOCALAPPDATA%\\BalamShell\\anim.txt\" del /q \"%LOCALAPPDATA%\\BalamShell\\anim.txt\" >nul 2>&1\r\n\
         echo Launching Windows Explorer...\r\n\
         start \"\" \"%SystemRoot%\\explorer.exe\"\r\n\
         echo Done.\r\n\
         endlocal\r\n",
        windows_build.replace(['\r', '\n'], ""),
        shell_cmd,
        min_anim
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_triggers_rollback_on_timeout_and_double_crash() {
        let mut wd = Watchdog::default();
        assert_eq!(wd.on_exit(10, 0), WatchdogDecision::ExitClean);
        assert_eq!(wd.on_exit(10, 101), WatchdogDecision::Restart);
        assert_eq!(wd.on_exit(75, 101), WatchdogDecision::Restart);
        assert_eq!(wd.on_exit(120, 101), WatchdogDecision::Rollback(RollbackReason::CrashLoop { count: 2, exit_code: 101 }));
        assert_eq!(wd.on_timeout(), WatchdogDecision::Rollback(RollbackReason::ReadyTimeout));
    }

    #[test]
    fn startup_parser_handles_allow_delay_block_and_edge_preset() {
        let raw = r#"
block_edge_autolaunch = true

[[rule]]
name = "Discord"
mode = "delay"
delay_secs = 12

[[rule]]
name = "Steam"
mode = "block"
"#;
        let cfg = parse_startup_toml(raw);
        assert_eq!(cfg.effective_rule("Discord", ""), StartupRule::Delay(12));
        assert_eq!(cfg.effective_rule("Steam", ""), StartupRule::Block);
        assert_eq!(cfg.effective_rule("MicrosoftEdgeAutoLaunch_XYZ", ""), StartupRule::Block);
        assert_eq!(cfg.effective_rule("ShareX", ""), StartupRule::Allow);
        assert_eq!(cfg.effective_rule_with_windows("ShareX", "", false), StartupRule::Block);
        assert_eq!(cfg.effective_rule_with_windows("Discord", "", false), StartupRule::Delay(12));
        assert!(!is_startup_approved_disabled(&[0x02, 0, 0, 0]));
        assert!(!is_startup_approved_disabled(&[0x06, 0, 0, 0]));
        assert!(is_startup_approved_disabled(&[0x03, 0, 0, 0]));
        assert!(is_startup_approved_disabled(&[0x07, 0, 0, 0]));
    }

    #[test]
    fn backup_json_and_rescue_script_are_well_formed() {
        let j = render_backup_json(1234, "10.0.26100.3476", None, Some(1), Some("created"));
        assert!(j.contains("\"schema_version\": 1"));
        assert!(j.contains("\"winlogon_shell_original\": null"));
        assert!(j.contains("\"system_diet\""));

        let cmd = render_rescue_cmd("10.0.26100.3476", None, Some(1));
        assert!(cmd.contains("HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon"));
        assert!(!cmd.to_ascii_uppercase().contains("HKLM\\"));
        assert!(cmd.contains("explorer.exe"));
    }

    #[test]
    fn sanitizer_strips_user_and_host_from_update_log() {
        let raw = "crash at C:\\Users\\Carlos\\AppData\\Local\\BalamShell\\crash.txt on MY-PC (carlos)";
        let clean = sanitize_log_with(raw, Some(r"C:\Users\Carlos"), Some("Carlos"), Some("MY-PC"));
        assert_eq!(clean, "crash at <USER>\\AppData\\Local\\BalamShell\\crash.txt on <HOST> (<USER>)");
    }
}
