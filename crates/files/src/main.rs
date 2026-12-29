//! `balam-files.exe` — Independent ultralight Liquid Glass File Manager for Windows 11.
//! Zero WebView2, zero Electron, zero DLL injection; `0%` CPU idle (`GetMessageW`) and `0 MB` RAM when closed.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod context_menu;
mod fs_ops;
mod quickview;
mod render;
mod ui;
mod window;

use crate::fs_ops::{DirWatcher, DriveInfo, RecycleItem, ThumbLoader, UndoAction, UserFolder};
use crate::quickview::{QuickContent, QuickViewState};
use crate::ui::{ActiveEdit, ContextMenuState, FrameOut, Hit, MenuAct, QuickHit, UiState};
use crate::window::{MouseBtn, WinEvent};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::{Color, GlassFinish, Palette};
use smooth_core::config::{Config, Glass as CfgGlass, MotionSpeed, MotionStyle, Theme};
use smooth_core::edit::{Move, TextBox};
use smooth_core::files_model::{sort_entries, FileEntry, FilesPrefs, SortColumn, SortDir, TabManager, RECYCLE_BIN, THIS_PC};
use smooth_core::i18n::tr;
use smooth_core::{rect, tokens};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, PeekMessageW, PostMessageW, TranslateMessage, MSG, PM_REMOVE, WM_QUIT};
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

enum BgMsg {
    DirChanged,
    ConfigChanged,
    Thumb(String, Option<Pixels>),
    OpDone(Option<UndoAction>, String),
    RecycleRefreshed((u64, u64)),
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("balam-files {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.first().is_some_and(|a| a == "--render") {
        if let Err(e) = render::run(&args[1..]) {
            eprintln!("render error: {e}");
            std::process::exit(1);
        }
        return;
    }
    let (start_path, select_file) = parse_launch_target(&args);
    if let Err(e) = run_app(start_path, select_file) {
        let msg = format!("balam-files error: {e}\n");
        let _ = std::fs::write(os::util::data_dir().join("crash-files.txt"), msg.as_bytes());
        eprintln!("{msg}");
        std::process::exit(1);
    }
}

/// Parses Explorer-compatible CLI arguments (`<dir>`, `<file>`, `/select,"<file>"`,
/// `shell:RecycleBinFolder`, `shell:MyComputerFolder`) into `(directory_to_open, optional_selected_path)`.
fn parse_launch_target(args: &[String]) -> (Option<String>, Option<String>) {
    if args.is_empty() {
        return (None, None);
    }
    let joined = args.join(" ");
    let trimmed = joined.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("recyclebinfolder") || lower.contains("645ff040-5081-101b-9f08-00aa002f954e") {
        return (Some(RECYCLE_BIN.into()), None);
    }
    if lower.contains("mycomputerfolder") || lower.contains("20d04fe0-3aea-1069-a2d8-08002b30309d") {
        return (Some(THIS_PC.into()), None);
    }
    if let Some(rest) = lower.strip_prefix("/select,").map(|_| trimmed[8..].trim()) {
        let clean = rest.trim_matches('"').trim();
        if !clean.is_empty() {
            let p = Path::new(clean);
            let dir = p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|| clean.to_string());
            return (Some(dir), Some(clean.to_string()));
        }
    }
    let first = args[0].trim().trim_matches('"');
    if first.is_empty() {
        return (None, None);
    }
    if first.eq_ignore_ascii_case(THIS_PC) || first.eq_ignore_ascii_case(RECYCLE_BIN) {
        return (Some(first.to_string()), None);
    }
    let p = Path::new(first);
    if p.is_file() {
        let dir = p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|| first.to_string());
        return (Some(dir), Some(first.to_string()));
    }
    (Some(first.to_string()), None)
}

struct App {
    hwnd: HWND,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    bg_glass: Glass,
    main_layer: Layer,
    menu_glass: Option<Glass>,
    menu_layer: Option<Layer>,
    menu_origin: (f32, f32),
    menu_rect: smooth_core::Rect,
    menu_spots: Vec<(smooth_core::Rect, MenuAct)>,
    menu_hover: Option<MenuAct>,
    qv_glass: Option<Glass>,
    qv_layer: Option<Layer>,
    qv_rect: smooth_core::Rect,
    qv_spots: Vec<(smooth_core::Rect, QuickHit)>,

    style: GlassStyle,
    cfg: Config,
    pal: Palette,
    motion: Motion,
    prefs: FilesPrefs,
    scale: f32,
    w_px: i32,
    h_px: i32,

    tabs: TabManager,
    sort_col: SortColumn,
    sort_dir: SortDir,
    raw_entries: Vec<FileEntry>,
    entries: Vec<FileEntry>,
    drives: Vec<DriveInfo>,
    folders: Vec<UserFolder>,
    recycle_info: (u64, u64),
    recycle_items: Vec<RecycleItem>,
    hover: Option<Hit>,
    edit_mode: ActiveEdit,
    edit_box: TextBox,
    status_msg: String,
    frame: FrameOut,

    menu: Option<ContextMenuState>,
    qv: Option<QuickViewState>,
    qv_bitmap: Option<Rc<Bitmap>>,
    undo: Vec<UndoAction>,
    cut_paths: Vec<String>,
    shell_new: Vec<os::shell_new::ShellNewItem>,
    lasso_start: Option<(f32, f32)>,
    lasso_rect: Option<smooth_core::Rect>,
    drag_paths: Option<(Vec<String>, f32, f32)>,
    drag_pos: Option<(f32, f32)>,
    editors: Vec<(&'static str, String)>,

    thumbs: HashMap<String, Option<Rc<Bitmap>>>,
    /// Tracks `(size, modified_utc, want_thumb, thumb_px)` per cached thumbnail so finished copies
    /// and view-mode switches always re-decode real video/folder thumbnails instead of keeping stale icons.
    thumb_stamps: HashMap<String, (u64, i64, bool, i32)>,
    new_icons: HashMap<String, Rc<Bitmap>>,
    loader: ThumbLoader,
    watcher: Option<DirWatcher>,
    tx: Sender<BgMsg>,
    rx: Receiver<BgMsg>,
    dirty: bool,
}

fn wake_window(raw_hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(raw_hwnd as _)), window::WAKE, WPARAM(0), LPARAM(0));
    }
}

