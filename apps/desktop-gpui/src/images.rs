//! Artwork from the network, decoded at the size it is shown.
//!
//! GPUI's own image cache keeps every image at full size until its view goes
//! away. A poster wall needs downscaling and a memory limit.

use crate::api;
use anyhow::Result;
use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use gpui::{
    App, Bounds, Element, ElementId, Global, GlobalElementId, ImageCacheError, ImageSource, Img,
    InspectorElementId, LayoutId, ObjectFit, Pixels, Point, Refineable as _, RenderImage,
    SharedString, Style, StyleRefinement, Styled, StyledImage as _, Window, img, px,
};
use image::{DynamicImage, Frame, RgbaImage};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// Decoded pixels to keep besides those on screen. A 4K window full of posters
/// needs about 40 MB.
const MEMORY_LIMIT: usize = 96 << 20;

/// How far outside the window artwork loads, so that it is there when scrolled
/// to. Browsers use the same distance for lazy images.
const LOAD_AHEAD: Pixels = px(1250.);

/// How long a picture's size must hold before it loads again at that size.
const RESIZE_PAUSE: Duration = Duration::from_millis(150);

/// Pictures of one frame are asked for within this time.
const ONE_FRAME: Duration = Duration::from_millis(50);

pub struct Images {
    entries: HashMap<Key, Entry>,
    bytes: usize,
    /// When any picture was last asked for.
    last_used: Instant,
}

impl Default for Images {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            last_used: Instant::now(),
        }
    }
}

impl Global for Images {}

impl Images {
    /// Whether the last frame asked for this entry.
    fn in_use(&self, entry: &Entry) -> bool {
        self.last_used.duration_since(entry.last_used) < ONE_FRAME
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    url: SharedString,
    /// In physical pixels.
    size: (u32, u32),
    fit: Fit,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Fit {
    /// Fills the space, and is cropped.
    Cover,
    /// Is seen whole.
    Contain,
    /// The same at the bottom left, and white if it is too dark to read.
    Title,
}

struct Entry {
    image: State,
    last_used: Instant,
}

#[derive(Clone)]
enum State {
    /// With the same picture at another size, to show meanwhile.
    Loading(Option<Arc<RenderImage>>),
    Failed,
    Ready(Arc<RenderImage>),
}

/// An image that fills `width` by `height` logical pixels, cropped to fit. It
/// loads once it is near the window.
pub fn artwork(url: impl Into<SharedString>, size: (f32, f32)) -> Artwork {
    Artwork {
        url: url.into(),
        size,
        fit: Fit::Cover,
        style: StyleRefinement::default(),
    }
}

/// A title's logo, at the bottom left of `width` by `height` logical pixels.
pub fn title_logo(url: impl Into<SharedString>, size: (f32, f32)) -> Artwork {
    Artwork {
        fit: Fit::Title,
        ..artwork(url, size).w(px(size.0)).h(px(size.1))
    }
}

/// An image of at most `width` by `height` logical pixels, never cropped.
pub fn logo(url: impl Into<SharedString>, size: (f32, f32)) -> Img {
    let url = url.into();
    let source = move |window: &mut Window, cx: &mut App| match load(
        Key::new(url.clone(), size, Fit::Contain, window),
        false,
        window,
        cx,
    ) {
        State::Loading(other_size) => other_size.map(Ok),
        State::Failed => Some(Err(ImageCacheError::Asset("not available".into()))),
        State::Ready(image) => Some(Ok(image)),
    };
    // Without a ratio of its own, a tall image grows past the height it is given.
    img(ImageSource::Custom(Arc::new(source)))
        .object_fit(ObjectFit::Contain)
        .aspect_ratio(size.0 / size.1)
}

/// Whether an image turned out not to be available, at any size.
pub fn failed(url: &str, cx: &App) -> bool {
    cx.try_global::<Images>().is_some_and(|images| {
        let mut entries = images.entries.iter();
        entries.any(|(key, entry)| key.url == url && matches!(entry.image, State::Failed))
    })
}

/// GPUI's own image element loads and keeps every picture of a page, however
/// far away it is.
pub struct Artwork {
    url: SharedString,
    size: (f32, f32),
    fit: Fit,
    style: StyleRefinement,
}

impl Artwork {
    pub fn is_ready(&self, cx: &App) -> bool {
        cx.try_global::<Images>().is_some_and(|images| {
            let mut entries = images.entries.iter();
            entries.any(|(key, entry)| {
                key.url == self.url && key.fit == self.fit && matches!(entry.image, State::Ready(_))
            })
        })
    }

    pub fn failed(&self, cx: &App) -> bool {
        failed(&self.url, cx)
    }

    /// Loads it before it is shown.
    pub fn preload(self, window: &mut Window, cx: &mut App) {
        let key = Key::new(self.url, self.size, self.fit, window);
        load(key, true, window, cx);
    }
}

impl Styled for Artwork {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for Artwork {
    type RequestLayoutState = Style;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Style) {
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style.clone(), [], cx), style)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Style,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        style: &mut Style,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let near = Bounds::new(Point::default(), window.viewport_size()).dilate(LOAD_AHEAD);
        if !bounds.intersects(&near) {
            return;
        }
        let key = Key::new(self.url.clone(), self.size, self.fit, window);
        let (State::Ready(image) | State::Loading(Some(image))) = load(key, false, window, cx)
        else {
            return;
        };
        // Painting puts it in graphics memory.
        if !bounds.intersects(&window.content_mask().bounds) {
            return;
        }
        style.paint(bounds, window, cx, |window, _| {
            let corners = style.corner_radii.to_pixels(window.rem_size());
            let picture = if self.fit == Fit::Title {
                let mut picture = ObjectFit::Contain.get_bounds(bounds, image.size(0));
                picture.origin.x = bounds.left();
                picture.origin.y = bounds.bottom() - picture.size.height;
                picture
            } else {
                ObjectFit::Cover.get_bounds(bounds, image.size(0))
            };
            if let Err(error) = window.paint_image(bounds, picture, corners, image, 0, false) {
                eprintln!("could not paint {}: {error:#}", self.url);
            }
        });
    }
}

