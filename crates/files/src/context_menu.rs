//! Safe static Registry context-menu verb discovery (zero COM DLL loading on UI thread)
//! plus on-demand fallback to classic Windows `IContextMenu` ("More options (Windows)").
use smooth_core::files_model::{clean_verb_label, StaticVerb};
use std::collections::HashSet;
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE};
use windows::Win32::UI::Shell::{IContextMenu, IShellFolder, SHBindToParent, SHParseDisplayName, CMF_NORMAL, CMINVOKECOMMANDINFO};
use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, TrackPopupMenuEx, SW_SHOWNORMAL, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN};

const MAX_VERBS: usize = 8;

/// Reads static verbs from `HKCR\*\shell`, `HKCR\Directory\shell`, `HKCR\Directory\Background\shell`,
/// and `HKCR\.<ext>\shell` without ever loading third-party COM shell extensions.
pub fn static_verbs_for(target: Option<(&str, bool)>) -> Vec<StaticVerb> {
    let mut roots: Vec<String> = Vec::new();
    match target {
        None => {
            roots.push(r"Directory\Background\shell".into());
        }
        Some((path, true)) => {
            let _ = path;
            roots.push(r"Directory\shell".into());
        }
        Some((path, false)) => {
            if let Some(ext) = Path::new(path).extension().and_then(|e| e.to_str()) {
                roots.push(format!(".{ext}\\shell"));
            }
            roots.push(r"*\shell".into());
        }
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        if out.len() >= MAX_VERBS {
            break;
        }
        read_shell_key(&root, &mut seen, &mut out);
    }
    out
}

fn read_shell_key(subkey: &str, seen: &mut HashSet<String>, out: &mut Vec<StaticVerb>) {
    let wsub = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, &wsub, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return;
    }
    let mut index = 0u32;
    let mut name_buf = [0u16; 256];
    while out.len() < MAX_VERBS && index < 64 {
        let mut len = name_buf.len() as u32;
        if unsafe { RegEnumKeyExW(hkey, index, Some(windows::core::PWSTR(name_buf.as_mut_ptr())), &mut len, None, None, None, None) }.is_err() {
            break;
        }
        index += 1;
        let key_name = String::from_utf16_lossy(&name_buf[..len as usize]);
        // Skip hidden/extended/legacy system verbs that duplicate built-in Balam actions.
        let low = key_name.to_ascii_lowercase();
        if matches!(low.as_str(), "open" | "opennew" | "opennewwindow" | "explore" | "find" | "print" | "printto" | "runas" | "cut" | "copy" | "delete" | "rename" | "properties") {
            continue;
        }
        let verb_path = format!("{subkey}\\{key_name}");
        // Skip verbs explicitly marked `LegacyDisable`, `ProgrammaticAccessOnly`, or `Extended`.
        if has_reg_value(&verb_path, "LegacyDisable") || has_reg_value(&verb_path, "ProgrammaticAccessOnly") || has_reg_value(&verb_path, "Extended") {
            continue;
        }
        let cmd_path = format!("{verb_path}\\command");
        let Some(command) = read_reg_string(&cmd_path, "") else { continue };
        if command.trim().is_empty() {
            continue;
        }
        let raw_label = read_reg_string(&verb_path, "MUIVerb")
            .filter(|s| !s.starts_with('@'))
            .or_else(|| read_reg_string(&verb_path, "").filter(|s| !s.is_empty() && !s.starts_with('@')))
            .unwrap_or_else(|| key_name.clone());
        let label = clean_verb_label(&raw_label);
        if label.is_empty() || !seen.insert(label.to_ascii_lowercase()) {
            continue;
        }
        let icon = read_reg_string(&verb_path, "Icon");
        out.push(StaticVerb { key_name, label, command, icon });
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

fn has_reg_value(subkey: &str, name: &str) -> bool {
    let wsub = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, &wsub, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return false;
    }
    let wname = HSTRING::from(name);
    let exists = unsafe { RegQueryValueExW(hkey, &wname, None, None, None, None) }.is_ok();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    exists
}

fn read_reg_string(subkey: &str, name: &str) -> Option<String> {
    let wsub = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, &wsub, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return None;
    }
    let wname = HSTRING::from(name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut bytes = 0u32;
    let res = unsafe { RegQueryValueExW(hkey, &wname, None, Some(&mut kind), None, Some(&mut bytes)) };
    if res.is_err() || bytes == 0 || bytes > 8192 || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u8; bytes as usize];
    let ok = unsafe { RegQueryValueExW(hkey, &wname, None, Some(&mut kind), Some(buf.as_mut_ptr()), Some(&mut bytes)) }.is_ok();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if !ok {
        return None;
    }
    let u16s: Vec<u16> = buf.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let len = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    let s = String::from_utf16_lossy(&u16s[..len]);
    Some(expand_env_vars(&s))
}

fn expand_env_vars(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if !var.is_empty() && !var.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(val) = std::env::var(var) {
                    out.push_str(&val);
                    rest = &after[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var);
            out.push('%');
            rest = &after[end + 1..];
        } else {
            out.push('%');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

/// On-demand fallback ("More options (Windows)"): invokes classic Win32 `IContextMenu`
/// strictly when the user explicitly requests legacy shell extensions (WinRAR, 7-Zip, etc.).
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
