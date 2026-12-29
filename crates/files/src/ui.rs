//! Liquid Glass UI layout, hit-testing, and painting for `balam-files.exe`.
//! Reuses `smooth_compose::Painter`, `smooth_core::tokens`, and `smooth_core::color::Palette`.
use crate::fs_ops::{DriveInfo, RecycleItem, UserFolder};
use crate::quickview::{QuickContent, QuickViewState};
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::date::{clock, Date};
use smooth_core::edit::TextBox;
use smooth_core::files_model::{parse_breadcrumbs, visible_grid_range, visible_list_range, FileEntry, SortColumn, SortDir, TabManager, ViewMode, RECYCLE_BIN, THIS_PC};
use smooth_core::i18n::tr;
use smooth_core::{rect, tokens, Rect};
use std::collections::HashMap;
use std::rc::Rc;

pub const TITLEBAR_H: f32 = 44.0;
pub const TOOLBAR_H: f32 = 44.0;
pub const CMD_BAR_H: f32 = 36.0;
pub const STATUS_H: f32 = 30.0;
pub const SIDEBAR_W: f32 = 224.0;
pub const HEADER_H: f32 = 32.0;
pub const ROW_H: f32 = 36.0;

pub mod g {
    pub const BACK: char = '\u{E72B}';
    pub const FORWARD: char = '\u{E72A}';
    pub const UP: char = '\u{E74A}';
    pub const REFRESH: char = '\u{E72C}';
    pub const SEARCH: char = '\u{E721}';
    pub const ADD: char = '\u{E710}';
    pub const CLOSE: char = '\u{E711}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const DRIVE: char = '\u{EDA2}';
    pub const USB: char = '\u{ECF0}';
    pub const HOME: char = '\u{E80F}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const MUSIC: char = '\u{E8D6}';
    pub const VIDEO: char = '\u{E714}';
    pub const DESKTOP: char = '\u{E7F4}';
    pub const TRASH: char = '\u{E74D}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const LIST: char = '\u{E8FD}';
    pub const GRID: char = '\u{F0E2}';
    pub const RIGHT: char = '\u{E76C}';
    pub const CUT: char = '\u{E8C6}';
    pub const COPY: char = '\u{E8C8}';
    pub const PASTE: char = '\u{E77F}';
    pub const EDIT: char = '\u{E70F}';
    pub const ZIP: char = '\u{F012}';
    pub const TERMINAL: char = '\u{E756}';
    pub const INFO: char = '\u{E946}';
    pub const CLOUD: char = '\u{E753}';
    pub const EYE: char = '\u{E7B3}';
    pub const MORE: char = '\u{E712}';
    pub const PLAY: char = '\u{F5B0}';
    pub const PAUSE: char = '\u{F8AE}';
    pub const SHIELD: char = '\u{E72E}';
    pub const EJECT: char = '\u{F847}';
    pub const PANE: char = '\u{E8A0}';
    pub const CHEVRON_UP: char = '\u{E70E}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Tab(usize),
    CloseTab(usize),
    NewTab,
    WinMin,
    WinMax,
    WinClose,
    Back,
    Forward,
    Up,
    Refresh,
    Crumb(String),
    EditPath,
    ViewMode(ViewMode),
    CycleView,
    SearchBox,
    SidebarPath(String),
    SidebarUnpin(String),
    SortBy(SortColumn),
    Entry(usize),
    DriveCard(String),
    EjectDrive(char),
    EmptyRecycleBin,
    RestoreRecycle(usize),
    CmdNewFolder,
    CmdCut,
    CmdCopy,
    CmdPaste,
    CmdRename,
    CmdDelete,
    CmdToggleHidden,
    CmdPreviewPane,
    CmdProperties,
    CmdTerminal,
    ViewportEmpty,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAct {
    Cut,
    Copy,
    Paste,
    Rename,
    Delete,
    Open,
    RunAdmin(String),
    OpenWith(String),
    OpenInEditor { exe: String, target: String },
    OpenNewTab,
    OpenNewWindow(String),
    QuickView,
    NewFolder,
    NewShell(usize),
    PinToggle(String),
    CompressZip,
    ExtractZip(String),
    TerminalHere(String),
    CopyPath(String),
    Properties(String),
    MoreWindows(String),
}

#[derive(Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub current_dir: String,
    pub target_path: Option<String>,
    pub target_is_dir: bool,
    pub is_pinned: bool,
    pub is_zip: bool,
    pub shell_new: Vec<smooth_platform::shell_new::ShellNewItem>,
    pub new_icons: HashMap<String, Rc<Bitmap>>,
    pub editors: Vec<(&'static str, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveEdit {
    None,
    Path,
    Search,
    Rename(usize),
}

pub struct UiState<'a> {
    pub pal: Palette,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
    pub tabs: &'a TabManager,
    pub view: ViewMode,
    pub sort_col: SortColumn,
    pub sort_dir: SortDir,
    pub entries: &'a [FileEntry],
    pub drives: &'a [DriveInfo],
    pub folders: &'a [UserFolder],
    pub pinned: &'a [String],
    pub show_hidden: bool,
    pub show_preview_pane: bool,
    pub cut_paths: &'a [String],
    pub lasso: Option<Rect>,
    /// Visual floating drag preview `(paths, cursor_x_dip, cursor_y_dip)`.
    pub drag_ghost: Option<(&'a [String], f32, f32)>,
    pub recycle_info: (u64, u64),
    pub recycle_items: &'a [RecycleItem],
    pub hover: Option<Hit>,
    pub edit_mode: ActiveEdit,
    pub edit_box: &'a TextBox,
    pub status_msg: &'a str,
    pub thumbs: &'a HashMap<String, Option<Rc<Bitmap>>>,
}

#[derive(Default)]
pub struct FrameOut {
    pub spots: Vec<(Rect, Hit)>,
    pub tab_end_x: f32,
    pub viewport: Rect,
    pub content_h: f32,
}

impl FrameOut {
    pub fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        self.spots.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| h.clone())
    }
}

pub fn paint_window(p: &mut Painter, st: &UiState<'_>) -> FrameOut {
    let mut out = FrameOut::default();
    let c = st.pal;
    let full = rect(0.0, 0.0, st.w, st.h);

    // Readable interior scrim when glass opacity is very low, preserving translucent Liquid Glass depth.
    let scrim = c.panel_scrim();
    if scrim.a > 0.01 {
        p.fill(full, 0.0, scrim);
    }
    p.fill(full, 0.0, c.tint.0.alpha(if c.dark { 0.35 } else { 0.28 }));

    // 1. Integrated Titlebar + Tabs.
    let title_r = rect(0.0, 0.0, st.w, TITLEBAR_H);
    paint_titlebar(p, st, title_r, &mut out);
    p.fill(rect(0.0, TITLEBAR_H - 1.0, st.w, 1.0), 0.0, c.line);

    // 2. Navigation Toolbar + Breadcrumbs + Search.
    let bar_r = rect(0.0, TITLEBAR_H, st.w, TOOLBAR_H);
    paint_toolbar(p, st, bar_r, &mut out);
    p.fill(rect(0.0, TITLEBAR_H + TOOLBAR_H - 1.0, st.w, 1.0), 0.0, c.line);

    // 2b. Windows 11-style Command Action Bar (New, Cut, Copy, Paste, Rename, Delete, Hidden, Properties, Terminal).
    let cmd_r = rect(0.0, TITLEBAR_H + TOOLBAR_H, st.w, CMD_BAR_H);
    paint_command_bar(p, st, cmd_r, &mut out);
    p.fill(rect(0.0, TITLEBAR_H + TOOLBAR_H + CMD_BAR_H - 1.0, st.w, 1.0), 0.0, c.line);

    // 3. Body split: Left Sidebar + Right Virtualized Viewport.
    let body_top = TITLEBAR_H + TOOLBAR_H + CMD_BAR_H;
    let body_h = (st.h - body_top - STATUS_H).max(100.0);
    let side_r = rect(0.0, body_top, SIDEBAR_W, body_h);
    paint_sidebar(p, st, side_r, &mut out);
    p.fill(rect(SIDEBAR_W, body_top, 1.0, body_h), 0.0, c.line);

    let preview_w = if st.show_preview_pane && st.w >= 760.0 { 260.0 } else { 0.0 };
    let view_r = rect(SIDEBAR_W + 1.0, body_top, (st.w - SIDEBAR_W - 1.0 - preview_w).max(200.0), body_h);
    out.viewport = view_r;
    paint_viewport(p, st, view_r, &mut out);
    if preview_w > 0.0 {
        let prev_r = rect(view_r.right(), body_top, preview_w, body_h);
        p.fill(rect(prev_r.x, prev_r.y, 1.0, prev_r.h), 0.0, c.line);
        paint_preview_pane(p, st, rect(prev_r.x + 1.0, prev_r.y, prev_r.w - 1.0, prev_r.h), &mut out);
    }

    // 4. Status Bar.
    let status_r = rect(0.0, st.h - STATUS_H, st.w, STATUS_H);
    p.fill(rect(0.0, status_r.y, st.w, 1.0), 0.0, c.line);
    paint_status(p, st, status_r);

    // 5. Real-time Visual Drag Ghost card following cursor while dragging files.
    if let Some((paths, gx, gy)) = st.drag_ghost {
        if let Some(first) = paths.first() {
            let name = std::path::Path::new(first).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| first.clone());
            let card_w = (p.measure(&name, 12.5, 600) + 74.0).clamp(150.0, 290.0);
            let card_h = 44.0;
            let cx = (gx + 14.0).clamp(6.0, (st.w - card_w - 6.0).max(6.0));
            let cy = (gy + 12.0).clamp(6.0, (st.h - card_h - 6.0).max(6.0));
            let gr = rect(cx, cy, card_w, card_h);
            p.fill(gr.offset(0.0, 3.0), tokens::RADIUS_MD, Color::BLACK.alpha(0.28));
            p.fill(gr, tokens::RADIUS_MD, c.solid.alpha(if c.dark { 0.88 } else { 0.92 }));
            p.stroke(gr, tokens::RADIUS_MD, 1.4, c.accent.alpha(0.85));
            let icon_r = rect(gr.x + 8.0, gr.cy() - 14.0, 28.0, 28.0);
            if let Some(Some(bmp)) = st.thumbs.get(first) {
                p.image(bmp, icon_r, 4.0, 0.95);
            } else {
                p.icon(if std::path::Path::new(first).is_dir() { g::FOLDER } else { g::FILE }, icon_r, 18.0, c.accent);
            }
            p.text(&name, rect(icon_r.right() + 8.0, gr.y, gr.w - 48.0, gr.h), TextStyle { size: 12.5, weight: 600, align: Align::Left, color: c.text, wrap: false });
            if paths.len() > 1 {
                let badge = rect(gr.right() - 28.0, gr.y - 8.0, 24.0, 20.0);
                p.fill(badge, 10.0, c.accent);
                p.text(&format!("{}", paths.len()), badge, TextStyle { size: 11.0, weight: 700, align: Align::Center, color: c.on_accent, wrap: false });
            }
        }
    }

    out
}

