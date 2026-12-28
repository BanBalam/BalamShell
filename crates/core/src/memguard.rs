//! Pure Memory Guard policy: protected Windows/security process guardrails,
//! EcoQoS / Working-Set trim eligibility, and Auto Game Mode targeting.
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Critical OS, security, and shell processes that MUST NEVER be terminated or EcoQoS-throttled.
/// Enforces the absolute rule: never touch Windows Defender (`MsMpEng`), Firewall, Windows Update,
/// or session-critical Windows processes (`csrss`, `lsass`, `dwm`, etc.).
const PROTECTED: &[&str] = &[
    "system",
    "registry",
    "idle",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "svchost.exe",
    "winlogon.exe",
    "fontdrvhost.exe",
    "dwm.exe",
    "audiodg.exe",
    "sihost.exe",
    "msmpeng.exe",
    "nissrv.exe",
    "mpdefendercoreservice.exe",
    "securityhealthservice.exe",
    "securityhealthsystray.exe",
    "sgrmbroker.exe",
    "wuauclt.exe",
    "trustedinstaller.exe",
    "tiworker.exe",
    "balam-shell.exe",
    "balam-boot.exe",
];

/// Default heavy background browser / Electron targets throttled during Auto Game Mode.
pub const DEFAULT_GAME_TARGETS: &[&str] = &["brave.exe", "chrome.exe", "msedge.exe", "discord.exe", "code.exe"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemGuardConfig {
    pub enabled: bool,
    /// Minutes a background/minimized app must sit idle before EcoQoS + trim.
    pub trim_after_mins: u32,
    /// Automatically EcoQoS + trim background browsers/Electron when a fullscreen game starts.
    pub auto_game_mode: bool,
    pub game_targets: Vec<String>,
    /// Process names never throttled or trimmed (e.g. `obs64.exe`).
    pub whitelist: Vec<String>,
    /// Extra process names always eligible for trim/EcoQoS when minimized.
    pub blacklist: Vec<String>,
}

impl Default for MemGuardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            trim_after_mins: 5,
            auto_game_mode: true,
            game_targets: DEFAULT_GAME_TARGETS.iter().map(|s| (*s).to_string()).collect(),
            whitelist: vec!["obs64.exe".into(), "spotify.exe".into()],
            blacklist: vec![],
        }
    }
}

pub fn exe_name_lower(exe: &str) -> String {
    Path::new(exe).file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_else(|| exe.to_ascii_lowercase())
}

/// Returns `true` if `exe` is a critical Windows, Defender, or Balam process that must remain untouchable.
pub fn is_protected_process(exe: &str) -> bool {
    let name = exe_name_lower(exe);
    if name.is_empty() {
        return true;
    }
    PROTECTED.contains(&name.as_str())
}

/// Returns `true` if the user may trigger End Task / EcoQoS / Trim on `exe` from the Mini Task Manager.
pub fn can_manage(exe: &str) -> bool {
    !is_protected_process(exe)
}

/// Returns `true` if `exe` is eligible for automatic background EcoQoS + Working Set trim.
pub fn eligible_for_auto_trim(exe: &str, cfg: &MemGuardConfig) -> bool {
    if !cfg.enabled || is_protected_process(exe) {
        return false;
    }
    let name = exe_name_lower(exe);
    if name == "explorer.exe" {
        return false;
    }
    !cfg.whitelist.iter().any(|w| exe_name_lower(w) == name)
}

/// Returns `true` if `exe` should be EcoQoS-throttled and trimmed when entering Auto Game Mode.
pub fn should_game_mode_throttle(exe: &str, cfg: &MemGuardConfig) -> bool {
    if !cfg.auto_game_mode || is_protected_process(exe) {
        return false;
    }
    let name = exe_name_lower(exe);
    if cfg.whitelist.iter().any(|w| exe_name_lower(w) == name) {
        return false;
    }
    cfg.game_targets.iter().chain(cfg.blacklist.iter()).any(|t| exe_name_lower(t) == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_system_and_defender_processes_are_untouchable() {
        for p in [
            r"C:\Windows\System32\csrss.exe",
            r"C:\Windows\System32\lsass.exe",
            r"C:\Windows\System32\dwm.exe",
            r"C:\ProgramData\Microsoft\Windows Defender\Platform\MsMpEng.exe",
            r"C:\Windows\System32\svchost.exe",
            r"C:\Users\Ada\Programs\BalamShell\balam-shell.exe",
            r"C:\Users\Ada\Programs\BalamShell\balam-boot.exe",
        ] {
            assert!(is_protected_process(p), "{p} must be protected");
            assert!(!can_manage(p));
            assert!(!eligible_for_auto_trim(p, &MemGuardConfig::default()));
            assert!(!should_game_mode_throttle(p, &MemGuardConfig::default()));
        }
    }

    #[test]
    fn whitelist_and_auto_game_mode_filter_properly() {
        let mut cfg = MemGuardConfig::default();
        assert!(should_game_mode_throttle(r"C:\Program Files\Brave\brave.exe", &cfg));
        assert!(should_game_mode_throttle(r"C:\Users\Ada\AppData\Local\Discord\Discord.exe", &cfg));
        assert!(!should_game_mode_throttle(r"C:\Program Files\obs-studio\bin\64bit\obs64.exe", &cfg));

        // Whitelisting Discord overrides game_targets.
        cfg.whitelist.push("discord.exe".into());
        assert!(!should_game_mode_throttle("Discord.exe", &cfg));
        assert!(!eligible_for_auto_trim("Discord.exe", &cfg));
        assert!(eligible_for_auto_trim("notepad.exe", &cfg));
    }
}
