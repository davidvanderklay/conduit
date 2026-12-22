//! libmpv playback in a surface below a transparent GPUI window.
//!
//! GPUI draws the controls and leaves the video area transparent. mpv draws on
//! its own thread into its own native surface, so a new video frame never makes
//! GPUI redraw. Each platform supplies one `Surface`:
//!
//! - Linux: a Wayland subsurface (`wayland.rs`).
//! - macOS and Windows: not built. GPUI's `NativeView` is the matching hook.

use anyhow::{Context as _, Result, anyhow, bail};
use gpui::{Bounds, Pixels, Window};
use libmpv2::Mpv;
use parking_lot::Mutex;
use serde::Deserialize;
use std::{ffi::CStr, sync::Arc, thread::JoinHandle};

mod wayland;
use wayland::Surface;

#[derive(Debug, Clone, Default)]
pub struct Source {
    pub url: String,
    pub title: String,
    /// Seconds to start from.
    pub start: f64,
    pub audio_language: Option<String>,
    /// Add-on subtitles, loaded beside the embedded ones.
    pub subtitles: Vec<ExternalSubtitle>,
}

#[derive(Debug, Clone)]
pub struct ExternalSubtitle {
    pub url: String,
    pub language: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Video,
    Audio,
    Sub,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Track {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: TrackKind,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub demux_channel_count: Option<u32>,
    pub demux_samplerate: Option<u32>,
    pub demux_bitrate: Option<u64>,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub external: bool,
}

/// What the controls show. Refreshed about four times a second.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub paused: bool,
    pub buffering: bool,
    pub ended: bool,
    pub first_frame: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub tracks: Vec<Track>,
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub hardware_decoder: Option<String>,
    pub error: Option<String>,
}

pub struct Player {
    // Field order is drop order: the surface frees mpv's render context before
    // the last mpv handle goes away.
    surface: Surface,
    events: Option<JoinHandle<()>>,
    mpv: Arc<Mpv>,
    snapshot: Arc<Mutex<Snapshot>>,
    changed: async_channel::Receiver<()>,
}

