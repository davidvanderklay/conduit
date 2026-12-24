//! Adds, changes and removes the PIN of a profile and the household's parental PIN.

use super::{SettingsPage, labeled, problem};
use crate::{
    api::{Accounts, Api, Profile},
    focus::Press as _,
    input::{Kind, TextField},
    page::card,
    pin::{self, NO_PASSWORD, Proof},
    theme,
    zoom::px,
};
use gpui::{
    Context, Div, Entity, Focusable as _, IntoElement, Render, SharedString, WeakEntity, Window,
    div, prelude::*,
};
use std::sync::Arc;

/// Whose PIN it is.
#[derive(Clone, Copy, PartialEq)]
enum Owner {
    Profile,
    Household,
}

/// The change being made.
struct Change {
    owner: Owner,
    remove: bool,
    /// Uses the account password in place of the current PIN.
    forgot: bool,
    new: Entity<TextField>,
    current: Entity<TextField>,
    password: Entity<TextField>,
}

pub struct PinSettings {
    api: Api,
    page: WeakEntity<SettingsPage>,
    profiles: Vec<Profile>,
    profile: Profile,
    change: Option<Change>,
    pending: bool,
    error: Option<SharedString>,
}

impl PinSettings {
    /// `None` when the server has no PINs.
    pub fn new(
        api: Api,
        page: WeakEntity<SettingsPage>,
        profiles: Vec<Profile>,
        profile: Profile,
    ) -> Option<Self> {
        profile.parental_pin?;
        Some(Self {
            api,
            page,
            profiles,
            profile,
            change: None,
            pending: false,
            error: None,
        })
    }

    pub fn set_profiles(&mut self, profiles: Vec<Profile>) {
        if let Some(profile) = profiles.iter().find(|p| p.id == self.profile.id) {
            self.profile = profile.clone();
        }
        self.profiles = profiles;
    }

    fn exists(&self, owner: Owner) -> bool {
        match owner {
            Owner::Profile => self.profile.has_pin,
            Owner::Household => self.profile.parental_pin == Some(true),
        }
    }

    /// Whether a PIN guards the change already.
    fn asks_for_pin(&self, owner: Owner) -> bool {
        self.exists(owner) || self.exists(Owner::Household)
    }

    /// The parental PIN opens every profile, so the first one can't be added over a profile's PIN
    /// without the account password.
    fn needs_password(&self, owner: Owner) -> bool {
        owner == Owner::Household
            && !self.exists(owner)
            && self.profiles.iter().any(|profile| profile.has_pin)
    }

    fn start(&mut self, owner: Owner, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        let current = match (owner, self.profile.has_pin) {
            (Owner::Household, _) => "Current parental PIN",
            (Owner::Profile, true) => "Current PIN or parental PIN",
            (Owner::Profile, false) => "Parental PIN",
        };
        let change = Change {
            owner,
            remove,
            forgot: false,
            new: pin::field("New PIN", cx),
            current: pin::field(current, cx),
            password: cx
                .new(|cx| TextField::new("Account password", "", Kind::Password, cx).compact()),
        };
        let first = if self.needs_password(owner) {
            &change.password
        } else if self.asks_for_pin(owner) {
            &change.current
        } else {
            &change.new
        };
        window.focus(&first.focus_handle(cx), cx);
        self.change = Some(change);
        self.error = None;
        cx.notify();
    }

    fn proof(&self, change: &Change, cx: &Context<Self>) -> Proof {
        let text = |field: &Entity<TextField>| field.read(cx).text().to_owned();
        if change.forgot || self.needs_password(change.owner) {
            Proof::Password(text(&change.password))
        } else if self.asks_for_pin(change.owner) {
            Proof::Pin(text(&change.current))
        } else {
            Proof::None
        }
    }

