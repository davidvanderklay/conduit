//! Continue Watching: its cards on Home, and the page that lists all of them,
//! as in `apps/web/src/components/progress-view.tsx`.

use crate::{
    answers,
    api::WatchProgress,
    focus::Press as _,
    home::progress_line,
    images::{self, artwork},
    library::{self, Library},
    menu,
    meta::{Meta, Video, continue_badge, now_ms, today},
    page::{self, PADDING},
    posters::{self, OpenTitle, Posters, Start, menu_button, open_item},
    queue::{self, QueueItem},
    scrollbar::scrollbar,
    select::{self, select},
    theme::{self, alpha},
    zoom::px,
};
use conduit_core::{
    CatalogItem,
    media::{ContinueWatchingKind, Progress, continue_watching, group_continue_watching},
};
use gpui::{
    Anchor, App, ClickEvent, Context, Div, Entity, IntoElement, Pixels, Point, Render,
    ScrollHandle, Stateful, Window, div, linear_color_stop, linear_gradient, point, prelude::*,
    relative,
};
use std::collections::HashSet;

pub const CARD_WIDTH: f32 = 300.;
/// Titles on one page.
const PAGE: usize = 48;
const BADGE_LINE: f32 = 16.;
const TYPES: [(Option<&str>, &str); 3] = [
    (None, "All types"),
    (Some("movie"), "Movies"),
    (Some("series"), "Series"),
];
const SORTS: [&str; 3] = ["By last watched", "By name", "By name descending"];

/// A title to go on with.
pub struct ContinueCard {
    row: WatchProgress,
    kind: ContinueWatchingKind,
    pub open: OpenTitle,
    queue_item: Option<QueueItem>,
    /// The first of these that loads is shown.
    images: Vec<String>,
    badge: String,
    episode: Option<String>,
    title: Option<String>,
    fraction: f32,
}

/// The titles to go on with, the last watched one first. Their details are
/// looked up, because episode lists decide what comes next.
pub fn cards(library: &Entity<Library>, cx: &mut App) -> Vec<ContinueCard> {
    library.update(cx, |library, cx| {
        let candidates = library.candidates().to_vec();
        let key = |row: &WatchProgress| library::key(&catalog_item(row));
        let candidates = library.shown(candidates, key, cx).items;
        let progress: Vec<_> = candidates.iter().map(|item| item.core.clone()).collect();
        let grouped: Vec<_> = group_continue_watching(&progress)
            .into_iter()
            .map(|index| candidates[index].clone())
            .collect();
        for entry in &grouped {
            // Nothing follows a movie.
            if !(entry.core.watched && entry.core.media_type == "movie") {
                library.want(&catalog_item(entry), cx);
            }
        }
        let (today, now) = (today(), now_ms());
        let cards = grouped.iter().filter_map(|entry| {
            let key = library::key(&catalog_item(entry));
            let known = library.meta(&key);
            let last = known.is_none().then(|| answers::last_title(&key)).flatten();
            let meta = known.or(last.as_ref());
            let watched: HashSet<String> = library
                .progress(&key)
                .iter()
                .filter(|row| row.core.watched)
                .map(|row| row.core.video_id.clone())
                .collect();
            let videos = meta.map(Meta::core_videos).unwrap_or_default();
            let decision = continue_watching(&entry.core, &videos, &today, now, &watched);
            let video = decision
                .video_index
                .and_then(|index| meta?.videos.get(index));
            if let Some(meta) = known {
                answers::remember_title(&key, brief(meta, &entry.core, video));
            }
            // A poster would soon make way for a better picture.
            let looking = meta.is_none() && !library.looked_up(&key);
            (decision.kind != ContinueWatchingKind::Completed).then(|| {
                let mut card = continue_card(entry, meta, video, decision.kind);
                if looking {
                    card.images.clear();
                }
                card
            })
        });
        cards.collect()
    })
}

/// The part of a title's details that its card takes: pictures, the episode
/// that was watched and the one that is next.
fn brief(meta: &Meta, progress: &Progress, next: Option<&Video>) -> Meta {
    let watched = |video: &Video| {
        let place = (video.core.season, video.core.episode);
        video.core.id == progress.video_id || place == (progress.season, progress.episode)
    };
    let videos = meta
        .videos
        .iter()
        .filter(|video| watched(video) || next.is_some_and(|next| next.core.id == video.core.id));
    Meta {
        poster: meta.poster.clone(),
        background: meta.background.clone(),
        videos: videos.cloned().collect(),
        ..Meta::default()
    }
}

