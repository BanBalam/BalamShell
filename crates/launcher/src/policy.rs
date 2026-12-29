//! Pure, zero-dependency policy logic for `balam-launcher.exe`:
//! - Crash-loop watchdog decisions
//! - Strict allowlist of redundant native auxiliary processes safe to close (never `explorer.exe`)
//! - Post-boot one-shot working-set trim target allowlist
//! - Scheduled Task XML generator (`AtLogOn`, `Delay = PT0S`, `Priority = 4`, no time limit)
//! - HKCU Winlogon\Shell sanity validation

pub const TASK_NAME: &str = "BalamShellAutostart";
pub const CRASH_WINDOW_SECS: u64 = 30;
pub const MAX_CRASHES_IN_WINDOW: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchDecision {
    ExitClean,
    Restart,
    RestoreAndExit,
}

/// Deterministic crash-loop protector: restarts `balam-shell.exe` immediately on unexpected crashes,
/// exits cleanly on controlled exit (`0`), and restores the native taskbar if crashes repeat rapidly.
#[derive(Clone, Debug, Default)]
pub struct Watchdog {
    crashes: Vec<u64>,
}

impl Watchdog {
    pub fn on_exit(&mut self, now_secs: u64, exit_code: u32) -> WatchDecision {
        if exit_code == 0 {
            return WatchDecision::ExitClean;
        }
        self.crashes.retain(|&t| now_secs.saturating_sub(t) < CRASH_WINDOW_SECS);
        self.crashes.push(now_secs);
        if self.crashes.len() >= MAX_CRASHES_IN_WINDOW {
            WatchDecision::RestoreAndExit
        } else {
            WatchDecision::Restart
        }
    }
}

/// Returns `true` ONLY for redundant Windows auxiliary UI hosts that Balam Shell replaces and
/// that can be terminated safely without affecting `explorer.exe`, the native desktop, `Win+I`,
/// `Win+R`, `Win+Shift+S`, context menus, or Windows Security.
pub fn is_redundant_aux_process(exe_name: &str, parent_exe_name: Option<&str>) -> bool {
    let low = exe_name.trim().to_ascii_lowercase();
    match low.as_str() {
        "widgets.exe" | "widgetservice.exe" | "crossdeviceresume.exe" => true,
        // Only close WebView2 renderers spawned directly by the Windows Widgets board.
        "msedgewebview2.exe" => parent_exe_name.is_some_and(|p| matches!(p.trim().to_ascii_lowercase().as_str(), "widgets.exe" | "widgetservice.exe")),
        _ => false,
    }
}

/// Returns `true` ONLY for resident native shell processes eligible for a single gentle
/// `EmptyWorkingSet` pass right after Balam Shell finishes startup (never killed).
pub fn is_boot_trim_target(exe_name: &str) -> bool {
    matches!(exe_name.trim().to_ascii_lowercase().as_str(), "explorer.exe" | "startmenuexperiencehost.exe" | "shellexperiencehost.exe" | "searchhost.exe" | "textinputhost.exe")
}

