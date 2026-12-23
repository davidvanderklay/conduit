//! When titles from the library come out, as in
//! `apps/web/src/components/calendar-view.tsx` and `lib/calendar.ts`.

use crate::{
    focus::Press as _,
    images::artwork,
    library::{Library, key},
    meta::{Meta, today},
    page::{self, PADDING},
    posters::{OpenTitle, Posters, Start},
    scrollbar::scrollbar,
    theme::{self, alpha, icon},
};
use conduit_core::{CatalogItem, media::release_date_key};
use gpui::{
    Context, Div, Entity, IntoElement, Render, ScrollHandle, SharedString, Stateful,
    UniformListScrollHandle, Window, div, linear_color_stop, linear_gradient, prelude::*, px,
    relative, uniform_list,
};
use jiff::{ToSpan as _, civil::Date};
use std::collections::HashMap;

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
/// From this window width on the page fits the window and does not scroll.
const WIDE: f32 = 1280.;
/// The width of the list of releases.
const RAIL: f32 = 320.;
const GAP: f32 = 20.;
/// A day's height when the page scrolls.
const DAY: f32 = 128.;
/// The largest poster in a day.
const POSTER: (f32, f32) = (76., 114.);
/// The height of a release in the list, with the space below it.
const RELEASE: f32 = 90.;

pub struct Calendar {
    library: Entity<Library>,
    posters: Entity<Posters>,
    /// The first day of the month on show.
    month: Date,
    /// Every known release, in order. `None` while titles are being looked up.
    releases: Option<Vec<Release>>,
    scroll: ScrollHandle,
    rail_scroll: UniformListScrollHandle,
}

#[derive(Clone)]
struct Release {
    date: Date,
    item: CatalogItem,
    video_id: Option<String>,
    /// Season and episode, for the order.
    place: (i32, i32),
    image: Option<String>,
    subtitle: SharedString,
}

impl Calendar {
    pub fn new(library: Entity<Library>, posters: Entity<Posters>, cx: &mut Context<Self>) -> Self {
        cx.observe(&library, |this, _, cx| this.update(cx)).detach();
        let mut calendar = Self {
            library,
            posters,
            month: this_month(),
            releases: None,
            scroll: ScrollHandle::new(),
            rail_scroll: UniformListScrollHandle::new(),
        };
        calendar.update(cx);
        calendar
    }

    fn update(&mut self, cx: &mut Context<Self>) {
        self.releases = self.library.update(cx, |library, cx| {
            let items: Vec<_> = library.items()?.iter().map(|i| i.catalog_item()).collect();
            for item in &items {
                library.want(item, cx);
            }
            if !items.iter().all(|item| library.looked_up(&key(item))) {
                return None;
            }
            let known = items
                .iter()
                .filter_map(|item| Some((item, library.meta(&key(item))?)));
            Some(releases(known))
        });
        cx.notify();
    }

