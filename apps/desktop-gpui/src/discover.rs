//! One catalog at a time, as in `apps/web/src/components/discover-view.tsx`.

use crate::{
    answers,
    api::Profile,
    collections::{self, Catalogs, Cursor},
    focus::Press as _,
    library::{self, Library},
    meta::media_type_label,
    page::{self, PADDING},
    posters::{Place, Posters},
    ratings,
    scrollbar::scrollbar,
    select::{self, select},
    theme,
    zoom::px,
};
use conduit_core::{CatalogDescriptor, CatalogItem};
use gpui::{
    Context, Entity, IntoElement, Render, ScrollHandle, SharedString, Task, Window, div, point,
    prelude::*,
};
use std::collections::HashSet;

/// More titles are fetched this far before the end.
const AHEAD: f32 = 600.;
const FOOTER: f32 = 112.;
/// After this many pages in a row without a title for a limited profile, it has to ask for more.
const EMPTY_PAGES: usize = 3;

/// What a link on Home or on a title's page leads to.
#[derive(Clone)]
pub enum BrowseTarget {
    /// The page with all of Continue Watching.
    ContinueWatching,
    /// `addon` is its place among the add-ons that are turned on.
    Catalog {
        addon: usize,
        media_type: String,
        id: String,
    },
    Genre {
        media_type: String,
        genre: String,
    },
    Search(String),
}

pub struct Discover {
    source: Catalogs,
    posters: Entity<Posters>,
    /// The catalogs to choose from, each with its add-on.
    catalogs: Vec<(usize, CatalogDescriptor)>,
    /// The place of the shown one in `catalogs`.
    chosen: usize,
    genre: Option<String>,
    items: Vec<CatalogItem>,
    /// How many titles the add-on sent, which is where the next page starts.
    received: usize,
    /// The same for a collection.
    cursor: Cursor,
    /// The catalog may have more.
    more: bool,
    /// How many pages came, and how many of them had when the last title was found that the profile
    /// may see.
    pages: usize,
    fruitful: (usize, usize),
    /// Replacing it cancels the previous request.
    loading: Option<Task<()>>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl Discover {
    pub fn new(
        profile: &Profile,
        library: &Entity<Library>,
        posters: Entity<Posters>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&posters, |_, _, cx| cx.notify()).detach();
        let source = library.read(cx).catalogs(profile);
        let mut discover = Self {
            catalogs: browsable(&source),
            source,
            posters,
            chosen: 0,
            genre: None,
            items: Vec::new(),
            received: 0,
            cursor: Cursor::new(),
            more: false,
            pages: 0,
            fruitful: (0, 0),
            loading: None,
            error: None,
            scroll: ScrollHandle::new(),
        };
        discover.choose(0, None, cx);
        discover
    }

    /// Takes over changed collections. A catalog that did not change stays as
    /// it is.
    pub fn set_collections(
        &mut self,
        profile: &Profile,
        library: &Entity<Library>,
        cx: &mut Context<Self>,
    ) {
        let source = library.read(cx).catalogs(profile);
        let shown = self.catalogs.get(self.chosen).cloned();
        let catalogs = browsable(&source);
        let place = shown.and_then(|(addon, shown)| {
            let mut catalogs = catalogs.iter();
            let place = catalogs.position(|(from, catalog)| {
                *from == addon && catalog.media_type == shown.media_type && catalog.id == shown.id
            })?;
            let same =
                source.collection(addon, &shown.id) == self.source.collection(addon, &shown.id);
            Some((place, same))
        });
        self.catalogs = catalogs;
        self.source = source;
        match place {
            Some((place, true)) => self.chosen = place,
            Some((place, false)) => self.choose(place, None, cx),
            None => self.choose(0, None, cx),
        }
        cx.notify();
    }

    /// Shows a catalog of an add-on, where it is one of the choices.
    pub fn show_catalog(
        &mut self,
        addon: usize,
        media_type: &str,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let mut catalogs = self.catalogs.iter();
        let place = catalogs.position(|(from, catalog)| {
            *from == addon && catalog.media_type == media_type && catalog.id == id
        });
        self.choose(place.unwrap_or(0), None, cx);
    }

    /// Shows a genre in the first catalog that has it.
    pub fn show_genre(&mut self, media_type: &str, genre: String, cx: &mut Context<Self>) {
        let catalogs = self.catalogs.iter().map(|(_, catalog)| catalog);
        let (place, genre) = with_genre(catalogs, media_type, genre);
        self.choose(place, genre, cx);
    }

