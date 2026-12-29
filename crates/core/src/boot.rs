//! Pure safety-net models shared across Balam Shell:
//! - Immutable transactional backup snapshot (`balam-backup.json`)
//! - Standalone Windows rescue script generator (`BalamRescue.cmd`)
//! - Startup Manager rules (`startup.toml`)
//! - Watchdog state machine (8 s ready timeout + 2 crashes in < 60 s rollback)
//! - Crash/update log path & identity sanitizer (`<USER>` / `<HOST>`)
use serde::{Deserialize, Serialize};

pub const BACKUP_SCHEMA_VERSION: u32 = 1;
pub const READY_TIMEOUT_SECS: u64 = 8;
pub const CRASH_WINDOW_SECS: u64 = 60;
pub const MAX_CRASHES_IN_WINDOW: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestorePointRecord {
    pub created_at_utc: i64,
    pub status: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryBackupEntry {
    pub hive: String,
    pub subkey: String,
    pub name: String,
    pub original_kind: Option<String>,
    pub original_value: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceBackupEntry {
    pub name: String,
    pub original_start_type: u32,
}

/// Placeholder structure preserved in `balam-backup.json` for System Diet (Phase 4).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemDietBackup {
    #[serde(default)]
    pub registry_values: Vec<RegistryBackupEntry>,
    #[serde(default)]
    pub services: Vec<ServiceBackupEntry>,
}

/// Immutable snapshot of original Windows shell state captured before enabling True Shell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupSnapshot {
    pub schema_version: u32,
    pub created_at_utc: i64,
    pub windows_build: String,
    /// Original `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` value, if any.
    pub winlogon_shell_original: Option<String>,
    /// Original `ANIMATIONINFO.iMinAnimate` value (`1` by default on Windows).
    pub min_animate_original: Option<i32>,
    #[serde(default)]
    pub restore_point: Option<RestorePointRecord>,
    #[serde(default)]
    pub system_diet: SystemDietBackup,
}

impl BackupSnapshot {
    pub fn new(created_at_utc: i64, windows_build: String, winlogon_shell_original: Option<String>, min_animate_original: Option<i32>) -> Self {
        Self { schema_version: BACKUP_SCHEMA_VERSION, created_at_utc, windows_build, winlogon_shell_original, min_animate_original, restore_point: None, system_diet: SystemDietBackup::default() }
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }
}

fn batch_safe(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '"' | '\r' | '\n' | '\0'))
}

