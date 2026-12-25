//! Shows mpv in a view below GPUI's controls.
//!
//! mpv's OpenGL render API draws into a `CAOpenGLLayer`, a structure adapted from
//! Harbor (see `THIRD_PARTY_NOTICES.md`). GPUI's view covers the video's, so all
//! mouse input goes to GPUI. Its `NativeView` would have to be an element of the
//! player and takes the mouse for itself.
//!
//! Everything here runs on the main thread. mpv's own thread only asks for the
//! next frame.

// CAOpenGLLayer and CGL are deprecated, but they are still how libmpv's OpenGL
// render API reaches the screen on macOS.
#![allow(deprecated)]

use super::Ready;
use crate::store;
use anyhow::{Context as _, Result, anyhow, bail};
use dispatch2::{DispatchQueue, MainThreadBound};
use gpui::{App, Bounds, Pixels, Window};
use libmpv2::{
    Mpv,
    render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType},
};
use libmpv2_sys as sys;
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly as _, define_class,
    msg_send,
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode};
use objc2_core_foundation::CFTimeInterval;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceExtendedLinearDisplayP3};
use objc2_core_video::CVTimeStamp;
use objc2_foundation::{NSActivityOptions, NSPoint, NSProcessInfo, NSRect, NSSize, ns_string};
use objc2_open_gl::{
    CGLChoosePixelFormat, CGLContextObj, CGLCreateContext, CGLError, CGLPixelFormatAttribute,
    CGLPixelFormatObj, CGLReleaseContext, CGLReleasePixelFormat, CGLRetainContext,
    CGLRetainPixelFormat, CGLSetCurrentContext,
};
use objc2_quartz_core::{CAOpenGLLayer, CATransaction, kCAContentsFormatRGBA16Float};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_char, c_void},
    fs,
    ptr::{self, NonNull},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// mpv draws through its render API. Without the offset it asks for a frame when
/// the frame is due. Otherwise drawing would block the main thread until then.
pub const MPV_OPTIONS: &[(&str, &str)] = &[("vo", "libmpv"), ("video-timing-offset", "0")];

/// mpv's linear output maps 1.0 to SDR reference white, so the screen's headroom
/// times this is the brightest value it can show.
const SDR_WHITE_NITS: f64 = 203.;
/// Every change of the brightness makes mpv rebuild its shaders.
const CHECK_SCREEN_EVERY: Duration = Duration::from_millis(250);

/// mpv's tone mapping divides zero by zero where HDR video is darker than black,
/// which compression noise beside black bars often is. Linear output keeps the
/// NaN, and macOS shows it as white.
const NAN_TO_BLACK: &str = "\
//!HOOK OUTPUT
//!BIND HOOKED
//!DESC NaN to black
vec4 hook() {
    vec4 color = HOOKED_texOff(0);
    if (any(isnan(color)))
        color = vec4(0.0, 0.0, 0.0, 1.0);
    return color;
}
";

const GL_DRAW_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn glGetIntegerv(name: u32, value: *mut i32);
}

pub struct Surface {
    view: Retained<NSView>,
    layer: Retained<VideoLayer>,
    /// Draws the controls, above `view`.
    gpui: Retained<NSView>,
    awake: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
}

