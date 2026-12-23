//! Whose add-ons a profile uses, as in `apps/web/src/lib/addon-sharing.ts` and
//! `apps/web/src/components/addon-source.tsx`. The window draws the dialog above
//! every page.

use crate::{
    api::{Accounts, Api, Profile},
    focus::{self, Press as _},
    menu::Dismiss,
    profiles::avatar,
    theme::{self, alpha, icon},
    zoom::px,
};
use anyhow::Result;
use gpui::{
    App, Context, Div, Entity, FocusHandle, Global, IntoElement, MouseButton, Render, SharedString,
    Stateful, Window, div, prelude::*,
};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, rc::Rc, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Link,
    Merge,
    Replace,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub action: Action,
    pub source: String,
}

/// The profile whose add-ons this one uses. `None` when it has its own.
pub fn source<'a>(profile: &Profile, profiles: &'a [Profile]) -> Option<&'a Profile> {
    let id = if can_share(profiles) {
        profile.addon_source_profile_id.clone().flatten()
    } else {
        let primary = profiles.first().filter(|_| profile.uses_primary_addons);
        primary.map(|primary| primary.id.clone())
    }?;
    let mut others = profiles.iter().filter(|other| other.id != profile.id);
    others.find(|other| other.id == id)
}

/// Older servers link only to the first profile, and copy only for a new one.
fn can_share(profiles: &[Profile]) -> bool {
    let mut profiles = profiles.iter();
    profiles.any(|profile| profile.addon_source_profile_id.is_some())
}

/// What can be done with a source's add-ons. No target is a profile being added,
/// which has nothing to replace. Empty when the source already uses the target's.
fn actions(target: Option<&Profile>, from: &Profile, profiles: &[Profile]) -> Vec<Action> {
    if target.is_some_and(|target| uses_those_of(from, target, profiles)) {
        return Vec::new();
    }
    let mut actions = Vec::new();
    let shares = can_share(profiles);
    if shares || profiles.first().is_some_and(|first| first.id == from.id) {
        actions.push(Action::Link);
    }
    if shares || target.is_none() {
        actions.push(Action::Merge);
    }
    if shares && target.is_some() {
        actions.push(Action::Replace);
    }
    actions
}

fn uses_those_of(profile: &Profile, target: &Profile, profiles: &[Profile]) -> bool {
    let mut current = Some(profile);
    // A chain is never longer than the list, unless it is a loop.
    for _ in 0..=profiles.len() {
        match current {
            Some(profile) if profile.id == target.id => return true,
            Some(profile) => current = source(profile, profiles),
            None => return false,
        }
    }
    false
}

/// Servers that know the first field ignore the second.
fn link_fields(source: Option<&str>, profiles: &[Profile]) -> Map<String, Value> {
    let primary = profiles.first().map(|profile| profile.id.as_str());
    let fields = [
        ("addonSourceProfileId".into(), json!(source)),
        (
            "usesPrimaryAddons".into(),
            json!(source.is_some() && source == primary),
        ),
    ];
    fields.into_iter().collect()
}

/// What to create a profile with. Without anything, it starts with the default add-ons.
pub fn new_profile_fields(choice: Option<&Choice>, profiles: &[Profile]) -> Map<String, Value> {
    match choice {
        None => Map::new(),
        Some(Choice {
            action: Action::Link,
            source,
        }) => link_fields(Some(source), profiles),
        Some(Choice { source, .. }) => {
            Map::from_iter([("copyAddonsFromProfileId".into(), json!(source))])
        }
    }
}

async fn apply(
    api: &Api,
    target: &str,
    choice: Option<&Choice>,
    profiles: &[Profile],
) -> Result<()> {
    let mode = match choice.map(|choice| choice.action) {
        Some(Action::Merge) => "merge",
        Some(Action::Replace) => "replace",
        Some(Action::Link) | None => {
            let source = choice.map(|choice| choice.source.as_str());
            let fields = link_fields(source, profiles);
            return api.update_profile(target, fields.into()).await;
        }
    };
    let source = choice.map(|choice| choice.source.as_str());
    api.copy_addons(target, source.unwrap_or_default(), mode)
        .await
}

pub enum Outcome {
    /// What the profile being added is going to start with.
    Chosen(Option<Choice>),
    /// The server changed an existing profile. These are all of them now.
    Changed(Arc<Accounts>),
}

type Done = Rc<dyn Fn(Outcome, &mut App)>;

