//! The audio and subtitle menus and the "Sync by ear" card. Ported from
//! `electron-player-overlay.tsx` and `subtitle-sync-by-ear.tsx` in
//! `apps/web/src/components`.

use super::{BUTTON, BUTTON_GAP, Choice, PlayerView, SIDE, SOURCE_BUTTON, zoom};
use crate::{
    api::Subtitle,
    languages::Choices,
    preferences::{self, SUBTITLE_POSITION},
    scrollbar::scrollbar,
    subtitle_sync::{self, STEP, format_delay},
    theme::{self, alpha, icon},
    video::{Track, TrackKind},
};
use conduit_core::{
    language,
    media::{AudioTrackInfo, audio_track_display},
};
use gpui::{
    AnyElement, Context, Div, ElementId, IntoElement, MouseButton, ScrollHandle, SharedString,
    Stateful, Task, Window, div, prelude::*, px,
};
use std::time::{Duration, Instant};

const WIDTH: f32 = 736.;
const SOURCES_WIDTH: f32 = 400.;
/// Of the columns in the subtitle menu.
const HEIGHT: f32 = 320.;
const PADDING: f32 = 8.;
const GAP: f32 = 12.;
/// How far the menus stay from the bottom of the window, above the seek bar.
const BOTTOM: f32 = 104.;
const SPEEDS: [f64; 6] = [2., 1.5, 1.25, 1., 0.75, 0.5];
/// The group of subtitles in an unknown language.
const UNKNOWN: &str = "und";

#[derive(Clone, Copy, PartialEq)]
pub enum Menu {
    Audio,
    Subtitles,
    Speed,
    Sources,
}

pub struct AddonSubtitle {
    pub url: String,
    pub lang: String,
    /// The language, with a number when there are several: "English 2".
    pub name: String,
}

/// What belongs to the menus while a video plays.
pub struct TrackMenus {
    pub open: Option<Menu>,
    /// The language whose subtitles are listed.
    language: Option<String>,
    languages_scroll: ScrollHandle,
    variants_scroll: ScrollHandle,
    /// In milliseconds.
    pub delay: i64,
    /// Repeats a delay button while it is held.
    held: Option<Task<()>>,
    auto_sync: AutoSync,
    by_ear: Option<ByEar>,
}

#[derive(Default)]
enum AutoSync {
    #[default]
    Idle,
    Running,
    Done(SharedString),
}

/// The card is open. It keeps the first of the two moments it needs.
#[derive(Default)]
struct ByEar {
    first: Option<(Mark, f64)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Heard,
    Saw,
}

/// The subtitles in one language.
struct Group {
    code: String,
    label: String,
    variants: Vec<Variant>,
}

struct Variant {
    choice: Choice,
    name: String,
    detail: String,
    selected: bool,
}

impl TrackMenus {
    pub fn new(delay: i64) -> Self {
        Self {
            open: None,
            language: None,
            languages_scroll: ScrollHandle::new(),
            variants_scroll: ScrollHandle::new(),
            delay,
            held: None,
            auto_sync: AutoSync::Idle,
            by_ear: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some() || self.by_ear.is_some()
    }

    /// Closes the menu or the card. Tells whether one was open.
    pub fn close(&mut self) -> bool {
        self.open.take().is_some() || self.by_ear.take().is_some()
    }
}

impl PlayerView {
    pub fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        let menus = &mut self.menus;
        menus.open = (menus.open != Some(menu)).then_some(menu);
        menus.languages_scroll = ScrollHandle::new();
        menus.variants_scroll = ScrollHandle::new();
        if let AutoSync::Done(_) = menus.auto_sync {
            menus.auto_sync = AutoSync::Idle;
        }
        if menu == Menu::Subtitles && self.menus.language.is_none() {
            let active = self.subtitle_groups().into_iter().find(Group::selected);
            self.menus.language = active.map(|group| group.code);
        }
        self.show_controls(cx);
        cx.notify();
    }

