//! The episode list, on a title's page and in the player's drawer.

use crate::{
    api::WatchProgress,
    home::progress_line,
    images::artwork,
    library::{self, Library, released_videos},
    menu,
    meta::{Video, display_date, is_released, season_label, seasons},
    queue::{self, Queue, QueueItem},
    scrollbar::scrollbar,
    select::select,
    theme::{self, alpha, icon},
};
use conduit_core::{
    CatalogItem,
    media::{EpisodeWatchState, episode_progress, episode_watch_state},
};
use gpui::{
    Anchor, AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, IntoElement,
    MouseButton, MouseDownEvent, Pixels, Point, Render, ScrollHandle, SharedString, Stateful,
    Window, div, prelude::*, px,
};
use std::sync::Arc;

const SEASON_ROW: f32 = 36.;

pub struct EpisodeList {
    /// The series, for queueing its episodes.
    item: CatalogItem,
    videos: Arc<[Video]>,
    progress: Vec<WatchProgress>,
    season: i32,
    /// The id of the episode being played.
    current: Option<String>,
    queue: Entity<Queue>,
    library: Entity<Library>,
    scroll: ScrollHandle,
}

/// An episode was picked, by its place in the series' list.
pub struct Picked(pub usize);

impl EventEmitter<Picked> for EpisodeList {}

