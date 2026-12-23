//! The profile's queue, kept on the server.
//!
//! The rules are ported from `apps/web/src/lib/queue.ts` and `use-queue.ts`.

use crate::{
    api::{Api, Profile},
    menu,
    meta::Video,
};
use conduit_core::CatalogItem;
use gpui::{App, Context, Entity, SharedString, Task};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

const NOTICE: Duration = Duration::from_millis(2200);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub media_type: String,
    pub media_id: String,
    pub video_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode: Option<i32>,
}

impl QueueItem {
    /// Series are queued one episode at a time, so a bare series gives `None`.
    pub fn new(item: &CatalogItem, video: Option<&Video>) -> Option<Self> {
        match (item.media_type.as_str(), video) {
            ("movie", _) | ("series", Some(_)) => {}
            _ => return None,
        }
        Some(Self {
            media_type: item.media_type.clone(),
            media_id: item.id.clone(),
            video_id: video.map_or(&item.id, |video| &video.core.id).clone(),
            name: item.name.clone(),
            poster: item.poster.clone(),
            artwork: video
                .and_then(|video| video.thumbnail.clone())
                .or_else(|| item.background.clone()),
            video_title: video.map(|video| video.title.clone()),
            season: video.and_then(|video| video.core.season),
            episode: video.and_then(|video| video.core.episode),
        })
    }

    pub fn is(&self, other: &Self) -> bool {
        self.media_type == other.media_type && self.plays(&other.media_id, &other.video_id)
    }

    fn plays(&self, media_id: &str, video_id: &str) -> bool {
        self.media_id == media_id && self.video_id == video_id
    }

    fn episode_label(&self) -> Option<String> {
        let season = self.season?;
        Some(format!("S{season} E{}", self.episode.unwrap_or(0)))
    }

    /// The second line of a queue row.
    pub fn detail(&self) -> String {
        if self.media_type == "movie" {
            return "Movie".into();
        }
        let parts = [self.episode_label(), self.video_title.clone()];
        let detail: Vec<_> = parts.into_iter().flatten().collect();
        if detail.is_empty() {
            "Episode".into()
        } else {
            detail.join(" · ")
        }
    }
}

/// What the player moves on to: the queue first, then the next episode.
#[derive(Debug, Clone, PartialEq)]
pub struct UpNext {
    /// Tells two of these apart.
    pub video_id: String,
    /// From the queue, and not the next episode.
    pub queued: bool,
    pub heading: String,
    pub title: String,
    pub detail: Option<String>,
    pub artwork: Option<String>,
}

impl UpNext {
    /// Names the button that plays it.
    pub fn label(&self) -> String {
        match &self.detail {
            _ if self.queued => format!("Up next: {}", self.title),
            Some(detail) => format!("Next episode: {detail}"),
            None => "Next episode".into(),
        }
    }

    pub fn queued(item: &QueueItem) -> Self {
        let movie = item.media_type == "movie";
        let title = item.video_title.as_ref().filter(|_| !movie);
        let detail = [Some(item.name.clone()), item.episode_label()];
        Self {
            video_id: item.video_id.clone(),
            queued: true,
            heading: "Up next".into(),
            title: title.unwrap_or(&item.name).clone(),
            detail: (!movie).then(|| detail.into_iter().flatten().collect::<Vec<_>>().join(" · ")),
            artwork: item.artwork.clone().or_else(|| item.poster.clone()),
        }
    }

    pub fn episode(series: &str, video: &Video) -> Self {
        Self {
            video_id: video.core.id.clone(),
            queued: false,
            heading: format!("Next on {series}"),
            title: video.title.clone(),
            detail: Some(video.label()),
            artwork: video.thumbnail.clone(),
        }
    }
}

/// The first queued item that is not already playing.
pub fn next<'a>(items: &'a [QueueItem], media_id: &str, video_id: &str) -> Option<&'a QueueItem> {
    items.iter().find(|item| !item.plays(media_id, video_id))
}

