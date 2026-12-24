//! Versions of this app and of the server, as in
//! `apps/web/src/components/updates-view.tsx` and `lib/updates.ts`.

use crate::{
    api::Api,
    app_update::{AppUpdate, Installation, Phase, Track},
    focus::Press as _,
    page::{self, PADDING, card, section},
    party::Party,
    scrollbar::scrollbar,
    select::select,
    store,
    theme::{self, alpha},
    zoom::px,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Render, ScrollHandle, SharedString,
    Stateful, Task, Window, div, prelude::*, relative,
};
use serde::Deserialize;
use std::{collections::BTreeMap, time::Duration};

/// The server API this app is written for, as in `packages/updates`.
const API_LEVEL: u32 = 1;
const FILE: &str = "updates.json";
const REFRESH: Duration = Duration::from_secs(5 * 60);
/// While the server is still on its first check.
const REFRESH_SOON: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    version: String,
    track: String,
    release: Option<Release>,
    checked_at: Option<String>,
    error: Option<SharedString>,
    enabled: bool,
    api_level: u32,
    is_owner: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    version: String,
    notes_url: String,
}

impl ServerStatus {
    /// What a dismissed notice was about.
    fn notice(&self) -> Option<String> {
        let release = self.release.as_ref()?;
        Some(format!("{}:{}", self.track, release.version))
    }

    fn availability(&self) -> Option<&'static str> {
        if self.error.is_some() {
            Some("Update availability could not be confirmed.")
        } else if !self.enabled {
            None
        } else if self.checked_at.is_some() {
            Some("No newer release in this track.")
        } else {
            Some("Update check pending.")
        }
    }

    fn is_pending(&self) -> bool {
        self.enabled && self.checked_at.is_none() && self.error.is_none()
    }
}

/// Keeps asking the server. Also the page that shows the answer.
pub struct Updates {
    app: Entity<AppUpdate>,
    api: Api,
    party: Entity<Party>,
    /// The server and account that notices are dismissed for.
    account: String,
    /// `None` until the server answers.
    server: Option<Result<ServerStatus, SharedString>>,
    dismissed: Option<String>,
    checking: bool,
    check_error: Option<SharedString>,
    instructions: bool,
    /// Asks before switching to the nightly track.
    nightly_prompt: bool,
    scroll: ScrollHandle,
    _refresh: Task<()>,
}

