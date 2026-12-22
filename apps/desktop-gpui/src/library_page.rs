//! The titles a profile saved, as in `apps/web/src/components/library-view.tsx`.

use crate::{
    library::{self, Library, series_videos},
    page::{self, PADDING},
    posters::{Place, Posters},
    scrollbar::scrollbar,
    select::{self, select},
    theme,
};
use conduit_core::{
    CatalogItem,
    media::{LibrarySort, order_library},
};
use gpui::{
    Context, Entity, EventEmitter, IntoElement, Render, ScrollHandle, Window, div, point,
    prelude::*, px,
};
use std::collections::HashMap;

/// Titles on one page.
const PAGE: usize = 48;
const TYPES: [(Option<&str>, &str); 3] = [
    (None, "All types"),
    (Some("movie"), "Movies"),
    (Some("series"), "Series"),
];
const SORTS: [(LibrarySort, &str); 5] = [
    (LibrarySort::LastWatched, "By last watched"),
    (LibrarySort::Name, "By name"),
    (LibrarySort::NameDesc, "By name descending"),
    (LibrarySort::Watched, "By watched"),
    (LibrarySort::NotWatched, "By not watched"),
];

pub struct LibraryPage {
    library: Entity<Library>,
    posters: Entity<Posters>,
    /// Places in `TYPES` and `SORTS`.
    media_type: usize,
    sort: usize,
    page: usize,
    /// All titles that match, in order. `None` while something is missing.
    items: Option<Vec<CatalogItem>>,
    scroll: ScrollHandle,
}

/// The empty library offers to look for titles.
pub struct Browse;

impl EventEmitter<Browse> for LibraryPage {}

impl LibraryPage {
    pub fn new(library: Entity<Library>, posters: Entity<Posters>, cx: &mut Context<Self>) -> Self {
        cx.observe(&library, |this, _, cx| this.arrange(cx))
            .detach();
        cx.observe(&posters, |_, _, cx| cx.notify()).detach();
        let mut page = Self {
            library,
            posters,
            media_type: 0,
            sort: 0,
            page: 0,
            items: None,
            scroll: ScrollHandle::new(),
        };
        page.arrange(cx);
        page
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        let (media_type, sort) = (TYPES[self.media_type].0, SORTS[self.sort].0);
        let page = self.page;
        self.items = self.library.update(cx, |library, cx| {
            arrange(library, media_type, sort, page, cx)
        });
        let count = self.items.as_ref().map_or(0, Vec::len);
        if self.items.is_some() {
            self.page = self.page.min(count.saturating_sub(1) / PAGE);
        }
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
}

/// The titles in order, or `None` while details that the order needs are being
/// looked up.
fn arrange(
    library: &mut Library,
    media_type: Option<&str>,
    sort: LibrarySort,
    page: usize,
    cx: &mut Context<Library>,
) -> Option<Vec<CatalogItem>> {
    let items: Vec<_> = library
        .items()?
        .iter()
        .filter(|item| media_type.is_none_or(|kind| item.core.media_type == kind))
        .cloned()
        .collect();
    let mut episodes = HashMap::new();
    if matches!(sort, LibrarySort::Watched | LibrarySort::NotWatched) {
        let series = items.iter().filter(|item| item.core.media_type == "series");
        let mut missing = false;
        for item in series {
            library.want(&item.catalog_item(), cx);
            let key = item.key();
            missing |= !library.looked_up(&key);
            let videos = library.meta(&key).map(|meta| series_videos(&meta.videos));
            let ids = videos.into_iter().flatten().map(|video| video.core.id);
            episodes.insert(format!("{}:{}", key.0, key.1), ids.collect());
        }
        if missing {
            return None;
        }
    }
    let core: Vec<_> = items.iter().map(|item| item.core.clone()).collect();
    let order = order_library(&core, &library.all_progress(), sort, &episodes);
    let mut items: Vec<_> = order
        .into_iter()
        .map(|index| items[index].catalog_item())
        .collect();
    // Add-ons may have a newer name or poster than the saved ones.
    for item in items.iter_mut().skip(page * PAGE).take(PAGE) {
        library.want(item, cx);
        if let Some(meta) = library.meta(&library::key(item)) {
            item.name = meta.name.clone();
            item.poster = meta.poster.clone().or(item.poster.take());
            item.background = meta.background.clone().or(item.background.take());
        }
    }
    Some(items)
}

impl Render for LibraryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (media_type, sort) = (self.media_type, self.sort);
        let this = cx.weak_entity();
        let types = select(
            "library-type",
            TYPES.map(|(_, label)| label.into()).to_vec(),
            media_type,
            false,
            move |chosen, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose(chosen, sort, cx));
            },
        );
        let this = cx.weak_entity();
        let sorts = select(
            "library-sort",
            SORTS.map(|(_, label)| label.into()).to_vec(),
            sort,
            false,
            move |chosen, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose(media_type, chosen, cx));
            },
        );
        let top = page::TOP + page::HEADER + select::HEIGHT + 36.;
        let library = self.library.read(cx);
        let (error, empty) = (
            library.error(),
            library.items().is_some_and(<[_]>::is_empty),
        );
        let content = match &self.items {
            None if error.is_some() => div(),
            None => page::loading("Loading your library…"),
            Some(items) if items.is_empty() && !empty => {
                page::message("film", "No titles match this filter", "")
            }
            Some(items) if items.is_empty() => page::message(
                "film",
                "Nothing saved yet",
                "Titles you add to your library show up here.",
            )
            .child(
                theme::button("browse-titles", "Browse titles")
                    .mt(px(20.))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Browse))),
            ),
            Some(items) => {
                let width = page::width(&self.scroll, window, cx);
                let view = page::view(&self.scroll, top, window);
                let start = (self.page * PAGE).min(items.len());
                let shown = &items[start..(start + PAGE).min(items.len())];
                let (grid, _) = self.posters.update(cx, |posters, cx| {
                    posters.grid(shown, Place::Library, width, view, cx)
                });
                let pages = items.len().div_ceil(PAGE);
                let turn = |id, name, page: Option<usize>| {
                    page::turn_button(id, name, page.is_none()).when_some(page, |button, page| {
                        button.on_click(cx.listener(move |this, _, _, cx| this.turn_to(page, cx)))
                    })
                };
                let controls = (pages > 1).then(|| {
                    let next = Some(self.page + 1).filter(|page| *page < pages);
                    div()
                        .mt(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(16.))
                        .child(turn(
                            "previous-page",
                            "chevron-left",
                            self.page.checked_sub(1),
                        ))
                        .child(
                            div()
                                .min_w(px(112.))
                                .text_center()
                                .text_size(px(14.))
                                .text_color(theme::zinc_400())
                                .child(format!("Page {} of {pages}", self.page + 1)),
                        )
                        .child(turn("next-page", "chevron-right", next))
                });
                div().child(grid).children(controls)
            }
        };
        let page = div()
            .id("library")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(PADDING))
            .py(px(page::TOP))
            .child(page::header(
                "Library",
                "Movies and series saved to this profile.",
                div(),
            ))
            .child(div().flex().gap(px(12.)).child(types).child(sorts))
            .children(error.map(|error| page::error(error).mt(px(32.))))
            .child(content.mt(px(36.)));
        scrollbar("library-scrollbar", &self.scroll, page, window, cx).size_full()
    }
}
