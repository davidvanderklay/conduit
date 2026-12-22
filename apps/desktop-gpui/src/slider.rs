//! A track with a filled part and a thumb. Dragging continues outside it.

use crate::theme::{self, alpha};
use gpui::{
    App, Bounds, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, canvas, div, prelude::*, px, relative,
};
use std::rc::Rc;

/// `drag` gets the place from 0 to 1, and whether the mouse was let go. Its
/// owner keeps `dragging`.
pub fn slider(
    dragging: bool,
    fraction: f32,
    (track, thumb): (f32, f32),
    drag: impl Fn(f32, bool, &mut App) + 'static,
) -> impl IntoElement {
    let drag = Rc::new(drag);
    let fraction = fraction.clamp(0., 1.);
    div()
        .relative()
        .w_full()
        .h(px(thumb))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(
            div()
                .w_full()
                .h(px(track))
                .rounded_full()
                .bg(alpha(theme::white(), 0.28))
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(theme::amber_400()),
                ),
        )
        .child(
            div()
                .absolute()
                .left(relative(fraction))
                .ml(px(-thumb * fraction))
                .size(px(thumb))
                .rounded_full()
                .border_2()
                .border_color(theme::zinc_900())
                .bg(theme::amber_400()),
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
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase.capture() {
                            follow(at(event.position.x), false, cx);
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase.capture() {
                            drag(at(event.position.x), true, cx);
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
}
