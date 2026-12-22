//! The prompt that counts down to the next episode or queued item.
//!
//! Ported from `NextEpisodePrompt` in `apps/web/src/components/player-series.tsx`.

use crate::{
    images::artwork,
    queue::UpNext,
    theme::{self, alpha, icon},
};
use gpui::{Context, EventEmitter, IntoElement, Render, Task, Window, div, prelude::*, px};
use std::time::Duration;

const COUNTDOWN: u32 = 15;
/// The prompt shows this many seconds before the end.
const WINDOW: f64 = 30.;
const WIDTH: f32 = 380.;

pub fn is_near_end(position: f64, duration: f64) -> bool {
    let left = duration - position;
    duration > 0. && left > 0. && left <= WINDOW
}

pub enum PromptEvent {
    WatchNow,
    Dismissed,
}

#[derive(Default)]
pub struct Prompt {
    up_next: Option<UpNext>,
    /// Whether playback is at a point where the prompt belongs.
    due: bool,
    dismissed: bool,
    left: u32,
    countdown: Option<Task<()>>,
}

impl EventEmitter<PromptEvent> for Prompt {}

impl Prompt {
    pub fn up_next(&self) -> Option<&UpNext> {
        self.up_next.as_ref()
    }

    pub fn dismissed(&self) -> bool {
        self.dismissed
    }

    pub fn set_up_next(&mut self, up_next: Option<UpNext>, cx: &mut Context<Self>) {
        let video = |up_next: &Option<UpNext>| up_next.as_ref().map(|next| next.video_id.clone());
        if video(&self.up_next) != video(&up_next) {
            *self = Self {
                due: self.due,
                ..Self::default()
            };
        }
        self.up_next = up_next;
        cx.notify();
    }

    fn visible(&self) -> bool {
        self.due && !self.dismissed && self.up_next.is_some()
    }

    /// Follows playback. The countdown stands still while it is paused.
    pub fn follow(&mut self, due: bool, paused: bool, cx: &mut Context<Self>) {
        if due != self.due {
            self.due = due;
            self.left = COUNTDOWN;
            cx.notify();
        }
        if !self.visible() || paused {
            self.countdown = None;
            return;
        }
        if self.countdown.is_some() {
            return;
        }
        if self.left == 0 {
            self.left = COUNTDOWN;
        }
        self.countdown = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let done = this.update(cx, |this, cx| {
                    this.left -= 1;
                    cx.notify();
                    if this.left == 0 {
                        cx.emit(PromptEvent::WatchNow);
                    }
                    this.left == 0
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissed = true;
        self.countdown = None;
        cx.emit(PromptEvent::Dismissed);
        cx.notify();
    }
}

impl Render for Prompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(next) = self.up_next.clone().filter(|_| self.visible()) else {
            return div().into_any_element();
        };
        let picture_size = (WIDTH - 2., (WIDTH - 2.) / 2.2);
        let close = div()
            .id("dismiss-next")
            .absolute()
            .top(px(8.))
            .right(px(8.))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .bg(alpha(theme::black(), 0.65))
            .hover(|button| button.bg(theme::zinc_800()))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.dismiss(cx);
            }))
            .child(icon("x", px(16.)).text_color(theme::zinc_300()));
        let buttons = div()
            .mt(px(16.))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("dismiss")
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_400())
                    .hover(|button| button.text_color(theme::white()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.dismiss(cx);
                    }))
                    .child("Dismiss"),
            )
            .child(
                theme::button(
                    "watch-now",
                    icon("play", px(16.)).text_color(theme::zinc_950()),
                )
                .font_weight(theme::SEMIBOLD)
                .child(format!("Watch now · {}s", self.left))
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PromptEvent::WatchNow);
                })),
            );
        div()
            .id("next-prompt")
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .relative()
            .w(px(WIDTH))
            .overflow_hidden()
            .rounded(px(16.))
            .border_1()
            .border_color(alpha(theme::white(), 0.12))
            .bg(alpha(theme::zinc_950(), 0.95))
            .shadow_2xl()
            .children(next.artwork.map(|url| {
                artwork(url, picture_size)
                    .w(px(picture_size.0))
                    .h(px(picture_size.1))
                    .rounded_t(px(15.))
            }))
            .child(
                div()
                    .p(px(16.))
                    .child(
                        div()
                            .pr(px(32.))
                            .text_size(px(10.))
                            .line_height(px(16.))
                            .font_weight(theme::SEMIBOLD)
                            .text_color(theme::amber_300())
                            .child(next.heading.to_uppercase()),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .line_clamp(2)
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .font_weight(theme::SEMIBOLD)
                            .text_color(theme::white())
                            .child(next.title),
                    )
                    .children(next.detail.map(|detail| {
                        div()
                            .mt(px(4.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_400())
                            .child(detail)
                    }))
                    .child(buttons),
            )
            .child(close)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_belongs_to_the_last_thirty_seconds() {
        assert!(!is_near_end(69., 100.));
        assert!(is_near_end(70., 100.));
        assert!(!is_near_end(100., 100.));
        assert!(!is_near_end(0., 0.));
    }
}
