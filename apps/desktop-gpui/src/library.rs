//! What a profile saved and watched, and details of its titles. Every page
//! reads them here, so a change shows everywhere.
//!
//! The rules follow `library.ts`, `watch-actions.ts` and `watch-status.ts` in
//! `apps/web/src/lib`.

use crate::{
    api::{Addon, Api, Checkpoint, LibraryItem, Profile, WatchProgress, Watching, load_meta},
    collections::Catalogs,
    meta::{Meta, Video, now_ms},
    queue::Queue,
    ratings::{self, Ratings, Shown},
};
use conduit_core::{
    CatalogItem,
    media::{self, PosterWatchState, eligible_watch_videos, poster_watch_state},
};
use futures::{StreamExt as _, channel::oneshot};
use gpui::{AsyncApp, Context, Entity, SharedString, Task, WeakEntity};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

/// How many titles are looked up, or episodes marked, at the same time.
const AT_ONCE: usize = 6;
/// Details are looked up again after this long, for new episodes.
const FRESH: Duration = Duration::from_secs(30 * 60);
/// The same for a title that no add-on knew.
const RETRY: Duration = Duration::from_secs(60);
/// The same for a rating that the server could not check.
const RATING_RETRY: Duration = Duration::from_secs(3);

/// A title's type and id.
pub type Key = (String, String);

pub fn key(item: &CatalogItem) -> Key {
    (item.media_type.clone(), item.id.clone())
}

/// The server keeps movies and series only.
pub fn can_save(item: &CatalogItem) -> bool {
    matches!(item.media_type.as_str(), "movie" | "series")
}

struct Known {
    meta: Option<Meta>,
    at: Instant,
}

pub struct Library {
    api: Api,
    profile: Arc<Profile>,
    addons: Arc<[Addon]>,
    /// Shows notices.
    queue: Entity<Queue>,
    /// `None` until the server answers.
    items: Option<Vec<LibraryItem>>,
    /// What Continue Watching picks from.
    candidates: Vec<WatchProgress>,
    /// Progress rows of each title, newest first.
    watched: HashMap<Key, Vec<WatchProgress>>,
    error: Option<SharedString>,
    /// Numbers refreshes, so a late answer cannot replace a newer one.
    refreshes: u64,
    applied: u64,
    /// Counts changes to `items`, which an older answer must not undo.
    changes: u64,
    /// Titles with a change on its way to the server.
    busy: HashSet<Key>,
    metas: HashMap<Key, Known>,
    wanted: VecDeque<CatalogItem>,
    /// Titles in `wanted` or being looked up, and who waits for them.
    requested: HashMap<Key, Vec<oneshot::Sender<()>>>,
    lookups: usize,
    ratings: Ratings,
}

impl Library {
    /// The add-ons' catalogs together with the profile's collections.
    pub fn catalogs(&self, profile: &Profile) -> Catalogs {
        Catalogs::new(&self.api, &self.addons(), profile)
    }

    pub fn new(
        api: Api,
        profile: Arc<Profile>,
        addons: Arc<[Addon]>,
        queue: Entity<Queue>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut library = Self {
            api,
            ratings: Ratings::new(&profile),
            profile,
            addons,
            queue,
            items: None,
            candidates: Vec::new(),
            watched: HashMap::new(),
            error: None,
            refreshes: 0,
            applied: 0,
            changes: 0,
            busy: HashSet::new(),
            metas: HashMap::new(),
            wanted: VecDeque::new(),
            requested: HashMap::new(),
            lookups: 0,
        };
        library.refresh(cx).detach();
        library
    }

    pub fn addons(&self) -> Arc<[Addon]> {
        self.addons.clone()
    }

    /// Titles that no add-on knew are looked up again.
    pub fn set_addons(&mut self, addons: Arc<[Addon]>, cx: &mut Context<Self>) {
        self.addons = addons;
        self.metas.retain(|_, known| known.meta.is_some());
        cx.notify();
    }