impl EpisodeList {
    pub fn new(
        item: CatalogItem,
        queue: Entity<Queue>,
        library: Entity<Library>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&queue, |_, _, cx| cx.notify()).detach();
        Self {
            item,
            videos: Arc::default(),
            progress: Vec::new(),
            season: 1,
            current: None,
            queue,
            library,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn set_series(&mut self, item: CatalogItem, videos: Arc<[Video]>, season: i32) {
        (self.item, self.videos, self.season) = (item, videos, season);
    }

    pub fn set_progress(&mut self, progress: Vec<WatchProgress>, cx: &mut Context<Self>) {
        self.progress = progress;
        cx.notify();
    }

    pub fn set_current(&mut self, video: Option<String>, cx: &mut Context<Self>) {
        self.current = video;
        cx.notify();
    }

    /// Scrolls to the episode being played.
    pub fn show_current(&mut self, cx: &mut Context<Self>) {
        let is_current = |video: &Video| Some(&video.core.id) == self.current.as_ref();
        let Some(current) = self.videos.iter().find(|video| is_current(video)) else {
            return;
        };
        self.season = current.season();
        self.scroll = ScrollHandle::new();
        let place = self.shown().iter().position(|(_, video)| is_current(video));
        self.scroll.scroll_to_top_of_item(place.unwrap_or(0));
        cx.notify();
    }

    /// The season's episodes in order.
    fn shown(&self) -> Vec<(usize, &Video)> {
        let videos = self.videos.iter().enumerate();
        let mut shown: Vec<_> = videos
            .filter(|(_, video)| video.season() == self.season)
            .collect();
        shown.sort_by_key(|(_, video)| video.core.episode);
        shown
    }

    fn open_menu(
        &self,
        index: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let video = &self.videos[index];
        let list = cx.weak_entity();
        let mut items = vec![menu::Item::new("Play", "play", move |_, cx| {
            let _ = list.update(cx, |_, cx| cx.emit(Picked(index)));
        })];
        if self.current.as_ref() != Some(&video.core.id) {
            let item = QueueItem::new(&self.item, Some(video));
            items.extend(queue::menu_items(&self.queue, item, is_released(video), cx));
        }
        let season = released_videos(&self.videos, Some(video.season()));
        let watched = |video: &Video| {
            let mut rows = self.progress.iter();
            rows.any(|row| row.core.watched && row.core.video_id == video.core.id)
        };
        let season_watched = !season.is_empty() && season.iter().all(watched);
        let busy = self.library.read(cx).is_busy(&library::key(&self.item));
        let mark = |label, watched: bool, videos: Vec<Video>| {
            let (library, item) = (self.library.downgrade(), self.item.clone());
            let icon = if watched { "check" } else { "rotate-ccw" };
            let disabled = busy || videos.is_empty();
            menu::Item::new(label, icon, move |_, cx| {
                let _ = library.update(cx, |library, cx| {
                    library.mark(&item, videos.clone(), watched, cx)
                });
            })
            .disabled(disabled)
        };
        items.push(if watched(video) {
            mark("Mark as unwatched", false, vec![video.clone()])
        } else {
            mark("Mark as watched", true, vec![video.clone()])
        });
        items.push(if season_watched {
            mark("Mark season as unwatched", false, season)
        } else {
            mark("Mark season as watched", true, season)
        });
        menu::open(at, Anchor::TopLeft, items, window, cx);
    }

    fn row(&self, index: usize, video: &Video, cx: &mut Context<Self>) -> Stateful<Div> {
        const THUMBNAIL: (f32, f32) = (96., 54.);
        let mut progress = self.progress.iter();
        let progress = progress
            .find(|row| row.core.video_id == video.core.id)
            .map(|row| &row.core);
        let watched = episode_watch_state(progress) == EpisodeWatchState::Watched;
        let fraction = if watched {
            1.
        } else {
            episode_progress(progress) as f32
        };
        let queued = QueueItem::new(&self.item, Some(video)).is_some_and(|item| {
            self.queue
                .read(cx)
                .items()
                .iter()
                .any(|other| other.is(&item))
        });
        let released = video.core.released.as_deref().map(display_date);
        let started = (!watched && fraction > 0.).then(|| format!("{:.0}%", fraction * 100.));
        let facts = [started, released, video.runtime.clone()];
        let facts = facts.into_iter().flatten().map(|fact| div().child(fact));
        let current = self.current.as_ref() == Some(&video.core.id);
        let thumbnail = div()
            .relative()
            .flex_none()
            .w(px(THUMBNAIL.0))
            .h(px(THUMBNAIL.1))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(theme::zinc_900())
            .children(
                video
                    .thumbnail
                    .clone()
                    .map(|url| artwork(url, THUMBNAIL).size_full().rounded(px(8.))),
            )
            .when(watched, |thumbnail| {
                thumbnail.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(theme::amber_400())
                        .child(icon("check", px(11.)).text_color(theme::zinc_950())),
                )
            })
            .when(fraction > 0., |thumbnail| {
                thumbnail.child(
                    progress_line(fraction, 2.)
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0(),
                )
            });
        let dots = div()
            .id(("episode-menu", index))
            .absolute()
            .right(px(8.))
            .top(px((THUMBNAIL.1 + 20. - 28.) / 2.))
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .opacity(0.)
            .group_hover("episode", |button| button.opacity(1.))
            .hover(|button| button.bg(alpha(theme::white(), 0.1)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_menu(index, event.position(), window, cx);
            }))
            .child(icon("ellipsis", px(17.)).text_color(theme::zinc_300()));
        div()
            .id(("episode", index))
            .group("episode")
            .relative()
            .flex_none()
            .flex()
            .gap(px(12.))
            .p(px(10.))
            .pr(px(40.))
            .rounded(px(12.))
            .cursor_pointer()
            // Always there, so rows keep their size.
            .border_1()
            .border_color(gpui::transparent_black())
            .when(current, |row| {
                row.bg(alpha(theme::amber_400(), 0.1))
                    .border_color(alpha(theme::amber_400(), 0.35))
            })
            .hover(|row| row.bg(alpha(theme::white(), 0.07)))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(Picked(index))))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_menu(index, event.position, window, cx);
                }),
            )
            .child(thumbnail)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_ellipsis()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(theme::MEDIUM)
                            .child(match video.core.episode {
                                Some(episode) => format!("{episode}. {}", video.title),
                                None => video.title.clone(),
                            }),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .flex()
                            .flex_wrap()
                            .gap_x(px(8.))
                            .text_size(px(11.))
                            .text_color(theme::zinc_400())
                            .when(queued, |facts| {
                                facts.child(
                                    div()
                                        .font_weight(theme::MEDIUM)
                                        .text_color(theme::amber_300())
                                        .child("Queued"),
                                )
                            })
                            .children(facts),
                    ),
            )
            .child(dots)
    }
}

