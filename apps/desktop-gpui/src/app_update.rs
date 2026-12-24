//! Updates of this app, as in `packages/updates` and
//! `apps/desktop/electron/updates.ts`. It reads the same feeds.

use crate::{
    api::{self, HTTP, check, on_runtime},
    store,
};
use anyhow::{Context as _, Result, bail, ensure};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use gpui::{Context, SharedString, Task};
use jiff::Timestamp;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha512};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;

/// The release this build belongs to.
const VERSION: Option<&str> = option_env!("CONDUIT_VERSION");
/// Where its tracks are published. Without one the app never looks, so a build
/// from source is not offered the releases of the Electron app.
const FEED: Option<&str> = option_env!("CONDUIT_UPDATE_FEED");
/// The repository is moving to the conduit-media organization, so both are trusted.
const RELEASES: [&str; 2] = [
    "https://github.com/davidvanderklay/conduit/releases",
    "https://github.com/conduit-media/conduit/releases",
];
const FILE: &str = "app-updates.json";
const CHECK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// How long a download may go without any data.
const STALLED: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Track {
    Stable,
    Nightly,
}

impl Track {
    fn of(version: &str) -> Self {
        if version.contains('-') {
            Self::Nightly
        } else {
            Self::Stable
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Nightly => "nightly",
        }
    }

    /// The file that lists this track's downloads. electron-builder names it.
    fn downloads(self) -> String {
        let channel = match self {
            Self::Stable => "latest",
            Self::Nightly => "nightly",
        };
        let system = match std::env::consts::OS {
            "windows" => "",
            "macos" => "-mac",
            _ => "-linux",
        };
        format!("{channel}{system}.yml")
    }
}

/// How the name of this system's download ends. macOS has one per architecture.
const DOWNLOAD: &str = if cfg!(windows) {
    ".exe"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "-macos-arm64.zip"
} else if cfg!(target_os = "macos") {
    "-macos-x64.zip"
} else {
    ".AppImage"
};

/// How the app got onto this computer.
#[derive(Debug, Clone, PartialEq)]
pub enum Installation {
    /// Built from source.
    Development,
    /// By the Windows installer.
    Installer,
    AppImage(PathBuf),
    /// The `.app` folder on macOS.
    Bundle(PathBuf),
    Flatpak,
    Unknown,
}

impl Installation {
    fn find() -> Self {
        if VERSION.is_none() || FEED.is_none() {
            Self::Development
        } else if cfg!(windows) {
            Self::Installer
        } else if cfg!(target_os = "macos") {
            // <name>.app/Contents/MacOS/conduit
            let program = std::env::current_exe().unwrap_or_default();
            match program.ancestors().nth(3) {
                Some(path) if path.extension().is_some_and(|kind| kind == "app") => {
                    Self::Bundle(path.into())
                }
                _ => Self::Unknown,
            }
        } else if std::env::var_os("FLATPAK_ID").is_some() {
            Self::Flatpak
        } else {
            match std::env::var_os("APPIMAGE") {
                Some(path) => Self::AppImage(path.into()),
                None => Self::Unknown,
            }
        }
    }

    /// Whether the app can replace itself.
    pub fn updates_itself(&self) -> bool {
        matches!(self, Self::Installer | Self::AppImage(_) | Self::Bundle(_))
    }

