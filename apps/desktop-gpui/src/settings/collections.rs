//! Makes, edits and deletes a profile's collections, as in
//! `apps/web/src/components/collections-settings.tsx`. Home rows orders and
//! hides them.

use super::{SettingsPage, divider, problem};
use crate::{
    api::{Addon, Api, TmdbList},
    collections::{Collection, KnownSource, NAME_LENGTH, Source, TMDB_LISTS},
    discover::{genres, is_browsable},
    focus::Press as _,
    images,
    input::{Kind, Submitted, TextField},
    meta::catalog_title,
    page::{card, section},
    prompt,
    select::select,
    theme::{self, icon},
    zoom::px,
};
use anyhow::Result;
use conduit_core::CatalogDescriptor;
use gpui::{
    Context, Div, Entity, Focusable as _, IntoElement, Render, SharedString, Stateful, Task,
    WeakEntity, Window, div, prelude::*,
};
use std::{collections::HashSet, future::Future, time::Duration};

/// How long typing has to pause before TMDB is searched.
const SEARCH_AFTER: Duration = Duration::from_millis(350);

pub struct Collections {
    api: Api,
    page: WeakEntity<SettingsPage>,
    profile: String,
    /// Without the ones that are turned off.
    addons: Vec<Addon>,
    /// The catalogs to choose from, each with its add-on.
    catalogs: Vec<(usize, CatalogDescriptor)>,
    collections: Vec<Collection>,
    /// Whether the server can look lists up on TMDB.
    tmdb: bool,
    /// Takes the place of the list.
    editor: Option<Editor>,
    pending: bool,
    error: Option<SharedString>,
}

struct Editor {
    id: String,
    is_new: bool,
    name: Entity<TextField>,
    sources: Vec<Source>,
    /// The catalog to add next, and the place of its genre.
    catalog: usize,
    genre: usize,
    /// What to add from: an add-on's catalog, or the place in `TMDB_LISTS` after it.
    from: usize,
    query: Entity<TextField>,
    /// What TMDB has for `query`, once it answered.
    found: Option<Result<Vec<TmdbList>>>,
    /// Replacing it cancels the previous search.
    searching: Task<()>,
}

impl Collections {
    pub fn new(
        api: Api,
        page: WeakEntity<SettingsPage>,
        profile: String,
        collections: Vec<Collection>,
        addons: &[Addon],
        tmdb: bool,
    ) -> Self {
        // A second copy of an add-on repeats the first one's catalogs.
        let mut seen = HashSet::new();
        let addons = addons.iter().filter(|addon| addon.enabled);
        let addons = addons.filter(|addon| seen.insert(&addon.manifest_id));
        let addons: Vec<_> = addons.cloned().collect();
        let catalogs = addons.iter().enumerate().flat_map(|(index, addon)| {
            let catalogs = addon.manifest.catalogs.iter();
            let catalogs = catalogs.filter(|catalog| is_browsable(catalog));
            catalogs.map(move |catalog| (index, catalog.clone()))
        });
        Self {
            api,
            page,
            profile,
            catalogs: catalogs.collect(),
            addons,
            collections,
            tmdb,
            editor: None,
            pending: false,
            error: None,
        }
    }

