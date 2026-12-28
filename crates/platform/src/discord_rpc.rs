//! Optional local Discord RPC client (`\\.\pipe\discord-ipc-0..9`).
//!
//! Uses Discord's official local IPC framing to synchronize voice mute, deafen, and hang-up
//! (`SET_VOICE_SETTINGS`, `SELECT_VOICE_CHANNEL`). Tokens are persisted exclusively through
//! Windows DPAPI (`crate::secrets`), never in `config.toml` or plaintext. When disconnected
//! or when Discord is not running, the worker sleeps on its channel (`0%` idle CPU) and the
//! Call island continues to work natively via WASAPI.
use crate::Post;
use smooth_core::activity::discord::{self, RpcReply, StoredAuth};
use std::io::{Read, Write};
use std::sync::mpsc::{channel, Sender};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT};

/// Hard upper bound on any incoming Discord IPC JSON payload (64 KiB).
pub const MAX_IPC_PAYLOAD: usize = 64 * 1024;
const SECRET_KEY: &str = "discord_rpc";
/// Public OAuth2 client identifier for local Discord IPC handshake (non-secret).
const DEFAULT_CLIENT_ID: &str = "1368420912047652904";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Whether a DPAPI-protected token is stored on this device.
    pub saved: bool,
    /// Active IPC pipe connection with Discord desktop client.
    pub connected: bool,
    /// Authenticated for `rpc.voice.read` / `rpc.voice.write`.
    pub authorized: bool,
    pub mute: Option<bool>,
    pub deaf: Option<bool>,
    pub in_voice: bool,
    /// Short human-readable diagnostic on connection error (never contains tokens).
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Cmd {
    /// Connect to local Discord IPC and authenticate (initiating 1-click consent if needed).
    Connect,
    /// Disconnect and delete any locally stored DPAPI token.
    Disconnect,
    /// Sync Discord voice mute/deafen state when connected and authorized.
    SetVoiceSettings { mute: Option<bool>, deaf: Option<bool> },
    /// Leave the active Discord voice channel (`SELECT_VOICE_CHANNEL` with `channel_id: null`).
    HangUp,
    /// Lazily connect using an already-saved DPAPI token when a Discord call starts.
    EnsureConnected,
}

/// Encodes an 8-byte little-endian Discord IPC header `(opcode, len)` + UTF-8 JSON body.
pub fn encode_frame(opcode: u32, payload: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = payload.as_bytes();
    if bytes.len() > MAX_IPC_PAYLOAD {
        return Err("IPC payload exceeds maximum size");
    }
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    Ok(out)
}

/// Decodes a bounded Discord IPC frame from any `Read` source.
pub fn decode_frame<R: Read>(reader: &mut R) -> Result<(u32, String), &'static str> {
    let mut hdr = [0u8; 8];
    reader.read_exact(&mut hdr).map_err(|_| "IPC header read failed")?;
    let opcode = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    if len > MAX_IPC_PAYLOAD {
        return Err("IPC frame exceeds maximum allowed size");
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).map_err(|_| "IPC body read failed")?;
    let text = String::from_utf8(body).map_err(|_| "IPC payload is not valid UTF-8")?;
    Ok((opcode, text))
}

fn load_auth() -> Option<StoredAuth> {
    let bytes = crate::secrets::load(SECRET_KEY).ok()??;
    discord::decode_auth(&bytes)
}

fn save_auth(auth: &StoredAuth) -> bool {
    discord::encode_auth(auth).is_some_and(|b| crate::secrets::save(SECRET_KEY, &b).is_ok())
}

fn clear_auth() {
    let _ = crate::secrets::remove(SECRET_KEY);
}

struct Pipe(HANDLE);
impl Pipe {
    fn open() -> Option<Self> {
        // Restrict impersonation level so the remote pipe server cannot impersonate this process.
        let flags = FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0);
        for slot in 0..=9 {
            let path = HSTRING::from(format!(r"\\.\pipe\discord-ipc-{slot}"));
            let h = unsafe { CreateFileW(&path, (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) };
            if let Ok(handle) = h {
                if handle != INVALID_HANDLE_VALUE && !handle.0.is_null() {
                    return Some(Self(handle));
                }
            }
        }
        None
    }

