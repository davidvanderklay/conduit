//! Requests to the Conduit server and to add-ons.
//!
//! `conduit-core` only fetches inside WebAssembly, so this client has its own
//! HTTP layer. Requests run on a small Tokio runtime and can be awaited from
//! GPUI tasks.

use crate::{
    meta::{Meta, normalize_meta},
    queue::QueueItem,
    skip::{self, Segment},
    store,
};
use anyhow::{Context as _, Result, bail};
use conduit_core::{
    AddonManifest, CatalogItem, ExtraArg, PlaybackSource, ResourceRequest, Stream,
    home::HomeRowSetting,
    media::{Progress, is_playback_complete},
};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    future::Future,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::{runtime::Runtime, sync::Semaphore};
use url::Url;

const SESSION: &str = "session.json";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("network")
        .enable_all()
        .build()
        .expect("network runtime")
});

pub static HTTP: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .expect("HTTP client")
});

/// Keeps fast scrolling from opening hundreds of image requests at once.
static IMAGE_REQUESTS: Semaphore = Semaphore::const_new(16);

pub async fn on_runtime<T: Send + 'static>(
    request: impl Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    RUNTIME.spawn(request).await?
}

/// Where the user is signed in. Kept in this app's own config directory.
#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub server: String,
    token: String,
}

impl Session {
    pub fn new(server: String, token: String) -> Self {
        Self { server, token }
    }

    pub fn load() -> Option<Self> {
        store::read(SESSION)
    }

    pub fn save(&self) -> Result<()> {
        store::write(SESSION, self)
    }

    pub fn forget() {
        store::remove(SESSION);
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub home_rows: Vec<HomeRowSetting>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Addon {
    pub id: String,
    pub manifest_id: String,
    pub manifest_url: String,
    pub manifest: AddonManifest,
    pub enabled: bool,
}

/// A progress row. The core type holds the fields its decisions need.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchProgress {
    #[serde(flatten)]
    pub core: Progress,
    pub name: String,
    pub poster: Option<String>,
    pub video_title: Option<String>,
    pub playback_source: Option<PlaybackSource>,
}

/// What is being watched, as progress rows record it.
#[derive(Debug, Clone)]
pub struct Watching {
    pub media_type: String,
    pub media_id: String,
    pub video_id: String,
    pub name: String,
    pub poster: Option<String>,
    pub video_title: Option<String>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub source: Option<PlaybackSource>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Subtitle {
    pub url: String,
    #[serde(default)]
    pub lang: String,
}

#[derive(Clone)]
pub struct Api {
    session: Arc<Session>,
}

impl Api {
    pub fn new(session: Session) -> Self {
        Self {
            session: Arc::new(session),
        }
    }

    /// Checks the server, then signs in with an email and password.
    pub async fn sign_in(server: String, email: String, password: String) -> Result<Session> {
        on_runtime(async move {
            let server = normalize_server_url(&server)?;
            let health: Value = HTTP
                .get(format!("{server}/health"))
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .context("Could not reach the server.")?
                .json()
                .await
                .unwrap_or_default();
            if health["status"] != "ok" {
                bail!("This does not appear to be a conduit server.");
            }
            let response = HTTP
                .post(format!("{server}/api/auth/sign-in/email"))
                .json(&json!({ "email": email.trim(), "password": password }))
                .send()
                .await?;
            let token = response
                .headers()
                .get("set-auth-token")
                .and_then(|token| token.to_str().ok())
                .map(str::to_owned);
            check(response).await?;
            Ok(Session::new(
                server,
                token.context("The server sent no session.")?,
            ))
        })
        .await
    }

    pub async fn sign_out(self) -> Result<()> {
        on_runtime(async move {
            check(
                self.request(Method::POST, "/api/auth/sign-out")
                    .json(&json!({}))
                    .send()
                    .await?,
            )
            .await
            .map(drop)
        })
        .await
    }

