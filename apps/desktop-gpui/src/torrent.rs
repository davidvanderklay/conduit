//! Torrents play through `conduit-p2p`, a program of its own that turns one
//! torrent into a video on a local address. Follows `torrent.ts` of the
//! Electron app.

use crate::store;
use anyhow::{Context as _, Result, anyhow, bail};
use conduit_core::{
    Stream,
    playback::{is_playable_stream, is_playable_stream_url},
};
use futures::channel::oneshot;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{BufRead as _, BufReader, Write as _},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        LazyLock, Mutex, PoisonError,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

/// 60 seconds to find the torrent and 30 to prepare it, and some slack.
const READY_TIMEOUT: Duration = Duration::from_secs(95);
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

static HELPER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let helper = match std::env::var_os("CONDUIT_P2P_HELPER") {
        Some(path) => PathBuf::from(path),
        None => {
            let name = format!("conduit-p2p{}", std::env::consts::EXE_SUFFIX);
            std::env::current_exe().ok()?.with_file_name(name)
        }
    };
    helper.is_file().then_some(helper)
});

/// Whether the helper is there.
pub fn available() -> bool {
    HELPER.is_some()
}

pub fn is_magnet(url: &str) -> bool {
    url.starts_with("magnet:")
}

/// What the player opens for a stream, if it can play it. A torrent becomes a
/// magnet link with the file's number as `so` and its trackers as `tr`.
pub fn playback_url(stream: &Stream) -> Option<String> {
    let url = stream.url.as_deref();
    if is_playable_stream_url(url) {
        return url.map(str::to_owned);
    }
    if !is_playable_stream(stream, available()) {
        return None;
    }
    magnet(stream)
}

fn magnet(stream: &Stream) -> Option<String> {
    let mut magnet = match stream.url.as_deref().filter(|url| is_magnet(url)) {
        Some(url) => Url::parse(url).ok()?,
        None => {
            let hash = stream.info_hash.as_deref()?;
            Url::parse(&format!("magnet:?xt=urn:btih:{hash}")).ok()?
        }
    };
    let file = match &stream.file_idx {
        Some(Value::String(index)) => Some(index.clone()),
        Some(Value::Number(index)) => Some(index.to_string()),
        _ => None,
    };
    if let Some(file) = file {
        set_file(&mut magnet, Some(&file));
    }
    let trackers = stream.sources.iter();
    for tracker in trackers.filter_map(|source| source.strip_prefix("tracker:")) {
        magnet.query_pairs_mut().append_pair("tr", tracker);
    }
    Some(magnet.into())
}

/// Replaces the number of the file to play and returns the previous one.
fn set_file(magnet: &mut Url, file: Option<&str>) -> Option<String> {
    let pairs: Vec<_> = magnet.query_pairs().into_owned().collect();
    let previous = pairs.iter().find(|(key, _)| key == "so");
    let previous = previous.map(|(_, file)| file.clone());
    let mut query = magnet.query_pairs_mut();
    query.clear();
    query.extend_pairs(pairs.iter().filter(|(key, _)| key != "so"));
    query.extend_pairs(file.map(|file| ("so", file)));
    previous
}

/// The helper takes the file's number beside the magnet link, not inside.
fn source(magnet: &str) -> Result<Value> {
    let invalid = || message("invalid_p2p_source");
    let mut magnet = Url::parse(magnet).map_err(|_| anyhow!(invalid()))?;
    let Some(file) = set_file(&mut magnet, None) else {
        return Ok(json!({ "magnet": magnet.as_str() }));
    };
    let file: u32 = file.parse().map_err(|_| anyhow!(invalid()))?;
    Ok(json!({ "magnet": magnet.as_str(), "fileIndex": file }))
}

fn message(code: &str) -> &'static str {
    match code {
        "invalid_p2p_source" => "This torrent source is invalid.",
        "p2p_no_peers" => "No peers were found for this torrent. Try another source.",
        "p2p_file_selection" => "This torrent has no playable video file.",
        "p2p_storage_limit" => "There is not enough free disk space to stream this torrent.",
        _ => "Unable to stream this torrent. Try another source.",
    }
}

enum Event {
    Status(Status),
    /// The helper is gone.
    Exited,
    Stop,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    phase: String,
    stream_url: Option<String>,
    error: Option<String>,
}

/// A torrent that is being streamed. Dropping it ends the helper, which then
/// deletes what it has downloaded.
pub struct Torrent {
    events: Sender<Event>,
}

impl Torrent {
    /// Also returns the video's local address, for when there is enough of it.
    pub fn start(magnet: &str) -> (Self, impl Future<Output = Result<String>> + use<>) {
        let (events, received) = mpsc::channel();
        let (ready, address) = oneshot::channel();
        let (magnet, sender) = (magnet.to_owned(), events.clone());
        thread::spawn(move || {
            let mut ready = Some(ready);
            let result = request(&magnet).and_then(|(helper, request)| {
                stream(helper, &request, sender, &received, &mut ready)
            });
            if let (Err(error), Some(ready)) = (result, ready) {
                let _ = ready.send(Err(error));
            }
        });
        let address = async { address.await.context("The torrent session was closed.")? };
        (Self { events }, address)
    }
}

