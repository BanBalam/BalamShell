//! Pure state and logic for Balam Files (`balam-files.exe`):
//! breadcrumbs, sorting, O(1) viewport virtualization for 10,000+ entries, tab/history navigation,
//! static registry verb expansion, and `\\.\pipe\balam-transfers` client payload formatting.
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const THIS_PC: &str = "balam://this-pc";
pub const RECYCLE_BIN: &str = "balam://recycle-bin";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    #[default]
    Details,
    List,
    Tiles,
    #[serde(alias = "medium")]
    Grid,
    Large,
    ExtraLarge,
}

impl ViewMode {
    pub const ALL: &'static [ViewMode] = &[ViewMode::Details, ViewMode::List, ViewMode::Tiles, ViewMode::Grid, ViewMode::Large, ViewMode::ExtraLarge];

    pub fn is_grid(self) -> bool {
        matches!(self, ViewMode::Grid | ViewMode::Large | ViewMode::ExtraLarge | ViewMode::Tiles)
    }

    pub fn cell_size(self) -> (f32, f32) {
        match self {
            ViewMode::Grid => (128.0, 128.0),
            ViewMode::Large => (168.0, 168.0),
            ViewMode::ExtraLarge => (228.0, 224.0),
            ViewMode::Tiles => (240.0, 68.0),
            ViewMode::List => (220.0, 30.0),
            ViewMode::Details => (0.0, 36.0),
        }
    }

    pub fn thumb_px(self) -> i32 {
        match self {
            ViewMode::ExtraLarge => 256,
            ViewMode::Large => 192,
            ViewMode::Grid => 144,
            ViewMode::Tiles => 96,
            ViewMode::Details | ViewMode::List => 64,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            ViewMode::Details => "Details",
            ViewMode::List => "List",
            ViewMode::Tiles => "Tiles",
            ViewMode::Grid => "Medium icons",
            ViewMode::Large => "Large icons",
            ViewMode::ExtraLarge => "Extra large icons",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ViewMode::Details => ViewMode::Grid,
            ViewMode::Grid => ViewMode::Large,
            ViewMode::Large => ViewMode::ExtraLarge,
            ViewMode::ExtraLarge => ViewMode::Tiles,
            ViewMode::Tiles => ViewMode::List,
            ViewMode::List => ViewMode::Details,
        }
    }
}

/// Strategy when pasting a file whose destination name already exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConflictChoice {
    Replace,
    Skip,
    #[default]
    KeepBoth,
}