fn run_app(initial_arg: Option<String>, select_file: Option<String>) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Must stay alive for the entire lifetime of the UI thread (see docs/DESIGN.md).
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };

    let prefs = fs_ops::load_prefs();
    let init_w = if prefs.width >= 760 { prefs.width } else { 1120 };
    let init_h = if prefs.height >= 500 { prefs.height } else { 700 };
    let hwnd = window::create(init_w, init_h)?;
    let raw_hwnd = hwnd.0 as isize;
    let scale = window::scale_of(hwnd);
    let (w_px, h_px) = window::client_size(hwnd);

    let gfx = Gfx::new()?;
    let cfg = Config::load(&os::util::data_dir().join("config.toml"));
    let (pal, motion) = apply_config(&gfx, &cfg);

    let target = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
    let root = gfx.compositor.CreateContainerVisual()?;
    target.SetRoot(&root)?;

    let backdrop = resolve_backdrop(&cfg);
    let shadow_strength = if !cfg.look.shadow {
        0.0
    } else if pal.dark {
        0.45
    } else {
        0.30
    };
    let style = GlassStyle::new(&gfx, backdrop, scale, shadow_strength, pal.finish)?;

    let bg_glass = Glass::new(&gfx, (w_px as f32, h_px as f32))?;
    bg_glass.style(&style, &pal)?;
    bg_glass.set_anchor(0.0, 0.0)?;
    bg_glass.move_to(Shape { rect: rect(0.0, 0.0, w_px as f32, h_px as f32), radius: 0.0 }, None)?;
    bg_glass.show()?;
    let main_layer = gfx.layer()?;
    bg_glass.content.Children()?.InsertAtTop(&main_layer.visual)?;
    root.Children()?.InsertAtTop(&bg_glass.root)?;

    let (tx, rx) = channel();
    let tx_thumb = tx.clone();
    let loader = ThumbLoader::new(move |path, px| {
        let _ = tx_thumb.send(BgMsg::Thumb(path, px));
        wake_window(raw_hwnd);
    });
    let tx_cfg = tx.clone();
    fs_ops::watch_config(move || {
        let _ = tx_cfg.send(BgMsg::ConfigChanged);
        wake_window(raw_hwnd);
    });

    let start_path = initial_arg
        .filter(|p| !p.trim().is_empty() && (Path::new(p).exists() || p.eq_ignore_ascii_case(THIS_PC) || p.eq_ignore_ascii_case(RECYCLE_BIN)))
        .or_else(|| os::util::desktop_dir().map(|p| p.to_string_lossy().into_owned()))
        .or_else(|| std::env::var_os("USERPROFILE").map(|u| Path::new(&u).to_string_lossy().into_owned()))
        .unwrap_or_else(|| THIS_PC.into());

    let mut app = App {
        hwnd,
        gfx,
        _target: target,
        root,
        bg_glass,
        main_layer,
        menu_glass: None,
        menu_layer: None,
        menu_origin: (0.0, 0.0),
        menu_rect: rect(0.0, 0.0, 0.0, 0.0),
        menu_spots: vec![],
        menu_hover: None,
        qv_glass: None,
        qv_layer: None,
        qv_rect: rect(0.0, 0.0, 0.0, 0.0),
        qv_spots: vec![],
        style,
        cfg,
        pal,
        motion,
        prefs,
        scale,
        w_px,
        h_px,
        tabs: TabManager::new(start_path),
        sort_col: SortColumn::Name,
        sort_dir: SortDir::Asc,
        raw_entries: vec![],
        entries: vec![],
        drives: fs_ops::list_drives(),
        folders: fs_ops::user_folders(),
        recycle_info: fs_ops::recycle_bin_info(),
        recycle_items: Vec::new(),
        hover: None,
        edit_mode: ActiveEdit::None,
        edit_box: TextBox::default(),
        status_msg: String::new(),
        frame: FrameOut::default(),
        menu: None,
        qv: None,
        qv_bitmap: None,
        undo: vec![],
        cut_paths: vec![],
        shell_new: os::shell_new::discover_shell_new(),
        lasso_start: None,
        lasso_rect: None,
        drag_paths: None,
        drag_pos: None,
        editors: os::shell_new::dev_editors(),
        thumbs: HashMap::new(),
        thumb_stamps: HashMap::new(),
        new_icons: HashMap::new(),
        loader,
        watcher: None,
        tx,
        rx,
        dirty: true,
    };

    app.reload_dir();
    if let Some(target) = select_file {
        if let Some(pos) = app.entries.iter().position(|e| e.path.eq_ignore_ascii_case(&target)) {
            app.tabs.current_mut().selected = vec![pos];
            app.tabs.current_mut().anchor = Some(pos);
        }
    }
    app.paint()?;
    app.gfx.trim();
    os::util::give_back();

    let mut quit = false;
    while !quit {
        unsafe {
            let mut m = MSG::default();
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                break;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    quit = true;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        while let Some(ev) = window::next_event() {
            if matches!(ev, WinEvent::Close) {
                quit = true;
                break;
            }
            app.handle_event(ev);
        }
        let mut got_bg = false;
        while let Ok(msg) = app.rx.try_recv() {
            app.handle_bg(msg);
            got_bg = true;
        }
        if app.dirty && !quit {
            let _ = app.paint();
            app.dirty = false;
            if got_bg {
                app.gfx.trim();
                os::util::give_back();
            }
        }
    }

    quickview::stop_audio();
    app.prefs.width = app.w_px;
    app.prefs.height = app.h_px;
    fs_ops::save_prefs(&app.prefs);
    Ok(())
}

fn apply_config(gfx: &Gfx, cfg: &Config) -> (Palette, Motion) {
    let look = os::util::system_look();
    smooth_core::i18n::set_language(smooth_core::i18n::resolve(&cfg.general.language, look.language));
    gfx.shared.set_locale(smooth_core::i18n::tag());
    gfx.shared.set_family(&cfg.look.font);
    let dark = if cfg.look.finish == GlassFinish::Obsidian {
        true
    } else {
        match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => look.dark,
        }
    };
    let accent = match cfg.look.accent.as_str() {
        "windows" => look.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
        s => Color::parse(s),
    }
    .unwrap_or_else(|| smooth_core::color::rgb(0x7aa2f7));
    let pal = Palette::with_finish(dark, accent, cfg.look.tint, cfg.look.finish);
    let motion = Motion {
        style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
        speed: match cfg.look.speed {
            MotionSpeed::Relaxed => Speed::Relaxed,
            MotionSpeed::Normal => Speed::Normal,
            MotionSpeed::Snappy => Speed::Snappy,
        },
        reduced: !look.animations,
    };
    (pal, motion)
}

fn resolve_backdrop(cfg: &Config) -> Backdrop {
    let look = os::util::system_look();
    let no_explorer = os::taskbar::explorer_bars().is_empty();
    if cfg.look.glass == CfgGlass::Solid || cfg.look.finish == GlassFinish::Obsidian || !os::util::win11() || !look.transparency || no_explorer {
        Backdrop::Solid
    } else {
        Backdrop::Live
    }
}

impl App {
    fn w_dip(&self) -> f32 {
        self.w_px as f32 / self.scale.max(0.5)
    }
    fn h_dip(&self) -> f32 {
        self.h_px as f32 / self.scale.max(0.5)
    }

    fn reload_dir(&mut self) {
        let path = self.tabs.current().path.clone();
        if path.eq_ignore_ascii_case(RECYCLE_BIN) {
            self.recycle_info = fs_ops::recycle_bin_info();
            self.recycle_items = fs_ops::list_recycle_items();
            self.raw_entries.clear();
            self.entries.clear();
        } else {
            match fs_ops::list_directory(&path, self.prefs.show_hidden) {
                Ok(mut list) => {
                    sort_entries(&mut list, self.sort_col, self.sort_dir);
                    self.raw_entries = list;
                    self.apply_search();
                }
                Err(e) => {
                    self.raw_entries.clear();
                    self.entries.clear();
                    self.status_msg = e;
                }
            }
        }
        // Keep RAM bounded: clear old directory thumbnails when switching folders.
        if self.thumbs.len() > 160 {
            self.thumbs.clear();
            self.thumb_stamps.clear();
        }
        let tx = self.tx.clone();
        let raw_hwnd = self.hwnd.0 as isize;
        self.watcher = DirWatcher::watch(&path, move || {
            let _ = tx.send(BgMsg::DirChanged);
            wake_window(raw_hwnd);
        });
        self.request_visible_thumbs();
        self.dirty = true;
        self.gfx.trim();
    }