    fn is_ready(&self, change: &Change, cx: &Context<Self>) -> bool {
        let proven = match self.proof(change, cx) {
            Proof::Pin(_) => pin::is_complete(&change.current, cx),
            _ => true,
        };
        !self.pending && proven && (change.remove || pin::is_complete(&change.new, cx))
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(change) = &self.change else {
            return;
        };
        if !self.is_ready(change, cx) {
            return;
        }
        let path = match change.owner {
            Owner::Profile => format!("/v1/profiles/{}/pin", self.profile.id),
            Owner::Household => format!("/v1/households/{}/parental-pin", self.profile.household),
        };
        let new = (!change.remove).then(|| change.new.read(cx).text().to_owned());
        let proof = self.proof(change, cx);
        self.pending = true;
        self.error = None;
        cx.notify();
        let (api, this, page) = (self.api.clone(), cx.entity(), self.page.upgrade());
        cx.spawn(async move |_, cx| {
            let result = async {
                api.save_pin(path, new, &proof).await?;
                anyhow::Ok(Arc::new(api.accounts().await?))
            };
            let result: anyhow::Result<Arc<Accounts>> = result.await;
            this.update(cx, |this, cx| {
                this.pending = false;
                match &result {
                    Ok(accounts) => {
                        this.change = None;
                        this.set_profiles(accounts.household(&this.profile.household));
                    }
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
            if let (Some(page), Ok(accounts)) = (page, result) {
                page.update(cx, |page, cx| page.profiles_changed(accounts, cx));
            }
        })
        .detach();
    }

    fn row(&self, owner: Owner, cx: &mut Context<Self>) -> Div {
        let (id, title, description) = match owner {
            Owner::Profile => (
                "profile-pin",
                format!("PIN for {}", self.profile.name),
                "Asked for when this profile opens.",
            ),
            Owner::Household => (
                "parental-pin",
                "Parental PIN".into(),
                "Opens every profile, and locks those that are not for kids and have no age \
                 limit. Adding a profile or changing its limit takes it too.",
            ),
        };
        let exists = self.exists(owner);
        let change = self.change.as_ref().filter(|change| change.owner == owner);
        let buttons = change.is_none().then(|| {
            let save = theme::secondary_button(id, if exists { "Change" } else { "Add PIN" })
                .on_press(cx.listener(move |this, _, window, cx| {
                    this.start(owner, false, window, cx);
                }));
            let remove = exists.then(|| {
                theme::ghost_button((id, 1usize), "Remove").on_press(cx.listener(
                    move |this, _, window, cx| {
                        this.start(owner, true, window, cx);
                    },
                ))
            });
            div()
                .flex()
                .flex_none()
                .gap(px(8.))
                .child(save)
                .children(remove)
        });
        div()
            .p(px(20.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(labeled(title, description, 4.).flex_1())
                    .children(buttons),
            )
            .children(change.map(|change| self.form(change, cx)))
    }

    fn form(&self, change: &Change, cx: &mut Context<Self>) -> Div {
        let ready = self.is_ready(change, cx);
        let field = |field: &Entity<TextField>| div().w(px(260.)).child(field.clone());
        let proof = match self.proof(change, cx) {
            Proof::None => None,
            Proof::Pin(_) => Some(field(&change.current)),
            Proof::Password(_) => Some(
                div().child(field(&change.password)).child(
                    div()
                        .mt(px(8.))
                        .text_size(px(12.))
                        .line_height(px(20.))
                        .text_color(theme::zinc_400())
                        .child(NO_PASSWORD),
                ),
            ),
        };
        let forgot = self.asks_for_pin(change.owner).then(|| {
            let label = if change.forgot {
                "Use PIN"
            } else {
                "Forgot PIN?"
            };
            theme::ghost_button("forgot-pin", label).on_press(cx.listener(|this, _, _, cx| {
                if let Some(change) = &mut this.change {
                    change.forgot = !change.forgot;
                }
                this.error = None;
                cx.notify();
            }))
        });
        let label = if change.remove {
            "Remove PIN"
        } else {
            "Save PIN"
        };
        div()
            .mt(px(16.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(proof)
            .when(!change.remove, |form| form.child(field(&change.new)))
            .children(self.error.as_ref().map(problem))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::button("save-pin", label)
                            .when(!ready, |button| button.opacity(0.5).cursor_default())
                            .on_press(cx.listener(|this, _, _, cx| this.save(cx))),
                    )
                    .child(
                        theme::ghost_button("cancel-pin", "Cancel").on_press(cx.listener(
                            |this, _, _, cx| {
                                if !this.pending {
                                    this.change = None;
                                    cx.notify();
                                }
                            },
                        )),
                    )
                    .children(forgot),
            )
    }
}

impl Render for PinSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let household = self.row(Owner::Household, cx);
        card()
            .child(self.row(Owner::Profile, cx))
            .child(household.border_t_1().border_color(theme::zinc_800()))
    }
}
