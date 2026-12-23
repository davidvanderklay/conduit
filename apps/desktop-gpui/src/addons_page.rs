//! Installs, orders and removes a profile's add-ons, as in
//! `apps/web/src/components/addons-view.tsx`.

use crate::{
    addon_source::{self, Outcome, Subject},
    api::{Accounts, Addon, Api, Profile},
    focus::Press as _,
    images,
    input::{Kind, Submitted, TextField},
    page::{self, PADDING},
    profiles::initial,
    prompt,
    scrollbar::scrollbar,
    theme::{self, icon},
    zoom::px,
};
use anyhow::Result;
use gpui::{
    App, Context, Div, Entity, EventEmitter, IntoElement, Render, ScrollHandle, SharedString,
    Window, div, prelude::*,
};
use serde_json::{Value, json};
use std::{future::Future, sync::Arc};

pub enum AddonsEvent {
    /// The server's list, also with add-ons that are turned off.
    Installed(Arc<[Addon]>),
    /// Profiles now share add-ons in another way.
    Profiles(Arc<Accounts>),
}

pub struct AddonsPage {
    api: Api,
    profile: Arc<Profile>,
    /// The household's.
    profiles: Vec<Profile>,
    addons: Arc<[Addon]>,
    url: Entity<TextField>,
    installing: bool,
    install_error: Option<SharedString>,
    /// A change or a new list is on its way.
    busy: bool,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl EventEmitter<AddonsEvent> for AddonsPage {}

impl AddonsPage {
    pub fn new(
        api: Api,
        profile: Arc<Profile>,
        accounts: &Accounts,
        addons: Arc<[Addon]>,
        cx: &mut Context<Self>,
    ) -> Self {
        let url = cx.new(|cx| {
            let placeholder = "https://addon.example/configured/manifest.json";
            TextField::new("", placeholder, Kind::Text, cx).compact()
        });
        cx.subscribe(&url, |this, _, _: &Submitted, cx| this.install(cx))
            .detach();
        let mut page = Self {
            api,
            profiles: accounts.household(&profile.household),
            profile,
            addons,
            url,
            installing: false,
            install_error: None,
            busy: false,
            error: None,
            scroll: ScrollHandle::new(),
        };
        page.sync(cx);
        page
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        let url = manifest_url(self.url.read(cx).text());
        if self.installing || url.is_empty() {
            return;
        }
        self.installing = true;
        self.install_error = None;
        cx.notify();
        let (api, profile) = (self.api.clone(), self.profile.clone());
        // Holds the page, so leaving it does not hide the change from the app.
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let result = api.install_addon(&profile.id, url).await;
            this.update(cx, |this, cx| {
                this.installing = false;
                match result {
                    Ok(()) => {
                        this.url.update(cx, |url, cx| url.set_text("", cx));
                        this.sync(cx);
                    }
                    Err(error) => this.install_error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the list from the server.
    fn sync(&mut self, cx: &mut Context<Self>) {
        self.change("load add-ons", async { Ok(()) }, cx);
    }

    fn update(&mut self, addon: &str, values: Value, cx: &mut Context<Self>) {
        let (api, profile, addon) = (self.api.clone(), self.profile.clone(), addon.to_owned());
        let request = async move { api.update_addon(&profile.id, &addon, values).await };
        self.change("update add-on", request, cx);
    }

    fn uninstall(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let addon = &self.addons[index];
        let message = format!(
            "Uninstall {} from {}?",
            addon.manifest.name, self.profile.name
        );
        let answer = prompt::confirm(&message, "Uninstall", window, cx);
        let (api, profile, addon) = (self.api.clone(), self.profile.clone(), addon.id.clone());
        cx.spawn(async move |this, cx| {
            if !answer.await {
                return;
            }
            let request = async move { api.uninstall_addon(&profile.id, &addon).await };
            let _ = this.update(cx, |this, cx| {
                this.change("uninstall add-on", request, cx);
            });
        })
        .detach();
    }

    /// Changes something and then shows what the server has.
    fn change(
        &mut self,
        what: &'static str,
        request: impl Future<Output = Result<()>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let (api, profile) = (self.api.clone(), self.profile.clone());
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let result = async {
                request.await?;
                api.addons(&profile.id).await
            };
            let result = result.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(addons) => {
                        this.addons = addons.into();
                        cx.emit(AddonsEvent::Installed(this.addons.clone()));
                    }
                    Err(error) => {
                        this.error = Some(format!("Could not {what}: {error:#}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sharing(&self) -> Subject {
        Subject {
            api: self.api.clone(),
            target: Some((*self.profile).clone()),
            choice: None,
            profiles: self.profiles.clone(),
        }
    }

    fn sharing_changed(cx: &mut Context<Self>) -> impl Fn(Outcome, &mut App) + 'static {
        let this = cx.weak_entity();
        move |outcome, cx| {
            let Outcome::Changed(accounts) = outcome else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.profiles = accounts.household(&this.profile.household);
                let mut profiles = this.profiles.iter();
                if let Some(profile) = profiles.find(|profile| profile.id == this.profile.id) {
                    this.profile = Arc::new(profile.clone());
                }
                cx.emit(AddonsEvent::Profiles(accounts));
                this.sync(cx);
            });
        }
    }

    /// `managed` when the add-ons are another profile's.
    fn row(&self, index: usize, addon: &Addon, managed: bool, cx: &mut Context<Self>) -> Div {
        let description = addon.manifest.description.as_ref();
        let to = |to: usize| {
            let id = addon.id.clone();
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.update(&id, json!({ "position": to }), cx);
            })
        };
        let up = (index > 0 && !self.busy).then(|| to(index - 1));
        let down = (index + 1 < self.addons.len() && !self.busy).then(|| to(index + 1));
        let arrow = |id: &'static str, name, enabled| {
            let color = theme::zinc_300();
            theme::icon_button((id, index), icon(name, px(15.)).text_color(color), enabled)
        };
        let (id, enabled) = (addon.id.clone(), addon.enabled);
        let switch = div()
            .id(("enabled", index))
            .mx(px(8.))
            .child(theme::switch(enabled))
            .map(|switch| {
                if self.busy {
                    return switch.opacity(0.6);
                }
                switch
                    .cursor_pointer()
                    .on_press(cx.listener(move |this, _, _, cx| {
                        this.update(&id, json!({ "enabled": !enabled }), cx);
                    }))
            });
        let trash = icon("trash-2", px(16.))
            .text_color(theme::zinc_500())
            .group_hover("uninstall", |icon| icon.text_color(theme::red_400()));
        div()
            .when(index > 0, |row| {
                row.border_t_1().border_color(theme::zinc_800())
            })
            .p(px(16.))
            .flex()
            .items_center()
            .gap(px(16.))
            .when(!enabled, |row| row.opacity(0.55))
            .child(logo(addon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .line_height(px(24.))
                            .font_weight(theme::MEDIUM)
                            .child(addon.manifest.name.clone()),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme::zinc_400())
                            .child(one_line(description.unwrap_or(&addon.manifest_id))),
                    ),
            )
            .when(!managed, |row| {
                row.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            arrow("move-up", "arrow-up", up.is_some())
                                .when_some(up, |button, up| button.on_press(up)),
                        )
                        .child(
                            arrow("move-down", "arrow-down", down.is_some())
                                .when_some(down, |button, down| button.on_press(down)),
                        )
                        .child(switch)
                        .child(
                            theme::icon_button(("uninstall", index), trash, !self.busy)
                                .group("uninstall")
                                .when(!self.busy, |button| {
                                    button.on_press(cx.listener(move |this, _, window, cx| {
                                        this.uninstall(index, window, cx);
                                    }))
                                }),
                        ),
                )
            })
    }
}

