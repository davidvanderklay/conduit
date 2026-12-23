//! Makes everything larger or smaller, like the zoom of a browser.
//!
//! This app writes sizes as `f32`, for a zoom of 100%. `px` turns them into
//! lengths in the window, and `units` turns those back. GPUI's own `px` is for
//! lengths that stay the same, such as those of the title bar and the scrollbars.

use crate::preferences;
use gpui::{App, KeyBinding, Pixels, Window, actions};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

actions!(zoom, [ZoomIn, ZoomOut, ResetZoom]);

/// Those of Chrome, in percent.
const STEPS: [u32; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];
const NORMAL: u32 = 100;

/// The preference, for `px` to read without a lock.
static PERCENT: AtomicU32 = AtomicU32::new(NORMAL);

fn factor() -> f32 {
    PERCENT.load(Relaxed) as f32 / 100.
}

pub fn px(units: f32) -> Pixels {
    gpui::px(units * factor())
}

pub fn units(length: Pixels) -> f32 {
    f32::from(length) / factor()
}

pub fn bind_keys(cx: &mut App) {
    cx.on_action(|_: &ZoomIn, cx| change(larger, cx));
    cx.on_action(|_: &ZoomOut, cx| change(smaller, cx));
    cx.on_action(|_: &ResetZoom, cx| change(|_| NORMAL, cx));
    // Plus is Shift and = on many keyboards. Browsers do not ask for the Shift.
    let [equals, shift_equals, plus, minus, zero] = if cfg!(target_os = "macos") {
        ["cmd-=", "cmd-shift-=", "cmd-+", "cmd--", "cmd-0"]
    } else {
        ["ctrl-=", "ctrl-shift-=", "ctrl-+", "ctrl--", "ctrl-0"]
    };
    cx.bind_keys([
        KeyBinding::new(equals, ZoomIn, None),
        KeyBinding::new(shift_equals, ZoomIn, None),
        KeyBinding::new(plus, ZoomIn, None),
        KeyBinding::new(minus, ZoomOut, None),
        KeyBinding::new(zero, ResetZoom, None),
    ]);
}

/// Call this before anything in the window is drawn.
pub fn begin_frame(window: &mut Window) {
    PERCENT.store(preferences::get().zoom, Relaxed);
    // Text without a size of its own.
    window.set_rem_size(px(16.));
}

fn change(next: fn(u32) -> u32, cx: &mut App) {
    preferences::update(|preferences| preferences.zoom = next(preferences.zoom));
    cx.background_executor()
        .spawn(async { preferences::save() })
        .detach();
    cx.refresh_windows();
}

fn larger(percent: u32) -> u32 {
    let mut steps = STEPS.into_iter();
    steps.find(|step| *step > percent).unwrap_or(percent)
}

fn smaller(percent: u32) -> u32 {
    let mut steps = STEPS.into_iter().rev();
    steps.find(|step| *step < percent).unwrap_or(percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stop_at_the_ends() {
        assert_eq!((larger(100), smaller(100)), (110, 90));
        assert_eq!((larger(200), smaller(50)), (200, 50));
        // From an edited or imported file.
        assert_eq!((larger(120), smaller(120)), (125, 110));
    }

    #[test]
    fn the_preference_allows_every_step() {
        let ends = (STEPS[0], STEPS[STEPS.len() - 1]);
        assert_eq!((*preferences::ZOOM.start(), *preferences::ZOOM.end()), ends);
    }
}
