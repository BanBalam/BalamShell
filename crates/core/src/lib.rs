//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod activity;
pub mod agents;
pub mod boot;
pub mod bubble;
pub mod calc;
pub mod codes;
pub mod config;
pub mod date;
pub mod desktop;
pub mod edit;
pub mod emoji;
pub mod feeds;
pub mod file_index;
pub mod files_model;
pub mod i18n;
pub mod ics;
pub mod layout;
pub mod looks;
pub mod memguard;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod sha256;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;
pub mod zip;

pub use smooth_shapes::{color, geom, rect, tokens, Rect};

/// The one place the product name lives.
pub const APP: &str = "Balam Shell";
