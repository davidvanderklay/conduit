//! The window's prompts in the app's own look. `Window::prompt` opens one, and
//! Escape or a click outside answers with its last button.

use crate::{
    focus::{self, Press as _},
    menu::Dismiss,
    theme::{self, alpha},
    zoom::px,
};
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, IntoElement, MouseButton, PromptLevel,
    PromptResponse, Render, SharedString, Task, Window, div, prelude::*,
};

struct Prompt {
    destructive: bool,
    message: SharedString,
    answers: Vec<SharedString>,
    focus: FocusHandle,
}

pub fn install(cx: &mut App) {
    cx.set_prompt_builder(|level, message, _, answers, handle, window, cx| {
        let prompt = cx.new(|cx| Prompt {
            destructive: matches!(level, PromptLevel::Critical),
            message: message.to_owned().into(),
            answers: answers.iter().map(|a| a.label().clone()).collect(),
            focus: cx.focus_handle(),
        });
        handle.with_view(prompt, window, cx)
    });
}

/// Asks before something that cannot be undone.
pub fn confirm(message: &str, action: &str, window: &mut Window, cx: &mut App) -> Task<bool> {
    let answer = window.prompt(
        PromptLevel::Critical,
        message,
        None,
        &[action, "Cancel"],
        cx,
    );
    cx.spawn(async move |_| answer.await == Ok(0))
}

impl Prompt {
    fn answer(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(index));
        // GPUI takes the prompt away without drawing the window again.
        window.refresh();
    }
}

impl EventEmitter<PromptResponse> for Prompt {}

impl Focusable for Prompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Prompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::modal(&self.focus, cx);
        let last = self.answers.len() - 1;
        let answers = self.answers.iter().enumerate().map(|(index, label)| {
            let button = if index == last {
                theme::ghost_button(("answer", index), label.clone())
            } else if self.destructive {
                theme::destructive_button(("answer", index), label.clone())
            } else if index == 0 {
                theme::button(("answer", index), label.clone())
            } else {
                theme::secondary_button(("answer", index), label.clone())
            };
            button.on_press(cx.listener(move |this, _, window, cx| this.answer(index, window, cx)))
        });
        let mut answers: Vec<_> = answers.collect();
        answers.reverse();
        div()
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_action(
                cx.listener(move |this, _: &Dismiss, window, cx| this.answer(last, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.answer(last, window, cx)),
            )
            .occlude()
            .size_full()
            .p(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(theme::black(), 0.75))
            .font(theme::ui_font())
            .text_color(theme::white())
            .child(
                div()
                    .w(px(400.))
                    .p(px(24.))
                    .rounded(px(16.))
                    .border_1()
                    .border_color(theme::zinc_800())
                    .bg(theme::zinc_950())
                    .shadow_2xl()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .font_weight(theme::MEDIUM)
                            .child(self.message.clone()),
                    )
                    .child(
                        div()
                            .mt(px(20.))
                            .flex()
                            .justify_end()
                            .gap(px(12.))
                            .children(answers),
                    ),
            )
    }
}
