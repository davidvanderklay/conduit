//! A title's page: artwork and summary on the left, episodes or sources on the
//! right.

use crate::{
    api::{Addon, WatchProgress, Watching},
    cinemeta,
    discover::BrowseTarget,
    episodes::{EpisodeList, Picked, rail},
    external_player,
    focus::{self, Press as _},
    home::progress_line,
    images,
    library::{self, Library},
    meta::{Meta, Video, display_date, is_released, next_episode, now_ms, today},
    opening::{self, Artwork},
    page,
    player::format_time,
    posters::{OpenTitle, Start, library_button},
    preferences::{self, ResumeBehavior},
    queue::{self, Action, Queue, QueueItem, UpNext},
    sources::{self, EpisodeSource},
    theme::{self, alpha, icon},
    torrent,
    video::Source,
    zoom::{px, units},
};
use conduit_core::{
    CatalogItem, PlaybackSource, Stream, StreamCandidate,
    media::{continue_watching, episode_progress},
    playback::{
        is_playable_stream_url, playback_source, rank_streams_with_p2p,
        select_saved_stream_with_p2p, select_single_stream_with_p2p,
    },
};
use futures::{StreamExt as _, stream::FuturesUnordered};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyBinding, Render, ScrollHandle, Stateful, Window, actions, div,
    linear_color_stop, linear_gradient, prelude::*, relative,
};
use std::{collections::HashSet, sync::Arc, time::Duration};

/// The height of a name that leads to another page.
const CHIP: f32 = 28.;

/// How long the page waits for details and a logo. Until then it does not show
/// the name, which they would soon replace.
const PATIENCE: Duration = Duration::from_millis(250);

actions!(details, [Back]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Back, Some("Details"))]);
}

pub enum DetailsEvent {
    Play(Box<Playback>),
    /// A link to another page.
    Browse(BrowseTarget),
    ManageAddons,
    /// Automatic playback found nothing, so a source has to be picked by hand.
    PickSource,
    Closed,
}

