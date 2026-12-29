//! Balam Desktop manager: one bottom-anchored Direct2D/Composition canvas per monitor,
//! handling wallpaper updates, icon grid dragging, lasso multi-select, double-click open,
//! inline `F2` rename, `Delete` to Recycle Bin, and Iris Reveal context menus.
use crate::state::{Menu, State, What};
use crate::views::desktop::{self as view, icon_area, PaintArgs};
use crate::win;
use smooth_compose::{Bitmap, Gfx, Layer};
use smooth_core::desktop::{grid_bounds, hit_test, lasso_select, normalize_rect, place_entries, snap_to_grid, sort_to_grid, DesktopEntry, DesktopLayout, EntryKind, GridPos, IconSize, SortBy};
use smooth_core::edit::{Move, TextBox};
use smooth_core::Rect;
use smooth_platform as os;
use smooth_platform::util::{hwnd, Monitor};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_A, VK_BACK, VK_C, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F2, VK_F4, VK_F5, VK_HOME, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP, VK_V, VK_X,
};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::SpriteVisual;

pub struct DesktopSurface {
    pub hwnd: isize,
    pub m: Monitor,
    pub scale: f32,
    pub monitor_key: String,
    _target: DesktopWindowTarget,
    _root: SpriteVisual,
    /// Wallpaper surface painted once per wallpaper change; CPU pixel buffer is dropped right after upload.
    wall_layer: Layer,
    /// Tightly-bounded transparent icon overlay sized strictly to visible icons + active lasso/drag.
    icon_layer: Layer,
    pub wall_painted: bool,
    /// True only once the real wallpaper image (or solid color) has been uploaded, not the boot fallback gradient.
    pub real_wall_painted: bool,
}

impl DesktopSurface {
    pub fn new(gfx: &Rc<Gfx>, m: &Monitor) -> windows::core::Result<Self> {
        let h = win::desktop_window(m.x, m.y, m.w, m.h)?;
        let scale = m.scale.max(1.0);
        let interop: ICompositorDesktopInterop = gfx.compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd(h), false)? };
        let root = gfx.compositor.CreateSpriteVisual()?;
        root.SetSize(windows_numerics::Vector2::new(m.w as f32, m.h as f32))?;
        target.SetRoot(&root)?;
        let wall_layer = gfx.layer()?;
        let icon_layer = gfx.layer()?;
        root.Children()?.InsertAtTop(&wall_layer.visual)?;
        root.Children()?.InsertAtTop(&icon_layer.visual)?;
        let monitor_key = DesktopLayout::monitor_key(m.x, m.y, m.w, m.h);
        Ok(Self { hwnd: h, m: m.clone(), scale, monitor_key, _target: target, _root: root, wall_layer, icon_layer, wall_painted: false, real_wall_painted: false })
    }

    /// Uploads the wallpaper once to the compositor surface and immediately releases CPU `Vec<u8>`.
    pub fn upload_wallpaper(&mut self, st: &State, fit: smooth_core::desktop::WallpaperFit, bmp: Option<Rc<Bitmap>>) -> windows::core::Result<()> {
        let (w, h) = self.dip_size();
        let is_real = bmp.is_some();
        // Paint wallpaper at scale 1.0 (logical DIPs) and let DWM/Compositor stretch cleanly to physical pixels.
        self.wall_layer.paint(w, h, 1.0, |p| view::draw_wallpaper_only(p, &st.pal, bmp.as_ref(), fit))?;
        self.wall_layer.visual.SetSize(windows_numerics::Vector2::new(self.m.w as f32, self.m.h as f32))?;
        self.wall_layer.visual.SetScale(windows_numerics::Vector3::new(self.scale, self.scale, 1.0))?;
        self.wall_painted = true;
        if is_real {
            self.real_wall_painted = true;
        }
        drop(bmp);
        Ok(())
    }

    pub fn dip_size(&self) -> (f32, f32) {
        (self.m.w as f32 / self.scale, self.m.h as f32 / self.scale)
    }

    pub fn to_dip(&self, sx: i32, sy: i32) -> (f32, f32) {
        ((sx - self.m.x) as f32 / self.scale, (sy - self.m.y) as f32 / self.scale)
    }

    pub fn paint(&mut self, st: &State, mgr: &DesktopManager) -> windows::core::Result<()> {
        let (w, h) = self.dip_size();
        if !self.wall_painted {
            let _ = self.upload_wallpaper(st, mgr.layout.wallpaper_fit, None);
        }
        let area = icon_area(w, h);
        let lasso = mgr.lasso.filter(|(win_h, ..)| *win_h == self.hwnd).map(|(_, x0, y0, x1, y1)| normalize_rect(x0, y0, x1, y1));
        let drag_target = mgr.drag.as_ref().filter(|d| d.win == self.hwnd && d.active).map(|d| d.target);
        let hovered = mgr.hovered.filter(|(h, _)| *h == self.hwnd).map(|(_, i)| i);
        let renaming = mgr.renaming.as_ref().map(|(id, tb)| (id.as_str(), tb));
        let args = PaintArgs { wallpaper: None, area, layout: &mgr.layout, monitor_key: &self.monitor_key, entries: &mgr.entries, selected: &mgr.selected, hovered, lasso, drag_target, renaming };
        if let Some(bounds) = view::icon_layer_bounds(&args, smooth_core::rect(0.0, 0.0, w, h)) {
            self.icon_layer.visual.SetIsVisible(true)?;
            self.icon_layer.visual.SetOffset(windows_numerics::Vector3::new((bounds.x * self.scale).round(), (bounds.y * self.scale).round(), 0.0))?;
            self.icon_layer.paint(bounds.w, bounds.h, self.scale, |p| view::draw_icons_only(p, st, &args, (bounds.x, bounds.y)))?;
        } else {
            self.icon_layer.visual.SetIsVisible(false)?;
        }
        Ok(())
    }
}

