//! System Diet — 100% reversible Windows overhead reductions backed by `balam-backup.json`
//! and `BalamRescue.cmd`.
//!
//! Absolute security invariant: NEVER touches Windows Defender (`MsMpEng`), Firewall,
//! Windows Update, or any `System32` file.
use crate::backup::{backup_path, ensure_snapshot_at, load_startup_config, save_startup_config, write_rescue_script_at};
use crate::util;
use smooth_core::boot::{BackupSnapshot, RegistryBackupEntry, ServiceBackupEntry};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const ADV_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const FEEDS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Feeds";
const CDP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CDP";
const WSEARCH_KEY: &str = r"SYSTEM\CurrentControlSet\Services\WSearch";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DietStatus {
    pub wsearch_disabled: bool,
    pub widgets_disabled: bool,
    pub cross_device_disabled: bool,
    pub edge_autolaunch_blocked: bool,
    pub ai_workloads_installed: bool,
    pub ai_workloads_disabled: bool,
    pub pc_manager_installed: bool,
    pub pc_manager_disabled: bool,
    pub play_games_service: Option<String>,
    pub play_games_disabled: bool,
    pub telemetry_services: Vec<String>,
    pub telemetry_disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DietOutcome {
    Applied,
    NeedsElevation,
    Failed(String),
}

const SERVICES_ROOT: &str = r"SYSTEM\CurrentControlSet\Services";
const AI_WORKLOADS_SVC: &str = "WSAIFabricSvc";
const PC_MANAGER_SVC: &str = "PCManager Service Store";
const TELEMETRY_SVCS: &[&str] = &["DSAService", "DSAUpdateService", "IntelTelemetryAgent", "PresentMonSharedService"];

fn service_start_type(name: &str) -> Option<u32> {
    util::reg_u32(HKEY_LOCAL_MACHINE, &format!("{SERVICES_ROOT}\\{name}"), "Start")
}

fn find_play_games_service() -> Option<String> {
    util::reg_keys(HKEY_LOCAL_MACHINE, SERVICES_ROOT).into_iter().find(|k| k.to_ascii_lowercase().starts_with("googleplaygamesservices"))
}

pub fn current_status() -> DietStatus {
    let wsearch_disabled = util::reg_u32(HKEY_LOCAL_MACHINE, WSEARCH_KEY, "Start") == Some(4);
    let widgets_disabled = util::reg_u32(HKEY_CURRENT_USER, ADV_KEY, "TaskbarDa") == Some(0);
    let cross_device_disabled = util::reg_u32(HKEY_CURRENT_USER, CDP_KEY, "CrossDeviceResumeEnabled") == Some(0) || util::reg_u32(HKEY_CURRENT_USER, CDP_KEY, "CdpSessionUserAuthzPolicy") == Some(0);
    let edge_autolaunch_blocked = load_startup_config().block_edge_autolaunch;
    let ai_start = service_start_type(AI_WORKLOADS_SVC);
    let pc_start = service_start_type(PC_MANAGER_SVC);
    let play_games_service = find_play_games_service();
    let play_games_disabled = play_games_service.as_deref().and_then(service_start_type) == Some(4);
    let telemetry_services: Vec<String> = TELEMETRY_SVCS.iter().filter(|s| service_start_type(s).is_some()).map(|s| (*s).to_string()).collect();
    let telemetry_disabled = !telemetry_services.is_empty() && telemetry_services.iter().all(|s| service_start_type(s) == Some(4));
    DietStatus {
        wsearch_disabled,
        widgets_disabled,
        cross_device_disabled,
        edge_autolaunch_blocked,
        ai_workloads_installed: ai_start.is_some(),
        ai_workloads_disabled: ai_start == Some(4),
        pc_manager_installed: pc_start.is_some(),
        pc_manager_disabled: pc_start == Some(4),
        play_games_service,
        play_games_disabled,
        telemetry_services,
        telemetry_disabled,
    }
}

/// Records an original registry value inside `snap.system_diet.registry_values` idempotently
/// (if that `(hive, subkey, name)` is already recorded, preserves the original pre-Balam value!).
pub fn record_reg_backup(snap: &mut BackupSnapshot, hive: &str, subkey: &str, name: &str, original_kind: Option<&str>, original_value: Option<String>) {
    let exists = snap.system_diet.registry_values.iter().any(|r| r.hive.eq_ignore_ascii_case(hive) && r.subkey.eq_ignore_ascii_case(subkey) && r.name.eq_ignore_ascii_case(name));
    if !exists {
        snap.system_diet.registry_values.push(RegistryBackupEntry {
            hive: hive.to_string(),
            subkey: subkey.to_string(),
            name: name.to_string(),
            original_kind: original_kind.map(String::from),
            original_value,
        });
    }
}

/// Records a service's original Windows start type idempotently in `snap.system_diet.services`.
pub fn record_service_backup(snap: &mut BackupSnapshot, service: &str, original_start_type: u32) {
    if !snap.system_diet.services.iter().any(|s| s.name.eq_ignore_ascii_case(service)) {
        snap.system_diet.services.push(ServiceBackupEntry { name: service.to_string(), original_start_type });
    }
}

fn save_snapshot_and_rescue(snap_path: &Path, rescue_path: &Path, snap: &BackupSnapshot) -> Result<(), String> {
    let json = snap.to_json_pretty().map_err(|e| e.to_string())?;
    smooth_core::store::write_atomic(snap_path, json.as_bytes()).map_err(|e| e.to_string())?;
    write_rescue_script_at(rescue_path, snap).map_err(|e| e.to_string())
}

fn backup_hkcu_dword(snap: &mut BackupSnapshot, subkey: &str, name: &str) {
    let orig = util::reg_u32(HKEY_CURRENT_USER, subkey, name);
    record_reg_backup(snap, "HKCU", subkey, name, orig.map(|_| "REG_DWORD"), orig.map(|v| v.to_string()));
}

fn restore_hkcu_entry(entry: &RegistryBackupEntry) {
    if !entry.hive.eq_ignore_ascii_case("HKCU") {
        return;
    }
    match (entry.original_kind.as_deref(), entry.original_value.as_deref()) {
        (Some("REG_DWORD"), Some(v)) => {
            if let Ok(n) = v.parse::<u32>() {
                let _ = util::reg_set_u32(HKEY_CURRENT_USER, &entry.subkey, &entry.name, n);
            }
        }
        (Some("REG_SZ"), Some(v)) => {
            let _ = util::reg_set_text(HKEY_CURRENT_USER, &entry.subkey, &entry.name, v);
        }
        _ => util::reg_delete(HKEY_CURRENT_USER, &entry.subkey, &entry.name),
    }
}

/// Toggles Windows Widgets (`TaskbarDa` / `ShellFeedsTaskbarViewMode`, HKCU only, 100% reversible).
pub fn set_widgets_disabled(disable: bool) -> DietOutcome {
    let sp = backup_path();
    let rp = crate::backup::rescue_script_path();
    let Ok(mut snap) = ensure_snapshot_at(&sp) else {
        return DietOutcome::Failed("backup failed".into());
    };
    if disable {
        backup_hkcu_dword(&mut snap, ADV_KEY, "TaskbarDa");
        backup_hkcu_dword(&mut snap, FEEDS_KEY, "ShellFeedsTaskbarViewMode");
        let _ = save_snapshot_and_rescue(&sp, &rp, &snap);
        let _ = util::reg_set_u32(HKEY_CURRENT_USER, ADV_KEY, "TaskbarDa", 0);
        let _ = util::reg_set_u32(HKEY_CURRENT_USER, FEEDS_KEY, "ShellFeedsTaskbarViewMode", 2);
    } else {
        for name in ["TaskbarDa", "ShellFeedsTaskbarViewMode"] {
            if let Some(entry) = snap.system_diet.registry_values.iter().find(|r| r.name.eq_ignore_ascii_case(name)) {
                restore_hkcu_entry(entry);
            } else if name == "TaskbarDa" {
                let _ = util::reg_set_u32(HKEY_CURRENT_USER, ADV_KEY, "TaskbarDa", 1);
            }
        }
    }
    DietOutcome::Applied
}

/// Toggles Windows CrossDeviceResume / Phone Link CDP background host (HKCU only, 100% reversible).
pub fn set_cross_device_disabled(disable: bool) -> DietOutcome {
    let sp = backup_path();
    let rp = crate::backup::rescue_script_path();
    let Ok(mut snap) = ensure_snapshot_at(&sp) else {
        return DietOutcome::Failed("backup failed".into());
    };
    let keys = ["CrossDeviceResumeEnabled", "CdpSessionUserAuthzPolicy", "NearShareChannelUserAuthzPolicy"];
    if disable {
        for k in keys {
            backup_hkcu_dword(&mut snap, CDP_KEY, k);
        }
        let _ = save_snapshot_and_rescue(&sp, &rp, &snap);
        for k in keys {
            let _ = util::reg_set_u32(HKEY_CURRENT_USER, CDP_KEY, k, 0);
        }
    } else {
        for k in keys {
            if let Some(entry) = snap.system_diet.registry_values.iter().find(|r| r.subkey.eq_ignore_ascii_case(CDP_KEY) && r.name.eq_ignore_ascii_case(k)) {
                restore_hkcu_entry(entry);
            } else {
                util::reg_delete(HKEY_CURRENT_USER, CDP_KEY, k);
            }
        }
    }
    DietOutcome::Applied
}

/// Toggles blocking `MicrosoftEdgeAutoLaunch` in `startup.toml` (and backs up/removes HKCU Run entry).
pub fn set_edge_autolaunch_blocked(block: bool) -> DietOutcome {
    let mut cfg = load_startup_config();
    cfg.block_edge_autolaunch = block;
    if let Err(e) = save_startup_config(&cfg) {
        return DietOutcome::Failed(e.to_string());
    }
    DietOutcome::Applied
}

fn sc_start_mode(start_type: u32) -> &'static str {
    match start_type {
        2 => "auto",
        3 => "demand",
        4 => "disabled",
        _ => "delayed-auto",
    }
}

