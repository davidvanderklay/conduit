//! Orders, names and hides the rows on Home. Every change is saved right away.

use super::{SettingsPage, divider, problem};
use crate::{
    api::{Addon, Api, Profile},
    collections::{Catalogs, Collection},
    home::home_sources,
    input::{Kind, Submitted, TextField},
    page::{card, section},
    theme::{self, icon},
    zoom::px,
};
use conduit_core::home::HomeRowSetting;
use gpui::{
    ClickEvent, Context, Div, Entity, Focusable as _, IntoElement, Render, SharedString,
    Subscription, WeakEntity, Window, div, prelude::*,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// The longest title the server takes.
const TITLE_LENGTH: usize = 120;

pub struct HomeRows {
    api: Api,
    page: WeakEntity<SettingsPage>,
    profile: Arc<Profile>,
    /// Without the ones that are turned off.
    addons: Vec<Addon>,
    rows: Vec<Row>,
    saved: Value,
    /// What to save next. Only the newest change matters.
    unsaved: Option<Value>,
    saving: bool,
    error: Option<SharedString>,
}

struct Row {
    key: String,
    addon: String,
    default_title: String,
    title: Entity<TextField>,
    enabled: bool,
    _events: [Subscription; 3],
}

impl HomeRows {
    pub fn new(
        api: Api,
        page: WeakEntity<SettingsPage>,
        profile: Arc<Profile>,
        addons: &[Addon],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let addons = addons.iter().filter(|addon| addon.enabled).cloned();
        let mut rows = Self {
            api,
            page,
            addons: addons.collect(),
            rows: Vec::new(),
            saved: Value::Null,
            unsaved: None,
            saving: false,
            error: None,
            profile,
        };
        rows.arrange(window, cx);
        rows.saved = to_json(&rows.settings(cx));
        rows
    }

    pub fn set_collections(
        &mut self,
        collections: Vec<Collection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Arc::make_mut(&mut self.profile).collections = Some(collections);
        self.arrange(window, cx);
        cx.notify();
    }

    fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let addons = Catalogs::new(&self.api, &self.addons, &self.profile).addons;
        let sources = home_sources(&addons, &self.profile.home_rows);
        let rows = sources.into_iter().map(|source| {
            let title = cx.new(|cx| {
                let placeholder = source.row.default_title.clone();
                let mut title = TextField::new("", placeholder, Kind::Text, cx).inline();
                title.set_text(source.row.title, cx);
                title
            });
            let focus = title.focus_handle(cx);
            let events = [
                cx.observe(&title, |_, _, cx| cx.notify()),
                cx.subscribe_in(&title, window, |_, _, _: &Submitted, window, cx| {
                    window.blur(cx);
                }),
                cx.on_blur(&focus, window, |this, _, cx| this.renamed(cx)),
            ];
            Row {
                key: source.row.key,
                addon: addons[source.addon].manifest.name.clone(),
                default_title: source.row.default_title,
                title,
                enabled: source.row.enabled,
                _events: events,
            }
        });
        self.rows = rows.collect();
    }

    /// What to save. Choices for rows that are not available now are kept.
    fn settings(&self, cx: &Context<Self>) -> Vec<HomeRowSetting> {
        let rows = self.rows.iter().map(|row| {
            let title = row.title.read(cx).text().trim();
            HomeRowSetting {
                key: row.key.clone(),
                enabled: row.enabled,
                title: (!title.is_empty() && title != row.default_title)
                    .then(|| title.chars().take(TITLE_LENGTH).collect()),
            }
        });
        let missing = self.profile.home_rows.iter().filter(|setting| {
            let mut rows = self.rows.iter();
            !rows.any(|row| row.key == setting.key)
        });
        rows.chain(missing.cloned()).collect()
    }

    fn renamed(&mut self, cx: &mut Context<Self>) {
        for row in &self.rows {
            let title = row.title.read(cx).text();
            if title.trim().is_empty() {
                let title = row.default_title.clone();
                row.title.update(cx, |field, cx| field.set_text(title, cx));
            }
        }
        self.commit(cx);
    }

    /// Saves the rows unless they are the same as before.
    fn commit(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        self.save(settings, cx);
        cx.notify();
    }

    fn save(&mut self, settings: Vec<HomeRowSetting>, cx: &mut Context<Self>) {
        let body = to_json(&settings);
        if body == self.saved {
            return;
        }
        self.saved = body.clone();
        self.unsaved = Some(body);
        Arc::make_mut(&mut self.profile).home_rows = settings.clone();
        // Home shows the change without waiting for the server.
        let _ = self
            .page
            .update(cx, |page, cx| page.home_rows_changed(settings, cx));
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        self.error = None;
        let (api, id) = (self.api.clone(), self.profile.id.clone());
        // Holds this, so leaving the page does not lose the change.
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            while let Some(rows) = this.update(cx, |this, _| this.unsaved.take()) {
                let result = api.update_profile(&id, json!({ "homeRows": rows })).await;
                this.update(cx, |this, cx| {
                    this.error = result.err().map(|error| {
                        // The next change must try again.
                        this.saved = Value::Null;
                        format!("Unable to save home rows: {error:#}").into()
                    });
                    cx.notify();
                });
            }
            this.update(cx, |this, _| this.saving = false);
        })
        .detach();
    }

    fn show_all(&mut self, enabled: bool, cx: &mut Context<Self>) {
        for row in &mut self.rows {
            row.enabled = enabled;
        }
        self.commit(cx);
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(Vec::new(), cx);
        self.arrange(window, cx);
        cx.notify();
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let row = &self.rows[index];
        let arrow = |id: &'static str, name, to: Option<usize>| {
            let glyph = icon(name, px(15.)).text_color(theme::zinc_300());
            theme::icon_button((id, index), glyph, to.is_some())
                .size(px(32.))
                .when_some(to, |button, to| {
                    button.on_click(cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                        this.rows.swap(index, to);
                        this.commit(cx);
                    }))
                })
        };
        let detail = if row.title.read(cx).text() == row.default_title {
            row.addon.clone()
        } else {
            format!("{} · {}", row.addon, row.default_title)
        };
        let down = (index + 1 < self.rows.len()).then_some(index + 1);
        div()
            .px(px(20.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .child(arrow("row-up", "arrow-up", index.checked_sub(1)))
                    .child(arrow("row-down", "arrow-down", down)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!row.enabled, |row| row.opacity(0.5))
                    .child(div().mx(px(-6.)).child(row.title.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme::zinc_400())
                            .child(detail),
                    ),
            )
            .child(
                div()
                    .id(("row-shown", index))
                    .cursor_pointer()
                    .child(theme::switch(row.enabled))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let row = &mut this.rows[index];
                        row.enabled = !row.enabled;
                        this.commit(cx);
                    })),
            )
    }
}

