mod cache;
mod http;
mod source;
mod storage;

use anyhow::{Context, Result};
use librqbit::storage::StorageFactoryExt;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, SessionOptions};
use serde::{Deserialize, Serialize};
pub use source::{MediaFile, Source};
use std::{
    io::SeekFrom,
    num::NonZeroU32,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::Duration,
};
use tokio::{
    io::AsyncSeekExt,
    sync::{watch, Semaphore},
};
use tokio_util::sync::CancellationToken;

const MIB: u64 = 1024 * 1024;
/// Videos larger than this are kept on disk only around the viewer.
pub const CACHE_BYTES: u64 = 2048 * MIB;
/// The same on mobile data, so that less is downloaded and never watched.
pub const METERED_CACHE_BYTES: u64 = 512 * MIB;
/// The smallest cache that such a video can play with.
const MIN_CACHE: u64 = 256 * MIB;
/// Free space to leave on the device.
const FREE_RESERVE: u64 = 512 * MIB;
/// Playback stops below this, because something else is filling the device.
const MIN_FREE: u64 = 256 * MIB;
/// Connections a player can have open.
const MAX_READERS: usize = 4;
const MAX_FILES: usize = 2048;
/// Many known peers are gone, and each one holds a place until its attempt ends.
/// With few places and long attempts, those that work are reached late.
const MAX_PEERS: usize = 80;
const PEER_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Asked besides DHT and a torrent's own trackers, which are often dead.
/// librqbit skips them for torrents marked private.
const PUBLIC_TRACKERS: [&str; 5] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://explodie.org:6969/announce",
];

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRequest {
    pub source: Source,
    pub cache_directory: PathBuf,
    /// Look for peers through DHT and public trackers. Off only in tests.
    #[serde(default = "enabled")]
    pub public_peers: bool,
    /// Smaller on mobile data and in tests.
    #[serde(default = "cache_bytes")]
    pub cache_bytes: u64,
}

fn enabled() -> bool {
    true
}
fn cache_bytes() -> u64 {
    CACHE_BYTES
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub phase: Phase,
    pub stream_url: Option<String>,
    pub files: Vec<MediaFile>,
    pub file_index: Option<usize>,
    pub verified_bytes: u64,
    pub download_bytes_per_second: u64,
    pub disk_budget: u64,
    pub disk_bytes: u64,
    pub ready_ahead_bytes: u64,
    pub peers: u32,
    pub error: Option<&'static str>,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Resolving,
    Ready,
    Paused,
    Failed,
    Closed,
}

/// Owns one worker and one torrent. Cancelling drops the metadata/read futures;
/// close joins that worker before its private temporary directory is removed.
pub struct Engine {
    status: Arc<Mutex<Status>>,
    cancel: CancellationToken,
    pause: watch::Sender<bool>,
    worker: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn start(request: StartRequest) -> Result<Self> {
        let magnet = request.source.magnet_url()?;
        std::fs::create_dir_all(&request.cache_directory).context("private cache unavailable")?;
        // A persistent lock prevents one handle from sweeping another handle's
        // active cache. Only our generated session directories are reclaimed.
        let ownership = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(request.cache_directory.join(".owner"))?;
        fs2::FileExt::try_lock_exclusive(&ownership).context("another P2P session is active")?;
        for entry in std::fs::read_dir(&request.cache_directory)? {
            let entry = entry?;
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with("conduit-p2p-")
                && entry.file_type()?.is_dir()
            {
                std::fs::remove_dir_all(entry.path())?;
            }
        }
        let directory = tempfile::Builder::new()
            .prefix("conduit-p2p-")
            .tempdir_in(&request.cache_directory)?;
        let budget = fs2::available_space(directory.path())?.saturating_sub(FREE_RESERVE);
        let status = Arc::new(Mutex::new(Status {
            disk_budget: budget,
            ..Default::default()
        }));
        let cancel = CancellationToken::new();
        let (pause, pause_rx) = watch::channel(false);
        let worker_status = status.clone();
        let worker_cancel = cancel.clone();
        let worker = std::thread::Builder::new()
            .name("conduit-p2p".into())
            .spawn(move || {
                let result = (|| -> Result<()> {
                    let runtime = tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(2)
                        .max_blocking_threads(2)
                        .enable_all()
                        .build()?;
                    runtime.block_on(run(
                        request,
                        magnet,
                        directory.path().to_path_buf(),
                        worker_status.clone(),
                        worker_cancel.clone(),
                        pause_rx,
                    ))
                })();
                // Engine errors can contain peer addresses, hashes, tracker passwords,
                // and file paths. Publish stable codes, never their Debug/Display text.
                let mut state = worker_status.lock().unwrap();
                state.stream_url = None;
                if result.is_err() {
                    state.phase = Phase::Failed;
                    if state.error.is_none() {
                        state.error = Some("p2p_session_failed");
                    }
                } else {
                    state.phase = Phase::Closed;
                }
                drop(state);
                drop(directory);
                drop(ownership);
            })?;
        Ok(Self {
            status,
            cancel,
            pause,
            worker: Some(worker),
        })
    }
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
    pub fn set_paused(&self, paused: bool) {
        self.pause.send_replace(paused);
    }
    pub fn close(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.close();
    }
}

