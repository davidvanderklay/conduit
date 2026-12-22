//! What a source is called, and the list of them beside the video.

use crate::{
    details::Details,
    episodes::rail,
    scrollbar::gutter,
    theme::{self, alpha},
    torrent,
};
use conduit_core::StreamCandidate;
use gpui::{
    App, Context, Div, Entity, EventEmitter, IntoElement, Render, ScrollHandle, Stateful, Window,
    div, prelude::*, px,
};

/// Another source was picked for the video being played.
pub struct Picked(pub StreamCandidate);

/// The player's list. The title's page below the player has the sources.
pub struct SourceList {
    details: Entity<Details>,
    scroll: ScrollHandle,
    /// The row to scroll to.
    reveal: Option<usize>,
}

impl EventEmitter<Picked> for SourceList {}

impl SourceList {
    pub fn new(details: Entity<Details>, cx: &mut Context<Self>) -> Self {
        cx.observe(&details, |_, _, cx| cx.notify()).detach();
        Self {
            details,
            scroll: ScrollHandle::new(),
            reveal: None,
        }
    }

    pub fn is_current(&self, source: &StreamCandidate, cx: &App) -> bool {
        self.details.read(cx).playing() == Some(source)
    }

    /// Scrolls to the source being played.
    pub fn show_current(&mut self, cx: &mut Context<Self>) {
        let details = self.details.read(cx);
        let place = playable(details)
            .into_iter()
            .flatten()
            .position(|source| Some(source) == details.playing());
        self.scroll = ScrollHandle::new();
        self.reveal = place;
        cx.notify();
    }
}

/// `None` while add-ons are asked.
fn playable(details: &Details) -> Option<impl Iterator<Item = &StreamCandidate>> {
    let streams = details.streams()?.iter();
    Some(streams.filter(|source| torrent::playback_url(&source.stream).is_some()))
}

impl Render for SourceList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(place) = self.reveal {
            self.scroll.scroll_to_top_of_item(place);
            // The scrollbar comes after the first layout, and moves the rows:
            // names wrap onto more lines beside it.
            if gutter(&self.scroll) > px(0.) {
                self.reveal = None;
            }
        }
        let details = self.details.read(cx);
        let header = div()
            .p(px(24.))
            .border_b_1()
            .border_color(alpha(theme::white(), 0.08))
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(30.))
                    .font_weight(theme::SEMIBOLD)
                    .child("Sources"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(theme::zinc_400())
                    .child(details.video_title().to_owned()),
            );
        let message = |text: &'static str| {
            div()
                .p(px(24.))
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child(text)
        };
        let body = div().p(px(8.)).flex().flex_col().gap(px(8.));
        let body = match playable(details) {
            None => body.child(message("Finding sources…")),
            Some(sources) => {
                let playing = details.playing();
                let rows: Vec<_> = sources
                    .enumerate()
                    .map(|(index, source)| {
                        let current = playing == Some(source);
                        let picked = source.clone();
                        row(index, source)
                            .flex_none()
                            .cursor_pointer()
                            .when(current, |row| {
                                row.bg(alpha(theme::amber_400(), 0.1))
                                    .border_color(alpha(theme::amber_400(), 0.35))
                            })
                            .hover(|row| row.bg(alpha(theme::white(), 0.07)))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(Picked(picked.clone()));
                            }))
                    })
                    .collect();
                if rows.is_empty() {
                    body.child(message("No sources found."))
                } else {
                    body.children(rows)
                }
            }
        };
        rail("player-sources", header, body, &self.scroll, window, cx)
    }
}

/// The card of a source, with room for buttons after the text.
pub fn row(index: usize, source: &StreamCandidate) -> Stateful<Div> {
    let stream = &source.stream;
    let addon = &source.addon_name;
    let title = stream.name.as_ref().or(stream.title.as_ref());
    let detail = stream.description.as_ref().or(stream.title.as_ref());
    div()
        .id(("source", index))
        .p(px(14.))
        .flex()
        .items_start()
        .gap(px(12.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(theme::white(), 0.08))
        .bg(alpha(theme::white(), 0.035))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(theme::SEMIBOLD)
                        .child(title.unwrap_or(addon).clone()),
                )
                .children(detail.cloned().map(|detail| {
                    div()
                        .mt(px(4.))
                        .text_size(px(12.))
                        .line_height(px(20.))
                        .text_color(theme::zinc_400())
                        .child(detail)
                }))
                .child(
                    div()
                        .mt(px(6.))
                        .text_size(px(11.))
                        .font_weight(theme::MEDIUM)
                        .text_color(theme::zinc_400())
                        .child(addon.clone()),
                ),
        )
}
