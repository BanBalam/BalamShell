//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where releases come from.
pub const REPO: &str = "BanBalam/BalamShell";
/// Preferred multi-binary release bundle containing shell + boot + files + rescue + SHA256SUMS.txt.
pub const BUNDLE_FILE: &str = "balam-shell-bundle-x64.zip";
/// Legacy single-binary fallback asset name.
const FILE: &str = "balam-shell.exe";
/// Nothing this program has a reason to be bigger than.
pub const LARGEST: u64 = 96 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// `0.2.0`, also with a `v` in front. A beta has more after that and is not for everybody, so it is none.
    pub fn parse(s: &str) -> Option<Version> {
        let mut n = s.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub notes: Vec<Note>,
    /// Where the program can be fetched, and the same for somebody who has signed in.
    pub url: String,
    pub api: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    pub page: String,
    /// True when `url` points to `balam-shell-bundle-x64.zip`; false for legacy `balam-shell.exe`.
    pub is_bundle: bool,
    /// True when fetched from the rolling `staging` pre-release channel.
    pub is_staging: bool,
}

/// Verified binaries extracted in-memory from a `balam-shell-bundle-x64.zip` archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedBundle {
    pub shell_exe: Vec<u8>,
    pub launcher_exe: Option<Vec<u8>>,
    pub files_exe: Option<Vec<u8>>,
    pub rescue_cmd: Option<Vec<u8>>,
}

/// Extracts a `balam-shell-bundle-x64.zip` in memory and verifies every file's SHA-256 against
/// its embedded `SHA256SUMS.txt` manifest (enforcing anti-Zip-Slip and rejecting tampered files).
pub fn verify_bundle_zip(zip_bytes: &[u8]) -> Result<VerifiedBundle, String> {
    let entries = crate::zip::read_zip_bytes(zip_bytes)?;
    let mut map: std::collections::BTreeMap<String, Vec<u8>> = std::collections::BTreeMap::new();
    for (name, bytes) in entries {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(&name).to_ascii_lowercase();
        if base.is_empty() || base != name.to_ascii_lowercase() {
            return Err(format!("unexpected nested path in release bundle: {name}"));
        }
        map.insert(base, bytes);
    }
    let manifest_bytes = map.get("sha256sums.txt").ok_or("bundle missing SHA256SUMS.txt")?;
    let manifest_text = std::str::from_utf8(manifest_bytes).map_err(|_| "invalid UTF-8 in SHA256SUMS.txt")?;
    let sums = crate::sha256::parse_sha256sums(manifest_text)?;

    for (file, expected_hash) in &sums {
        let payload = map.get(file).ok_or_else(|| format!("bundle missing manifest file: {file}"))?;
        let actual = crate::sha256::sha256_hex(payload);
        if !crate::sha256::eq_hex(&actual, expected_hash) {
            return Err(format!("SHA-256 mismatch for {file}"));
        }
    }
    let shell_exe = map.remove("balam-shell.exe").ok_or("bundle missing balam-shell.exe")?;
    if !sums.contains_key("balam-shell.exe") {
        return Err("balam-shell.exe missing from SHA256SUMS.txt".into());
    }
    Ok(VerifiedBundle { shell_exe, launcher_exe: map.remove("balam-launcher.exe"), files_exe: map.remove("balam-files.exe"), rescue_cmd: map.remove("balamrescue.cmd") })
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str) -> Option<Release> {
    read_channel(json, false)
}

/// Parses a GitHub release response for either the Stable channel (`prerelease == false`, SemVer tag)
/// or the rolling Staging channel (`tag_name == "staging"`, `prerelease == true`).
pub fn read_channel(json: &str, staging: bool) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if v.get("draft").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let prerelease = v.get("prerelease").and_then(Value::as_bool).unwrap_or(false);
    if !staging && prerelease {
        return None;
    }
    let tag = text(&v, "tag_name");
    let version = if staging && tag.eq_ignore_ascii_case("staging") { Version::own() } else { Version::parse(&tag)? };
    let assets = v.get("assets")?.as_array()?;
    let (file, is_bundle) = match assets.iter().find(|a| text(a, "name") == BUNDLE_FILE) {
        Some(a) => (a, true),
        None => (assets.iter().find(|a| text(a, "name") == FILE)?, false),
    };
    let digest = text(file, "digest").to_lowercase();
    let r = Release {
        version,
        notes: notes(&text(&v, "body")),
        url: text(file, "browser_download_url"),
        api: text(file, "url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
        page: text(&v, "html_url"),
        is_bundle,
        is_staging: staging && tag.eq_ignore_ascii_case("staging"),
    };
    let ours = r.url.starts_with(&format!("https://github.com/{REPO}/releases/download/"))
        && r.api.starts_with(&format!("https://api.github.com/repos/{REPO}/releases/assets/"))
        && r.page.starts_with(&format!("https://github.com/{REPO}/releases/"));
    let whole = r.sum.len() == 64 && r.sum.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=LARGEST).contains(&r.size);
    (ours && whole).then_some(r)
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some((b, c)) = rest[a..].find("](").and_then(|b| Some((a + b, a + b + rest[a + b..].find(')')?))) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").trim().chars().take(400).collect()
}

/// Kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: String,
    /// The newest one the user was told about.
    pub told: String,
    /// One that did not start and was taken back.
    pub failed: String,
    /// Last installed rolling staging bundle SHA-256 so repeated checks do not re-offer the same build.
    pub staging_sum: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => Some(News::Failed(f)),
            _ => was.filter(|w| *w < own).map(|_| News::Updated),
        }
    }
    /// Whether this version is still news. It is only once.
    pub fn tell(&mut self, v: Version) -> bool {
        let new = Version::parse(&self.told).is_none_or(|t| t < v);
        if new {
            self.told = v.to_string();
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false, "html_url": "https://github.com/BanBalam/BalamShell/releases/tag/v0.3.0",
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": "balam-shell.exe", "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/BanBalam/BalamShell/releases/assets/1",
                "browser_download_url": "https://github.com/BanBalam/BalamShell/releases/download/v0.3.0/balam-shell.exe",
            }],
        });
        change(&mut v);
        read(&v.to_string())
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size), (Version(0, 3, 0), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = "balam-arm64.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/example/balam-shell-fork/releases/download/v0.3.0/balam-shell.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "http://github.com/BanBalam/BalamShell/releases/download/v0.3.0/balam-shell.exe".into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#), None);
    }
    #[test]
    fn told_once() {
        let mut m = Memory::default();
        assert!(m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 2, 9)) && m.tell(Version(0, 3, 1)));
    }
    #[test]
    fn prefers_multi_binary_bundle_and_verifies_sha256_manifest() {
        let r = answer(|v| {
            v["assets"].as_array_mut().unwrap().push(serde_json::json!({
                "name": "balam-shell-bundle-x64.zip",
                "size": 7_500_000,
                "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/BanBalam/BalamShell/releases/assets/2",
                "browser_download_url": "https://github.com/BanBalam/BalamShell/releases/download/v0.3.0/balam-shell-bundle-x64.zip",
            }));
        })
        .unwrap();
        assert!(r.is_bundle);
        assert!(r.url.ends_with("balam-shell-bundle-x64.zip"));

        // Build a real bundle ZIP in temp and verify both valid and tampered verification.
        let dir = std::env::temp_dir().join(format!("balam_bundle_verify_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let shell_p = dir.join("balam-shell.exe");
        let launcher_p = dir.join("balam-launcher.exe");
        let files_p = dir.join("balam-files.exe");
        let rescue_p = dir.join("BalamRescue.cmd");
        let sums_p = dir.join("SHA256SUMS.txt");
        std::fs::write(&shell_p, b"MZ-shell").unwrap();
        std::fs::write(&launcher_p, b"MZ-launcher").unwrap();
        std::fs::write(&files_p, b"MZ-files").unwrap();
        std::fs::write(&rescue_p, b"@echo off\r\n").unwrap();
        let manifest = format!(
            "{}  balam-shell.exe\n{}  balam-launcher.exe\n{}  balam-files.exe\n{}  BalamRescue.cmd\n",
            crate::sha256::sha256_hex(b"MZ-shell"),
            crate::sha256::sha256_hex(b"MZ-launcher"),
            crate::sha256::sha256_hex(b"MZ-files"),
            crate::sha256::sha256_hex(b"@echo off\r\n")
        );
        std::fs::write(&sums_p, &manifest).unwrap();
        let zip_p = dir.join("bundle.zip");
        crate::zip::compress_paths(&[shell_p, launcher_p, files_p, rescue_p, sums_p.clone()], &zip_p, |_, _| {}).unwrap();
        let zip_bytes = std::fs::read(&zip_p).unwrap();
        let verified = verify_bundle_zip(&zip_bytes).unwrap();
        assert_eq!(verified.shell_exe, b"MZ-shell");
        assert_eq!(verified.launcher_exe.as_deref(), Some(&b"MZ-launcher"[..]));
        assert_eq!(verified.files_exe.as_deref(), Some(&b"MZ-files"[..]));
        assert_eq!(verified.rescue_cmd.as_deref(), Some(&b"@echo off\r\n"[..]));

        // Tamper manifest hash -> must fail cleanly.
        let bad_manifest = manifest.replacen(&crate::sha256::sha256_hex(b"MZ-files"), &"0".repeat(64), 1);
        std::fs::write(&sums_p, bad_manifest).unwrap();
        let bad_zip = dir.join("bad.zip");
        crate::zip::compress_paths(&[dir.join("balam-shell.exe"), dir.join("balam-files.exe"), sums_p], &bad_zip, |_, _| {}).unwrap();
        assert!(verify_bundle_zip(&std::fs::read(&bad_zip).unwrap()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // Back to an old one by hand.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(Version(0, 2, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.begin(Version(0, 2, 0)), None);
    }
    #[test]
    fn staging_channel_reads_rolling_prerelease() {
        let v = serde_json::json!({
            "tag_name": "staging", "draft": false, "prerelease": true,
            "html_url": "https://github.com/BanBalam/BalamShell/releases/tag/staging",
            "body": "## Staging\n- Test fix",
            "assets": [{
                "name": "balam-shell-bundle-x64.zip", "size": 3_400_000,
                "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/BanBalam/BalamShell/releases/assets/9",
                "browser_download_url": "https://github.com/BanBalam/BalamShell/releases/download/staging/balam-shell-bundle-x64.zip",
            }],
        });
        assert_eq!(read(&v.to_string()), None);
        let r = read_channel(&v.to_string(), true).unwrap();
        assert!(r.is_staging && r.is_bundle);
        assert_eq!(r.version, Version::own());
    }
}
