//! What a source is called, and the lists of them over the video.

use crate::{
    details::Details,
    episodes::rail,
    focus::Press as _,
    scrollbar::{scrollbar, scrolls},
    theme::{self, alpha, icon},
    torrent,
    zoom::px,
};
use conduit_core::StreamCandidate;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, IntoElement, Render, ScrollHandle,
    Stateful, Task, Window, div, prelude::*,
};

pub enum SourceEvent {
    /// Another source for the video being played, or the same one again.
    Switch(Box<StreamCandidate>),
    PlayEpisode(Box<EpisodeSource>),
    /// Back to the episodes.
    Back,
}

/// A source picked for another episode, and the ones it was picked from.
#[derive(Clone)]
pub struct EpisodeSource {
    /// The episode's place in the series' list.
    pub episode: usize,
    pub streams: Vec<StreamCandidate>,
    pub source: StreamCandidate,
}

/// The player's list: in the drawer, or in the menu below the title. The
/// title's page below the player has the sources of the current video.
pub struct SourceList {
    details: Entity<Details>,
    in_menu: bool,
    /// Another episode whose sources are listed.
    episode: Option<Episode>,
    scroll: ScrollHandle,
    /// The row to scroll to.
    reveal: Option<usize>,
}

struct Episode {
    index: usize,
    /// `None` while add-ons are asked.
    streams: Option<Vec<StreamCandidate>>,
    _find: Task<()>,
}

impl EventEmitter<SourceEvent> for SourceList {}

impl SourceList {
    pub fn new(details: Entity<Details>, cx: &mut Context<Self>) -> Self {
        cx.observe(&details, |_, _, cx| cx.notify()).detach();
        Self {
            details,
            in_menu: false,
            episode: None,
            scroll: ScrollHandle::new(),
            reveal: None,
        }
    }

    pub fn is_current(&self, source: &StreamCandidate, cx: &App) -> bool {
        self.details.read(cx).playing() == Some(source)
    }

    /// What the source being played is called.
    pub fn current_name(&self, cx: &App) -> Option<String> {
        let source = self.details.read(cx).playing()?;
        Some(name(source))
    }

    /// Lists the sources of the current video, from the one being played.
    pub fn show_current(&mut self, in_menu: bool, cx: &mut Context<Self>) {
        self.in_menu = in_menu;
        self.episode = None;
        let details = self.details.read(cx);
        self.reveal = playable(details.streams().unwrap_or_default())
            .position(|source| Some(source) == details.playing())
            .filter(|place| *place > 0);
        self.scroll = ScrollHandle::new();
        cx.notify();
    }

    pub fn show_episode(&mut self, index: usize, cx: &mut Context<Self>) {
        let details = self.details.read(cx);
        if details.episode() == Some(index) {
            return self.show_current(false, cx);
        }
        let streams = details.find_episode_streams(index);
        self.in_menu = false;
        self.reveal = None;
        self.scroll = ScrollHandle::new();
        self.episode = Some(Episode {
            index,
            streams: None,
            _find: cx.spawn(async move |this, cx| {
                let streams = streams.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(episode) = &mut this.episode {
                        episode.streams = Some(streams);
                    }
                    cx.notify();
                });
            }),
        });
        cx.notify();
    }

    fn pick(&mut self, source: StreamCandidate, cx: &mut Context<Self>) {
        cx.emit(match &self.episode {
            Some(episode) => SourceEvent::PlayEpisode(Box::new(EpisodeSource {
                episode: episode.index,
                streams: episode.streams.clone().unwrap_or_default(),
                source,
            })),
            None => SourceEvent::Switch(Box::new(source)),
        });
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let details = self.details.read(cx);
        let episode = self.episode.as_ref().map(|episode| episode.index);
        let episode = episode.or(details.episode());
        let (title, detail) = match episode.and_then(|index| details.episode_name(index)) {
            Some((label, title)) => (title.to_owned(), format!("{label} · Sources")),
            None => ("Sources".to_owned(), details.video_title().to_owned()),
        };
        div()
            .p(px(24.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(alpha(theme::white(), 0.08))
            .when(episode.is_some(), |header| {
                header.child(
                    theme::icon_button(
                        "back-to-episodes",
                        icon("chevron-left", px(18.)).text_color(theme::zinc_100()),
                        true,
                    )
                    .bg(theme::zinc_800())
                    .tooltip(theme::tip("Episodes"))
                    .on_press(cx.listener(|_, _, _, cx| cx.emit(SourceEvent::Back))),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if episode.is_some() { 20. } else { 24. }))
                            .line_height(px(30.))
                            .font_weight(theme::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme::zinc_400())
                            .child(detail),
                    ),
            )
    }

    fn rows(&self, cx: &mut Context<Self>) -> Div {
        let details = self.details.read(cx);
        let (streams, playing) = match &self.episode {
            Some(episode) => (episode.streams.as_deref(), None),
            None => (details.streams(), details.playing()),
        };
        let message = |text: &'static str| {
            div()
                .p(px(24.))
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child(text)
        };
        let body = div().p(px(8.)).flex().flex_col().gap(px(8.));
        let Some(streams) = streams else {
            return body.child(message("Finding sources…"));
        };
        let rows: Vec<_> = playable(streams)
            .enumerate()
            .map(|(index, source)| {
                let picked = source.clone();
                row(index, source, None, None)
                    .flex_none()
                    .cursor_pointer()
                    .when(playing == Some(source), highlight)
                    .hover(|row| row.bg(alpha(theme::white(), 0.07)))
                    .on_press(cx.listener(move |this, _, _, cx| this.pick(picked.clone(), cx)))
            })
            .collect();
        if rows.is_empty() {
            body.child(message("No sources found."))
        } else {
            body.children(rows)
        }
    }
}