impl Updates {
    pub fn new(
        app: Entity<AppUpdate>,
        api: Api,
        email: &str,
        party: Entity<Party>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&app, |_, _, cx| cx.notify()).detach();
        cx.observe(&party, |_, _, cx| cx.notify()).detach();
        let account = format!("{}:{email}", api.server());
        let mut dismissed: BTreeMap<String, String> = store::read(FILE).unwrap_or_default();
        let dismissed = dismissed.remove(&account);
        let server = api.clone();
        let refresh = cx.spawn(async move |this, cx| {
            loop {
                let status = server.server_status().await;
                let next = this.update(cx, |this, cx| {
                    this.server = Some(status.map_err(|error| format!("{error:#}").into()));
                    cx.notify();
                    match &this.server {
                        Some(Ok(status)) if status.is_pending() => REFRESH_SOON,
                        _ => REFRESH,
                    }
                });
                let Ok(next) = next else { return };
                cx.background_executor().timer(next).await;
            }
        });
        Self {
            app,
            api,
            party,
            account,
            server: None,
            dismissed,
            checking: false,
            check_error: None,
            instructions: false,
            nightly_prompt: false,
            scroll: ScrollHandle::new(),
            _refresh: refresh,
        }
    }

    fn status(&self) -> Option<&ServerStatus> {
        self.server.as_ref()?.as_ref().ok()
    }

    /// The updates of the app and of the server.
    fn notices(&self, cx: &App) -> [Option<String>; 2] {
        let server = self.status().and_then(ServerStatus::notice);
        [self.app.read(cx).notice(), server]
    }

    /// How many updates the sidebar points out.
    pub fn count(&self, cx: &App) -> usize {
        let notices = self.notices(cx);
        if self.dismissed.as_deref() == Some(&token(&notices)) {
            return 0;
        }
        notices.iter().flatten().count()
    }

    /// Whether the account administers the server.
    pub fn is_owner(&self) -> bool {
        self.status().is_some_and(|status| status.is_owner)
    }

    /// Whether the server is too old for this app.
    pub fn server_is_outdated(&self) -> bool {
        self.status()
            .is_some_and(|status| status.api_level < API_LEVEL)
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissed = Some(token(&self.notices(cx)));
        let mut dismissed: BTreeMap<String, String> = store::read(FILE).unwrap_or_default();
        dismissed.extend(self.dismissed.clone().map(|n| (self.account.clone(), n)));
        if let Err(error) = store::write(FILE, &dismissed) {
            eprintln!("could not save the dismissed notice: {error:#}");
        }
        cx.notify();
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        self.checking = true;
        self.check_error = None;
        cx.notify();
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let status = api.check_for_server_update().await;
            let _ = this.update(cx, |this, cx| {
                this.checking = false;
                match status {
                    Ok(status) => this.server = Some(Ok(status)),
                    Err(error) => this.check_error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn this_app(&self, cx: &mut Context<Self>) -> Div {
        let nightly_prompt = self.nightly_prompt.then(|| nightly_prompt(cx));
        let app = self.app.read(cx);
        let development = app.installation == Installation::Development;
        let itself = app.installation.updates_itself();
        let (track, enabled, phase) = (app.track, app.enabled, app.phase);
        let needed = app
            .release
            .as_ref()
            .map(|release| release.minimum_api_level);
        let compatible = needed
            .zip(self.status())
            .is_some_and(|(needed, server)| server.api_level >= needed);
        let platform = match std::env::consts::OS {
            "windows" => "Windows",
            "macos" => "macOS",
            _ => "Linux",
        };

        let fixed =
            development || app.installation == Installation::Flatpak || phase == Phase::Installing;
        let this = cx.weak_entity();
        let tracks = select(
            "app-track",
            vec!["Stable".into(), "Nightly".into()],
            usize::from(track == Track::Nightly),
            fixed,
            move |chosen, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.nightly_prompt = chosen == 1;
                    if chosen == 0 {
                        this.set_track(Track::Stable, cx);
                    }
                    cx.notify();
                });
            },
        );
        let automatic = div()
            .id("app-auto-check")
            .flex()
            .items_center()
            .gap(px(8.))
            .child(theme::checkbox(enabled))
            .child(line("Check automatically"))
            .map(|automatic| {
                if development {
                    return automatic.opacity(0.5);
                }
                automatic
                    .cursor_pointer()
                    .on_press(cx.listener(move |this, _, _, cx| {
                        this.app
                            .update(cx, |app, cx| app.configure(track, !enabled, cx));
                    }))
            });
        let mut parts: Vec<AnyElement> = vec![
            line(format!("{} · {platform}", app.version())).into_any_element(),
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(line("Client track"))
                        .child(tracks),
                )
                .child(automatic)
                .into_any_element(),
        ];
        let mut add = |part: AnyElement| parts.push(part);
        if let Some(prompt) = nightly_prompt {
            add(prompt.into_any_element());
        }
        if app.is_ahead() {
            add(
                line("Installed Nightly, following Stable. Waiting for the next stable release.")
                    .into_any_element(),
            );
        }
        if let Some(release) = &app.release {
            let state = if itself {
                "available"
            } else {
                "released upstream"
            };
            add(line(format!("{} {state}", release.version)).into_any_element());
            let link = notes_link("app-release-notes", release.notes_url.clone());
            add(div().flex().child(link).into_any_element());
        }
        if let Phase::Downloading(percent) = phase {
            add(download_progress(percent).into_any_element());
        }
        if itself && app.release.is_some() && !compatible {
            add(line(if self.status().is_some() {
                "Update server first. This client requires a newer server API."
            } else {
                "Server compatibility is unknown. Reconnect before downloading."
            })
            .into_any_element());
        }
        match app.installation {
            Installation::Development => add(line(
                "Builds from source never check for updates. Pull the code and build it again.",
            )
            .into_any_element()),
            Installation::Flatpak => {
                let branch = if track == Track::Nightly {
                    "//nightly"
                } else {
                    ""
                };
                add(line(format!(
                    "Updates and track changes are managed by Flatpak. Use your software manager \
                     or flatpak update media.conduit.desktop{branch}, with the same installation \
                     scope (--user or --system) you installed with."
                ))
                .into_any_element())
            }
            Installation::Unknown => add(line(
                "Update using your original installation method, after closing conduit.",
            )
            .into_any_element()),
            _ => {}
        }

        let action =
            |button: Stateful<Div>, allowed: bool, act: fn(&mut Self, &mut Context<Self>)| {
                if !allowed {
                    return button.opacity(0.5).cursor_default();
                }
                button.on_press(cx.listener(move |this, _, _, cx| act(this, cx)))
            };
        let mut buttons = Vec::new();
        let label = if phase == Phase::Checking {
            "Checking…"
        } else {
            "Check for updates"
        };
        buttons.push(action(
            small_button("check-app", label),
            phase == Phase::Idle && !development,
            |this, cx| this.app.update(cx, |app, cx| app.check(cx)),
        ));
        let primary = |id, label| theme::small(theme::button(id, label));
        match phase {
            Phase::Idle if itself && app.release.is_some() => buttons.push(action(
                primary("download-app", "Download update"),
                compatible,
                |this, cx| this.app.update(cx, |app, cx| app.download(cx)),
            )),
            Phase::Downloading(_) => buttons.push(action(
                small_button("cancel-app", "Cancel download"),
                true,
                |this, cx| this.app.update(cx, |app, cx| app.cancel(cx)),
            )),
            Phase::Ready => buttons.push(action(
                primary("install-app", "Restart and update"),
                compatible && self.party.read(cx).status().is_none(),
                |this, cx| this.app.update(cx, |app, cx| app.install(cx)),
            )),
            _ => {}
        }
        add(div()
            .mt(px(4.))
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .children(buttons)
            .into_any_element());
        if phase == Phase::Installing {
            add(line("Installing update…").into_any_element());
        }
        if phase == Phase::Ready {
            add(line(
                "Ready to install. Leave any watch party before restarting, or keep using the \
                 app and update later.",
            )
            .into_any_element());
        }
        if let Some(at) = app.checked_at {
            let at = page::local_time(&at.to_string());
            add(note(format!("Last successful check {at}"), 12.).into_any_element());
        }
        if let Some(error) = &app.error {
            add(line(error.clone()).into_any_element());
        }
        card()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(parts)
    }

    fn set_track(&mut self, track: Track, cx: &mut Context<Self>) {
        self.nightly_prompt = false;
        self.app
            .update(cx, |app, cx| app.configure(track, app.enabled, cx));
    }

    fn connected_server(&self, cx: &mut Context<Self>) -> Div {
        let status = match &self.server {
            None => return card().p(px(20.)).child(line("Checking server version…")),
            Some(Err(error)) => {
                let legacy = error.contains("404") || error.to_lowercase().contains("not found");
                return card().p(px(20.)).child(line(if legacy {
                    "This server doesn't report its version."
                } else {
                    "Couldn't read server update status. Reconnect and try again."
                }));
            }
            Some(Ok(status)) => status,
        };
        let development = status.version == "development";
        let mut parts: Vec<AnyElement> = vec![
            facts([
                (
                    "Version",
                    if development {
                        "Development build".into()
                    } else {
                        status.version.clone().into()
                    },
                ),
                (
                    "Channel",
                    if status.track == "nightly" {
                        "Nightly".into()
                    } else {
                        "Stable".into()
                    },
                ),
                (
                    "Auto-check",
                    if status.enabled {
                        "On, every 12 hours".into()
                    } else {
                        "Off".into()
                    },
                ),
            ])
            .into_any_element(),
        ];
        let mut add = |part: AnyElement| parts.push(part);
        if let Some(release) = &status.release {
            add(line(format!("{} available", release.version)).into_any_element());
            add(if status.is_owner {
                self.release_actions(release, cx).into_any_element()
            } else {
                line("The server owner can install this update.").into_any_element()
            });
        } else if let Some(text) = status.availability() {
            add(line(text).into_any_element());
        }
        if status.api_level < API_LEVEL {
            add(line(
                "This server needs an update to support the current client API. Contact its owner.",
            )
            .into_any_element());
        }
        if let Some(error) = &status.error {
            add(line(error.clone()).into_any_element());
        }
        if let Some(at) = &status.checked_at {
            let at = page::local_time(at);
            add(note(format!("Last successful check {at}"), 12.).into_any_element());
        }
        if !status.enabled {
            let text = if development {
                "Development builds never check for updates."
            } else {
                "Checks are off on this server. Set CONDUIT_UPDATE_CHECKS=true in its deployment \
                 environment and redeploy (for Compose: docker compose up -d server)."
            };
            add(note(text, 14.).into_any_element());
        }
        if status.is_owner {
            let disabled = self.checking || !status.enabled;
            let label = if self.checking {
                "Checking…"
            } else {
                "Check for updates now"
            };
            let button = small_button("check-server", label).map(|button| {
                if disabled {
                    return button.opacity(0.5).cursor_default();
                }
                button.on_press(cx.listener(|this, _, _, cx| this.check(cx)))
            });
            add(div().mt(px(4.)).flex().child(button).into_any_element());
        }
        if let Some(release) = &status.release
            && self.instructions
            && status.is_owner
        {
            add(instructions(&release.version).into_any_element());
        }
        if let Some(error) = &self.check_error {
            add(line(error.clone()).into_any_element());
        }
        card()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(parts)
    }

    fn release_actions(&self, release: &Release, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(notes_link("release-notes", release.notes_url.clone()))
            .child(
                small_button("instructions", "Update instructions").on_press(cx.listener(
                    |this, _, _, cx| {
                        this.instructions = !this.instructions;
                        cx.notify();
                    },
                )),
            )
    }
}