    fn show(&mut self, month: Date, cx: &mut Context<Self>) {
        self.month = month;
        self.rail_scroll
            .scroll_to_item(0, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    fn open(&self, release: &Release, cx: &mut Context<Self>) {
        let open = OpenTitle {
            item: release.item.clone(),
            video_id: release.video_id.clone(),
            start: Start::Browse,
        };
        self.posters.update(cx, |_, cx| cx.emit(open));
    }

    fn month_control(&self, cx: &mut Context<Self>) -> Div {
        let turn = |id, name, months: i64| {
            div()
                .id(id)
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|button| button.bg(theme::zinc_800()))
                .on_press(cx.listener(move |this, _, _, cx| {
                    this.show(shift_month(this.month, months), cx);
                }))
                .child(icon(name, px(18.)).text_color(theme::zinc_400()))
        };
        let current = this_month();
        div()
            .h(px(40.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_900())
            .p(px(3.))
            .child(turn("previous-month", "chevron-left", -1))
            .child(
                div()
                    .min_w(px(160.))
                    .px(px(12.))
                    .text_center()
                    .text_size(px(14.))
                    .font_weight(theme::SEMIBOLD)
                    .child(self.month.strftime("%B %Y").to_string()),
            )
            .child(turn("next-month", "chevron-right", 1))
            .children((self.month != current).then(|| {
                div()
                    .id("this-month")
                    .ml(px(4.))
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|button| button.bg(theme::zinc_800()))
                    .on_press(cx.listener(move |this, _, _, cx| this.show(current, cx)))
                    .text_size(px(12.))
                    .font_weight(theme::SEMIBOLD)
                    .text_color(theme::zinc_400())
                    .child(icon("rotate-ccw", px(14.)).text_color(theme::zinc_400()))
                    .child("Today")
            }))
    }

    /// The month as weeks from Monday to Sunday.
    fn grid(&self, releases: &[Release], wide: bool, cx: &mut Context<Self>) -> Div {
        let mut days: HashMap<i8, Vec<(usize, &Release)>> = HashMap::new();
        for (index, release) in releases.iter().enumerate() {
            days.entry(release.date.day())
                .or_default()
                .push((index, release));
        }
        let today = today();
        let weeks = weeks(self.month);
        let last = weeks.len() - 1;
        let weeks = weeks.into_iter().enumerate().map(|(week, days_of_week)| {
            let cells =
                days_of_week
                    .into_iter()
                    .enumerate()
                    .map(|(weekday, day)| {
                        let cell = div()
                            .flex_none()
                            .w(relative(1. / 7.))
                            .overflow_hidden()
                            .border_color(alpha(theme::zinc_800(), 0.8))
                            .when(weekday < 6, |cell| cell.border_r_1())
                            .when(week < last, |cell| cell.border_b_1());
                        let Some(day) = day else {
                            return cell.bg(alpha(theme::zinc_950(), 0.35));
                        };
                        let is_today = day.to_string() == today;
                        let releases = days.remove(&day.day()).unwrap_or_default();
                        // More than fit in the widest cell are only in the list.
                        let releases = releases.into_iter().take(10);
                        cell.p(px(10.))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(day_number(day.day(), is_today))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .gap(px(6.))
                                    .overflow_hidden()
                                    .children(releases.map(|(index, release)| {
                                        self.day_release(index, release, cx)
                                    })),
                            )
                    })
                    .collect::<Vec<_>>();
            let week = div().flex().children(cells);
            if wide {
                week.flex_1().min_h_0()
            } else {
                week.flex_none().h(px(DAY))
            }
        });
        let weeks: Vec<_> = weeks.collect();
        div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(16.))
            .border_1()
            .border_color(theme::zinc_800())
            .bg(theme::zinc_900())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .border_b_1()
                    .border_color(theme::zinc_800())
                    .children(WEEKDAYS.map(|day| {
                        div()
                            .flex_none()
                            .w(relative(1. / 7.))
                            .truncate()
                            .p(px(12.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(theme::SEMIBOLD)
                            .text_color(theme::zinc_400())
                            .child(day)
                    })),
            )
            .children(weeks)
    }

    /// A release in its day: a poster that shows a play button on hover.
    fn day_release(
        &self,
        index: usize,
        release: &Release,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = release.clone();
        div()
            .id(("day-release", index))
            .group("day-release")
            .relative()
            .h_full()
            .max_h(px(POSTER.1))
            .aspect_ratio(POSTER.0 / POSTER.1)
            .flex_none()
            .overflow_hidden()
            .rounded(px(8.))
            .cursor_pointer()
            .on_press(cx.listener(move |this, _, _, cx| this.open(&open, cx)))
            .child(picture(release, POSTER).size_full().rounded(px(8.)))
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .px(px(6.))
                    .pb(px(6.))
                    .pt(px(20.))
                    .rounded_b(px(8.))
                    .bg(linear_gradient(
                        0.,
                        linear_color_stop(theme::black(), 0.),
                        linear_color_stop(alpha(theme::black(), 0.), 1.),
                    ))
                    .text_size(px(10.))
                    .line_height(relative(1.25))
                    .font_weight(theme::SEMIBOLD)
                    .line_clamp(3)
                    .child(release.subtitle.clone()),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme::zinc_700())
                    .group_hover("day-release", |ring| {
                        ring.border_color(alpha(theme::amber_400(), 0.7))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(alpha(theme::zinc_950(), 0.65))
                    .opacity(0.)
                    .group_hover("day-release", |cover| cover.opacity(1.))
                    .child(
                        div()
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(theme::amber_400())
                            .child(icon("play-filled", px(16.)).text_color(theme::zinc_950())),
                    ),
            )
    }

