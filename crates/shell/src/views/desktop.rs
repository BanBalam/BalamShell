//! Pure Direct2D renderer for the Balam Desktop canvas (wallpaper + magnetic icon grid + lasso + inline rename).
use crate::state::State;
use crate::ui::g;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::desktop::{cell_rect, grid_bounds, place_entries, DesktopEntry, DesktopLayout, EntryKind, GridPos, WallpaperFit};
use smooth_core::edit::TextBox;
use smooth_core::{rect, tokens, Rect};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Interactive visual state rendered on a desktop surface.
pub struct PaintArgs<'a> {
    pub wallpaper: Option<&'a Rc<Bitmap>>,
    pub area: Rect,
    pub layout: &'a DesktopLayout,
    pub monitor_key: &'a str,
    pub entries: &'a [DesktopEntry],
    pub selected: &'a HashSet<String>,
    pub hovered: Option<usize>,
    pub lasso: Option<Rect>,
    pub drag_target: Option<GridPos>,
    pub renaming: Option<(&'a str, &'a TextBox)>,
}

/// Safe desktop icon inset clearing the top notch and bottom dock cleanly.
pub fn icon_area(w: f32, h: f32) -> Rect {
    rect(16.0, 48.0, (w - 32.0).max(96.0), (h - 118.0).max(100.0))
}

pub fn entry_icon_key(entry: &DesktopEntry) -> Option<String> {
    match entry.kind {
        EntryKind::RecycleBin { full: true } => return Some(crate::icons::RECYCLE_FULL.into()),
        EntryKind::RecycleBin { full: false } => return Some(crate::icons::RECYCLE_EMPTY.into()),
        _ => {}
    }
    if entry.path.is_empty() {
        return None;
    }
    if entry.cloud_only {
        Some(format!("{}{}", crate::icons::CLOUD, entry.path))
    } else {
        Some(entry.path.clone())
    }
}

pub fn draw_wallpaper_only(p: &mut Painter, pal: &Palette, bmp: Option<&Rc<Bitmap>>, fit: WallpaperFit) {
    draw_wallpaper(p, pal, bmp, fit, p.area());
}

/// Computes the tight DIP bounding box needed to paint desktop icons (plus optional drag/lasso),
/// avoiding a full-screen WARP surface for the icon overlay.
pub fn icon_layer_bounds(args: &PaintArgs<'_>, full: Rect) -> Option<Rect> {
    if !args.layout.show_icons {
        return None;
    }
    let (cols, rows) = grid_bounds(args.area, args.layout.icon_size);
    let saved: Option<&HashMap<String, GridPos>> = args.layout.monitors.get(args.monitor_key);
    let placed = place_entries(args.entries, saved, cols, rows);
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    let mut include = |r: Rect| {
        min_x = min_x.min(r.x);
        min_y = min_y.min(r.y);
        max_x = max_x.max(r.right());
        max_y = max_y.max(r.bottom());
    };
    for (_, pos) in placed {
        include(cell_rect(args.area, args.layout.icon_size, pos));
    }
    if let Some(target) = args.drag_target {
        include(cell_rect(args.area, args.layout.icon_size, target));
    }
    if let Some(lasso) = args.lasso {
        include(lasso.inset(-4.0, -4.0));
    }
    if min_x >= max_x || min_y >= max_y {
        return None;
    }
    let x = min_x.floor().clamp(0.0, full.w);
    let y = min_y.floor().clamp(0.0, full.h);
    let r = max_x.ceil().clamp(x + 1.0, full.w);
    let b = max_y.ceil().clamp(y + 1.0, full.h);
    Some(rect(x, y, r - x, b - y))
}