impl Surface {
    pub fn new(mpv: Arc<Mpv>, _: Ready, window: &Window, _: &mut App) -> Result<Self> {
        let main = MainThreadMarker::new().context("video needs the main thread")?;
        let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window)?.as_raw()
        else {
            bail!("video needs an AppKit window");
        };
        // SAFETY: GPUI's view lives as long as its window, which is borrowed.
        let gpui = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }
            .context("the window has no view")?;
        let parent = unsafe { gpui.superview() }.context("the window has no content")?;
        let native_window = gpui.window().context("the view has no window")?;

        let (gl, float) = Gl::new()?;
        let layer = VideoLayer::new(gl);
        layer.setOpaque(true);
        layer.setNeedsDisplayOnBoundsChange(true);
        if float {
            layer.setContentsFormat(unsafe { kCAContentsFormatRGBA16Float });
        }
        let renderer = Renderer::new(mpv, &layer, native_window, float, main)?;
        *layer.ivars().renderer.borrow_mut() = Some(renderer);

        // The layer goes in before `setWantsLayer`, so AppKit leaves drawing to
        // it. It has no size until the first `place`.
        let view = NSView::initWithFrame(NSView::alloc(main), NSRect::ZERO);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(&gpui));
        Ok(Self {
            view,
            layer,
            gpui,
            awake: RefCell::new(None),
        })
    }

    pub fn place(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        // AppKit measures from the bottom.
        let area = self.gpui.frame();
        let [left, bottom, width, height] = [
            bounds.left(),
            bounds.bottom(),
            bounds.size.width,
            bounds.size.height,
        ]
        .map(|length| f64::from(f32::from(length)));
        let frame = NSRect::new(
            NSPoint::new(
                area.origin.x + left,
                area.origin.y + area.size.height - bottom,
            ),
            NSSize::new(width, height),
        );
        let scale = f64::from(window.scale_factor());
        if self.view.frame() == frame && self.layer.contentsScale() == scale {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.view.setFrame(frame);
        self.layer.setFrame(self.view.bounds());
        self.layer.setContentsScale(scale);
        self.layer.setNeedsDisplay();
        CATransaction::commit();
    }

    pub fn keep_awake(&self, on: bool) {
        let mut awake = self.awake.borrow_mut();
        if on == awake.is_some() {
            return;
        }
        let process = NSProcessInfo::processInfo();
        match awake.take() {
            Some(activity) => unsafe { process.endActivity(&activity) },
            None => {
                *awake = Some(process.beginActivityWithOptions_reason(
                    NSActivityOptions::UserInitiated | NSActivityOptions::IdleDisplaySleepDisabled,
                    ns_string!("Playing a video"),
                ));
            }
        }
    }
}

impl Surface {
    /// Ends the drawing. Call this before mpv quits, or it waits for the main
    /// thread to draw one more frame while that waits for mpv.
    pub fn stop(&self) {
        let video = self.layer.ivars();
        // mpv frees its GL objects, so their context must be current.
        unsafe { CGLSetCurrentContext(video.gl.context) };
        drop(video.renderer.take());
        unsafe { CGLSetCurrentContext(ptr::null_mut()) };
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.keep_awake(false);
        self.stop();
        self.view.removeFromSuperview();
    }
}

struct Video {
    /// Empty once the surface is gone. Core Animation can keep the layer longer.
    renderer: RefCell<Option<Renderer>>,
    gl: Gl,
}

define_class!(
    // SAFETY: CAOpenGLLayer has no subclassing requirements beyond matching the
    // overridden methods' signatures.
    #[unsafe(super(CAOpenGLLayer))]
    #[name = "ConduitGpuiVideoLayer"]
    #[ivars = Video]
    struct VideoLayer;

    impl VideoLayer {
        #[unsafe(method(drawInCGLContext:pixelFormat:forLayerTime:displayTime:))]
        fn draw(
            &self,
            context: CGLContextObj,
            format: CGLPixelFormatObj,
            layer_time: CFTimeInterval,
            display_time: *const CVTimeStamp,
        ) {
            if let Some(renderer) = &*self.ivars().renderer.borrow() {
                renderer.draw(self);
            }
            // The default implementation flushes the context.
            unsafe {
                let _: () = msg_send![
                    super(self),
                    drawInCGLContext: context,
                    pixelFormat: format,
                    forLayerTime: layer_time,
                    displayTime: display_time
                ];
            }
        }

        #[unsafe(method(copyCGLPixelFormatForDisplayMask:))]
        fn copy_pixel_format(&self, _mask: u32) -> CGLPixelFormatObj {
            unsafe { CGLRetainPixelFormat(self.ivars().gl.format) }
        }

        #[unsafe(method(copyCGLContextForPixelFormat:))]
        fn copy_context(&self, _format: CGLPixelFormatObj) -> CGLContextObj {
            unsafe { CGLRetainContext(self.ivars().gl.context) }
        }
    }
);

impl VideoLayer {
    fn new(gl: Gl) -> Retained<Self> {
        let layer = Self::alloc().set_ivars(Video {
            renderer: RefCell::new(None),
            gl,
        });
        unsafe { msg_send![super(layer), init] }
    }

    /// Draws the frame mpv has ready.
    fn redraw(&self) {
        if let Some(renderer) = &*self.ivars().renderer.borrow() {
            renderer.match_screen(self);
        }
        self.display();
    }
}

/// Whether HDR video keeps its brightness, and the peak mpv maps it to.
#[derive(Clone, Copy, PartialEq)]
enum Output {
    Sdr,
    Hdr { peak_nits: u32 },
}