pub fn open_menu(
    card: &ContinueCard,
    posters: &Entity<Posters>,
    library: &Entity<Library>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let play = if card.fraction > 0. { "Resume" } else { "Play" };
    let mut items = Vec::new();
    if card.open.start == Start::Saved {
        items.push(open_item(posters, play, "play", card.open.clone()));
    }
    let details = OpenTitle {
        start: Start::Details,
        ..card.open.clone()
    };
    items.push(open_item(posters, "Details", "info", details));
    let row = &card.row;
    let busy = library.read(cx).is_busy(&library::key(&card.open.item));
    if matches!(
        card.kind,
        ContinueWatchingKind::InProgress | ContinueWatchingKind::CaughtUp
    ) {
        let label = match (row.core.watched, row.core.media_type.as_str()) {
            (true, _) => "Mark unwatched",
            (false, "series") => "Mark episode watched",
            (false, _) => "Mark watched",
        };
        let (library, item) = (library.downgrade(), card.open.item.clone());
        let row = row.clone();
        let mark = menu::Item::new(label, "check", move |_, cx| {
            let _ = library.update(cx, |library, cx| library.toggle_row(&item, &row, cx));
        });
        items.push(mark.disabled(busy));
    }
    let queue = posters.read(cx).queue();
    items.extend(queue::menu_items(&queue, card.queue_item.clone(), true, cx));
    let (library, row) = (library.downgrade(), row.clone());
    let remove = menu::Item::new("Remove from Continue Watching", "eye-off", move |_, cx| {
        let _ = library.update(cx, |library, cx| library.dismiss(&row, cx));
    });
    items.push(remove.disabled(busy));
    menu::open(at, Anchor::BottomRight, items, window, cx);
}

fn catalog_item(progress: &WatchProgress) -> CatalogItem {
    CatalogItem {
        id: progress.core.media_id.clone(),
        media_type: progress.core.media_type.clone(),
        name: progress.name.clone(),
        poster: progress.poster.clone(),
        ..Default::default()
    }
}

fn continue_card(
    entry: &WatchProgress,
    meta: Option<&Meta>,
    video: Option<&Video>,
    kind: ContinueWatchingKind,
) -> ContinueCard {
    use ContinueWatchingKind::{InProgress, NewEpisode, NextUp};
    let progress = &entry.core;
    let series = progress.media_type == "series";
    let mut item = catalog_item(entry);
    item.poster = meta.and_then(|meta| meta.poster.clone()).or(item.poster);
    item.background = meta.and_then(|meta| meta.background.clone());

    let season = video
        .and_then(|video| video.core.season)
        .or(progress.season);
    let episode = video
        .and_then(|video| video.core.episode)
        .or(progress.episode);
    let video_id = match kind {
        InProgress => Some(progress.video_id.clone()),
        NewEpisode | NextUp => video.map(|video| video.core.id.clone()),
        _ => None,
    };
    let in_progress = kind == InProgress && progress.duration_ms > 0;
    ContinueCard {
        row: entry.clone(),
        kind,
        queue_item: QueueItem::new(&item, video).map(|queued| QueueItem {
            artwork: queued.artwork.or_else(|| item.background.clone()),
            ..queued
        }),
        images: [
            video.and_then(|video| video.thumbnail.clone()),
            item.background.clone(),
            item.poster.clone(),
        ]
        .into_iter()
        .flatten()
        .collect(),
        badge: continue_badge(
            progress,
            kind,
            video.and_then(|video| video.core.released.as_deref()),
        ),
        episode: season
            .zip(episode)
            .filter(|_| series)
            .map(|(season, episode)| format!("S{season} E{episode}")),
        title: video
            .map(|video| video.title.clone())
            .or_else(|| entry.video_title.clone())
            .or_else(|| (!series).then(|| "Movie".into())),
        fraction: if in_progress {
            (progress.position_ms as f32 / progress.duration_ms as f32).min(1.)
        } else {
            0.
        },
        open: OpenTitle {
            item,
            start: if video_id.is_some() {
                Start::Saved
            } else {
                Start::Browse
            },
            video_id,
        },
    }
}

