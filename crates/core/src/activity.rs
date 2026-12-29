//! Pure state model for active downloads, Steam updates, Win32 installers, and local file transfers.
use serde::Deserialize;
use std::collections::HashMap;

/// Maximum UTF-8 byte length accepted for a single Named Pipe JSON transfer message.
pub const MAX_PIPE_MESSAGE_BYTES: usize = 4096;

/// Default staleness timeout after which an un-updated transfer auto-hides.
pub const STALE_TIMEOUT_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    Edge,
    Brave,
    Chrome,
    Firefox,
    Steam,
    BalamFiles,
    Installer,
    #[default]
    Other,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Edge => "Edge",
            Source::Brave => "Brave",
            Source::Chrome => "Chrome",
            Source::Firefox => "Firefox",
            Source::Steam => "Steam",
            Source::BalamFiles => "Balam Files",
            Source::Installer => "Installer",
            Source::Other => "Download",
        }
    }

    pub fn from_name(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "edge" | "msedge" | "microsoft edge" => Source::Edge,
            "brave" => Source::Brave,
            "chrome" | "google chrome" | "chromium" => Source::Chrome,
            "firefox" | "mozilla firefox" => Source::Firefox,
            "steam" => Source::Steam,
            "balamfiles" | "balam-files" | "balam files" | "files" => Source::BalamFiles,
            "installer" | "setup" | "winget" | "7z" | "7-zip" => Source::Installer,
            _ => Source::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transfer {
    pub id: String,
    pub title: String,
    pub source: Source,
    pub done: u64,
    pub total: Option<u64>,
    /// Smoothed transfer speed in bytes per second.
    pub speed_bps: f64,
    /// Optional explicit fraction (`0.0..=1.0`) when total bytes are unknown (e.g. `ITaskbarList3`).
    pub progress: Option<f32>,
    pub updated_ms: u64,
}

impl Transfer {
    /// Progress fraction `0.0..=1.0`, if known.
    pub fn fraction(&self) -> Option<f32> {
        if let Some(total) = self.total.filter(|&t| t > 0) {
            Some((self.done as f64 / total as f64).clamp(0.0, 1.0) as f32)
        } else {
            self.progress.map(|p| p.clamp(0.0, 1.0))
        }
    }
    /// Rounded percentage `0..=100`, if known.
    pub fn percent(&self) -> Option<u32> {
        self.fraction().map(|f| (f * 100.0).round() as u32)
    }
}

/// Incoming update for one active transfer before EMA smoothing and deduplication.
#[derive(Clone, Debug, PartialEq)]
pub struct TransferUpdate {
    pub id: String,
    pub title: String,
    pub source: Source,
    pub done: u64,
    pub total: Option<u64>,
    pub speed_bps: Option<f64>,
    pub progress: Option<f32>,
    pub finished: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Tracker {
    items: HashMap<String, Transfer>,
}

impl Tracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or updates a transfer, applying EMA speed smoothing (`alpha = 0.35`) and removing completed ones.
    pub fn upsert(&mut self, upd: TransferUpdate, now_ms: u64) {
        let key = normalize_id(&upd.id);
        if key.is_empty() {
            return;
        }
        let completed = upd.finished || upd.total.is_some_and(|t| t > 0 && upd.done >= t) || upd.progress.is_some_and(|p| p >= 0.9995);
        if completed {
            self.items.remove(&key);
            return;
        }
        let title = sanitize_text(&upd.title, 140);
        if let Some(existing) = self.items.get_mut(&key) {
            let dt_ms = now_ms.saturating_sub(existing.updated_ms);
            let instant_speed = upd.speed_bps.filter(|s| s.is_finite() && *s >= 0.0).unwrap_or_else(|| {
                if dt_ms >= 100 && upd.done >= existing.done {
                    (upd.done - existing.done) as f64 * 1000.0 / dt_ms as f64
                } else {
                    existing.speed_bps
                }
            });
            let smoothed = if existing.speed_bps <= 1.0 { instant_speed } else { existing.speed_bps * 0.65 + instant_speed * 0.35 };
            if !title.is_empty() {
                existing.title = title;
            }
            if upd.source != Source::Other {
                existing.source = upd.source;
            }
            existing.done = upd.done;
            existing.total = upd.total.or(existing.total);
            existing.progress = upd.progress.or(existing.progress);
            existing.speed_bps = smoothed.max(0.0);
            existing.updated_ms = now_ms;
        } else {
            let speed = upd.speed_bps.filter(|s| s.is_finite() && *s >= 0.0).unwrap_or(0.0);
            self.items.insert(
                key.clone(),
                Transfer {
                    id: key,
                    title: if title.is_empty() { upd.source.label().into() } else { title },
                    source: upd.source,
                    done: upd.done,
                    total: upd.total,
                    speed_bps: speed,
                    progress: upd.progress.map(|p| p.clamp(0.0, 1.0)),
                    updated_ms: now_ms,
                },
            );
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.items.remove(&normalize_id(id));
    }

    /// Removes transfers belonging to a source prefix that are no longer present in `live_ids`.
    pub fn retain_prefix(&mut self, prefix: &str, live_ids: &[String]) {
        let live: std::collections::HashSet<String> = live_ids.iter().map(|s| normalize_id(s)).collect();
        self.items.retain(|k, _| !k.starts_with(prefix) || live.contains(k));
    }

    /// Removes transfers that have not been refreshed within `timeout_ms`.
    pub fn prune(&mut self, now_ms: u64, timeout_ms: u64) {
        self.items.retain(|_, t| now_ms.saturating_sub(t.updated_ms) <= timeout_ms);
    }

    /// Active transfers ordered with the primary (fastest / most recent) transfer first.
    pub fn list(&self) -> Vec<Transfer> {
        let mut v: Vec<Transfer> = self.items.values().cloned().collect();
        v.sort_by(|a, b| b.speed_bps.total_cmp(&a.speed_bps).then_with(|| b.updated_ms.cmp(&a.updated_ms)).then_with(|| a.title.cmp(&b.title)));
        v
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

fn normalize_id(s: &str) -> String {
    sanitize_text(s, 180).to_ascii_lowercase()
}

fn sanitize_text(s: &str, max_chars: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max_chars).collect::<String>().trim().to_string()
}

/// Parses an active Steam download/update from `appmanifest_*.acf`.
/// Returns `None` when the game is already installed (`StateFlags == 4`) or has no active bytes remaining.
pub fn parse_steam_manifest(text: &str) -> Option<TransferUpdate> {
    parse_steam_manifest_with_hints(text, 0, None)
}

/// Parses an active Steam download/update from `appmanifest_*.acf`, enriched with real-time bytes
/// accumulated inside `steamapps/downloading/<appid>` and the latest transfer rate from `logs/content_log.txt`.
/// Fixes the classic Steam quirk where `BytesDownloaded` stays `0` inside the `.acf` while downloading live.
pub fn parse_steam_manifest_with_hints(text: &str, downloading_dir_bytes: u64, log_speed_bps: Option<f64>) -> Option<TransferUpdate> {
    let first = |k| crate::feeds::vdf(text, k).into_iter().next();
    let appid = first("appid")?;
    let name = first("name")?;
    let flags: u32 = first("StateFlags")?.parse().ok()?;
    // Steam active transfer/install flags: Staging (256), Committing (512), UpdateRunning (1024), Preallocating (2048).
    const ACTIVE_MASK: u32 = 256 | 512 | 1024 | 2048;
    if (flags & ACTIVE_MASK) == 0 {
        return None;
    }
    let dl_total: u64 = first("BytesToDownload").and_then(|s| s.parse().ok()).unwrap_or(0);
    let dl_done_acf: u64 = first("BytesDownloaded").and_then(|s| s.parse().ok()).unwrap_or(0);
    let stage_total: u64 = first("BytesToStage").and_then(|s| s.parse().ok()).unwrap_or(0);
    let stage_done: u64 = first("BytesStaged").and_then(|s| s.parse().ok()).unwrap_or(0);

    let (done, total) = if dl_total > 0 && dl_done_acf < dl_total {
        // Combine manifest progress with live bytes written into `steamapps/downloading/<appid>`.
        // Cap at `dl_total - 1` when inferred from disk so the indicator never prematurely self-completes.
        let inferred = downloading_dir_bytes.min(dl_total.saturating_sub(1));
        (dl_done_acf.max(inferred), dl_total)
    } else if stage_total > 0 && stage_done < stage_total {
        (stage_done, stage_total)
    } else {
        return None;
    };
    if total == 0 || done >= total {
        return None;
    }
    Some(TransferUpdate {
        id: format!("steam:{appid}"),
        title: name.to_string(),
        source: Source::Steam,
        done,
        total: Some(total),
        speed_bps: log_speed_bps.filter(|s| s.is_finite() && *s > 0.0),
        progress: None,
        finished: false,
    })
}

/// Extracts the latest live download rate (`Current download rate: XX.XXX Mbps`) from Steam's
/// `logs/content_log.txt` tail and converts it to bytes/sec (`Mbps * 125_000.0`).
pub fn parse_steam_content_log_rate(tail: &str) -> Option<f64> {
    for line in tail.lines().rev() {
        if let Some(rest) = line.split("Current download rate:").nth(1) {
            let num_str = rest.split_whitespace().next()?;
            let mbps: f64 = num_str.parse().ok()?;
            if mbps.is_finite() && mbps >= 0.0 {
                return Some(mbps * 125_000.0);
            }
        }
    }
    None
}

#[derive(Deserialize)]
struct PipePayload {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    done: u64,
    #[serde(default)]
    total: Option<u64>,
    #[serde(default)]
    speed_bps: Option<f64>,
    #[serde(default)]
    progress: Option<f32>,
    #[serde(default)]
    finished: bool,
}

/// Parses a single bounded JSON line sent over `\\.\pipe\balam-transfers`.
pub fn parse_pipe_message(raw: &str) -> Option<TransferUpdate> {
    if raw.len() > MAX_PIPE_MESSAGE_BYTES || raw.trim().is_empty() {
        return None;
    }
    let p: PipePayload = serde_json::from_str(raw).ok()?;
    let id = sanitize_text(&p.id, 128);
    if id.is_empty() {
        return None;
    }
    let source = if p.source.is_empty() { Source::BalamFiles } else { Source::from_name(&p.source) };
    Some(TransferUpdate {
        id: format!("pipe:{id}"),
        title: sanitize_text(&p.title, 140),
        source,
        done: p.done,
        total: p.total.filter(|&t| t > 0),
        speed_bps: p.speed_bps.filter(|s| s.is_finite() && *s >= 0.0),
        progress: p.progress.filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 1.0)),
        finished: p.finished,
    })
}

/// Strips temporary browser suffixes (`.crdownload`, `.part`, `.tmp`) to show the clean destination filename.
pub fn clean_download_name(filename: &str) -> String {
    let mut name = filename.trim();
    for suffix in [".crdownload", ".part", ".tmp", ".download"] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            name = stripped;
            break;
        }
    }
    sanitize_text(name, 120)
}

