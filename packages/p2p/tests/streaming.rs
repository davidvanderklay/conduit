mod support;
use conduit_p2p::{Engine, Phase, Source, StartRequest};
use std::{num::NonZeroU32, path::Path, time::Duration};

async fn stream_url(engine: &Engine) -> String {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let status = engine.status();
            if let Some(url) = status.stream_url {
                return url;
            }
            assert!(!matches!(status.phase, Phase::Failed), "{:?}", status.error);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

#[cfg(unix)]
fn allocated_bytes(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata().unwrap();
    if !metadata.is_dir() {
        return metadata.blocks() * 512;
    }
    std::fs::read_dir(path)
        .unwrap()
        .map(|entry| allocated_bytes(&entry.unwrap().path()))
        .sum()
}

/// The video is three times the size of the cache.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_video_larger_than_the_cache_plays_within_it() {
    const MIB: usize = 1024 * 1024;
    let seed_dir = tempfile::tempdir().unwrap();
    let path = seed_dir.path().join("movie.mp4");
    let bytes = (0..48 * MIB as u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
        .collect::<Vec<_>>();
    std::fs::write(&path, &bytes).unwrap();
    let swarm = support::swarm(&path, "127.0.0.1".parse().unwrap(), 0, None)
        .await
        .unwrap();
    let cache = tempfile::tempdir().unwrap();
    let mut engine = Engine::start(StartRequest {
        source: Source {
            info_hash: None,
            magnet: Some(swarm.magnet),
            file_index: None,
            sources: vec![],
        },
        cache_directory: cache.path().into(),
        public_peers: false,
        cache_bytes: 16 * MIB as u64,
    })
    .unwrap();
    let url = stream_url(&engine).await;
    let client = reqwest::Client::new();
    let get = |start: usize, end: usize| {
        client
            .get(&url)
            .header("Range", format!("bytes={start}-{}", end - 1))
            .timeout(Duration::from_secs(40))
            .send()
    };

    // The download stops ahead of the viewer instead of filling the disk.
    tokio::time::sleep(Duration::from_secs(4)).await;
    let mut peak = allocated_bytes(cache.path());
    assert!(peak > 8 * MIB as u64, "downloads ahead: {peak}");
    assert!(peak <= 16 * MIB as u64, "stops at the cache size: {peak}");

    let mut response = get(0, bytes.len()).await.unwrap();
    let mut position = 0;
    while let Some(chunk) = response.chunk().await.unwrap() {
        assert!(
            chunk == bytes[position..position + chunk.len()],
            "{position}"
        );
        position += chunk.len();
        peak = peak.max(allocated_bytes(cache.path()));
    }
    assert_eq!(position, bytes.len());
    // The cache is trimmed twice a second, and up to 8 MiB arrive in a second.
    assert!(peak <= 24 * MIB as u64, "disk use while playing: {peak}");

    // Go back to parts that were deleted, with several connections open.
    let (first, second, third) = tokio::join!(
        get(10 * MIB, 14 * MIB),
        get(20 * MIB + 7, 23 * MIB),
        get(47 * MIB, 48 * MIB)
    );
    let (first, second, third) = tokio::join!(
        first.unwrap().bytes(),
        second.unwrap().bytes(),
        third.unwrap().bytes()
    );
    assert!(first.unwrap() == bytes[10 * MIB..14 * MIB]);
    assert!(second.unwrap() == bytes[20 * MIB + 7..23 * MIB]);
    assert!(third.unwrap() == bytes[47 * MIB..]);

    engine.set_paused(true);
    tokio::time::sleep(Duration::from_millis(750)).await;
    engine.set_paused(false);
    let after_pause = get(30 * MIB, 34 * MIB).await.unwrap().bytes().await;
    assert!(after_pause.unwrap() == bytes[30 * MIB..34 * MIB]);

    tokio::time::sleep(Duration::from_secs(1)).await;
    let settled = allocated_bytes(cache.path());
    assert!(settled <= 17 * MIB as u64, "disk use at the end: {settled}");
    tokio::task::spawn_blocking(move || engine.close())
        .await
        .unwrap();
    swarm.server.abort();
    swarm.seed.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_swarm_streams_ranges_before_completion_and_closes_without_leaks() {
    let seed_dir = tempfile::tempdir().unwrap();
    let path = seed_dir.path().join("movie.mp4");
    let bytes = (0..8 * 1024 * 1024)
        .map(|i| ((i * 31 + i / 113) % 251) as u8)
        .collect::<Vec<_>>();
    std::fs::write(&path, &bytes).unwrap();
    let swarm = support::swarm(
        &path,
        "127.0.0.1".parse().unwrap(),
        0,
        NonZeroU32::new(256 * 1024),
    )
    .await
    .unwrap();
    let cache = tempfile::tempdir().unwrap();
    let mut engine = Engine::start(StartRequest {
        source: Source {
            info_hash: None,
            magnet: Some(swarm.magnet),
            file_index: None,
            sources: vec![],
        },
        cache_directory: cache.path().into(),
        public_peers: false,
        cache_bytes: 2 << 30,
    })
    .unwrap();
    let url = stream_url(&engine).await;
    let client = reqwest::Client::new();
    assert_eq!(
        client
            .get(url.replace(url.rsplit('/').next().unwrap(), "bad-token"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let head = client.head(&url).send().await.unwrap();
    assert_eq!(head.headers()["content-length"], bytes.len().to_string());
    for (start, end) in [
        (0, 1023),
        (bytes.len() - 4096, bytes.len() - 1),
        (1024 * 1024, 1024 * 1024 + 1023),
        (128, 255),
    ] {
        let response = client
            .get(&url)
            .header("Range", format!("bytes={start}-{end}"))
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(
            response.headers()["content-range"],
            format!("bytes {start}-{end}/{}", bytes.len())
        );
        assert_eq!(&response.bytes().await.unwrap()[..], &bytes[start..=end]);
    }
    assert!(
        engine.status().verified_bytes < bytes.len() as u64,
        "streaming must not require the full download"
    );
    assert_eq!(
        client
            .get(&url)
            .header("Range", format!("bytes={}-", bytes.len()))
            .send()
            .await
            .unwrap()
            .status(),
        416
    );
    engine.set_paused(true);
    tokio::time::sleep(Duration::from_millis(750)).await;
    assert!(matches!(engine.status().phase, Phase::Paused));
    engine.set_paused(false);
    let response = client
        .get(&url)
        .header("Range", "bytes=0-31")
        .send()
        .await
        .unwrap();
    assert_eq!(&response.bytes().await.unwrap()[..], &bytes[..32]);
    tokio::task::spawn_blocking(move || engine.close())
        .await
        .unwrap();
    assert!(client.get(&url).send().await.is_err());
    assert_eq!(
        std::fs::read_dir(cache.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().unwrap().is_dir())
            .count(),
        0
    );
    swarm.server.abort();
    swarm.seed.stop().await;
}

#[test]
fn unresolved_metadata_can_be_cancelled_promptly() {
    let cache = tempfile::tempdir().unwrap();
    let mut engine = Engine::start(StartRequest {
        source: Source {
            info_hash: None,
            magnet: Some(format!(
                "magnet:?xt=urn:btih:{}&tr=http%3A%2F%2F127.0.0.1%3A9%2Fannounce",
                "a".repeat(40)
            )),
            file_index: None,
            sources: vec![],
        },
        cache_directory: cache.path().into(),
        public_peers: false,
        cache_bytes: 2 << 30,
    })
    .unwrap();
    let start = std::time::Instant::now();
    engine.close();
    assert!(start.elapsed() < Duration::from_secs(4));
    assert_eq!(
        std::fs::read_dir(cache.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().unwrap().is_dir())
            .count(),
        0
    );
}

#[test]
fn cache_ownership_preserves_active_sessions_and_sweeps_orphans() {
    let cache = tempfile::tempdir().unwrap();
    let orphan = cache.path().join("conduit-p2p-orphan");
    std::fs::create_dir(&orphan).unwrap();
    std::fs::write(orphan.join("partial"), "abandoned").unwrap();
    let unrelated = cache.path().join("unrelated");
    std::fs::create_dir(&unrelated).unwrap();
    let request = StartRequest {
        source: Source {
            info_hash: None,
            magnet: Some(format!(
                "magnet:?xt=urn:btih:{}&tr=http%3A%2F%2F127.0.0.1%3A9%2Fannounce",
                "a".repeat(40)
            )),
            file_index: None,
            sources: vec![],
        },
        cache_directory: cache.path().into(),
        public_peers: false,
        cache_bytes: 2 << 30,
    };
    let mut engine = Engine::start(request.clone()).unwrap();
    assert!(!orphan.exists());
    assert!(unrelated.exists());
    assert!(Engine::start(request.clone()).is_err());
    engine.close();
    let mut next = Engine::start(request).unwrap();
    next.close();
    assert!(unrelated.exists());
}
