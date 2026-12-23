//! Subtitle delays, as in `apps/web/src/lib/title-playback.ts` and
//! `subtitle-auto-sync.ts`. Positive delays show subtitles later.

use crate::api::{HTTP, check, on_runtime};
use anyhow::{Context as _, Result, bail};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use conduit_core::subtitle_sync::{
    ByteRange, TimelineError, TimelineStep, align_subtitle, subtitle_starts, subtitle_timeline,
};
use reqwest::{
    StatusCode,
    header::{CONTENT_RANGE, RANGE},
};
use std::time::Duration;

/// Milliseconds for one press of a delay button.
pub const STEP: i64 = 100;
const LIMIT: i64 = 30_000;
const MAX_READS: usize = 16;

/// The delay after a change, in whole steps and within ±30 s.
pub fn change_delay(delay: i64, change: i64) -> i64 {
    let steps = ((delay + change) as f64 / STEP as f64).round() as i64;
    (steps * STEP).clamp(-LIMIT, LIMIT)
}

/// A button held for longer takes larger steps.
pub fn held_step(held: Duration) -> i64 {
    if held < Duration::from_millis(1500) {
        STEP
    } else {
        STEP * 5
    }
}

pub fn format_delay(delay: i64) -> String {
    let sign = match delay {
        1.. => "+",
        0 => "",
        _ => "−",
    };
    format!("{sign}{:.1}s", delay.abs() as f64 / 1000.)
}

/// Finds the delay that lines an add-on's subtitle up with the timing of the
/// subtitles inside the video. The error is a sentence for the user.
pub async fn auto_sync(video: String, subtitle: String) -> Result<i64, &'static str> {
    const UNREADABLE: &str = "Could not read this video's subtitle timing.";
    let found = on_runtime(async move {
        let subtitle = HTTP.get(subtitle).send().await?;
        let starts = subtitle_starts(&check(subtitle).await?.text().await?);
        Ok(match embedded_starts(&video).await? {
            Ok(reference) => align_subtitle(&reference, &starts)
                .map(|found| change_delay(found.delay_ms, 0))
                .ok_or("These subtitles do not match the embedded ones."),
            Err(TimelineError::UnsupportedContainer) => {
                Err("Auto sync works with MKV and MP4 videos.")
            }
            Err(TimelineError::NoSubtitleTiming) => {
                Err("This video has no embedded subtitles to sync against.")
            }
            Err(_) => Err(UNREADABLE),
        })
    });
    found.await.unwrap_or_else(|error| {
        eprintln!("auto sync failed: {error:#}");
        Err(UNREADABLE)
    })
}

/// When the lines of the subtitles inside a video start. Reads only the parts
/// the core asks for.
async fn embedded_starts(video: &str) -> Result<Result<Vec<i64>, TimelineError>> {
    let mut ranges = Vec::new();
    let mut size = None;
    for _ in 0..MAX_READS {
        let (offset, length) = match subtitle_timeline(&ranges, size) {
            Ok(TimelineStep::Timeline { starts }) => return Ok(Ok(starts)),
            Ok(TimelineStep::Need { offset, length }) => (offset, length),
            Err(error) => return Ok(Err(error)),
        };
        let range = format!("bytes={offset}-{}", offset + length - 1);
        let response = HTTP.get(video).header(RANGE, range).send().await?;
        if response.status() != StatusCode::PARTIAL_CONTENT {
            bail!("the video server does not support range requests");
        }
        let total = response.headers().get(CONTENT_RANGE);
        let total = total.and_then(|range| range.to_str().ok()?.rsplit('/').next()?.parse().ok());
        size = size.or(total);
        let data = response.bytes().await.context("reading the video")?;
        ranges.push(ByteRange {
            offset,
            data: BASE64_STANDARD.encode(data),
        });
    }
    bail!("the subtitle index is spread over too many places")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_move_in_steps_and_stay_in_range() {
        assert_eq!(change_delay(100, STEP), 200);
        assert_eq!(change_delay(0, 1_260), 1_300);
        assert_eq!(change_delay(-29_900, -500), -30_000);
        assert_eq!(held_step(Duration::from_millis(400)), 100);
        assert_eq!(held_step(Duration::from_secs(2)), 500);
    }

    #[test]
    fn delays_show_their_direction() {
        assert_eq!(format_delay(0), "0.0s");
        assert_eq!(format_delay(300), "+0.3s");
        assert_eq!(format_delay(-1_500), "−1.5s");
    }
}