struct Renderer {
    // Field order is drop order: mpv needs this gone before its last handle.
    render: RenderContext<'static>,
    /// Its own handle, to hear about HDR without waiting for mpv.
    client: Mpv,
    _mpv: Arc<Mpv>,
    window: Retained<NSWindow>,
    /// Float surfaces can hold values above SDR white. 8-bit ones cannot.
    float: bool,
    /// Path of the `NAN_TO_BLACK` shader. Empty when it could not be written.
    nan_to_black: String,
    hdr_video: Cell<bool>,
    output: Cell<Output>,
    checked: Cell<Option<Instant>>,
}

impl Renderer {
    /// `layer`'s context becomes the current one for a moment.
    fn new(
        mpv: Arc<Mpv>,
        layer: &Retained<VideoLayer>,
        window: Retained<NSWindow>,
        float: bool,
        main: MainThreadMarker,
    ) -> Result<Self> {
        let client = mpv
            .create_client(Some("conduit_screen"))
            .map_err(|error| anyhow!("mpv: {error}"))?;
        unsafe {
            sys::mpv_observe_property(
                client.ctx.as_ptr(),
                0,
                c"video-params/gamma".as_ptr(),
                sys::mpv_format_MPV_FORMAT_STRING,
            )
        };
        unsafe { CGLSetCurrentContext(layer.ivars().gl.context) };
        let render = mpv.create_render_context([
            RenderParam::ApiType(RenderParamApiType::OpenGl),
            RenderParam::InitParams(OpenGLInitParams {
                get_proc_address,
                ctx: (),
            }),
        ]);
        unsafe { CGLSetCurrentContext(ptr::null_mut()) };
        let render =
            render.map_err(|error| anyhow!("mpv could not start its OpenGL renderer: {error}"))?;
        // SAFETY: it borrows `mpv`, which this struct keeps and drops later.
        let mut render =
            unsafe { std::mem::transmute::<RenderContext<'_>, RenderContext<'static>>(render) };

        let target = Arc::new((
            MainThreadBound::new(layer.clone(), main),
            AtomicBool::new(false),
        ));
        render.set_update_callback(move || {
            // One request at a time is enough: it draws the latest frame.
            if target.1.swap(true, Ordering::AcqRel) {
                return;
            }
            let target = target.clone();
            DispatchQueue::main().exec_async(move || {
                target.1.store(false, Ordering::Release);
                let main = MainThreadMarker::new().expect("the main queue");
                target.0.get(main).redraw();
            });
        });
        Ok(Self {
            render,
            client,
            _mpv: mpv,
            window,
            float,
            nan_to_black: write_nan_to_black().unwrap_or_else(|error| {
                eprintln!("could not write a shader for HDR video: {error:#}");
                String::new()
            }),
            hdr_video: Cell::new(false),
            output: Cell::new(Output::Sdr),
            checked: Cell::new(None),
        })
    }

