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
  <a href="CHANGELOG.md"><strong>Changelog</strong></a> ·
  <a href="https://github.com/BanBalam/BalamShell/releases/download/v1.3.0/balam-shell-v1.3-promo.mp4"><strong>Watch 1080p 60fps Video</strong></a>
</p>

<br>

<a href="https://github.com/BanBalam/BalamShell/releases/download/v1.3.0/balam-shell-v1.3-promo.mp4">
  <img src="docs/images/demo.webp" width="100%" alt="Balam Shell v1.3.0 animated preview: Hybrid Liquid Glass desktop, Steam Downloads & Discord Call notch, Balam Files with Iris Reveal menus, 3D Carousel Alt+Tab, Memory Guard, and adaptive finishes">
</a>

<p><sub>Click the preview above to watch the full <strong>1080p 60fps v1.3.0 launch film with audio</strong> (<a href="https://github.com/BanBalam/BalamShell/releases/download/v1.3.0/balam-shell-v1.3-promo.mp4">balam-shell-v1.3-promo.mp4</a>).</sub></p>

</div>

---

**Balam Shell** is a native Liquid Glass desktop shell ecosystem for Windows 11 built on `Win32`, `Direct2D WARP`, and `Windows.UI.Composition`. It boots instantaneously over standard `explorer.exe` via an ultralight Rust launcher/watchdog (`balam-launcher.exe`, zero-delay Scheduled Task) while keeping your native Windows desktop, wallpaper, icons, and `Winlogon` shell **100% untouched**.

No Electron. No WebView2. No DLL injection. No `Winlogon` tampering. No system file patching. Every process sleeps at **0% idle CPU**.

---

## Gallery

<p align="center">
  <img src="docs/images/hero-hybrid.jpg" width="100%" alt="Balam Shell Hybrid Liquid Glass Desktop">
  <br>
  <sub><strong>Hybrid Liquid Glass Desktop:</strong> top-attached Dynamic Island notch, magnifying bottom dock with per-app scroll volume, classic Windows tray (keyboard layout, network, volume, 2-line clock), and RAM monitor.</sub>
</p>

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/notch-downloads.jpg" width="100%" alt="Notch Live Downloads Tab (Steam and Balam Files)"><br>
      <sub><strong>Reactive Steam &amp; File Downloads Notch</strong><br>Real-time synced Steam downloads and <code>balam-files.exe</code> transfers in the top Notch Downloads tab.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/call-discord.jpg" width="100%" alt="Active Call Bubble and Discord RPC Panel with VU Meters"><br>
      <sub><strong>Active Call Bubble &amp; Discord RPC</strong><br>Live 22-segment <code>You</code> / <code>Others</code> VU meters, 1-click mute/deafen/hang-up, and audio device pickers.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/balam-files-iris.jpg" width="100%" alt="Balam Files Liquid Glass Explorer with Iris Reveal Context Menu"><br>
      <sub><strong>Balam Files (<code>Win + E</code>) &amp; Iris Reveal Menus</strong><br>Standalone tabbed Liquid Glass explorer with circular Iris context menus, QuickView (<code>Space</code>), and native ZIP.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/alttab-carousel.jpg" width="100%" alt="Native Compositor 3D Carousel Live Alt+Tab Switcher"><br>
      <sub><strong>3D Carousel Live Alt+Tab</strong><br>Live DWM thumbnails in a spring 3D depth stack (or Grid), floating title pill, type-to-filter, and <code>1–9</code> jump.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/images/memguard-benchmark.jpg" width="100%" alt="Memory Guard Mini Task Manager and 24x Lighter RAM Benchmark"><br>
      <sub><strong>Memory Guard &amp; 24× Lighter Footprint</strong><br>1-click <code>EcoQoS</code> &amp; <code>Trim RAM</code> with Defender protection — ~37 MB total RAM &amp; 0% idle CPU.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/images/themes-amber.jpg" width="100%" alt="Adaptive Liquid Glass Dark Theme (Solar Amber)"><br>
      <sub><strong>Four Native Finishes &amp; Adaptive Dark</strong><br><code>Liquid</code>, <code>Prism</code>, <code>Brutalist</code>, and <code>Classic</code> automatically follow your wallpaper palette.</sub>
    </td>
  </tr>
</table>

