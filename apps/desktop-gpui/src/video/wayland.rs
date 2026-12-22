//! Draws mpv into a Wayland subsurface below the GPUI window's own surface.
//!
//! GPUI hands out its `wl_display` and `wl_surface` through raw-window-handle,
//! so this needs no change to GPUI. Two surfaces sit below the window:
//!
//! - `video`: mpv's OpenGL output. It commits on its own schedule, except while
//!   the window resizes: then each frame waits for the window's commit.
//! - `backdrop`: one black pixel stretched over the video area. It resizes in
//!   the same commit as the window, so the desktop never shows through while
//!   the video catches up.

use anyhow::{Context as _, Result, bail};
use gpui::{Bounds, Pixels, Window};
use khronos_egl as egl;
use libmpv2::Mpv;
use libmpv2_sys as sys;
use parking_lot::{Condvar, Mutex};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll},
    fd::OwnedFd,
};
use std::{
    cell::RefCell,
    ffi::{CStr, c_char, c_void},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_callback, wl_compositor::WlCompositor, wl_registry, wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface, wl_surface::WlSurface,
    },
};
use wayland_egl::WlEglSurface;
use wayland_protocols::wp::{
    idle_inhibit::zv1::client::{
        zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
        zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
    },
    presentation_time::client::{
        wp_presentation::WpPresentation,
        wp_presentation_feedback::{self, WpPresentationFeedback},
    },
    single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

/// How long a frame may wait for the compositor before the window counts as
/// hidden. mpv then skips drawing but keeps time.
const HIDDEN_AFTER: Duration = Duration::from_millis(150);

/// How long a resize may hold up GPUI while mpv draws at the new size.
const RESIZE_WAIT: Duration = Duration::from_millis(30);

/// mpv draws through its render API.
pub const MPV_OPTIONS: &[(&str, &str)] = &[("vo", "libmpv")];

pub struct Surface {
    shared: Arc<Shared>,
    renderer: Option<JoinHandle<()>>,
    connection: Connection,
    video: Layer,
    backdrop: Layer,
    awake: Awake,
}

/// Keeps the screen on while the window can be seen.
struct Awake {
    /// Not every compositor has it.
    manager: Option<ZwpIdleInhibitManagerV1>,
    window: WlSurface,
    queue: QueueHandle<State>,
    inhibitor: RefCell<Option<ZwpIdleInhibitorV1>>,
}

/// A surface below the window, with its position and size.
struct Layer {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
}

impl Layer {
    fn destroy(&self) {
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    logical: (i32, i32),
    physical: (i32, i32),
}

/// Written by the GPUI thread and mpv, read by the render thread.
struct Shared {
    geometry: Mutex<Option<Geometry>>,
    /// The size of the last frame drawn.
    drawn: Mutex<Option<Geometry>>,
    drawn_changed: Condvar,
    frame_ready: AtomicBool,
    stop: AtomicBool,
    wake: OwnedFd,
}

impl Shared {
    fn wake(&self) {
        let _ = rustix::io::write(&self.wake, &1u64.to_ne_bytes());
    }
}

/// Render-thread state driven by Wayland events.
#[derive(Default)]
struct State {
    awaiting_frame: bool,
    stats: Stats,
}

/// Presentation results, counted when `CONDUIT_GPUI_STATS` is set.
#[derive(Debug, Default)]
struct Stats {
    presented: u32,
    discarded: u32,
    skipped: u32,
}

impl Surface {
    pub fn new(mpv: Arc<Mpv>, window: &Window) -> Result<Self> {
        let RawDisplayHandle::Wayland(display) = window.display_handle()?.as_raw() else {
            bail!("video needs a Wayland session");
        };
        let RawWindowHandle::Wayland(parent) = HasWindowHandle::window_handle(window)?.as_raw()
        else {
            bail!("video needs a Wayland window");
        };

        // SAFETY: GPUI keeps the display open for the life of the app and the
        // window's surface alive while it paints.
        let connection = Connection::from_backend(unsafe {
            Backend::from_foreign_display(display.display.as_ptr().cast())
        });
        let parent =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), parent.surface.as_ptr().cast()) }?;
        let parent = WlSurface::from_id(&connection, parent)?;

        let (globals, queue) = registry_queue_init::<State>(&connection)?;
        let qh = queue.handle();
        let compositor: WlCompositor = globals.bind(&qh, 1..=6, ())?;
        let subcompositor: WlSubcompositor = globals.bind(&qh, 1..=1, ())?;
        let viewporter: WpViewporter = globals.bind(&qh, 1..=1, ())?;
        let pixels: WpSinglePixelBufferManagerV1 = globals.bind(&qh, 1..=1, ())?;
        let presentation = std::env::var_os("CONDUIT_GPUI_STATS")
            .and_then(|_| globals.bind::<WpPresentation, _, _>(&qh, 1..=1, ()).ok());

        let layer = |below: &WlSurface| {
            let surface = compositor.create_surface(&qh, ());
            let subsurface = subcompositor.get_subsurface(&surface, &parent, &qh, ());
            subsurface.place_below(below);
            // Clicks belong to the GPUI window.
            let empty = compositor.create_region(&qh, ());
            surface.set_input_region(Some(&empty));
            empty.destroy();
            let viewport = viewporter.get_viewport(&surface, &qh, ());
            Layer {
                surface,
                subsurface,
                viewport,
            }
        };
        let video = layer(&parent);
        video.subsurface.set_desync();
        let backdrop = layer(&video.surface);
        let black = pixels.create_u32_rgba_buffer(0, 0, 0, u32::MAX, &qh, ());
        backdrop.surface.attach(Some(&black), 0, 0);

        let awake = Awake {
            manager: globals.bind(&qh, 1..=1, ()).ok(),
            window: parent.clone(),
            queue: qh.clone(),
            inhibitor: RefCell::new(None),
        };

        let shared = Arc::new(Shared {
            geometry: Mutex::new(None),
            drawn: Mutex::new(None),
            drawn_changed: Condvar::new(),
            frame_ready: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            wake: eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?,
        });

        let renderer = Renderer {
            mpv,
            shared: shared.clone(),
            connection: connection.clone(),
            display: display.display.as_ptr(),
            surface: video.surface.clone(),
            viewport: video.viewport.clone(),
            presentation,
        };
        // mpv cannot load a video until its render context exists.
        let (ready, started) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("mpv-render".into())
            .spawn(move || renderer.run(queue, &ready))?;
        started.recv().context("the video renderer stopped")??;

        Ok(Self {
            shared,
            renderer: Some(thread),
            connection,
            video,
            backdrop,
            awake,
        })
    }

    pub fn keep_awake(&self, on: bool) {
        let Awake {
            manager,
            window,
            queue,
            inhibitor,
        } = &self.awake;
        let mut inhibitor = inhibitor.borrow_mut();
        if on == inhibitor.is_some() {
            return;
        }
        match inhibitor.take() {
            Some(inhibitor) => inhibitor.destroy(),
            None => {
                *inhibitor = manager
                    .as_ref()
                    .map(|manager| manager.create_inhibitor(window, queue, ()));
            }
        }
        let _ = self.connection.flush();
    }

    pub fn place(&self, bounds: Bounds<Pixels>, window: &Window) {
        let scale = window.scale_factor();
        let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let geometry = Geometry {
            logical: (
                (width.round() as i32).max(1),
                (height.round() as i32).max(1),
            ),
            physical: (
                ((width * scale).round() as i32).max(1),
                ((height * scale).round() as i32).max(1),
            ),
        };
        for layer in [&self.video, &self.backdrop] {
            layer
                .subsurface
                .set_position(x.round() as i32, y.round() as i32);
        }
        let previous = self.shared.geometry.lock().replace(geometry);
        if previous == Some(geometry) {
            return;
        }
        self.backdrop
            .viewport
            .set_destination(geometry.logical.0, geometry.logical.1);
        self.backdrop
            .surface
            .damage_buffer(0, 0, i32::MAX, i32::MAX);
        self.backdrop.surface.commit();
        if previous.is_none() {
            return self.shared.wake();
        }

        // Hold the video at the new size until GPUI commits this frame, so both
        // change together.
        self.video.subsurface.set_sync();
        self.shared.wake();
        let mut drawn = self.shared.drawn.lock();
        self.shared.drawn_changed.wait_while_for(
            &mut drawn,
            |drawn| *drawn != Some(geometry),
            RESIZE_WAIT,
        );
        let subsurface = self.video.subsurface.clone();
        window.on_next_frame(move |_, _| subsurface.set_desync());
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.wake();
        if let Some(renderer) = self.renderer.take() {
            let _ = renderer.join();
        }
        self.keep_awake(false);
        if let Some(manager) = &self.awake.manager {
            manager.destroy();
        }
        self.video.destroy();
        self.backdrop.destroy();
        let _ = self.connection.flush();
    }
}

