//! Shared Windows `New >` (`ShellNew`), `Open with…`, Terminal, static Registry verbs,
//! and on-demand classic `IContextMenu` fallback — reused by both `BalamDesktop` and `BalamFiles`.
use crate::util;
use smooth_core::files_model::{clean_verb_label, StaticVerb};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{HSTRING, PCSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ, REG_BINARY, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{IContextMenu, IShellFolder, SHBindToParent, SHParseDisplayName, CMF_NORMAL, CMINVOKECOMMANDINFO};
use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, TrackPopupMenuEx, SW_SHOWNORMAL, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN};

const MAX_SHELL_NEW: usize = 12;
const MAX_VERBS: usize = 8;

/// How Windows creates a new file for a `ShellNew` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellNewKind {
    NullFile,
    TemplateFile(PathBuf),
    RawData(Vec<u8>),
    ZipArchive,
    Shortcut,
}

/// One discovered entry in Windows' `New >` menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellNewItem {
    /// Dot-prefixed lowercase extension (e.g. `".docx"`, `".txt"`, `".lnk"`).
    pub ext: String,
    /// Human-readable label shown in the menu (e.g. `"Microsoft Word Document"`).
    pub label: String,
    pub kind: ShellNewKind,
}

/// Curated priority extensions matching Windows 11 Desktop & File Explorer `New >` order.
const PRIORITY_EXTS: &[&str] = &[".lnk", ".txt", ".docx", ".xlsx", ".pptx", ".accdb", ".rtf", ".bmp", ".zip", ".rar", ".pub", ".vsdx", ".md", ".ps1"];

/// Formats a clean human label for a `ShellNew` extension when the Registry friendly name is absent.
pub fn parse_shell_new_label(ext: &str, friendly: Option<&str>) -> String {
    if let Some(f) = friendly.map(str::trim).filter(|s| !s.is_empty() && !s.starts_with('@')) {
        return f.to_string();
    }
    match ext.to_ascii_lowercase().as_str() {
        ".lnk" => "Shortcut".into(),
        ".txt" => "Text Document".into(),
        ".rtf" => "Rich Text Document".into(),
        ".bmp" => "Bitmap Image".into(),
        ".docx" => "Microsoft Word Document".into(),
        ".xlsx" => "Microsoft Excel Worksheet".into(),
        ".pptx" => "Microsoft PowerPoint Presentation".into(),
        ".accdb" => "Microsoft Access Database".into(),
        ".zip" => "Compressed (zipped) Folder".into(),
        ".rar" => "WinRAR Archive".into(),
        ".md" => "Markdown Document".into(),
        ".ps1" => "PowerShell Script".into(),
        other => format!("{} File", other.trim_start_matches('.').to_ascii_uppercase()),
    }
}

/// Discovers real Windows `New >` (`ShellNew`) entries by probing both `HKCR\.<ext>\ShellNew`
/// and `HKCR\.<ext>\<ProgID>\ShellNew` (needed for Office `.docx`/`.xlsx`/`.pptx`).
/// Always guarantees Text Document (`.txt`) and Compressed ZIP (`.zip`) are available.
pub fn discover_shell_new() -> Vec<ShellNewItem> {
    let mut out = Vec::new();
    let mut seen_ext = HashSet::new();
    let mut seen_label = HashSet::new();

    for &ext in PRIORITY_EXTS {
        if out.len() >= MAX_SHELL_NEW {
            break;
        }
        if let Some(item) = probe_extension_shell_new(ext) {
            if seen_ext.insert(item.ext.clone()) && seen_label.insert(item.label.to_ascii_lowercase()) {
                out.push(item);
            }
        }
    }

    // Guarantee core Windows defaults exist even on stripped installations.
    if seen_ext.insert(".txt".into()) {
        out.push(ShellNewItem { ext: ".txt".into(), label: "Text Document".into(), kind: ShellNewKind::NullFile });
    }
    if seen_ext.insert(".zip".into()) {
        out.push(ShellNewItem { ext: ".zip".into(), label: "Compressed (zipped) Folder".into(), kind: ShellNewKind::ZipArchive });
    }
    out
}

