//! Changes and adds profiles.

use super::{SettingsEvent, SettingsPage, labeled, pins::PinSettings, problem, sections};
use crate::{
    addon_source::{self, Choice, Outcome, Subject, new_profile_fields},
    api::{Accounts, Api, Profile, ProfileValues},
    input::{Kind, Submitted, TextField},
    page::{card, section},
    pin::{self, Proof},
    profiles::{AvatarPicker, add_button, avatar, is_web_address},
    ratings,
    theme::{self, alpha, icon},
    zoom::px,
};
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, SharedString, Stateful, WeakEntity, Window,
    div, prelude::*,
};
use serde_json::json;
use std::sync::Arc;

pub struct ProfileSettings {
    api: Api,
    page: WeakEntity<SettingsPage>,
    household: String,
    /// Those of the household.
    profiles: Vec<Profile>,
    /// The profile being changed. `None` adds one.
    editing: Option<Profile>,
    name: Entity<TextField>,
    is_kids: bool,
    limit: Option<u8>,
    parental_pin: Entity<TextField>,
    /// Those of the profile being changed.
    pins: Option<Entity<PinSettings>>,
    /// Only of a profile being added.
    addons: Option<Choice>,
    avatar: Entity<AvatarPicker>,
    pending: bool,
    error: Option<SharedString>,
}

