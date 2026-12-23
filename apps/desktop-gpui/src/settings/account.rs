//! Signing in: the password, recovery codes and signing out.

use super::{SettingsEvent, SettingsPage, labeled, problem, sections, titled};
use crate::{
    api::{Api, SignInMethods},
    input::{Kind, Submitted, TextField},
    prompt,
    theme::{self, alpha, icon},
    zoom::px,
};
use anyhow::Result;
use gpui::{
    ClipboardItem, Context, Div, Entity, IntoElement, Render, SharedString, WeakEntity, Window,
    div, prelude::*,
};
use std::future::Future;

/// The shortest password the server takes.
const PASSWORD_LENGTH: usize = 8;

pub struct AccountSettings {
    api: Api,
    page: WeakEntity<SettingsPage>,
    /// `None` until the server answers.
    methods: Option<SignInMethods>,
    password: Entity<TextField>,
    codes: Vec<String>,
    busy: bool,
    password_error: Option<SharedString>,
    codes_error: Option<SharedString>,
}

impl AccountSettings {
    pub fn new(api: Api, page: WeakEntity<SettingsPage>, cx: &mut Context<Self>) -> Self {
        let password =
            cx.new(|cx| TextField::new("", "New local password", Kind::Password, cx).compact());
        cx.subscribe(&password, |this, _, _: &Submitted, cx| {
            this.enable_password(cx)
        })
        .detach();
        cx.observe(&password, |_, _, cx| cx.notify()).detach();
        let mut account = Self {
            api,
            page,
            methods: None,
            password,
            codes: Vec::new(),
            busy: false,
            password_error: None,
            codes_error: None,
        };
        account.change_password(async { Ok(()) }, cx);
        account
    }

    /// Changes something about the password and then shows what the server has.
    fn change_password(
        &mut self,
        request: impl Future<Output = Result<()>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.password_error = None;
        cx.notify();
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let result = async {
                request.await?;
                api.sign_in_methods().await
            };
            let result = result.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(methods) => {
                        this.methods = Some(methods);
                        this.password
                            .update(cx, |password, cx| password.set_text("", cx));
                    }
                    Err(error) => this.password_error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn password_ready(&self, cx: &Context<Self>) -> bool {
        !self.busy && self.password.read(cx).text().chars().count() >= PASSWORD_LENGTH
    }

    fn enable_password(&mut self, cx: &mut Context<Self>) {
        if !self.password_ready(cx) {
            return;
        }
        let password = self.password.read(cx).text().to_owned();
        let api = self.api.clone();
        self.change_password(async move { api.set_password(Some(password)).await }, cx);
    }

    fn disable_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = prompt::confirm("Disable local password login?", "Disable", window, cx);
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            if answer.await {
                let request = async move { api.set_password(None).await };
                let _ = this.update(cx, |this, cx| this.change_password(request, cx));
            }
        })
        .detach();
    }

    fn generate_codes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let message = "Replace any existing recovery codes with a new set?";
        let answer = prompt::confirm(message, "Replace", window, cx);
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            if !answer.await {
                return;
            }
            let result = api.new_recovery_codes().await;
            let _ = this.update(cx, |this, cx| {
                this.codes_error = None;
                match result {
                    Ok(codes) => this.codes = codes,
                    Err(error) => this.codes_error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn status(&self) -> Div {
        let check = div()
            .size(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(alpha(theme::emerald_400(), 0.1))
            .child(icon("shield-check", px(19.)).text_color(theme::emerald_300()));
        div()
            .p(px(20.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(check)
            .child(labeled(
                "Signed in",
                format!("Server: {}", self.api.server_name()),
                4.,
            ))
    }

    fn password(&self, cx: &mut Context<Self>) -> Div {
        let row = div().p(px(20.));
        let error = self.password_error.as_ref().map(problem);
        let Some(methods) = &self.methods else {
            let waiting = error.unwrap_or_else(|| {
                div()
                    .text_size(px(14.))
                    .text_color(theme::zinc_400())
                    .child("Loading…")
            });
            return row.child(waiting);
        };
        let password = if methods.password_enabled {
            pill("Password enabled".into(), true)
        } else {
            pill("Password disabled".into(), false)
        };
        let providers = methods.linked_providers.iter();
        let providers = providers.map(|provider| pill(format!("{provider} connected"), true));
        let ready = self.password_ready(cx);
        row.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(password)
                .children(providers),
        )
        .when(!methods.password_enabled, |row| {
            row.child(
                div()
                    .mt(px(20.))
                    .max_w(px(576.))
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(self.password.clone()))
                    .child(
                        theme::button("enable-password", "Enable")
                            .when(!ready, |button| button.opacity(0.5).cursor_default())
                            .on_click(cx.listener(|this, _, _, cx| this.enable_password(cx))),
                    ),
            )
        })
        .when(
            methods.password_enabled && !methods.linked_providers.is_empty(),
            |row| {
                let button = theme::destructive_button("disable-password", "Disable password");
                row.child(
                    div().mt(px(20.)).flex().child(
                        button
                            .when(self.busy, |button| button.opacity(0.5))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.disable_password(window, cx);
                            })),
                    ),
                )
            },
        )
        .children(error.map(|error| error.mt(px(12.))))
    }

    fn recovery(&self, cx: &mut Context<Self>) -> Div {
        let codes = (!self.codes.is_empty()).then(|| {
            let copied = self.codes.join("\n");
            let copy = theme::small(theme::ghost_button(
                "copy-codes",
                icon("copy", px(14.)).text_color(theme::zinc_300()),
            ))
            .child("Copy")
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            });
            div()
                .mt(px(16.))
                .p(px(16.))
                .flex()
                .items_start()
                .justify_between()
                .rounded(px(12.))
                .border_1()
                .border_color(alpha(theme::amber_400(), 0.2))
                .bg(alpha(theme::amber_400(), 0.05))
                .text_size(px(12.))
                .line_height(px(24.))
                .text_color(theme::amber_300())
                .child(div().children(self.codes.iter().map(|code| div().child(code.clone()))))
                .child(copy)
        });
        let glyph = icon("key-round", px(15.)).text_color(theme::zinc_100());
        div()
            .p(px(20.))
            .child(labeled(
                "Recovery codes",
                "Each code works once. Generating a new set invalidates the old one.",
                4.,
            ))
            .children(codes)
            .child(
                div().mt(px(16.)).flex().child(
                    theme::secondary_button("new-codes", glyph)
                        .child("Generate new codes")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.generate_codes(window, cx);
                        })),
                ),
            )
            .children(self.codes_error.as_ref().map(|e| problem(e).mt(px(12.))))
    }
}

fn pill(label: String, on: bool) -> Div {
    let (fill, text) = if on {
        (theme::emerald_950(), theme::emerald_300())
    } else {
        (theme::zinc_800(), theme::zinc_400())
    };
    div()
        .px(px(10.))
        .py(px(4.))
        .rounded_full()
        .bg(fill)
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(text)
        .child(label)
}

impl Render for AccountSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let glyph = icon("log-out", px(15.)).text_color(theme::red_200());
        let sign_out = theme::destructive_button("sign-out", glyph)
            .child("Sign out")
            .on_click(cx.listener(|this, _, _, cx| {
                let _ = this
                    .page
                    .update(cx, |_, cx| cx.emit(SettingsEvent::SignOut));
            }));
        sections([
            titled("Status", [self.status()]),
            titled("Security", [self.password(cx), self.recovery(cx)]),
            titled("Session", [div().p(px(20.)).flex().child(sign_out)]),
        ])
    }
}