    /// Core Animation has made the layer's context current.
    fn draw(&self, layer: &VideoLayer) {
        let size = layer.bounds().size;
        let scale = layer.contentsScale();
        let [width, height] =
            [size.width, size.height].map(|length| (length * scale).round().max(1.) as i32);
        // It has also bound a framebuffer of its own, which changes every frame.
        let mut framebuffer = 0;
        unsafe { glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &mut framebuffer) };
        if let Err(error) = self.render.render::<()>(framebuffer, width, height, true) {
            eprintln!("mpv render failed: {error}");
        }
    }

    /// Shows HDR video brighter than SDR white when the screen can. mpv maps it to
    /// what the screen has to spare right now, in extended linear Display P3, so
    /// macOS does not map it again. Repeated, because that changes with the
    /// brightness setting and with the screen the window is on.
    fn match_screen(&self, layer: &VideoLayer) {
        self.read_events();
        let now = Instant::now();
        if !self.float
            || self
                .checked
                .get()
                .is_some_and(|last| now - last < CHECK_SCREEN_EVERY)
        {
            return;
        }
        self.checked.set(Some(now));
        let screen = self
            .window
            .screen()
            .filter(|screen| screen.maximumPotentialExtendedDynamicRangeColorComponentValue() > 1.);
        let output = match screen {
            Some(screen) if self.hdr_video.get() => {
                let headroom = screen.maximumExtendedDynamicRangeColorComponentValue();
                Output::Hdr {
                    peak_nits: (headroom.max(1.) * SDR_WHITE_NITS).round() as u32,
                }
            }
            _ => Output::Sdr,
        };
        if self.output.replace(output) == output {
            return;
        }
        let (space, transfer, primaries, peak, shaders) = match output {
            Output::Hdr { peak_nits } => (
                CGColorSpace::with_name(Some(unsafe { kCGColorSpaceExtendedLinearDisplayP3 })),
                "linear",
                "display-p3",
                peak_nits.to_string(),
                self.nan_to_black.as_str(),
            ),
            Output::Sdr => (None, "auto", "auto", "auto".to_owned(), ""),
        };
        layer.setWantsExtendedDynamicRangeContent(output != Output::Sdr);
        layer.setColorspace(space.as_deref());
        for (name, value) in [
            ("target-trc", transfer),
            ("target-prim", primaries),
            ("target-peak", &peak),
            ("glsl-shaders", shaders),
        ] {
            super::send(&self.client, 0, "set", &[name, value]);
        }
    }

    fn read_events(&self) {
        loop {
            // SAFETY: the event is valid until the next call.
            let event = unsafe { &*sys::mpv_wait_event(self.client.ctx.as_ptr(), 0.) };
            match event.event_id {
                sys::mpv_event_id_MPV_EVENT_NONE => return,
                sys::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE => {
                    let property = unsafe { &*event.data.cast::<sys::mpv_event_property>() };
                    // It has no value while no video is loaded.
                    let hdr = property.format == sys::mpv_format_MPV_FORMAT_STRING && {
                        let gamma =
                            unsafe { CStr::from_ptr(*property.data.cast::<*const c_char>()) };
                        gamma == c"pq" || gamma == c"hlg"
                    };
                    self.hdr_video.set(hdr);
                    self.checked.set(None);
                }
                _ => {}
            }
        }
    }
}

/// mpv only reads shaders from files.
fn write_nan_to_black() -> Result<String> {
    let folder = store::cache().context("no cache folder")?;
    fs::create_dir_all(&folder)?;
    let path = folder.join("nan-to-black.glsl");
    fs::write(&path, NAN_TO_BLACK)?;
    let path = path.into_os_string().into_string();
    path.map_err(|path| anyhow!("{path:?} is not UTF-8"))
}

/// An OpenGL context and its format.
struct Gl {
    format: CGLPixelFormatObj,
    context: CGLContextObj,
}

impl Gl {
    /// Also returns whether it draws in 16-bit float.
    fn new() -> Result<(Self, bool)> {
        const PROFILE: u32 = 99;
        const CORE_3_2: u32 = 0x3200;
        const ACCELERATED: u32 = 73;
        const DOUBLE_BUFFER: u32 = 5;
        const COLOR_SIZE: u32 = 8;
        const COLOR_FLOAT: u32 = 58;
        const ALLOW_OFFLINE_RENDERERS: u32 = 96;
        const COMMON: [u32; 5] = [
            PROFILE,
            CORE_3_2,
            ACCELERATED,
            DOUBLE_BUFFER,
            ALLOW_OFFLINE_RENDERERS,
        ];
        // Float is for HDR, and keeps 10-bit video from banding. Some GPUs refuse.
        let color: [(&[u32], bool); 2] = [
            (&[COLOR_SIZE, 64, COLOR_FLOAT], true),
            (&[COLOR_SIZE, 24], false),
        ];
        for (color, float) in color {
            let mut attributes: Vec<_> = COMMON
                .iter()
                .chain(color)
                .chain(&[0])
                .map(|&attribute| CGLPixelFormatAttribute(attribute))
                .collect();
            let mut format = ptr::null_mut();
            let mut context = ptr::null_mut();
            unsafe {
                let error = CGLChoosePixelFormat(
                    NonNull::from(&mut attributes[0]),
                    NonNull::from(&mut format),
                    NonNull::from(&mut 0),
                );
                if error != CGLError::NoError || format.is_null() {
                    continue;
                }
                CGLCreateContext(format, ptr::null_mut(), NonNull::from(&mut context));
                if context.is_null() {
                    CGLReleasePixelFormat(format);
                    continue;
                }
            }
            return Ok((Self { format, context }, float));
        }
        bail!("could not start OpenGL")
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        unsafe {
            CGLReleaseContext(self.context);
            CGLReleasePixelFormat(self.format);
        }
    }
}

fn get_proc_address(_: &(), name: &str) -> *mut c_void {
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    CString::new(name).map_or(ptr::null_mut(), |name| unsafe {
        dlsym(RTLD_DEFAULT, name.as_ptr())
    })
}