fn paint_titlebar(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    // Balam brand mark (4 dots).
    let mark = rect(14.0, r.cy() - 9.0, 18.0, 18.0);
    for (dx, dy) in [(4.5, 4.5), (13.5, 4.5), (4.5, 13.5), (13.5, 13.5)] {
        p.circle(mark.x + dx, mark.y + dy, 3.0, c.accent);
    }

    // Window controls on right.
    let ctrl_w = 42.0;
    let close_r = rect(r.right() - ctrl_w, 0.0, ctrl_w, TITLEBAR_H);
    let max_r = rect(close_r.x - ctrl_w, 0.0, ctrl_w, TITLEBAR_H);
    let min_r = rect(max_r.x - ctrl_w, 0.0, ctrl_w, TITLEBAR_H);

    for (btn_r, glyph, hit, is_close) in
        [(min_r, g::MINIMIZE, Hit::WinMin, false), (max_r, if st.maximized { g::RESTORE } else { g::MAXIMIZE }, Hit::WinMax, false), (close_r, g::CLOSE, Hit::WinClose, true)]
    {
        let hovered = st.hover.as_ref() == Some(&hit);
        if hovered {
            p.fill(btn_r.inset(3.0, 6.0), tokens::RADIUS_XS, if is_close { c.bad.alpha(0.85) } else { c.card });
        }
        let col = if hovered && is_close { Color::WHITE } else { c.text };
        p.icon(glyph, btn_r, 11.5, col);
        out.spots.push((btn_r, hit));
    }

    // Tabs strip.
    let tabs_x = 44.0;
    let max_tabs_w = (min_r.x - tabs_x - 48.0).max(160.0);
    let n = st.tabs.tabs.len().max(1);
    let tab_w = ((max_tabs_w / n as f32) - 4.0).clamp(112.0, 200.0);
    let mut x = tabs_x;
    for (i, tab) in st.tabs.tabs.iter().enumerate() {
        let tr = rect(x, 6.0, tab_w, TITLEBAR_H - 12.0);
        let active = i == st.tabs.active;
        let hovered = st.hover.as_ref() == Some(&Hit::Tab(i)) || st.hover.as_ref() == Some(&Hit::CloseTab(i));
        let bg = if active {
            c.accent.alpha(if c.dark { 0.16 } else { 0.12 })
        } else if hovered {
            c.card
        } else {
            Color::BLACK.alpha(0.0)
        };
        if bg.a > 0.0 {
            p.fill(tr, tokens::RADIUS_SM, bg);
        }
        if active {
            p.stroke(tr, tokens::RADIUS_SM, 1.0, c.line);
            p.fill(rect(tr.x + 12.0, tr.bottom() - 2.5, tr.w - 24.0, 2.0), 1.0, c.accent);
        }
        p.icon(g::FOLDER, rect(tr.x + 10.0, tr.y, 16.0, tr.h), 13.0, if active { c.accent } else { c.dim });
        let close_btn = rect(tr.right() - 26.0, tr.cy() - 10.0, 20.0, 20.0);
        p.text(
            &tab.title(),
            rect(tr.x + 30.0, tr.y, (tr.w - 58.0).max(20.0), tr.h),
            TextStyle { size: 12.5, weight: if active { 600 } else { 400 }, align: Align::Left, color: if active { c.text } else { c.dim }, wrap: false },
        );
        if active || hovered {
            if st.hover.as_ref() == Some(&Hit::CloseTab(i)) {
                p.fill(close_btn, 6.0, c.track);
            }
            p.icon(g::CLOSE, close_btn, 9.5, c.dim);
        }
        out.spots.push((tr, Hit::Tab(i)));
        out.spots.push((close_btn, Hit::CloseTab(i)));
        x += tab_w + 4.0;
    }

    let add_r = rect(x + 2.0, 8.0, 28.0, 28.0);
    if st.hover.as_ref() == Some(&Hit::NewTab) {
        p.fill(add_r, tokens::RADIUS_XS, c.card);
    }
    p.icon(g::ADD, add_r, 12.0, c.dim);
    out.spots.push((add_r, Hit::NewTab));
    out.tab_end_x = add_r.right() + 8.0;
}

