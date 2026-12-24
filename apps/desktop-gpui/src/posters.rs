//! Posters, which every page that lists titles shows alike.

use crate::{
    details,
    focus::Press as _,
    hero,
    home::progress_line,
    images::artwork,
    library::{self, Key, Library},
    menu, preferences,
    queue::{self, Queue, QueueItem},
    ratings::Shown,
    theme::{self, alpha, icon},
    zoom::px,
};
use conduit_core::{
    CatalogItem,
    media::{PosterWatchState, Progress},
};
use gpui::{
    Anchor, App, ClickEvent, Context, Div, ElementId, Entity, EventEmitter, SharedString, Stateful,
    Task, Window, div, prelude::*,
};
use std::{borrow::Borrow, ops::Range, time::Duration};

pub const GAP: f32 = 12.;
const ROW_GAP: f32 = 24.;
const TITLE_LINE: f32 = 20.;
/// The height of a title under a poster in a grid.
pub const CAPTION: f32 = 8. + TITLE_LINE * 2.;

/// How long the pointer rests on a title before its page is made ready.
const REST: Duration = Duration::from_millis(100);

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
    /// Lists its episodes or sources, and never plays by itself.
    Details,
    /// Lists its episodes. A movie or an episode plays from its saved source if
    /// the settings say so.
    Browse,
    /// The same, from where it was left, without asking.
    Saved,
    /// Plays whichever source fits best.
    Automatic,
}

/// Where a poster is, which decides its menu and what a click does.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// In a row, with one line for the title.
    Home,
    Browse,
    /// Shows how far a title was watched, and plays on from there.
    Library,
}

/// What the posters of all pages share.
pub struct Posters {
    queue: Entity<Queue>,
    library: Entity<Library>,
    /// The title under the pointer, whose page is made ready.
    ahead: Option<(Key, Task<()>)>,
}

/// A title to put into collections.
pub struct Collect(pub CatalogItem);

impl EventEmitter<OpenTitle> for Posters {}
impl EventEmitter<Collect> for Posters {}

