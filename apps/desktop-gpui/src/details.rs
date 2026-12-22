//! A title's page: artwork and summary on the left, episodes or sources on the
//! right.

use crate::{
    api::{Addon, Api, Profile, WatchProgress, Watching, load_meta},
    home::{OpenTitle, progress_line},
    images::artwork,
    meta::{Meta, Video, display_date, now_ms, today},
    player::format_time,
    scrollbar::scrollbar,
    theme::{self, alpha, icon},
    video::Source,
};
use conduit_core::{
    PlaybackSource, StreamCandidate,
    media::{EpisodeWatchState, continue_watching, episode_progress, episode_watch_state},
    playback::{is_playable_stream_url, playback_source, select_saved_stream},
};
use futures::future::join_all;
use gpui::{
    AnyElement, App, Context, Div, EventEmitter, FocusHandle, Focusable, IntoElement, KeyBinding,
    Render, ScrollHandle, SharedString, Stateful, Window, actions, div, linear_color_stop,
    linear_gradient, prelude::*, px, relative,
};
use std::{collections::HashSet, sync::Arc};

actions!(details, [Back]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Back, Some("Details"))]);
}

pub enum DetailsEvent {
    Play(Box<Playback>),
    Closed,
}

pub struct Playback {
    pub source: Source,
    pub watching: Watching,
}

pub struct Details {
    focus: FocusHandle,
    api: Api,
    profile: Arc<Profile>,
    addons: Arc<[Addon]>,
    open: OpenTitle,
    meta: Option<Meta>,
    loading: bool,
    /// This title's progress rows.
    progress: Vec<WatchProgress>,
    season: i32,
    /// The episode whose sources are listed, as an index into `meta.videos`.
    episode: Option<usize>,
    /// `None` while add-ons are asked.
    streams: Option<Vec<StreamCandidate>>,
    episodes_scroll: ScrollHandle,
    sources_scroll: ScrollHandle,
    /// Play the saved source as soon as it turns up.
    auto_resume: bool,
}

impl EventEmitter<DetailsEvent> for Details {}