struct Renderer {
    mpv: Arc<Mpv>,
    shared: Arc<Shared>,
    connection: Connection,
    display: *mut c_void,
    surface: WlSurface,
    viewport: WpViewport,
    presentation: Option<WpPresentation>,
}

// SAFETY: the raw display pointer is only passed to EGL, which allows any thread.
unsafe impl Send for Renderer {}

/// EGL objects, destroyed on the thread that made them.
struct Gl {
    display: egl::Display,
    context: egl::Context,
    config: egl::Config,
}

/// The window mpv draws into. It exists once the video area has a size.
struct Target {
    window: WlEglSurface,
    surface: egl::Surface,
    geometry: Geometry,
}

impl Renderer {
    fn run(self, mut queue: EventQueue<State>, ready: &std::sync::mpsc::Sender<Result<()>>) {
        let started = self.start_gl().and_then(|gl| {
            let render = RenderContext::new(&self.mpv, self.display, self.shared.clone())?;
            Ok((gl, render))
        });
        let (gl, render) = match started {
            Ok(started) => started,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        let _ = ready.send(Ok(()));

        let mut target = None;
        if let Err(error) = self.render_loop(&gl, &render, &mut queue, &mut target) {
            eprintln!("video renderer stopped: {error:#}");
        }

        // mpv frees its GL objects here, so the context must still be current.
        drop(render);
        let _ = egl::API.make_current(gl.display, None, None, None);
        if let Some(target) = target {
            let _ = egl::API.destroy_surface(gl.display, target.surface);
        }
        let _ = egl::API.destroy_context(gl.display, gl.context);
    }

    fn start_gl(&self) -> Result<Gl> {
        const PLATFORM_WAYLAND: egl::Enum = 0x31D8;
        // The display is shared by every EGL user of this connection, so it is
        // never terminated.
        let display = unsafe {
            egl::API.get_platform_display(PLATFORM_WAYLAND, self.display, &[egl::ATTRIB_NONE])
        }?;
        egl::API.initialize(display)?;
        egl::API.bind_api(egl::OPENGL_API)?;

        let attributes = [
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::NONE,
        ];
        let mut configs = Vec::with_capacity(64);
        egl::API.choose_config(display, &attributes, &mut configs)?;
        // Without alpha the compositor can treat the video as opaque.
        let config = configs
            .into_iter()
            .find(|config| {
                let size = |name| {
                    egl::API
                        .get_config_attrib(display, *config, name)
                        .unwrap_or(-1)
                };
                size(egl::RED_SIZE) == 8 && size(egl::ALPHA_SIZE) == 0
            })
            .context("no opaque 8-bit EGL configuration")?;
        let context = egl::API.create_context(display, config, None, &[egl::NONE])?;
        egl::API.make_current(display, None, None, Some(context))?;
        Ok(Gl {
            display,
            context,
            config,
        })
    }

    fn render_loop(
        &self,
        gl: &Gl,
        render: &RenderContext,
        queue: &mut EventQueue<State>,
        target: &mut Option<Target>,
    ) -> Result<()> {
        let mut state = State::default();
        let mut last_swap = Instant::now();
        // Set when mpv has a new frame or the size changed.
        let mut dirty = false;
        loop {
            self.wait_for_events(queue, &mut state, dirty)?;
            if self.shared.stop.load(Ordering::Acquire) {
                if self.presentation.is_some() {
                    eprintln!("video stats: {:?}", state.stats);
                }
                return Ok(());
            }
            let new_frame =
                self.shared.frame_ready.swap(false, Ordering::AcqRel) && render.has_new_frame();
            dirty |= new_frame;

            let Some(geometry) = *self.shared.geometry.lock() else {
                continue;
            };
            let resized = target
                .as_ref()
                .is_none_or(|target| target.geometry != geometry);
            if !dirty && !resized {
                continue;
            }
            // One frame per compositor cycle. A resize goes ahead at once.
            if state.awaiting_frame && !resized {
                if last_swap.elapsed() > HIDDEN_AFTER {
                    render.skip_frame();
                    state.stats.skipped += 1;
                    dirty = false;
                }
                continue;
            }

            let target = match target {
                Some(target) => {
                    if resized {
                        let (width, height) = geometry.physical;
                        target.window.resize(width, height, 0, 0);
                        target.geometry = geometry;
                    }
                    target
                }
                None => target.insert(self.create_target(gl, geometry)?),
            };
            if resized {
                self.viewport
                    .set_destination(geometry.logical.0, geometry.logical.1);
            }
            // Blocks until the frame is due, unless a resize is waiting for it.
            render.draw(geometry.physical, !resized);

            // Both requests attach to the commit inside swap_buffers.
            let qh = queue.handle();
            self.surface.frame(&qh, ());
            if let Some(presentation) = &self.presentation {
                presentation.feedback(&self.surface, &qh, ());
            }
            egl::API.swap_buffers(gl.display, target.surface)?;
            render.report_swap();
            state.awaiting_frame = true;
            last_swap = Instant::now();
            dirty = false;
            if resized {
                *self.shared.drawn.lock() = Some(geometry);
                self.shared.drawn_changed.notify_one();
            }
        }
    }

    fn create_target(&self, gl: &Gl, geometry: Geometry) -> Result<Target> {
        let (width, height) = geometry.physical;
        let window = WlEglSurface::new(self.surface.id(), width, height)?;
        let surface = unsafe {
            egl::API.create_window_surface(gl.display, gl.config, window.ptr().cast_mut(), None)
        }?;
        egl::API.make_current(gl.display, Some(surface), Some(surface), Some(gl.context))?;
        // The context was first current without a surface, which leaves its
        // draw buffer at GL_NONE and would discard everything mpv draws.
        const GL_BACK: u32 = 0x0405;
        let draw_buffer = egl::API
            .get_proc_address("glDrawBuffer")
            .context("no glDrawBuffer")?;
        // SAFETY: this is glDrawBuffer's signature, and the context is current.
        unsafe {
            std::mem::transmute::<extern "system" fn(), extern "system" fn(u32)>(draw_buffer)(
                GL_BACK,
            )
        };
        // Frame callbacks pace the loop. A blocking swap would hang while hidden.
        egl::API.swap_interval(gl.display, 0)?;
        Ok(Target {
            window,
            surface,
            geometry,
        })
    }

    /// Sleeps until mpv, the GPUI thread or the compositor has something new.
    fn wait_for_events(
        &self,
        queue: &mut EventQueue<State>,
        state: &mut State,
        frame_waiting: bool,
    ) -> Result<()> {
        if queue.dispatch_pending(state)? > 0 {
            return Ok(());
        }
        self.connection.flush()?;
        let Some(guard) = queue.prepare_read() else {
            return Ok(());
        };
        // While a frame waits on a hidden window, wake up to skip it.
        let timeout = frame_waiting.then(|| Timespec {
            tv_sec: 0,
            tv_nsec: HIDDEN_AFTER.as_nanos() as i64,
        });
        let (display_ready, woken) = {
            let mut fds = [
                PollFd::from_borrowed_fd(guard.connection_fd(), PollFlags::IN),
                PollFd::new(&self.shared.wake, PollFlags::IN),
            ];
            match poll(&mut fds, timeout.as_ref()) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
            (!fds[0].revents().is_empty(), !fds[1].revents().is_empty())
        };
        if woken {
            let _ = rustix::io::read(&self.shared.wake, &mut [0u8; 8]);
        }
        if display_ready {
            match guard.read() {
                Ok(_) => {}
                // The GPUI thread read the events first.
                Err(wayland_client::backend::WaylandError::Io(error))
                    if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error.into()),
            }
        }
        queue.dispatch_pending(state)?;
        Ok(())
    }
}