    /// Sorted by name, with the unknown language last.
    fn subtitle_groups(&self) -> Vec<Group> {
        let tracks = self.snapshot.tracks.iter();
        let tracks = tracks.filter(|track| track.kind == TrackKind::Sub);
        // Loaded add-on subtitles keep their place among the add-ons.
        let (loaded, embedded): (Vec<_>, Vec<_>) = tracks.partition(|track| track.external);
        let embedded = embedded.into_iter().map(|track| {
            let variant = Variant {
                choice: Choice::Track(Some(track.id)),
                name: embedded_name(track.title.as_deref(), track.lang.as_deref()),
                detail: track_detail(track),
                selected: track.selected,
            };
            (track.lang.as_deref().or(track.title.as_deref()), variant)
        });
        let addons = self.addon_subtitles.iter().map(|subtitle| {
            let track = loaded
                .iter()
                .find(|track| track.external_filename.as_ref() == Some(&subtitle.url));
            let selected = track.is_some_and(|track| track.selected);
            let detail = match (&self.picked_subtitle, track) {
                (Some((request, url)), _) if *url == subtitle.url && !selected => {
                    if self.snapshot.failed_subtitle == Some(*request) {
                        "Could not be loaded".into()
                    } else {
                        "Loading…".into()
                    }
                }
                (_, Some(track)) => track_detail(track),
                _ => format!("{} · External", subtitle.lang),
            };
            let variant = Variant {
                choice: Choice::Addon(subtitle.url.clone()),
                name: format!("{} · External", subtitle.name),
                detail,
                selected,
            };
            (Some(subtitle.lang.as_str()), variant)
        });
        let mut groups: Vec<Group> = Vec::new();
        for (lang, variant) in embedded.chain(addons) {
            let code = language::track_language_code(lang, lang).unwrap_or_else(|| UNKNOWN.into());
            match groups.iter_mut().find(|group| group.code == code) {
                Some(group) => group.variants.push(variant),
                None => groups.push(Group {
                    label: language_name(lang, lang).unwrap_or_else(|| "Unknown language".into()),
                    code,
                    variants: vec![variant],
                }),
            }
        }
        groups.sort_by(|a, b| {
            (a.code == UNKNOWN, a.label.as_str()).cmp(&(b.code == UNKNOWN, b.label.as_str()))
        });
        groups
    }

    /// Lists a language's subtitles and picks one. Embedded ones go first.
    fn choose_language(&mut self, code: &str, cx: &mut Context<Self>) {
        self.menus.language = Some(code.to_owned());
        self.menus.variants_scroll = ScrollHandle::new();
        let groups = self.subtitle_groups();
        let group = groups.into_iter().find(|group| group.code == code);
        if let Some(variant) = group.and_then(|group| group.variants.into_iter().next()) {
            self.choose(TrackKind::Sub, &variant.choice, cx);
        }
    }

    fn move_subtitles(&mut self, change: i32, cx: &mut Context<Self>) {
        let position = preferences::get().subtitle_position;
        let (top, bottom) = SUBTITLE_POSITION.into_inner();
        let position = position.saturating_add_signed(change).clamp(top, bottom);
        preferences::update(|preferences| preferences.subtitle_position = position);
        cx.background_executor()
            .spawn(async { preferences::save() })
            .detach();
        self.set("sub-pos", &position.to_string());
        cx.notify();
    }

    fn set_delay(&mut self, delay: i64, cx: &mut Context<Self>) {
        self.menus.delay = delay;
        self.set("sub-delay", &format!("{:.1}", delay as f64 / 1000.));
        self.remember(Choices::delay(delay), cx);
        cx.notify();
    }

    fn change_delay(&mut self, change: i64, cx: &mut Context<Self>) {
        self.set_delay(subtitle_sync::change_delay(self.menus.delay, change), cx);
    }

