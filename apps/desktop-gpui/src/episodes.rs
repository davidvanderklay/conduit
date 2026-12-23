//! The episode list, on a title's page and in the player's drawer.

use crate::{
    api::WatchProgress,
    focus::Press as _,
    home::progress_line,
    images::artwork,
    input::{Kind, TextField},
    library::{self, Library, released_videos},
    menu,
    meta::{Video, display_date, is_released, season_label, seasons},
    queue::{self, Queue, QueueItem},
    scrollbar::scrollbar,
    select::select,
    theme::{self, alpha, icon},
    zoom::px,
};
use conduit_core::{
    CatalogItem,
    media::{EpisodeWatchState, episode_progress, episode_watch_state},
};
use gpui::{
    Anchor, AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, Focusable,
    IntoElement, MouseButton, MouseDownEvent, Pixels, Point, Render, ScrollHandle, Stateful,
    Window, div, prelude::*,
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
    search: Entity<TextField>,
    /// What it had when the list was last built.
    query: String,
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
        let search =
            cx.new(|cx| TextField::new("", "Search this season", Kind::Search, cx).compact());
        cx.observe(&search, |this, search, cx| {
            let query = search.read(cx).text().trim().to_lowercase();
            if this.query != query {
                this.query = query;
                this.scroll = ScrollHandle::new();
                cx.notify();
            }
        })
        .detach();
        Self {
            item,
            videos: Arc::default(),
            progress: Vec::new(),
            season: 1,
            current: None,
            search,
            query: String::new(),
            queue,
            library,
            scroll: ScrollHandle::new(),
        }
    }

    /// Lists a series from the episode at `next`, or else from the start.
    pub fn set_series(
        &mut self,
        item: CatalogItem,
        videos: Arc<[Video]>,
        next: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let first = seasons(&videos).first().copied().unwrap_or(1);
        (self.item, self.videos) = (item, videos);
        match next {
            Some(next) => self.show(next, cx),
            None => self.set_season(first, cx),
        }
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
        if let Some(current) = self.videos.iter().position(is_current) {
            self.show(current, cx);
        }
    }

    fn show(&mut self, index: usize, cx: &mut Context<Self>) {
        self.set_season(self.videos[index].season(), cx);
        let place = self.shown().iter().position(|(other, _)| *other == index);
        self.scroll.scroll_to_top_of_item(place.unwrap_or(0));
    }

    /// Empties the search if someone is typing there.
    pub fn escape(list: &Entity<Self>, window: &Window, cx: &mut App) -> bool {
        let search = list.read(cx).search.clone();
        let typing = search.focus_handle(cx).is_focused(window);
        if !typing || search.read(cx).text().is_empty() {
            return false;
        }
        search.update(cx, |search, cx| search.set_text("", cx));
        true
    }

    /// The season's episodes in order, or the ones that match the search.
    fn shown(&self) -> Vec<(usize, &Video)> {
        let videos = self.videos.iter().enumerate();
        let mut shown: Vec<_> = videos
            .filter(|(_, video)| video.season() == self.season && matches(video, &self.query))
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
        let fraction = watched_part(video, &self.progress);
        let watched = fraction == 1.;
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
            .hover(|button| button.bg(alpha(theme::white(), 0.1)))
            .on_press_hidden(
                "episode",
                icon("ellipsis", px(17.)).text_color(theme::zinc_300()),
                cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_menu(index, event.position(), window, cx);
                }),
            );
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
            .on_press(cx.listener(move |_, _, _, cx| cx.emit(Picked(index))))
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
        self.query.clear();
        self.search.update(cx, |search, cx| search.set_text("", cx));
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
                        .on_press(cx.listener(move |this, _, _, cx| this.set_season(season, cx))),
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
        let count = |count: usize, name: &str| {
            let plural = if count == 1 { "" } else { "s" };
            format!("{count} {name}{plural}")
        };
        let has_videos = !self.videos.is_empty();
        let totals = has_videos.then(|| {
            let seasons = count(seasons(&self.videos).len(), "season");
            format!("{seasons} · {}", count(self.videos.len(), "episode"))
        });
        let season = has_videos.then(|| {
            let watched = shown
                .iter()
                .map(|(_, video)| watched_part(video, &self.progress));
            // `sum` of nothing would be shown as -0.
            let watched = watched.fold(0., |sum, part| sum + part) / shown.len().max(1) as f32;
            let in_season = count(shown.len(), "episode");
            div()
                .child(
                    div()
                        .mt(px(16.))
                        .flex()
                        .justify_between()
                        .gap(px(16.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .font_weight(theme::MEDIUM)
                                .text_color(theme::amber_300())
                                .child(format!("{:.0}% watched", watched * 100.)),
                        )
                        .child(
                            div()
                                .text_color(theme::zinc_400())
                                .child(format!("{in_season} in {}", season_label(self.season))),
                        ),
                )
                .child(progress_line(watched, 2.).mt(px(8.)))
                .child(self.season_row(cx))
                .child(div().mt(px(12.)).child(self.search.clone()))
        });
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
            .children(totals.map(|totals| {
                div()
                    .mt(px(8.))
                    .text_size(px(12.))
                    .text_color(theme::zinc_400())
                    .child(totals)
            }))
            .children(season);
        let nothing = shown.is_empty().then(|| {
            div()
                .p(px(24.))
                .text_center()
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child(if has_videos {
                    "No matching episodes."
                } else {
                    "This add-on did not supply an episode list."
                })
        });
        let rows = shown
            .into_iter()
            .map(|(index, video)| self.row(index, video, cx));
        let body = div()
            .p(px(8.))
            .flex()
            .flex_col()
            .children(nothing)
            .children(rows);
        rail("episodes", header, body, &self.scroll, window, cx)
    }
}