/// What the dialog is about.
#[derive(Clone)]
pub struct Subject {
    pub api: Api,
    /// `None` is a profile being added.
    pub target: Option<Profile>,
    /// Only of a profile being added.
    pub choice: Option<Choice>,
    /// The household's.
    pub profiles: Vec<Profile>,
}

impl Subject {
    fn current(&self) -> Option<Choice> {
        let Some(target) = &self.target else {
            return self.choice.clone();
        };
        source(target, &self.profiles).map(|source| Choice {
            action: Action::Link,
            source: source.id.clone(),
        })
    }

    fn sources(&self) -> impl Iterator<Item = &Profile> {
        let target = self.target.as_ref().map(|target| &target.id);
        let profiles = self.profiles.iter();
        profiles.filter(move |profile| Some(&profile.id) != target)
    }

    fn actions(&self, source: &Profile) -> Vec<Action> {
        actions(self.target.as_ref(), source, &self.profiles)
    }

    /// The first profile whose add-ons can be used.
    fn first(&self) -> Option<&Profile> {
        self.sources()
            .find(|source| !self.actions(source).is_empty())
    }

    /// Opens the dialog. `None` when there is nothing to choose.
    pub fn button(self, done: impl Fn(Outcome, &mut App) + 'static) -> Option<Stateful<Div>> {
        let current = self.current();
        if current.is_none() && self.first().is_none() {
            return None;
        }
        let label = if current.is_some() || self.target.is_none() {
            "Change…"
        } else {
            "Use another profile's…"
        };
        let done: Done = Rc::new(done);
        Some(
            theme::small(theme::secondary_button("addon-source", label))
                .flex_none()
                .on_press(move |_, window, cx| open(self.clone(), done.clone(), window, cx)),
        )
    }

    /// The add-ons line of a profile's form.
    pub fn row(self, done: impl Fn(Outcome, &mut App) + 'static) -> Div {
        let current = self.current();
        let name = current.as_ref().and_then(|current| {
            let mut profiles = self.profiles.iter();
            profiles.find(|profile| profile.id == current.source)
        });
        let name = name.map(|profile| profile.name.as_str());
        let link = current.is_some_and(|current| current.action == Action::Link);
        let description = match (&self.target, name) {
            (Some(_), Some(name)) => format!("Uses {name}'s add-ons."),
            (Some(_), None) => "Uses its own add-ons.".into(),
            (None, Some(name)) if link => format!("Links to {name}'s add-ons."),
            (None, Some(name)) => format!("Starts with a copy of {name}'s add-ons."),
            (None, None) => "Starts with the default add-ons.".into(),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_200())
                            .child("Add-ons"),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .text_size(px(12.))
                            .line_height(px(20.))
                            .text_color(theme::zinc_400())
                            .child(description),
                    ),
            )
            .children(self.button(done))
    }
}

struct Dialog {
    subject: Subject,
    current: Option<Choice>,
    source: Option<String>,
    picked: Action,
    /// How many add-ons a profile has.
    counts: HashMap<String, usize>,
    confirming: bool,
    pending: bool,
    error: Option<SharedString>,
    done: Done,
    focus: FocusHandle,
    /// Gets the keyboard back.
    previous: Option<FocusHandle>,
}

#[derive(Default)]
struct Current(Option<Entity<Dialog>>);

impl Global for Current {}

fn open(subject: Subject, done: Done, window: &mut Window, cx: &mut App) {
    let current = subject.current();
    let source = match &current {
        Some(current) => Some(current.source.clone()),
        None => subject.first().map(|source| source.id.clone()),
    };
    let previous = window.focused(cx);
    let dialog = cx.new(|cx| {
        // A linked profile lists its source's add-ons, so its own are not known.
        let target = subject.target.as_ref().filter(|_| current.is_none());
        let known = [target.map(|target| target.id.clone()), source.clone()];
        let dialog = Dialog {
            picked: current
                .as_ref()
                .map_or(Action::Link, |current| current.action),
            subject,
            current,
            source,
            counts: HashMap::new(),
            confirming: false,
            pending: false,
            error: None,
            done,
            focus: cx.focus_handle(),
            previous,
        };
        for profile in known.into_iter().flatten() {
            dialog.count(profile, cx);
        }
        dialog
    });
    let focus = dialog.read(cx).focus.clone();
    window.focus(&focus, cx);
    cx.set_global(Current(Some(dialog)));
}

/// Redraws `cx`'s view when the dialog opens or closes.
pub fn observe<T: 'static>(cx: &mut Context<T>) {
    cx.observe_global::<Current>(|_, cx| cx.notify()).detach();
}