fn paint_toolbar(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let tab = st.tabs.current();
    let mut x = 12.0;
    let y = r.cy() - 16.0;

    let nav_btns =
        [(g::BACK, Hit::Back, !tab.back.is_empty()), (g::FORWARD, Hit::Forward, !tab.forward.is_empty()), (g::UP, Hit::Up, !tab.path.eq_ignore_ascii_case(THIS_PC)), (g::REFRESH, Hit::Refresh, true)];
    for (glyph, hit, enabled) in nav_btns {
        let br = rect(x, y, 32.0, 32.0);
        if enabled && st.hover.as_ref() == Some(&hit) {
            p.fill(br, tokens::RADIUS_XS, c.card);
        }
        p.icon(glyph, br, 13.5, if enabled { c.text } else { c.faint });
        if enabled {
            out.spots.push((br, hit));
        }
        x += 34.0;
    }
    x += 6.0;

    // Right side: Search box + View mode switcher (Details / Icons cycle).
    let search_w = (r.w * 0.24).clamp(170.0, 250.0);
    let search_r = rect(r.right() - search_w - 12.0, y, search_w, 32.0);
    let toggle_r = rect(search_r.x - 108.0, y, 100.0, 32.0);

    // Segmented Details / Grid + CycleView button (Medium -> Large -> Extra Large -> Tiles -> List).
    p.fill(toggle_r, tokens::RADIUS_XS, c.track);
    for (i, (mode, glyph)) in [(ViewMode::Details, g::LIST), (ViewMode::Large, g::GRID)].into_iter().enumerate() {
        let sr = rect(toggle_r.x + 2.0 + i as f32 * 32.0, toggle_r.y + 2.0, 32.0, 28.0);
        let on = if i == 0 { st.view == ViewMode::Details || st.view == ViewMode::List } else { st.view.is_grid() };
        if on {
            p.fill(sr, 6.0, c.card);
        }
        p.icon(glyph, sr, 13.0, if on { c.accent } else { c.dim });
        out.spots.push((sr, Hit::ViewMode(mode)));
    }
    let cyc_r = rect(toggle_r.x + 66.0, toggle_r.y + 2.0, 32.0, 28.0);
    if st.hover == Some(Hit::CycleView) {
        p.fill(cyc_r, 6.0, c.card);
    }
    p.icon(g::CHEVRON_DOWN, cyc_r, 10.5, c.dim);
    out.spots.push((cyc_r, Hit::CycleView));

    // Search field.
    let editing_search = st.edit_mode == ActiveEdit::Search;
    p.fill(search_r, tokens::RADIUS_XS, c.card);
    p.stroke(search_r, tokens::RADIUS_XS, if editing_search { 1.5 } else { 1.0 }, if editing_search { c.accent } else { c.line });
    p.icon(g::SEARCH, rect(search_r.x + 8.0, search_r.y, 18.0, search_r.h), 12.5, c.dim);
    let sq = if editing_search { st.edit_box.text.as_str() } else { tab.search.as_str() };
    let stext = if sq.is_empty() { tr("Search files") } else { sq };
    let scol = if sq.is_empty() { c.faint } else { c.text };
    let text_area = rect(search_r.x + 30.0, search_r.y, search_r.w - 38.0, search_r.h);
    p.text(stext, text_area, TextStyle { size: 12.5, weight: 400, align: Align::Left, color: scol, wrap: false });
    if editing_search {
        paint_caret(p, st.edit_box, text_area, 12.5, c.accent);
    }
    out.spots.push((search_r, Hit::SearchBox));

    // Breadcrumbs / editable Path bar.
    let crumb_r = rect(x, y, (toggle_r.x - x - 10.0).max(120.0), 32.0);
    let editing_path = st.edit_mode == ActiveEdit::Path;
    p.fill(crumb_r, tokens::RADIUS_XS, c.card);
    p.stroke(crumb_r, tokens::RADIUS_XS, if editing_path { 1.5 } else { 1.0 }, if editing_path { c.accent } else { c.line });
    if editing_path {
        let ta = crumb_r.inset(10.0, 0.0);
        p.text(&st.edit_box.text, ta, TextStyle { size: 12.5, weight: 400, align: Align::Left, color: c.text, wrap: false });
        paint_caret(p, st.edit_box, ta, 12.5, c.accent);
        out.spots.push((crumb_r, Hit::EditPath));
    } else {
        out.spots.push((crumb_r, Hit::EditPath));
        let crumbs = parse_breadcrumbs(&tab.path);
        let mut cx = crumb_r.x + 8.0;
        let max_right = crumb_r.right() - 8.0;
        for (idx, b) in crumbs.iter().enumerate() {
            if idx > 0 {
                if cx + 14.0 > max_right {
                    break;
                }
                p.icon(g::RIGHT, rect(cx, crumb_r.y, 12.0, crumb_r.h), 9.0, c.faint);
                cx += 13.0;
            }
            let lbl = if b.path == THIS_PC {
                tr("This PC")
            } else if b.path == RECYCLE_BIN {
                tr("Recycle Bin")
            } else {
                &b.label
            };
            let w = (p.measure(lbl, 12.5, 500) + 14.0).min((max_right - cx).max(36.0));
            if cx + w > max_right + 1.0 {
                break;
            }
            let br = rect(cx, crumb_r.y + 3.0, w, crumb_r.h - 6.0);
            let hit = Hit::Crumb(b.path.clone());
            if st.hover.as_ref() == Some(&hit) {
                p.fill(br, 6.0, c.track);
            }
            let is_last = idx + 1 == crumbs.len();
            p.text(lbl, br.inset(7.0, 0.0), TextStyle { size: 12.5, weight: if is_last { 600 } else { 400 }, align: Align::Left, color: if is_last { c.text } else { c.dim }, wrap: false });
            out.spots.push((br, hit));
            cx += w + 2.0;
        }
    }
}

fn paint_sidebar(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let cur = &st.tabs.current().path;
    let mut a = r.inset(10.0, 10.0);

    let draw_item = |p: &mut Painter, out: &mut FrameOut, a: &mut Rect, glyph: char, label: &str, path: &str, pinned_removable: bool| {
        if a.h < 32.0 {
            return;
        }
        let row = a.cut_top(32.0);
        let active = cur.eq_ignore_ascii_case(path);
        let hit = Hit::SidebarPath(path.to_string());
        let hovered = st.hover.as_ref() == Some(&hit);
        if active {
            p.fill(row, tokens::RADIUS_XS, c.accent.alpha(if c.dark { 0.22 } else { 0.16 }));
            p.fill(rect(row.x + 2.0, row.y + 7.0, 3.0, row.h - 14.0), 1.5, c.accent);
        } else if hovered {
            p.fill(row, tokens::RADIUS_XS, c.card);
        }
        p.icon(glyph, rect(row.x + 10.0, row.y, 18.0, row.h), 14.0, if active { c.accent } else { c.dim });
        let right_pad = if pinned_removable { 26.0 } else { 8.0 };
        p.text(
            label,
            rect(row.x + 34.0, row.y, (row.w - 34.0 - right_pad).max(16.0), row.h),
            TextStyle { size: 12.5, weight: if active { 600 } else { 400 }, align: Align::Left, color: c.text, wrap: false },
        );
        out.spots.push((row, hit));
        if pinned_removable {
            let unpin_r = rect(row.right() - 24.0, row.cy() - 10.0, 20.0, 20.0);
            let uhit = Hit::SidebarUnpin(path.to_string());
            if hovered || st.hover.as_ref() == Some(&uhit) {
                p.icon(g::UNPIN, unpin_r, 10.5, c.faint);
            }
            out.spots.push((unpin_r, uhit));
        }
    };

    // Quick Access (Pinned).
    if !st.pinned.is_empty() {
        p.text(tr("Quick access"), a.cut_top(22.0).inset(8.0, 0.0), TextStyle { size: 11.0, weight: 600, align: Align::Left, color: c.faint, wrap: false });
        for pin in st.pinned.iter().take(6) {
            let name = std::path::Path::new(pin).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| pin.clone());
            draw_item(p, out, &mut a, g::PIN, &name, pin, true);
        }
        a.cut_top(8.0);
    }

    // User Folders.
    p.text(tr("Folders"), a.cut_top(22.0).inset(8.0, 0.0), TextStyle { size: 11.0, weight: 600, align: Align::Left, color: c.faint, wrap: false });
    for f in st.folders {
        let gl = match f.key {
            "desktop" => g::DESKTOP,
            "downloads" => g::DOWNLOAD,
            "pictures" => g::PICTURE,
            "videos" => g::VIDEO,
            "music" => g::MUSIC,
            _ => g::FOLDER,
        };
        draw_item(p, out, &mut a, gl, tr(f.label_key), &f.path, false);
    }

    a.cut_top(10.0);
    // This PC + Drives with capacity bars.
    draw_item(p, out, &mut a, g::HOME, tr("This PC"), THIS_PC, false);
    for d in st.drives {
        if a.h < 42.0 {
            break;
        }
        let row = a.cut_top(42.0);
        let active = cur.eq_ignore_ascii_case(&d.root);
        let hit = Hit::SidebarPath(d.root.clone());
        let hovered = st.hover.as_ref() == Some(&hit);
        if active {
            p.fill(row, tokens::RADIUS_XS, c.accent.alpha(if c.dark { 0.22 } else { 0.16 }));
        } else if hovered {
            p.fill(row, tokens::RADIUS_XS, c.card);
        }
        let gl = if d.removable { g::USB } else { g::DRIVE };
        p.icon(gl, rect(row.x + 12.0, row.y + 4.0, 18.0, 20.0), 13.5, if active { c.accent } else { c.dim });
        let title = format!("{} ({}:)", d.label, d.letter);
        p.text(&title, rect(row.x + 34.0, row.y + 3.0, row.w - 40.0, 18.0), TextStyle { size: 12.0, weight: 500, align: Align::Left, color: c.text, wrap: false });
        let bar = rect(row.x + 34.0, row.y + 26.0, row.w - 44.0, 4.5);
        let frac = d.used_fraction();
        let fill_col = if frac > 0.90 {
            c.bad
        } else if frac > 0.78 {
            c.warn
        } else {
            c.accent
        };
        p.fill(bar, 2.25, c.track);
        p.fill(rect(bar.x, bar.y, (bar.w * frac).max(4.0), bar.h), 2.25, fill_col);
        out.spots.push((row, hit));
    }

    a.cut_top(8.0);
    let bin_label = if st.recycle_info.0 > 0 { format!("{} ({})", tr("Recycle Bin"), st.recycle_info.0) } else { tr("Recycle Bin").into() };
    draw_item(p, out, &mut a, g::TRASH, &bin_label, RECYCLE_BIN, false);
}

