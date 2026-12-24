//! Copies a Stremio account or a Nuvio profile into a profile. The conduit
//! server signs in there, and nothing that is already here is overwritten.
//! Ported from `apps/web/src/components/migrate-settings.tsx`.

use super::{
    SettingsEvent, SettingsPage,
    data::{DataSettings, icon_label},
    problem,
};
use crate::{
    api::{Api, MigrationAccount, MigrationSnapshot, Profile},
    input::{Kind, Submitted, TextField},
    select::select,
    theme::{self, icon},
    zoom::px,
};
use anyhow::Result;
use gpui::{
    Context, Div, Entity, IntoElement, Render, SharedString, Stateful, WeakEntity, Window, div,
    prelude::*,
};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Stremio,
    Nuvio,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Stremio => "Stremio",
            Self::Nuvio => "Nuvio",
        }
    }
}

/// What can be brought over, as named in `MigrationSnapshot::counts`.
const CATEGORIES: [(&str, &str); 4] = [
    ("library", "Library"),
    ("continueWatching", "Continue Watching"),
    ("watched", "Watched"),
    ("addons", "Add-ons"),
];

pub struct MigrateSettings {
    api: Api,
    page: WeakEntity<SettingsPage>,
    /// Makes the backup.
    data: WeakEntity<DataSettings>,
    profile: Arc<Profile>,
    source: Source,
    /// Stremio's key instead of an email and password.
    use_key: bool,
    /// A Nuvio server of one's own.
    own_server: bool,
    key: Entity<TextField>,
    server: Entity<TextField>,
    email: Entity<TextField>,
    password: Entity<TextField>,
    account: Option<MigrationAccount>,
    source_profile: Option<usize>,
    snapshot: Option<MigrationSnapshot>,
    /// In the order of `CATEGORIES`.
    include: [bool; 4],
    busy: bool,
    /// Counts the accounts, so answers for one that is gone are ignored.
    attempt: usize,
    error: Option<SharedString>,
    result: Option<SharedString>,
}

impl MigrateSettings {
    pub fn new(
        api: Api,
        page: WeakEntity<SettingsPage>,
        data: WeakEntity<DataSettings>,
        profile: Arc<Profile>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut field = |hint: &'static str, kind| {
            let field = cx.new(|cx| TextField::new("", hint, kind, cx).compact());
            cx.subscribe(&field, |this: &mut Self, _, _: &Submitted, cx| {
                this.connect(cx)
            })
            .detach();
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        Self {
            key: field("Stremio auth key", Kind::Password),
            server: field("https://nuvio.example.com", Kind::Text),
            email: field("Email", Kind::Text),
            password: field("Password", Kind::Password),
            api,
            page,
            data,
            profile,
            source: Source::Stremio,
            use_key: false,
            own_server: false,
            account: None,
            source_profile: None,
            snapshot: None,
            include: [true; 4],
            busy: false,
            attempt: 0,
            error: None,
            result: None,
        }
    }

    pub fn set_profile(&mut self, profile: Arc<Profile>, cx: &mut Context<Self>) {
        self.profile = profile;
        cx.notify();
    }