    /// A release in the list next to the month.
    fn rail_release(
        &self,
        index: usize,
        release: &Release,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let open = release.clone();
        let line = || div().truncate().line_height(px(16.)).text_size(px(12.));
        div().h(px(RELEASE)).pr(px(4.)).child(
            div()
                .id(("release", index))
                .group("release")
                .h(px(RELEASE - 8.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(12.))
                .border_1()
                .border_color(theme::zinc_800())
                .bg(alpha(theme::zinc_900(), 0.75))
                .cursor_pointer()
                .hover(|row| {
                    row.bg(theme::zinc_800())
                        .border_color(alpha(theme::amber_400(), 0.4))
                })
                .on_press(cx.listener(move |this, _, _, cx| this.open(&open, cx)))
                .child(
                    picture(release, (40., 56.))
                        .flex_none()
                        .w(px(40.))
                        .h(px(56.))
                        .rounded(px(6.)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            line()
                                .font_weight(theme::SEMIBOLD)
                                .text_color(theme::amber_400())
                                .child(release.date.strftime("%b %-d").to_string()),
                        )
                        .child(
                            line()
                                .mt(px(4.))
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .font_weight(theme::MEDIUM)
                                .child(SharedString::from(release.item.name.clone())),
                        )
                        .child(
                            line()
                                .mt(px(2.))
                                .text_color(theme::zinc_400())
                                .child(release.subtitle.clone()),
                        ),
                )
                .child(
                    icon("play-filled", px(16.))
                        .text_color(theme::zinc_500())
                        .group_hover("release", |icon| icon.text_color(theme::amber_300())),
                ),
        )
    }

    fn rail(&self, count: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if count == 0 {
            return div().child(
                page::message(
                    "calendar-days",
                    "No releases this month",
                    "Add a series to your library or try another month.",
                )
                .rounded(px(16.))
                .border_1()
                .border_color(alpha(theme::zinc_800(), 0.8))
                .bg(theme::zinc_900()),
            );
        }
        let rows = uniform_list(
            "releases",
            count,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let month = this.month;
                let releases = this.releases.as_deref().unwrap_or_default();
                let releases = in_month(releases, month).get(range.clone());
                let releases = releases.into_iter().flatten().enumerate();
                releases
                    .map(|(index, release)| this.rail_release(range.start + index, release, cx))
                    .collect()
            }),
        )
        .track_scroll(&self.rail_scroll);
        let handle = self.rail_scroll.0.borrow().base_handle.clone();
        scrollbar("releases-scrollbar", &handle, rows, window, cx)
    }
}

