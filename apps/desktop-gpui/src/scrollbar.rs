//! The scrollbar Electron shows on Windows in dark mode: a gutter with a thumb
//! and two arrows. It takes up space only while there is something to scroll.
//! macOS has no arrows, and by default a thumb that lies over the content and
//! shows only while it scrolls.

use crate::{focus, theme};
use gpui::{
    App, Bounds, Context, DispatchPhase, Div, ElementId, HitboxBehavior, IntoElement, ListState,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Rgba,
    ScrollHandle, Task, Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::time::Duration;

pub const WIDTH: Pixels = px(15.);
const MAC: bool = cfg!(target_os = "macos");
/// The space for an arrow at each end of the track.
const ARROW: Pixels = if MAC { px(2.) } else { px(18.) };
const THUMB: Pixels = if MAC { px(7.) } else { px(9.) };
const MIN_THUMB: Pixels = px(17.);
/// How far an arrow scrolls.
const STEP: Pixels = px(40.);
/// How long an overlaid thumb stays after the last scroll.
const LINGER: Duration = Duration::from_millis(700);

/// Something that scrolls down. Offsets are positive here.
pub trait Scroll: Clone + 'static {
    fn offset(&self) -> Pixels;
    fn max(&self) -> Pixels;
    fn scroll_to(&self, offset: Pixels);
    /// Where it is in the window.
    fn view(&self) -> Bounds<Pixels>;
    fn set_dragging(&self, _: bool) {}
}

impl Scroll for ScrollHandle {
    fn offset(&self) -> Pixels {
        -self.offset().y
    }
    fn max(&self) -> Pixels {
        self.max_offset().y
    }
    fn scroll_to(&self, offset: Pixels) {
        self.set_offset(point(self.offset().x, -offset));
    }
    fn view(&self) -> Bounds<Pixels> {
        self.bounds()
    }
}

impl Scroll for ListState {
    fn offset(&self) -> Pixels {
        -self.scroll_px_offset_for_scrollbar().y
    }
    fn max(&self) -> Pixels {
        self.max_offset_for_scrollbar().y
    }
    fn scroll_to(&self, offset: Pixels) {
        self.set_offset_from_scrollbar(point(px(0.), -offset));
    }
    fn view(&self) -> Bounds<Pixels> {
        self.viewport_bounds()
    }
    fn set_dragging(&self, dragging: bool) {
        if dragging {
            self.scrollbar_drag_started();
        } else {
            self.scrollbar_drag_ended();
        }
    }
}

#[derive(Default)]
struct State {
    /// Whether the last layout had something to scroll.
    shown: bool,
    hovered: bool,
    /// Where on the thumb the drag began.
    grabbed: Option<Pixels>,
    /// Where the last frame was, to notice that an overlaid bar has to show.
    offset: Option<Pixels>,
    /// Hides an overlaid bar. It is visible while this is set.
    hide: Option<Task<()>>,
}

/// Whether the bar lies over the content, a setting of macOS.
fn overlaid(cx: &App) -> bool {
    MAC && cx.should_auto_hide_scrollbars()
}

/// Whether there is something to scroll.
pub fn scrolls(handle: &impl Scroll) -> bool {
    handle.max() >= px(1.)
}

/// The width the scrollbar takes from the content.
pub fn gutter(handle: &impl Scroll, cx: &App) -> Pixels {
    if scrolls(handle) && !overlaid(cx) {
        WIDTH
    } else {
        px(0.)
    }
}

