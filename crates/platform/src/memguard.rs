//! Windows Memory Guard: EcoQoS (`ProcessPowerThrottling`), Smart Working Set Trim
//! (`EmptyWorkingSet`), safe End Task, and Auto Game Mode throttling.
//!
//! Security invariant: enforces `smooth_core::memguard::is_protected_process` at the OS
//! boundary so critical OS, Defender (`MsMpEng`), Firewall, Update, and Balam processes
//! are NEVER terminated or throttled.
use smooth_core::memguard::{can_manage, exe_name_lower, is_protected_process, should_game_mode_throttle, MemGuardConfig};
use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Threading::{
    OpenProcess, ProcessPowerThrottling, QueryFullProcessImageNameW, SetPriorityClass, SetProcessInformation, TerminateProcess, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_NAME_WIN32,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
    PROCESS_TERMINATE,
};

fn pids_matching(pred: impl Fn(&str) -> bool) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let mut buf = [0u16; 1024];
    let self_pid = std::process::id();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            if pid > 4 && pid != self_pid {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut len = buf.len() as u32;
                    let exe = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                    let _ = CloseHandle(h);
                    if !exe.is_empty() && pred(&exe) {
                        out.push((pid, exe));
                    }
                }
            }
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Applies or clears Windows EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`) and low/normal priority.
pub fn apply_eco_qos_pid(pid: u32, enable: bool) -> bool {
    if pid <= 4 || pid == std::process::id() {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        };
        let ok_qos = SetProcessInformation(h, ProcessPowerThrottling, (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(), size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32).is_ok();
        let ok_prio = SetPriorityClass(h, if enable { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS }).is_ok();
        let _ = CloseHandle(h);
        ok_qos || ok_prio
    }
}

/// Safely trims unused pages from a process working set via `EmptyWorkingSet`.
pub fn trim_working_set_pid(pid: u32) -> bool {
    if pid <= 4 || pid == std::process::id() {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, false, pid) else {
            return false;
        };
        let ok = EmptyWorkingSet(h).is_ok();
        let _ = CloseHandle(h);
        ok
    }
}

/// Applies EcoQoS to all running instances of `exe` (refusing protected OS/Defender processes).
pub fn apply_eco_qos_exe(exe: &str, enable: bool) -> usize {
    if !can_manage(exe) {
        return 0;
    }
    let target = exe_name_lower(exe);
    pids_matching(|p| exe_name_lower(p) == target).into_iter().filter(|(pid, _)| apply_eco_qos_pid(*pid, enable)).count()
}

/// Trims working set of all running instances of `exe` (refusing protected OS/Defender processes).
pub fn trim_exe(exe: &str) -> usize {
    if !can_manage(exe) {
        return 0;
    }
    let target = exe_name_lower(exe);
    pids_matching(|p| exe_name_lower(p) == target).into_iter().filter(|(pid, _)| trim_working_set_pid(*pid)).count()
}

/// Safely terminates all running instances of `exe` (strictly refusing protected OS/Defender/Explorer processes).
pub fn terminate_exe(exe: &str) -> usize {
    if !can_manage(exe) || exe_name_lower(exe) == "explorer.exe" {
        return 0;
    }
    let target = exe_name_lower(exe);
    let mut count = 0;
    for (pid, p) in pids_matching(|p| exe_name_lower(p) == target) {
        if is_protected_process(&p) {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                if TerminateProcess(h, 1).is_ok() {
                    count += 1;
                }
                let _ = CloseHandle(h);
            }
        }
    }
    count
}

/// Applies or restores Auto Game Mode (EcoQoS + Working Set trim) across matching background apps.
pub fn apply_game_mode(cfg: &MemGuardConfig, entering_game: bool) -> usize {
    if !cfg.auto_game_mode && entering_game {
        return 0;
    }
    let matched = pids_matching(|exe| should_game_mode_throttle(exe, cfg));
    let mut touched = 0;
    for (pid, _) in matched {
        let ok = apply_eco_qos_pid(pid, entering_game);
        if entering_game {
            let _ = trim_working_set_pid(pid);
        }
        if ok {
            touched += 1;
        }
    }
    touched
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_to_touch_protected_processes_at_platform_boundary() {
        assert_eq!(terminate_exe(r"C:\Windows\System32\lsass.exe"), 0);
        assert_eq!(terminate_exe(r"C:\ProgramData\Microsoft\Windows Defender\Platform\MsMpEng.exe"), 0);
        assert_eq!(terminate_exe(r"C:\Windows\explorer.exe"), 0);
        assert_eq!(apply_eco_qos_exe(r"C:\Windows\System32\dwm.exe", true), 0);
        assert_eq!(trim_exe(r"C:\Windows\System32\csrss.exe"), 0);
    }
}