/// Pure JSON codecs for the optional local Discord RPC protocol (`\\.\pipe\discord-ipc-0`).
pub mod discord {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
    pub struct StoredAuth {
        pub client_id: String,
        pub access_token: String,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct RpcReply {
        pub is_error: bool,
        pub access_token: Option<String>,
        pub code: Option<String>,
        pub mute: Option<bool>,
        pub deaf: Option<bool>,
        pub data_present: bool,
    }

    pub fn encode_auth(auth: &StoredAuth) -> Option<Vec<u8>> {
        serde_json::to_vec(auth).ok()
    }

    pub fn decode_auth(bytes: &[u8]) -> Option<StoredAuth> {
        serde_json::from_slice(bytes).ok()
    }

    pub fn handshake(client_id: &str) -> String {
        serde_json::json!({ "v": 1, "client_id": client_id }).to_string()
    }

    pub fn authenticate(nonce: u64, access_token: &str) -> String {
        serde_json::json!({
            "cmd": "AUTHENTICATE",
            "args": { "access_token": access_token },
            "nonce": format!("balam-{nonce}"),
        })
        .to_string()
    }

    pub fn authorize(nonce: u64, client_id: &str) -> String {
        serde_json::json!({
            "cmd": "AUTHORIZE",
            "args": {
                "client_id": client_id,
                "scopes": ["rpc", "rpc.voice.read", "rpc.voice.write"],
            },
            "nonce": format!("balam-{nonce}"),
        })
        .to_string()
    }

