//! Fills what Cinemeta cut or left out of a title's details from its live host,
//! which usually has both. Follows `apps/web/src/lib/cinemeta.ts`.

use crate::{
    api::{HTTP, check, on_runtime},
    library::Key,
    meta::{Meta, normalize_meta},
};
use anyhow::{Result, ensure};
use conduit_core::{CatalogItem, ResourceRequest};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock, time::Duration};

pub const ORIGIN: &str = "https://v3-cinemeta.strem.io/";
const LIVE: &str = "https://cinemeta-live.strem.io/manifest.json";
const TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LiveDetails {
    description: Option<String>,
    rating: Option<String>,
}

/// Kept until the app closes, so that a title it cannot complete is not asked
/// for again.
static ANSWERS: LazyLock<Mutex<HashMap<Key, LiveDetails>>> = LazyLock::new(Mutex::default);

pub fn answered(key: &Key) -> Option<LiveDetails> {
    ANSWERS.lock().get(key).cloned()
}

/// `None` without a quick answer.
pub async fn ask(key: Key) -> Option<LiveDetails> {
    match request(LIVE, &key).await {
        Ok(live) => {
            ANSWERS.lock().insert(key, live.clone());
            Some(live)
        }
        Err(error) => {
            eprintln!("Cinemeta's live host has no details: {error:#}");
            None
        }
    }
}

async fn request(manifest_url: &str, (media_type, id): &Key) -> Result<LiveDetails> {
    let request = ResourceRequest {
        resource: "meta".into(),
        media_type: media_type.clone(),
        id: id.clone(),
        extras: Vec::new(),
    };
    let request = HTTP.get(request.url(manifest_url)?).timeout(TIMEOUT);
    let response: Value =
        on_runtime(async move { Ok(check(request.send().await?).await?.json().await?) }).await?;
    ensure!(response["meta"].is_object(), "it does not know the title");
    // The catalog's own description must not stand in for a missing one.
    let item: CatalogItem =
        serde_json::from_value(json!({ "id": id, "type": media_type, "name": "" }))?;
    let meta = normalize_meta(&response["meta"], &item);
    Ok(LiveDetails {
        description: meta.description,
        rating: meta.rating,
    })
}

fn is_cut(description: &str) -> bool {
    let description = description.trim_end();
    description.ends_with("...") || description.ends_with('…')
}

impl Meta {
    fn is_cut(&self) -> bool {
        self.description.as_deref().is_some_and(is_cut)
    }

    /// Whether Cinemeta cut the description mid-word or left out the rating.
    pub fn has_gaps(&self) -> bool {
        self.from_cinemeta && (self.is_cut() || self.rating.is_none())
    }

    pub fn fill_gaps(&mut self, live: LiveDetails) {
        if !self.has_gaps() {
            return;
        }
        if self.is_cut()
            && let Some(description) = live.description.filter(|text| !is_cut(text))
        {
            self.description = Some(description);
        }
        self.rating = self.rating.take().or(live.rating);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read as _, Write as _},
        net::TcpListener,
        sync::Arc,
        time::Instant,
    };

    fn meta(description: &str, rating: Option<&str>) -> Meta {
        let item = json!({ "id": "tt1", "type": "series", "name": "Title" });
        let raw = json!({
            "description": description, "imdbRating": rating, "poster": "https://a.test/poster",
            "videos": [{ "id": "tt1:1:1", "season": 1, "episode": 1 }],
        });
        Meta {
            from_cinemeta: true,
            ..normalize_meta(&raw, &serde_json::from_value(item).unwrap())
        }
    }

    fn live(description: &str, rating: &str) -> LiveDetails {
        let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        LiveDetails {
            description: some(description),
            rating: some(rating),
        }
    }

    #[test]
    fn only_gaps_are_filled() {
        let full = "Live, complete.";
        for (description, rating, live, expected) in [
            ("Cut sho...", Some("7.0"), live(full, "8.4"), (full, "7.0")),
            ("Cut sho… ", Some("7.0"), live(full, "8.4"), (full, "7.0")),
            ("Whole.", None, live(full, "8.4"), ("Whole.", "8.4")),
            ("Whole.", Some(" "), live(full, "8.4"), ("Whole.", "8.4")),
            ("Cut sho...", None, live(full, "8.4"), (full, "8.4")),
            ("Cut...", None, live("Also cu...", "8.4"), ("Cut...", "8.4")),
            ("Cut...", Some("7.0"), live("", "8.4"), ("Cut...", "7.0")),
            ("Whole.", None, live(full, ""), ("Whole.", "")),
        ] {
            let mut meta = meta(description, rating);
            assert!(meta.has_gaps(), "{description} {rating:?}");
            let before = meta.clone();
            meta.fill_gaps(live);
            assert_eq!(meta.description.as_deref(), Some(expected.0));
            assert_eq!(meta.rating.as_deref().unwrap_or_default(), expected.1);
            // The page tells by these whether to load anything again.
            assert!(Arc::ptr_eq(&meta.videos, &before.videos));
            assert_eq!(meta.poster, before.poster);
            assert_eq!(meta.name, before.name);
        }
    }

    #[test]
    fn complete_details_and_other_add_ons_are_left_alone() {
        let other = Meta {
            from_cinemeta: false,
            ..meta("Cut sho...", None)
        };
        for mut meta in [meta("Whole.", Some("7.0")), other] {
            let before = meta.description.clone();
            assert!(!meta.has_gaps());
            meta.fill_gaps(live("Live, complete.", "8.4"));
            assert_eq!(meta.description, before);
            assert_ne!(meta.rating.as_deref(), Some("8.4"));
        }
    }

    /// Asks a host that sends this once, or never answers.
    fn answer(response: Option<(&str, &str)>) -> (Result<LiveDetails>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/manifest.json", listener.local_addr().unwrap());
        let response = response.map(|(status, body)| {
            let length = body.len();
            format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n{body}")
        });
        let host = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let read = stream.read(&mut request).unwrap();
            match response {
                Some(response) => stream.write_all(response.as_bytes()).unwrap(),
                // Until the client gives up.
                None => drop(stream.read(&mut [0; 1])),
            }
            String::from_utf8_lossy(&request[..read]).into_owned()
        });
        let key = ("movie".to_owned(), "tt1".to_owned());
        let result = futures::executor::block_on(request(&url, &key));
        (result, host.join().unwrap())
    }

    #[test]
    fn the_live_host_is_asked_for_the_same_title() {
        let body = r#"{"meta":{"description":"Live, complete.","imdbRating":"8.4"}}"#;
        let (result, request) = answer(Some(("200 OK", body)));
        assert_eq!(result.unwrap(), live("Live, complete.", "8.4"));
        assert!(
            request.starts_with("GET /meta/movie/tt1.json "),
            "{request}"
        );
    }

    #[test]
    fn a_failed_request_is_no_answer() {
        let whole = r#"{"meta":{"description":"Live, complete."}}"#;
        for response in [
            ("500 Internal Server Error", whole),
            ("200 OK", "not json"),
            ("200 OK", "{}"),
        ] {
            assert!(answer(Some(response)).0.is_err(), "{response:?}");
        }
        let start = Instant::now();
        assert!(answer(None).0.is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
