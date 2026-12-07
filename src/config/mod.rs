//! Paths, presets and (later) credentials. The only code that touches
//! `~/.config/osr-render/`.

pub mod preset;

use std::path::PathBuf;

/// Repo root: `OSR_RENDER_HOME`, else the directory this crate was built from.
pub fn home() -> PathBuf {
    std::env::var_os("OSR_RENDER_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

/// Finished videos only (and later their thumbnails and sidecar JSON).
pub fn out_dir() -> PathBuf {
    home().join("out")
}

/// Debug frames, test renders and logs: anything that is not a final video.
pub fn debug_dir() -> PathBuf {
    home().join("debug")
}

pub fn cache_dir() -> PathBuf {
    home().join("cache")
}

/// Installed skins (`skins/<name>/`).
pub fn skins_dir() -> PathBuf {
    home().join("skins")
}

/// `OSR_RENDER_CONFIG`, else `~/.config/osr-render`.
pub fn config_dir() -> PathBuf {
    std::env::var_os("OSR_RENDER_CONFIG")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config").join("osr-render")))
        .unwrap_or_else(|| PathBuf::from(".osr-render"))
}