fn to_json(settings: &[HomeRowSetting]) -> Value {
    let settings = settings.iter().map(|setting| {
        let mut row = json!({ "key": setting.key, "enabled": setting.enabled });
        if let Some(title) = &setting.title {
            row["title"] = title.clone().into();
        }
        row
    });
    settings.collect()
}

impl Render for HomeRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.rows.iter().filter(|row| row.enabled).count();
        let all = self.rows.len();
        let button = |id: &'static str, label: &'static str, enabled: bool| {
            theme::small(theme::ghost_button(id, label))
                .when(!enabled, |button| button.opacity(0.5).cursor_default())
        };
        let buttons = div()
            .flex()
            .gap(px(4.))
            .child(
                button("show-all", "Show all", shown < all)
                    .on_click(cx.listener(|this, _, _, cx| this.show_all(true, cx))),
            )
            .child(
                button("hide-all", "Hide all", shown > 0)
                    .on_click(cx.listener(|this, _, _, cx| this.show_all(false, cx))),
            )
            .child(
                button("reset", "Reset", true)
                    .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
            );
        let summary = div()
            .px(px(20.))
            .py(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::zinc_400())
                    .child(format!("{shown} of {all} shown")),
            )
            .child(buttons);
        let rows: Vec<_> = (0..all)
            .map(|index| div().child(divider()).child(self.row(index, cx)))
            .collect();
        let empty = (all == 0).then(|| {
            div()
                .px(px(20.))
                .pb(px(16.))
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child("No enabled add-on offers home catalogs.")
        });
        let error = self.error.as_ref();
        let list = card()
            .child(summary)
            .children(error.map(|error| problem(error).px(px(20.)).pb(px(12.))))
            .children(empty)
            .children(rows);
        section("Home rows", "", div(), list)
    }
}