<p align="center">
  <img src="docs/images/themes-light.jpg" width="100%" alt="Adaptive Liquid Glass Daylight Theme">
  <br>
  <sub><strong>Daylight Liquid Glass &amp; 16 Languages:</strong> automatic WCAG-safe contrast across bright wallpapers and light mode.</sub>
</p>

---

## Ecosystem Binaries

Balam Shell ships as four focused, hardened native executables (zero UPX packers, per-user install under `%LOCALAPPDATA%\Programs\BalamShell\`):

| Binary | Role | Idle Footprint |
|---|---|---|
| `BalamShell-Setup-x64.exe` | Native Liquid Glass installer, updater, repair & uninstaller wizard (`HKCU` Uninstall entry, per-user, no UAC required) | Only runs during setup/uninstall |
| `balam-launcher.exe` | Ultralight Win32 launcher & crash watchdog (`AtLogOn` Scheduled Task with `Delay=0`, `Priority=4`, flicker-free taskbar hide, one-shot RAM trim, zero D2D/WinRT dependencies) | `0%` CPU, `< 1.5 MB` RAM |
| `balam-shell.exe` | Main desktop shell (`~3.1 MB` binary): Top Notch with Downloads tab, Magnifying Dock, Tray Host, 3D Alt+Tab, Reactive Islands, Local Search, Emoji Picker, Memory Guard | `0%` CPU, `~30–40 MB` RAM |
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
```

### In-Place Multi-Binary Auto-Updater

- **Inside the app (1 click):** open **Settings > About > Look for a new one** -> **Update now**. Downloads `balam-shell-bundle-x64.zip`, verifies SHA-256, atomically updates `balam-shell.exe`, `balam-launcher.exe`, `balam-files.exe`, and `BalamRescue.cmd`, and preserves the **20-second `--handover` crash rollback**.
- **From PowerShell:** run `balam-shell.exe --update` (`--force` to reinstall) or re-run `install.ps1`.

### CLI Flags & Recovery

| Command | Action |
|---|---|
| `balam-shell.exe --try` | Preview safely next to the native Windows taskbar |
| `balam-shell.exe --update` | Self-update all binaries in place from GitHub Releases |
| `balam-shell.exe --restore` | Immediately restore the native Windows taskbar and `ANIMATIONINFO` |
| `balam-launcher.exe --daemon` | Launch Balam Shell immediately, hide native taskbar flicker-free, watch for crashes, and run one-shot RAM trim |
| `balam-launcher.exe --register-task` | Register zero-delay `BalamShellAutostart` Scheduled Task (`AtLogOn`, `Delay=0`, `Priority=4`) |
| `balam-launcher.exe --restore-default` | Stop Balam Shell/watchdog, restore native taskbar, ensure native `explorer.exe` Winlogon, and remove autostart task |
| `balam-setup.exe --uninstall` | Open the Liquid Glass uninstaller (restores Windows state cleanly) |
| `BalamRescue.cmd` | Standalone pure-Windows recovery script (`Ctrl+Shift+Esc` -> Run new task -> restore in 2 s) |

> **Zero-Grey-Screen & Native Desktop Guarantee:** Balam Shell never alters `HKLM` or `HKCU` `Winlogon\Shell` (`explorer.exe` always boots normally), never modifies `Progman`/`WorkerW`, wallpaper, desktop icons, or native window corners, and never kills `explorer.exe`. If you ever want to revert to stock Windows, run `balam-launcher.exe --restore-default`, `scripts/restore-default.ps1`, or `BalamRescue.cmd`.

---

## Features

- **Liquid Glass Motion & Tactile Interaction:**
  - Four native finishes (`liquid`, `prism`, `brutalist`, `classic`) with WCAG AA-tested contrast across dark and light modes.
  - **Iris Reveal context menus:** circular spring morph from the cursor with a quick 4-action top row (`Cut | Copy | Rename | Delete`) and submenus.
  - **3D Carousel or Grid Alt+Tab:** live DWM window thumbnails with spring depth stack, floating title pill, pagination dots, type-to-filter, and `1–9` number jump (`0ms` open/close).
  - **Per-App Dock Scroll Volume:** scroll the mouse wheel over any open dock icon to adjust that app's WASAPI volume (`±4%`) with a transient notch volume pill.
  - **Dock Window Flight:** native compositor thumbnail flight to/from the exact dock icon on minimize/restore (automatically skipped for fullscreen games and elevated windows).
- **Reactive Islands (100% Hidden When Idle):**
  - **Downloads & Transfers Island + Notch Downloads Tab:** tracks browser downloads (`%USERPROFILE%\Downloads` + read-only SQLite metadata), real-time synced Steam downloads (`logs/content_log.txt` + `appmanifest_*.acf` + live I/O counters, clearing instantly when paused or closed), Win32 `ITaskbarList3` progress, and live `balam-files.exe` transfers over `\\.\pipe\balam-transfers`. Configurable placement: `Notch`, `BarBubble`, or `Off`.
  - **Active Call Bubble + Optional Discord RPC:** detects active microphone sessions (Discord, Teams, Zoom, Meet/Brave) via WASAPI with live timer, `You` / `Others` peak meters (polled only while expanded), input/output device switchers, and optional 1-click DPAPI-encrypted Discord IPC mute/deafen/hang-up sync.
- **Instant Native-Windows Boot & Untouched Desktop:**
  - **Zero-Delay Task Scheduler Launch:** `balam-launcher.exe` starts immediately at logon (`Delay = PT0S`, `Priority = 4`) over native `explorer.exe`, hides the native taskbar without flicker, and leaves your desktop wallpaper, icons, and shortcuts (`Win+I`, `Win+R`, `Win+Shift+S`, context menus) 100% native.
  - **One-Shot Post-Boot RAM Trim:** selectively closes redundant UI auxiliaries (`Widgets.exe`, `WidgetService.exe`, `CrossDeviceResume.exe`) and trims idle shell working sets once after boot (automatically skipped during fullscreen games).
  - **One-Click Lock All Bubbles:** right-click any bubble or the clock to lock/unlock a single island or lock/unlock all islands in their current positions at once.
- **Extreme Performance & Memory Discipline:**
  - **Local File Search (`fileindex.bin`):** pure-Rust background indexer (OneDrive-safe, `< 2 ms` multi-word fuzzy search, `ReadDirectoryChangesW` updates) replacing Windows `SearchHost` + WebView2.
  - **Native `Win + .` Emoji & Symbol Picker:** bilingual (`es`/`en`) search + recents, Unicode injection via `SendInput`, replacing `TextInputHost.exe`.
  - **Memory Guard + Mini Task Manager:** click the CPU/RAM island for top-10 live processes with 1-click *End*, *EcoQoS*, and *Trim RAM* (strictly protecting critical OS and Windows Defender processes), plus idle EcoQoS and **Auto Game Mode** throttling when a fullscreen game is active.
  - **Reversible System Diet:** optional switches in **Settings > Performance** (with transactional snapshots in `balam-backup.json` and full rollback via `balam-launcher --restore-default`, `scripts/restore-default.ps1`, or `BalamRescue.cmd`). Never touches Windows Defender, Firewall, or Windows Update.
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
cargo build --release --locked -p balam-launcher -p smooth-shell -p balam-files -p balam-setup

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
| `crates/core` | Pure Win32-free state, config, SHA-256, ZIP, `fileindex`, `emoji`, `memguard`, 16 locales | GPL-3.0 |
| `crates/platform` | Win32 hooks, audio/mic/Discord RPC, tray host, backup/diet, downloads, indexer, DPAPI secrets | GPL-3.0 |
| `crates/shell` | `balam-shell.exe` event-driven `GetMessageW` loop, views, guard | GPL-3.0 |
| `crates/launcher` | `balam-launcher.exe` ultralight instant-boot launcher, crash watchdog, Scheduled Task & one-shot RAM trim | GPL-3.0 |
| `crates/files` | `balam-files.exe` standalone Liquid Glass file manager (`Win+E`) | GPL-3.0 |
| `crates/setup` | `BalamShell-Setup-x64.exe` native Liquid Glass GUI installer, repair & uninstaller | GPL-3.0 |

- Architecture invariants and tokens: [docs/DESIGN.md](docs/DESIGN.md)
- Hardening (`ASLR`, `High-Entropy VA`, `DEP/NX`, `CFG`), DPAPI, and provenance policy: [SECURITY.md](SECURITY.md)

## License

Licensed under **GNU General Public License v3.0** ([LICENSE](LICENSE)), with `crates/motion`, `crates/shapes`, and `crates/compose` dual-licensed under MIT / Apache-2.0.
