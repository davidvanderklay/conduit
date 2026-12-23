//! The popup menu behind a poster's or episode's dots. One is open at a time,
//! and the window draws it above every page.

use crate::{
    focus::{self, Press as _},
    scrollbar::scrollbar,
    theme::{self, alpha, icon},
    zoom::{px, units},
};
use gpui::{
    Anchor, App, Context, Div, FocusHandle, Global, KeyBinding, MouseButton, Pixels, Point,
    ScrollHandle, SharedString, Window, actions, anchored, div, prelude::*,
};
use std::rc::Rc;

actions!(menu, [Dismiss]);

const ROW: f32 = 36.;
const MAX_HEIGHT: f32 = 288.;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, Some("Menu"))]);
}

type Select = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Item {
    label: SharedString,
    icon: Option<&'static str>,
    disabled: bool,
    destructive: bool,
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
            icon: Some(icon),
            disabled: false,
            destructive: false,
            select: Rc::new(select),
        }
    }

    /// One of a list, with a check mark on the chosen one.
    pub fn choice(
        label: impl Into<SharedString>,
        chosen: bool,
        select: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let icon = chosen.then_some("check");
        Self {
            icon,
            ..Self::new(label, "", select)
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Shown in red.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
}

#[derive(Clone)]
struct Menu {
    at: Point<Pixels>,
    anchor: Anchor,
    width: Pixels,
    items: Vec<Item>,
    scroll: ScrollHandle,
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
    let width = px(300.);
    show(at, anchor, width, items, ScrollHandle::new(), window, cx);
}

/// Opens a list below `at`, scrolled to the chosen item.
pub fn open_list(
    at: Point<Pixels>,
    width: Pixels,
    items: Vec<Item>,
    chosen: usize,
    window: &mut Window,
    cx: &mut App,
) {
    let scroll = ScrollHandle::new();
    scroll.scroll_to_item(chosen);
    show(at, Anchor::TopLeft, width, items, scroll, window, cx);
}

fn show(
    at: Point<Pixels>,
    anchor: Anchor,
    width: Pixels,
    items: Vec<Item>,
    scroll: ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let menu = Menu {
        at,
        anchor,
        width,
        items,
        scroll,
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
pub fn layer(window: &mut Window, cx: &mut App) -> Option<Div> {
    let menu = cx.try_global::<Current>()?.0.clone()?;
    focus::modal(&menu.focus, cx);
    let rows = menu.items.iter().enumerate().map(|(index, item)| {
        let select = item.select.clone();
        let (color, hovered) = if item.destructive {
            (theme::red_300(), alpha(theme::red_500(), 0.1))
        } else {
            (theme::zinc_200(), theme::zinc_800())
        };
        div()
            .id(index)
            .flex_none()
            .h(px(ROW))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .rounded(px(8.))
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(color)
            .map(|row| {
                if item.disabled {
                    return row.opacity(0.5);
                }
                row.cursor_pointer()
                    .hover(move |row| row.bg(hovered))
                    .on_press(move |_, window, cx| {
                        close(window, cx);
                        select(window, cx);
                    })
            })
            .child(match item.icon {
                Some(name) => icon(name, px(16.)).text_color(color).into_any_element(),
                None => div().size(px(16.)).into_any_element(),
            })
            .child(div().min_w_0().truncate().child(item.label.clone()))
    });
    let height = menu.items.len() as f32 * ROW + 12.;
    let height = height
        .min(MAX_HEIGHT)
        .min(units(window.viewport_size().height) * 0.7);
    let rows = div()
        .id("menu")
        .size_full()
        .p(px(6.))
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .track_scroll(&menu.scroll)
        .children(rows);
    let rows = scrollbar("menu-scrollbar", &menu.scroll, rows, window, cx).size_full();
    let panel = div()
        .occlude()
        .w(menu.width)
        // The border is part of the height.
        .h(px(height + 2.))
        .overflow_hidden()
        .rounded(px(12.))
        .border_1()
        .border_color(theme::zinc_700())
        .bg(theme::zinc_950())
        .shadow_2xl()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(rows);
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
            .on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
                "down" => focus::step(false, window, cx),
                "up" => focus::step(true, window, cx),
                _ => {}
            })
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
