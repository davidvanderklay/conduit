//! Tells the system what is playing, and hears from its media keys: MPRIS on
//! Linux, the media controls on Windows, Now Playing on macOS.
//!
//! The counterpart of `apps/web/src/lib/media-session.ts`.

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
pub use souvlaki::{MediaControlEvent, SeekDirection};
use souvlaki::{MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use std::time::Duration;

pub struct MediaSession {
    controls: MediaControls,
    title: String,
    poster: Option<String>,
    duration: Option<Duration>,
    /// Whether it plays, and the second it is at.
    told: Option<(bool, u64)>,
}

impl MediaSession {
    /// None when the system has no such controls. The video plays without them.
    pub fn new(
        title: &str,
        poster: Option<String>,
        window: &Window,
    ) -> Option<(Self, async_channel::Receiver<MediaControlEvent>)> {
        let hwnd = match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut _),
            _ => None,
        };
        // The name has to be free, also when the app runs twice.
        let dbus_name = format!("conduit.instance{}", std::process::id());
        let (sender, events) = async_channel::unbounded();
        let controls = MediaControls::new(PlatformConfig {
            display_name: "Conduit",
            dbus_name: &dbus_name,
            hwnd,
        })
        .and_then(|mut controls| {
            controls.attach(move |event| {
                let _ = sender.try_send(event);
            })?;
            Ok(controls)
        });
        match controls {
            Ok(controls) => Some((
                Self {
                    controls,
                    title: title.to_owned(),
                    poster,
                    duration: None,
                    told: None,
                },
                events,
            )),
            Err(error) => {
                eprintln!("no media keys: {error}");
                None
            }
        }
    }

    pub fn update(&mut self, playing: bool, position: f64, duration: f64) {
        let position = Duration::from_secs_f64(position.max(0.));
        let duration = Duration::from_secs_f64(duration.max(0.));
        if self.duration.replace(duration) != Some(duration) {
            // An episode is called "Show · S1 E2 · Title".
            let (title, artist) = match self.title.split_once(" · ") {
                Some((show, episode)) => (show, Some(episode)),
                None => (self.title.as_str(), None),
            };
            let _ = self.controls.set_metadata(MediaMetadata {
                title: Some(title),
                artist,
                cover_url: self.poster.as_deref(),
                duration: Some(duration).filter(|duration| !duration.is_zero()),
                ..Default::default()
            });
        }
        let now = (playing, position.as_secs());
        if self.told.replace(now) != Some(now) {
            let progress = Some(MediaPosition(position));
            let _ = self.controls.set_playback(if playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            });
        }
    }
}

/// On macOS the video would otherwise stay in Now Playing until the app quits.
#[cfg(target_os = "macos")]
impl Drop for MediaSession {
    fn drop(&mut self) {
        let _ = self.controls.set_playback(MediaPlayback::Stopped);
        let _ = self.controls.set_metadata(MediaMetadata::default());
    }
}
