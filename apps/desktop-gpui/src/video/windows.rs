//! Shows mpv in a child window below GPUI's controls.
//!
//! mpv creates its own window inside `Host`, on its own thread, and presents
//! there with Direct3D 11. GPUI's content is composed above child windows, so
//! the controls stay on top. That needs the patched renderer in `vendor`.

use super::Ready;
use anyhow::{Context as _, Result, bail};
use gpui::{App, Bounds, Pixels, Window};
use libmpv2::Mpv;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    sync::{Arc, Once},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, PostMessageW, RegisterClassW, SW_HIDE,
            SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, ShowWindow,
            WM_APP, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DISABLED,
            WS_EX_NOPARENTNOTIFY,
        },
    },
    core::{PCWSTR, w},
};

/// The same output as the Electron player uses on Windows.
pub const MPV_OPTIONS: &[(&str, &str)] = &[
    ("vo", "gpu-next"),
    ("gpu-api", "d3d11"),
    ("video-timing-offset", "0"),
    ("input-cursor", "no"),
    ("input-vo-keyboard", "no"),
];

const CLASS: PCWSTR = w!("ConduitVideoHost");
const WM_DESTROY_HOST: u32 = WM_APP;

/// The window mpv puts its own window in. It is disabled, so Windows sends the
/// mouse to the GPUI window instead.
#[derive(Clone, Copy)]
pub struct Host(HWND);

// SAFETY: other threads only post messages to the window.
unsafe impl Send for Host {}

impl Host {
    fn hide(self) {
        let _ = unsafe { ShowWindow(self.0, SW_HIDE) };
    }

    /// Only the UI thread, which made the window, can destroy it.
    pub fn destroy(self) {
        // Fails when the window went away with its parent.
        let _ = unsafe { PostMessageW(Some(self.0), WM_DESTROY_HOST, WPARAM(0), LPARAM(0)) };
    }
}

pub struct Surface {
    host: Host,
    /// Position and size in physical pixels.
    placed: Cell<Option<[i32; 4]>>,
    _mpv: Arc<Mpv>,
}

impl Surface {
    pub fn new(mpv: Arc<Mpv>, _: Ready, window: &Window, _: &mut App) -> Result<Self> {
        let RawWindowHandle::Win32(parent) = HasWindowHandle::window_handle(window)?.as_raw()
        else {
            bail!("video needs a Win32 window");
        };
        let host = Host(create_host(HWND(parent.hwnd.get() as *mut _))?);
        if let Err(error) = mpv.set_property("wid", host.0.0 as i64) {
            host.destroy();
            bail!("mpv: {error}");
        }
        Ok(Self {
            host,
            placed: Cell::new(None),
            _mpv: mpv,
        })
    }

    pub fn place(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let scale = window.scale_factor();
        let pixels = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let next = [
            pixels(bounds.left()),
            pixels(bounds.top()),
            pixels(bounds.size.width).max(1),
            pixels(bounds.size.height).max(1),
        ];
        if self.placed.replace(Some(next)) == Some(next) {
            return;
        }
        let [x, y, width, height] = next;
        let flags = SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOZORDER | SWP_SHOWWINDOW;
        if let Err(error) = unsafe { SetWindowPos(self.host.0, None, x, y, width, height, flags) } {
            eprintln!("could not place the video: {error}");
        }
    }

    /// mpv does this for its own window.
    pub fn keep_awake(&self, _: bool) {}

    /// Hides the video at once. The returned window must be destroyed after mpv.
    pub fn hide(&self) -> Host {
        self.host.hide();
        self.host
    }
}

fn create_host(parent: HWND) -> Result<HWND> {
    static REGISTER: Once = Once::new();
    let instance = unsafe { GetModuleHandleW(None) }?.into();
    REGISTER.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(host_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        // Creating the window reports a failure.
        unsafe { RegisterClassW(&class) };
    });
    let style = WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
    // Hidden until the first `place`.
    unsafe {
        CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            CLASS,
            None,
            style,
            0,
            0,
            1,
            1,
            Some(parent),
            None,
            Some(instance),
            None,
        )
    }
    .context("could not create the video window")
}

extern "system" fn host_proc(host: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_DESTROY_HOST {
        let _ = unsafe { DestroyWindow(host) };
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(host, message, wparam, lparam) }
}
