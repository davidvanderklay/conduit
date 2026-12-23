//! The window frame. GNOME expects Wayland apps to draw their own title bar
//! and resize edges. On macOS the title bar is the one of the Electron app, around
//! the system's buttons.

use crate::theme::{self, icon};
use gpui::{
    App, Bounds, CursorStyle, Decorations, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Point, ResizeEdge, Size, Window, canvas, div, point, prelude::*, px,
    size,
};

const MAC: bool = cfg!(target_os = "macos");
pub const TITLE: &str = if MAC { "conduit" } else { "Conduit" };
/// Centers the buttons of macOS in the title bar.
pub const TRAFFIC_LIGHTS: Point<Pixels> = point(px(16.), px(13.));
const EDGE: Pixels = px(6.);

/// Wraps a page in the title bar and resize edges. Fullscreen shows neither.
pub fn frame(page: impl IntoElement, window: &Window) -> impl IntoElement {
    let own_frame = matches!(window.window_decorations(), Decorations::Client { .. })
        && !window.is_fullscreen();
    let own_title = own_frame || MAC && !window.is_fullscreen();
    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .font(theme::ui_font())
        .text_color(theme::zinc_100())
        .when(own_title, |frame| frame.child(title_bar(window)))
        .child(div().flex_1().min_h_0().w_full().child(page))
        .when(own_frame && !window.is_maximized(), |frame| {
            frame.child(resize_edges())
        })
}

fn title_bar(window: &Window) -> impl IntoElement {
    let button = |name: &'static str, action: fn(&mut Window, &mut App)| {
        div()
            .id(name)
            .size(px(24.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::zinc_800())
            .hover(|button| button.bg(theme::zinc_700()))
            .child(icon(name, px(13.)).text_color(theme::zinc_200()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| action(window, cx))
    };
    div()
        .h(px(if MAC { 40. } else { 36. }))
        .flex_none()
        .w_full()
        .relative()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(10.))
        .px(px(10.))
        .bg(theme::zinc_900())
        .border_b_1()
        .border_color(theme::zinc_800())
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(theme::SEMIBOLD)
                .text_color(if MAC {
                    theme::zinc_400()
                } else {
                    theme::zinc_300()
                })
                .child(TITLE),
        )
        .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
            if event.click_count == 2 && MAC {
                // Follows the user's setting for double clicks.
                window.titlebar_double_click();
            } else if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .when(!MAC, |bar| {
            bar.child(button("minus", |window, _| window.minimize_window()))
                .child(button(
                    if window.is_maximized() {
                        "copy"
                    } else {
                        "square"
                    },
                    |window, _| window.zoom_window(),
                ))
                .child(button("x", |window, _| window.remove_window()))
        })
}

fn resize_edges() -> impl IntoElement {
    canvas(
        |bounds, window, _| {
            let Size { width, height } = bounds.size;
            [
                (point(px(0.), px(0.)), size(width, EDGE)),
                (point(px(0.), height - EDGE), size(width, EDGE)),
                (point(px(0.), px(0.)), size(EDGE, height)),
                (point(width - EDGE, px(0.)), size(EDGE, height)),
            ]
            .map(|(origin, size)| {
                window.insert_hitbox(Bounds { origin, size }, HitboxBehavior::BlockMouse)
            })
        },
        |bounds, hitboxes, window, _| {
            if let Some(edge) = edge_at(window.mouse_position(), bounds.size) {
                for hitbox in &hitboxes {
                    window.set_cursor_style(cursor(edge), hitbox);
                }
            }
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble()
                    && event.button == MouseButton::Left
                    && hitboxes.iter().any(|hitbox| hitbox.is_hovered(window))
                    && let Some(edge) = edge_at(event.position, bounds.size)
                {
                    window.start_window_resize(edge);
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

fn edge_at(position: Point<Pixels>, window: Size<Pixels>) -> Option<ResizeEdge> {
    let corner = EDGE * 3.;
    let near = |distance: Pixels, reach: Pixels| distance < reach;
    let (left, right) = (position.x, window.width - position.x);
    let (top, bottom) = (position.y, window.height - position.y);
    if ![left, right, top, bottom]
        .iter()
        .any(|distance| near(*distance, EDGE))
    {
        return None;
    }
    Some(
        match (
            near(top, corner),
            near(bottom, corner),
            near(left, corner),
            near(right, corner),
        ) {
            (true, _, true, _) => ResizeEdge::TopLeft,
            (true, _, _, true) => ResizeEdge::TopRight,
            (_, true, true, _) => ResizeEdge::BottomLeft,
            (_, true, _, true) => ResizeEdge::BottomRight,
            (true, ..) => ResizeEdge::Top,
            (_, true, ..) => ResizeEdge::Bottom,
            (_, _, true, _) => ResizeEdge::Left,
            _ => ResizeEdge::Right,
        },
    )
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}
