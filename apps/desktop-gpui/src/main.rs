//! Conduit's experimental native desktop client.
//!
//! `conduit-gpui` signs in to a server. `conduit-gpui <file or URL>` only plays
//! that file.

mod api;
mod browser_sign_in;
mod chrome;
mod details;
mod home;
mod images;
mod input;
mod languages;
mod meta;
mod player;
mod scrollbar;
mod sign_in;
mod store;
mod theme;
mod video;

use anyhow::{Context as _, Result};
use api::{Addon, Api, Profile, Session, Watching};
use conduit_core::playback::is_playable_stream_url;
use details::{Details, DetailsEvent, Playback};
use futures::future::join_all;
use gpui::{
    App, AppContext as _, Bounds, Context, Div, Entity, Focusable as _, IntoElement, Render,
    SharedString, TaskExt as _, TitlebarOptions, Window, WindowBounds, WindowDecorations,
    WindowOptions, div, prelude::*, px, size,
};
use home::{Home, OpenTitle};
use player::{PlayerEvent, PlayerView, Progress};
use sign_in::SignIn;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use theme::{alpha, icon};

/// The interval the web player saves at.
const SAVE_EVERY: Duration = Duration::from_secs(15);

struct Conduit {
    page: Page,
    /// Covers the page while open.
    details: Option<Entity<Details>>,
    /// Covers everything while open.
    player: Option<Entity<PlayerView>>,
    checkpoints: Option<Checkpoints>,
}

enum Page {
    Loading,
    SignIn(Entity<SignIn>),
    Home(Entity<Home>, Account),
}

#[derive(Clone)]
struct Account {
    api: Api,
    profile: Arc<Profile>,
}

/// Saves one playback's position to the server.
struct Checkpoints {
    watching: Watching,
    session: Arc<str>,
    sequence: u32,
    saved_at: Instant,
    latest: Option<Progress>,
}

impl Conduit {
    fn new(file: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut app = Self {
            page: Page::Loading,
            details: None,
            player: None,
            checkpoints: None,
        };
        match (file, Session::load()) {
            (Some(url), _) => {
                let name = Path::new(&url).file_name().and_then(|name| name.to_str());
                let title = name.unwrap_or(&url).to_owned();
                app.play(
                    video::Source {
                        url,
                        title,
                        start: 0.,
                        ..Default::default()
                    },
                    None,
                    window,
                    cx,
                );
            }
            (None, Some(session)) => app.connect(session, window, cx),
            (None, None) => app.show_sign_in(None, window, cx),
        }
        app
    }

    fn show_sign_in(
        &mut self,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = cx.new(|cx| SignIn::new(error, cx));
        cx.subscribe_in(&form, window, |this, _, session: &Session, window, cx| {
            if let Err(error) = session.save() {
                eprintln!("could not save the session: {error:#}");
            }
            this.connect(session.clone(), window, cx);
        })
        .detach();
        window.focus(&form.focus_handle(cx), cx);
        self.page = Page::SignIn(form);
        cx.notify();
    }

