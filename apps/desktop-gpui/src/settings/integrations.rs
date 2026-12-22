//! Trakt, Simkl and MDBList. Follows `IntegrationsSettings` in the web app.

use super::{SettingsEvent, SettingsPage, info_row, labeled, sections, titled};
use crate::{
    api::{Api, DeviceSignIn, Integration, IntegrationAuth, SignInStatus},
    input::{Kind, Submitted, TextField},
    profiles::is_web_address,
    theme,
};
use anyhow::Result;
use gpui::{
    AsyncApp, Context, Div, Entity, Focusable as _, IntoElement, Render, SharedString, Task,
    WeakEntity, Window, div, prelude::*, px,
};
use std::time::{Duration, Instant};

const EXPIRED: &str = "The code expired. Connect again to get a new one.";

pub struct Integrations {
    api: Api,
    page: WeakEntity<SettingsPage>,
    profile: String,
    /// `None` until the server answers.
    services: Option<Vec<Service>>,
    error: Option<SharedString>,
    /// Asks again while a first sync is running.
    refresh: Option<Task<()>>,
}

struct Service {
    integration: Integration,
    connecting: Connecting,
    pending: bool,
    error: Option<SharedString>,
}

enum Connecting {
    No,
    /// The service shows a page to type this code on.
    Code(
        DeviceSignIn,
        #[allow(dead_code, reason = "stops when dropped")] Task<()>,
    ),
    Key(Entity<TextField>),
}

impl Integrations {
    pub fn new(
        api: Api,
        page: WeakEntity<SettingsPage>,
        profile: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let integrations = Self {
            api,
            page,
            profile,
            services: None,
            error: None,
            refresh: None,
        };
        integrations.load(cx).detach();
        integrations
    }

