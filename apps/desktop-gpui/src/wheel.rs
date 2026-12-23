//! A mouse wheel turns in steps. Pages glide over each step, as in a browser,
//! instead of jumping. Touchpads send small steps of their own.

use gpui::{
    App, DispatchPhase, Global, InputEvent as _, IntoElement, Pixels, ScrollDelta, ScrollEvent,
    Window, canvas, prelude::*, px,
};
use std::time::{Duration, Instant};

/// About two thirds of what is left is scrolled in this time.
const PACE: Duration = Duration::from_millis(45);

#[derive(Default)]
struct Wheel {
    /// What is still to be scrolled, while the page is moving.
    left: Option<ScrollEvent>,
    last_frame: Option<Instant>,
}

impl Global for Wheel {}

/// Takes the wheel's steps before anything in the window does.
pub fn layer() -> impl IntoElement {
    let listen = |_, (), window: &mut Window, _: &mut App| {
        window.on_mouse_event(|event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && !event.delta.precise() && !cx.reduce_motion() {
                cx.stop_propagation();
                turn(event, window, cx);
            }
        });
    };
    canvas(|_, _, _| (), listen).absolute().size_0()
}

fn turn(event: &ScrollEvent, window: &mut Window, cx: &mut App) {
    let line = window.line_height();
    let wheel = cx.default_global::<Wheel>();
    let step = ScrollDelta::Pixels(event.delta.pixel_delta(line));
    // Turning the other way stops at once.
    let delta = match &wheel.left {
        Some(left) => left.delta.coalesce(step),
        None => step,
    };
    let moving = wheel.left.is_some();
    wheel.left = Some(ScrollEvent {
        delta,
        ..event.clone()
    });
    if !moving {
        wheel.last_frame = Some(Instant::now());
        window.on_next_frame(glide);
    }
}

fn glide(window: &mut Window, cx: &mut App) {
    let device_pixel = 1. / window.scale_factor();
    let wheel = cx.default_global::<Wheel>();
    let Some(left) = wheel.left.take() else {
        return;
    };
    let now = Instant::now();
    let since = wheel.last_frame.replace(now).unwrap_or(now);
    let part = 1. - (-(now - since).as_secs_f32() / PACE.as_secs_f32()).exp();
    let total = left.delta.pixel_delta(px(0.));
    let step = total.map(|length| share(length, part, device_pixel));
    if step != total {
        wheel.left = Some(ScrollEvent {
            delta: ScrollDelta::Pixels(total - step),
            ..left.clone()
        });
        window.on_next_frame(glide);
    }
    let step = ScrollEvent {
        delta: ScrollDelta::Pixels(step),
        ..left
    };
    window.dispatch_event(step.to_platform_input(), cx);
}

/// A part of `length` in whole device pixels, and at least one. The end comes
/// at once when less than that is left.
fn share(length: Pixels, part: f32, device_pixel: f32) -> Pixels {
    let length = f32::from(length);
    let pixels = (length * part / device_pixel).abs().round().max(1.);
    px(length.signum() * (pixels * device_pixel).min(length.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_of_the_wheel_ends_where_it_should() {
        for (length, device_pixel) in [(78., 1.), (-78., 0.5), (0.3, 1.), (0., 1.)] {
            let (mut left, mut frames) = (px(length), 0);
            while left != px(0.) {
                let step = share(left, 0.3, device_pixel);
                assert!(step.abs() <= left.abs() && step != px(0.));
                left -= step;
                frames += 1;
            }
            assert!(frames < 20, "{length} took {frames} frames");
        }
    }
}
