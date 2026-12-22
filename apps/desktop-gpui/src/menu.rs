//! The popup menu behind a poster's or episode's dots. One is open at a time,
//! and the window draws it above every page.

use crate::theme::{self, icon};
use gpui::{
    Anchor, App, Context, Div, FocusHandle, Global, KeyBinding, MouseButton, Pixels, Point,
    SharedString, Window, actions, anchored, div, prelude::*, px,
};
use std::rc::Rc;

actions!(menu, [Dismiss]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, Some("Menu"))]);
}

type Select = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Item {
    label: SharedString,
    icon: &'static str,
    select: Select,
}

impl Item {
    pub fn new(
        label: impl Into<SharedString>,
        icon: &'static str,
        select: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            icon,
            select: Rc::new(select),
        }
    }
}

struct Menu {
    at: Point<Pixels>,
    anchor: Anchor,
    items: Vec<Item>,
    focus: FocusHandle,
    /// Gets the keyboard back.
    previous: Option<FocusHandle>,
}

#[derive(Default)]
struct Current(Option<Menu>);

impl Global for Current {}

/// Opens a menu with its `anchor` corner at `at`.
pub fn open(
    at: Point<Pixels>,
    anchor: Anchor,
    items: Vec<Item>,
    window: &mut Window,
    cx: &mut App,
) {
    let menu = Menu {
        at,
        anchor,
        items,
        focus: cx.focus_handle(),
        previous: window.focused(cx),
    };
    window.focus(&menu.focus, cx);
    cx.set_global(Current(Some(menu)));
}

fn close(window: &mut Window, cx: &mut App) {
    let menu = cx.default_global::<Current>().0.take();
    if let Some(previous) = menu.and_then(|menu| menu.previous) {
        window.focus(&previous, cx);
    }
}

/// Redraws `cx`'s view when a menu opens or closes.
pub fn observe<T: 'static>(cx: &mut Context<T>) {
    cx.observe_global::<Current>(|_, cx| cx.notify()).detach();
}

/// The open menu. Anything pressed outside only closes it.
pub fn layer(cx: &App) -> Option<Div> {
    let menu = cx.try_global::<Current>()?.0.as_ref()?;
    let rows = menu.items.iter().enumerate().map(|(index, item)| {
        let select = item.select.clone();
        div()
            .id(index)
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(theme::zinc_200())
            .hover(|row| row.bg(theme::zinc_800()))
            .on_click(move |_, window, cx| {
                close(window, cx);
                select(window, cx);
            })
            .child(icon(item.icon, px(16.)).text_color(theme::zinc_200()))
            .child(item.label.clone())
    });
    let panel = div()
        .occlude()
        .w(px(208.))
        .p(px(6.))
        .rounded(px(12.))
        .border_1()
        .border_color(theme::zinc_700())
        .bg(theme::zinc_950())
        .shadow_2xl()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(rows);
    let outside = |_: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
        cx.stop_propagation();
        close(window, cx);
    };
    Some(
        div()
            .absolute()
            .inset_0()
            .occlude()
            .key_context("Menu")
            .track_focus(&menu.focus)
            .on_action(|_: &Dismiss, window, cx| close(window, cx))
            .on_mouse_down(MouseButton::Left, outside)
            .on_mouse_down(MouseButton::Right, outside)
            .child(
                anchored()
                    .position(menu.at)
                    .anchor(menu.anchor)
                    .child(panel),
            ),
    )
}