    /// Shows a catalog from its beginning.
    fn choose(&mut self, catalog: usize, genre: Option<String>, cx: &mut Context<Self>) {
        self.chosen = catalog;
        let required = self.catalogs.get(catalog).and_then(|(_, catalog)| {
            let genres = catalog.extra.iter().find(|extra| extra.name == "genre")?;
            genres.options.first().filter(|_| genres.is_required)
        });
        self.genre = genre.or(required.cloned());
        self.items = self.last_items().unwrap_or_default();
        self.received = 0;
        self.cursor.clear();
        self.more = !self.catalogs.is_empty();
        self.pages = 0;
        self.fruitful = (0, 0);
        self.loading = None;
        self.error = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    /// What the chosen catalog had last time.
    fn last_items(&self) -> Option<Vec<CatalogItem>> {
        let (addon, catalog) = self.catalogs.get(self.chosen)?;
        if self.genre.is_some() {
            return None;
        }
        answers::last_catalog(
            &self.source.addons[*addon],
            &catalog.media_type,
            &catalog.id,
        )
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some((addon, catalog)) = self.catalogs.get(self.chosen).cloned() else {
            return;
        };
        let genre = self.genre.clone().map(|genre| ("genre", genre));
        let skip = (self.received > 0).then(|| ("skip", self.received.to_string()));
        let extras: Vec<_> = [genre, skip].into_iter().flatten().collect();
        let (source, cursor) = (self.source.clone(), self.cursor.clone());
        self.loading = Some(cx.spawn(async move |this, cx| {
            let (media_type, id) = (&catalog.media_type, &catalog.id);
            let result = if let Some(collection) = source.collection(addon, id) {
                source.page(collection, &cursor).await
            } else {
                let addon = &source.addons[addon];
                let items = if extras.is_empty() {
                    answers::catalog(addon, media_type, id).await
                } else {
                    addon.catalog(media_type, id, extras).await
                };
                items.map(|items| (items, Cursor::new()))
            };
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                match result {
                    Ok((items, cursor)) => {
                        if this.received == 0 {
                            this.items.clear();
                        }
                        if source.collection(addon, id).is_some() && this.received == 0 {
                            source.remember(id, &items);
                        }
                        this.received += items.len();
                        this.pages += 1;
                        // An add-on without pages sends the same titles again. A
                        // collection knows which of its sources go on.
                        let new = append(&mut this.items, items);
                        let more = cursor.iter().any(Option::is_some);
                        this.more = more || cursor.is_empty() && new;
                        this.cursor = cursor;
                    }
                    Err(error) => {
                        this.more = false;
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            });
        }));
    }

    fn selects(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut types: Vec<&str> = Vec::new();
        for (_, catalog) in &self.catalogs {
            if !types.contains(&catalog.media_type.as_str()) {
                types.push(&catalog.media_type);
            }
        }
        let current = self.catalogs.get(self.chosen).map(|(_, catalog)| catalog);
        let media_type = current.map_or("", |catalog| &catalog.media_type);
        // The place of each type's first catalog.
        let firsts: Vec<_> = types
            .iter()
            .filter_map(|kind| {
                let mut catalogs = self.catalogs.iter();
                catalogs.position(|(_, catalog)| catalog.media_type == *kind)
            })
            .collect();
        let this = cx.weak_entity();
        let type_select = select(
            "discover-type",
            types
                .iter()
                .map(|kind| media_type_label(kind).into())
                .collect(),
            types
                .iter()
                .position(|kind| *kind == media_type)
                .unwrap_or(0),
            types.is_empty(),
            move |chosen, _, cx| {
                let catalog = firsts[chosen];
                let _ = this.update(cx, |this, cx| this.choose(catalog, None, cx));
            },
        );

        let of_type: Vec<_> = (0..self.catalogs.len())
            .filter(|index| self.catalogs[*index].1.media_type == media_type)
            .collect();
        let names = of_type.iter().map(|index| {
            let (addon, catalog) = &self.catalogs[*index];
            let name = catalog.name.clone();
            let name = name.unwrap_or_else(|| readable(&catalog.id));
            if catalog.media_type == collections::MEDIA_TYPE {
                return name.into();
            }
            format!("{name} · {}", self.source.addons[*addon].manifest.name).into()
        });
        let names: Vec<SharedString> = names.collect();
        let place = of_type.iter().position(|index| *index == self.chosen);
        let this = cx.weak_entity();
        let catalog_select = select(
            "discover-catalog",
            names,
            place.unwrap_or(0),
            of_type.is_empty(),
            move |chosen, _, cx| {
                let catalog = of_type[chosen];
                let _ = this.update(cx, |this, cx| this.choose(catalog, None, cx));
            },
        );

        let genres = genres(current);
        let place = genres.iter().position(|(genre, _)| *genre == self.genre);
        let labels = genres.iter().map(|(_, label)| label.clone().into());
        let has_genres =
            current.is_some_and(|catalog| catalog.extra.iter().any(|extra| extra.name == "genre"));
        let (this, catalog) = (cx.weak_entity(), self.chosen);
        let genre_select = select(
            "discover-genre",
            labels.collect(),
            place.unwrap_or(0),
            !has_genres,
            move |chosen, _, cx| {
                let genre = genres[chosen].0.clone();
                let _ = this.update(cx, |this, cx| this.choose(catalog, genre, cx));
            },
        );
        div()
            .flex()
            .gap(px(12.))
            .child(type_select)
            .child(catalog_select)
            .child(genre_select)
    }
}

impl Render for Discover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let top = page::TOP + page::HEADER + select::HEIGHT + 36.;
        let view = page::view(&self.scroll, top, window);
        let width = page::width(&self.scroll, window, cx);
        let end = view.end;
        let (grid, height, limited, found, checking) = self.posters.update(cx, |posters, cx| {
            let shown = posters.shown(&self.items, cx);
            let (grid, height) = posters.grid(&shown.items, Place::Browse, width, view, cx);
            let limited = posters.is_limited(cx);
            (grid, height, limited, shown.items.len(), shown.checking)
        });
        if found != self.fruitful.0 {
            self.fruitful = (found, self.pages);
        }
        let paused = limited && (checking || self.pages - self.fruitful.1 >= EMPTY_PAGES);
        let near_end = end + AHEAD >= height && !paused || self.received == 0;
        if self.more && self.loading.is_none() && near_end {
            self.load_more(cx);
        }
        let content = if self.catalogs.is_empty() {
            page::message(
                "compass",
                "No catalogs yet",
                "Install an add-on with catalogs to start discovering.",
            )
        } else if !self.items.is_empty() {
            let footer = div()
                .h(px(FOOTER))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.));
            let footer = if self.loading.is_some() {
                footer
                    .text_size(px(14.))
                    .text_color(theme::zinc_400())
                    .child(theme::spinner(18., theme::amber_400()))
                    .child("Loading more…")
            } else if self.more && checking && found > 0 {
                footer
                    .text_size(px(14.))
                    .text_color(theme::zinc_400())
                    .child(theme::spinner(18., theme::amber_400()))
                    .child("Checking age ratings…")
            } else if self.more && paused && !checking {
                footer.child(
                    theme::secondary_button("look-further", "Look further").on_press(cx.listener(
                        |this, _, _, cx| {
                            this.fruitful.1 = this.pages;
                            cx.notify();
                        },
                    )),
                )
            } else if self.more {
                footer
            } else {
                footer
                    .text_size(px(12.))
                    .text_color(theme::zinc_600())
                    .child("You’ve reached the end")
            };
            let hidden = (limited && found == 0).then(|| ratings::notice(checking));
            div().children(hidden).child(grid).child(footer)
        } else if self.loading.is_some() {
            page::loading("Loading catalog…")
        } else if self.error.is_none() {
            page::message("film", "No titles", "This catalog returned no titles.")
        } else {
            div()
        };
        let page = div()
            .id("discover")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(PADDING))
            .py(px(page::TOP))
            .child(page::header(
                "Discover",
                "Browse catalogs from your add-ons.",
                div(),
            ))
            .child(self.selects(cx))
            .children(
                self.error
                    .clone()
                    .map(|error| page::error(error).mt(px(36.))),
            )
            .child(content.mt(px(36.)));
        scrollbar("discover-scrollbar", &self.scroll, page, window, cx).size_full()
    }
}