/// Toggles any vetted non-critical service safely with idempotent backup in `balam-backup.json`.
/// Enforces `is_safe_diet_service` at the trust boundary — never touches Defender, Firewall, or Update.
pub fn set_service_disabled(service: &str, disable: bool) -> DietOutcome {
    if !smooth_core::boot::is_safe_diet_service(service) {
        return DietOutcome::Failed("protected service refused".into());
    }
    let sp = backup_path();
    let rp = crate::backup::rescue_script_path();
    let Ok(mut snap) = ensure_snapshot_at(&sp) else {
        return DietOutcome::Failed("backup failed".into());
    };
    if disable {
        let orig = service_start_type(service).unwrap_or(2);
        record_service_backup(&mut snap, service, orig);
        let _ = save_snapshot_and_rescue(&sp, &rp, &snap);
        let out = Command::new("sc.exe").args(["config", service, "start=", "disabled"]).creation_flags(CREATE_NO_WINDOW.0).output();
        match out {
            Ok(o) if o.status.success() => {
                let _ = Command::new("sc.exe").args(["stop", service]).creation_flags(CREATE_NO_WINDOW.0).status();
                DietOutcome::Applied
            }
            Ok(o) if o.status.code() == Some(5) => DietOutcome::NeedsElevation,
            Ok(o) => {
                let txt = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
                if txt.contains("access is denied") || txt.contains("acceso denegado") || txt.contains("error 5") {
                    DietOutcome::NeedsElevation
                } else {
                    DietOutcome::Failed(format!("sc exit {:?}", o.status.code()))
                }
            }
            Err(e) => DietOutcome::Failed(e.to_string()),
        }
    } else {
        let orig = snap.system_diet.services.iter().find(|s| s.name.eq_ignore_ascii_case(service)).map_or(3, |s| s.original_start_type);
        let mode = sc_start_mode(orig);
        let out = Command::new("sc.exe").args(["config", service, "start=", mode]).creation_flags(CREATE_NO_WINDOW.0).output();
        match out {
            Ok(o) if o.status.success() => {
                if orig == 2 {
                    let _ = Command::new("sc.exe").args(["start", service]).creation_flags(CREATE_NO_WINDOW.0).status();
                }
                DietOutcome::Applied
            }
            Ok(o) if o.status.code() == Some(5) => DietOutcome::NeedsElevation,
            Ok(o) => {
                let txt = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
                if txt.contains("access is denied") || txt.contains("acceso denegado") || txt.contains("error 5") {
                    DietOutcome::NeedsElevation
                } else {
                    DietOutcome::Failed(format!("sc exit {:?}", o.status.code()))
                }
            }
            Err(e) => DietOutcome::Failed(e.to_string()),
        }
    }
}

