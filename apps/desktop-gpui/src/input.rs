//! A one-line text field. GPUI has none, so this covers only what the sign-in
//! form needs: typing at the end, delete, paste, and hidden passwords. It has
//! no cursor movement, selection or input-method support.

use crate::theme::{self, alpha};
use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    Render, SharedString, Window, div, prelude::*, px,
};

pub struct TextField {
    focus: FocusHandle,
    label: SharedString,
    placeholder: SharedString,
    text: String,
    secret: bool,
}

/// Enter was pressed.
pub struct Submitted;

impl EventEmitter<Submitted> for TextField {}

impl TextField {
    pub fn new(
        label: &'static str,
        placeholder: &'static str,
        secret: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            label: label.into(),
            placeholder: placeholder.into(),
            text: String::new(),
            secret,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.control || key.modifiers.platform;
        match key.key.as_str() {
            "enter" => cx.emit(Submitted),
            "tab" if key.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "backspace" if command => self.text.clear(),
            "backspace" => {
                self.text.pop();
            }
            "v" if command => {
                let pasted = cx.read_from_clipboard().and_then(|item| item.text());
                self.text
                    .extend(pasted.iter().flat_map(|text| text.trim().chars()));
            }
            _ if command || key.modifiers.alt => return,
            _ => match &key.key_char {
                Some(typed) if !typed.chars().any(char::is_control) => self.text.push_str(typed),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let shown: SharedString = match () {
            _ if self.text.is_empty() => self.placeholder.clone(),
            _ if self.secret => "•".repeat(self.text.chars().count()).into(),
            _ => self.text.clone().into(),
        };
        let cursor = div().w(px(1.)).h(px(18.)).flex_none().bg(theme::zinc_100());
        div()
            .child(
                div()
                    .mb(px(8.))
                    .text_size(px(14.))
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_300())
                    .child(self.label.clone()),
            )
            .child(
                div()
                    .id(self.label.clone())
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key_down))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                    }))
                    .h(px(44.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if focused {
                        alpha(theme::amber_400(), 0.7)
                    } else {
                        theme::zinc_700()
                    })
                    .bg(theme::zinc_950())
                    .cursor_text()
                    .text_size(px(14.))
                    .when(self.text.is_empty(), |field| {
                        field
                            .when(focused, |field| field.child(cursor))
                            .child(div().text_color(theme::zinc_500()).child(shown.clone()))
                    })
                    .when(!self.text.is_empty(), |field| {
                        let cursor = div().w(px(1.)).h(px(18.)).flex_none().bg(theme::zinc_100());
                        field
                            .child(div().child(shown))
                            .when(focused, |field| field.child(cursor))
                    }),
            )
    }
}