    fn apply_search(&mut self) {
        let q = self.tabs.current().search.clone();
        self.entries = if q.trim().is_empty() {
            self.raw_entries.clone()
        } else {
            let mut found = fs_ops::search_files(&q, &self.raw_entries);
            sort_entries(&mut found, self.sort_col, self.sort_dir);
            found
        };
        let max_idx = self.entries.len();
        self.tabs.current_mut().selected.retain(|&i| i < max_idx);
        self.dirty = true;
    }

    fn request_visible_thumbs(&mut self) {
        let want_thumb = self.prefs.view.is_grid() || self.prefs.show_preview_pane;
        let thumb_px = if self.prefs.show_preview_pane { self.prefs.view.thumb_px().max(192) } else { self.prefs.view.thumb_px() };
        let max_req = if want_thumb { 48 } else { 32 };
        let (_, row_h) = self.prefs.view.cell_size();
        let start = (self.tabs.current().scroll / row_h.max(24.0)).floor().max(0.0) as usize;
        for entry in self.entries.iter().skip(start).take(max_req) {
            let stamp = (entry.size, entry.modified_utc, want_thumb, thumb_px);
            if self.thumb_stamps.get(&entry.path) != Some(&stamp) {
                self.thumb_stamps.insert(entry.path.clone(), stamp);
                self.thumbs.entry(entry.path.clone()).or_insert(None);
                self.loader.request(entry.path.clone(), entry.is_dir, entry.cloud_only, want_thumb, thumb_px);
            }
        }
    }

    fn restyle(&mut self) {
        let (pal, motion) = apply_config(&self.gfx, &self.cfg);
        self.pal = pal;
        self.motion = motion;
        let backdrop = resolve_backdrop(&self.cfg);
        let shadow_strength = if !self.cfg.look.shadow {
            0.0
        } else if pal.dark {
            0.45
        } else {
            0.30
        };
        if let Ok(st) = GlassStyle::new(&self.gfx, backdrop, self.scale, shadow_strength, pal.finish) {
            self.style = st;
            let _ = self.bg_glass.style(&self.style, &self.pal);
        }
        self.dirty = true;
    }

    fn paint(&mut self) -> Result<()> {
        let (w, h, scale) = (self.w_dip(), self.h_dip(), self.scale);
        let st = UiState {
            pal: self.pal,
            w,
            h,
            maximized: window::is_maximized(self.hwnd),
            tabs: &self.tabs,
            view: self.prefs.view,
            sort_col: self.sort_col,
            sort_dir: self.sort_dir,
            entries: &self.entries,
            drives: &self.drives,
            folders: &self.folders,
            pinned: &self.prefs.pinned,
            show_hidden: self.prefs.show_hidden,
            show_preview_pane: self.prefs.show_preview_pane,
            cut_paths: &self.cut_paths,
            lasso: self.lasso_rect,
            drag_ghost: self.drag_paths.as_ref().zip(self.drag_pos).map(|((p, _, _), (gx, gy))| (p.as_slice(), gx, gy)),
            recycle_info: self.recycle_info,
            recycle_items: &self.recycle_items,
            hover: self.hover.clone(),
            edit_mode: self.edit_mode,
            edit_box: &self.edit_box,
            status_msg: &self.status_msg,
            thumbs: &self.thumbs,
        };
        let mut frame = FrameOut::default();
        self.main_layer.paint(w, h, scale, |p| {
            frame = ui::paint_window(p, &st);
        })?;
        window::set_tab_drag_start_dip(frame.tab_end_x);
        self.frame = frame;

        if let (Some(menu), Some(layer)) = (&self.menu, &self.menu_layer) {
            let (mw, mh, _) = ui::menu_layout(menu);
            let pal = self.pal;
            let hover = self.menu_hover.clone();
            let mut spots = Vec::new();
            layer.paint(mw, mh, scale, |p| {
                spots = ui::paint_context_menu(p, pal, menu, hover.as_ref());
            })?;
            self.menu_spots = spots;
        }

        if let (Some(qv), Some(layer)) = (&self.qv, &self.qv_layer) {
            let (qw, qh) = (self.qv_rect.w, self.qv_rect.h);
            let pal = self.pal;
            let bmp = self.qv_bitmap.as_ref();
            let mut spots = Vec::new();
            layer.paint(qw, qh, scale, |p| {
                spots = ui::paint_quickview(p, pal, qv, bmp, qw, qh);
            })?;
            self.qv_spots = spots;
        }
        Ok(())
    }