/// The catalogs to choose from, each with its add-on.
fn browsable(source: &Catalogs) -> Vec<(usize, CatalogDescriptor)> {
    let addons = source.addons.iter().enumerate();
    let catalogs = addons.flat_map(|(index, addon)| {
        let catalogs = addon.manifest.catalogs.iter();
        let catalogs = catalogs.filter(|catalog| is_browsable(catalog));
        catalogs.map(move |catalog| (index, catalog.clone()))
    });
    catalogs.collect()
}

/// Whether a catalog can be listed with nothing but a genre.
pub fn is_browsable(catalog: &CatalogDescriptor) -> bool {
    let mut extras = catalog.extra.iter();
    extras.all(|extra| !extra.is_required || extra.name == "genre")
}

/// The first catalog of a type that has the genre, or else the first one of
/// the type, without a genre.
fn with_genre<'a>(
    catalogs: impl Iterator<Item = &'a CatalogDescriptor> + Clone,
    media_type: &str,
    genre: String,
) -> (usize, Option<String>) {
    let of_type = catalogs
        .enumerate()
        .filter(|(_, catalog)| catalog.media_type == media_type);
    let mut having = of_type.clone().filter(|(_, catalog)| {
        let mut extras = catalog.extra.iter();
        extras.any(|extra| extra.name == "genre" && extra.options.contains(&genre))
    });
    match having.next() {
        Some((place, _)) => (place, Some(genre)),
        None => (of_type.map(|(place, _)| place).next().unwrap_or(0), None),
    }
}