/// Whether an episode's number or title has the search in it, which is in lower
/// case.
fn matches(video: &Video, query: &str) -> bool {
    let number = video.core.episode.map(|episode| episode.to_string());
    let name = format!("{} {}", number.unwrap_or_default(), video.title);
    name.to_lowercase().contains(query)
}

/// How much of an episode was watched, from 0 to 1.
fn watched_part(video: &Video, progress: &[WatchProgress]) -> f32 {
    let row = progress
        .iter()
        .find(|row| row.core.video_id == video.core.id);
    let row = row.map(|row| &row.core);
    if episode_watch_state(row) == EpisodeWatchState::Watched {
        1.
    } else {
        // Only a watched one is complete.
        (episode_progress(row) as f32).min(0.99)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::movie_video;
    use serde_json::json;

    fn episode(number: i32, title: &str) -> Video {
        let item = json!({ "id": "show", "type": "series", "name": title });
        let mut video = movie_video(&serde_json::from_value(item).unwrap());
        video.core.episode = Some(number);
        video.title = title.into();
        video
    }

    #[test]
    fn a_search_finds_numbers_and_titles() {
        let video = episode(12, "The Long Way");
        assert!(matches(&video, ""));
        assert!(matches(&video, "12"));
        assert!(matches(&video, "long w"));
        assert!(matches(&video, "12 the"));
        assert!(!matches(&video, "13"));
    }

    #[test]
    fn only_a_watched_episode_counts_in_full() {
        let video = episode(1, "One");
        let row = |position: i64, watched: bool| -> Vec<WatchProgress> {
            let row = json!({
                "videoId": video.core.id, "mediaType": "series", "mediaId": "show", "name": "Show",
                "season": 1, "episode": 1, "positionMs": position, "durationMs": 1000,
                "watched": watched, "updatedAt": "2026-01-01T00:00:00Z",
            });
            vec![serde_json::from_value(row).unwrap()]
        };
        assert_eq!(watched_part(&video, &[]), 0.);
        assert_eq!(watched_part(&video, &row(250, false)), 0.25);
        assert_eq!(watched_part(&video, &row(0, true)), 1.);
    }
}
