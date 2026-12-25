//! Title details from add-ons, made safe to show.
//!
//! Ported from `apps/web/src/lib/metadata.ts`, `catalog-title.ts` and
//! `continue-watching.ts`. None of this exists in `conduit-core` yet, and the
//! mobile app has its own Kotlin copy.

use conduit_core::{
    CatalogItem,
    media::{self, ContinueWatchingKind, Progress},
};
use jiff::{Timestamp, Zoned, civil::Date};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub poster: Option<String>,
    pub background: Option<String>,
    pub logo: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub release_info: Option<String>,
    /// The day a movie came out.
    pub released: Option<String>,
    pub runtime: Option<String>,
    pub rating: Option<String>,
    /// Who may watch it, such as "PG-13".
    pub content_rating: Option<String>,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub director: Vec<String>,
    pub writer: Vec<String>,
    pub country: Option<String>,
    pub awards: Option<String>,
    /// Its address.
    pub trailer: Option<String>,
    pub videos: Arc<[Video]>,
    /// Cinemeta sent this. It cuts some descriptions and leaves out some ratings.
    #[serde(skip)]
    pub from_cinemeta: bool,
}

/// An episode. The core type holds the fields its decisions need.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Video {
    pub core: media::Video,
    pub title: String,
    pub thumbnail: Option<String>,
    pub overview: Option<String>,
    pub runtime: Option<String>,
}

impl Meta {
    pub fn core_videos(&self) -> Vec<media::Video> {
        self.videos.iter().map(|video| video.core.clone()).collect()
    }
}

/// Season numbers in display order, with specials last.
pub fn seasons(videos: &[Video]) -> Vec<i32> {
    let mut seasons: Vec<i32> = videos.iter().map(Video::season).collect();
    seasons.sort_unstable_by_key(|season| (*season == 0, *season));
    seasons.dedup();
    seasons
}

pub fn season_label(season: i32) -> String {
    match season {
        0 => "Specials".into(),
        season => format!("Season {season}"),
    }
}

pub fn is_released(video: &Video) -> bool {
    !media::eligible_watch_videos(std::slice::from_ref(&video.core), None, now_ms()).is_empty()
}

/// The released episode after `current`, across seasons. Specials do not count,
/// as in `adjacentSeriesVideo`.
pub fn next_episode(videos: &[Video], current: usize) -> Option<usize> {
    let place = |video: &Video| {
        let (season, episode) = (video.core.season?, video.core.episode?);
        (season > 0 && is_released(video)).then_some((season, episode))
    };
    let current = place(videos.get(current)?)?;
    let videos = videos.iter().enumerate();
    videos
        .filter_map(|(index, video)| Some((place(video)?, index)))
        .filter(|(place, _)| *place > current)
        .min()
        .map(|(_, index)| index)
}

impl Video {
    pub fn season(&self) -> i32 {
        self.core.season.unwrap_or(1)
    }

    pub fn label(&self) -> String {
        match (self.core.season, self.core.episode) {
            (Some(0), Some(episode)) => format!("Special {episode}"),
            (Some(0), None) => "Special".into(),
            (Some(season), Some(episode)) => format!("S{season} E{episode}"),
            (None, Some(episode)) => format!("Episode {episode}"),
            _ => "Episode".into(),
        }
    }
}

pub fn normalize_meta(raw: &Value, fallback: &CatalogItem) -> Meta {
    let first = |names: &[&str]| names.iter().find_map(|name| text(&raw[*name]));
    let image = |name: &str| text(&raw[name]).filter(|url| is_web_url(url));
    let list = |names: &[&str]| {
        names
            .iter()
            .map(|name| string_list(&raw[*name]))
            .find(|v| !v.is_empty())
    };
    let videos = raw["videos"].as_array().into_iter().flatten().enumerate();
    Meta {
        poster: image("poster").or_else(|| fallback.poster.clone()),
        background: image("background").or_else(|| fallback.background.clone()),
        logo: image("logo"),
        name: first(&["name", "title"]).unwrap_or_else(|| fallback.name.clone()),
        description: first(&["description", "overview"]).or_else(|| fallback.description.clone()),
        release_info: first(&["releaseInfo", "year"]),
        released: first(&["released"]),
        runtime: first(&["runtime"]),
        rating: first(&["imdbRating", "rating"]),
        content_rating: first(&["contentRating", "certification", "ageRating"]),
        genres: list(&["genres"]).unwrap_or_default(),
        cast: list(&["cast"]).unwrap_or_default(),
        director: list(&["director", "directors"]).unwrap_or_default(),
        writer: list(&["writer", "writers"]).unwrap_or_default(),
        country: first(&["country"]),
        awards: first(&["awards"]),
        trailer: trailer(raw),
        videos: videos
            .filter_map(|(index, video)| normalize_video(video, index))
            .collect(),
        from_cinemeta: false,
    }
}

