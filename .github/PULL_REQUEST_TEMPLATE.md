## Summary

- What changed and why:
- Related issue(s):

## Scope & Target Branch

- [ ] Targets `dev` (or a batched SemVer release PR from `dev` to `main`)
- [ ] Keeps dependencies minimal (no unnecessary crates; `windows` remains pinned)

## Security & OpSec Checklist

- [ ] No credentials, API keys, `.env`, local `config.toml`, crash dumps, or personal paths committed
- [ ] Any optional local secret uses DPAPI (`crates/platform/src/secrets.rs`), never plaintext or `config.toml`
- [ ] Any external URLs / release endpoints remain HTTPS-only and properly validated

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test --workspace --locked`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