pub fn draw_icons_only(p: &mut Painter, st: &State, args: &PaintArgs<'_>, origin: (f32, f32)) {
    let pal = &st.pal;
    if !args.layout.show_icons {
        return;
    }
    let area = args.area.offset(-origin.0, -origin.1);
    let (cols, rows) = grid_bounds(args.area, args.layout.icon_size);
    let saved: Option<&HashMap<String, GridPos>> = args.layout.monitors.get(args.monitor_key);
    let placed = place_entries(args.entries, saved, cols, rows);

    if let Some(target) = args.drag_target {
        let cell = cell_rect(area, args.layout.icon_size, target).inset(4.0, 4.0);
        p.fill(cell, tokens::RADIUS_MD, pal.accent.alpha(0.22));
        p.stroke(cell, tokens::RADIUS_MD, 1.5, pal.accent.alpha(0.75));
    }

    let icon_px = args.layout.icon_size.icon_px();
    for (idx, pos) in placed {
        let entry = &args.entries[idx];
        let cell = cell_rect(area, args.layout.icon_size, pos).inset(3.0, 3.0);
        let is_selected = args.selected.contains(&entry.id);
        let is_hovered = args.hovered == Some(idx);

        if is_selected {
            p.fill(cell, tokens::RADIUS_MD, pal.accent.alpha(if pal.dark { 0.30 } else { 0.24 }));
            p.stroke(cell, tokens::RADIUS_MD, 1.2, pal.accent.alpha(0.85));
        } else if is_hovered {
            p.fill(cell, tokens::RADIUS_MD, Color::WHITE.alpha(if pal.dark { 0.12 } else { 0.28 }));
            p.stroke(cell, tokens::RADIUS_MD, 1.0, Color::WHITE.alpha(0.22));
        }

        let icon_r = rect(cell.cx() - icon_px * 0.5, cell.y + 8.0, icon_px, icon_px);
        draw_entry_icon(p, st, pal, entry, icon_r);

        if entry.cloud_only {
            let b = rect(icon_r.right() - 15.0, icon_r.bottom() - 15.0, 16.0, 16.0);
            p.fill(b, 8.0, rgb(0x1e293b).alpha(0.92));
            p.stroke(b, 8.0, 1.0, rgb(0x7dd3fc));
            p.text("☁", b, TextStyle { size: 9.5, weight: 600, color: rgb(0x7dd3fc), align: Align::Center, wrap: false });
        }

        let label_r = rect(cell.x + 4.0, icon_r.bottom() + 4.0, cell.w - 8.0, (cell.bottom() - icon_r.bottom() - 6.0).max(20.0));
        if let Some((ren_id, tb)) = args.renaming {
            if ren_id == entry.id {
                let edit_r = rect(cell.x + 2.0, label_r.y, cell.w - 4.0, 24.0);
                p.fill(edit_r, 6.0, if pal.dark { rgb(0x111522).alpha(0.95) } else { Color::WHITE.alpha(0.96) });
                p.stroke(edit_r, 6.0, 1.5, pal.accent);
                let style = TextStyle { size: 11.5, weight: 500, color: pal.text, align: Align::Center, wrap: false };
                p.text(&tb.text, edit_r.inset(4.0, 0.0), style);
                continue;
            }
        }
        // Classic Windows Desktop typography: crisp white Segoe UI with multi-pass dark drop shadow
        // so icon labels remain effortlessly readable over both bright skies and dark wallpapers.
        let halo_near = TextStyle { size: 12.0, weight: 400, color: Color::BLACK.alpha(0.62), align: Align::Center, wrap: true };
        let halo_drop = TextStyle { size: 12.0, weight: 400, color: Color::BLACK.alpha(0.78), align: Align::Center, wrap: true };
        let label_style = TextStyle { size: 12.0, weight: 400, color: Color::WHITE, align: Align::Center, wrap: true };
        for (dx, dy) in [(-0.9, 0.0), (0.9, 0.0), (0.0, -0.8), (0.0, 0.9)] {
            p.text(&entry.name, label_r.offset(dx, dy), halo_near);
        }
        p.text(&entry.name, label_r.offset(0.0, 1.5), halo_drop);
        p.text(&entry.name, label_r.offset(0.8, 1.5), halo_near);
        p.text(&entry.name, label_r, label_style);
    }

    if let Some(lasso) = args.lasso {
        let l = lasso.offset(-origin.0, -origin.1);
        if l.w > 2.0 && l.h > 2.0 {
            p.fill(l, 4.0, pal.accent.alpha(0.20));
            p.stroke(l, 4.0, 1.25, pal.accent.alpha(0.85));
        }
    }
}

