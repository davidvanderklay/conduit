//! Signing in, creating an account and recovering one. Follows `AuthScreen` in
//! `apps/web/src/app.tsx`.

use crate::{
    api::{self, Api, AuthConfig, Session},
    browser_sign_in::BrowserSignIn,
    focus::Press as _,
    input::{Kind, Submitted, TextField},
    scrollbar::scrollbar,
    server::{self, ServerEvent, ServerSelector},
    theme::{self, alpha},
    zoom::px,
};
use anyhow::Result;
use gpui::{
    App, Bounds, BoxShadow, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle,
    Focusable, HighlightStyle, IntoElement, Render, Rgba, ScrollHandle, SharedString, StyledText,
    Task, Window, canvas, div, fill, point, prelude::*, size,
};

enum Mode {
    SignIn,
    Register,
    Recover,
    /// The account exists and these codes are shown this once.
    Codes(Session, Vec<String>),
}

/// How the server lets people in, once it has answered.
enum Config {
    Loading,
    Failed(SharedString),
    Ready(AuthConfig),
}

#[derive(Clone, Copy, PartialEq)]
enum Pending {
    Form,
    Browser,
}

enum Done {
    SignedIn(Session),
    Registered(Session, Vec<String>),
    Recovered,
}

pub struct SignIn {
    server: String,
    config: Config,
    /// Asks for `config`. Replacing it cancels the previous request.
    loading: Task<()>,
    mode: Mode,
    email: Entity<TextField>,
    password: Entity<TextField>,
    recovery_code: Entity<TextField>,
    setup_token: Entity<TextField>,
    pending: Option<Pending>,
    /// The running request. Replacing it cancels the previous one.
    request: Task<()>,
    /// What to tell, and whether it is good news.
    message: Option<(SharedString, bool)>,
    selector: Option<Entity<ServerSelector>>,
    scroll: ScrollHandle,
}

impl EventEmitter<Session> for SignIn {}

impl SignIn {
    pub fn new(error: Option<SharedString>, window: &Window, cx: &mut Context<Self>) -> Self {
        let mut field = |label: &'static str, placeholder: &'static str, kind| {
            let field = cx.new(|cx| TextField::new(label, placeholder, kind, cx));
            cx.subscribe_in(&field, window, |this, _, _: &Submitted, window, cx| {
                this.submit(window, cx)
            })
            .detach();
            field
        };
        let token_hint = "Enter the token from the server operator";
        let mut this = Self {
            server: server::chosen(),
            config: Config::Loading,
            loading: Task::ready(()),
            mode: Mode::SignIn,
            email: field("Email address", "you@example.com", Kind::Text),
            password: field("Password", "", Kind::Password),
            recovery_code: field("Recovery code", "XXXX-XXXX-XXXX-XXXX", Kind::Text),
            setup_token: field("Setup token", token_hint, Kind::Password),
            pending: None,
            request: Task::ready(()),
            message: error.map(|error| (error, false)),
            selector: None,
            scroll: ScrollHandle::new(),
        };
        this.show(Mode::SignIn, cx);
        this.load_config(cx);
        this
    }

    fn load_config(&mut self, cx: &mut Context<Self>) {
        self.config = Config::Loading;
        let server = self.server.clone();
        self.loading = cx.spawn(async move |this, cx| {
            let config = api::auth_config(server).await;
            let _ = this.update(cx, |this, cx| {
                this.config = match config {
                    Ok(config) => Config::Ready(config),
                    Err(error) => Config::Failed(error.to_string().into()),
                };
                cx.notify();
            });
        });
        cx.notify();
    }

    fn config(&self) -> Option<&AuthConfig> {
        match &self.config {
            Config::Ready(config) => Some(config),
            _ => None,
        }
    }

    fn needs_owner(&self) -> bool {
        self.config().is_some_and(|config| config.needs_owner)
    }

    fn needs_token(&self) -> bool {
        self.needs_owner()
            && self
                .config()
                .is_some_and(|config| config.bootstrap_mode == "setup-token")
    }

    fn show(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let (label, hint) = match mode {
            Mode::SignIn => ("Password", "Enter your password"),
            Mode::Recover => ("New password", "At least 8 characters"),
            _ => ("Password", "At least 8 characters"),
        };
        self.password
            .update(cx, |field, cx| field.set_label(label, hint, cx));
        self.mode = mode;
        cx.notify();
    }