impl ProfileSettings {
    pub fn new(
        api: Api,
        page: WeakEntity<SettingsPage>,
        accounts: Arc<Accounts>,
        profile: &Profile,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| TextField::new("Profile name", "", Kind::Text, cx).compact());
        cx.subscribe(&name, |this, _, _: &Submitted, cx| this.save(cx))
            .detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let mut settings = Self {
            api,
            page,
            household: profile.household.clone(),
            profiles: Vec::new(),
            editing: None,
            name,
            is_kids: false,
            limit: None,
            parental_pin: pin::field("Parental PIN", cx),
            pins: None,
            addons: None,
            avatar: cx.new(|cx| AvatarPicker::new(None, cx)),
            pending: false,
            error: None,
        };
        settings.set_profiles(&accounts, cx);
        settings.edit(Some(profile.clone()), cx);
        settings
    }

    pub fn set_profiles(&mut self, accounts: &Accounts, cx: &mut Context<Self>) {
        self.profiles = accounts.household(&self.household);
        if let Some(pins) = &self.pins {
            let profiles = self.profiles.clone();
            pins.update(cx, |pins, _| pins.set_profiles(profiles));
        }
        if let Some(editing) = &mut self.editing {
            let mut profiles = self.profiles.iter();
            if let Some(profile) = profiles.find(|profile| profile.id == editing.id) {
                *editing = profile.clone();
            }
        }
    }

    fn edit(&mut self, profile: Option<Profile>, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let name = profile.as_ref().map(|p| p.name.clone());
        self.name
            .update(cx, |field, cx| field.set_text(name.unwrap_or_default(), cx));
        self.is_kids = profile.as_ref().is_some_and(|p| p.is_kids);
        self.limit = profile.as_ref().and_then(|p| p.rating_limit.flatten());
        self.addons = None;
        self.avatar = cx.new(|cx| AvatarPicker::new(profile.as_ref(), cx));
        cx.observe(&self.avatar, |_, _, cx| cx.notify()).detach();
        self.parental_pin
            .update(cx, |field, cx| field.set_text("", cx));
        self.pins = profile.as_ref().and_then(|profile| {
            let (api, page) = (self.api.clone(), self.page.clone());
            let pins = PinSettings::new(api, page, self.profiles.clone(), profile.clone())?;
            Some(cx.new(|_| pins))
        });
        self.editing = profile;
        self.error = None;
        cx.notify();
    }

    /// Whether the server can limit what profiles see.
    fn can_limit(&self) -> bool {
        let mut profiles = self.profiles.iter();
        profiles.any(|profile| profile.rating_limit.is_some())
    }

    /// `None` when it stays as it is.
    fn new_limit(&self) -> Option<Option<u8>> {
        ratings::changed_limit(self.is_kids, self.limit, self.editing.as_ref())
            .filter(|_| self.can_limit())
    }

    /// Only the parental PIN changes what a profile may see, or adds one.
    fn needs_pin(&self) -> bool {
        let guarded = self.profiles.first().and_then(|p| p.parental_pin) == Some(true);
        let kids = self.editing.as_ref().map(|profile| profile.is_kids);
        guarded && (kids != Some(self.is_kids) || self.new_limit().is_some())
    }

    fn is_ready(&self, cx: &App) -> bool {
        let named = !self.name.read(cx).text().trim().is_empty();
        let proven = !self.needs_pin() || pin::is_complete(&self.parental_pin, cx);
        !self.pending && named && proven
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_owned();
        if !self.is_ready(cx) {
            return;
        }
        self.error = None;
        if let Err(error) = self.avatar.read(cx).check(cx) {
            self.error = Some(error.to_string().into());
            cx.notify();
            return;
        }
        let (avatar_color, avatar_url) = self.avatar.read(cx).values(cx);
        let values = ProfileValues {
            name,
            is_kids: self.is_kids,
            rating_limit: self.new_limit(),
            current_pin: self
                .needs_pin()
                .then(|| self.parental_pin.read(cx).text().to_owned()),
            avatar_color,
            avatar_url,
            addons: new_profile_fields(self.addons.as_ref(), &self.profiles),
        };
        self.pending = true;
        cx.notify();
        let (api, household) = (self.api.clone(), self.household.clone());
        let editing = self.editing.as_ref().map(|profile| profile.id.clone());
        // Hold both, so leaving the page does not hide the change from the app.
        let (this, page) = (cx.entity(), self.page.upgrade());
        cx.spawn(async move |_, cx| {
            let result = async {
                let Some(id) = editing else {
                    let id = api.create_profile(&household, &values).await?;
                    return anyhow::Ok(SettingsEvent::Open(id));
                };
                // Unlike when adding one, a missing value means "no change" here.
                let mut body = json!({
                    "name": values.name,
                    "isKids": values.is_kids,
                    "avatarColor": values.avatar_color,
                    "avatarUrl": values.avatar_url,
                });
                if let Some(limit) = values.rating_limit {
                    body["ratingLimit"] = json!(limit);
                }
                if let Some(pin) = values.current_pin {
                    Proof::Pin(pin).add_to(&mut body);
                }
                api.update_profile(&id, body).await?;
                Ok(SettingsEvent::Profiles(Arc::new(api.accounts().await?)))
            };
            let result = result.await;
            this.update(cx, |this, cx| {
                this.pending = false;
                match &result {
                    Ok(SettingsEvent::Profiles(accounts)) => this.set_profiles(accounts, cx),
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                    _ => {}
                }
                cx.notify();
            });
            if let (Some(page), Ok(event)) = (page, result) {
                page.update(cx, |page, cx| match event {
                    SettingsEvent::Profiles(accounts) => page.profiles_changed(accounts, cx),
                    event => cx.emit(event),
                });
            }
        })
        .detach();
    }

    fn tile(&self, index: usize, profile: &Profile, cx: &mut Context<Self>) -> Stateful<Div> {
        let editing = self.editing.as_ref();
        let chosen = editing.is_some_and(|editing| editing.id == profile.id);
        let kind = match addon_source::source(profile, &self.profiles) {
            _ if profile.is_kids => "Kids profile".into(),
            Some(source) => format!("Uses {}'s add-ons", source.name),
            None => "Personal profile".into(),
        };
        let wanted = profile.clone();
        tile(div().id(("profile", index)))
            .bg(theme::zinc_900())
            .map(|tile| {
                if chosen {
                    return tile.border_color(alpha(theme::amber_400(), 0.6));
                }
                tile.border_color(theme::zinc_800())
                    .hover(|tile| tile.border_color(theme::zinc_700()))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.edit(Some(wanted.clone()), cx)))
            .child(avatar(profile, 44., 16.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(theme::SEMIBOLD)
                            .child(profile.name.clone()),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme::zinc_400())
                            .child(kind),
                    ),
            )
            .child(icon("pencil", px(14.)).text_color(theme::zinc_500()))
    }

    /// The profile as it is going to look.
    fn preview(&self, cx: &App) -> Profile {
        let name = self.name.read(cx).text().trim();
        let (avatar_color, avatar_url) = self.avatar.read(cx).values(cx);
        let id = self.editing.as_ref().map(|profile| profile.id.clone());
        Profile {
            id: id.unwrap_or_else(|| "new".into()),
            name: if name.is_empty() { "New profile" } else { name }.into(),
            avatar_color,
            avatar_url: avatar_url.filter(|url| is_web_address(url)),
            ..Default::default()
        }
    }

    /// An existing profile's add-ons change right away, a new one's when it is created.
    fn addons(&self, cx: &mut Context<Self>) -> Div {
        let (this, page) = (cx.weak_entity(), self.page.clone());
        let subject = Subject {
            api: self.api.clone(),
            target: self.editing.clone(),
            choice: self.addons.clone(),
            profiles: self.profiles.clone(),
        };
        subject.row(move |outcome, cx| match outcome {
            Outcome::Chosen(choice) => {
                let _ = this.update(cx, |this, cx| {
                    this.addons = choice;
                    cx.notify();
                });
            }
            Outcome::Changed(accounts) => {
                let _ = this.update(cx, |this, cx| {
                    this.set_profiles(&accounts, cx);
                    cx.notify();
                });
                let _ = page.update(cx, |page, cx| page.profiles_changed(accounts, cx));
            }
        })
    }

    fn form(&self, cx: &mut Context<Self>) -> Div {
        let ready = self.is_ready(cx);
        let kids = div()
            .id("kids")
            .py(px(4.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_kids = !this.is_kids;
                this.limit = ratings::limit_for_kids(this.is_kids);
                cx.notify();
            }))
            .child(labeled("Kids profile", pin::KIDS_DESCRIPTION, 2.))
            .child(theme::switch(self.is_kids));
        let limit = div()
            .py(px(4.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .child(labeled(
                "Age limit",
                ratings::limit_description(self.can_limit()),
                2.,
            ))
            .children(self.can_limit().then(|| {
                let this = cx.weak_entity();
                ratings::limit_select(self.limit, self.is_kids, move |limit, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.limit = limit;
                        cx.notify();
                    });
                })
            }));
        let options = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(kids)
            .child(limit)
            .when(self.needs_pin(), |options| {
                options.child(div().w(px(260.)).child(self.parental_pin.clone()))
            })
            .child(self.addons(cx));
        let label = match (&self.editing, self.pending) {
            (_, true) => "Saving…",
            (Some(_), _) => "Save changes",
            _ => "Create profile",
        };
        let save = theme::button("save", label)
            .when(!ready, |button| button.opacity(0.5).cursor_default())
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        div()
            .p(px(20.))
            .flex()
            .items_start()
            .gap(px(24.))
            .child(avatar(&self.preview(cx), 80., 30.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .child(self.name.clone())
                    .child(options)
                    .child(self.avatar.clone())
                    .children(self.error.as_ref().map(problem))
                    .child(div().flex().child(save)),
            )
    }
}

fn tile(tile: Stateful<Div>) -> Stateful<Div> {
    tile.w(px(268.))
        .p(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(12.))
        .border_1()
        .cursor_pointer()
}

impl Render for ProfileSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let profiles = self.profiles.iter().enumerate();
        let tiles: Vec<_> = profiles.map(|(index, p)| self.tile(index, p, cx)).collect();
        let add = tile(add_button("new-profile", 44.))
            .on_click(cx.listener(|this, _, _, cx| this.edit(None, cx)));
        let tiles = div()
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .children(tiles)
            .child(add);
        let title = if self.editing.is_some() {
            "Edit profile"
        } else {
            "Add profile"
        };
        let pins = self.pins.clone();
        let pins = pins.map(|pins| section("PINs", "", div(), pins).max_w(px(704.)));
        let parts = [
            section(
                "Profiles",
                "Create a new space or choose one to customize.",
                div(),
                tiles,
            ),
            section(
                title,
                "Profile appearance and add-on behavior sync across devices.",
                div(),
                card().child(self.form(cx)),
            )
            .max_w(px(704.)),
        ];
        sections(parts.into_iter().chain(pins))
    }
}
