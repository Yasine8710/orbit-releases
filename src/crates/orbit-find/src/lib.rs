//! Orbit Find: local file search through Windows Search. No UI and no WebView2 here; `orbit-app` owns the window.
//! Orbit keeps no index of its own: the OS index answers, and only the reading of the user's words, the safety checks
//! for opening and previewing, and the settings live here. Design: documentation/10-orbit-find.md.

pub mod config;
pub mod discovery;
pub mod filter;
pub mod fold;
pub mod open;
pub mod preview;
pub mod query;
pub mod winsearch;

pub use config::FindConfig;