    /// Follows one of the links between the forms.
    fn switch(&mut self, mode: Mode, cx: &mut Context<Self>) {
        // An account that is being made must still show its codes.
        if self.pending == Some(Pending::Form) {
            return;
        }
        // The old password is of no use for choosing a new one.
        if matches!(mode, Mode::Recover) || matches!(self.mode, Mode::Recover) {
            self.password.update(cx, |field, cx| field.set_text("", cx));
        }
        self.message = None;
        self.show(mode, cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending == Some(Pending::Form) || self.config().is_none() {
            return;
        }
        let mut fields = vec![&self.email];
        match self.mode {
            Mode::SignIn => fields.push(&self.password),
            Mode::Recover => fields.extend([&self.recovery_code, &self.password]),
            Mode::Register => {
                fields.push(&self.password);
                if self.needs_token() {
                    fields.push(&self.setup_token);
                }
            }
            Mode::Codes(..) => return,
        }
        if !TextField::filled(fields, window, cx) {
            return;
        }
        let text = |field: &Entity<TextField>| field.read(cx).text().to_owned();
        let server = self.server.clone();
        let (email, password) = (text(&self.email).trim().to_owned(), text(&self.password));
        let code = text(&self.recovery_code).trim().to_owned();
        let token = self.needs_token().then(|| text(&self.setup_token));
        let (registering, recovering) = (
            matches!(self.mode, Mode::Register),
            matches!(self.mode, Mode::Recover),
        );
        self.begin(Pending::Form, cx);
        self.request = cx.spawn(async move |this, cx| {
            let result = async {
                if recovering {
                    api::recover(server, email, code, password).await?;
                    return Ok(Done::Recovered);
                }
                if !registering {
                    let session = api::sign_in(server, email, password).await?;
                    return Ok(Done::SignedIn(session));
                }
                let session = api::register(server, email, password, token).await?;
                // The account exists by now. Settings can make codes later.
                let codes = Api::new(session.clone()).new_recovery_codes().await;
                Ok(match codes {
                    Ok(codes) => Done::Registered(session, codes),
                    Err(_) => Done::SignedIn(session),
                })
            }
            .await;
            let _ = this.update(cx, |this, cx| this.end(result, cx));
        });
    }

    /// Clicking again while waiting starts over, in case the tab was closed.
    fn sign_in_with_browser(&mut self, cx: &mut Context<Self>) {
        if self.pending == Some(Pending::Form) {
            return;
        }
        let server = self.server.clone();
        self.begin(Pending::Browser, cx);
        self.request = cx.spawn(async move |this, cx| {
            let result = async {
                let waiting = BrowserSignIn::start(server).await?;
                cx.update(|cx| cx.open_url(&waiting.url));
                Ok(Done::SignedIn(waiting.finish().await?))
            }
            .await;
            let _ = this.update(cx, |this, cx| this.end(result, cx));
        });
    }

    fn begin(&mut self, pending: Pending, cx: &mut Context<Self>) {
        self.pending = Some(pending);
        self.message = None;
        cx.notify();
    }

    fn end(&mut self, result: Result<Done>, cx: &mut Context<Self>) {
        self.pending = None;
        match result {
            Ok(Done::SignedIn(session)) => cx.emit(session),
            Ok(Done::Registered(session, codes)) => self.show(Mode::Codes(session, codes), cx),
            Ok(Done::Recovered) => {
                self.switch(Mode::SignIn, cx);
                self.message = Some(("Password reset. You can sign in now.".into(), true));
            }
            Err(error) => self.message = Some((error.to_string().into(), false)),
        }
        cx.notify();
    }

    fn select_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selector = cx.new(|cx| ServerSelector::new(&self.server, cx));
        cx.subscribe_in(&selector, window, |this, _, event, window, cx| {
            this.selector = None;
            window.focus(&this.focus_handle(cx), cx);
            if let ServerEvent::Chosen(server) = event
                && *server != this.server
            {
                server::choose(server);
                *this = Self::new(None, window, cx);
                window.focus(&this.focus_handle(cx), cx);
            }
            cx.notify();
        })
        .detach();
        window.focus(&selector.focus_handle(cx), cx);
        self.selector = Some(selector);
        cx.notify();
    }

