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
    /// Floor percentage `0..=99` while a transfer is active (completed transfers are removed).
    pub fn percent(&self) -> Option<u32> {
        self.fraction().map(|f| ((f * 100.0).floor() as u32).min(99))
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

/// Per-AppID runtime state parsed chronologically from Steam's `logs/content_log.txt`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteamLogApp {
    pub active: bool,
    pub downloading: bool,
    pub staging: bool,
    pub preallocating: bool,
    pub dl_done: u64,
    pub dl_total: u64,
    pub stage_done: u64,
    pub stage_total: u64,
}

/// Session state parsed from the tail of Steam's `logs/content_log.txt`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SteamLogState {
    pub apps: HashMap<String, SteamLogApp>,
    pub rate_bps: Option<f64>,
}

/// Raw fields extracted from a Steam `appmanifest_<appid>.acf` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamManifest {
    pub appid: String,
    pub name: String,
    pub state_flags: u32,
    pub dl_done: u64,
    pub dl_total: u64,
    pub stage_done: u64,
    pub stage_total: u64,
}

fn parse_ratio_pair(s: &str) -> Option<(u64, u64)> {
    let token = s.split([',', ' ', '\t', '\r', '\n']).next()?.trim();
    let (a, b) = token.split_once('/')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// Parses Steam's `logs/content_log.txt` tail chronologically to determine which AppIDs are
/// genuinely downloading/staging right now (vs paused, suspended, canceled, or finished)
/// along with exact start offsets and latest `Current download rate`.
pub fn parse_steam_content_log(tail: &str) -> SteamLogState {
    let mut st = SteamLogState::default();
    for line in tail.lines() {
        let body = line.find("] ").map_or(line, |i| &line[i + 2..]).trim();
        if body.starts_with("Client version:") {
            st.apps.clear();
            st.rate_bps = None;
            continue;
        }
        if let Some(rest) = body.split("Current download rate:").nth(1) {
            if let Some(mbps) = rest.split_whitespace().next().and_then(|n| n.parse::<f64>().ok()) {
                if mbps.is_finite() && mbps >= 0.0 {
                    st.rate_bps = Some(mbps * 125_000.0);
                }
            }
            continue;
        }
        let Some(after_app) = body.strip_prefix("AppID ") else { continue };
        let Some((appid, rest)) = after_app.split_once(' ') else { continue };
        if appid.is_empty() || !appid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let app = st.apps.entry(appid.to_string()).or_default();
        if let Some(flags) = rest.strip_prefix("App update changed :").or_else(|| rest.strip_prefix("Workshop update changed :")) {
            let flags = flags.trim();
            if flags.eq_ignore_ascii_case("None") || flags.contains("Stopping") {
                app.active = false;
                app.downloading = false;
                app.staging = false;
                app.preallocating = false;
            } else if flags.contains("Downloading")
                || flags.contains("Staging")
                || flags.contains("Committing")
                || flags.contains("Preallocating")
                || flags.contains("Validating")
                || flags.contains("Reconfiguring")
                || flags.contains("Running Update")
            {
                app.active = true;
                app.downloading = flags.contains("Downloading");
                app.staging = flags.contains("Staging") || flags.contains("Committing");
                app.preallocating = flags.contains("Preallocating") && !app.downloading && !app.staging;
            }
        } else if let Some(started) = rest.strip_prefix("update started :") {
            app.active = true;
            if let Some(dl_part) = started.split("download ").nth(1) {
                if let Some((done, total)) = parse_ratio_pair(dl_part) {
                    app.dl_done = done;
                    app.dl_total = total;
                }
            }
            if let Some(st_part) = started.split("stage ").nth(1) {
                if let Some((done, total)) = parse_ratio_pair(st_part) {
                    app.stage_done = done;
                    app.stage_total = total;
                }
            }
        } else if rest.starts_with("update canceled") || rest.starts_with("finished update") || rest.starts_with("scheduler finished") {
            app.active = false;
            app.downloading = false;
            app.staging = false;
            app.preallocating = false;
        } else if let Some(state_str) = rest.strip_prefix("state changed :") {
            if state_str.contains("(Suspended)") || state_str.contains("Update Paused") {
                app.active = false;
                app.downloading = false;
                app.staging = false;
                app.preallocating = false;
            }
        }
    }
    if !st.apps.values().any(|a| a.active) {
        st.rate_bps = None;
    }
    st
}

/// Parses raw fields from a Steam `appmanifest_<appid>.acf` file.
pub fn parse_steam_manifest_raw(text: &str) -> Option<SteamManifest> {
    let first = |k| crate::feeds::vdf(text, k).into_iter().next();
    let appid = first("appid")?.to_string();
    let name = first("name")?.to_string();
    let state_flags: u32 = first("StateFlags")?.parse().ok()?;
    let dl_total: u64 = first("BytesToDownload").and_then(|s| s.parse().ok()).unwrap_or(0);
    let dl_done: u64 = first("BytesDownloaded").and_then(|s| s.parse().ok()).unwrap_or(0);
    let stage_total: u64 = first("BytesToStage").and_then(|s| s.parse().ok()).unwrap_or(0);
    let stage_done: u64 = first("BytesStaged").and_then(|s| s.parse().ok()).unwrap_or(0);
    Some(SteamManifest { appid, name, state_flags, dl_done, dl_total, stage_done, stage_total })
}

/// Parses an active Steam download/update from `appmanifest_*.acf` using verified Steam `StateFlags`.
/// Returns `None` when the game is installed (`StateFlags == 4`), paused, or merely marked
/// `UpdateStarted` (`1024`) without an active update running.
pub fn parse_steam_manifest(text: &str) -> Option<TransferUpdate> {
    parse_steam_manifest_with_log(text, None, None)
}

/// Parses an active Steam download/update from `appmanifest_*.acf`, cross-referenced against
/// Steam's live `logs/content_log.txt` session state. Never uses preallocated directory sizes
/// (which falsely jump to 100% as soon as Steam preallocates files on disk).
pub fn parse_steam_manifest_with_log(text: &str, log_app: Option<&SteamLogApp>, log_speed_bps: Option<f64>) -> Option<TransferUpdate> {
    let m = parse_steam_manifest_raw(text)?;
    // Real Steam StateFlags bits:
    // 256 (0x100) UpdateRunning, 512 (0x200) UpdatePaused, 1024 (0x400) UpdateStarted (stays set when paused/closed!),
    // 131072 Validating, 524288 Preallocating, 1048576 Downloading, 2097152 Staging, 4194304 Committing, 8388608 UpdateStopping.
    const ACTIVE_MASK: u32 = 256 | 131_072 | 524_288 | 1_048_576 | 2_097_152 | 4_194_304;
    const INACTIVE_MASK: u32 = 512 | 8_388_608;

    let active = match log_app {
        Some(la) => la.active,
        None => (m.state_flags & ACTIVE_MASK) != 0 && (m.state_flags & INACTIVE_MASK) == 0,
    };
    if !active {
        return None;
    }

    let dl_total = if m.dl_total > 0 { m.dl_total } else { log_app.map_or(0, |l| l.dl_total) };
    let log_dl_done = log_app.filter(|l| l.dl_total == dl_total && dl_total > 0).map_or(0, |l| l.dl_done);
    let dl_done = m.dl_done.max(log_dl_done);

    let stage_total = if m.stage_total > 0 { m.stage_total } else { log_app.map_or(0, |l| l.stage_total) };
    let log_stage_done = log_app.filter(|l| l.stage_total == stage_total && stage_total > 0).map_or(0, |l| l.stage_done);
    let stage_done = m.stage_done.max(log_stage_done);

    let (done, total) = if dl_total > 0 && dl_done < dl_total {
        (dl_done, dl_total)
    } else if stage_total > 0 && stage_done < stage_total {
        (stage_done, stage_total)
    } else {
        return None;
    };
    if total == 0 || done >= total {
        return None;
    }
    Some(TransferUpdate {
        id: format!("steam:{}", m.appid),
        title: m.name,
        source: Source::Steam,
        done,
        total: Some(total),
        speed_bps: log_speed_bps.filter(|s| s.is_finite() && *s >= 0.0),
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
    fn steam_content_log_tracks_active_vs_paused_and_real_bytes() {
        let sifu_acf = r#"
        "AppState"
        {
            "appid" "2138710"
            "name" "Sifu"
            "StateFlags" "1026"
            "StagingSize" "32498498344"
            "BytesToDownload" "22697896976"
            "BytesDownloaded" "341135424"
            "BytesToStage" "32504249208"
            "BytesStaged" "1034617659"
        }
        "#;
        // Bare StateFlags 1026 (UpdateRequired | UpdateStarted) without active content_log is NOT active.
        assert!(parse_steam_manifest(sifu_acf).is_none());

        // Active download in content_log reports exact real bytes (1%), never fake 100%.
        let active_log = "\
[2026-12-29 13:40:32] Client version: 1797911173\n\
[2026-12-29 13:40:33] AppID 2138710 update started : download 247807344/22697896976, store 0/0, reuse 0/0, delta 0/0, stage 818081809/32504249208\n\
[2026-12-29 13:40:33] AppID 2138710 App update changed : Running Update,Downloading,Staging,\n\
[2026-12-29 13:40:36] Current download rate: 46.385 Mbps\n";
        let st = parse_steam_content_log(active_log);
        let app = st.apps.get("2138710").expect("app in log");
        assert!(app.active && app.downloading);
        assert!((st.rate_bps.unwrap() - 46.385 * 125_000.0).abs() < 1.0);
        let upd = parse_steam_manifest_with_log(sifu_acf, Some(app), st.rate_bps).unwrap();
        assert_eq!(upd.title, "Sifu");
        assert_eq!(upd.done, 341_135_424);
        assert_eq!(upd.total, Some(22_697_896_976));

        // Once canceled/suspended in content_log, immediately returns None even though .acf stays 1026.
        let paused_log = format!("{active_log}[2026-12-29 13:40:38] AppID 2138710 update canceled : Disabled (Suspended)\n[2026-12-29 13:40:38] AppID 2138710 App update changed : None\n");
        let st_paused = parse_steam_content_log(&paused_log);
        assert!(!st_paused.apps.get("2138710").unwrap().active);
        assert!(parse_steam_manifest_with_log(sifu_acf, st_paused.apps.get("2138710"), st_paused.rate_bps).is_none());

        // Once BytesDownloaded == BytesToDownload, track staging/patching progress via BytesStaged / BytesToStage.
        let staging_acf = sifu_acf.replace("\"BytesDownloaded\" \"341135424\"", "\"BytesDownloaded\" \"22697896976\"").replace("\"BytesStaged\" \"1034617659\"", "\"BytesStaged\" \"16252124604\"");
        let st_upd = parse_steam_manifest_with_log(&staging_acf, Some(app), None).unwrap();
        assert_eq!(st_upd.done, 16_252_124_604);
        assert_eq!(st_upd.total, Some(32_504_249_208));
    }

    #[test]
    fn steam_manifest_detects_active_download_and_ignores_installed() {
        // StateFlags 1048834 = UpdateRunning (256) | Downloading (1048576) | UpdateRequired (2).
        let active = r#"
        "AppState"
        {
            "appid" "620"
            "name" "Portal 2"
            "StateFlags" "1048834"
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

        // Active transfer never displays 100% until finished.
        let t = Transfer { id: "steam:620".into(), title: "Portal 2".into(), source: Source::Steam, done: 999_999_999, total: Some(1_000_000_000), speed_bps: 100.0, progress: None, updated_ms: 0 };
        assert_eq!(t.percent(), Some(99));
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