impl Render for Calendar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let wide = f32::from(size.width) >= WIDE;
        let title = page::header(
            "Calendar",
            "New episodes and releases from your library.",
            div(),
        )
        .h_auto()
        .pb_0()
        .flex_none();
        let control = self.month_control(cx);
        let error = self.library.read(cx).error();
        let page = div()
            .id("calendar")
            .size_full()
            .px(px(PADDING))
            .py(px(page::TOP));

        let Some(releases) = &self.releases else {
            let content = match error {
                Some(error) => page::error(error),
                None => page::loading("Building your calendar…"),
            };
            let top = div().flex().items_end().gap(px(GAP)).child(title);
            let top = top.child(div().flex_1().flex().justify_center().child(control));
            let top = top.children(wide.then(|| div().w(px(RAIL)).flex_none()));
            return page
                .child(top)
                .child(content.mt(px(GAP)))
                .into_any_element();
        };
        let shown = in_month(releases, self.month);
        let count = shown.len();
        let grid = self.grid(shown, wide, cx);
        let rail = self.rail(count, window, cx);
        let error = error.map(|error| page::error(error).mt(px(GAP)).flex_none());
        if wide {
            return page
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_end()
                        .gap(px(GAP))
                        .child(title)
                        .child(div().flex_1().flex().justify_center().child(control))
                        .child(rail_header(count).w(px(RAIL))),
                )
                .children(error)
                .child(
                    div()
                        .mt(px(GAP))
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .gap(px(GAP))
                        .child(grid.flex_1().min_w_0())
                        .child(rail.flex_none().w(px(RAIL))),
                )
                .into_any_element();
        }
        // The list scrolls by itself once it is taller than this.
        let height = (count as f32 * RELEASE).min(f32::from(size.height) - 160.);
        let page = page
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(title)
            .child(div().mt(px(GAP)).flex().child(control))
            .children(error)
            .child(grid.mt(px(GAP)))
            .child(rail_header(count).mt(px(GAP)).mb(px(12.)))
            .child(rail.when(count > 0, |rail| rail.h(px(height))));
        scrollbar("calendar-scrollbar", &self.scroll, page, window, cx)
            .size_full()
            .into_any_element()
    }
}

fn rail_header(count: usize) -> Div {
    let noun = if count == 1 { "release" } else { "releases" };
    div()
        .flex_none()
        .h(px(40.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(14.))
                .font_weight(theme::SEMIBOLD)
                .child("This month"),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme::zinc_400())
                .child(format!("{count} {noun}")),
        )
}

fn day_number(day: i8, today: bool) -> Div {
    div()
        .flex_none()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(12.))
        .map(|number| {
            if today {
                number
                    .bg(theme::amber_400())
                    .font_weight(theme::SEMIBOLD)
                    .text_color(theme::zinc_950())
            } else {
                number
                    .font_weight(theme::MEDIUM)
                    .text_color(theme::zinc_400())
            }
        })
        .child(day.to_string())
}

fn picture(release: &Release, size: (f32, f32)) -> Div {
    let picture = div().overflow_hidden().bg(theme::zinc_800());
    match &release.image {
        Some(url) => picture.child(artwork(url.clone(), size).size_full().rounded(px(6.))),
        None => picture
            .flex()
            .items_center()
            .justify_center()
            .child(icon("film", px(18.)).text_color(theme::zinc_500())),
    }
}

fn this_month() -> Date {
    jiff::Zoned::now().date().first_of_month()
}

fn shift_month(month: Date, months: i64) -> Date {
    month.saturating_add(months.months())
}

/// The weeks of a month from Monday to Sunday, with `None` outside the month.
fn weeks(month: Date) -> Vec<[Option<Date>; 7]> {
    let offset = month.weekday().to_monday_zero_offset() as usize;
    let days = month.days_in_month() as usize;
    let mut weeks = vec![[None; 7]; (offset + days).div_ceil(7)];
    for (index, day) in month.series(1.day()).take(days).enumerate() {
        weeks[(offset + index) / 7][(offset + index) % 7] = Some(day);
    }
    weeks
}

/// The part of `releases`, which are in order, that falls in a month.
fn in_month(releases: &[Release], month: Date) -> &[Release] {
    let start = releases.partition_point(|release| release.date < month);
    let end = releases.partition_point(|release| release.date <= month.last_of_month());
    &releases[start..end]
}

