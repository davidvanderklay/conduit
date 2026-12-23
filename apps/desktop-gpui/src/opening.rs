//! What is shown until a video starts: the title's picture, and its logo on
//! top. Follows `DesktopPlayerOpeningOverlay` in the web app.

use crate::{
    images, player,
    theme::{self, alpha},
    zoom::{px, units},
};
use gpui::{
    Animation, AnimationExt as _, App, ClickEvent, Div, SharedString, Window, div, ease_in_out,
    prelude::*,
};
use std::time::Duration;

/// Addresses of a title's pictures.
#[derive(Debug, Clone, Default)]
pub struct Artwork {
    /// They are not known yet, so nothing stands in for them.
    pub pending: bool,
    pub background: Option<String>,
    pub logo: Option<String>,
    pub poster: Option<String>,
}

/// Covers its parent. The title stands in when there is no picture.
pub fn page(artwork: &Artwork, title: &str, window: &Window, cx: &App) -> Div {
    let viewport = window.viewport_size();
    let (width, height) = (units(viewport.width), units(viewport.height));
    let first = |urls: [&Option<String>; 3]| {
        let mut urls = urls.into_iter().flatten();
        urls.find(|url| !images::failed(url, cx)).cloned()
    };
    let Artwork {
        background,
        logo,
        poster,
        ..
    } = artwork;
    let backdrop = first([background, poster, &None]);
    let indicator = first([logo, poster, background]);
    let layer = || div().absolute().inset_0();
    let center = layer().flex().items_center().justify_center();
    layer()
        .overflow_hidden()
        .bg(theme::black())
        .children(backdrop.map(|url| images::artwork(url, (width, height)).size_full()))
        .child(layer().bg(alpha(theme::black(), 0.65)))
        .child(match indicator {
            Some(url) => center.child(pulse(url.into(), ((width * 0.28).min(240.), 100.))),
            None if artwork.pending => center,
            None => center.child(
                div()
                    .w(px((width * 0.8).min(512.)))
                    .text_center()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(theme::SEMIBOLD)
                    .child(title.to_owned()),
            ),
        })
}

/// The same before there is a source to open.
pub fn finding_source(
    artwork: &Artwork,
    title: &str,
    back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    page(artwork, title, window, cx).child(player::top_row().child(player::heading(
        title.to_owned().into(),
        player::detail("Loading saved stream…", player::zoom(window)),
        back,
        player::zoom(window),
    )))
}

/// It repaints only while it is on screen.
fn pulse(url: SharedString, (width, height): (f32, f32)) -> impl IntoElement {
    let there_and_back = |time: f32| ease_in_out(1. - (time * 2. - 1.).abs());
    div().with_animation(
        "opening",
        Animation::new(Duration::from_millis(2500))
            .repeat()
            .with_max_fps(30.)
            .with_easing(there_and_back),
        move |indicator, at| {
            let scale = 0.96 + 0.08 * at;
            indicator.opacity(0.72 + 0.28 * at).child(
                images::whole(url.clone(), (width, height))
                    .w(px(width * scale))
                    .h(px(height * scale)),
            )
        },
    )
}