    /// Steps once, and goes on while the button is held.
    fn hold_delay(&mut self, direction: i64, cx: &mut Context<Self>) {
        self.change_delay(direction * STEP, cx);
        self.menus.held = Some(cx.spawn(async move |this, cx| {
            let start = Instant::now();
            let mut wait = Duration::from_millis(400);
            loop {
                cx.background_executor().timer(wait).await;
                wait = Duration::from_millis(100);
                let step = direction * subtitle_sync::held_step(start.elapsed());
                let held = this.update(cx, |this, cx| {
                    // The button is gone when the menu is closed.
                    let held = this.menus.open == Some(Menu::Subtitles);
                    if held {
                        this.change_delay(step, cx);
                    }
                    held
                });
                if !matches!(held, Ok(true)) {
                    return;
                }
            }
        }));
    }

    fn start_auto_sync(&mut self, cx: &mut Context<Self>) {
        if let AutoSync::Running = self.menus.auto_sync {
            return;
        }
        cx.notify();
        let mut tracks = self.snapshot.tracks.iter();
        let selected = tracks.find(|track| track.kind == TrackKind::Sub && track.selected);
        let Some(subtitle) = selected.and_then(|track| track.external_filename.clone()) else {
            let hint = "Choose an add-on subtitle to sync.";
            self.menus.auto_sync = AutoSync::Done(hint.into());
            return;
        };
        self.menus.auto_sync = AutoSync::Running;
        let sync = subtitle_sync::auto_sync(self.url.clone(), subtitle);
        cx.spawn(async move |this, cx| {
            let result = sync.await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(delay) = result {
                    this.set_delay(delay, cx);
                }
                let text = result.err().unwrap_or("Matched the embedded subtitles.");
                this.menus.auto_sync = AutoSync::Done(text.into());
                cx.notify();
            });
        })
        .detach();
    }

    /// Someone heard a line or saw its subtitle. With both, the subtitles move
    /// by the time between them.
    fn mark(&mut self, mark: Mark, cx: &mut Context<Self>) {
        let now = self.position();
        let Some(card) = &mut self.menus.by_ear else {
            return;
        };
        match card.first.take() {
            Some((first, at)) if first != mark => {
                let later = if mark == Mark::Heard {
                    now - at
                } else {
                    at - now
                };
                self.change_delay((later * 1000.).round() as i64, cx);
            }
            _ => card.first = Some((mark, now)),
        }
        cx.notify();
    }

    pub fn track_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menus.open?;
        let viewport = window.viewport_size();
        let zoom = zoom(window);
        let bottom = BOTTOM * zoom;
        let height = f32::from(viewport.height);
        let max_height = (height * 0.7).min(height - bottom - 24.);
        let (title, width, buttons_after) = match menu {
            Menu::Subtitles => ("Subtitles", WIDTH, 1.),
            Menu::Audio => ("Audio", WIDTH, 2.),
            Menu::Speed => ("Playback speed", 200., 3.),
            Menu::Sources => return self.source_menu(window),
        };
        let width = width.min(f32::from(viewport.width) - 32.);
        // Each menu ends where its button does.
        let right = (SIDE + buttons_after * (BUTTON + BUTTON_GAP)) * zoom;
        let content = match menu {
            Menu::Speed => self.speeds(cx).into_any_element(),
            Menu::Sources => return None,
            Menu::Audio => self.audio_tracks(window, cx).into_any_element(),
            Menu::Subtitles => {
                let height = HEIGHT.min(max_height - 50.);
                self.subtitle_columns(width - 2. * PADDING - 2., height, window, cx)
                    .into_any_element()
            }
        };
        let header = div()
            .flex_none()
            .px(px(8.))
            .pt(px(4.))
            .pb(px(8.))
            .flex()
            .items_center()
            .justify_between()
            .child(heading(title))
            .child(
                close_button("close-menu").on_click(cx.listener(|this, _, _, cx| {
                    this.menus.close();
                    cx.notify();
                })),
            );
        let panel = panel("track-menu")
            .right(px(right.min(f32::from(viewport.width) - width - 12.)))
            .bottom(px(bottom))
            .w(px(width))
            .max_h(px(max_height))
            .p(px(PADDING))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(content);
        Some(panel.into_any_element())
    }

    /// Below the button with the source's name.
    fn source_menu(&self, window: &Window) -> Option<AnyElement> {
        let sources = self.drawer.as_ref()?.sources.clone();
        let viewport = window.viewport_size();
        let zoom = zoom(window);
        let left = SIDE + (BUTTON + 12.) * zoom;
        let top = 16. + (28. + SOURCE_BUTTON + 6.) * zoom;
        // The seek bar's time on the left stays readable.
        let height = f32::from(viewport.height) - top - (BOTTOM + 24.) * zoom;
        let panel = panel("source-menu")
            .left(px(left))
            .top(px(top))
            .w(px(SOURCES_WIDTH.min(f32::from(viewport.width) - left - 12.)))
            .max_h(px(height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(sources);
        Some(panel.into_any_element())
    }

    fn speeds(&self, cx: &mut Context<Self>) -> Div {
        div().children(SPEEDS.map(|rate| {
            row(self.snapshot.rate == rate)
                .id(SharedString::from(format!("{rate}×")))
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(theme::MEDIUM)
                .child(format!("{rate}×"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.menus.close();
                    this.choose_rate(rate, cx);
                }))
        }))
    }

    fn audio_tracks(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let tracks = self.snapshot.tracks.iter();
        let tracks = tracks.filter(|track| track.kind == TrackKind::Audio);
        let rows: Vec<_> = tracks
            .map(|track| {
                let (name, detail) = audio_label(track);
                let variant = Variant {
                    choice: Choice::Track(Some(track.id)),
                    name,
                    detail,
                    selected: track.selected,
                };
                self.variant(TrackKind::Audio, variant, cx)
            })
            .collect();
        let empty = rows
            .is_empty()
            .then(|| note("No selectable audio tracks.").px(px(12.)));
        let scroll = &self.menus.languages_scroll;
        let list = div()
            .id("audio-tracks")
            .overflow_y_scroll()
            .track_scroll(scroll)
            .children(empty)
            .children(rows);
        div().min_h_0().flex().flex_col().child(scrollbar(
            "audio-scrollbar",
            scroll,
            list,
            window,
            cx,
        ))
    }

    fn subtitle_columns(
        &self,
        width: f32,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let groups = self.subtitle_groups();
        let active = groups.iter().any(Group::selected);
        let wanted = self.menus.language.as_ref();
        let shown = groups.iter().position(|group| Some(&group.code) == wanted);
        let off = language_row("Off".into(), None, !active)
            .id("subtitles-off")
            .on_click(cx.listener(|this, _, _, cx| {
                this.menus.language = None;
                this.choose(TrackKind::Sub, &Choice::Track(None), cx);
            }));
        let rows: Vec<_> = groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let code = group.code.clone();
                let chosen = Some(index) == shown || (shown.is_none() && group.selected());
                language_row(group.label.clone(), Some(group.variants.len()), chosen)
                    .id(("language", index))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_language(&code, cx)))
            })
            .collect();
        let shown = shown.and_then(|index| groups.into_iter().nth(index));
        let variants = match shown {
            Some(group) => {
                let variants = group.variants.into_iter();
                let rows = variants.map(|variant| self.variant(TrackKind::Sub, variant, cx));
                div().children(rows.collect::<Vec<_>>())
            }
            None => note("Choose a language to see its variants.").px(px(8.)),
        };
        // The web app's `0.9fr 1.1fr 0.8fr`.
        let part = (width - 2. * GAP) / 2.8;
        let column = |parts: f32, title: &'static str| {
            div()
                .w(px(part * parts))
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .mb(px(8.))
                        .px(px(8.))
                        .pb(px(4.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(theme::SEMIBOLD)
                        .text_color(theme::zinc_400())
                        .child(title.to_uppercase()),
                )
        };
        let mut list = |id: &'static str, scroll: &ScrollHandle, rows: Div| {
            let rows = div()
                .id(id)
                .size_full()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .pr(px(4.))
                .child(rows);
            let bar = ElementId::from((id, 0usize));
            div()
                .flex_1()
                .min_h_0()
                .child(scrollbar(bar, scroll, rows, window, cx).size_full())
        };
        let languages = list(
            "subtitle-languages",
            &self.menus.languages_scroll,
            div().child(off).children(rows),
        );
        let variants = list("subtitle-variants", &self.menus.variants_scroll, variants);
        let bordered = |column: Div| {
            column
                .pl(px(12.))
                .border_l_1()
                .border_color(theme::zinc_800())
        };
        div()
            .h(px(height))
            .flex()
            .gap(px(GAP))
            .child(column(0.9, "Languages").child(languages))
            .child(bordered(column(1.1, "Variants")).child(variants))
            .child(bordered(column(0.8, "Settings")).child(self.subtitle_settings(cx)))
    }

    fn subtitle_settings(&self, cx: &mut Context<Self>) -> Div {
        let position = format!("{}%", preferences::get().subtitle_position);
        let move_by = |id, glyph, change| {
            round_button(id, glyph)
                .on_click(cx.listener(move |this, _, _, cx| this.move_subtitles(change, cx)))
        };
        let delay_by = |id, glyph, direction| {
            let stop = |this: &mut Self| this.menus.held = None;
            round_button(id, glyph)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.hold_delay(direction, cx)),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, _| stop(this)),
                )
                .on_hover(cx.listener(move |this, over: &bool, _, _| {
                    if !over {
                        stop(this);
                    }
                }))
        };
        let delay = self.menus.delay;
        let label = |text: &'static str| {
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme::zinc_400())
                .child(text)
        };
        let reset = (delay != 0).then(|| {
            label("Reset")
                .id("reset-delay")
                .cursor_pointer()
                .hover(|reset| reset.text_color(theme::white()))
                .on_click(cx.listener(|this, _, _, cx| this.set_delay(0, cx)))
        });
        let (syncing, result) = match &self.menus.auto_sync {
            AutoSync::Idle => (false, None),
            AutoSync::Running => (true, None),
            AutoSync::Done(text) => (false, Some(text.clone())),
        };
        div()
            .child(label("Vertical position").px(px(8.)))
            .child(stepper(
                move_by("raise-subtitles", "minus", -5),
                position,
                move_by("lower-subtitles", "plus", 5),
            ))
            .child(
                div()
                    .mt(px(16.))
                    .px(px(8.))
                    .flex()
                    .justify_between()
                    .child(label("Delay"))
                    .children(reset),
            )
            .child(stepper(
                delay_by("subtitles-earlier", "minus", -1),
                format_delay(delay),
                delay_by("subtitles-later", "plus", 1),
            ))
            .child(
                sync_button("sync-by-ear", "ear", "Sync by ear").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.menus.open = None;
                        this.menus.by_ear = Some(ByEar::default());
                        cx.notify();
                    },
                )),
            )
            .child(
                sync_button(
                    "auto-sync",
                    "wand-sparkles",
                    if syncing { "Syncing…" } else { "Auto sync" },
                )
                .when(syncing, |button| button.text_color(theme::zinc_500()))
                .on_click(cx.listener(|this, _, _, cx| this.start_auto_sync(cx))),
            )
            .children(result.map(|text| {
                div()
                    .mt(px(8.))
                    .px(px(8.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(theme::zinc_400())
                    .child(text)
            }))
    }

    fn variant(
        &self,
        kind: TrackKind,
        variant: Variant,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Variant {
            choice,
            name,
            detail,
            selected,
        } = variant;
        let muted = if selected {
            theme::zinc_800()
        } else {
            theme::zinc_400()
        };
        row(selected)
            .id(SharedString::from(format!("{choice:?}")))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.choose(kind, &choice, cx);
                if kind == TrackKind::Audio {
                    this.menus.close();
                }
            }))
            .child(
                div()
                    .truncate()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(theme::MEDIUM)
                    .child(name),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(muted)
                    .child(detail),
            )
    }

    pub fn sync_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        const WIDTH: f32 = 320.;
        let card = self.menus.by_ear.as_ref()?;
        let first = card.first.map(|(mark, _)| mark);
        let button = |id: &'static str, glyph, mark| {
            let (fill, text) = if first == Some(mark) {
                (theme::amber_400(), theme::zinc_950())
            } else {
                (theme::zinc_900(), theme::white())
            };
            let hovered = if first == Some(mark) {
                fill
            } else {
                theme::zinc_800()
            };
            div()
                .id(id)
                .flex_1()
                .h(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(fill)
                .hover(move |button| button.bg(hovered))
                .text_size(px(14.))
                .font_weight(theme::MEDIUM)
                .text_color(text)
                .child(icon(glyph, px(17.)).text_color(text))
                .child(id)
                // The moment counts, so this does not wait for the release.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.mark(mark, cx)),
                )
        };
        let hint = match first {
            Some(Mark::Heard) => "Now tap Saw when its subtitle appears.",
            Some(Mark::Saw) => "Now tap Heard when the line is spoken.",
            None => "Tap Heard when you hear a line and Saw when its subtitle appears.",
        };
        let header = div()
            .pl(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(heading("Sync by ear").flex_1())
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(theme::zinc_300())
                    .child(format_delay(self.menus.delay)),
            )
            .child(
                close_button("close-sync").on_click(cx.listener(|this, _, _, cx| {
                    this.menus.by_ear = None;
                    cx.notify();
                })),
            );
        let card = panel("sync-by-ear-card")
            .relative()
            .w(px(WIDTH))
            .p(px(12.))
            .child(header)
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .gap(px(8.))
                    .child(button("Heard", "ear", Mark::Heard))
                    .child(button("Saw", "eye", Mark::Saw)),
            )
            .child(
                div()
                    .mt(px(8.))
                    .px(px(4.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(theme::zinc_400())
                    .child(hint),
            );
        let place = div()
            .absolute()
            .top(px(80.))
            .left_0()
            .right_0()
            .flex()
            .justify_center();
        Some(place.child(card).into_any_element())
    }
}

