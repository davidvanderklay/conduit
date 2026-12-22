//! Changes and adds profiles.

use super::{SettingsEvent, SettingsPage, labeled, problem, sections};
use crate::{
    api::{Accounts, Api, Profile, ProfileValues},
    input::{Kind, Submitted, TextField},
    page::{card, section},
    profiles::{AvatarPicker, add_button, avatar, is_web_address},
    theme::{self, alpha, icon},
};
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, SharedString, Stateful, WeakEntity, Window,
    div, prelude::*, px,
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
    uses_primary_addons: bool,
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
            uses_primary_addons: false,
            avatar: cx.new(|cx| AvatarPicker::new(None, cx)),
            pending: false,
            error: None,
        };
        settings.set_profiles(&accounts);
        settings.edit(Some(profile.clone()), cx);
        settings
    }

    fn set_profiles(&mut self, accounts: &Accounts) {
        let profiles = accounts.profiles.iter();
        let profiles = profiles.filter(|profile| profile.household == self.household);
        self.profiles = profiles.cloned().collect();
    }

    fn edit(&mut self, profile: Option<Profile>, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let name = profile.as_ref().map(|p| p.name.clone());
        self.name
            .update(cx, |field, cx| field.set_text(name.unwrap_or_default(), cx));
        self.is_kids = profile.as_ref().is_some_and(|p| p.is_kids);
        self.uses_primary_addons = profile.as_ref().is_some_and(|p| p.uses_primary_addons);
        self.avatar = cx.new(|cx| AvatarPicker::new(profile.as_ref(), cx));
        cx.observe(&self.avatar, |_, _, cx| cx.notify()).detach();
        self.editing = profile;
        self.error = None;
        cx.notify();
    }

    /// The first profile is the one whose add-ons the others can use.
    fn can_use_primary(&self) -> bool {
        let editing = self.editing.as_ref().map(|profile| &profile.id);
        editing.is_none() || editing != self.profiles.first().map(|profile| &profile.id)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_owned();
        if self.pending || name.is_empty() {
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
            uses_primary_addons: self.can_use_primary() && self.uses_primary_addons,
            avatar_color,
            avatar_url,
            copy_addons_from_profile_id: None,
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
                let body = json!({
                    "name": values.name,
                    "isKids": values.is_kids,
                    "usesPrimaryAddons": values.uses_primary_addons,
                    "avatarColor": values.avatar_color,
                    "avatarUrl": values.avatar_url,
                });
                api.update_profile(&id, body).await?;
                Ok(SettingsEvent::Profiles(Arc::new(api.accounts().await?)))
            };
            let result = result.await;
            this.update(cx, |this, cx| {
                this.pending = false;
                match &result {
                    Ok(SettingsEvent::Profiles(accounts)) => this.set_profiles(accounts),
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
        let kind = match profile {
            Profile { is_kids: true, .. } => "Kids profile",
            Profile {
                uses_primary_addons: true,
                ..
            } => "Uses primary add-ons",
            _ => "Personal profile",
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

    fn form(&self, cx: &mut Context<Self>) -> Div {
        let ready = !self.pending && !self.name.read(cx).text().trim().is_empty();
        let option = |id: &'static str, description: String, on| {
            div()
                .id(id)
                .flex_1()
                .min_w_0()
                .py(px(4.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .cursor_pointer()
                .child(labeled(id, description, 2.))
                .child(theme::switch(on))
        };
        let primary = self.profiles.first();
        let primary = primary.map_or("the primary profile", |profile| &profile.name);
        let options = div()
            .flex()
            .gap(px(12.))
            .child(
                option(
                    "Kids profile",
                    "Use a child-friendly viewing profile.".into(),
                    self.is_kids,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.is_kids = !this.is_kids;
                    cx.notify();
                })),
            )
            .when(self.can_use_primary(), |options| {
                let description = format!("Share {primary}'s live add-on setup.");
                options.child(
                    option("Use primary add-ons", description, self.uses_primary_addons).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.uses_primary_addons = !this.uses_primary_addons;
                            cx.notify();
                        }),
                    ),
                )
            });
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
        sections([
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
        ])
    }
}