    fn provider(&self, cx: &mut Context<Self>) -> Option<Div> {
        let provider = &self.config()?.oidc;
        if !provider.enabled {
            return None;
        }
        let label: SharedString = if self.pending == Some(Pending::Browser) {
            "Finish signing in in your browser…".into()
        } else {
            provider.display_name.clone().into()
        };
        let line = || div().h(px(1.)).flex_1().bg(theme::zinc_800());
        let button = theme::light_button("browser-sign-in")
            .h(px(44.))
            .w_full()
            .when(provider.provider == "google", |button| {
                button.child(theme::google_mark(px(18.)))
            })
            .child(label)
            .on_press(cx.listener(|this, _, _, cx| this.sign_in_with_browser(cx)));
        Some(
            div().child(button).child(
                div()
                    .my(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_500())
                    .child(line())
                    .child("OR CONTINUE WITH EMAIL")
                    .child(line()),
            ),
        )
    }

    fn form(&self, cx: &mut Context<Self>) -> Div {
        let (registering, recovering) = (
            matches!(self.mode, Mode::Register),
            matches!(self.mode, Mode::Recover),
        );
        let ready = self.config().is_some();
        let busy = self.pending == Some(Pending::Form);
        let use_code = (!registering && !recovering).then(|| {
            div()
                .mt(px(8.))
                .h(px(16.))
                .flex()
                .justify_end()
                .text_size(px(12.))
                .line_height(px(16.))
                .when(ready, |row| {
                    row.child(
                        div()
                            .id("use-recovery-code")
                            .cursor_pointer()
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_400())
                            .hover(|link| link.text_color(theme::amber_300()))
                            .on_press(cx.listener(|this, _, _, cx| this.switch(Mode::Recover, cx)))
                            .child("Use recovery code"),
                    )
                })
        });
        let note = registering.then(|| {
            div()
                .px(px(12.))
                .py(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(theme::zinc_800())
                .bg(alpha(theme::zinc_950(), 0.6))
                .text_size(px(12.))
                .line_height(px(20.))
                .text_color(theme::zinc_400())
                .child("No personal name required. Profiles remain separate from your account.")
        });
        let label = match (&self.mode, busy) {
            (Mode::Recover, true) => "Resetting…",
            (Mode::Recover, false) => "Reset password",
            (_, true) => "Working…",
            (Mode::Register, false) => "Create account",
            (_, false) => "Sign in",
        };
        let button = theme::button("submit", label)
            .h(px(44.))
            .w_full()
            .when(busy || !ready, |button| {
                button.opacity(0.5).cursor_default()
            })
            .on_press(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let back = recovering.then(|| {
            div().flex().justify_center().child(
                div()
                    .id("back-to-sign-in")
                    .cursor_pointer()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_400())
                    .hover(|link| link.text_color(theme::white()))
                    .on_press(cx.listener(|this, _, _, cx| this.switch(Mode::SignIn, cx)))
                    .child("Back to sign in"),
            )
        });
        let code = recovering.then(|| self.recovery_code.clone());
        let token = (registering && self.needs_token()).then(|| self.setup_token.clone());
        let notice = self.message.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(self.email.clone())
            .children(code)
            .child(div().child(self.password.clone()).children(use_code))
            .children(token)
            .children(note)
            .children(notice.map(|(text, success)| message(text, success)))
            .child(button)
            .children(back)
    }

    fn content(&self, cx: &mut Context<Self>) -> Div {
        let content = div().p(px(32.));
        let (title, description) = match &self.mode {
            Mode::Codes(session, codes) => {
                return content.child(recovery_codes(session.clone(), codes, cx));
            }
            Mode::Recover => (
                "Recover your account",
                "Enter one of the recovery codes you saved.",
            ),
            Mode::Register => (
                if self.needs_owner() {
                    "Set up conduit"
                } else {
                    "Create your account"
                },
                "Create a private account for this conduit instance.",
            ),
            Mode::SignIn => ("Welcome back", "Sign in to continue to your household."),
        };
        let provider = if matches!(self.mode, Mode::Recover) {
            None
        } else {
            self.provider(cx)
        };
        content
            .child(
                div()
                    .mb(px(28.))
                    .text_center()
                    .child(heading(title))
                    .child(subheading(description)),
            )
            .children(provider)
            .child(self.form(cx))
    }

