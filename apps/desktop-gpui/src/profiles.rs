//! Profiles: the header's menu, the dialog that adds one, and avatars, as in
//! `apps/web/src/components/profile-switcher.tsx`.

use crate::{
    addon_source::{Action, Choice, Outcome, Subject, new_profile_fields},
    api::{Accounts, Api, Profile, ProfileValues},
    focus::{self, Press as _},
    images::artwork,
    input::{Kind, Submitted, TextField},
    menu::Dismiss,
    pin, preferences, ratings,
    scrollbar::scrollbar,
    settings::labeled,
    store,
    theme::{self, alpha, icon},
    zoom::{px, units},
};
use anyhow::{Result, bail};
use gpui::{
    App, Background, BoxShadow, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, MouseButton, Render, Rgba, ScrollHandle, SharedString, Stateful, Window, div,
    linear_color_stop, linear_gradient, point, prelude::*, rgb,
};
use std::sync::Arc;

const LAST_PROFILE: &str = "profile.json";
/// Profiles the menu lists before "Show more".
const LISTED: usize = 4;
/// The height of a profile in the menu, with the space below it.
const ROW: f32 = 62.;
const COLORS: [&str; 8] = [
    "#FFC107", "#FF8F00", "#E53935", "#8E24AA", "#3949AB", "#039BE5", "#00897B", "#43A047",
];

/// The profile that was open last, unless it should not be remembered.
pub fn last() -> Option<String> {
    let wanted = preferences::get().remember_last_profile;
    wanted.then(|| store::read(LAST_PROFILE))?
}

pub fn remember(id: &str) {
    if let Err(error) = store::write(LAST_PROFILE, &id) {
        eprintln!("could not remember the profile: {error:#}");
    }
}

/// The wanted profile if it still exists, or else the first one.
pub fn choose<'a>(profiles: &'a [Profile], wanted: Option<&str>) -> Option<&'a Profile> {
    let wanted = profiles.iter().find(|p| Some(p.id.as_str()) == wanted);
    wanted.or(profiles.first())
}

/// A profile's picture, or its first letter on its color.
pub fn avatar(profile: &Profile, size: f32, text: f32) -> Div {
    let color = profile.avatar_color.as_deref().and_then(parse_color);
    let circle = div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded_full()
        .border_1()
        .border_color(alpha(theme::white(), 0.1))
        .text_size(px(text))
        .font_weight(theme::BOLD)
        .text_color(theme::white());
    if let Some(url) = &profile.avatar_url {
        let picture = artwork(url.clone(), (size, size));
        return circle
            .bg(theme::zinc_900())
            .child(picture.size_full().rounded_full());
    }
    circle
        .bg(color.map_or_else(|| gradient(&profile.id), Into::into))
        .child(initial(&profile.name))
}

pub fn initial(name: &str) -> String {
    let first = name.trim().chars().next();
    first.map_or("?".into(), |letter| letter.to_uppercase().to_string())
}

/// The color of a profile that has none of its own.
fn gradient(id: &str) -> Background {
    const GRADIENTS: [(u32, u32); 5] = [
        (0xf59e0b, 0xc2410c),
        (0x8b5cf6, 0x4f46e5),
        (0x06b6d4, 0x0369a1),
        (0xec4899, 0x9d174d),
        (0x22c55e, 0x047857),
    ];
    let (from, to) = GRADIENTS[gradient_index(id)];
    linear_gradient(
        135.,
        linear_color_stop(rgb(from), 0.),
        linear_color_stop(rgb(to), 1.),
    )
}

fn gradient_index(id: &str) -> usize {
    id.chars().map(|letter| letter as usize).sum::<usize>() % 5
}

/// Reads a color like `#FFC107`, the only form the server takes.
fn parse_color(text: &str) -> Option<Rgba> {
    let digits = text.strip_prefix('#')?;
    let valid = digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    valid.then(|| u32::from_str_radix(digits, 16).ok().map(rgb))?
}

/// The button in the header that opens the menu.
pub fn trigger(profile: &Profile, open: bool) -> Stateful<Div> {
    let chevron = if open { "chevron-up" } else { "chevron-down" };
    div()
        .id("profile")
        .h(px(40.))
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(3.))
        .pr(px(10.))
        .rounded_full()
        .border_1()
        .border_color(theme::zinc_800())
        .bg(theme::zinc_950())
        .cursor_pointer()
        .hover(|button| button.border_color(theme::zinc_700()).bg(theme::zinc_900()))
        .child(avatar(profile, 32., 14.))
        .child(
            div()
                .max_w(px(112.))
                .truncate()
                .text_size(px(14.))
                .font_weight(theme::MEDIUM)
                .text_color(theme::zinc_100())
                .child(profile.name.clone()),
        )
        .child(icon(chevron, px(16.)).text_color(theme::zinc_400()))
}

