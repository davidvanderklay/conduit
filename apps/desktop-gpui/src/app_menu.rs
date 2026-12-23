//! The menu bar of macOS. Without one, Cmd+Q and Cmd+W do nothing.

use crate::input::{Copy, Cut, Paste, SelectAll};
use crate::zoom::{ResetZoom, ZoomIn, ZoomOut};
use gpui::{Action, App, KeyBinding, Menu, MenuItem, OsAction, Window, actions};

actions!(
    app,
    [
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        CloseWindow,
        Minimize,
        Zoom,
        ToggleFullscreen
    ]
);

/// Call this after `input::bind_keys` and `zoom::bind_keys`: the menu shows the
/// keys it finds.
pub fn install(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    on_window::<CloseWindow>(Window::remove_window, cx);
    on_window::<Minimize>(|window| window.minimize_window(), cx);
    on_window::<Zoom>(|window| window.zoom_window(), cx);
    on_window::<ToggleFullscreen>(|window| window.toggle_fullscreen(), cx);
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullscreen, None),
    ]);
    cx.set_menus([
        Menu::new("conduit").items([
            MenuItem::action("Hide conduit", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit conduit", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        // macOS adds the entry for full screen.
        Menu::new("View").items([
            MenuItem::action("Actual Size", ResetZoom),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Close", CloseWindow),
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
    ]);
}

/// The window is in use while an action is handled, so this waits for the end.
fn on_window<A: Action>(run: fn(&mut Window), cx: &mut App) {
    cx.on_action(move |_: &A, cx| {
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| run(window));
            });
        }
    });
}
