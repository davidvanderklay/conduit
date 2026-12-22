//! Colors, fonts and small pieces shared by every screen. The values are the
//! Tailwind ones `apps/web` uses.

use anyhow::Result;
use gpui::{
    App, AssetSource, Font, FontFeatures, FontWeight, IntoElement, Pixels, Rgba, SharedString,
    Styled, Svg, font, rgb, svg,
};
use std::{borrow::Cow, sync::Arc};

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
    amber_300 = 0xffd230,
    amber_400 = 0xffb900,
    red_300 = 0xffa2a2,
}

pub fn alpha(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

/// Inter with the alternate glyphs the web app turns on.
pub fn ui_font() -> Font {
    let mut inter = font("Inter");
    inter.features = FontFeatures(Arc::new(vec![("cv11".into(), 1), ("ss01".into(), 1)]));
    inter
}

pub const MEDIUM: FontWeight = FontWeight::MEDIUM;
pub const SEMIBOLD: FontWeight = FontWeight::SEMIBOLD;

pub fn icon(name: &'static str, size: impl Into<Pixels>) -> Svg {
    svg().path(name).size(size.into()).flex_none()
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
    "calendar-days",
    "captions",
    "check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "clock-3",
    "compass",
    "copy",
    "film",
    "hard-drive",
    "house",
    "languages",
    "library",
    "loader-circle",
    "log-out",
    "maximize",
    "minimize",
    "minus",
    "pause",
    "play",
    "plus",
    "rotate-ccw",
    "scaling",
    "search",
    "skip-forward",
    "square",
    "star",
    "tv",
    "volume-2",
    "volume-x",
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
pub fn spinner(size: impl Into<Pixels>) -> impl IntoElement {
    use gpui::{Animation, AnimationExt as _, Transformation, percentage};
    icon("loader-circle", size)
        .text_color(white())
        .with_animation(
            "spinner",
            Animation::new(std::time::Duration::from_millis(900))
                .repeat()
                .with_max_fps(30.),
            |icon, delta| icon.with_transformation(Transformation::rotate(percentage(delta))),
        )
}