/// Changes when there is something new to point out.
fn token(notices: &[Option<String>; 2]) -> String {
    let [app, server] = notices.each_ref().map(|n| n.as_deref().unwrap_or_default());
    format!("{app}|{server}")
}

fn notes_link(id: &'static str, url: String) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_size(px(14.))
        .font_weight(theme::MEDIUM)
        .text_color(theme::amber_300())
        .hover(|link| link.underline())
        .child("Release notes")
        .on_press(move |_, _, cx| {
            if url.starts_with("https://") {
                cx.open_url(&url);
            }
        })
}

fn nightly_prompt(cx: &mut Context<Updates>) -> Div {
    div()
        .p(px(16.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(theme::warning_400(), 0.3))
        .bg(alpha(theme::warning_400(), 0.05))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(line(
            "Nightly builds may break. Switching tracks changes future checks and does not \
             update your server.",
        ))
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(
                    theme::small(theme::button("use-nightly", "Use Nightly"))
                        .on_press(cx.listener(|this, _, _, cx| this.set_track(Track::Nightly, cx))),
                )
                .child(small_button("keep-stable", "Cancel").on_press(cx.listener(
                    |this, _, _, cx| {
                        this.nightly_prompt = false;
                        cx.notify();
                    },
                ))),
        )
}

