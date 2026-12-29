//! `balam-setup.exe` (`BalamShell-Setup-x64.exe`) — Native Liquid Glass GUI Installer & Uninstaller.
//! Zero UPX/packers, per-user install (`%LOCALAPPDATA%\Programs\BalamShell`), SHA-256 verified, `0%` CPU idle.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod installer;
mod render;
mod ui;

use crate::installer::{InstallOptions, InstallTargets, Mode};
use crate::ui::{Action, Screen, ViewState, H, W};
use smooth_compose::{Backdrop, Gfx, Glass, GlassStyle, Shape};
use smooth_core::color::{rgb, GlassFinish, Palette};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const WAKE: u32 = WM_APP + 1;
const CLASS: windows::core::PCWSTR = w!("BalamSetupWindow");

#[derive(Clone, Debug)]
enum Ev {
    Move(f32, f32),
    Click(f32, f32),
    Close,
}

enum WorkerMsg {
    Progress(f32, String),
    Finished(std::result::Result<(), String>, bool),
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("balam-setup {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--render") {
        if let Err(e) = render::run(&args[pos + 1..]) {
            eprintln!("render error: {e}");
            std::process::exit(1);
        }
        return;
    }
    let mode = if args.iter().any(|a| a == "--uninstall") {
        Mode::Uninstall
    } else if args.iter().any(|a| a == "--repair") {
        Mode::Repair
    } else {
        Mode::Fresh
    };
    if let Err(e) = run_gui(mode) {
        eprintln!("balam-setup error: {e}");
        std::process::exit(1);
    }
}

fn run_gui(start_mode: Mode) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };

    let hwnd = create_window()?;
    let raw_hwnd = hwnd.0 as isize;
    let scale = SCALE.with(Cell::get).max(0.5);
    let (w_px, h_px) = ((W * scale).round(), (H * scale).round());

    let gfx = Gfx::new()?;
    let look = os::util::system_look();
    let es = look.language.to_ascii_lowercase().starts_with("es");
    let accent = look.accent.map(|c| smooth_core::color::readable(rgb(c))).unwrap_or_else(|| rgb(0x7aa2f7));
    let pal = Palette::with_finish(look.dark, accent, 0.24, GlassFinish::Prism);

    let target: DesktopWindowTarget = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
    let root = gfx.compositor.CreateContainerVisual()?;
    target.SetRoot(&root)?;
    let backdrop = if os::util::win11() && look.transparency { Backdrop::Live } else { Backdrop::Solid };
    let style = GlassStyle::new(&gfx, backdrop, scale, if pal.dark { 1.0 } else { 0.55 }, pal.finish)?;
    let glass = Glass::new(&gfx, (w_px, h_px))?;
    glass.style(&style, &pal)?;
    glass.set_anchor(0.0, 0.0)?;
    glass.move_to(Shape { rect: rect(0.0, 0.0, w_px, h_px), radius: 0.0 }, None)?;
    glass.show()?;
    let layer = gfx.layer()?;
    glass.content.Children()?.InsertAtTop(&layer.visual)?;
    root.Children()?.InsertAtTop(&glass.root)?;

    let targets = InstallTargets::default_user();
    let existing = targets.is_installed();
    let mut screen = match start_mode {
        Mode::Uninstall => Screen::Uninstall,
        _ => Screen::Welcome,
    };
    let mut opts = InstallOptions::detect_system();
    let mut startup_page = 0usize;
    let mut progress = 0.0f32;
    let mut status = String::new();
    let mut error: Option<String> = None;
    let mut uninstalled = false;
    let mut hover: Option<Action> = None;
    let mut spots: Vec<(Rect, Action)> = Vec::new();
    let (tx, rx): (Sender<WorkerMsg>, Receiver<WorkerMsg>) = channel();

    let start_install = |tx: &Sender<WorkerMsg>, targets: InstallTargets, opts: InstallOptions| {
        let tx = tx.clone();
        os::util::thread("setup-install", move || {
            let res = installer::load_payload_bytes().and_then(|bytes| {
                let self_exe = std::env::current_exe().ok();
                installer::run_install(&targets, &opts, &bytes, self_exe.as_deref(), |p, s| {
                    let _ = tx.send(WorkerMsg::Progress(p, s.to_string()));
                    wake(raw_hwnd);
                })
            });
            let _ = tx.send(WorkerMsg::Finished(res, false));
            wake(raw_hwnd);
        });
    };

    if start_mode == Mode::Repair {
        screen = Screen::Progress;
        start_install(&tx, targets.clone(), opts.clone());
    }

    let mut dirty = true;
    let mut quit = false;
    while !quit {
        if dirty {
            let st = ViewState { pal, es, screen, existing, opts: &opts, startup_page, progress, status: &status, error: error.as_deref(), uninstalled, hover };
            layer.paint(W, H, scale, |p| {
                spots = ui::paint(p, &st);
            })?;
            dirty = false;
        }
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
        while let Some(ev) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            match ev {
                Ev::Close => quit = true,
                Ev::Move(x, y) => {
                    let nh = spots.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, a)| *a);
                    if nh != hover {
                        hover = nh;
                        dirty = true;
                    }
                }
                Ev::Click(x, y) => {
                    if let Some((_, act)) = spots.iter().rev().find(|(r, _)| r.contains(x, y)).copied() {
                        match act {
                            Action::Close => unsafe {
                                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                            },
                            Action::Minimize => unsafe {
                                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                            },
                            Action::GoOptions => screen = Screen::Options,
                            Action::GoStartupDiet => screen = Screen::StartupDiet,
                            Action::BackWelcome => screen = Screen::Welcome,
                            Action::BackOptions => screen = Screen::Options,
                            Action::GoUninstall => screen = Screen::Uninstall,
                            Action::ToggleStartWindows => opts.start_with_windows ^= true,
                            Action::ToggleTrueShell => opts.true_shell ^= true,
                            Action::ToggleShortcut => opts.start_menu_shortcut ^= true,
                            Action::ToggleBalamFiles => opts.balam_files_win_e ^= true,
                            Action::ToggleDietWidgets => opts.diet_widgets ^= true,
                            Action::ToggleDietCrossDevice => opts.diet_cross_device ^= true,
                            Action::ToggleDietHeavyServices => opts.diet_heavy_services ^= true,
                            Action::ToggleStartup(i) => {
                                if let Some((_, on)) = opts.startup_choices.get_mut(i) {
                                    *on ^= true;
                                }
                            }
                            Action::StartupPagePrev => startup_page = startup_page.saturating_sub(1),
                            Action::StartupPageNext => startup_page += 1,
                            Action::ToggleKeepConfig => opts.keep_config_on_uninstall ^= true,
                            Action::StartUpdate | Action::StartRepair | Action::ConfirmInstall => {
                                screen = Screen::Progress;
                                progress = 0.05;
                                status = if es { "Iniciando…".into() } else { "Starting…".into() };
                                start_install(&tx, targets.clone(), opts.clone());
                            }
                            Action::ConfirmUninstall => {
                                screen = Screen::Progress;
                                progress = 0.05;
                                status = if es { "Restaurando Windows…".into() } else { "Restoring Windows…".into() };
                                let tx2 = tx.clone();
                                let t2 = targets.clone();
                                let keep = opts.keep_config_on_uninstall;
                                os::util::thread("setup-uninstall", move || {
                                    let res = installer::run_uninstall(&t2, keep, |p, s| {
                                        let _ = tx2.send(WorkerMsg::Progress(p, s.to_string()));
                                        wake(raw_hwnd);
                                    });
                                    let _ = tx2.send(WorkerMsg::Finished(res, true));
                                    wake(raw_hwnd);
                                });
                            }
                            Action::LaunchShell => {
                                installer::launch_installed_shell(&targets);
                                unsafe {
                                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                                }
                            }
                        }
                        dirty = true;
                    }
                }
            }
        }
        while let Ok(msg) = rx.try_recv() {
            match msg {
                WorkerMsg::Progress(p, s) => {
                    progress = p;
                    status = s;
                }
                WorkerMsg::Finished(res, was_uninstall) => {
                    screen = Screen::Done;
                    uninstalled = was_uninstall;
                    error = res.err();
                }
            }
            dirty = true;
        }
    }
    Ok(())
}