#[derive(Clone)]
pub struct Playback {
    pub source: Source,
    pub watching: Watching,
    /// Nobody picked this source, so it may not take long to start.
    pub automatic: bool,
    /// `source_failed` knows what to try when this source does not start.
    pub fallback: bool,
    /// The video was already playing, and goes on from where it is.
    pub switched: bool,
    /// Shown over the video.
    pub notice: Option<&'static str>,
    /// Whether to go on from `source.start` is still to be asked.
    pub asks: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum StartedBy {
    Click,
    /// The next video, one from the queue, or one picked in the player.
    Autoplay,
    /// The saved source, or the one that takes its place.
    Resume,
    /// Another source was picked in the player.
    Switch,
    /// That one did not start.
    SwitchBack,
}

/// How far resuming on the saved source has come.
#[derive(Default)]
enum Resume {
    #[default]
    Off,
    /// Add-ons are asked. `failed` is a source that did not start meanwhile.
    /// After a click on the main button, any source will do.
    Finding {
        failed: Option<Stream>,
        clicked: bool,
    },
    /// The player has this one.
    Trying { stream: Stream, saved: bool },
    /// The player has a source picked there. `former` played before it.
    Switching { former: StreamCandidate },
}

impl Resume {
    /// Another source was picked. `playing` is the current one if it works, or
    /// else there may still be one from an earlier switch to go back to.
    fn switching(self, playing: Option<StreamCandidate>, picked: &StreamCandidate) -> Self {
        let former = playing.or(match self {
            Self::Switching { former } => Some(former),
            _ => None,
        });
        match former.filter(|former| former != picked) {
            Some(former) => Self::Switching { former },
            None => Self::Off,
        }
    }
}

pub struct Details {
    focus: FocusHandle,
    addons: Arc<[Addon]>,
    library: Entity<Library>,
    open: OpenTitle,
    meta: Option<Meta>,
    /// Cinemeta's live host was asked for what the details lack.
    asked_live: bool,
    /// Progress or details may still change.
    loading: bool,
    /// `PATIENCE` is over.
    waited: bool,
    /// The name was shown before it was known whether there is a logo.
    late: bool,
    /// The picture behind the page. It stays until the next one covers it.
    backdrop: Option<String>,
    /// The episode the list was opened at.
    next: Option<usize>,
    /// This title's progress rows.
    progress: Vec<WatchProgress>,
    queue: Entity<Queue>,
    episodes: Entity<EpisodeList>,
    /// The episode whose sources are listed, as an index into `meta.videos`.
    episode: Option<usize>,
    /// `None` while add-ons are asked.
    streams: Option<Vec<StreamCandidate>>,
    /// Why nothing started by itself.
    message: Option<&'static str>,
    summary_scroll: ScrollHandle,
    sources_scroll: ScrollHandle,
    resume: Resume,
    /// The last video whose saved source was looked for. Picked again, it lists
    /// its sources, or there would be no way to change it.
    auto_selected: Option<String>,
    /// The source being played. The next video prefers one like it.
    playing: Option<StreamCandidate>,
    /// Counts automatic starts, so a canceled one does not start late.
    transition: u64,
    /// An automatic start is looking for sources.
    starting: bool,
}

impl EventEmitter<DetailsEvent> for Details {}

impl Details {
    pub fn new(
        library: Entity<Library>,
        open: OpenTitle,
        queue: Entity<Queue>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // The search among the episodes may close or be left. A player on top
        // has its own place for the keyboard.
        cx.on_focus_lost(window, |this, window, cx| {
            if this.playing.is_none() {
                window.focus(&this.focus, cx);
            }
        })
        .detach();
        let episodes =
            cx.new(|cx| EpisodeList::new(open.item.clone(), queue.clone(), library.clone(), cx));
        cx.subscribe(&episodes, |this, _, Picked(index), cx| {
            // The player over this page lists the sources itself.
            if this.playing.is_none() {
                this.choose_episode(Some(*index), cx)
            }
        })
        .detach();
        cx.observe(&queue, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |this, _, cx| {
            this.update_progress(cx);
            if this.meta.is_none() {
                this.show_meta(cx);
            }
        })
        .detach();
        let addons = library.read(cx).addons();
        let mut details = Self {
            focus,
            addons,
            library,
            open,
            meta: None,
            asked_live: false,
            loading: true,
            waited: false,
            late: false,
            backdrop: None,
            next: None,
            progress: Vec::new(),
            queue,
            episodes,
            episode: None,
            streams: None,
            message: None,
            summary_scroll: ScrollHandle::new(),
            sources_scroll: ScrollHandle::new(),
            resume: Resume::Off,
            auto_selected: None,
            playing: None,
            transition: 0,
            starting: false,
        };
        if !details.is_series() || details.open.video_id.is_some() {
            details.auto_select();
        }
        details.load(cx);
        if let Some(url) = details.open.item.background.clone() {
            // The details most likely name the same one.
            full_size(url, window).preload(window, cx);
        }
        details
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        // Another device may have watched on.
        let (refreshed, found) = self.library.update(cx, |library, cx| {
            let found = library.details(&self.open.item, cx);
            (library.refresh(cx), found)
        });
        self.update_progress(cx);
        self.show_meta(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                this.waited = true;
                this.late = !this.is_known();
                cx.notify();
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            futures::join!(refreshed, found);
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.update_progress(cx);
                this.show_meta(cx);
                if this.open.start == Start::Automatic
                    && (!this.is_series() || this.episode.is_some())
                {
                    this.play_automatically(this.episode, cx);
                } else if !this.is_series() || this.open.video_id.is_some() {
                    this.load_streams(cx);
                } else if this.episode.is_none() {
                    this.resume = Resume::Off;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the details the library has, if any.
    fn show_meta(&mut self, cx: &mut Context<Self>) {
        let key = library::key(&self.open.item);
        let Some(mut meta) = self.library.read(cx).meta(&key).cloned() else {
            return;
        };
        if meta.has_gaps() {
            match cinemeta::answered(&key) {
                Some(live) => meta.fill_gaps(live),
                None => self.ask_live(key, cx),
            }
        }
        // An episode may be picked already.
        let chosen = self.video().map(|video| video.core.id.clone());
        let chosen = chosen.or_else(|| self.open.video_id.clone());
        let mut videos = meta.videos.iter();
        self.episode = chosen.and_then(|id| videos.position(|video| video.core.id == id));
        let old = self.meta.replace(meta);
        let (next, videos) = (self.next_to_watch(), self.videos());
        // The list goes back to its start, so not without a reason.
        if self.next != next || old.is_none_or(|old| !Arc::ptr_eq(&old.videos, &videos)) {
            self.next = next;
            let item = self.item();
            self.episodes
                .update(cx, |list, cx| list.set_series(item, videos, next, cx));
        }
        cx.notify();
    }

    /// Fills in the details once Cinemeta's live host answers. Nothing waits for
    /// it, and the rest of the page stays as it is.
    fn ask_live(&mut self, key: library::Key, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.asked_live, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let Some(live) = cinemeta::ask(key).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(meta) = &mut this.meta {
                    meta.fill_gaps(live);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether there is nothing to wait for but progress.
    fn is_known(&self) -> bool {
        self.meta.is_some() || !self.loading
    }

    /// Looks for the saved source of the current video, if the settings say so.
    fn auto_select(&mut self) {
        let video_id = Some(self.video_id().to_owned());
        let wanted = !matches!(self.open.start, Start::Details | Start::Automatic)
            && preferences::get().auto_select_saved_streams
            && self.auto_selected != video_id;
        self.auto_selected = video_id;
        self.resume = if wanted {
            Resume::Finding {
                failed: None,
                clicked: false,
            }
        } else {
            Resume::Off
        };
    }

    fn update_progress(&mut self, cx: &mut Context<Self>) {
        let key = library::key(&self.open.item);
        self.progress = self.library.read(cx).progress(&key).to_vec();
        let progress = self.progress.clone();
        self.episodes
            .update(cx, |list, cx| list.set_progress(progress, cx));
        cx.notify();
    }

    fn videos(&self) -> Arc<[Video]> {
        let videos = self.meta.as_ref().map(|meta| meta.videos.clone());
        videos.unwrap_or_default()
    }

    /// This title with the pictures and name its details have.
    pub fn item(&self) -> CatalogItem {
        let mut item = self.open.item.clone();
        if let Some(meta) = &self.meta {
            item.name = meta.name.clone();
            item.poster = meta.poster.clone();
            item.background = meta.background.clone();
        }
        item
    }

    /// What the player shows until the video starts.
    pub fn artwork(&self) -> Artwork {
        if !self.is_known() {
            return Artwork {
                pending: true,
                ..Default::default()
            };
        }
        let item = self.item();
        Artwork {
            pending: false,
            background: item.background,
            logo: self.meta.as_ref().and_then(|meta| meta.logo.clone()),
            poster: item.poster,
        }
    }

    /// The episode list, for the player's drawer.
    pub fn episode_list(&self) -> Option<Entity<EpisodeList>> {
        self.episode.map(|_| self.episodes.clone())
    }

    /// What follows the video being played.
    pub fn up_next(&self, queue: &[QueueItem]) -> Option<UpNext> {
        if let Some(item) = self.queued_next(queue) {
            return Some(UpNext::queued(item));
        }
        let meta = self.meta.as_ref()?;
        let next = next_episode(&meta.videos, self.episode?)?;
        Some(UpNext::episode(&meta.name, &meta.videos[next]))
    }

    pub fn queued_next<'a>(&self, queue: &'a [QueueItem]) -> Option<&'a QueueItem> {
        queue::next(queue, &self.open.item.id, self.video_id())
    }

    pub fn play_next_episode(&mut self, cx: &mut Context<Self>) {
        if let Some(meta) = &self.meta
            && let Some(current) = self.episode
            && let Some(next) = next_episode(&meta.videos, current)
        {
            self.play_automatically(Some(next), cx);
        }
    }

    /// Plays a queued episode when it belongs to this series.
    pub fn play_queued(&mut self, item: &QueueItem, cx: &mut Context<Self>) -> bool {
        let Some(meta) = self.meta.as_ref().filter(|_| {
            item.media_type == self.open.item.media_type && item.media_id == self.open.item.id
        }) else {
            return false;
        };
        let mut videos = meta.videos.iter();
        let Some(index) = videos.position(|video| video.core.id == item.video_id) else {
            return false;
        };
        self.play_automatically(Some(index), cx);
        true
    }

    /// Starts a video on the source that fits best: the one saved for it, or
    /// else one like the source being played.
    fn play_automatically(&mut self, episode: Option<usize>, cx: &mut Context<Self>) {
        self.transition += 1;
        self.starting = true;
        self.message = None;
        self.resume = Resume::Off;
        let transition = self.transition;
        let video_id = match episode.and_then(|index| self.videos().get(index).cloned()) {
            Some(video) => video.core.id,
            None => self.open.item.id.clone(),
        };
        let streams = find_streams(
            self.addons.clone(),
            self.open.item.media_type.clone(),
            video_id,
            |_| {},
        );
        cx.spawn(async move |this, cx| {
            let streams = streams.await;
            let _ = this.update(cx, |this, cx| {
                if this.transition != transition {
                    return;
                }
                this.starting = false;
                this.episode = episode;
                this.sources_scroll = ScrollHandle::new();
                let playing = this.playing.as_ref();
                let playing = playing.map(|it| playback_source(it.addon_id.clone(), &it.stream));
                let ranked = rank_streams_with_p2p(
                    &streams,
                    playing.as_ref(),
                    this.saved_source(),
                    torrent::available(),
                );
                let best = ranked.first().map(|index| streams[*index].clone());
                this.streams = Some(streams);
                match best {
                    Some(source) => this.play(&source, StartedBy::Autoplay, cx),
                    None => this.ask_for_source(
                        "No automatic source was available. Choose a source below.",
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_for_source(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.message = Some(message);
        cx.emit(DetailsEvent::PickSource);
        cx.notify();
    }

    /// Goes on with another source for the same video. `works` tells whether
    /// the current one plays, and is worth going back to.
    pub fn switch_source(&mut self, source: &StreamCandidate, works: bool, cx: &mut Context<Self>) {
        let playing = self.playing.clone().filter(|_| works);
        self.resume = std::mem::take(&mut self.resume).switching(playing, source);
        self.play(source, StartedBy::Switch, cx);
    }

    /// Plays another episode on a source picked in the player.
    pub fn play_episode(&mut self, picked: &EpisodeSource, cx: &mut Context<Self>) {
        self.transition += 1;
        self.starting = false;
        self.resume = Resume::Off;
        self.episode = Some(picked.episode);
        self.streams = Some(picked.streams.clone());
        self.sources_scroll = ScrollHandle::new();
        self.play(&picked.source, StartedBy::Autoplay, cx);
        cx.notify();
    }

    /// The source of a `Playback` with a fallback did not start.
    pub fn source_failed(&mut self, cx: &mut Context<Self>) {
        let (stream, saved) = match std::mem::take(&mut self.resume) {
            Resume::Trying { stream, saved } => (stream, saved),
            Resume::Switching { former } => {
                return self.play(&former, StartedBy::SwitchBack, cx);
            }
            Resume::Off | Resume::Finding { .. } => return,
        };
        if !saved {
            return self.ask_for_source(NOT_STARTED, cx);
        }
        if let Some(row) = self.progress_for(self.video_id())
            && row.playback_source.is_some()
        {
            self.library
                .update(cx, |library, cx| library.forget_source(row, cx));
        }
        self.resume = Resume::Finding {
            failed: Some(stream),
            clicked: false,
        };
        if self.streams.is_some() {
            self.resume_playback(cx);
        }
    }

    /// Goes on once every add-on has answered.
    fn resume_playback(&mut self, cx: &mut Context<Self>) {
        let Resume::Finding { failed, clicked } = &mut self.resume else {
            return;
        };
        let (failed, clicked) = (failed.take(), *clicked);
        self.resume = Resume::Off;
        let streams = self.streams.as_deref().unwrap_or_default();
        let (saved, p2p) = (self.saved_source(), torrent::available());
        let picked = if clicked {
            suggest(streams, saved, p2p)
        } else {
            pick(streams, saved, failed.as_ref(), p2p)
        };
        if let Some((index, saved)) = picked {
            let source = streams[index].clone();
            return self.try_source(&source, saved, cx);
        }
        let message = if failed.is_some() {
            NOT_STARTED
        } else if clicked {
            "No playable sources found."
        } else if streams.is_empty() {
            "No sources were returned. Choose another source below."
        } else {
            "Saved source unavailable. Choose another source below."
        };
        self.ask_for_source(message, cx);
    }

    /// Some add-ons have answered. The saved source does not wait for the rest
    /// if its own add-on is among them.
    fn sources_arrived(
        &mut self,
        video_id: &str,
        streams: &[StreamCandidate],
        cx: &mut Context<Self>,
    ) {
        if self.video_id() != video_id
            || !matches!(self.resume, Resume::Finding { failed: None, .. })
        {
            return;
        }
        let Some(source) = self.saved_source() else {
            return;
        };
        let found = select_saved_stream_with_p2p(streams, Some(source), torrent::available())
            .map(|index| &streams[index])
            .filter(|found| found.addon_id == source.addon_id);
        if let Some(found) = found {
            self.try_source(found, true, cx);
        }
    }

    fn try_source(&mut self, source: &StreamCandidate, saved: bool, cx: &mut Context<Self>) {
        self.resume = Resume::Trying {
            stream: source.stream.clone(),
            saved,
        };
        self.play(source, StartedBy::Resume, cx);
    }

    /// Whether a video is about to start by itself.
    fn is_starting(&self) -> bool {
        let saved = || {
            let mut rows = self.progress.iter();
            rows.any(|row| row.playback_source.is_some())
        };
        self.starting
            || self.loading && self.open.start == Start::Automatic
            || matches!(self.resume, Resume::Finding { clicked, .. } if clicked || saved())
    }

    /// Playback ended or was closed, or its start was canceled.
    pub fn player_closed(&mut self, cx: &mut Context<Self>) {
        self.transition += 1;
        self.browse();
        self.playing = None;
        self.resume = Resume::Off;
        self.episodes
            .update(cx, |list, cx| list.set_current(None, cx));
        // An automatic start was canceled before its sources arrived.
        if std::mem::take(&mut self.starting) && self.streams.is_none() {
            self.load_streams(cx);
        }
        cx.notify();
    }

    /// What was asked for when the title was opened is done.
    fn browse(&mut self) {
        if self.open.start != Start::Details {
            self.open.start = Start::Browse;
        }
    }

    /// Leaves the wait for a source: to where the title was opened to play, or
    /// else to the sources.
    fn stop_starting(&mut self, cx: &mut Context<Self>) {
        if matches!(self.open.start, Start::Saved | Start::Automatic) {
            cx.emit(DetailsEvent::Closed);
        } else {
            self.player_closed(cx);
        }
    }

    fn is_series(&self) -> bool {
        self.open.item.media_type == "series"
    }

    /// The episode to watch next, if any was watched. Rows arrive newest first.
    fn next_to_watch(&self) -> Option<usize> {
        let meta = self.meta.as_ref()?;
        let latest = self.progress.first()?;
        let watched: HashSet<String> = self
            .progress
            .iter()
            .filter(|row| row.core.watched)
            .map(|row| row.core.video_id.clone())
            .collect();
        let next = continue_watching(
            &latest.core,
            &meta.core_videos(),
            &today(),
            now_ms(),
            &watched,
        );
        next.video_index
    }

    /// The add-ons that may have sources for this video.
    fn stream_addons(&self) -> Vec<&Addon> {
        let (media_type, video_id) = (&self.open.item.media_type, self.video_id());
        let addons = self.addons.iter();
        addons
            .filter(|addon| addon.manifest.supports("stream", media_type, video_id))
            .collect()
    }

    /// The movie's id, or the chosen episode's.
    fn video_id(&self) -> &str {
        match self.video() {
            Some(video) => &video.core.id,
            None => self.open.video_id.as_deref().unwrap_or(&self.open.item.id),
        }
    }

    fn video(&self) -> Option<&Video> {
        self.meta.as_ref()?.videos.get(self.episode?)
    }

    fn progress_for(&self, video_id: &str) -> Option<&WatchProgress> {
        self.progress
            .iter()
            .find(|row| row.core.video_id == video_id)
    }

    /// The source last used for this video, or else for the nearest earlier
    /// episode, as `playbackSourceForMediaVideo` does.
    fn saved_source(&self) -> Option<&PlaybackSource> {
        if let Some(source) = self
            .progress_for(self.video_id())
            .and_then(|row| row.playback_source.as_ref())
        {
            return Some(source);
        }
        let video = &self.video()?.core;
        let target = (video.season?, video.episode?);
        self.progress
            .iter()
            .filter_map(|row| {
                let position = (row.core.season?, row.core.episode?);
                Some((position, row.playback_source.as_ref()?))
            })
            .filter(|(position, _)| *position < target)
            .max_by_key(|(position, _)| *position)
            .map(|(_, source)| source)
    }

    /// "Resume" was picked in Continue Watching, so there is nothing to ask.
    fn continues(&self) -> bool {
        self.open.start == Start::Saved
    }

    /// Where a video starts, unless the answer to the question is another one.
    fn resume_seconds(&self) -> f64 {
        if preferences::get().resume_behavior == ResumeBehavior::Restart && !self.continues() {
            return 0.;
        }
        self.progress_for(self.video_id())
            .filter(|row| !row.core.watched)
            .map_or(0., |row| {
                let seconds = |ms| ms as f64 / 1000.;
                resume_point(seconds(row.core.position_ms), seconds(row.core.duration_ms))
            })
    }

    fn choose_episode(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        self.transition += 1;
        self.starting = false;
        self.message = None;
        self.episode = index;
        self.resume = Resume::Off;
        self.open.video_id = None;
        self.browse();
        if index.is_some() {
            self.auto_select();
            self.load_streams(cx);
        }
        cx.notify();
    }

    fn load_streams(&mut self, cx: &mut Context<Self>) {
        self.streams = None;
        self.sources_scroll = ScrollHandle::new();
        let clicked = matches!(self.resume, Resume::Finding { clicked: true, .. });
        if !clicked && self.saved_source().is_none() {
            self.resume = Resume::Off;
        }
        let video_id = self.video_id().to_owned();
        let (addons, media_type) = (self.addons.clone(), self.open.item.media_type.clone());
        cx.spawn(async move |this, cx| {
            let streams = find_streams(addons, media_type, video_id.clone(), |streams| {
                let _ = this.update(cx, |this, cx| this.sources_arrived(&video_id, streams, cx));
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                // Another episode may have been chosen meanwhile.
                if this.video_id() != video_id {
                    return;
                }
                this.streams = Some(streams);
                this.resume_playback(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn play(&mut self, candidate: &StreamCandidate, by: StartedBy, cx: &mut Context<Self>) {
        let Some(url) = torrent::playback_url(&candidate.stream) else {
            return;
        };
        let source = playback_source(candidate.addon_id.clone(), &candidate.stream);
        self.playing = Some(candidate.clone());
        self.message = None;
        let video = self.video();
        let current = video.map(|video| video.core.id.clone());
        let name = self.name().to_owned();
        let playback = Playback {
            source: Source {
                url,
                title: self.full_title(),
                start: self.resume_seconds(),
                ..Default::default()
            },
            watching: Watching {
                canonical_title_id: None,
                media_type: self.open.item.media_type.clone(),
                media_id: self.open.item.id.clone(),
                video_id: self.video_id().to_owned(),
                name,
                poster: self
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.poster.clone())
                    .or_else(|| self.open.item.poster.clone()),
                video_title: video.map(|video| video.title.clone()),
                season: video.and_then(|video| video.core.season),
                episode: video.and_then(|video| video.core.episode),
                source: Some(source),
            },
            automatic: by == StartedBy::Resume,
            fallback: matches!(
                self.resume,
                Resume::Trying { .. } | Resume::Switching { .. }
            ),
            switched: matches!(by, StartedBy::Switch | StartedBy::SwitchBack),
            notice: (by == StartedBy::SwitchBack).then_some("Couldn't switch source"),
            asks: by == StartedBy::Click
                && !self.continues()
                && preferences::get().resume_behavior == ResumeBehavior::Ask,
        };
        self.episodes
            .update(cx, |list, cx| list.set_current(current, cx));
        cx.emit(DetailsEvent::Play(Box::new(playback)));
    }

    /// Passes the source to another app. Conduit then no longer knows how far
    /// the video was watched.
    fn open_externally(&mut self, url: &str, cx: &mut Context<Self>) {
        self.message = None;
        let opened = external_player::open(url, &self.full_title(), cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = opened.await {
                eprintln!("could not open another player: {error:#}");
                let _ = this.update(cx, |this, cx| {
                    this.message = Some("No external player could open this source.");
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn full_title(&self) -> String {
        let name = self.name();
        match self.video() {
            Some(video) => format!("{name} · {} · {}", video.label(), video.title),
            None => name.to_owned(),
        }
    }

    /// `None` while add-ons are asked.
    pub fn streams(&self) -> Option<&[StreamCandidate]> {
        self.streams.as_deref()
    }

    pub fn playing(&self) -> Option<&StreamCandidate> {
        self.playing.as_ref()
    }

    /// The current episode, as an index into the series' list.
    pub fn episode(&self) -> Option<usize> {
        self.episode
    }

    /// Such as "S1 E6", and the title.
    pub fn episode_name(&self, index: usize) -> Option<(String, &str)> {
        let video = self.meta.as_ref()?.videos.get(index)?;
        Some((video.label(), &video.title))
    }

    pub fn find_episode_streams(
        &self,
        index: usize,
    ) -> impl Future<Output = Vec<StreamCandidate>> + use<> {
        let video = self.meta.as_ref().and_then(|meta| meta.videos.get(index));
        let video_id = video.map(|video| video.core.id.clone());
        find_streams(
            self.addons.clone(),
            self.open.item.media_type.clone(),
            video_id.unwrap_or_default(),
            |_| {},
        )
    }

    pub fn video_title(&self) -> &str {
        self.video().map_or(self.name(), |video| &video.title)
    }

    fn name(&self) -> &str {
        self.meta
            .as_ref()
            .map_or(&self.open.item.name, |meta| &meta.name)
    }

    /// Whether the page lists episodes, and not yet the sources of one.
    fn lists_episodes(&self) -> bool {
        self.is_series() && self.episode.is_none() && self.open.video_id.is_none()
    }

    /// The source the main button starts, and whether it is the saved one.
    /// `None` while add-ons are asked, or when nothing can be played.
    fn suggested(&self) -> Option<(&StreamCandidate, bool)> {
        // Back at the episodes, the last one's sources are still here.
        let streams = self.streams.as_deref().filter(|_| !self.lists_episodes())?;
        let (index, saved) = suggest(streams, self.saved_source(), torrent::available())?;
        Some((&streams[index], saved))
    }

    /// The main button was clicked.
    fn start(&mut self, cx: &mut Context<Self>) {
        if let Some((source, saved)) = self.suggested() {
            let source = source.clone();
            self.try_source(&source, saved, cx);
        } else {
            self.resume = Resume::Finding {
                failed: None,
                clicked: true,
            };
        }
        cx.notify();
    }

    /// Goes from sources back to episodes, or closes the page.
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.is_series() && self.episode.is_some() {
            self.choose_episode(None, cx);
        } else {
            cx.emit(DetailsEvent::Closed);
        }
    }

    /// Adds the title or episode to the queue, or takes it out again.
    fn queue_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let video = self.video();
        let item = QueueItem::new(&self.item(), video)?;
        let offered = Action::offered(
            self.queue.read(cx).items(),
            &item,
            video.is_none_or(is_released),
        );
        let action = offered.into_iter().find(|action| *action != Action::Next)?;
        let label = icon(action.icon(), px(16.)).text_color(theme::zinc_100());
        Some(
            theme::secondary_button("queue-toggle", label)
                .child(action.label())
                .on_press(cx.listener(move |this, _, _, cx| {
                    let item = item.clone();
                    this.queue
                        .update(cx, |queue, cx| queue.apply(action, item, cx));
                })),
        )
    }

    /// The buttons, and below them what the main one starts.
    fn actions(&self, cx: &mut Context<Self>) -> Div {
        let suggested = self.suggested();
        let finding = !self.lists_episodes() && self.streams.is_none();
        let resume = self.resume_seconds();
        let play = (finding || suggested.is_some()).then(|| {
            let label = if resume >= 1. {
                format!("Resume from {}", format_time(resume))
            } else {
                "Play".to_owned()
            };
            theme::button("play", icon("play", px(16.)).text_color(theme::zinc_950()))
                .child(label)
                .on_press(cx.listener(|this, _, _, cx| this.start(cx)))
        });
        let watched = self
            .progress_for(self.video_id())
            .filter(|_| play.is_some() && resume >= 1.)
            .map(|row| episode_progress(Some(&row.core)) as f32);
        let source = match suggested {
            Some((source, _)) => Some(sources::name(source)),
            None => finding.then(|| "Finding sources…".to_owned()),
        };
        div()
            .mt(px(24.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(play)
                    .children(self.watched_button(cx))
                    .children(self.trailer_button())
                    .children(library_button(
                        "library-toggle",
                        &self.library,
                        &self.item(),
                        cx,
                    ))
                    .children(self.queue_button(cx)),
            )
            .children(source.map(|source| {
                div()
                    .mt(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(theme::zinc_400())
                    .children(watched.map(|part| {
                        progress_line(part, 3.)
                            .w(px(96.))
                            .flex_none()
                            .rounded_full()
                            .overflow_hidden()
                    }))
                    .child(div().min_w_0().truncate().child(source))
            }))
    }

    fn trailer_button(&self) -> Option<Stateful<Div>> {
        let meta = self.meta.as_ref().filter(|_| self.video().is_none())?;
        let trailer = meta.trailer.clone()?;
        let glyph = icon("circle-play", px(16.)).text_color(theme::zinc_100());
        Some(
            theme::secondary_button("trailer", glyph)
                .child("Trailer")
                .on_press(move |_, _, cx| cx.open_url(&trailer)),
        )
    }

    /// Marks the shown episode as watched or not.
    fn watched_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let video = self.video()?.clone();
        let watched = self
            .progress_for(&video.core.id)
            .is_some_and(|row| row.core.watched);
        let (name, label) = if watched {
            ("rotate-ccw", "Mark unwatched")
        } else {
            ("check", "Mark watched")
        };
        let glyph = icon(name, px(16.)).text_color(theme::zinc_100());
        Some(
            theme::secondary_button("watched-toggle", glyph)
                .child(label)
                .on_press(cx.listener(move |this, _, _, cx| {
                    let (item, videos) = (this.item(), vec![video.clone()]);
                    this.library
                        .update(cx, |library, cx| library.mark(&item, videos, !watched, cx));
                })),
        )
    }

    /// The title and what is known about it, with `actions` high up, where a
    /// long text cannot push them off the page.
    fn summary(&self, actions: Div, window: &Window, cx: &mut Context<Self>) -> Div {
        match self.video() {
            Some(video) => self.episode_summary(video, actions),
            None => self.title_summary(actions, window, cx),
        }
    }

    fn episode_summary(&self, video: &Video, actions: Div) -> Div {
        let fact = |name, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(name, px(15.)).text_color(theme::zinc_300()))
                .child(text)
        };
        let released = video.core.released.as_deref().map(display_date);
        let available = video.core.available.map(|available| {
            let (label, color) = if available {
                ("Available", theme::emerald_300())
            } else {
                ("Not yet available", theme::zinc_400())
            };
            div().text_color(color).child(label)
        });
        div()
            .child(
                div()
                    .mb(px(8.))
                    .text_size(px(12.))
                    .font_weight(theme::SEMIBOLD)
                    .text_color(theme::amber_300())
                    .child(format!("{} · {}", self.name(), video.label())),
            )
            .child(heading(video.title.clone()))
            .child(
                facts()
                    .children(released.map(|day| fact("calendar-days", day)))
                    .children(video.runtime.clone().map(|time| fact("clock-3", time)))
                    .children(available),
            )
            .child(actions)
            .child(match video.overview.clone() {
                Some(overview) => paragraph(overview),
                None => missing("No episode overview was supplied."),
            })
    }

    fn title_summary(&self, actions: Div, window: &Window, cx: &mut Context<Self>) -> Div {
        let name = self.name().to_owned();
        let logo = self.meta.as_ref().and_then(|meta| meta.logo.clone());
        let logo = logo.map(|url| title_logo(url, window));
        let logo_failed = logo.as_ref().is_some_and(|logo| logo.failed(cx));
        let logo_shown = logo.as_ref().map_or(0., |logo| logo.shown(cx));
        let shows_name = logo.is_none() || logo_failed || self.waited;
        // Both take the same space, so that what is below stays in place.
        let title = div()
            .relative()
            .flex()
            .flex_col()
            .justify_end()
            .min_w_0()
            .when(logo.is_some() || self.late, |title| {
                let (width, height) = logo_size(window);
                title.min_w(px(width)).min_h(px(height))
            })
            .when(shows_name && logo_shown < 1., |title| {
                title.child(heading(name.clone()).opacity(1. - logo_shown))
            })
            .children(logo.map(|logo| logo.absolute().bottom_0().left_0()));
        let title = div().flex().child(
            title
                .id("title")
                .cursor_pointer()
                .on_press(browse(BrowseTarget::Search(name), cx)),
        );
        let Some(meta) = &self.meta else {
            let description = self.open.item.description.clone();
            return div()
                .child(title)
                // Holds the line's place.
                .child(facts().child("\u{a0}"))
                .child(actions)
                .children(description.map(paragraph));
        };
        let released = meta.released.as_deref().map(display_date);
        // IMDb's own yellow, whatever the accent.
        let rating = meta.rating.clone().map(|rating| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon("star", px(14.)).text_color(theme::warning_400()))
                .child(rating)
                .child(
                    div()
                        .px(px(4.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(theme::warning_400())
                        .text_size(px(9.))
                        .line_height(px(12.))
                        .font_weight(theme::BOLD)
                        .text_color(theme::zinc_950())
                        .child("IMDb"),
                )
        });
        let known = [
            meta.runtime.clone(),
            meta.release_info.clone().or(released),
            meta.content_rating.clone(),
        ];
        let genre = |genre: &String| BrowseTarget::Genre {
            media_type: self.open.item.media_type.clone(),
            genre: genre.clone(),
        };
        let search = |name: &String| BrowseTarget::Search(name.clone());
        let country = meta.country.as_slice();
        let people = [
            ("Directors", meta.director.as_slice()),
            ("Cast", &meta.cast),
            ("Writers", &meta.writer),
            ("Country", country),
        ];
        let people = people.map(|(label, names)| chips(label, names, search, cx));
        let awards = meta.awards.clone().map(|awards| {
            let awards = div().truncate().text_size(px(14.)).child(awards);
            credit("Awards", awards.text_color(theme::zinc_300()))
        });
        div()
            .child(title)
            .child(
                facts()
                    .children(known.into_iter().flatten().map(|fact| div().child(fact)))
                    .children(rating),
            )
            .child(actions)
            .child(match meta.description.clone() {
                Some(description) => paragraph(description),
                None => missing("No synopsis was supplied."),
            })
            .child(
                div()
                    .max_w(px(768.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(chips("Genres", &meta.genres, genre, cx))
                    .children(people.into_iter().flatten())
                    .children(awards),
            )
    }

    fn sources(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let title = self.video_title().to_owned();
        let header = div()
            .p(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(alpha(theme::white(), 0.08))
            .when(self.is_series(), |header| {
                header.child(
                    icon_button("back-to-episodes", "chevron-left")
                        .on_press(cx.listener(|this, _, _, cx| this.choose_episode(None, cx))),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_400())
                            .child("Sources"),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(18.))
                            .line_height(px(28.))
                            .font_weight(theme::SEMIBOLD)
                            .child(title),
                    ),
            );
        let addons = self.stream_addons();
        let remembered = preferences::get().last_stream_addon_id;
        let only = chosen_addon(&addons, remembered.as_deref());
        let refresh = self.refresh_button(cx);
        let header = if addons.is_empty() {
            header.child(refresh)
        } else {
            let all = std::iter::once((None, "All"));
            let each = addons
                .iter()
                .map(|addon| (Some(addon.id.clone()), addon.manifest.name.as_str()));
            let pills = all.chain(each).enumerate().map(|(index, (id, name))| {
                let selected = id.as_deref() == only.map(|addon| addon.id.as_str());
                addon_pill(index, name, selected).on_press(cx.listener(move |this, _, _, cx| {
                    this.sources_scroll = ScrollHandle::new();
                    let id = id.clone();
                    preferences::update(|preferences| preferences.last_stream_addon_id = id);
                    cx.background_executor()
                        .spawn(async { preferences::save() })
                        .detach();
                    cx.notify();
                }))
            });
            div().child(header).child(
                div()
                    .id("source-addons")
                    .px(px(16.))
                    .py(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .overflow_x_scroll()
                    .child(refresh)
                    .children(pills),
            )
        };
        let message = |text: String| {
            div()
                .p(px(24.))
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child(text)
        };
        let body = div()
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(self.message.map(|text| {
                div()
                    .p(px(12.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(alpha(theme::warning_400(), 0.2))
                    .bg(alpha(theme::warning_400(), 0.05))
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(theme::warning_300())
                    .child(text)
            }));
        let last_used = self.suggested().filter(|(_, saved)| *saved);
        let last_used = last_used.map(|(source, _)| source);
        let body = match &self.streams {
            None => body.child(
                div()
                    .flex()
                    .items_center()
                    .pl(px(16.))
                    .child(theme::spinner(16., theme::zinc_400()))
                    .child(message("Asking installed add-ons…".into()).pl(px(8.))),
            ),
            Some(streams) if streams.is_empty() => body.child(
                page::message(
                    "circle-play",
                    "No streams found",
                    "None of your add-ons returned a source for this title.",
                )
                .child(
                    theme::button("manage-addons", "Manage add-ons")
                        .mt(px(20.))
                        .on_press(cx.listener(|_, _, _, cx| cx.emit(DetailsEvent::ManageAddons))),
                ),
            ),
            Some(streams) => {
                let listed = |source: &&StreamCandidate| {
                    only.is_none_or(|addon| addon.id == source.addon_id)
                };
                let rows = streams.iter().filter(listed).enumerate();
                let rows: Vec<_> = rows
                    .map(|(index, source)| {
                        self.source_row(index, source, last_used == Some(source), cx)
                    })
                    .collect();
                match only.filter(|_| rows.is_empty()) {
                    Some(addon) => {
                        body.child(message(format!("No sources from {}.", addon.manifest.name)))
                    }
                    None => body.children(rows),
                }
            }
        };
        // The scrolling element must not shrink its rows to fit.
        let body = div().child(body);
        rail("sources", header, body, &self.sources_scroll, window, cx)
    }

    /// Asks the add-ons again.
    fn refresh_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let loading = self.streams.is_none();
        let glyph = if loading {
            theme::spinner(15., theme::zinc_300()).into_any_element()
        } else {
            icon("refresh-cw", px(15.))
                .text_color(theme::zinc_300())
                .into_any_element()
        };
        theme::icon_button("refresh-sources", glyph, !loading)
            .size(px(32.))
            .rounded_full()
            .tooltip(theme::tip("Refresh sources"))
            .when(!loading, |button| {
                button.on_press(cx.listener(|this, _, _, cx| {
                    this.message = None;
                    this.load_streams(cx);
                    cx.notify();
                }))
            })
    }

    fn source_row(
        &self,
        index: usize,
        candidate: &StreamCandidate,
        last_used: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let stream = &candidate.stream;
        let playable = torrent::playback_url(stream).is_some();
        let url = stream.url.clone();
        let external = url.filter(|url| is_playable_stream_url(Some(url)));
        // Some sources are only a page on the web.
        let link = stream.external_url.clone();
        let link = link.filter(|url| !playable && is_playable_stream_url(Some(url)));
        let side_button = |id: &'static str, name: &'static str| {
            div()
                .id((id, index))
                .size(px(36.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(theme::zinc_800())
                .hover(|button| button.bg(theme::zinc_700()))
                .child(icon(name, px(16.)).text_color(theme::zinc_100()))
        };
        let external = external.map(|url| {
            side_button("open-externally", "monitor-play")
                .tooltip(theme::tip("Open in external player"))
                .on_press(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_externally(&url, cx);
                }))
        });
        let buttons = div()
            .flex_none()
            .flex()
            .gap(px(8.))
            .children(external)
            .child(if playable {
                div()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(theme::amber_400())
                    .child(icon("play", px(16.)).text_color(theme::zinc_950()))
                    .into_any_element()
            } else if link.is_some() {
                // The whole row takes the click.
                side_button("open-link", "external-link")
                    .tooltip(theme::tip("Open in browser"))
                    .into_any_element()
            } else {
                div()
                    .text_size(px(11.))
                    .text_color(theme::zinc_500())
                    .child("Not supported yet")
                    .into_any_element()
            });
        let badge = last_used.then_some("Last used");
        let row = sources::row(index, candidate, badge, Some(buttons))
            .when(last_used, sources::highlight)
            .when(playable || link.is_some(), |row| {
                row.hover(|row| row.bg(alpha(theme::white(), 0.065)))
                    .cursor_pointer()
            });
        let candidate = candidate.clone();
        match link {
            Some(link) => row.on_press(move |_, _, cx| cx.open_url(&link)),
            None if playable => row.on_press(cx.listener(move |this, _, _, cx| {
                this.play(&candidate, StartedBy::Click, cx);
            })),
            None => row,
        }
    }
}

impl Focusable for Details {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Details {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::scrolls_down(&self.summary_scroll, cx);
        let page = div()
            .id("details")
            .key_context("Details")
            .track_focus(&self.focus)
            .occlude()
            .size_full()
            .relative();
        if self.is_starting() {
            let title = self.video().map_or(self.name(), |video| &video.title);
            let back = cx.listener(|this, _, _, cx| this.stop_starting(cx));
            let opening = opening::finding_source(&self.artwork(), title, back, window, cx);
            return page
                .on_action(cx.listener(|this, _: &Back, _, cx| this.stop_starting(cx)))
                .child(opening);
        }
        let backdrop = if self.is_known() {
            backdrop(self.video(), self.meta.as_ref(), &self.open.item, cx)
        } else {
            None
        };
        let backdrop = backdrop.map(|url| (full_size(url.clone(), window), url));
        let former = match &backdrop {
            Some((picture, url)) if picture.shown(cx) == 1. => {
                self.backdrop = Some(url.clone());
                None
            }
            _ => self.backdrop.clone().map(|url| full_size(url, window)),
        };
        let backdrops = [former, backdrop.map(|(picture, _)| picture)];
        let shade = |angle, strength, end| {
            div().absolute().inset_0().bg(linear_gradient(
                angle,
                linear_color_stop(alpha(theme::zinc_950(), strength), 0.),
                linear_color_stop(alpha(theme::zinc_950(), 0.), end),
            ))
        };
        let rail = if !self.is_known() {
            div().into_any_element()
        } else if self.lists_episodes() {
            self.episodes.clone().into_any_element()
        } else {
            self.sources(window, cx)
        };
        page.on_action(cx.listener(|this, _: &Back, window, cx| {
            if !EpisodeList::escape(&this.episodes, window, cx) {
                this.back(cx);
            }
        }))
        .overflow_hidden()
        .bg(theme::zinc_950())
        .children(backdrops.into_iter().flatten())
        .child(shade(90., 0.85, 0.85))
        .child(shade(0., 0.9, 0.85))
        .child(
            div()
                .size_full()
                .p(px(20.))
                .flex()
                .gap(px(20.))
                .child(
                    div()
                        .id("summary")
                        .flex_1()
                        .min_w_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.summary_scroll)
                        .px(px(20.))
                        // Below the back button.
                        .pt(px(64.))
                        .when(self.is_known() || self.waited, |summary| {
                            summary.child(self.summary(self.actions(cx), window, cx))
                        }),
                )
                .child(
                    div()
                        .w(px(rail_width(window)))
                        .flex_none()
                        .overflow_hidden()
                        .rounded(px(16.))
                        .border_1()
                        .border_color(alpha(theme::white(), 0.1))
                        .bg(alpha(theme::zinc_950(), 0.95))
                        .child(rail),
                ),
        )
        .child(
            icon_button("close-details", "chevron-left")
                .absolute()
                .top(px(20.))
                .left(px(20.))
                .on_press(cx.listener(|this, _, _, cx| this.back(cx))),
        )
    }
}

/// Asks for the pictures a title's page shows first.
pub fn preload(open: &OpenTitle, meta: &Meta, window: &mut Window, cx: &mut App) {
    let mut videos = meta.videos.iter();
    let video = videos.find(|video| Some(&video.core.id) == open.video_id.as_ref());
    // An episode may start at once, behind the picture of its series.
    let backdrops = [video, None].map(|video| backdrop(video, Some(meta), &open.item, cx));
    for url in backdrops.into_iter().flatten() {
        full_size(url, window).preload(window, cx);
    }
    if let Some(url) = meta.logo.clone() {
        title_logo(url, window).preload(window, cx);
    }
}

/// The picture behind the page: the first one that can be loaded.
fn backdrop(
    video: Option<&Video>,
    meta: Option<&Meta>,
    item: &CatalogItem,
    cx: &App,
) -> Option<String> {
    let urls = [
        video.and_then(|video| video.thumbnail.as_ref()),
        meta.and_then(|meta| meta.background.as_ref()),
        item.background.as_ref(),
        meta.and_then(|meta| meta.poster.as_ref()),
        item.poster.as_ref(),
    ];
    let mut urls = urls.into_iter().flatten();
    urls.find(|url| !images::failed(url, cx)).cloned()
}

fn full_size(url: String, window: &Window) -> images::Artwork {
    let viewport = window.viewport_size();
    images::artwork(url, (units(viewport.width), units(viewport.height)))
        .absolute()
        .inset_0()
        .size_full()
}

fn title_logo(url: String, window: &Window) -> images::Artwork {
    images::title_logo(url, logo_size(window))
}

fn logo_size(window: &Window) -> (f32, f32) {
    let viewport = window.viewport_size();
    // What the rail and the paddings leave.
    let room = units(viewport.width) - rail_width(window) - 100.;
    let height = units(viewport.height) * 0.12;
    (room.min(448.), height.clamp(56., 112.))
}

/// The list of episodes or sources. The summary keeps its half when zoomed in.
fn rail_width(window: &Window) -> f32 {
    let width = units(window.viewport_size().width);
    (width * 0.36).max(390.).min(width * 0.5)
}

/// The add-on whose sources are listed, if not everyone's. The remembered one may
/// be gone, or have nothing for this kind of title.
fn chosen_addon<'a>(addons: &[&'a Addon], remembered: Option<&str>) -> Option<&'a Addon> {
    let mut choices = addons.iter().filter(|_| addons.len() > 1);
    choices
        .find(|addon| Some(addon.id.as_str()) == remembered)
        .copied()
}

fn addon_pill(index: usize, name: &str, selected: bool) -> Stateful<Div> {
    let id = ("source-addon", index);
    let name = name.to_owned();
    if selected {
        theme::button(id, name)
    } else {
        theme::secondary_button(id, name)
    }
    .h(px(32.))
    .px(px(12.))
    .rounded_full()
    .text_size(px(12.))
}

const NOT_STARTED: &str = "The source could not be started. Choose another source below.";

/// What to play without asking, and whether it is the saved source. Another
/// source is taken only when there is no choice.
fn pick(
    streams: &[StreamCandidate],
    saved: Option<&PlaybackSource>,
    failed: Option<&Stream>,
    p2p: bool,
) -> Option<(usize, bool)> {
    let saved = saved.filter(|_| failed.is_none());
    if let Some(index) = select_saved_stream_with_p2p(streams, saved, p2p) {
        return Some((index, true));
    }
    let index = select_single_stream_with_p2p(streams, failed, p2p)?;
    Some((index, false))
}

/// What the main button starts, and whether it is the saved source. The button
/// names it, so unlike `pick` this may choose for the user.
fn suggest(
    streams: &[StreamCandidate],
    saved: Option<&PlaybackSource>,
    p2p: bool,
) -> Option<(usize, bool)> {
    pick(streams, saved, None, p2p).or_else(|| {
        let ranked = rank_streams_with_p2p(streams, None, saved, p2p);
        Some((*ranked.first()?, false))
    })
}

/// Every source the add-ons have for a video. `arrived` sees what there is
/// each time an add-on answers.
async fn find_streams(
    addons: Arc<[Addon]>,
    media_type: String,
    video_id: String,
    mut arrived: impl FnMut(&[StreamCandidate]),
) -> Vec<StreamCandidate> {
    let mut requests: FuturesUnordered<_> = addons
        .iter()
        .filter(|addon| addon.manifest.supports("stream", &media_type, &video_id))
        .map(|addon| async {
            let streams = addon.streams(&media_type, &video_id).await;
            let streams = streams.unwrap_or_else(|error| {
                eprintln!("{} has no sources: {error:#}", addon.manifest.name);
                Vec::new()
            });
            streams.into_iter().map(|stream| StreamCandidate {
                addon_id: addon.id.clone(),
                addon_name: addon.manifest.name.clone(),
                stream,
            })
        })
        .collect();
    let mut found = Vec::new();
    while let Some(streams) = requests.next().await {
        found.extend(streams);
        arrived(&found);
    }
    found.sort_by_key(|source| addons.iter().position(|addon| addon.id == source.addon_id));
    found
}

fn heading(text: String) -> Div {
    div()
        .text_size(px(64.))
        .line_height(relative(1.))
        .font_weight(theme::SEMIBOLD)
        .child(text)
}

/// The line below the title.
fn facts() -> Div {
    div()
        .mt(px(12.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.))
        .gap_y(px(6.))
        .text_size(px(14.))
        .font_weight(theme::MEDIUM)
        .text_color(theme::zinc_200())
}

fn paragraph(text: String) -> Div {
    div()
        .my(px(24.))
        .max_w(px(768.))
        .line_clamp(4)
        .text_size(px(16.))
        .line_height(px(28.))
        .text_color(theme::zinc_200())
        .child(text)
}

/// Stands in for a paragraph.
fn missing(text: &'static str) -> Div {
    div()
        .my(px(24.))
        .text_size(px(14.))
        .italic()
        .text_color(theme::zinc_400())
        .child(text)
}

/// A line of what is known about a title.
fn credit(label: &'static str, content: Div) -> Div {
    div()
        .flex()
        .gap(px(16.))
        .line_height(px(CHIP))
        .child(
            div()
                .w(px(88.))
                .flex_none()
                .text_size(px(12.))
                .font_weight(theme::MEDIUM)
                .text_color(theme::zinc_400())
                .child(label),
        )
        .child(content.flex_1().min_w_0())
}

/// Names that lead to other pages. Those that do not fit on the line are not
/// shown.
fn chips(
    label: &'static str,
    names: &[String],
    target: impl Fn(&String) -> BrowseTarget,
    cx: &mut Context<Details>,
) -> Option<Div> {
    let chips = names.iter().enumerate().map(|(index, name)| {
        div()
            .id((label, index))
            .h(px(CHIP))
            .max_w_full()
            .px(px(12.))
            .rounded_full()
            .truncate()
            .bg(alpha(theme::white(), 0.08))
            .text_size(px(12.))
            .text_color(theme::zinc_200())
            .cursor_pointer()
            .hover(|chip| chip.bg(theme::amber_400()).text_color(theme::zinc_950()))
            .child(name.clone())
            .on_press(browse(target(name), cx))
    });
    let line = div().h(px(CHIP)).overflow_hidden().flex().flex_wrap();
    (!names.is_empty()).then(|| credit(label, line.gap(px(6.)).children(chips)))
}

fn browse(
    target: BrowseTarget,
    cx: &mut Context<Details>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |_, _, _, cx| cx.emit(DetailsEvent::Browse(target.clone())))
}

fn icon_button(id: &'static str, name: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .bg(alpha(theme::black(), 0.25))
        .hover(|button| button.bg(theme::zinc_800()))
        .child(icon(name, px(20.)).text_color(theme::zinc_100()))
}

/// Where to go on from. The last seconds are not worth it: a title marked as
/// watched and then unwatched is still at its end, and would finish at once.
fn resume_point(position: f64, duration: f64) -> f64 {
    if duration > 0. && position >= duration - 5. {
        0.
    } else {
        position
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source(name: &str) -> StreamCandidate {
        StreamCandidate {
            addon_id: "addon".into(),
            addon_name: "Add-on".into(),
            stream: serde_json::from_value(json!({ "url": format!("https://a.test/{name}") }))
                .unwrap(),
        }
    }

    #[test]
    fn a_remembered_add_on_counts_only_among_others() {
        let addon = |id: &str| -> Addon {
            let manifest = json!({ "id": id, "name": id, "version": "1.0.0", "description": "",
                "resources": ["stream"], "types": ["movie"], "catalogs": [] });
            Addon {
                id: id.into(),
                manifest_id: id.into(),
                manifest_url: String::new(),
                manifest: serde_json::from_value(manifest).unwrap(),
                enabled: true,
            }
        };
        let (a, b) = (addon("a"), addon("b"));
        let chosen = |addons: &[&Addon], id| chosen_addon(addons, id).map(|addon| addon.id.clone());
        assert_eq!(chosen(&[&a, &b], Some("b")), Some("b".into()));
        assert_eq!(chosen(&[&a, &b], Some("gone")), None);
        assert_eq!(chosen(&[&a, &b], None), None);
        assert_eq!(chosen(&[&a], Some("a")), None);
    }

    #[test]
    fn a_failed_switch_goes_back_to_the_last_source_that_worked() {
        let (a, b, c) = (source("a"), source("b"), source("c"));
        let former = |resume: &Resume| match resume {
            Resume::Switching { former } => Some(former.clone()),
            _ => None,
        };
        let to_b = Resume::Off.switching(Some(a.clone()), &b);
        assert_eq!(former(&to_b), Some(a.clone()));
        // `b` has not started yet.
        let to_c = to_b.switching(None, &c);
        assert_eq!(former(&to_c), Some(a.clone()));
        assert_eq!(former(&to_c.switching(None, &a)), None);
        assert_eq!(former(&Resume::Off.switching(None, &b)), None);
    }

    #[test]
    fn another_source_is_taken_only_without_a_choice() {
        let (a, b, c) = (source("a"), source("b"), source("c"));
        let saved = playback_source("addon".into(), &a.stream);
        let pick = |streams: &[_], failed| super::pick(streams, Some(&saved), failed, false);
        let two = [b.clone(), a.clone()];
        assert_eq!(pick(&two, None), Some((1, true)));
        assert_eq!(pick(&two, Some(&a.stream)), Some((0, false)));
        assert_eq!(pick(std::slice::from_ref(&b), None), Some((0, false)));
        assert_eq!(pick(&[b.clone(), c.clone()], None), None);
        assert_eq!(pick(&[a.clone(), b, c], Some(&a.stream)), None);
        assert_eq!(pick(std::slice::from_ref(&a), Some(&a.stream)), None);
    }

    #[test]
    fn the_main_button_prefers_the_saved_source_and_always_has_one() {
        let streams = [source("first"), source("second")];
        let saved = playback_source("addon".into(), &streams[1].stream);
        assert_eq!(suggest(&streams, Some(&saved), false), Some((1, true)));
        assert_eq!(suggest(&streams, None, false), Some((0, false)));
        let gone = playback_source("addon".into(), &source("gone").stream);
        assert_eq!(suggest(&streams, Some(&gone), false), Some((0, false)));
        assert_eq!(suggest(&[], Some(&saved), false), None);
    }

    #[test]
    fn the_end_is_not_a_place_to_resume_from() {
        assert_eq!(resume_point(30., 60.), 30.);
        assert_eq!(resume_point(54.9, 60.), 54.9);
        assert_eq!(resume_point(55., 60.), 0.);
        assert_eq!(resume_point(60., 60.), 0.);
        assert_eq!(resume_point(30., 0.), 30.);
        assert_eq!(resume_point(0., 3.), 0.);
    }
}