fn normalize_video(raw: &Value, index: usize) -> Option<Video> {
    let first = |names: &[&str]| names.iter().find_map(|name| text(&raw[*name]));
    let number = |name: &str| text(&raw[name])?.parse::<i32>().ok().filter(|n| *n >= 0);
    let episode = number("episode");
    Some(Video {
        core: media::Video {
            id: text(&raw["id"])?,
            season: number("season"),
            episode,
            released: first(&["released", "airDate"]),
            available: raw["available"].as_bool(),
        },
        title: first(&["title", "name"])
            .unwrap_or_else(|| format!("Episode {}", episode.unwrap_or(index as i32 + 1))),
        thumbnail: first(&["thumbnail", "poster"]).filter(|url| is_web_url(url)),
        overview: first(&["overview", "description"]),
        runtime: first(&["runtime"]),
    })
}

/// The first trailer. Add-ons send either a YouTube id or an address.
fn trailer(raw: &Value) -> Option<String> {
    let entries = |list: &str| raw[list].as_array().cloned().unwrap_or_default();
    let is_id = |id: &String| {
        let mut letters = id.chars();
        letters.all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_'))
    };
    let mut streams = entries("trailerStreams").into_iter();
    let stream =
        streams.find_map(|entry| text(&entry["youtubeId"]).filter(|id| id.len() >= 6 && is_id(id)));
    let mut trailers = entries("trailers").into_iter();
    let source = stream.or_else(|| trailers.find_map(|entry| text(&entry["source"])))?;
    if is_web_url(&source) {
        return Some(source);
    }
    is_id(&source).then(|| format!("https://www.youtube.com/watch?v={source}"))
}

