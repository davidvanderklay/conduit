//! mpv's OpenGL render API, for the thread that draws the video.

use anyhow::{Result, bail};
use glow::HasContext as _;
use khronos_egl as egl;
use libmpv2::Mpv;
use libmpv2_sys as sys;
use rustix::{
    event::{EventfdFlags, eventfd},
    fd::{AsFd as _, BorrowedFd, OwnedFd},
};
use std::{
    ffi::{CStr, c_char, c_void},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How long a frame may wait to be shown before the window counts as hidden.
/// mpv then skips drawing but keeps time.
pub const HIDDEN_AFTER: Duration = Duration::from_millis(150);

/// Wakes the render thread, from GPUI's thread and mpv's.
pub struct Signal {
    frame_ready: AtomicBool,
    stop: AtomicBool,
    wake: OwnedFd,
}

impl Signal {
    pub fn new() -> Result<Self> {
        Ok(Self {
            frame_ready: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            wake: eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?,
        })
    }

    pub fn wake(&self) {
        let _ = rustix::io::write(&self.wake, &1u64.to_ne_bytes());
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.wake();
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// Readable after `wake`, until `clear`.
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }

    pub fn clear(&self) {
        let _ = rustix::io::read(&self.wake, &mut [0u8; 8]);
    }
}

/// mpv's OpenGL renderer. libmpv2's wrapper cannot skip frames, so this calls
/// the C API. Must be used and dropped with the GL context current.
pub struct RenderContext {
    raw: *mut sys::mpv_render_context,
    /// Referenced by mpv's update callback.
    signal: Arc<Signal>,
}

impl RenderContext {
    /// With a `wayland` display, VA-API shares decoded frames on Intel and AMD.
    pub fn new(mpv: &Mpv, wayland: Option<*mut c_void>, signal: Arc<Signal>) -> Result<Self> {
        // mpv tries every way to share decoded frames. On NVIDIA's driver only
        // CUDA works, and loading VA-API to find that out takes a third of a second.
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                egl::API
                    .get_proc_address(name)
                    .map_or(std::ptr::null(), |function| function as *const c_void)
            })
        };
        if unsafe { gl.get_parameter_string(glow::VENDOR) }.contains("NVIDIA") {
            mpv.set_property("gpu-hwdec-interop", "cuda")
                .map_err(super::super::mpv_error)?;
        }
        let mut init = sys::mpv_opengl_init_params {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: std::ptr::null_mut(),
        };
        let mut params = [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                sys::MPV_RENDER_API_TYPE_OPENGL.as_ptr().cast_mut(),
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                &mut init,
            ),
            wayland.map_or(END, |display| {
                param(
                    sys::mpv_render_param_type_MPV_RENDER_PARAM_WL_DISPLAY,
                    display,
                )
            }),
            END,
        ];
        let mut raw = std::ptr::null_mut();
        let code = unsafe {
            sys::mpv_render_context_create(&mut raw, mpv.ctx.as_ptr(), params.as_mut_ptr())
        };
        if code < 0 {
            let message = unsafe { CStr::from_ptr(sys::mpv_error_string(code)) };
            bail!(
                "mpv could not start its OpenGL renderer: {}",
                message.to_string_lossy()
            );
        }
        unsafe {
            let context = Arc::as_ptr(&signal).cast_mut().cast();
            sys::mpv_render_context_set_update_callback(raw, Some(on_update), context);
        }
        Ok(Self { raw, signal })
    }

    pub fn has_new_frame(&self) -> bool {
        if !self.signal.frame_ready.swap(false, Ordering::AcqRel) {
            return false;
        }
        let flags = unsafe { sys::mpv_render_context_update(self.raw) };
        flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0
    }

    /// Draws into a framebuffer, where 0 is the window's. `wait` blocks until
    /// the frame is due.
    pub fn draw(&self, fbo: i32, (width, height): (i32, i32), wait: bool) {
        // A window's first row is the bottom one.
        let mut flip = i32::from(fbo == 0);
        let mut fbo = sys::mpv_opengl_fbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut wait = i32::from(wait);
        self.render(&mut [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                &mut fbo,
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                &mut flip,
            ),
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                &mut wait,
            ),
            END,
        ]);
    }

    /// Consumes the current frame without drawing it.
    pub fn skip_frame(&self) {
        let mut skip = 1i32;
        self.render(&mut [
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SKIP_RENDERING,
                &mut skip,
            ),
            END,
        ]);
    }

    fn render(&self, params: &mut [sys::mpv_render_param]) {
        let code = unsafe { sys::mpv_render_context_render(self.raw, params.as_mut_ptr()) };
        if code < 0 {
            eprintln!("mpv render failed ({code})");
        }
    }

    pub fn report_swap(&self) {
        unsafe { sys::mpv_render_context_report_swap(self.raw) };
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // Also stops the update callback.
        unsafe { sys::mpv_render_context_free(self.raw) };
    }
}

const END: sys::mpv_render_param = sys::mpv_render_param {
    type_: 0,
    data: std::ptr::null_mut(),
};

fn param<T>(type_: sys::mpv_render_param_type, data: *mut T) -> sys::mpv_render_param {
    sys::mpv_render_param {
        type_,
        data: data.cast(),
    }
}

unsafe extern "C" fn get_proc_address(_: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe { CStr::from_ptr(name) }
        .to_str()
        .ok()
        .and_then(|name| egl::API.get_proc_address(name))
        .map_or(std::ptr::null_mut(), |function| function as *mut c_void)
}

unsafe extern "C" fn on_update(context: *mut c_void) {
    // SAFETY: RenderContext holds the Arc until mpv drops this callback.
    let signal = unsafe { &*context.cast::<Signal>() };
    signal.frame_ready.store(true, Ordering::Release);
    signal.wake();
}
