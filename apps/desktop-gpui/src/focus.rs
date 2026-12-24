//! Using the app with the keyboard, as in a browser: Tab goes to the next
//! button, Enter and Space press it, and a ring shows where the keyboard is.
//! The ring is only there after a key press, and the mouse never moves it.

use crate::{scrollbar::Scroll, theme, zoom::px};
use gpui::{
    AbsoluteLength, AnyElement, App, BorderStyle, Bounds, ClickEvent, Corners, DispatchPhase, Div,
    FocusHandle, Global, GlobalElementId, IntoElement, MouseDownEvent, Pixels, Refineable as _,
    RenderOnce, ScrollHandle, Stateful, StyleRefinement, Styled as _, WeakFocusHandle, Window,
    canvas, div, outline, prelude::*,
};
use std::{cell::Cell, rc::Rc};

/// The space kept around a button that is scrolled into view.
const MARGIN: f32 = 24.;

/// Of every poster.
const PICTURE_CORNERS: f32 = 12.;

type Listener = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub trait Press {
    /// Like `on_click`, but the keyboard can do it too. Comes after the styles.
    fn on_press(self, listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self;
    /// The same for a picture of this height with something below it. The ring
    /// goes around the picture.
    fn on_press_picture(
        self,
        height: f32,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self;
    /// The same for a button that shows `content` only while the pointer is on
    /// its `group`, or the keyboard on itself.
    fn on_press_hidden(
        self,
        group: &'static str,
        content: impl IntoElement,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self;
}

impl Press for Stateful<Div> {
    fn on_press(mut self, listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        let stop = Stop::new(self.style(), listener);
        press(self, stop)
    }

    fn on_press_picture(
        mut self,
        height: f32,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let mut stop = Stop::new(self.style(), listener);
        stop.height = Some(px(height));
        let corner = px(PICTURE_CORNERS).into();
        stop.corners = Corners {
            top_left: corner,
            top_right: corner,
            bottom_right: corner,
            bottom_left: corner,
        };
        press(self, stop)
    }

    fn on_press_hidden(
        mut self,
        group: &'static str,
        content: impl IntoElement,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let mut stop = Stop::new(self.style(), listener);
        stop.hidden = Some((group, content.into_any_element()));
        press(self, stop)
    }
}

fn press(button: Stateful<Div>, stop: Stop) -> Stateful<Div> {
    let listener = stop.listener.clone();
    button
        .on_click(move |event, window, cx| listener(event, window, cx))
        .child(stop)
}

struct State {
    id: GlobalElementId,
    handle: FocusHandle,
    /// It was scrolled into view since the keyboard came here.
    revealed: Rc<Cell<bool>>,
}

/// The keyboard's side of a button. It has no size, so the mouse cannot focus it.
#[derive(IntoElement)]
struct Stop {
    listener: Listener,
    amber: bool,
    corners: Corners<AbsoluteLength>,
    /// Of the ring, when it is not around the whole button.
    height: Option<Pixels>,
    hidden: Option<(&'static str, AnyElement)>,
}

impl Stop {
    fn new(
        style: &StyleRefinement,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let mut corners = Corners::default();
        corners.refine(&style.corner_radii);
        Self {
            listener: Rc::new(listener),
            amber: style.background == Some(theme::amber_400().into()),
            corners,
            height: None,
            hidden: None,
        }
    }
}

impl RenderOnce for Stop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state("press", cx, |window, cx| {
            let id = window.with_global_id("id".into(), |id, _| id.clone());
            let handle = cx.focus_handle().tab_stop(true);
            come_back(&id, &handle, window, cx);
            State {
                id,
                handle,
                revealed: Rc::default(),
            }
        });
        let state = state.read(cx);
        let (id, handle) = (state.id.clone(), state.handle.clone());
        let revealed = state.revealed.clone();
        let focused = handle.is_focused(window);
        let on =
            focused && window.last_input_was_keyboard() && !cx.default_global::<Keyboard>().left;
        if !on {
            revealed.set(false);
        }
        let pressed = (id, handle.downgrade());
        let listener = self.listener;
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("key")
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .track_focus(&handle)
                    .on_click(move |event, window, cx| {
                        let keyboard = cx.default_global::<Keyboard>();
                        if !keyboard.left {
                            keyboard.pressed.push(pressed.clone());
                            listener(event, window, cx);
                        }
                    }),
            )
            .when(focused, |stop| stop.child(leave_on_click()))
            .children(self.hidden.map(|(group, content)| {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(if on { 1. } else { 0. })
                    .group_hover(group, |hidden| hidden.opacity(1.))
                    .child(content)
            }))
            .when(on, |stop| {
                let ring = ring(self.amber, self.corners, revealed);
                stop.child(
                    ring.absolute()
                        .top_0()
                        .w_full()
                        .map(|ring| match self.height {
                            Some(height) => ring.h(height),
                            None => ring.h_full(),
                        }),
                )
            })
    }
}

/// A click anywhere takes the keyboard off its button.
fn leave_on_click() -> impl IntoElement {
    let paint = |_, (), window: &mut Window, _: &mut App| {
        window.on_mouse_event(|_: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                cx.default_global::<Keyboard>().left = true;
            }
        });
    };
    canvas(|_, _, _| (), paint).absolute()
}

