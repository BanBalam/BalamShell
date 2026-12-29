//! Transactional install, update, repair, and uninstall engine for `balam-setup.exe`.
//! Never requests UAC elevation by default (installs to `%LOCALAPPDATA%\Programs\BalamShell\`).
//! Supports isolated directory targets (`InstallTargets`) for hermetic unit tests.
use smooth_core::boot::{render_rescue_cmd, BackupSnapshot};
use smooth_core::config::Config;
use smooth_core::release::{verify_bundle_zip, VerifiedBundle};
use smooth_core::store::write_atomic;
use smooth_platform as os;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BalamShell";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "BalamShell";

/// Payload embedded at release build time via `BALAM_SETUP_PAYLOAD`.
pub const EMBEDDED_PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fresh,
    Repair,
    Uninstall,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallOptions {
    pub start_with_windows: bool,
    pub start_menu_shortcut: bool,
    pub balam_files_win_e: bool,
    pub keep_config_on_uninstall: bool,
    /// Optional 100% reversible System Diet toggles (enabled cleanly with admin elevation, fully restored on uninstall).
    pub diet_heavy_services: bool,
    pub diet_widgets: bool,
    pub diet_cross_device: bool,
    /// Real Windows startup apps pre-populated from `StartupApproved`: `(name, enabled)`.
    pub startup_choices: Vec<(String, bool)>,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            start_with_windows: true,
            start_menu_shortcut: true,
            balam_files_win_e: true,
            keep_config_on_uninstall: true,
            diet_heavy_services: true,
            diet_widgets: true,
            diet_cross_device: true,
            startup_choices: Vec::new(),
        }
    }
}

impl InstallOptions {
    /// Loads default options seeded strictly from Windows Task Manager's real startup state
    /// (`StartupApproved` + MSIX `StartupTask`), preserving any existing `startup.toml` choices.
    pub fn detect_system() -> Self {
        let mut opts = Self::default();
        let has_saved = os::backup::startup_config_path().is_file();
        let existing_cfg = if has_saved { os::backup::load_startup_config() } else { smooth_core::boot::StartupConfig::default() };
        let entries = os::backup::list_startup_entries();
        for e in entries {
            let enabled = if has_saved {
                existing_cfg.effective_rule_with_windows(&e.name, &e.command, e.windows_enabled) != smooth_core::boot::StartupRule::Block
            } else {
                e.windows_enabled && !(existing_cfg.block_edge_autolaunch && smooth_core::boot::is_edge_autolaunch(&e.name, &e.command))
            };
            if !opts.startup_choices.iter().any(|(n, _)| n.eq_ignore_ascii_case(&e.name)) {
                opts.startup_choices.push((e.name, enabled));
            }
        }
        opts
    }
}

#[derive(Clone, Debug)]
pub struct InstallTargets {
    pub install_dir: PathBuf,
    pub data_dir: PathBuf,
    pub start_menu_shortcut: PathBuf,
    /// When `false`, skips real Windows Registry / process side-effects (used in unit tests).
    pub touch_system: bool,
}

impl InstallTargets {
    pub fn default_user() -> Self {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
        let roaming = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default());
        Self {
            install_dir: local.join(r"Programs\BalamShell"),
            data_dir: local.join("BalamShell"),
            start_menu_shortcut: roaming.join(r"Microsoft\Windows\Start Menu\Programs\Balam Shell.lnk"),
            touch_system: true,
        }
    }

    pub fn is_installed(&self) -> bool {
        self.install_dir.join("balam-shell.exe").is_file()
    }
}