    fn load(&self, cx: &mut Context<Self>) -> Task<()> {
        let (api, profile) = (self.api.clone(), self.profile.clone());
        cx.spawn(async move |this, cx| {
            let result = api.integrations(&profile).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(integrations) => this.show(integrations, cx),
                Err(error) => {
                    this.error = Some(format!("{error:#}").into());
                    cx.notify();
                }
            });
        })
    }

    fn show(&mut self, integrations: Vec<Integration>, cx: &mut Context<Self>) {
        self.error = None;
        let mut old = self.services.take().unwrap_or_default();
        let mut synced = false;
        let services = integrations.into_iter().map(|integration| {
            let place = old.iter().position(|s| s.integration.id == integration.id);
            let Some(mut service) = place.map(|place| old.swap_remove(place)) else {
                return Service {
                    integration,
                    connecting: Connecting::No,
                    pending: false,
                    error: None,
                };
            };
            synced |= integration.synced_at() != service.integration.synced_at();
            if integration.connection.is_some() {
                service.connecting = Connecting::No;
            }
            service.integration = integration;
            service
        });
        let services: Vec<_> = services.collect();
        let syncing = services.iter().any(|service| service.integration.syncing());
        self.refresh = syncing.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let Ok(load) = this.update(cx, |this, cx| this.load(cx)) else {
                    return;
                };
                load.await;
            })
        });
        self.services = Some(services);
        if synced {
            let _ = self.page.update(cx, |_, cx| cx.emit(SettingsEvent::Synced));
        }
        cx.notify();
    }

    fn service(&mut self, id: &str) -> Option<&mut Service> {
        let mut services = self.services.iter_mut().flatten();
        services.find(|service| service.integration.id == id)
    }

    /// Runs a request for a service, then shows what the server has. `done`
    /// gets the answer first.
    fn run<T: 'static>(
        &mut self,
        id: &str,
        request: impl Future<Output = Result<T>> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service(id) else {
            return;
        };
        if std::mem::replace(&mut service.pending, true) {
            return;
        }
        service.error = None;
        cx.notify();
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(service) = this.service(&id) {
                    service.pending = false;
                    service.error = result.as_ref().err().map(|e| format!("{e:#}").into());
                }
                if let Ok(answer) = result {
                    done(this, answer, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn connect(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(service) = self.service(id) else {
            return;
        };
        let provider = id.to_owned();
        if service.integration.auth == IntegrationAuth::ApiKey {
            let hint = "API key from mdblist.com/preferences";
            let key = cx.new(|cx| TextField::new("", hint, Kind::Password, cx).compact());
            cx.subscribe(&key, move |this, _, _: &Submitted, cx| {
                this.save_key(&provider, cx)
            })
            .detach();
            cx.observe(&key, |_, _, cx| cx.notify()).detach();
            window.focus(&key.focus_handle(cx), cx);
            service.connecting = Connecting::Key(key);
            service.error = None;
            cx.notify();
            return;
        }
        let (api, profile) = (self.api.clone(), self.profile.clone());
        let request = {
            let provider = provider.clone();
            async move { api.start_device_sign_in(&profile, &provider).await }
        };
        let done = move |this: &mut Self, sign_in: DeviceSignIn, cx: &mut Context<Self>| {
            let (api, profile) = (this.api.clone(), this.profile.clone());
            let (id, wanted) = (provider.clone(), sign_in.clone());
            let waiting = cx.spawn(async move |this, cx| {
                let result = wait_for_approval(&api, &profile, &id, &wanted, cx).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(service) = this.service(&id) {
                        service.error = result.err();
                        if service.error.is_some() {
                            service.connecting = Connecting::No;
                        }
                    }
                    // The code stays until the connection shows up.
                    this.load(cx).detach();
                    cx.notify();
                });
            });
            if let Some(service) = this.service(&provider) {
                service.connecting = Connecting::Code(sign_in, waiting);
            }
        };
        self.run(id, request, done, cx);
    }

    fn save_key(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(Connecting::Key(key)) = self.service(id).map(|service| &service.connecting) else {
            return;
        };
        let key = key.read(cx).text().trim().to_owned();
        if key.is_empty() {
            return;
        }
        let (api, profile, provider) = (self.api.clone(), self.profile.clone(), id.to_owned());
        let request = async move { api.connect_api_key(&profile, &provider, &key).await };
        self.run(id, request, |this, _, cx| this.load(cx).detach(), cx);
    }

    fn sync(&mut self, id: &str, cx: &mut Context<Self>) {
        let (api, profile, provider) = (self.api.clone(), self.profile.clone(), id.to_owned());
        let request = async move { api.sync_integration(&profile, &provider).await };
        self.run(
            id,
            request,
            |this, services, cx| this.show(services, cx),
            cx,
        );
    }

    fn disconnect(&mut self, id: &str, cx: &mut Context<Self>) {
        let (api, profile, provider) = (self.api.clone(), self.profile.clone(), id.to_owned());
        let request = async move { api.disconnect_integration(&profile, &provider).await };
        self.run(id, request, |this, _, cx| this.load(cx).detach(), cx);
    }

    fn row(&self, index: usize, service: &Service, cx: &mut Context<Self>) -> Div {
        let Service {
            integration,
            connecting,
            pending,
            error,
        } = service;
        let id = integration.id.clone();
        let connection = integration.connection.as_ref();
        let error = error
            .clone()
            .or_else(|| connection?.last_error.clone().map(Into::into));
        let button = |button: gpui::Stateful<Div>, enabled: bool| {
            theme::small(button).when(!enabled, |button| button.opacity(0.5).cursor_default())
        };
        let buttons = div().flex().flex_none().gap(px(8.));
        let buttons = if connection.is_some() {
            let (sync, disconnect) = (id.clone(), id.clone());
            buttons
                .child(
                    button(
                        theme::secondary_button(("sync", index), "Sync now"),
                        !pending,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.sync(&sync, cx))),
                )
                .child(
                    button(
                        theme::ghost_button(("disconnect", index), "Disconnect"),
                        !pending,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.disconnect(&disconnect, cx))),
                )
        } else if let Connecting::No = connecting {
            let (id, available) = (id.clone(), integration.available);
            buttons.child(
                button(
                    theme::button(("connect", index), "Connect"),
                    available && !pending,
                )
                .when(available, |button| {
                    button.on_click(
                        cx.listener(move |this, _, window, cx| this.connect(&id, window, cx)),
                    )
                }),
            )
        } else {
            let id = id.clone();
            buttons.child(
                button(theme::ghost_button(("cancel", index), "Cancel"), true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if let Some(service) = this.service(&id) {
                            service.connecting = Connecting::No;
                        }
                        cx.notify();
                    }),
                ),
            )
        };
        let text = labeled(integration.name.clone(), status(integration), 4.)
            .flex_1()
            .children(error.map(|error| {
                div()
                    .mt(px(4.))
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(theme::red_300())
                    .child(error)
            }));
        div()
            .p(px(20.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(text)
                    .child(buttons),
            )
            .children(match connecting {
                _ if connection.is_some() => None,
                Connecting::No => None,
                Connecting::Code(sign_in, _) => Some(code(sign_in)),
                Connecting::Key(key) => {
                    let ready = !pending && !key.read(cx).text().trim().is_empty();
                    let save = theme::button(("save-key", index), "Save")
                        .when(!ready, |button| button.opacity(0.5).cursor_default())
                        .on_click(cx.listener(move |this, _, _, cx| this.save_key(&id, cx)));
                    Some(
                        div()
                            .mt(px(16.))
                            .flex()
                            .gap(px(8.))
                            .child(div().w(px(384.)).child(key.clone()))
                            .child(save),
                    )
                }
            })
    }
}