/// The add-on's picture without cropping, or its first letter.
fn logo(addon: &Addon) -> Div {
    let letter = initial(&addon.manifest.name);
    let letter = move || {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(18.))
            .font_weight(theme::SEMIBOLD)
            .text_color(theme::zinc_300())
            .child(letter.clone())
    };
    let frame = div()
        .size(px(48.))
        .flex_none()
        .p(px(6.))
        .rounded(px(12.))
        .bg(theme::zinc_800());
    match &addon.manifest.logo {
        Some(url) => frame.child(
            images::logo(url.clone(), (36., 36.))
                .size(px(36.))
                // Or else the picture's own ratio changes the size.
                .aspect_ratio(1.)
                .with_fallback(move || letter().into_any_element()),
        ),
        None => frame.child(letter()),
    }
}

/// Add-ons link to themselves with their own scheme.
fn manifest_url(text: &str) -> String {
    let text = text.trim();
    match text.strip_prefix("stremio://") {
        Some(rest) => format!("https://{rest}"),
        None => text.to_owned(),
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Render for AddonsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = |error: &SharedString| {
            div()
                .text_size(px(14.))
                .text_color(theme::red_400())
                .child(error.clone())
        };
        let source = addon_source::source(&self.profile, &self.profiles);
        let install = div()
            .p(px(20.))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(self.url.clone()))
                    .child(
                        theme::button(
                            "install",
                            icon("plus", px(16.)).text_color(theme::zinc_950()),
                        )
                        .child(if self.installing {
                            "Verifying…"
                        } else {
                            "Install"
                        })
                        .when(self.installing, |button| button.opacity(0.5))
                        .on_press(cx.listener(|this, _, _, cx| this.install(cx))),
                    ),
            )
            .children(self.install_error.as_ref().map(|e| problem(e).mt(px(12.))));
        let sync = theme::small(theme::ghost_button(
            "sync",
            icon("refresh-cw", px(14.)).text_color(theme::zinc_300()),
        ))
        .child("Sync")
        .map(|button| {
            if self.busy {
                return button.opacity(0.5);
            }
            button.on_press(cx.listener(|this, _, _, cx| this.sync(cx)))
        });
        let rows = self.addons.iter().enumerate();
        let rows: Vec<_> = rows
            .map(|(index, a)| self.row(index, a, source.is_some(), cx))
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .p(px(40.))
                .text_center()
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child("No add-ons installed yet.")
        });
        let installed = page::card()
            .children(
                self.error
                    .as_ref()
                    .map(|e| problem(e).mx(px(20.)).mt(px(12.))),
            )
            .children(rows)
            .children(empty);
        let share = match source {
            Some(_) => None,
            None => self.sharing().button(Self::sharing_changed(cx)),
        };
        let page = div()
            .id("addons")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(PADDING))
            .py(px(page::TOP))
            .child(page::header(
                "Add-ons",
                "Install, prioritize, and control the add-ons used for discovery and playback.",
                div(),
            ))
            .child(match source {
                Some(_) => {
                    let row = self.sharing().row(Self::sharing_changed(cx));
                    page::section("Linked", "", div(), page::card().child(row.p(px(20.))))
                }
                None => page::section(
                    "Install from manifest",
                    "Paste an add-on manifest URL.",
                    div(),
                    page::card().child(install),
                ),
            })
            .child(
                page::section(
                    "Installed",
                    match source {
                        Some(source) => format!("Managed from {}'s profile.", source.name),
                        None => "Higher sources are resolved first.".into(),
                    },
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .children(share)
                        .child(sync),
                    installed,
                )
                .mt(px(28.)),
            );
        scrollbar("addons-scrollbar", &self.scroll, page, window, cx).size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_add_ons_become_web_addresses() {
        let web = "https://a.example/x/manifest.json";
        assert_eq!(manifest_url(" stremio://a.example/x/manifest.json "), web);
        assert_eq!(manifest_url(web), web);
    }
}
