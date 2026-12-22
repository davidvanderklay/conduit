//! Shows mpv in an X11 window by painting every frame with GPUI.
//!
//! Nothing can sit below an X11 window's content without a compositor, which
//! many window managers do not have. So mpv draws off screen, and the finished
//! picture goes through memory to GPUI. This costs more than Wayland's
//! subsurface but works everywhere.

use super::{
    awake::Awake,
    render::{HIDDEN_AFTER, RenderContext, Signal},
};
use anyhow::{Context as _, Result, anyhow};
use glow::HasContext as _;
use gpui::{App, Bounds, Corners, Pixels, RenderImage, Window, fill};
use khronos_egl as egl;
use libmpv2::Mpv;
use parking_lot::Mutex;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{cell::RefCell, rc::Rc, sync::Arc, thread::JoinHandle, time::Instant};

pub struct Surface {
    shared: Arc<Shared>,
    renderer: Option<JoinHandle<()>>,
    /// The frame GPUI painted last.
    shown: Rc<RefCell<Option<Arc<RenderImage>>>>,
    awake: Awake,
}

/// Written by the GPUI thread, read by the render thread, except for `frame`.
struct Shared {
    signal: Arc<Signal>,
    /// In physical pixels.
    size: Mutex<Option<(i32, i32)>>,
    /// Drawn, and not yet taken by GPUI.
    frame: Mutex<Option<Arc<RenderImage>>>,
    frame_drawn: async_channel::Sender<()>,
}

impl Surface {
    pub fn new(mpv: Arc<Mpv>, window: &Window, cx: &mut App) -> Result<Self> {
        let (frame_drawn, frames) = async_channel::bounded(1);
        let shared = Arc::new(Shared {
            signal: Arc::new(Signal::new()?),
            size: Mutex::new(None),
            frame: Mutex::new(None),
            frame_drawn,
        });
        // mpv cannot load a video until its render context exists.
        let (ready, started) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("mpv-render".into())
            .spawn({
                let shared = shared.clone();
                move || run(&mpv, &shared, &ready)
            })?;
        started.recv().context("the video renderer stopped")??;

        let shown = Rc::new(RefCell::new(None));
        window
            .spawn(cx, {
                let shown = shown.clone();
                async move |cx| {
                    while frames.recv().await.is_ok() {
                        if cx.update(|window, _| window.refresh()).is_err() {
                            return;
                        }
                    }
                    // The video is over. GPUI keeps a picture until it is told.
                    let _ = cx.update(|window, _| {
                        if let Some(last) = shown.take() {
                            let _ = window.drop_image(last);
                        }
                    });
                }
            })
            .detach();
        Ok(Self {
            shared,
            renderer: Some(thread),
            shown,
            awake: Awake::new(),
        })
    }

    pub fn keep_awake(&self, on: bool) {
        self.awake.set(on);
    }