/// Generates the standalone pure-Windows rescue script (`BalamRescue.cmd`, zero Rust dependencies).
/// Always operates exclusively on `HKCU\...\Winlogon\Shell` (never `HKLM`).
pub fn render_rescue_cmd(backup: &BackupSnapshot) -> String {
    let shell_cmd = match backup.winlogon_shell_original.as_deref() {
        Some(orig) if batch_safe(orig) && !orig.to_ascii_lowercase().contains("balam-boot") => {
            format!("reg add \"HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\" /v Shell /t REG_SZ /d \"{orig}\" /f >nul 2>&1")
        }
        _ => "reg delete \"HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\" /v Shell /f >nul 2>&1".to_string(),
    };
    let min_anim = if backup.min_animate_original.unwrap_or(1) != 0 { 1 } else { 0 };
    let mut diet_lines = String::new();
    for entry in &backup.system_diet.registry_values {
        if !entry.hive.eq_ignore_ascii_case("HKCU") || !batch_safe(&entry.subkey) || !batch_safe(&entry.name) {
            continue;
        }
        let full_key = format!("HKCU\\{}", entry.subkey);
        match (entry.original_kind.as_deref(), entry.original_value.as_deref()) {
            (Some("REG_DWORD"), Some(val)) if val.chars().all(|c| c.is_ascii_digit()) => {
                diet_lines.push_str(&format!("reg add \"{full_key}\" /v \"{}\" /t REG_DWORD /d {val} /f >nul 2>&1\r\n", entry.name));
            }
            (Some("REG_SZ"), Some(val)) if batch_safe(val) => {
                diet_lines.push_str(&format!("reg add \"{full_key}\" /v \"{}\" /t REG_SZ /d \"{val}\" /f >nul 2>&1\r\n", entry.name));
            }
            _ => {
                diet_lines.push_str(&format!("reg delete \"{full_key}\" /v \"{}\" /f >nul 2>&1\r\n", entry.name));
            }
        }
    }
    for svc in &backup.system_diet.services {
        // Strict guardrail: allow ONLY vetted non-critical services; never touch Defender, Firewall, or Update.
        if is_safe_diet_service(&svc.name) && batch_safe(&svc.name) {
            let mode = match svc.original_start_type {
                2 => "auto",
                3 => "demand",
                4 => "disabled",
                _ => "delayed-auto",
            };
            diet_lines.push_str(&format!("sc config \"{}\" start= {mode} >nul 2>&1\r\n", svc.name));
        }
    }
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
         {}if exist \"%LOCALAPPDATA%\\BalamShell\\taskbar.txt\" del /q \"%LOCALAPPDATA%\\BalamShell\\taskbar.txt\" >nul 2>&1\r\n\
         if exist \"%LOCALAPPDATA%\\BalamShell\\anim.txt\" del /q \"%LOCALAPPDATA%\\BalamShell\\anim.txt\" >nul 2>&1\r\n\
         echo Launching Windows Explorer...\r\n\
         start \"\" \"%SystemRoot%\\explorer.exe\"\r\n\
         echo Done.\r\n\
         endlocal\r\n",
        backup.windows_build.replace(['\r', '\n'], ""),
        shell_cmd,
        min_anim,
        diet_lines
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupSource {
    HkcuRun,
    HklmRun,
    HklmRun32,
    UserStartup,
    CommonStartup,
    MsixTask,
}

impl StartupSource {
    pub fn label(self) -> &'static str {
        match self {
            StartupSource::HkcuRun => "HKCU\\Run",
            StartupSource::HklmRun => "HKLM\\Run",
            StartupSource::HklmRun32 => "HKLM\\Run (32-bit)",
            StartupSource::UserStartup => "Startup (User)",
            StartupSource::CommonStartup => "Startup (All Users)",
            StartupSource::MsixTask => "MSIX / AppX",
        }
    }

    pub fn is_hklm(self) -> bool {
        matches!(self, StartupSource::HklmRun | StartupSource::HklmRun32 | StartupSource::CommonStartup)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    pub source: StartupSource,
    /// Mirrors Windows Task Manager's `StartupApproved` / MSIX `State` (`true` = enabled in Windows).
    pub windows_enabled: bool,
    /// Raw `StartupApproved` state in the entry's own Windows hive (`HKLM` for machine items).
    pub source_enabled: bool,
}

/// Interprets a Windows `StartupApproved` binary blob (12 bytes):
/// even first byte (`0x02`, `0x06`, …) = enabled; odd first byte (`0x01`, `0x03`, `0x07`, …) = disabled.
pub fn is_startup_approved_disabled(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|b| (b & 1) != 0)
}

/// Interprets Windows MSIX `StartupTask` DWORD `State`:
/// `2` = Enabled, `4` = EnabledByPolicy; `0` = Disabled, `1` = DisabledByUser, `3` = DisabledByPolicy.
pub fn is_msix_startup_enabled(state: u32) -> bool {
    matches!(state, 2 | 4)
}