    /// What stands below the form, inside the card.
    fn footers(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let footer = || {
            div()
                .px(px(24.))
                .py(px(16.))
                .flex()
                .justify_center()
                .border_t_1()
                .border_color(theme::zinc_800())
                .bg(alpha(theme::zinc_950(), 0.4))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(theme::zinc_400())
        };
        let config = match &self.config {
            Config::Loading => {
                return vec![
                    footer()
                        .py(px(12.))
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(theme::warning_300())
                        .child(dot(theme::warning_400()))
                        .child("Waking server…"),
                ];
            }
            Config::Failed(error) => {
                return vec![
                    footer()
                        .py(px(12.))
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .border_color(alpha(theme::red_950(), 0.8))
                        .bg(alpha(theme::red_950(), 0.2))
                        .text_center()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(theme::red_300())
                        .child(div().max_w_full().child(error.clone()))
                        .child(
                            div()
                                .id("retry")
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .font_weight(theme::MEDIUM)
                                .text_color(theme::amber_300())
                                .hover(|button| button.bg(alpha(theme::red_950(), 0.4)))
                                .on_press(cx.listener(|this, _, _, cx| this.load_config(cx)))
                                .child("Retry"),
                        ),
                ];
            }
            Config::Ready(config) => config,
        };
        let mut footers = Vec::new();
        if config.needs_owner && config.bootstrap_mode == "manual" {
            let (before, command) = (
                "The server operator must create the first owner with ",
                "conduit admin create-owner",
            );
            let bright = HighlightStyle {
                color: Some(theme::zinc_300().into()),
                ..Default::default()
            };
            let note = StyledText::new(format!("{before}{command}."))
                .with_highlights([(before.len()..before.len() + command.len(), bright)]);
            footers.push(footer().text_center().child(div().min_w_0().child(note)));
        }
        let registering = match self.mode {
            Mode::SignIn => false,
            Mode::Register => true,
            _ => return footers,
        };
        if config.local_registration {
            let (question, answer) = match (registering, config.needs_owner) {
                (true, _) => ("Already have an account?", "Sign in"),
                (false, true) => ("New to this instance?", "Set up this instance"),
                (false, false) => ("New to this instance?", "Create a local account"),
            };
            footers.push(
                footer().gap(px(4.)).child(question).child(
                    div()
                        .id("switch-mode")
                        .cursor_pointer()
                        .font_weight(theme::MEDIUM)
                        .text_color(theme::zinc_200())
                        .hover(|link| link.text_color(theme::amber_300()))
                        .on_press(cx.listener(move |this, _, _, cx| {
                            let mode = if registering {
                                Mode::SignIn
                            } else {
                                Mode::Register
                            };
                            this.switch(mode, cx);
                        }))
                        .child(answer),
                ),
            );
        }
        footers
    }

    fn server_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let color = match self.config {
            Config::Loading => theme::warning_400(),
            Config::Failed(_) => theme::red_400(),
            Config::Ready(_) => theme::emerald_400(),
        };
        let glow = BoxShadow {
            color: alpha(color, 0.5).into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(8.),
            spread_radius: px(0.),
            inset: false,
        };
        div()
            .id("change-server")
            .max_w_full()
            .px(px(12.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded_full()
            .border_1()
            .border_color(theme::zinc_800())
            .bg(alpha(theme::zinc_900(), 0.6))
            .cursor_pointer()
            .hover(|button| {
                button
                    .border_color(theme::zinc_700())
                    .text_color(theme::zinc_300())
            })
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(theme::zinc_400())
            .on_press(cx.listener(|this, _, window, cx| this.select_server(window, cx)))
            .child(dot(color).shadow(vec![glow]))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(server::label(&self.server)),
            )
            .child(div().text_color(theme::zinc_600()).child("·"))
            .child(
                div()
                    .flex_none()
                    .font_weight(theme::MEDIUM)
                    .child("Change server"),
            )
    }
}

fn dot(color: Rgba) -> Div {
    div().size(px(6.)).flex_none().rounded_full().bg(color)
}

pub fn heading(text: &'static str) -> Div {
    div()
        .text_size(px(24.))
        .line_height(px(32.))
        .font_weight(theme::SEMIBOLD)
        .child(text)
}

pub fn subheading(text: &'static str) -> Div {
    div()
        .mt(px(8.))
        .text_size(px(14.))
        .line_height(px(24.))
        .text_color(theme::zinc_400())
        .child(text)
}