    /// Where a download goes. Except on Windows it is next to the app, so that
    /// it can take the old one's place in one step.
    fn download_path(&self) -> Option<PathBuf> {
        match self {
            Self::Installer => Some(store::cache()?.join("update.exe")),
            Self::AppImage(path) | Self::Bundle(path) => {
                let name = path.file_name()?.to_string_lossy();
                Some(path.with_file_name(format!(".{name}.update")))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    schema_version: u32,
    component: String,
    track: Track,
    pub version: String,
    pub notes_url: String,
    pub minimum_api_level: u32,
}

impl Release {
    /// Rejects mixed-up feeds.
    fn parse(json: &[u8], track: Track) -> Result<Self> {
        let release: Self = serde_json::from_slice(json)?;
        let version = Version::parse(&release.version)?;
        ensure!(
            release.schema_version == 1
                && release.component == "desktop"
                && release.track == track
                && (version.pre.is_empty()
                    || track == Track::Nightly && version.pre.starts_with("nightly."))
                && RELEASES.iter().any(|releases| {
                    release
                        .notes_url
                        .starts_with(&format!("{releases}/tag/desktop%2Fv"))
                })
                && release.minimum_api_level > 0,
            "invalid update metadata"
        );
        Ok(release)
    }

    fn is_newer_than(&self, version: &str) -> bool {
        match (Version::parse(&self.version), Version::parse(version)) {
            (Ok(next), Ok(current)) => next > current,
            _ => false,
        }
    }
}

/// One file of a release.
#[derive(Debug, PartialEq)]
struct Download {
    url: String,
    sha512: String,
    size: u64,
}

impl Download {
    /// Finds this system's file in electron-builder's YAML, which has every
    /// value on a line of its own.
    fn find(yaml: &str, version: &str) -> Result<Self> {
        let mut listed = None;
        let mut files: Vec<Self> = Vec::new();
        for line in yaml.lines() {
            let (indented, line) = (line.starts_with([' ', '-']), line.trim_start());
            let (line, first) = match line.strip_prefix("- ") {
                Some(line) => (line, true),
                None => (line, false),
            };
            let Some((name, value)) = line.split_once(": ") else {
                continue;
            };
            let value = value.trim().trim_matches(['"', '\'']);
            if first {
                files.push(Self {
                    url: String::new(),
                    sha512: String::new(),
                    size: 0,
                });
            }
            match (indented, name, files.last_mut()) {
                (false, "version", _) => listed = Some(value),
                (true, "url", Some(file)) => file.url = value.into(),
                (true, "sha512", Some(file)) => file.sha512 = value.into(),
                (true, "size", Some(file)) => file.size = value.parse()?,
                _ => {}
            }
        }
        ensure!(
            listed == Some(version),
            "The release changed. Check again before downloading."
        );
        let mut files = files.into_iter();
        let file = files.find(|file| file.url.ends_with(DOWNLOAD) && file.size > 0);
        file.context("This release has no download for this system.")
    }

    /// Downloads it to `path` and reports each new percentage.
    async fn save(&self, path: &Path, progress: async_channel::Sender<u8>) -> Result<()> {
        fs::create_dir_all(path.parent().context("no folder")?)?;
        let mut file = fs::File::create(path).context("Could not save the update")?;
        let response = HTTP.get(&self.url).timeout(DOWNLOAD_TIMEOUT).send().await?;
        let mut response = check(response).await?;
        let (mut hash, mut done, mut percent) = (Sha512::new(), 0, 0);
        while let Some(chunk) = timeout(STALLED, response.chunk()).await?? {
            done += chunk.len() as u64;
            ensure!(done <= self.size, "The download is larger than expected.");
            hash.update(&chunk);
            file.write_all(&chunk)?;
            let now = (done * 100 / self.size) as u8;
            if now != percent {
                percent = now;
                let _ = progress.try_send(percent);
            }
        }
        file.sync_all()?;
        ensure!(
            done == self.size && BASE64_STANDARD.encode(hash.finalize()) == self.sha512,
            "The download is damaged. Try again."
        );
        Ok(())
    }
}

async fn fetch(track: Track, file: &str) -> Result<Vec<u8>> {
    let url = format!("{}/{}/{file}", FEED.unwrap_or_default(), track.name());
    on_runtime(async move {
        let request = HTTP.get(url).header("cache-control", "no-cache");
        let response = check(request.send().await?).await?;
        ensure!(
            response.content_length().is_none_or(|size| size < 64_000),
            "update metadata is too large"
        );
        Ok(response.bytes().await?.to_vec())
    })
    .await
}

/// Stops the download when the task that waits for it is dropped.
struct Abort(tokio::task::AbortHandle);

impl Drop for Abort {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    /// The percentage so far.
    Downloading(u8),
    /// Waits for a restart.
    Ready,
    Installing,
}

#[derive(Serialize, Deserialize)]
struct Choice {
    track: Track,
    enabled: bool,
}

/// Lives as long as the app.
pub struct AppUpdate {
    pub installation: Installation,
    pub track: Track,
    /// Whether it checks by itself.
    pub enabled: bool,
    pub phase: Phase,
    /// The newer release, if there is one.
    pub release: Option<Release>,
    pub checked_at: Option<Timestamp>,
    pub error: Option<SharedString>,
    /// The check or download. Replacing it cancels the previous one.
    operation: Task<()>,
    _schedule: Task<()>,
}

impl AppUpdate {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let installation = Installation::find();
        let own = Track::of(VERSION.unwrap_or_default());
        let choice = store::read(FILE).unwrap_or(Choice {
            track: own,
            enabled: true,
        });
        // From a download that was never installed.
        if let Some(path) = installation.download_path() {
            let _ = fs::remove_file(path);
        }
        let schedule = cx.spawn(async move |this, cx| {
            loop {
                let checked = this.update(cx, |this, cx| {
                    if this.enabled {
                        this.check(cx);
                    }
                });
                if checked.is_err() {
                    return;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        });
        Self {
            // Flatpak has a branch for each track.
            track: if installation == Installation::Flatpak {
                own
            } else {
                choice.track
            },
            installation,
            enabled: choice.enabled,
            phase: Phase::Idle,
            release: None,
            checked_at: None,
            error: None,
            operation: Task::ready(()),
            _schedule: schedule,
        }
    }

    pub fn version(&self) -> &'static str {
        VERSION.unwrap_or("Development build")
    }

    /// What a dismissed notice was about.
    pub fn notice(&self) -> Option<String> {
        let release = self.release.as_ref()?;
        Some(format!("{}:{}", self.track.name(), release.version))
    }

    /// Whether this is a nightly build that waits for a stable one.
    pub fn is_ahead(&self) -> bool {
        self.track == Track::Stable
            && Track::of(self.version()) == Track::Nightly
            && self.release.is_none()
    }

    pub fn configure(&mut self, track: Track, enabled: bool, cx: &mut Context<Self>) {
        if self.phase == Phase::Installing {
            return;
        }
        if track != self.track {
            self.discard();
            self.phase = Phase::Idle;
            self.release = None;
            self.checked_at = None;
            self.error = None;
        }
        (self.track, self.enabled) = (track, enabled);
        if let Err(error) = store::write(FILE, &Choice { track, enabled }) {
            eprintln!("could not save the update settings: {error:#}");
        }
        if enabled {
            self.check(cx);
        }
        cx.notify();
    }

    pub fn check(&mut self, cx: &mut Context<Self>) {
        if self.installation == Installation::Development || self.phase != Phase::Idle {
            return;
        }
        self.phase = Phase::Checking;
        self.error = None;
        cx.notify();
        let track = self.track;
        self.operation = cx.spawn(async move |this, cx| {
            let release = fetch(track, "updates.json").await;
            let release = release.and_then(|json| Release::parse(&json, track));
            let _ = this.update(cx, |this, cx| {
                this.phase = Phase::Idle;
                match release {
                    Ok(release) => {
                        this.checked_at = Some(Timestamp::now());
                        this.release = Some(release).filter(|r| r.is_newer_than(this.version()));
                    }
                    Err(error) => {
                        eprintln!("could not check for updates: {error:#}");
                        this.error = Some("Couldn't check for updates. Try again later.".into());
                    }
                }
                cx.notify();
            });
        });
    }

    pub fn download(&mut self, cx: &mut Context<Self>) {
        let (Phase::Idle, Some(release), Some(path)) =
            (self.phase, &self.release, self.installation.download_path())
        else {
            return;
        };
        self.phase = Phase::Downloading(0);
        self.error = None;
        cx.notify();
        let (track, version) = (self.track, release.version.clone());
        self.operation = cx.spawn(async move |this, cx| {
            let saved = async {
                let yaml = fetch(track, &track.downloads()).await;
                let yaml = yaml.context("Could not find the download")?;
                let download = Download::find(std::str::from_utf8(&yaml)?, &version)?;
                let (sender, progress) = async_channel::bounded(100);
                let task = api::spawn(async move { download.save(&path, sender).await });
                let _abort = Abort(task.abort_handle());
                while let Ok(percent) = progress.recv().await {
                    this.update(cx, |this, cx| {
                        this.phase = Phase::Downloading(percent);
                        cx.notify();
                    })?;
                }
                task.await?
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                match saved {
                    Ok(()) => this.phase = Phase::Ready,
                    Err(error) => {
                        this.discard();
                        this.phase = Phase::Idle;
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            });
        });
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.discard();
        self.phase = Phase::Idle;
        cx.notify();
    }

    /// Stops the operation and deletes what it downloaded.
    fn discard(&mut self) {
        self.operation = Task::ready(());
        if let Some(path) = self.installation.download_path() {
            let _ = fs::remove_file(path);
        }
    }

    /// Installs the download and starts the app again.
    pub fn install(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Ready {
            return;
        }
        self.phase = Phase::Installing;
        self.error = None;
        if let Err(error) = self.replace_app(cx) {
            self.discard();
            self.phase = Phase::Idle;
            self.error = Some(format!("Could not install the update: {error:#}").into());
        }
        cx.notify();
    }

    fn replace_app(&self, cx: &mut Context<Self>) -> Result<()> {
        let download = self.installation.download_path().context("no download")?;
        match &self.installation {
            Installation::Installer => {
                // It waits for this process to end, and then starts the app.
                let mut installer = std::process::Command::new(download);
                installer.args(["--updated", "--force-run"]).spawn()?;
                cx.quit();
            }
            Installation::AppImage(path) => {
                fs::set_permissions(&download, fs::metadata(path)?.permissions())?;
                fs::rename(&download, path)?;
                cx.set_restart_path(path.clone());
                cx.restart();
            }
            #[cfg(target_os = "macos")]
            Installation::Bundle(path) => {
                let folder = download.with_extension("new");
                let replaced = replace_bundle(&download, &folder, path);
                // Holds the old app, or the new one if that went wrong.
                let _ = fs::remove_dir_all(&folder);
                replaced?;
                let _ = fs::remove_file(&download);
                reopen(path)?;
                cx.quit();
            }
            _ => bail!("this installation does not update itself"),
        }
        Ok(())
    }
}

/// Opens the app once this process has ended. GPUI's own restart tries it only once, and macOS sometimes refuses to
/// open an app that has just ended (error -600).
#[cfg(target_os = "macos")]
fn reopen(path: &Path) -> Result<()> {
    use std::os::unix::process::CommandExt;

    let script = r#"
        while kill -0 "$0" 2>/dev/null; do sleep 0.1; done
        for _ in 1 2 3 4 5; do open "$1" && break; sleep 0.5; done
    "#;
    std::process::Command::new("/bin/sh")
        .args(["-c", script, &std::process::id().to_string()])
        .arg(path)
        .process_group(0)
        .spawn()?;
    Ok(())
}

/// Unpacks the download into `folder` and swaps its app with the one at `path`.
#[cfg(target_os = "macos")]
fn replace_bundle(download: &Path, folder: &Path, path: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use std::process::Command;

    let run = |command: &mut Command| -> Result<()> {
        let output = command.output()?;
        let message = String::from_utf8_lossy(&output.stderr);
        ensure!(output.status.success(), "{}", message.trim());
        Ok(())
    };
    let _ = fs::remove_dir_all(folder);
    run(Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .args([download, folder]))?;
    let mut apps = fs::read_dir(folder)?.flatten().map(|entry| entry.path());
    let new = apps
        .find(|path| path.extension().is_some_and(|kind| kind == "app"))
        .context("the download has no app")?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&new))
    .context("the app's signature is not valid")?;
    renameat_with(CWD, &new, CWD, path, RenameFlags::EXCHANGE)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn release(track: Track, fields: Value) -> Result<Release> {
        let mut release = json!({
            "schemaVersion": 1, "component": "desktop", "track": track, "version": "0.2.0",
            "commit": "15e5ddc1fa153ed3b3259c2e9ecbf134b85d338c",
            "publishedAt": "2026-12-21T23:43:40Z", "apiLevel": 1, "minimumApiLevel": 1,
            "notesUrl": format!("{}/tag/desktop%2Fv0.2.0", RELEASES[0]),
        });
        let fields = fields.as_object().unwrap().clone();
        release.as_object_mut().unwrap().extend(fields);
        Release::parse(&serde_json::to_vec(&release)?, track)
    }

    #[test]
    fn mixed_up_feeds_are_rejected() {
        let nightly = json!({ "version": "0.2.0-nightly.20261222.87" });
        assert!(release(Track::Stable, json!({})).is_ok());
        assert!(release(Track::Nightly, nightly.clone()).is_ok());
        assert!(release(Track::Stable, nightly).is_err());
        let moved = format!("{}/tag/desktop%2Fv0.2.0", RELEASES[1]);
        assert!(release(Track::Stable, json!({ "notesUrl": moved })).is_ok());
        for fields in [
            json!({ "track": "nightly" }),
            json!({ "component": "server" }),
            json!({ "version": "0.2" }),
            json!({ "version": "0.2.0-beta.1" }),
            json!({ "notesUrl": "https://example.com" }),
        ] {
            assert!(release(Track::Stable, fields.clone()).is_err(), "{fields}");
        }
    }

    #[test]
    fn only_newer_versions_are_updates() {
        let release = release(Track::Stable, json!({})).unwrap();
        assert!(release.is_newer_than("0.1.9"));
        assert!(release.is_newer_than("0.2.0-nightly.20261222.87"));
        assert!(!release.is_newer_than("0.2.0"));
        assert!(!release.is_newer_than("0.2.1-nightly.20261222.88"));
        assert!(!release.is_newer_than("Development build"));
    }

    #[test]
    fn the_download_for_this_system_is_found() {
        let kinds = [
            ".zip",
            ".exe",
            ".AppImage",
            "-macos-x64.zip",
            "-macos-arm64.zip",
        ];
        let mut yaml = "version: 0.2.0\nfiles:\n".to_owned();
        for (size, kind) in kinds.iter().enumerate() {
            yaml += &format!("  - url: https://example.com/a{kind}\n");
            yaml += &format!("    sha512: {size}==\n    size: {size}\n");
        }
        yaml += "path: https://example.com/a.zip\nsha512: AA==\nreleaseDate: 2026-12-21\n";
        let download = Download::find(&yaml, "0.2.0").unwrap();
        let place = kinds.iter().position(|kind| *kind == DOWNLOAD).unwrap();
        assert_eq!(download.url, format!("https://example.com/a{DOWNLOAD}"));
        assert_eq!(download.sha512, format!("{place}=="));
        assert_eq!(download.size, place as u64);
        assert!(Download::find(&yaml, "0.2.1").is_err());
        assert!(Download::find("version: 0.2.0\nfiles: []\n", "0.2.0").is_err());
    }
}