    pub fn place(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let scale = window.scale_factor();
        let pixels = |length: Pixels| ((f32::from(length) * scale).round() as i32).max(1);
        let size = (pixels(bounds.size.width), pixels(bounds.size.height));
        if self.shared.size.lock().replace(size) != Some(size) {
            self.shared.signal.wake();
        }
        let mut shown = self.shown.borrow_mut();
        let next = self.shared.frame.lock().take();
        if let Some(next) = next {
            if let Some(last) = shown.replace(next) {
                let _ = window.drop_image(last);
            }
            self.shared.signal.wake();
        }
        window.paint_quad(fill(bounds, gpui::black()));
        if let Some(frame) = &*shown {
            let corners = Corners::default();
            let painted = window.paint_image(bounds, bounds, corners, frame.clone(), 0, false);
            if let Err(error) = painted {
                eprintln!("could not paint the video: {error:#}");
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.shared.signal.stop();
        if let Some(renderer) = self.renderer.take() {
            let _ = renderer.join();
        }
    }
}

fn run(mpv: &Mpv, shared: &Shared, ready: &std::sync::mpsc::Sender<Result<()>>) {
    let started = Gl::new().and_then(|gl| {
        let render = RenderContext::new(mpv, None, shared.signal.clone())?;
        Ok((gl, render))
    });
    match started {
        Ok((mut gl, render)) => {
            let _ = ready.send(Ok(()));
            if let Err(error) = render_loop(shared, &mut gl, &render) {
                eprintln!("video renderer stopped: {error:#}");
            }
            // mpv frees its GL objects while the context is still current.
            drop(render);
        }
        Err(error) => {
            let _ = ready.send(Err(error));
        }
    }
}

fn render_loop(shared: &Shared, gl: &mut Gl, render: &RenderContext) -> Result<()> {
    let signal = &shared.signal;
    let mut last_drawn = Instant::now();
    let mut drawn_size = None;
    // Set when mpv has a new frame.
    let mut dirty = false;
    let (mut drawn, mut skipped) = (0, 0);
    loop {
        // While a frame waits on a hidden window, wake up to skip it.
        let timeout = dirty.then(|| Timespec {
            tv_sec: 0,
            tv_nsec: HIDDEN_AFTER.as_nanos() as i64,
        });
        let mut fds = [PollFd::from_borrowed_fd(signal.fd(), PollFlags::IN)];
        match poll(&mut fds, timeout.as_ref()) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
        signal.clear();
        if signal.stopped() {
            if std::env::var_os("CONDUIT_GPUI_STATS").is_some() {
                eprintln!("video stats: {drawn} drawn, {skipped} skipped");
            }
            return Ok(());
        }
        dirty |= render.has_new_frame();

        let Some(size) = *shared.size.lock() else {
            continue;
        };
        let resized = drawn_size != Some(size);
        if !dirty && !resized {
            continue;
        }
        // One frame at a time. A resize goes ahead at once.
        if shared.frame.lock().is_some() && !resized {
            if last_drawn.elapsed() > HIDDEN_AFTER {
                render.skip_frame();
                skipped += 1;
                dirty = false;
            }
            continue;
        }
        if resized {
            gl.resize(size)?;
            drawn_size = Some(size);
        }
        // Blocks until the frame is due, unless a resize is waiting for it.
        render.draw(gl.framebuffer_name(), size, !resized);
        let frame = gl.read(size)?;
        *shared.frame.lock() = Some(frame);
        // A full channel already asks GPUI to paint.
        let _ = shared.frame_drawn.try_send(());
        render.report_swap();
        last_drawn = Instant::now();
        drawn += 1;
        dirty = false;
    }
}

/// An OpenGL context without a window, with one texture to draw into. Made,
/// used and dropped on the same thread.
struct Gl {
    display: egl::Display,
    context: egl::Context,
    gl: glow::Context,
    framebuffer: glow::Framebuffer,
    texture: glow::Texture,
}

impl Gl {
    fn new() -> Result<Self> {
        const PLATFORM_X11: egl::Enum = 0x31D5;
        // EGL opens its own connection to the X server. It is shared by every
        // user of this display, so it is never terminated.
        let display = unsafe {
            egl::API.get_platform_display(PLATFORM_X11, egl::DEFAULT_DISPLAY, &[egl::ATTRIB_NONE])
        }?;
        egl::API.initialize(display)?;
        egl::API.bind_api(egl::OPENGL_API)?;
        let attributes = [
            egl::SURFACE_TYPE,
            egl::PBUFFER_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_BIT,
            egl::NONE,
        ];
        let config = egl::API
            .choose_first_config(display, &attributes)?
            .context("no OpenGL configuration")?;
        let context = egl::API.create_context(display, config, None, &[egl::NONE])?;
        egl::API.make_current(display, None, None, Some(context))?;
        // SAFETY: the context is current, here and wherever `gl` is used.
        unsafe {
            let gl = glow::Context::from_loader_function(|name| {
                egl::API
                    .get_proc_address(name)
                    .map_or(std::ptr::null(), |function| function as *const _)
            });
            let framebuffer = gl.create_framebuffer().map_err(|error| anyhow!(error))?;
            let texture = gl.create_texture().map_err(|error| anyhow!(error))?;
            Ok(Self {
                display,
                context,
                gl,
                framebuffer,
                texture,
            })
        }
    }

    fn framebuffer_name(&self) -> i32 {
        self.framebuffer.0.get() as i32
    }

    fn resize(&self, (width, height): (i32, i32)) -> Result<()> {
        let gl = &self.gl;
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                width,
                height,
                0,
                glow::BGRA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(self.texture),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            anyhow::ensure!(
                status == glow::FRAMEBUFFER_COMPLETE,
                "no off-screen picture of {width}×{height} ({status:#x})"
            );
        }
        Ok(())
    }

    /// Copies the picture into memory, in GPUI's order of colors.
    fn read(&self, (width, height): (i32, i32)) -> Result<Arc<RenderImage>> {
        let mut pixels = vec![0; width as usize * height as usize * 4];
        let gl = &self.gl;
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.read_pixels(
                0,
                0,
                width,
                height,
                glow::BGRA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut pixels)),
            );
        }
        let buffer = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
            .context("a video frame has the wrong size")?;
        Ok(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        unsafe {
            self.gl.delete_framebuffer(self.framebuffer);
            self.gl.delete_texture(self.texture);
        }
        let _ = egl::API.make_current(self.display, None, None, None);
        let _ = egl::API.destroy_context(self.display, self.context);
    }
}