fn releases<'a>(titles: impl Iterator<Item = (&'a CatalogItem, &'a Meta)>) -> Vec<Release> {
    let day = |released: Option<&str>| release_date_key(released)?.parse::<Date>().ok();
    let mut releases = Vec::new();
    for (saved, meta) in titles {
        let item = CatalogItem {
            name: meta.name.clone(),
            poster: meta.poster.clone(),
            background: meta.background.clone(),
            ..saved.clone()
        };
        if saved.media_type == "movie" {
            releases.extend(day(meta.released.as_deref()).map(|date| Release {
                date,
                image: item.poster.clone(),
                item,
                video_id: None,
                place: (0, 0),
                subtitle: "Movie release".into(),
            }));
            continue;
        }
        releases.extend(meta.videos.iter().filter_map(|video| {
            Some(Release {
                date: day(video.core.released.as_deref())?,
                image: item.poster.clone().or_else(|| video.thumbnail.clone()),
                item: item.clone(),
                video_id: Some(video.core.id.clone()),
                place: (
                    video.core.season.unwrap_or(0),
                    video.core.episode.unwrap_or(0),
                ),
                subtitle: format!("{} · {}", video.label(), video.title).into(),
            })
        }));
    }
    releases.sort_by(|a, b| {
        let order = |release: &Release| (release.date, release.item.name.to_lowercase());
        order(a).cmp(&order(b)).then(a.place.cmp(&b.place))
    });
    releases
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::normalize_meta;
    use jiff::civil::date;
    use serde_json::json;

    #[test]
    fn months_turn_across_years() {
        assert_eq!(shift_month(date(2026, 1, 1), -1), date(2025, 12, 1));
        assert_eq!(shift_month(date(2026, 12, 1), 1), date(2027, 1, 1));
    }

    #[test]
    fn weeks_start_on_monday() {
        // June 2026 starts on a Monday and has 30 days.
        let june = weeks(date(2026, 6, 1));
        assert_eq!(june.len(), 5);
        assert_eq!(june[0][0], Some(date(2026, 6, 1)));
        assert_eq!(june[4][1], Some(date(2026, 6, 30)));
        assert_eq!(june[4][2], None);
        // February 2024 starts on a Thursday and has a leap day.
        let february = weeks(date(2024, 2, 1));
        assert_eq!(february[0][2], None);
        assert_eq!(february[0][3], Some(date(2024, 2, 1)));
        assert_eq!(february[4][3], Some(date(2024, 2, 29)));
    }

    #[test]
    fn releases_are_in_order_and_need_a_date() {
        let title = |value: serde_json::Value| -> (CatalogItem, Meta) {
            let item = serde_json::from_value(value.clone()).unwrap();
            let meta = normalize_meta(&value, &item);
            (item, meta)
        };
        let titles = [
            title(
                json!({ "id": "show", "type": "series", "name": "Show", "videos": [
                { "id": "b", "season": 1, "episode": 2, "title": "Two", "released": "2026-06-03T00:00:00.000Z" },
                { "id": "a", "season": 1, "episode": 1, "title": "One", "released": "2026-06-03" },
                { "id": "never", "season": 1, "episode": 3, "released": "sometime" },
                { "id": "impossible", "season": 1, "episode": 4, "released": "2026-02-30" },
                { "id": "july", "season": 1, "episode": 5, "released": "2026-07-01" }
            ] }),
            ),
            title(
                json!({ "id": "film", "type": "movie", "name": "a film", "released": "2026-06-03" }),
            ),
            title(json!({ "id": "undated", "type": "movie", "name": "Undated" })),
        ];
        let all = releases(titles.iter().map(|(item, meta)| (item, meta)));
        let labels = |releases: &[Release]| {
            let labels = releases.iter().map(|release| release.subtitle.to_string());
            labels.collect::<Vec<_>>()
        };
        let june = in_month(&all, date(2026, 6, 1));
        assert_eq!(
            labels(june),
            ["Movie release", "S1 E1 · One", "S1 E2 · Two"]
        );
        assert_eq!(june[1].video_id.as_deref(), Some("a"));
        assert_eq!(in_month(&all, date(2026, 7, 1)).len(), 1);
        assert!(in_month(&all, date(2026, 5, 1)).is_empty());
    }
}
