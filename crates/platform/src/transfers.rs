//! Lightweight Named Pipe client (`\\.\pipe\balam-transfers`) so `balam-files.exe`
//! reports copy, move, and ZIP progress live to Balam Shell's Downloads Island.
use crate::downloads::PIPE_NAME;
use smooth_core::files_model::format_pipe_json;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{CreateFileW, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING};

/// Active connection to `\\.\pipe\balam-transfers` (no-op when Balam Shell is not running).
pub struct TransferReporter {
    id: String,
    title: String,
    handle: Option<HANDLE>,
    started: Instant,
    last_sent: Instant,
}

impl TransferReporter {
    pub fn start(id: impl Into<String>, title: impl Into<String>) -> Self {
        let handle = open_pipe();
        let now = Instant::now();
        Self { id: id.into(), title: title.into(), handle, started: now, last_sent: now - Duration::from_secs(1) }
    }

    /// Sends a throttled (~120 ms) progress update over the pipe.
    pub fn progress(&mut self, done: u64, total: u64) {
        if self.last_sent.elapsed() < Duration::from_millis(120) && done < total {
            return;
        }
        let secs = self.started.elapsed().as_secs_f64().max(0.05);
        let speed = done as f64 / secs;
        self.send_line(done, Some(total), Some(speed), false);
        self.last_sent = Instant::now();
    }

    /// Marks the transfer completed so the Downloads Island hides smoothly.
    pub fn finish(&mut self, total: u64) {
        self.send_line(total, Some(total), None, true);
    }

    fn send_line(&mut self, done: u64, total: Option<u64>, speed: Option<f64>, finished: bool) {
        let Some(h) = self.handle else { return };
        let Some(line) = format_pipe_json(&self.id, &self.title, done, total, speed, finished) else { return };
        let mut written = 0u32;
        let ok = unsafe { WriteFile(h, Some(line.as_bytes()), Some(&mut written), None).is_ok() };
        if !ok {
            unsafe {
                let _ = CloseHandle(h);
            }
            self.handle = None;
        }
    }
}

impl Drop for TransferReporter {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

fn open_pipe() -> Option<HANDLE> {
    let wname = HSTRING::from(PIPE_NAME);
    let h = unsafe { CreateFileW(&wname, GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok()?;
    (!h.is_invalid() && h != INVALID_HANDLE_VALUE).then_some(h)
}
