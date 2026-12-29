//! The desktop picture: which it is, what it looks like, and changing it.
use crate::image::{self, Pixels};
use crate::util::take;
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The picture shown at a point of the desktop, or a plain colour if there is none.
pub enum Picture {
    File(String),
    Colour(u8, u8, u8),
}
/// Reads the current desktop wallpaper or solid background colour.
/// Works identically both with `explorer.exe` running (`IDesktopWallpaper` COM) and in
/// Explorer-free True Shell Mode (reading `HKCU\Control Panel\Desktop\WallPaper`,
/// `TranscodedWallpaper`, and `HKCU\Control Panel\Colors\Background` directly).
pub fn current(x: i32, y: i32) -> Picture {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    let mut path = String::new();
    let mut com_color: Option<(u8, u8, u8)> = None;

    // 1. Optional COM query ONLY when Explorer is running (gives exact per-monitor slideshow paths).
    //    In True Shell Mode without explorer.exe, CoCreateInstance(&DesktopWallpaper) stalls trying
    //    to activate Explorer's out-of-process COM server, so go straight to the Registry.
    if !crate::taskbar::explorer_bars().is_empty() {
        if let Ok(d) = desktop() {
            unsafe {
                if let Ok(count) = d.GetMonitorDevicePathCount() {
                    for i in 0..count {
                        let Ok(m) = d.GetMonitorDevicePathAt(i) else { continue };
                        let r: RECT = d.GetMonitorRECT(PCWSTR(m.0)).unwrap_or_default();
                        let here = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                        let p = if here { d.GetWallpaper(PCWSTR(m.0)).map(take).unwrap_or_default() } else { String::new() };
                        CoTaskMemFree(Some(m.0 as _));
                        if here {
                            path = p;
                            break;
                        }
                    }
                }
                if path.is_empty() {
                    path = d.GetWallpaper(PCWSTR::null()).map(take).unwrap_or_default();
                }
                if let Ok(c) = d.GetBackgroundColor() {
                    com_color = Some((c.0 as u8, (c.0 >> 8) as u8, (c.0 >> 16) as u8));
                }
            }
        }
    }

    // 2. Direct registry fallback (always works in True Shell Mode without explorer.exe).
    if path.is_empty() || !std::path::Path::new(&path).is_file() {
        if let Some(reg_path) = crate::util::reg_text(HKEY_CURRENT_USER, r"Control Panel\Desktop", "WallPaper") {
            let trimmed = reg_path.trim();
            if !trimmed.is_empty() && std::path::Path::new(trimmed).is_file() {
                path = trimmed.to_string();
            }
        }
    }
    if !path.is_empty() && std::path::Path::new(&path).is_file() {
        return Picture::File(path);
    }

    // 3. Live wallpapers, Slideshow, and Windows Spotlight keep a rendered copy in Themes\TranscodedWallpaper.
    if let Some(a) = std::env::var_os("APPDATA") {
        let themes = std::path::Path::new(&a).join(r"Microsoft\Windows\Themes");
        let transcoded = themes.join("TranscodedWallpaper");
        if transcoded.is_file() {
            return Picture::File(transcoded.to_string_lossy().into_owned());
        }
        let cached = themes.join("CachedFiles");
        if let Ok(rd) = std::fs::read_dir(cached) {
            if let Some(first) = rd.flatten().map(|e| e.path()).find(|p| p.is_file()) {
                return Picture::File(first.to_string_lossy().into_owned());
            }
        }
    }

    // 4. Solid background colour from COM or HKCU\Control Panel\Colors\Background ("R G B").
    if let Some((r, g, b)) = com_color {
        return Picture::Colour(r, g, b);
    }
    if let Some(bg) = crate::util::reg_text(HKEY_CURRENT_USER, r"Control Panel\Colors", "Background") {
        let mut it = bg.split_whitespace().filter_map(|s| s.parse::<u8>().ok());
        if let (Some(r), Some(g), Some(b)) = (it.next(), it.next(), it.next()) {
            return Picture::Colour(r, g, b);
        }
    }
    Picture::Colour(20, 22, 30)
}

/// Reads Windows' configured wallpaper fit mode (`Fill` / `Fit` / `Center`) from the Registry.
pub fn system_fit() -> smooth_core::desktop::WallpaperFit {
    use smooth_core::desktop::WallpaperFit;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    match crate::util::reg_text(HKEY_CURRENT_USER, r"Control Panel\Desktop", "WallpaperStyle").as_deref().map(str::trim) {
        Some("6") => WallpaperFit::Fit,
        Some("0") => WallpaperFit::Center,
        _ => WallpaperFit::Fill,
    }
}

/// The desktop at `w`×`h`, cropped the way Windows fills the screen.
pub fn pixels(p: &Picture, w: u32, h: u32) -> Pixels {
    let plain = |r: u8, g: u8, b: u8| Pixels { w, h, bgra: [b, g, r, 255].repeat((w * h) as usize) };
    match p {
        Picture::Colour(r, g, b) => plain(*r, *g, *b),
        Picture::File(f) => match image::load(f, if w.max(h) >= 720 { w.max(h) } else { w.max(h) * 2 }) {
            Ok(i) => crop(&i, w, h),
            Err(_) => plain(20, 22, 30),
        },
    }
}
fn crop(i: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (w as f32 / i.w as f32).max(h as f32 / i.h as f32);
    let (sw, sh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
    let (x, y) = ((i.w - sw.min(i.w)) / 2, (i.h - sh.min(i.h)) / 2);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for r in 0..h {
        let sy = (y + (r as f32 / k) as u32).min(i.h - 1);
        for c in 0..w {
            let sx = (x + (c as f32 / k) as u32).min(i.w - 1);
            let at = ((sy * i.w + sx) * 4) as usize;
            out.extend_from_slice(&i.bgra[at..at + 4]);
        }
    }
    Pixels { w, h, bgra: out }
}

pub fn set(path: &str) -> bool {
    unsafe { desktop().and_then(|d| d.SetWallpaper(PCWSTR::null(), &HSTRING::from(path))).is_ok() }
}

/// Pictures to choose from: next to the current one, in Pictures\Wallpapers, and the ones that come with Windows.
pub fn choices(max: usize) -> Vec<String> {
    let mut dirs = vec![];
    if let Picture::File(f) = current(0, 0) {
        dirs.extend(std::path::Path::new(&f).parent().filter(|p| !p.ends_with("Themes")).map(|p| p.to_path_buf()));
    }
    if let Some(pics) = crate::util::pictures_dir() {
        dirs.push(pics.join("Wallpapers"));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        let web = std::path::Path::new(&w).join(r"Web\Wallpaper");
        dirs.extend(std::fs::read_dir(web).into_iter().flatten().flatten().map(|d| d.path()));
    }
    let mut out: Vec<String> = vec![];
    for d in dirs {
        let mut v: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| ["jpg", "jpeg", "png", "bmp", "webp", "jxl"].contains(&e.to_string_lossy().to_lowercase().as_str())))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        v.sort();
        for p in v {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.truncate(max);
    out
}