/// Asks until the code is approved, as often as the service allows. The error
/// is what to tell the user.
async fn wait_for_approval(
    api: &Api,
    profile: &str,
    provider: &str,
    sign_in: &DeviceSignIn,
    cx: &AsyncApp,
) -> Result<(), SharedString> {
    let end = Instant::now() + Duration::from_secs(sign_in.expires_in);
    let mut wait = Duration::from_secs(sign_in.interval.max(1));
    loop {
        cx.background_executor().timer(wait).await;
        if Instant::now() > end {
            return Err(EXPIRED.into());
        }
        let status = api.poll_device_sign_in(profile, provider, &sign_in.handle);
        match status.await.map_err(|error| format!("{error:#}"))? {
            SignInStatus::Authorized => return Ok(()),
            SignInStatus::Pending => {}
            SignInStatus::SlowDown => wait += Duration::from_secs(5),
            SignInStatus::Expired => return Err(EXPIRED.into()),
            SignInStatus::Denied => return Err("Access was denied.".into()),
        }
    }
}

fn status(integration: &Integration) -> String {
    let Some(connection) = &integration.connection else {
        return match integration.id.as_str() {
            _ if integration.available => {
                "Scrobbles playback and syncs history, watchlist, and Continue Watching.".into()
            }
            "trakt" => "Set TRAKT_CLIENT_ID on the server to enable Trakt.".into(),
            "simkl" => "Set SIMKL_CLIENT_ID on the server to enable Simkl.".into(),
            _ => String::new(),
        };
    };
    let name = &connection.account_name;
    match (&connection.last_synced_at, &connection.last_error) {
        (Some(at), _) => format!("{name} · synced {}", local_time(at)),
        (None, Some(_)) => name.clone(),
        (None, None) => format!("{name} · syncing"),
    }
}

fn local_time(at: &str) -> String {
    let Ok(at) = at.parse::<jiff::Timestamp>() else {
        return at.to_owned();
    };
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    at.strftime("%b %-d, %Y, %-I:%M %p").to_string()
}

fn code(sign_in: &DeviceSignIn) -> Div {
    let url = sign_in.verification_url.clone();
    let shown = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    let link = div()
        .id("verification-link")
        .cursor_pointer()
        .text_color(theme::amber_300())
        .hover(|link| link.underline())
        .child(shown.to_owned())
        .on_click(move |_, _, cx| {
            if is_web_address(&url) {
                cx.open_url(&url);
            }
        });
    let code = div()
        .font_weight(theme::SEMIBOLD)
        .text_color(theme::white())
        .child(sign_in.user_code.clone());
    div()
        .mt(px(16.))
        .flex()
        .gap(px(4.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(theme::zinc_300())
        .child("Enter")
        .child(code)
        .child("at")
        .child(link)
}

impl Render for Integrations {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = Vec::new();
        if let Some(error) = &self.error {
            let error = div()
                .p(px(20.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(theme::red_300())
                .child(error.clone());
            rows.push(error);
        }
        for (index, service) in self.services.iter().flatten().enumerate() {
            rows.push(self.row(index, service, cx));
        }
        let addons = info_row(
            "link-horizontal",
            "Stremio add-ons",
            "conduit uses the add-ons installed for your active profile directly.",
        );
        sections([titled("Tracking", rows), titled("Add-ons", [addons])])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_status_says_what_is_going_on() {
        let read = |available, connection| {
            let integration: Integration = serde_json::from_value(json!({
                "id": "trakt",
                "name": "Trakt",
                "auth": "device",
                "available": available,
                "connection": connection,
            }))
            .unwrap();
            (status(&integration), integration.syncing())
        };
        let missing = read(false, json!(null));
        assert!(missing.0.contains("TRAKT_CLIENT_ID") && !missing.1);
        let connection = |synced, error| {
            read(
                true,
                json!({ "accountName": "sam", "lastSyncedAt": synced, "lastError": error }),
            )
        };
        assert_eq!(connection(None, None), ("sam · syncing".into(), true));
        assert_eq!(connection(None, Some("Failed")), ("sam".into(), false));
        let synced = connection(Some("2026-12-20T10:00:00.000Z"), None);
        assert!(synced.0.starts_with("sam · synced Dec ") && !synced.1);
    }
}