fn paint_viewport(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let tab = st.tabs.current();
    out.spots.push((r, Hit::ViewportEmpty));
    p.clip(r);

    if tab.path.eq_ignore_ascii_case(THIS_PC) && tab.search.is_empty() {
        paint_this_pc(p, st, r, out);
        p.unclip();
        return;
    }
    if tab.path.eq_ignore_ascii_case(RECYCLE_BIN) && tab.search.is_empty() {
        paint_recycle_bin(p, st, r, out);
        p.unclip();
        return;
    }

    match st.view {
        ViewMode::Details => paint_details(p, st, r, out),
        ViewMode::List => paint_compact_list(p, st, r, out),
        ViewMode::Tiles => paint_tiles(p, st, r, out),
        ViewMode::Grid | ViewMode::Large | ViewMode::ExtraLarge => paint_grid(p, st, r, out),
    }
    if let Some(lasso) = st.lasso {
        if lasso.w > 2.0 && lasso.h > 2.0 {
            p.fill(lasso, 4.0, st.pal.accent.alpha(0.20));
            p.stroke(lasso, 4.0, 1.25, st.pal.accent.alpha(0.85));
        }
    }
    p.unclip();
}

fn paint_this_pc(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let mut a = r.inset(20.0, 16.0);
    p.text(tr("Devices and drives"), a.cut_top(26.0), TextStyle { size: 14.0, weight: 600, align: Align::Left, color: c.text, wrap: false });
    a.cut_top(10.0);

    let card_w = 248.0;
    let card_h = 84.0;
    let gap = 12.0;
    let cols = (((a.w + gap) / (card_w + gap)).floor() as usize).max(1);
    for (i, d) in st.drives.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cr = rect(a.x + col as f32 * (card_w + gap), a.y + row as f32 * (card_h + gap), card_w, card_h);
        let hit = Hit::DriveCard(d.root.clone());
        let hov = st.hover.as_ref() == Some(&hit);
        p.fill(cr, tokens::RADIUS_MD, if hov { c.track } else { c.card });
        p.stroke(cr, tokens::RADIUS_MD, 1.0, if hov { c.accent.alpha(0.6) } else { c.line });
        p.icon(if d.removable { g::USB } else { g::DRIVE }, rect(cr.x + 14.0, cr.y + 18.0, 32.0, 32.0), 26.0, c.accent);
        let title = format!("{} ({}:)", d.label, d.letter);
        p.text(&title, rect(cr.x + 56.0, cr.y + 14.0, cr.w - 68.0, 20.0), TextStyle { size: 13.0, weight: 600, align: Align::Left, color: c.text, wrap: false });
        let bar = rect(cr.x + 56.0, cr.y + 40.0, cr.w - 70.0, 6.0);
        let frac = d.used_fraction();
        let col_bar = if frac > 0.90 {
            c.bad
        } else if frac > 0.78 {
            c.warn
        } else {
            c.accent
        };
        p.fill(bar, 3.0, c.track);
        p.fill(rect(bar.x, bar.y, (bar.w * frac).max(6.0), bar.h), 3.0, col_bar);
        let sub = format!("{} {} {}", fmt_bytes(d.free), tr("free of"), fmt_bytes(d.total));
        p.text(&sub, rect(cr.x + 56.0, cr.y + 52.0, cr.w - 68.0, 18.0), TextStyle { size: 11.5, weight: 400, align: Align::Left, color: c.dim, wrap: false });
        out.spots.push((cr, hit));
        if d.removable {
            let ej = rect(cr.right() - 28.0, cr.y + 8.0, 22.0, 22.0);
            let ej_hit = Hit::EjectDrive(d.letter);
            if st.hover.as_ref() == Some(&ej_hit) {
                p.fill(ej, 6.0, c.accent.alpha(0.22));
            }
            p.icon(g::EJECT, ej, 11.0, c.dim);
            out.spots.push((ej, ej_hit));
        }
    }
    let rows = st.drives.len().div_ceil(cols);
    out.content_h = rows as f32 * (card_h + gap) + 60.0;
}

fn paint_recycle_bin(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let tab = st.tabs.current();
    let head = rect(r.x, r.y, r.w, 50.0);
    p.fill(head, 0.0, c.card);
    p.fill(rect(head.x, head.bottom() - 1.0, head.w, 1.0), 0.0, c.line);

    p.icon(g::TRASH, rect(head.x + 14.0, head.y + 11.0, 26.0, 26.0), 19.0, c.accent);
    let title = format!("{}  ·  {} {} ({})", tr("Recycle Bin"), st.recycle_info.0, tr("items"), fmt_bytes(st.recycle_info.1));
    p.text(&title, rect(head.x + 48.0, head.y, (head.w - 330.0).max(120.0), head.h), TextStyle { size: 13.5, weight: 600, align: Align::Left, color: c.text, wrap: false });

    let empty_r = rect(head.right() - 172.0, head.cy() - 15.0, 158.0, 30.0);
    p.fill(empty_r, tokens::RADIUS_XS, if st.hover == Some(Hit::EmptyRecycleBin) { c.bad.alpha(0.32) } else { c.bad.alpha(0.18) });
    p.text(tr("Empty Recycle Bin"), empty_r, TextStyle { size: 12.0, weight: 600, align: Align::Center, color: c.text, wrap: false });
    out.spots.push((empty_r, Hit::EmptyRecycleBin));

    let list_r = rect(r.x, head.bottom(), r.w, (r.h - head.h).max(0.0));
    if st.recycle_items.is_empty() {
        out.content_h = 0.0;
        p.text(tr("Recycle Bin is empty"), list_r, TextStyle { size: 13.5, weight: 400, align: Align::Center, color: c.faint, wrap: false });
        return;
    }

    let row_h = 44.0;
    out.content_h = st.recycle_items.len() as f32 * row_h + 16.0;
    let (start, end) = visible_list_range(st.recycle_items.len(), tab.scroll, list_r.h, row_h);
    p.clip(list_r);
    for idx in start..end {
        let item = &st.recycle_items[idx];
        let y = list_r.y + idx as f32 * row_h - tab.scroll;
        let row_r = rect(list_r.x + 10.0, y + 2.0, list_r.w - 20.0, row_h - 4.0);
        let hit = Hit::RestoreRecycle(idx);
        let hov = st.hover == Some(hit.clone());
        p.fill(row_r, tokens::RADIUS_XS, if hov { c.track } else { c.card });
        p.icon(if item.is_dir { g::FOLDER } else { g::FILE }, rect(row_r.x + 10.0, row_r.cy() - 10.0, 20.0, 20.0), 16.0, if item.is_dir { c.accent } else { c.dim });

        let text_w = (row_r.w - 240.0).max(100.0);
        p.text(&item.name, rect(row_r.x + 38.0, row_r.y + 3.0, text_w, 18.0), TextStyle { size: 12.5, weight: 600, align: Align::Left, color: c.text, wrap: false });
        p.text(&item.original_path, rect(row_r.x + 38.0, row_r.y + 21.0, text_w, 16.0), TextStyle { size: 11.0, weight: 400, align: Align::Left, color: c.dim, wrap: false });
        p.text(&fmt_bytes(item.size), rect(row_r.right() - 188.0, row_r.y, 76.0, row_r.h), TextStyle { size: 11.5, weight: 400, align: Align::Right, color: c.dim, wrap: false });

        let restore_r = rect(row_r.right() - 102.0, row_r.cy() - 13.0, 92.0, 26.0);
        p.fill(restore_r, tokens::RADIUS_XS, if hov { c.accent.alpha(0.32) } else { c.accent.alpha(0.20) });
        p.text(tr("Restore"), restore_r, TextStyle { size: 11.5, weight: 600, align: Align::Center, color: c.text, wrap: false });
        out.spots.push((restore_r, hit));
    }
    p.unclip();
}

