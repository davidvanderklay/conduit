//! libmpv playback, mostly in a surface below a transparent GPUI window.
//!
//! GPUI draws the controls and leaves the video area transparent. mpv draws on
//! its own thread into its own native surface, so a new video frame never makes
//! GPUI redraw. Each platform supplies one `Surface`:
//!
//! - Linux with Wayland: a subsurface (`wayland.rs`).
//! - Linux with X11: no surface of its own. GPUI paints each frame (`x11.rs`).
//! - Windows: a child window that mpv presents into (`windows.rs`).
//! - macOS: a view with an OpenGL layer (`macos.rs`).

use crate::preferences;
use anyhow::{Context as _, Result, anyhow, bail};
use gpui::{App, Bounds, Pixels, Window};
use libmpv2::Mpv;
use parking_lot::Mutex;
use serde::Deserialize;
use std::{
    ffi::{CStr, CString},
    path::Path,
    sync::{Arc, mpsc},
    thread::JoinHandle,
};

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
use platform::Surface;

/// Tells whether the renderer could start. A `Surface` that is ready right away
/// drops it unused.
type Ready = mpsc::Sender<Result<()>>;

#[derive(Debug, Clone, Default)]
pub struct Source {
    pub url: String,
    pub title: String,
    /// Seconds to start from.
    pub start: f64,
    /// Starts with this audio language when the file has it.
    pub audio_language: Option<String>,
    /// Seconds. Positive values show subtitles later.
    pub subtitle_delay: f64,
    /// 0 to 100. Full volume when not given.
    pub volume: Option<f64>,
    /// Normal speed when not given.
    pub rate: Option<f64>,
    pub scale: Scale,
}

/// How the video fills a window of another shape.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Scale {
    #[default]
    Fit,
    Crop,
    Stretch,
}

impl Scale {
    pub fn next(self) -> Self {
        match self {
            Self::Fit => Self::Crop,
            Self::Crop => Self::Stretch,
            Self::Stretch => Self::Fit,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fit => "Fit",
            Self::Crop => "Crop",
            Self::Stretch => "Stretch",
        }
    }

    pub fn mpv_options(self) -> [(&'static str, &'static str); 2] {
        [
            (
                "keepaspect",
                if self == Self::Stretch { "no" } else { "yes" },
            ),
            ("panscan", if self == Self::Crop { "1" } else { "0" }),
        ]
    }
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
    pub forced: bool,
    #[serde(default)]
    pub external: bool,
    pub external_filename: Option<String>,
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
    /// How far the video is downloaded, in seconds from its start.
    pub buffered: f64,
    /// 1 is normal speed.
    pub rate: f64,
    pub volume: f64,
    pub tracks: Vec<Track>,
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub hardware_decoder: Option<String>,
    pub error: Option<String>,
    /// The last `add_subtitle` request that failed.
    pub failed_subtitle: Option<u64>,
}

pub struct Player {
    // Field order is drop order: the surface frees mpv's render context before
    // the last mpv handle goes away.
    surface: Surface,
    events: Option<JoinHandle<()>>,
    /// Sends commands. The event thread reads its replies.
    client: Arc<Mpv>,
    snapshot: Arc<Mutex<Snapshot>>,
    changed: async_channel::Receiver<()>,
}

