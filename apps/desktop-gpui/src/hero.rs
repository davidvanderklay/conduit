//! The large title at the top of Home, for those who turn it on.

use crate::{
    images,
    page::PADDING,
    theme::{self, alpha, icon},
    zoom::{px, units},
};
use conduit_core::CatalogItem;
use gpui::{
    App, Div, SharedString, Stateful, Window, div, linear_color_stop, linear_gradient, prelude::*,
    relative,
};

/// How many titles of the first row take turns, one a day.
const TURNS: usize = 10;
const LOGO: (f32, f32) = (384., 112.);

#[derive(Default)]
pub enum Hero {
    /// The first row is still loading.
    #[default]
    Waiting,
    Title(Box<CatalogItem>),
    /// No row has a title with a picture.
    Nothing,
}

impl Hero {
    /// Takes a title from the first row that has one with a picture. A row that
    /// is `None` is still loading. `day` picks whose turn it is.
    pub fn pick<'a, Row>(rows: impl Iterator<Item = Option<Row>>, day: usize) -> Self
    where
        Row: IntoIterator<Item = &'a CatalogItem>,
    {
        for row in rows {
            let Some(items) = row else {
                return Self::Waiting;
            };
            let pictured = items.into_iter().filter(|item| item.background.is_some());
            let titles: Vec<_> = pictured.take(TURNS).collect();
            if !titles.is_empty() {
                return Self::Title(Box::new(titles[day % titles.len()].clone()));
            }
        }
        Self::Nothing
    }
}

/// Days since 1970, so that every app picks the same title.
pub fn today() -> usize {
    let days = jiff::Zoned::now().date() - jiff::civil::date(1970, 1, 1);
    days.get_days() as usize
}

/// Some add-ons send 0 or "N/A" when there is no rating.
pub fn rating(text: Option<&str>) -> Option<String> {
    let rating: f32 = text?.trim().parse().ok()?;
    (rating > 0. && rating <= 10.).then(|| format!("{rating:.1}"))
}

pub fn height(window: &Window) -> f32 {
    (units(window.viewport_size().height) * 0.58).clamp(320., 576.)
}

/// `width` is that of the whole page.
pub fn view(
    item: &CatalogItem,
    buttons: impl IntoIterator<Item = Stateful<Div>>,
    width: f32,
    window: &Window,
    cx: &App,
) -> Div {
    let height = height(window);
    // Faces are mostly in the upper part of a picture.
    let picture = (width, height.max(width * 9. / 16.));
    let above = (height - picture.1) * 0.2;
    let background = item.background.clone().map(|url| {
        images::artwork(url, picture)
            .absolute()
            .top(px(above))
            .left_0()
            .w(px(picture.0))
            .h(px(picture.1))
    });
    let shade = |angle, color, strength, end| {
        div().absolute().inset_0().bg(linear_gradient(
            angle,
            linear_color_stop(alpha(color, strength), 0.),
            linear_color_stop(alpha(color, 0.), end),
        ))
    };
    let logo = item.logo.clone().map(|url| images::title_logo(url, LOGO));
    let logo = logo.filter(|logo| !logo.failed(cx));
    let title = match logo {
        Some(logo) => logo.into_any_element(),
        None => div()
            .line_clamp(2)
            .text_size(px(48.))
            .line_height(relative(1.1))
            .font_weight(theme::SEMIBOLD)
            .child(SharedString::from(item.name.clone()))
            .into_any_element(),
    };
    let rating = rating(item.imdb_rating.as_deref()).map(|rating| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(icon("star", px(13.)).text_color(theme::zinc_300()))
            .child(rating)
    });
    let facts = div()
        .mt(px(16.))
        .flex()
        .items_center()
        .gap(px(16.))
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(theme::MEDIUM)
        .text_color(theme::zinc_200())
        .children(item.release_info.clone())
        .children(rating);
    let description = item.description.clone().map(|text| {
        div()
            .mt(px(8.))
            .line_clamp(2)
            .text_ellipsis()
            .text_size(px(15.))
            .line_height(px(24.))
            .text_color(theme::zinc_200())
            .child(SharedString::from(text))
    });
    div()
        .relative()
        .h(px(height))
        .overflow_hidden()
        .children(background)
        .child(shade(90., theme::black(), 0.75, 0.8))
        .child(shade(0., theme::background(), 1., 0.55))
        .child(
            div()
                .absolute()
                .left(px(PADDING))
                .bottom(px(8.))
                .w(px(576_f32.min(width - PADDING * 2.)))
                .child(title)
                .child(facts)
                .children(description)
                .child(div().mt(px(20.)).flex().gap(px(8.)).children(buttons)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(id: &str, pictured: bool) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            background: pictured.then(|| "picture".into()),
            ..Default::default()
        }
    }

    #[test]
    fn titles_with_a_picture_take_turns() {
        let plain = [title("plain", false)];
        let mixed = [title("bare", false), title("a", true), title("b", true)];
        let on = |day| match Hero::pick([Some(&plain[..]), Some(&mixed[..])].into_iter(), day) {
            Hero::Title(item) => item.id,
            _ => panic!("there is a title"),
        };
        assert_eq!([on(0), on(1), on(2)], ["a", "b", "a"]);
        let waits = Hero::pick([None, Some(&mixed[..])].into_iter(), 0);
        assert!(matches!(waits, Hero::Waiting));
        let nothing = Hero::pick([Some(&plain[..])].into_iter(), 0);
        assert!(matches!(nothing, Hero::Nothing));
    }

    #[test]
    fn only_real_ratings_show() {
        assert_eq!(rating(Some("8")), Some("8.0".into()));
        for text in [Some("0"), Some("N/A"), Some(""), None] {
            assert_eq!(rating(text), None);
        }
    }
}
