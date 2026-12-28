<div align="center">

<h1>Balam Shell</h1>

<p><strong>Native Liquid Glass desktop ecosystem for Windows 11, written in pure Rust.</strong></p>

<p>
  <a href="https://github.com/BanBalam/BalamShell/releases/latest"><img src="https://img.shields.io/github/v/release/BanBalam/BalamShell?style=flat-square&color=0ea5e9&label=Release" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Windows%2011-x64-0284c7?style=flat-square" alt="Windows 11 x64">
  <img src="https://img.shields.io/badge/Rust-1.90%2B-10b981?style=flat-square" alt="Rust 1.90+">
  <img src="https://img.shields.io/badge/Zero%20WebView2-Win32%20%2B%20Composition-f59e0b?style=flat-square" alt="Zero WebView2">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-64748b?style=flat-square" alt="GPL-3.0 License"></a>
</p>

<p>
  <a href="#quick-install--update"><strong>Install</strong></a> ·
  <a href="#gallery"><strong>Gallery</strong></a> ·
  <a href="#ecosystem-binaries"><strong>Ecosystem</strong></a> ·
  <a href="#features"><strong>Features</strong></a> ·
  <a href="#configuration"><strong>Configuration</strong></a> ·
  <a href="https://github.com/BanBalam/BalamShell/releases/download/v0.6.3/balam-shell-promo.mp4"><strong>Watch 1080p 60fps Video</strong></a>
</p>

<br>

<a href="https://github.com/BanBalam/BalamShell/releases/download/v0.6.3/balam-shell-promo.mp4">
  <img src="docs/images/demo.webp" width="100%" alt="Balam Shell animated preview: Hybrid Liquid Glass desktop, top Dynamic Island notch, magnifying dock, multi-monitor window drag, and adaptive wallpapers">
</a>

<p><sub>Click the preview above to watch the <strong>1080p 60fps preview video</strong> (<a href="https://github.com/BanBalam/BalamShell/releases/download/v0.6.3/balam-shell-promo.mp4">balam-shell-promo.mp4</a>).</sub></p>

</div>

---

**Balam Shell** is a complete native desktop shell ecosystem for Windows 11 built on `Win32`, `Direct2D WARP`, and `Windows.UI.Composition`. It can run safely on top of `explorer.exe` (**Safe Mode**, default) or replace the Windows 11 desktop shell end-to-end (**True Shell Mode**) with an Explorer-free Desktop, autonomous system tray, local file search index, `Win+.` emoji picker, Memory Guard, and a dedicated Liquid Glass file manager (`balam-files.exe`).

No Electron. No WebView2. No DLL injection. No system file patching. Every process sleeps in `GetMessageW` at **0% idle CPU**.

