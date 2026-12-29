//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod agents;
pub mod apps;
pub mod audio;
pub mod backup;
pub mod clipboard;
pub mod desktop_fs;
pub mod diet;
pub mod discord_rpc;
pub mod downloads;
pub mod files;
pub mod image;
pub mod indexer;
pub mod keys;
pub mod media;
pub mod memguard;
pub mod net;
pub mod notify;
pub mod power;
pub mod privacy;
pub mod secrets;
pub mod shell_new;
pub mod sqlite;
pub mod stats;
pub mod taskbar;
pub mod transfers;
pub mod tray;
pub mod util;
pub mod wallpaper;
pub mod web;
pub mod wins;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