impl Drop for DesktopSurface {
    fn drop(&mut self) {
        win::destroy(self.hwnd);
    }
}

#[derive(Clone)]
pub struct DragState {
    pub win: isize,
    pub entry_idx: usize,
    pub start_x: f32,
    pub start_y: f32,
    pub active: bool,
    pub target: GridPos,
}

/// Outcome returned by desktop input handlers so `App` can open menus, run files, or repaint.
pub enum DesktopOutcome {
    None,
    Repaint,
    OpenMenu(What, isize, f32, f32),
    OpenPath(String),
    OpenRecycleBin,
    DeletePaths(Vec<String>),
    DeletePermanent(Vec<String>),
    CopyPaths(Vec<String>),
    CutPaths(Vec<String>),
    PasteFiles,
    RefreshEntries,
    Properties(String),
    ShutdownDialog,
}

#[derive(Default)]
pub struct DesktopManager {
    pub surfaces: Vec<DesktopSurface>,
    pub entries: Vec<DesktopEntry>,
    pub layout: DesktopLayout,
    pub selected: HashSet<String>,
    pub hovered: Option<(isize, usize)>,
    pub lasso: Option<(isize, f32, f32, f32, f32)>,
    pub drag: Option<DragState>,
    pub renaming: Option<(String, TextBox)>,
    last_click: Option<(String, Instant)>,
    pub dirty: bool,
}

impl DesktopManager {
    pub fn load_initial(&mut self) {
        let has_saved = os::desktop_fs::layout_path().is_file();
        self.layout = os::desktop_fs::load_layout();
        if !has_saved {
            self.layout.wallpaper_fit = os::wallpaper::system_fit();
        }
        self.entries = os::desktop_fs::scan_desktop();
        self.dirty = true;
    }

    pub fn rebuild(&mut self, gfx: &Rc<Gfx>, monitors: &[Monitor]) {
        self.surfaces.clear();
        for m in monitors {
            if let Ok(s) = DesktopSurface::new(gfx, m) {
                self.surfaces.push(s);
            }
        }
        self.dirty = true;
    }