    fn send(&mut self, opcode: u32, payload: &str) -> Result<(), &'static str> {
        let frame = encode_frame(opcode, payload)?;
        self.write_all(&frame).map_err(|_| "IPC write failed")
    }

    fn recv(&mut self) -> Result<(u32, RpcReply), &'static str> {
        let (op, text) = decode_frame(self)?;
        let reply = discord::parse_reply(&text).ok_or("IPC JSON parse failed")?;
        Ok((op, reply))
    }
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut read = 0u32;
        let ok = unsafe { ReadFile(self.0, Some(buf), Some(&mut read), None) };
        match ok {
            Ok(()) if read > 0 => Ok(read as usize),
            Ok(()) => Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "pipe closed")),
            Err(e) => Err(std::io::Error::other(e.to_string())),
        }
    }
}

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut written = 0u32;
        let ok = unsafe { WriteFile(self.0, Some(buf), Some(&mut written), None) };
        match ok {
            Ok(()) => Ok(written as usize),
            Err(e) => Err(std::io::Error::other(e.to_string())),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Session {
    pipe: Pipe,
    nonce: u64,
}

impl Session {
    fn next_nonce(&mut self) -> u64 {
        self.nonce += 1;
        self.nonce
    }

    fn rpc(&mut self, payload: &str) -> Result<RpcReply, &'static str> {
        self.pipe.send(OP_FRAME, payload)?;
        let (op, reply) = self.pipe.recv()?;
        if op == OP_CLOSE {
            return Err("Discord closed IPC connection");
        }
        Ok(reply)
    }

    fn connect(interactive: bool, saved: Option<StoredAuth>) -> Result<(Self, Status), &'static str> {
        let client_id = saved.as_ref().map_or_else(|| DEFAULT_CLIENT_ID.to_string(), |s| s.client_id.clone());
        let mut pipe = Pipe::open().ok_or("Discord is not running")?;
        pipe.send(OP_HANDSHAKE, &discord::handshake(&client_id))?;
        let (op, ready) = pipe.recv()?;
        if op == OP_CLOSE || ready.is_error {
            return Err("Discord handshake rejected");
        }
        let mut sess = Self { pipe, nonce: 0 };
        let mut status = Status { saved: saved.is_some(), connected: true, ..Default::default() };

        // 1. Try existing DPAPI-protected token first.
        if let Some(auth) = saved {
            let n = sess.next_nonce();
            if sess.rpc(&discord::authenticate(n, &auth.access_token)).is_ok_and(|r| !r.is_error) {
                status.authorized = true;
                status.saved = true;
                sess.sync_voice(&mut status);
                return Ok((sess, status));
            }
        }

        // 2. Interactive 1-click consent prompt inside Discord desktop client.
        if interactive {
            let n = sess.next_nonce();
            let resp = sess.rpc(&discord::authorize(n, &client_id))?;
            if resp.is_error {
                return Err("Discord authorization cancelled");
            }
            if let Some(token) = resp.access_token.as_deref().or(resp.code.as_deref()) {
                let auth = StoredAuth { client_id, access_token: token.to_string() };
                status.saved = save_auth(&auth);
                if resp.access_token.is_some() {
                    let n2 = sess.next_nonce();
                    if sess.rpc(&discord::authenticate(n2, &auth.access_token)).is_ok_and(|r| !r.is_error) {
                        status.authorized = true;
                        sess.sync_voice(&mut status);
                    }
                }
            }
        }

        Ok((sess, status))
    }

    fn sync_voice(&mut self, status: &mut Status) {
        let n = self.next_nonce();
        if let Ok(resp) = self.rpc(&discord::get_voice_settings(n)) {
            status.mute = resp.mute;
            status.deaf = resp.deaf;
        }
        let n2 = self.next_nonce();
        if let Ok(resp) = self.rpc(&discord::get_selected_voice_channel(n2)) {
            status.in_voice = resp.data_present;
        }
    }
}

