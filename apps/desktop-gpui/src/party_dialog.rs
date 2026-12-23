//! Starting, joining and leaving a party, as in
//! `apps/web/src/components/watch-party-dialog.tsx`.

use crate::{
    api::Api,
    focus::{self, Press as _},
    images::artwork,
    input::{Kind, Submitted, TextField},
    menu::Dismiss,
    party::{self, Connection, Joined, Media, Member, Party, Role, Status, Summary},
    scrollbar::scrollbar,
    theme::{self, alpha, icon},
    zoom::px,
};
use anyhow::Result;
use gpui::{
    App, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    MouseButton, Render, Rgba, ScrollHandle, SharedString, Stateful, Task, Window, div, prelude::*,
};
use std::{future::Future, time::Duration};

const WIDTH: f32 = 384.;

/// It was closed, or has done its work.
pub struct Closed;

pub struct PartyDialog {
    api: Api,
    profile: String,
    party: Entity<Party>,
    /// Beside the video instead of in the middle.
    sidebar: bool,
    /// Which kind of party to start.
    shared: bool,
    /// The ones this profile can join.
    parties: Vec<Summary>,
    invitation: Entity<TextField>,
    /// The running request.
    request: Option<Task<()>>,
    error: Option<SharedString>,
    copied: Option<Task<()>>,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<Closed> for PartyDialog {}

impl PartyDialog {
    pub fn new(
        api: Api,
        profile: String,
        party: Entity<Party>,
        sidebar: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let invitation =
            cx.new(|cx| TextField::new("", "Paste invite link", Kind::Text, cx).bare());
        cx.subscribe(&invitation, |this, _, _: &Submitted, cx| this.accept(cx))
            .detach();
        cx.observe(&invitation, |_, _, cx| cx.notify()).detach();
        cx.observe(&party, |_, _, cx| cx.notify()).detach();
        let dialog = Self {
            api,
            profile,
            party,
            sidebar,
            shared: false,
            parties: Vec::new(),
            invitation,
            request: None,
            error: None,
            copied: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        };
        dialog.load(cx);
        dialog
    }