/// Resolves the installer bundle bytes from the embedded release payload or a sibling `balam-shell-bundle-x64.zip`.
#[allow(clippy::const_is_empty)]
pub fn load_payload_bytes() -> Result<Vec<u8>, String> {
    if !EMBEDDED_PAYLOAD.is_empty() {
        return Ok(EMBEDDED_PAYLOAD.to_vec());
    }
    if let Ok(cur) = std::env::current_exe() {
        let sibling = cur.with_file_name(smooth_core::release::BUNDLE_FILE);
        if sibling.is_file() {
            return fs::read(&sibling).map_err(|e| format!("Failed reading sibling bundle: {e}"));
        }
    }
    Err("No embedded release bundle found (build with BALAM_SETUP_PAYLOAD or place balam-shell-bundle-x64.zip beside balam-setup.exe)".into())
}

/// Executes install/update/repair atomically, reporting `(fraction, status_text)` to `on_progress`.
pub fn run_install<F>(targets: &InstallTargets, opts: &InstallOptions, payload_zip: &[u8], self_exe: Option<&Path>, mut on_progress: F) -> Result<(), String>
where
    F: FnMut(f32, &str),
{
    on_progress(0.10, "Stopping previous instances…");
    if targets.touch_system {
        stop_running_shell(&targets.install_dir);
    }

    on_progress(0.30, "Verifying SHA-256 checksums…");
    let bundle: VerifiedBundle = verify_bundle_zip(payload_zip)?;

    on_progress(0.55, "Writing binaries atomically…");
    fs::create_dir_all(&targets.install_dir).map_err(|e| format!("create install dir: {e}"))?;
    fs::create_dir_all(&targets.data_dir).map_err(|e| format!("create data dir: {e}"))?;

    let mut total_bytes: u64 = 0;
    let shell_dst = targets.install_dir.join("balam-shell.exe");
    write_atomic(&shell_dst, &bundle.shell_exe).map_err(|e| format!("write balam-shell.exe: {e}"))?;
    total_bytes += bundle.shell_exe.len() as u64;

    if let Some(launcher) = &bundle.launcher_exe {
        write_atomic(&targets.install_dir.join("balam-launcher.exe"), launcher).map_err(|e| format!("write balam-launcher.exe: {e}"))?;
        total_bytes += launcher.len() as u64;
    }
    if let Some(files) = &bundle.files_exe {
        write_atomic(&targets.install_dir.join("balam-files.exe"), files).map_err(|e| format!("write balam-files.exe: {e}"))?;
        total_bytes += files.len() as u64;
    }

    // Write standalone BalamRescue.cmd (from bundle or generated from backup snapshot).
    let rescue_dst = targets.install_dir.join("BalamRescue.cmd");
    if let Some(rescue) = &bundle.rescue_cmd {
        write_atomic(&rescue_dst, rescue).map_err(|e| format!("write BalamRescue.cmd: {e}"))?;
    } else {
        let snap = BackupSnapshot::new(os::util::now(), os::backup::windows_build(), Some(1));
        write_atomic(&rescue_dst, render_rescue_cmd(&snap).as_bytes()).map_err(|e| format!("write BalamRescue.cmd: {e}"))?;
    }

    // Copy uninstaller into install_dir so Settings > Apps > Uninstall always works.
    let setup_dst = targets.install_dir.join("balam-setup.exe");
    if let Some(cur) = self_exe {
        if cur.is_file() && !cur.to_string_lossy().eq_ignore_ascii_case(&setup_dst.to_string_lossy()) {
            if let Ok(bytes) = fs::read(cur) {
                let _ = write_atomic(&setup_dst, &bytes);
                total_bytes += bytes.len() as u64;
            }
        }
    }

    on_progress(0.78, "Updating settings and shortcuts…");
    // Preserve existing config.toml during Update/Repair while applying explicit Win+E preference.
    let cfg_path = targets.data_dir.join("config.toml");
    let mut cfg = if cfg_path.is_file() { Config::load(&cfg_path) } else { Config::default() };
    cfg.general.balam_files_key = opts.balam_files_win_e;
    cfg.save(&cfg_path).map_err(|e| format!("save config.toml: {e}"))?;

    // Persist startup.toml mirroring Windows StartupApproved + user's selections in the wizard.
    if !opts.startup_choices.is_empty() {
        let mut scfg = smooth_core::boot::StartupConfig::default();
        for (name, enabled) in &opts.startup_choices {
            scfg.set_rule(name, if *enabled { smooth_core::boot::StartupRule::Allow } else { smooth_core::boot::StartupRule::Block });
        }
        let startup_path = targets.data_dir.join("startup.toml");
        let _ = write_atomic(&startup_path, smooth_core::boot::render_startup_toml(&scfg).as_bytes());
        if targets.touch_system {
            let live_entries = os::backup::list_startup_entries();
            for entry in &live_entries {
                if let Some((_, enabled)) = opts.startup_choices.iter().find(|(n, _)| n.eq_ignore_ascii_case(&entry.name)) {
                    let _ = os::backup::set_windows_startup_approved(entry, *enabled);
                }
            }
        }
    }

    if targets.touch_system {
        os::backup::ensure_winlogon_native();
        os::util::reg_delete(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        os::util::reg_delete(HKEY_CURRENT_USER, RUN_KEY, "Balam Shell");
        if opts.start_with_windows {
            let launcher = targets.install_dir.join("balam-launcher.exe");
            if launcher.is_file() {
                let _ = os::backup::register_scheduled_autostart(&launcher);
            } else {
                let cmd = format!("\"{}\"", shell_dst.display());
                let _ = os::util::reg_set_text(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, &cmd);
            }
        } else {
            os::backup::unregister_scheduled_autostart();
        }

        if opts.diet_widgets {
            let _ = os::diet::set_widgets_disabled(true);
        }
        if opts.diet_cross_device {
            let _ = os::diet::set_cross_device_disabled(true);
            let _ = os::diet::set_edge_autolaunch_blocked(true);
        }
        if opts.diet_heavy_services {
            on_progress(0.86, "Optimizing background Windows services…");
            let st = os::diet::current_status();
            let _ = os::diet::set_wsearch_disabled(true);
            if st.ai_workloads_installed {
                let _ = os::diet::set_ai_workloads_disabled(true);
            }
            if st.pc_manager_installed {
                let _ = os::diet::set_pc_manager_disabled(true);
            }
            if st.play_games_service.is_some() {
                let _ = os::diet::set_play_games_disabled(true);
            }
            if !st.telemetry_services.is_empty() {
                let _ = os::diet::set_telemetry_services_disabled(true);
            }
        }

        let files_exe = targets.install_dir.join("balam-files.exe");
        if opts.balam_files_win_e && files_exe.is_file() {
            let _ = os::backup::enable_default_file_manager(&files_exe);
        } else {
            os::backup::disable_default_file_manager();
        }

        if opts.start_menu_shortcut {
            create_shortcut(&targets.start_menu_shortcut, &shell_dst);
        }

        on_progress(0.92, "Registering in Windows Apps…");
        register_uninstall_entry(&targets.install_dir, &shell_dst, &setup_dst, total_bytes);
    }

    on_progress(1.0, "Installation complete");
    Ok(())
}

/// Cleanly uninstalls Balam Shell, guaranteeing Windows taskbar and any System Diet
/// settings are restored to their pre-Balam state.
pub fn run_uninstall<F>(targets: &InstallTargets, keep_config: bool, mut on_progress: F) -> Result<(), String>
where
    F: FnMut(f32, &str),
{
    on_progress(0.15, "Restoring Windows defaults…");
    if targets.touch_system {
        os::backup::signal_launcher_stop();
        os::backup::unregister_scheduled_autostart();
        os::notify::restore_banners();
        os::backup::disable_default_file_manager();
        let _ = os::backup::restore_all();
        stop_running_shell(&targets.install_dir);
    }

    on_progress(0.45, "Removing shortcuts and registry entries…");
    let _ = fs::remove_file(&targets.start_menu_shortcut);
    if targets.touch_system {
        os::util::reg_delete(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        os::util::reg_delete(HKEY_CURRENT_USER, RUN_KEY, "Balam Shell");
        delete_uninstall_key();
    }

    on_progress(0.75, "Removing installed binaries…");
    for file in ["balam-shell.exe", "balam-shell.old.exe", "balam-shell.new.exe", "balam-launcher.exe", "balam-files.exe", "BalamRescue.cmd"] {
        let _ = fs::remove_file(targets.install_dir.join(file));
    }

    if !keep_config {
        let _ = fs::remove_dir_all(&targets.data_dir);
    }

    let setup_path = targets.install_dir.join("balam-setup.exe");
    let running_self = std::env::current_exe().ok();
    let is_self = running_self.as_ref().is_some_and(|cur| cur.to_string_lossy().eq_ignore_ascii_case(&setup_path.to_string_lossy()));
    if !is_self {
        let _ = fs::remove_file(&setup_path);
        let _ = fs::remove_dir(&targets.install_dir);
    } else if targets.touch_system {
        schedule_self_delete(&setup_path, &targets.install_dir);
    }

    on_progress(1.0, "Uninstall complete");
    Ok(())
}

pub fn launch_installed_shell(targets: &InstallTargets) {
    let launcher = targets.install_dir.join("balam-launcher.exe");
    if launcher.is_file() {
        let _ = Command::new(launcher).arg("--daemon").creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
        return;
    }
    let exe = targets.install_dir.join("balam-shell.exe");
    if exe.is_file() {
        let _ = Command::new(exe).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    }
}

fn stop_running_shell(install_dir: &Path) {
    let installed = install_dir.join("balam-shell.exe");
    if installed.is_file() {
        let _ = Command::new(&installed).arg("--quit").creation_flags(CREATE_NO_WINDOW.0).status();
        std::thread::sleep(Duration::from_millis(600));
    }
}

fn register_uninstall_entry(install_dir: &Path, shell_exe: &Path, setup_exe: &Path, total_bytes: u64) {
    let version = env!("CARGO_PKG_VERSION");
    let _ = os::util::reg_set_text(HKEY_CURRENT_USER, UNINSTALL_KEY, "DisplayName", "Balam Shell");
    let _ = os::util::reg_set_text(HKEY_CURRENT_USER, UNINSTALL_KEY, "DisplayVersion", version);
    let _ = os::util::reg_set_text(HKEY_CURRENT_USER, UNINSTALL_KEY, "Publisher", "BanBalam");
    let _ = os::util::reg_set_text(HKEY_CURRENT_USER, UNINSTALL_KEY, "DisplayIcon", &format!("{},0", shell_exe.display()));
    let _ = os::util::reg_set_text(HKEY_CURRENT_USER, UNINSTALL_KEY, "InstallLocation", &install_dir.display().to_string());
    let _ = os::util::reg_set_text(HKEY_CURRENT_USER, UNINSTALL_KEY, "UninstallString", &format!("\"{}\" --uninstall", setup_exe.display()));
    let _ = os::util::reg_set_u32(HKEY_CURRENT_USER, UNINSTALL_KEY, "EstimatedSize", ((total_bytes / 1024).max(1024)) as u32);
    let _ = os::util::reg_set_u32(HKEY_CURRENT_USER, UNINSTALL_KEY, "NoModify", 1);
    let _ = os::util::reg_set_u32(HKEY_CURRENT_USER, UNINSTALL_KEY, "NoRepair", 0);
}

fn delete_uninstall_key() {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::RegDeleteTreeW;
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
    }
}

fn create_shortcut(lnk_path: &Path, target_exe: &Path) {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    unsafe {
        let Ok(link): windows::core::Result<IShellLinkW> = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return };
        let _ = link.SetPath(&HSTRING::from(target_exe.as_os_str()));
        if let Some(dir) = target_exe.parent() {
            let _ = link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()));
        }
        let _ = link.SetDescription(&HSTRING::from("Balam Shell — Liquid Glass Desktop for Windows 11"));
        if let Ok(pf) = link.cast::<IPersistFile>() {
            let _ = pf.Save(&HSTRING::from(lnk_path.as_os_str()), true);
        }
    }
}