pub fn draw(p: &mut Painter, st: &State, args: &PaintArgs<'_>) {
    draw_wallpaper_only(p, &st.pal, args.wallpaper, args.layout.wallpaper_fit);
    draw_icons_only(p, st, args, (0.0, 0.0));
}

fn draw_wallpaper(p: &mut Painter, pal: &Palette, bmp: Option<&Rc<Bitmap>>, fit: WallpaperFit, area: Rect) {
    if let Some(b) = bmp {
        let (bw, bh) = (b.w.max(1) as f32, b.h.max(1) as f32);
        let dst = match fit {
            WallpaperFit::Fill => {
                let k = (area.w / bw).max(area.h / bh);
                let (dw, dh) = (bw * k, bh * k);
                rect(area.cx() - dw * 0.5, area.cy() - dh * 0.5, dw, dh)
            }
            WallpaperFit::Fit => {
                p.fill(area, 0.0, if pal.dark { rgb(0x0c101a) } else { rgb(0xdce3ee) });
                let k = (area.w / bw).min(area.h / bh);
                let (dw, dh) = (bw * k, bh * k);
                rect(area.cx() - dw * 0.5, area.cy() - dh * 0.5, dw, dh)
            }
            WallpaperFit::Center => {
                p.fill(area, 0.0, if pal.dark { rgb(0x0c101a) } else { rgb(0xdce3ee) });
                rect(area.cx() - bw * 0.5, area.cy() - bh * 0.5, bw, bh)
            }
        };
        p.image(b, dst, 0.0, 1.0);
    } else if pal.dark {
        p.fill_gradient(area, 0.0, &[(0.0, rgb(0x0f1d3d)), (0.52, rgb(0x1f3e6e)), (1.0, rgb(0x3a2054))], true);
    } else {
        p.fill_gradient(area, 0.0, &[(0.0, rgb(0xc8d9f0)), (0.55, rgb(0xe2ebf7)), (1.0, rgb(0xd8d1ee))], true);
    }
}

fn draw_entry_icon(p: &mut Painter, st: &State, pal: &Palette, entry: &DesktopEntry, r: Rect) {
    if let Some(key) = entry_icon_key(entry) {
        if let Some(bmp) = st.icon(&key) {
            p.image(&bmp, r, 6.0, 1.0);
            return;
        }
    }
    // Crisp contrast-adaptive vector fallback for Recycle Bin (empty/full), Folders, Shortcuts, and unloaded files.
    let (bg, fg, border, glyph) = if pal.dark {
        match entry.kind {
            EntryKind::RecycleBin { full: true } => (pal.accent.alpha(0.28), rgb(0xe0eaff), Color::WHITE.alpha(0.25), g::DELETE),
            EntryKind::RecycleBin { full: false } => (Color::WHITE.alpha(0.16), Color::WHITE.alpha(0.92), Color::WHITE.alpha(0.25), g::DELETE),
            EntryKind::Folder => (rgb(0xf59e0b).alpha(0.28), rgb(0xfcd34d), Color::WHITE.alpha(0.25), g::FOLDER),
            EntryKind::Shortcut => (pal.accent.alpha(0.26), rgb(0x93c5fd), Color::WHITE.alpha(0.25), g::LINK),
            EntryKind::File => (Color::WHITE.alpha(0.18), Color::WHITE, Color::WHITE.alpha(0.25), g::FILE),
        }
    } else {
        match entry.kind {
            EntryKind::RecycleBin { full: true } => (pal.accent.alpha(0.20), pal.accent, pal.line, g::DELETE),
            EntryKind::RecycleBin { full: false } => (Color::WHITE.alpha(0.72), pal.text, pal.line, g::DELETE),
            EntryKind::Folder => (rgb(0xf59e0b).alpha(0.22), rgb(0xb45309), rgb(0xd97706).alpha(0.45), g::FOLDER),
            EntryKind::Shortcut => (pal.accent.alpha(0.18), pal.accent, pal.line, g::LINK),
            EntryKind::File => (Color::WHITE.alpha(0.76), pal.text, pal.line, g::FILE),
        }
    };
    p.fill(r, 11.0, bg);
    p.stroke(r, 11.0, 1.0, border);
    p.icon(glyph, r, r.h * 0.52, fg);
}
