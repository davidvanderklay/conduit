//! Colors, fonts and small pieces shared by every screen. The values are the
//! Tailwind ones `apps/web` uses.

use crate::preferences::{self, Accent};
use crate::zoom::px;
use anyhow::Result;
use gpui::{
    AnyView, App, AssetSource, Context, Div, ElementId, Font, FontFeatures, FontWeight, Image,
    ImageFormat, IntoElement, LineCap, PathBuilder, PathStyle, Pixels, Render, Rgba, SharedString,
    Stateful, StrokeOptions, Svg, Window, canvas, div, font, img, point, prelude::*, rgb, svg,
};
use std::{
    borrow::Cow,
    sync::{Arc, LazyLock},
};

macro_rules! colors {
    ($($name:ident = $value:literal),* $(,)?) => {
        $(pub fn $name() -> Rgba { rgb($value) })*
    };
}

colors! {
    zinc_950 = 0x09090b,
    zinc_900 = 0x18181b,
    zinc_800 = 0x27272a,
    zinc_700 = 0x3f3f46,
    zinc_600 = 0x52525c,
    zinc_500 = 0x71717b,
    zinc_400 = 0x9f9fa9,
    zinc_300 = 0xd4d4d8,
    zinc_200 = 0xe4e4e7,
    zinc_100 = 0xf4f4f5,
    white = 0xffffff,
    black = 0x000000,
    // Tailwind's amber, for warnings. They stay amber with every accent color.
    warning_100 = 0xfef3c6,
    warning_300 = 0xffd230,
    warning_400 = 0xffb900,
    blue_600 = 0x155dfc,
    emerald_300 = 0x5ee9b5,
    emerald_400 = 0x00d492,
    emerald_500 = 0x00bc7d,
    emerald_900 = 0x004f3b,
    emerald_950 = 0x002c22,
    red_200 = 0xffc9c9,
    red_300 = 0xffa2a2,
    red_400 = 0xff6467,
    red_500 = 0xfb2c36,
    red_900 = 0x82181a,
    red_950 = 0x460809,
    // Chromium's dark scrollbar on Windows.
    scrollbar = 0x9f9f9f,
    scrollbar_active = 0xd1d1d1,
    scrollbar_track = 0x2c2c2c,
}

pub fn alpha(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

/// The 300, 400 and 950 shades of a color.
fn shades(accent: Accent) -> [u32; 3] {
    match accent {
        Accent::Amber => [0xffd230, 0xffb900, 0x461901],
        Accent::Blue => [0x8ec5ff, 0x51a2ff, 0x162456],
        Accent::Purple => [0xc4b4ff, 0xa684ff, 0x2f0d68],
        Accent::Pink => [0xfda5d5, 0xfb64b6, 0x510424],
        Accent::Green => [0x7bf1a8, 0x05df72, 0x032e15],
    }
}

/// How an accent color looks where it is picked.
pub fn swatch(accent: Accent) -> Rgba {
    rgb(shades(accent)[1])
}

// The accent is written as amber everywhere. The setting gives it another color.
pub fn amber_300() -> Rgba {
    rgb(shades(preferences::accent())[0])
}

pub fn amber_400() -> Rgba {
    rgb(shades(preferences::accent())[1])
}

pub fn amber_950() -> Rgba {
    rgb(shades(preferences::accent())[2])
}

/// What the pages are on.
pub fn background() -> Rgba {
    if preferences::get().amoled_black {
        black()
    } else {
        zinc_950()
    }
}

/// Inter with the alternate glyphs the web app turns on.
pub fn ui_font() -> Font {
    let mut inter = font("Inter");
    inter.features = FontFeatures(Arc::new(vec![("cv11".into(), 1), ("ss01".into(), 1)]));
    inter
}

pub const MEDIUM: FontWeight = FontWeight::MEDIUM;
pub const SEMIBOLD: FontWeight = FontWeight::SEMIBOLD;
pub const BOLD: FontWeight = FontWeight::BOLD;

/// Width of the navigation bar on the left.
pub const SIDEBAR: f32 = 64.;

pub fn icon(name: &'static str, size: impl Into<Pixels>) -> Svg {
    svg().path(name).size(size.into()).flex_none()
}

/// GPUI draws it at twice the size the file names, whatever size is shown.
fn logo(svg: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()))
}

/// The Conduit logo.
pub fn mark(size: impl Into<Pixels>) -> impl IntoElement {
    static LOGO: LazyLock<Arc<Image>> =
        LazyLock::new(|| logo(include_bytes!("../assets/mark.svg")));
    img(LOGO.clone()).size(size.into()).flex_none()
}

pub fn google_mark(size: impl Into<Pixels>) -> impl IntoElement {
    static LOGO: LazyLock<Arc<Image>> =
        LazyLock::new(|| logo(include_bytes!("../assets/google.svg")));
    img(LOGO.clone()).size(size.into()).flex_none()
}

/// TMDB's logo, with the colors and shape its terms ask for.
pub fn tmdb_logo() -> impl IntoElement {
    static LOGO: LazyLock<Arc<Image>> =
        LazyLock::new(|| logo(include_bytes!("../assets/tmdb.svg")));
    img(LOGO.clone()).w(px(92.4)).h(px(12.)).flex_none()
}

/// The amber button.
pub fn button(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    filled_button(id, amber_400(), amber_300()).child(label)
}

