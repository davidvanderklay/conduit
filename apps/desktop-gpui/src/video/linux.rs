//! GPUI uses Wayland when it can and X11 otherwise. The video follows it.

mod awake;
mod render;
mod wayland;
mod x11;

use super::Ready;
use anyhow::Result;
use gpui::{App, Bounds, Pixels, Window};
use libmpv2::Mpv;
use raw_window_handle::{HasDisplayHandle as _, RawDisplayHandle};
use std::sync::Arc;

/// mpv draws through its render API.
pub const MPV_OPTIONS: &[(&str, &str)] = &[("vo", "libmpv")];

#[expect(clippy::large_enum_variant, reason = "there is only one at a time")]
pub enum Surface {
    Wayland(wayland::Surface),
    X11(x11::Surface),
}

impl Surface {
    pub fn new(mpv: Arc<Mpv>, ready: Ready, window: &Window, cx: &mut App) -> Result<Self> {
        Ok(match window.display_handle()?.as_raw() {
            RawDisplayHandle::Wayland(_) => {
                Self::Wayland(wayland::Surface::new(mpv, ready, window)?)
            }
            _ => Self::X11(x11::Surface::new(mpv, ready, window, cx)?),
        })
    }

    pub fn place(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        match self {
            Self::Wayland(surface) => surface.place(bounds, window),
            Self::X11(surface) => surface.place(bounds, window),
        }
    }

    pub fn keep_awake(&self, on: bool) {
        match self {
            Self::Wayland(surface) => surface.keep_awake(on),
            Self::X11(surface) => surface.keep_awake(on),
        }
    }
}