    pub fn owns(&self, h: isize) -> bool {
        self.surfaces.iter().any(|s| s.hwnd == h)
    }

    pub fn surface_index(&self, h: isize) -> Option<usize> {
        self.surfaces.iter().position(|s| s.hwnd == h)
    }

    pub fn set_entries(&mut self, entries: Vec<DesktopEntry>) {
        let valid: HashSet<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        self.selected.retain(|id| valid.contains(id.as_str()));
        if self.renaming.as_ref().is_some_and(|(id, _)| !valid.contains(id.as_str())) {
            self.renaming = None;
        }
        self.entries = entries;
        self.dirty = true;
    }

    pub fn upload_wallpapers(&mut self, st: &State, walls: Vec<(isize, Rc<Bitmap>)>) {
        let fit = self.layout.wallpaper_fit;
        for (mon_id, bmp) in walls {
            if let Some(s) = self.surfaces.iter_mut().find(|s| s.m.id == mon_id) {
                let _ = s.upload_wallpaper(st, fit, Some(bmp));
            }
        }
        // CPU pixel buffers are now dropped; trigger icon repaint only if needed.
        self.dirty = true;
    }

    pub fn toggle_show_icons(&mut self) {
        self.layout.show_icons = !self.layout.show_icons;
        os::desktop_fs::save_layout(&self.layout);
        self.dirty = true;
    }

    pub fn set_icon_size(&mut self, size: IconSize) {
        self.layout.icon_size = size;
        os::desktop_fs::save_layout(&self.layout);
        self.dirty = true;
    }

    pub fn sort(&mut self, by: SortBy) {
        let (cols, rows, key) = self
            .surfaces
            .first()
            .map(|s| {
                let (w, h) = s.dip_size();
                let (c, r) = grid_bounds(icon_area(w, h), self.layout.icon_size);
                (c, r, s.monitor_key.clone())
            })
            .unwrap_or_else(|| (16, 8, DesktopLayout::monitor_key(0, 0, 1920, 1080)));
        let map = sort_to_grid(&self.entries, by, cols, rows);
        self.layout.monitors.insert(key, map);
        os::desktop_fs::save_layout(&self.layout);
        self.dirty = true;
    }

    pub fn begin_rename_path(&mut self, path: &str) {
        let id = path.to_ascii_lowercase();
        if let Some(entry) = self.entries.iter().find(|e| e.id == id && !e.path.is_empty()) {
            self.selected.clear();
            self.selected.insert(entry.id.clone());
            self.renaming = Some((entry.id.clone(), TextBox::new(&entry.name)));
            if let Some(s) = self.surfaces.first() {
                win::focus(s.hwnd);
            }
            self.dirty = true;
        }
    }

    pub fn commit_rename(&mut self) -> bool {
        let Some((id, tb)) = self.renaming.take() else { return false };
        let new_name = tb.text.trim().to_string();
        let Some(entry) = self.entries.iter().find(|e| e.id == id) else {
            self.dirty = true;
            return false;
        };
        if new_name.is_empty() || new_name == entry.name {
            self.dirty = true;
            return false;
        }
        if let Ok(new_path) = os::desktop_fs::rename_entry(&entry.path, &new_name) {
            let new_id = new_path.to_string_lossy().to_ascii_lowercase();
            for map in self.layout.monitors.values_mut() {
                if let Some(pos) = map.remove(&id) {
                    map.insert(new_id.clone(), pos);
                }
            }
            os::desktop_fs::save_layout(&self.layout);
            self.dirty = true;
            return true;
        }
        self.dirty = true;
        false
    }