impl Details {
    pub fn new(
        api: Api,
        profile: Arc<Profile>,
        addons: Arc<[Addon]>,
        open: OpenTitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let auto_resume = open.resume;
        let mut details = Self {
            focus,
            api,
            profile,
            addons,
            open,
            meta: None,
            loading: true,
            progress: Vec::new(),
            season: 1,
            episode: None,
            streams: None,
            episodes_scroll: ScrollHandle::new(),
            sources_scroll: ScrollHandle::new(),
            auto_resume,
        };
        details.load(cx);
        details
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (api, profile) = (self.api.clone(), self.profile.clone());
        let (addons, item) = (self.addons.clone(), self.open.item.clone());
        cx.spawn(async move |this, cx| {
            let (meta, progress) = futures::join!(
                load_meta(&addons, &item),
                api.progress(&profile.id, "status", 1000)
            );
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.meta = meta;
                this.set_progress(progress.unwrap_or_default());
                this.season = this.next_season();
                let videos = this.meta.iter().flat_map(|meta| &meta.videos);
                this.episode = this.open.video_id.as_ref().and_then(|id| {
                    videos
                        .enumerate()
                        .find(|(_, v)| v.core.id == *id)
                        .map(|(index, _)| index)
                });
                if !this.is_series() || this.open.video_id.is_some() {
                    this.load_streams(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reloads watched state after playback.
    pub fn refresh_progress(&mut self, cx: &mut Context<Self>) {
        let (api, profile) = (self.api.clone(), self.profile.clone());
        cx.spawn(async move |this, cx| {
            if let Ok(progress) = api.progress(&profile.id, "status", 1000).await {
                let _ = this.update(cx, |this, cx| {
                    this.set_progress(progress);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn set_progress(&mut self, mut progress: Vec<WatchProgress>) {
        progress.retain(|row| row.core.media_id == self.open.item.id);
        self.progress = progress;
    }

    fn is_series(&self) -> bool {
        self.open.item.media_type == "series"
    }

    /// The season of the episode to watch next. Rows arrive newest first.
    fn next_season(&self) -> i32 {
        let Some(meta) = &self.meta else { return 1 };
        let first = meta.seasons().first().copied().unwrap_or(1);
        let Some(latest) = self.progress.first() else {
            return first;
        };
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
            .map_or(first, |index| meta.videos[index].season())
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

    fn resume_seconds(&self) -> f64 {
        self.progress_for(self.video_id())
            .filter(|row| !row.core.watched)
            .map_or(0., |row| row.core.position_ms as f64 / 1000.)
    }

    fn choose_episode(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        self.episode = index;
        self.auto_resume = false;
        self.open.video_id = None;
        if index.is_some() {
            self.load_streams(cx);
        }
        cx.notify();
    }

    fn load_streams(&mut self, cx: &mut Context<Self>) {
        self.streams = None;
        self.sources_scroll = ScrollHandle::new();
        let addons = self.addons.clone();
        let media_type = self.open.item.media_type.clone();
        let video_id = self.video_id().to_owned();
        cx.spawn(async move |this, cx| {
            let requests = addons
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
                });
            let streams: Vec<_> = join_all(requests).await.into_iter().flatten().collect();
            let _ = this.update(cx, |this, cx| {
                // Another episode may have been chosen meanwhile.
                if this.video_id() != video_id {
                    return;
                }
                let saved = select_saved_stream(&streams, this.saved_source());
                this.streams = Some(streams);
                if std::mem::take(&mut this.auto_resume)
                    && let Some(index) = saved
                {
                    this.play(index, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn play(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(candidate) = self.streams.as_ref().and_then(|streams| streams.get(index)) else {
            return;
        };
        let Some(url) = candidate.stream.url.clone() else {
            return;
        };
        let video = self.video();
        let name = self.name().to_owned();
        let title = match video {
            Some(video) => format!("{name} · {} · {}", video.label(), video.title),
            None => name.clone(),
        };
        let playback = Playback {
            source: Source {
                url,
                title,
                start: self.resume_seconds(),
                ..Default::default()
            },
            watching: Watching {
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
                source: Some(playback_source(
                    candidate.addon_id.clone(),
                    &candidate.stream,
                )),
            },
        };
        cx.emit(DetailsEvent::Play(Box::new(playback)));
    }

    fn name(&self) -> &str {
        self.meta
            .as_ref()
            .map_or(&self.open.item.name, |meta| &meta.name)
    }

    /// Goes from sources back to episodes, or closes the page.
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.is_series() && self.episode.is_some() {
            self.choose_episode(None, cx);
        } else {
            cx.emit(DetailsEvent::Closed);
        }
    }

    fn summary(&self) -> Div {
        let (meta, video) = (self.meta.as_ref(), self.video());
        let title = |text: String| {
            div()
                .text_size(px(64.))
                .line_height(relative(1.))
                .font_weight(theme::SEMIBOLD)
                .child(text)
        };
        let facts = |facts: Vec<Option<String>>| {
            div()
                .mt(px(12.))
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(16.))
                .text_size(px(14.))
                .font_weight(theme::MEDIUM)
                .text_color(theme::zinc_200())
                .children(facts.into_iter().flatten().map(|fact| div().child(fact)))
        };
        let paragraph = |text: String| {
            div()
                .mt(px(16.))
                .max_w(px(768.))
                .line_clamp(4)
                .text_size(px(16.))
                .line_height(px(28.))
                .text_color(theme::zinc_200())
                .child(text)
        };
        if let Some(video) = video {
            let released = video.core.released.as_deref().map(display_date);
            return div()
                .child(
                    div()
                        .mb(px(8.))
                        .text_size(px(12.))
                        .font_weight(theme::SEMIBOLD)
                        .text_color(theme::amber_300())
                        .child(format!("{} · {}", self.name(), video.label())),
                )
                .child(title(video.title.clone()))
                .child(facts(vec![released, video.runtime.clone()]))
                .children(video.overview.clone().map(paragraph));
        }
        let rating = meta.and_then(|meta| meta.rating.clone()).map(|rating| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon("star", px(14.)).text_color(theme::amber_400()))
                .child(rating)
        });
        let people = |label: &'static str, names: &[String]| {
            (!names.is_empty()).then(|| {
                let names = names.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
                div()
                    .mt(px(8.))
                    .flex()
                    .gap(px(16.))
                    .line_height(px(28.))
                    .child(
                        div()
                            .w(px(64.))
                            .flex_none()
                            .text_size(px(12.))
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_400())
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(theme::zinc_300())
                            .child(names),
                    )
            })
        };
        let description = meta
            .and_then(|meta| meta.description.clone())
            .or_else(|| self.open.item.description.clone());
        div()
            .child(title(self.name().to_owned()))
            .children(meta.map(|meta| {
                facts(vec![meta.release_info.clone(), meta.runtime.clone()]).children(rating)
            }))
            .children(description.map(paragraph))
            .children(meta.and_then(|meta| people("Genres", &meta.genres)))
            .children(meta.and_then(|meta| people("Cast", &meta.cast)))
            .children(meta.and_then(|meta| people("Director", &meta.director)))
    }

    fn episodes(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let empty = Meta::default();
        let meta = self.meta.as_ref().unwrap_or(&empty);
        let seasons = meta.seasons();
        let mut episodes: Vec<_> = meta
            .videos
            .iter()
            .enumerate()
            .filter(|(_, video)| video.season() == self.season)
            .collect();
        episodes.sort_by_key(|(_, video)| video.core.episode);
        let season_name = |season: i32| match season {
            0 => "Specials".to_owned(),
            season => format!("Season {season}"),
        };
        let tabs = seasons.iter().map(|&season| {
            let selected = season == self.season;
            pill(("season", season as usize), season_name(season), selected).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.season = season;
                    this.episodes_scroll = ScrollHandle::new();
                    cx.notify();
                },
            ))
        });
        let count = format!(
            "{} episodes in {}",
            episodes.len(),
            season_name(self.season)
        );
        let header = div()
            .p(px(24.))
            .border_b_1()
            .border_color(alpha(theme::white(), 0.08))
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(30.))
                    .font_weight(theme::SEMIBOLD)
                    .child("Episodes"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(12.))
                    .text_color(theme::zinc_400())
                    .child(count),
            )
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(tabs),
            );
        let rows = episodes.into_iter().map(|(index, video)| {
            self.episode_row(index, video)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_episode(Some(index), cx)))
        });
        let body = div().p(px(8.)).children(rows);
        rail("episodes", header, body, &self.episodes_scroll, window, cx)
    }

    fn episode_row(&self, index: usize, video: &Video) -> Stateful<Div> {
        const THUMBNAIL: (f32, f32) = (96., 54.);
        let progress = self.progress_for(&video.core.id).map(|row| &row.core);
        let watched = episode_watch_state(progress) == EpisodeWatchState::Watched;
        let fraction = if watched {
            1.
        } else {
            episode_progress(progress) as f32
        };
        let released = video.core.released.as_deref().map(display_date);
        let started = (!watched && fraction > 0.).then(|| format!("{:.0}%", fraction * 100.));
        let facts: Vec<_> = [started, released, video.runtime.clone()]
            .into_iter()
            .flatten()
            .collect();
        let thumbnail = div()
            .relative()
            .flex_none()
            .w(px(THUMBNAIL.0))
            .h(px(THUMBNAIL.1))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(theme::zinc_900())
            .children(
                video
                    .thumbnail
                    .clone()
                    .map(|url| artwork(url, THUMBNAIL).size_full().rounded(px(8.))),
            )
            .when(watched, |thumbnail| {
                thumbnail.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(theme::amber_400())
                        .child(icon("check", px(11.)).text_color(theme::zinc_950())),
                )
            })
            .when(fraction > 0., |thumbnail| {
                thumbnail.child(
                    progress_line(fraction, 2.)
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0(),
                )
            });
        div()
            .id(("episode", index))
            .flex()
            .gap(px(12.))
            .p(px(10.))
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|row| row.bg(alpha(theme::white(), 0.07)))
            .child(thumbnail)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(theme::MEDIUM)
                            .child(match video.core.episode {
                                Some(episode) => format!("{episode}. {}", video.title),
                                None => video.title.clone(),
                            }),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(11.))
                            .text_color(theme::zinc_400())
                            .child(facts.join("  ")),
                    ),
            )
    }

    fn sources(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let resume = self.resume_seconds();
        let title = self
            .video()
            .map_or(self.name(), |video| &video.title)
            .to_owned();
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
                        .on_click(cx.listener(|this, _, _, cx| this.choose_episode(None, cx))),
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
        let message = |text: &'static str| {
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
            .when(resume >= 1., |body| {
                let from = format!("Resume from {}", format_time(resume));
                body.child(div().flex().child(pill("resume", from, false)))
            });
        let body = match &self.streams {
            None => body.child(message("Finding sources…")),
            Some(streams) if streams.is_empty() => body.child(message("No sources found.")),
            Some(streams) => body.children(streams.iter().enumerate().map(|(index, candidate)| {
                self.source_row(index, candidate).when(
                    is_playable_stream_url(candidate.stream.url.as_deref()),
                    |row| {
                        row.hover(|row| row.bg(alpha(theme::white(), 0.065)))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.play(index, cx)))
                    },
                )
            })),
        };
        rail("sources", header, body, &self.sources_scroll, window, cx)
    }

    fn source_row(&self, index: usize, candidate: &StreamCandidate) -> Stateful<Div> {
        let stream = &candidate.stream;
        let addon = &candidate.addon_name;
        let title = stream
            .name
            .as_ref()
            .or(stream.title.as_ref())
            .unwrap_or(addon)
            .clone();
        let detail = stream
            .description
            .as_ref()
            .or(stream.title.as_ref())
            .cloned();
        let playable = is_playable_stream_url(stream.url.as_deref());
        div()
            .id(("source", index))
            .p(px(14.))
            .flex()
            .items_start()
            .gap(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(alpha(theme::white(), 0.08))
            .bg(alpha(theme::white(), 0.035))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(theme::SEMIBOLD)
                            .child(title),
                    )
                    .children(detail.map(|detail| {
                        div()
                            .mt(px(4.))
                            .text_size(px(12.))
                            .line_height(px(20.))
                            .text_color(theme::zinc_400())
                            .child(detail)
                    }))
                    .child(
                        div()
                            .mt(px(6.))
                            .text_size(px(11.))
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_400())
                            .child(addon.clone()),
                    ),
            )
            .child(if playable {
                div()
                    .size(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(theme::amber_400())
                    .child(icon("play", px(16.)).text_color(theme::zinc_950()))
            } else {
                div()
                    .text_size(px(11.))
                    .text_color(theme::zinc_500())
                    .child("Not supported yet")
            })
    }
}