    fn edit(&mut self, collection: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let edited = collection.and_then(|index| self.collections.get(index));
        let name = cx.new(|cx| {
            let mut name = TextField::new("", "Name of the collection", Kind::Text, cx).compact();
            name.set_text(edited.map_or("", |edited| &edited.name), cx);
            name
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&name, window, |this, _, _: &Submitted, window, cx| {
            this.save(window, cx);
        })
        .detach();
        window.focus(&name.focus_handle(cx), cx);
        let query = cx.new(|cx| TextField::new("", "Search TMDB", Kind::Search, cx).compact());
        let mut searched = String::new();
        cx.observe(&query, move |this, query, cx| {
            // Moving the caret is a change too.
            let text = query.read(cx).text().trim();
            if searched != text {
                searched = text.to_owned();
                this.search(cx);
            }
        })
        .detach();
        self.error = None;
        self.editor = Some(Editor {
            id: edited.map_or_else(|| uuid::Uuid::new_v4().to_string(), |old| old.id.clone()),
            is_new: edited.is_none(),
            name,
            sources: edited.map(|old| old.sources.clone()).unwrap_or_default(),
            catalog: 0,
            genre: 0,
            from: 0,
            query,
            found: None,
            searching: Task::ready(()),
        });
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        let name = editor.name.read(cx).text().trim();
        if name.is_empty() {
            return;
        }
        let collection = Collection {
            id: editor.id.clone(),
            name: name.chars().take(NAME_LENGTH).collect(),
            sources: editor.sources.clone(),
        };
        let (api, profile) = (self.api.clone(), self.profile.clone());
        let request = async move { api.save_collection(&profile, &collection).await };
        self.change(request, window, cx);
    }

    fn delete(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(collection) = self.collections.get(index) else {
            return;
        };
        let message = format!("Delete {}?", collection.name);
        let answer = prompt::confirm(&message, "Delete", window, cx);
        let (api, profile, id) = (
            self.api.clone(),
            self.profile.clone(),
            collection.id.clone(),
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    let request = async move { api.delete_collection(&profile, &id).await };
                    this.change(request, window, cx);
                });
            }
        })
        .detach();
    }

    fn change(
        &mut self,
        request: impl Future<Output = Result<Vec<Collection>>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.pending, true) {
            return;
        }
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.pending = false;
                match result {
                    Ok(collections) => {
                        this.editor = None;
                        this.collections = collections.clone();
                        let _ = this.page.update(cx, |page, cx| {
                            page.collections_changed(collections, window, cx);
                        });
                    }
                    Err(error) => {
                        this.error =
                            Some(format!("Unable to save the collection: {error:#}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Looks for what is typed, after a pause.
    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let query = editor.query.read(cx).text().trim().to_owned();
        let kind = editor.from.checked_sub(1).map(|place| TMDB_LISTS[place].0);
        cx.notify();
        let Some(kind) = kind.filter(|_| !query.is_empty()) else {
            editor.found = None;
            editor.searching = Task::ready(());
            return;
        };
        let api = self.api.clone();
        editor.searching = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_AFTER).await;
            let found = api.find_tmdb_lists(kind, &query).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(editor) = &mut this.editor {
                    editor.found = Some(found);
                }
                cx.notify();
            });
        });
    }

    /// Adds a list that was found, and starts over.
    fn add_found(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let Some(Ok(found)) = &editor.found else {
            return;
        };
        let (Some(list), Some(place)) = (found.get(index), editor.from.checked_sub(1)) else {
            return;
        };
        let source = Source::Known(KnownSource::Tmdb {
            list: TMDB_LISTS[place].0.into(),
            id: list.id.clone(),
            name: list.name.clone(),
        });
        if !editor.sources.contains(&source) {
            editor.sources.push(source);
        }
        editor.found = None;
        editor.query.update(cx, |query, cx| query.set_text("", cx));
        cx.notify();
    }

    /// Adds the chosen catalog, unless it is there.
    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let Some((addon, catalog)) = self.catalogs.get(editor.catalog) else {
            return;
        };
        let genre = genres(Some(catalog)).into_iter().nth(editor.genre);
        let source = Source::Known(KnownSource::Catalog {
            addon: self.addons[*addon].manifest_id.clone(),
            media_type: catalog.media_type.clone(),
            id: catalog.id.clone(),
            genre: genre.and_then(|(genre, _)| genre),
        });
        if !editor.sources.contains(&source) {
            editor.sources.push(source);
            cx.notify();
        }
    }

    fn change_editor(
        &self,
        change: impl Fn(&mut Editor, usize) + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(usize, &mut Window, &mut gpui::App) + 'static {
        let this = cx.weak_entity();
        move |chosen, _, cx| {
            let _ = this.update(cx, |this, cx| {
                if let Some(editor) = &mut this.editor {
                    change(editor, chosen);
                }
                cx.notify();
            });
        }
    }

    fn list(&self, cx: &mut Context<Self>) -> Div {
        let rows = self
            .collections
            .iter()
            .enumerate()
            .map(|(index, collection)| {
                let button = |id: &'static str, name| {
                    let glyph = icon(name, px(15.)).text_color(theme::zinc_300());
                    theme::icon_button((id, index), glyph, !self.pending).size(px(32.))
                };
                let row = line(collection.name.clone(), collection.summary())
                    .px(px(20.))
                    .child(
                        button("edit-collection", "pencil")
                            .tooltip(theme::tip("Edit"))
                            .on_press(cx.listener(move |this, _, window, cx| {
                                this.edit(Some(index), window, cx);
                            })),
                    )
                    .child(
                        button("delete-collection", "trash-2")
                            .tooltip(theme::tip("Delete"))
                            .on_press(cx.listener(move |this, _, window, cx| {
                                this.delete(index, window, cx);
                            })),
                    );
                div().when(index > 0, |row| row.child(divider())).child(row)
            });
        let empty = self.collections.is_empty().then(|| {
            div()
                .p(px(20.))
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child("Put catalogs and titles together in one row on Home.")
        });
        div().children(empty).children(rows)
    }

    fn editor(&self, editor: &Editor, cx: &mut Context<Self>) -> Div {
        let count = editor.sources.len();
        let sources = editor.sources.iter().enumerate().map(|(index, source)| {
            let button =
                |id: &'static str, name, enabled: bool, change: fn(&mut Vec<Source>, usize)| {
                    let glyph = icon(name, px(15.)).text_color(theme::zinc_300());
                    theme::icon_button((id, index), glyph, enabled)
                        .size(px(32.))
                        .when(enabled, |button| {
                            button.on_press(cx.listener(move |this: &mut Self, _, _, cx| {
                                if let Some(editor) = &mut this.editor {
                                    change(&mut editor.sources, index);
                                }
                                cx.notify();
                            }))
                        })
                };
            let (title, from) = source.label(&self.addons);
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(button("source-up", "arrow-up", index > 0, |sources, at| {
                    sources.swap(at, at - 1);
                }))
                .child(button(
                    "source-down",
                    "arrow-down",
                    index + 1 < count,
                    |sources, at| sources.swap(at, at + 1),
                ))
                .child(line(title, from).flex_1().min_w_0().px(px(4.)))
                .child(button("remove-source", "x", true, |sources, at| {
                    sources.remove(at);
                }))
        });
        let ready = !self.pending && !editor.name.read(cx).text().trim().is_empty();
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(theme::zinc_400())
                    .child("Add single titles from the menu on their posters."),
            )
            .child(
                theme::ghost_button("cancel-collection", "Cancel").on_press(cx.listener(
                    |this, _, _, cx| {
                        if !this.pending {
                            this.editor = None;
                            this.error = None;
                            cx.notify();
                        }
                    },
                )),
            )
            .child(
                theme::button(
                    "save-collection",
                    if self.pending { "Saving…" } else { "Save" },
                )
                .when(!ready, |button| button.opacity(0.5).cursor_default())
                .on_press(cx.listener(move |this, _, window, cx| {
                    if ready {
                        this.save(window, cx);
                    }
                })),
            );
        div()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(editor.name.clone())
            .when(count > 0, |form| {
                form.child(div().flex().flex_col().children(sources))
            })
            .children(self.tmdb.then(|| self.chooser(editor, cx)))
            .children(match editor.from {
                0 => self.adder(editor, cx),
                _ => Some(self.finder(editor, cx)),
            })
            .child(buttons)
    }

    /// Chooses between add-on catalogs and the kinds of lists on TMDB.
    fn chooser(&self, editor: &Editor, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let kinds = TMDB_LISTS.iter().map(|(_, name)| (*name).into());
        let this = cx.weak_entity();
        select(
            "collection-from",
            std::iter::once("Add-on catalog".into())
                .chain(kinds)
                .collect(),
            editor.from,
            false,
            move |chosen, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Some(editor) = &mut this.editor {
                        (editor.from, editor.found) = (chosen, None);
                    }
                    this.search(cx);
                });
            },
        )
        .w_full()
    }

    /// Finds a list on TMDB to add.
    fn finder(&self, editor: &Editor, cx: &mut Context<Self>) -> Div {
        let finder = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(editor.query.clone());
        let found = match &editor.found {
            None => return finder,
            Some(Err(error)) => {
                return finder.child(problem(&format!("Unable to search TMDB: {error:#}").into()));
            }
            Some(Ok(found)) => found,
        };
        if found.is_empty() {
            return finder.child(line("Nothing found", "Try another name."));
        }
        finder.children(found.iter().enumerate().map(|(index, list)| {
            let image = list.image.clone();
            let image = image.map(|image| images::whole(image, (56., 40.)).size_full());
            div()
                .id(("found-list", index))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|row| row.bg(theme::alpha(theme::white(), 0.05)))
                .on_press(cx.listener(move |this, _, _, cx| this.add_found(index, cx)))
                .child(div().flex_none().w(px(56.)).h(px(40.)).children(image))
                .child(
                    line(list.name.clone(), list.detail.clone().unwrap_or_default())
                        .flex_1()
                        .min_w_0(),
                )
        }))
    }

    /// Chooses a catalog to add.
    fn adder(&self, editor: &Editor, cx: &mut Context<Self>) -> Option<Div> {
        let (_, current) = self.catalogs.get(editor.catalog)?;
        let names = self.catalogs.iter().map(|(addon, catalog)| {
            let name = catalog.name.as_ref().unwrap_or(&catalog.id);
            let title = catalog_title(name, &catalog.media_type);
            format!("{title} · {}", self.addons[*addon].manifest.name).into()
        });
        let catalog = select(
            "collection-catalog",
            names.collect(),
            editor.catalog,
            false,
            self.change_editor(
                |editor, chosen| (editor.catalog, editor.genre) = (chosen, 0),
                cx,
            ),
        );
        let has_genres = current.extra.iter().any(|extra| extra.name == "genre");
        let genre = has_genres.then(|| {
            let genres = genres(Some(current)).into_iter();
            select(
                "collection-genre",
                genres.map(|(_, label)| label.into()).collect(),
                editor.genre,
                false,
                self.change_editor(|editor, chosen| editor.genre = chosen, cx),
            )
            .w(px(160.))
        });
        let add: Stateful<Div> = theme::secondary_button("add-source", "Add")
            .on_press(cx.listener(|this, _, _, cx| this.add(cx)));
        Some(
            div()
                .flex()
                .gap(px(8.))
                .child(catalog.flex_1().min_w_0())
                .children(genre)
                .child(add),
        )
    }
}

/// A name over what it stands for.
fn line(name: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    let name = div()
        .truncate()
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(theme::MEDIUM)
        .text_color(theme::zinc_200())
        .child(name.into());
    let detail = div()
        .truncate()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(theme::zinc_400())
        .child(detail.into());
    div()
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(4.))
        .child(div().flex_1().min_w_0().child(name).child(detail))
}

impl Render for Collections {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.editor {
            Some(editor) => self.editor(editor, cx),
            None => self.list(cx),
        };
        let error = self.error.as_ref();
        let content = card()
            .child(content)
            .children(error.map(|error| problem(error).px(px(20.)).pb(px(12.))));
        let new = self.editor.is_none().then(|| {
            let label = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon("plus", px(14.)).text_color(theme::zinc_300()))
                .child("New collection");
            theme::small(theme::ghost_button("new-collection", label))
                .on_press(cx.listener(|this, _, window, cx| this.edit(None, window, cx)))
        });
        let title = match &self.editor {
            None => "Collections",
            Some(editor) if editor.is_new => "New collection",
            Some(_) => "Edit collection",
        };
        section(title, "", div().children(new), content)
    }
}