    pub async fn profiles(&self) -> Result<Vec<Profile>> {
        #[derive(Deserialize)]
        struct Household {
            profiles: Vec<Profile>,
        }
        #[derive(Deserialize)]
        struct Bootstrap {
            households: Vec<Household>,
        }
        let bootstrap: Bootstrap = self.get("/v1/bootstrap".into()).await?;
        Ok(bootstrap
            .households
            .into_iter()
            .flat_map(|household| household.profiles)
            .collect())
    }

    pub async fn addons(&self, profile: &str) -> Result<Vec<Addon>> {
        #[derive(Deserialize)]
        struct Addons {
            addons: Vec<Addon>,
        }
        let addons: Addons = self.get(format!("/v1/profiles/{profile}/addons")).await?;
        Ok(addons
            .addons
            .into_iter()
            .filter(|addon| addon.enabled)
            .collect())
    }

    /// `view` is `continue` or `status`.
    pub async fn progress(
        &self,
        profile: &str,
        view: &str,
        limit: u32,
    ) -> Result<Vec<WatchProgress>> {
        #[derive(Deserialize)]
        struct Items {
            items: Vec<WatchProgress>,
        }
        let path = format!("/v1/profiles/{profile}/progress?view={view}&limit={limit}");
        Ok(self.get::<Items>(path).await?.items)
    }

    pub async fn save_progress(
        &self,
        profile: &str,
        watching: Watching,
        (position_ms, duration_ms): (i64, i64),
        (session, sequence): (Arc<str>, u32),
    ) -> Result<()> {
        let body = json!({
            "operationId": uuid::Uuid::new_v4(),
            "operation": {
                "type": "upsert",
                "identity": {
                    "mediaType": watching.media_type,
                    "mediaId": watching.media_id,
                    "videoId": watching.video_id,
                    "season": watching.season,
                    "episode": watching.episode,
                },
                "name": watching.name,
                "poster": watching.poster,
                "videoTitle": watching.video_title,
                "positionMs": position_ms,
                "durationMs": duration_ms,
                "watched": is_playback_complete(position_ms, duration_ms),
                "playbackSource": watching.source,
                "checkpointSessionId": &*session,
                "checkpointSequence": sequence,
            },
        });
        let body = without_nulls(body);
        let path = format!("/v1/profiles/{profile}/progress/operations");
        let request = self.request(Method::POST, &path).json(&body);
        on_runtime(async move { check(request.send().await?).await.map(drop) }).await
    }

    pub async fn queue(&self, profile: &str) -> Result<Vec<QueueItem>> {
        let queue: Value = self.get(format!("/v1/profiles/{profile}/queue")).await?;
        Ok(entries(queue, "items"))
    }

    pub async fn save_queue(&self, profile: &str, items: &[QueueItem]) -> Result<()> {
        let path = format!("/v1/profiles/{profile}/queue");
        let request = self.request(Method::PUT, &path);
        let request = request.json(&json!({ "items": items }));
        on_runtime(async move { check(request.send().await?).await.map(drop) }).await
    }

    /// Where an episode's intro, recap and outro are.
    pub async fn skip_segments(&self, query: &str) -> Result<Vec<Segment>> {
        let path = format!("/v1/playback/skip-segments?{query}");
        Ok(skip::parse(&self.get(path).await?))
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        HTTP.request(method, format!("{}{path}", self.session.server))
            .bearer_auth(&self.session.token)
    }

    async fn get<T: DeserializeOwned + Send + 'static>(&self, path: String) -> Result<T> {
        let request = self.request(Method::GET, &path);
        on_runtime(async move { Ok(check(request.send().await?).await?.json().await?) }).await
    }
}

impl Addon {
    async fn resource(&self, resource: &str, media_type: &str, id: &str) -> Result<Value> {
        self.request(resource, media_type, id, Vec::new(), REQUEST_TIMEOUT)
            .await
    }

    async fn request(
        &self,
        resource: &str,
        media_type: &str,
        id: &str,
        extras: Vec<ExtraArg>,
        timeout: Duration,
    ) -> Result<Value> {
        let request = ResourceRequest {
            resource: resource.into(),
            media_type: media_type.into(),
            id: id.into(),
            extras,
        };
        let request = HTTP.get(request.url(&self.manifest_url)?).timeout(timeout);
        on_runtime(async move { Ok(check(request.send().await?).await?.json().await?) }).await
    }