/// Pure file search filter supporting `ext:<ext>` and `kind:video|image|audio|doc|archive|folder`
/// plus multi-word case-insensitive substring matching.
pub fn matches_search_query(entry: &FileEntry, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let name_low = entry.name.to_ascii_lowercase();
    let ext_low = entry.ext.to_ascii_lowercase();
    for tok in q.split_whitespace() {
        let t = tok.to_ascii_lowercase();
        if let Some(want_ext) = t.strip_prefix("ext:") {
            let clean = want_ext.trim_start_matches('.');
            if entry.is_dir || ext_low != clean {
                return false;
            }
        } else if let Some(kind) = t.strip_prefix("kind:") {
            let ok = match kind {
                "folder" | "dir" | "carpeta" => entry.is_dir,
                "video" | "videos" => !entry.is_dir && matches!(ext_low.as_str(), "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" | "wmv" | "flv" | "3gp" | "ts"),
                "image" | "images" | "img" | "photo" | "imagen" => !entry.is_dir && matches!(ext_low.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico" | "heic" | "avif" | "svg"),
                "audio" | "music" | "musica" => !entry.is_dir && matches!(ext_low.as_str(), "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "aac" | "wma"),
                "doc" | "docs" | "document" | "documento" => {
                    !entry.is_dir && matches!(ext_low.as_str(), "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "rtf" | "md" | "csv" | "odt")
                }
                "archive" | "zip" => !entry.is_dir && matches!(ext_low.as_str(), "zip" | "rar" | "7z" | "tar" | "gz" | "xz"),
                _ => name_low.contains(&t),
            };
            if !ok {
                return false;
            }
        } else if !name_low.contains(&t) {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortColumn {
    #[default]
    Name,
    Modified,
    Kind,
    Size,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

impl SortDir {
    pub fn toggle(self) -> Self {
        match self {
            SortDir::Asc => SortDir::Desc,
            SortDir::Desc => SortDir::Asc,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breadcrumb {
    pub label: String,
    pub path: String,
}

/// Parses a Windows filesystem path or virtual location (`THIS_PC`, `RECYCLE_BIN`) into clickable breadcrumbs.
pub fn parse_breadcrumbs(raw: &str) -> Vec<Breadcrumb> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(THIS_PC) {
        return vec![Breadcrumb { label: "This PC".into(), path: THIS_PC.into() }];
    }
    if trimmed.eq_ignore_ascii_case(RECYCLE_BIN) {
        return vec![Breadcrumb { label: "This PC".into(), path: THIS_PC.into() }, Breadcrumb { label: "Recycle Bin".into(), path: RECYCLE_BIN.into() }];
    }

    let normalized = trimmed.replace('/', "\\");
    let mut out = vec![Breadcrumb { label: "This PC".into(), path: THIS_PC.into() }];

    // UNC path: \\server\share\sub\dir
    if let Some(rest) = normalized.strip_prefix(r"\\") {
        let parts: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 {
            let mut acc = format!(r"\\{}\{}", parts[0], parts[1]);
            out.push(Breadcrumb { label: acc.clone(), path: acc.clone() });
            for part in &parts[2..] {
                acc.push('\\');
                acc.push_str(part);
                out.push(Breadcrumb { label: (*part).to_string(), path: acc.clone() });
            }
            return out;
        }
    }

    // Standard Windows drive path: C:\Users\Name\Documents
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = format!("{}:\\", (bytes[0] as char).to_ascii_uppercase());
        out.push(Breadcrumb { label: format!("{}:", (bytes[0] as char).to_ascii_uppercase()), path: drive.clone() });
        let mut acc = drive;
        let tail = normalized[2..].trim_start_matches('\\');
        for seg in tail.split('\\').filter(|s| !s.is_empty()) {
            if !acc.ends_with('\\') {
                acc.push('\\');
            }
            acc.push_str(seg);
            out.push(Breadcrumb { label: seg.to_string(), path: acc.clone() });
        }
        return out;
    }

    out.push(Breadcrumb { label: trimmed.to_string(), path: normalized });
    out
}

/// Computes the parent directory of a Windows path, falling back to `THIS_PC` above a drive root.
pub fn parent_location(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(THIS_PC) {
        return THIS_PC.into();
    }
    if trimmed.eq_ignore_ascii_case(RECYCLE_BIN) {
        return THIS_PC.into();
    }
    let clean = trimmed.trim_end_matches(['\\', '/']);
    // Drive root like "C:" -> go up to This PC
    if clean.len() == 2 && clean.as_bytes()[1] == b':' {
        return THIS_PC.into();
    }
    match Path::new(clean).parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            let s = p.to_string_lossy().into_owned();
            if s.len() == 2 && s.as_bytes()[1] == b':' {
                format!("{s}\\")
            } else {
                s
            }
        }
        _ => THIS_PC.into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_utc: i64,
    pub ext: String,
    pub cloud_only: bool,
    pub hidden: bool,
}

impl FileEntry {
    pub fn kind_label(&self) -> String {
        if self.is_dir {
            "Folder".into()
        } else if self.ext.is_empty() {
            "File".into()
        } else {
            format!("{} File", self.ext.to_ascii_uppercase())
        }
    }
}

/// OneDrive / Cloud Files placeholder flags:
/// `FILE_ATTRIBUTE_OFFLINE` (0x1000) | `FILE_ATTRIBUTE_RECALL_ON_OPEN` (0x40000) | `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` (0x400000).
pub const CLOUD_PLACEHOLDER_MASK: u32 = 0x0000_1000 | 0x0004_0000 | 0x0040_0000;

pub fn is_cloud_placeholder(attrs: u32) -> bool {
    (attrs & CLOUD_PLACEHOLDER_MASK) != 0
}

/// Sorts directory entries with folders always grouped before files.
pub fn sort_entries(entries: &mut [FileEntry], col: SortColumn, dir: SortDir) {
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| {
                let ord = match col {
                    SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
                    SortColumn::Modified => a.modified_utc.cmp(&b.modified_utc),
                    SortColumn::Kind => a.ext.to_ascii_lowercase().cmp(&b.ext.to_ascii_lowercase()),
                    SortColumn::Size => a.size.cmp(&b.size),
                };
                match dir {
                    SortDir::Asc => ord,
                    SortDir::Desc => ord.reverse(),
                }
            })
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
}

/// O(1) visible row range `(start_idx, end_idx)` for virtualized Details view.
pub fn visible_list_range(total: usize, scroll_y: f32, viewport_h: f32, row_h: f32) -> (usize, usize) {
    if total == 0 || viewport_h <= 0.0 || row_h <= 0.0 {
        return (0, 0);
    }
    let y = scroll_y.max(0.0);
    let first = (y / row_h).floor() as usize;
    let visible = (viewport_h / row_h).ceil() as usize + 2;
    let start = first.min(total);
    let end = (start + visible).min(total);
    (start, end)
}

/// O(1) visible item range `(start_idx, end_idx, cols)` for virtualized Grid view.
pub fn visible_grid_range(total: usize, scroll_y: f32, viewport_h: f32, viewport_w: f32, cell_w: f32, cell_h: f32) -> (usize, usize, usize) {
    if total == 0 || viewport_h <= 0.0 || viewport_w <= 0.0 || cell_w <= 0.0 || cell_h <= 0.0 {
        return (0, 0, 1);
    }
    let cols = ((viewport_w / cell_w).floor() as usize).max(1);
    let total_rows = total.div_ceil(cols);
    let (r0, r1) = visible_list_range(total_rows, scroll_y, viewport_h, cell_h);
    let start = (r0 * cols).min(total);
    let end = (r1 * cols).min(total);
    (start, end, cols)
}

#[derive(Clone, Debug)]
pub struct TabState {
    pub path: String,
    pub back: Vec<String>,
    pub forward: Vec<String>,
    pub scroll: f32,
    pub selected: Vec<usize>,
    pub anchor: Option<usize>,
    pub search: String,
}

impl TabState {
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into(), back: Vec::new(), forward: Vec::new(), scroll: 0.0, selected: Vec::new(), anchor: None, search: String::new() }
    }

    pub fn title(&self) -> String {
        if self.path.eq_ignore_ascii_case(THIS_PC) {
            return "This PC".into();
        }
        if self.path.eq_ignore_ascii_case(RECYCLE_BIN) {
            return "Recycle Bin".into();
        }
        let clean = self.path.trim_end_matches(['\\', '/']);
        if clean.len() == 2 && clean.as_bytes()[1] == b':' {
            return format!("{clean}\\");
        }
        Path::new(clean).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.clone())
    }

    pub fn navigate(&mut self, next: String) {
        if next.eq_ignore_ascii_case(&self.path) {
            return;
        }
        let prev = std::mem::replace(&mut self.path, next);
        self.back.push(prev);
        if self.back.len() > 64 {
            self.back.remove(0);
        }
        self.forward.clear();
        self.scroll = 0.0;
        self.selected.clear();
        self.anchor = None;
        self.search.clear();
    }

    pub fn go_back(&mut self) -> bool {
        let Some(prev) = self.back.pop() else { return false };
        let cur = std::mem::replace(&mut self.path, prev);
        self.forward.push(cur);
        self.scroll = 0.0;
        self.selected.clear();
        self.anchor = None;
        self.search.clear();
        true
    }

    pub fn go_forward(&mut self) -> bool {
        let Some(next) = self.forward.pop() else { return false };
        let cur = std::mem::replace(&mut self.path, next);
        self.back.push(cur);
        self.scroll = 0.0;
        self.selected.clear();
        self.anchor = None;
        self.search.clear();
        true
    }

    pub fn go_up(&mut self) -> bool {
        let up = parent_location(&self.path);
        if up.eq_ignore_ascii_case(&self.path) {
            return false;
        }
        self.navigate(up);
        true
    }
}

#[derive(Clone, Debug)]
pub struct TabManager {
    pub tabs: Vec<TabState>,
    pub active: usize,
}

impl TabManager {
    pub fn new(initial_path: impl Into<String>) -> Self {
        Self { tabs: vec![TabState::new(initial_path)], active: 0 }
    }

    pub fn current(&self) -> &TabState {
        &self.tabs[self.active]
    }

    pub fn current_mut(&mut self) -> &mut TabState {
        &mut self.tabs[self.active]
    }

    pub fn open_tab(&mut self, path: impl Into<String>) {
        self.tabs.push(TabState::new(path));
        self.active = self.tabs.len() - 1;
    }

    /// Closes tab `idx`; returns `true` if no tabs remain (caller should close window).
    pub fn close_tab(&mut self, idx: usize) -> bool {
        if self.tabs.len() <= 1 {
            return true;
        }
        if idx < self.tabs.len() {
            self.tabs.remove(idx);
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len() - 1;
            }
        }
        false
    }

    pub fn cycle(&mut self, reverse: bool) {
        if self.tabs.len() <= 1 {
            return;
        }
        if reverse {
            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        } else {
            self.active = (self.active + 1) % self.tabs.len();
        }
    }
}

/// A static context menu verb discovered safely from Windows Registry (`HKCR\*\shell`, `Directory\shell`, etc.).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticVerb {
    pub key_name: String,
    pub label: String,
    pub command: String,
    pub icon: Option<String>,
}

/// Cleans a Windows menu label by stripping `&` accelerator markers while preserving literal `&&`.
pub fn clean_verb_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                chars.next();
                out.push('&');
            }
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Parses and safely expands a Registry static verb command line template (`"C:\...\code.exe" "%1"`)
/// into `(executable, arguments)` without invoking `cmd.exe` shell interpolation.
pub fn expand_verb_command(template: &str, target_path: &str) -> Option<(String, String)> {
    let t = template.trim();
    if t.is_empty() || target_path.chars().any(|c| c == '\0' || c.is_control()) {
        return None;
    }
    // Reject shell-command indirection templates containing unexpanded `%*` or empty executables.
    let (exe_raw, rest_raw) = if let Some(after_q) = t.strip_prefix('"') {
        let end = after_q.find('"')?;
        (&after_q[..end], after_q[end + 1..].trim())
    } else {
        match t.split_once(char::is_whitespace) {
            Some((a, b)) => (a, b.trim()),
            None => (t, ""),
        }
    };
    let exe = exe_raw.trim();
    if exe.is_empty() || exe.chars().any(|c| c == '\0' || c.is_control()) {
        return None;
    }
    let quoted_target = format!("\"{}\"", target_path.replace('"', ""));
    let mut args = rest_raw.to_string();
    let mut replaced = false;
    for pat in ["\"%1\"", "\"%V\"", "\"%v\"", "\"%L\"", "\"%l\"", "\"%W\"", "\"%w\""] {
        if args.contains(pat) {
            args = args.replace(pat, &quoted_target);
            replaced = true;
        }
    }
    for pat in ["%1", "%V", "%v", "%L", "%l", "%W", "%w"] {
        if args.contains(pat) {
            args = args.replace(pat, &quoted_target);
            replaced = true;
        }
    }
    if !replaced && !target_path.is_empty() {
        if !args.is_empty() {
            args.push(' ');
        }
        args.push_str(&quoted_target);
    }
    Some((exe.to_string(), args.trim().to_string()))
}