/// Starts the on-demand Discord RPC worker (`0%` CPU while disconnected or idle).
pub fn start(post: Post<Status>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    crate::util::thread("discord-rpc", move || {
        let mut session: Option<Session> = None;
        let mut status = Status { saved: load_auth().is_some(), ..Default::default() };
        post(status.clone());

        while let Ok(cmd) = rx.recv() {
            match cmd {
                Cmd::Connect => {
                    session = None;
                    let saved = load_auth();
                    match Session::connect(true, saved) {
                        Ok((s, st)) => {
                            session = Some(s);
                            status = st;
                        }
                        Err(err) => {
                            status = Status { saved: load_auth().is_some(), error: Some(err.to_string()), ..Default::default() };
                        }
                    }
                    post(status.clone());
                }
                Cmd::EnsureConnected => {
                    if session.is_none() {
                        if let Some(saved) = load_auth() {
                            if let Ok((s, st)) = Session::connect(false, Some(saved)) {
                                session = Some(s);
                                status = st;
                                post(status.clone());
                            }
                        }
                    }
                }
                Cmd::Disconnect => {
                    session = None;
                    clear_auth();
                    status = Status::default();
                    post(status.clone());
                }
                Cmd::SetVoiceSettings { mute, deaf } => {
                    if let Some(s) = session.as_mut() {
                        if status.authorized {
                            let n = s.next_nonce();
                            let req = discord::set_voice_settings(n, mute, deaf);
                            match s.rpc(&req) {
                                Ok(resp) => {
                                    status.mute = resp.mute.or(mute);
                                    status.deaf = resp.deaf.or(deaf);
                                    post(status.clone());
                                }
                                Err(_) => {
                                    session = None;
                                    status.connected = false;
                                    status.authorized = false;
                                    post(status.clone());
                                }
                            }
                        }
                    }
                }
                Cmd::HangUp => {
                    if let Some(s) = session.as_mut() {
                        if status.authorized {
                            let n = s.next_nonce();
                            let req = discord::hang_up(n);
                            if s.rpc(&req).is_ok() {
                                status.in_voice = false;
                                post(status.clone());
                            } else {
                                session = None;
                                status.connected = false;
                                status.authorized = false;
                                post(status.clone());
                            }
                        }
                    }
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn ipc_frame_encode_decode_round_trip() {
        let payload = discord::handshake("123");
        let bytes = encode_frame(OP_HANDSHAKE, &payload).expect("encode should succeed");
        assert_eq!(&bytes[0..4], &0u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &(payload.len() as u32).to_le_bytes());
        let mut cursor = Cursor::new(bytes);
        let (op, decoded) = decode_frame(&mut cursor).expect("decode should succeed");
        assert_eq!(op, OP_HANDSHAKE);
        assert_eq!(decoded, payload);
    }

    #[test]
    fn ipc_frame_rejects_oversized_payload() {
        let huge = "a".repeat(MAX_IPC_PAYLOAD + 1);
        assert!(encode_frame(OP_FRAME, &huge).is_err());

        let mut bad_hdr = Vec::new();
        bad_hdr.extend_from_slice(&OP_FRAME.to_le_bytes());
        bad_hdr.extend_from_slice(&((MAX_IPC_PAYLOAD + 16) as u32).to_le_bytes());
        let mut cursor = Cursor::new(bad_hdr);
        assert!(decode_frame(&mut cursor).is_err());
    }

    #[test]
    fn voice_command_payloads_match_discord_rpc_schema() {
        let v = discord::set_voice_settings(7, Some(true), Some(false));
        assert!(v.contains("\"SET_VOICE_SETTINGS\""));
        assert!(v.contains("\"mute\":true"));
        assert!(v.contains("\"deaf\":false"));
        assert!(v.contains("\"balam-7\""));

        let h = discord::hang_up(8);
        assert!(h.contains("\"SELECT_VOICE_CHANNEL\""));
        assert!(h.contains("\"channel_id\":null"));
        assert!(h.contains("\"balam-8\""));

        let reply = discord::parse_reply(r#"{"evt":null,"data":{"mute":true,"deaf":false}}"#).unwrap();
        assert!(!reply.is_error);
        assert_eq!(reply.mute, Some(true));
        assert_eq!(reply.deaf, Some(false));
        assert!(reply.data_present);
    }

    #[test]
    fn dpapi_token_persists_without_plaintext() {
        let auth = StoredAuth { client_id: "12345".into(), access_token: "synthetic-discord-rpc-token-fixture".into() };
        let bytes = discord::encode_auth(&auth).unwrap();
        let sealed = crate::secrets::protect(&bytes).expect("DPAPI protect should work");
        assert!(!sealed.windows(auth.access_token.len()).any(|w| w == auth.access_token.as_bytes()));
        let opened = crate::secrets::unprotect(&sealed).expect("DPAPI unprotect should work");
        let parsed = discord::decode_auth(&opened).unwrap();
        assert_eq!(parsed, auth);
    }
}