    pub fn get_voice_settings(nonce: u64) -> String {
        serde_json::json!({ "cmd": "GET_VOICE_SETTINGS", "args": {}, "nonce": format!("balam-{nonce}") }).to_string()
    }

    pub fn get_selected_voice_channel(nonce: u64) -> String {
        serde_json::json!({ "cmd": "GET_SELECTED_VOICE_CHANNEL", "args": {}, "nonce": format!("balam-{nonce}") }).to_string()
    }

    pub fn set_voice_settings(nonce: u64, mute: Option<bool>, deaf: Option<bool>) -> String {
        let mut args = serde_json::Map::new();
        if let Some(m) = mute {
            args.insert("mute".into(), serde_json::Value::Bool(m));
        }
        if let Some(d) = deaf {
            args.insert("deaf".into(), serde_json::Value::Bool(d));
        }
        serde_json::json!({
            "cmd": "SET_VOICE_SETTINGS",
            "args": args,
            "nonce": format!("balam-{nonce}"),
        })
        .to_string()
    }

    pub fn hang_up(nonce: u64) -> String {
        serde_json::json!({
            "cmd": "SELECT_VOICE_CHANNEL",
            "args": { "channel_id": serde_json::Value::Null },
            "nonce": format!("balam-{nonce}"),
        })
        .to_string()
    }