impl Key {
    fn new(url: SharedString, size: (f32, f32), fit: Fit, window: &Window) -> Self {
        let pixels = |length: f32| (length * window.scale_factor()).round() as u32;
        Self {
            url,
            size: (pixels(size.0), pixels(size.1)),
            fit,
        }
    }
}

/// `ahead` is for a picture that is not on screen yet.
fn load(key: Key, ahead: bool, window: &mut Window, cx: &mut App) -> State {
    let images = cx.default_global::<Images>();
    let now = Instant::now();
    images.last_used = now;
    if let Some(entry) = images.entries.get_mut(&key) {
        entry.last_used = now;
        return entry.image.clone();
    }
    let other_size = images.entries.iter().find_map(|(other, entry)| {
        let State::Ready(image) = &entry.image else {
            return None;
        };
        (other.url == key.url && other.fit == key.fit).then(|| image.clone())
    });
    let resizing = other_size.is_some() && !ahead;
    let state = State::Loading(other_size);
    let entry = Entry {
        image: state.clone(),
        last_used: now,
    };
    images.entries.insert(key.clone(), entry);

    window
        .spawn(cx, async move |cx| {
            if resizing {
                cx.background_executor().timer(RESIZE_PAUSE).await;
            }
            let wanted = cx.update(|_, cx| {
                let images = cx.global_mut::<Images>();
                let wanted = !resizing || images.in_use(&images.entries[&key]);
                if !wanted {
                    images.entries.remove(&key);
                }
                wanted
            });
            if !wanted.unwrap_or(false) {
                return;
            }
            let result = async {
                let bytes = api::image(key.url.to_string()).await?;
                cx.background_executor()
                    .spawn({
                        let key = key.clone();
                        async move { decode(&bytes, key.size, key.fit) }
                    })
                    .await
            };
            let result = result.await;
            let _ = cx.update(|window, cx| {
                store(key, result, window, cx);
                // Another view than the first may show it by now.
                window.refresh();
            });
        })
        .detach();
    state
}