/// A card on Home, with a picture of the episode.
pub fn card_view(index: usize, card: &ContinueCard, cx: &App) -> Stateful<Div> {
    let height = CARD_WIDTH * 9. / 16.;
    let mut images = card.images.iter();
    let image = images.find(|url| !images::failed(url, cx)).cloned();
    let text = |text: String, size: f32| {
        div()
            .truncate()
            .text_size(px(size))
            .line_height(relative(1.45))
            .child(text)
    };
    let scrim = linear_gradient(
        0.,
        linear_color_stop(theme::black(), 0.),
        linear_color_stop(alpha(theme::black(), 0.05), 0.75),
    );
    let caption = div()
        .absolute()
        .bottom(px(12.))
        .left(px(12.))
        .right(px(44.))
        .children(
            card.episode
                .clone()
                .map(|episode| text(episode, 11.).font_weight(theme::BOLD)),
        )
        .child(text(card.open.item.name.clone(), 16.).font_weight(theme::SEMIBOLD))
        .children(card.title.clone().map(|title| {
            text(title, 12.)
                .font_weight(theme::MEDIUM)
                .text_color(theme::zinc_300())
        }));
    let badge = div()
        .absolute()
        .top(px(10.))
        .right(px(10.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .bg(if card.kind == ContinueWatchingKind::NewEpisode {
            theme::blue_600()
        } else {
            alpha(theme::zinc_950(), 0.8)
        })
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(theme::BOLD)
        .child(card.badge.clone());
    div()
        .id(("continue", index))
        .relative()
        .flex_none()
        .w(px(CARD_WIDTH))
        .h(px(height))
        .overflow_hidden()
        .rounded(px(16.))
        .bg(theme::zinc_900())
        .cursor_pointer()
        .children(image.map(|url| {
            artwork(url, (CARD_WIDTH, height))
                .absolute()
                .inset_0()
                .size_full()
                .rounded(px(16.))
        }))
        .child(div().absolute().inset_0().rounded(px(16.)).bg(scrim))
        .child(caption)
        .when(!card.badge.is_empty(), |view| view.child(badge))
        .when(card.fraction > 0., |view| {
            view.child(
                progress_line(card.fraction, 4.)
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0(),
            )
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(16.))
                .border_1()
                .border_color(alpha(theme::white(), 0.1)),
        )
}

/// Everything to go on with, as posters.
pub struct ContinuePage {
    library: Entity<Library>,
    posters: Entity<Posters>,
    /// Places in `TYPES` and `SORTS`.
    media_type: usize,
    sort: usize,
    page: usize,
    /// The titles that match, in order.
    cards: Vec<ContinueCard>,
    scroll: ScrollHandle,
}

impl ContinuePage {
    pub fn new(library: Entity<Library>, posters: Entity<Posters>, cx: &mut Context<Self>) -> Self {
        cx.observe(&library, |this, _, cx| this.arrange(cx))
            .detach();
        let mut page = Self {
            library,
            posters,
            media_type: 0,
            sort: 0,
            page: 0,
            cards: Vec::new(),
            scroll: ScrollHandle::new(),
        };
        page.arrange(cx);
        page
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        self.cards = arrange(
            cards(&self.library, cx),
            TYPES[self.media_type].0,
            self.sort,
        );
        self.page = self.page.min(self.cards.len().saturating_sub(1) / PAGE);
        cx.notify();
    }

    fn choose(&mut self, media_type: usize, sort: usize, cx: &mut Context<Self>) {
        (self.media_type, self.sort) = (media_type, sort);
        self.turn_to(0, cx);
    }

    fn turn_to(&mut self, page: usize, cx: &mut Context<Self>) {
        self.page = page;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.arrange(cx);
    }

    fn poster(&self, index: usize, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let card = &self.cards[index];
        let open = card.open.clone();
        let ahead = open.clone();
        let dots = menu_button(
            "menu",
            "poster",
            cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if let Some(card) = this.cards.get(index) {
                    let (posters, library) = (&this.posters, &this.library);
                    open_menu(card, posters, library, event.position(), window, cx);
                }
            }),
        );
        let badge = div()
            .h(px(BADGE_LINE))
            .truncate()
            .text_size(px(12.))
            .line_height(px(BADGE_LINE))
            .text_color(theme::zinc_400())
            .child(card.badge.clone());
        let resumable = posters::is_well_started(&card.row.core);
        posters::watching(
            &card.open.item,
            width,
            card.fraction,
            resumable,
            dots,
            badge,
        )
        .id(index)
        .on_hover(cx.listener(move |this, hovered, window, cx| {
            this.posters.update(cx, |posters, cx| {
                posters.hover(&ahead, *hovered, window, cx);
            });
        }))
        .on_press_picture(
            width * 1.5,
            cx.listener(move |this, _, _, cx| {
                this.posters.update(cx, |_, cx| cx.emit(open.clone()));
            }),
        )
    }
}

/// Filters and sorts cards that come with the last watched one first.
fn arrange(cards: Vec<ContinueCard>, media_type: Option<&str>, sort: usize) -> Vec<ContinueCard> {
    let matches =
        |card: &ContinueCard| media_type.is_none_or(|kind| card.row.core.media_type == kind);
    let mut cards: Vec<_> = cards.into_iter().filter(matches).collect();
    if sort > 0 {
        cards.sort_by_cached_key(|card| card.row.name.to_lowercase());
    }
    if sort == 2 {
        cards.reverse();
    }
    cards
}

