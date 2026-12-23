//! What the pages have in common, as in `apps/web/src/components/ui`.

use crate::{
    focus::Press as _,
    scrollbar::gutter,
    theme::{self, alpha, icon},
    zoom::{px, units},
};
use gpui::{
    App, Div, IntoElement, ScrollHandle, SharedString, Stateful, Window, div, prelude::*, relative,
};
use std::{ops::Range, rc::Rc};

pub const PADDING: f32 = 24.;
/// The space above a page's title.
pub const TOP: f32 = 32.;
/// The height of a `header`, with the space below it.
pub const HEADER: f32 = 38. + 6. + 20. + 28.;

/// The width between a scrolling page's paddings.
pub fn width(scroll: &ScrollHandle, window: &Window, cx: &App) -> f32 {
    units(window.viewport_size().width - gutter(scroll, cx)) - theme::SIDEBAR - PADDING * 2.
}

/// The part of a scrolling page on screen, measured from `top`.
pub fn view(scroll: &ScrollHandle, top: f32, window: &Window) -> Range<f32> {
    // A fast wheel puts the offset past either end until the next layout.
    let scrolled = units((-scroll.offset().y).clamp(px(0.), scroll.max_offset().y));
    scrolled - top..scrolled + units(window.viewport_size().height) - top
}

/// Turns to the previous or next page.
pub fn turn_button(id: &'static str, name: &'static str, disabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(40.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .border_1()
        .border_color(theme::zinc_800())
        .map(|button| {
            if disabled {
                return button.opacity(0.4);
            }
            button
                .cursor_pointer()
                .hover(|button| button.border_color(theme::zinc_700()).bg(theme::zinc_900()))
        })
        .child(icon(name, px(18.)).text_color(theme::zinc_300()))
}

/// The buttons below a list with several pages. `turn` gets the page to show.
pub fn turner(
    page: usize,
    pages: usize,
    turn: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> Option<Div> {
    let turn = Rc::new(turn);
    let button = |id, name, page: Option<usize>| {
        turn_button(id, name, page.is_none()).when_some(page, |button, page| {
            let turn = turn.clone();
            button.on_press(move |_, window, cx| turn(&page, window, cx))
        })
    };
    let next = Some(page + 1).filter(|page| *page < pages);
    (pages > 1).then(|| {
        div()
            .mt(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .child(button("previous-page", "chevron-left", page.checked_sub(1)))
            .child(
                div()
                    .min_w(px(112.))
                    .text_center()
                    .text_size(px(14.))
                    .text_color(theme::zinc_400())
                    .child(format!("Page {} of {pages}", page + 1)),
            )
            .child(button("next-page", "chevron-right", next))
    })
}

/// A page's title and a line about it, with `actions` on the right.
pub fn header(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    actions: impl IntoElement,
) -> Div {
    let (title, description) = (title.into(), description.into());
    div()
        .h(px(HEADER))
        .pb(px(28.))
        .flex()
        .items_end()
        .justify_between()
        .gap(px(24.))
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(px(30.))
                        .line_height(px(38.))
                        .font_weight(theme::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .mt(px(6.))
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(theme::zinc_400())
                        .child(description),
                ),
        )
        .child(div().flex_none().child(actions))
}

/// A titled block of a page: the title and `actions` are above the content.
pub fn section(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    actions: impl IntoElement,
    content: impl IntoElement,
) -> Div {
    let description = description.into();
    let title = div()
        .min_w_0()
        .child(
            div()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(theme::SEMIBOLD)
                .text_color(theme::zinc_100())
                .child(title.into()),
        )
        .when(!description.is_empty(), |title| {
            title.child(
                div()
                    .mt(px(2.))
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(theme::zinc_400())
                    .child(description),
            )
        });
    div()
        .child(
            div()
                .mb(px(8.))
                .flex()
                .items_end()
                .justify_between()
                .gap(px(16.))
                .child(title)
                .child(actions),
        )
        .child(content)
}

/// The box around a section's content.
pub fn card() -> Div {
    div()
        .rounded(px(16.))
        .border_1()
        .border_color(theme::zinc_800())
        .bg(theme::zinc_900())
}

/// Says why a page has nothing to show.
pub fn message(
    name: &'static str,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
) -> Div {
    div()
        .w_full()
        .px(px(24.))
        .py(px(56.))
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .child(icon(name, px(28.)).text_color(theme::zinc_500()))
        .child(
            div()
                .mt(px(12.))
                .max_w(px(384.))
                .text_size(px(16.))
                .line_height(relative(1.5))
                .font_weight(theme::MEDIUM)
                .text_color(theme::zinc_100())
                .child(title.into()),
        )
        .child(
            div()
                .mt(px(4.))
                .max_w(px(384.))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(theme::zinc_400())
                .child(description.into()),
        )
}

pub fn loading(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .py(px(80.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .text_color(theme::zinc_400())
        .child(theme::spinner(24., theme::amber_400()))
        .child(text.into())
}

/// A moment as the server writes it, in this device's time zone.
pub fn local_time(at: &str) -> String {
    let Ok(at) = at.parse::<jiff::Timestamp>() else {
        return at.to_owned();
    };
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    at.strftime("%b %-d, %Y, %-I:%M %p").to_string()
}

/// Something went wrong, but the page still works.
pub fn error(text: SharedString) -> Div {
    div()
        .p(px(16.))
        .rounded(px(12.))
        .bg(alpha(theme::red_950(), 0.5))
        .text_size(px(14.))
        .text_color(theme::red_200())
        .child(text)
}
