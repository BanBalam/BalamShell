# Security Policy

## Supported Versions & Release Policy

Balam Shell follows a **batched SemVer release** policy:

- Day-to-day development happens on the `dev` branch.
- Features, fixes, and hardening changes are grouped into audited **Semantic Versioning** (`vMAJOR.MINOR.PATCH`) batches before merging into `main` and publishing a GitHub Release.
- Security fixes apply to the latest commit on `main` and the latest published release of `BanBalam/BalamShell`.

## Reporting a Vulnerability

If you discover a security issue (such as command injection, privilege boundary bypass, update integrity flaw, or credential exposure), please report it privately through **GitHub Security Advisories** on `BanBalam/BalamShell` instead of opening a public issue.

Include:
- Steps to reproduce and affected Windows 11 build
- Relevant file paths or subsystem (tray proxy, updater, clipboard stash, WinHTTP, DPAPI storage, etc.)
- Expected vs observed impact

## Security Boundaries

- **Standard user integrity (UIPI):** Balam Shell runs at standard user integrity and never requests elevation. Due to Windows UIPI, it cannot control or terminate elevated (Administrator) processes.
- **Transport security:** Network requests (`WinHTTP`) enforce HTTPS only (`WINHTTP_FLAG_SECURE`) with bounded timeouts and response size limits.
- **Verified updates:** Auto-updates are disabled by default (`updates = false`), restrict downloads to `BanBalam/BalamShell` GitHub Releases over HTTPS, require exact SHA-256 verification before swapping binaries, and perform atomic swap with automatic crash rollback.
- **Local secret storage (DPAPI):** Optional local tokens or secrets (such as optional third-party integrations like Discord RPC) are encrypted at rest with Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`, current-user scope, `CRYPTPROTECT_UI_FORBIDDEN`) in dedicated files under `%LOCALAPPDATA%\BalamShell\secrets\`. Secrets are never stored in plaintext or inside `config.toml`.
- **Crash log privacy:** Panic logs written to `crash.txt` automatically redact `%USERPROFILE%`, `%USERNAME%`, and `%COMPUTERNAME%` to `<USER>` and `<HOST>`, and are never transmitted automatically.
- **Clipboard hygiene:** Clipboard history skips entries marked as secret by password managers and restricts clickable links to `http://` and `https://`.
- **Hardened binaries:** Release builds enable Control Flow Guard (`-C control-flow-guard`), strip debug info (`/DEBUG:NONE`, `strip = true`), and remap local build paths (`--remap-path-prefix`).