pub enum MenuEvent {
    Select(String),
    Create,
    AddOns,
    Settings,
    Updates,
    SignOut,
    Close,
}

/// The menu below the header's button.
pub struct ProfileMenu {
    accounts: Arc<Accounts>,
    active: Arc<Profile>,
    show_all: bool,
    /// The profile that is being opened.
    opening: Option<String>,
    error: Option<SharedString>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Of the menu itself, around the list.
    menu_scroll: ScrollHandle,
}

impl EventEmitter<MenuEvent> for ProfileMenu {}

impl ProfileMenu {
    pub fn new(accounts: Arc<Accounts>, active: Arc<Profile>, cx: &mut Context<Self>) -> Self {
        Self {
            accounts,
            active,
            show_all: false,
            opening: None,
            error: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            menu_scroll: ScrollHandle::new(),
        }
    }

    /// The profile could not be opened.
    pub fn failed(&mut self, error: SharedString, cx: &mut Context<Self>) {
        self.opening = None;
        self.error = Some(error);
        cx.notify();
    }

    fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == self.active.id {
            cx.emit(MenuEvent::Close);
            return;
        }
        self.opening = Some(id.to_owned());
        self.error = None;
        cx.emit(MenuEvent::Select(id.to_owned()));
        cx.notify();
    }

    fn row(&self, profile: &Profile, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = profile.id == self.active.id;
        let id = profile.id.clone();
        let kind = div()
            .mt(px(2.))
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(theme::zinc_400());
        let kind = if profile.is_kids {
            kind.child(icon("baby", px(12.)).text_color(theme::zinc_400()))
                .child("Kids profile")
        } else {
            kind.child("Personal profile")
        };
        let kind = kind.when(profile.lock.is_some(), |kind| {
            kind.child(icon("key-round", px(11.)).text_color(theme::zinc_400()))
        });
        let mark = div()
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full();
        let mark = if self.opening.as_deref() == Some(&profile.id) {
            mark.child(theme::spinner(16., theme::amber_400()))
        } else if selected {
            mark.bg(theme::amber_400())
                .child(icon("check", px(14.)).text_color(theme::zinc_950()))
        } else {
            mark
        };
        div()
            .id(SharedString::from(id.clone()))
            .flex_none()
            .h(px(ROW - 4.))
            .mb(px(4.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(16.))
            .border_1()
            .cursor_pointer()
            .map(|row| {
                if selected {
                    return row
                        .border_color(alpha(theme::amber_400(), 0.25))
                        .bg(alpha(theme::amber_400(), 0.1));
                }
                row.border_color(gpui::transparent_black())
                    .hover(|row| row.border_color(theme::zinc_800()).bg(theme::zinc_900()))
            })
            .on_press(cx.listener(move |this, _, _, cx| this.choose(&id, cx)))
            .child(avatar(profile, 40., 14.))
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
                            .text_color(theme::zinc_100())
                            .child(profile.name.clone()),
                    )
                    .child(kind),
            )
            .child(mark)
    }
}