impl Posters {
    pub fn new(queue: Entity<Queue>, library: Entity<Library>, cx: &mut Context<Self>) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        Self {
            queue,
            library,
            ahead: None,
        }
    }

    pub fn queue(&self) -> Entity<Queue> {
        self.queue.clone()
    }

    /// The titles that the profile may see.
    pub fn shown<'a>(
        &self,
        items: &'a [CatalogItem],
        cx: &mut Context<Self>,
    ) -> Shown<&'a CatalogItem> {
        self.library.update(cx, |library, cx| {
            library.shown(items, |item| library::key(item), cx)
        })
    }

    pub fn is_limited(&self, cx: &App) -> bool {
        self.library.read(cx).is_limited()
    }

    /// Loads a title's details and pictures while the pointer rests on it, so
    /// that its page opens complete.
    pub fn hover(
        &mut self,
        open: &OpenTitle,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = library::key(&open.item);
        if !hovered {
            // The pointer may be on the next title already.
            self.ahead.take_if(|(ahead, _)| *ahead == key);
            return;
        }
        let open = open.clone();
        let load = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let details = this.update(cx, |this, cx| {
                this.library
                    .update(cx, |library, cx| library.details(&open.item, cx))
            });
            let Ok(details) = details else { return };
            details.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let library = this.library.read(cx);
                if let Some(meta) = library.meta(&library::key(&open.item)).cloned() {
                    details::preload(&open, &meta, window, cx);
                }
            });
        });
        self.ahead = Some((key, load));
    }

    /// A poster with its title, and a menu that shows on hover.
    pub fn card(
        &self,
        id: impl Into<ElementId>,
        item: &CatalogItem,
        place: Place,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let details = OpenTitle {
            item: item.clone(),
            video_id: None,
            start: Start::Browse,
        };
        let title_lines = if place == Place::Home { 1 } else { 2 };
        let library = self.library.read(cx);
        let key = library::key(item);
        let rows = library.progress(&key).iter().map(|row| &row.core);
        let rows = rows.filter(|_| place == Place::Library);
        let latest = rows.clone().next();
        let mut started = rows.filter(|row| !row.watched && row.position_ms >= 1000);
        let open = match started.next() {
            Some(row) => OpenTitle {
                video_id: Some(row.video_id.clone()),
                start: Start::Saved,
                ..details.clone()
            },
            None => details.clone(),
        };
        let fraction = latest.filter(|row| row.duration_ms > 0).map_or(0., |row| {
            (row.position_ms as f32 / row.duration_ms as f32).min(1.)
        });
        let resumable = latest.is_some_and(is_well_started);
        let outdated =
            place == Place::Library && library.looked_up(&key) && library.meta(&key).is_none();
        let for_menu = open.clone();
        let ahead = open.clone();
        let dots = menu_button(
            "menu",
            "poster",
            cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let posters = cx.entity();
                let item = QueueItem::new(&details.item, None);
                let queue = queue::menu_items(&this.queue, item, true, cx);
                let details = OpenTitle {
                    start: Start::Details,
                    ..details.clone()
                };
                let details = open_item(&posters, "Details", "info", details);
                let (mark, save) = library_items(&this.library, &for_menu.item, place, cx);
                let collect = this.library.read(cx).has_collections().then(|| {
                    let (posters, item) = (posters.downgrade(), for_menu.item.clone());
                    menu::Item::new("Add to collection…", "layers", move |_, cx| {
                        let collect = Collect(item.clone());
                        let _ = posters.update(cx, |_, cx| cx.emit(collect));
                    })
                });
                let mut items = Vec::new();
                if place == Place::Library {
                    items.push(open_item(&posters, "Play", "play", for_menu.clone()));
                    items.extend([details, mark]);
                    items.extend(collect);
                    items.extend(queue);
                    items.extend(save);
                } else {
                    items.push(mark);
                    items.extend(save);
                    items.extend(collect);
                    items.extend(queue);
                    items.push(details);
                }
                menu::open(event.position(), Anchor::BottomRight, items, window, cx);
            }),
        );
        let state = self
            .library
            .update(cx, |library, cx| library.watch_state(item, cx));
        let rating = preferences::poster_ratings()
            .then(|| {
                let meta = self.library.read(cx).meta(&key);
                let known = meta.and_then(|meta| meta.rating.as_deref());
                hero::rating(item.imdb_rating.as_deref()).or_else(|| hero::rating(known))
            })
            .flatten()
            .map(rating_badge);
        let title = div()
            .flex_1()
            .min_w_0()
            .text_size(px(14.))
            .line_height(px(TITLE_LINE))
            .font_weight(theme::MEDIUM)
            .child(
                div()
                    .line_clamp(if outdated { 1 } else { title_lines })
                    .text_ellipsis()
                    .child(SharedString::from(item.name.clone())),
            )
            .when(outdated, |title| {
                title.child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(theme::warning_400())
                        .child("Using saved details · source unavailable"),
                )
            });
        div()
            .id(id)
            .group("poster")
            .w(px(width))
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hovered, window, cx| {
                this.hover(&ahead, *hovered, window, cx);
            }))
            .on_press_picture(
                width * 1.5,
                cx.listener(move |_, _, _, cx| cx.emit(open.clone())),
            )
            .child(with_progress(
                poster(item, (width, width * 1.5), state).children(rating),
                fraction,
                resumable,
            ))
            .map(|card| {
                if !preferences::poster_titles() {
                    return card.relative().child(
                        dots.absolute()
                            .right(px(8.))
                            .bottom(px(8.))
                            .group_hover("poster", |dots| dots.bg(alpha(theme::zinc_950(), 0.8))),
                    );
                }
                card.child(
                    div()
                        .mt(px(8.))
                        .h(px(TITLE_LINE * title_lines as f32))
                        .flex()
                        .child(title)
                        .child(dots.mt(px(-4.))),
                )
            })
    }

    /// Titles in rows, and the height they take. `view` is the part on screen,
    /// measured from the top of the grid. Only the posters in it are built.
    pub fn grid<T: Borrow<CatalogItem>>(
        &self,
        items: &[T],
        place: Place,
        width: f32,
        view: Range<f32>,
        cx: &mut Context<Self>,
    ) -> (Div, f32) {
        let caption = if preferences::poster_titles() {
            CAPTION
        } else {
            0.
        };
        lay_out(items.len(), caption, width, view, |index, width| {
            self.card(index, items[index].borrow(), place, width, cx)
        })
    }
}

