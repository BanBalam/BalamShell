//! Native borderless HiDPI Win32 window hosting `Windows.UI.Composition` with full Windows Snap,
//! resize borders, draggable integrated titlebar, and USB hotplug (`WM_DEVICECHANGE`) events.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::core::{w, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WAKE: u32 = WM_APP + 1;
const CLASS_NAME: windows::core::PCWSTR = w!("BalamFilesWindow");
const BORDER_PX: i32 = 6;
const TITLEBAR_DIP: f32 = 44.0;
const WIN_CTRLS_RIGHT_DIP: f32 = 136.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseBtn {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug)]
pub enum WinEvent {
    Resize(i32, i32, f32),
    Move(f32, f32),
    Down(MouseBtn, f32, f32, bool),
    Up(MouseBtn, f32, f32),
    Wheel(i32, f32, f32),
    Key(u16),
    Char(char),
    DropFiles(Vec<String>, f32, f32),
    DeviceChange,
    ThemeChange,
    Close,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<WinEvent>> = const { RefCell::new(VecDeque::new()) };
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static TAB_END_DIP: Cell<f32> = const { Cell::new(260.0) };
}

pub fn set_tab_drag_start_dip(x: f32) {
    TAB_END_DIP.with(|c| c.set(x));
}

pub fn next_event() -> Option<WinEvent> {
    EVENTS.with(|q| q.borrow_mut().pop_front())
}

fn push(ev: WinEvent) {
    EVENTS.with(|q| q.borrow_mut().push_back(ev));
}

pub fn scale_of(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

pub fn create(width: i32, height: i32) -> Result<HWND> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(None)?;
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(wnd_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASS_NAME, ..Default::default() };
        RegisterClassW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW;
        let hwnd = CreateWindowExW(ex, CLASS_NAME, w!("Balam Files"), style, CW_USEDEFAULT, CW_USEDEFAULT, width.max(760), height.max(500), None, None, Some(hinst.into()), None)?;
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&corner as *const windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE).cast(), size_of_val(&corner) as u32);
        let sc = scale_of(hwnd);
        SCALE.with(|c| c.set(sc));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        windows::Win32::UI::Shell::DragAcceptFiles(hwnd, true);
        Ok(hwnd)
    }
}

pub fn is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd).as_bool() }
}

pub fn minimize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

pub fn toggle_maximize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, if is_maximized(hwnd) { SW_RESTORE } else { SW_MAXIMIZE });
    }
}

pub fn close_window(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    ((r.right - r.left).max(1), (r.bottom - r.top).max(1))
}

fn xy(lparam: LPARAM) -> (f32, f32) {
    let sc = SCALE.with(Cell::get).max(0.5);
    let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
    (x, y)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wparam.0 != 0 => {
            if IsZoomed(hwnd).as_bool() {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let pad = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                params.rgrc[0].left += pad;
                params.rgrc[0].top += pad;
                params.rgrc[0].right -= pad;
                params.rgrc[0].bottom -= pad;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let max = IsZoomed(hwnd).as_bool();
            let sc = SCALE.with(Cell::get).max(0.5);
            let b = ((BORDER_PX as f32) * sc).round() as i32;
            if !max {
                let left = sx < wr.left + b;
                let right = sx >= wr.right - b;
                let top = sy < wr.top + b;
                let bottom = sy >= wr.bottom - b;
                let hit = match (left, right, top, bottom) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, true, _, _) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => 0,
                };
                if hit != 0 {
                    return LRESULT(hit as isize);
                }
            }
            let lx = (sx - wr.left) as f32 / sc;
            let ly = (sy - wr.top) as f32 / sc;
            let w_dip = (wr.right - wr.left) as f32 / sc;
            let drag_start = TAB_END_DIP.with(Cell::get);
            if (0.0..TITLEBAR_DIP).contains(&ly) && lx >= drag_start && lx < (w_dip - WIN_CTRLS_RIGHT_DIP) {
                return LRESULT(HTCAPTION as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            let sc = SCALE.with(Cell::get).max(0.5);
            info.ptMinTrackSize.x = (760.0 * sc) as i32;
            info.ptMinTrackSize.y = (500.0 * sc) as i32;
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wparam.0 & 0xFFFF) as u32;
            let sc = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            SCALE.with(|c| c.set(sc));
            let suggested = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, suggested.left, suggested.top, suggested.right - suggested.left, suggested.bottom - suggested.top, SWP_NOZORDER | SWP_NOACTIVATE);
            let (cw, ch) = client_size(hwnd);
            push(WinEvent::Resize(cw, ch, sc));
            LRESULT(0)
        }
        WM_SIZE => {
            let sc = scale_of(hwnd);
            SCALE.with(|c| c.set(sc));
            let (cw, ch) = client_size(hwnd);
            push(WinEvent::Resize(cw, ch, sc));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy(lparam);
            push(WinEvent::Move(x, y));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy(lparam);
            push(WinEvent::Down(MouseBtn::Left, x, y, false));
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = xy(lparam);
            push(WinEvent::Down(MouseBtn::Left, x, y, true));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy(lparam);
            push(WinEvent::Up(MouseBtn::Left, x, y));
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_MBUTTONUP => LRESULT(0),
        WM_RBUTTONDOWN => {
            let (x, y) = xy(lparam);
            push(WinEvent::Down(MouseBtn::Right, x, y, false));
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let (x, y) = xy(lparam);
            push(WinEvent::Down(MouseBtn::Middle, x, y, false));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = windows::Win32::Foundation::POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let sc = SCALE.with(Cell::get).max(0.5);
            push(WinEvent::Wheel(delta, pt.x as f32 / sc, pt.y as f32 / sc));
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            push(WinEvent::Key(wparam.0 as u16));
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                push(WinEvent::Char(ch));
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, DragQueryPoint, HDROP};
            let hdrop = HDROP(wparam.0 as _);
            let mut pt = windows::Win32::Foundation::POINT::default();
            let _ = DragQueryPoint(hdrop, &mut pt);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut files = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if got > 0 {
                        files.push(String::from_utf16_lossy(&buf[..got as usize]));
                    }
                }
            }
            DragFinish(hdrop);
            if !files.is_empty() {
                let sc = SCALE.with(Cell::get).max(0.5);
                push(WinEvent::DropFiles(files, pt.x as f32 / sc, pt.y as f32 / sc));
            }
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            push(WinEvent::DeviceChange);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            push(WinEvent::ThemeChange);
            LRESULT(0)
        }
        WM_CLOSE => {
            push(WinEvent::Close);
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
