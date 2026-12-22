//! Connect to a server and sign in with an email and password.

use crate::{
    api::{Api, Session},
    input::{Submitted, TextField},
    theme::{self, alpha},
};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, SharedString,
    Window, div, prelude::*, px,
};

pub struct SignIn {
    server: Entity<TextField>,
    email: Entity<TextField>,
    password: Entity<TextField>,
    pending: bool,
    error: Option<SharedString>,
}

impl EventEmitter<Session> for SignIn {}

impl SignIn {
    pub fn new(error: Option<SharedString>, cx: &mut Context<Self>) -> Self {
        let mut field = |label, placeholder, secret| {
            let field = cx.new(|cx| TextField::new(label, placeholder, secret, cx));
            cx.subscribe(&field, |this, _, _: &Submitted, cx| this.submit(cx))
                .detach();
            field
        };
        Self {
            server: field("Server", "https://conduit.example.com", false),
            email: field("Email address", "you@example.com", false),
            password: field("Password", "Enter your password", true),
            pending: false,
            error,
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let text = |field: &Entity<TextField>| field.read(cx).text().to_owned();
        let request = Api::sign_in(text(&self.server), text(&self.email), text(&self.password));
        self.pending = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                this.pending = false;
                match result {
                    Ok(session) => cx.emit(session),
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Focusable for SignIn {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.server.focus_handle(cx)
    }
}

impl Render for SignIn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = div()
            .mb(px(8.))
            .text_center()
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(32.))
                    .font_weight(theme::SEMIBOLD)
                    .child("Welcome back"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(14.))
                    .text_color(theme::zinc_400())
                    .child("Sign in to continue to your household."),
            );
        let card = div()
            .p(px(32.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .rounded(px(16.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_900())
            .child(heading)
            .children([
                self.server.clone(),
                self.email.clone(),
                self.password.clone(),
            ])
            .children(self.error.clone().map(|error| {
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(alpha(theme::red_950(), 0.5))
                    .text_size(px(14.))
                    .text_color(theme::red_200())
                    .child(error)
            }))
            .child(
                theme::button(
                    "sign-in",
                    if self.pending {
                        "Signing in…"
                    } else {
                        "Sign in"
                    },
                )
                .h(px(44.))
                .w_full()
                .when(self.pending, |button| button.opacity(0.5))
                .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::zinc_950())
            .child(
                div()
                    .w(px(432.))
                    .child(
                        div()
                            .mb(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(10.))
                            .text_size(px(20.))
                            .font_weight(theme::SEMIBOLD)
                            .child(theme::mark(px(40.)))
                            .child("conduit"),
                    )
                    .child(card),
            )
    }
}