/// Toggles the Windows Search (`WSearch`) service safely.
pub fn set_wsearch_disabled(disable: bool) -> DietOutcome {
    set_service_disabled("WSearch", disable)
}

/// Toggles Windows AI Components Host (`WSAIFabricSvc` / `WorkloadsSessionHost`, up to ~3.5 GB RAM).
pub fn set_ai_workloads_disabled(disable: bool) -> DietOutcome {
    set_service_disabled(AI_WORKLOADS_SVC, disable)
}

/// Toggles Microsoft PC Manager background service (`PCManager Service Store`, ~120 MB RAM).
pub fn set_pc_manager_disabled(disable: bool) -> DietOutcome {
    set_service_disabled(PC_MANAGER_SVC, disable)
}

/// Toggles Google Play Games background service (only if installed).
pub fn set_play_games_disabled(disable: bool) -> DietOutcome {
    match find_play_games_service() {
        Some(svc) => set_service_disabled(&svc, disable),
        None => DietOutcome::Applied,
    }
}

/// Toggles optional third-party Intel/PresentMon telemetry & updater services (only those installed).
pub fn set_telemetry_services_disabled(disable: bool) -> DietOutcome {
    let mut last = DietOutcome::Applied;
    for svc in TELEMETRY_SVCS {
        if service_start_type(svc).is_some() {
            let out = set_service_disabled(svc, disable);
            if out != DietOutcome::Applied {
                last = out;
                if matches!(last, DietOutcome::NeedsElevation) {
                    return last;
                }
            }
        }
    }
    last
}

