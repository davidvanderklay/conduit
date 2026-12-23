//! What a new account sees first: naming its household and first profile.

use crate::{
    api::Api,
    focus::Press as _,
    input::{Kind, Submitted, TextField},
    theme::{self, icon},
    zoom::px,
};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, SharedString,
    Task, Window, div, prelude::*,
};

pub enum HouseholdEvent {
    Created,
    SignOut,
}

pub struct HouseholdSetup {
    api: Api,
    name: Entity<TextField>,
    profile: Entity<TextField>,
    /// The running request.
    create: Option<Task<()>>,
    error: Option<SharedString>,
}

impl EventEmitter<HouseholdEvent> for HouseholdSetup {}

impl HouseholdSetup {
    pub fn new(api: Api, window: &Window, cx: &mut Context<Self>) -> Self {
        let mut field = |hint: &'static str| {
            let field = cx.new(|cx| TextField::new("", hint, Kind::Text, cx));
            cx.subscribe_in(&field, window, |this, _, _: &Submitted, window, cx| {
                this.submit(window, cx)
            })
            .detach();
            field
        };
        Self {
            api,
            name: field("Household name"),
            profile: field("First profile name"),
            create: None,
            error: None,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.create.is_some() || !TextField::filled([&self.name, &self.profile], window, cx) {
            return;
        }
        let text = |field: &Entity<TextField>| field.read(cx).text().trim().to_owned();
        let (api, name, profile) = (self.api.clone(), text(&self.name), text(&self.profile));
        self.error = None;
        self.create = Some(cx.spawn(async move |this, cx| {
            let result = api.create_household(&name, &profile).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => cx.emit(HouseholdEvent::Created),
                    Err(error) => {
                        this.create = None;
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Focusable for HouseholdSetup {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name.focus_handle(cx)
    }
}

impl Render for HouseholdSetup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.create.is_some();
        let label = if busy {
            "Creating…"
        } else {
            "Create household"
        };
        let card = div()
            .w(px(512.))
            .p(px(32.))
            .rounded(px(16.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_900())
            .child(icon("server", px(24.)).text_color(theme::amber_400()))
            .child(
                div()
                    .mt(px(20.))
                    .text_size(px(30.))
                    .line_height(px(36.))
                    .font_weight(theme::SEMIBOLD)
                    .child("Create your household"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .text_color(theme::zinc_400())
                    .child(
                        "Profiles, add-ons, and watch state will synchronize through this server.",
                    ),
            )
            .child(
                div()
                    .mt(px(28.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(self.name.clone())
                    .child(self.profile.clone())
                    .children(self.error.clone().map(|error| {
                        div()
                            .text_size(px(14.))
                            .text_color(theme::red_400())
                            .child(error)
                    }))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(
                                theme::button("create-household", label)
                                    .when(busy, |button| button.opacity(0.5).cursor_default())
                                    .on_press(
                                        cx.listener(|this, _, window, cx| this.submit(window, cx)),
                                    ),
                            )
                            .child(theme::ghost_button("sign-out", "Log out").on_press(
                                cx.listener(|_, _, _, cx| cx.emit(HouseholdEvent::SignOut)),
                            )),
                    ),
            );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::zinc_950())
            .child(card)
    }
}
