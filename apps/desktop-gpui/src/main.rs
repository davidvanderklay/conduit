//! Conduit's experimental native desktop client.

mod chrome;
mod player;
mod theme;
mod video;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, IntoElement, Render, TaskExt as _, Window,
    WindowBounds, WindowDecorations, WindowOptions, px, size,
};
use player::{PlayerEvent, PlayerView};

/// Plays one file. Used to test the player without a server.
struct PlayOnly(Entity<PlayerView>);

impl Render for PlayOnly {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        chrome::frame("Conduit".into(), self.0.clone(), window)
    }
}

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: conduit-gpui <file or URL>");
        return;
    };
    gpui_platform::application()
        .with_assets(theme::Assets)
        .run(move |cx: &mut App| {
            theme::load_fonts(cx).expect("bundled fonts");
            player::bind_keys(cx);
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
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(px(640.), px(420.))),
                    app_id: Some("media.conduit.gpui".into()),
                    ..Default::default()
                },
                |window, cx| {
                    let source = video::Source {
                        title: path.rsplit('/').next().unwrap_or(&path).into(),
                        url: path,
                        ..Default::default()
                    };
                    let player = cx.new(|cx| PlayerView::new(source, window, cx));
                    cx.new(|cx| {
                        cx.subscribe_in(
                            &player,
                            window,
                            |_: &mut PlayOnly, _, event, window, _| {
                                if matches!(event, PlayerEvent::Closed) {
                                    window.remove_window();
                                }
                            },
                        )
                        .detach();
                        PlayOnly(player)
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