/// Places posters in rows, for `Posters::grid` and for pages with posters of
/// their own. `caption` is the height of what is below a poster.
pub fn lay_out(
    count: usize,
    caption: f32,
    width: f32,
    view: Range<f32>,
    mut card: impl FnMut(usize, f32) -> Stateful<Div>,
) -> (Div, f32) {
    let columns = poster_columns(width);
    let poster_width = (width - GAP * (columns - 1) as f32) / columns as f32;
    let row_height = poster_width * 1.5 + caption + ROW_GAP;
    let rows = count.div_ceil(columns);
    let height = (rows as f32 * row_height - ROW_GAP).max(0.);
    // One more on each side, for Tab to go to.
    let first = ((view.start / row_height).floor() - 1.).max(0.) as usize * columns;
    let last = ((view.end / row_height).ceil() + 1.).max(0.) as usize * columns;
    let last = last.min(count);
    let cards = (first.min(last)..last).map(|index| {
        let (row, column) = (index / columns, index % columns);
        card(index, poster_width)
            .absolute()
            .top(px(row as f32 * row_height))
            .left(px(column as f32 * (poster_width + GAP)))
    });
    let grid = div().relative().h(px(height)).children(cards);
    (grid, height)
}

/// A poster that shows how far its title was watched, with `below` under the
/// title.
pub fn watching(
    item: &CatalogItem,
    width: f32,
    fraction: f32,
    resumable: bool,
    dots: Stateful<Div>,
    below: Div,
) -> Div {
    let name = div()
        .h(px(TITLE_LINE * 2.))
        .line_clamp(2)
        .text_ellipsis()
        .text_size(px(14.))
        .line_height(px(TITLE_LINE))
        .font_weight(theme::MEDIUM)
        .child(SharedString::from(item.name.clone()));
    let picture = poster(item, (width, width * 1.5), PosterWatchState::Unwatched);
    div()
        .group("poster")
        .w(px(width))
        .cursor_pointer()
        .child(with_progress(picture, fraction, resumable))
        .child(
            div()
                .mt(px(8.))
                .flex()
                .child(div().flex_1().min_w_0().child(name).child(below))
                .child(dots.mt(px(-4.))),
        )
}

fn with_progress(poster: Div, fraction: f32, resumable: bool) -> Div {
    poster
        .when(fraction > 0., |poster| {
            poster.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(12.))
                    .overflow_hidden()
                    .child(progress_line(fraction, 4.).absolute().bottom_0().w_full()),
            )
        })
        .when(resumable, |poster| poster.child(resume_mark()))
}

/// Whether enough was watched to offer going on.
pub fn is_well_started(row: &Progress) -> bool {
    let fraction = row.position_ms as f64 / row.duration_ms.max(1) as f64;
    !row.watched && row.duration_ms > 0 && row.position_ms >= 30_000 && fraction < 0.9
}

/// Clicking anywhere on the poster resumes, so this is only a picture.
fn resume_mark() -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("resume")
                .size(px(56.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(alpha(theme::white(), 0.8))
                .bg(alpha(theme::zinc_950(), 0.65))
                .hover(|mark| {
                    mark.bg(theme::emerald_500())
                        .border_color(theme::emerald_400())
                })
                .child(icon("play-filled", px(23.)).text_color(theme::white())),
        )
}