impl Player {
    pub fn open(source: &Source, window: &Window, cx: &mut App) -> Result<Self> {
        let mpv = Arc::new(create_mpv(source)?);
        let (ready, started) = mpsc::channel();
        let surface = Surface::new(mpv.clone(), ready, window, cx)?;

        let snapshot = Arc::new(Mutex::new(Snapshot {
            volume: source.volume.unwrap_or(100.0),
            ..Default::default()
        }));
        let (sender, changed) = async_channel::bounded(1);
        let client = Arc::new(
            mpv.create_client(Some("conduit_events"))
                .map_err(mpv_error)?,
        );
        // The renderer can take a while to start. The stream opens meanwhile.
        let hooked = unsafe {
            libmpv2_sys::mpv_hook_add(client.ctx.as_ptr(), 0, c"on_preloaded".as_ptr(), 0)
        };
        if hooked < 0 {
            bail!("mpv: {}", error_text(hooked));
        }
        let events = std::thread::Builder::new()
            .name("mpv-events".into())
            .spawn({
                let (client, snapshot) = (client.clone(), snapshot.clone());
                move || watch(&client, &snapshot, &sender, started)
            })?;

        mpv.command("loadfile", &[&source.url]).map_err(mpv_error)?;
        Ok(Self {
            surface,
            events: Some(events),
            client,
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
    pub fn place(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        self.surface.place(bounds, window);
    }

    /// Keeps the screen from turning off.
    pub fn keep_awake(&self, awake: bool) {
        self.surface.keep_awake(awake);
    }

    /// Stops playback. Use this instead of dropping the player.
    pub fn close(self) {
        // While mpv shuts down it destroys its window, and Windows involves the
        // thread that owns the parent. Waiting for mpv here would deadlock.
        #[cfg(target_os = "windows")]
        std::thread::spawn({
            let host = self.surface.hide();
            move || {
                if std::env::var_os("CONDUIT_GPUI_STATS").is_some() {
                    self.print_stats();
                }
                drop(self);
                host.destroy();
            }
        });
        #[cfg(target_os = "macos")]
        if std::env::var_os("CONDUIT_GPUI_STATS").is_some() {
            self.print_stats();
        }
        #[cfg(not(target_os = "windows"))]
        drop(self);
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        return_memory();
    }

    #[cfg(not(target_os = "linux"))]
    fn print_stats(&self) {
        for name in [
            "hwdec-current",
            "frame-drop-count",
            "decoder-frame-drop-count",
            "vo-delayed-frame-count",
            "mistimed-frame-count",
        ] {
            let value = self.client.get_property::<String>(name);
            eprintln!("video stats: {name} = {}", value.unwrap_or_default());
        }
    }

    /// Runs an mpv command without waiting for it. Some take as long as a
    /// download, so the UI thread must never wait. Failures are logged.
    pub fn command(&self, name: &str, args: &[&str]) {
        send(&self.client, 0, name, args);
    }

    /// Downloads and selects a subtitle. `request` must be new and not 0. The
    /// track list or `Snapshot::failed_subtitle` tells how it went.
    pub fn add_subtitle(&self, request: u64, url: &str, title: &str, lang: &str) {
        send(
            &self.client,
            request,
            "sub-add",
            &[url, "select", title, lang],
        );
    }

    /// Stops a subtitle download, so it cannot replace a newer choice.
    pub fn cancel_subtitle(&self, request: u64) {
        unsafe { libmpv2_sys::mpv_abort_async_command(self.client.ctx.as_ptr(), request) };
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        self.surface.stop();
        // Ends the event thread and unblocks the renderer.
        self.command("quit", &[]);
        if let Some(events) = self.events.take() {
            let _ = events.join();
        }
    }
}

/// `request` comes back with mpv's reply.
fn send(client: &Mpv, request: u64, name: &str, args: &[&str]) {
    // mpv copies the arguments, so they only need to live for this call. A
    // string with a NUL inside cannot be sent.
    let Ok(words) = std::iter::once(&name)
        .chain(args)
        .map(|word| CString::new(*word))
        .collect::<Result<Vec<_>, _>>()
    else {
        return;
    };
    let mut words: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
    words.push(std::ptr::null());
    let status = unsafe {
        libmpv2_sys::mpv_command_async(client.ctx.as_ptr(), request, words.as_mut_ptr().cast())
    };
    if status < 0 {
        eprintln!("mpv did not accept {name}: {}", error_text(status));
    }
}

fn error_text(code: i32) -> String {
    let text = unsafe { CStr::from_ptr(libmpv2_sys::mpv_error_string(code)) };
    text.to_string_lossy().into_owned()
}

fn mpv_error(error: libmpv2::Error) -> anyhow::Error {
    anyhow!("mpv: {error}")
}

fn create_mpv(source: &Source) -> Result<Mpv> {
    if !["http://", "https://", "file://"]
        .iter()
        .any(|p| source.url.starts_with(p))
        && !Path::new(&source.url).is_absolute()
    {
        bail!("unsupported media URL");
    }
    // mpv refuses to start unless numbers use a decimal point.
    use_c_numeric_locale();
    let preferences = preferences::get();
    let hardware = preferences.hardware_acceleration;
    let read_ahead = preferences.read_ahead_seconds.to_string();
    let subtitle_scale = format!("{:.2}", f64::from(preferences.subtitle_size) / 100.);
    let subtitle_position = preferences.subtitle_position.to_string();
    let subtitle_outline = if preferences.subtitle_outline {
        "3"
    } else {
        "0"
    };

    Mpv::with_initializer(|init| {
        for (name, value) in platform::MPV_OPTIONS {
            init.set_option(name, *value)?;
        }
        for (name, value) in [
            ("hwdec", if hardware { "auto-safe" } else { "no" }),
            ("cache-secs", &read_ahead),
            ("demuxer-readahead-secs", &read_ahead),
            ("sub-scale", &subtitle_scale),
            ("sub-pos", &subtitle_position),
            ("sub-border-size", subtitle_outline),
            ("terminal", "no"),
            ("input-default-bindings", "no"),
            ("osd-level", "0"),
            // The player picks subtitles once it knows what add-ons offer.
            ("sid", "no"),
            ("audio-channels", "auto-safe"),
            ("keep-open", "yes"),
            ("cache-pause-initial", "yes"),
            // Refill this many seconds after running dry. With mpv's 1 second a
            // slow source stops again right away.
            ("cache-pause-wait", "3"),
            ("demuxer-max-bytes", "150MiB"),
            ("demuxer-max-back-bytes", "75MiB"),
            ("network-timeout", "30"),
            // Servers drop long downloads. `%23%` is mpv's quoting: the next 23
            // characters are one value, commas included.
            (
                "stream-lavf-o",
                "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,\
                 reconnect_on_http_error=%23%408,429,500,502,503,504,reconnect_delay_max=5",
            ),
        ] {
            init.set_option(name, value)?;
        }
        init.set_option("force-media-title", source.title.as_str())?;
        init.set_option("start", format!("{:.3}", source.start).as_str())?;
        let subtitle_delay = format!("{:.1}", source.subtitle_delay);
        init.set_option("sub-delay", subtitle_delay.as_str())?;
        if let Some(language) = &source.audio_language {
            init.set_option("alang", language.as_str())?;
        }
        for (name, value) in source.scale.mpv_options() {
            init.set_option(name, value)?;
        }
        if let Some(rate) = source.rate {
            init.set_option("speed", rate.to_string().as_str())?;
        }
        if let Some(volume) = source.volume {
            init.set_option("volume", format!("{volume:.0}").as_str())?;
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

/// Gives freed memory back to the system. glibc keeps what mpv's threads freed,
/// which is about a gigabyte after a few videos.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn return_memory() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    std::thread::spawn(|| unsafe { malloc_trim(0) });
}

fn use_c_numeric_locale() {
    unsafe extern "C" {
        fn setlocale(category: i32, locale: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    }
    const LC_NUMERIC: i32 = if cfg!(windows) { 4 } else { 1 };
    unsafe { setlocale(LC_NUMERIC, c"C".as_ptr()) };
}

/// Runs until mpv shuts down. Wakes on the listed properties at once and polls
/// the position four times a second, as the Electron player does.
///
/// `started` gets one message when the renderer is ready, or closes without one
/// where mpv has nothing to wait for.
fn watch(
    client: &Mpv,
    snapshot: &Mutex<Snapshot>,
    changed: &async_channel::Sender<()>,
    started: mpsc::Receiver<Result<()>>,
) {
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
    let mut failed_subtitle = None;
    let mut started = Some(started);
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
                        error.get_or_insert_with(|| error_text(end.error));
                    }
                }
                // The stream is open. mpv cannot go on without a renderer.
                sys::mpv_event_id_MPV_EVENT_HOOK => {
                    let started = started.take().map(|started| started.recv());
                    if let Some(Ok(Err(failure))) = started {
                        error = Some(format!("{failure:#}"));
                        send(client, 0, "stop", &[]);
                    }
                    let hook = unsafe { &*event.data.cast::<sys::mpv_event_hook>() };
                    unsafe { sys::mpv_hook_continue(handle, hook.id) };
                }
                sys::mpv_event_id_MPV_EVENT_COMMAND_REPLY if event.error < 0 => {
                    if event.reply_userdata == 0 {
                        eprintln!("an mpv command failed: {}", error_text(event.error));
                    } else {
                        failed_subtitle = Some(event.reply_userdata);
                    }
                }
                _ => {}
            }
        }
        let next = Snapshot {
            error: error.clone(),
            failed_subtitle,
            ..read_snapshot(client)
        };
        let mut current = snapshot.lock();
        if *current != next {
            *current = next;
            drop(current);
            // A full channel already has a wake-up waiting.
            let _ = changed.try_send(());
        }
    }
}

fn read_snapshot(mpv: &Mpv) -> Snapshot {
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
        buffered: number("demuxer-cache-time"),
        rate: number("speed"),
        volume: number("volume"),
        tracks: text("track-list")
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        container: text("file-format"),
        video_codec: text("video-format"),
        audio_codec: text("audio-codec-name"),
        hardware_decoder: text("hwdec-current").filter(|decoder| decoder != "no"),
        ..Default::default()
    }
}