/// How a request ended.
pub fn message(text: SharedString, success: bool) -> Div {
    let (border, fill, color) = if success {
        (
            theme::emerald_900(),
            theme::emerald_950(),
            theme::emerald_300(),
        )
    } else {
        (theme::red_900(), theme::red_950(), theme::red_300())
    };
    div()
        .px(px(12.))
        .py(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(alpha(border, 0.7))
        .bg(alpha(fill, 0.4))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(color)
        .child(text)
}

fn recovery_codes(session: Session, codes: &[String], cx: &mut Context<SignIn>) -> Div {
    let copied = codes.join("\n");
    let codes = codes.chunks(2).map(|pair| {
        let codes = pair.iter().cloned().map(|code| div().flex_1().child(code));
        div().flex().gap(px(8.)).children(codes)
    });
    div()
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(theme::SEMIBOLD)
                .child("Save your recovery codes"),
        )
        .child(
            div()
                .mt(px(8.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(theme::zinc_400())
                .child(
                    "Each code can reset your password once. conduit cannot email you a reset link.",
                ),
        )
        .child(
            div()
                .mt(px(16.))
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(12.))
                .bg(theme::zinc_950())
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme::amber_300())
                .children(codes),
        )
        .child(
            div()
                .mt(px(16.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme::zinc_400())
                .child(
                    "Recovery codes protect account access. Frequent profile exports separately \
                     protect your library and watch history if the account cannot be recovered.",
                ),
        )
        .child(
            theme::secondary_button("copy-codes", "Copy codes")
                .mt(px(16.))
                .w_full()
                .on_press(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                }),
        )
        .child(
            theme::button("codes-saved", "I saved them")
                .mt(px(12.))
                .w_full()
                .on_press(cx.listener(move |_, _, _, cx| cx.emit(session.clone()))),
        )
}

/// A glow at the top and a grid one can hardly see.
fn backdrop() -> Div {
    const GLOW: f32 = 544.;
    const TILE: f32 = 64.;
    let blur = BoxShadow {
        color: alpha(theme::amber_400(), 0.07).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(64.),
        spread_radius: px(0.),
        inset: false,
    };
    let grid = canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let color = alpha(theme::white(), 0.0175);
            let steps = |length| {
                (0..)
                    .map(|step| px(step as f32 * TILE))
                    .take_while(move |at| *at < length)
            };
            for x in steps(bounds.size.width) {
                let line = Bounds::new(
                    point(bounds.left() + x, bounds.top()),
                    size(px(1.), bounds.size.height),
                );
                window.paint_quad(fill(line, color));
            }
            for y in steps(bounds.size.height) {
                let line = Bounds::new(
                    point(bounds.left(), bounds.top() + y),
                    size(bounds.size.width, px(1.)),
                );
                window.paint_quad(fill(line, color));
            }
        },
    );
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(px(-288.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .size(px(GLOW))
                        .flex_none()
                        .rounded_full()
                        .shadow(vec![blur]),
                ),
        )
        .child(grid.absolute().size_full())
}

impl Focusable for SignIn {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.email.focus_handle(cx)
    }
}

impl Render for SignIn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut footers = self.footers(cx);
        // The card does not clip its corners.
        if let Some(last) = footers.pop() {
            footers.push(last.rounded_b(px(15.)));
        }
        let card = div()
            .rounded(px(16.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_900())
            .shadow_2xl()
            .child(self.content(cx))
            .children(footers);
        let form = div()
            .w(px(432.))
            .child(
                div()
                    .mb(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(theme::SEMIBOLD)
                    .child(theme::mark(px(40.)))
                    .child("conduit"),
            )
            .child(card)
            // Another server would take the codes off the screen.
            .when(!matches!(self.mode, Mode::Codes(..)), |form| {
                form.child(
                    div()
                        .mt(px(20.))
                        .flex()
                        .justify_center()
                        .child(self.server_button(cx)),
                )
            });
        // Scrolls when the window is shorter than the form.
        let page = div()
            .id("sign-in-page")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .min_h_full()
                    .py(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(form),
            );
        let selector = self.selector.clone();
        div()
            .size_full()
            .relative()
            .bg(theme::zinc_950())
            .child(backdrop())
            .child(scrollbar("sign-in-scrollbar", &self.scroll, page, window, cx).size_full())
            .children(selector.map(|dialog| div().absolute().inset_0().occlude().child(dialog)))
    }
}