/// Strict allowlist of non-critical services that System Diet may manage & restore.
/// Defender, Firewall, Windows Update, DWM, audio, and core OS services are strictly forbidden.
pub fn is_safe_diet_service(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    if low.is_empty()
        || matches!(
            low.as_str(),
            "windefend" | "msmpeng" | "mpssvc" | "wuauserv" | "trustedinstaller" | "bfe" | "securityhealthservice" | "rpcss" | "dcomlaunch" | "dwm" | "audiosrv" | "audioendpointbuilder"
        )
    {
        return false;
    }
    matches!(low.as_str(), "wsearch" | "wsaifabricsvc" | "pcmanager service store" | "dsaservice" | "dsaupdateservice" | "inteltelemetryagent" | "presentmonsharedservice")
        || low.starts_with("googleplaygamesservices")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartupRule {
    #[default]
    Allow,
    Delay(u32),
    Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedStartupRule {
    pub name: String,
    pub rule: StartupRule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupConfig {
    /// Suggested preset: blocks `MicrosoftEdgeAutoLaunch*` unless explicitly overridden.
    pub block_edge_autolaunch: bool,
    pub rules: Vec<NamedStartupRule>,
}

impl Default for StartupConfig {
    fn default() -> Self {
        Self { block_edge_autolaunch: true, rules: vec![] }
    }
}

impl StartupConfig {
    pub fn set_rule(&mut self, name: &str, rule: StartupRule) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(existing) = self.rules.iter_mut().find(|r| r.name.eq_ignore_ascii_case(trimmed)) {
            existing.rule = rule;
        } else {
            self.rules.push(NamedStartupRule { name: trimmed.to_string(), rule });
        }
    }

    pub fn effective_rule(&self, name: &str, command: &str) -> StartupRule {
        self.effective_rule_with_windows(name, command, true)
    }

    pub fn explicit_rule(&self, name: &str) -> Option<StartupRule> {
        let lower_name = name.trim().to_ascii_lowercase();
        for item in &self.rules {
            let pat = item.name.trim().to_ascii_lowercase();
            if pat.is_empty() {
                continue;
            }
            let matched = if let Some(prefix) = pat.strip_suffix('*') { lower_name.starts_with(prefix) } else { lower_name == pat };
            if matched {
                return Some(item.rule);
            }
        }
        None
    }

    /// Resolves the rule for a startup item, honoring explicit `startup.toml` rules first,
    /// then Windows Task Manager's `StartupApproved` disabled state (`windows_enabled == false`).
    pub fn effective_rule_with_windows(&self, name: &str, command: &str, windows_enabled: bool) -> StartupRule {
        if let Some(rule) = self.explicit_rule(name) {
            return rule;
        }
        if !windows_enabled {
            return StartupRule::Block;
        }
        if self.block_edge_autolaunch && is_edge_autolaunch(name, command) {
            return StartupRule::Block;
        }
        StartupRule::Allow
    }

    /// Reconciles `startup.toml` against live Windows Task Manager state (`StartupApproved` / MSIX).
    /// Returns `(config_changed, hklm_mirror_indices)` where `hklm_mirror_indices` are indices in
    /// `current` whose `HKLM` state changed in Task Manager and should have `HKCU` mirrored.
    pub fn sync_from_windows(&mut self, prev: Option<&[StartupEntry]>, current: &mut [StartupEntry]) -> (bool, Vec<usize>) {
        let mut config_changed = false;
        let mut mirror_hkcu = Vec::new();

        for (idx, entry) in current.iter_mut().enumerate() {
            let prev_entry = prev.and_then(|list| list.iter().find(|p| p.source == entry.source && p.name.eq_ignore_ascii_case(&entry.name)));
            match prev_entry {
                Some(old) if old.source_enabled != entry.source_enabled => {
                    // Task Manager directly toggled this app in its own hive (HKCU, HKLM, or MSIX).
                    let target = entry.source_enabled;
                    if entry.source.is_hklm() && entry.windows_enabled != target {
                        entry.windows_enabled = target;
                        mirror_hkcu.push(idx);
                    } else if entry.source.is_hklm() {
                        mirror_hkcu.push(idx);
                    }
                    let cur = self.effective_rule_with_windows(&entry.name, &entry.command, target);
                    if target && cur == StartupRule::Block {
                        self.set_rule(&entry.name, StartupRule::Allow);
                        config_changed = true;
                    } else if !target && cur != StartupRule::Block {
                        self.set_rule(&entry.name, StartupRule::Block);
                        config_changed = true;
                    }
                }
                Some(old) if old.windows_enabled != entry.windows_enabled => {
                    let target = entry.windows_enabled;
                    let cur = self.effective_rule_with_windows(&entry.name, &entry.command, target);
                    if target && cur == StartupRule::Block {
                        self.set_rule(&entry.name, StartupRule::Allow);
                        config_changed = true;
                    } else if !target && cur != StartupRule::Block {
                        self.set_rule(&entry.name, StartupRule::Block);
                        config_changed = true;
                    }
                }
                Some(_) => {}
                None => {
                    // Initial load or newly added app: reconcile only explicit rules that disagree with Windows.
                    if let Some(explicit) = self.explicit_rule(&entry.name) {
                        if entry.windows_enabled && explicit == StartupRule::Block {
                            self.set_rule(&entry.name, StartupRule::Allow);
                            config_changed = true;
                        } else if !entry.windows_enabled && explicit != StartupRule::Block {
                            self.set_rule(&entry.name, StartupRule::Block);
                            config_changed = true;
                        }
                    }
                }
            }
        }

        (config_changed, mirror_hkcu)
    }
}

pub fn is_edge_autolaunch(name: &str, command: &str) -> bool {
    name.to_ascii_lowercase().starts_with("microsoftedgeautolaunch") || command.to_ascii_lowercase().contains("msedge.exe\" --no-startup-window")
}

/// Prevents `balam-boot.exe` from recursively launching Balam Shell via `Run` entries.
pub fn is_self_startup(name: &str, command: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    let c = command.to_ascii_lowercase();
    n == "balam shell" || n == "balamshell" || n == "balam-boot" || c.contains("balam-shell.exe") || c.contains("balam-boot.exe")
}

fn unquote_toml_str(v: &str) -> String {
    let s = v.trim();
    if let Some(inner) = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        inner.replace("\\\"", "\"").replace("\\\\", "\\")
    } else if let Some(inner) = s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        inner.to_string()
    } else {
        s.to_string()
    }
}