    /// Searches one catalog. A slow add-on must not hold up the others.
    pub async fn search(&self, kind: &str, id: &str, query: &str) -> Result<Vec<CatalogItem>> {
        let extras = vec![ExtraArg {
            name: "search".into(),
            value: query.into(),
        }];
        let limit = Duration::from_secs(8);
        let response = self.request("catalog", kind, id, extras, limit).await?;
        Ok(entries(response, "metas"))
    }

    pub async fn catalog(&self, media_type: &str, id: &str) -> Result<Vec<CatalogItem>> {
        Ok(entries(
            self.resource("catalog", media_type, id).await?,
            "metas",
        ))
    }

    pub async fn streams(&self, media_type: &str, video_id: &str) -> Result<Vec<Stream>> {
        Ok(entries(
            self.resource("stream", media_type, video_id).await?,
            "streams",
        ))
    }

    pub async fn subtitles(&self, media_type: &str, video_id: &str) -> Result<Vec<Subtitle>> {
        // The automatic choice waits for every add-on, so none may stall it.
        let limit = Duration::from_secs(10);
        let request = self.request("subtitles", media_type, video_id, Vec::new(), limit);
        Ok(entries(request.await?, "subtitles"))
    }
}

/// The first add-on that knows a title supplies its details.
pub async fn load_meta(addons: &[Addon], item: &CatalogItem) -> Option<Meta> {
    for addon in addons {
        if !addon.manifest.supports("meta", &item.media_type, &item.id) {
            continue;
        }
        match addon.resource("meta", &item.media_type, &item.id).await {
            Ok(response) if response["meta"].is_object() => {
                return Some(normalize_meta(&response["meta"], item));
            }
            Ok(_) => {}
            Err(error) => eprintln!("{} has no details: {error:#}", addon.manifest.name),
        }
    }
    None
}

pub async fn image(url: String) -> Result<Vec<u8>> {
    on_runtime(async move {
        let _permit = IMAGE_REQUESTS.acquire().await?;
        let response = HTTP.get(url).send().await?.error_for_status()?;
        Ok(response.bytes().await?.to_vec())
    })
    .await
}

/// Reads a list and drops entries that do not parse, so one bad entry from an
/// add-on does not hide the rest.
fn entries<T: DeserializeOwned>(mut response: Value, name: &str) -> Vec<T> {
    let Value::Array(entries) = response[name].take() else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect()
}

/// The server rejects null for optional fields, so unknown ones are left out.
fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| (name, without_nulls(value)))
            .collect(),
        value => value,
    }
}

pub async fn check(response: reqwest::Response) -> Result<reqwest::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body: Value = response.json().await.unwrap_or_default();
    match body["message"].as_str() {
        Some(message) => bail!("{message}"),
        None if status == StatusCode::UNAUTHORIZED => bail!("Sign in again."),
        None => bail!("The server responded with status {}.", status.as_u16()),
    }
}

/// The same rules as `normalizeServerUrl` in `apps/web/src/lib/server.ts`.
pub fn normalize_server_url(value: &str) -> Result<String> {
    let url = Url::parse(value.trim())
        .context("Enter a complete URL, such as https://conduit.example.com.")?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("The server address must start with http:// or https://.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("The server address cannot contain a username or password.");
    }
    if url.query().is_some() || url.fragment().is_some() {
        bail!("The server address cannot contain a query or fragment.");
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_urls_are_normalized() {
        assert_eq!(
            normalize_server_url(" https://a.example/ ").unwrap(),
            "https://a.example"
        );
        assert_eq!(
            normalize_server_url("http://a.example/x/").unwrap(),
            "http://a.example/x"
        );
        for bad in [
            "a.example",
            "ftp://a.example",
            "https://u:p@a.example",
            "https://a.example?q",
        ] {
            assert!(normalize_server_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_bad_entry_does_not_hide_the_rest() {
        let response =
            json!({ "metas": [{ "id": "a", "type": "movie", "name": "A" }, { "id": 1 }] });
        let items: Vec<CatalogItem> = entries(response, "metas");
        assert_eq!(items.len(), 1);
    }
}