/// Puts a scrollbar to the right of `content`, which must scroll with `handle`.
/// Size the result like the content alone.
pub fn scrollbar<S: Scroll>(
    id: impl Into<ElementId>,
    handle: &S,
    content: impl IntoElement + Styled,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    focus::scrolls_down(handle, cx);
    let state = window.use_keyed_state(id, cx, |_, _| State::default());
    let overlaid = overlaid(cx);
    let State {
        shown,
        hovered,
        grabbed: dragging,
        ref hide,
        ..
    } = *state.read(cx);
    let visible = shown && (!overlaid || hide.is_some() || hovered || dragging.is_some());
    let handle = handle.clone();
    let measured = handle.clone();
    let resized = state.clone();
    let scrolled = state.clone();
    let bar = canvas(
        // Runs after `content` is laid out, so the sizes are this frame's.
        move |bounds, window, cx| {
            let shows = scrolls(&measured);
            if shows != shown {
                window.on_next_frame(move |_, cx| {
                    resized.update(cx, |state, cx| {
                        state.shown = shows;
                        cx.notify();
                    });
                });
            }
            let offset = measured.offset();
            if overlaid && scrolled.read(cx).offset != Some(offset) {
                window.on_next_frame(move |_, cx| {
                    scrolled.update(cx, |state, cx| state.scrolled_to(offset, cx));
                });
            }
            let behavior = if visible {
                HitboxBehavior::BlockMouse
            } else {
                HitboxBehavior::Normal
            };
            window.insert_hitbox(bounds, behavior)
        },
        move |bounds, hitbox, window, _| {
            if !visible {
                return;
            }
            let track = Track::new(bounds, handle.offset(), handle.max());
            let thumb = track.thumb;
            let color = if hovered || dragging.is_some() {
                theme::scrollbar_active()
            } else {
                theme::scrollbar()
            };
            if !overlaid {
                window.paint_quad(fill(bounds, theme::scrollbar_track()));
            }
            window.paint_quad(fill(thumb, color).corner_radii(THUMB / 2.));
            if !MAC {
                paint_arrow(bounds, true, theme::scrollbar(), window);
                paint_arrow(bounds, false, theme::scrollbar(), window);
            }

            let view = window.current_view();
            window.on_mouse_event({
                let (state, handle, hitbox) = (state.clone(), handle.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    cx.stop_propagation();
                    let y = event.position.y;
                    if thumb.contains(&event.position) {
                        handle.set_dragging(true);
                        state.update(cx, |state, cx| {
                            state.grabbed = Some(y - thumb.top());
                            cx.notify();
                        });
                        return;
                    }
                    let distance = if y < bounds.top() + ARROW || y >= bounds.bottom() - ARROW {
                        STEP
                    } else {
                        bounds.size.height * 0.875
                    };
                    let up = y < thumb.top();
                    let target = handle.offset() + if up { -distance } else { distance };
                    handle.scroll_to(target.clamp(px(0.), handle.max()));
                    cx.notify(view);
                }
            });
            window.on_mouse_event({
                let (state, handle) = (state.clone(), handle.clone());
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    if let Some(grabbed) = dragging {
                        cx.stop_propagation();
                        handle.scroll_to(track.offset_at(event.position.y - grabbed));
                        cx.notify(view);
                        return;
                    }
                    let over = hitbox.is_hovered(window) && thumb.contains(&event.position);
                    if over != hovered {
                        state.update(cx, |state, cx| {
                            state.hovered = over;
                            cx.notify();
                        });
                    }
                }
            });
            if dragging.is_some() {
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        cx.stop_propagation();
                        handle.set_dragging(false);
                        state.update(cx, |state, cx| {
                            state.grabbed = None;
                            cx.notify();
                        });
                    }
                });
            }
        },
    );
    div()
        .flex()
        .min_h_0()
        .child(content.flex_1().min_w_0())
        .child(if overlaid {
            // Next to the content, so that it stays above it, but without width.
            let bar = bar.absolute().top_0().bottom_0().right_0().w(WIDTH);
            div().relative().flex_none().child(bar)
        } else {
            let width = if shown { WIDTH } else { px(0.) };
            div().flex().flex_none().child(bar.w(width))
        })
}

impl State {
    /// Shows an overlaid bar for a while, except on the first layout.
    fn scrolled_to(&mut self, offset: Pixels, cx: &mut Context<Self>) {
        if self
            .offset
            .replace(offset)
            .is_some_and(|last| last != offset)
        {
            self.hide = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LINGER).await;
                let _ = this.update(cx, |this, cx| {
                    this.hide = None;
                    cx.notify();
                });
            }));
            cx.notify();
        }
    }
}

/// Where the thumb is, and what each position on the track scrolls to.
struct Track {
    thumb: Bounds<Pixels>,
    top: Pixels,
    travel: Pixels,
    max: Pixels,
}

impl Track {
    fn new(bounds: Bounds<Pixels>, offset: Pixels, max: Pixels) -> Self {
        let view = bounds.size.height;
        let length = (view - ARROW * 2.).max(px(0.));
        let height = (length * (view / (view + max))).max(MIN_THUMB).min(length);
        let (top, travel) = (bounds.top() + ARROW, length - height);
        let y = top + travel * (offset / max).clamp(0., 1.);
        Self {
            thumb: Bounds::new(
                point(bounds.left() + (WIDTH - THUMB) / 2., y),
                size(THUMB, height),
            ),
            top,
            travel,
            max,
        }
    }

    fn offset_at(&self, thumb_top: Pixels) -> Pixels {
        if self.travel <= px(0.) {
            return px(0.);
        }
        self.max * ((thumb_top - self.top) / self.travel).clamp(0., 1.)
    }
}

/// A 9 by 7 pixel triangle, 5 pixels from the end of the track.
fn paint_arrow(bounds: Bounds<Pixels>, up: bool, color: Rgba, window: &mut Window) {
    let middle = bounds.left() + WIDTH / 2.;
    let (tip, base) = if up {
        (bounds.top() + px(5.), bounds.top() + px(12.))
    } else {
        (bounds.bottom() - px(5.), bounds.bottom() - px(12.))
    };
    let mut path = PathBuilder::fill();
    path.move_to(point(middle, tip));
    path.line_to(point(middle + THUMB / 2., base));
    path.line_to(point(middle - THUMB / 2., base));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(offset: f32) -> Track {
        let bounds = Bounds::new(point(px(385.), px(0.)), size(WIDTH, px(300.)));
        Track::new(bounds, px(offset), px(1200.))
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_thumb_matches_electron() {
        // 1500 px of content in 300 px: Electron draws 53 px from y = 18.
        let thumb = track(0.).thumb;
        assert_eq!(thumb.origin, point(px(388.), px(18.)));
        assert!((f32::from(thumb.size.height) - 52.8).abs() < 0.01);
    }

    #[test]
    fn dragging_is_the_inverse_of_drawing() {
        for offset in [0., 300., 1200.] {
            let track = track(offset);
            let dragged = f32::from(track.offset_at(track.thumb.top()));
            assert!((dragged - offset).abs() < 0.1);
        }
        assert_eq!(track(0.).offset_at(px(-50.)), px(0.));
        assert_eq!(track(0.).offset_at(px(900.)), px(1200.));
    }
}