impl Focusable for Details {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Details {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let backdrop = self
            .video()
            .and_then(|video| video.thumbnail.clone())
            .or_else(|| self.meta.as_ref().and_then(|meta| meta.background.clone()))
            .or_else(|| self.open.item.background.clone());
        let shade = |angle, strength, end| {
            div().absolute().inset_0().bg(linear_gradient(
                angle,
                linear_color_stop(alpha(theme::zinc_950(), strength), 0.),
                linear_color_stop(alpha(theme::zinc_950(), 0.), end),
            ))
        };
        let rail = if self.loading {
            div().into_any_element()
        } else if self.is_series() && self.episode.is_none() && self.open.video_id.is_none() {
            self.episodes(window, cx)
        } else {
            self.sources(window, cx)
        };
        div()
            .id("details")
            .key_context("Details")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Back, _, cx| this.back(cx)))
            .occlude()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(theme::zinc_950())
            .children(backdrop.map(|url| {
                artwork(url, (width, height))
                    .absolute()
                    .inset_0()
                    .size_full()
            }))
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
                            .flex_1()
                            .min_w_0()
                            .px(px(20.))
                            .pb(px(40.))
                            .flex()
                            .flex_col()
                            .justify_end()
                            .child(self.summary()),
                    )
                    .child(
                        div()
                            .w(px((width * 0.36).max(390.)))
                            .flex_none()
                            .child(rail),
                    ),
            )
            .child(
                icon_button("close-details", "chevron-left")
                    .absolute()
                    .top(px(20.))
                    .left(px(20.))
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            )
    }
}

/// The bordered column on the right. Its header stays while the body scrolls.
fn rail(
    id: &'static str,
    header: impl IntoElement,
    body: impl IntoElement,
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let body = div()
        .id(id)
        .overflow_y_scroll()
        .track_scroll(scroll)
        .child(body);
    div()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(16.))
        .border_1()
        .border_color(alpha(theme::white(), 0.1))
        .bg(alpha(theme::zinc_950(), 0.95))
        .child(header)
        .child(scrollbar((id, 0_usize), scroll, body, window, cx).flex_1())
        .into_any_element()
}

fn pill(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(theme::MEDIUM)
        .bg(if selected {
            theme::amber_400()
        } else {
            theme::zinc_800()
        })
        .text_color(if selected {
            theme::zinc_950()
        } else {
            theme::zinc_100()
        })
        .child(label.into())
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