    /// Runs `task` and shows its error. Leaving the page does not stop it.
    fn run<T: 'static>(
        &mut self,
        task: impl Future<Output = Result<T>> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let (this, attempt) = (cx.entity(), self.attempt);
        cx.spawn(async move |_, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if attempt != this.attempt {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(value) => done(this, value, cx),
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The fields that are shown now. All of them are needed.
    fn fields(&self) -> Vec<&Entity<TextField>> {
        match self.source {
            Source::Stremio if self.use_key => vec![&self.key],
            Source::Nuvio if self.own_server => vec![&self.server, &self.email, &self.password],
            _ => vec![&self.email, &self.password],
        }
    }

    fn ready(&self, cx: &Context<Self>) -> bool {
        let mut fields = self.fields().into_iter();
        !self.busy && fields.all(|field| !field.read(cx).text().trim().is_empty())
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let text = |field: &Entity<TextField>| field.read(cx).text().trim().to_owned();
        let login = |source: &str| {
            json!({
                "source": source,
                "email": text(&self.email),
                "password": self.password.read(cx).text(),
            })
        };
        let body = match self.source {
            Source::Stremio if self.use_key => {
                json!({ "source": "stremio", "authKey": text(&self.key) })
            }
            Source::Stremio => login("stremio"),
            Source::Nuvio => {
                let mut body = login("nuvio");
                if self.own_server {
                    body["backendUrl"] = text(&self.server).into();
                }
                body
            }
        };
        let api = self.api.clone();
        let done = |this: &mut Self, account: MigrationAccount, cx: &mut Context<Self>| {
            for secret in [&this.key, &this.password] {
                secret.update(cx, |field, cx| field.set_text("", cx));
            }
            let only = account.profiles.len() == 1;
            this.account = Some(account);
            this.result = None;
            if only {
                this.read(0, cx);
            }
        };
        self.run(async move { api.connect_migration(&body).await }, done, cx);
    }

    fn read(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(account) = self.account.as_ref().filter(|_| !self.busy) else {
            return;
        };
        let body = json!({ "session": account.session, "profileId": account.profiles[index].id });
        self.source_profile = Some(index);
        self.snapshot = None;
        let api = self.api.clone();
        let done = |this: &mut Self, snapshot, _: &mut Context<Self>| {
            this.snapshot = Some(snapshot);
        };
        self.run(async move { api.read_migration(&body).await }, done, cx);
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.attempt += 1;
        self.busy = false;
        self.account = None;
        self.source_profile = None;
        self.snapshot = None;
        self.error = None;
        cx.notify();
    }

    fn migrate(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if self.busy || self.selected() == 0 {
            return;
        }
        let data = chosen(&snapshot.data, self.include);
        let (api, profile) = (self.api.clone(), self.profile.id.clone());
        let task = async move { api.import(&profile, "additive", &data).await };
        // The app must hear of the change even when this page is gone.
        let page = self.page.upgrade();
        let done = move |this: &mut Self, added: Value, cx: &mut Context<Self>| {
            let count = |name: &str| thousands(added[name].as_u64());
            let text = format!(
                "Added {} titles, {} progress entries, and {} add-ons. Existing items were kept.",
                count("library"),
                count("progress"),
                count("addons"),
            );
            this.disconnect(cx);
            this.result = Some(text.into());
            if let Some(page) = page {
                page.update(cx, |_, cx| cx.emit(SettingsEvent::Imported));
            }
        };
        self.run(task, done, cx);
    }

    /// How many things are going to be brought over.
    fn selected(&self) -> u64 {
        let Some(snapshot) = &self.snapshot else {
            return 0;
        };
        let chosen = CATEGORIES.iter().zip(self.include);
        let chosen = chosen.filter(|(_, include)| *include);
        chosen
            .filter_map(|((key, _), _)| snapshot.counts[*key].as_u64())
            .sum()
    }

    fn sign_in(&self, cx: &mut Context<Self>) -> Div {
        let source = |source: Source| {
            let chosen = self.source == source;
            div()
                .id(source.name())
                .px(px(16.))
                .py(px(8.))
                .text_size(px(14.))
                .line_height(px(20.))
                .cursor_pointer()
                .text_color(theme::zinc_400())
                .hover(|tab| tab.text_color(theme::zinc_300()))
                .when(chosen, |tab| {
                    tab.bg(theme::zinc_800()).text_color(theme::zinc_100())
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.source = source;
                    cx.notify();
                }))
                .child(source.name())
        };
        let other_way = match self.source {
            Source::Stremio if self.use_key => "Use email and password",
            Source::Stremio => "Use auth key instead",
            Source::Nuvio if self.own_server => "Use nuvio.tv",
            Source::Nuvio => "Use a self-hosted server",
        };
        let switch = text_button("other-way")
            .child(other_way)
            .on_click(cx.listener(|this, _, _, cx| {
                match this.source {
                    Source::Stremio => this.use_key = !this.use_key,
                    Source::Nuvio => this.own_server = !this.own_server,
                }
                cx.notify();
            }));
        let fields = self.fields().into_iter().cloned();
        let ready = self.ready(cx);
        let connect = theme::secondary_button("connect", "Connect")
            .flex_none()
            .when(!ready, |button| button.opacity(0.5).cursor_default())
            .on_click(cx.listener(|this, _, _, cx| this.connect(cx)));
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme::zinc_800())
                            .child(source(Source::Stremio).rounded_l(px(7.)))
                            .child(source(Source::Nuvio).rounded_r(px(7.))),
                    )
                    .child(switch),
            )
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .gap(px(12.))
                    .children(fields.map(|field| div().flex_1().min_w_0().child(field)))
                    .child(connect),
            )
            .child(note(format!(
                "Sign-in details pass through your conduit server once and are not stored. \
                 Nothing is changed in {}.",
                self.source.name()
            )))
    }

    fn connected(&self, account: &MigrationAccount, cx: &mut Context<Self>) -> Div {
        let source = if account.session["source"] == "stremio" {
            Source::Stremio
        } else {
            Source::Nuvio
        };
        let email = account.email.as_ref().map(|email| {
            div()
                .flex()
                .gap(px(4.))
                .child("as")
                .child(div().text_color(theme::zinc_100()).child(email.clone()))
        });
        let profiles = (account.profiles.len() > 1).then(|| {
            let names = account.profiles.iter().map(|profile| profile.name.clone());
            let hint = self.source_profile.is_none();
            let hint = hint.then(|| "Choose a profile".to_owned());
            let first = usize::from(hint.is_some());
            let options = hint.into_iter().chain(names).map(Into::into).collect();
            let this = cx.entity();
            let chosen = self.source_profile.unwrap_or(0);
            select(
                "source-profile",
                options,
                chosen,
                self.busy,
                move |index, _, cx| {
                    if let Some(index) = index.checked_sub(first) {
                        this.update(cx, |this, cx| this.read(index, cx));
                    }
                },
            )
            .flex_none()
        });
        let disconnect = text_button("disconnect")
            .flex()
            .items_center()
            .gap(px(6.))
            .child(icon("log-out", px(13.)).text_color(theme::zinc_400()))
            .child("Disconnect")
            .on_click(cx.listener(|this, _, _, cx| {
                // What is being written has to be waited for.
                if !this.busy || this.snapshot.is_none() {
                    this.disconnect(cx);
                }
            }));
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(theme::zinc_300())
                    .child(format!("Connected to {}", source.name()))
                    .children(email),
            )
            .children(profiles)
            .child(disconnect);
        let reading = (self.busy && self.snapshot.is_none())
            .then(|| paragraph("Reading account…").text_color(theme::zinc_400()));
        div()
            .child(header)
            .children(reading)
            .children(self.snapshot.as_ref().map(|found| self.found(found, cx)))
    }

    fn found(&self, snapshot: &MigrationSnapshot, cx: &mut Context<Self>) -> Div {
        let rows = CATEGORIES.iter().enumerate().map(|(index, (key, label))| {
            div()
                .id(*key)
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.include[index] = !this.include[index];
                    cx.notify();
                }))
                .child(theme::checkbox(self.include[index]))
                .child(*label)
                .child(
                    div()
                        .text_color(theme::zinc_400())
                        .child(thousands(snapshot.counts[*key].as_u64())),
                )
        });
        let rows: Vec<_> = rows.collect();
        let warnings = snapshot
            .warnings
            .iter()
            .map(|warning| note(warning.clone()).text_color(theme::warning_300()));
        let ready = !self.busy && self.selected() > 0;
        let label = format!("Migrate to {}", self.profile.name);
        let migrate = icon_label("arrow-right-left", theme::zinc_950(), label);
        let backup = icon_label("download", theme::zinc_100(), "Download backup");
        div()
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .flex_wrap()
                    .gap_x(px(24.))
                    .gap_y(px(8.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(theme::zinc_300())
                    .children(rows),
            )
            .child(note(
                "Titles and add-ons already in this profile are skipped. Existing progress is \
                 only replaced by newer progress.",
            ))
            .children(warnings)
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .gap(px(12.))
                    .child(
                        theme::button("migrate", migrate)
                            .when(!ready, |button| button.opacity(0.5).cursor_default())
                            .on_click(cx.listener(|this, _, _, cx| this.migrate(cx))),
                    )
                    .child(
                        theme::secondary_button("backup", backup)
                            .when(self.busy, |button| button.opacity(0.5))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let _ = this.data.update(cx, |data, cx| data.export(cx));
                            })),
                    ),
            )
    }
}