fn escape_toml_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace(['\r', '\n'], "")
}

/// Parses `startup.toml` using a strict, deterministic subset compatible with zero-dep `balam-boot`.
pub fn parse_startup_toml(raw: &str) -> StartupConfig {
    let mut cfg = StartupConfig::default();
    let mut in_rule = false;
    let mut cur_name = String::new();
    let mut cur_mode = String::new();
    let mut cur_delay: u32 = 10;

    let flush = |cfg: &mut StartupConfig, in_rule: bool, name: &mut String, mode: &mut String, delay: &mut u32| {
        if in_rule && !name.is_empty() {
            let rule = match mode.to_ascii_lowercase().as_str() {
                "block" => StartupRule::Block,
                "delay" => StartupRule::Delay((*delay).clamp(1, 300)),
                _ => StartupRule::Allow,
            };
            cfg.set_rule(name, rule);
        }
        name.clear();
        mode.clear();
        *delay = 10;
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "[[rule]]" {
            flush(&mut cfg, in_rule, &mut cur_name, &mut cur_mode, &mut cur_delay);
            in_rule = true;
            continue;
        }
        if trimmed.starts_with('[') {
            flush(&mut cfg, in_rule, &mut cur_name, &mut cur_mode, &mut cur_delay);
            in_rule = false;
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else { continue };
        let key = k.trim();
        let val = v.trim();
        if !in_rule {
            if key == "block_edge_autolaunch" {
                cfg.block_edge_autolaunch = matches!(val, "true" | "1");
            }
        } else {
            match key {
                "name" => cur_name = unquote_toml_str(val),
                "mode" => cur_mode = unquote_toml_str(val),
                "delay_secs" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cur_delay = n;
                    }
                }
                _ => {}
            }
        }
    }
    flush(&mut cfg, in_rule, &mut cur_name, &mut cur_mode, &mut cur_delay);
    cfg
}