fn text(value: &Value) -> Option<String> {
    const LIMIT: usize = 12_000;
    let text = match value {
        Value::String(text) => text.replace('\0', ""),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    let text: String = text.trim().chars().take(LIMIT).collect();
    (!text.is_empty()).then_some(text)
}

fn string_list(value: &Value) -> Vec<String> {
    let mut values: Vec<String> = match value {
        Value::Array(values) => values.iter().filter_map(text).collect(),
        Value::String(values) => values
            .split(',')
            .map(|value| value.trim().to_owned())
            .filter(|v| !v.is_empty())
            .collect(),
        _ => Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    values.retain(|value| seen.insert(value.clone()));
    values.truncate(80);
    values
}

fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// What a list of one media type is called.
pub fn media_type_label(media_type: &str) -> String {
    match media_type.trim().to_lowercase().as_str() {
        "movie" => "Movies".to_owned(),
        "series" => "Series".to_owned(),
        "collection" => "Collections".to_owned(),
        "" => "Catalog".to_owned(),
        other => {
            let mut letters = other.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        }
    }
}

/// Names a Home row after its catalog and media type, as `formatCatalogTitle`
/// does.
pub fn catalog_title(title: &str, media_type: &str) -> String {
    let title = title.trim();
    let kind = media_type.trim().to_lowercase();
    let label = media_type_label(media_type);
    let lower = title.to_lowercase();
    let names = [label.to_lowercase(), kind];
    if title.is_empty() || names.contains(&lower) {
        return label;
    }
    for separator in [" - ", " · "] {
        for name in &names {
            // Lowercasing can change a title's length, so only trust a match
            // that is still a character boundary.
            let suffix = separator.len() + name.len();
            if lower.ends_with(&format!("{separator}{name}"))
                && let Some(base) = title
                    .len()
                    .checked_sub(suffix)
                    .and_then(|end| title.get(..end))
            {
                return format!("{base} · {label}");
            }
        }
    }
    format!("{title} · {label}")
}

pub fn now_ms() -> i64 {
    Timestamp::now().as_millisecond()
}

/// Today in the viewer's time zone, as the core expects it.
pub fn today() -> String {
    Zoned::now().date().to_string()
}

pub fn display_date(value: &str) -> String {
    match parse_day(value) {
        Some(day) => day.strftime("%b %-d, %Y").to_string(),
        None => value.to_owned(),
    }
}

fn parse_day(value: &str) -> Option<Date> {
    media::release_date_key(Some(value))?.parse().ok()
}

/// The badge on a Continue Watching card.
pub fn continue_badge(
    progress: &Progress,
    kind: ContinueWatchingKind,
    released: Option<&str>,
) -> String {
    match kind {
        ContinueWatchingKind::NewEpisode => "New Episode".into(),
        ContinueWatchingKind::NextUp => "Next Up".into(),
        ContinueWatchingKind::CaughtUp => "Caught up".into(),
        ContinueWatchingKind::Completed => "Watched".into(),
        ContinueWatchingKind::Scheduled => released.map(release_label).unwrap_or_default(),
        ContinueWatchingKind::InProgress => {
            let left = progress.duration_ms - progress.position_ms;
            if progress.watched || left <= 0 || progress.duration_ms <= 0 {
                return if progress.media_type == "series" {
                    "Next Up"
                } else {
                    "Resume"
                }
                .into();
            }
            let minutes = (left as u64).div_ceil(60_000).max(1);
            match (minutes / 60, minutes % 60) {
                (0, minutes) => format!("{minutes} min left"),
                (hours, 0) => format!("{hours}h left"),
                (hours, minutes) => format!("{hours}h {minutes}m left"),
            }
        }
    }
}

fn release_label(released: &str) -> String {
    let today = Zoned::now().date();
    match parse_day(released) {
        Some(day) if day == today => "Today".into(),
        Some(day) if today.tomorrow().is_ok_and(|tomorrow| day == tomorrow) => "Tomorrow".into(),
        Some(day) => day.strftime("%b %-d").to_string(),
        None => released.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item() -> CatalogItem {
        serde_json::from_value(json!({ "id": "a", "type": "series", "name": "Fallback" })).unwrap()
    }

    #[test]
    fn meta_survives_loose_add_on_data() {
        let meta = normalize_meta(
            &json!({
                "name": "  ", "poster": "javascript:alert(1)", "year": 1999, "genres": "Drama, Drama, Crime",
                "videos": [{ "id": "a:1", "season": "1", "episode": 2 }, { "title": "no id" }, { "id": "a:0", "season": 0 }]
            }),
            &item(),
        );
        assert_eq!(meta.name, "Fallback");
        assert_eq!(meta.poster, None);
        assert_eq!(meta.release_info.as_deref(), Some("1999"));
        assert_eq!(meta.genres, ["Drama", "Crime"]);
        assert_eq!(meta.videos.len(), 2);
        assert_eq!(meta.videos[0].title, "Episode 2");
        assert_eq!(meta.videos[0].label(), "S1 E2");
        assert_eq!(seasons(&meta.videos), [1, 0]);
    }

    #[test]
    fn trailers_open_on_youtube_or_at_their_address() {
        let trailer = |raw| normalize_meta(&raw, &item()).trailer;
        let video = "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_owned();
        assert_eq!(
            trailer(json!({
                "trailers": [{ "source": "other_one" }],
                "trailerStreams": [{ "youtubeId": "a b" }, { "youtubeId": "dQw4w9WgXcQ" }]
            })),
            Some(video.clone())
        );
        let source = |source| trailer(json!({ "trailers": [{ "source": source }] }));
        assert_eq!(source("dQw4w9WgXcQ"), Some(video));
        assert_eq!(source("https://a.test/t"), Some("https://a.test/t".into()));
        assert_eq!(source("javascript:alert(1)"), None);
        assert_eq!(trailer(json!({})), None);
    }

    #[test]
    fn the_next_episode_is_released_and_not_a_special() {
        let videos = json!({ "videos": [
            { "id": "special", "season": 0, "episode": 1 },
            { "id": "s2e1", "season": 2, "episode": 1, "released": "2020-01-01T00:00:00.000Z" },
            { "id": "s1e1", "season": 1, "episode": 1 },
            { "id": "s1e2", "season": 1, "episode": 2, "available": false },
            { "id": "s2e2", "season": 2, "episode": 2, "released": "2999-01-01T00:00:00.000Z" }
        ] });
        let videos = normalize_meta(&videos, &item()).videos;
        assert_eq!(next_episode(&videos, 2), Some(1));
        assert_eq!(next_episode(&videos, 1), None);
        assert_eq!(next_episode(&videos, 0), None);
    }

    #[test]
    fn catalog_titles_name_the_type_once() {
        assert_eq!(catalog_title("Popular", "movie"), "Popular · Movies");
        assert_eq!(
            catalog_title("Popular - Movies", "movie"),
            "Popular · Movies"
        );
        assert_eq!(catalog_title("series", "series"), "Series");
        assert_eq!(catalog_title("İ - movie", "movie"), "İ · Movies");
    }
}