async fn run(
    request: StartRequest,
    magnet: String,
    directory: PathBuf,
    state: Arc<Mutex<Status>>,
    cancel: CancellationToken,
    mut pause: watch::Receiver<bool>,
) -> Result<()> {
    let session = Session::new_with_opts(
        directory.clone(),
        SessionOptions {
            // DHT keeps no state on disk.
            dht: request.public_peers.then(|| librqbit::DhtSessionConfig {
                persistence: None,
                ..Default::default()
            }),
            trackers: PUBLIC_TRACKERS
                .iter()
                .filter(|_| request.public_peers)
                .map(|tracker| tracker.parse())
                .collect::<Result<_, _>>()?,
            // Many peers behind home routers can only be reached over uTP, which
            // librqbit speaks only while it listens for it.
            listen: request.public_peers.then(|| librqbit::ListenerOptions {
                mode: librqbit::ListenerMode::UtpOnly,
                ..Default::default()
            }),
            disable_local_service_discovery: true,
            disable_upload: true,
            peer_limit: Some(MAX_PEERS),
            concurrent_init_limit: Some(1),
            // Every open stream holds one of these permits: one per connection and
            // the one below that follows them. Writing needs the others.
            runtime_worker_threads: Some(MAX_READERS + 3),
            cancellation_token: Some(cancel.child_token()),
            ratelimits: librqbit::limits::LimitsConfig {
                download_bps: NonZeroU32::new(8 * 1024 * 1024),
                upload_bps: NonZeroU32::new(1),
            },
            ..Default::default()
        },
    )
    .await?;
    let result = serve(
        &session,
        request,
        magnet,
        directory,
        state,
        cancel,
        pause.clone(),
    )
    .await;
    // All exit paths stop engine I/O, including failed selection and initialization.
    session.stop().await;
    // Close sender is owned by the host. Keep receiver alive until shutdown.
    pause.borrow_and_update();
    result
}