    fn load(&self, cx: &mut Context<Self>) {
        let (api, profile) = (self.api.clone(), self.profile.clone());
        cx.spawn(async move |this, cx| {
            let parties = api.parties(&profile).await;
            let _ = this.update(cx, |this, cx| {
                match parties {
                    Ok(parties) => {
                        this.parties = parties;
                        this.parties.retain(Summary::is_active);
                    }
                    Err(error) => this.error = Some(describe(&error)),
                }
                // A host can only have one, so there is nothing to choose.
                let mut parties = this.parties.iter();
                if this.party.read(cx).status().is_none()
                    && let Some(hosted) = parties.find(|party| party.is_host)
                {
                    this.join(hosted.id.clone(), false, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs one request at a time and shows its error.
    fn run<T: 'static>(
        &mut self,
        request: impl Future<Output = Result<T>> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.request.is_some() {
            return;
        }
        self.error = None;
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                this.request = None;
                match result {
                    Ok(value) => done(this, value, cx),
                    Err(error) => this.error = Some(describe(&error)),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn entered(&mut self, joined: Joined, close: bool, cx: &mut Context<Self>) {
        self.party.update(cx, |party, cx| party.enter(joined, cx));
        if close {
            cx.emit(Closed);
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let (api, profile, shared) = (self.api.clone(), self.profile.clone(), self.shared);
        let media = self.party.read(cx).playing().cloned();
        self.run(
            async move { api.start_party(&profile, shared, media.as_ref()).await },
            |this, joined, cx| this.entered(joined, true, cx),
            cx,
        );
    }

    fn join(&mut self, id: String, close: bool, cx: &mut Context<Self>) {
        let (api, profile) = (self.api.clone(), self.profile.clone());
        self.run(
            async move { api.join_party(&id, &profile).await },
            move |this, joined, cx| this.entered(joined, close, cx),
            cx,
        );
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        let input = self.invitation.read(cx).text();
        if input.trim().is_empty() {
            return;
        }
        let token = party::invite_token(input, self.api.server());
        let (api, profile) = (self.api.clone(), self.profile.clone());
        self.run(
            async move { api.accept_party_invite(&token?, &profile).await },
            |this, joined, cx| this.entered(joined, true, cx),
            cx,
        );
    }

    fn invite(&mut self, id: String, cx: &mut Context<Self>) {
        let (api, profile) = (self.api.clone(), self.profile.clone());
        self.run(
            async move { api.invite_to_party(&id, &profile).await },
            |this, url, cx| this.party.update(cx, |party, cx| party.set_invite(url, cx)),
            cx,
        );
    }

    fn copy(&mut self, url: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        self.copied = Some(cx.spawn(async move |this, cx| {
            let shown = Duration::from_millis(1600);
            cx.background_executor().timer(shown).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn leave(&mut self, id: String, end: bool, cx: &mut Context<Self>) {
        let (api, profile, left) = (self.api.clone(), self.profile.clone(), id.clone());
        self.run(
            async move {
                if end {
                    api.end_party(&id, &profile).await
                } else {
                    api.leave_party(&id, &profile).await
                }
            },
            move |this, (), cx| {
                this.parties.retain(|party| party.id != left);
                this.party.update(cx, |party, cx| party.leave(cx));
            },
            cx,
        );
    }

    /// Dims a button while a request runs.
    fn waiting(&self, button: Stateful<Div>) -> Stateful<Div> {
        button.when(self.request.is_some(), |button| {
            button.opacity(0.5).cursor_default()
        })
    }

    fn current(&self, current: &Status) -> Div {
        let party = &current.party;
        let (color, status) = match current.connection {
            Connection::Connected => (theme::amber_400(), "Connected"),
            Connection::Connecting => (theme::zinc_500(), "Connecting…"),
            Connection::Lost => (theme::zinc_500(), "Reconnecting…"),
        };
        let poster = party.media.as_ref().and_then(|media| media.poster.clone());
        let picture = div()
            .relative()
            .w(px(44.))
            .h(px(64.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(theme::zinc_900())
            .child(icon("film", px(20.)).text_color(theme::zinc_400()))
            .children(poster.map(|url| {
                artwork(url, (44., 64.))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(6.))
            }));
        let title = div()
            .flex_1()
            .min_w_0()
            .child(
                line(title_of(party.media.as_ref()), 14., 20., theme::white())
                    .font_weight(theme::SEMIBOLD),
            )
            .child(
                div()
                    .mt(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(6.)).rounded_full().bg(color))
                    .child(line(status, 12., 16., theme::zinc_400())),
            );
        let guest_number = |index: usize| {
            let before = party.members[..=index].iter();
            before.filter(|member| member.role == Role::Guest).count()
        };
        let members = party.members.iter().enumerate();
        div()
            .child(
                div()
                    .pb(px(20.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .border_b_1()
                    .border_color(alpha(theme::white(), 0.1))
                    .child(picture)
                    .child(title),
            )
            .child(
                line(
                    format!("Watching · {}", party.member_count),
                    12.,
                    16.,
                    theme::zinc_300(),
                )
                .mt(px(20.))
                .mb(px(8.))
                .font_weight(theme::MEDIUM),
            )
            .children(members.map(|(index, member)| self.member(member, guest_number(index))))
    }

    fn member(&self, member: &Member, number: usize) -> Div {
        let (initial, label): (_, SharedString) = match member.role {
            _ if member.profile_id == self.profile => ("Y", "You".into()),
            Role::Host => ("H", "Host".into()),
            Role::Guest => ("G", format!("Guest {number}").into()),
        };
        let (fill, color) = if initial == "Y" {
            (alpha(theme::amber_400(), 0.15), theme::amber_300())
        } else {
            (theme::zinc_900(), theme::zinc_300())
        };
        let ready = member.role == Role::Guest && member.ready;
        let status = match member.role {
            Role::Host => "Host",
            Role::Guest if ready => "Ready",
            Role::Guest => "Following host",
        };
        div()
            .min_h(px(48.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .size(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(fill)
                    .child(line(initial, 12., 16., color).font_weight(theme::MEDIUM)),
            )
            .child(line(label, 14., 20., theme::white()).flex_1())
            .children(ready.then(|| icon("check", px(13.)).text_color(theme::amber_400())))
            .child(line(status, 12., 16., theme::zinc_400()))
    }

    fn party_buttons(&self, current: &Status, cx: &mut Context<Self>) -> Div {
        let party = &current.party;
        let host = party.is_host;
        let invite = (host && party.is_shared()).then(|| {
            let (glyph, label) = match (&self.copied, &current.invite) {
                (Some(_), _) => ("check", "Copied"),
                (None, Some(_)) => ("link", "Copy invite"),
                (None, None) => ("link", "Create invite"),
            };
            let (id, url) = (party.id.clone(), current.invite.clone());
            let glyph = icon(glyph, px(16.)).text_color(theme::zinc_950());
            self.waiting(theme::button("invite", glyph).child(label))
                .font_weight(theme::SEMIBOLD)
                .on_press(cx.listener(move |this, _, _, cx| match url.clone() {
                    Some(url) => this.copy(url, cx),
                    None => this.invite(id.clone(), cx),
                }))
        });
        let id = party.id.clone();
        let leave = div()
            .id("leave")
            .h(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|button| button.bg(alpha(theme::red_400(), 0.1)))
            .child(line(
                if host { "End party" } else { "Leave party" },
                14.,
                20.,
                theme::red_300(),
            ))
            .on_press(cx.listener(move |this, _, _, cx| this.leave(id.clone(), host, cx)));
        div()
            .flex_none()
            .mx(px(24.))
            .py(px(20.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .border_t_1()
            .border_color(alpha(theme::white(), 0.1))
            .children(invite)
            .child(self.waiting(leave))
    }

    fn choice(&self, shared: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, glyph, label, detail) = if shared {
            ("shared", "link", "Invite guests", "Share a one-use link")
        } else {
            let detail = "Profiles in your household";
            ("private", "house", "Household", detail)
        };
        let chosen = self.shared == shared;
        let (color, detail_color) = if chosen {
            (theme::zinc_950(), alpha(theme::amber_950(), 0.8))
        } else {
            (theme::zinc_300(), theme::zinc_400())
        };
        div()
            .id(id)
            .min_h(px(64.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .cursor_pointer()
            .map(|row| match chosen {
                true => row.bg(theme::amber_400()),
                false => row.hover(|row| row.bg(theme::zinc_900())),
            })
            .child(icon(glyph, px(18.)).text_color(color))
            .child(
                div()
                    .flex_1()
                    .child(line(label, 14., 20., color).font_weight(theme::MEDIUM))
                    .child(line(detail, 12., 16., detail_color).mt(px(4.))),
            )
            .children(chosen.then(|| icon("check", px(16.)).text_color(color)))
            .on_press(cx.listener(move |this, _, _, cx| {
                this.shared = shared;
                cx.notify();
            }))
    }

    /// What there is to do without a party.
    fn lobby(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let start = theme::button("start-party", "Start party")
            .mt(px(16.))
            .font_weight(theme::SEMIBOLD)
            .on_press(cx.listener(|this, _, _, cx| this.start(cx)));
        let joinable = self.parties.iter().enumerate();
        let parties = joinable.map(|(index, party)| {
            let id = party.id.clone();
            let watching = format!("{} watching", party.member_count);
            let join = div()
                .id(("join", index))
                .h(px(36.))
                .px(px(12.))
                .flex_none()
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(alpha(theme::white(), 0.15))
                .cursor_pointer()
                .hover(|button| button.bg(theme::zinc_900()))
                .child(line("Join", 12., 16., theme::white()))
                .on_press(cx.listener(move |this, _, _, cx| this.join(id.clone(), true, cx)));
            div()
                .mt(px(16.))
                .pt(px(16.))
                .flex()
                .items_center()
                .gap(px(12.))
                .border_t_1()
                .border_color(alpha(theme::white(), 0.1))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            line(title_of(party.media.as_ref()), 14., 20., theme::white())
                                .font_weight(theme::MEDIUM),
                        )
                        .child(line(watching, 12., 16., theme::zinc_400()).mt(px(4.))),
                )
                .child(self.waiting(join))
        });
        let parties: Vec<_> = parties.collect();
        let empty = self.invitation.read(cx).text().trim().is_empty();
        let focused = self.invitation.focus_handle(cx).is_focused(window);
        let accept = theme::small(theme::secondary_button("accept", "Join party"))
            .when(empty || self.request.is_some(), |button| {
                button.opacity(0.4).cursor_default()
            })
            .on_press(cx.listener(|this, _, _, cx| this.accept(cx)));
        div()
            .flex()
            .flex_col()
            .when(self.sidebar, |lobby| lobby.min_h_full())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(self.choice(false, cx))
                    .child(self.choice(true, cx)),
            )
            .child(self.waiting(start))
            .children(parties)
            .child(div().flex_1())
            .child(
                line("Join a party", 12., 16., theme::zinc_300())
                    .mt(px(32.))
                    .mb(px(12.))
                    .pt(px(20.))
                    .border_t_1()
                    .border_color(alpha(theme::white(), 0.1))
                    .font_weight(theme::MEDIUM),
            )
            .child(
                div()
                    .p(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if focused {
                        theme::amber_400()
                    } else {
                        theme::zinc_700()
                    })
                    .child(div().flex_1().min_w_0().child(self.invitation.clone()))
                    .child(accept),
            )
    }

    fn heading(&self, cx: &mut Context<Self>) -> Div {
        let close = theme::icon_button(
            "close-party",
            icon("x", px(20.)).text_color(theme::zinc_400()),
            true,
        );
        div()
            .flex_none()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(20.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(icon("users-round", px(20.)).text_color(theme::amber_400()))
            .child(
                line("Watch together", 18., 28., theme::white())
                    .flex_1()
                    .font_weight(theme::SEMIBOLD),
            )
            .child(close.on_press(cx.listener(|_, _, _, cx| cx.emit(Closed))))
    }

    /// "Working…" and what went wrong.
    fn status(&self) -> Option<Div> {
        let working = self.request.is_some();
        (working || self.error.is_some()).then(|| {
            div()
                .flex_none()
                .px(px(24.))
                .pb(px(20.))
                .children(working.then(|| line("Working…", 12., 16., theme::zinc_400())))
                .children(self.error.clone().map(|error| {
                    div()
                        .mt(px(8.))
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(theme::red_300())
                        .child(error)
                }))
        })
    }
}

impl Focusable for PartyDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PartyDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        let current = self.party.read(cx).status().cloned();
        let content = match &current {
            Some(current) => self.current(current),
            None => self.lobby(window, cx).pb(px(24.)),
        };
        let content = div()
            .id("party")
            .size_full()
            .px(px(24.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(content);
        let content = scrollbar("party-scrollbar", &self.scroll, content, window, cx).min_h_0();
        let sidebar = self.sidebar;
        let panel = div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(Closed)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .border_color(alpha(theme::white(), 0.1))
            .shadow_2xl()
            .map(|panel| {
                if sidebar {
                    let fill = alpha(theme::zinc_950(), 0.95);
                    panel.h_full().rounded_l(px(24.)).border_l_1().bg(fill)
                } else {
                    let height = window.viewport_size().height - px(32.);
                    let panel = panel.max_h(height).rounded(px(16.));
                    panel.border_1().bg(theme::black())
                }
            })
            .child(self.heading(cx))
            .child(content.when(sidebar, |content| content.flex_1()))
            .children(current.map(|current| self.party_buttons(&current, cx)))
            .children(self.status());
        div()
            .size_full()
            .occlude()
            .flex()
            .map(|page| {
                if sidebar {
                    page.justify_end().bg(alpha(theme::black(), 0.25))
                } else {
                    let page = page.items_center().justify_center();
                    page.bg(alpha(theme::black(), 0.6))
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(Closed)),
            )
            .child(panel)
    }
}

/// Opens the dialog. Lit while in a party.
pub fn button(active: bool) -> Stateful<Div> {
    let (color, fill, hovered) = if active {
        let fill = alpha(theme::amber_400(), 0.15);
        (theme::amber_300(), fill, fill)
    } else {
        (
            theme::zinc_400(),
            alpha(theme::zinc_900(), 0.),
            theme::zinc_900(),
        )
    };
    div()
        .id("watch-together")
        .size(px(40.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .bg(fill)
        .hover(move |button| button.bg(hovered))
        .cursor_pointer()
        .child(icon("users-round", px(18.)).text_color(color))
}

fn describe(error: &anyhow::Error) -> SharedString {
    if error.is::<reqwest::Error>() {
        return "Could not reach the server.".into();
    }
    error.to_string().into()
}

fn title_of(media: Option<&Media>) -> String {
    media.map_or("Waiting for content".into(), Media::label)
}

fn line(text: impl Into<SharedString>, size: f32, height: f32, color: Rgba) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(height))
        .text_color(color)
        .child(text.into())
}