fn paint_command_bar(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let has_sel = !st.tabs.current().selected.is_empty();
    let real_dir = !st.tabs.current().path.starts_with("balam://");
    type CmdBtn<'a> = (char, &'a str, f32, bool, bool, bool, Hit);
    let mut x = r.x + 12.0;
    let items: &[Option<CmdBtn<'_>>] = &[
        Some((g::ADD, tr("New folder"), 112.0, real_dir, false, false, Hit::CmdNewFolder)),
        None,
        Some((g::CUT, "", 32.0, has_sel && real_dir, false, false, Hit::CmdCut)),
        Some((g::COPY, "", 32.0, has_sel && real_dir, false, false, Hit::CmdCopy)),
        Some((g::PASTE, "", 32.0, real_dir, false, false, Hit::CmdPaste)),
        Some((g::EDIT, "", 32.0, has_sel && real_dir, false, false, Hit::CmdRename)),
        Some((g::TRASH, "", 32.0, has_sel && real_dir, false, true, Hit::CmdDelete)),
        None,
        Some((g::EYE, tr("Hidden"), 80.0, real_dir, st.show_hidden, false, Hit::CmdToggleHidden)),
        Some((g::PANE, tr("Preview"), 84.0, real_dir, st.show_preview_pane, false, Hit::CmdPreviewPane)),
        Some((g::INFO, tr("Properties"), 98.0, has_sel && real_dir, false, false, Hit::CmdProperties)),
        Some((g::TERMINAL, "Terminal", 88.0, real_dir, false, false, Hit::CmdTerminal)),
    ];
    for slot in items {
        let Some((glyph, label, w, enabled, active, danger, hit)) = slot else {
            p.fill(rect(x + 2.0, r.y + 8.0, 1.0, r.h - 16.0), 0.0, c.line);
            x += 8.0;
            continue;
        };
        let br = rect(x, r.cy() - 13.0, *w, 26.0);
        x += *w + 4.0;
        let hov = *enabled && st.hover.as_ref() == Some(hit);
        if *active {
            p.fill(br, tokens::RADIUS_XS, c.accent.alpha(0.22));
            p.stroke(br, tokens::RADIUS_XS, 1.0, c.accent.alpha(0.55));
        } else if hov {
            p.fill(br, tokens::RADIUS_XS, if *danger { c.bad.alpha(0.20) } else { c.card });
        }
        let col = if !*enabled {
            c.faint
        } else if *danger && hov {
            c.bad
        } else {
            c.text
        };
        if label.is_empty() {
            p.icon(*glyph, br, 13.5, col);
        } else {
            p.icon(*glyph, rect(br.x + 8.0, br.y, 16.0, br.h), 13.0, col);
            p.text(label, rect(br.x + 26.0, br.y, br.w - 30.0, br.h), TextStyle { size: 12.0, weight: 500, align: Align::Left, color: col, wrap: false });
        }
        if *enabled {
            out.spots.push((br, hit.clone()));
        }
    }
}

fn paint_details(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let tab = st.tabs.current();
    let header_r = rect(r.x, r.y, r.w, HEADER_H);
    p.fill(header_r, 0.0, c.card);
    p.fill(rect(r.x, header_r.bottom() - 1.0, r.w, 1.0), 0.0, c.line);

    let size_w = 96.0;
    let kind_w = 112.0;
    let date_w = 148.0;
    let name_w = (r.w - size_w - kind_w - date_w - 24.0).max(160.0);
    let cols = [
        (SortColumn::Name, tr("Name"), rect(r.x + 12.0, header_r.y, name_w, HEADER_H), Align::Left),
        (SortColumn::Modified, tr("Date modified"), rect(r.x + 12.0 + name_w, header_r.y, date_w, HEADER_H), Align::Left),
        (SortColumn::Kind, tr("Type"), rect(r.x + 12.0 + name_w + date_w, header_r.y, kind_w, HEADER_H), Align::Left),
        (SortColumn::Size, tr("Size"), rect(r.x + 12.0 + name_w + date_w + kind_w, header_r.y, size_w, HEADER_H), Align::Right),
    ];
    for (col, label, cr, align) in cols {
        let hit = Hit::SortBy(col);
        if st.hover.as_ref() == Some(&hit) {
            p.fill(cr.inset(2.0, 3.0), 6.0, c.card);
        }
        p.text(label, cr.inset(6.0, 0.0), TextStyle { size: 12.0, weight: 600, align, color: if st.sort_col == col { c.text } else { c.dim }, wrap: false });
        if st.sort_col == col {
            let arrow = if st.sort_dir == SortDir::Asc { g::CHEVRON_UP } else { g::CHEVRON_DOWN };
            let ax = if align == Align::Right { cr.x + 4.0 } else { cr.right() - 18.0 };
            p.icon(arrow, rect(ax, cr.y, 14.0, cr.h), 9.0, c.accent);
        }
        out.spots.push((cr, hit));
    }

    let list_r = rect(r.x, header_r.bottom(), r.w, (r.h - HEADER_H).max(0.0));
    out.content_h = st.entries.len() as f32 * ROW_H + 16.0;
    if st.entries.is_empty() {
        p.text(tr("This folder is empty"), list_r, TextStyle { size: 13.5, weight: 400, align: Align::Center, color: c.faint, wrap: false });
        return;
    }

    let (start, end) = visible_list_range(st.entries.len(), tab.scroll, list_r.h, ROW_H);
    p.clip(list_r);
    for idx in start..end {
        let entry = &st.entries[idx];
        let y = list_r.y + idx as f32 * ROW_H - tab.scroll;
        let row_r = rect(list_r.x + 8.0, y + 1.0, list_r.w - 16.0, ROW_H - 2.0);
        let selected = tab.selected.contains(&idx);
        let hovered = st.hover == Some(Hit::Entry(idx));
        if selected {
            p.fill(row_r, tokens::RADIUS_XS, c.accent.alpha(if c.dark { 0.25 } else { 0.18 }));
            p.stroke(row_r, tokens::RADIUS_XS, 1.0, c.accent.alpha(0.55));
        } else if hovered {
            p.fill(row_r, tokens::RADIUS_XS, c.card);
        }

        // Icon or cached bitmap.
        let cut = is_cut_entry(st, entry);
        let icon_r = rect(row_r.x + 10.0, row_r.cy() - 10.0, 20.0, 20.0);
        paint_entry_icon(p, st, entry, icon_r, 16.0, if cut { 0.48 } else { 1.0 });

        let name_box = rect(row_r.x + 38.0, row_r.y, (name_w - 46.0).max(60.0), row_r.h);
        if st.edit_mode == ActiveEdit::Rename(idx) {
            let er = name_box.inset(0.0, 3.0);
            p.fill(er, 6.0, c.card);
            p.stroke(er, 6.0, 1.5, c.accent);
            let ta = er.inset(6.0, 0.0);
            p.text(&st.edit_box.text, ta, TextStyle { size: 13.0, weight: 400, align: Align::Left, color: c.text, wrap: false });
            paint_caret(p, st.edit_box, ta, 13.0, c.accent);
        } else {
            let cloud_pad = if entry.cloud_only { 20.0 } else { 0.0 };
            p.text(
                &entry.name,
                rect(name_box.x, name_box.y, (name_box.w - cloud_pad).max(30.0), name_box.h),
                TextStyle { size: 13.0, weight: if entry.is_dir { 500 } else { 400 }, align: Align::Left, color: if entry.hidden { c.dim } else { c.text }, wrap: false },
            );
            if entry.cloud_only {
                p.icon(g::CLOUD, rect(name_box.right() - 18.0, name_box.y, 16.0, name_box.h), 12.0, c.accent);
            }
        }

        let date_str = fmt_date(entry.modified_utc);
        p.text(&date_str, rect(r.x + 18.0 + name_w, row_r.y, date_w - 8.0, row_r.h), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: false });
        let kind_str = if entry.is_dir { tr("Folder").into() } else { entry.kind_label() };
        p.text(&kind_str, rect(r.x + 18.0 + name_w + date_w, row_r.y, kind_w - 8.0, row_r.h), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: false });
        if !entry.is_dir {
            p.text(
                &fmt_bytes(entry.size),
                rect(r.x + 12.0 + name_w + date_w + kind_w, row_r.y, size_w - 14.0, row_r.h),
                TextStyle { size: 12.0, weight: 400, align: Align::Right, color: c.dim, wrap: false },
            );
        }
        out.spots.push((row_r, Hit::Entry(idx)));
    }
    p.unclip();
}