fn probe_extension_shell_new(ext: &str) -> Option<ShellNewItem> {
    let prog_id = read_reg_string(HKEY_CLASSES_ROOT, ext, "").filter(|s| !s.is_empty());
    let mut candidates = vec![format!("{ext}\\ShellNew")];
    if let Some(ref pid) = prog_id {
        candidates.push(format!("{ext}\\{pid}\\ShellNew"));
    }
    let friendly = prog_id.as_deref().and_then(|pid| read_reg_string(HKEY_CLASSES_ROOT, pid, ""));
    let label = parse_shell_new_label(ext, friendly.as_deref());

    for subkey in candidates {
        if !reg_key_exists(HKEY_CLASSES_ROOT, &subkey) {
            continue;
        }
        if ext.eq_ignore_ascii_case(".lnk") {
            return Some(ShellNewItem { ext: ".lnk".into(), label, kind: ShellNewKind::Shortcut });
        }
        if ext.eq_ignore_ascii_case(".zip") && read_reg_string(HKEY_CLASSES_ROOT, &subkey, "FileName").is_none() {
            return Some(ShellNewItem { ext: ".zip".into(), label, kind: ShellNewKind::ZipArchive });
        }
        if let Some(fname) = read_reg_string(HKEY_CLASSES_ROOT, &subkey, "FileName").filter(|s| !s.trim().is_empty()) {
            if let Some(tpl) = resolve_template_path(&fname) {
                return Some(ShellNewItem { ext: ext.to_ascii_lowercase(), label, kind: ShellNewKind::TemplateFile(tpl) });
            }
            return Some(ShellNewItem { ext: ext.to_ascii_lowercase(), label, kind: if ext.eq_ignore_ascii_case(".zip") { ShellNewKind::ZipArchive } else { ShellNewKind::NullFile } });
        }
        if let Some(data) = read_reg_bytes(HKEY_CLASSES_ROOT, &subkey, "Data") {
            return Some(ShellNewItem { ext: ext.to_ascii_lowercase(), label, kind: ShellNewKind::RawData(data) });
        }
        if has_reg_value(HKEY_CLASSES_ROOT, &subkey, "NullFile") || has_reg_value(HKEY_CLASSES_ROOT, &subkey, "Handler") {
            return Some(ShellNewItem { ext: ext.to_ascii_lowercase(), label, kind: ShellNewKind::NullFile });
        }
    }
    None
}

fn resolve_template_path(raw: &str) -> Option<PathBuf> {
    let p = PathBuf::from(raw.trim().trim_matches('"'));
    if p.is_absolute() && p.is_file() {
        return Some(p);
    }
    let win = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let in_win = win.join("ShellNew").join(&p);
    if in_win.is_file() {
        return Some(in_win);
    }
    if let Some(roaming) = std::env::var_os("APPDATA") {
        let in_tpl = PathBuf::from(roaming).join(r"Microsoft\Windows\Templates").join(&p);
        if in_tpl.is_file() {
            return Some(in_tpl);
        }
    }
    None
}

/// Generates a non-colliding path `New <stem>.<ext>`, `New <stem> (2).<ext>`, etc.
pub fn unique_new_path(dir: &Path, stem: &str, ext_with_dot: &str) -> PathBuf {
    let clean_stem: String = stem.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    let base = if clean_stem.trim().is_empty() { "New File" } else { clean_stem.trim() };
    let candidate = dir.join(format!("{base}{ext_with_dot}"));
    if !candidate.exists() {
        return candidate;
    }
    for n in 2..=999 {
        let p = dir.join(format!("{base} ({n}){ext_with_dot}"));
        if !p.exists() {
            return p;
        }
    }
    candidate
}