/// The open dialog.
pub fn layer(cx: &App) -> Option<Div> {
    let dialog = cx.try_global::<Current>()?.0.clone()?;
    Some(div().absolute().inset_0().occlude().child(dialog))
}

impl Dialog {
    fn count(&self, profile: String, cx: &mut Context<Self>) {
        if self.counts.contains_key(&profile) {
            return;
        }
        let api = self.subject.api.clone();
        cx.spawn(async move |this, cx| {
            // Without it, the text only leaves the number out.
            let Ok(addons) = api.addons(&profile).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.counts.insert(profile, addons.len());
                cx.notify();
            });
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.set_global(Current(None));
        if let Some(previous) = self.previous.take() {
            window.focus(&previous, cx);
        }
    }

    /// One step back.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        if self.confirming {
            self.confirming = false;
            cx.notify();
        } else {
            self.close(window, cx);
        }
    }

    fn source(&self) -> Option<&Profile> {
        let id = self.source.as_ref()?;
        self.subject.sources().find(|profile| &profile.id == id)
    }

    /// What is going to happen: the picked action, if the source allows it.
    fn choice(&self) -> Option<Choice> {
        let source = self.source()?;
        let actions = self.subject.actions(source);
        let picked = actions.iter().find(|action| **action == self.picked);
        Some(Choice {
            action: *picked.or(actions.first())?,
            source: source.id.clone(),
        })
    }

    fn apply(&mut self, choice: Option<Choice>, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let Some(target) = self.subject.target.as_ref().map(|target| target.id.clone()) else {
            (self.done)(Outcome::Chosen(choice), cx);
            self.close(window, cx);
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        let (api, profiles) = (self.subject.api.clone(), self.subject.profiles.clone());
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                apply(&api, &target, choice.as_ref(), &profiles).await?;
                api.accounts().await
            };
            let result = result.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.pending = false;
                match result {
                    Ok(accounts) => {
                        (this.done)(Outcome::Changed(Arc::new(accounts)), cx);
                        this.close(window, cx);
                    }
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whose add-ons the dialog changes.
    fn name(&self) -> &str {
        let target = self.subject.target.as_ref();
        target.map_or("the new profile", |target| &target.name)
    }

    /// What replacing deletes.
    fn doomed(&self) -> String {
        let name = self.name();
        let target = self.subject.target.as_ref();
        let count = target.and_then(|target| self.counts.get(&target.id));
        match count {
            _ if self.current.is_some() => format!("the add-ons {name} had before linking"),
            Some(&count) if count > 0 => format!("the {} {name} has now", counted(count)),
            _ => format!("the add-ons {name} has now"),
        }
    }

    fn describe(&self, action: Action, source: &Profile) -> (String, String) {
        let (name, from) = (self.name(), &source.name);
        match action {
            Action::Link => (
                format!("Link to {from}"),
                format!("Always the same as {from}'s. Changes there show up here."),
            ),
            Action::Merge if self.subject.target.is_none() => (
                format!("Copy from {from}"),
                "Starts with the same add-ons. Each profile changes on its own after that.".into(),
            ),
            Action::Merge => (
                format!("Copy, keep {name}'s add-ons"),
                if self.current.is_some() {
                    format!("Stops linking, then adds the ones {name} is missing.")
                } else {
                    format!("Adds the ones {name} is missing. Nothing is removed.")
                },
            ),
            Action::Replace => {
                let count = self.counts.get(&source.id).filter(|count| **count > 0);
                let count = count.map_or(String::new(), |count| format!(" {count}"));
                (
                    format!("Copy, replace {name}'s add-ons"),
                    format!("Deletes {}, then copies {from}'s{count}.", self.doomed()),
                )
            }
        }
    }

    fn sources(&self, cx: &mut Context<Self>) -> Div {
        let sources = self.subject.sources().enumerate().map(|(index, profile)| {
            let available = !self.subject.actions(profile).is_empty();
            let chosen = self.source.as_ref() == Some(&profile.id);
            let id = profile.id.clone();
            div()
                .id(("source", index))
                .max_w_full()
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(4.))
                .pl(px(4.))
                .pr(px(12.))
                .rounded_full()
                .border_1()
                .map(|pill| {
                    if chosen {
                        return pill
                            .border_color(theme::amber_400())
                            .bg(alpha(theme::amber_400(), 0.1));
                    }
                    pill.border_color(theme::zinc_700())
                })
                .map(|pill| {
                    if !available {
                        return pill.opacity(0.45);
                    }
                    pill.cursor_pointer()
                        .on_press(cx.listener(move |this, _, _, cx| {
                            if !this.pending {
                                this.source = Some(id.clone());
                                this.count(id.clone(), cx);
                                cx.notify();
                            }
                        }))
                })
                .child(avatar(profile, 28., 12.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .child(profile.name.clone()),
                )
        });
        div()
            .mt(px(8.))
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(sources)
    }

    fn options(&self, source: &Profile, chosen: Option<Action>, cx: &mut Context<Self>) -> Div {
        let actions = self.subject.actions(source).into_iter().enumerate();
        let options = actions.map(|(index, action)| {
            let on = chosen == Some(action);
            let (title, detail) = self.describe(action, source);
            div()
                .id(("action", index))
                .p(px(12.))
                .flex()
                .items_start()
                .gap(px(12.))
                .rounded(px(12.))
                .border_1()
                .map(|option| {
                    if on {
                        return option
                            .border_color(alpha(theme::amber_400(), 0.6))
                            .bg(alpha(theme::amber_400(), 0.05));
                    }
                    option.border_color(theme::zinc_800())
                })
                .cursor_pointer()
                .on_press(cx.listener(move |this, _, _, cx| {
                    if !this.pending {
                        this.picked = action;
                        cx.notify();
                    }
                }))
                .child(radio(on))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .font_weight(theme::MEDIUM)
                                .child(title),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .line_height(px(20.))
                                .text_color(match action {
                                    Action::Replace => theme::red_300(),
                                    _ => theme::zinc_400(),
                                })
                                .child(detail),
                        ),
                )
        });
        div()
            .mt(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(options)
    }

    fn problem(&self) -> Option<Div> {
        self.error.clone().map(|error| {
            div()
                .mt(px(12.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(theme::red_400())
                .child(error)
        })
    }

    fn confirmation(&self, source: &Profile, cx: &mut Context<Self>) -> Div {
        let count = self.counts.get(&source.id).filter(|count| **count > 0);
        let count = count.map_or("add-ons".into(), |count| counted(*count));
        let text = format!(
            "This deletes {} and copies {count} from {}. You can't undo this.",
            self.doomed(),
            source.name
        );
        let label = if self.pending {
            "Replacing…"
        } else {
            "Replace"
        };
        let choice = Choice {
            action: Action::Replace,
            source: source.id.clone(),
        };
        div()
            .child(title(format!("Replace {}'s add-ons?", self.name())))
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(14.))
                    .line_height(px(24.))
                    .text_color(theme::zinc_400())
                    .child(text),
            )
            .children(self.problem())
            .child(
                div()
                    .mt(px(24.))
                    .flex()
                    .justify_end()
                    .gap(px(12.))
                    .when(self.pending, |buttons| buttons.opacity(0.5))
                    .child(
                        theme::ghost_button("cancel", "Cancel")
                            .on_press(cx.listener(|this, _, window, cx| this.dismiss(window, cx))),
                    )
                    .child(
                        theme::destructive_button("replace", label).on_press(cx.listener(
                            move |this, _, window, cx| {
                                this.apply(Some(choice.clone()), window, cx);
                            },
                        )),
                    ),
            )
    }

    fn choices(&self, cx: &mut Context<Self>) -> Div {
        let choice = self.choice();
        let source = self.source();
        let from = source.map_or("", |source| &source.name);
        let label = match choice.as_ref().map(|choice| choice.action) {
            _ if self.pending => "Saving…".into(),
            Some(Action::Replace) => "Replace…".into(),
            Some(Action::Merge) => format!("Copy from {from}"),
            _ => format!("Link to {from}"),
        };
        let ready = !self.pending && choice.is_some() && choice != self.current;
        let undo = self.current.is_some().then(|| {
            let label = if self.subject.target.is_some() {
                "Stop linking"
            } else {
                "Use the defaults"
            };
            theme::ghost_button("undo", label)
                .when(self.pending, |button| button.opacity(0.5))
                .on_press(cx.listener(|this, _, window, cx| this.apply(None, window, cx)))
        });
        let close = theme::icon_button(
            "close",
            icon("x", px(17.)).text_color(theme::zinc_400()),
            !self.pending,
        )
        .size(px(32.))
        .on_press(cx.listener(|this, _, window, cx| this.dismiss(window, cx)));
        div()
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(16.))
                    .child(title(format!("Add-ons for {}", self.name())))
                    .child(close),
            )
            .child(
                div()
                    .mt(px(12.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(theme::zinc_400())
                    .child("Use add-ons from"),
            )
            .child(self.sources(cx))
            .children(source.map(|source| {
                let action = choice.as_ref().map(|choice| choice.action);
                self.options(source, action, cx)
            }))
            .children(self.problem())
            .child(
                div()
                    .mt(px(20.))
                    .flex()
                    .gap(px(12.))
                    .children(undo)
                    .child(div().flex_1())
                    .child(
                        theme::button("apply", label)
                            .when(!ready, |button| button.opacity(0.5).cursor_default())
                            .when(ready, |button| {
                                button.on_press(cx.listener(move |this, _, window, cx| {
                                    if matches!(&choice, Some(c) if c.action == Action::Replace) {
                                        this.confirming = true;
                                        cx.notify();
                                    } else {
                                        this.apply(choice.clone(), window, cx);
                                    }
                                }))
                            }),
                    ),
            )
    }
}