    fn handle_bg(&mut self, msg: BgMsg) {
        match msg {
            BgMsg::DirChanged => {
                self.reload_dir();
            }
            BgMsg::ConfigChanged => {
                self.cfg = Config::load(&os::util::data_dir().join("config.toml"));
                self.restyle();
            }
            BgMsg::Thumb(path, px) => {
                if self.thumbs.len() > 220 {
                    self.thumbs.clear();
                    self.thumb_stamps.clear();
                }
                self.thumbs.insert(path, px.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty = true;
            }
            BgMsg::OpDone(undo, msg) => {
                if let Some(u) = undo {
                    self.undo.push(u);
                }
                self.status_msg = msg;
                // Invalidate thumbnails so newly pasted/extracted videos & folders decode fresh previews immediately.
                self.thumbs.clear();
                self.thumb_stamps.clear();
                self.reload_dir();
            }
            BgMsg::RecycleRefreshed(info) => {
                self.recycle_info = info;
                if self.tabs.current().path.eq_ignore_ascii_case(RECYCLE_BIN) {
                    self.recycle_items = fs_ops::list_recycle_items();
                }
                self.dirty = true;
            }
        }
    }

    fn handle_event(&mut self, ev: WinEvent) {
        match ev {
            WinEvent::Resize(w, h, sc) => {
                self.w_px = w.max(1);
                self.h_px = h.max(1);
                self.scale = sc.max(0.5);
                let _ = self.bg_glass.resize_overlay(self.w_px as f32, self.h_px as f32);
                let _ = self.bg_glass.move_to(Shape { rect: rect(0.0, 0.0, self.w_px as f32, self.h_px as f32), radius: 0.0 }, None);
                self.close_menu();
                self.dirty = true;
            }
            WinEvent::DeviceChange => {
                self.drives = fs_ops::list_drives();
                self.dirty = true;
            }
            WinEvent::ThemeChange => {
                self.restyle();
            }
            WinEvent::Move(x, y) => {
                if let Some((x0, y0)) = self.lasso_start {
                    let lx = x0.min(x);
                    let ly = y0.min(y);
                    let lr = rect(lx, ly, (x - x0).abs(), (y - y0).abs());
                    self.lasso_rect = Some(lr);
                    let mut picked = Vec::new();
                    for (sr, hit) in &self.frame.spots {
                        if let Hit::Entry(idx) = hit {
                            let intersects = sr.x < lr.right() && sr.right() > lr.x && sr.y < lr.bottom() && sr.bottom() > lr.y;
                            if intersects && !picked.contains(idx) {
                                picked.push(*idx);
                            }
                        }
                    }
                    self.tabs.current_mut().selected = picked;
                    self.dirty = true;
                    return;
                }
                if self.menu.is_some() {
                    let lx = x - self.menu_rect.x;
                    let ly = y - self.menu_rect.y;
                    let nh = self.menu_spots.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, a)| a.clone());
                    if nh != self.menu_hover {
                        self.menu_hover = nh;
                        self.dirty = true;
                    }
                    return;
                }
                if let Some((paths, sx, sy)) = &self.drag_paths {
                    if (x - sx).hypot(y - sy) > 8.0 {
                        // When dragged outside the window edge, launch native Windows OLE DoDragDrop so
                        // files drop seamlessly into Discord, WhatsApp, Brave, or video editors.
                        if x <= 4.0 || y <= 4.0 || x >= self.w_dip() - 4.0 || y >= self.h_dip() - 4.0 {
                            let drag_out = paths.clone();
                            self.drag_paths = None;
                            self.drag_pos = None;
                            self.dirty = true;
                            os::shell_new::start_shell_file_drag(self.hwnd.0 as isize, &drag_out);
                            return;
                        }
                        self.drag_pos = Some((x, y));
                        self.hover = self.frame.hit_at(x, y);
                        self.dirty = true;
                        return;
                    }
                }
                let nh = self.frame.hit_at(x, y);
                if nh != self.hover {
                    self.hover = nh;
                    self.dirty = true;
                }
            }
            WinEvent::Down(btn, x, y, dbl) => self.on_mouse_down(btn, x, y, dbl),
            WinEvent::Up(MouseBtn::Left, x, y) => {
                if self.lasso_start.take().is_some() {
                    self.lasso_rect = None;
                    self.dirty = true;
                }
                self.drag_pos = None;
                if let Some((paths, sx, sy)) = self.drag_paths.take() {
                    self.dirty = true;
                    if (x - sx).hypot(y - sy) > 10.0 {
                        let target_dir = match self.frame.hit_at(x, y) {
                            Some(Hit::Entry(idx)) => self.entries.get(idx).filter(|e| e.is_dir).map(|e| e.path.clone()),
                            Some(Hit::SidebarPath(p)) | Some(Hit::DriveCard(p)) if !p.starts_with("balam://") => Some(p),
                            _ => None,
                        };
                        if let Some(dest) = target_dir {
                            if !paths.iter().any(|p| p.eq_ignore_ascii_case(&dest)) {
                                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
                                self.start_transfer(paths, dest, !ctrl);
                            }
                        }
                    }
                }
            }
            WinEvent::Up(..) => {}
            WinEvent::Wheel(delta, _x, _y) => {
                let step = -(delta as f32 / 120.0) * 96.0;
                if let Some(qv) = &mut self.qv {
                    qv.scroll = (qv.scroll + step).max(0.0);
                    self.dirty = true;
                    return;
                }
                let max_scroll = (self.frame.content_h - self.frame.viewport.h + ui::HEADER_H).max(0.0);
                let cur = self.tabs.current_mut();
                let next = (cur.scroll + step).clamp(0.0, max_scroll);
                if (next - cur.scroll).abs() > 0.1 {
                    cur.scroll = next;
                    self.request_visible_thumbs();
                    self.dirty = true;
                }
            }
            WinEvent::Key(vk) => self.on_key(vk),
            WinEvent::Char(ch) => self.on_char(ch),
            WinEvent::DropFiles(files, x, y) => self.on_drop_files(files, x, y),
            WinEvent::Close => {}
        }
    }

    fn on_mouse_down(&mut self, btn: MouseBtn, x: f32, y: f32, dbl: bool) {
        // QuickView modal intercepts clicks first.
        if self.qv.is_some() {
            if self.qv_rect.contains(x, y) {
                let (lx, ly) = (x - self.qv_rect.x, y - self.qv_rect.y);
                if let Some((_, hit)) = self.qv_spots.iter().find(|(r, _)| r.contains(lx, ly)).cloned() {
                    match hit {
                        QuickHit::Close => self.close_quickview(),
                        QuickHit::OpenExternal => {
                            if let Some(qv) = &self.qv {
                                fs_ops::open_default(qv.entry.path.clone());
                            }
                            self.close_quickview();
                        }
                        QuickHit::ToggleAudio => {
                            if let Some(qv) = &mut self.qv {
                                qv.toggle_audio();
                                self.dirty = true;
                            }
                        }
                    }
                }
            } else {
                self.close_quickview();
            }
            return;
        }

        // Iris Context menu intercepts clicks first.
        if self.menu.is_some() {
            if btn == MouseBtn::Left && self.menu_rect.contains(x, y) {
                let (lx, ly) = (x - self.menu_rect.x, y - self.menu_rect.y);
                if let Some((_, act)) = self.menu_spots.iter().find(|(r, _)| r.contains(lx, ly)).cloned() {
                    self.close_menu();
                    self.run_menu_act(act, x, y);
                    return;
                }
            }
            self.close_menu();
            if btn == MouseBtn::Left {
                return;
            }
        }

        let hit = self.frame.hit_at(x, y);
        if !matches!(hit, Some(Hit::EditPath | Hit::SearchBox)) && self.edit_mode != ActiveEdit::None {
            self.commit_edit();
        }

        match (btn, hit) {
            (MouseBtn::Left, Some(Hit::WinMin)) => window::minimize(self.hwnd),
            (MouseBtn::Left, Some(Hit::WinMax)) => window::toggle_maximize(self.hwnd),
            (MouseBtn::Left, Some(Hit::WinClose)) => window::close_window(self.hwnd),
            (MouseBtn::Left, Some(Hit::NewTab)) => {
                let p = self.tabs.current().path.clone();
                self.tabs.open_tab(p);
                self.reload_dir();
            }
            (MouseBtn::Left, Some(Hit::Tab(i))) => {
                if i < self.tabs.tabs.len() {
                    self.tabs.active = i;
                    self.reload_dir();
                }
            }
            (MouseBtn::Middle, Some(Hit::Tab(i))) | (MouseBtn::Left, Some(Hit::CloseTab(i))) => {
                if self.tabs.close_tab(i) {
                    window::close_window(self.hwnd);
                } else {
                    self.reload_dir();
                }
            }
            (MouseBtn::Left, Some(Hit::Back)) => {
                if self.tabs.current_mut().go_back() {
                    self.reload_dir();
                }
            }
            (MouseBtn::Left, Some(Hit::Forward)) => {
                if self.tabs.current_mut().go_forward() {
                    self.reload_dir();
                }
            }
            (MouseBtn::Left, Some(Hit::Up)) => {
                if self.tabs.current_mut().go_up() {
                    self.reload_dir();
                }
            }
            (MouseBtn::Left, Some(Hit::Refresh)) => {
                self.drives = fs_ops::list_drives();
                self.recycle_info = fs_ops::recycle_bin_info();
                self.reload_dir();
            }
            (MouseBtn::Left, Some(Hit::Crumb(p))) | (MouseBtn::Left, Some(Hit::SidebarPath(p))) | (MouseBtn::Left, Some(Hit::DriveCard(p))) => {
                self.tabs.current_mut().navigate(p);
                self.reload_dir();
            }
            (MouseBtn::Left, Some(Hit::SidebarUnpin(p))) => {
                self.prefs.pinned.retain(|x| !x.eq_ignore_ascii_case(&p));
                fs_ops::save_prefs(&self.prefs);
                self.dirty = true;
            }
            (MouseBtn::Left, Some(Hit::EditPath)) => {
                self.edit_mode = ActiveEdit::Path;
                self.edit_box = TextBox::new(&self.tabs.current().path);
                self.edit_box.select_all();
                self.dirty = true;
            }
            (MouseBtn::Left, Some(Hit::SearchBox)) => {
                self.edit_mode = ActiveEdit::Search;
                self.edit_box = TextBox::new(&self.tabs.current().search);
                self.dirty = true;
            }
            (MouseBtn::Left, Some(Hit::ViewMode(m))) => {
                self.prefs.view = m;
                fs_ops::save_prefs(&self.prefs);
                self.thumbs.clear();
                self.thumb_stamps.clear();
                self.request_visible_thumbs();
                self.dirty = true;
            }
            (MouseBtn::Left, Some(Hit::CycleView)) => {
                self.prefs.view = self.prefs.view.next();
                fs_ops::save_prefs(&self.prefs);
                self.thumbs.clear();
                self.thumb_stamps.clear();
                self.request_visible_thumbs();
                self.dirty = true;
            }
            (MouseBtn::Left, Some(Hit::EjectDrive(letter))) => {
                match fs_ops::eject_removable_drive(letter) {
                    Ok(()) => {
                        self.status_msg = format!("Ejected {letter}:");
                        self.drives = fs_ops::list_drives();
                    }
                    Err(e) => self.status_msg = e,
                }
                self.dirty = true;
            }
            (MouseBtn::Left, Some(Hit::SortBy(col))) => {
                if self.sort_col == col {
                    self.sort_dir = self.sort_dir.toggle();
                } else {
                    self.sort_col = col;
                    self.sort_dir = SortDir::Asc;
                }
                sort_entries(&mut self.raw_entries, self.sort_col, self.sort_dir);
                self.apply_search();
            }
            (MouseBtn::Left, Some(Hit::EmptyRecycleBin)) => {
                let tx = self.tx.clone();
                let raw_hwnd = self.hwnd.0 as isize;
                fs_ops::empty_recycle_bin(move || {
                    let _ = tx.send(BgMsg::RecycleRefreshed(fs_ops::recycle_bin_info()));
                    wake_window(raw_hwnd);
                });
            }
            (MouseBtn::Left, Some(Hit::RestoreRecycle(idx))) => {
                if let Some(item) = self.recycle_items.get(idx).cloned() {
                    let tx = self.tx.clone();
                    let raw_hwnd = self.hwnd.0 as isize;
                    self.status_msg = format!("Restoring {}…", item.name);
                    self.dirty = true;
                    fs_ops::restore_recycle_item(item, move |msg| {
                        let _ = tx.send(BgMsg::RecycleRefreshed(fs_ops::recycle_bin_info()));
                        let _ = tx.send(BgMsg::OpDone(None, msg));
                        wake_window(raw_hwnd);
                    });
                }
            }
            (MouseBtn::Left, Some(Hit::CmdNewFolder)) => self.do_new_folder(),
            (MouseBtn::Left, Some(Hit::CmdCut)) => self.do_cut(),
            (MouseBtn::Left, Some(Hit::CmdCopy)) => self.do_copy(),
            (MouseBtn::Left, Some(Hit::CmdPaste)) => self.do_paste(),
            (MouseBtn::Left, Some(Hit::CmdRename)) => self.begin_rename(),
            (MouseBtn::Left, Some(Hit::CmdDelete)) => self.do_delete(),
            (MouseBtn::Left, Some(Hit::CmdToggleHidden)) => {
                self.prefs.show_hidden ^= true;
                fs_ops::save_prefs(&self.prefs);
                self.reload_dir();
            }
            (MouseBtn::Left, Some(Hit::CmdPreviewPane)) => {
                self.prefs.show_preview_pane ^= true;
                fs_ops::save_prefs(&self.prefs);
                self.request_visible_thumbs();
                self.dirty = true;
            }
            (MouseBtn::Left, Some(Hit::CmdProperties)) => {
                if let Some(p) = self.selected_paths().into_iter().next() {
                    fs_ops::open_properties(p);
                }
            }
            (MouseBtn::Left, Some(Hit::CmdTerminal)) => {
                let dir = self.tabs.current().path.clone();
                if !dir.starts_with("balam://") {
                    fs_ops::open_terminal_here(&dir);
                }
            }
            (MouseBtn::Left, Some(Hit::Entry(idx))) => {
                if dbl {
                    self.open_entry(idx);
                } else {
                    self.select_entry(idx);
                    let paths = self.selected_paths();
                    if !paths.is_empty() {
                        self.drag_paths = Some((paths, x, y));
                    }
                    if self.prefs.show_preview_pane {
                        self.request_visible_thumbs();
                    }
                }
            }
            (MouseBtn::Left, Some(Hit::ViewportEmpty)) => {
                self.tabs.current_mut().selected.clear();
                self.lasso_start = Some((x, y));
                self.lasso_rect = None;
                self.dirty = true;
            }
            (MouseBtn::Right, Some(Hit::Entry(idx))) => {
                if !self.tabs.current().selected.contains(&idx) {
                    self.tabs.current_mut().selected = vec![idx];
                }
                self.open_context_menu(x, y, Some(idx));
            }
            (MouseBtn::Right, Some(Hit::ViewportEmpty)) => {
                self.open_context_menu(x, y, None);
            }
            _ => {}
        }
    }

    fn select_entry(&mut self, idx: usize) {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        let tab = self.tabs.current_mut();
        if shift {
            if let Some(a) = tab.anchor {
                let (lo, hi) = (a.min(idx), a.max(idx));
                tab.selected = (lo..=hi).collect();
            } else {
                tab.selected = vec![idx];
                tab.anchor = Some(idx);
            }
        } else if ctrl {
            if let Some(pos) = tab.selected.iter().position(|&x| x == idx) {
                tab.selected.remove(pos);
            } else {
                tab.selected.push(idx);
            }
            tab.anchor = Some(idx);
        } else {
            tab.selected = vec![idx];
            tab.anchor = Some(idx);
        }
        self.dirty = true;
    }

    fn open_entry(&mut self, idx: usize) {
        let Some(entry) = self.entries.get(idx).cloned() else { return };
        if entry.is_dir {
            self.tabs.current_mut().navigate(entry.path);
            self.reload_dir();
        } else {
            fs_ops::open_default(entry.path);
        }
    }

    fn open_context_menu(&mut self, x: f32, y: f32, entry_idx: Option<usize>) {
        self.close_menu();
        if self.new_icons.is_empty() {
            if let Some(px) = os::shell_new::icon_for_ext("dir") {
                self.new_icons.insert("dir".into(), Bitmap::new(px.w, px.h, px.bgra));
            }
            for item in &self.shell_new {
                if let Some(px) = os::shell_new::icon_for_ext(&item.ext) {
                    self.new_icons.insert(item.ext.clone(), Bitmap::new(px.w, px.h, px.bgra));
                }
            }
        }
        let (target_path, target_is_dir, is_pinned, is_zip) = match entry_idx.and_then(|i| self.entries.get(i)) {
            Some(e) => {
                let pinned = self.prefs.pinned.iter().any(|p| p.eq_ignore_ascii_case(&e.path));
                (Some(e.path.clone()), e.is_dir, pinned, fs_ops::is_zip_file(&e.path))
            }
            None => (None, false, false, false),
        };
        let state = ContextMenuState {
            x,
            y,
            current_dir: self.tabs.current().path.clone(),
            target_path,
            target_is_dir,
            is_pinned,
            is_zip,
            shell_new: self.shell_new.clone(),
            new_icons: self.new_icons.clone(),
            editors: self.editors.clone(),
        };
        let (mw, mh, _) = ui::menu_layout(&state);
        let mx = x.min((self.w_dip() - mw - 10.0).max(8.0)).max(8.0);
        let my = y.min((self.h_dip() - mh - 10.0).max(8.0)).max(8.0);
        self.menu_rect = rect(mx, my, mw, mh);
        self.menu_origin = (x * self.scale, y * self.scale);

        if let (Ok(glass), Ok(layer)) = (Glass::new(&self.gfx, (self.w_px as f32, self.h_px as f32)), self.gfx.layer()) {
            let _ = glass.style(&self.style, &self.pal);
            let _ = glass.over();
            let _ = glass.set_anchor(0.0, 0.0);
            let _ = glass.content.Children().and_then(|c| c.InsertAtTop(&layer.visual));
            let _ = self.root.Children().and_then(|c| c.InsertAtTop(&glass.root));
            let target = Shape { rect: rect(mx * self.scale, my * self.scale, mw * self.scale, mh * self.scale), radius: tokens::RADIUS_MENU * self.scale };
            let _ = layer.visual.SetOffset(windows_numerics::Vector3::new(mx * self.scale, my * self.scale, 0.0));
            if self.cfg.look.menu_iris {
                let _ = glass.reveal_from_dot(self.menu_origin, target, self.motion.panel());
            } else {
                let _ = glass.move_to(target, None);
                let _ = glass.pop_in(self.menu_origin, self.motion.popover());
            }
            self.menu_glass = Some(glass);
            self.menu_layer = Some(layer);
        }
        self.menu = Some(state);
        self.menu_hover = None;
        self.dirty = true;
    }

    fn close_menu(&mut self) {
        if let Some(glass) = self.menu_glass.take() {
            if self.cfg.look.menu_iris {
                let _ = glass.collapse_to_dot(self.menu_origin, self.motion.retreat());
            } else {
                let _ = glass.pop_out(self.motion.popover().mul_f32(tokens::POP_EXIT_FACTOR));
            }
            let _ = self.root.Children().and_then(|c| c.Remove(&glass.root));
        }
        self.menu_layer = None;
        self.menu = None;
        self.menu_spots.clear();
        self.menu_hover = None;
        self.dirty = true;
    }

    fn toggle_quickview(&mut self) {
        if self.qv.is_some() {
            self.close_quickview();
            return;
        }
        let Some(&idx) = self.tabs.current().selected.first() else { return };
        let Some(entry) = self.entries.get(idx).cloned() else { return };
        let state = QuickViewState::load(&entry);
        self.qv_bitmap = match &state.content {
            QuickContent::Image(px) => Some(Bitmap::new(px.w, px.h, px.bgra.clone())),
            _ => None,
        };
        let (qw, qh) = ui::quickview_size(self.w_dip(), self.h_dip());
        let qx = ((self.w_dip() - qw) / 2.0).round();
        let qy = ((self.h_dip() - qh) / 2.0).round();
        self.qv_rect = rect(qx, qy, qw, qh);

        if let (Ok(glass), Ok(layer)) = (Glass::new(&self.gfx, (self.w_px as f32, self.h_px as f32)), self.gfx.layer()) {
            let _ = glass.style(&self.style, &self.pal);
            let _ = glass.over();
            let _ = glass.set_anchor(0.5, 0.5);
            let _ = glass.content.Children().and_then(|c| c.InsertAtTop(&layer.visual));
            let _ = self.root.Children().and_then(|c| c.InsertAtTop(&glass.root));
            let target = Shape { rect: rect(qx * self.scale, qy * self.scale, qw * self.scale, qh * self.scale), radius: tokens::RADIUS_PANEL * self.scale };
            let _ = layer.visual.SetOffset(windows_numerics::Vector3::new(qx * self.scale, qy * self.scale, 0.0));
            let _ = glass.move_to(target, None);
            let _ = glass.pop_in((self.qv_rect.cx() * self.scale, self.qv_rect.cy() * self.scale), self.motion.popover());
            self.qv_glass = Some(glass);
            self.qv_layer = Some(layer);
        }
        self.qv = Some(state);
        self.dirty = true;
    }

    fn close_quickview(&mut self) {
        quickview::stop_audio();
        if let Some(glass) = self.qv_glass.take() {
            let _ = self.root.Children().and_then(|c| c.Remove(&glass.root));
        }
        self.qv_layer = None;
        self.qv = None;
        self.qv_bitmap = None;
        self.qv_spots.clear();
        self.gfx.trim();
        self.dirty = true;
    }

    fn selected_paths(&self) -> Vec<String> {
        self.tabs.current().selected.iter().filter_map(|&i| self.entries.get(i).map(|e| e.path.clone())).collect()
    }

    fn run_menu_act(&mut self, act: MenuAct, x: f32, y: f32) {
        let dir = self.tabs.current().path.clone();
        match act {
            MenuAct::Cut => self.do_cut(),
            MenuAct::Copy => self.do_copy(),
            MenuAct::Paste => self.do_paste(),
            MenuAct::Rename => self.begin_rename(),
            MenuAct::Delete => self.do_delete(),
            MenuAct::Open => {
                if let Some(&idx) = self.tabs.current().selected.first() {
                    self.open_entry(idx);
                }
            }
            MenuAct::RunAdmin(p) => fs_ops::run_as_admin(p),
            MenuAct::OpenWith(p) => fs_ops::open_with(p),
            MenuAct::OpenInEditor { exe, target } => {
                os::util::thread("open-editor", move || {
                    let _ = os::util::run(&exe, &format!("\"{target}\""), false);
                });
            }
            MenuAct::OpenNewTab => {
                if let Some(e) = self.tabs.current().selected.first().and_then(|&i| self.entries.get(i)) {
                    if e.is_dir {
                        self.tabs.open_tab(e.path.clone());
                        self.reload_dir();
                    }
                }
            }
            MenuAct::OpenNewWindow(p) => {
                if let Ok(exe) = std::env::current_exe() {
                    let exe = exe.to_string_lossy().into_owned();
                    os::util::thread("new-files-win", move || {
                        let _ = os::util::run(&exe, &format!("\"{p}\""), false);
                    });
                }
            }
            MenuAct::QuickView => self.toggle_quickview(),
            MenuAct::NewFolder => self.do_new_folder(),
            MenuAct::NewShell(idx) => {
                if !dir.starts_with("balam://") {
                    if let Some(item) = self.shell_new.get(idx).cloned() {
                        if let Ok(Some(created)) = os::shell_new::create_shell_new(Path::new(&dir), &item) {
                            let target = created.to_string_lossy().into_owned();
                            self.reload_dir();
                            if let Some(pos) = self.entries.iter().position(|e| e.path.eq_ignore_ascii_case(&target)) {
                                self.tabs.current_mut().selected = vec![pos];
                                self.begin_rename();
                            }
                        }
                    }
                }
            }
            MenuAct::PinToggle(path) => {
                if self.prefs.pinned.iter().any(|p| p.eq_ignore_ascii_case(&path)) {
                    self.prefs.pinned.retain(|p| !p.eq_ignore_ascii_case(&path));
                } else {
                    self.prefs.pinned.push(path);
                }
                fs_ops::save_prefs(&self.prefs);
                self.dirty = true;
            }
            MenuAct::CompressZip => {
                let paths = self.selected_paths();
                if !paths.is_empty() && !dir.starts_with("balam://") {
                    let tx = self.tx.clone();
                    let raw_hwnd = self.hwnd.0 as isize;
                    self.status_msg = tr("Compressing…").into();
                    self.dirty = true;
                    fs_ops::spawn_compress_zip(paths, dir, move |msg| {
                        let _ = tx.send(BgMsg::OpDone(None, msg));
                        wake_window(raw_hwnd);
                    });
                }
            }
            MenuAct::ExtractZip(zip_path) => {
                let tx = self.tx.clone();
                let raw_hwnd = self.hwnd.0 as isize;
                self.status_msg = tr("Extracting…").into();
                self.dirty = true;
                fs_ops::spawn_extract_zip(zip_path, move |msg| {
                    let _ = tx.send(BgMsg::OpDone(None, msg));
                    wake_window(raw_hwnd);
                });
            }
            MenuAct::TerminalHere(target_dir) => {
                if !target_dir.starts_with("balam://") && !target_dir.is_empty() {
                    fs_ops::open_terminal_here(&target_dir);
                }
            }
            MenuAct::CopyPath(p) => {
                os::clipboard::write(self.hwnd.0 as isize, &os::clipboard::Clip::Text(p));
                self.status_msg = tr("Copied").into();
                self.dirty = true;
            }
            MenuAct::Properties(p) => fs_ops::open_properties(p),
            MenuAct::MoreWindows(path) => {
                let mut pt = POINT { x: (x * self.scale) as i32, y: (y * self.scale) as i32 };
                unsafe {
                    let _ = ClientToScreen(self.hwnd, &mut pt);
                }
                context_menu::show_legacy_windows_menu(self.hwnd, &path, pt.x, pt.y);
            }
        }
    }

    fn do_copy(&mut self) {
        let paths = self.selected_paths();
        if !paths.is_empty() {
            self.cut_paths.clear();
            os::clipboard::write(self.hwnd.0 as isize, &os::clipboard::Clip::Files(paths));
            self.status_msg = tr("Copied").into();
            self.dirty = true;
        }
    }

    fn do_cut(&mut self) {
        let paths = self.selected_paths();
        if !paths.is_empty() {
            self.cut_paths = paths.clone();
            os::clipboard::cut_files(self.hwnd.0 as isize, &paths);
            self.status_msg = tr("Cut").into();
            self.dirty = true;
        }
    }

    fn do_paste(&mut self) {
        let dir = self.tabs.current().path.clone();
        if dir.starts_with("balam://") {
            return;
        }
        if let Some((paths, is_move)) = os::clipboard::read_file_drop(self.hwnd.0 as isize) {
            if is_move {
                self.cut_paths.clear();
            }
            self.start_transfer(paths, dir, is_move);
        }
    }

    fn start_transfer(&mut self, paths: Vec<String>, dest_dir: String, is_move: bool) {
        if paths.is_empty() || dest_dir.starts_with("balam://") {
            return;
        }
        let tx = self.tx.clone();
        let raw_hwnd = self.hwnd.0 as isize;
        self.status_msg = if is_move { tr("Moving…") } else { tr("Copying…") }.into();
        self.dirty = true;
        fs_ops::spawn_paste(paths, dest_dir, is_move, move |undo, msg| {
            let _ = tx.send(BgMsg::OpDone(undo, msg));
            wake_window(raw_hwnd);
        });
    }

    fn on_drop_files(&mut self, files: Vec<String>, x: f32, y: f32) {
        let target_dir = match self.frame.hit_at(x, y) {
            Some(Hit::Entry(idx)) => self.entries.get(idx).filter(|e| e.is_dir).map(|e| e.path.clone()),
            Some(Hit::SidebarPath(p)) | Some(Hit::DriveCard(p)) if !p.starts_with("balam://") => Some(p),
            _ => None,
        }
        .unwrap_or_else(|| self.tabs.current().path.clone());
        if target_dir.starts_with("balam://") {
            return;
        }
        // Standard Windows Explorer drop semantics: copy across drives, copy/move safely on same drive (Ctrl forces copy).
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let same_drive = files.first().and_then(|f| f.as_bytes().first().copied()).zip(target_dir.as_bytes().first().copied()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(&b));
        let is_move = same_drive && !ctrl;
        self.start_transfer(files, target_dir, is_move);
    }

    fn do_delete(&mut self) {
        let paths = self.selected_paths();
        if paths.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let raw_hwnd = self.hwnd.0 as isize;
        fs_ops::recycle_paths(paths, move || {
            let _ = tx.send(BgMsg::RecycleRefreshed(fs_ops::recycle_bin_info()));
            let _ = tx.send(BgMsg::DirChanged);
            wake_window(raw_hwnd);
        });
    }

    fn do_new_folder(&mut self) {
        let dir = self.tabs.current().path.clone();
        if dir.starts_with("balam://") {
            return;
        }
        if let Some(created) = fs_ops::create_new_folder(&dir, tr("New folder")) {
            let target = created.to_string_lossy().into_owned();
            self.reload_dir();
            if let Some(idx) = self.entries.iter().position(|e| e.path.eq_ignore_ascii_case(&target)) {
                self.tabs.current_mut().selected = vec![idx];
                self.begin_rename();
            }
        }
    }

    fn begin_rename(&mut self) {
        let Some(&idx) = self.tabs.current().selected.first() else { return };
        let Some(entry) = self.entries.get(idx) else { return };
        self.edit_mode = ActiveEdit::Rename(idx);
        self.edit_box = TextBox::new(&entry.name);
        self.edit_box.select_all();
        self.dirty = true;
    }

    fn do_undo(&mut self) {
        let Some(action) = self.undo.pop() else { return };
        match action {
            UndoAction::Rename { from, to } => {
                let _ = std::fs::rename(&to, &from);
            }
            UndoAction::Move { items } => {
                for (orig, moved) in items {
                    let _ = std::fs::rename(&moved, &orig);
                }
            }
        }
        self.reload_dir();
    }

    fn commit_edit(&mut self) {
        let mode = std::mem::replace(&mut self.edit_mode, ActiveEdit::None);
        let text = self.edit_box.text.trim().to_string();
        match mode {
            ActiveEdit::Path => {
                let low = text.to_ascii_lowercase();
                if matches!(low.as_str(), "cmd" | "cmd.exe" | "wt" | "wt.exe" | "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe") {
                    let cur = self.tabs.current().path.clone();
                    if !cur.starts_with("balam://") {
                        fs_ops::open_shell_in_dir(&cur, &low);
                    }
                } else {
                    let expanded = os::util::expand_env_vars(&text);
                    if !expanded.is_empty() && (Path::new(&expanded).is_dir() || expanded.starts_with(r"\\") || expanded.eq_ignore_ascii_case(THIS_PC) || expanded.eq_ignore_ascii_case(RECYCLE_BIN)) {
                        self.tabs.current_mut().navigate(expanded);
                        self.reload_dir();
                    }
                }
            }
            ActiveEdit::Search => {
                self.tabs.current_mut().search = text;
                self.apply_search();
            }
            ActiveEdit::Rename(idx) => {
                if let Some(entry) = self.entries.get(idx).cloned() {
                    if !text.is_empty() && text != entry.name {
                        if let Some(new_p) = fs_ops::rename_path(&entry.path, &text) {
                            self.undo.push(UndoAction::Rename { from: entry.path, to: new_p.to_string_lossy().into_owned() });
                            self.reload_dir();
                        }
                    }
                }
            }
            ActiveEdit::None => {}
        }
        self.dirty = true;
    }

    fn on_key(&mut self, vk: u16) {
        let k = VIRTUAL_KEY(vk);
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        let alt = unsafe { GetKeyState(VK_MENU.0 as i32) < 0 };

        if self.qv.is_some() {
            if matches!(k, VK_SPACE | VK_ESCAPE) {
                self.close_quickview();
            }
            return;
        }
        if self.menu.is_some() && k == VK_ESCAPE {
            self.close_menu();
            return;
        }

        if self.edit_mode != ActiveEdit::None {
            match k {
                VK_ESCAPE => {
                    self.edit_mode = ActiveEdit::None;
                    self.dirty = true;
                }
                VK_RETURN => self.commit_edit(),
                VK_TAB if self.edit_mode == ActiveEdit::Path => {
                    if let Some(done) = fs_ops::autocomplete_path(&self.edit_box.text) {
                        self.edit_box = TextBox::new(&done);
                        self.dirty = true;
                    }
                }
                VK_LEFT => {
                    self.edit_box.go(if ctrl { Move::WordLeft } else { Move::Left }, shift);
                    self.dirty = true;
                }
                VK_RIGHT => {
                    self.edit_box.go(if ctrl { Move::WordRight } else { Move::Right }, shift);
                    self.dirty = true;
                }
                VK_HOME => {
                    self.edit_box.go(Move::Start, shift);
                    self.dirty = true;
                }
                VK_END => {
                    self.edit_box.go(Move::End, shift);
                    self.dirty = true;
                }
                VK_BACK => {
                    self.edit_box.delete(if ctrl { Move::WordLeft } else { Move::Left });
                    if self.edit_mode == ActiveEdit::Search {
                        self.tabs.current_mut().search = self.edit_box.text.clone();
                        self.apply_search();
                    }
                    self.dirty = true;
                }
                VK_DELETE => {
                    self.edit_box.delete(if ctrl { Move::WordRight } else { Move::Right });
                    if self.edit_mode == ActiveEdit::Search {
                        self.tabs.current_mut().search = self.edit_box.text.clone();
                        self.apply_search();
                    }
                    self.dirty = true;
                }
                VK_A if ctrl => {
                    self.edit_box.select_all();
                    self.dirty = true;
                }
                VK_V if ctrl => {
                    if let Some(os::clipboard::Clip::Text(s)) = os::clipboard::read(self.hwnd.0 as isize) {
                        self.edit_box.insert(&s);
                        self.dirty = true;
                    }
                }
                _ => {}
            }
            return;
        }

        match k {
            VK_T if ctrl => {
                let p = self.tabs.current().path.clone();
                self.tabs.open_tab(p);
                self.reload_dir();
            }
            VK_W if ctrl => {
                if self.tabs.close_tab(self.tabs.active) {
                    window::close_window(self.hwnd);
                } else {
                    self.reload_dir();
                }
            }
            VK_TAB if ctrl => {
                self.tabs.cycle(shift);
                self.reload_dir();
            }
            VK_L if ctrl => {
                self.edit_mode = ActiveEdit::Path;
                self.edit_box = TextBox::new(&self.tabs.current().path);
                self.edit_box.select_all();
                self.dirty = true;
            }
            VK_F if ctrl => {
                self.edit_mode = ActiveEdit::Search;
                self.edit_box = TextBox::new(&self.tabs.current().search);
                self.edit_box.select_all();
                self.dirty = true;
            }
            VK_N if ctrl && shift => self.do_new_folder(),
            VK_P if alt => {
                self.prefs.show_preview_pane ^= true;
                fs_ops::save_prefs(&self.prefs);
                self.request_visible_thumbs();
                self.dirty = true;
            }
            VK_H if ctrl => {
                self.prefs.show_hidden ^= true;
                fs_ops::save_prefs(&self.prefs);
                self.reload_dir();
            }
            VK_C if ctrl && shift => {
                if let Some(p) = self.selected_paths().into_iter().next() {
                    os::clipboard::write(self.hwnd.0 as isize, &os::clipboard::Clip::Text(p));
                    self.status_msg = tr("Copied").into();
                    self.dirty = true;
                }
            }
            VK_C if ctrl => self.do_copy(),
            VK_X if ctrl => self.do_cut(),
            VK_V if ctrl => self.do_paste(),
            VK_Z if ctrl => self.do_undo(),
            VK_A if ctrl => {
                self.tabs.current_mut().selected = (0..self.entries.len()).collect();
                self.dirty = true;
            }
            VK_F2 => self.begin_rename(),
            VK_F5 => {
                self.drives = fs_ops::list_drives();
                self.reload_dir();
            }
            VK_DELETE => self.do_delete(),
            VK_SPACE => self.toggle_quickview(),
            VK_BACK => {
                if self.tabs.current_mut().go_up() {
                    self.reload_dir();
                }
            }
            VK_LEFT if alt => {
                if self.tabs.current_mut().go_back() {
                    self.reload_dir();
                }
            }
            VK_RIGHT if alt => {
                if self.tabs.current_mut().go_forward() {
                    self.reload_dir();
                }
            }
            VK_UP if alt => {
                if self.tabs.current_mut().go_up() {
                    self.reload_dir();
                }
            }
            VK_RETURN => {
                if let Some(&idx) = self.tabs.current().selected.first() {
                    self.open_entry(idx);
                }
            }
            VK_DOWN | VK_UP if !self.entries.is_empty() => {
                let cur = self.tabs.current().selected.last().copied();
                let next = match (cur, k == VK_DOWN) {
                    (None, true) => 0,
                    (None, false) => self.entries.len() - 1,
                    (Some(i), true) => (i + 1).min(self.entries.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
                };
                self.tabs.current_mut().selected = vec![next];
                self.tabs.current_mut().anchor = Some(next);
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn on_char(&mut self, ch: char) {
        if self.edit_mode == ActiveEdit::None || ch.is_control() {
            return;
        }
        self.edit_box.insert(ch.encode_utf8(&mut [0; 4]));
        if self.edit_mode == ActiveEdit::Search {
            self.tabs.current_mut().search = self.edit_box.text.clone();
            self.apply_search();
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_explorer_compatible_cli_arguments() {
        assert_eq!(parse_launch_target(&[]), (None, None));
        assert_eq!(parse_launch_target(&[r"C:\Users\Ada\Downloads".into()]), (Some(r"C:\Users\Ada\Downloads".into()), None));
        assert_eq!(parse_launch_target(&[r#"/select,"C:\Users\Ada\Downloads\report.pdf""#.into()]), (Some(r"C:\Users\Ada\Downloads".into()), Some(r"C:\Users\Ada\Downloads\report.pdf".into())));
        assert_eq!(parse_launch_target(&["shell:RecycleBinFolder".into()]), (Some(RECYCLE_BIN.into()), None));
        assert_eq!(parse_launch_target(&["::{20D04FE0-3AEA-1069-A2D8-08002B30309D}".into()]), (Some(THIS_PC.into()), None));
    }
}