/// Empty valid ZIP archive (22-byte End of Central Directory record).
pub const EMPTY_ZIP_BYTES: [u8; 22] = [0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Creates a new file in `dir` according to `item`. Returns `Ok(Some(path))` when a file was
/// created directly, or `Ok(None)` when an interactive Windows wizard (like New Shortcut) launched.
pub fn create_shell_new(dir: &Path, item: &ShellNewItem) -> Result<Option<PathBuf>, String> {
    if item.kind == ShellNewKind::Shortcut {
        // Launch Windows' native "Create Shortcut" wizard in `dir`.
        let arg = format!("appwiz.cpl,NewLinkHere {}", dir.to_string_lossy());
        let _ = Command::new("rundll32.exe").arg(arg).creation_flags(CREATE_NO_WINDOW.0).spawn();
        return Ok(None);
    }
    let stem = format!("New {}", item.label);
    let target = unique_new_path(dir, &stem, &item.ext);
    match &item.kind {
        ShellNewKind::NullFile => std::fs::write(&target, b"").map_err(|e| e.to_string())?,
        ShellNewKind::TemplateFile(tpl) => {
            if std::fs::copy(tpl, &target).is_err() {
                std::fs::write(&target, b"").map_err(|e| e.to_string())?;
            }
        }
        ShellNewKind::RawData(bytes) => std::fs::write(&target, bytes).map_err(|e| e.to_string())?,
        ShellNewKind::ZipArchive => std::fs::write(&target, EMPTY_ZIP_BYTES).map_err(|e| e.to_string())?,
        ShellNewKind::Shortcut => unreachable!(),
    }
    Ok(Some(target))
}

/// Launches Windows' native "Open with…" dialog (`OpenAs_RunDLL`) for any file extension.
pub fn open_with_dialog(path: &str) {
    let _ = Command::new("rundll32.exe").args(["shell32.dll,OpenAs_RunDLL", path]).creation_flags(CREATE_NO_WINDOW.0).spawn();
}

/// Launches Windows Terminal (or PowerShell fallback) in `dir`.
pub fn open_terminal_at(dir: &str) {
    if Command::new("wt.exe").args(["-d", dir]).spawn().is_ok() {
        return;
    }
    let escaped = dir.replace('\'', "''");
    let _ = Command::new("powershell.exe").args(["-NoExit", "-Command", &format!("Set-Location -LiteralPath '{escaped}'")]).spawn();
}

/// Reads safe static Registry context-menu verbs (never loads third-party COM DLLs on UI thread).
pub fn static_verbs_for(target: Option<(&str, bool)>) -> Vec<StaticVerb> {
    let mut roots: Vec<String> = Vec::new();
    match target {
        None => roots.push(r"Directory\Background\shell".into()),
        Some((_, true)) => roots.push(r"Directory\shell".into()),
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
        let low = key_name.to_ascii_lowercase();
        if matches!(low.as_str(), "open" | "opennew" | "opennewwindow" | "explore" | "find" | "print" | "printto" | "runas" | "cut" | "copy" | "delete" | "rename" | "properties") {
            continue;
        }
        let verb_path = format!("{subkey}\\{key_name}");
        if has_reg_value(HKEY_CLASSES_ROOT, &verb_path, "LegacyDisable")
            || has_reg_value(HKEY_CLASSES_ROOT, &verb_path, "ProgrammaticAccessOnly")
            || has_reg_value(HKEY_CLASSES_ROOT, &verb_path, "Extended")
        {
            continue;
        }
        let cmd_path = format!("{verb_path}\\command");
        let Some(command) = read_reg_string(HKEY_CLASSES_ROOT, &cmd_path, "") else { continue };
        if command.trim().is_empty() {
            continue;
        }
        let raw_label = read_reg_string(HKEY_CLASSES_ROOT, &verb_path, "MUIVerb")
            .filter(|s| !s.starts_with('@'))
            .or_else(|| read_reg_string(HKEY_CLASSES_ROOT, &verb_path, "").filter(|s| !s.is_empty() && !s.starts_with('@')))
            .unwrap_or_else(|| key_name.clone());
        let label = clean_verb_label(&raw_label);
        if label.is_empty() || !seen.insert(label.to_ascii_lowercase()) {
            continue;
        }
        let icon = read_reg_string(HKEY_CLASSES_ROOT, &verb_path, "Icon");
        out.push(StaticVerb { key_name, label, command, icon });
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

/// On-demand fallback ("More options (Windows)"): invokes classic Win32 `IContextMenu`
/// only when the user explicitly clicks it.
pub fn show_windows_context_menu(owner_hwnd: isize, path: &str, screen_x: i32, screen_y: i32) {
    let hwnd = HWND(owner_hwnd as *mut _);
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
                            let info = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd, lpVerb: PCSTR(id as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default() };
                            let _ = cm.InvokeCommand(&info);
                        }
                    }
                    let _ = DestroyMenu(hmenu);
                }
            }
        }
        CoTaskMemFree(Some(pidl as *const _));
    }
}