pub fn moved(items: &[QueueItem], from: usize, to: usize) -> Vec<QueueItem> {
    let mut items = items.to_vec();
    if from < items.len() && to < items.len() {
        let item = items.remove(from);
        items.insert(to, item);
    }
    items
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Add,
    Next,
    Remove,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Add => "Add to queue",
            Self::Next => "Play next",
            Self::Remove => "Remove from queue",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Add => "list-plus",
            Self::Next => "list-start",
            Self::Remove => "list-x",
        }
    }

    /// What a menu offers for `item`. Unreleased episodes cannot be queued.
    pub fn offered(items: &[QueueItem], item: &QueueItem, can_queue: bool) -> Vec<Self> {
        match items.iter().position(|queued| queued.is(item)) {
            Some(0) => vec![Self::Remove],
            Some(_) if can_queue => vec![Self::Next, Self::Remove],
            Some(_) => vec![Self::Remove],
            None if !can_queue => vec![],
            None if items.is_empty() => vec![Self::Add],
            None => vec![Self::Next, Self::Add],
        }
    }

    /// The new queue and the notice to show.
    fn apply(self, items: &[QueueItem], item: QueueItem) -> (Vec<QueueItem>, String) {
        let mut queue = items.to_vec();
        match self {
            Self::Remove => {
                queue.retain(|queued| !queued.is(&item));
                (queue, "Removed from queue".into())
            }
            Self::Next => {
                queue.retain(|queued| !queued.is(&item));
                queue.insert(0, item);
                (queue, "Playing next".into())
            }
            Self::Add => {
                let place = queue.iter().position(|queued| queued.is(&item));
                let place = place.unwrap_or_else(|| {
                    queue.push(item);
                    queue.len() - 1
                });
                let notice = match place {
                    0 => "Up next".into(),
                    _ => format!("Added to queue · #{}", place + 1),
                };
                (queue, notice)
            }
        }
    }
}

pub struct Queue {
    api: Api,
    profile: Arc<Profile>,
    items: Vec<QueueItem>,
    /// What the server last confirmed. A failed save goes back to it.
    saved: Vec<QueueItem>,
    /// Counts changes, so a late answer cannot undo a newer one.
    change: u64,
    saving: bool,
    notice: Option<SharedString>,
    hide_notice: Option<Task<()>>,
}

impl Queue {
    pub fn new(api: Api, profile: Arc<Profile>, cx: &mut Context<Self>) -> Self {
        let mut queue = Self {
            api,
            profile,
            items: Vec::new(),
            saved: Vec::new(),
            change: 0,
            saving: false,
            notice: None,
            hide_notice: None,
        };
        queue.reload(cx);
        queue
    }

    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    pub fn notice(&self) -> Option<SharedString> {
        self.notice.clone()
    }

