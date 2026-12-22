//! Artwork from the network, decoded at the size it is shown.
//!
//! GPUI's own image cache keeps every image at full size until its view goes
//! away. A poster wall needs downscaling and a memory limit.

use crate::api;
use anyhow::Result;
use gpui::{
    App, Global, ImageCacheError, ImageSource, Img, ObjectFit, RenderImage, SharedString,
    Styled as _, StyledImage as _, Window, img,
};
use image::{Frame, RgbaImage, imageops::FilterType};
use std::{collections::HashMap, sync::Arc};

/// Decoded pixels to keep. A 4K window full of posters needs about 40 MB.
const MEMORY_LIMIT: usize = 192 << 20;

#[derive(Default)]
pub struct Images {
    entries: HashMap<Key, Entry>,
    bytes: usize,
    clock: u64,
}

impl Global for Images {}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    url: SharedString,
    /// In physical pixels.
    size: (u32, u32),
    crop: bool,
}

struct Entry {
    image: State,
    last_used: u64,
}

#[derive(Clone)]
enum State {
    Loading,
    Failed,
    Ready(Arc<RenderImage>),
}

/// An image that fills `width` by `height` logical pixels, cropped to fit.
pub fn artwork(url: impl Into<SharedString>, size: (f32, f32)) -> Img {
    image(url.into(), size, true).object_fit(ObjectFit::Cover)
}

/// An image of at most `width` by `height` logical pixels, never cropped.
pub fn logo(url: impl Into<SharedString>, size: (f32, f32)) -> Img {
    // Without a ratio of its own, a tall image grows past the height it is given.
    image(url.into(), size, false)
        .object_fit(ObjectFit::Contain)
        .aspect_ratio(size.0 / size.1)
}

/// Whether an image turned out not to be available.
pub fn failed(url: &str, cx: &App) -> bool {
    cx.try_global::<Images>().is_some_and(|images| {
        let mut entries = images.entries.iter();
        entries.any(|(key, entry)| key.url == url && matches!(entry.image, State::Failed))
    })
}

fn image(url: SharedString, (width, height): (f32, f32), crop: bool) -> Img {
    let source = move |window: &mut Window, cx: &mut App| {
        let scale = window.scale_factor();
        let size = (
            (width * scale).round() as u32,
            (height * scale).round() as u32,
        );
        let url = url.clone();
        match load(Key { url, size, crop }, window, cx) {
            State::Loading => None,
            State::Failed => Some(Err(ImageCacheError::Asset("not available".into()))),
            State::Ready(image) => Some(Ok(image)),
        }
    };
    img(ImageSource::Custom(Arc::new(source)))
}

fn load(key: Key, window: &mut Window, cx: &mut App) -> State {
    let images = cx.default_global::<Images>();
    images.clock += 1;
    let clock = images.clock;
    if let Some(entry) = images.entries.get_mut(&key) {
        entry.last_used = clock;
        return entry.image.clone();
    }
    images.entries.insert(
        key.clone(),
        Entry {
            image: State::Loading,
            last_used: clock,
        },
    );

    let view = window.current_view();
    window
        .spawn(cx, async move |cx| {
            let result = async {
                let bytes = api::image(key.url.to_string()).await?;
                cx.background_executor()
                    .spawn(async move { decode(&bytes, key.size, key.crop) })
                    .await
            };
            match result.await {
                Ok(image) => {
                    let _ = cx.update(|window, cx| {
                        store(key, image, window, cx);
                        cx.notify(view);
                    });
                }
                // The placeholder stays. Retrying waits for a restart.
                Err(error) => {
                    eprintln!("could not load {}: {error:#}", key.url);
                    let _ = cx.update(|_, cx| {
                        let images = cx.global_mut::<Images>();
                        if let Some(entry) = images.entries.get_mut(&key) {
                            entry.image = State::Failed;
                        }
                        cx.notify(view);
                    });
                }
            }
        })
        .detach();
    State::Loading
}

fn store(key: Key, image: RgbaImage, window: &mut Window, cx: &mut App) {
    let images = cx.global_mut::<Images>();
    images.bytes += image.len();
    if let Some(entry) = images.entries.get_mut(&key) {
        entry.image = State::Ready(Arc::new(RenderImage::new(vec![Frame::new(image)])));
    }

    let mut dropped = Vec::new();
    while images.bytes > MEMORY_LIMIT {
        let oldest = images
            .entries
            .iter()
            .filter(|(_, entry)| matches!(entry.image, State::Ready(_)))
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

fn decode(bytes: &[u8], (width, height): (u32, u32), crop: bool) -> Result<RgbaImage> {
    let image = image::load_from_memory(bytes)?;
    let (width, height) = (width.max(1), height.max(1));
    let image = if crop {
        image.resize_to_fill(width, height, FilterType::Triangle)
    } else {
        image.resize(width, height, FilterType::Triangle)
    };
    let mut image = image.into_rgba8();
    // GPUI wants BGRA.
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(image)
}