fn paint_grid(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let tab = st.tabs.current();
    let pad = 14.0;
    let (cw, ch) = st.view.cell_size();
    let inner = rect(r.x + pad, r.y + pad, (r.w - pad * 2.0).max(cw), (r.h - pad).max(ch));
    let (start, end, cols) = visible_grid_range(st.entries.len(), tab.scroll, inner.h, inner.w, cw, ch);
    let total_rows = st.entries.len().div_ceil(cols);
    out.content_h = total_rows as f32 * ch + pad * 2.0;

    if st.entries.is_empty() {
        p.text(tr("This folder is empty"), inner, TextStyle { size: 13.5, weight: 400, align: Align::Center, color: c.faint, wrap: false });
        return;
    }

    let thumb_h = (ch - 56.0).max(56.0);
    let glyph_sz = (thumb_h * 0.56).clamp(38.0, 88.0);
    for idx in start..end {
        let entry = &st.entries[idx];
        let col = idx % cols;
        let row = idx / cols;
        let cell = rect(inner.x + col as f32 * cw, inner.y + row as f32 * ch - tab.scroll, cw - 8.0, ch - 8.0);
        let selected = tab.selected.contains(&idx);
        let hovered = st.hover == Some(Hit::Entry(idx));
        let cut = is_cut_entry(st, entry);
        if selected {
            p.fill(cell, tokens::RADIUS_MD, c.accent.alpha(if c.dark { 0.24 } else { 0.16 }));
            p.stroke(cell, tokens::RADIUS_MD, 1.25, c.accent.alpha(0.65));
        } else if hovered {
            p.fill(cell, tokens::RADIUS_MD, c.card);
        }

        let thumb_r = rect(cell.x + 10.0, cell.y + 8.0, cell.w - 20.0, thumb_h);
        paint_entry_icon(p, st, entry, thumb_r, glyph_sz, if cut { 0.48 } else { 1.0 });
        if entry.cloud_only {
            p.icon(g::CLOUD, rect(cell.right() - 22.0, cell.y + 6.0, 16.0, 16.0), 12.0, c.accent);
        }

        let lbl_r = rect(cell.x + 6.0, thumb_r.bottom() + 4.0, cell.w - 12.0, (cell.bottom() - thumb_r.bottom() - 6.0).max(28.0));
        if st.edit_mode == ActiveEdit::Rename(idx) {
            p.fill(lbl_r, 6.0, c.card);
            p.stroke(lbl_r, 6.0, 1.5, c.accent);
            let ta = lbl_r.inset(4.0, 0.0);
            p.text(&st.edit_box.text, ta, TextStyle { size: 11.5, weight: 400, align: Align::Center, color: c.text, wrap: false });
        } else {
            let txt_col = if cut || entry.hidden { c.dim } else { c.text };
            p.text(&entry.name, lbl_r, TextStyle { size: 11.5, weight: 400, align: Align::Center, color: txt_col, wrap: true });
        }
        out.spots.push((cell, Hit::Entry(idx)));
    }
}

fn paint_compact_list(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let tab = st.tabs.current();
    let pad = 10.0;
    let (cw, ch) = ViewMode::List.cell_size();
    let inner = rect(r.x + pad, r.y + pad, (r.w - pad * 2.0).max(cw), (r.h - pad).max(ch));
    let (start, end, cols) = visible_grid_range(st.entries.len(), tab.scroll, inner.h, inner.w, cw, ch);
    let total_rows = st.entries.len().div_ceil(cols);
    out.content_h = total_rows as f32 * ch + pad * 2.0;
    for idx in start..end {
        let entry = &st.entries[idx];
        let col = idx % cols;
        let row = idx / cols;
        let cell = rect(inner.x + col as f32 * cw, inner.y + row as f32 * ch - tab.scroll, cw - 6.0, ch - 3.0);
        let selected = tab.selected.contains(&idx);
        let hovered = st.hover == Some(Hit::Entry(idx));
        let cut = is_cut_entry(st, entry);
        if selected {
            p.fill(cell, tokens::RADIUS_XS, c.accent.alpha(if c.dark { 0.25 } else { 0.18 }));
        } else if hovered {
            p.fill(cell, tokens::RADIUS_XS, c.card);
        }
        paint_entry_icon(p, st, entry, rect(cell.x + 6.0, cell.cy() - 9.0, 18.0, 18.0), 14.0, if cut { 0.48 } else { 1.0 });
        p.text(
            &entry.name,
            rect(cell.x + 28.0, cell.y, cell.w - 34.0, cell.h),
            TextStyle { size: 12.0, weight: if entry.is_dir { 500 } else { 400 }, align: Align::Left, color: if cut || entry.hidden { c.dim } else { c.text }, wrap: false },
        );
        out.spots.push((cell, Hit::Entry(idx)));
    }
}

fn paint_tiles(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let tab = st.tabs.current();
    let pad = 12.0;
    let (cw, ch) = ViewMode::Tiles.cell_size();
    let inner = rect(r.x + pad, r.y + pad, (r.w - pad * 2.0).max(cw), (r.h - pad).max(ch));
    let (start, end, cols) = visible_grid_range(st.entries.len(), tab.scroll, inner.h, inner.w, cw, ch);
    let total_rows = st.entries.len().div_ceil(cols);
    out.content_h = total_rows as f32 * ch + pad * 2.0;
    for idx in start..end {
        let entry = &st.entries[idx];
        let col = idx % cols;
        let row = idx / cols;
        let cell = rect(inner.x + col as f32 * cw, inner.y + row as f32 * ch - tab.scroll, cw - 8.0, ch - 6.0);
        let selected = tab.selected.contains(&idx);
        let hovered = st.hover == Some(Hit::Entry(idx));
        let cut = is_cut_entry(st, entry);
        if selected {
            p.fill(cell, tokens::RADIUS_SM, c.accent.alpha(if c.dark { 0.24 } else { 0.16 }));
            p.stroke(cell, tokens::RADIUS_SM, 1.0, c.accent.alpha(0.6));
        } else if hovered {
            p.fill(cell, tokens::RADIUS_SM, c.card);
        }
        paint_entry_icon(p, st, entry, rect(cell.x + 8.0, cell.cy() - 24.0, 48.0, 48.0), 34.0, if cut { 0.48 } else { 1.0 });
        let tx = cell.x + 64.0;
        let tw = (cell.w - 72.0).max(40.0);
        p.text(&entry.name, rect(tx, cell.y + 8.0, tw, 18.0), TextStyle { size: 12.5, weight: 500, align: Align::Left, color: if cut || entry.hidden { c.dim } else { c.text }, wrap: false });
        let kind = if entry.is_dir { tr("Folder").into() } else { entry.kind_label() };
        p.text(&kind, rect(tx, cell.y + 26.0, tw, 16.0), TextStyle { size: 11.0, weight: 400, align: Align::Left, color: c.dim, wrap: false });
        if !entry.is_dir {
            p.text(&fmt_bytes(entry.size), rect(tx, cell.y + 42.0, tw, 15.0), TextStyle { size: 11.0, weight: 400, align: Align::Left, color: c.faint, wrap: false });
        }
        out.spots.push((cell, Hit::Entry(idx)));
    }
}

fn paint_preview_pane(p: &mut Painter, st: &UiState<'_>, r: Rect, out: &mut FrameOut) {
    let c = st.pal;
    let a = r.inset(14.0, 14.0);
    let sel = st.tabs.current().selected.first().and_then(|&i| st.entries.get(i));
    let Some(entry) = sel else {
        p.text(tr("Select an item to preview"), a, TextStyle { size: 12.5, weight: 400, align: Align::Center, color: c.faint, wrap: true });
        return;
    };
    let thumb_box = rect(a.x, a.y, a.w, 164.0);
    p.fill(thumb_box, tokens::RADIUS_MD, c.card);
    paint_entry_icon(p, st, entry, thumb_box.inset(10.0, 10.0), 56.0, 1.0);
    let mut y = thumb_box.bottom() + 12.0;
    p.text(&entry.name, rect(a.x, y, a.w, 36.0), TextStyle { size: 13.5, weight: 600, align: Align::Left, color: c.text, wrap: true });
    y += 40.0;
    let meta = [
        (tr("Type"), if entry.is_dir { tr("Folder").to_string() } else { entry.kind_label() }),
        (tr("Size"), if entry.is_dir { "—".into() } else { fmt_bytes(entry.size) }),
        (tr("Date modified"), fmt_date(entry.modified_utc)),
    ];
    for (k, v) in meta {
        p.text(k, rect(a.x, y, a.w, 15.0), TextStyle { size: 11.0, weight: 600, align: Align::Left, color: c.dim, wrap: false });
        p.text(&v, rect(a.x, y + 15.0, a.w, 18.0), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.text, wrap: false });
        y += 38.0;
    }
    let prop_btn = rect(a.x, (y + 6.0).min(a.bottom() - 32.0), a.w, 30.0);
    p.fill(prop_btn, tokens::RADIUS_XS, c.accent.alpha(0.20));
    p.text(tr("Properties"), prop_btn, TextStyle { size: 12.0, weight: 600, align: Align::Center, color: c.text, wrap: false });
    out.spots.push((prop_btn, Hit::CmdProperties));
}

