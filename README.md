# Balam Shell (`balam-shell`)

Native Windows 11 desktop shell written in pure Rust (`Win32`, `Direct2D WARP`, and `Windows.UI.Composition`). No Electron, no WebView, zero per-frame CPU loops, and `<1%` idle CPU.

Built on the 6-crate compositor architecture of [fursonek/smooth](https://github.com/fursonek/smooth) (GPL-3.0, with `motion`, `shapes`, and `compose` dual-licensed MIT/Apache-2.0). Balam Shell adds four native glass finishes, a hybrid top/bottom layout, an expanded Dynamic Island with a stopwatch and live volume HUD, a classic Windows Liquid Glass tray, and stricter security defaults.

## Features

- **Four native glass finishes (`look.finish` in `config.toml` and Settings > Appearance):**
  - `prism` (default): 5-stop diagonal spectral dichroic rim (`cyan`, `pearl`, `rose`, `gold`, `mint`), luminous frosted body, top specular highlight, and spectral 5-bar audio waveform rendered natively in `Windows.UI.Composition`.
  - `brutalist`: 2px solid ink outline, hard `(+4px, +4px)` offset shadow, frosted cards, and Acid Lime + Cobalt accents.
  - `liquid`: monochrome specular top catch-light with soft translucent depth.
  - `classic`: Smooth's original glass surface.
- **Full opacity control (`look.tint`):** configurable from `5%` optical crystal (`0.05`) to `95%` near-solid (`0.95`), with live preview in Settings.
- **Wallpaper adaptation:** samples full, top, and bottom wallpaper zones once on wallpaper change and picks WCAG-safe dark or light text in `theme = "auto"`.
- **Hybrid and Classic layouts (`bar.layout`):**
  - `hybrid` (default): Dynamic Island at top center, Zoom Dock at bottom center, and Classic Windows System Tray at bottom right. Auto-hide (`hide = "covered"` by default) wakes from the bottom edge or top center without blocking window controls.
  - `classic`: single-edge bar on bottom or top.
- **Zoom Dock:** compositor-driven parabolic magnification (`1.48x`), upward icon lift, and instant subsequent tooltips with zero hover delay once a tooltip is open.
- **Dynamic Island (`Island::Pill`):**
  - Idle time, weather or date, and accent dot.
  - Media player with cover art, reactive waveform, and Prev / Play-Pause / Next controls.
  - Live volume HUD bar with percentage.
  - Countdown timer and ascending stopwatch with circular ring and Pause / Reset controls.
- **Classic Windows Tray (`Island::Status`):** hidden-icon chevron (`^`), event-driven keyboard layout indicator (`ESP / INTL` via `GetKeyboardLayout` on focus change), network/volume/battery glyphs, and 2-line clock and date opening Quick Settings.
- **Core Smooth features preserved:** `Alt+Tab` live window switcher (instant keyboard open/close), Start and Search, Home panel, clipboard history (`Win+V`) with screenshot flight, optional telemetry widgets, and crash-safe taskbar restoration (`guard.rs`, `--try`, `--restore`).
- **Security hardening:** MSVC Control Flow Guard (`-C control-flow-guard`), strict protocol allowlist for toast clicks (`https`, `http`, `ms-settings`, `ms-screenclip`, `t3code`), update checks disabled by default (`updates = false`), no `PATH`-resolved `gh` fallback, and sanitized self-uninstall.

## Build from Source (Windows 11 x64)

You need **Rust (`>= 1.90`)** and **Visual Studio 2022 C++ Build Tools + Windows 11 SDK**.

```powershell
# Fast development build
cargo build --profile fast

# Safe trial run alongside the normal Windows taskbar
.\target\fast\balam-shell.exe --try

# Tests and strict lints
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings

# Optimized release build
cargo build --release --locked
```

### Offline Previews (`--render`)

Render any view to PNG without touching your taskbar:

```powershell
.\target\release\balam-shell.exe --render bar preview-prism-dark.png
.\target\release\balam-shell.exe --render bar preview-prism-light.png light
.\target\release\balam-shell.exe --render bar preview-brutalist.png light brutalist
.\target\release\balam-shell.exe --render pill-stopwatch preview-stopwatch.png
.\target\release\balam-shell.exe --render pill-volume preview-volume.png
.\target\release\balam-shell.exe --render quick preview-quick.png
```

## Architecture

| Crate | Role | License |
|---|---|---|
| `crates/motion` | Interruptible physics springs (zero dependencies) | MIT / Apache-2.0 |
| `crates/shapes` | Palettes, WCAG contrast, design tokens, wallpaper sampling | MIT / Apache-2.0 |
| `crates/compose` | `Windows.UI.Composition` glass, specular rim, Direct2D WARP layers | MIT / Apache-2.0 |
| `crates/core` | Pure Win32-free state, config, layout math, and parsers | GPL-3.0 |
| `crates/platform` | Win32 windows, hooks, keyboard layout, audio, media, tray, taskbar | GPL-3.0 |
| `crates/shell` | Event-driven `GetMessageW` loop, views, guard, offline renderer | GPL-3.0 |

See [docs/DESIGN.md](docs/DESIGN.md) for architecture rules and design tokens.

## License & Attribution

Licensed under the **GNU General Public License v3.0** ([LICENSE](LICENSE)), with `crates/motion`, `crates/shapes`, and `crates/compose` dual-licensed under MIT / Apache-2.0.
Original shell architecture created by the [Smooth contributors](https://github.com/fursonek/smooth).
