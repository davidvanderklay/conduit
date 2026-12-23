//! A track with a filled part and a thumb. Dragging continues outside it.

use crate::theme::{self, alpha};
use crate::zoom::px;
use gpui::{
    App, Bounds, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Rgba, canvas, div, prelude::*, relative,
};
use std::{cell::Cell, rc::Rc};

pub struct Look {
    /// The height of the track, and the size of the thumb.
    pub track: f32,
    pub thumb: f32,
    pub color: Rgba,
    /// A second, paler part of the track, from 0 to 1.
    pub buffered: f32,
    /// A dark edge around the thumb.
    pub ring: bool,
}

/// `drag` gets the place from 0 to 1, and whether the mouse was let go. Its
/// owner keeps `dragging`.
pub fn slider(
    dragging: bool,
    fraction: f32,
    look: Look,
    drag: impl Fn(f32, bool, &mut App) + 'static,
) -> impl IntoElement {
    let drag = Rc::new(drag);
    let fraction = fraction.clamp(0., 1.);
    let Look {
        track,
        thumb,
        color,
        buffered,
        ring,
    } = look;
    let part = |width: f32, color: Rgba| {
        div()
            .absolute()
            .left_0()
            .h_full()
            .w(relative(width.clamp(0., 1.)))
            .rounded_full()
            .bg(color)
    };
    div()
        .relative()
        .w_full()
        .h(px(thumb))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(track))
                .rounded_full()
                .bg(alpha(theme::white(), 0.28))
                .child(part(buffered, alpha(theme::white(), 0.4)))
                .child(part(fraction, color)),
        )
        .child(
            div()
                .absolute()
                .left(relative(fraction))
                .ml(px(-thumb * fraction))
                .size(px(thumb))
                .rounded_full()
                .when(ring, |thumb| {
                    thumb.border_2().border_color(theme::zinc_900())
                })
                .bg(color),
        )
        .child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds: Bounds<Pixels>, hitbox, window, _| {
                    let at =
                        move |x: Pixels| ((x - bounds.origin.x) / bounds.size.width).clamp(0., 1.);
                    let press = drag.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase.bubble()
                            && event.button == MouseButton::Left
                            && hitbox.is_hovered(window)
                        {
                            cx.stop_propagation();
                            press(at(event.position.x), false, cx);
                        }
                    });
                    if !dragging {
                        return;
                    }
                    let follow = drag.clone();
                    // These listeners stay until the next frame. A move that comes
                    // before it, but after the mouse was let go, is not a drag.
                    let ended = Rc::new(Cell::new(false));
                    let over = ended.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase.capture() && !over.get() {
                            follow(at(event.position.x), false, cx);
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase.capture() {
                            ended.set(true);
                            drag(at(event.position.x), true, cx);
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
}