    /// Takes over a changed age limit.
    pub fn set_profile(&mut self, profile: Arc<Profile>, cx: &mut Context<Self>) {
        self.ratings.set_limit(&profile);
        self.profile = profile;
        cx.notify();
    }

    /// Whether the profile has an age limit.
    pub fn is_limited(&self) -> bool {
        self.ratings.is_limited()
    }

    /// Leaves out what the profile may not see. Titles stay out until their rating is known, which
    /// is looked up here.
    pub fn shown<T>(
        &mut self,
        items: impl IntoIterator<Item = T>,
        key: impl Fn(&T) -> Key,
        cx: &mut Context<Self>,
    ) -> Shown<T> {
        let items = items.into_iter();
        if !self.is_limited() {
            return Shown {
                items: items.collect(),
                checking: false,
            };
        }
        let items: Vec<_> = items.map(|item| (key(&item), item)).collect();
        let missing = self.ratings.missing(items.iter().map(|(key, _)| key));
        for asked in missing.chunks(ratings::AT_ONCE) {
            self.ask_ratings(asked.to_vec(), cx);
        }
        let checking = items.iter().any(|(key, _)| self.ratings.is_asking(key));
        let items = items.into_iter();
        let allowed = items.filter(|(key, _)| self.ratings.allows(key));
        Shown {
            items: allowed.map(|(_, item)| item).collect(),
            checking,
        }
    }