impl Player {
    pub fn open(source: &Source, window: &Window) -> Result<Self> {
        let mpv = Arc::new(create_mpv(source)?);
        let surface = Surface::new(mpv.clone(), window)?;

        let snapshot = Arc::new(Mutex::new(Snapshot {
            volume: 100.0,
            ..Default::default()
        }));
        let (sender, changed) = async_channel::bounded(1);
        let events = std::thread::Builder::new()
            .name("mpv-events".into())
            .spawn({
                let client = mpv
                    .create_client(Some("conduit_events"))
                    .map_err(mpv_error)?;
                let snapshot = snapshot.clone();
                move || watch(client, &snapshot, &sender)
            })?;

        mpv.command("loadfile", &[&source.url]).map_err(mpv_error)?;
        for subtitle in &source.subtitles {
            // Queued until the file is open, and never selected on its own.
            if let Err(error) =
                mpv.command("sub-add", &[&subtitle.url, "auto", "", &subtitle.language])
            {
                eprintln!("could not add subtitle {}: {error}", subtitle.url);
            }
        }
        Ok(Self {
            surface,
            events: Some(events),
            mpv,
            snapshot,
            changed,
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().clone()
    }

    /// Yields whenever the snapshot changes. Closes when playback shuts down.
    pub fn changes(&self) -> async_channel::Receiver<()> {
        self.changed.clone()
    }

    /// Moves the video to `bounds`. Call this while painting: the new position
    /// takes effect with the GPUI frame being drawn.
    pub fn place(&self, bounds: Bounds<Pixels>, window: &Window) {
        self.surface.place(bounds, window);
    }

    pub fn set(&self, property: &str, value: &str) {
        self.command("set", &[property, value]);
    }

    pub fn command(&self, name: &str, args: &[&str]) {
        if let Err(error) = self.mpv.command(name, args) {
            eprintln!("mpv {name} {args:?} failed: {error}");
        }
    }

    pub fn property(&self, name: &str) -> Option<String> {
        self.mpv.get_property::<String>(name).ok()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Ends the event thread and unblocks the renderer.
        self.command("quit", &[]);
        if let Some(events) = self.events.take() {
            let _ = events.join();
        }
    }
}

fn mpv_error(error: libmpv2::Error) -> anyhow::Error {
    anyhow!("mpv: {error}")
}

fn create_mpv(source: &Source) -> Result<Mpv> {
    if !["http://", "https://", "file://", "/"]
        .iter()
        .any(|p| source.url.starts_with(p))
    {
        bail!("unsupported media URL");
    }
    // mpv refuses to start unless numbers use a decimal point.
    use_c_numeric_locale();

    Mpv::with_initializer(|init| {
        for (name, value) in [
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("terminal", "no"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("osd-level", "0"),
            ("audio-channels", "auto-safe"),
            ("keep-open", "yes"),
            ("cache-pause-initial", "yes"),
            ("demuxer-max-bytes", "150MiB"),
            ("demuxer-max-back-bytes", "75MiB"),
            ("network-timeout", "30"),
        ] {
            init.set_option(name, value)?;
        }
        init.set_option("force-media-title", source.title.as_str())?;
        init.set_option("start", format!("{:.3}", source.start).as_str())?;
        if let Some(language) = &source.audio_language {
            init.set_option("alang", language.as_str())?;
        }
        // Test hook, such as CONDUIT_GPUI_MPV="ao=null,video-sync=display-resample".
        if let Ok(overrides) = std::env::var("CONDUIT_GPUI_MPV") {
            for (name, value) in overrides.split(',').filter_map(|pair| pair.split_once('=')) {
                init.set_option(name, value)?;
            }
        }
        Ok(())
    })
    .map_err(mpv_error)
    .context("could not start libmpv")
}

fn use_c_numeric_locale() {
    unsafe extern "C" {
        fn setlocale(category: i32, locale: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    }
    const LC_NUMERIC: i32 = 1;
    unsafe { setlocale(LC_NUMERIC, c"C".as_ptr()) };
}

/// Runs until mpv shuts down. Wakes on the listed properties at once and polls
/// the position four times a second, as the Electron player does.
fn watch(client: Mpv, snapshot: &Mutex<Snapshot>, changed: &async_channel::Sender<()>) {
    use libmpv2_sys as sys;
    let handle = client.ctx.as_ptr();
    for name in [
        c"pause",
        c"track-list",
        c"eof-reached",
        c"paused-for-cache",
        c"duration",
        c"volume",
    ] {
        unsafe {
            sys::mpv_observe_property(handle, 0, name.as_ptr(), sys::mpv_format_MPV_FORMAT_NONE)
        };
    }
    let mut error = None;
    loop {
        let mut timeout = 0.25;
        loop {
            let event = unsafe { &*sys::mpv_wait_event(handle, timeout) };
            timeout = 0.0;
            match event.event_id {
                sys::mpv_event_id_MPV_EVENT_NONE => break,
                sys::mpv_event_id_MPV_EVENT_SHUTDOWN => return,
                sys::mpv_event_id_MPV_EVENT_END_FILE => {
                    let end = unsafe { &*event.data.cast::<sys::mpv_event_end_file>() };
                    if end.reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR {
                        let message = unsafe { CStr::from_ptr(sys::mpv_error_string(end.error)) };
                        error = Some(message.to_string_lossy().into_owned());
                    }
                }
                _ => {}
            }
        }
        let next = read_snapshot(&client, error.clone());
        let mut current = snapshot.lock();
        if *current != next {
            *current = next;
            drop(current);
            // A full channel already has a wake-up waiting.
            let _ = changed.try_send(());
        }
    }
}

fn read_snapshot(mpv: &Mpv, error: Option<String>) -> Snapshot {
    let text = |name: &str| {
        mpv.get_property::<String>(name)
            .ok()
            .filter(|v| !v.is_empty())
    };
    let number = |name: &str| mpv.get_property::<f64>(name).unwrap_or_default();
    let flag = |name: &str| mpv.get_property::<bool>(name).unwrap_or_default();
    Snapshot {
        paused: flag("pause"),
        buffering: flag("paused-for-cache"),
        ended: flag("eof-reached"),
        first_frame: text("video-frame-info/picture-type").is_some(),
        position: number("time-pos").max(0.0),
        duration: number("duration"),
        volume: number("volume"),
        tracks: text("track-list")
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        container: text("file-format"),
        video_codec: text("video-format"),
        audio_codec: text("audio-codec-name"),
        hardware_decoder: text("hwdec-current").filter(|decoder| decoder != "no"),
        error,
    }
}