/// mpv's OpenGL renderer. libmpv2's wrapper cannot skip frames, so this calls
/// the C API. Must be used and dropped with the GL context current.
struct RenderContext {
    raw: *mut sys::mpv_render_context,
    /// Referenced by mpv's update callback.
    _shared: Arc<Shared>,
}

impl RenderContext {
    fn new(mpv: &Mpv, display: *mut c_void, shared: Arc<Shared>) -> Result<Self> {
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
            // Lets VA-API share decoded frames on Intel and AMD.
            param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_WL_DISPLAY,
                display,
            ),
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
            let context = Arc::as_ptr(&shared).cast_mut().cast();
            sys::mpv_render_context_set_update_callback(raw, Some(on_update), context);
        }
        Ok(Self {
            raw,
            _shared: shared,
        })
    }

    fn has_new_frame(&self) -> bool {
        let flags = unsafe { sys::mpv_render_context_update(self.raw) };
        flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0
    }

    fn draw(&self, (width, height): (i32, i32), wait: bool) {
        let mut fbo = sys::mpv_opengl_fbo {
            fbo: 0,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip = 1i32;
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
    fn skip_frame(&self) {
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

    fn report_swap(&self) {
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
    let shared = unsafe { &*context.cast::<Shared>() };
    shared.frame_ready.store(true, Ordering::Release);
    shared.wake();
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.awaiting_frame = false;
    }
}

impl Dispatch<WpPresentationFeedback, ()> for State {
    fn event(
        state: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented { .. } => state.stats.presented += 1,
            wp_presentation_feedback::Event::Discarded => state.stats.discarded += 1,
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlSubcompositor);
delegate_noop!(State: WlSubsurface);
delegate_noop!(State: WpViewporter);
delegate_noop!(State: WpViewport);
delegate_noop!(State: WpSinglePixelBufferManagerV1);
delegate_noop!(State: ZwpIdleInhibitManagerV1);
delegate_noop!(State: ZwpIdleInhibitorV1);
delegate_noop!(State: ignore WpPresentation);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore wayland_client::protocol::wl_region::WlRegion);
delegate_noop!(State: ignore wayland_client::protocol::wl_buffer::WlBuffer);
