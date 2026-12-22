//! Home: Continue Watching and one row per add-on catalog.

use crate::{
    api::{Addon, Api, Profile, WatchProgress, load_meta},
    images::artwork,
    menu,
    meta::{Meta, Video, catalog_title, continue_badge, now_ms, today},
    queue::{self, Queue, QueueItem},
    scrollbar::{gutter, scrollbar},
    theme::{self, alpha, icon},
};
use anyhow::Result;
use conduit_core::{
    CatalogItem,
    home::{HomeCatalog, arrange_home_rows},
    media::{
        ContinueWatchingKind, PosterWatchState, continue_watching, group_continue_watching,
        poster_watch_state,
    },
};
use futures::{StreamExt as _, stream::FuturesUnordered};
use gpui::{
    Anchor, AnyElement, ClickEvent, Context, Entity, EventEmitter, IntoElement, ListAlignment,
    ListState, Pixels, Point, Render, ScrollHandle, SharedString, Stateful, Window, div,
    linear_color_stop, linear_gradient, list, prelude::*, px, relative,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

const GAP: f32 = 12.;
const PADDING: f32 = 24.;
const CARD_WIDTH: f32 = 300.;

/// A title to open, from any row.
#[derive(Clone)]
pub struct OpenTitle {
    pub item: CatalogItem,
    /// The episode to open, or the movie itself.
    pub video_id: Option<String>,
    pub start: Start,
}

/// What a title does once it is open.
#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    /// Lists its episodes or sources.
    Browse,
    /// Plays the saved source when it is still offered.
    Saved,
    /// Plays whichever source fits best.
    Automatic,
}

pub struct Home {
    api: Api,
    profile: Arc<Profile>,
    addons: Arc<[Addon]>,
    rows: Vec<Row>,
    metas: HashMap<(String, String), Meta>,
    candidates: Vec<WatchProgress>,
    progress: Vec<WatchProgress>,
    continue_cards: Vec<ContinueCard>,
    continue_scroll: ScrollHandle,
    /// One entry for Continue Watching, then one per row. Rows without titles
    /// are empty, so rows that load late never move the scroll position.
    list: ListState,
    queue: Entity<Queue>,
    error: Option<SharedString>,
}

impl EventEmitter<OpenTitle> for Home {}

struct Row {
    title: SharedString,
    addon: usize,
    media_type: String,
    catalog_id: String,
    /// `None` until the catalog answers.
    items: Option<Rc<[CatalogItem]>>,
    scroll: ScrollHandle,
}

struct ContinueCard {
    open: OpenTitle,
    queue_item: Option<QueueItem>,
    image: Option<String>,
    badge: String,
    new_episode: bool,
    episode: Option<String>,
    title: Option<String>,
    fraction: f32,
}

impl Home {
    pub fn new(
        api: Api,
        profile: Arc<Profile>,
        addons: Arc<[Addon]>,
        queue: Entity<Queue>,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = home_rows(&profile, &addons);
        let list = ListState::new(rows.len() + 1, ListAlignment::Top, px(400.)).measure_all();
        let mut home = Self {
            api,
            profile,
            addons,
            rows,
            metas: HashMap::new(),
            candidates: Vec::new(),
            progress: Vec::new(),
            continue_cards: Vec::new(),
            continue_scroll: ScrollHandle::new(),
            list,
            queue,
            error: None,
        };
        home.load_rows(cx);
        home.refresh_progress(cx);
        home
    }

    pub fn addons(&self) -> Arc<[Addon]> {
        self.addons.clone()
    }

