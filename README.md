# Balam Shell (`balam-shell`)

> **Liquid Glass native shell for Windows 11** — written in pure Rust (`Win32` + `Direct2D WARP` + `Windows.UI.Composition`), zero Electron, zero WebView, ~25–40 MB RAM, and `<1%` idle CPU.

Built on the 6-crate native compositor architecture pioneered by [fursonek/smooth](https://github.com/fursonek/smooth) (GPL-3.0, with `motion`, `shapes`, and `compose` dual-licensed MIT/Apache-2.0), redesigned with an **iOS Liquid Glass aesthetic**, **Hybrid Top/Bottom layout**, **Dynamic Island with Stopwatch & Live Volume HUD**, **Classic Windows Liquid Glass System Tray**, and **security hardening by default**.

---

## Key Features

- **4 Native Glass Finishes (`look.finish` in `config.toml` & Settings → Appearance):**
  - **`prism` (default — 04 Iridescent Dichroic Prism Glass):** 5-stop diagonal spectral dichroic rim (`cyan → pearl → rose → gold → mint`), luminous crystalline tint (`0.15..=0.95`), top specular catch-light, and iridescent 5-bar audio waveform — all driven natively in `Windows.UI.Composition` with 0% extra CPU.
  - **`brutalist` (15 Neo-Brutalist Glass & Ink):** crisp `2px` solid ink outlines, hard `(+4px, +4px)` offset block shadows, translucent frosted cards, and **Acid Lime + Electric Cobalt** highlights for timers, volume HUD, and dock tooltips.
  - **`liquid` (iOS Liquid Glass):** clean monochrome specular catch-light & soft depth.
  - **`classic`:** Smooth's original glass finish.
  - **Smart Wallpaper Adaptation:** samples full + top/bottom wallpaper zones **only when the wallpaper changes**, automatically tuning glass ink & contrast (WCAG-safe dark/light switching in `theme = "auto"`).
- **Hybrid & Classic Layouts (`crates/shell/src/layout.rs`, `config.toml`):**
  - **`layout = "hybrid"` (default):** Dynamic Island centered at the top edge, Zoom Dock centered at the bottom edge, and Classic Windows System Tray at the bottom right.
  - **`layout = "classic"`:** Full single-edge bar compatibility (bottom or top).
- **Zoom Dock (`crates/compose/src/parts.rs`, `crates/shell/src/surface.rs`):**
  - Smooth compositor-driven parabolic magnification (`1.48x`) with organic upward lift above the dock rim and floating Liquid Glass tooltips.
- **Dynamic Island (`Island::Pill`):**
  - **Idle:** compact time, subtle divider, weather icon/temp (or date), and accent indicator.
  - **Media:** album art, title/artist, live audio waveform, and inline Prev / Play-Pause / Next controls.
  - **Live Volume HUD:** luminous liquid slider bar with knob and tabular percentage that auto-collapses smoothly.
  - **Timer & Stopwatch:** countdown timer + ascending stopwatch (`00:18:42`) with circular progress ring and inline Pause/Reset controls.
- **Classic Windows Liquid Glass Tray (`Island::Status`):**
  - `^` chevron for hidden background icons, **event-driven keyboard layout indicator** (`ESP / INTL`, `ENG / US`, via `GetKeyboardLayout` on focus change — zero polling), network & volume indicators, and 2-line clock + date opening the Liquid Glass Quick Settings / Control Center.
- **Preserves Smooth's Core Strengths:**
  - Safe taskbar restoration (`guard.rs`, `--try`, `--restore`), live `Alt+Tab` switcher, Start/Search, Home panel, clipboard history (`Win+V`) with screenshot flight, and all optional system widgets.
- **Security Hardening:**
  - MSVC Control Flow Guard (`-C control-flow-guard`) enabled in `.cargo/config.toml`.
  - Strict protocol allowlist (`https`, `http`, `ms-settings`, `ms-screenclip`, `t3code`) for toast notification clicks.
  - No unsolicited update checks on startup (`updates = false` by default) and no `PATH`-resolved `gh` fallback.
  - Hardened self-uninstall path sanitization.

---

## Building from Source (Windows 11 x64)

Prerequisites: **Rust (`>= 1.90`)** and **Visual Studio 2022 C++ Build Tools + Windows 11 SDK**.

```powershell
# Fast development build (seconds)
cargo build --profile fast

# Run safely alongside the normal Windows taskbar (changes nothing)
.\target\fast\balam-shell.exe --try

# Run unit tests & strict lints
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings

# Optimized release build
cargo build --release --locked
```

### Offline Visual Previews (`--render`)

Render any view directly to PNG without touching your taskbar:

```powershell
.\target\fast\balam-shell.exe --render bar preview-hybrid-dark.png
.\target\fast\balam-shell.exe --render bar preview-hybrid-light.png light
.\target\fast\balam-shell.exe --render pill-stopwatch preview-stopwatch.png
.\target\fast\balam-shell.exe --render pill-volume preview-volume.png
.\target\fast\balam-shell.exe --render quick preview-quick.png
```

---

## Architecture

| Crate | Role | License |
|---|---|---|
| `crates/motion` | Interruptible physics springs (zero dependencies) | MIT / Apache-2.0 |
| `crates/shapes` | Liquid Glass palettes, WCAG contrast, wallpaper zone sampling | MIT / Apache-2.0 |
| `crates/compose` | `Windows.UI.Composition` glass, specular rim, Direct2D WARP layers | MIT / Apache-2.0 |
| `crates/core` | Pure Win32-free state/config/parsers (fully unit-tested) | GPL-3.0 |
| `crates/platform` | Win32 windows, hooks, keyboard layout, audio, media, tray, taskbar | GPL-3.0 |
| `crates/shell` | Event-driven `GetMessageW` loop, views, guard, offline renderer | GPL-3.0 |

See [docs/DESIGN.md](docs/DESIGN.md) for the low-level design rules.

## License & Attribution

Licensed under the **GNU General Public License v3.0** ([LICENSE](LICENSE)), with `crates/motion`, `crates/shapes`, and `crates/compose` dual-licensed under MIT / Apache-2.0.
Architecture and base shell foundation originally created by the [Smooth contributors](https://github.com/fursonek/smooth).
