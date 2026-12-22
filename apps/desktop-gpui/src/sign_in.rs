//! Connect to a server and sign in, with an email and password or through the
//! browser when the server offers a provider.

use crate::{
    api::{Api, Session},
    browser_sign_in::{self, BrowserSignIn, Provider},
    input::{Kind, Submitted, TextField},
    scrollbar::scrollbar,
    theme::{self, alpha},
};
use anyhow::Result;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, ScrollHandle,
    SharedString, Task, Window, div, prelude::*, px,
};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Pending {
    Email,
    Browser,
}

pub struct SignIn {
    server: Entity<TextField>,
    email: Entity<TextField>,
    password: Entity<TextField>,
    /// The server address that `provider` belongs to.
    checked: String,
    provider: Option<Provider>,
    /// Looks up the provider. Replacing it cancels the previous lookup.
    lookup: Task<()>,
    pending: Option<Pending>,
    /// The running sign-in. Replacing it cancels the previous one.
    sign_in: Task<()>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl EventEmitter<Session> for SignIn {}

impl SignIn {
    pub fn new(error: Option<SharedString>, cx: &mut Context<Self>) -> Self {
        let mut field = |label: &'static str, placeholder: &'static str, kind| {
            let field = cx.new(|cx| TextField::new(label, placeholder, kind, cx));
            cx.subscribe(&field, |this, _, _: &Submitted, cx| this.submit(cx))
                .detach();
            field
        };
        let server = field("Server", "https://conduit.example.com", Kind::Text);
        let (email, password) = (
            field("Email address", "you@example.com", Kind::Text),
            field("Password", "Enter your password", Kind::Password),
        );
        cx.observe(&server, |this, _, cx| this.look_up_provider(cx))
            .detach();
        Self {
            server,
            email,
            password,
            checked: String::new(),
            provider: None,
            lookup: Task::ready(()),
            pending: None,
            sign_in: Task::ready(()),
            error,
            scroll: ScrollHandle::new(),
        }
    }

    /// Asks the server for its provider once typing pauses.
    fn look_up_provider(&mut self, cx: &mut Context<Self>) {
        let server = self.server.read(cx).text().to_owned();
        if server == self.checked {
            return;
        }
        self.checked = server.clone();
        self.provider = None;
        cx.notify();
        self.lookup = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            // A wrong or half-typed address is reported on sign-in, not here.
            let provider = browser_sign_in::provider(server).await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.provider = provider;
                cx.notify();
            });
        });
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.pending == Some(Pending::Email) {
            return;
        }
        let text = |field: &Entity<TextField>| field.read(cx).text().to_owned();
        let request = Api::sign_in(text(&self.server), text(&self.email), text(&self.password));
        self.begin(Pending::Email, cx);
        self.sign_in = cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| this.end(result, cx));
        });
    }

    /// Clicking again while waiting starts over, in case the tab was closed.
    fn sign_in_with_browser(&mut self, cx: &mut Context<Self>) {
        let server = self.server.read(cx).text().to_owned();
        self.begin(Pending::Browser, cx);
        self.sign_in = cx.spawn(async move |this, cx| {
            let result = async {
                let waiting = BrowserSignIn::start(server).await?;
                cx.update(|cx| cx.open_url(&waiting.url));
                waiting.finish().await
            }
            .await;
            let _ = this.update(cx, |this, cx| this.end(result, cx));
        });
    }

    fn begin(&mut self, pending: Pending, cx: &mut Context<Self>) {
        self.pending = Some(pending);
        self.error = None;
        cx.notify();
    }

    fn end(&mut self, result: Result<Session>, cx: &mut Context<Self>) {
        self.pending = None;
        match result {
            Ok(session) => cx.emit(session),
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    fn render_provider(&self, provider: &Provider, cx: &mut Context<Self>) -> impl IntoElement {
        let label: SharedString = if self.pending == Some(Pending::Browser) {
            "Finish signing in in your browser…".into()
        } else {
            provider.display_name.clone().into()
        };
        let line = || div().h(px(1.)).flex_1().bg(theme::zinc_800());
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                theme::light_button("browser-sign-in")
                    .h(px(44.))
                    .w_full()
                    .when(provider.kind == "google", |button| {
                        button.child(theme::google_mark(px(18.)))
                    })
                    .child(label)
                    .on_click(cx.listener(|this, _, _, cx| this.sign_in_with_browser(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(11.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_500())
                    .child(line())
                    .child("OR CONTINUE WITH EMAIL")
                    .child(line()),
            )
    }
}

impl Focusable for SignIn {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.server.focus_handle(cx)
    }
}

impl Render for SignIn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(self.server.clone())
            .children(
                self.provider
                    .as_ref()
                    .map(|provider| self.render_provider(provider, cx)),
            )
            .children([self.email.clone(), self.password.clone()])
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
                    if self.pending == Some(Pending::Email) {
                        "Signing in…"
                    } else {
                        "Sign in"
                    },
                )
                .h(px(44.))
                .w_full()
                .when(self.pending == Some(Pending::Email), |button| {
                    button.opacity(0.5)
                })
                .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            );
        let form = div()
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
            .child(card);
        // Scrolls when the window is shorter than the form.
        let page = div()
            .id("sign-in-page")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .min_h_full()
                    .py(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(form),
            );
        scrollbar("sign-in-scrollbar", &self.scroll, page, window, cx)
            .size_full()
            .bg(theme::zinc_950())
    }
}
