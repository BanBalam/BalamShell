# Security Policy

## Supported Versions & Release Policy

Balam Shell follows a **batched SemVer release** policy:

- Day-to-day development happens on the `dev` branch.
- Features, fixes, and hardening changes are grouped into audited **Semantic Versioning** (`vMAJOR.MINOR.PATCH`) batches before merging into `main` and publishing a GitHub Release.
- Release builds run secret scanning (`gitleaks`), dependency vulnerability checks (`rustsec/audit-check`), full unit/lint suites, and attach **GitHub Build Provenance Attestations** (`actions/attest-build-provenance`) to published binaries and bundles.
- Security fixes apply to the latest commit on `main` and the latest published release of `BanBalam/BalamShell`.

## Reporting a Vulnerability

If you discover a security issue (such as command injection, Zip Slip, privilege boundary bypass, Named Pipe ACL weakness, update integrity flaw, or credential exposure), please report it privately through **GitHub Security Advisories** on `BanBalam/BalamShell` instead of opening a public issue.

Include:
- Steps to reproduce and affected Windows 11 build
- Relevant binary or subsystem (`balam-shell`, `balam-launcher`, `balam-files`, `balam-setup`, tray host, updater, clipboard stash, WinHTTP, DPAPI storage, Named Pipe)
- Expected vs observed impact

## Security Boundaries

- **Standard user integrity (UIPI) & per-user install:** All four binaries (`balam-launcher.exe`, `balam-shell.exe`, `balam-files.exe`, `BalamShell-Setup-x64.exe`) run at standard user integrity and install into `%LOCALAPPDATA%\Programs\BalamShell\` without requesting UAC elevation by default. Due to Windows UIPI, Balam cannot control or terminate elevated (Administrator) processes.
- **No `Winlogon` shell tampering & no system file patching:** Balam Shell runs over native `explorer.exe` via a per-user `AtLogOn` Scheduled Task (`BalamShellAutostart`) and **never** replaces `HKLM` or `HKCU` `Winlogon\Shell`, never modifies files in `System32`, never alters `Progman`/`WorkerW`, and never injects DLLs into other processes.
- **OS & security service immutability:** Memory Guard and System Diet maintain a hardcoded protected process list and **never** terminate, throttle, or disable Windows Defender (`MsMpEng`), Windows Firewall, Windows Update, `csrss`, `lsass`, or `dwm`. All optional System Diet toggles snapshot prior values into `%LOCALAPPDATA%\BalamShell\backups\balam-backup.json` and revert cleanly via `balam-launcher --restore-default`, `scripts/restore-default.ps1`, or `BalamRescue.cmd`.
- **Transport security & verified multi-binary updates:** Network requests (`WinHTTP`) enforce HTTPS only (`WINHTTP_FLAG_SECURE`) with bounded timeouts and response limits. Auto-updates are disabled by default (`updates = false`), restrict downloads to `BanBalam/BalamShell` GitHub Releases, verify outer and inner `SHA256SUMS.txt` manifests before writing any binary, and preserve atomic swap with 20-second `--handover` crash rollback.
- **Safe archive handling (`crates/core/src/zip.rs`):** Both `balam-files.exe` and the bundle updater/installer use a pure-Rust ZIP reader that rejects absolute paths, drive prefixes, and `..` traversal (anti-Zip-Slip) and enforces strict uncompressed size caps (anti-zip-bomb).
- **Local IPC isolation (`\\.\pipe\balam-transfers`):** The local transfer progress Named Pipe enforces an explicit Windows DACL restricted to the current user's SID and caps message size to prevent cross-user spoofing or memory exhaustion.
- **Safe context menus (`balam-files.exe`):** Right-click menus read static Registry verbs without loading third-party COM shell extensions on the UI thread; legacy `IContextMenu` handlers are invoked strictly on explicit user request (*More options (Windows)*).
- **Local secret storage (DPAPI):** Optional local tokens (such as optional Discord RPC authorization) are encrypted at rest with Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`, current-user scope, `CRYPTPROTECT_UI_FORBIDDEN`) in dedicated files under `%LOCALAPPDATA%\BalamShell\secrets\`. Secrets are never stored in plaintext or inside `config.toml`.
- **Crash log privacy:** `crash.txt` (`balam-shell.exe`) automatically redacts `%USERPROFILE%`, `%USERNAME%`, and `%COMPUTERNAME%` to `<USER>` and `<HOST>`, and is never transmitted automatically.
- **Clipboard hygiene:** Clipboard history skips entries marked as secret by password managers and restricts clickable links to `http://` and `https://`.
- **Clean, hardened binaries (zero UPX/packers):** Release builds enable Control Flow Guard (`-C control-flow-guard`), strip debug info (`/DEBUG:NONE`, `strip = true`), remap local build paths (`--remap-path-prefix`), and never use UPX or executable packers.