impl EpisodeList {
    fn set_season(&mut self, season: i32, cx: &mut Context<Self>) {
        self.season = season;
        self.scroll = ScrollHandle::new();
        cx.notify();
    }

    /// The season, between buttons for the ones around it. One line, however
    /// many there are.
    fn season_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let seasons = seasons(&self.videos);
        let place = seasons.iter().position(|season| *season == self.season);
        let previous = place.and_then(|place| seasons.get(place.checked_sub(1)?).copied());
        let next = place.and_then(|place| seasons.get(place + 1).copied());
        let step = |id: &'static str, to: Option<i32>, cx: &mut Context<Self>| {
            div()
                .id(id)
                .h(px(SEASON_ROW))
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(12.))
                .font_weight(theme::MEDIUM)
                .text_color(theme::zinc_300())
                .map(|button| match to {
                    Some(season) => button
                        .cursor_pointer()
                        .hover(|button| button.text_color(theme::white()))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_season(season, cx))),
                    None => button.opacity(0.35),
                })
        };
        let arrow = |name| icon(name, px(15.)).text_color(theme::zinc_300());
        let labels = seasons.iter().map(|season| season_label(*season).into());
        let labels = labels.collect();
        let list = cx.weak_entity();
        let choice = select("season", labels, place.unwrap_or(0), false, {
            move |index, _, cx| {
                let season = seasons[index];
                let _ = list.update(cx, |list, cx| list.set_season(season, cx));
            }
        });
        // Equal sides keep the season in the middle.
        let side = || div().flex_1().flex();
        div()
            .mt(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                side().child(
                    step("previous-season", previous, cx)
                        .child(arrow("chevron-left"))
                        .child("Prev"),
                ),
            )
            .child(
                choice
                    .flex_none()
                    .w(px(128.))
                    .h(px(SEASON_ROW))
                    .text_size(px(12.))
                    .font_weight(theme::MEDIUM),
            )
            .child(
                side().justify_end().child(
                    step("next-season", next, cx)
                        .child("Next")
                        .child(arrow("chevron-right")),
                ),
            )
    }
}

impl Render for EpisodeList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown();
        let count = format!("{} episodes in {}", shown.len(), season_label(self.season));
        let header = div()
            .p(px(24.))
            .border_b_1()
            .border_color(alpha(theme::white(), 0.08))
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(30.))
                    .font_weight(theme::SEMIBOLD)
                    .child("Episodes"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(12.))
                    .text_color(theme::zinc_400())
                    .child(count),
            )
            .child(self.season_row(cx));
        let rows = shown
            .into_iter()
            .map(|(index, video)| self.row(index, video, cx));
        let body = div().p(px(8.)).flex().flex_col().children(rows);
        rail("episodes", header, body, &self.scroll, window, cx)
    }
}

/// A column whose header stays while the body scrolls.
pub fn rail(
    id: &'static str,
    header: impl IntoElement,
    body: Div,
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let body = body.id(id).overflow_y_scroll().track_scroll(scroll);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(header)
        .child(scrollbar((id, 0_usize), scroll, body, window, cx).flex_1())
        .into_any_element()
}

pub fn pill(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(theme::MEDIUM)
        .bg(if selected {
            theme::amber_400()
        } else {
            theme::zinc_800()
        })
        .text_color(if selected {
            theme::zinc_950()
        } else {
            theme::zinc_100()
        })
        .child(label.into())
}