/// The grey button.
pub fn secondary_button(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    filled_button(id, zinc_800(), zinc_700())
        .text_color(zinc_100())
        .child(label)
}

/// The button without a fill.
pub fn ghost_button(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    filled_button(id, alpha(zinc_800(), 0.), zinc_800())
        .text_color(zinc_300())
        .child(label)
}

/// The red button.
pub fn destructive_button(id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    filled_button(id, red_950(), red_900())
        .text_color(red_200())
        .child(label)
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .font(ui_font())
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(zinc_800())
            .bg(zinc_950())
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(zinc_200())
            .child(self.0.clone())
    }
}

/// Names a button that only has an icon.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// Makes one of the buttons above smaller.
pub fn small(button: Stateful<Div>) -> Stateful<Div> {
    button
        .h(px(32.))
        .px(px(12.))
        .rounded(px(6.))
        .text_size(px(12.))
}

/// A square button that only has an icon.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: impl IntoElement,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .map(|button| {
            if enabled {
                button.cursor_pointer().hover(|b| b.bg(zinc_800()))
            } else {
                button.opacity(0.5)
            }
        })
        .child(icon)
}

/// Shows whether a setting is on. The row around it takes the click.
pub fn switch(on: bool) -> Div {
    div()
        .w(px(44.))
        .h(px(24.))
        .flex_none()
        .p(px(4.))
        .rounded_full()
        .bg(if on { amber_400() } else { zinc_700() })
        .child(
            div()
                .size(px(16.))
                .when(on, |knob| knob.ml(px(20.)))
                .rounded_full()
                .bg(white()),
        )
}

/// Shows whether something is picked. The row around it takes the click.
pub fn checkbox(on: bool) -> Div {
    div()
        .size(px(14.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(if on { amber_400() } else { zinc_500() })
        .when(on, |check| {
            check
                .bg(amber_400())
                .child(icon("check", px(11.)).text_color(zinc_950()))
        })
}

/// The white button for signing in with another service.
pub fn light_button(id: &'static str) -> Stateful<Div> {
    filled_button(id, white(), zinc_100())
}

fn filled_button(id: impl Into<ElementId>, fill: Rgba, hovered: Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(40.))
        .px(px(16.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(px(8.))
        .bg(fill)
        .hover(move |button| button.bg(hovered))
        .cursor_pointer()
        .text_size(px(14.))
        .font_weight(MEDIUM)
        .text_color(zinc_950())
}

/// Fonts and icons compiled into the binary.
pub struct Assets;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] =
            &[$(($name, include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*];
    };
}

icons![
    "arrow-down",
    "arrow-left",
    "arrow-right-left",
    "arrow-up",
    "baby",
    "badge-info",
    "bookmark",
    "calendar-days",
    "captions",
    "check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "chevron-up",
    "circle-alert",
    "circle-play",
    "clock-3",
    "compass",
    "copy",
    "database",
    "download",
    "ear",
    "earth",
    "ellipsis",
    "ellipsis-vertical",
    "external-link",
    "eye",
    "eye-off",
    "film",
    "gauge",
    "grip-vertical",
    "heart",
    "house",
    "info",
    "key-round",
    "languages",
    "layers",
    "library",
    "link",
    "link-horizontal",
    "list-end",
    "list-plus",
    "list-start",
    "list-video",
    "list-x",
    "log-out",
    "maximize",
    "minimize",
    "minus",
    "monitor-play",
    "palette",
    "pause",
    "pencil",
    "play",
    "play-filled",
    "plus",
    "puzzle",
    "refresh-cw",
    "rotate-ccw",
    "scaling",
    "search",
    "server",
    "settings",
    "shield",
    "shield-check",
    "skip-forward",
    "sliders-horizontal",
    "square",
    "star",
    "trash-2",
    "upload",
    "user-round",
    "users-round",
    "volume-2",
    "volume-x",
    "wand-sparkles",
    "x",
];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(name, _)| (*name).into()).collect())
    }
}

pub fn load_fonts(cx: &App) -> Result<()> {
    cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Bold.ttf")),
    ])
}

/// A spinner. It repaints only while it is on screen.
///
/// Drawn as a path: GPUI keeps icons side by side in one texture, and rotating
/// one shows specks of its neighbors along the edge.
pub fn spinner(size: f32, color: Rgba) -> impl IntoElement {
    use gpui::{Animation, AnimationExt as _};
    div().size(px(size)).with_animation(
        "spinner",
        Animation::new(std::time::Duration::from_millis(900))
            .repeat()
            .with_max_fps(30.),
        move |spinner, turn| {
            spinner.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let radius = size * 0.375;
                        let at = |turns: f32| {
                            let angle = turns * std::f32::consts::TAU;
                            bounds.center()
                                + point(px(radius * angle.cos()), px(radius * angle.sin()))
                        };
                        let mut arc =
                            PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                                line_width: px(size / 12.).into(),
                                line_cap: LineCap::Round,
                                ..Default::default()
                            }));
                        arc.move_to(at(turn));
                        arc.arc_to(
                            point(px(radius), px(radius)),
                            px(0.),
                            true,
                            true,
                            at(turn + 0.8),
                        );
                        if let Ok(arc) = arc.build() {
                            window.paint_path(arc, color);
                        }
                    },
                )
                .size_full(),
            )
        },
    )
}