impl Render for ContinuePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (media_type, sort) = (self.media_type, self.sort);
        let this = cx.weak_entity();
        let types = select(
            "continue-type",
            TYPES.map(|(_, label)| label.into()).to_vec(),
            media_type,
            false,
            move |chosen, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose(chosen, sort, cx));
            },
        );
        let this = cx.weak_entity();
        let sorts = select(
            "continue-sort",
            SORTS.map(Into::into).to_vec(),
            sort,
            false,
            move |chosen, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose(media_type, chosen, cx));
            },
        );
        let library = self.library.read(cx);
        let (error, loading) = (library.error(), library.items().is_none());
        let content = if !self.cards.is_empty() {
            let top = page::TOP + page::HEADER + select::HEIGHT + 36.;
            let width = page::width(&self.scroll, window, cx);
            let view = page::view(&self.scroll, top, window);
            let start = self.page * PAGE;
            let count = (self.cards.len() - start).min(PAGE);
            let (grid, _) = posters::lay_out(
                count,
                posters::CAPTION + BADGE_LINE,
                width,
                view,
                |index, width| self.poster(start + index, width, cx),
            );
            let pages = self.cards.len().div_ceil(PAGE);
            let turn = cx.listener(|this, page: &usize, _, cx| this.turn_to(*page, cx));
            div()
                .child(grid)
                .children(page::turner(self.page, pages, turn))
        } else if error.is_some() {
            div()
        } else if loading {
            page::loading("Loading Continue Watching…")
        } else {
            page::message(
                "clock-3",
                "Nothing to continue watching yet",
                "Titles you start watching show up here.",
            )
        };
        let page = div()
            .id("continue-watching")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(PADDING))
            .py(px(page::TOP))
            .child(page::header(
                "Continue Watching",
                "Movies and series currently in progress.",
                div(),
            ))
            .child(div().flex().gap(px(12.)).child(types).child(sorts))
            .children(error.map(|error| page::error(error).mt(px(32.))))
            .child(content.mt(px(36.)));
        scrollbar("continue-scrollbar", &self.scroll, page, window, cx).size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn titles_are_filtered_and_sorted() {
        let cards = || {
            let titles = [("b", "movie"), ("C", "series"), ("a", "movie")].into_iter();
            let cards = titles.map(|(name, kind)| {
                let row: WatchProgress = serde_json::from_value(json!({
                    "videoId": name, "mediaType": kind, "mediaId": name, "name": name,
                    "positionMs": 30, "durationMs": 100, "watched": false,
                }))
                .unwrap();
                continue_card(&row, None, None, ContinueWatchingKind::InProgress)
            });
            cards.collect::<Vec<_>>()
        };
        let names = |media_type, sort| {
            let cards = arrange(cards(), media_type, sort).into_iter();
            cards.map(|card| card.row.name).collect::<Vec<_>>()
        };
        assert_eq!(names(None, 0), ["b", "C", "a"]);
        assert_eq!(names(None, 1), ["a", "b", "C"]);
        assert_eq!(names(None, 2), ["C", "b", "a"]);
        assert_eq!(names(Some("movie"), 0), ["b", "a"]);
    }

    #[test]
    fn what_a_card_keeps_of_a_series_shows_the_same_card() {
        let raw = json!({
            "background": "https://a.example/wide.png",
            "videos": (1..=9).map(|episode| json!({
                "id": format!("e{episode}"), "season": 1, "episode": episode,
                "title": format!("Part {episode}"), "released": "2020-01-01",
            })).collect::<Vec<_>>(),
        });
        for watched in [false, true] {
            let row: WatchProgress = serde_json::from_value(json!({
                "videoId": "e4", "mediaType": "series", "mediaId": "show", "name": "Show",
                "season": 1, "episode": 4, "positionMs": 30, "durationMs": 100,
                "watched": watched, "updatedAt": "2026-01-01T00:00:00Z",
            }))
            .unwrap();
            let meta = crate::meta::normalize_meta(&raw, &catalog_item(&row));
            let next = &meta.videos[if watched { 4 } else { 3 }];
            let kept = brief(&meta, &row.core, Some(next));
            assert_eq!(kept.videos.len(), if watched { 2 } else { 1 });
            let shown = |meta: &Meta| {
                let videos = meta.core_videos();
                let decision =
                    continue_watching(&row.core, &videos, &today(), now_ms(), &HashSet::new());
                let video = decision.video_index.map(|index| &meta.videos[index]);
                let card = continue_card(&row, Some(meta), video, decision.kind);
                (card.images, card.badge, card.episode, card.title)
            };
            assert_eq!(shown(&kept), shown(&meta));
            assert_eq!(shown(&kept).3.as_deref(), Some(&*next.title));
        }
    }
}