fn playable(streams: &[StreamCandidate]) -> impl Iterator<Item = &StreamCandidate> {
    let mut streams = streams.iter();
    std::iter::from_fn(move || {
        streams.find(|source| torrent::playback_url(&source.stream).is_some())
    })
}

impl Render for SourceList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(place) = self.reveal {
            self.scroll.scroll_to_top_of_item(place);
            // The scrollbar comes after the first layout, and moves the rows:
            // names wrap onto more lines beside it.
            if scrolls(&self.scroll) {
                self.reveal = None;
            }
        }
        let rows = self.rows(cx);
        if !self.in_menu {
            let header = self.header(cx);
            return rail("player-sources", header, rows, &self.scroll, window, cx);
        }
        let list = rows
            .id("menu-sources")
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        let list = scrollbar("menu-sources-scrollbar", &self.scroll, list, window, cx);
        let list: AnyElement = div()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .into_any_element();
        list
    }
}

/// On one line. Add-ons that name no source are named themselves.
pub fn name(source: &StreamCandidate) -> String {
    let stream = &source.stream;
    let title = stream.name.as_ref().or(stream.title.as_ref());
    let words = title.unwrap_or(&source.addon_name).split_whitespace();
    words.collect::<Vec<_>>().join(" ")
}

/// Marks a source among the others.
pub fn highlight(row: Stateful<Div>) -> Stateful<Div> {
    row.bg(alpha(theme::amber_400(), 0.1))
        .border_color(alpha(theme::amber_400(), 0.35))
}

/// The card of a source. `buttons` are beside its name. Add-ons write many short
/// lines, which share a line here where they fit.
pub fn row(
    index: usize,
    source: &StreamCandidate,
    badge: Option<&'static str>,
    buttons: Option<Div>,
) -> Stateful<Div> {
    let stream = &source.stream;
    let detail = stream.description.as_ref().or(stream.title.as_ref());
    let lines = detail.into_iter().flat_map(|detail| detail.lines());
    let lines = lines.chain([source.addon_name.as_str()]);
    let lines = lines.map(str::trim).filter(|line| !line.is_empty());
    div()
        .id(("source", index))
        .p(px(14.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(theme::white(), 0.08))
        .bg(alpha(theme::white(), 0.035))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(12.))
                        .line_height(px(20.))
                        .child(
                            div()
                                .max_w_full()
                                .text_size(px(14.))
                                .font_weight(theme::SEMIBOLD)
                                .child(name(source)),
                        )
                        .children(badge.map(|badge| {
                            div()
                                .text_size(px(11.))
                                .font_weight(theme::MEDIUM)
                                .text_color(theme::amber_300())
                                .child(badge)
                        })),
                )
                .children(buttons),
        )
        .child(
            div()
                .mt(px(4.))
                .flex()
                .flex_wrap()
                .gap_x(px(12.))
                .text_size(px(12.))
                .line_height(px(20.))
                .text_color(theme::zinc_400())
                // Long file names wrap too.
                .children(lines.map(|line| div().max_w_full().child(line.to_owned()))),
        )
}
