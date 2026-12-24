//! Searches every add-on that can, as `apps/web/src/lib/search.ts` does.

use crate::{
    api::Addon,
    input::{Kind, TextField},
    meta::media_type_label,
    page::{self, PADDING},
    posters::{Place, Posters},
    ratings,
    scrollbar::scrollbar,
    theme::{self, icon},
    zoom::px,
};
use anyhow::Result;
use conduit_core::{CatalogDescriptor, CatalogItem};
use futures::{StreamExt as _, stream::FuturesOrdered};
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, ScrollHandle, SharedString, Task, Window, div,
    point, prelude::*,
};
use std::{collections::HashSet, sync::Arc, time::Duration};

/// How long typing has to rest before a search starts.
const REST: Duration = Duration::from_millis(350);
const SECTION_TITLE: f32 = 28. + 16.;
const SECTION_GAP: f32 = 48.;

/// The field in the header, and the page that covers the others while the
/// field has text.
pub struct Search {
    pub field: Entity<TextField>,
    addons: Arc<[Addon]>,
    posters: Entity<Posters>,
    query: String,
    /// Those of the last search stay until this one finds something.
    found: Option<Found>,
    /// Some add-ons have not answered yet, or have not been asked.
    busy: bool,
    /// Replacing it cancels the previous search.
    searching: Task<()>,
    scroll: ScrollHandle,
}

#[derive(Clone, Default)]
struct Found {
    /// Types and ids.
    titles: HashSet<(String, String)>,
    failed: usize,
    sections: Vec<Section>,
}

#[derive(Clone)]
struct Section {
    title: String,
    addon: String,
    items: Vec<CatalogItem>,
}

impl Search {
    pub fn new(addons: Arc<[Addon]>, posters: Entity<Posters>, cx: &mut Context<Self>) -> Self {
        let field =
            cx.new(|cx| TextField::new("Search", "Search or paste a link", Kind::Search, cx));
        cx.observe(&field, |this, _, cx| this.typed(cx)).detach();
        cx.observe(&posters, |_, _, cx| cx.notify()).detach();
        Self {
            field,
            addons,
            posters,
            query: String::new(),
            found: None,
            busy: false,
            searching: Task::ready(()),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn set_addons(&mut self, addons: Arc<[Addon]>, cx: &mut Context<Self>) {
        self.addons = addons;
        // The same search may find something else now.
        self.start(self.query.clone(), cx);
    }

    pub fn is_open(&self, cx: &App) -> bool {
        !self.field.read(cx).text().is_empty()
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_text("", cx));
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let query = self.field.read(cx).text().trim().to_owned();
        if query.is_empty() {
            self.start(query, cx);
            return;
        }
        self.searching = if query == self.query && !self.busy {
            Task::ready(())
        } else {
            self.busy = can_search(&self.addons);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REST).await;
                let _ = this.update(cx, |this, cx| this.start(query, cx));
            })
        };
    }

    fn start(&mut self, query: String, cx: &mut Context<Self>) {
        self.query = query.clone();
        self.busy = !query.is_empty() && can_search(&self.addons);
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
        if !self.busy {
            self.found = None;
            self.searching = Task::ready(());
            return;
        }
        let addons = self.addons.clone();
        self.searching = cx.spawn(async move |this, cx| {
            let sources = addons.iter().flat_map(|addon| {
                let catalogs = addon.manifest.catalogs.iter();
                let catalogs = catalogs.filter(|catalog| is_searchable(catalog));
                catalogs.map(move |catalog| (addon, catalog))
            });
            // All are asked at once. Showing them in the order of the add-ons
            // means that nothing moves when a slow one answers.
            let mut answers: FuturesOrdered<_> = sources
                .map(|(addon, catalog)| {
                    let query = &query;
                    async move {
                        let items = addon.search(&catalog.media_type, &catalog.id, query).await;
                        if let Err(error) = &items {
                            eprintln!("{} did not answer a search: {error:#}", addon.manifest.name);
                        }
                        (
                            media_type_label(&catalog.media_type),
                            addon.manifest.name.clone(),
                            items,
                        )
                    }
                })
                .collect();
            let mut found = Found::default();
            loop {
                let answer = answers.next().await;
                let busy = answer.is_some();
                if let Some((title, addon, items)) = answer {
                    found.add(title, addon, items);
                }
                if busy && found.sections.is_empty() {
                    continue;
                }
                let _ = this.update(cx, |this, cx| {
                    this.found = Some(found.clone());
                    this.busy = busy;
                    cx.notify();
                });
                if !busy {
                    return;
                }
            }
        });
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let count = self.posters.update(cx, |posters, cx| {
            let sections = self.found.iter().flat_map(|found| &found.sections);
            let shown = sections.map(|section| posters.shown(&section.items, cx).items.len());
            shown.sum::<usize>()
        });
        let description = match &self.found {
            Some(_) if !self.busy => match count {
                1 => "1 title from your add-ons".into(),
                count => format!("{count} titles from your add-ons"),
            },
            _ => "Searching your add-ons…".into(),
        };
        let failed = self.found.as_ref().map_or(0, |found| found.failed);
        let unavailable = (failed > 0).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme::warning_300())
                .child(icon("circle-alert", px(14.)).text_color(theme::warning_300()))
                .child(format!("{} unavailable", sources(failed)))
        });
        let title = format!("Results for “{}”", self.field.read(cx).text().trim());
        page::header(title, description, div().children(unavailable))
    }

    /// The part of the page below its header.
    fn results(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        if !can_search(&self.addons) {
            return page::message(
                "search",
                "No searchable add-ons",
                "Install or enable an add-on that exposes a catalog with search support.",
            );
        }
        let found = self.found.as_ref();
        let Some(found) = found.filter(|found| !self.busy || !found.sections.is_empty()) else {
            // Nothing is searched for until there is more than spaces.
            return if self.busy {
                page::loading("Searching your add-ons…")
            } else {
                div()
            };
        };
        if found.sections.is_empty() {
            let why = if found.failed > 0 {
                format!("{} could not be reached.", sources(found.failed))
            } else {
                "Try another title or spelling.".into()
            };
            return page::message("search", format!("No results for “{}”", self.query), why);
        }
        let width = page::width(&self.scroll, window, cx);
        let mut top = page::TOP + page::HEADER;
        let mut checking = false;
        let sections = found
            .sections
            .iter()
            .enumerate()
            .filter_map(|(index, section)| {
                let shown =
                    (self.posters).update(cx, |posters, cx| posters.shown(&section.items, cx));
                checking |= shown.checking;
                if shown.items.is_empty() {
                    return None;
                }
                top += SECTION_TITLE;
                let view = page::view(&self.scroll, top, window);
                let (grid, height) = self.posters.update(cx, |posters, cx| {
                    posters.grid(&shown.items, Place::Browse, width, view, cx)
                });
                top += height + SECTION_GAP;
                let title = div()
                    .h(px(SECTION_TITLE))
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(theme::SEMIBOLD)
                    .child(section.title.clone())
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::NORMAL)
                            .text_color(theme::zinc_400())
                            .child(section.addon.clone()),
                    );
                Some(div().id(index).mb(px(SECTION_GAP)).child(title).child(grid))
            });
        let sections: Vec<_> = sections.collect();
        if sections.is_empty() {
            return ratings::notice(checking);
        }
        div().children(sections)
    }
}