impl Focusable for ProfileMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ProfileMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        focus::scrolls_down(&self.menu_scroll, cx);
        let profiles = &self.accounts.profiles;
        let others = profiles.iter().filter(|p| p.id != self.active.id);
        let short: Vec<_> = std::iter::once(&*self.active)
            .chain(others)
            .take(LISTED)
            .collect();
        let hidden = profiles.len().saturating_sub(short.len());
        let listed = if self.show_all {
            profiles.iter().collect()
        } else {
            short
        };
        // Leaves room for the rest of the menu in a short window.
        let room = units(window.viewport_size().height) - 420.;
        let height = (listed.len() as f32 * ROW).min(room.clamp(ROW, 320.));
        let rows: Vec<_> = listed.iter().map(|p| self.row(p, cx)).collect();
        let rows = div()
            .id("profiles")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows);
        let rows = scrollbar("profiles-scrollbar", &self.scroll, rows, window, cx).h(px(height));

        let title = div()
            .p(px(8.))
            .px(px(12.))
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(theme::SEMIBOLD)
                    .text_color(theme::zinc_100())
                    .child("Switch profile"),
            )
            .child(
                div()
                    .mt(px(2.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(theme::zinc_400())
                    .child("Choose whose space to open."),
            );
        let more = (hidden > 0).then(|| {
            let label = match (self.show_all, hidden) {
                (true, _) => "Show fewer profiles".to_owned(),
                (_, 1) => "Show 1 more profile".to_owned(),
                (_, hidden) => format!("Show {hidden} more profiles"),
            };
            div()
                .id("more-profiles")
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(theme::SEMIBOLD)
                .text_color(theme::zinc_400())
                .hover(|button| button.bg(theme::zinc_900()).text_color(theme::zinc_200()))
                .on_press(cx.listener(|this, _, _, cx| {
                    this.show_all = !this.show_all;
                    cx.notify();
                }))
                .child(label)
        });
        let add = add_button("add-profile", 40.)
            .mt(px(8.))
            .rounded(px(16.))
            .p(px(9.))
            .on_press(cx.listener(|_, _, _, cx| cx.emit(MenuEvent::Create)));
        let action = |id: &'static str, label: &'static str, event: fn() -> MenuEvent| {
            div()
                .id(id)
                .group("action")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(16.))
                .cursor_pointer()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(theme::zinc_400())
                .hover(|row| row.bg(theme::zinc_900()).text_color(theme::white()))
                .child(
                    icon(id, px(17.))
                        .text_color(theme::zinc_400())
                        .group_hover("action", |icon| icon.text_color(theme::white())),
                )
                .child(label)
                .on_press(cx.listener(move |_, _, _, cx| cx.emit(event())))
        };
        div()
            .id("profile-menu")
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(MenuEvent::Close)))
            .occlude()
            // Zoomed in, it can be taller than the window.
            .max_h_full()
            .overflow_y_scroll()
            .track_scroll(&self.menu_scroll)
            .w(px(288.))
            .p(px(8.))
            .rounded(px(24.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_950())
            .shadow_2xl()
            .child(title)
            .child(rows)
            .children(self.error.clone().map(|error| {
                div()
                    .px(px(12.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::red_300())
                    .child(error)
            }))
            .children(more)
            .child(add)
            .child(
                div()
                    .mt(px(8.))
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(theme::zinc_800())
                    .child(
                        div()
                            .truncate()
                            .px(px(12.))
                            .py(px(4.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme::zinc_500())
                            .child(self.accounts.email.clone()),
                    )
                    .child(action("puzzle", "Add-ons", || MenuEvent::AddOns))
                    .child(action("settings", "Settings", || MenuEvent::Settings))
                    .child(action("download", "Updates", || MenuEvent::Updates))
                    .child(action("log-out", "Log out", || MenuEvent::SignOut)),
            )
    }
}

/// "Add profile", with a dashed border.
pub fn add_button(id: &'static str, circle: f32) -> Stateful<Div> {
    div()
        .id(id)
        .group(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .border_1()
        .border_dashed()
        .border_color(theme::zinc_800())
        .cursor_pointer()
        .text_color(theme::zinc_400())
        .hover(|button| {
            button
                .border_color(alpha(theme::amber_400(), 0.4))
                .bg(alpha(theme::amber_400(), 0.05))
                .text_color(theme::zinc_100())
        })
        .child(
            div()
                .size(px(circle))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme::zinc_900())
                .child(
                    icon("plus", px(18.))
                        .text_color(theme::zinc_400())
                        .group_hover(id, |icon| icon.text_color(theme::zinc_100())),
                ),
        )
        .child(
            div()
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(theme::SEMIBOLD)
                        .child("Add profile"),
                )
                .child(
                    div()
                        .mt(px(2.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(theme::zinc_500())
                        .child("Create another space"),
                ),
        )
}

/// Picks a color or the address of a picture.
pub struct AvatarPicker {
    picture: bool,
    /// `None` is the gradient a profile gets by itself.
    color: Option<String>,
    /// The field for a color of one's own is open.
    custom: bool,
    /// The profile whose own gradient can be chosen.
    gradient: Option<String>,
    code: Entity<TextField>,
    url: Entity<TextField>,
}

impl AvatarPicker {
    /// Starts with a profile's avatar, or with a color for a new one.
    pub fn new(profile: Option<&Profile>, cx: &mut Context<Self>) -> Self {
        let code = cx.new(|cx| TextField::new("", "#808080", Kind::Text, cx).compact());
        let url = cx.new(|cx| {
            TextField::new("", "https://example.com/avatar.png", Kind::Text, cx).compact()
        });
        cx.observe(&code, |this, code, cx| {
            let code = code.read(cx).text();
            if parse_color(code).is_some() {
                this.color = Some(code.to_uppercase());
            }
            cx.notify();
        })
        .detach();
        let picture = profile.and_then(|profile| profile.avatar_url.clone());
        if let Some(picture) = &picture {
            url.update(cx, |url, cx| url.set_text(picture, cx));
        }
        cx.observe(&url, |_, _, cx| cx.notify()).detach();
        Self {
            picture: picture.is_some(),
            color: match profile {
                Some(profile) => profile.avatar_color.clone(),
                None => Some(COLORS[0].into()),
            },
            custom: false,
            gradient: profile.map(|profile| profile.id.clone()),
            code,
            url,
        }
    }

    /// The color and the picture's address. Only one of them is set.
    pub fn values(&self, cx: &App) -> (Option<String>, Option<String>) {
        if !self.picture {
            return (self.color.clone(), None);
        }
        let url = self.url.read(cx).text().trim();
        (None, (!url.is_empty()).then(|| url.to_owned()))
    }

    pub fn check(&self, cx: &App) -> Result<()> {
        if self.values(cx).1.is_some_and(|url| !is_web_address(&url)) {
            bail!("Avatar URL must begin with http:// or https://");
        }
        Ok(())
    }

    fn swatch(&self, id: &'static str, chosen: bool) -> Stateful<Div> {
        div()
            .id(id)
            .size(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .when(chosen, |swatch| {
                let ring = |color: Rgba, width| BoxShadow {
                    color: color.into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(width),
                    inset: false,
                };
                swatch.shadow(vec![ring(theme::white(), 4.), ring(theme::zinc_950(), 2.)])
            })
    }

    fn colors(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.color.as_deref();
        let own = chosen.filter(|color| !COLORS.iter().any(|c| c.eq_ignore_ascii_case(color)));
        let default = self.gradient.as_ref().map(|id| {
            self.swatch("default-color", chosen.is_none())
                .bg(gradient(id))
                .on_press(cx.listener(|this, _, _, cx| {
                    this.color = None;
                    this.custom = false;
                    cx.notify();
                }))
        });
        let colors = COLORS.map(|color| {
            self.swatch(color, chosen.is_some_and(|c| c.eq_ignore_ascii_case(color)))
                .bg(parse_color(color).expect("a valid color"))
                .on_press(cx.listener(move |this, _, _, cx| {
                    this.color = Some(color.into());
                    this.custom = false;
                    cx.notify();
                }))
        });
        let palette = self
            .swatch("custom-color", own.is_some())
            .map(|swatch| match own.and_then(parse_color) {
                Some(color) => swatch.bg(color),
                None => swatch
                    .border_1()
                    .border_color(theme::zinc_700())
                    .hover(|swatch| swatch.border_color(alpha(theme::amber_400(), 0.7))),
            })
            .on_press(cx.listener(|this, _, window, cx| {
                this.custom = true;
                let color = this.color.clone().unwrap_or_default();
                this.code.update(cx, |code, cx| code.set_text(color, cx));
                window.focus(&this.code.focus_handle(cx), cx);
                cx.notify();
            }))
            .child(icon("palette", px(14.)).text_color(theme::white()));
        let code = chosen.map(|color| {
            let suffix = if own.is_some() { " · Custom" } else { "" };
            div()
                .text_size(px(12.))
                .text_color(theme::zinc_400())
                .child(format!("{color}{suffix}"))
        });
        div()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .children(default)
                    .children(colors)
                    .child(palette)
                    .children(code),
            )
            .when(self.custom, |colors| {
                colors.child(div().mt(px(12.)).w(px(144.)).child(self.code.clone()))
            })
    }
}

impl Render for AvatarPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, picture: bool| {
            let chosen = self.picture == picture;
            div()
                .id(id)
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(14.))
                .line_height(px(20.))
                .map(|tab| {
                    if chosen {
                        tab.bg(theme::zinc_700()).text_color(theme::white())
                    } else {
                        tab.text_color(theme::zinc_400())
                    }
                })
                .on_press(cx.listener(move |this, _, _, cx| {
                    this.picture = picture;
                    cx.notify();
                }))
                .child(label)
        };
        let tabs = div().mb(px(16.)).flex().child(
            div()
                .flex()
                .p(px(4.))
                .rounded(px(12.))
                .border_1()
                .border_color(theme::zinc_800())
                .bg(theme::zinc_900())
                .child(tab("avatar-color", "Profile color", false))
                .child(tab("avatar-picture", "Custom image", true)),
        );
        div()
            .child(
                div()
                    .mb(px(8.))
                    .text_size(px(14.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_300())
                    .child("Avatar"),
            )
            .child(tabs)
            .child(if self.picture {
                self.url.clone().into_any_element()
            } else {
                self.colors(cx).into_any_element()
            })
    }
}