/// Returns `true` if `HKCU\...\Winlogon\Shell` was altered to something other than native `explorer.exe`.
pub fn winlogon_shell_altered(value: Option<&str>) -> bool {
    let Some(raw) = value else { return false };
    let v = raw.trim().trim_matches('"').to_ascii_lowercase();
    if v.is_empty() {
        return false;
    }
    !(v == "explorer.exe" || v.ends_with(r"\explorer.exe"))
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\r' | '\n' | '\0' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Renders a Windows Task Scheduler v1.2 XML definition for instant logon start:
/// - Trigger: `LogonTrigger` for `user_id` with `Delay = PT0S` (0 s)
/// - `ExecutionTimeLimit = PT0S` (no timeout)
/// - `Priority = 4` (normal-high)
/// - Runs on battery and AC without stopping on battery transition.
pub fn render_scheduled_task_xml(launcher_exe: &str, user_id: &str) -> String {
    let cmd = xml_escape(launcher_exe);
    let user = xml_escape(user_id);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
  <RegistrationInfo>\r\n\
    <Description>Instant logon launcher and watchdog for Balam Shell (zero delay, native Windows desktop intact).</Description>\r\n\
  </RegistrationInfo>\r\n\
  <Triggers>\r\n\
    <LogonTrigger>\r\n\
      <Enabled>true</Enabled>\r\n\
      <UserId>{user}</UserId>\r\n\
      <Delay>PT0S</Delay>\r\n\
    </LogonTrigger>\r\n\
  </Triggers>\r\n\
  <Principals>\r\n\
    <Principal id=\"Author\">\r\n\
      <UserId>{user}</UserId>\r\n\
      <LogonType>InteractiveToken</LogonType>\r\n\
      <RunLevel>LeastPrivilege</RunLevel>\r\n\
    </Principal>\r\n\
  </Principals>\r\n\
  <Settings>\r\n\
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
    <AllowHardTerminate>true</AllowHardTerminate>\r\n\
    <StartWhenAvailable>true</StartWhenAvailable>\r\n\
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>\r\n\
    <AllowStartOnDemand>true</AllowStartOnDemand>\r\n\
    <Enabled>true</Enabled>\r\n\
    <Hidden>false</Hidden>\r\n\
    <RunOnlyIfIdle>false</RunOnlyIfIdle>\r\n\
    <WakeToRun>false</WakeToRun>\r\n\
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>\r\n\
    <Priority>4</Priority>\r\n\
  </Settings>\r\n\
  <Actions Context=\"Author\">\r\n\
    <Exec>\r\n\
      <Command>{cmd}</Command>\r\n\
      <Arguments>--daemon</Arguments>\r\n\
    </Exec>\r\n\
  </Actions>\r\n\
</Task>\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_restarts_crashes_exits_cleanly_and_breaks_loops() {
        let mut wd = Watchdog::default();
        assert_eq!(wd.on_exit(10, 0), WatchDecision::ExitClean);
        assert_eq!(wd.on_exit(10, 101), WatchDecision::Restart);
        assert_eq!(wd.on_exit(20, 0xC000_0005), WatchDecision::Restart);
        // Crash at t=45 drops t=10 (35s ago) while keeping t=20 (25s ago).
        assert_eq!(wd.on_exit(45, 101), WatchDecision::Restart);
        // Rapid 3rd crash within 30s of t=20 (29s later) triggers restore & exit.
        assert_eq!(wd.on_exit(49, 101), WatchDecision::RestoreAndExit);
    }

    #[test]
    fn redundant_aux_allowlist_protects_explorer_and_user_webview2() {
        assert!(is_redundant_aux_process("Widgets.exe", None));
        assert!(is_redundant_aux_process("WidgetService.exe", None));
        assert!(is_redundant_aux_process("CrossDeviceResume.exe", None));
        assert!(is_redundant_aux_process("msedgewebview2.exe", Some("Widgets.exe")));
        assert!(is_redundant_aux_process("msedgewebview2.exe", Some("WidgetService.exe")));
        assert!(!is_redundant_aux_process("msedgewebview2.exe", Some("Discord.exe")));
        assert!(!is_redundant_aux_process("msedgewebview2.exe", None));
        for protected in ["explorer.exe", "dwm.exe", "MsMpEng.exe", "StartMenuExperienceHost.exe", "ShellExperienceHost.exe", "SystemSettings.exe", "SnippingTool.exe", "balam-shell.exe"] {
            assert!(!is_redundant_aux_process(protected, None), "{protected} must never be closed");
        }
    }

    #[test]
    fn boot_trim_targets_and_winlogon_check_work_accurately() {
        assert!(is_boot_trim_target("explorer.exe"));
        assert!(is_boot_trim_target("StartMenuExperienceHost.exe"));
        assert!(!is_boot_trim_target("MsMpEng.exe"));
        assert!(!is_boot_trim_target("dwm.exe"));
        assert!(!is_boot_trim_target("balam-shell.exe"));

        assert!(!winlogon_shell_altered(None));
        assert!(!winlogon_shell_altered(Some("")));
        assert!(!winlogon_shell_altered(Some("explorer.exe")));
        assert!(!winlogon_shell_altered(Some(r"C:\Windows\explorer.exe")));
        assert!(winlogon_shell_altered(Some(r#""C:\Users\Ada\Programs\BalamShell\balam-boot.exe""#)));
    }

    #[test]
    fn scheduled_task_xml_has_zero_delay_priority_4_and_escapes_paths() {
        let xml = render_scheduled_task_xml(r"C:\Users\A&B\Programs\BalamShell\balam-launcher.exe", r"PC\User");
        assert!(xml.contains("<Delay>PT0S</Delay>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<Priority>4</Priority>"));
        assert!(xml.contains("<Arguments>--daemon</Arguments>"));
        assert!(xml.contains("A&amp;B"));
    }
}
