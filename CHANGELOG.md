# Changelog

All notable changes to **Balam Shell** are documented in this file.
This project follows [Semantic Versioning](https://semver.org/) with **batched SemVer releases** audited on `dev` before merging to `main`.

## [Unreleased]

### Removed
- **Balam Files (`balam-files.exe`, `crates/files`) & Transfer Pipe:**
  - Removed the standalone `balam-files.exe` file manager, `crates/files`, `crates/core/src/files_model.rs`, `crates/platform/src/shell_new.rs`, `crates/platform/src/transfers.rs`, the `\\.\pipe\balam-transfers` Named Pipe server, and `general.balam_files_key` (existing `config.toml` files containing `balam_files_key` remain 100% backwards-compatible).
  - Returned `Win+E`, pinned File Explorer dock clicks, "Open file location" (`Act::Reveal`), folders, and Recycle Bin directly to native Windows File Explorer.
  - Updated the release bundle manifest to 3 assets (`balam-shell.exe`, `balam-launcher.exe`, `BalamRescue.cmd`), with automatic cleanup of legacy `balam-files.exe` binaries and `HKCU\Software\Classes\{Directory,Drive}\shell\open\command` overrides on startup, in-place update, setup, and `install.ps1`.

## [v1.3.0] - 2026-12-29

Instant zero-grey-screen startup over native Windows (`balam-launcher.exe`), untouched native Windows desktop, ~45% smaller binary footprint, real-time synced Steam downloads, direct Notch Downloads tab, and one-click Lock All Islands.

### Added
- **Ultralight Launcher & Watchdog (`balam-launcher.exe`, `crates/launcher`):**
  - Zero-dependency ~310 KB Win32 launcher (`~0.2 MB` Working Set / `~1.2 MB` private RAM, `0%` idle CPU) that boots over standard `explorer.exe` with zero grey screen.
  - Hides `Shell_TrayWnd` and `Shell_SecondaryTrayWnd` on the very first line before UI startup to eliminate native taskbar flicker, spawns `balam-shell.exe --managed`, and restarts crashes automatically (up to 3 restarts in 30 s) while restoring the native taskbar cleanly on controlled exit or `--restore` / `--restore-default`.
  - Registers a zero-delay per-user Windows Scheduled Task (`BalamShellAutostart`, trigger `AtLogOn`, `Delay = PT0S`, `Priority = 4`, `ExecutionTimeLimit = PT0S`) replacing delayed `HKCU\...\Run` / Startup folder entries.
  - One-shot post-boot selective cleanup of redundant UI auxiliaries (`Widgets.exe`, `WidgetService.exe`, `CrossDeviceResume.exe`, Widgets-owned `msedgewebview2.exe`) and gentle one-shot `K32EmptyWorkingSet` trim on native shell hosts (strictly skipped if a fullscreen app or game is active, and never touching `explorer.exe` termination).
  - PowerShell automation & recovery scripts: `scripts/register-autostart.ps1` and `scripts/restore-default.ps1`.
- **Notch Downloads Section (`crates/shell/src/views/home.rs`, `bar.rs`, `widgets.rs`):**
  - Clicking the Notch during an active download now opens the Notch directly on the new **Downloads** tab (progress ring, linear bar, synced `%`, bytes transferred, and live speed).
  - Removed the redundant *"Open notch"* and *"Minimize"* buttons from the taskbar downloads popup so it stays focused on clean progress cards.
  - Compact downloads indicator in both Notch and Taskbar now shows synced percentage alongside live speed (`11%  34.2 MB/s`).
- **Lock All Positions (`crates/core/src/config.rs`, `crates/shell/src/views/menu.rs`, 16 locales):**
  - Added **Lock all positions** / **Unlock all positions** right beneath *Lock position* in bubble and clock right-click menus, fully localized across all 16 languages.

### Changed
- **Native Windows Desktop Strictly Untouched (Phase 1 Cleanup):**
  - Removed all code that replaced or overlaid the Windows desktop (`BalamDesktop`, `Progman`/`WorkerW` hooks, desktop wallpaper/icon rendering, artificial work-area margins/padding, and `HKCU\...\Winlogon\Shell` replacement / `crates/boot`).
  - Removed offline renderers (`render.rs` across `shell`, `files`, `setup`), legacy `probe.rs`, `serde_json/preserve_order`, and 9 unused `windows` crate features.
  - Optimized `[profile.release]` (`opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`), reducing `balam-shell.exe` from **~5.5 MB** down to **~3.1 MB**.
  - Updated `BalamShell-Setup-x64.exe`, `install.ps1`, `BalamRescue.cmd`, and `release.yml` / `staging.yml` to verify `HKCU\...\Winlogon\Shell` remains on native `explorer.exe` and ship `balam-launcher.exe`.

### Fixed
- **Real-Time Steam Download Sync & Instant Cleanup on Pause/Close (`crates/core/src/activity.rs`, `crates/platform/src/downloads.rs`):**
  - Removed the preallocated `steamapps/downloading/<appid>` directory-size heuristic that caused downloads to jump immediately to `100%`.
  - Added live `steam.exe` process validation (`CreateToolhelp32Snapshot`) and real-time `logs/content_log.txt` directory watching + chronological parsing so paused, canceled, or closed-Steam downloads disappear within `< 1 s`.
  - Added self-calibrating per-second progress & speed sync via `GetProcessIoCounters` (`WriteTransferCount`) scaled by `BytesToDownload / BytesToStage` and re-anchored on every `appmanifest_*.acf` checkpoint, clamping active transfers to `<= 99%` until completed.

## [v1.2.0] - 2026-12-28

Full True Shell Windows shortcuts & Start account profile photo, exact Windows Task Manager startup & boot DPI/work-area fidelity, classic BalamDesktop parity (`ShellNew` + real Recycle Bin icon + shadowed Segoe UI labels), low-opacity Liquid Glass WCAG readability, `BalamFiles` v3 native video/folder thumbnails & Explorer parity, and advanced 100% reversible System Diet.

### Added
- **True Shell Native Shortcuts, Reliable `Win` Key & Real Windows Profile Avatar (`keys.rs`, `wins.rs`, `util.rs`, `views/start.rs`):**
  - Added `keys::SHELL_MODE` so `Win+D`, `Win+R`, `Win+I`, `Win+Shift+S`, `Win+P`, `Win+L`, `Win+M`, `Win+Up/Down`, and new side-snap **`Win+Left/Right`** (with DWM frame compensation) work natively without `explorer.exe`.
  - Hardened `Win` / `Start` focus (`AttachThreadInput` fallback) and `Alt+Tab` activation when `BalamDesktop` holds focus.
  - Renders the user's real Windows account profile picture (`AccountPicture\Users\<SID>` / `SHGetUserPicturePathEx` / `%LOCALAPPDATA%\Temp\<USER>.bmp`) in the circular Start footer avatar with the real user name and initial fallback.
- **Exact Task Manager Startup Mirror (`Run32` + MSIX `StartupTask`) & Boot DPI/Work-Area Fix (`balam-boot`, `backup.rs`, `setup`):**
  - Enumerates `HKCU\Run`, `HKLM\Run`, `WOW6432Node\Run` (`Run32`), Startup folders, and MSIX/UWP `AppModel\SystemAppData\*\StartupTask` (`State == 2 || State == 4`), checking both hive and `HKCU` `StartupApproved` overrides so Setup mirrors Windows Task Manager defaults exactly (enabled apps first, disabled unchecked).
  - Embedded `PerMonitorV2` + `longPathAware` manifest in `balam-boot.exe`, initialized `SPI_SETWORKAREA` before signaling `Local\BalamShellReady`, added 600 ms settle + 200 ms staggered launches with `SW_SHOWNORMAL`, and trimmed working set after startup completion.
- **`BalamDesktop` Windows Parity (`views/desktop.rs`, `desktop.rs`, `shell_new.rs`, `desktop_fs.rs`, `views/menu.rs`):**
  - Classic Windows white `Segoe UI` icon labels with multi-pass dark shadow for high contrast on any wallpaper, and official Windows Recycle Bin `HICON` (`SHGetStockIconInfo`).
  - Opens Recycle Bin in `balam-files.exe shell:RecycleBinFolder` when `balam_files_key` is active instead of reviving `explorer.exe`.
  - Shared dynamic **`New >`** (`ShellNew` direct & ProgID discovery including Office `.docx`/`.xlsx`/`.pptx`, `.lnk`, `.txt`, `.zip`, `.rar`), full Desktop background & file context menus (static verbs, `Run as administrator`, `Open with…`, `Open in Terminal`, `Copy as path`, `Pin`, `Auto arrange`, `More options (Windows)`), full keyboard shortcuts (`Ctrl+C/X/V/A`, `F5`, `Shift+Delete`, arrows), and external `WM_DROPFILES`.
- **`BalamFiles` v3 — Native Video & Folder Thumbnails + Explorer Parity (`crates/files`, `files_model.rs`):**
  - STA `IShellItemImageFactory::GetImage` thumbnailer with zero-alpha DIB fixup for **folders with contents** and **videos** (`.mp4`/`.mkv`/`.mov`/`.avi`/`.webm` even when VLC is default), strictly skipping OneDrive `cloud_only` placeholders.
  - Added 6 view modes (`Details`, `List`, `Tiles`, `Grid`, `Large`, `ExtraLarge`), toggleable **Preview/Details side pane (`Alt+P`)**, rubber-band lasso selection, internal drag & drop, dimmed cut items (`Ctrl+X`), `ext:`/`kind:` search filters, `Run as administrator`, USB **Eject**, `Tab` address-bar autocomplete, drive free space in status bar, and dynamic `ShellNew` in menus.
- **Advanced 100% Reversible System Diet (`diet.rs`, `boot.rs`, `views/settings.rs`):**
  - Added installed-only, guardrail-protected, reversible switches for `Windows AI Components Host` (`WSAIFabricSvc`), `Microsoft PC Manager Service`, `Google Play Games Services`, and optional third-party telemetry (`DSAService`, `IntelTelemetryAgent`, `PresentMonSharedService`) — backed up in `balam-backup.json` and restored by `--restore-all` and `BalamRescue.cmd` (strictly refusing Defender, Firewall, Update, and critical OS services).

### Changed
- **Low-Opacity Liquid Glass Readability (`crates/shapes/src/color.rs`):**
  - Added `Palette::panel_scrim()` with exact alpha-compositing floor (`0.66` dark / `0.70` light) and boosted low-tint card/dim/faint contrast so `Settings`, `Start`, `Emoji`, `Clips`, `Menu`, and `BalamFiles` maintain WCAG ≥ 4.5:1 even at `tint = 0.05`.
  - Completed all new strings across all 16 language catalogs and removed all legacy Smooth branding references.

## [v1.1.0] - 2026-12-28

Major True Shell cold-boot stability release, Windows Known Folder & StartupApproved fidelity, interactive Setup wizard upgrade, and BalamFiles v2 File Explorer parity.

### Fixed
- **True Shell Wallpaper & Black Bar on Cold Boot (`wallpaper.rs`, `main.rs`, `app.rs`):**
  - Decoupled `wallpaper::current()` from `IDesktopWallpaper` COM (which depends on `explorer.exe`), falling back directly to `HKCU\Control Panel\Desktop\WallPaper`, `TranscodedWallpaper`, `CachedFiles`, and `HKCU\Control Panel\Colors\Background` plus `WallpaperStyle` fit mode.
  - Waits for `DwmIsCompositionEnabled()` in `--shell-mode`, rebinds visuals after uploading the real wallpaper, and resolves `BackdropMode::Wallpaper` automatically in Explorer-free True Shell Mode so cold boots never render an opaque black bar.
- **OneDrive & Known Folder Desktop Icons (`util.rs`, `desktop_fs.rs`, `indexer.rs`, `balam-files`):**
  - Replaced hardcoded `%USERPROFILE%\Desktop` / `Documents` / `Pictures` / `Downloads` / `Videos` / `Music` paths with `SHGetKnownFolderPath(FOLDERID_*)` so OneDrive-redirected Desktops and libraries preserve 100% of icons and files.
- **Windows `StartupApproved` Fidelity (`balam-boot`, `backup.rs`, `boot.rs`):**
  - Reads Windows Task Manager's `StartupApproved\Run`, `Run32`, and `StartupFolder` binary records (odd first byte = disabled) so apps disabled in Windows never launch under `balam-boot`.
  - Trims `balam-boot.exe` working set right before idling (`SetProcessWorkingSetSize`), dropping standby RAM from ~25 MB to `< 2 MB`, and cleans up redundant `HKCU\Run\BalamShell` when True Shell is active.

### Added
- **Interactive Startup & System Diet Step in `BalamShell-Setup-x64.exe` (`crates/setup`):**
  - Added a dedicated **Startup & Performance** wizard screen pre-populated from Windows' `StartupApproved` state so users can toggle startup apps and optional reversible System Diet switches (Widgets, CrossDevice & Edge AutoLaunch) during installation while preserving the prominent Emergency Explorer Recovery banner on every screen.
- **`BalamFiles` v2 — File Explorer Parity (`crates/files`, `crates/core/src/files_model.rs`):**
  - Windows 11-style **Command Action Bar** (`New folder`, `Cut`, `Copy`, `Paste`, `Rename`, `Delete`, `Hidden (Ctrl+H)`, `Properties`, `Terminal`).
  - **External Drag & Drop (`DragAcceptFiles` / `WM_DROPFILES`)** supporting dropping files onto folder rows, sidebar folders, or the active viewport with Explorer move/copy semantics.
  - **Real Windows Recycle Bin (`$Recycle.Bin` `$I*`/`$R*` parser):** lists deleted items with original paths, sizes, and individual **Restore** buttons plus **Empty Recycle Bin**.
  - **"Open with…"** (`OpenAs_RunDLL`) in the Iris context menu for any file extension, `Ctrl+H` hidden files toggle, and `Ctrl+Shift+C` copy path.

## [v1.0.2] - 2026-12-28

### Added
- **System-Wide File Explorer Replacement (`balam-files.exe`):**
  - Registers `balam-files.exe` as the current user's default folder & drive handler (`HKCU\Software\Classes\Directory\shell` and `Drive\shell` only — never touches `HKLM` or virtual `Folder` CLSIDs so Control Panel and Windows Settings stay 100% intact).
  - Routes pinned **File Explorer** (`Microsoft.Windows.Explorer`) dock/Start clicks, **"Show in folder"** (`Act::Reveal` via `/select,"<path>"`), and external app folder opens (browser downloads, Steam, VS Code, Desktop folders) directly to `balam-files.exe`.
  - Added Explorer-compatible CLI parsing in `balam-files.exe` (`/select,"<file>"` highlights the file, `shell:RecycleBinFolder`, `shell:MyComputerFolder`) and automatic 100% rollback in `--restore`, `balam-boot --restore-all`, `BalamRescue.cmd`, and `balam-setup --uninstall`.
- **Optional Drop Shadow Toggle (`look.shadow`, default `false`):**
  - Ported from `BalamShell-Taskbar` `v0.7.2`: removes heavy drop shadows behind the notch, dock, panels, and `balam-files.exe` by default for crisp borderless Liquid Glass, with an optional **Drop shadow** toggle in **Settings → Appearance** localized in all 16 languages.

### Fixed
- **Suppress Native Windows 11 Toast Banners (`IQuietHoursSettings`):**
  - Ported from `BalamShell-Taskbar`: eliminates duplicate native Windows 11 toast popups on all monitors while Dynamic Island alerts are active, saving the prior Do Not Disturb profile to `banners.txt` and restoring it reliably on exit, crash (`guard.rs`), `--restore`, `WM_ENDSESSION`, and `balam-setup --uninstall`.

## [v1.0.1] - 2026-12-28

### Added
- **Prominent Emergency Explorer Recovery Banner in `BalamShell-Setup-x64.exe` (`crates/setup`):**
  - Added a high-contrast amber warning banner (`RESCATE DE EMERGENCIA (EXPLORER)` / `EMERGENCY EXPLORER RECOVERY`) across all four installation screens (**Welcome**, **Options**, **Progress**, and **Done**) reminding every user that holding **`SHIFT`** at sign-in launches Windows Explorer directly and that **`BalamRescue.cmd`** restores Windows defaults in 2 seconds via `Ctrl+Shift+Esc → Run new task`.
  - Expanded the installer window to `580×508` with WCAG-verified dark/light contrast and added `--render setup-progress` and `--render setup-done` views.

## [v1.0.0] - 2026-12-28

First complete release of the 4-binary native Windows 11 Liquid Glass desktop ecosystem (`balam-boot.exe`, `balam-shell.exe`, `balam-files.exe`, `BalamShell-Setup-x64.exe`), capable of running either safely alongside `explorer.exe` or in Explorer-free **True Shell Mode**.

### Added
- **Native Liquid Glass GUI Installer & Uninstaller (`BalamShell-Setup-x64.exe`, `crates/setup`):**
  - Per-user installation to `%LOCALAPPDATA%\Programs\BalamShell\` without requiring Administrator elevation or UPX packers.
  - Detects existing installs to offer **Update (preserves `config.toml`)**, **Repair (`--repair`)**, or **Uninstall (`--uninstall`)**, registers cleanly under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\BalamShell`, verifies SHA-256 of every binary, generates `BalamRescue.cmd`, and runs `balam-boot --restore-all` during uninstall.
- **Minimal True Shell Supervisor & Recovery (`balam-boot.exe`, `crates/boot`, `platform/backup.rs`):**
  - Zero-Direct2D / zero-WinRT Win32 session supervisor with `Shift` key bypass to `explorer.exe`, `ShellDesktopSwitchEvent` signaling, `startup.toml` launcher (`allow` / `delay_secs` / `block`), 8-second `Local\BalamShellReady` boot watchdog, and automatic rollback after 2 crashes in 60 seconds.
  - Transactional backup snapshot (`%LOCALAPPDATA%\BalamShell\backups\balam-backup.json`), native Windows Restore Point hook (`SRSetRestorePointW`), standalone pure-Windows `BalamRescue.cmd`, and **Settings > System / True Shell** UI.
- **Standalone Liquid Glass File Manager (`balam-files.exe`, `crates/files`):**
  - Launched via `Win + E` (`general.balam_files_key`), inherits `config.toml` theme/finish/language live, supports animated tabs (`Ctrl+T`/`Ctrl+W`/`Ctrl+Tab`), clickable breadcrumbs, virtualized Details & Grid views (10,000+ entries in `< 5 ms`), hot USB drive detection (`WM_DEVICECHANGE`), and OneDrive-safe attribute checks.
  - Built-in **QuickView (`Space`)** for images/text/audio, pure-Rust RFC 1951 ZIP compress/extract, iris-reveal right-click menu with static Registry verbs plus on-demand Windows `IContextMenu` fallback, and live transfer progress reporting over `\\.\pipe\balam-transfers`.
- **Explorer-Free Balam Desktop & Autonomous Tray Host (`crates/core/src/desktop.rs`, `shell/desktop.rs`, `platform/tray.rs`):**
  - Multi-monitor wallpaper & real Desktop icons (`%USERPROFILE%\Desktop`, `%PUBLIC%\Desktop`, dynamic Recycle Bin), OneDrive-safe icon extraction, lasso selection, magnetic snap grid persisted to `desktop.json`, inline `F2` rename, and iris right-click menus (`--try --desktop-preview` for safe testing).
  - Direct `Shell_TrayWnd` / `SHAppBarMessage` ownership and `TaskbarCreated` broadcast when `explorer.exe` is absent, plus Explorer-free `Win + D` and `Win + R` (`run:`).
- **Liquid Glass Motion & Interaction Upgrades:**
  - Circular **Iris Reveal** context menu animation (`Glass::reveal_from_dot` / `collapse_to_dot`, `look.menu_iris`) and 4-action quick row (`Cut | Copy | Rename | Delete`) for file menus.
  - Configurable **3D Carousel Alt+Tab** (`general.switcher_style = "carousel" | "grid"`) with GPU compositor springs, floating app title pill, pagination dots, type-to-filter, and `1–9` number jumps (`0 ms` open/close).
  - **Per-app Dock Scroll Volume** (`bar.dock_scroll_volume`): scroll over any open dock icon (`±4%` WASAPI) with a transient notch OSD pill.
  - **Dock Window Flight** (`look.dock_window_anim`): compositor DWM thumbnail animation to/from exact dock icon rects with `ANIMATIONINFO` backup/restore.
- **Reactive Islands (100% hidden when idle, configurable `Notch` / `BarBubble` / `Off`):**
  - **Downloads & Transfers Island (`bar.downloads_island`):** combines `%USERPROFILE%\Downloads` watcher + read-only SQLite metadata, Steam `appmanifest_*.acf`, Win32 `ITaskbarList3` progress, and `\\.\pipe\balam-transfers`.
  - **Active Call Bubble + Optional Discord RPC (`bar.call_island`):** detects live WASAPI microphone sessions with duration timer, live `You` / `Others` peak VU meters (polled only while expanded), mic/output switchers, and optional 1-click DPAPI-backed Discord IPC mute/deafen/hang-up sync.
- **Local File Search, Native Emoji Picker, Memory Guard & System Diet:**
  - Pure-Rust local file index (`fileindex.bin`, OneDrive-safe background scan + `ReadDirectoryChangesW`, `< 2 ms` multi-word fuzzy search) replacing Windows `SearchHost`.
  - Native `Win + .` **Emoji & Symbol Picker** (`general.emoji_key`) with bilingual (`es`/`en`) search, recents, and `SendInput` Unicode injection replacing `TextInputHost.exe`.
  - **Memory Guard + Mini Task Manager** in the RAM/CPU island (top-10 live processes with 1-click End / EcoQoS / Trim RAM), idle EcoQoS + Working Set trim, and **Auto Game Mode** throttling tied to per-monitor fullscreen detection.
  - **Reversible System Diet** in **Settings > Performance** backed by `balam-backup.json` and `BalamRescue.cmd`.
- **16-Language Complete Localization:**
  - Completed all 148 new keys across all 16 locales (`en`, `es`, `cs`, `de`, `fr`, `hu`, `it`, `ja`, `ko`, `pl`, `pt`, `ru`, `tr`, `vi`, `zh-cn`, `zh-tw`) with strict parity enforced by `i18n::tests::catalogs_are_whole`.
- **Read-Only RAM Benchmark Script:** added `scripts/benchmark-ram.ps1` printing reproducible Markdown tables comparing Windows UI hosts against Balam ecosystem binaries.

### Changed
- **Multi-Binary Auto-Updater (`crates/core/src/release.rs`, `crates/shell/src/update.rs`, `install.ps1`):** upgraded in-place updates to prefer `balam-shell-bundle-x64.zip` with SHA-256 verification and atomic updates for `balam-shell.exe`, `balam-boot.exe`, `balam-files.exe`, and `BalamRescue.cmd` (preserving the 20-second `--handover` rollback and legacy single-binary fallback).
- **Batched SemVer Release Pipeline (`.github/workflows/release.yml`, `ci.yml`):** builds all 4 hardened binaries, packages `balam-shell-bundle-x64.zip`, embeds the bundle into `BalamShell-Setup-x64.exe`, generates master `SHA256SUMS.txt`, extracts categorized notes from `CHANGELOG.md`, and attaches **GitHub Build Provenance Attestations** (`actions/attest-build-provenance@v2`).
- **Repository Identity & Community Templates:** migrated release/updater/documentation endpoints to `BanBalam/BalamShell` and added `.github/ISSUE_TEMPLATE/` and `PULL_REQUEST_TEMPLATE.md`.

### Fixed
- Tightened 3D Alt+Tab carousel title pill padding and removed occluded badge artifacts.
- Eliminated dark-mode glass surface alpha washout in `balam-files.exe` and hoisted WinRT `DispatcherQueueController` lifetime across GUI crates.
- Enforced strict catalog formatting and zero missing keys across all 16 language catalogs.

### Performance
Measured live on Windows 11 Pro x64 (Build 26300) with hardened release builds (`0%` idle CPU across all processes via `GetMessageW`):
- **Balam Desktop RAM optimization:** separated wallpaper and icon layers, freed CPU wallpaper buffers immediately after upload, and trimmed WARP staging — reducing `--try --desktop-preview` idle Working Set from **133.5 MB** down to **37.3 MB WS**.
- **`balam-shell.exe` (main + guard live idle):** **36.6 MB WS** (`5.17 MB` binary) vs. **909.4 MB WS** combined across active Windows UI hosts (`explorer`, `SearchHost`, `6× msedgewebview2`, `StartMenuExperienceHost`, `TextInputHost`, `CrossDeviceResume`).
- **`balam-files.exe`:** **27.9 MB WS** / **18.5 MB Private** while open, **0 MB** when closed (`1.76 MB` binary).
- **`balam-boot.exe`:** **264 KB** (`0.25 MB`) minimal Win32 binary, `0%` CPU.
- **`BalamShell-Setup-x64.exe`:** **4.48 MB** total including the embedded 3-binary + `BalamRescue.cmd` ZIP bundle (`2.90 MB`), zero UPX packers.

### Security
- **Hardened Release Binaries:** Control Flow Guard (`-C control-flow-guard`), stripped debug symbols (`/DEBUG:NONE`, `strip = true`), and remapped build paths (`--remap-path-prefix`) across all 4 executables.
- **CI & Supply-Chain Security:** added `gitleaks/gitleaks-action@v2` secret scanning, `rustsec/audit-check@v2` dependency auditing, and `actions/attest-build-provenance@v2` on release assets.
- **Pure-Rust SHA-256 & Anti-Zip-Slip Verification (`crates/core/src/sha256.rs`, `zip.rs`):** rejects absolute paths, drive letters, and `..` traversal while capping uncompressed payload sizes against zip bombs.
- **Least Privilege & OS Safety:** True Shell Mode writes exclusively to `HKCU\...\Winlogon\Shell` (never `HKLM`); Memory Guard and System Diet enforce an immutable protected process list (never touching Windows Defender `MsMpEng`, Firewall, Windows Update, `csrss`, `lsass`, or `dwm`).
- **Local IPC & Secret Hygiene:** `\\.\pipe\balam-transfers` enforces a current-user SID DACL with bounded JSON frames; optional local tokens (Discord RPC) are encrypted at rest via Windows DPAPI (`CryptProtectData`, `CRYPTPROTECT_UI_FORBIDDEN`) in dedicated files outside `config.toml`; `crash.txt` and `crash-update.log` automatically redact `%USERPROFILE%`, `%USERNAME%`, and `%COMPUTERNAME%` to `<USER>` and `<HOST>`.