fn wake(raw_hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(raw_hwnd as _)), WAKE, WPARAM(0), LPARAM(0));
    }
}

fn create_window() -> Result<HWND> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(None)?;
        let wc = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
        let style = WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU;
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW;
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let hwnd = CreateWindowExW(ex, CLASS, w!("Balam Shell Setup"), style, (sw - W as i32) / 2, (sh - H as i32) / 2, W as i32, H as i32, None, None, Some(hinst.into()), None)?;
        let dpi = GetDpiForWindow(hwnd);
        let sc = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        SCALE.with(|c| c.set(sc));
        let pw = (W * sc).round() as i32;
        let ph = (H * sc).round() as i32;
        let _ = SetWindowPos(hwnd, None, (sw - pw) / 2, (sh - ph) / 2, pw, ph, SWP_NOZORDER);
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(), size_of_val(&corner) as u32);
        let _ = ShowWindow(hwnd, SW_SHOW);
        Ok(hwnd)
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let sc = SCALE.with(Cell::get).max(0.5);
            let lx = (sx - wr.left) as f32 / sc;
            let ly = (sy - wr.top) as f32 / sc;
            if (0.0..42.0).contains(&ly) && lx < (W - 84.0) {
                return LRESULT(HTCAPTION as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_MOUSEMOVE => {
            let sc = SCALE.with(Cell::get).max(0.5);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            EVENTS.with(|q| q.borrow_mut().push_back(Ev::Move(x, y)));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let sc = SCALE.with(Cell::get).max(0.5);
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            EVENTS.with(|q| q.borrow_mut().push_back(Ev::Click(x, y)));
            LRESULT(0)
        }
        WM_CLOSE => {
            EVENTS.with(|q| q.borrow_mut().push_back(Ev::Close));
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
