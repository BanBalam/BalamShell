//! Local secret encryption backed by Windows DPAPI (current-user scope, no UI prompts).
//!
//! Used to persist optional local credentials (such as a future Discord RPC token) outside
//! `config.toml` without ever writing plaintext to disk.
use std::path::{Path, PathBuf};
use windows::core::{Error, Result, PCWSTR};
use windows::Win32::Foundation::{LocalFree, E_INVALIDARG, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

struct BlobGuard {
    blob: CRYPT_INTEGER_BLOB,
    zero: bool,
}

impl Drop for BlobGuard {
    fn drop(&mut self) {
        if !self.blob.pbData.is_null() {
            unsafe {
                if self.zero {
                    for i in 0..self.blob.cbData as usize {
                        std::ptr::write_volatile(self.blob.pbData.add(i), 0);
                    }
                }
                let _ = LocalFree(Some(HLOCAL(self.blob.pbData.cast())));
            }
        }
    }
}

/// Encrypts `plaintext` for the current Windows user account (`CRYPTPROTECT_UI_FORBIDDEN`).
pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(plaintext.len()).map_err(|_| Error::from(E_INVALIDARG))?, pbData: plaintext.as_ptr().cast_mut() };
    let mut guard = BlobGuard { blob: CRYPT_INTEGER_BLOB::default(), zero: false };
    unsafe {
        CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut guard.blob)?;
        if guard.blob.cbData == 0 || guard.blob.pbData.is_null() {
            return Ok(Vec::new());
        }
        Ok(std::slice::from_raw_parts(guard.blob.pbData, guard.blob.cbData as usize).to_vec())
    }
}

/// Decrypts a DPAPI blob produced by [`protect`] under the same Windows user account.
pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(ciphertext.len()).map_err(|_| Error::from(E_INVALIDARG))?, pbData: ciphertext.as_ptr().cast_mut() };
    let mut guard = BlobGuard { blob: CRYPT_INTEGER_BLOB::default(), zero: true };
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut guard.blob)?;
        if guard.blob.cbData == 0 || guard.blob.pbData.is_null() {
            return Ok(Vec::new());
        }
        Ok(std::slice::from_raw_parts(guard.blob.pbData, guard.blob.cbData as usize).to_vec())
    }
}

fn secret_path(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.len() > 64 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return Err(Error::from(E_INVALIDARG));
    }
    Ok(crate::util::data_dir().join("secrets").join(format!("{name}.dpapi")))
}

fn save_to(path: &Path, plaintext: &[u8]) -> Result<()> {
    let encrypted = protect(plaintext)?;
    smooth_core::store::write_atomic(path, &encrypted).map_err(Error::from)
}

fn load_from(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => unprotect(&bytes).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::from(e)),
    }
}

fn remove_at(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::from(e)),
    }
}

/// Encrypts and atomically saves a named secret under `%LOCALAPPDATA%\BalamShell\secrets\`.
pub fn save(name: &str, plaintext: &[u8]) -> Result<()> {
    save_to(&secret_path(name)?, plaintext)
}

/// Loads and decrypts a named secret, returning `Ok(None)` if it does not exist.
pub fn load(name: &str) -> Result<Option<Vec<u8>>> {
    load_from(&secret_path(name)?)
}

/// Deletes a named secret if present.
pub fn remove(name: &str) -> Result<()> {
    remove_at(&secret_path(name)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip() {
        let secret = b"dummy-local-token-for-unit-test";
        let sealed = protect(secret).expect("CryptProtectData should succeed");
        assert!(!sealed.is_empty());
        assert_ne!(sealed.as_slice(), secret);
        assert!(!sealed.windows(secret.len()).any(|w| w == secret));
        assert_eq!(unprotect(&sealed).expect("CryptUnprotectData should succeed"), secret);
        assert_eq!(unprotect(&protect(b"").unwrap()).unwrap(), b"");
        assert!(unprotect(b"not-a-valid-dpapi-blob").is_err());
    }

    #[test]
    fn secret_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("balam-secrets-test-{}", std::process::id()));
        let path = dir.join("discord_rpc.dpapi");
        let secret = b"optional-rpc-credential-fixture";
        save_to(&path, secret).expect("save_to should succeed");
        let on_disk = std::fs::read(&path).expect("encrypted file should exist");
        assert!(!on_disk.windows(secret.len()).any(|w| w == secret));
        assert_eq!(load_from(&path).expect("load_from should succeed"), Some(secret.to_vec()));
        remove_at(&path).expect("remove_at should succeed");
        assert_eq!(load_from(&path).expect("missing secret should return None"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_invalid_secret_names() {
        for bad in ["", "../escape", "sub/name", r"sub\name", "a.b", "with space"] {
            assert!(secret_path(bad).is_err(), "{bad}");
        }
        assert!(secret_path("discord_rpc-v1").is_ok());
    }
}
