//! Hands a stream to whichever app the system opens playlists with, such as VLC
//! or mpv. Follows `apps/web/src/lib/external-player.ts` and the Electron app.

use crate::store;
use anyhow::{Context as _, Result};
use gpui::{App, AppContext as _, Task};
use std::{fs, path::PathBuf};

pub fn open(url: &str, title: &str, cx: &mut App) -> Task<Result<()>> {
    let playlist = playlist(url, title);
    cx.spawn(async move |cx| {
        let path = cx.background_spawn(async move { write(&playlist) }).await?;
        #[cfg(unix)]
        return cx.background_spawn(async move { system_open(path) }).await;
        #[cfg(not(unix))]
        cx.update(|cx| cx.open_with_system(&path));
        #[cfg(not(unix))]
        Ok(())
    })
}

/// A list of one video, which most players open.
fn playlist(url: &str, title: &str) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("#EXTM3U\n#EXTINF:-1,{title}\n{url}\n")
}

fn write(playlist: &str) -> Result<PathBuf> {
    let folder = store::cache().context("no cache directory")?;
    fs::create_dir_all(&folder)?;
    let path = folder.join("external-player.m3u");
    fs::write(&path, playlist)?;
    Ok(path)
}

/// GPUI's `open_with_system` does the same but keeps failures to itself.
#[cfg(unix)]
fn system_open(path: PathBuf) -> Result<()> {
    let (program, failures): (_, &[i32]) = if cfg!(target_os = "macos") {
        ("open", &[1])
    } else {
        // Other codes can come from a player that has run and was closed.
        ("xdg-open", &[3, 4])
    };
    let status = std::process::Command::new(program).arg(path).status()?;
    match status.code() {
        Some(code) if failures.contains(&code) => anyhow::bail!("{program}: {code}"),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_title_stays_on_one_line() {
        assert_eq!(
            super::playlist("https://a.test/v.mkv", " Show · S1 E2\n· Pilot "),
            "#EXTM3U\n#EXTINF:-1,Show · S1 E2 · Pilot\nhttps://a.test/v.mkv\n"
        );
    }
}
