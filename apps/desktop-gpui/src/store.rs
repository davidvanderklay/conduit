//! Small JSON files in this app's own config folder.

use anyhow::{Context as _, Result};
use serde::{Serialize, de::DeserializeOwned};
use std::{fs, io::Write as _, path::PathBuf};

fn path(name: &str) -> Option<PathBuf> {
    let in_home = if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else {
        ".config"
    };
    Some(folder("XDG_CONFIG_HOME", in_home)?.join(name))
}

/// For files the app can lose.
pub fn cache() -> Option<PathBuf> {
    let in_home = if cfg!(target_os = "macos") {
        "Library/Caches"
    } else {
        ".cache"
    };
    folder("XDG_CACHE_HOME", in_home)
}

/// Windows has one place for both.
#[cfg_attr(windows, allow(unused_variables))]
fn folder(variable: &str, in_home: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let parent = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(not(windows))]
    let parent = std::env::var_os(variable)
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(in_home)))?;
    Some(parent.join("conduit-gpui"))
}

/// `None` when the file is missing or damaged.
pub fn read<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(path(name)?).ok()?).ok()
}

pub fn write(name: &str, value: &impl Serialize) -> Result<()> {
    let path = path(name).context("no config directory")?;
    fs::create_dir_all(path.parent().context("no config directory")?)?;
    let mut options = fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    // The session's token signs in as the user, so only they may read these
    // files. On Windows the AppData folder already has that rule.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    Ok(options.open(path)?.write_all(&serde_json::to_vec(value)?)?)
}

pub fn remove(name: &str) {
    if let Some(path) = path(name) {
        let _ = fs::remove_file(path);
    }
}