    pub fn parse_reply(raw: &str) -> Option<RpcReply> {
        let v: serde_json::Value = serde_json::from_str(raw).ok()?;
        let data = v.get("data");
        Some(RpcReply {
            is_error: v.get("evt").and_then(|e| e.as_str()) == Some("ERROR"),
            access_token: data.and_then(|d| d.get("access_token")).and_then(|s| s.as_str()).map(String::from),
            code: data.and_then(|d| d.get("code")).and_then(|s| s.as_str()).map(String::from),
            mute: data.and_then(|d| d.get("mute")).and_then(|b| b.as_bool()),
            deaf: data.and_then(|d| d.get("deaf")).and_then(|b| b.as_bool()),
            data_present: data.is_some_and(|d| !d.is_null()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_deduplicates_smooths_speed_and_auto_hides() {
        let mut tr = Tracker::new();
        assert!(tr.is_empty());
        tr.upsert(
            TransferUpdate {
                id: "dl:file.zip".into(),
                title: "file.zip".into(),
                source: Source::Edge,
                done: 10_000_000,
                total: Some(100_000_000),
                speed_bps: Some(20_000_000.0),
                progress: None,
                finished: false,
            },
            1_000,
        );
        // Same ID with different casing deduplicates and smooths speed via EMA.
        tr.upsert(
            TransferUpdate { id: "DL:FILE.ZIP".into(), title: "file.zip".into(), source: Source::Edge, done: 40_000_000, total: Some(100_000_000), speed_bps: None, progress: None, finished: false },
            2_000,
        );
        let list = tr.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].percent(), Some(40));
        // Instant speed = 30 MB/s, EMA = 20*0.65 + 30*0.35 = 23.5 MB/s.
        assert!((list[0].speed_bps - 23_500_000.0).abs() < 100.0, "speed={}", list[0].speed_bps);

        // Stale transfer prunes to empty (auto-hide).
        tr.prune(10_000, STALE_TIMEOUT_MS);
        assert!(tr.is_empty());
    }

    #[test]
    fn completed_transfer_removes_itself() {
        let mut tr = Tracker::new();
        tr.upsert(
            TransferUpdate { id: "pipe:copy-1".into(), title: "Videos".into(), source: Source::BalamFiles, done: 50, total: Some(100), speed_bps: Some(50.0), progress: None, finished: false },
            100,
        );
        assert!(!tr.is_empty());
        tr.upsert(TransferUpdate { id: "pipe:copy-1".into(), title: "Videos".into(), source: Source::BalamFiles, done: 100, total: Some(100), speed_bps: None, progress: None, finished: false }, 200);
        assert!(tr.is_empty());
    }

    #[test]
    fn steam_real_progress_combines_downloading_dir_staging_and_log_rate() {
        let rl_acf = r#"
        "AppState"
        {
            "appid" "252950"
            "name" "Rocket League"
            "StateFlags" "1026"
            "BytesToDownload" "3992947056"
            "BytesDownloaded" "0"
            "BytesToStage" "31265143893"
            "BytesStaged" "0"
        }
        "#;
        let log = "[2026-12-28 23:38:48] Current download rate: 39.785 Mbps\n[2026-12-28 23:39:49] Current download rate: 46.385 Mbps\n";
        let rate = parse_steam_content_log_rate(log).unwrap();
        assert!((rate - 46.385 * 125_000.0).abs() < 1.0);
        // Simulate 88% downloaded on disk inside steamapps/downloading/252950 while .acf still reads BytesDownloaded = 0.
        let disk_bytes = (3_992_947_056_f64 * 0.88) as u64;
        let upd = parse_steam_manifest_with_hints(rl_acf, disk_bytes, Some(rate)).unwrap();
        assert_eq!(upd.title, "Rocket League");
        assert_eq!(upd.done, disk_bytes);
        assert_eq!(upd.total, Some(3_992_947_056));
        assert!(upd.speed_bps.unwrap() > 5_000_000.0);

        // Once BytesDownloaded == BytesToDownload, track staging/patching progress via BytesStaged / BytesToStage.
        let staging_acf = rl_acf.replace("\"BytesDownloaded\" \"0\"", "\"BytesDownloaded\" \"3992947056\"").replace("\"BytesStaged\" \"0\"", "\"BytesStaged\" \"15632571946\"");
        let st_upd = parse_steam_manifest_with_hints(&staging_acf, 0, None).unwrap();
        assert_eq!(st_upd.done, 15_632_571_946);
        assert_eq!(st_upd.total, Some(31_265_143_893));
    }

    #[test]
    fn steam_manifest_detects_active_download_and_ignores_installed() {
        let active = r#"
        "AppState"
        {
            "appid" "620"
            "name" "Portal 2"
            "StateFlags" "1026"
            "BytesToDownload" "1000000000"
            "BytesDownloaded" "400000000"
        }"#;
        let u = parse_steam_manifest(active).expect("active steam download");
        assert_eq!((u.id.as_str(), u.title.as_str(), u.source, u.done, u.total), ("steam:620", "Portal 2", Source::Steam, 400_000_000, Some(1_000_000_000)));

        let installed = r#"
        "AppState"
        {
            "appid" "620"
            "name" "Portal 2"
            "StateFlags" "4"
            "BytesToDownload" "1000000000"
            "BytesDownloaded" "1000000000"
        }"#;
        assert!(parse_steam_manifest(installed).is_none());
    }

    #[test]
    fn pipe_protocol_enforces_bounds_and_sanitizes() {
        let ok = parse_pipe_message(r#"{"id":"op1","title":"backup.7z\n\t","source":"BalamFiles","done":52428800,"total":104857600,"speed_bps":25000000}"#).unwrap();
        assert_eq!(ok.id, "pipe:op1");
        assert_eq!(ok.title, "backup.7z");
        assert_eq!(ok.source, Source::BalamFiles);
        assert_eq!(ok.total, Some(104_857_600));

        // Oversized payload is rejected before JSON parsing.
        let huge = format!(r#"{{"id":"x","title":"{}"}}"#, "a".repeat(MAX_PIPE_MESSAGE_BYTES));
        assert!(parse_pipe_message(&huge).is_none());
        assert!(parse_pipe_message(r#"{"id":""}"#).is_none());
        assert!(parse_pipe_message("not json").is_none());
    }

    #[test]
    fn cleans_temp_download_suffixes() {
        assert_eq!(clean_download_name("field-recording.zip.crdownload"), "field-recording.zip");
        assert_eq!(clean_download_name("ubuntu.iso.part"), "ubuntu.iso");
    }
}