fn store(key: Key, result: Result<RgbaImage>, window: &mut Window, cx: &mut App) {
    let images = cx.global_mut::<Images>();
    let state = match result {
        Ok(image) => {
            images.bytes += image.len();
            State::Ready(Arc::new(RenderImage::new(vec![Frame::new(image)])))
        }
        // The placeholder stays. Retrying waits for a restart.
        Err(error) => {
            eprintln!("could not load {}: {error:#}", key.url);
            State::Failed
        }
    };
    if let Some(entry) = images.entries.get_mut(&key) {
        entry.image = state;
    }

    let mut dropped = Vec::new();
    while images.bytes > MEMORY_LIMIT {
        let oldest = images
            .entries
            .iter()
            .filter(|(_, entry)| matches!(entry.image, State::Ready(_)) && !images.in_use(entry))
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone());
        let Some(oldest) = oldest else { break };
        if let Some(Entry {
            image: State::Ready(image),
            ..
        }) = images.entries.remove(&oldest)
        {
            images.bytes -= image.as_bytes(0).map_or(0, <[u8]>::len);
            dropped.push(image);
        }
    }
    for image in dropped {
        cx.drop_image(image, Some(window));
    }
}

fn decode(bytes: &[u8], (width, height): (u32, u32), fit: Fit) -> Result<RgbaImage> {
    let image = image::load_from_memory(bytes)?;
    let (mut width, mut height) = (width.max(1), height.max(1));
    let mut options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear));
    if fit == Fit::Cover {
        options = options.fit_into_destination(None);
    } else {
        let (w, h) = (image.width() as f32, image.height() as f32);
        let scale = (width as f32 / w).min(height as f32 / h);
        width = ((w * scale).round() as u32).max(1);
        height = ((h * scale).round() as u32).max(1);
    }
    let mut resized = DynamicImage::new(width, height, image.color());
    Resizer::new().resize(&image, &mut resized, &options)?;
    let mut image = resized.into_rgba8();
    if fit == Fit::Title && is_dark(&image) {
        for pixel in image.as_chunks_mut::<4>().0 {
            pixel[..3].fill(255);
        }
    }
    // GPUI wants BGRA.
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(image)
}

/// Whether a logo is too dark to read on the app's pages. The same rule as in
/// `apps/web/src/lib/logo-contrast.ts`.
fn is_dark(image: &RgbaImage) -> bool {
    let solid = image.pixels().filter(|pixel| pixel[3] >= 160);
    let (count, total) = solid.fold((0u64, 0u64), |(count, total), pixel| {
        let brightest = pixel[0].max(pixel[1]).max(pixel[2]);
        (count + 1, total + u64::from(brightest))
    });
    count >= 24 && total * 2 < count * 255
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn dark_logos_turn_white_and_keep_their_shape() {
        let shown = |color: [u8; 3], fit| {
            let [r, g, b] = color;
            // The right half is empty.
            let logo =
                RgbaImage::from_fn(40, 20, |x, _| Rgba([r, g, b, if x < 20 { 255 } else { 0 }]));
            let mut png = std::io::Cursor::new(Vec::new());
            logo.write_to(&mut png, image::ImageFormat::Png).unwrap();
            let image = decode(png.get_ref(), (40, 40), fit).unwrap();
            assert_eq!(image.dimensions(), (40, 20));
            (image.get_pixel(5, 5).0, image.get_pixel(35, 5).0[3])
        };
        assert_eq!(shown([20, 10, 60], Fit::Title), ([255; 4], 0));
        assert_eq!(shown([250, 10, 0], Fit::Title), ([0, 10, 250, 255], 0));
        assert_eq!(shown([20, 10, 60], Fit::Contain), ([60, 10, 20, 255], 0));
    }
}