impl Render for Search {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .id("search")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(PADDING))
            .pt(px(page::TOP))
            .child(self.header(cx))
            .child(self.results(window, cx));
        scrollbar("search-scrollbar", &self.scroll, page, window, cx).size_full()
    }
}

fn sources(count: usize) -> SharedString {
    match count {
        1 => "1 source".into(),
        count => format!("{count} sources").into(),
    }
}

fn can_search(addons: &[Addon]) -> bool {
    let mut catalogs = addons.iter().flat_map(|addon| &addon.manifest.catalogs);
    catalogs.any(is_searchable)
}

/// Whether a catalog takes a search term and needs nothing else.
fn is_searchable(catalog: &CatalogDescriptor) -> bool {
    let extras = &catalog.extra;
    extras.iter().any(|extra| extra.name == "search")
        && (extras.iter()).all(|extra| !extra.is_required || extra.name == "search")
}

impl Found {
    /// Adds the answer of one source. A title that several sources know is
    /// listed under the first of them.
    fn add(&mut self, title: String, addon: String, items: Result<Vec<CatalogItem>>) {
        let Ok(mut items) = items else {
            self.failed += 1;
            return;
        };
        let seen = &mut self.titles;
        items.retain(|item| seen.insert((item.media_type.clone(), item.id.clone())));
        if !items.is_empty() {
            self.sections.push(Section {
                title,
                addon,
                items,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_catalogs_that_need_nothing_but_a_term_are_searched() {
        let searchable = |extra| {
            let catalog = json!({ "id": "list", "type": "movie", "extra": extra });
            is_searchable(&serde_json::from_value(catalog).unwrap())
        };
        assert!(searchable(
            json!([{ "name": "search", "isRequired": true }])
        ));
        assert!(searchable(
            json!([{ "name": "genre" }, { "name": "search" }])
        ));
        assert!(!searchable(json!([])));
        assert!(!searchable(json!([
            { "name": "search", "isRequired": true },
            { "name": "genre", "isRequired": true },
        ])));
    }

    #[test]
    fn titles_are_listed_once_and_failures_are_counted() {
        let title = |id: &str| CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: id.into(),
            ..Default::default()
        };
        let mut found = Found::default();
        let mut answer = |addon: &str, items| found.add("Movies".into(), addon.into(), items);
        answer("first", Ok(vec![title("a")]));
        answer("broken", Err(anyhow::anyhow!("offline")));
        answer("copy", Ok(vec![title("a")]));
        answer("second", Ok(vec![title("a"), title("b")]));
        assert_eq!((found.titles.len(), found.failed), (2, 1));
        let sections: Vec<_> = (found.sections.iter())
            .map(|section| (section.addon.as_str(), section.items[0].id.as_str()))
            .collect();
        assert_eq!(sections, [("first", "a"), ("second", "b")]);
    }
}
