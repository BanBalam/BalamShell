//! Pure Balam Desktop state & geometry model:
//! magnetic icon grid, free-position persistence (`desktop.json`), sorting,
//! OneDrive cloud-only detection, hit-testing, and lasso selection.
use serde::{Deserialize, Serialize};
use smooth_shapes::{rect, Rect};
use std::collections::{HashMap, HashSet};

pub const RECYCLE_BIN_ID: &str = "special:recycle_bin";
/// Windows `FILE_ATTRIBUTE_OFFLINE` (0x1000).
pub const ATTR_OFFLINE: u32 = 0x0000_1000;
/// Windows `FILE_ATTRIBUTE_RECALL_ON_OPEN` (0x0004_0000).
pub const ATTR_RECALL_ON_OPEN: u32 = 0x0004_0000;
/// Windows `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` (0x0040_0000) — OneDrive Files On-Demand placeholder.
pub const ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

/// Returns `true` when reading file contents or thumbnails would trigger a cloud hydration (OneDrive).
pub fn is_cloud_only(file_attributes: u32) -> bool {
    (file_attributes & (ATTR_OFFLINE | ATTR_RECALL_ON_OPEN | ATTR_RECALL_ON_DATA_ACCESS)) != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl IconSize {
    /// Grid cell `(width, height)` in DIPs.
    pub fn cell(self) -> (f32, f32) {
        match self {
            IconSize::Small => (78.0, 88.0),
            IconSize::Medium => (92.0, 102.0),
            IconSize::Large => (114.0, 124.0),
        }
    }

    /// Icon picture dimension in DIPs.
    pub fn icon_px(self) -> f32 {
        match self {
            IconSize::Small => 36.0,
            IconSize::Medium => 48.0,
            IconSize::Large => 64.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortBy {
    #[default]
    Name,
    Date,
    Size,
    Kind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallpaperFit {
    #[default]
    Fill,
    Fit,
    Center,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    RecycleBin { full: bool },
    Folder,
    Shortcut,
    File,
}

impl EntryKind {
    fn sort_rank(self) -> u8 {
        match self {
            EntryKind::RecycleBin { .. } => 0,
            EntryKind::Folder => 1,
            EntryKind::Shortcut => 2,
            EntryKind::File => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopEntry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub size_bytes: u64,
    pub modified_utc: i64,
    pub cloud_only: bool,
}

impl DesktopEntry {
    pub fn extension_lower(&self) -> String {
        if self.kind == EntryKind::Folder {
            return String::new();
        }
        std::path::Path::new(&self.path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GridPos {
    pub col: i32,
    pub row: i32,
}

/// Persisted in `%LOCALAPPDATA%\BalamShell\desktop.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopLayout {
    #[serde(default = "yes")]
    pub show_icons: bool,
    #[serde(default)]
    pub icon_size: IconSize,
    #[serde(default)]
    pub wallpaper_fit: WallpaperFit,
    /// Map of monitor resolution key (e.g. `"0,0,1920x1080"`) -> entry id -> grid coordinates.
    #[serde(default)]
    pub monitors: HashMap<String, HashMap<String, GridPos>>,
}

fn yes() -> bool {
    true
}

impl Default for DesktopLayout {
    fn default() -> Self {
        Self { show_icons: true, icon_size: IconSize::Medium, wallpaper_fit: WallpaperFit::Fill, monitors: HashMap::new() }
    }
}

impl DesktopLayout {
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
    pub fn from_json(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }
    pub fn monitor_key(x: i32, y: i32, w: i32, h: i32) -> String {
        format!("{x},{y},{w}x{h}")
    }
}

/// Strips `.lnk` / `.url` suffixes for desktop shortcut labels while keeping regular extensions.
pub fn clean_entry_name(file_name: &str, is_dir: bool) -> String {
    if is_dir {
        return file_name.to_string();
    }
    let lower = file_name.to_ascii_lowercase();
    for ext in [".lnk", ".url"] {
        if lower.ends_with(ext) && file_name.len() > ext.len() {
            return file_name[..file_name.len() - ext.len()].to_string();
        }
    }
    file_name.to_string()
}

pub fn grid_bounds(area: Rect, icon_size: IconSize) -> (i32, i32) {
    let (cw, ch) = icon_size.cell();
    let cols = ((area.w / cw).floor() as i32).max(1);
    let rows = ((area.h / ch).floor() as i32).max(1);
    (cols, rows)
}

pub fn cell_rect(area: Rect, icon_size: IconSize, pos: GridPos) -> Rect {
    let (cw, ch) = icon_size.cell();
    rect(area.x + pos.col as f32 * cw, area.y + pos.row as f32 * ch, cw, ch)
}

pub fn snap_to_grid(area: Rect, icon_size: IconSize, x: f32, y: f32) -> GridPos {
    let (cw, ch) = icon_size.cell();
    let (cols, rows) = grid_bounds(area, icon_size);
    let col = (((x - area.x) / cw).floor() as i32).clamp(0, cols - 1);
    let row = (((y - area.y) / ch).floor() as i32).clamp(0, rows - 1);
    GridPos { col, row }
}

fn next_free(used: &HashSet<GridPos>, cols: i32, rows: i32) -> GridPos {
    for col in 0..cols {
        for row in 0..rows {
            let p = GridPos { col, row };
            if !used.contains(&p) {
                return p;
            }
        }
    }
    // Overflow beyond visible cells: extend rightward cleanly without overlapping.
    let mut col = cols;
    loop {
        for row in 0..rows {
            let p = GridPos { col, row };
            if !used.contains(&p) {
                return p;
            }
        }
        col += 1;
    }
}

/// Assigns every entry to a non-overlapping grid cell, honoring saved free positions first
/// and auto-filling new entries top-to-bottom column-by-column.
pub fn place_entries(entries: &[DesktopEntry], saved: Option<&HashMap<String, GridPos>>, cols: i32, rows: i32) -> Vec<(usize, GridPos)> {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let mut used = HashSet::new();
    let mut out = vec![None; entries.len()];

    if let Some(map) = saved {
        for (idx, e) in entries.iter().enumerate() {
            if let Some(&pos) = map.get(&e.id) {
                let clamped = GridPos { col: pos.col.clamp(0, cols - 1), row: pos.row.clamp(0, rows - 1) };
                if used.insert(clamped) {
                    out[idx] = Some(clamped);
                }
            }
        }
    }
    for (idx, slot) in out.iter_mut().enumerate() {
        if slot.is_none() {
            let p = next_free(&used, cols, rows);
            used.insert(p);
            *slot = Some(p);
        }
        let _ = idx;
    }
    out.into_iter().enumerate().filter_map(|(i, p)| p.map(|pos| (i, pos))).collect()
}

pub fn sort_order(entries: &[DesktopEntry], by: SortBy) -> Vec<usize> {
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by(|&ai, &bi| {
        let (a, b) = (&entries[ai], &entries[bi]);
        let bin_cmp = (a.kind.sort_rank() != 0).cmp(&(b.kind.sort_rank() != 0));
        if bin_cmp != std::cmp::Ordering::Equal {
            return bin_cmp;
        }
        let folder_cmp = (a.kind != EntryKind::Folder).cmp(&(b.kind != EntryKind::Folder));
        if folder_cmp != std::cmp::Ordering::Equal {
            return folder_cmp;
        }
        match by {
            SortBy::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            SortBy::Date => b.modified_utc.cmp(&a.modified_utc).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())),
            SortBy::Size => b.size_bytes.cmp(&a.size_bytes).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())),
            SortBy::Kind => {
                a.kind.sort_rank().cmp(&b.kind.sort_rank()).then_with(|| a.extension_lower().cmp(&b.extension_lower())).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            }
        }
    });
    order
}

/// Computes fresh sorted grid positions for all entries (column-major, Recycle Bin at `(0, 0)`).
pub fn sort_to_grid(entries: &[DesktopEntry], by: SortBy, cols: i32, rows: i32) -> HashMap<String, GridPos> {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let mut map = HashMap::new();
    let mut used = HashSet::new();
    for idx in sort_order(entries, by) {
        let pos = next_free(&used, cols, rows);
        used.insert(pos);
        map.insert(entries[idx].id.clone(), pos);
    }
    map
}

pub fn hit_test(placed: &[(usize, GridPos)], area: Rect, icon_size: IconSize, x: f32, y: f32) -> Option<usize> {
    placed.iter().find_map(|&(idx, pos)| cell_rect(area, icon_size, pos).inset(4.0, 4.0).contains(x, y).then_some(idx))
}

pub fn normalize_rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    let x = x0.min(x1);
    let y = y0.min(y1);
    rect(x, y, (x1 - x0).abs(), (y1 - y0).abs())
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

pub fn lasso_select(placed: &[(usize, GridPos)], area: Rect, icon_size: IconSize, lasso: Rect) -> Vec<usize> {
    placed.iter().filter(|&&(_, pos)| intersects(cell_rect(area, icon_size, pos).inset(6.0, 6.0), lasso)).map(|&(idx, _)| idx).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<DesktopEntry> {
        vec![
            DesktopEntry { id: RECYCLE_BIN_ID.into(), name: "Recycle Bin".into(), path: String::new(), kind: EntryKind::RecycleBin { full: true }, size_bytes: 0, modified_utc: 0, cloud_only: false },
            DesktopEntry { id: "z.txt".into(), name: "zebra.txt".into(), path: r"C:\Users\Ada\Desktop\zebra.txt".into(), kind: EntryKind::File, size_bytes: 500, modified_utc: 200, cloud_only: true },
            DesktopEntry {
                id: "a.pdf".into(),
                name: "alpha.pdf".into(),
                path: r"C:\Users\Ada\Desktop\alpha.pdf".into(),
                kind: EntryKind::File,
                size_bytes: 4000,
                modified_utc: 100,
                cloud_only: false,
            },
            DesktopEntry { id: "docs".into(), name: "Projects".into(), path: r"C:\Users\Ada\Desktop\Projects".into(), kind: EntryKind::Folder, size_bytes: 0, modified_utc: 300, cloud_only: false },
        ]
    }

    #[test]
    fn cloud_only_detects_onedrive_placeholder_attributes() {
        assert!(is_cloud_only(ATTR_RECALL_ON_DATA_ACCESS));
        assert!(is_cloud_only(ATTR_OFFLINE));
        assert!(is_cloud_only(ATTR_RECALL_ON_OPEN));
        assert!(!is_cloud_only(0x20)); // FILE_ATTRIBUTE_ARCHIVE
    }

    #[test]
    fn grid_placement_preserves_saved_positions_and_resolves_collisions() {
        let entries = sample_entries();
        let mut saved = HashMap::new();
        saved.insert("a.pdf".into(), GridPos { col: 3, row: 2 });
        // Deliberate collision on (3, 2) -> second item moves to first free cell.
        saved.insert("z.txt".into(), GridPos { col: 3, row: 2 });

        let placed = place_entries(&entries, Some(&saved), 10, 6);
        assert_eq!(placed.len(), entries.len());
        let unique: HashSet<GridPos> = placed.iter().map(|(_, p)| *p).collect();
        assert_eq!(unique.len(), entries.len());
        // z.txt came before a.pdf in entries so z.txt claimed (3,2); a.pdf got a non-colliding cell.
        assert_eq!(placed.iter().find(|(i, _)| *i == 1).unwrap().1, GridPos { col: 3, row: 2 });
    }

    #[test]
    fn sort_puts_recycle_bin_then_folders_then_sorted_files() {
        let entries = sample_entries();
        let by_name: Vec<&str> = sort_order(&entries, SortBy::Name).into_iter().map(|i| entries[i].name.as_str()).collect();
        assert_eq!(by_name, vec!["Recycle Bin", "Projects", "alpha.pdf", "zebra.txt"]);

        let by_size: Vec<&str> = sort_order(&entries, SortBy::Size).into_iter().map(|i| entries[i].name.as_str()).collect();
        assert_eq!(by_size, vec!["Recycle Bin", "Projects", "alpha.pdf", "zebra.txt"]);

        let by_date: Vec<&str> = sort_order(&entries, SortBy::Date).into_iter().map(|i| entries[i].name.as_str()).collect();
        assert_eq!(by_date, vec!["Recycle Bin", "Projects", "zebra.txt", "alpha.pdf"]);
    }

    #[test]
    fn desktop_layout_json_round_trip_and_lasso_hit_test() {
        let mut layout = DesktopLayout::default();
        let key = DesktopLayout::monitor_key(0, 0, 1920, 1080);
        let mut map = HashMap::new();
        map.insert("a.pdf".into(), GridPos { col: 1, row: 0 });
        layout.monitors.insert(key.clone(), map);
        let json = layout.to_json_pretty().unwrap();
        assert_eq!(DesktopLayout::from_json(&json).unwrap(), layout);

        let area = rect(16.0, 48.0, 1888.0, 960.0);
        let entries = sample_entries();
        let placed = place_entries(&entries, None, 10, 8);
        assert_eq!(hit_test(&placed, area, IconSize::Medium, 50.0, 90.0), Some(0));
        let lasso = normalize_rect(20.0, 50.0, 100.0, 260.0);
        let picked = lasso_select(&placed, area, IconSize::Medium, lasso);
        assert!(picked.contains(&0) && picked.contains(&1));
    }

    #[test]
    fn strips_shortcut_suffix_only_for_files() {
        assert_eq!(clean_entry_name("Discord.lnk", false), "Discord");
        assert_eq!(clean_entry_name("notes.txt", false), "notes.txt");
        assert_eq!(clean_entry_name("Folder.lnk", true), "Folder.lnk");
    }
}
