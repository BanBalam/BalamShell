//! On-demand fallback to classic Windows `IContextMenu` ("More options (Windows)").
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{IContextMenu, IShellFolder, SHBindToParent, SHParseDisplayName, CMF_NORMAL, CMINVOKECOMMANDINFO};
use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, TrackPopupMenuEx, SW_SHOWNORMAL, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN};

/// On-demand fallback ("More options (Windows)"): invokes classic Win32 `IContextMenu`
/// strictly when the user explicitly requests legacy shell extensions (WinRAR, 7-Zip, Git, etc.).
pub fn show_legacy_windows_menu(hwnd: HWND, path: &str, screen_x: i32, screen_y: i32) {
    unsafe {
        let wpath = HSTRING::from(path);
        let mut pidl = std::ptr::null_mut();
        if SHParseDisplayName(&wpath, None, &mut pidl, 0, None).is_err() || pidl.is_null() {
            return;
        }
        let mut child_pidl = std::ptr::null_mut();
        let parent: windows::core::Result<IShellFolder> = SHBindToParent(pidl, Some(&mut child_pidl));
        if let Ok(folder) = parent {
            let items = [child_pidl as *const _];
            let cm: windows::core::Result<IContextMenu> = folder.GetUIObjectOf(hwnd, &items, None);
            if let Ok(cm) = cm {
                if let Ok(hmenu) = CreatePopupMenu() {
                    if cm.QueryContextMenu(hmenu, 0, 1, 0x7FFF, CMF_NORMAL).is_ok() {
                        let cmd = TrackPopupMenuEx(hmenu, (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD).0, screen_x, screen_y, hwnd, None);
                        if cmd.0 > 0 {
                            let id = (cmd.0 - 1) as usize;
                            let info = CMINVOKECOMMANDINFO {
                                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                                hwnd,
                                lpVerb: windows::core::PCSTR(id as *const u8),
                                nShow: SW_SHOWNORMAL.0,
                                ..Default::default()
                            };
                            let _ = cm.InvokeCommand(&info);
                        }
                    }
                    let _ = DestroyMenu(hmenu);
                }
            }
        }
        CoTaskMemFree(Some(pidl.cast()));
    }
}