pub fn is_web_address(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    url.starts_with("http://") || url.starts_with("https://")
}

pub enum CreateEvent {
    Create(ProfileValues),
    Close,
}

/// The dialog that adds a profile.
pub struct CreateProfile {
    api: Api,
    /// The household's, whose add-ons can be used.
    profiles: Vec<Profile>,
    name: Entity<TextField>,
    is_kids: bool,
    limit: Option<u8>,
    /// Whether the server can limit what profiles see.
    can_limit: bool,
    /// Whether the household has a parental PIN.
    guarded: bool,
    parental_pin: Entity<TextField>,
    addons: Option<Choice>,
    avatar: Entity<AvatarPicker>,
    pending: bool,
    error: Option<SharedString>,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<CreateEvent> for CreateProfile {}

impl CreateProfile {
    pub fn new(api: Api, profiles: Vec<Profile>, open: &Profile, cx: &mut Context<Self>) -> Self {
        let name = cx
            .new(|cx| TextField::new("Profile name", "Who’s watching?", Kind::Text, cx).compact());
        cx.subscribe(&name, |this, _, _: &Submitted, cx| this.submit(cx))
            .detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let avatar = cx.new(|cx| AvatarPicker::new(None, cx));
        cx.observe(&avatar, |_, _, cx| cx.notify()).detach();
        Self {
            api,
            profiles,
            name,
            is_kids: false,
            limit: None,
            can_limit: open.rating_limit.is_some(),
            guarded: open.parental_pin == Some(true),
            parental_pin: pin::field("Parental PIN", cx),
            addons: Some(Choice {
                action: Action::Merge,
                source: open.id.clone(),
            }),
            avatar,
            pending: false,
            error: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn failed(&mut self, error: SharedString, cx: &mut Context<Self>) {
        self.pending = false;
        self.error = Some(error);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if !self.pending {
            cx.emit(CreateEvent::Close);
        }
    }

    fn is_ready(&self, cx: &App) -> bool {
        let named = !self.name.read(cx).text().trim().is_empty();
        let proven = !self.guarded || pin::is_complete(&self.parental_pin, cx);
        !self.pending && named && proven
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_owned();
        if !self.is_ready(cx) {
            return;
        }
        if let Err(error) = self.avatar.read(cx).check(cx) {
            self.failed(error.to_string().into(), cx);
            return;
        }
        let (avatar_color, avatar_url) = self.avatar.read(cx).values(cx);
        self.pending = true;
        self.error = None;
        cx.emit(CreateEvent::Create(ProfileValues {
            name,
            is_kids: self.is_kids,
            rating_limit: ratings::changed_limit(self.is_kids, self.limit, None)
                .filter(|_| self.can_limit),
            current_pin: self
                .guarded
                .then(|| self.parental_pin.read(cx).text().to_owned()),
            avatar_color,
            avatar_url,
            addons: new_profile_fields(self.addons.as_ref(), &self.profiles),
        }));
        cx.notify();
    }

    fn options(&self, cx: &mut Context<Self>) -> Div {
        let option = |id: &'static str| {
            div()
                .id(id)
                .p(px(16.))
                .rounded(px(12.))
                .border_1()
                .border_color(theme::zinc_800())
                .bg(alpha(theme::zinc_900(), 0.6))
        };
        let kids = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_200())
                    .child("Kids profile"),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(theme::zinc_400())
                    .child(pin::KIDS_DESCRIPTION),
            );
        let this = cx.weak_entity();
        let addons = Subject {
            api: self.api.clone(),
            target: None,
            choice: self.addons.clone(),
            profiles: self.profiles.clone(),
        };
        let addons = addons.row(move |outcome, cx| {
            if let Outcome::Chosen(choice) = outcome {
                let _ = this.update(cx, |this, cx| {
                    this.addons = choice;
                    cx.notify();
                });
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                option("kids")
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .cursor_pointer()
                    .on_press(cx.listener(|this, _, _, cx| {
                        this.is_kids = !this.is_kids;
                        this.limit = ratings::limit_for_kids(this.is_kids);
                        cx.notify();
                    }))
                    .child(kids)
                    .child(theme::switch(self.is_kids)),
            )
            .child(
                option("limit")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(labeled(
                        "Age limit",
                        ratings::limit_description(self.can_limit),
                        4.,
                    ))
                    .children(self.can_limit.then(|| {
                        let this = cx.weak_entity();
                        ratings::limit_select(self.limit, self.is_kids, move |limit, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.limit = limit;
                                cx.notify();
                            });
                        })
                    })),
            )
            .when(self.guarded, |options| {
                options.child(self.parental_pin.clone())
            })
            .child(option("add-ons").child(addons))
    }

    /// The new profile as it is going to look.
    fn preview(&self, cx: &App) -> Profile {
        let name = self.name.read(cx).text().trim();
        let (avatar_color, avatar_url) = self.avatar.read(cx).values(cx);
        let or = |name: &str, other: &str| if name.is_empty() { other } else { name }.to_owned();
        Profile {
            id: or(name, "new-profile"),
            name: or(name, "New profile"),
            avatar_color,
            avatar_url: avatar_url.filter(|url| is_web_address(url)),
            ..Default::default()
        }
    }
}