/// The menu entries that mark a title as watched and that save it, if it can
/// be saved.
fn library_items(
    library: &Entity<Library>,
    item: &CatalogItem,
    place: Place,
    cx: &mut App,
) -> (menu::Item, Option<menu::Item>) {
    let complete = library.update(cx, |library, cx| library.watch_state(item, cx))
        == PosterWatchState::Complete;
    let key = library::key(item);
    let (saved, loaded, busy) = {
        let library = library.read(cx);
        (
            library.is_saved(&key),
            library.items().is_some(),
            library.is_busy(&key),
        )
    };
    let entry = |label, icon, change: fn(&mut Library, &CatalogItem, &mut Context<Library>)| {
        let (library, item) = (library.downgrade(), item.clone());
        menu::Item::new(label, icon, move |_, cx| {
            let _ = library.update(cx, |library, cx| change(library, &item, cx));
        })
        .disabled(busy)
    };
    let mark = match (item.media_type.as_str(), complete) {
        ("series", true) => "Mark series unwatched",
        ("series", false) => "Mark series watched",
        (_, true) => "Mark unwatched",
        (_, false) => "Mark watched",
    };
    let label = if saved {
        "Remove from library"
    } else {
        "Add to library"
    };
    let mark = entry(mark, "check", Library::toggle_watched);
    let save = if place == Place::Library {
        entry(label, "trash-2", Library::toggle_saved).destructive()
    } else {
        entry(label, "bookmark", Library::toggle_saved)
    };
    let save = library::can_save(item).then(|| save.disabled(busy || !loaded));
    (mark, save)
}

/// Saves a title, or takes it out again. Not there until the library is known.
pub fn library_button(
    id: &'static str,
    library: &Entity<Library>,
    item: &CatalogItem,
    cx: &App,
) -> Option<Stateful<Div>> {
    let known = library.read(cx);
    known.items().filter(|_| library::can_save(item))?;
    let (name, label, color) = if known.is_saved(&library::key(item)) {
        ("check", "Remove from library", theme::amber_300())
    } else {
        ("plus", "Add to library", theme::zinc_100())
    };
    let glyph = icon(name, px(16.)).text_color(color);
    let (library, item) = (library.clone(), item.clone());
    Some(
        theme::secondary_button(id, glyph)
            .text_color(color)
            .child(label)
            .on_press(move |_, _, cx| {
                library.update(cx, |library, cx| library.toggle_saved(&item, cx));
            }),
    )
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
    let badge = |color, name, glyph| {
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
            .shadow_md()
            .child(icon(name, px(14.)).text_color(glyph))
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
            PosterWatchState::Complete => {
                Some(badge(theme::emerald_400(), "check", theme::emerald_950()))
            }
            PosterWatchState::Partial => {
                Some(badge(theme::amber_400(), "minus", theme::amber_950()))
            }
            PosterWatchState::Unwatched => None,
        })
}

/// The IMDb rating, in the corner the watched mark leaves free.
fn rating_badge(rating: String) -> Div {
    div()
        .absolute()
        .top(px(8.))
        .left(px(8.))
        .h(px(24.))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(6.))
        .bg(alpha(theme::zinc_950(), 0.8))
        .text_size(px(12.))
        .font_weight(theme::SEMIBOLD)
        .text_color(theme::white())
        .child(icon("star", px(11.)).text_color(theme::zinc_300()))
        .child(rating)
}

/// The dots that open a card's menu. They show while the card's group is hovered.
pub fn menu_button(
    id: impl Into<gpui::ElementId>,
    group: &'static str,
    listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let dots = icon("ellipsis-vertical", px(16.)).text_color(theme::zinc_300());
    div()
        .id(id)
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|button| button.bg(theme::zinc_800()))
        .on_press_hidden(group, dots, listener)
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