fn schedule_self_delete(setup_exe: &Path, dir: &Path) {
    let cmd = format!("/C ping 127.0.0.1 -n 3 > NUL & del /F /Q \"{}\" & rmdir \"{}\"", setup_exe.display(), dir.display());
    let _ = Command::new("cmd.exe").raw_arg(cmd).creation_flags(CREATE_NO_WINDOW.0 | DETACHED_PROCESS.0).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::sha256::sha256_hex;

    fn make_test_bundle(dir: &Path, shell_body: &[u8]) -> Vec<u8> {
        let stage = dir.join("stage");
        fs::create_dir_all(&stage).unwrap();
        let files = [("balam-shell.exe", shell_body), ("balam-launcher.exe", b"MZ-launcher-v1"), ("balam-files.exe", b"MZ-files-v1"), ("BalamRescue.cmd", b"@echo off\r\n")];
        let mut manifest = String::new();
        let mut paths = Vec::new();
        for (name, content) in files {
            let p = stage.join(name);
            fs::write(&p, content).unwrap();
            manifest.push_str(&format!("{}  {name}\n", sha256_hex(content)));
            paths.push(p);
        }
        let sums = stage.join("SHA256SUMS.txt");
        fs::write(&sums, manifest).unwrap();
        paths.push(sums);
        let zip = dir.join("bundle.zip");
        smooth_core::zip::compress_paths(&paths, &zip, |_, _| {}).unwrap();
        fs::read(&zip).unwrap()
    }

    #[test]
    fn install_update_preserving_config_and_uninstall_hermetically() {
        let base = std::env::temp_dir().join(format!("balam_setup_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let targets = InstallTargets {
            install_dir: base.join("Programs").join("BalamShell"),
            data_dir: base.join("Data").join("BalamShell"),
            start_menu_shortcut: base.join("StartMenu").join("Balam Shell.lnk"),
            touch_system: false,
        };
        assert!(!targets.is_installed());

        // 1. Fresh install
        let bundle_v1 = make_test_bundle(&base.join("v1"), b"MZ-shell-v1");
        let opts = InstallOptions::default();
        run_install(&targets, &opts, &bundle_v1, None, |_, _| {}).unwrap();
        assert!(targets.is_installed());
        assert_eq!(fs::read(targets.install_dir.join("balam-shell.exe")).unwrap(), b"MZ-shell-v1");
        assert!(targets.install_dir.join("balam-launcher.exe").is_file());
        assert!(targets.install_dir.join("balam-files.exe").is_file());
        assert!(targets.install_dir.join("BalamRescue.cmd").is_file());

        // Customize user config.toml
        let cfg_path = targets.data_dir.join("config.toml");
        let mut custom = Config::load(&cfg_path);
        custom.general.name = "Ada".into();
        custom.save(&cfg_path).unwrap();

        // 2. Update preserves user's config.toml while replacing binaries
        let bundle_v2 = make_test_bundle(&base.join("v2"), b"MZ-shell-v2");
        run_install(&targets, &opts, &bundle_v2, None, |_, _| {}).unwrap();
        assert_eq!(fs::read(targets.install_dir.join("balam-shell.exe")).unwrap(), b"MZ-shell-v2");
        assert_eq!(Config::load(&cfg_path).general.name, "Ada");

        // 3. Uninstall keeping config.toml
        run_uninstall(&targets, true, |_, _| {}).unwrap();
        assert!(!targets.is_installed());
        assert!(cfg_path.is_file());

        // 4. Reinstall and uninstall deleting config.toml
        run_install(&targets, &opts, &bundle_v2, None, |_, _| {}).unwrap();
        run_uninstall(&targets, false, |_, _| {}).unwrap();
        assert!(!targets.is_installed());
        assert!(!targets.data_dir.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