    fn connect(&mut self, session: Session, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Loading;
        cx.notify();
        let api = Api::new(session);
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<_> = async {
                let profiles = api.profiles().await?;
                let profile = profiles
                    .into_iter()
                    .next()
                    .context("This account has no profile.")?;
                let addons: Arc<[Addon]> = api.addons(&profile.id).await?.into();
                Ok((
                    Account {
                        api,
                        profile: Arc::new(profile),
                    },
                    addons,
                ))
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok((account, addons)) => this.show_home(account, addons, window, cx),
                Err(error) => this.show_sign_in(Some(format!("{error:#}").into()), window, cx),
            });
        })
        .detach();
    }

    fn show_home(
        &mut self,
        account: Account,
        addons: Arc<[Addon]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Account { api, profile } = account.clone();
        let home = cx.new(|cx| Home::new(api, profile, addons, cx));
        cx.subscribe_in(&home, window, |this, _, open: &OpenTitle, window, cx| {
            this.show_details(open.clone(), window, cx);
        })
        .detach();
        self.page = Page::Home(home, account);
        cx.notify();
    }

    fn show_details(&mut self, open: OpenTitle, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(home, Account { api, profile }) = &self.page else {
            return;
        };
        let (api, profile, addons) = (api.clone(), profile.clone(), home.read(cx).addons());
        let details = cx.new(|cx| Details::new(api, profile, addons, open, window, cx));
        cx.subscribe_in(&details, window, |this, _, event, window, cx| match event {
            DetailsEvent::Closed => {
                this.details = None;
                cx.notify();
            }
            DetailsEvent::Play(playback) => {
                let Playback { source, watching } = &**playback;
                this.checkpoints = Some(Checkpoints {
                    watching: watching.clone(),
                    session: format!("gpui-{}", uuid::Uuid::new_v4()).into(),
                    sequence: 0,
                    saved_at: Instant::now(),
                    latest: None,
                });
                let title = match &this.page {
                    Page::Home(_, account) => {
                        Some(format!("{}:{}", account.profile.id, watching.media_id))
                    }
                    _ => None,
                };
                this.play(source.clone(), title, window, cx);
                this.load_subtitles(watching, cx);
            }
        })
        .detach();
        self.details = Some(details);
        cx.notify();
    }

    /// `title` is the key that audio and subtitle languages are remembered under.
    fn play(
        &mut self,
        source: video::Source,
        title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let player = cx.new(|cx| PlayerView::new(source, title, window, cx));
        cx.subscribe_in(&player, window, |this, _, event, window, cx| match event {
            PlayerEvent::Progress(progress) => this.record_progress(*progress, cx),
            PlayerEvent::Closed => this.close_player(window, cx),
        })
        .detach();
        self.player = Some(player);
        cx.notify();
    }

    /// Offers subtitles from add-ons once they answer. Playback does not wait.
    fn load_subtitles(&self, watching: &Watching, cx: &mut Context<Self>) {
        let (Page::Home(home, _), Some(player)) = (&self.page, &self.player) else {
            return;
        };
        let (addons, player) = (home.read(cx).addons(), player.downgrade());
        let (media_type, video_id) = (watching.media_type.clone(), watching.video_id.clone());
        cx.spawn(async move |_, cx| {
            let requests = addons
                .iter()
                .filter(|addon| addon.manifest.supports("subtitles", &media_type, &video_id))
                .map(|addon| addon.subtitles(&media_type, &video_id));
            let subtitles: Vec<_> = join_all(requests)
                .await
                .into_iter()
                .flat_map(Result::unwrap_or_default)
                .filter(|subtitle| is_playable_stream_url(Some(&subtitle.url)))
                .collect();
            let _ = player.update(cx, |player, cx| player.offer_subtitles(subtitles, cx));
        })
        .detach();
    }

    fn record_progress(&mut self, progress: Progress, cx: &mut Context<Self>) {
        let Some(checkpoints) = &mut self.checkpoints else {
            return;
        };
        if progress.duration <= 0. {
            return;
        }
        let paused = progress.paused && checkpoints.latest.is_some_and(|latest| !latest.paused);
        checkpoints.latest = Some(progress);
        if paused || checkpoints.saved_at.elapsed() >= SAVE_EVERY {
            self.save_progress(cx).detach();
        }
    }

    /// Resolves once the server has the latest position.
    fn save_progress(&mut self, cx: &mut Context<Self>) -> gpui::Task<()> {
        let (Page::Home(_, account), Some(checkpoints)) = (&self.page, &mut self.checkpoints)
        else {
            return gpui::Task::ready(());
        };
        let Some(latest) = checkpoints.latest else {
            return gpui::Task::ready(());
        };
        checkpoints.sequence += 1;
        checkpoints.saved_at = Instant::now();
        let ms = |seconds: f64| (seconds * 1000.).round() as i64;
        let position = (ms(latest.position), ms(latest.duration));
        let order = (checkpoints.session.clone(), checkpoints.sequence);
        let (account, watching) = (account.clone(), checkpoints.watching.clone());
        cx.spawn(async move |_, _| {
            let saved = account
                .api
                .save_progress(&account.profile.id, watching, position, order)
                .await;
            if let Err(error) = saved {
                eprintln!("could not save progress: {error:#}");
            }
        })
    }

    fn close_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.player = None;
        let saved = self.save_progress(cx);
        self.checkpoints = None;
        let Page::Home(home, _) = &self.page else {
            window.remove_window();
            return;
        };
        if let Some(details) = &self.details {
            window.focus(&details.focus_handle(cx), cx);
        }
        let (home, details) = (home.clone(), self.details.clone());
        cx.spawn(async move |_, cx| {
            saved.await;
            home.update(cx, |home, cx| home.refresh_progress(cx));
            if let Some(details) = details {
                details.update(cx, |details, cx| details.refresh_progress(cx));
            }
        })
        .detach();
        cx.notify();
    }

    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Page::Home(_, account) = &self.page {
            let request = account.api.clone().sign_out();
            cx.spawn(async move |_, _| {
                if let Err(error) = request.await {
                    eprintln!("the server did not end the session: {error:#}");
                }
            })
            .detach();
        }
        Session::forget();
        self.details = None;
        self.show_sign_in(None, window, cx);
    }

    fn shell(&self, home: &Entity<Home>, account: &Account, cx: &mut Context<Self>) -> Div {
        let header = div()
            .h(px(64.))
            .flex_none()
            .px(px(22.))
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(alpha(theme::white(), 0.1))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(18.))
                    .font_weight(theme::SEMIBOLD)
                    .child(theme::mark(px(32.)))
                    .child("conduit"),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_300())
                    .child(account.profile.name.clone()),
            );
        let item = |name: &'static str| {
            div()
                .id(name)
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .child(icon(name, px(20.)).text_color(theme::zinc_400()))
        };
        let sidebar = div()
            .w(px(theme::SIDEBAR))
            .flex_none()
            .py(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .border_r_1()
            .border_color(theme::zinc_800())
            .child(
                div()
                    .size(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .bg(alpha(theme::amber_400(), 0.15))
                    .child(icon("house", px(20.)).text_color(theme::amber_300())),
            )
            // Not part of this prototype.
            .children(["compass", "library", "calendar-days"].map(|name| item(name).opacity(0.4)))
            .child(div().flex_1())
            .child(
                item("log-out")
                    .cursor_pointer()
                    .hover(|item| item.bg(theme::zinc_900()))
                    .on_click(cx.listener(|this, _, window, cx| this.sign_out(window, cx))),
            );
        let content = div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(sidebar)
            .child(div().flex_1().min_w_0().child(home.clone()));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::zinc_950())
            .child(header)
            .child(content)
    }
}

