# Balam Shell (`balam-shell`)

Native Windows 11 desktop shell written in pure Rust (`Win32`, `Direct2D WARP`, and `Windows.UI.Composition`).
Zero Electron, zero WebView, zero per-frame CPU loops, `~8–25 MB` working set, and `<0.1%` idle CPU.

Built on the 6-crate compositor architecture of [fursonek/smooth](https://github.com/fursonek/smooth) (GPL-3.0, with `motion`, `shapes`, and `compose` dual-licensed MIT/Apache-2.0).

---

## Quick Download, Install & Update (Windows 11 x64)

No Rust toolchain needed.

### Option A: One-Line Install or Clean Update (Recommended)

Run in PowerShell to install fresh or cleanly replace an older version (verifies SHA-256, keeps your `config.toml` and pins, deletes temporary files, and restarts Balam Shell automatically):

```powershell
irm https://raw.githubusercontent.com/BanBalam/balam-shell/main/install.ps1 | iex
```

### Option B: Manual Download from Releases

Download the latest prebuilt binary from [**GitHub Releases**](https://github.com/BanBalam/balam-shell/releases/latest):

1. Download `balam-shell.exe` (and optionally `SHA256SUMS.txt` to verify integrity):
   ```powershell
   Get-FileHash .\balam-shell.exe -Algorithm SHA256
   ```
2. **Try it safely first** alongside your normal Windows taskbar:
   ```powershell
   .\balam-shell.exe --try
   ```
3. **Install or cleanly overwrite an older copy** (`%LOCALAPPDATA%\Programs\BalamShell\balam-shell.exe`, Start Menu shortcut, and Windows Installed Apps entry):
   ```powershell
   .\balam-shell.exe --install
   ```
   Then open **Settings > General** (click the top notch and hit the gear icon) to toggle **Start with Windows** and **Replace the taskbar**.

### Updating Without Uninstalling

You never need to uninstall before updating:
- **Inside the app:** open **Settings > About > Look for a new one** (or enable **Look for new versions**), then click **Update now**. Balam Shell verifies the GitHub SHA-256 digest, swaps the binary with automatic 20-second crash rollback, deletes the old `.exe`, and keeps all your settings.
- **From PowerShell:** run `balam-shell.exe --update` (add `--force` to reinstall the same version) or re-run the `install.ps1` one-liner above.

### Useful CLI Flags & Recovery

| Command | Action |
|---|---|
| `balam-shell.exe --try` | Run safely without hiding the Windows taskbar |
| `balam-shell.exe --install` | Copy to `%LOCALAPPDATA%\Programs\BalamShell\` (cleanly replaces older copy) |
| `balam-shell.exe --update` | Self-update in place from GitHub Releases (`--force` to reinstall same version) |
| `balam-shell.exe --restore` | Immediately restore the native Windows taskbar if ever needed |
| `balam-shell.exe --uninstall` | Stop cleanly, restore taskbar, remove shortcut and registry entries |
| `balam-shell.exe --version` | Print installed version |

> **Crash safety:** a tiny guard process (`~0.2 MB` RAM) monitors `balam-shell.exe` and restores the Windows taskbar automatically if the shell ever exits unexpectedly.

---

## Quick Configuration

Every setting applies live from the draggable **Settings** window (click the Dynamic Island / Notch -> gear icon), or by editing `%LOCALAPPDATA%\BalamShell\config.toml`:

```toml
[general]
replace_taskbar = true     # Hide the native Windows taskbar while running
win_key = true             # Win key opens Balam Shell Start & Search
alt_tab = true             # Native compositor Alt+Tab window switcher
clips_key = true           # Win+V opens clipboard stash
updates = false            # Disabled by default; opt-in via Settings > About

[look]
theme = "auto"             # "auto" | "dark" | "light"
glass = "live"             # "live" | "wallpaper" | "solid"
finish = "prism"           # "prism" | "liquid" | "brutalist" | "classic"
tint = 0.24                # Glass opacity: 0.05 (crystal) .. 0.95 (solid)
accent = ""                # "" (wallpaper) | "windows" | "#rrggbb"

[bar]
layout = "hybrid"          # "hybrid" (top notch + bottom dock/tray) | "classic"
notch = true               # Attach the top pill flush to y=0 as a top notch
pill_in_bar = false        # true places the Dynamic Island next to the dock
pill_scale = 1.0           # Independent Dynamic Island size: 0.70 .. 1.30
classic_tray = true        # Classic Windows Liquid Glass tray
tray_style = "chevron"     # "chevron" (popup ^) | "inline" (icons on bar)
hide = "covered"           # "covered" | "never" | "always"
all_screens = true         # Independent per-monitor dock and fullscreen isolation
magnify = true             # Parabolic 1.48x dock icon zoom
```

---

## Features

- **Top Glass Notch & Dynamic Island (`Island::Pill`):**
  - Flush top-edge notch (`y = 0`) that hides behind open apps and slides down when your pointer touches the top center edge.
  - Opens on click into a horizontal tabbed drawer (**Music** with cover art, seek bar and inline volume, **Timer & Stopwatch**, **Clipboard Stash**, **To-do**, **Notifications** with pinned *Clear everything*, and 2-column **Calendar**), with a bottom `^` collapse chevron.
  - Independent size slider (`70%` to `130%`) and optional **Combine with taskbar** mode.
- **Four Native Glass Finishes (`look.finish`):**
  - `prism` (default): 5-stop diagonal dichroic spectral rim (`cyan`, `pearl`, `rose`, `gold`, `mint`) with top catch-light.
  - `liquid`: translucent monochrome glass with crisp specular top edge.
  - `brutalist`: 2px solid ink border, hard `(+4px, +4px)` offset shadow, and high-contrast accents.
  - `classic`: Smooth's original glass finish.
- **Hybrid Zoom Dock & Live Pin Sync:**
  - Compositor-driven parabolic magnification (`1.48x`), instant subsequent tooltips, live window previews you can drag between monitors, and event-driven sync when pinning/unpinning apps on Windows.
- **Classic Windows Liquid Glass Tray & Quick Settings:**
  - Captures background system tray icons in either `Popup (^)` or `Inline` style, live keyboard layout indicator (`GetKeyboardLayout`), clock right-click menu (Date/Time & Notifications), and direct in-place controls for **Bluetooth A2DP/HFP connect/disconnect**, **Ethernet + Wi-Fi**, **Sound mixer**, **Night Light**, **Display Project**, and **Accessibility**.
- **Per-Monitor Fullscreen & Game Isolation:**
  - Fullscreen games or videos hide the bar strictly on that monitor (zero edge wake, zero frame drops) while keeping the desktop bar active on your second monitor.
- **Draggable Settings Window & 15 Languages:**
  - Drag Settings by its header across monitors just like a native app window, localized across 16 locales (`en`, `es`, `de`, `fr`, `it`, `pt`, `pl`, `cs`, `hu`, `ru`, `tr`, `vi`, `ja`, `ko`, `zh-cn`, `zh-tw`).

---

## Build from Source (Windows 11 x64)

Prerequisites: **Rust (`>= 1.90`)** and **Visual Studio 2022 C++ Build Tools + Windows 11 SDK**.

```powershell
# Clone
git clone https://github.com/BanBalam/balam-shell.git
cd balam-shell

# Tests and strict lints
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
cargo build --release --locked -p smooth-shell

# Safe trial run
.\target\release\balam-shell.exe --try
```

### Offline PNG Previews (`--render`)

```powershell
.\target\release\balam-shell.exe --render bar preview-prism-dark.png
.\target\release\balam-shell.exe --render bar preview-brutalist.png light brutalist
.\target\release\balam-shell.exe --render pill-stopwatch preview-stopwatch.png
.\target\release\balam-shell.exe --render quick preview-quick.png
```

---

## Architecture & Security

| Crate | Role | License |
|---|---|---|
| `crates/motion` | Interruptible physics springs (zero dependencies) | MIT / Apache-2.0 |
| `crates/shapes` | Palettes, WCAG contrast, design tokens, wallpaper sampling | MIT / Apache-2.0 |
| `crates/compose` | `Windows.UI.Composition` glass, specular rim, Direct2D WARP layers | MIT / Apache-2.0 |
| `crates/core` | Pure Win32-free state, config, layout math, and parsers | GPL-3.0 |
| `crates/platform` | Win32 windows, hooks, Bluetooth/Wi-Fi, audio, media, tray, taskbar | GPL-3.0 |
| `crates/shell` | Event-driven `GetMessageW` loop, views, guard, offline renderer | GPL-3.0 |

- See [docs/DESIGN.md](docs/DESIGN.md) for architecture invariants and design tokens.
- See [SECURITY.md](SECURITY.md) for trust boundaries, binary hardening (`ASLR`, `High-Entropy VA`, `DEP/NX`, `CFG`), and vulnerability reporting.

## License & Attribution

Licensed under the **GNU General Public License v3.0** ([LICENSE](LICENSE)), with `crates/motion`, `crates/shapes`, and `crates/compose` dual-licensed under MIT / Apache-2.0.
Original shell architecture created by the [Smooth contributors](https://github.com/fursonek/smooth).