    fn ask_ratings(&self, asked: Vec<Key>, cx: &mut Context<Self>) {
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let answer = api.certifications(&asked).await.unwrap_or_else(|error| {
                eprintln!("could not check age ratings: {error:#}");
                Vec::new()
            });
            let failed = this.update(cx, |this, cx| {
                cx.notify();
                this.ratings.answered(&asked, answer)
            });
            let Ok(failed) = failed else { return };
            if failed.is_empty() {
                return;
            }
            cx.background_executor().timer(RATING_RETRY).await;
            // The pages that still show them ask again.
            let _ = this.update(cx, |this, cx| {
                this.ratings.retry(&failed);
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the profile may open a title, or why not.
    pub fn may_open(
        &mut self,
        item: &CatalogItem,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (key, name) = (key(item), item.name.clone());
        let verdict = move |ratings: &Ratings| {
            if ratings.allows(&key) {
                Ok(())
            } else if ratings.is_unknown(&key) {
                Err("The age rating could not be checked. Try again in a moment.".into())
            } else {
                Err(format!(
                    "{name} is above this profile's age limit, or its rating is not known."
                ))
            }
        };
        if !self.ratings.is_unknown(&self::key(item)) {
            return Task::ready(verdict(&self.ratings));
        }
        let (api, asked) = (self.api.clone(), vec![self::key(item)]);
        cx.spawn(async move |this, cx| {
            let answer = api.certifications(&asked).await.unwrap_or_default();
            let verdict = this.update(cx, |this, cx| {
                this.ratings.answered(&asked, answer);
                cx.notify();
                verdict(&this.ratings)
            });
            verdict.unwrap_or_else(|error| Err(error.to_string()))
        })
    }

    /// Whether the server keeps collections.
    pub fn has_collections(&self) -> bool {
        self.profile.collections.is_some()
    }

    pub fn items(&self) -> Option<&[LibraryItem]> {
        self.items.as_deref()
    }

    /// Whether the server has answered, with or without success.
    pub fn answered(&self) -> bool {
        self.applied > 0
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error.clone()
    }

    pub fn candidates(&self) -> &[WatchProgress] {
        &self.candidates
    }

    /// A title's progress, newest first.
    pub fn progress(&self, key: &Key) -> &[WatchProgress] {
        self.watched.get(key).map_or(&[], Vec::as_slice)
    }

    /// All progress, in the form the core's rules take.
    pub fn all_progress(&self) -> Vec<media::Progress> {
        let rows = self.watched.values().flatten();
        rows.map(|row| row.core.clone()).collect()
    }

    /// Asks the server again. Resolves when it has answered.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.refreshes += 1;
        self.ratings.try_again();
        let (refresh, changes) = (self.refreshes, self.changes);
        let (api, profile) = (self.api.clone(), self.profile.clone());
        cx.spawn(async move |this, cx| {
            let (items, candidates, progress) = futures::join!(
                api.library(&profile.id),
                api.unfinished(&profile.id),
                api.progress(&profile.id),
            );
            let _ = this.update(cx, |this, cx| {
                if refresh < this.applied {
                    return;
                }
                this.applied = refresh;
                this.error = None;
                match items {
                    Ok(items) if changes == this.changes => this.items = Some(items),
                    Ok(_) => {}
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                match (candidates, progress) {
                    (Ok(candidates), Ok(progress)) => {
                        this.candidates = candidates;
                        this.watched.clear();
                        for row in progress {
                            let key = (row.core.media_type.clone(), row.core.media_id.clone());
                            this.watched.entry(key).or_default().push(row);
                        }
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                cx.notify();
            });
        })
    }

    /// A title's details, once `want` has found them.
    pub fn meta(&self, key: &Key) -> Option<&Meta> {
        self.metas.get(key)?.meta.as_ref()
    }

    /// Whether the add-ons were asked about a title, with or without success.
    pub fn looked_up(&self, key: &Key) -> bool {
        self.metas.contains_key(key)
    }

    /// Looks up a title's details unless they are known.
    pub fn want(&mut self, item: &CatalogItem, cx: &mut Context<Self>) {
        let key = key(item);
        let known = self.metas.get(&key).is_some_and(|known| {
            known.at.elapsed() < if known.meta.is_some() { FRESH } else { RETRY }
        });
        if known || self.requested.contains_key(&key) {
            return;
        }
        self.requested.insert(key, Vec::new());
        self.wanted.push_back(item.clone());
        if self.lookups == AT_ONCE {
            return;
        }
        self.lookups += 1;
        cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, _| {
                    let next = this.wanted.pop_front();
                    this.lookups -= usize::from(next.is_none());
                    Some((next?, this.addons.clone()))
                });
                let Ok(Some((item, addons))) = next else {
                    return;
                };
                look_up(&this, &addons, item, cx).await;
            }
        })
        .detach();
    }

    /// Looks up the details of one title at once, unless they are known.
    /// Resolves when there is an answer.
    pub fn details(&mut self, item: &CatalogItem, cx: &mut Context<Self>) -> Task<()> {
        let key = key(item);
        let known = self.metas.get(&key);
        if known.is_some_and(|known| known.meta.is_some() && known.at.elapsed() < FRESH) {
            return Task::ready(());
        }
        let queued = self.wanted.iter().position(|other| self::key(other) == key);
        if let Some(place) = queued {
            self.wanted.remove(place);
        }
        let start = queued.is_some() || !self.requested.contains_key(&key);
        let (answered, answer) = oneshot::channel();
        self.requested.entry(key).or_default().push(answered);
        if start {
            let (addons, item) = (self.addons.clone(), item.clone());
            cx.spawn(async move |this, cx| look_up(&this, &addons, item, cx).await)
                .detach();
        }
        cx.background_executor().spawn(async move {
            let _ = answer.await;
        })
    }

    /// The badge on a poster. A series is complete only once its details are
    /// known, so they are looked up when it was watched at all.
    pub fn watch_state(&mut self, item: &CatalogItem, cx: &mut Context<Self>) -> PosterWatchState {
        let key = key(item);
        if !self.progress(&key).is_empty() && item.media_type == "series" {
            self.want(item, cx);
        }
        self.known_watch_state(&key)
    }

    fn known_watch_state(&self, key: &Key) -> PosterWatchState {
        let rows = self.progress(key).iter().map(|row| row.core.clone());
        let videos = self.meta(key).map(|meta| series_videos(&meta.videos));
        let ids = videos.into_iter().flatten().map(|video| video.core.id);
        poster_watch_state(
            &rows.collect::<Vec<_>>(),
            &key.0,
            &key.1,
            &ids.collect::<Vec<_>>(),
        )
    }

    /// Whether a change to the title is still being saved.
    pub fn is_busy(&self, key: &Key) -> bool {
        self.busy.contains(key)
    }

    pub fn is_saved(&self, key: &Key) -> bool {
        let mut items = self.items.iter().flatten();
        items.any(|saved| saved.key() == *key)
    }

    /// Adds a title to the library, or takes it out.
    pub fn toggle_saved(&mut self, item: &CatalogItem, cx: &mut Context<Self>) {
        let key = key(item);
        let Some(items) = &mut self.items else { return };
        if !self.busy.insert(key.clone()) {
            return;
        }
        let place = items.iter().position(|saved| saved.key() == key);
        match place {
            Some(place) => drop(items.remove(place)),
            None => items.insert(0, LibraryItem::new(item)),
        }
        self.changes += 1;
        cx.notify();
        let meta = self.meta(&key).cloned();
        let (api, profile, item) = (self.api.clone(), self.profile.clone(), item.clone());
        cx.spawn(async move |this, cx| {
            let result = match place {
                Some(_) => api.remove_from_library(&profile.id, &item).await,
                None => {
                    let meta = meta.as_ref();
                    api.add_to_library(&profile.id, &item, meta).await
                }
            };
            let notice = match (&result, place) {
                (Ok(()), Some(_)) => "Removed from library",
                (Ok(()), None) => "Added to library",
                (Err(error), _) => {
                    eprintln!("could not change the library: {error:#}");
                    "Library could not be saved"
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.changes += 1;
                this.finish(&key, notice, cx).detach();
            });
        })
        .detach();
    }

    /// Marks a movie, or every released episode of a series.
    pub fn toggle_watched(&mut self, item: &CatalogItem, cx: &mut Context<Self>) {
        let key = key(item);
        if item.media_type != "series" {
            let watched = self.known_watch_state(&key) != PosterWatchState::Complete;
            return self.mark(item, vec![movie_video(item)], watched, cx);
        }
        if let Some(meta) = self.meta(&key) {
            let videos = series_videos(&meta.videos);
            let watched = self.known_watch_state(&key) != PosterWatchState::Complete;
            return self.mark(item, videos, watched, cx);
        }
        let (addons, item) = (self.addons.clone(), item.clone());
        cx.spawn(async move |this, cx| {
            let meta = load_meta(&addons, &item).await;
            let _ = this.update(cx, |this, cx| {
                let videos = meta.as_ref().map(|meta| series_videos(&meta.videos));
                let at = Instant::now();
                this.metas.insert(key.clone(), Known { meta, at });
                let watched = this.known_watch_state(&key) != PosterWatchState::Complete;
                this.mark(&item, videos.unwrap_or_default(), watched, cx);
            });
        })
        .detach();
    }

    /// Marks a movie or episodes as watched or not.
    pub fn mark(
        &mut self,
        item: &CatalogItem,
        videos: Vec<Video>,
        watched: bool,
        cx: &mut Context<Self>,
    ) {
        if videos.is_empty() {
            self.notify_user("No released episodes are available", cx);
            return;
        }
        let key = key(item);
        if !self.busy.insert(key.clone()) {
            return;
        }
        cx.notify();
        let rows = self.progress(&key);
        let marks: Vec<_> = videos
            .into_iter()
            .filter_map(|video| {
                let mut rows = rows.iter();
                let row = rows.find(|row| row.core.video_id == video.core.id);
                mark(item, &video, row, watched)
            })
            .collect();
        let (api, profile) = (self.api.clone(), self.profile.clone());
        cx.spawn(async move |this, cx| {
            let saves = futures::stream::iter(marks).map(|(watching, checkpoint)| {
                let (api, profile) = (api.clone(), profile.clone());
                async move { api.save_progress(&profile.id, watching, checkpoint).await }
            });
            let results: Vec<_> = saves.buffer_unordered(AT_ONCE).collect().await;
            let failed = results.into_iter().find_map(Result::err);
            if let Some(error) = &failed {
                eprintln!("could not mark as watched: {error:#}");
            }
            let notice = match (failed, watched) {
                (Some(_), _) => "Watched state could not be saved",
                (None, true) => "Marked as watched",
                (None, false) => "Marked as unwatched",
            };
            let _ = this.update(cx, |this, cx| this.finish(&key, notice, cx).detach());
        })
        .detach();
    }

    /// Marks the video of a progress row as watched, or as unwatched if it was.
    pub fn toggle_row(&mut self, item: &CatalogItem, row: &WatchProgress, cx: &mut Context<Self>) {
        let mut video = movie_video(item);
        video.core.id = row.core.video_id.clone();
        video.core.season = row.core.season;
        video.core.episode = row.core.episode;
        self.mark(item, vec![video], !row.core.watched, cx);
    }

    /// Takes a title out of Continue Watching.
    pub fn dismiss(&mut self, row: &WatchProgress, cx: &mut Context<Self>) {
        let key = (row.core.media_type.clone(), row.core.media_id.clone());
        if !self.busy.insert(key.clone()) {
            return;
        }
        cx.notify();
        let (api, profile, watching) = (self.api.clone(), self.profile.clone(), row.watching());
        cx.spawn(async move |this, cx| {
            let notice = match api.dismiss(&profile.id, &watching).await {
                Ok(()) => "Removed from Continue Watching",
                Err(error) => {
                    eprintln!("could not remove from Continue Watching: {error:#}");
                    "Continue Watching could not be saved"
                }
            };
            let _ = this.update(cx, |this, cx| this.finish(&key, notice, cx).detach());
        })
        .detach();
    }

    /// Takes the saved source away from a video on which it did not start.
    pub fn forget_source(&self, row: &WatchProgress, cx: &mut Context<Self>) {
        let checkpoint = Checkpoint {
            position_ms: row.core.position_ms,
            duration_ms: row.core.duration_ms,
            watched: row.core.watched,
            session: uuid::Uuid::new_v4().to_string().into(),
            sequence: 1,
        };
        let (api, profile, watching) = (self.api.clone(), self.profile.clone(), row.watching());
        cx.spawn(async move |this, cx| {
            let forgotten = api.forget_source(&profile.id, watching, checkpoint).await;
            if let Err(error) = forgotten {
                eprintln!("could not forget the saved source: {error:#}");
            }
            let _ = this.update(cx, |this, cx| this.refresh(cx).detach());
        })
        .detach();
    }

    /// Shows the server's state after a change. The title stays busy until then.
    fn finish(&mut self, key: &Key, notice: &'static str, cx: &mut Context<Self>) -> Task<()> {
        self.notify_user(notice, cx);
        let (refreshed, key) = (self.refresh(cx), key.clone());
        cx.spawn(async move |this, cx| {
            refreshed.await;
            let _ = this.update(cx, |this, cx| {
                this.busy.remove(&key);
                cx.notify();
            });
        })
    }

    fn notify_user(&self, notice: &'static str, cx: &mut Context<Self>) {
        self.queue
            .update(cx, |queue, cx| queue.show_notice(notice, cx));
    }
}

/// The released episodes that make up a series. Specials count only when there
/// is nothing else.
pub fn series_videos(videos: &[Video]) -> Vec<Video> {
    let released = released_videos(videos, None);
    let regular: Vec<_> = released
        .iter()
        .filter(|video| video.core.season != Some(0))
        .cloned()
        .collect();
    if regular.is_empty() {
        released
    } else {
        regular
    }
}

pub fn released_videos(videos: &[Video], season: Option<i32>) -> Vec<Video> {
    let core: Vec<_> = videos.iter().map(|video| video.core.clone()).collect();
    let released = eligible_watch_videos(&core, season, now_ms()).into_iter();
    released.map(|index| videos[index].clone()).collect()
}

async fn look_up(
    library: &WeakEntity<Library>,
    addons: &[Addon],
    item: CatalogItem,
    cx: &mut AsyncApp,
) {
    let meta = load_meta(addons, &item).await;
    let _ = library.update(cx, |library, cx| {
        let key = key(&item);
        // An add-on that fails now may have answered before.
        let old = library.metas.remove(&key).and_then(|known| known.meta);
        let (meta, at) = (meta.or(old), Instant::now());
        library.requested.remove(&key);
        library.metas.insert(key, Known { meta, at });
        cx.notify();
    });
}

/// A movie is its own only video.
pub fn movie_video(item: &CatalogItem) -> Video {
    Video {
        core: media::Video {
            id: item.id.clone(),
            season: None,
            episode: None,
            released: None,
            available: None,
        },
        title: item.name.clone(),
        thumbnail: None,
        overview: None,
        runtime: None,
    }
}

/// What to save to mark a video, or nothing when it already is unwatched.
fn mark(
    item: &CatalogItem,
    video: &Video,
    row: Option<&WatchProgress>,
    watched: bool,
) -> Option<(Watching, Checkpoint)> {
    let (watching, position_ms, duration_ms) = match row {
        Some(row) => {
            let (position, duration) = (row.core.position_ms, row.core.duration_ms);
            let end = if duration > 0 { duration } else { position };
            let position = if watched { end } else { position };
            (row.watching(), position, duration)
        }
        None if !watched => return None,
        None => {
            let watching = Watching {
                canonical_title_id: None,
                media_type: item.media_type.clone(),
                media_id: item.id.clone(),
                video_id: video.core.id.clone(),
                name: item.name.clone(),
                poster: item.poster.clone(),
                video_title: Some(video.title.clone()),
                season: video.core.season,
                episode: video.core.episode,
                source: None,
            };
            (watching, 0, 0)
        }
    };
    let checkpoint = Checkpoint {
        position_ms,
        duration_ms,
        watched,
        session: uuid::Uuid::new_v4().to_string().into(),
        sequence: 1,
    };
    Some((watching, checkpoint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item() -> CatalogItem {
        serde_json::from_value(json!({ "id": "show", "type": "series", "name": "Show" })).unwrap()
    }

    fn video(id: &str, season: i32, released: &str) -> Video {
        let mut video = movie_video(&item());
        video.core.id = id.into();
        video.core.season = Some(season);
        video.core.episode = Some(1);
        video.core.released = Some(released.into());
        video
    }

    fn row(position: i64, duration: i64, watched: bool) -> WatchProgress {
        serde_json::from_value(json!({
            "videoId": "a", "mediaType": "series", "mediaId": "show", "name": "Show",
            "canonicalTitleId": "title-1", "season": 1, "episode": 1,
            "positionMs": position, "durationMs": duration, "watched": watched,
            "updatedAt": "2026-01-01T00:00:00Z",
        }))
        .unwrap()
    }

    #[test]
    fn a_series_is_its_released_episodes_without_specials() {
        let ids = |videos: &[Video]| {
            let videos = series_videos(videos).into_iter();
            videos.map(|video| video.core.id).collect::<Vec<_>>()
        };
        let special = video("special", 0, "2020-01-01");
        let (old, new) = (video("old", 1, "2020-01-01"), video("new", 1, "2999-01-01"));
        assert_eq!(ids(&[special.clone(), old, new]), ["old"]);
        assert_eq!(ids(&[special]), ["special"]);
    }

    #[test]
    fn marking_keeps_the_position_and_the_identity() {
        let video = video("a", 1, "2020-01-01");
        let saved = |row: Option<&WatchProgress>, watched| {
            mark(&item(), &video, row, watched).map(|(watching, checkpoint)| {
                let position = (checkpoint.position_ms, checkpoint.duration_ms);
                (watching.canonical_title_id, position, checkpoint.watched)
            })
        };
        let id = Some("title-1".to_owned());
        let started = row(30, 100, false);
        assert_eq!(
            saved(Some(&started), true),
            Some((id.clone(), (100, 100), true))
        );
        let finished = row(95, 100, true);
        assert_eq!(saved(Some(&finished), false), Some((id, (95, 100), false)));
        assert_eq!(saved(None, true), Some((None, (0, 0), true)));
        assert_eq!(saved(None, false), None);
    }
}