impl Render for Conduit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = if let Some(player) = &self.player {
            player.clone().into_any_element()
        } else if let Some(details) = &self.details {
            details.clone().into_any_element()
        } else {
            match &self.page {
                Page::Loading => div().size_full().bg(theme::zinc_950()).into_any_element(),
                Page::SignIn(form) => form.clone().into_any_element(),
                Page::Home(home, account) => self.shell(home, account, cx).into_any_element(),
            }
        };
        chrome::frame("Conduit".into(), page, window)
    }
}

/// Checks for a display and undoes the dev shell's library path.
#[cfg(target_os = "linux")]
fn prepare_linux() {
    // Without a display GPUI opens an invisible window and runs forever.
    if gpui::guess_compositor() == "headless" {
        eprintln!(
            "No display found: WAYLAND_DISPLAY is not set in this terminal.\n\
             Run this from a terminal on your desktop, or put WAYLAND_DISPLAY=wayland-0 before the command."
        );
        std::process::exit(1);
    }
    // The dev shell's libraries are for this app, which has read the variable by
    // now. A browser it opens for sign-in must use its own.
    // SAFETY: no other thread has started yet.
    unsafe { std::env::remove_var("LD_LIBRARY_PATH") };
}

fn main() {
    #[cfg(target_os = "linux")]
    prepare_linux();
    let file = std::env::args().nth(1).map(|path| {
        // Not `canonicalize`: its `\\?\` paths on Windows are not for display.
        match std::path::absolute(&path) {
            Ok(absolute) if absolute.exists() => absolute.to_string_lossy().into_owned(),
            _ => path,
        }
    });
    gpui_platform::application()
        .with_assets(theme::Assets)
        .run(move |cx: &mut App| {
            theme::load_fonts(cx).expect("bundled fonts");
            player::bind_keys(cx);
            details::bind_keys(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Conduit".into()),
                        ..Default::default()
                    }),
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(px(900.), px(560.))),
                    app_id: Some("media.conduit.gpui".into()),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Conduit::new(file, window, cx)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
