//! Keeps the screen on under X11, which has no single way to ask for it:
//!
//! - Desktops listen to `org.freedesktop.ScreenSaver` on D-Bus.
//! - Without a desktop, the X server itself turns the screen off.
//!
//! Both forget the request when its connection closes.

use std::sync::mpsc::{Sender, channel};
use x11rb::{connection::Connection as _, protocol::screensaver::ConnectionExt as _};
use zbus::blocking::Connection;

/// Talks to both on its own thread, which ends when this is dropped.
pub struct Awake(Sender<bool>);

impl Awake {
    pub fn new() -> Self {
        let (sender, requests) = channel();
        std::thread::spawn(move || {
            let server = x11rb::connect(None).ok();
            let desktop = Connection::session().ok();
            let mut cookie = None;
            let mut awake = false;
            for on in requests {
                if on == std::mem::replace(&mut awake, on) {
                    continue;
                }
                if let Some((server, _)) = &server {
                    // An older version of the extension has no `suspend`.
                    let _ = server.screensaver_query_version(1, 1);
                    let _ = server.screensaver_suspend(on.into());
                    let _ = server.flush();
                }
                if let Some(desktop) = &desktop {
                    if on {
                        cookie = inhibit(desktop).ok();
                    } else if let Some(cookie) = cookie.take() {
                        let _ = call(desktop, "UnInhibit", &(cookie,));
                    }
                }
            }
        });
        Self(sender)
    }

    pub fn set(&self, on: bool) {
        let _ = self.0.send(on);
    }
}

fn inhibit(desktop: &Connection) -> zbus::Result<u32> {
    let reply = call(desktop, "Inhibit", &("conduit", "Playing a video"))?;
    reply.body().deserialize()
}

fn call(
    desktop: &Connection,
    method: &str,
    body: &(impl serde::Serialize + zbus::zvariant::DynamicType),
) -> zbus::Result<zbus::Message> {
    let name = "org.freedesktop.ScreenSaver";
    let path = "/org/freedesktop/ScreenSaver";
    desktop.call_method(Some(name), path, Some(name), method, body)
}