    fn load_rows(&mut self, cx: &mut Context<Self>) {
        for (index, row) in self.rows.iter().enumerate() {
            let addons = self.addons.clone();
            let (addon, media_type, id) =
                (row.addon, row.media_type.clone(), row.catalog_id.clone());
            cx.spawn(async move |this, cx| {
                let result = addons[addon].catalog(&media_type, &id).await;
                let _ = this.update(cx, |this, cx| {
                    let items = result.unwrap_or_else(|error| {
                        this.error = Some(format!("A row could not load: {error:#}").into());
                        Vec::new()
                    });
                    this.rows[index].items = Some(items.into());
                    this.list.splice(index + 1..index + 2, 1);
                    // The scrollbar needs the height of the new row too.
                    this.list = this.list.clone().measure_all();
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Reloads what was watched. Called at start and after playback.
    pub fn refresh_progress(&mut self, cx: &mut Context<Self>) {
        let (api, profile, addons) = (self.api.clone(), self.profile.clone(), self.addons.clone());
        cx.spawn(async move |this, cx| {
            let result: Result<_> = async {
                let candidates = api.progress(&profile.id, "continue", 50).await?;
                Ok((candidates, api.progress(&profile.id, "status", 1000).await?))
            }
            .await;
            let Ok(items) = this.update(cx, |this, cx| {
                match result {
                    Ok((candidates, progress)) => {
                        this.candidates = candidates;
                        this.progress = progress;
                    }
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                this.update_continue_cards(cx);
                this.candidates.iter().map(catalog_item).collect::<Vec<_>>()
            }) else {
                return;
            };
            // Episode lists decide what comes next, and arrive one by one.
            let mut metas: FuturesUnordered<_> = items
                .into_iter()
                .map(|item| {
                    let addons = addons.clone();
                    async move { (load_meta(&addons, &item).await, item) }
                })
                .collect();
            while let Some((meta, item)) = metas.next().await {
                let Some(meta) = meta else { continue };
                let updated = this.update(cx, |this, cx| {
                    this.metas.insert((item.media_type, item.id), meta);
                    this.update_continue_cards(cx);
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn update_continue_cards(&mut self, cx: &mut Context<Self>) {
        let progress: Vec<_> = self
            .candidates
            .iter()
            .map(|item| item.core.clone())
            .collect();
        let (today, now) = (today(), now_ms());
        self.continue_cards = group_continue_watching(&progress)
            .into_iter()
            .filter_map(|index| {
                let entry = &self.candidates[index];
                let key = (entry.core.media_type.clone(), entry.core.media_id.clone());
                let meta = self.metas.get(&key);
                let watched: HashSet<String> = self
                    .progress
                    .iter()
                    .filter(|row| row.core.watched && row.core.media_id == entry.core.media_id)
                    .map(|row| row.core.video_id.clone())
                    .collect();
                let videos = meta.map(Meta::core_videos).unwrap_or_default();
                let decision = continue_watching(&entry.core, &videos, &today, now, &watched);
                let video = decision
                    .video_index
                    .and_then(|index| meta?.videos.get(index));
                (decision.kind != ContinueWatchingKind::Completed)
                    .then(|| continue_card(entry, meta, video, decision.kind))
            })
            .collect();
        self.list.splice(0..1, 1);
        cx.notify();
    }

    fn continue_row(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.continue_cards.is_empty() {
            return div().into_any_element();
        }
        let cards = self.continue_cards.iter().enumerate().map(|(index, card)| {
            let open = card.open.clone();
            let dots = menu_button(("continue-menu", index), "continue-card")
                .absolute()
                .right(px(8.))
                .bottom(px(12.))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_continue_menu(index, event.position(), window, cx);
                }));
            continue_card_view(index, card)
                .group("continue-card")
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(open.clone())))
                .child(dots)
        });
        let cards = div()
            .id("continue")
            .flex()
            .gap(px(GAP))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.continue_scroll)
            .children(cards);
        section("Continue Watching".into(), cards)
    }

    fn open_continue_menu(
        &self,
        index: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.continue_cards.get(index) else {
            return;
        };
        let play = if card.fraction > 0. { "Resume" } else { "Play" };
        let mut items = Vec::new();
        if card.open.start == Start::Saved {
            items.push(self.open_item(play, "play", card.open.clone(), cx));
        }
        let details = OpenTitle {
            item: card.open.item.clone(),
            video_id: None,
            start: Start::Browse,
        };
        items.push(self.open_item("Details", "info", details, cx));
        items.extend(queue::menu_items(
            &self.queue,
            card.queue_item.clone(),
            true,
            cx,
        ));
        menu::open(at, Anchor::BottomRight, items, window, cx);
    }

    fn open_item(
        &self,
        label: &'static str,
        icon: &'static str,
        open: OpenTitle,
        cx: &mut Context<Self>,
    ) -> menu::Item {
        let home = cx.weak_entity();
        menu::Item::new(label, icon, move |_, cx| {
            let _ = home.update(cx, |_, cx| cx.emit(open.clone()));
        })
    }

    fn poster_row(&self, index: usize, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.rows[index];
        let columns = poster_columns(width);
        let poster_width = (width - GAP * (columns - 1) as f32) / columns as f32;
        let poster_height = poster_width * 1.5;
        let Some(items) = &row.items else {
            // Holds the row's place while its catalog loads.
            let placeholder = div().h(px(poster_height + 28.));
            return section(row.title.clone(), placeholder);
        };
        if items.is_empty() {
            return div().into_any_element();
        }

        // Only the posters in view are built. Empty space stands in for the rest.
        let step = poster_width + GAP;
        let first = (f32::from(-row.scroll.offset().x) / step).floor().max(0.) as usize;
        let first = first.saturating_sub(1).min(items.len());
        let last = (first + columns + 3).min(items.len());
        let space = |count: usize| div().flex_none().w(px(count as f32 * step));
        let posters = items[first..last].iter().enumerate().map(|(offset, item)| {
            let open = OpenTitle {
                item: item.clone(),
                video_id: None,
                start: Start::Browse,
            };
            let state = self.watch_state(item);
            let for_menu = open.clone();
            let dots = menu_button(("poster-menu", first + offset), "poster").on_click(
                cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    let item = QueueItem::new(&for_menu.item, None);
                    let mut items = queue::menu_items(&this.queue, item, true, cx);
                    items.push(this.open_item("Details", "info", for_menu.clone(), cx));
                    menu::open(event.position(), Anchor::BottomRight, items, window, cx);
                }),
            );
            div()
                .id(first + offset)
                .group("poster")
                .flex_none()
                .w(px(poster_width))
                .mr(px(GAP))
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(open.clone())))
                .child(poster(item, (poster_width, poster_height), state))
                .child(
                    div()
                        .mt(px(8.))
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .font_weight(theme::MEDIUM)
                                .child(SharedString::from(item.name.clone())),
                        )
                        .child(dots),
                )
        });
        let posters = div()
            .id(("row", index))
            .flex()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&row.scroll)
            .child(space(first))
            .children(posters)
            .child(space(items.len() - last));
        section(row.title.clone(), posters)
    }

    fn watch_state(&self, item: &CatalogItem) -> PosterWatchState {
        let rows: Vec<_> = self
            .progress
            .iter()
            .filter(|row| row.core.media_id == item.id)
            .map(|row| row.core.clone())
            .collect();
        poster_watch_state(&rows, &item.media_type, &item.id, &[])
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width - gutter(&self.list))
            - theme::SIDEBAR
            - PADDING * 2.;
        let rows = list(
            self.list.clone(),
            cx.processor(
                move |this, index: usize, _, cx| match index.checked_sub(1) {
                    None => this.continue_row(cx),
                    Some(row) => this.poster_row(row, width, cx),
                },
            ),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(self.error.clone().map(|error| {
                div()
                    .mx(px(PADDING))
                    .mt(px(16.))
                    .p(px(16.))
                    .rounded(px(12.))
                    .bg(alpha(theme::red_950(), 0.5))
                    .text_size(px(14.))
                    .text_color(theme::red_200())
                    .child(error)
            }))
            .child(scrollbar("home-scrollbar", &self.list, rows, window, cx).flex_1())
    }
}

fn home_rows(profile: &Profile, addons: &[Addon]) -> Vec<Row> {
    let mut seen = HashSet::new();
    let mut sources = HashMap::new();
    let mut catalogs = Vec::new();
    for (index, addon) in addons.iter().enumerate() {
        for catalog in &addon.manifest.catalogs {
            // Catalogs that need a search term or genre belong on other pages.
            if catalog.extra.iter().any(|extra| extra.is_required) {
                continue;
            }
            let key = format!(
                "{}:{}:{}",
                addon.manifest_id, catalog.media_type, catalog.id
            );
            if !seen.insert(key.clone()) {
                continue;
            }
            let name = catalog
                .name
                .clone()
                .unwrap_or_else(|| format!("{} · {}", addon.manifest.name, catalog.id));
            let title = catalog_title(&name, &catalog.media_type);
            catalogs.push(HomeCatalog {
                key: key.clone(),
                title,
                extra: Default::default(),
            });
            sources.insert(key, (index, catalog));
        }
    }
    arrange_home_rows(catalogs, &profile.home_rows)
        .into_iter()
        .filter(|row| row.enabled)
        .map(|row| {
            let (addon, catalog) = sources[&row.key];
            Row {
                title: row.title.into(),
                addon,
                media_type: catalog.media_type.clone(),
                catalog_id: catalog.id.clone(),
                items: None,
                scroll: ScrollHandle::new(),
            }
        })
        .collect()
}

fn catalog_item(progress: &WatchProgress) -> CatalogItem {
    CatalogItem {
        id: progress.core.media_id.clone(),
        media_type: progress.core.media_type.clone(),
        name: progress.name.clone(),
        poster: progress.poster.clone(),
        background: None,
        description: None,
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
        queue_item: QueueItem::new(&item, video).map(|queued| QueueItem {
            artwork: queued.artwork.or_else(|| item.background.clone()),
            ..queued
        }),
        image: video
            .and_then(|video| video.thumbnail.clone())
            .or_else(|| item.background.clone())
            .or_else(|| item.poster.clone()),
        badge: continue_badge(
            progress,
            kind,
            video.and_then(|video| video.core.released.as_deref()),
        ),
        new_episode: kind == NewEpisode,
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

fn continue_card_view(index: usize, card: &ContinueCard) -> gpui::Stateful<gpui::Div> {
    let height = CARD_WIDTH * 9. / 16.;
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
        .bg(if card.new_episode {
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
        .children(card.image.clone().map(|url| {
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

/// An amber line filled to `fraction`.
pub fn progress_line(fraction: f32, height: f32) -> gpui::Div {
    div()
        .h(px(height))
        .bg(alpha(theme::white(), 0.2))
        .child(div().h_full().w(relative(fraction)).bg(theme::amber_400()))
}

fn poster(item: &CatalogItem, size: (f32, f32), state: PosterWatchState) -> gpui::Div {
    let badge = |color, name| {
        div()
            .absolute()
            .top(px(8.))
            .right(px(8.))
            .size(px(24.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(color)
            .child(icon(name, px(13.)).text_color(theme::zinc_950()))
    };
    div()
        .relative()
        .w(px(size.0))
        .h(px(size.1))
        .rounded(px(12.))
        .bg(theme::zinc_900())
        .flex()
        .items_center()
        .justify_center()
        .child(match &item.poster {
            Some(url) => artwork(url.clone(), size)
                .size_full()
                .rounded(px(12.))
                .into_any_element(),
            None => icon("film", px(24.))
                .text_color(theme::zinc_600())
                .into_any_element(),
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(12.))
                .border_1()
                .border_color(alpha(theme::white(), 0.06))
                .group_hover("poster", |ring| {
                    ring.border_color(alpha(theme::white(), 0.3))
                }),
        )
        .children(match state {
            PosterWatchState::Complete => Some(badge(theme::amber_400(), "check")),
            PosterWatchState::Partial => Some(badge(theme::zinc_200(), "clock-3")),
            PosterWatchState::Unwatched => None,
        })
}

/// The dots that open a card's menu. They show while the card's group is hovered.
fn menu_button(id: impl Into<gpui::ElementId>, group: &'static str) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .opacity(0.)
        .group_hover(group, |button| button.opacity(1.))
        .hover(|button| button.bg(theme::zinc_800()))
        .child(icon("ellipsis-vertical", px(16.)).text_color(theme::zinc_300()))
}

fn section(title: SharedString, content: impl IntoElement) -> AnyElement {
    div()
        .w_full()
        .px(px(PADDING))
        .pt(px(32.))
        .child(
            div()
                .mb(px(16.))
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(theme::SEMIBOLD)
                .child(title),
        )
        .child(content)
        .into_any_element()
}

/// The breakpoints of `apps/web/src/lib/poster-layout.ts`.
fn poster_columns(width: f32) -> usize {
    let widths = [
        (2000., 10),
        (1700., 9),
        (1400., 8),
        (1200., 7),
        (1000., 6),
        (768., 5),
        (640., 4),
    ];
    widths
        .iter()
        .find(|(minimum, _)| width >= *minimum)
        .map_or(3, |(_, columns)| *columns)
}