fn download_progress(percent: u8) -> Div {
    let bar = div().h(px(4.)).rounded_full();
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(line(format!("Downloading · {percent}%")))
        .child(
            div().h(px(4.)).rounded_full().bg(theme::zinc_800()).child(
                bar.w(relative(f32::from(percent) / 100.))
                    .bg(theme::amber_400()),
            ),
        )
}

fn small_button(id: &'static str, label: &'static str) -> Stateful<Div> {
    theme::small(theme::secondary_button(id, label))
}

fn note(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size + 6.))
        .text_color(theme::zinc_400())
        .child(text.into())
}

fn line(text: impl Into<SharedString>) -> Div {
    note(text, 14.).text_color(theme::zinc_300())
}

/// Labels and values, one below the other.
fn facts<const N: usize>(rows: [(&'static str, SharedString); N]) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .children(rows.map(|(label, value)| {
            div()
                .flex()
                .gap(px(16.))
                .child(note(label, 14.).w(px(96.)).flex_none())
                .child(line(value).min_w_0().flex_1().text_color(theme::zinc_100()))
        }))
}

fn instructions(version: &str) -> Div {
    let command = |text: String| {
        div()
            .p(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_950())
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(theme::zinc_200())
            .child(text)
    };
    div()
        .mt(px(8.))
        .pt(px(16.))
        .border_t_1()
        .border_color(theme::zinc_800())
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(line(
            "Back up PostgreSQL and your configuration. Read the release notes for migration \
             requirements.",
        ))
        .child(line("In your deployment's .env, set"))
        .child(command(format!("CONDUIT_SERVER_VERSION={version}")))
        .child(line(
            "Keep the independent web pin unless compatibility requires its update.",
        ))
        .child(command(
            "docker compose pull server\ndocker compose up -d server".into(),
        ))
        .child(line(
            "Check health and the running version afterward. Startup runs database migrations. \
             Rolling back an incompatible migration may require restoring your backup. Source \
             installations follow the release's build instructions.",
        ))
}