async fn serve(
    session: &Arc<Session>,
    request: StartRequest,
    magnet: String,
    directory: PathBuf,
    state: Arc<Mutex<Status>>,
    cancel: CancellationToken,
    mut pause: watch::Receiver<bool>,
) -> Result<()> {
    let cache_bytes = request.cache_bytes;
    let resolved = tokio::select! {
        _=cancel.cancelled()=>return Ok(()),
        result=tokio::time::timeout(Duration::from_secs(60),session.add_torrent(AddTorrent::from_url(magnet),Some(AddTorrentOptions{list_only:true,..Default::default()})))=>result,
    };
    let Ok(Ok(resolved)) = resolved else {
        state.lock().unwrap().error = Some("p2p_no_peers");
        anyhow::bail!("metadata not found");
    };
    let AddTorrentResponse::ListOnly(metadata) = resolved else {
        anyhow::bail!("expected metadata");
    };
    anyhow::ensure!(
        metadata.torrent_bytes.len() <= 4 * 1024 * 1024,
        "metadata exceeds limit"
    );
    anyhow::ensure!(
        metadata.info.iter_file_details_ext().count() <= MAX_FILES,
        "too many files"
    );
    let files = metadata
        .info
        .iter_file_details_ext()
        .enumerate()
        .map(|(index, file)| MediaFile {
            index,
            name: file
                .details
                .filename
                .to_pathbuf()
                .to_string_lossy()
                .into_owned(),
            size: file.details.len,
        })
        .collect::<Vec<_>>();
    {
        state.lock().unwrap().files = files.clone();
    }
    let selected = match source::select_file(&files, request.source.file_index) {
        Ok(index) => index,
        Err(error) => {
            state.lock().unwrap().error = Some("p2p_file_selection");
            return Err(error);
        }
    };
    let size = files[selected].size;
    let piece_length = u64::from(metadata.info.lengths().default_piece_length());
    let full_size = storage::required_space(size, piece_length);
    let rolling = {
        let mut state = state.lock().unwrap();
        let capacity = cache_bytes.min(state.disk_budget);
        let rolling = full_size > capacity && cache::can_free(&directory);
        let required = if rolling {
            MIN_CACHE.min(cache_bytes)
        } else {
            full_size
        };
        if required > state.disk_budget {
            state.error = Some("p2p_storage_limit");
            anyhow::bail!("not enough free space");
        }
        rolling
    };
    let pieces = cache::Pieces::default();
    let torrent = session
        .add_torrent(
            AddTorrent::from_bytes(metadata.torrent_bytes),
            Some(AddTorrentOptions {
                only_files: Some(vec![selected]),
                initial_peers: Some(metadata.seen_peers),
                peer_opts: Some(librqbit::PeerConnectionOptions {
                    connect_timeout: Some(PEER_CONNECT_TIMEOUT),
                    ..Default::default()
                }),
                sub_folder: Some("video".into()),
                storage_factory: Some(
                    storage::SelectedFileStorage {
                        selected,
                        pieces: pieces.clone(),
                    }
                    .boxed(),
                ),
                ..Default::default()
            }),
        )
        .await?
        .into_handle()
        .context("torrent not added")?;
    tokio::select! { _=cancel.cancelled()=>return Ok(()), result=tokio::time::timeout(Duration::from_secs(30),torrent.wait_until_initialized())=>result?? }
    let cache = torrent.with_metadata(|metadata| {
        let file = &metadata.file_infos[selected];
        cache::Cache {
            video: directory.join("video").join(&file.relative_filename),
            layout: cache::Layout {
                offset: file.offset_in_torrent,
                size,
                piece_length,
            },
            pieces: pieces.clone(),
        }
    })?;
    // With no file selected, librqbit downloads only the pieces ahead of open streams.
    // This one follows the viewer, so that the download goes on between connections.
    let mut follower = None;
    if rolling {
        torrent.set_stream_lookahead(cache::Cache::lookahead(cache_bytes, 1))?;
        follower = Some(torrent.clone().stream(selected).await?);
        session
            .update_only_files(&torrent, &Default::default())
            .await?;
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let token = format!("{:032x}", rand::random::<u128>());
    let url = format!("http://127.0.0.1:{}/{token}", listener.local_addr()?.port());
    {
        let mut s = state.lock().unwrap();
        s.phase = Phase::Ready;
        s.stream_url = Some(url);
        s.file_index = Some(selected);
    }
    let readers = Arc::new(Mutex::new(http::Readers::default()));
    let api = librqbit::Api::new(session.clone(), None);
    let route = http::StreamRoute {
        torrent: torrent.clone(),
        file_index: selected,
        size,
        readers: readers.clone(),
        cancel: cancel.clone(),
        permits: Arc::new(Semaphore::new(MAX_READERS)),
    };
    let app = http::router(&token, route);
    let server_cancel = cancel.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(server_cancel.cancelled_owned())
            .await
    });
    let mut timer = tokio::time::interval(Duration::from_millis(500));
    let mut paused = false;
    let result = loop {
        tokio::select! {
            _=cancel.cancelled()=>break Ok(()),
            change=pause.changed()=> {
                if change.is_err(){break Ok(());}
                let requested=*pause.borrow_and_update();
                if requested!=paused {
                    let result=if requested{session.pause(&torrent).await}else{session.unpause(&torrent).await};
                    if let Err(error)=result{break Err(error);}
                    paused=requested;
                }
            }
            _=timer.tick()=> {
                let stats=torrent.stats();
                if stats.error.is_some(){break Err(anyhow::anyhow!("torrent failed"));}
                let (position, open_readers) = {
                    let readers = readers.lock().unwrap();
                    (readers.position(), readers.count())
                };
                let available = fs2::available_space(&directory).unwrap_or(0);
                let on_disk = pieces.len() * piece_length;
                if available < MIN_FREE {
                    state.lock().unwrap().error = Some("p2p_storage_limit");
                    break Err(anyhow::anyhow!("storage limit reached"));
                }
                if let Some(follower) = &mut follower {
                    let capacity = (on_disk + available)
                        .saturating_sub(FREE_RESERVE)
                        .clamp(MIN_CACHE.min(cache_bytes), cache_bytes);
                    torrent.set_stream_lookahead(cache::Cache::lookahead(capacity, open_readers.max(1)))?;
                    follower.seek(SeekFrom::Start(position)).await?;
                    tokio::task::block_in_place(|| cache.trim(&torrent, position, capacity))?;
                    state.lock().unwrap().disk_budget = capacity;
                }
                let mut s=state.lock().unwrap();
                s.phase=if paused{Phase::Paused}else{Phase::Ready};
                s.verified_bytes = stats.file_progress.get(selected).copied().unwrap_or(0);
                s.disk_bytes = pieces.len() * piece_length;
                s.ready_ahead_bytes = match api.api_dump_haves(librqbit::api::TorrentIdOrHash::Id(torrent.id())) {
                    Ok((haves, _)) => {
                        let mut end = position;
                        while end < size && end - position < 32 * MIB {
                            let piece = cache.layout.piece_at(end);
                            if !haves.get(piece as usize).is_some_and(|bit| *bit) { break; }
                            end = ((u64::from(piece) + 1) * piece_length - cache.layout.offset).min(size);
                        }
                        end - position
                    }
                    Err(_) => 0,
                };
                s.peers = stats.live.as_ref().map(|l| l.snapshot.peer_stats.live).unwrap_or(0);
                s.download_bytes_per_second=stats.live.map(|l|(l.download_speed.mbps*1024.0*1024.0) as u64).unwrap_or(0);
            }
        }
    };
    cancel.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(2), server).await;
    result
}