    pub fn paint_all(&mut self, st: &State) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        // Take surfaces temporarily so `paint` can borrow `self` cleanly.
        let mut surfaces = std::mem::take(&mut self.surfaces);
        for s in &mut surfaces {
            let _ = s.paint(st, self);
        }
        self.surfaces = surfaces;
    }

    fn placed_on(&self, s: &DesktopSurface) -> (Rect, Vec<(usize, GridPos)>) {
        let (w, h) = s.dip_size();
        let area = icon_area(w, h);
        let (cols, rows) = grid_bounds(area, self.layout.icon_size);
        let saved: Option<&HashMap<String, GridPos>> = self.layout.monitors.get(&s.monitor_key);
        (area, place_entries(&self.entries, saved, cols, rows))
    }

    pub fn on_move(&mut self, h: isize, sx: i32, sy: i32) -> DesktopOutcome {
        let Some(si) = self.surface_index(h) else { return DesktopOutcome::None };
        let (x, y) = self.surfaces[si].to_dip(sx, sy);
        if let Some((_, x0, y0, ref mut x1, ref mut y1)) = self.lasso {
            (*x1, *y1) = (x, y);
            let (area, placed) = self.placed_on(&self.surfaces[si]);
            let r = normalize_rect(x0, y0, x, y);
            self.selected.clear();
            for idx in lasso_select(&placed, area, self.layout.icon_size, r) {
                self.selected.insert(self.entries[idx].id.clone());
            }
            self.dirty = true;
            return DesktopOutcome::Repaint;
        }
        if let Some(drag) = &mut self.drag {
            if (x - drag.start_x).hypot(y - drag.start_y) > 6.0 {
                drag.active = true;
            }
            if drag.active {
                let (w, hh) = self.surfaces[si].dip_size();
                let area = icon_area(w, hh);
                let next = snap_to_grid(area, self.layout.icon_size, x, y);
                if next != drag.target {
                    drag.target = next;
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
            }
            return DesktopOutcome::None;
        }
        if !self.layout.show_icons {
            return DesktopOutcome::None;
        }
        let (area, placed) = self.placed_on(&self.surfaces[si]);
        let hit = hit_test(&placed, area, self.layout.icon_size, x, y).map(|idx| (h, idx));
        if hit != self.hovered {
            self.hovered = hit;
            self.dirty = true;
            return DesktopOutcome::Repaint;
        }
        DesktopOutcome::None
    }

    pub fn on_press(&mut self, h: isize, button: win::Button, sx: i32, sy: i32) -> DesktopOutcome {
        let Some(si) = self.surface_index(h) else { return DesktopOutcome::None };
        let monitor_id = self.surfaces[si].m.id;
        let (x, y) = self.surfaces[si].to_dip(sx, sy);
        if self.renaming.is_some() && self.commit_rename() {
            return DesktopOutcome::RefreshEntries;
        }
        let (area, placed) = self.placed_on(&self.surfaces[si]);
        let hit = if self.layout.show_icons { hit_test(&placed, area, self.layout.icon_size, x, y) } else { None };

        match button {
            win::Button::Right => {
                if let Some(idx) = hit {
                    let entry = &self.entries[idx];
                    if !self.selected.contains(&entry.id) {
                        self.selected.clear();
                        self.selected.insert(entry.id.clone());
                        self.dirty = true;
                    }
                    let what = match entry.kind {
                        EntryKind::RecycleBin { .. } => What::Menu(Menu::RecycleBin),
                        _ => What::Menu(Menu::DesktopFile(entry.path.clone())),
                    };
                    return DesktopOutcome::OpenMenu(what, monitor_id, x, y);
                }
                self.selected.clear();
                self.dirty = true;
                DesktopOutcome::OpenMenu(What::Menu(Menu::Desktop), monitor_id, x, y)
            }
            win::Button::Left => {
                win::focus(h);
                if let Some(idx) = hit {
                    let entry = self.entries[idx].clone();
                    let dbl = self.last_click.as_ref().is_some_and(|(id, t)| *id == entry.id && t.elapsed() < Duration::from_millis(450));
                    if dbl {
                        self.last_click = None;
                        return match entry.kind {
                            EntryKind::RecycleBin { .. } => DesktopOutcome::OpenRecycleBin,
                            _ => DesktopOutcome::OpenPath(entry.path),
                        };
                    }
                    self.last_click = Some((entry.id.clone(), Instant::now()));
                    let ctrl = win::held(windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL);
                    if ctrl {
                        if !self.selected.remove(&entry.id) {
                            self.selected.insert(entry.id.clone());
                        }
                    } else if !self.selected.contains(&entry.id) {
                        self.selected.clear();
                        self.selected.insert(entry.id.clone());
                    }
                    let cur_pos = placed.iter().find(|(i, _)| *i == idx).map_or(GridPos { col: 0, row: 0 }, |(_, p)| *p);
                    self.drag = Some(DragState { win: h, entry_idx: idx, start_x: x, start_y: y, active: false, target: cur_pos });
                    win::capture(Some(h));
                    self.dirty = true;
                    DesktopOutcome::Repaint
                } else {
                    self.selected.clear();
                    self.lasso = Some((h, x, y, x, y));
                    win::capture(Some(h));
                    self.dirty = true;
                    DesktopOutcome::Repaint
                }
            }
            win::Button::Middle => DesktopOutcome::None,
        }
    }

    pub fn on_release(&mut self, h: isize, button: win::Button) -> DesktopOutcome {
        if button != win::Button::Left {
            return DesktopOutcome::None;
        }
        win::capture(None);
        if self.lasso.take().is_some() {
            self.dirty = true;
            return DesktopOutcome::Repaint;
        }
        if let Some(drag) = self.drag.take() {
            if drag.active {
                if let Some(si) = self.surface_index(h) {
                    let key = self.surfaces[si].monitor_key.clone();
                    if let Some(entry) = self.entries.get(drag.entry_idx) {
                        let map = self.layout.monitors.entry(key).or_default();
                        // Remove any occupant at target cell by swapping with the dragged entry's prior position.
                        let prev = map.get(&entry.id).copied();
                        let occupant = map.iter().find(|(k, v)| **v == drag.target && *k != &entry.id).map(|(k, _)| k.clone());
                        if let (Some(occ), Some(prev_pos)) = (occupant, prev) {
                            map.insert(occ, prev_pos);
                        }
                        map.insert(entry.id.clone(), drag.target);
                        os::desktop_fs::save_layout(&self.layout);
                    }
                }
                self.dirty = true;
                return DesktopOutcome::Repaint;
            }
        }
        DesktopOutcome::None
    }

    pub fn on_key(&mut self, vk: u16) -> DesktopOutcome {
        let k = VIRTUAL_KEY(vk);
        if let Some((_, tb)) = &mut self.renaming {
            match k {
                VK_RETURN => {
                    if self.commit_rename() {
                        return DesktopOutcome::RefreshEntries;
                    }
                    return DesktopOutcome::Repaint;
                }
                VK_ESCAPE => {
                    self.renaming = None;
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                VK_BACK => {
                    tb.delete(Move::Left);
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                VK_DELETE => {
                    tb.delete(Move::Right);
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                VK_LEFT => {
                    tb.go(Move::Left, false);
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                VK_RIGHT => {
                    tb.go(Move::Right, false);
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                VK_HOME => {
                    tb.go(Move::Start, false);
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                VK_END => {
                    tb.go(Move::End, false);
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                _ => return DesktopOutcome::None,
            }
        }
        let ctrl = win::held(VK_CONTROL);
        let shift = win::held(VK_SHIFT);
        let alt = win::held(VK_MENU);
        match k {
            VK_F4 if alt => DesktopOutcome::ShutdownDialog,
            VK_RETURN if alt => {
                if let Some(id) = self.selected.iter().next() {
                    if let Some(e) = self.entries.iter().find(|e| e.id == *id && !e.path.is_empty()) {
                        return DesktopOutcome::Properties(e.path.clone());
                    }
                }
                DesktopOutcome::None
            }
            VK_A if ctrl => {
                self.selected = self.entries.iter().map(|e| e.id.clone()).collect();
                self.dirty = true;
                DesktopOutcome::Repaint
            }
            VK_C if ctrl => {
                let paths: Vec<String> = self.entries.iter().filter(|e| self.selected.contains(&e.id) && !e.path.is_empty()).map(|e| e.path.clone()).collect();
                if paths.is_empty() {
                    DesktopOutcome::None
                } else {
                    DesktopOutcome::CopyPaths(paths)
                }
            }
            VK_X if ctrl => {
                let paths: Vec<String> = self.entries.iter().filter(|e| self.selected.contains(&e.id) && !e.path.is_empty()).map(|e| e.path.clone()).collect();
                if paths.is_empty() {
                    DesktopOutcome::None
                } else {
                    DesktopOutcome::CutPaths(paths)
                }
            }
            VK_V if ctrl => DesktopOutcome::PasteFiles,
            VK_F5 => DesktopOutcome::RefreshEntries,
            VK_F2 => {
                if let Some(id) = self.selected.iter().next().cloned() {
                    if let Some(e) = self.entries.iter().find(|e| e.id == id && !e.path.is_empty()) {
                        self.renaming = Some((e.id.clone(), TextBox::new(&e.name)));
                        self.dirty = true;
                        return DesktopOutcome::Repaint;
                    }
                }
                DesktopOutcome::None
            }
            VK_DELETE => {
                let paths: Vec<String> = self.entries.iter().filter(|e| self.selected.contains(&e.id) && !e.path.is_empty()).map(|e| e.path.clone()).collect();
                if paths.is_empty() {
                    DesktopOutcome::None
                } else if shift {
                    DesktopOutcome::DeletePermanent(paths)
                } else {
                    DesktopOutcome::DeletePaths(paths)
                }
            }
            VK_RETURN => {
                if let Some(id) = self.selected.iter().next() {
                    if let Some(e) = self.entries.iter().find(|e| e.id == *id) {
                        return match e.kind {
                            EntryKind::RecycleBin { .. } => DesktopOutcome::OpenRecycleBin,
                            _ => DesktopOutcome::OpenPath(e.path.clone()),
                        };
                    }
                }
                DesktopOutcome::None
            }
            VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
                if let Some(s) = self.surfaces.first() {
                    let (_, placed) = self.placed_on(s);
                    if placed.is_empty() {
                        return DesktopOutcome::None;
                    }
                    let cur = self.selected.iter().next().and_then(|id| placed.iter().find(|(i, _)| self.entries[*i].id == *id).copied());
                    let next_idx = if let Some((_, pos)) = cur {
                        let (dc, dr) = match k {
                            VK_LEFT => (-1i32, 0),
                            VK_RIGHT => (1, 0),
                            VK_UP => (0, -1),
                            VK_DOWN => (0, 1),
                            _ => (0, 0),
                        };
                        placed
                            .iter()
                            .filter(|(_, p)| {
                                let x = p.col - pos.col;
                                let y = p.row - pos.row;
                                (dc != 0 && x.signum() == dc) || (dr != 0 && y.signum() == dr)
                            })
                            .min_by_key(|(_, p)| {
                                let x = (p.col - pos.col).abs();
                                let y = (p.row - pos.row).abs();
                                if dc != 0 {
                                    x * 10 + y
                                } else {
                                    y * 10 + x
                                }
                            })
                            .map(|(i, _)| *i)
                            .unwrap_or(placed[0].0)
                    } else {
                        placed[0].0
                    };
                    self.selected.clear();
                    self.selected.insert(self.entries[next_idx].id.clone());
                    self.dirty = true;
                    return DesktopOutcome::Repaint;
                }
                DesktopOutcome::None
            }
            _ => DesktopOutcome::None,
        }
    }

    pub fn on_char(&mut self, ch: char) -> DesktopOutcome {
        if let Some((_, tb)) = &mut self.renaming {
            if !ch.is_control() {
                tb.insert(&ch.to_string());
                self.dirty = true;
                return DesktopOutcome::Repaint;
            }
        }
        DesktopOutcome::None
    }
}
