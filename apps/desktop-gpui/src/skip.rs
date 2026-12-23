//! Skips intros, recaps and outros, as `apps/web/src/lib/skip-segments.ts` and
//! `components/player-skip-prompt.tsx` do.

use crate::focus::Press as _;
use crate::theme::{self, alpha};
use crate::zoom::px;
use gpui::{Context, EventEmitter, IntoElement, Render, Task, Window, div, prelude::*};
use serde_json::Value;
use std::time::Duration;

/// How long before the end the next video is offered.
const UP_NEXT: f64 = 30.;
const HIDE_AFTER: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Intro,
    Recap,
    Outro,
}

/// A part of a video, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    kind: Kind,
    start: f64,
    end: f64,
}

/// What to ask the server for. Only episodes with an IMDb id have segments.
pub fn query(media_id: &str, season: Option<i32>, episode: Option<i32>) -> Option<String> {
    let id = media_id.split(':').next()?;
    let digits = id.strip_prefix("tt")?;
    let valid = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    let (season, episode) = (season?, episode?);
    (valid && season > 0 && episode > 0)
        .then(|| format!("imdbId={id}&season={season}&episode={episode}"))
}

pub fn parse(response: &Value) -> Vec<Segment> {
    [
        (Kind::Intro, "intro"),
        (Kind::Recap, "recap"),
        (Kind::Outro, "outro"),
    ]
    .into_iter()
    .filter_map(|(kind, name)| {
        let time = |edge: &str| {
            let field = |unit| response[name][format!("{edge}_{unit}")].as_f64();
            field("ms").map(|ms| ms / 1000.).or_else(|| field("sec"))
        };
        let (start, end) = (time("start")?, time("end")?);
        (end > start).then_some(Segment { kind, start, end })
    })
    .collect()
}

pub fn active(position: f64, segments: &[Segment]) -> Option<Segment> {
    let mut segments = segments.iter();
    let segment = segments.find(|segment| (segment.start..segment.end).contains(&position));
    segment.copied()
}

/// Whether the next video is offered now: from the outro on when it runs close
/// to the end, and otherwise in the last seconds.
pub fn is_up_next_due(position: f64, duration: f64, segments: &[Segment]) -> bool {
    if duration <= 0. {
        return false;
    }
    let left = duration - position;
    // At most one, as `parse` reads one of each kind.
    let outro = segments.iter().find(|segment| segment.kind == Kind::Outro);
    match outro {
        Some(outro) if duration - outro.end <= UP_NEXT => position >= outro.start,
        _ => left > 0. && left <= UP_NEXT,
    }
}

/// Seek here.
pub struct Skip(pub f64);

/// The button. It hides after a while, and comes back with the controls.
#[derive(Default)]
pub struct SkipButton {
    segment: Option<Segment>,
    controls: bool,
    /// Pressed, but mpv has not left the segment yet.
    skipped: bool,
    visible: bool,
    hide: Option<Task<()>>,
}

impl EventEmitter<Skip> for SkipButton {}

impl SkipButton {
    /// Follows playback. `controls` is whether the player shows its own.
    pub fn follow(&mut self, segment: Option<Segment>, controls: bool, cx: &mut Context<Self>) {
        if (self.segment, self.controls) == (segment, controls) {
            return;
        }
        self.skipped &= self.segment == segment;
        self.controls = controls;
        self.segment = segment;
        self.visible = segment.is_some() && !self.skipped;
        self.hide = self.visible.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HIDE_AFTER).await;
                let _ = this.update(cx, |this, cx| {
                    this.visible = false;
                    cx.notify();
                });
            })
        });
        cx.notify();
    }
}

impl Render for SkipButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(segment) = self.segment.filter(|_| self.visible) else {
            return div().into_any_element();
        };
        let label = match segment.kind {
            Kind::Intro => "Skip intro",
            Kind::Recap => "Skip recap",
            Kind::Outro => "Skip outro",
        };
        div()
            .id("skip")
            .occlude()
            .h(px(44.))
            .px(px(20.))
            .flex()
            .items_center()
            .border_1()
            .border_color(alpha(theme::white(), 0.25))
            .bg(alpha(theme::black(), 0.9))
            .hover(|button| button.bg(theme::zinc_900()))
            .shadow_xl()
            .cursor_pointer()
            .text_size(px(14.))
            .font_weight(theme::SEMIBOLD)
            .text_color(theme::white())
            .on_press(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.skipped = true;
                this.visible = false;
                cx.notify();
                cx.emit(Skip(segment.end));
            }))
            .child(label)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn segments() -> Vec<Segment> {
        parse(&json!({
            "intro": { "start_sec": 12, "end_sec": 82 },
            "recap": null,
            "outro": { "start_ms": 2_400_000, "end_ms": 2_430_000 },
        }))
    }

    #[test]
    fn segments_come_in_seconds_or_milliseconds() {
        let segment = |kind, start, end| Segment { kind, start, end };
        assert_eq!(
            segments(),
            [
                segment(Kind::Intro, 12., 82.),
                segment(Kind::Outro, 2400., 2430.)
            ]
        );
        let backwards = json!({ "intro": { "start_sec": 9, "end_sec": 9 } });
        assert_eq!(parse(&backwards), []);
        assert_eq!(parse(&json!("nonsense")), []);
    }

    #[test]
    fn a_segment_is_active_until_its_end() {
        let kind = |position| active(position, &segments()).map(|segment| segment.kind);
        assert_eq!(kind(12.), Some(Kind::Intro));
        assert_eq!(kind(82.), None);
    }

    #[test]
    fn the_next_video_is_offered_from_a_late_outro_or_near_the_end() {
        assert!(is_up_next_due(2400., 2450., &segments()));
        assert!(!is_up_next_due(2390., 2450., &segments()));
        // The outro ends long before the video does.
        assert!(!is_up_next_due(2400., 3000., &segments()));
        assert!(is_up_next_due(2980., 3000., &segments()));

        assert!(!is_up_next_due(69., 100., &[]));
        assert!(is_up_next_due(70., 100., &[]));
        assert!(!is_up_next_due(100., 100., &[]));
        assert!(!is_up_next_due(0., 0., &[]));
    }

    #[test]
    fn only_episodes_with_an_imdb_id_are_looked_up() {
        let expected = "imdbId=tt1234567&season=1&episode=2";
        let query = |id, season, episode| query(id, Some(season), Some(episode));
        assert_eq!(query("tt1234567:series", 1, 2).as_deref(), Some(expected));
        assert_eq!(query("tt1234567", 0, 2), None);
        assert_eq!(query("tt12&x=1", 1, 2), None);
        assert_eq!(query("kitsu:12", 1, 2), None);
    }
}