impl Focusable for CreateProfile {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name.focus_handle(cx)
    }
}

impl Render for CreateProfile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        let ready = self.is_ready(cx);
        let heading = div()
            .flex()
            .items_start()
            .gap(px(16.))
            .child(avatar(&self.preview(cx), 56., 18.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(28.))
                            .font_weight(theme::SEMIBOLD)
                            .child("Add a profile"),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(theme::zinc_400())
                            .child(
                                "Give someone their own library, watch history, and preferences.",
                            ),
                    ),
            )
            .child(
                div()
                    .id("close")
                    .size(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|button| button.bg(theme::zinc_900()))
                    .on_press(cx.listener(|this, _, _, cx| this.close(cx)))
                    .child(icon("x", px(18.)).text_color(theme::zinc_400())),
            );
        let label = if self.pending {
            "Creating…"
        } else {
            "Create profile"
        };
        let buttons = div()
            .pt(px(20.))
            .flex()
            .justify_end()
            .gap(px(12.))
            .border_t_1()
            .border_color(theme::zinc_800())
            .child(
                theme::ghost_button("cancel", "Cancel")
                    .on_press(cx.listener(|this, _, _, cx| this.close(cx))),
            )
            .child(
                theme::button(
                    "create",
                    icon("plus", px(16.)).text_color(theme::zinc_950()),
                )
                .child(label)
                .when(!ready, |button| button.opacity(0.5).cursor_default())
                .on_press(cx.listener(|this, _, _, cx| this.submit(cx))),
            );
        let dialog = div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(512.))
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .rounded(px(16.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_950())
            .shadow_2xl()
            .child(heading)
            .child(self.name.clone())
            .child(self.options(cx))
            .child(self.avatar.clone())
            .children(self.error.clone().map(|error| {
                div()
                    .text_size(px(14.))
                    .text_color(theme::red_300())
                    .child(error)
            }))
            .child(buttons);
        // Scrolls when the window is shorter than the dialog.
        let page = div()
            .id("create-profile")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .min_h_full()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.close(cx)),
                    )
                    .child(dialog),
            );
        scrollbar("create-profile-scrollbar", &self.scroll, page, window, cx)
            .size_full()
            .bg(alpha(theme::black(), 0.75))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str) -> Profile {
        Profile {
            id: id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_profile_that_is_gone_falls_back_to_the_first() {
        let profiles = [profile("a"), profile("b")];
        let choose = |wanted| choose(&profiles, wanted).map(|p| p.id.as_str());
        assert_eq!(choose(Some("b")), Some("b"));
        assert_eq!(choose(Some("gone")), Some("a"));
        assert_eq!(choose(None), Some("a"));
        assert!(super::choose(&[], Some("a")).is_none());
    }

    #[test]
    fn avatars_match_the_web_app() {
        assert_eq!(initial("  élan"), "É");
        assert_eq!(initial(" "), "?");
        // 97 + 98 + 99 is 294.
        assert_eq!(gradient_index("abc"), 4);
        assert_eq!(parse_color("#FFC107"), Some(rgb(0xffc107)));
        for bad in ["FFC107", "#FFC10", "#GGGGGG", "#+FC107", "#€€"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }
}