/// Extracts the official Windows small icon for a file extension (e.g. `.docx`, `.txt`, `.lnk`, `.zip`)
/// or folder (`dir`) using `SHGFI_USEFILEATTRIBUTES` (instant, zero disk access, 100% OneDrive-safe).
pub fn icon_for_ext(ext: &str) -> Option<crate::image::Pixels> {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES};
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
    let is_dir = ext.eq_ignore_ascii_case("dir") || ext.eq_ignore_ascii_case("folder");
    let dummy = if is_dir {
        "folder".to_string()
    } else if ext.starts_with('.') {
        format!("file{ext}")
    } else {
        format!("file.{ext}")
    };
    let attrs = if is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let mut info = SHFILEINFOW::default();
    let ok = unsafe { SHGetFileInfoW(&HSTRING::from(&dummy), attrs, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_USEFILEATTRIBUTES | SHGFI_ICON | SHGFI_SMALLICON) };
    if ok == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let px = crate::image::from_hicon(info.hIcon).map(crate::image::trim);
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    px
}

/// Detects clean, well-known developer editors installed on the system for Windows 11-style primary context menus
/// without exposing noisy legacy Registry verbs (`AnyCode`, `git_gui`, `pintohomefile`, etc.).
pub fn dev_editors() -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let code_candidates =
        [std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Programs\Microsoft VS Code\Code.exe")), Some(PathBuf::from(r"C:\Program Files\Microsoft VS Code\Code.exe"))];
    if let Some(p) = code_candidates.into_iter().flatten().find(|p| p.is_file()) {
        out.push(("Open with Code", p.to_string_lossy().into_owned()));
    }
    let vs_base = Path::new(r"C:\Program Files\Microsoft Visual Studio");
    if let Ok(entries) = std::fs::read_dir(vs_base) {
        let mut years: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        years.sort();
        years.reverse();
        'vs: for y in years {
            for ed in ["Enterprise", "Professional", "Community", "Preview", "Insiders"] {
                let devenv = y.join(ed).join(r"Common7\IDE\devenv.exe");
                if devenv.is_file() {
                    out.push(("Open with Visual Studio", devenv.to_string_lossy().into_owned()));
                    break 'vs;
                }
            }
        }
    }
    out
}

