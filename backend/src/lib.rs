pub mod ai;
pub mod api;
pub mod auth;
pub mod cloud;
pub mod configuration;
pub mod correlation;
pub mod crypto;
pub mod detection;
pub mod error;
pub mod export;
pub mod kubernetes;
pub mod masking;
pub mod project;
pub mod search;
pub mod sources;
pub mod state;
pub mod storage;
pub mod trace;

/// The user's home folder: HOME on Linux and macOS, USERPROFILE on Windows.
pub fn home_dir() -> Option<String> {
    std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok())
        .filter(|h| !h.is_empty())
}
