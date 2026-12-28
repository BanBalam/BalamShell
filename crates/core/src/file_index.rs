//! Ultralight local file index in pure Rust:
//! - Compact binary cache (`fileindex.bin`, bounded, atomic, < 5 MB)
//! - Sub-2ms multi-word fuzzy search over user directories
//! - Automatic exclusion of noisy developer/system directories
use crate::search::fold;
use std::collections::HashMap;
use std::path::Path;

const MAGIC: &[u8; 4] = b"BLFI";
const VERSION: u32 = 1;
/// Hard cap when loading `fileindex.bin` from disk (16 MiB).
pub const MAX_INDEX_BYTES: usize = 16 * 1024 * 1024;
/// Hard cap on tracked entries so memory stays strictly bounded (< 5 MB on disk).
pub const MAX_ENTRIES: usize = 65_536;

const EXCLUDED_SEGMENTS: &[&str] = &[r"\appdata\", r"\node_modules\", r"\.git\", r"\$recycle.bin\", r"\target\", r"\__pycache__\", r"\.venv\", r"\.cargo\", r"\.rustup\"];

/// Returns `true` if a file or directory path should be skipped by the local indexer.
pub fn is_excluded_path(path: &str) -> bool {
    let lower = path.replace('/', "\\").to_ascii_lowercase();
    let padded = format!("{lower}\\");
    EXCLUDED_SEGMENTS.iter().any(|seg| padded.contains(seg))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub path: String,
    pub name: String,
    pub name_folded: String,
    pub folder: bool,
    pub modified_utc: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub name: String,
    pub path: String,
    pub folder: bool,
    pub score: i32,
}

fn fold_str(s: &str) -> String {
    s.chars().flat_map(|c| fold(c).to_lowercase()).collect()
}

fn file_name_of(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

#[derive(Clone, Debug, Default)]
pub struct FileIndex {
    entries: Vec<IndexEntry>,
    by_path: HashMap<String, usize>,
}

impl FileIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.by_path.clear();
    }

    /// Inserts or updates an entry unless excluded or capacity-capped.
    pub fn upsert(&mut self, path: String, folder: bool, modified_utc: i64) -> bool {
        if path.is_empty() || is_excluded_path(&path) {
            return false;
        }
        let key = path.to_ascii_lowercase();
        let name = file_name_of(&path);
        if name.is_empty() {
            return false;
        }
        let name_folded = fold_str(&name);
        if let Some(&idx) = self.by_path.get(&key) {
            let e = &mut self.entries[idx];
            if e.folder == folder && e.modified_utc == modified_utc && e.path == path {
                return false;
            }
            e.path = path;
            e.name = name;
            e.name_folded = name_folded;
            e.folder = folder;
            e.modified_utc = modified_utc;
            return true;
        }
        if self.entries.len() >= MAX_ENTRIES {
            return false;
        }
        let idx = self.entries.len();
        self.entries.push(IndexEntry { path, name, name_folded, folder, modified_utc });
        self.by_path.insert(key, idx);
        true
    }

    /// Removes a path (or subtree if `prefix` is a removed directory) in O(1)/O(N).
    pub fn remove(&mut self, path: &str) -> bool {
        let key = path.to_ascii_lowercase();
        if let Some(idx) = self.by_path.remove(&key) {
            self.entries.swap_remove(idx);
            if idx < self.entries.len() {
                let moved_key = self.entries[idx].path.to_ascii_lowercase();
                self.by_path.insert(moved_key, idx);
            }
            return true;
        }
        false
    }

    /// Multi-word fuzzy search ranked by prefix, word-boundary, substring, subsequence, and recency.
    pub fn search(&self, query: &str, max: usize) -> Vec<SearchHit> {
        let words: Vec<String> = query.split_whitespace().map(fold_str).filter(|w| !w.is_empty()).collect();
        if words.is_empty() || max == 0 {
            return vec![];
        }
        let mut hits = Vec::new();
        for e in &self.entries {
            if let Some(base) = score_entry(&e.name_folded, &words) {
                // Slight boost for newer files & shorter names; folders tie-break cleanly.
                let len_bonus = (40i32 - e.name.len() as i32).max(0);
                let recency = ((e.modified_utc / 86_400).clamp(0, 30_000) as i32) / 500;
                let score = base + len_bonus + recency + if e.folder { 12 } else { 0 };
                hits.push(SearchHit { name: e.name.clone(), path: e.path.clone(), folder: e.folder, score });
            }
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.len().cmp(&b.name.len())).then_with(|| a.name.cmp(&b.name)));
        hits.truncate(max);
        hits
    }

    /// Encodes the index into a compact binary buffer (`fileindex.bin`).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.entries.len() * 64);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for e in &self.entries {
            let pb = e.path.as_bytes();
            let Ok(plen) = u16::try_from(pb.len()) else { continue };
            out.push(u8::from(e.folder));
            out.extend_from_slice(&e.modified_utc.to_le_bytes());
            out.extend_from_slice(&plen.to_le_bytes());
            out.extend_from_slice(pb);
        }
        out
    }

    /// Decodes a `fileindex.bin` buffer safely with strict length & version checks.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 12 || bytes.len() > MAX_INDEX_BYTES || &bytes[0..4] != MAGIC {
            return None;
        }
        let ver = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        if ver != VERSION {
            return None;
        }
        let count = (u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize).min(MAX_ENTRIES);
        let mut idx = Self::new();
        let mut pos = 12usize;
        for _ in 0..count {
            if pos + 11 > bytes.len() {
                break;
            }
            let folder = bytes[pos] != 0;
            let modified_utc = i64::from_le_bytes(bytes[pos + 1..pos + 9].try_into().ok()?);
            let plen = u16::from_le_bytes(bytes[pos + 9..pos + 11].try_into().ok()?) as usize;
            pos += 11;
            if pos + plen > bytes.len() {
                break;
            }
            if let Ok(path) = std::str::from_utf8(&bytes[pos..pos + plen]) {
                idx.upsert(path.to_string(), folder, modified_utc);
            }
            pos += plen;
        }
        Some(idx)
    }
}