impl Group {
    fn selected(&self) -> bool {
        self.variants.iter().any(|variant| variant.selected)
    }
}

/// A box over the video that keeps its clicks.
fn panel(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
        .absolute()
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(theme::white(), 0.1))
        .bg(alpha(theme::zinc_950(), 0.95))
        .shadow_2xl()
}

fn heading(text: &'static str) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(theme::SEMIBOLD)
        .child(text)
}

fn close_button(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .group(id)
        .p(px(4.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|button| button.bg(theme::zinc_800()))
        .child(
            icon("x", px(15.))
                .text_color(theme::zinc_400())
                .group_hover(id, |icon| icon.text_color(theme::white())),
        )
}

fn note(text: &'static str) -> Div {
    div()
        .py(px(8.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(theme::zinc_400())
        .child(text)
}

fn row(selected: bool) -> Div {
    let (fill, hovered, text) = if selected {
        (theme::amber_400(), theme::amber_400(), theme::zinc_950())
    } else {
        let clear = alpha(theme::zinc_800(), 0.);
        (clear, theme::zinc_800(), theme::zinc_300())
    };
    div()
        .mb(px(4.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .bg(fill)
        .hover(move |row| row.bg(hovered))
        .text_color(text)
}

fn language_row(label: String, count: Option<usize>, chosen: bool) -> Div {
    let muted = if chosen {
        theme::zinc_800()
    } else {
        theme::zinc_400()
    };
    row(chosen)
        .flex()
        .justify_between()
        .gap(px(8.))
        .text_size(px(14.))
        .line_height(px(20.))
        .child(div().min_w_0().truncate().child(label))
        .children(count.map(|count| div().text_color(muted).child(count.to_string())))
}

/// A value between a button that lowers it and one that raises it.
fn stepper(lower: Stateful<Div>, value: String, raise: Stateful<Div>) -> Div {
    let value = div()
        .flex_1()
        .text_center()
        .text_size(px(14.))
        .line_height(px(20.))
        .child(value);
    div()
        .mt(px(8.))
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme::zinc_900())
        .child(lower)
        .child(value)
        .child(raise)
}

fn round_button(id: &'static str, glyph: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(40.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|button| button.bg(theme::zinc_800()))
        .child(icon(glyph, px(16.)).text_color(theme::zinc_100()))
}

fn sync_button(id: &'static str, glyph: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .mt(px(8.))
        .h(px(40.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded_full()
        .bg(theme::zinc_900())
        .cursor_pointer()
        .hover(|button| button.bg(theme::zinc_800()))
        .text_size(px(14.))
        .child(icon(glyph, px(16.)).text_color(theme::zinc_100()))
        .child(label)
}

fn audio_label(track: &Track) -> (String, String) {
    let info = AudioTrackInfo {
        title: track.title.clone().unwrap_or_default(),
        language_name: language_name(track.lang.as_deref(), track.title.as_deref())
            .unwrap_or_default(),
        codec: track.codec.clone(),
        channels: None,
        channel_count: track.demux_channel_count,
        sample_rate: track.demux_samplerate,
        bitrate: track.demux_bitrate,
    };
    let display = audio_track_display(&info, &format!("Audio {}", track.id));
    (display.primary, display.secondary)
}

/// What sets a track apart from others in its language.
fn embedded_name(title: Option<&str>, lang: Option<&str>) -> String {
    let title = title.unwrap_or_default().trim();
    let address = ["http://", "https://", "www."];
    let is_address = address
        .iter()
        .any(|start| title.to_lowercase().starts_with(start));
    // Only a bare language name, so "English SDH" stays.
    let named = language::track_language_code(Some(title), None);
    let language = language::track_language_code(lang, None);
    let only_language = named.is_some() && (language.is_none() || named == language);
    if title.is_empty() || is_address || only_language {
        "Embedded".into()
    } else {
        format!("{title} · Embedded")
    }
}

fn track_detail(track: &Track) -> String {
    let codec = track.codec.as_ref().map(|codec| codec.to_uppercase());
    let place = if track.external {
        "External"
    } else {
        "Embedded"
    };
    let parts = [codec, track.lang.clone(), Some(place.into())];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Sorts by language and numbers the ones that share a language.
pub fn name_subtitles(subtitles: Vec<Subtitle>) -> Vec<AddonSubtitle> {
    let mut named: Vec<AddonSubtitle> = subtitles
        .into_iter()
        .map(|Subtitle { url, lang }| AddonSubtitle {
            name: language_name(Some(&lang), None).unwrap_or_else(|| match lang.as_str() {
                "" => "Unknown language".into(),
                lang => lang.into(),
            }),
            url,
            lang,
        })
        .collect();
    named.sort_by(|a, b| a.name.cmp(&b.name));
    let mut previous = (String::new(), 0);
    for subtitle in &mut named {
        if subtitle.name != previous.0 {
            previous = (subtitle.name.clone(), 0);
        }
        previous.1 += 1;
        if previous.1 > 1 {
            subtitle.name = format!("{} {}", subtitle.name, previous.1);
        }
    }
    named
}

/// What to call subtitles in a few words.
pub fn subtitle_name(track: &Track) -> Option<String> {
    language_name(track.lang.as_deref(), track.title.as_deref()).or_else(|| track.title.clone())
}

fn language_name(lang: Option<&str>, title: Option<&str>) -> Option<String> {
    let code = language::track_language_code(lang, title)?;
    let known = language::playback_languages()
        .iter()
        .find(|language| language.code == code);
    Some(known.map_or(code, |language| language.name.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitles_are_sorted_and_numbered_by_language() {
        let subtitles = ["spa", "eng", "", "spa"].map(|lang| Subtitle {
            url: String::new(),
            lang: lang.into(),
        });
        let names: Vec<_> = name_subtitles(subtitles.into())
            .into_iter()
            .map(|subtitle| subtitle.name)
            .collect();
        assert_eq!(
            names,
            ["English", "Spanish", "Spanish 2", "Unknown language"]
        );
    }

    #[test]
    fn embedded_subtitles_keep_titles_that_say_something() {
        assert_eq!(embedded_name(None, Some("eng")), "Embedded");
        assert_eq!(embedded_name(Some("English"), Some("eng")), "Embedded");
        assert_eq!(embedded_name(Some("https://a.example"), None), "Embedded");
        let sdh = embedded_name(Some("English SDH"), Some("eng"));
        assert_eq!(sdh, "English SDH · Embedded");
    }
}
