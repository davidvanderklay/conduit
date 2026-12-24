use crate::collection::{merge_collection, CollectionTitle};
use crate::home::{arrange_home_rows, HomeCatalog, HomeRowSetting};
use crate::language::{playback_languages, track_language_code};
use crate::media::{
    audio_track_display, continue_watching, eligible_watch_videos, episode_progress,
    episode_watch_state, group_continue_watching, is_playback_complete, order_library,
    poster_watch_state, release_date_key, AudioTrackInfo, LibraryItem, LibrarySort, Progress,
    Video,
};
use crate::playback::{
    is_playable_stream_url, playback_source, PlaybackSource, Stream, StreamCandidate,
};
use crate::ratings::is_allowed;
use crate::subtitle_sync::{align_subtitle, subtitle_starts, subtitle_timeline, ByteRange};
use crate::{AddonManifest, ExtraArg, ResourceRequest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum DomainAction {
    SupportsResource {
        manifest: AddonManifest,
        resource: String,
        media_type: String,
        id: String,
    },
    BuildResourceUrl {
        manifest_url: String,
        resource: String,
        media_type: String,
        id: String,
        #[serde(default)]
        extras: Vec<ExtraArg>,
    },
    PlaybackSource {
        addon_id: String,
        stream: Stream,
    },
    IsPlayableStreamUrl {
        value: Option<String>,
    },
    IsPlayableStream {
        stream: Stream,
        #[serde(default)]
        p2p_available: bool,
    },
    SelectSavedStream {
        streams: Vec<StreamCandidate>,
        source: Option<PlaybackSource>,
        #[serde(default)]
        p2p_available: bool,
    },
    SelectSingleStream {
        streams: Vec<StreamCandidate>,
        excluded: Option<Stream>,
        #[serde(default)]
        p2p_available: bool,
    },
    RankStreams {
        streams: Vec<StreamCandidate>,
        previous: Option<PlaybackSource>,
        saved: Option<PlaybackSource>,
        #[serde(default)]
        p2p_available: bool,
    },
    EpisodeWatchState {
        progress: Option<Progress>,
    },
    EpisodeProgress {
        progress: Option<Progress>,
    },
    PosterWatchState {
        progress: Vec<Progress>,
        media_type: String,
        media_id: String,
        #[serde(default)]
        episode_ids: Vec<String>,
    },
    GroupContinueWatching {
        progress: Vec<Progress>,
    },
    ContinueWatching {
        progress: Progress,
        videos: Vec<Video>,
        today: String,
        now_ms: i64,
        #[serde(default)]
        watched_video_ids: HashSet<String>,
    },
    EligibleWatchVideos {
        videos: Vec<Video>,
        season: Option<i32>,
        now_ms: i64,
    },
    ArrangeHomeRows {
        catalogs: Vec<HomeCatalog>,
        #[serde(default)]
        settings: Vec<HomeRowSetting>,
    },
    MergeCollection {
        sources: Vec<Vec<CollectionTitle>>,
    },
    OrderLibrary {
        items: Vec<LibraryItem>,
        progress: Vec<Progress>,
        sort: LibrarySort,
        #[serde(default)]
        episode_ids: HashMap<String, Vec<String>>,
    },
    ReleaseDateKey {
        value: Option<String>,
    },
    IsPlaybackComplete {
        position_ms: i64,
        duration_ms: i64,
    },
    AudioTrackDisplay {
        info: AudioTrackInfo,
        fallback: String,
    },
    AllowedRatings {
        max_age: u8,
        ratings: Vec<Option<String>>,
    },
    PlaybackLanguages,
    LanguageCode {
        #[serde(default)]
        language: Option<String>,
        #[serde(default)]
        label: Option<String>,
    },
    SubtitleTimeline {
        ranges: Vec<ByteRange>,
        #[serde(default)]
        size: Option<u64>,
    },
    AlignSubtitle {
        reference: Vec<i64>,
        subtitle: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DomainResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<DomainError>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DomainError {
    code: &'static str,
    message: String,
}

pub fn evaluate_json(json: &str) -> String {
    let action = match serde_json::from_str::<DomainAction>(json) {
        Ok(action) => action,
        Err(error) => return error_response("invalid_action", error),
    };
    let result = match action {
        DomainAction::SupportsResource {
            manifest,
            resource,
            media_type,
            id,
        } => value_response(manifest.supports(&resource, &media_type, &id)),
        DomainAction::BuildResourceUrl {
            manifest_url,
            resource,
            media_type,
            id,
            extras,
        } => ResourceRequest {
            resource,
            media_type,
            id,
            extras,
        }
        .url(&manifest_url)
        .map(|url| value_response(url.to_string()))
        .unwrap_or_else(|error| error_response("invalid_resource_request", error)),
        DomainAction::PlaybackSource { addon_id, stream } => {
            value_response(playback_source(addon_id, &stream))
        }
        DomainAction::IsPlayableStreamUrl { value } => {
            value_response(is_playable_stream_url(value.as_deref()))
        }
        DomainAction::IsPlayableStream {
            stream,
            p2p_available,
        } => value_response(crate::playback::is_playable_stream(&stream, p2p_available)),
        DomainAction::SelectSavedStream {
            streams,
            source,
            p2p_available,
        } => value_response(crate::playback::select_saved_stream_with_p2p(
            &streams,
            source.as_ref(),
            p2p_available,
        )),
        DomainAction::SelectSingleStream {
            streams,
            excluded,
            p2p_available,
        } => value_response(crate::playback::select_single_stream_with_p2p(
            &streams,
            excluded.as_ref(),
            p2p_available,
        )),
        DomainAction::RankStreams {
            streams,
            previous,
            saved,
            p2p_available,
        } => value_response(crate::playback::rank_streams_with_p2p(
            &streams,
            previous.as_ref(),
            saved.as_ref(),
            p2p_available,
        )),
        DomainAction::EpisodeWatchState { progress } => {
            value_response(episode_watch_state(progress.as_ref()))
        }
        DomainAction::EpisodeProgress { progress } => {
            value_response(episode_progress(progress.as_ref()))
        }
        DomainAction::PosterWatchState {
            progress,
            media_type,
            media_id,
            episode_ids,
        } => value_response(poster_watch_state(
            &progress,
            &media_type,
            &media_id,
            &episode_ids,
        )),
        DomainAction::GroupContinueWatching { progress } => {
            value_response(group_continue_watching(&progress))
        }
        DomainAction::ContinueWatching {
            progress,
            videos,
            today,
            now_ms,
            watched_video_ids,
        } => value_response(continue_watching(
            &progress,
            &videos,
            &today,
            now_ms,
            &watched_video_ids,
        )),
        DomainAction::EligibleWatchVideos {
            videos,
            season,
            now_ms,
        } => value_response(eligible_watch_videos(&videos, season, now_ms)),
        DomainAction::ArrangeHomeRows { catalogs, settings } => {
            value_response(arrange_home_rows(catalogs, &settings))
        }
        DomainAction::MergeCollection { sources } => {
            value_response(merge_collection(sources, |title| {
                (title.media_type.clone(), title.id.clone())
            }))
        }
        DomainAction::OrderLibrary {
            items,
            progress,
            sort,
            episode_ids,
        } => value_response(order_library(&items, &progress, sort, &episode_ids)),
        DomainAction::ReleaseDateKey { value } => {
            value_response(release_date_key(value.as_deref()))
        }
        DomainAction::IsPlaybackComplete {
            position_ms,
            duration_ms,
        } => value_response(is_playback_complete(position_ms, duration_ms)),
        DomainAction::AudioTrackDisplay { info, fallback } => {
            value_response(audio_track_display(&info, &fallback))
        }
        DomainAction::AllowedRatings { max_age, ratings } => {
            let allowed = ratings
                .iter()
                .map(|rating| is_allowed(max_age, rating.as_deref()));
            value_response(allowed.collect::<Vec<_>>())
        }
        DomainAction::PlaybackLanguages => value_response(playback_languages()),
        DomainAction::LanguageCode { language, label } => {
            value_response(track_language_code(language.as_deref(), label.as_deref()))
        }
        DomainAction::SubtitleTimeline { ranges, size } => subtitle_timeline(&ranges, size)
            .map(value_response)
            .unwrap_or_else(|error| error_response(error.code(), error)),
        DomainAction::AlignSubtitle {
            reference,
            subtitle,
        } => value_response(align_subtitle(&reference, &subtitle_starts(&subtitle))),
    };
    result
}

fn value_response(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(value) => serde_json::to_string(&DomainResponse {
            ok: true,
            value: Some(value),
            error: None,
        })
        .expect("domain response is serializable"),
        Err(error) => error_response("serialization", error),
    }
}

fn error_response(code: &'static str, error: impl std::fmt::Display) -> String {
    serde_json::to_string(&DomainResponse {
        ok: false,
        value: None,
        error: Some(DomainError {
            code,
            message: error.to_string(),
        }),
    })
    .expect("domain error is serializable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_capability_checks() {
        let response: Value = serde_json::from_str(&evaluate_json(
            r#"{
                "type":"supportsResource",
                "manifest":{
                    "id":"org.example","version":"1","name":"Example",
                    "resources":[{"name":"stream","types":["movie"],"idPrefixes":["tt"]}],
                    "types":["movie"],"catalogs":[]
                },
                "resource":"stream","mediaType":"movie","id":"tt123"
            }"#,
        ))
        .unwrap();
        assert_eq!(response["value"], true);
    }

    #[test]
    fn evaluates_subtitle_sync_steps() {
        let need: Value = serde_json::from_str(&evaluate_json(
            r#"{"type":"subtitleTimeline","ranges":[],"size":5000000}"#,
        ))
        .unwrap();
        assert_eq!(need["value"]["kind"], "need");
        assert_eq!(need["value"]["offset"], 0);
        let unsupported: Value = serde_json::from_str(&evaluate_json(
            r#"{"type":"subtitleTimeline","ranges":[{"offset":0,"data":"I0VYVE0zVQojRVhU"}],"size":12}"#,
        ))
        .unwrap();
        assert_eq!(unsupported["error"]["code"], "unsupported_container");
        let unmatched: Value = serde_json::from_str(&evaluate_json(
            r#"{"type":"alignSubtitle","reference":[1000],"subtitle":"1\n00:00:01,000 --> 00:00:02,000\nHi"}"#,
        ))
        .unwrap();
        assert_eq!(unmatched["ok"], true);
        assert_eq!(unmatched["value"], Value::Null);
    }

    #[test]
    fn returns_stable_invalid_action_errors() {
        let response: Value = serde_json::from_str(&evaluate_json("{}")).unwrap();
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_action");
    }
}