/// Starts native Windows Shell OLE Drag & Drop (`SHDoDragDrop`) for one or more file paths so
/// users can drag files out of Balam Files directly into Discord, WhatsApp, Brave, or video editors.
pub fn start_shell_file_drag(owner_hwnd: isize, paths: &[String]) {
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{OleInitialize, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
    use windows::Win32::UI::Shell::SHDoDragDrop;
    let Some(first) = paths.first() else { return };
    unsafe {
        let _ = OleInitialize(None);
        let hwnd = HWND(owner_hwnd as *mut _);
        let mut full_pidls = Vec::new();
        let mut child_ptrs = Vec::new();
        let mut parent_folder: Option<IShellFolder> = None;
        for p in paths {
            let mut pidl = std::ptr::null_mut();
            if SHParseDisplayName(&HSTRING::from(p), None, &mut pidl, 0, None).is_ok() && !pidl.is_null() {
                let mut child = std::ptr::null_mut();
                if let Ok(folder) = SHBindToParent::<IShellFolder>(pidl, Some(&mut child)) {
                    if parent_folder.is_none() {
                        parent_folder = Some(folder);
                    }
                    child_ptrs.push(child as *const _);
                    full_pidls.push(pidl);
                } else {
                    CoTaskMemFree(Some(pidl.cast()));
                }
            }
        }
        if let Some(folder) = parent_folder {
            if !child_ptrs.is_empty() {
                if let Ok(data_obj) = folder.GetUIObjectOf::<IDataObject>(hwnd, &child_ptrs, None) {
                    let _ = SHDoDragDrop(Some(hwnd), &data_obj, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
                }
            }
        } else {
            let _ = first;
        }
        for pidl in full_pidls {
            CoTaskMemFree(Some(pidl.cast()));
        }
    }
}

/// Executes a static Registry verb command template (replacing `%1`/`%V`/`%L` safely).
pub fn run_static_verb(template: &str, target: &str) {
    if let Some((exe, args)) = smooth_core::files_model::expand_verb_command(template, target) {
        let _ = util::run(&exe, &args, false);
    }
}

fn reg_key_exists(root: HKEY, subkey: &str) -> bool {
    let wsub = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &wsub, Some(0), KEY_READ, &mut hkey) }.is_ok() {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        true
    } else {
        false
    }
}

fn has_reg_value(root: HKEY, subkey: &str, name: &str) -> bool {
    let wsub = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &wsub, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return false;
    }
    let wname = HSTRING::from(name);
    let exists = unsafe { RegQueryValueExW(hkey, &wname, None, None, None, None) }.is_ok();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    exists
}

fn read_reg_bytes(root: HKEY, subkey: &str, name: &str) -> Option<Vec<u8>> {
    let wsub = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &wsub, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return None;
    }
    let wname = HSTRING::from(name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut bytes = 0u32;
    let ok = unsafe { RegQueryValueExW(hkey, &wname, None, Some(&mut kind), None, Some(&mut bytes)) }.is_ok() && bytes > 0 && bytes <= 65536 && kind == REG_BINARY;
    let out = if ok {
        let mut buf = vec![0u8; bytes as usize];
        if unsafe { RegQueryValueExW(hkey, &wname, None, Some(&mut kind), Some(buf.as_mut_ptr()), Some(&mut bytes)) }.is_ok() {
            buf.truncate(bytes as usize);
            Some(buf)
        } else {
            None
        }
    } else {
        None
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    out
}

fn read_reg_string(root: HKEY, subkey: &str, name: &str) -> Option<String> {
    let wsub = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(root, &wsub, Some(0), KEY_READ, &mut hkey) }.is_err() {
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
    Some(expand_env_vars(&String::from_utf16_lossy(&u16s[..len])))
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
            out.push_str(rest);
            break;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_new_labels_and_zip_creation() {
        assert_eq!(parse_shell_new_label(".docx", Some("Microsoft Word Document")), "Microsoft Word Document");
        assert_eq!(parse_shell_new_label(".txt", Some("@notepad.exe,-470")), "Text Document");
        assert_eq!(parse_shell_new_label(".zip", None), "Compressed (zipped) Folder");
        assert_eq!(parse_shell_new_label(".foo", None), "FOO File");

        let dir = std::env::temp_dir().join(format!("balam-shellnew-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let item = ShellNewItem { ext: ".zip".into(), label: "Archive".into(), kind: ShellNewKind::ZipArchive };
        let p1 = create_shell_new(&dir, &item).unwrap().unwrap();
        let p2 = create_shell_new(&dir, &item).unwrap().unwrap();
        assert_ne!(p1, p2);
        assert_eq!(std::fs::read(&p1).unwrap(), EMPTY_ZIP_BYTES);
        assert!(smooth_core::zip::read_zip_bytes(&std::fs::read(&p1).unwrap()).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovers_at_least_core_windows_new_entries() {
        let list = discover_shell_new();
        assert!(list.iter().any(|i| i.ext == ".txt"));
        assert!(list.iter().any(|i| i.ext == ".zip"));
    }
}