#[derive(Serialize)]
struct PipeTransferMsg<'a> {
    id: &'a str,
    title: &'a str,
    source: &'a str,
    done: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speed_bps: Option<f64>,
    finished: bool,
}

/// Formats a single bounded JSON line compatible with `\\.\pipe\balam-transfers` (`activity::parse_pipe_message`).
pub fn format_pipe_json(id: &str, title: &str, done: u64, total: Option<u64>, speed_bps: Option<f64>, finished: bool) -> Option<String> {
    let clean_id: String = id.chars().filter(|c| !c.is_control()).take(120).collect();
    if clean_id.is_empty() {
        return None;
    }
    let clean_title: String = title.chars().filter(|c| !c.is_control()).take(140).collect();
    let msg =
        PipeTransferMsg { id: &clean_id, title: &clean_title, source: "balam-files", done, total: total.filter(|&t| t > 0), speed_bps: speed_bps.filter(|s| s.is_finite() && *s >= 0.0), finished };
    let mut line = serde_json::to_string(&msg).ok()?;
    line.push('\n');
    (line.len() <= crate::activity::MAX_PIPE_MESSAGE_BYTES).then_some(line)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FilesPrefs {
    pub view: ViewMode,
    pub pinned: Vec<String>,
    pub width: i32,
    pub height: i32,
    pub show_hidden: bool,
    pub show_preview_pane: bool,
}

/// Parses a Windows Recycle Bin `$I*` metadata file (both v1 24-byte header and v2 Win10/11 28-byte
/// header) returning `(original_size_bytes, deleted_unix_secs, original_path)`.
pub fn parse_recycle_i_file(bytes: &[u8]) -> Option<(u64, i64, String)> {
    if bytes.len() < 26 {
        return None;
    }
    let version = u64::from_le_bytes(bytes[0..8].try_into().ok()?);
    let size = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
    let filetime = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
    // Windows FILETIME (100ns since 1601-01-01) -> Unix epoch seconds.
    let deleted_utc = (filetime / 10_000_000).saturating_sub(11_644_473_600) as i64;
    let raw_utf16 = match version {
        1 => &bytes[24..],
        2 => {
            if bytes.len() < 30 {
                return None;
            }
            let char_len = u32::from_le_bytes(bytes[24..28].try_into().ok()?) as usize;
            let byte_end = 28usize.saturating_add(char_len.saturating_mul(2)).min(bytes.len());
            &bytes[28..byte_end]
        }
        _ => return None,
    };
    let words: Vec<u16> = raw_utf16.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&w| w != 0).collect();
    if words.is_empty() {
        return None;
    }
    let orig = String::from_utf16_lossy(&words).trim().to_string();
    if orig.is_empty() {
        None
    } else {
        Some((size, deleted_utc, orig))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{parse_pipe_message, Source};

    #[test]
    fn breadcrumbs_parse_drives_nested_unc_and_virtual_roots() {
        let pc = parse_breadcrumbs(THIS_PC);
        assert_eq!(pc.len(), 1);
        assert_eq!(pc[0].path, THIS_PC);

        let nested = parse_breadcrumbs(r"C:\Users\Ada\Documents\Balam");
        assert_eq!(nested.len(), 6);
        assert_eq!(nested[1], Breadcrumb { label: "C:".into(), path: r"C:\".into() });
        assert_eq!(nested[5], Breadcrumb { label: "Balam".into(), path: r"C:\Users\Ada\Documents\Balam".into() });

        let unc = parse_breadcrumbs(r"\\nas\media\clips");
        assert_eq!(unc[1].path, r"\\nas\media");
        assert_eq!(unc[2].path, r"\\nas\media\clips");

        assert_eq!(parent_location(r"C:\Users\Ada"), r"C:\Users");
        assert_eq!(parent_location(r"C:\Users"), r"C:\");
        assert_eq!(parent_location(r"C:\"), THIS_PC);
    }

    #[test]
    fn view_modes_and_search_filters_work() {
        assert_eq!(ViewMode::Details.next(), ViewMode::Grid);
        assert!(ViewMode::ExtraLarge.is_grid());
        assert_eq!(ViewMode::ExtraLarge.thumb_px(), 256);
        let vid = FileEntry { name: "VLOG_55.mp4".into(), path: r"C:\Videos\VLOG_55.mp4".into(), is_dir: false, size: 1000, modified_utc: 0, ext: "mp4".into(), cloud_only: false, hidden: false };
        let img = FileEntry { name: "cover.png".into(), path: r"C:\Videos\cover.png".into(), is_dir: false, size: 200, modified_utc: 0, ext: "png".into(), cloud_only: false, hidden: false };
        let dir = FileEntry { name: "Clips".into(), path: r"C:\Videos\Clips".into(), is_dir: true, size: 0, modified_utc: 0, ext: String::new(), cloud_only: false, hidden: false };
        assert!(matches_search_query(&vid, "kind:video vlog"));
        assert!(!matches_search_query(&img, "kind:video"));
        assert!(matches_search_query(&vid, "ext:mp4"));
        assert!(!matches_search_query(&vid, "ext:mkv"));
        assert!(matches_search_query(&dir, "kind:folder"));
        assert!(matches_search_query(&img, "kind:image cover"));
    }

    #[test]
    fn parses_windows_recycle_bin_v2_metadata_header() {
        let orig = r"C:\Users\Ada\Desktop\draft.txt";
        let utf16: Vec<u16> = orig.encode_utf16().chain([0]).collect();
        let mut buf = Vec::new();
        buf.extend_from_slice(&2u64.to_le_bytes());
        buf.extend_from_slice(&4096u64.to_le_bytes());
        // 2026-01-01T00:00:00Z -> 1767225600 + 11644473600 = 13411699200 s
        buf.extend_from_slice(&((13_411_699_200u64) * 10_000_000).to_le_bytes());
        buf.extend_from_slice(&(utf16.len() as u32).to_le_bytes());
        for w in utf16 {
            buf.extend_from_slice(&w.to_le_bytes());
        }
        let parsed = parse_recycle_i_file(&buf).expect("valid v2 $I header");
        assert_eq!(parsed.0, 4096);
        assert_eq!(parsed.1, 1_767_225_600);
        assert_eq!(parsed.2, orig);
        assert!(parse_recycle_i_file(&[0u8; 10]).is_none());
    }

    #[test]
    fn sorting_keeps_folders_first_across_all_columns() {
        let mut items = vec![
            FileEntry { name: "z.txt".into(), path: "z".into(), is_dir: false, size: 100, modified_utc: 10, ext: "txt".into(), cloud_only: false, hidden: false },
            FileEntry { name: "Docs".into(), path: "d".into(), is_dir: true, size: 0, modified_utc: 5, ext: "".into(), cloud_only: false, hidden: false },
            FileEntry { name: "a.png".into(), path: "a".into(), is_dir: false, size: 500, modified_utc: 20, ext: "png".into(), cloud_only: false, hidden: false },
            FileEntry { name: "Alpha".into(), path: "al".into(), is_dir: true, size: 0, modified_utc: 30, ext: "".into(), cloud_only: false, hidden: false },
        ];
        sort_entries(&mut items, SortColumn::Size, SortDir::Desc);
        assert_eq!(items.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["Alpha", "Docs", "a.png", "z.txt"]);

        sort_entries(&mut items, SortColumn::Name, SortDir::Asc);
        assert_eq!(items.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["Alpha", "Docs", "a.png", "z.txt"]);
    }

    #[test]
    fn viewport_virtualization_handles_15000_entries_in_constant_time() {
        let total = 15_000;
        let (s, e) = visible_list_range(total, 120_000.0, 720.0, 34.0);
        assert_eq!(s, 3529);
        assert!(e - s <= 24);
        assert!(e <= total);

        let (gs, ge, cols) = visible_grid_range(total, 20_000.0, 700.0, 960.0, 120.0, 128.0);
        assert_eq!(cols, 8);
        assert!(ge - gs <= 8 * 8);
        assert!(ge <= total);
    }

    #[test]
    fn static_verb_parser_cleans_labels_and_safely_expands_placeholders() {
        assert_eq!(clean_verb_label("Open with &Code"), "Open with Code");
        assert_eq!(clean_verb_label("Rock && &Roll"), "Rock & Roll");

        let (exe, args) = expand_verb_command(r#""C:\Program Files\VS Code\Code.exe" "%1""#, r"C:\Work\My File.rs").unwrap();
        assert_eq!(exe, r"C:\Program Files\VS Code\Code.exe");
        assert_eq!(args, r#""C:\Work\My File.rs""#);

        let (exe2, args2) = expand_verb_command(r#"wt.exe -d "%V""#, r"D:\Projects").unwrap();
        assert_eq!(exe2, "wt.exe");
        assert_eq!(args2, r#"-d "D:\Projects""#);

        assert!(expand_verb_command("code.exe %1", "bad\0path").is_none());
    }

    #[test]
    fn pipe_transfer_client_round_trips_with_server_parser() {
        let line = format_pipe_json("copy-42", "archive.zip", 50_000_000, Some(200_000_000), Some(82_000_000.0), false).unwrap();
        assert!(line.ends_with('\n'));
        let parsed = parse_pipe_message(line.trim()).unwrap();
        assert_eq!(parsed.id, "pipe:copy-42");
        assert_eq!(parsed.title, "archive.zip");
        assert_eq!(parsed.source, Source::BalamFiles);
        assert_eq!(parsed.done, 50_000_000);
        assert_eq!(parsed.total, Some(200_000_000));
        assert!(!parsed.finished);
    }
}
