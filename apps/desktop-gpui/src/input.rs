//! A one-line text field. GPUI has none; this follows its `input` example.

use crate::theme::{self, alpha, icon};
use gpui::{
    App, Bounds, BoxShadow, ClipboardItem, Context, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, IntoElement, KeyBinding,
    KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Render, ShapedLine, SharedString, Stateful, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, actions, canvas, div, fill, point, prelude::*, px, relative, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation as _;

const LINE: f32 = 20.;
const HIDDEN: &str = "•";
const MAC: bool = cfg!(target_os = "macos");

actions!(input, [Cut, Copy, Paste, SelectAll]);

pub fn bind_keys(cx: &mut App) {
    let context = Some("TextField");
    let [cut, copy, paste, select_all] = if MAC {
        ["cmd-x", "cmd-c", "cmd-v", "cmd-a"]
    } else {
        ["ctrl-x", "ctrl-c", "ctrl-v", "ctrl-a"]
    };
    cx.bind_keys([
        KeyBinding::new(cut, Cut, context),
        KeyBinding::new(copy, Copy, context),
        KeyBinding::new(paste, Paste, context),
        KeyBinding::new(select_all, SelectAll, context),
    ]);
}

#[derive(Clone, Copy, PartialEq)]
enum Size {
    /// For signing in, with a small label.
    Large,
    /// For dialogs and settings.
    Compact,
    /// Looks like plain text until it is used.
    Inline,
    /// Someone else draws the box.
    Bare,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    /// Shows dots.
    Password,
    /// Has a magnifying glass, a button that clears it, and no label.
    Search,
}

pub struct TextField {
    focus: FocusHandle,
    label: SharedString,
    placeholder: SharedString,
    kind: Kind,
    size: Size,
    text: String,
    /// Where typing goes, in bytes. The caret is at `selected.end`, or at the
    /// start when `reversed`.
    selected: Range<usize>,
    reversed: bool,
    /// Text an input method is still composing.
    composing: Option<Range<usize>>,
    selecting: bool,
    /// How far a long text is scrolled to the left.
    scroll: Pixels,
    /// The last drawn line and where it began.
    line: Option<(ShapedLine, Bounds<Pixels>)>,
}

/// Enter was pressed.
pub struct Submitted;

impl EventEmitter<Submitted> for TextField {}

impl TextField {
    pub fn new(
        label: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        kind: Kind,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            label: label.into(),
            placeholder: placeholder.into(),
            kind,
            size: Size::Large,
            text: String::new(),
            selected: 0..0,
            reversed: false,
            composing: None,
            selecting: false,
            scroll: px(0.),
            line: None,
        }
    }

    /// The smaller field of dialogs and settings.
    pub fn compact(mut self) -> Self {
        self.size = Size::Compact;
        self
    }

    /// Text that can be edited in place.
    pub fn inline(mut self) -> Self {
        self.size = Size::Inline;
        self
    }

    /// Only the text. The caller draws a box around it.
    pub fn bare(mut self) -> Self {
        self.size = Size::Bare;
        self
    }

    /// Moves to the first field without text. `true` when there is none.
    pub fn filled<'a>(
        fields: impl IntoIterator<Item = &'a Entity<Self>>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let mut fields = fields.into_iter();
        let empty = fields.find(|field| field.read(cx).text.trim().is_empty());
        if let Some(field) = empty {
            window.focus(&field.focus_handle(cx), cx);
        }
        empty.is_none()
    }

    pub fn set_label(
        &mut self,
        label: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.label = label.into();
        self.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.composing = None;
        self.move_to(self.text.len(), cx);
    }

    fn caret(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let anchor = if self.reversed {
            self.selected.end
        } else {
            self.selected.start
        };
        self.reversed = offset < anchor;
        self.selected = offset.min(anchor)..offset.max(anchor);
        cx.notify();
    }

    /// Where the character or word next to the caret ends.
    fn step(&self, forward: bool, word: bool) -> usize {
        let caret = self.caret();
        // Words of a password are nobody's business.
        if word && self.kind == Kind::Password {
            return if forward { self.text.len() } else { 0 };
        }
        if forward {
            let rest = &self.text[caret..];
            let end = if word {
                let mut words = rest.unicode_word_indices();
                if cfg!(windows) {
                    // Windows goes on to where the next word starts.
                    words.find(|(at, _)| *at > 0).map(|(at, _)| at)
                } else {
                    words.next().map(|(at, word)| at + word.len())
                }
            } else {
                rest.graphemes(true).next().map(str::len)
            };
            caret + end.unwrap_or(rest.len())
        } else {
            let before = &self.text[..caret];
            let start = if word {
                before.unicode_word_indices().next_back()
            } else {
                before.grapheme_indices(true).next_back()
            };
            start.map_or(0, |(at, _)| at)
        }
    }

    fn insert(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.text.replace_range(range.clone(), text);
        self.composing = None;
        self.move_to(range.start + text.len(), cx);
    }

    /// Where an arrow or delete key goes. On macOS Option means a word and Cmd
    /// the whole line. Elsewhere Ctrl means a word.
    fn target(&self, forward: bool, modifiers: Modifiers) -> usize {
        if MAC && modifiers.platform {
            return if forward { self.text.len() } else { 0 };
        }
        let word = if MAC {
            modifiers.alt
        } else {
            modifiers.control
        };
        self.step(forward, word)
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.text.len(), cx);
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        if self.copy(cx) {
            self.insert(self.selected.clone(), "", cx);
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.trim().replace(['\r', '\n'], " ");
            self.insert(self.selected.clone(), &text, cx);
        }
    }

    fn copy(&self, cx: &mut Context<Self>) -> bool {
        if self.selected.is_empty() || self.kind == Kind::Password {
            return false;
        }
        let text = self.text[self.selected.clone()].to_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // These keys belong to the input method while it composes.
        if self.composing.is_some() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.alt && !MAC {
            return;
        }
        let key = event.keystroke.key.as_str();
        match key {
            "enter" => cx.emit(Submitted),
            "tab" if modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" if self.kind == Kind::Search && !self.text.is_empty() => {
                self.set_text("", cx);
            }
            "left" | "right" | "home" | "end" => {
                let to = match key {
                    "home" => 0,
                    "end" => self.text.len(),
                    // Without shift an arrow first leaves the selection.
                    "left" if !modifiers.shift && !self.selected.is_empty() => self.selected.start,
                    "right" if !modifiers.shift && !self.selected.is_empty() => self.selected.end,
                    key => self.target(key == "right", modifiers),
                };
                if modifiers.shift {
                    self.select_to(to, cx);
                } else {
                    self.move_to(to, cx);
                }
            }
            "backspace" | "delete" => {
                if self.selected.is_empty() {
                    let to = self.target(key == "delete", modifiers);
                    self.select_to(to, cx);
                }
                self.insert(self.selected.clone(), "", cx);
            }
            // Typed text arrives through the input handler below.
            _ => return,
        }
        cx.stop_propagation();
    }

    /// What is drawn, and the place in it of an offset in the text.
    fn shown(&self) -> SharedString {
        if self.kind == Kind::Password {
            HIDDEN.repeat(self.text.chars().count()).into()
        } else {
            self.text.clone().into()
        }
    }

    fn to_shown(&self, offset: usize) -> usize {
        if self.kind == Kind::Password {
            self.text[..offset].chars().count() * HIDDEN.len()
        } else {
            offset
        }
    }

    fn offset_in_text(&self, offset: usize) -> usize {
        if self.kind == Kind::Password {
            let mut starts = self.text.char_indices().map(|(at, _)| at);
            starts.nth(offset / HIDDEN.len()).unwrap_or(self.text.len())
        } else {
            offset
        }
    }

    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let Some((line, bounds)) = &self.line else {
            return 0;
        };
        let x = position.x - bounds.left() + self.scroll;
        self.offset_in_text(line.closest_index_for_x(x))
            .min(self.text.len())
    }

    fn utf8_offset(&self, offset: usize) -> usize {
        let mut units = 0;
        let mut chars = self.text.char_indices();
        chars
            .find(|(_, char)| {
                let found = units >= offset;
                units += char.len_utf16();
                found
            })
            .map_or(self.text.len(), |(at, _)| at)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.utf8_offset(range.start)..self.utf8_offset(range.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let units = |offset: usize| self.text[..offset].encode_utf16().count();
        units(range.start)..units(range.end)
    }

    /// The line of text, with the caret, the selection and the input handler.
    fn line(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let field: Entity<Self> = cx.entity();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let focus = field.read(cx).focus.clone();
                window.handle_input(&focus, ElementInputHandler::new(bounds, field.clone()), cx);
                field.update(cx, |field, cx| field.paint(bounds, window, cx));
            },
        )
        .flex_1()
        .h(px(LINE))
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let style = window.text_style();
        let empty = self.text.is_empty();
        let text = if empty {
            self.placeholder.clone()
        } else {
            self.shown()
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color: match (empty, self.kind) {
                (true, Kind::Search) => theme::zinc_500().into(),
                (true, _) => theme::zinc_600().into(),
                (false, _) => style.color,
            },
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match &self.composing {
            Some(range) if !empty => {
                let (start, end) = (self.to_shown(range.start), self.to_shown(range.end));
                let underline = Some(UnderlineStyle {
                    color: Some(run.color),
                    thickness: px(1.),
                    wavy: false,
                });
                let part = |len| TextRun { len, ..run.clone() };
                let composed = TextRun {
                    underline,
                    ..part(end - start)
                };
                [part(start), composed, part(text.len() - end)]
                    .into_iter()
                    .filter(|run| run.len > 0)
                    .collect()
            }
            _ => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let x = |offset: usize| {
            if empty {
                px(0.)
            } else {
                line.x_for_index(self.to_shown(offset))
            }
        };
        let caret = x(self.caret());
        let (from, to) = (x(self.selected.start), x(self.selected.end));
        // Keeps the caret in view, and no empty space on the right.
        let caret_width = px(1.);
        let width = bounds.size.width - caret_width;
        let content = if empty { px(0.) } else { line.width };
        self.scroll = self
            .scroll
            .min(caret)
            .max(caret - width)
            .min((content - width).max(px(0.)))
            .max(px(0.));
        let origin = point(bounds.left() - self.scroll, bounds.top());
        let focused = self.focus.is_focused(window);
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if focused && from != to {
                let area = Bounds::new(
                    origin + point(from, px(0.)),
                    size(to - from, bounds.size.height),
                );
                window.paint_quad(fill(area, alpha(theme::amber_400(), 0.35)));
            }
            let height = bounds.size.height;
            if let Err(error) = line.paint(origin, height, TextAlign::Left, None, window, cx) {
                eprintln!("could not draw a text field: {error:#}");
            }
            if focused && from == to {
                let area = Bounds::new(
                    origin + point(caret, px(1.)),
                    size(caret_width, height - px(2.)),
                );
                window.paint_quad(fill(area, theme::zinc_100()));
            }
        });
        self.line = Some((line, bounds));
    }

    /// The box around the line, which takes the keyboard and the mouse.
    fn frame(&self, focused: bool, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let search = self.kind == Kind::Search;
        let (compact, inline) = (self.size == Size::Compact, self.size == Size::Inline);
        let bare = self.size == Size::Bare;
        div()
            .id(self.label.clone())
            .key_context("TextField")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|this, _: &Cut, _, cx| this.cut(cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                this.copy(cx);
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.selecting = true;
                    let offset = this.offset_at(event.position);
                    match event.click_count {
                        1 if event.modifiers.shift => this.select_to(offset, cx),
                        1 => this.move_to(offset, cx),
                        2 => {
                            this.move_to(offset, cx);
                            this.move_to(this.step(false, true), cx);
                            this.select_to(this.step(true, true), cx);
                            this.selecting = false;
                        }
                        _ => {
                            this.select_all(cx);
                            this.selecting = false;
                        }
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.selecting && event.dragging() {
                    this.select_to(this.offset_at(event.position), cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.selecting = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.selecting = false),
            )
            // Like a browser: a click elsewhere takes the keyboard away.
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                if this.focus.is_focused(window) {
                    window.blur(cx);
                }
            }))
            .h(px(match self.size {
                Size::Inline | Size::Bare => 28.,
                _ => 40.,
            }))
            .px(px(match self.size {
                Size::Inline => 5.,
                Size::Bare => 7.,
                _ => 12.,
            }))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(match self.size {
                _ if search && !compact => 12.,
                Size::Inline => 6.,
                _ => 8.,
            }))
            .border_1()
            .border_color(match focused {
                _ if bare => alpha(theme::white(), 0.),
                true => alpha(theme::amber_400(), 0.7),
                false if inline => alpha(theme::white(), 0.),
                false => theme::zinc_800(),
            })
            .bg(if search && !compact {
                alpha(theme::zinc_900(), 0.8)
            } else if bare || inline && !focused {
                alpha(theme::zinc_950(), 0.)
            } else {
                theme::zinc_950()
            })
            .when(inline && !focused, |frame| {
                frame.hover(|frame| frame.bg(alpha(theme::white(), 0.04)))
            })
            .when(inline, |frame| frame.font_weight(theme::MEDIUM))
            .when(search && focused, |frame| {
                frame.shadow(vec![BoxShadow {
                    color: alpha(theme::amber_400(), 0.15).into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(2.),
                    inset: false,
                }])
            })
            .cursor_text()
            .text_size(px(14.))
            .text_color(theme::white())
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let range = self.composing.as_ref()?;
        Some(self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.range_from_utf16(&range))
            .or_else(|| self.composing.clone())
            .unwrap_or_else(|| self.selected.clone());
        let text: String = text.chars().filter(|char| !char.is_control()).collect();
        self.insert(range, &text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = range
            .as_ref()
            .map(|range| self.utf8_offset(range.start))
            .or_else(|| self.composing.as_ref().map(|range| range.start))
            .unwrap_or(self.selected.start);
        self.replace_text_in_range(range, text, window, cx);
        self.composing = (!text.is_empty()).then_some(start..self.selected.end);
        if let Some(selected) = selected {
            let base = self.text[..start].encode_utf16().count();
            self.selected = self.range_from_utf16(&(base + selected.start..base + selected.end));
        }
        cx.notify();
    }

    /// Tells the input method where to put its window.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range);
        let (line, _) = self.line.as_ref()?;
        let x = |offset| bounds.left() - self.scroll + line.x_for_index(self.to_shown(offset));
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let offset = self.offset_at(point);
        Some(self.range_to_utf16(&(0..offset)).end)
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
        let frame = self.frame(focused, cx);
        if self.kind != Kind::Search {
            let (text, color) = match self.size {
                Size::Large => (12., theme::zinc_400()),
                _ => (14., theme::zinc_300()),
            };
            let label = (!self.label.is_empty()).then(|| {
                div()
                    .mb(px(8.))
                    .text_size(px(text))
                    .line_height(relative(4. / 3.))
                    .font_weight(theme::MEDIUM)
                    .text_color(color)
                    .child(self.label.clone())
            });
            return div().children(label).child(frame.child(self.line(cx)));
        }
        let clear = (!self.text.is_empty()).then(|| {
            div()
                .id("clear-text")
                .mr(px(-6.))
                .size(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|button| button.bg(theme::zinc_800()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| this.set_text("", cx)))
                .child(icon("x", px(15.)).text_color(theme::zinc_400()))
        });
        div().w_full().child(
            frame
                .child(icon("search", px(17.)).text_color(theme::zinc_400()))
                .child(self.line(cx))
                .children(clear),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    const WORD: &str = if MAC { "alt" } else { "ctrl" };

    fn field(kind: Kind, cx: &mut TestAppContext) -> (Entity<TextField>, &mut VisualTestContext) {
        cx.update(bind_keys);
        let (field, cx) = cx.add_window_view(|_, cx| TextField::new("Field", "", kind, cx));
        field.update_in(cx, |field, window, cx| window.focus(&field.focus, cx));
        cx.run_until_parked();
        (field, cx)
    }

    #[gpui::test]
    fn typing_goes_to_the_caret(cx: &mut TestAppContext) {
        let (field, cx) = field(Kind::Text, cx);
        cx.simulate_input("Amlie");
        cx.simulate_keystrokes("left left left");
        cx.simulate_input("é");
        field.read_with(cx, |field, _| assert_eq!(field.text(), "Amélie"));
        cx.simulate_keystrokes("backspace home delete");
        field.read_with(cx, |field, _| assert_eq!(field.text(), "mlie"));
    }

    #[gpui::test]
    fn whole_words_are_selected_and_replaced(cx: &mut TestAppContext) {
        let (field, cx) = field(Kind::Text, cx);
        cx.simulate_input("the big film");
        cx.simulate_keystrokes(&format!("{WORD}-shift-left secondary-x"));
        field.read_with(cx, |field, _| assert_eq!(field.text(), "the big "));
        cx.simulate_keystrokes(&format!("{WORD}-backspace secondary-v"));
        field.read_with(cx, |field, _| assert_eq!(field.text(), "the film"));
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("new");
        field.read_with(cx, |field, _| assert_eq!(field.text(), "new"));
    }

    #[gpui::test]
    fn the_next_word_is_where_the_system_puts_it(cx: &mut TestAppContext) {
        let (field, cx) = field(Kind::Text, cx);
        cx.simulate_input("the big film");
        cx.simulate_keystrokes(&format!("home {WORD}-right"));
        cx.simulate_input("X");
        let expected = if cfg!(windows) {
            "the Xbig film"
        } else {
            "theX big film"
        };
        field.read_with(cx, |field, _| assert_eq!(field.text(), expected));
        cx.simulate_keystrokes(&format!("{WORD}-right {WORD}-right {WORD}-right"));
        cx.simulate_input("Y");
        field.read_with(cx, |field, _| assert!(field.text().ends_with("filmY")));
    }

    #[gpui::test]
    fn an_input_method_replaces_what_it_composes(cx: &mut TestAppContext) {
        let (field, cx) = field(Kind::Text, cx);
        cx.simulate_input("a ");
        field.update_in(cx, |field, window, cx| {
            field.replace_and_mark_text_in_range(None, "に", None, window, cx);
            field.replace_and_mark_text_in_range(None, "にほ", Some(2..2), window, cx);
            assert_eq!(field.marked_text_range(window, cx), Some(2..4));
            field.replace_text_in_range(None, "日本", window, cx);
            assert_eq!(field.marked_text_range(window, cx), None);
            assert_eq!(field.text(), "a 日本");
        });
    }

    #[gpui::test]
    fn passwords_are_never_shown_or_copied(cx: &mut TestAppContext) {
        let (field, cx) = field(Kind::Password, cx);
        cx.simulate_input("pässword");
        cx.simulate_keystrokes("secondary-a secondary-c secondary-x");
        field.read_with(cx, |field, _| {
            assert_eq!(field.text(), "pässword");
            assert_eq!(field.shown().as_ref(), "••••••••");
            // Between "ä", which takes two bytes, and "s".
            assert_eq!((field.to_shown(3), field.offset_in_text(6)), (6, 3));
        });
        assert!(cx.read_from_clipboard().is_none());
    }

    #[gpui::test]
    fn escape_clears_a_search(cx: &mut TestAppContext) {
        let (field, cx) = field(Kind::Search, cx);
        cx.simulate_input("film");
        cx.simulate_keystrokes("escape");
        field.read_with(cx, |field, _| assert_eq!(field.text(), ""));
    }
}
