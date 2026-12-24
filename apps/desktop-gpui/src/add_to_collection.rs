//! The dialog that puts a title into collections, as in
//! `apps/web/src/components/add-to-collection.tsx`.

use crate::{
    api::Api,
    collections::{Collection, NAME_LENGTH, Source},
    focus::{self, Press as _},
    input::{Kind, Submitted, TextField},
    menu::Dismiss,
    scrollbar::scrollbar,
    theme::{self, alpha, icon},
    zoom::px,
};
use conduit_core::CatalogItem;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, MouseButton, Render,
    ScrollHandle, SharedString, Window, div, prelude::*,
};

pub enum AddEvent {
    /// All collections of the profile, after a change.
    Changed(Vec<Collection>),
    Close,
}

pub struct AddToCollection {
    api: Api,
    profile: String,
    item: CatalogItem,
    collections: Vec<Collection>,
    name: Entity<TextField>,
    pending: bool,
    error: Option<SharedString>,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<AddEvent> for AddToCollection {}

impl AddToCollection {
    pub fn new(
        api: Api,
        profile: String,
        collections: Vec<Collection>,
        item: CatalogItem,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| TextField::new("", "New collection", Kind::Text, cx).compact());
        cx.subscribe(&name, |this, _, _: &Submitted, cx| this.create(cx))
            .detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        Self {
            api,
            profile,
            item,
            collections,
            name,
            pending: false,
            error: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if !self.pending {
            cx.emit(AddEvent::Close);
        }
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim();
        if name.is_empty() {
            return;
        }
        let collection = Collection {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.chars().take(NAME_LENGTH).collect(),
            sources: vec![Source::title(&self.item)],
        };
        self.save(collection, true, cx);
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut collection = self.collections[index].clone();
        let before = collection.sources.len();
        collection.sources.retain(|source| !source.is(&self.item));
        if collection.sources.len() == before {
            collection.sources.push(Source::title(&self.item));
        }
        self.save(collection, false, cx);
    }

    fn save(&mut self, collection: Collection, is_new: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.pending, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let (api, profile) = (self.api.clone(), self.profile.clone());
        cx.spawn(async move |this, cx| {
            let result = api.save_collection(&profile, &collection).await;
            let _ = this.update(cx, |this, cx| {
                this.pending = false;
                match result {
                    Ok(collections) => {
                        this.collections = collections.clone();
                        if is_new {
                            this.name.update(cx, |name, cx| name.set_text("", cx));
                        }
                        cx.emit(AddEvent::Changed(collections));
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
}

impl Focusable for AddToCollection {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AddToCollection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        let heading = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(18.))
                    .line_height(px(28.))
                    .font_weight(theme::SEMIBOLD)
                    .child(format!("Add {} to a collection", self.item.name)),
            )
            .child(
                theme::icon_button(
                    "close",
                    icon("x", px(18.)).text_color(theme::zinc_400()),
                    true,
                )
                .on_press(cx.listener(|this, _, _, cx| this.close(cx))),
            );
        let rows = self.collections.iter().enumerate();
        let rows = rows.map(|(index, collection)| {
            let on = collection
                .sources
                .iter()
                .any(|source| source.is(&self.item));
            div()
                .id(("collection", index))
                .px(px(8.))
                .py(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|row| row.bg(theme::zinc_900()))
                .on_press(cx.listener(move |this, _, _, cx| this.toggle(index, cx)))
                .child(theme::checkbox(on))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(theme::zinc_200())
                        .child(collection.name.clone()),
                )
        });
        let ready = !self.pending && !self.name.read(cx).text().trim().is_empty();
        let new = div()
            .flex()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().child(self.name.clone()))
            .child(
                theme::secondary_button("create", "Create")
                    .when(!ready, |button| button.opacity(0.5).cursor_default())
                    .on_press(cx.listener(|this, _, _, cx| this.create(cx))),
            );
        let dialog = div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(512.))
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(16.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_950())
            .shadow_2xl()
            .child(heading)
            .child(div().flex().flex_col().children(rows))
            .child(new)
            .children(self.error.clone().map(|error| {
                div()
                    .text_size(px(14.))
                    .text_color(theme::red_300())
                    .child(error)
            }));
        // Scrolls when the window is shorter than the dialog.
        let page = div()
            .id("add-to-collection")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .min_h_full()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.close(cx)),
                    )
                    .child(dialog),
            );
        scrollbar(
            "add-to-collection-scrollbar",
            &self.scroll,
            page,
            window,
            cx,
        )
        .size_full()
        .bg(alpha(theme::black(), 0.75))
    }
}
