//! Posters, which every page that lists titles shows alike.

use crate::{
    api::WatchProgress,
    images::artwork,
    menu,
    queue::{self, Queue, QueueItem},
    theme::{self, alpha, icon},
};
use conduit_core::{
    CatalogItem,
    media::{PosterWatchState, poster_watch_state},
};
use gpui::{
    Anchor, ClickEvent, Context, Div, ElementId, Entity, EventEmitter, SharedString, Stateful, div,
    prelude::*, px,
};
use std::{ops::Range, rc::Rc};

pub const GAP: f32 = 12.;
const ROW_GAP: f32 = 24.;
const TITLE_LINE: f32 = 20.;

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

/// What the posters of all pages share.
pub struct Posters {
    queue: Entity<Queue>,
    progress: Rc<[WatchProgress]>,
}

impl EventEmitter<OpenTitle> for Posters {}

impl Posters {
    pub fn new(queue: Entity<Queue>) -> Self {
        Self {
            queue,
            progress: Rc::new([]),
        }
    }

    pub fn queue(&self) -> Entity<Queue> {
        self.queue.clone()
    }

    /// Everything the profile watched, which decides the badges.
    pub fn progress(&self) -> Rc<[WatchProgress]> {
        self.progress.clone()
    }

    pub fn set_progress(&mut self, progress: Vec<WatchProgress>, cx: &mut Context<Self>) {
        self.progress = progress.into();
        cx.notify();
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

    /// A poster with its title, and a menu that shows on hover.
    pub fn card(
        &self,
        id: impl Into<ElementId>,
        item: &CatalogItem,
        width: f32,
        title_lines: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = OpenTitle {
            item: item.clone(),
            video_id: None,
            start: Start::Browse,
        };
        let for_menu = open.clone();
        let dots = menu_button("menu", "poster").on_click(cx.listener(
            move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let item = QueueItem::new(&for_menu.item, None);
                let mut items = queue::menu_items(&this.queue, item, true, cx);
                items.push(open_item(&cx.entity(), "Details", "info", for_menu.clone()));
                menu::open(event.position(), Anchor::BottomRight, items, window, cx);
            },
        ));
        let title = div()
            .flex_1()
            .min_w_0()
            .line_clamp(title_lines)
            .text_ellipsis()
            .text_size(px(14.))
            .line_height(px(TITLE_LINE))
            .font_weight(theme::MEDIUM)
            .child(SharedString::from(item.name.clone()));
        div()
            .id(id)
            .group("poster")
            .w(px(width))
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(open.clone())))
            .child(poster(item, (width, width * 1.5), self.watch_state(item)))
            .child(
                div()
                    .mt(px(8.))
                    .h(px(TITLE_LINE * title_lines as f32))
                    .flex()
                    .child(title)
                    .child(dots.mt(px(-4.))),
            )
    }

    /// Titles in rows, and the height they take. `view` is the part on screen,
    /// measured from the top of the grid. Only the posters in it are built.
    pub fn grid(
        &self,
        items: &[CatalogItem],
        width: f32,
        view: Range<f32>,
        cx: &mut Context<Self>,
    ) -> (Div, f32) {
        let columns = poster_columns(width);
        let poster_width = (width - GAP * (columns - 1) as f32) / columns as f32;
        let row_height = poster_width * 1.5 + 8. + TITLE_LINE * 2. + ROW_GAP;
        let rows = items.len().div_ceil(columns);
        let height = (rows as f32 * row_height - ROW_GAP).max(0.);
        let first = (view.start / row_height).floor().max(0.) as usize * columns;
        let last = (view.end / row_height).ceil().max(0.) as usize * columns;
        let last = last.min(items.len());
        let cards = (first.min(last)..last).map(|index| {
            let (row, column) = (index / columns, index % columns);
            self.card(index, &items[index], poster_width, 2, cx)
                .absolute()
                .top(px(row as f32 * row_height))
                .left(px(column as f32 * (poster_width + GAP)))
        });
        let grid = div().relative().h(px(height)).children(cards);
        (grid, height)
    }
}

pub fn open_item(
    posters: &Entity<Posters>,
    label: &'static str,
    icon: &'static str,
    open: OpenTitle,
) -> menu::Item {
    let posters = posters.downgrade();
    menu::Item::new(label, icon, move |_, cx| {
        let _ = posters.update(cx, |_, cx| cx.emit(open.clone()));
    })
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
pub fn menu_button(id: impl Into<gpui::ElementId>, group: &'static str) -> Stateful<gpui::Div> {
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

/// The breakpoints of `apps/web/src/lib/poster-layout.ts`.
pub fn poster_columns(width: f32) -> usize {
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