pub fn render_startup_toml(cfg: &StartupConfig) -> String {
    let mut out = String::from("# Balam Shell Startup Manager\n# Modes: \"allow\", \"delay\", \"block\"\n");
    out.push_str(&format!("block_edge_autolaunch = {}\n", cfg.block_edge_autolaunch));
    for item in &cfg.rules {
        out.push_str("\n[[rule]]\n");
        out.push_str(&format!("name = \"{}\"\n", escape_toml_str(&item.name)));
        match item.rule {
            StartupRule::Allow => out.push_str("mode = \"allow\"\n"),
            StartupRule::Block => out.push_str("mode = \"block\"\n"),
            StartupRule::Delay(secs) => {
                out.push_str("mode = \"delay\"\n");
                out.push_str(&format!("delay_secs = {}\n", secs.clamp(1, 300)));
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollbackReason {
    ReadyTimeout,
    CrashLoop { count: usize, exit_code: u32 },
    SpawnFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchdogDecision {
    ExitClean,
    Restart,
    Rollback(RollbackReason),
}

/// Deterministic watchdog state machine for `balam-boot.exe`.
#[derive(Clone, Debug, Default)]
pub struct WatchdogTracker {
    crash_times: Vec<u64>,
}

impl WatchdogTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_ready_timeout(&mut self) -> WatchdogDecision {
        WatchdogDecision::Rollback(RollbackReason::ReadyTimeout)
    }

    pub fn on_spawn_failed(&mut self) -> WatchdogDecision {
        WatchdogDecision::Rollback(RollbackReason::SpawnFailed)
    }

    pub fn on_exit(&mut self, now_secs: u64, exit_code: u32) -> WatchdogDecision {
        if exit_code == 0 {
            return WatchdogDecision::ExitClean;
        }
        self.crash_times.retain(|&t| now_secs.saturating_sub(t) < CRASH_WINDOW_SECS);
        self.crash_times.push(now_secs);
        if self.crash_times.len() >= MAX_CRASHES_IN_WINDOW {
            WatchdogDecision::Rollback(RollbackReason::CrashLoop { count: self.crash_times.len(), exit_code })
        } else {
            WatchdogDecision::Restart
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

/// Replaces `%USERPROFILE%`, `%USERNAME%`, and `%COMPUTERNAME%` with `<USER>` / `<HOST>`
/// before persisting `crash.txt` or `crash-update.log`.
pub fn sanitize_log(text: &str, user_profile: Option<&str>, username: Option<&str>, computer_name: Option<&str>) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_snapshot_round_trips_and_preserves_diet_slots() {
        let mut snap = BackupSnapshot::new(1_760_000_000, "10.0.26100.3476".into(), None, Some(1));
        snap.restore_point = Some(RestorePointRecord { created_at_utc: 1_760_000_005, status: "created".into(), description: "Balam Shell True Shell".into() });
        snap.system_diet.services.push(ServiceBackupEntry { name: "DiagTrack".into(), original_start_type: 2 });
        let json = snap.to_json_pretty().expect("serialize");
        let back = BackupSnapshot::from_json(&json).expect("deserialize");
        assert_eq!(back, snap);
        assert_eq!(back.schema_version, BACKUP_SCHEMA_VERSION);
    }

    #[test]
    fn rescue_cmd_restores_hkcu_only_and_starts_explorer() {
        let snap = BackupSnapshot::new(100, "10.0.26100.3476".into(), None, Some(1));
        let cmd = render_rescue_cmd(&snap);
        assert!(cmd.contains("reg delete \"HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\" /v Shell /f"));
        assert!(!cmd.to_ascii_uppercase().contains("HKLM\\"));
        assert!(cmd.contains("MinAnimate"));
        assert!(cmd.contains("start \"\" \"%SystemRoot%\\explorer.exe\""));

        // Preserves a non-Balam custom HKCU shell if safe, and rejects batch-injection characters.
        let custom = BackupSnapshot::new(100, "10.0.26100.3476".into(), Some(r"C:\Tools\shell.exe".into()), Some(0));
        assert!(render_rescue_cmd(&custom).contains(r#"reg add "HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon" /v Shell /t REG_SZ /d "C:\Tools\shell.exe" /f"#));

        let injected = BackupSnapshot::new(100, "10.0.26100.3476".into(), Some("explorer.exe & calc.exe".into()), Some(1));
        assert!(render_rescue_cmd(&injected).contains("reg delete \"HKCU\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\" /v Shell /f"));
    }

    #[test]
    fn startup_toml_parses_renders_and_filters_edge_preset() {
        let mut cfg = StartupConfig::default();
        assert_eq!(cfg.effective_rule("MicrosoftEdgeAutoLaunch_ABC123", r#""C:\Program Files\msedge.exe" --no-startup-window"#), StartupRule::Block);
        assert_eq!(cfg.effective_rule("Discord", r"C:\Users\Ada\Discord.exe"), StartupRule::Allow);

        cfg.set_rule("Discord", StartupRule::Delay(15));
        cfg.set_rule("Steam", StartupRule::Block);
        cfg.set_rule("MicrosoftEdgeAutoLaunch_ABC123", StartupRule::Allow);

        let text = render_startup_toml(&cfg);
        let parsed = parse_startup_toml(&text);
        assert_eq!(parsed, cfg);
        assert_eq!(parsed.effective_rule("Discord", ""), StartupRule::Delay(15));
        assert_eq!(parsed.effective_rule("Steam", ""), StartupRule::Block);
        assert_eq!(parsed.effective_rule("MicrosoftEdgeAutoLaunch_ABC123", ""), StartupRule::Allow);
        assert!(is_self_startup("Balam Shell", r"C:\Users\Ada\balam-shell.exe"));
        assert!(is_self_startup("Custom", r"C:\Programs\BalamShell\balam-boot.exe"));
    }

    #[test]
    fn watchdog_rolls_back_on_8s_timeout_or_two_crashes_within_60s() {
        let mut wd = WatchdogTracker::new();
        assert_eq!(wd.on_exit(100, 0), WatchdogDecision::ExitClean);
        assert_eq!(wd.on_exit(100, 101), WatchdogDecision::Restart);
        // Second crash 70 seconds later is outside the 60 s window -> restart again.
        assert_eq!(wd.on_exit(170, 101), WatchdogDecision::Restart);
        // Another crash 25 seconds later -> 2 crashes within < 60 s -> rollback!
        assert_eq!(wd.on_exit(195, 0xC000_0005), WatchdogDecision::Rollback(RollbackReason::CrashLoop { count: 2, exit_code: 0xC000_0005 }));

        let mut wd2 = WatchdogTracker::new();
        assert_eq!(wd2.on_ready_timeout(), WatchdogDecision::Rollback(RollbackReason::ReadyTimeout));
    }

    #[test]
    fn sanitize_log_redacts_profile_user_and_host() {
        let raw = r"Failed at C:\Users\Maria\AppData\Local\BalamShell for MARIA on DESKTOP-99";
        let out = sanitize_log(raw, Some(r"C:\Users\Maria"), Some("Maria"), Some("DESKTOP-99"));
        assert_eq!(out, r"Failed at <USER>\AppData\Local\BalamShell for <USER> on <HOST>");
    }

    #[test]
    fn startup_approved_honors_windows_disabled_entries() {
        let cfg = StartupConfig::default();
        assert_eq!(cfg.effective_rule_with_windows("Steam", r"C:\Steam\steam.exe", false), StartupRule::Block);
        assert_eq!(cfg.effective_rule_with_windows("Bitwarden", r"C:\Bitwarden.exe", true), StartupRule::Allow);
        assert!(!is_startup_approved_disabled(&[0x02, 0, 0, 0]));
        assert!(!is_startup_approved_disabled(&[0x06, 0, 0, 0]));
        assert!(is_startup_approved_disabled(&[0x01, 0, 0, 0]));
        assert!(is_startup_approved_disabled(&[0x03, 0, 0, 0]));
        assert!(is_startup_approved_disabled(&[0x07, 0, 0, 0]));
        assert!(is_msix_startup_enabled(2));
        assert!(is_msix_startup_enabled(4));
        assert!(!is_msix_startup_enabled(0));
        assert!(!is_msix_startup_enabled(1));
        assert!(!is_msix_startup_enabled(3));
        assert!(is_safe_diet_service("WSearch"));
        assert!(is_safe_diet_service("WSAIFabricSvc"));
        assert!(is_safe_diet_service("PCManager Service Store"));
        assert!(is_safe_diet_service("GooglePlayGamesServices-26.12.188.0"));
        assert!(!is_safe_diet_service("WinDefend"));
        assert!(!is_safe_diet_service("MsMpEng"));
        assert!(!is_safe_diet_service("MpsSvc"));
        assert!(!is_safe_diet_service("wuauserv"));
    }

    #[test]
    fn sync_from_windows_tracks_task_manager_enables_and_disables() {
        let mk =
            |name: &str, source: StartupSource, win: bool, src: bool| StartupEntry { name: name.into(), command: format!(r"C:\Apps\{name}.exe"), source, windows_enabled: win, source_enabled: src };

        // 1. Live Task Manager toggle on HKCU, MSIX, and HKLM (including stale HKCU override on HKLM).
        let mut cfg = StartupConfig::default();
        cfg.set_rule("Discord", StartupRule::Block);
        cfg.set_rule("Tailscale", StartupRule::Delay(10));
        cfg.set_rule("AnyDesk", StartupRule::Block);
        cfg.set_rule("SpotifyMusic", StartupRule::Block);
        cfg.set_rule("Steam", StartupRule::Delay(10));

        let prev = vec![
            mk("Discord", StartupSource::HkcuRun, false, false),
            mk("Tailscale", StartupSource::CommonStartup, true, true),
            mk("AnyDesk", StartupSource::CommonStartup, false, false),
            mk("SpotifyMusic", StartupSource::MsixTask, false, false),
            mk("Steam", StartupSource::HkcuRun, true, true),
        ];
        let mut now = vec![
            mk("Discord", StartupSource::HkcuRun, true, true),
            mk("Tailscale", StartupSource::CommonStartup, false, false),
            // AnyDesk enabled in HKLM by Task Manager while stale HKCU still blocks it:
            mk("AnyDesk", StartupSource::CommonStartup, false, true),
            mk("SpotifyMusic", StartupSource::MsixTask, true, true),
            // Steam unchanged (remains Delay(10)):
            mk("Steam", StartupSource::HkcuRun, true, true),
        ];

        let (changed, mirror) = cfg.sync_from_windows(Some(&prev), &mut now);
        assert!(changed);
        assert_eq!(mirror, vec![1, 2]);
        assert_eq!(cfg.effective_rule("Discord", ""), StartupRule::Allow);
        assert_eq!(cfg.effective_rule("Tailscale", ""), StartupRule::Block);
        assert_eq!(cfg.effective_rule("AnyDesk", ""), StartupRule::Allow);
        assert!(now[2].windows_enabled, "HKLM enable clears stale HKCU override flag");
        assert_eq!(cfg.effective_rule("SpotifyMusic", ""), StartupRule::Allow);
        assert_eq!(cfg.effective_rule("Steam", ""), StartupRule::Delay(10), "preserves Delay when still enabled");

        // 2. Initial load reconciles explicit rules that drifted while Balam Shell was closed,
        //    without overriding the untouched Edge autolaunch preset.
        let mut init_cfg = StartupConfig::default();
        init_cfg.set_rule("Discord", StartupRule::Block);
        init_cfg.set_rule("Bitwarden", StartupRule::Allow);
        let mut init_entries = vec![
            mk("Discord", StartupSource::HkcuRun, true, true),
            mk("Bitwarden", StartupSource::HkcuRun, false, false),
            StartupEntry {
                name: "MicrosoftEdgeAutoLaunch_ABC".into(),
                command: r#""C:\Program Files\msedge.exe" --no-startup-window"#.into(),
                source: StartupSource::HkcuRun,
                windows_enabled: true,
                source_enabled: true,
            },
        ];
        let (init_changed, init_mirror) = init_cfg.sync_from_windows(None, &mut init_entries);
        assert!(init_changed);
        assert!(init_mirror.is_empty());
        assert_eq!(init_cfg.effective_rule("Discord", ""), StartupRule::Allow);
        assert_eq!(init_cfg.effective_rule("Bitwarden", ""), StartupRule::Block);
        assert_eq!(init_cfg.effective_rule("MicrosoftEdgeAutoLaunch_ABC", ""), StartupRule::Block);
    }
}
