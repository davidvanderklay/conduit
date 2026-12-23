//! The queue as a list, for the drawer over Home and the one in the player.

use crate::{
    focus::{self, Press as _},
    images::artwork,
    queue::{Action, Queue, QueueItem, moved},
    scrollbar::scrollbar,
    theme::{self, alpha, icon},
    zoom::{px, units},
};
use gpui::{
    App, Context, CursorStyle, Div, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, Rgba,
    ScrollHandle, SharedString, Window, actions, canvas, div, prelude::*, relative,
};

actions!(queue, [Close]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Close, Some("Queue"))]);
}

pub enum QueueEvent {
    Play(QueueItem),
    Close,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    /// The drawer over Home.
    Browse,
    /// Beside a movie in the player.
    Wide,
    /// Beside the episode list in the player, with pictures above the text.
    Compact,
}

impl Style {
    /// The height of a row and the space below it.
    fn row_size(self) -> (f32, f32) {
        match self {
            Self::Compact => (145., 8.),
            _ => (57., 2.),
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    from: usize,
    to: usize,
    start: Pixels,
}

pub struct QueuePanel {
    queue: Entity<Queue>,
    style: Style,
    focus: FocusHandle,
    scroll: ScrollHandle,
    drag: Option<Drag>,
    /// Clearing takes two clicks, so a stray one cannot empty the queue.
    confirming: bool,
}

impl EventEmitter<QueueEvent> for QueuePanel {}

impl QueuePanel {
    pub fn new(queue: Entity<Queue>, style: Style, cx: &mut Context<Self>) -> Self {
        cx.observe(&queue, |this, queue, cx| {
            this.confirming &= !queue.read(cx).items().is_empty();
            // The dragged row may be gone.
            this.drag = None;
            cx.notify();
        })
        .detach();
        Self {
            queue,
            style,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            drag: None,
            confirming: false,
        }
    }

    fn drag_to(&mut self, y: Pixels, done: bool, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        let (height, gap) = self.style.row_size();
        let items = self.queue.read(cx).items();
        let rows = (units(y - drag.start) / (height + gap)).round() as isize;
        let last = items.len().saturating_sub(1);
        drag.to = drag.from.saturating_add_signed(rows).min(last);
        if done {
            let items = moved(items, drag.from, drag.to);
            self.drag = None;
            self.queue.update(cx, |queue, cx| queue.set(items, cx));
        }
        cx.notify();
    }

    fn header(&self, count: usize, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme::zinc_400())
                .hover(|button| button.bg(alpha(theme::white(), 0.1)))
                .child(label)
        };
        div()
            .h(px(36.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .text_size(px(14.))
                    .font_weight(theme::SEMIBOLD)
                    .text_color(theme::white())
                    .child("Queue")
                    .when(count > 0, |title| {
                        title.child(
                            div()
                                .ml(px(4.))
                                .font_weight(gpui::FontWeight::NORMAL)
                                .text_color(theme::zinc_400())
                                .child(format!("· {count}")),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .when(count > 0 && !self.confirming, |buttons| {
                        buttons.child(button("clear", "Clear").on_press(cx.listener(
                            |this, _, _, cx| {
                                this.confirming = true;
                                cx.notify();
                            },
                        )))
                    })
                    .when(count > 0 && self.confirming, |buttons| {
                        buttons
                            .child(
                                button("clear-all", "Clear all")
                                    .font_weight(theme::MEDIUM)
                                    .text_color(theme::red_300())
                                    .on_press(cx.listener(|this, _, _, cx| {
                                        this.queue.update(cx, |queue, cx| queue.clear(cx))
                                    })),
                            )
                            .child(button("keep", "Keep").on_press(cx.listener(
                                |this, _, _, cx| {
                                    this.confirming = false;
                                    cx.notify();
                                },
                            )))
                    })
                    .when(self.style == Style::Browse, |buttons| {
                        buttons.child(
                            div()
                                .id("close-queue")
                                .size(px(32.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(8.))
                                .cursor_pointer()
                                .hover(|button| button.bg(alpha(theme::white(), 0.1)))
                                .on_press(cx.listener(|_, _, _, cx| cx.emit(QueueEvent::Close)))
                                .child(icon("x", px(17.)).text_color(theme::zinc_400())),
                        )
                    }),
            )
    }

    fn row(&self, index: usize, item: &QueueItem, cx: &mut Context<Self>) -> Div {
        let compact = self.style == Style::Compact;
        let (height, gap) = self.style.row_size();
        let dragged = self.drag.is_some_and(|drag| drag.to == index);
        let picture_size = if compact { (168., 94.5) } else { (80., 45.) };
        let picture = div()
            .flex_none()
            .w(px(picture_size.0))
            .h(px(picture_size.1))
            .rounded(px(6.))
            .overflow_hidden()
            .bg(theme::zinc_900())
            .children(
                item.artwork
                    .clone()
                    .or_else(|| item.poster.clone())
                    .map(|url| artwork(url, picture_size).size_full().rounded(px(6.))),
            );
        let text = div()
            .min_w_0()
            .when(!compact, |text| text.flex_1())
            .when(compact, |text| text.w_full())
            .child(
                div()
                    .truncate()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::white())
                    .child(item.name.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(11.))
                    .line_height(px(16.5))
                    .text_color(theme::zinc_400())
                    .child(format!("{} · {}", index + 1, item.detail())),
            );
        let (play, removed) = (item.clone(), item.clone());
        let body = div()
            .id(("play", index))
            .min_w_0()
            .flex_1()
            .flex()
            .cursor_pointer()
            .on_press(cx.listener(move |_, _, _, cx| cx.emit(QueueEvent::Play(play.clone()))))
            .map(|body| {
                if compact {
                    body.flex_col().gap(px(6.)).p(px(4.))
                } else {
                    body.items_center().gap(px(12.)).py(px(6.)).pr(px(36.))
                }
            })
            .child(picture)
            .child(text);
        let grip = div()
            .id(("grip", index))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor(CursorStyle::OpenHand)
            .map(|grip| {
                if compact {
                    grip.absolute()
                        .left(px(4.))
                        .top(px(4.))
                        .size(px(24.))
                        .bg(alpha(theme::black(), 0.7))
                } else {
                    grip.w(px(24.)).h(px(48.))
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.drag = Some(Drag {
                        from: index,
                        to: index,
                        start: event.position.y,
                    });
                    cx.notify();
                }),
            )
            .child(icon("grip-vertical", px(15.)).text_color(theme::zinc_500()));
        let remove = div()
            .id(("remove", index))
            .absolute()
            .right(px(4.))
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|button| button.bg(theme::zinc_700()))
            .top(px(if compact { 4. } else { (height - 28.) / 2. }))
            .on_press_hidden(
                "queue-row",
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .when(compact, |cross| cross.bg(alpha(theme::black(), 0.7)))
                    .child(icon("x", px(15.)).text_color(theme::zinc_300())),
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue.update(cx, |queue, cx| {
                        queue.apply(Action::Remove, removed.clone(), cx)
                    });
                }),
            );
        div()
            .group("queue-row")
            .relative()
            .flex_none()
            .h(px(height))
            .mb(px(gap))
            .flex()
            .rounded(px(8.))
            .when(!compact, |row| row.items_center().gap(px(4.)))
            .map(|row| {
                if dragged {
                    row.bg(theme::zinc_800()).shadow_xl()
                } else {
                    row.hover(|row| row.bg(alpha(theme::white(), 0.07)))
                }
            })
            .map(|row| {
                // The grip lies over the picture in the compact list.
                if compact {
                    row.child(body).child(grip)
                } else {
                    row.child(grip).child(body)
                }
            })
            .child(remove)
    }

    /// Follows the mouse during a drag, wherever it goes.
    fn drag_events(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, dragging) = (cx.entity(), self.drag.is_some());
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if !dragging {
                    return;
                }
                let view = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        view.update(cx, |view, cx| view.drag_to(event.position.y, false, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        this.update(cx, |view, cx| view.drag_to(event.position.y, true, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

impl Focusable for QueuePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for QueuePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        let items = self.queue.read(cx).items();
        let items = match self.drag {
            Some(drag) => moved(items, drag.from, drag.to),
            None => items.to_vec(),
        };
        let browse = self.style == Style::Browse;
        let empty = div()
            .px(px(24.))
            .py(px(if browse { 64. } else { 40. }))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .text_size(px(if browse { 14. } else { 12. }))
            .text_color(theme::zinc_400())
            .when(browse, |empty| {
                empty.child(icon("list-end", px(26.)).text_color(theme::zinc_400()))
            })
            .child("Your queue is empty");
        let rows = div()
            .id("queue-rows")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(8.))
            .map(|rows| {
                if items.is_empty() {
                    rows.child(empty)
                } else {
                    let items = items.iter().enumerate();
                    rows.children(items.map(|(index, item)| self.row(index, item, cx)))
                }
            });
        div()
            .key_context("Queue")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(QueueEvent::Close)))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(if browse { 16. } else { 12. }))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(if browse {
                        theme::zinc_800()
                    } else {
                        alpha(theme::white(), 0.08)
                    })
                    .child(self.header(items.len(), cx)),
            )
            .map(|panel| {
                // The player's drawer scrolls without showing a scrollbar.
                if browse {
                    let scroll = self.scroll.clone();
                    panel.child(scrollbar("queue-scrollbar", &scroll, rows, window, cx).flex_1())
                } else {
                    panel.child(rows.flex_1().min_h_0())
                }
            })
            .child(self.drag_events(cx))
    }
}

/// The queue glyph with the number of queued items.
pub fn queue_icon(count: usize, size: f32, color: Rgba) -> Div {
    div()
        .relative()
        .child(icon("list-video", px(size)).text_color(color))
        .when(count > 0, |glyph| {
            glyph.child(
                div()
                    .absolute()
                    .right(px(-10.))
                    .top(px(-10.))
                    .min_w(px(16.))
                    .px(px(4.))
                    .flex()
                    .justify_center()
                    .rounded_full()
                    .bg(theme::amber_400())
                    .text_size(px(10.))
                    .line_height(px(16.))
                    .font_weight(theme::SEMIBOLD)
                    .text_color(theme::zinc_950())
                    .child(count.min(99).to_string()),
            )
        })
}

/// The latest thing the queue has to say.
pub fn notice(text: SharedString) -> Div {
    div()
        .rounded(px(8.))
        .border_1()
        .border_color(theme::zinc_700())
        .bg(theme::zinc_950())
        .px(px(12.))
        .py(px(8.))
        .text_size(px(12.))
        .line_height(relative(1.33))
        .font_weight(theme::MEDIUM)
        .text_color(theme::zinc_100())
        .shadow_xl()
        .child(text)
}