> Built on and inspired by the Rust compositor architecture of [**fursonek/smooth**](https://github.com/fursonek/smooth), expanded into a 4-binary Windows 11 desktop ecosystem with Windows Update resilience, reactive islands, and native file management.

---

## Gallery

<p align="center">
  <img src="docs/images/hero-hybrid.jpg" width="100%" alt="Balam Shell Hybrid Liquid Glass Desktop">
  <br>
  <sub><strong>Hybrid Liquid Glass Desktop:</strong> top-attached Dynamic Island notch, magnifying bottom dock, classic Windows tray (keyboard layout, network, volume, 2-line clock), and RAM monitor.</sub>
</p>

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/notch-home.jpg" width="100%" alt="Top Dynamic Island Notch Home Drawer"><br>
      <sub><strong>Top Notch & Home Drawer</strong><br>Click the top notch to expand Music, Timer/Stopwatch, Stash, To-do, Notifications, and Calendar.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/multimonitor-drag.jpg" width="100%" alt="Multi-Monitor Live Window Preview Drag"><br>
      <sub><strong>Multi-Monitor Drag & Isolation</strong><br>Drag live window previews across monitors; fullscreen games hide strictly on their own display.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/alttab-live.jpg" width="100%" alt="Native Compositor Live Alt+Tab Switcher"><br>
      <sub><strong>Live Compositor Alt+Tab</strong><br>3D Carousel or Grid DWM thumbnails, type-to-filter, number jump (`1–9`), and zero open/close lag.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/themes-amber.jpg" width="100%" alt="Adaptive Liquid Glass Dark Theme (Solar Amber)"><br>
      <sub><strong>Adaptive Liquid Glass (Dark)</strong><br>Notch Home, Start/Search, and Quick Settings automatically follow your wallpaper palette.</sub>
    </td>
  </tr>
</table>

<p align="center">
  <img src="docs/images/themes-light.jpg" width="100%" alt="Adaptive Liquid Glass Daylight Theme">
  <br>
  <sub><strong>Daylight Liquid Glass:</strong> automatic WCAG-safe contrast across bright wallpapers and light mode.</sub>
</p>

---

## Ecosystem Binaries

Balam Shell ships as four focused, hardened native executables (zero UPX packers, per-user install under `%LOCALAPPDATA%\Programs\BalamShell\`):

| Binary | Role | Idle Footprint |
|---|---|---|
| `BalamShell-Setup-x64.exe` | Native Liquid Glass installer, updater, repair & uninstaller wizard (`HKCU` Uninstall entry, per-user, no UAC required) | Only runs during setup/uninstall |
| `balam-boot.exe` | Minimal Win32 session supervisor for True Shell Mode (`Shift` bypass to Explorer, 8 s boot watchdog, `startup.toml` manager, zero D2D/WinRT dependencies) | `0%` CPU, `< 2 MB` RAM |
| `balam-shell.exe` | Main desktop shell: Top Notch, Magnifying Dock, Tray Host, 3D Alt+Tab, Reactive Islands, Balam Desktop, Local Search, Emoji Picker, Memory Guard | `0%` CPU, `~30–40 MB` RAM |
| `balam-files.exe` | Standalone Liquid Glass file manager (`Win+E`): tabs, virtualized Details/Grid, QuickView (`Space`), native ZIP, iris context menus, live transfer pipe | `~25–35 MB` open, `0 MB` closed |

---

## Quick Install & Update

No Rust toolchain required. Works on **Windows 11 x64**.

### Option 1: Native GUI Installer (Recommended)

Download **`BalamShell-Setup-x64.exe`** (and `SHA256SUMS.txt`) from [**GitHub Releases**](https://github.com/BanBalam/BalamShell/releases/latest) and run it:

- Installs per-user into `%LOCALAPPDATA%\Programs\BalamShell\` without requiring Administrator elevation.
- Detects existing installations automatically to offer **Update (preserves `config.toml`)**, **Repair**, or **Uninstall**.
- Verifies SHA-256 digests of every binary before writing, generates `BalamRescue.cmd`, and registers cleanly in Windows **Installed apps**.

### Option 2: PowerShell One-Line Install or Clean Update

Downloads `balam-shell-bundle-x64.zip` from the latest release, verifies outer and inner **SHA-256** manifests, updates all binaries atomically while preserving `config.toml`, and restarts Balam Shell:

```powershell
irm https://raw.githubusercontent.com/BanBalam/BalamShell/main/install.ps1 | iex
```

### Option 3: Safe Preview Before Installing

```powershell
# Preview safely alongside the native Windows taskbar (changes nothing)
.\balam-shell.exe --try

# Preview Explorer-free Balam Desktop safely without logging out
.\balam-shell.exe --try --desktop-preview
```

### In-Place Multi-Binary Auto-Updater

- **Inside the app (1 click):** open **Settings > About > Look for a new one** -> **Update now**. Downloads `balam-shell-bundle-x64.zip`, verifies SHA-256, atomically updates `balam-shell.exe`, `balam-boot.exe`, `balam-files.exe`, and `BalamRescue.cmd`, and preserves the **20-second `--handover` crash rollback**.
- **From PowerShell:** run `balam-shell.exe --update` (`--force` to reinstall) or re-run `install.ps1`.

### CLI Flags & Recovery

| Command | Action |
|---|---|
| `balam-shell.exe --try` | Preview safely next to the native Windows taskbar |
| `balam-shell.exe --try --desktop-preview` | Preview Balam Desktop wallpaper & icons in Safe Mode |
| `balam-shell.exe --shell-mode` | Run in True Shell Mode (launched by `balam-boot.exe`) |
| `balam-shell.exe --update` | Self-update all binaries in place from GitHub Releases |
| `balam-shell.exe --restore` | Immediately restore the native Windows taskbar and `ANIMATIONINFO` |
| `balam-boot.exe --status` | Show True Shell status, backup snapshot, and Windows build |
| `balam-boot.exe --restore-all` | Revert `HKCU\...\Winlogon\Shell`, `iMinAnimate`, and System Diet from `balam-backup.json` |
| `balam-setup.exe --uninstall` | Open the Liquid Glass uninstaller (restores Windows state cleanly) |
| `BalamRescue.cmd` | Standalone pure-Windows recovery script (`Ctrl+Shift+Esc` -> Run new task -> restore in 2 s) |

> **Windows Update & Crash Safety Net:** True Shell Mode only touches `HKCU\...\Winlogon\Shell` (never `HKLM`), so Safe Mode and other accounts always boot `explorer.exe`. Holding **`Shift`** at login bypasses directly to `explorer.exe`. If `balam-shell.exe` fails to signal `Local\BalamShellReady` within 8 seconds or crashes twice in 60 seconds, `balam-boot.exe` automatically reverts `Winlogon\Shell`, launches `explorer.exe`, and writes a sanitized `crash-update.log`.

---

## Features

- **Liquid Glass Motion & Tactile Interaction:**
  - Four native finishes (`liquid`, `prism`, `brutalist`, `classic`) with WCAG AA-tested contrast across dark and light modes.
  - **Iris Reveal context menus:** circular spring morph from the cursor with a quick 4-action top row (`Cut | Copy | Rename | Delete`) and submenus.
  - **3D Carousel or Grid Alt+Tab:** live DWM window thumbnails with spring depth stack, floating title pill, pagination dots, type-to-filter, and `1–9` number jump (`0ms` open/close).
  - **Per-App Dock Scroll Volume:** scroll the mouse wheel over any open dock icon to adjust that app's WASAPI volume (`±4%`) with a transient notch volume pill.
  - **Dock Window Flight:** native compositor thumbnail flight to/from the exact dock icon on minimize/restore (automatically skipped for fullscreen games and elevated windows).
- **Reactive Islands (100% Hidden When Idle):**
  - **Downloads & Transfers Island:** tracks browser downloads (`%USERPROFILE%\Downloads` + read-only SQLite metadata), Steam (`appmanifest_*.acf`), Win32 `ITaskbarList3` progress, and live `balam-files.exe` transfers over `\\.\pipe\balam-transfers`. Configurable placement: `Notch`, `BarBubble`, or `Off`.
  - **Active Call Bubble + Optional Discord RPC:** detects active microphone sessions (Discord, Teams, Zoom, Meet/Brave) via WASAPI with live timer, `You` / `Others` peak meters (polled only while expanded), input/output device switchers, and optional 1-click DPAPI-encrypted Discord IPC mute/deafen/hang-up sync.
- **Explorer-Free True Shell Mode:**
  - **Balam Desktop:** multi-monitor wallpaper + real Desktop icons (`%USERPROFILE%\Desktop` + `%PUBLIC%\Desktop` + dynamic Recycle Bin), OneDrive-safe attribute checks (never triggers cloud hydration), lasso selection, snap grid persisted to `desktop.json`, inline `F2` rename, and iris context menus.
  - **Autonomous Tray & AppBar Host:** owns `Shell_TrayWnd` / `SHAppBarMessage` directly when `explorer.exe` is absent and broadcasts `TaskbarCreated` for tray apps; native `Win+D` and `Win+R` (`run:`) without Explorer.
- **Extreme Performance & Memory Discipline:**
  - **Local File Search (`fileindex.bin`):** pure-Rust background indexer (OneDrive-safe, `< 2 ms` multi-word fuzzy search, `ReadDirectoryChangesW` updates) replacing Windows `SearchHost` + WebView2.
  - **Native `Win + .` Emoji & Symbol Picker:** bilingual (`es`/`en`) search + recents, Unicode injection via `SendInput`, replacing `TextInputHost.exe`.
  - **Memory Guard + Mini Task Manager:** click the CPU/RAM island for top-10 live processes with 1-click *End*, *EcoQoS*, and *Trim RAM* (strictly protecting critical OS and Windows Defender processes), plus idle EcoQoS and **Auto Game Mode** throttling when a fullscreen game is active.
  - **Reversible System Diet:** optional switches in **Settings > Performance** (with transactional snapshots in `balam-backup.json` and full rollback via `balam-boot --restore-all` or `BalamRescue.cmd`). Never touches Windows Defender, Firewall, or Windows Update.
- **Balam Files (`balam-files.exe` on `Win + E`):**
  - Standalone tabbed Liquid Glass file manager sharing `config.toml` themes, virtualized Details/Grid views (10,000+ entries in `< 5 ms`), instant `fileindex.bin` search, QuickView (`Space`) for images/text/audio, pure-Rust anti-Zip-Slip ZIP compress/extract, static Registry verbs + on-demand Windows `IContextMenu` fallback, and hot USB drive detection.
- **16 Languages:**
  - Fully localized across `en`, `es`, `de`, `fr`, `it`, `pt`, `pl`, `cs`, `hu`, `ru`, `tr`, `vi`, `ja`, `ko`, `zh-cn`, and `zh-tw` (enforced by automated catalog completeness tests).

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Win` or `Ctrl + Esc` | Open Balam Shell Start & Local Search |
| `Alt + Tab` | 3D Carousel or Grid live compositor window switcher |
| `Win + E` | Launch `balam-files.exe` (Liquid Glass file manager) |
| `Win + .` | Native Emoji & Symbol Picker |
| `Win + V` | Clipboard & screenshot stash |
| `Win + A` | Quick Settings & Control Center |
| `Win + N` | Notifications in Dynamic Island Home |
| `Win + D` / `Win + R` | Native Show Desktop / Run command (works without `explorer.exe`) |
| `Win + 1` .. `9` | Switch to app on the dock (`+ Shift` for new window) |
| `Win + Ctrl + V` | Per-app volume mixer & audio output switcher |

---

## Configuration

Every option updates live from **Settings**, or by editing `%LOCALAPPDATA%\BalamShell\config.toml`:

```toml
[general]
replace_taskbar = true       # Hide the native Windows taskbar while running
win_key = true               # Win key opens Balam Shell Start & Search
alt_tab = true               # Native compositor Alt+Tab switcher
switcher_style = "carousel"  # "carousel" | "grid"
clips_key = true             # Win+V opens clipboard stash
emoji_key = true             # Win+. opens native emoji picker
balam_files_key = true       # Win+E launches balam-files.exe
updates = false              # Opt-in update checks via Settings > About

[look]
theme = "auto"               # "auto" | "dark" | "light"
glass = "live"               # "live" | "wallpaper" | "solid"
finish = "liquid"            # "prism" | "liquid" | "brutalist" | "classic"
tint = 0.05                  # 0.05 (crystal clear) .. 0.95 (solid)
accent = ""                  # "" (wallpaper) | "windows" | "#rrggbb"
menu_iris = true             # Circular iris reveal for context menus
dock_window_anim = true      # Dock thumbnail flight on minimize/restore

[bar]
layout = "hybrid"            # "hybrid" (top notch + bottom dock/tray) | "classic"
notch = true                 # Flush top-edge notch at y = 0
downloads_island = "notch"   # "notch" | "bar_bubble" | "off"
call_island = "notch"        # "notch" | "bar_bubble" | "off"
dock_scroll_volume = true    # Scroll over dock icon adjusts that app's volume
classic_tray = true          # Classic Windows Liquid Glass tray
tray_style = "inline"        # "chevron" (popup ^) | "inline" (icons on bar)
magnify = true               # Parabolic dock magnification

[search]
local_index = true           # Use pure-Rust fileindex.bin instead of Windows Search
```

---

## Performance & RAM Benchmark

Run the included read-only benchmark script on any Windows 11 machine to compare active Windows UI hosts (`explorer`, `SearchHost`, `msedgewebview2`, `StartMenuExperienceHost`, `ShellExperienceHost`, `TextInputHost`, `CrossDeviceResume`) against the Balam ecosystem:

```powershell
.\scripts\benchmark-ram.ps1
```

---

## Build from Source

Requires **Rust (`>= 1.90`)** and **Visual Studio 2022 C++ Build Tools + Windows 11 SDK**.

```powershell
git clone https://github.com/BanBalam/BalamShell.git
cd BalamShell

cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings

# Hardened release build (CFG, stripped, remapped paths, no PDB)
$sep = [char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = @(
  '-C', 'control-flow-guard',
  '-C', 'link-arg=/DEBUG:NONE',
  "--remap-path-prefix=$env:USERPROFILE=/u",
  "--remap-path-prefix=$pwd=/src"
) -join $sep
cargo build --release --locked -p balam-boot -p smooth-shell -p balam-files -p balam-setup

.\target\release\balam-shell.exe --try
```

To embed a release bundle inside `BalamShell-Setup-x64.exe`, set `BALAM_SETUP_PAYLOAD` to the path of `balam-shell-bundle-x64.zip` before building `-p balam-setup` (automated in [`.github/workflows/release.yml`](.github/workflows/release.yml)).

---

## Architecture & Security

| Crate | Role | License |
|---|---|---|
| `crates/motion` | Interruptible physics springs (zero dependencies) | MIT / Apache-2.0 |
| `crates/shapes` | Palettes, WCAG contrast, design tokens, wallpaper sampling | MIT / Apache-2.0 |
| `crates/compose` | `Windows.UI.Composition` glass, iris morph, Direct2D WARP layers | MIT / Apache-2.0 |
| `crates/core` | Pure Win32-free state, config, SHA-256, ZIP, `fileindex`, `emoji`, `memguard`, `desktop`, 16 locales | GPL-3.0 |
| `crates/platform` | Win32 hooks, audio/mic/Discord RPC, tray host, backup/diet, downloads, indexer, DPAPI secrets | GPL-3.0 |
| `crates/shell` | `balam-shell.exe` event-driven `GetMessageW` loop, views, desktop, guard, offline renderer | GPL-3.0 |
| `crates/boot` | `balam-boot.exe` minimal True Shell supervisor, 8 s watchdog, `startup.toml` launcher | GPL-3.0 |
| `crates/files` | `balam-files.exe` standalone Liquid Glass file manager (`Win+E`) | GPL-3.0 |
| `crates/setup` | `BalamShell-Setup-x64.exe` native Liquid Glass GUI installer, repair & uninstaller | GPL-3.0 |

- Architecture invariants and tokens: [docs/DESIGN.md](docs/DESIGN.md)
- Hardening (`ASLR`, `High-Entropy VA`, `DEP/NX`, `CFG`), DPAPI, and provenance policy: [SECURITY.md](SECURITY.md)

## License & Attribution

Licensed under **GNU General Public License v3.0** ([LICENSE](LICENSE)), with `crates/motion`, `crates/shapes`, and `crates/compose` dual-licensed under MIT / Apache-2.0.
Original shell architecture created by [fursonek](https://github.com/fursonek) and the [Smooth contributors](https://github.com/fursonek/smooth).