    /// Picks up changes from other devices.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let (api, profile, change) = (self.api.clone(), self.profile.clone(), self.change);
        cx.spawn(async move |this, cx| {
            let result = api.queue(&profile.id).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(items) if change == this.change && items != this.items => {
                    this.saved = items.clone();
                    this.items = items;
                    cx.notify();
                }
                Ok(_) => {}
                Err(error) => eprintln!("could not load the queue: {error:#}"),
            });
        })
        .detach();
    }

    /// Shows the new queue at once and saves it.
    pub fn set(&mut self, items: Vec<QueueItem>, cx: &mut Context<Self>) {
        if items == self.items {
            return;
        }
        self.items = items;
        self.change += 1;
        cx.notify();
        // Saves run one after another, so the last one the server gets is the
        // newest.
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        // Holds the queue, so switching profiles cannot drop the last change.
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            loop {
                let (api, profile, items, change) = this.read_with(cx, |this, _| {
                    (
                        this.api.clone(),
                        this.profile.clone(),
                        this.items.clone(),
                        this.change,
                    )
                });
                let result = api.save_queue(&profile.id, &items).await;
                let done = this.update(cx, |this, cx| {
                    let failed = result
                        .inspect_err(|error| eprintln!("could not save the queue: {error:#}"))
                        .is_err();
                    if !failed {
                        this.saved = items;
                    }
                    if change != this.change {
                        return false;
                    }
                    this.saving = false;
                    if failed {
                        this.items = this.saved.clone();
                        this.show_notice("Queue could not be saved", cx);
                    }
                    true
                });
                if done {
                    return;
                }
            }
        })
        .detach();
    }

    pub fn apply(&mut self, action: Action, item: QueueItem, cx: &mut Context<Self>) {
        let (items, notice) = action.apply(&self.items, item);
        self.set(items, cx);
        self.show_notice(notice, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set(Vec::new(), cx);
        self.show_notice("Queue cleared", cx);
    }

    /// A queued item leaves the queue once it plays, however it was opened.
    pub fn started(&mut self, media_id: &str, video_id: &str, cx: &mut Context<Self>) {
        let mut items = self.items.clone();
        items.retain(|item| !item.plays(media_id, video_id));
        self.set(items, cx);
    }

    pub fn show_notice(&mut self, notice: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice = Some(notice.into());
        self.hide_notice = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

/// The queue's entries for an action menu.
pub fn menu_items(
    queue: &Entity<Queue>,
    item: Option<QueueItem>,
    can_queue: bool,
    cx: &App,
) -> Vec<menu::Item> {
    let Some(item) = item else { return Vec::new() };
    Action::offered(queue.read(cx).items(), &item, can_queue)
        .into_iter()
        .map(|action| {
            let (queue, item) = (queue.clone(), item.clone());
            menu::Item::new(action.label(), action.icon(), move |_, cx| {
                queue.update(cx, |queue, cx| queue.apply(action, item.clone(), cx));
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::normalize_meta;
    use serde_json::json;

    fn item(media_type: &str, media: &str, video: &str, name: &str) -> QueueItem {
        serde_json::from_value(json!({
            "mediaType": media_type, "mediaId": media, "videoId": video, "name": name
        }))
        .unwrap()
    }

    fn three() -> [QueueItem; 3] {
        [
            item("series", "show", "s1e1", "Show"),
            item("movie", "movie", "movie", "Movie"),
            item("series", "other", "s2e1", "Other"),
        ]
    }

    fn catalog(media_type: &str, id: &str, name: &str) -> CatalogItem {
        serde_json::from_value(json!({
            "id": id, "type": media_type, "name": name, "background": "background.jpg"
        }))
        .unwrap()
    }

    #[test]
    fn items_move_without_getting_lost() {
        let [first, second, third] = three();
        let queue = [first.clone(), second.clone(), third.clone()];
        assert_eq!(moved(&queue, 0, 2), [second, third, first]);
        assert_eq!(moved(&queue, 0, 3), queue);
    }

    #[test]
    fn a_bare_series_cannot_be_queued() {
        assert_eq!(
            QueueItem::new(&catalog("series", "show", "Show"), None),
            None
        );
        assert_eq!(QueueItem::new(&catalog("tv", "a", "A"), None), None);
        let movie = QueueItem::new(&catalog("movie", "movie", "Movie"), None).unwrap();
        assert!(movie.is(&three()[1]));
    }

    #[test]
    fn episodes_prefer_their_own_picture() {
        let show = catalog("series", "show", "Show");
        let meta = normalize_meta(
            &json!({ "videos": [
                { "id": "a", "thumbnail": "https://a.example/episode.jpg" }, { "id": "b" }
            ] }),
            &show,
        );
        let artwork = |index: usize| {
            QueueItem::new(&show, Some(&meta.videos[index]))
                .unwrap()
                .artwork
        };
        assert_eq!(artwork(0).as_deref(), Some("https://a.example/episode.jpg"));
        assert_eq!(artwork(1).as_deref(), Some("background.jpg"));
    }

    #[test]
    fn the_playing_item_is_never_up_next() {
        let [first, second, _] = three();
        let queue = [first.clone(), second.clone()];
        assert_eq!(next(&queue, "show", "s1e1"), Some(&second));
        assert_eq!(next(&[first], "show", "s1e1"), None);
    }

    #[test]
    fn actions_match_the_place_in_the_queue() {
        use Action::*;
        let [first, second, _] = three();
        let offered = |queue: &[&QueueItem], can_queue| {
            let queue: Vec<_> = queue.iter().map(|item| (*item).clone()).collect();
            Action::offered(&queue, &first, can_queue)
        };
        assert_eq!(offered(&[], true), [Add]);
        assert_eq!(offered(&[&second], true), [Next, Add]);
        assert_eq!(offered(&[&first, &second], true), [Remove]);
        assert_eq!(offered(&[&second, &first], true), [Next, Remove]);
        assert_eq!(offered(&[&second], false), []);
        assert_eq!(offered(&[&second, &first], false), [Remove]);
    }

    #[test]
    fn adding_reports_the_place() {
        let [first, second, _] = three();
        let queue = [second.clone()];
        assert_eq!(Action::Add.apply(&[], first.clone()).1, "Up next");
        assert_eq!(
            Action::Add.apply(&queue, first.clone()),
            (
                vec![second.clone(), first.clone()],
                "Added to queue · #2".into()
            )
        );
        let queue = [second.clone(), first.clone()];
        assert_eq!(Action::Add.apply(&queue, first.clone()).0, queue);
        assert_eq!(Action::Next.apply(&queue, first.clone()).0, [first, second]);
    }

    #[test]
    fn up_next_names_episodes_and_movies() {
        let [mut first, second, _] = three();
        first.video_title = Some("Pilot".into());
        (first.season, first.episode) = (Some(1), Some(1));
        let episode = UpNext::queued(&first);
        assert_eq!(episode.title, "Pilot");
        assert_eq!(episode.detail.as_deref(), Some("Show · S1 E1"));
        let movie = UpNext::queued(&second);
        assert_eq!(movie.label(), "Up next: Movie");
        assert_eq!((movie.title.as_str(), movie.detail), ("Movie", None));
    }
}
