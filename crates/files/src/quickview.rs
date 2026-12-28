//! Instant Spacebar QuickView previewer (images via WIC, text/code capped at 512 KB,
//! native audio playback via `winmm.dll` `mciSendStringW`, and OneDrive-safe metadata fallback).
use smooth_core::files_model::FileEntry;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Media::Multimedia::mciSendStringW;

/// Safe maximum bytes read when previewing text/code/JSON/log files (512 KB).
pub const MAX_TEXT_PREVIEW_BYTES: usize = 512 * 1024;
const MCI_ALIAS: &str = "balam_qv_audio";

#[derive(Clone)]
pub enum QuickContent {
    Image(Pixels),
    Text { lines: Vec<String>, truncated: bool },
    Audio { playing: bool },
    Meta { note: String },
}

#[derive(Clone)]
pub struct QuickViewState {
    pub entry: FileEntry,
    pub content: QuickContent,
    pub scroll: f32,
}

impl QuickViewState {
    pub fn load(entry: &FileEntry) -> Self {
        stop_audio();
        let content = if entry.is_dir {
            QuickContent::Meta { note: "Folder".into() }
        } else if entry.cloud_only {
            // Never hydrate OneDrive cloud-only files on Spacebar preview.
            QuickContent::Meta { note: "Cloud-only file (OneDrive Files On-Demand)".into() }
        } else if is_image_ext(&entry.ext) {
            match os::image::load(&entry.path, 1280) {
                Ok(px) => QuickContent::Image(px),
                Err(_) => QuickContent::Meta { note: "Unable to decode image".into() },
            }
        } else if is_audio_ext(&entry.ext) {
            let playing = start_audio(&entry.path);
            QuickContent::Audio { playing }
        } else if is_text_ext(&entry.ext) || entry.size <= 64 * 1024 {
            match load_bounded_text(&entry.path) {
                Some((lines, truncated)) => QuickContent::Text { lines, truncated },
                None => QuickContent::Meta { note: "Binary file preview unavailable".into() },
            }
        } else {
            QuickContent::Meta { note: entry.kind_label() }
        };
        Self { entry: entry.clone(), content, scroll: 0.0 }
    }

    pub fn toggle_audio(&mut self) {
        if let QuickContent::Audio { playing } = &mut self.content {
            if *playing {
                mci(&format!("pause {MCI_ALIAS}"));
                *playing = false;
            } else {
                mci(&format!("resume {MCI_ALIAS}"));
                *playing = true;
            }
        }
    }
}

pub fn stop_audio() {
    mci(&format!("stop {MCI_ALIAS}"));
    mci(&format!("close {MCI_ALIAS}"));
}

fn start_audio(path: &str) -> bool {
    if path.contains('"') || path.chars().any(|c| c.is_control()) {
        return false;
    }
    stop_audio();
    if mci(&format!("open \"{path}\" alias {MCI_ALIAS}")) != 0 {
        return false;
    }
    mci(&format!("play {MCI_ALIAS}")) == 0
}

fn mci(cmd: &str) -> u32 {
    let w = HSTRING::from(cmd);
    unsafe { mciSendStringW(&w, None, None) }
}

fn load_bounded_text(path: &str) -> Option<(Vec<String>, bool)> {
    let mut f = File::open(path).ok()?;
    let meta_len = f.metadata().ok().map_or(0, |m| m.len());
    let mut buf = vec![0u8; MAX_TEXT_PREVIEW_BYTES.min(meta_len as usize + 1)];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    // Reject obvious binary files containing NUL bytes in the first 4 KB.
    if buf.iter().take(4096).any(|&b| b == 0) {
        return None;
    }
    let truncated = meta_len > MAX_TEXT_PREVIEW_BYTES as u64;
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<String> = text.lines().take(2500).map(|l| l.replace('\t', "    ")).collect();
    Some((lines, truncated))
}

fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico")
}

fn is_audio_ext(ext: &str) -> bool {
    matches!(ext, "wav" | "mp3" | "m4a" | "wma")
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "rs"
            | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "xml"
            | "html"
            | "css"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "py"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "go"
            | "java"
            | "ps1"
            | "cmd"
            | "bat"
            | "sh"
            | "log"
            | "ini"
            | "cfg"
            | "csv"
            | "sql"
            | "gitignore"
            | "env"
    ) || Path::new(ext).as_os_str().is_empty()
}