fn title(text: String) -> Div {
    div()
        .min_w_0()
        .text_size(px(18.))
        .line_height(px(28.))
        .font_weight(theme::SEMIBOLD)
        .child(text)
}

fn radio(on: bool) -> Div {
    div()
        .mt(px(2.))
        .size(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(if on {
            theme::amber_400()
        } else {
            theme::zinc_500()
        })
        .when(on, |radio| {
            radio.child(div().size(px(8.)).rounded_full().bg(theme::amber_400()))
        })
}

fn counted(count: usize) -> String {
    match count {
        1 => "1 add-on".into(),
        count => format!("{count} add-ons"),
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        let content = match self.source().filter(|_| self.confirming) {
            Some(source) => self.confirmation(source, cx),
            None => self.choices(cx),
        };
        div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.pending {
                        this.close(window, cx);
                    }
                }),
            )
            .size_full()
            .p(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(theme::black(), 0.75))
            .child(
                div()
                    .w(px(448.))
                    .p(px(24.))
                    .rounded(px(16.))
                    .border_1()
                    .border_color(theme::zinc_800())
                    .bg(theme::zinc_950())
                    .shadow_2xl()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Profiles of a server that can link any of them.
    fn linked(links: &[(&str, Option<&str>)]) -> Vec<Profile> {
        let profiles = links.iter().map(|(id, source)| Profile {
            id: (*id).into(),
            addon_source_profile_id: Some(source.map(Into::into)),
            ..Default::default()
        });
        profiles.collect()
    }

    #[test]
    fn a_profile_cannot_use_one_that_already_uses_it() {
        let profiles = linked(&[("a", None), ("b", Some("a")), ("c", Some("b"))]);
        let all = [Action::Link, Action::Merge, Action::Replace];
        assert_eq!(source(&profiles[2], &profiles).unwrap().id, "b");
        assert!(source(&profiles[0], &profiles).is_none());
        assert_eq!(actions(Some(&profiles[2]), &profiles[0], &profiles), all);
        assert_eq!(actions(Some(&profiles[0]), &profiles[2], &profiles), []);
        assert_eq!(actions(None, &profiles[2], &profiles), all[..2]);
    }

    #[test]
    fn a_loop_of_links_ends() {
        let profiles = linked(&[("a", Some("b")), ("b", Some("a")), ("c", None)]);
        assert_eq!(
            actions(Some(&profiles[2]), &profiles[0], &profiles).len(),
            3
        );
    }

    #[test]
    fn older_servers_only_link_to_the_first_profile() {
        let mut profiles = linked(&[("a", None), ("b", None), ("c", None)]);
        for profile in &mut profiles {
            profile.addon_source_profile_id = None;
        }
        profiles[1].uses_primary_addons = true;
        assert_eq!(source(&profiles[1], &profiles).unwrap().id, "a");
        assert_eq!(
            actions(Some(&profiles[2]), &profiles[0], &profiles),
            [Action::Link]
        );
        assert_eq!(actions(Some(&profiles[2]), &profiles[1], &profiles), []);
        assert_eq!(actions(None, &profiles[1], &profiles), [Action::Merge]);
    }

    #[test]
    fn new_profiles_say_where_their_add_ons_come_from() {
        let profiles = linked(&[("a", None), ("b", None)]);
        let fields = |action, source: &str| {
            let source = source.into();
            Value::from(new_profile_fields(
                Some(&Choice { action, source }),
                &profiles,
            ))
        };
        assert!(new_profile_fields(None, &profiles).is_empty());
        assert_eq!(
            fields(Action::Link, "b"),
            json!({ "addonSourceProfileId": "b", "usesPrimaryAddons": false })
        );
        assert_eq!(
            fields(Action::Merge, "b"),
            json!({ "copyAddonsFromProfileId": "b" })
        );
    }
}