/// Restores every `system_diet` registry value and service recorded in `balam-backup.json`.
pub fn restore_all_from_backup(snap: &BackupSnapshot) {
    for entry in &snap.system_diet.registry_values {
        restore_hkcu_entry(entry);
    }
    for svc in &snap.system_diet.services {
        // Guardrail: only restore vetted non-security services we explicitly manage.
        if smooth_core::boot::is_safe_diet_service(&svc.name) {
            let mode = sc_start_mode(svc.original_start_type);
            let _ = Command::new("sc.exe").args(["config", &svc.name, "start=", mode]).creation_flags(CREATE_NO_WINDOW.0).status();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::boot::render_rescue_cmd;

    #[test]
    fn system_diet_backup_is_idempotent_and_emits_rescue_rollback_commands() {
        let dir = std::env::temp_dir().join(format!("balam-diet-test-{}", std::process::id()));
        let sp = dir.join("backups").join("balam-backup.json");
        let rp = dir.join("BalamRescue.cmd");

        let mut snap = ensure_snapshot_at(&sp).expect("snapshot");
        record_reg_backup(&mut snap, "HKCU", ADV_KEY, "TaskbarDa", Some("REG_DWORD"), Some("1".into()));
        // Re-recording the same key must NOT overwrite the original pre-Balam value "1" with "0".
        record_reg_backup(&mut snap, "HKCU", ADV_KEY, "TaskbarDa", Some("REG_DWORD"), Some("0".into()));
        record_service_backup(&mut snap, "WSearch", 2);
        record_service_backup(&mut snap, "WSearch", 4);
        assert_eq!(snap.system_diet.registry_values.len(), 1);
        assert_eq!(snap.system_diet.registry_values[0].original_value.as_deref(), Some("1"));
        assert_eq!(snap.system_diet.services.len(), 1);
        assert_eq!(snap.system_diet.services[0].original_start_type, 2);

        save_snapshot_and_rescue(&sp, &rp, &snap).expect("save");
        let cmd = render_rescue_cmd(&snap);
        assert!(cmd.contains("TaskbarDa"));
        assert!(cmd.contains("sc config \"WSearch\" start= auto"));
        assert!(!cmd.to_ascii_lowercase().contains("msmpeng"));
        assert!(!cmd.to_ascii_lowercase().contains("wuauserv"));
        assert_eq!(set_service_disabled("WinDefend", true), DietOutcome::Failed("protected service refused".into()));
        assert_eq!(set_service_disabled("wuauserv", true), DietOutcome::Failed("protected service refused".into()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