/// The genres to choose from, with their labels.
pub fn genres(catalog: Option<&CatalogDescriptor>) -> Vec<(Option<String>, String)> {
    let mut extras = catalog.into_iter().flat_map(|catalog| &catalog.extra);
    let Some(genres) = extras.find(|extra| extra.name == "genre") else {
        return vec![(None, "Not available".into())];
    };
    let all = (!genres.is_required).then(|| (None, "All genres".into()));
    let options = genres.options.iter();
    let options = options.map(|genre| (Some(genre.clone()), genre.clone()));
    all.into_iter().chain(options).collect()
}

/// Adds the titles that are new. `false` when there were none.
fn append(items: &mut Vec<CatalogItem>, page: Vec<CatalogItem>) -> bool {
    let before = items.len();
    let mut seen: HashSet<_> = items.iter().map(library::key).collect();
    items.extend(
        page.into_iter()
            .filter(|item| seen.insert(library::key(item))),
    );
    items.len() > before
}

/// Turns the id "top-rated" into "Top Rated".
fn readable(id: &str) -> String {
    let words = id.split(['-', ' ']).map(|word| {
        let mut letters = word.chars();
        let first = letters.next().map(char::to_uppercase);
        first
            .into_iter()
            .flatten()
            .chain(letters)
            .collect::<String>()
    });
    words.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn catalog(extra: serde_json::Value) -> CatalogDescriptor {
        serde_json::from_value(json!({ "id": "list", "type": "movie", "extra": extra })).unwrap()
    }

    #[test]
    fn the_genre_filter_follows_the_catalog() {
        let labels = |catalog: Option<&CatalogDescriptor>| {
            let genres = genres(catalog).into_iter();
            genres.map(|(_, label)| label).collect::<Vec<_>>()
        };
        let genre = |required| json!([{ "name": "genre", "options": ["Drama", "Comedy"], "isRequired": required }]);
        assert_eq!(labels(Some(&catalog(json!([])))), ["Not available"]);
        let bare = catalog(json!([{ "name": "genre" }]));
        assert_eq!(labels(Some(&bare)), ["All genres"]);
        let optional = catalog(genre(false));
        assert_eq!(labels(Some(&optional)), ["All genres", "Drama", "Comedy"]);
        let required = catalog(genre(true));
        assert_eq!(labels(Some(&required)), ["Drama", "Comedy"]);
        assert!(is_browsable(&required));
        assert!(!is_browsable(&catalog(
            json!([{ "name": "search", "isRequired": true }])
        )));
    }

    #[test]
    fn a_genre_opens_the_first_catalog_that_has_it() {
        let genres = |options: &[&str]| json!([{ "name": "genre", "options": options }]);
        let mut series = catalog(genres(&["Drama"]));
        series.media_type = "series".into();
        let catalogs = [
            series,
            catalog(json!([])),
            catalog(genres(&["Comedy"])),
            catalog(genres(&["Drama", "Comedy"])),
        ];
        let find = |kind, genre: &str| with_genre(catalogs.iter(), kind, genre.into());
        assert_eq!(find("movie", "Drama"), (3, Some("Drama".into())));
        assert_eq!(find("series", "Drama"), (0, Some("Drama".into())));
        assert_eq!(find("movie", "Western"), (1, None));
        assert_eq!(find("channel", "Drama"), (0, None));
    }

    #[test]
    fn a_page_without_new_titles_is_the_last() {
        let page = |ids: &[&str]| {
            let items = ids
                .iter()
                .map(|id| json!({ "id": id, "type": "movie", "name": id }));
            let items = items.map(|item| serde_json::from_value(item).unwrap());
            items.collect::<Vec<CatalogItem>>()
        };
        let mut items = Vec::new();
        assert!(append(&mut items, page(&["a", "b", "a"])));
        assert!(append(&mut items, page(&["b", "c"])));
        assert!(!append(&mut items, page(&["b", "c"])));
        assert!(!append(&mut items, page(&[])));
        assert_eq!(items.len(), 3);
    }

    #[test]
    fn ids_are_readable() {
        assert_eq!(readable("top-rated"), "Top Rated");
    }
}
