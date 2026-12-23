//! Which server to sign in to, and the dialog that changes it.

use crate::{
    api::{self, normalize_server_url},
    focus::{self, Press as _},
    input::{Kind, Submitted, TextField},
    menu::Dismiss,
    scrollbar::scrollbar,
    sign_in, store,
    theme::{self, alpha, icon},
    zoom::px,
};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, MouseButton, Render,
    ScrollHandle, SharedString, Stateful, Task, Window, div, prelude::*,
};

const CHOICE: &str = "server.json";

/// The server this build is for. Set like the web app's, when building.
fn default_server() -> String {
    option_env!("VITE_API_URL")
        .and_then(|url| normalize_server_url(url).ok())
        .unwrap_or_else(|| "http://localhost:3000".into())
}

/// The server chosen on this device.
pub fn chosen() -> String {
    store::read::<String>(CHOICE)
        .and_then(|url| normalize_server_url(&url).ok())
        .unwrap_or_else(default_server)
}

pub fn choose(server: &str) {
    if server == default_server() {
        store::remove(CHOICE);
    } else if let Err(error) = store::write(CHOICE, &server) {
        eprintln!("could not save the server: {error:#}");
    }
}

/// What the button below the sign-in form calls a server.
pub fn label(server: &str) -> SharedString {
    if server == default_server() {
        "Default server".into()
    } else {
        display_name(server).to_owned().into()
    }
}

/// The address without `https://`.
pub fn display_name(server: &str) -> &str {
    server.split_once("://").map_or(server, |(_, name)| name)
}

pub enum ServerEvent {
    /// The server answered.
    Chosen(String),
    Close,
}

pub struct ServerSelector {
    focus: FocusHandle,
    custom: bool,
    address: Entity<TextField>,
    /// The running check.
    check: Option<Task<()>>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl EventEmitter<ServerEvent> for ServerSelector {}

impl ServerSelector {
    pub fn new(current: &str, cx: &mut Context<Self>) -> Self {
        let custom = current != default_server();
        let address = cx.new(|cx| {
            let hint = "https://conduit.example.com";
            let mut field = TextField::new("Server address", hint, Kind::Text, cx);
            if custom {
                field.set_text(current, cx);
            }
            field
        });
        cx.subscribe(&address, |this, _, _: &Submitted, cx| this.connect(cx))
            .detach();
        Self {
            focus: cx.focus_handle(),
            custom,
            address,
            check: None,
            error: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn select(&mut self, custom: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.check.is_some() {
            return;
        }
        self.custom = custom;
        self.error = None;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.check.is_some() {
            return;
        }
        let server = if self.custom {
            self.address.read(cx).text().to_owned()
        } else {
            default_server()
        };
        self.error = None;
        self.check = Some(cx.spawn(async move |this, cx| {
            let result = api::check_server(server).await;
            let _ = this.update(cx, |this, cx| {
                this.check = None;
                match result {
                    Ok(server) => cx.emit(ServerEvent::Chosen(server)),
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.check.is_none() {
            cx.emit(ServerEvent::Close);
        }
    }

    fn choice(
        &self,
        custom: bool,
        title: &'static str,
        description: SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let checked = self.custom == custom;
        div()
            .id(title)
            .flex()
            .items_center()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(12.))
            .border_1()
            .cursor_pointer()
            .map(|choice| {
                if checked {
                    choice
                        .border_color(alpha(theme::amber_400(), 0.5))
                        .bg(alpha(theme::amber_400(), 0.07))
                } else {
                    choice
                        .border_color(theme::zinc_800())
                        .bg(alpha(theme::zinc_950(), 0.4))
                        .hover(|choice| choice.border_color(theme::zinc_700()))
                }
            })
            .on_press(cx.listener(move |this, _, window, cx| this.select(custom, window, cx)))
            .child(
                div()
                    .size(px(20.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(theme::zinc_700())
                    .when(checked, |circle| {
                        circle
                            .border_color(theme::amber_400())
                            .bg(theme::amber_400())
                            .child(icon("check", px(13.)).text_color(theme::zinc_950()))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_200())
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme::zinc_500())
                            .child(description),
                    ),
            )
    }
}

impl Focusable for ServerSelector {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.custom {
            self.address.focus_handle(cx)
        } else {
            self.focus.clone()
        }
    }
}

impl Render for ServerSelector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        let busy = self.check.is_some();
        let back = div().mb(px(24.)).flex().child(
            div()
                .id("back")
                .group("back")
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(theme::MEDIUM)
                .text_color(theme::zinc_400())
                .hover(|back| back.text_color(theme::zinc_200()))
                .on_press(cx.listener(|this, _, _, cx| this.close(cx)))
                .child(
                    icon("arrow-left", px(14.))
                        .text_color(theme::zinc_400())
                        .group_hover("back", |icon| icon.text_color(theme::zinc_200())),
                )
                .child("Back to sign in"),
        );
        let heading = div()
            .mb(px(28.))
            .child(
                div()
                    .mb(px(16.))
                    .size(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(alpha(theme::amber_400(), 0.2))
                    .bg(alpha(theme::amber_400(), 0.1))
                    .child(icon("earth", px(21.)).text_color(theme::amber_300())),
            )
            .child(sign_in::heading("Choose your server"))
            .child(sign_in::subheading(
                "Use conduit's default service or connect directly to a self-hosted instance. \
                 Your choice stays on this device.",
            ));
        let default = default_server();
        let choices = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.choice(
                false,
                "Default server",
                display_name(&default).to_owned().into(),
                cx,
            ))
            .child(self.choice(
                true,
                "Self-hosted server",
                "Connect with an address provided by your administrator.".into(),
                cx,
            ));
        let address = self.custom.then(|| {
            div().mt(px(20.)).child(self.address.clone()).child(
                div()
                    .mt(px(8.))
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(theme::zinc_500())
                    .child("Include https://. Local development servers may use http://."),
            )
        });
        let error = self.error.clone();
        let label = match (busy, self.custom) {
            (true, _) => "Checking server…",
            (false, true) => "Connect to server",
            (false, false) => "Use default server",
        };
        let dialog = div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(464.))
            .rounded(px(16.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_900())
            .shadow_2xl()
            .child(
                div()
                    .p(px(32.))
                    .child(back)
                    .child(heading)
                    .child(choices)
                    .children(address)
                    .children(error.map(|error| {
                        let message = sign_in::message(error, false);
                        div().mt(px(20.)).child(message)
                    })),
            )
            .child(
                div()
                    .px(px(32.))
                    .py(px(16.))
                    .rounded_b(px(15.))
                    .border_t_1()
                    .border_color(theme::zinc_800())
                    .bg(alpha(theme::zinc_950(), 0.4))
                    .child(
                        theme::button("connect", label)
                            .h(px(44.))
                            .w_full()
                            .when(busy, |button| button.opacity(0.5).cursor_default())
                            .on_press(cx.listener(|this, _, _, cx| this.connect(cx))),
                    ),
            );
        // Scrolls when the window is shorter than the dialog.
        let page = div()
            .id("server-selector")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .min_h_full()
                    .px(px(20.))
                    .py(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.close(cx)),
                    )
                    .child(dialog),
            );
        scrollbar("server-selector-scrollbar", &self.scroll, page, window, cx)
            .size_full()
            .bg(alpha(theme::zinc_950(), 0.8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_named_without_the_scheme() {
        assert_eq!(label(&default_server()), "Default server");
        assert_eq!(label("https://tv.example:8443/x"), "tv.example:8443/x");
    }
}