/// Leaves out what is not wanted. Progress that is not in Continue Watching
/// counts as watched.
fn chosen(data: &Value, [library, continue_watching, watched, addons]: [bool; 4]) -> Value {
    let mut data = data.clone();
    for (key, wanted) in [("library", library), ("addons", addons)] {
        if !wanted {
            data[key] = json!([]);
        }
    }
    if let Some(progress) = data["progress"].as_array_mut() {
        progress.retain(|item| {
            if item["continueWatching"] == true {
                continue_watching
            } else {
                watched
            }
        });
    }
    data
}

fn thousands(count: Option<u64>) -> String {
    let digits = count.unwrap_or_default().to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn text_button(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(theme::zinc_400())
        .hover(|button| button.text_color(theme::zinc_300()))
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .mt(px(12.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(theme::zinc_500())
        .child(text.into())
}

fn paragraph(text: impl Into<SharedString>) -> Div {
    div()
        .mt(px(16.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(theme::zinc_300())
        .child(text.into())
}

impl Render for MigrateSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.account {
            Some(account) => self.connected(account, cx),
            None => self.sign_in(cx),
        };
        div()
            .p(px(20.))
            .child(content.max_w(px(768.)))
            .children(self.result.clone().map(paragraph))
            .children(self.error.as_ref().map(|error| problem(error).mt(px(16.))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wanted_parts_are_brought_over() {
        let data = json!({
            "format": "conduit",
            "library": [1, 2],
            "progress": [{ "continueWatching": true }, { "continueWatching": false }, {}],
            "addons": [3],
        });
        assert_eq!(chosen(&data, [true; 4]), data);
        let some = chosen(&data, [false, true, false, true]);
        assert_eq!(some["library"], json!([]));
        assert_eq!(some["progress"], json!([{ "continueWatching": true }]));
        assert_eq!(some["addons"], json!([3]));
        assert_eq!(some["format"], "conduit");
    }

    #[test]
    fn big_counts_are_grouped() {
        let counts = [0, 999, 1_000, 1_234_567].map(|count| thousands(Some(count)));
        assert_eq!(counts, ["0", "999", "1,000", "1,234,567"]);
    }
}