fn ring(
    amber: bool,
    corners: Corners<AbsoluteLength>,
    revealed: Rc<Cell<bool>>,
) -> gpui::Canvas<Option<AnyElement>> {
    let color = if amber {
        theme::zinc_950()
    } else {
        theme::amber_400()
    };
    canvas(
        move |bounds, window, cx| {
            let mask = window.content_mask();
            if !revealed.replace(true) {
                window.on_next_frame(move |window, cx| reveal(bounds, mask.bounds, window, cx));
            }
            let mut corners = corners.to_pixels(window.rem_size());
            let grow = if amber {
                px(-2.)
            } else if corners == Corners::default() {
                // Around a text, not over it.
                corners = Corners::all(px(6.));
                px(4.)
            } else {
                px(0.)
            };
            let bounds = bounds.dilate(grow);
            let corners = corners.clamp_radii_for_quad_size(bounds.size);
            let ring = canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let ring = outline(bounds, color, BorderStyle::Solid);
                    window.paint_quad(ring.corner_radii(corners).border_widths(px(2.)));
                },
            );
            let mut ring = ring
                .w(bounds.size.width)
                .h(bounds.size.height)
                .into_any_element();
            ring.layout_as_root(bounds.size.into(), window, cx);
            if cx.default_global::<Frame>().prompt {
                ring.prepaint_at(bounds.origin, window, cx);
                return Some(ring);
            }
            // Above what the button shows.
            window.defer_draw(ring, bounds.origin, 0, Some(mask));
            None
        },
        |_, ring, window, cx| {
            if let Some(mut ring) = ring {
                ring.paint(window, cx);
            }
        },
    )
}

#[derive(Default)]
struct Keyboard {
    /// The buttons that it pressed, to come back to them when what they opened is
    /// closed.
    pressed: Vec<(GlobalElementId, WeakFocusHandle)>,
    /// Whether the last step went back.
    back: bool,
    /// The mouse was used since. The next step goes on from the same button.
    left: bool,
}

impl Global for Keyboard {}

/// A button is there that was not in the last frame.
fn come_back(id: &GlobalElementId, handle: &FocusHandle, window: &mut Window, cx: &mut App) {
    let pressed = &mut cx.default_global::<Keyboard>().pressed;
    let Some(index) = pressed.iter().position(|(pressed, _)| pressed == id) else {
        return;
    };
    pressed.truncate(index);
    let handle = handle.downgrade();
    // What was closed keeps the focus until this frame is drawn.
    window.on_next_frame(move |window, cx| go_to(&handle, window, cx));
}

/// Something that had the keyboard is gone. It goes back to the button that
/// opened it.
pub fn lost(window: &mut Window, cx: &mut App) {
    // A page may take it first.
    window.defer(cx, |window, cx| {
        if let Some((_, handle)) = cx.default_global::<Keyboard>().pressed.last().cloned() {
            go_to(&handle, window, cx);
        }
    });
}

fn go_to(handle: &WeakFocusHandle, window: &mut Window, cx: &mut App) {
    // Without a button or a field, the page as a whole has it.
    let elsewhere = window.focused(cx).is_some_and(|focused| focused.tab_stop);
    if let Some(handle) = handle.upgrade()
        && window.last_input_was_keyboard()
        && !elsewhere
    {
        cx.default_global::<Keyboard>().left = false;
        window.focus(&handle, cx);
    }
}

/// What the current frame has.
#[derive(Default)]
struct Frame {
    /// Pages and lists that scroll down.
    down: Vec<Rc<dyn Area>>,
    /// Rows that scroll sideways.
    sideways: Vec<ScrollHandle>,
    /// Boxes in front of the page.
    modals: Vec<FocusHandle>,
    /// The rest of the frame is a prompt. GPUI draws it after everything that was
    /// deferred, so nothing in it can be.
    prompt: bool,
}

impl Global for Frame {}

trait Area {
    fn view(&self) -> Bounds<Pixels>;
    fn scroll_by(&self, distance: Pixels);
}

