//! PINs: the page that asks for one, and the proof a change needs. The server checks them, see
//! `apps/server/src/profile-pins.ts`.

use crate::{
    api::{Accounts, Api, Profile},
    focus::Press as _,
    input::{Kind, Submitted, TextField},
    profiles::avatar,
    theme::{self, icon},
    zoom::px,
};
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render,
    SharedString, Stateful, Window, div, prelude::*,
};
use serde_json::{Value, json};
use std::sync::Arc;

pub const LENGTH: usize = 4;
pub const KIDS_DESCRIPTION: &str = "Labels a child's profile. It does not hide any titles yet.";
pub const NO_PASSWORD: &str =
    "If your account has no password, log out, sign in again, and leave this empty.";

/// Shows that a change is allowed.
#[derive(Clone)]
pub enum Proof {
    /// Nothing guards it yet.
    None,
    Pin(String),
    /// The way back in after a forgotten PIN.
    Password(String),
}

impl Proof {
    /// Adds itself to what goes to the server.
    pub fn add_to(&self, body: &mut Value) {
        match self {
            Self::None => {}
            Self::Pin(pin) => body["currentPin"] = json!(pin),
            Self::Password(password) => body["accountPassword"] = json!(password),
        }
    }
}

/// A field that takes four digits and shows dots.
pub fn field<T: 'static>(label: impl Into<SharedString>, cx: &mut Context<T>) -> Entity<TextField> {
    let field = cx.new(|cx| TextField::new(label, "4 digits", Kind::Password, cx).compact());
    cx.observe(&field, |_, field, cx| {
        let digits = digits(field.read(cx).text());
        if digits != field.read(cx).text() {
            field.update(cx, |field, cx| field.set_text(digits, cx));
        }
        cx.notify();
    })
    .detach();
    field
}

fn digits(text: &str) -> String {
    let digits = text.chars().filter(char::is_ascii_digit);
    digits.take(LENGTH).collect()
}

pub fn is_complete(field: &Entity<TextField>, cx: &App) -> bool {
    field.read(cx).text().len() == LENGTH
}

pub enum LockEvent {
    Opened,
    Select(String),
    SignOut,
}

/// Stands in for the whole app until the profile's PIN is entered.
pub struct LockScreen {
    api: Api,
    accounts: Arc<Accounts>,
    profile: Arc<Profile>,
    pin: Entity<TextField>,
    password: Entity<TextField>,
    forgot: bool,
    pending: bool,
    error: Option<SharedString>,
}

impl EventEmitter<LockEvent> for LockScreen {}

impl LockScreen {
    pub fn new(
        api: Api,
        accounts: Arc<Accounts>,
        profile: Arc<Profile>,
        cx: &mut Context<Self>,
    ) -> Self {
        let pin = field("", cx);
        cx.observe(&pin, |this, pin, cx| {
            if is_complete(&pin, cx) && !this.pending {
                let pin = pin.read(cx).text().to_owned();
                this.open(Proof::Pin(pin), cx);
            }
        })
        .detach();
        let password =
            cx.new(|cx| TextField::new("", "Account password", Kind::Password, cx).compact());
        cx.subscribe(&password, |this, _, _: &Submitted, cx| {
            this.open_with_password(cx)
        })
        .detach();
        Self {
            api,
            accounts,
            profile,
            pin,
            password,
            forgot: false,
            pending: false,
            error: None,
        }
    }

    pub fn failed(&mut self, error: SharedString, cx: &mut Context<Self>) {
        self.pending = false;
        self.error = Some(error);
        self.pin.update(cx, |pin, cx| pin.set_text("", cx));
        cx.notify();
    }

    fn open_with_password(&mut self, cx: &mut Context<Self>) {
        let password = self.password.read(cx).text().to_owned();
        self.open(Proof::Password(password), cx);
    }

