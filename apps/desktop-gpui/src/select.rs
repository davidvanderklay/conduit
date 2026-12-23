//! A dropdown, like `apps/web/src/components/ui/select.tsx`.

use crate::{
    focus::Press as _,
    menu,
    theme::{self, icon},
    zoom::px,
};
use gpui::{App, Bounds, Pixels, SharedString, Stateful, Window, canvas, div, point, prelude::*};
use std::{cell::Cell, rc::Rc};

pub const HEIGHT: f32 = 40.;
const WIDTH: f32 = 240.;
/// The list may be wider than a small field.
const LIST_WIDTH: f32 = 176.;

/// Shows the chosen one of `options` and lists all of them when pressed.
/// `change` gets the place of the new one.
pub fn select(
    id: &'static str,
    options: Vec<SharedString>,
    chosen: usize,
    disabled: bool,
    change: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let label = options.get(chosen).cloned().unwrap_or_default();
    let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let measured = place.clone();
    let change = Rc::new(change);
    let open = move |window: &mut Window, cx: &mut App| {
        let items = options.iter().enumerate().map(|(index, label)| {
            let change = change.clone();
            menu::Item::choice(label.clone(), index == chosen, move |window, cx| {
                if index != chosen {
                    change(index, window, cx);
                }
            })
        });
        let place = place.get();
        let at = point(place.left(), place.bottom() + px(4.));
        let width = place.size.width.max(px(LIST_WIDTH));
        menu::open_list(at, width, items.collect(), chosen, window, cx);
    };
    let muted = if disabled {
        theme::zinc_500()
    } else {
        theme::zinc_100()
    };
    div()
        .id(id)
        .relative()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme::zinc_800())
        .bg(theme::zinc_900())
        .text_size(px(14.))
        .text_color(muted)
        .when(!disabled, |field| {
            field
                .cursor_pointer()
                .hover(|field| field.border_color(theme::zinc_700()))
                .on_press(move |_, window, cx| open(window, cx))
        })
        .child(
            canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .child(div().min_w_0().truncate().child(label))
        .child(
            icon("chevron-down", px(16.))
                .flex_none()
                .text_color(theme::zinc_400()),
        )
}