impl<S: Scroll> Area for S {
    fn view(&self) -> Bounds<Pixels> {
        Scroll::view(self)
    }
    fn scroll_by(&self, distance: Pixels) {
        self.scroll_to((self.offset() + distance).clamp(px(0.), self.max()));
    }
}

/// Comes before everything else of a frame.
pub fn begin_frame(cx: &mut App) {
    *cx.default_global::<Frame>() = Frame::default();
}

/// Buttons in `handle` can be scrolled into view.
pub fn scrolls_down(handle: &impl Scroll, cx: &mut App) {
    let area = Rc::new(handle.clone());
    cx.default_global::<Frame>().down.push(area);
}

pub fn scrolls_sideways(handle: &ScrollHandle, cx: &mut App) {
    let handle = handle.clone();
    cx.default_global::<Frame>().sideways.push(handle);
}

/// Tab stays inside the element that tracks `focus`.
pub fn modal(focus: &FocusHandle, cx: &mut App) {
    let focus = focus.clone();
    cx.default_global::<Frame>().modals.push(focus);
}

/// The same for a window's prompt.
pub fn prompt(focus: &FocusHandle, cx: &mut App) {
    modal(focus, cx);
    cx.default_global::<Frame>().prompt = true;
}

/// Scrolls to the button at `button`. `mask` is the part of the window that what
/// it is in may paint to.
fn reveal(button: Bounds<Pixels>, mask: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let frame = cx.default_global::<Frame>();
    let around = |view: Bounds<Pixels>| {
        view.contains(&mask.origin)
            && mask.bottom() <= view.bottom()
            && mask.right() <= view.right()
    };
    // A menu and the page behind it can both be around the button.
    let areas = frame.down.iter().filter(|area| around(area.view()));
    let mut in_view = true;
    if let Some(area) = areas.min_by_key(|area| area.view().size.height) {
        let view = area.view();
        in_view = view.top() <= button.top() && button.bottom() <= view.bottom();
        let distance = distance((button.top(), button.bottom()), (view.top(), view.bottom()));
        area.scroll_by(distance);
    }
    // What is in a row may paint below and above it.
    let row = frame.sideways.iter().rev().find(|row| {
        let (view, y) = (row.bounds(), button.center().y);
        mask.left() >= view.left()
            && mask.right() <= view.right()
            && (view.top()..view.bottom()).contains(&y)
    });
    if let Some(row) = row {
        let (view, mut offset) = (row.bounds(), row.offset());
        let distance = distance((button.left(), button.right()), (view.left(), view.right()));
        offset.x = (offset.x - distance).clamp(-row.max_offset().x, px(0.));
        row.set_offset(offset);
    } else if in_view && !button.intersects(&mask) {
        // Cut off, like the names that do not fit on their line.
        let back = cx.default_global::<Keyboard>().back;
        return step(back, window, cx);
    }
    window.refresh();
}

/// How far to scroll so that what is `from` one place `to` another is in view.
fn distance((start, end): (Pixels, Pixels), (top, bottom): (Pixels, Pixels)) -> Pixels {
    let margin = px(MARGIN);
    if start < top + margin {
        start - top - margin
    } else if end > bottom - margin {
        // The start matters more than the end.
        (end - bottom + margin).min(start - top - margin)
    } else {
        px(0.)
    }
}

/// Moves the keyboard to the next button, or the previous one.
pub fn step(back: bool, window: &mut Window, cx: &mut App) {
    // Moving on from a button that is still there.
    let keyboard = cx.default_global::<Keyboard>();
    let closed = |(_, handle): &(_, WeakFocusHandle)| handle.upgrade().is_none();
    keyboard.pressed.retain(closed);
    keyboard.back = back;
    keyboard.left = false;
    let modals = &cx.default_global::<Frame>().modals;
    let modals = modals.clone();
    let inside = |window: &Window, cx: &App| {
        let mut modals = modals.iter().rev();
        modals
            .find(|modal| modal.contains_focused(window, cx))
            .cloned()
    };
    let modal = inside(window, cx);
    let first = window.focused(cx);
    loop {
        let before = window.focused(cx);
        if back {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        let now = window.focused(cx);
        let stays = modal
            .as_ref()
            .is_none_or(|modal| modal.contains_focused(window, cx));
        if stays || now == before || now == first {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolls_only_as_far_as_needed() {
        let view = (px(100.), px(500.));
        let to = |start: f32, end: f32| f32::from(distance((px(start), px(end)), view));
        assert_eq!(to(200., 300.), 0.);
        assert_eq!(to(50., 150.), -74.);
        assert_eq!(to(450., 550.), 74.);
        // Taller than the view: its start shows.
        assert_eq!(to(300., 900.), 176.);
    }
}