    fn open(&mut self, proof: Proof, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let (api, profile) = (self.api.clone(), self.profile.id.clone());
        cx.spawn(async move |this, cx| {
            let result = api.unlock_profile(&profile, &proof).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => cx.emit(LockEvent::Opened),
                Err(error) => this.failed(format!("{error:#}").into(), cx),
            });
        })
        .detach();
    }

    fn other(&self, index: usize, profile: &Profile, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = profile.id.clone();
        let locked = profile.lock.is_some();
        div()
            .id(("other-profile", index))
            .w(px(80.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(theme::zinc_400())
            .hover(|other| other.text_color(theme::white()))
            .on_press(cx.listener(move |_, _, _, cx| cx.emit(LockEvent::Select(id.clone()))))
            .child(avatar(profile, 48., 16.))
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().min_w_0().truncate().child(profile.name.clone()))
                    .when(locked, |name| {
                        name.child(icon("key-round", px(11.)).text_color(theme::zinc_400()))
                    }),
            )
    }

    fn entry(&self, cx: &mut Context<Self>) -> Div {
        if !self.forgot {
            return div().w(px(160.)).child(self.pin.clone());
        }
        let open = theme::button("open-profile", "Open profile")
            .when(self.pending, |button| button.opacity(0.5).cursor_default())
            .on_press(cx.listener(|this, _, _, cx| this.open_with_password(cx)));
        div()
            .w(px(360.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.password.clone())
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(theme::zinc_400())
                    .child(format!("Then change the PIN in Settings. {NO_PASSWORD}")),
            )
            .child(open)
    }
}

impl Focusable for LockScreen {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.pin.focus_handle(cx)
    }
}

impl Render for LockScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let others = self.accounts.profiles.iter().enumerate();
        let others = others.filter(|(_, other)| other.id != self.profile.id);
        let others: Vec<_> = others.map(|(index, p)| self.other(index, p, cx)).collect();
        let link = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(theme::zinc_400())
                .hover(|link| link.text_color(theme::white()))
                .child(label)
        };
        let forgot = if self.forgot {
            "Enter PIN"
        } else {
            "Forgot PIN?"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(theme::background())
            .child(avatar(&self.profile, 80., 30.))
            .child(
                div()
                    .mt(px(16.))
                    .max_w(px(360.))
                    .truncate()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(theme::SEMIBOLD)
                    .child(self.profile.name.clone()),
            )
            .child(div().mt(px(20.)).child(self.entry(cx)))
            .child(
                div()
                    .my(px(12.))
                    .min_h(px(20.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(theme::red_400())
                    .children(self.error.clone()),
            )
            .child(
                link("forgot-pin", forgot).on_press(cx.listener(|this, _, window, cx| {
                    this.forgot = !this.forgot;
                    this.error = None;
                    let field = if this.forgot {
                        &this.password
                    } else {
                        &this.pin
                    };
                    window.focus(&field.focus_handle(cx), cx);
                    cx.notify();
                })),
            )
            .child(
                div()
                    .mt(px(40.))
                    .max_w(px(480.))
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(16.))
                    .children(others),
            )
            .child(
                div().mt(px(32.)).child(
                    link("log-out", "Log out")
                        .on_press(cx.listener(|_, _, _, cx| cx.emit(LockEvent::SignOut))),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_is_four_digits() {
        assert_eq!(digits("12a3-456"), "1234");
        assert_eq!(digits("١٢٣٤"), "");
    }

    #[test]
    fn a_proof_adds_only_itself() {
        let body = |proof: Proof| {
            let mut body = json!({ "pin": null });
            proof.add_to(&mut body);
            body
        };
        assert_eq!(body(Proof::None), json!({ "pin": null }));
        assert_eq!(
            body(Proof::Pin("1234".into())),
            json!({ "pin": null, "currentPin": "1234" })
        );
        assert_eq!(
            body(Proof::Password(String::new())),
            json!({ "pin": null, "accountPassword": "" })
        );
    }
}