impl Render for Updates {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dismiss = (self.count(cx) > 0).then(|| {
            theme::small(theme::ghost_button("dismiss-updates", "Dismiss notice"))
                .on_press(cx.listener(|this, _, _, cx| this.dismiss(cx)))
        });
        // The web app's `lg`.
        let wide = window.viewport_size().width >= px(1024.);
        let column = |block: Div| block.when(wide, |block| block.flex_1().min_w_0());
        let page = div()
            .id("updates-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(PADDING))
            .py(px(page::TOP))
            .child(page::header(
                "Updates",
                "Versions for this app and the server it connects to.",
                div().children(dismiss),
            ))
            .child(
                div()
                    .max_w(px(896.))
                    .flex()
                    .gap(px(16.))
                    .when(!wide, |columns| columns.flex_col())
                    .child(column(section("This app", "", div(), self.this_app(cx))))
                    .child(column(section(
                        "Connected server",
                        "",
                        div(),
                        self.connected_server(cx),
                    ))),
            );
        scrollbar("updates-scrollbar", &self.scroll, page, window, cx).size_full()
    }
}

/// Shown on every page while the server is too old.
pub fn outdated_banner(details: Stateful<Div>) -> Div {
    div()
        .flex_none()
        .px(px(20.))
        .py(px(8.))
        .flex()
        .gap(px(12.))
        .border_b_1()
        .border_color(alpha(theme::warning_400(), 0.2))
        .bg(alpha(theme::warning_400(), 0.1))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(theme::warning_100())
        .child("This server needs an update.")
        .child(
            details
                .cursor_pointer()
                .font_weight(theme::MEDIUM)
                .text_color(theme::warning_300())
                .hover(|link| link.underline())
                .child("View details"),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status(fields: serde_json::Value) -> ServerStatus {
        let mut status = json!({
            "version": "1.2.0", "track": "stable", "enabled": true, "apiLevel": 1, "isOwner": true
        });
        let fields = fields.as_object().unwrap().clone();
        status.as_object_mut().unwrap().extend(fields);
        serde_json::from_value(status).unwrap()
    }

    #[test]
    fn a_status_says_whether_there_is_an_update() {
        assert!(status(json!({})).is_pending());
        let checked = status(json!({ "checkedAt": "2026-12-01T10:00:00.000Z" }));
        assert!(!checked.is_pending() && checked.notice().is_none());
        assert_eq!(
            checked.availability(),
            Some("No newer release in this track.")
        );
        let release = json!({ "version": "1.3.0", "notesUrl": "https://example.com" });
        let update = status(json!({ "release": release }));
        assert_eq!(update.notice().as_deref(), Some("stable:1.3.0"));
        assert_eq!(status(json!({ "enabled": false })).availability(), None);
    }
}