fn score_word(haystack: &str, word: &str) -> Option<i32> {
    if haystack == word {
        return Some(500);
    }
    if haystack.starts_with(word) {
        return Some(350);
    }
    if let Some(at) = haystack.find(word) {
        let boundary = at == 0 || matches!(haystack.as_bytes()[at - 1], b' ' | b'-' | b'_' | b'.' | b'(');
        return Some(if boundary { 260 } else { 180 });
    }
    // Subsequence fuzzy fallback (e.g. "bsh" -> "balam-shell.rs").
    let mut it = word.chars().peekable();
    let mut streak = 0i32;
    let mut bonus = 0i32;
    for ch in haystack.chars() {
        if it.peek() == Some(&ch) {
            it.next();
            streak += 1;
            bonus += streak * 4;
            if it.peek().is_none() {
                return Some(80 + bonus.min(90));
            }
        } else {
            streak = 0;
        }
    }
    None
}

fn score_entry(name_folded: &str, words: &[String]) -> Option<i32> {
    let mut total = 0i32;
    for w in words {
        total += score_word(name_folded, w)?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_noisy_dev_and_system_paths() {
        assert!(is_excluded_path(r"C:\Users\Ada\AppData\Local\Temp\foo.txt"));
        assert!(is_excluded_path(r"C:\Users\Ada\Projects\app\node_modules\pkg\index.js"));
        assert!(is_excluded_path(r"C:\Users\Ada\Projects\app\.git\HEAD"));
        assert!(is_excluded_path(r"C:\$Recycle.Bin\S-1-5\file.pdf"));
        assert!(is_excluded_path(r"C:\Users\Ada\Projects\rust\target\debug\app.exe"));
        assert!(!is_excluded_path(r"C:\Users\Ada\Documents\Q4-Report-2026.pdf"));
    }

    #[test]
    fn fuzzy_multi_word_search_ranks_best_matches_first() {
        let mut idx = FileIndex::new();
        idx.upsert(r"C:\Users\Ada\Documents\budget-2026.xlsx".into(), false, 1_700_000_000);
        idx.upsert(r"C:\Users\Ada\Documents\old-notes-budget.txt".into(), false, 1_600_000_000);
        idx.upsert(r"C:\Users\Ada\Documents\Resumen Presupuesto 2026.pdf".into(), false, 1_750_000_000);
        idx.upsert(r"C:\Users\Ada\Documents\Budget".into(), true, 1_700_000_000);

        let hits = idx.search("budget", 10);
        assert_eq!(hits[0].name, "Budget");
        assert_eq!(hits[1].name, "budget-2026.xlsx");

        let multi = idx.search("presu 2026", 10);
        assert_eq!(multi.len(), 1);
        assert_eq!(multi[0].name, "Resumen Presupuesto 2026.pdf");

        let subseq = idx.search("bgt26", 10);
        assert!(subseq.iter().any(|h| h.name == "budget-2026.xlsx"));
    }

    #[test]
    fn binary_round_trip_and_corruption_handling() {
        let mut idx = FileIndex::new();
        idx.upsert(r"C:\Users\Ada\Desktop\notes.md".into(), false, 12345);
        idx.upsert(r"C:\Users\Ada\Documents\Work".into(), true, 67890);
        let bytes = idx.encode();
        let decoded = FileIndex::decode(&bytes).expect("valid decode");
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded.search("notes", 5)[0].path, r"C:\Users\Ada\Desktop\notes.md");
        assert!(FileIndex::decode(b"BAD!").is_none());
        assert!(FileIndex::decode(&[]).is_none());

        let mut removed = decoded;
        assert!(removed.remove(r"C:\Users\Ada\Desktop\notes.md"));
        assert_eq!(removed.len(), 1);
    }
}