impl Drop for Torrent {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Stop);
    }
}

fn request(magnet: &str) -> Result<(Command, String)> {
    let helper = HELPER.as_ref();
    let helper = helper.context("Torrent playback is unavailable in this build.")?;
    let cache = store::cache().context("no cache directory")?.join("p2p");
    let request = json!({ "source": source(magnet)?, "cacheDirectory": cache });
    Ok((Command::new(helper), request.to_string()))
}

/// Runs the helper until it is told to stop or fails.
fn stream(
    mut helper: Command,
    request: &str,
    sender: Sender<Event>,
    events: &Receiver<Event>,
    ready: &mut Option<oneshot::Sender<Result<String>>>,
) -> Result<()> {
    // Helpers share one cache, so the previous one has to be gone first.
    static RUNNING: Mutex<()> = Mutex::new(());
    let _running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    if events.try_recv().is_ok() {
        return Ok(());
    }
    // Without this a console window opens.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut helper, 0x0800_0000);
    let mut child = helper
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("Torrent playback is unavailable in this build.")?;
    let mut stdin = child.stdin.take().context("no input")?;
    let stdout = child.stdout.take().context("no output")?;
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(status) = serde_json::from_str(&line) {
                let _ = sender.send(Event::Status(status));
            }
        }
        let _ = sender.send(Event::Exited);
    });
    // A helper that is gone already says so through `Exited`.
    let _ = writeln!(stdin, "{request}");
    let result = follow(events, ready);

    // Tells the helper to stop.
    drop(stdin);
    let deadline = Instant::now() + STOP_TIMEOUT;
    while child.try_wait()?.is_none() {
        if Instant::now() > deadline {
            child.kill()?;
            child.wait()?;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    result
}

fn follow(
    events: &Receiver<Event>,
    ready: &mut Option<oneshot::Sender<Result<String>>>,
) -> Result<()> {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let event = if ready.is_some() {
            events.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        } else {
            events.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match event {
            Ok(Event::Status(status)) => match (status.phase.as_str(), status.stream_url) {
                ("ready", Some(url)) => {
                    if let Some(ready) = ready.take() {
                        let _ = ready.send(Ok(url));
                    }
                }
                ("failed", _) => bail!(message(&status.error.unwrap_or_default())),
                _ => {}
            },
            Ok(Event::Stop) => return Ok(()),
            Ok(Event::Exited) | Err(RecvTimeoutError::Disconnected) => {
                bail!("The torrent session was closed.")
            }
            Err(RecvTimeoutError::Timeout) => {
                bail!("No peers were found for this torrent. Try another source.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    fn stream_from(value: Value) -> Stream {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_torrent_becomes_a_magnet_link_and_then_a_request() {
        let link = magnet(&stream_from(json!({
            "infoHash": HASH,
            "fileIdx": 2,
            "sources": ["tracker:http://a.example/announce", format!("dht:{HASH}")],
        })));
        let request = source(&link.unwrap()).unwrap();
        assert_eq!(request["fileIndex"], 2);
        let link = Url::parse(request["magnet"].as_str().unwrap()).unwrap();
        let pairs: Vec<_> = link.query_pairs().into_owned().collect();
        let pair = |key: &str, value: &str| (key.to_owned(), value.to_owned());
        assert_eq!(
            pairs,
            [
                pair("xt", &format!("urn:btih:{HASH}")),
                pair("tr", "http://a.example/announce"),
            ]
        );
    }

    #[test]
    fn the_add_ons_file_wins_over_the_one_in_the_link() {
        let url = format!("magnet:?xt=urn:btih:{HASH}&so=1");
        assert_eq!(source(&url).unwrap()["fileIndex"], 1);
        let link = magnet(&stream_from(json!({ "url": url, "fileIdx": "3" })));
        assert_eq!(source(&link.unwrap()).unwrap()["fileIndex"], 3);
        assert!(source(&format!("magnet:?xt=urn:btih:{HASH}&so=0-4")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_ends_before_the_next_one_starts() {
        let folder = std::env::temp_dir().join(format!("conduit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        // Fails when another helper is running, and takes a moment to end.
        let script = r#"mkdir "$0/lock" || { echo '{"phase":"failed"}'; exit; }
            read -r request
            echo '{"phase":"resolving"}'
            echo "{\"phase\":\"ready\",\"streamUrl\":\"$request\"}"
            read -r _
            sleep 0.1
            rmdir "$0/lock""#;
        let start = |name: &'static str| {
            let mut helper = Command::new("sh");
            helper.args(["-c", script]).arg(&folder);
            let (events, received) = mpsc::channel();
            let (ready, address) = oneshot::channel();
            let sender = events.clone();
            let thread = thread::spawn(move || {
                stream(helper, name, sender, &received, &mut Some(ready)).unwrap();
            });
            (Torrent { events }, address, thread)
        };
        let (first, address, first_thread) = start("one");
        assert_eq!(
            futures::executor::block_on(address).unwrap().unwrap(),
            "one"
        );
        let (second, address, second_thread) = start("two");
        drop(first);
        assert_eq!(
            futures::executor::block_on(address).unwrap().unwrap(),
            "two"
        );
        drop(second);
        first_thread.join().unwrap();
        second_thread.join().unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