fn is_cut_entry(st: &UiState<'_>, entry: &FileEntry) -> bool {
    st.cut_paths.iter().any(|p| p.eq_ignore_ascii_case(&entry.path))
}

fn paint_entry_icon(p: &mut Painter, st: &UiState<'_>, entry: &FileEntry, r: Rect, glyph_size: f32, opacity: f32) {
    let c = st.pal;
    if let Some(Some(bmp)) = st.thumbs.get(&entry.path) {
        let aspect = bmp.w as f32 / bmp.h.max(1) as f32;
        let (dw, dh) = if r.w / r.h.max(1.0) > aspect { (r.h * aspect, r.h) } else { (r.w, r.w / aspect.max(0.01)) };
        let dst = r.center(dw.min(r.w), dh.min(r.h));
        let radius = if entry.is_dir {
            0.0
        } else if glyph_size > 24.0 {
            6.0
        } else {
            3.0
        };
        p.image(bmp, dst, radius, opacity);
    } else {
        let (gl, col) = if entry.is_dir {
            (g::FOLDER, c.accent)
        } else if entry.ext == "zip" {
            (g::ZIP, c.warn)
        } else if matches!(entry.ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
            (g::PICTURE, c.good)
        } else if matches!(entry.ext.as_str(), "mp4" | "mkv" | "mov" | "avi" | "webm") {
            (g::VIDEO, c.accent)
        } else if matches!(entry.ext.as_str(), "mp3" | "wav" | "flac" | "m4a") {
            (g::MUSIC, c.accent)
        } else {
            (g::FILE, c.dim)
        };
        p.icon(gl, r, glyph_size, col.alpha(col.a * opacity));
    }
}

fn paint_status(p: &mut Painter, st: &UiState<'_>, r: Rect) {
    let c = st.pal;
    let tab = st.tabs.current();
    let count = st.entries.len();
    let sel = tab.selected.len();
    let sel_bytes: u64 = tab.selected.iter().filter_map(|&i| st.entries.get(i)).filter(|e| !e.is_dir).map(|e| e.size).sum();
    let mut left = format!("{count} {}", tr("items"));
    if sel > 0 {
        left.push_str(&format!("  ·  {sel} {}", tr("selected")));
        if sel_bytes > 0 {
            left.push_str(&format!(" ({})", fmt_bytes(sel_bytes)));
        }
    }
    if let Some(d_letter) = tab.path.chars().next().filter(|_| tab.path.as_bytes().get(1) == Some(&b':')) {
        if let Some(drv) = st.drives.iter().find(|d| d.letter.eq_ignore_ascii_case(&d_letter)) {
            left.push_str(&format!("  ·  {} {}", fmt_bytes(drv.free), tr("free")));
        }
    }
    p.text(&left, rect(r.x + 14.0, r.y, r.w * 0.68, r.h), TextStyle { size: 11.5, weight: 400, align: Align::Left, color: c.dim, wrap: false });
    let right_msg = if st.status_msg.is_empty() { tr(st.view.label_key()) } else { st.status_msg };
    p.text(right_msg, rect(r.x + r.w * 0.65, r.y, r.w * 0.35 - 14.0, r.h), TextStyle { size: 11.5, weight: 500, align: Align::Right, color: c.accent, wrap: false });
}

/// Computes the size and item list of the Iris Reveal context menu (`right click.mp4` 4-button top row + real Windows `New` icons + Windows fallback).
pub fn menu_layout(menu: &ContextMenuState) -> (f32, f32, Vec<MenuItem>) {
    let mut items = Vec::new();
    if let Some(path) = &menu.target_path {
        let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        items.push(MenuItem::Action(g::EYE, None, tr("QuickView").into(), MenuAct::QuickView, false));
        items.push(MenuItem::Action(g::FOLDER, None, tr("Open").into(), MenuAct::Open, false));
        if !menu.target_is_dir && matches!(ext.as_str(), "exe" | "lnk" | "bat" | "cmd" | "msi") {
            items.push(MenuItem::Action(g::SHIELD, None, tr("Run as administrator").into(), MenuAct::RunAdmin(path.clone()), false));
        }
        if !menu.target_is_dir {
            items.push(MenuItem::Action(g::MORE, None, tr("Open with…").into(), MenuAct::OpenWith(path.clone()), false));
        }
        if menu.target_is_dir {
            items.push(MenuItem::Action(g::ADD, None, tr("Open in new tab").into(), MenuAct::OpenNewTab, false));
            items.push(MenuItem::Action(g::FOLDER, None, tr("Open in new window").into(), MenuAct::OpenNewWindow(path.clone()), false));
            items.push(MenuItem::Action(
                if menu.is_pinned { g::UNPIN } else { g::PIN },
                None,
                if menu.is_pinned { tr("Unpin from Quick access") } else { tr("Pin to Quick access") }.into(),
                MenuAct::PinToggle(path.clone()),
                false,
            ));
            items.push(MenuItem::Action(g::TERMINAL, None, tr("Open in Terminal").into(), MenuAct::TerminalHere(path.clone()), false));
        }
        if !menu.editors.is_empty() {
            for (lbl, exe) in &menu.editors {
                items.push(MenuItem::Action(g::TERMINAL, None, tr(lbl).into(), MenuAct::OpenInEditor { exe: exe.clone(), target: path.clone() }, false));
            }
        }
        items.push(MenuItem::Sep);
        items.push(MenuItem::Action(g::ZIP, None, tr("Compress to ZIP").into(), MenuAct::CompressZip, false));
        if menu.is_zip {
            items.push(MenuItem::Action(g::ZIP, None, tr("Extract here").into(), MenuAct::ExtractZip(path.clone()), false));
        }
        items.push(MenuItem::Action(g::COPY, None, tr("Copy the path").into(), MenuAct::CopyPath(path.clone()), false));
        items.push(MenuItem::Action(g::INFO, None, tr("Properties").into(), MenuAct::Properties(path.clone()), false));
    } else {
        items.push(MenuItem::Action(g::PASTE, None, tr("Paste").into(), MenuAct::Paste, false));
        items.push(MenuItem::Action(g::FOLDER, Some("dir".into()), tr("New folder").into(), MenuAct::NewFolder, false));
        for (idx, sn) in menu.shell_new.iter().take(6).enumerate() {
            items.push(MenuItem::Action(g::FILE, Some(sn.ext.clone()), format!("{}: {}", tr("New"), sn.label), MenuAct::NewShell(idx), false));
        }
        items.push(MenuItem::Sep);
        items.push(MenuItem::Action(g::TERMINAL, None, tr("Open in Terminal").into(), MenuAct::TerminalHere(menu.current_dir.clone()), false));
        for (lbl, exe) in &menu.editors {
            items.push(MenuItem::Action(g::TERMINAL, None, tr(lbl).into(), MenuAct::OpenInEditor { exe: exe.clone(), target: menu.current_dir.clone() }, false));
        }
        if !menu.current_dir.is_empty() && !menu.current_dir.starts_with("balam://") {
            items.push(MenuItem::Action(g::INFO, None, tr("Properties").into(), MenuAct::Properties(menu.current_dir.clone()), false));
        }
    }

    // Legacy third-party shell extensions (Git, VLC, AnyCode, etc.) stay cleanly under "More options (Windows)"
    // just like native Windows 11 Explorer.
    let more_target = menu.target_path.as_deref().unwrap_or(&menu.current_dir);
    if !more_target.is_empty() && !more_target.starts_with("balam://") {
        items.push(MenuItem::Sep);
        items.push(MenuItem::Action(g::MORE, None, tr("More options (Windows)").into(), MenuAct::MoreWindows(more_target.to_string()), false));
    }

    let has_quick = menu.target_path.is_some();
    let w = if has_quick { 268.0 } else { 256.0 };
    let mut h = 16.0;
    if has_quick {
        h += 60.0 + 9.0;
    }
    for it in &items {
        h += match it {
            MenuItem::Sep => 9.0,
            MenuItem::Action(..) => 34.0,
        };
    }
    (w, h, items)
}

pub enum MenuItem {
    Sep,
    Action(char, Option<String>, String, MenuAct, bool),
}

