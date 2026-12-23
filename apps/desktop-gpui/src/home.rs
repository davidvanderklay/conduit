//! Home: Continue Watching and one row per add-on catalog.

use crate::{
    api::{Addon, Profile, WatchProgress},
    images::artwork,
    library::{self, Library},
    menu,
    meta::{Meta, Video, catalog_title, continue_badge, now_ms, today},
    page::{self, PADDING},
    posters::{GAP, OpenTitle, Place, Posters, Start, menu_button, open_item, poster_columns},
    queue::{self, QueueItem},
    scrollbar::{gutter, scrollbar},
    theme::{self, alpha},
};
use conduit_core::{
    CatalogDescriptor, CatalogItem,
    home::{HomeCatalog, HomeRow, HomeRowSetting, arrange_home_rows},
    media::{ContinueWatchingKind, continue_watching, group_continue_watching},
};
use gpui::{
    Anchor, AnyElement, ClickEvent, Context, Entity, IntoElement, ListAlignment, ListState, Pixels,
    Point, Render, ScrollHandle, SharedString, Window, div, linear_color_stop, linear_gradient,
    list, prelude::*, px, relative,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

const CARD_WIDTH: f32 = 300.;

pub struct Home {
    addons: Arc<[Addon]>,
    library: Entity<Library>,
    posters: Entity<Posters>,
    rows: Vec<Row>,
    continue_cards: Vec<ContinueCard>,
    continue_scroll: ScrollHandle,
    /// One entry for Continue Watching, then one per row. Rows without titles
    /// are empty, so rows that load late never move the scroll position.
    list: ListState,
    error: Option<SharedString>,
}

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
        profile: &Profile,
        library: Entity<Library>,
        posters: Entity<Posters>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&posters, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |this, _, cx| this.update_continue_cards(cx))
            .detach();
        let addons = library.read(cx).addons();
        let rows = home_rows(profile, &addons);
        let list = ListState::new(rows.len() + 1, ListAlignment::Top, px(400.)).measure_all();
        let mut home = Self {
            addons,
            library,
            posters,
            rows,
            continue_cards: Vec::new(),
            continue_scroll: ScrollHandle::new(),
            list,
            error: None,
        };
        home.load_rows(cx);
        home.update_continue_cards(cx);
        home
    }

    fn load_rows(&mut self, cx: &mut Context<Self>) {
        for (index, row) in self.rows.iter().enumerate() {
            let addons = self.addons.clone();
            let (addon, media_type, id) =
                (row.addon, row.media_type.clone(), row.catalog_id.clone());
            cx.spawn(async move |this, cx| {
                let result = addons[addon].catalog(&media_type, &id, Vec::new()).await;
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

    fn update_continue_cards(&mut self, cx: &mut Context<Self>) {
        self.library.clone().update(cx, |library, cx| {
            // Episode lists decide what comes next.
            let items: Vec<_> = library.candidates().iter().map(catalog_item).collect();
            for item in &items {
                library.want(item, cx);
            }
            self.set_continue_cards(library);
        });
        self.list.splice(0..1, 1);
        cx.notify();
    }

    fn set_continue_cards(&mut self, library: &Library) {
        let candidates = library.candidates();
        let progress: Vec<_> = candidates.iter().map(|item| item.core.clone()).collect();
        let (today, now) = (today(), now_ms());
        self.continue_cards = group_continue_watching(&progress)
            .into_iter()
            .filter_map(|index| {
                let entry = &candidates[index];
                let key = library::key(&catalog_item(entry));
                let meta = library.meta(&key);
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
                (decision.kind != ContinueWatchingKind::Completed)
                    .then(|| continue_card(entry, meta, video, decision.kind))
            })
            .collect();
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
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.posters.update(cx, |_, cx| cx.emit(open.clone()));
                }))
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
            items.push(open_item(&self.posters, play, "play", card.open.clone()));
        }
        let details = OpenTitle {
            item: card.open.item.clone(),
            video_id: None,
            start: Start::Browse,
        };
        items.push(open_item(&self.posters, "Details", "info", details));
        let queue = self.posters.read(cx).queue();
        items.extend(queue::menu_items(&queue, card.queue_item.clone(), true, cx));
        menu::open(at, Anchor::BottomRight, items, window, cx);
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
        // A fast wheel puts the offset past either end until the next layout.
        let scrolled = (-row.scroll.offset().x).clamp(px(0.), row.scroll.max_offset().x);
        let first = (f32::from(scrolled) / step).floor().max(0.) as usize;
        let first = first.saturating_sub(1).min(items.len());
        let last = (first + columns + 3).min(items.len());
        let space = |count: usize| div().flex_none().w(px(count as f32 * step));
        let posters: Vec<_> = self.posters.update(cx, |posters, cx| {
            (first..last)
                .map(|index| {
                    let card = posters.card(index, &items[index], Place::Home, poster_width, cx);
                    card.flex_none().mr(px(GAP))
                })
                .collect()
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
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width - gutter(&self.list, cx))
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
        let error = self.library.read(cx).error().or(self.error.clone());
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(error.map(|error| page::error(error).mx(px(PADDING)).mt(px(16.))))
            .child(scrollbar("home-scrollbar", &self.list, rows, window, cx).flex_1())
    }
}

/// A catalog that Home can show.
pub struct HomeSource<'a> {
    pub row: HomeRow,
    /// The add-on it is from.
    pub addon: usize,
    catalog: &'a CatalogDescriptor,
}

/// Every catalog Home can show, in the saved order and with the saved titles.
pub fn home_sources<'a>(addons: &'a [Addon], saved: &[HomeRowSetting]) -> Vec<HomeSource<'a>> {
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
            if sources.contains_key(&key) {
                continue;
            }
            let name = catalog
                .name
                .clone()
                .unwrap_or_else(|| format!("{} · {}", addon.manifest.name, catalog.id));
            catalogs.push(HomeCatalog {
                key: key.clone(),
                title: catalog_title(&name, &catalog.media_type),
                extra: Default::default(),
            });
            sources.insert(key, (index, catalog));
        }
    }
    let rows = arrange_home_rows(catalogs, saved).into_iter();
    rows.map(|row| {
        let (addon, catalog) = sources[&row.key];
        HomeSource {
            row,
            addon,
            catalog,
        }
    })
    .collect()
}

fn home_rows(profile: &Profile, addons: &[Addon]) -> Vec<Row> {
    let sources = home_sources(addons, &profile.home_rows).into_iter();
    sources
        .filter(|source| source.row.enabled)
        .map(|source| Row {
            title: source.row.title.into(),
            addon: source.addon,
            media_type: source.catalog.media_type.clone(),
            catalog_id: source.catalog.id.clone(),
            items: None,
            scroll: ScrollHandle::new(),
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
