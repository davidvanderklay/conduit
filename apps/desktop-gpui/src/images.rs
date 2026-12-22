//! Artwork from the network, decoded at the size it is shown.
//!
//! GPUI's own image cache keeps every image at full size until its view goes
//! away. A poster wall needs downscaling and a memory limit.

use crate::api;
use anyhow::Result;
use gpui::{
    App, Global, ImageSource, Img, ObjectFit, RenderImage, SharedString, StyledImage as _, Window,
    img,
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
}

struct Entry {
    /// `None` while loading and after a failure.
    image: Option<Arc<RenderImage>>,
    last_used: u64,
}

/// An image that fills `width` by `height` logical pixels, cropped to fit.
pub fn artwork(url: impl Into<SharedString>, (width, height): (f32, f32)) -> Img {
    let url = url.into();
    let source = move |window: &mut Window, cx: &mut App| {
        let scale = window.scale_factor();
        let size = (
            (width * scale).round() as u32,
            (height * scale).round() as u32,
        );
        Some(Ok(load(
            Key {
                url: url.clone(),
                size,
            },
            window,
            cx,
        )?))
    };
    img(ImageSource::Custom(Arc::new(source))).object_fit(ObjectFit::Cover)
}

fn load(key: Key, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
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
            image: None,
            last_used: clock,
        },
    );

    let view = window.current_view();
    window
        .spawn(cx, async move |cx| {
            let result = async {
                let bytes = api::image(key.url.to_string()).await?;
                cx.background_executor()
                    .spawn(async move { decode(&bytes, key.size) })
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
                Err(error) => eprintln!("could not load {}: {error:#}", key.url),
            }
        })
        .detach();
    None
}

fn store(key: Key, image: RgbaImage, window: &mut Window, cx: &mut App) {
    let images = cx.global_mut::<Images>();
    images.bytes += image.len();
    if let Some(entry) = images.entries.get_mut(&key) {
        entry.image = Some(Arc::new(RenderImage::new(vec![Frame::new(image)])));
    }

    let mut dropped = Vec::new();
    while images.bytes > MEMORY_LIMIT {
        let oldest = images
            .entries
            .iter()
            .filter(|(_, entry)| entry.image.is_some())
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone());
        let Some(oldest) = oldest else { break };
        images.bytes -= oldest.size.0 as usize * oldest.size.1 as usize * 4;
        dropped.extend(images.entries.remove(&oldest).and_then(|entry| entry.image));
    }
    for image in dropped {
        cx.drop_image(image, Some(window));
    }
}

fn decode(bytes: &[u8], (width, height): (u32, u32)) -> Result<RgbaImage> {
    let image = image::load_from_memory(bytes)?;
    let mut image = image
        .resize_to_fill(width.max(1), height.max(1), FilterType::Triangle)
        .into_rgba8();
    // GPUI wants BGRA.
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(image)
}