pub fn paint_context_menu(p: &mut Painter, pal: Palette, menu: &ContextMenuState, hover: Option<&MenuAct>) -> Vec<(Rect, MenuAct)> {
    let (w, h, items) = menu_layout(menu);
    let mut a = rect(8.0, 8.0, w - 16.0, h - 16.0);
    let mut spots = Vec::new();

    // 4-button top quick row (`Cut | Copy | Rename | Delete`) matching `right click.mp4`.
    if menu.target_path.is_some() {
        let qrow = a.cut_top(58.0);
        let cols = qrow.columns(4, 4.0);
        let quicks =
            [(g::CUT, tr("Cut"), MenuAct::Cut, false), (g::COPY, tr("Copy"), MenuAct::Copy, false), (g::EDIT, tr("Rename"), MenuAct::Rename, false), (g::TRASH, tr("Delete"), MenuAct::Delete, true)];
        for ((gl, lbl, act, bad), cr) in quicks.into_iter().zip(cols) {
            let hov = hover == Some(&act);
            p.fill(cr, tokens::RADIUS_SM, if hov { pal.accent.alpha(0.22) } else { pal.card });
            let col = if bad { pal.bad } else { pal.text };
            p.icon(gl, rect(cr.x, cr.y + 8.0, cr.w, 20.0), 15.0, col);
            p.text(lbl, rect(cr.x + 2.0, cr.y + 32.0, cr.w - 4.0, 18.0), TextStyle { size: 10.5, weight: 500, align: Align::Center, color: col, wrap: false });
            spots.push((cr, act));
        }
        let sep = a.cut_top(9.0);
        p.fill(rect(sep.x + 4.0, sep.cy(), sep.w - 8.0, 1.0), 0.0, pal.line);
    }

    for it in items {
        match it {
            MenuItem::Sep => {
                let sep = a.cut_top(9.0);
                p.fill(rect(sep.x + 6.0, sep.cy(), sep.w - 12.0, 1.0), 0.0, pal.line);
            }
            MenuItem::Action(gl, icon_ext, label, act, bad) => {
                let rr = a.cut_top(34.0);
                if hover == Some(&act) {
                    p.fill(rr, tokens::RADIUS_XS, pal.accent.alpha(if pal.dark { 0.22 } else { 0.16 }));
                }
                let col = if bad { pal.bad } else { pal.text };
                if let Some(bmp) = icon_ext.as_deref().and_then(|k| menu.new_icons.get(k)) {
                    p.image(bmp, rect(rr.x + 11.0, rr.cy() - 8.0, 16.0, 16.0), 2.0, 1.0);
                } else {
                    p.icon(gl, rect(rr.x + 10.0, rr.y, 18.0, rr.h), 13.5, if bad { pal.bad } else { pal.dim });
                }
                p.text(&label, rect(rr.x + 36.0, rr.y, rr.w - 44.0, rr.h), TextStyle { size: 12.5, weight: 400, align: Align::Left, color: col, wrap: false });
                spots.push((rr, act));
            }
        }
    }
    spots
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuickHit {
    Close,
    OpenExternal,
    ToggleAudio,
}

pub fn quickview_size(win_w: f32, win_h: f32) -> (f32, f32) {
    ((win_w * 0.68).clamp(440.0, 760.0), (win_h * 0.72).clamp(320.0, 560.0))
}

pub fn paint_quickview(p: &mut Painter, pal: Palette, qv: &QuickViewState, bmp: Option<&Rc<Bitmap>>, w: f32, h: f32) -> Vec<(Rect, QuickHit)> {
    let mut spots = Vec::new();
    let mut a = rect(18.0, 14.0, w - 36.0, h - 28.0);
    let mut top = a.cut_top(36.0);
    let close_r = top.cut_right(32.0).center(30.0, 30.0);
    p.fill(close_r, tokens::RADIUS_XS, pal.card);
    p.icon(g::CLOSE, close_r, 12.0, pal.text);
    spots.push((close_r, QuickHit::Close));
    top.cut_right(8.0);
    let open_r = top.cut_right(82.0).center(82.0, 30.0);
    p.fill(open_r, tokens::RADIUS_XS, pal.accent.alpha(0.24));
    p.text(tr("Open"), open_r, TextStyle { size: 12.5, weight: 600, align: Align::Center, color: pal.text, wrap: false });
    spots.push((open_r, QuickHit::OpenExternal));

    p.text(&qv.entry.name, rect(top.x, top.y, top.w - 8.0, 20.0), TextStyle { size: 14.5, weight: 600, align: Align::Left, color: pal.text, wrap: false });
    let sub = format!("{} · {}", qv.entry.kind_label(), fmt_bytes(qv.entry.size));
    p.text(&sub, rect(top.x, top.y + 20.0, top.w - 8.0, 16.0), TextStyle { size: 11.5, weight: 400, align: Align::Left, color: pal.dim, wrap: false });
    a.cut_top(10.0);
    p.fill(rect(a.x, a.y - 4.0, a.w, 1.0), 0.0, pal.line);

    let body = a;
    p.fill(body, tokens::RADIUS_MD, pal.solid.alpha(if pal.dark { 0.72 } else { 0.78 }));
    p.stroke(body, tokens::RADIUS_MD, 1.0, pal.line);
    match &qv.content {
        QuickContent::Image(_) => {
            if let Some(b) = bmp {
                let inner = body.inset(12.0, 12.0);
                let aspect = b.w as f32 / b.h.max(1) as f32;
                let (dw, dh) = if inner.w / inner.h.max(1.0) > aspect { (inner.h * aspect, inner.h) } else { (inner.w, inner.w / aspect.max(0.01)) };
                p.image(b, inner.center(dw, dh), tokens::RADIUS_SM, 1.0);
            }
        }
        QuickContent::Text { lines, truncated } => {
            let inner = body.inset(14.0, 12.0);
            p.clip(inner);
            let line_h = 19.0;
            let (s, e) = visible_list_range(lines.len(), qv.scroll, inner.h, line_h);
            for (i, line) in lines.iter().enumerate().take(e).skip(s) {
                let y = inner.y + i as f32 * line_h - qv.scroll;
                p.text(&format!("{:>4}  ", i + 1), rect(inner.x, y, 40.0, line_h), TextStyle { size: 11.5, weight: 400, align: Align::Right, color: pal.faint, wrap: false });
                p.text(line, rect(inner.x + 44.0, y, inner.w - 44.0, line_h), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: pal.text, wrap: false });
            }
            p.unclip();
            if *truncated {
                let badge = rect(body.right() - 180.0, body.bottom() - 26.0, 170.0, 20.0);
                p.fill(badge, 6.0, pal.warn.alpha(0.24));
                p.text(tr("Preview capped at 512 KB"), badge, TextStyle { size: 10.5, weight: 600, align: Align::Center, color: pal.text, wrap: false });
            }
        }
        QuickContent::Audio { playing } => {
            let btn = body.center(130.0, 44.0);
            p.icon(g::MUSIC, rect(body.cx() - 26.0, btn.y - 68.0, 52.0, 52.0), 40.0, pal.accent);
            p.fill(btn, tokens::RADIUS_MD, pal.accent.alpha(0.28));
            p.icon(if *playing { g::PAUSE } else { g::PLAY }, rect(btn.x + 16.0, btn.y, 20.0, btn.h), 15.0, pal.text);
            p.text(
                if *playing { tr("Pause") } else { tr("Play") },
                rect(btn.x + 40.0, btn.y, btn.w - 48.0, btn.h),
                TextStyle { size: 13.5, weight: 600, align: Align::Left, color: pal.text, wrap: false },
            );
            spots.push((btn, QuickHit::ToggleAudio));
        }
        QuickContent::Meta { note } => {
            p.icon(if qv.entry.cloud_only { g::CLOUD } else { g::FILE }, rect(body.cx() - 24.0, body.cy() - 48.0, 48.0, 48.0), 38.0, pal.accent);
            p.text(note, rect(body.x + 20.0, body.cy() + 10.0, body.w - 40.0, 24.0), TextStyle { size: 13.5, weight: 500, align: Align::Center, color: pal.dim, wrap: false });
        }
    }
    spots
}

fn paint_caret(p: &mut Painter, tb: &TextBox, area: Rect, size: f32, col: Color) {
    let prefix: String = tb.text.chars().take(tb.caret).collect();
    let dx = p.measure(&prefix, size, 400).min(area.w - 2.0);
    p.fill(rect(area.x + dx, area.cy() - size * 0.65, 1.5, size * 1.3), 0.75, col);
}

pub fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let v = b as f64;
    if v >= TB {
        format!("{:.1} TB", v / TB)
    } else if v >= GB {
        format!("{:.1} GB", v / GB)
    } else if v >= MB {
        format!("{:.1} MB", v / MB)
    } else if v >= KB {
        format!("{:.0} KB", v / KB)
    } else {
        format!("{b} B")
    }
}

pub fn fmt_date(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return String::new();
    }
    let d = Date::of(unix_secs);
    let mins = (unix_secs.rem_euclid(86_400)) / 60;
    format!("{:04}-{:02}-{:02} {}", d.y, d.m, d.d, clock(mins, true))
}
