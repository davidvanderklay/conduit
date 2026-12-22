//! The player page: mpv below, controls on top.

use crate::{
    api::Subtitle,
    episodes::{EpisodeList, Picked},
    languages::{self, Candidate, Choices, Languages, Pick},
    queue::{Queue, QueueItem, UpNext},
    queue_panel::{self, QueueEvent, QueuePanel, queue_icon},
    scrollbar::scrollbar,
    skip::{self, Segment, Skip, SkipButton},
    theme::{self, alpha, icon},
    up_next::{Prompt, PromptEvent},
    video::{Player, Snapshot, Source, Track, TrackKind},
};
use conduit_core::{
    language,
    media::{AudioTrackInfo, audio_track_display},
};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, HitboxBehavior,
    IntoElement, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Render, ScrollHandle, SharedString, Task, Window, WindowBackgroundAppearance, actions, canvas,
    div, linear_color_stop, linear_gradient, prelude::*, px, relative,
};
use std::time::Duration;

actions!(
    player,
    [
        TogglePlayback,
        SeekBack,
        SeekForward,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        ToggleFullscreen,
        ToggleSubtitles,
        Back
    ]
);

pub fn bind_keys(cx: &mut App) {
    // The same shortcuts as apps/web/src/lib/player-shortcuts.ts.
    let context = Some("Player");
    cx.bind_keys([
        KeyBinding::new("space", TogglePlayback, context),
        KeyBinding::new("k", TogglePlayback, context),
        KeyBinding::new("left", SeekBack, context),
        KeyBinding::new("right", SeekForward, context),
        KeyBinding::new("up", VolumeUp, context),
        KeyBinding::new("down", VolumeDown, context),
        KeyBinding::new("m", ToggleMute, context),
        KeyBinding::new("f", ToggleFullscreen, context),
        KeyBinding::new("c", ToggleSubtitles, context),
        KeyBinding::new("escape", Back, context),
    ]);
}

const HIDE_CONTROLS_AFTER: Duration = Duration::from_millis(2800);

pub enum PlayerEvent {
    /// Sent whenever mpv reports a new state, about four times a second.
    Progress(Progress),
    /// Play what is up next.
    Next,
    PlayQueued(QueueItem),
    Closed,
}

/// What the player of a signed-in title offers besides the video.
pub struct Extras {
    pub queue: Entity<Queue>,
    /// Only series have one.
    pub episodes: Option<Entity<EpisodeList>>,
}

/// The drawer on the right edge.
struct Drawer {
    queue: Entity<Queue>,
    panel: Entity<QueuePanel>,
    episodes: Option<Entity<EpisodeList>>,
    open: DrawerOpen,
}

#[derive(Clone, Copy, PartialEq)]
enum DrawerOpen {
    Closed,
    /// The episodes, and the queue beside them when it is not empty.
    Episodes,
    /// Always with the queue.
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Audio,
    Subtitles,
}

/// A row in the audio or subtitle menu.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    /// None turns subtitles off.
    Track(Option<i64>),
    Addon(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Seek,
    Volume,
}

struct AddonSubtitle {
    url: String,
    lang: String,
    /// The language, with a number when there are several: "English 2".
    name: String,
}

pub struct PlayerView {
    focus: FocusHandle,
    title: SharedString,
    player: Option<Player>,
    snapshot: Snapshot,
    error: Option<SharedString>,
    controls: bool,
    hide_controls: Option<Task<()>>,
    menu: Option<Menu>,
    menu_scroll: ScrollHandle,
    dragging: Option<Slider>,
    /// Where the seek bar is held during a drag.
    seek_target: Option<f64>,
    muted_volume: f64,
    /// Offered by add-ons. Each one is downloaded only when picked.
    addon_subtitles: Vec<AddonSubtitle>,
    /// The latest pick from `addon_subtitles`, as request number and URL.
    picked_subtitle: Option<(u64, String)>,
    subtitle_requests: u64,
    /// The key this title's languages are remembered under.
    title_key: Option<String>,
    languages: Languages,
    /// Whether the audio and subtitles still have to be chosen automatically.
    choose_audio: bool,
    choose_subtitle: bool,
    /// Add-ons have answered, so waiting for a better subtitle is over.
    addons_ready: bool,
    /// Updates that reported a duration but no embedded subtitles.
    updates_without_subtitles: u32,
    updates: Option<Task<()>>,
    prompt: Entity<Prompt>,
    /// Known once the server has answered, and only for some episodes.
    segments: Vec<Segment>,
    skip_button: Entity<SkipButton>,
    drawer: Option<Drawer>,
    /// Another video was asked for, and this one waits to be replaced.
    leaving: bool,
}

impl EventEmitter<PlayerEvent> for PlayerView {}

/// Closing the window drops the view without calling `PlayerView::close`.
impl Drop for PlayerView {
    fn drop(&mut self) {
        if let Some(player) = self.player.take() {
            player.close();
        }
    }
}

impl PlayerView {
    pub fn new(
        mut source: Source,
        title: Option<(String, Extras)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (title_key, extras) = title.unzip();
        let drawer = extras.map(|extras| Drawer::new(extras, window, cx));
        let prompt = cx.new(|_| Prompt::default());
        cx.subscribe_in(&prompt, window, |this, _, event, _, cx| match event {
            PromptEvent::WatchNow => this.go_next(cx),
            PromptEvent::Dismissed => this.show_controls(cx),
        })
        .detach();
        let skip_button = cx.new(|_| SkipButton::default());
        cx.subscribe(&skip_button, |this, _, Skip(end), cx| {
            this.seek_to(*end, cx)
        })
        .detach();
        let languages = languages::for_title(Languages::default(), title_key.as_deref());
        source.audio_language = Some(languages.audio.clone());
        // Lets the video below the window through.
        window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        let (player, error) = match Player::open(&source, window) {
            Ok(player) => (Some(player), None),
            Err(error) => (None, Some(format!("{error:#}").into())),
        };
        let updates = player.as_ref().map(|player| {
            let changes = player.changes();
            cx.spawn_in(window, async move |this, cx| {
                while changes.recv().await.is_ok() {
                    if this
                        .update_in(cx, |this, window, cx| this.refresh(window, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            })
        });
        Self {
            focus,
            title: source.title.into(),
            player,
            snapshot: Snapshot::default(),
            error,
            controls: true,
            hide_controls: None,
            menu: None,
            menu_scroll: ScrollHandle::new(),
            dragging: None,
            seek_target: None,
            muted_volume: 100.0,
            addon_subtitles: Vec::new(),
            picked_subtitle: None,
            subtitle_requests: 0,
            // A file played on its own has no add-ons.
            addons_ready: title_key.is_none(),
            title_key,
            languages,
            choose_audio: true,
            choose_subtitle: true,
            updates_without_subtitles: 0,
            updates,
            prompt,
            segments: Vec::new(),
            skip_button,
            drawer,
            leaving: false,
        }
    }

    pub fn volume(&self) -> f64 {
        self.snapshot.volume
    }

    pub fn set_up_next(&mut self, up_next: Option<UpNext>, cx: &mut Context<Self>) {
        self.prompt
            .update(cx, |prompt, cx| prompt.set_up_next(up_next, cx));
        cx.notify();
    }

    pub fn set_segments(&mut self, segments: Vec<Segment>, cx: &mut Context<Self>) {
        self.segments = segments;
        self.follow_playback(cx);
    }

    fn go_next(&mut self, cx: &mut Context<Self>) {
        if self.prompt.read(cx).up_next().is_some() {
            self.leave(PlayerEvent::Next, cx);
        }
    }

    /// Asks for another video, once. This one pauses until it is replaced.
    fn leave(&mut self, event: PlayerEvent, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.leaving, true) {
            return;
        }
        self.set("pause", "yes");
        self.set_drawer(DrawerOpen::Closed, cx);
        self.follow_playback(cx);
        cx.emit(event);
        cx.notify();
    }

    fn follow_playback(&mut self, cx: &mut Context<Self>) {
        let Snapshot {
            position, duration, ..
        } = self.snapshot;
        let free = self.snapshot.first_frame && !self.leaving && !self.drawer_open();
        let segment = skip::active(position, &self.segments).filter(|_| free);
        let controls = self.controls_shown();
        self.skip_button
            .update(cx, |button, cx| button.follow(segment, controls, cx));
        let due = free && skip::is_up_next_due(position, duration, &self.segments);
        let paused = self.snapshot.paused;
        self.prompt
            .update(cx, |prompt, cx| prompt.follow(due, paused, cx));
    }

    fn drawer_open(&self) -> bool {
        let drawer = self.drawer.as_ref();
        drawer.is_some_and(|drawer| drawer.open != DrawerOpen::Closed)
    }

    fn set_drawer(&mut self, open: DrawerOpen, cx: &mut Context<Self>) {
        let Some(drawer) = &mut self.drawer else {
            return;
        };
        if open != DrawerOpen::Closed
            && drawer.open == DrawerOpen::Closed
            && let Some(episodes) = &drawer.episodes
        {
            episodes.update(cx, |list, cx| list.show_current(cx));
        }
        drawer.open = open;
        self.menu = None;
        cx.notify();
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = &self.player else { return };
        let next = player.snapshot();
        let started = next.first_frame && !self.snapshot.first_frame;
        // Position alone does not matter while the controls are hidden, so
        // GPUI stays idle and only the video surface updates.
        let visible_change = self.controls_shown()
            || started
            || next.paused != self.snapshot.paused
            || next.buffering != self.snapshot.buffering
            || next.error != self.snapshot.error;
        self.snapshot = next;
        if let Some(error) = &self.snapshot.error {
            self.error = Some(error.clone().into());
        }
        cx.emit(PlayerEvent::Progress(Progress {
            position: self.snapshot.position,
            duration: self.snapshot.duration,
            paused: self.snapshot.paused,
        }));
        if self.snapshot.ended && !self.leaving {
            let prompt = self.prompt.read(cx);
            if prompt.up_next().is_none() || prompt.dismissed() {
                return self.close(window, cx);
            }
            return self.go_next(cx);
        }
        self.follow_playback(cx);
        self.choose_automatically(cx);
        if started {
            self.show_controls(cx);
        }
        if visible_change {
            cx.notify();
        }
    }

    fn controls_shown(&self) -> bool {
        self.controls
            || self.snapshot.paused
            || !self.snapshot.first_frame
            || self.menu.is_some()
            || self.drawer_open()
            || self.dragging.is_some()
    }

    fn show_controls(&mut self, cx: &mut Context<Self>) {
        if !self.controls {
            self.controls = true;
            cx.notify();
        }
        self.hide_controls = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_CONTROLS_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                this.controls = false;
                cx.notify();
            });
        }));
    }

    /// Lists subtitles from add-ons in the menu, sorted by language.
    pub fn offer_subtitles(&mut self, subtitles: Vec<Subtitle>, cx: &mut Context<Self>) {
        self.addon_subtitles = name_subtitles(subtitles);
        self.addons_ready = true;
        self.choose_automatically(cx);
        cx.notify();
    }

    /// Picks the audio and subtitles in the title's languages, once each.
    fn choose_automatically(&mut self, cx: &mut Context<Self>) {
        if self.snapshot.duration <= 0. {
            return;
        }
        let tracks = &self.snapshot.tracks;
        if self.choose_audio
            && let Some(track) = tracks.iter().find(|track| {
                track.kind == TrackKind::Audio
                    && languages::matches(
                        &self.languages.audio,
                        track.lang.as_deref(),
                        track.title.as_deref(),
                    )
            })
        {
            self.choose_audio = false;
            if !track.selected {
                self.select_track(TrackKind::Audio, Some(track.id), cx);
            }
        }
        if !self.choose_subtitle {
            return;
        }
        let embedded = self
            .snapshot
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Sub && !track.external)
            .map(|track| Candidate {
                track: Choice::Track(Some(track.id)),
                language: track.lang.clone(),
                title: track.title.clone(),
                embedded: true,
                forced: track.forced,
            });
        let addons = self.addon_subtitles.iter().map(|subtitle| Candidate {
            track: Choice::Addon(subtitle.url.clone()),
            language: Some(subtitle.lang.clone()),
            title: Some(subtitle.name.clone()),
            embedded: false,
            forced: false,
        });
        let candidates: Vec<_> = embedded.chain(addons).collect();
        if !candidates.iter().any(|candidate| candidate.embedded) {
            // Some files report their subtitles a moment after the duration.
            self.updates_without_subtitles += 1;
            if self.updates_without_subtitles < 2 {
                return;
            }
        }
        match languages::preferred_subtitle(candidates, &self.languages, self.addons_ready) {
            Pick::Wait => return,
            Pick::Off => {}
            Pick::Track(choice) => self.apply(TrackKind::Sub, &choice, cx),
        }
        self.choose_subtitle = false;
    }

    /// A pick in the menu. The title keeps its language from now on.
    fn choose(&mut self, kind: TrackKind, choice: &Choice, cx: &mut Context<Self>) {
        let remembered = match choice {
            Choice::Track(None) => Choices::subtitles_off(),
            Choice::Track(Some(id)) => {
                let mut tracks = self.snapshot.tracks.iter();
                let track = tracks.find(|track| track.kind == kind && track.id == *id);
                let (lang, title) = track.map_or((None, None), |track| {
                    (track.lang.as_deref(), track.title.as_deref())
                });
                if kind == TrackKind::Audio {
                    Choices::audio(lang, title)
                } else {
                    Choices::subtitles(lang, title)
                }
            }
            Choice::Addon(url) => {
                let subtitle = self.addon_subtitles.iter().find(|item| item.url == *url);
                Choices::subtitles(subtitle.map(|item| item.lang.as_str()), None)
            }
        };
        if let Some(key) = &self.title_key {
            languages::remember(key, remembered);
            cx.background_executor()
                .spawn(async { languages::save() })
                .detach();
        }
        if kind == TrackKind::Audio {
            self.choose_audio = false;
        } else {
            self.choose_subtitle = false;
        }
        self.apply(kind, choice, cx);
    }

    fn apply(&mut self, kind: TrackKind, choice: &Choice, cx: &mut Context<Self>) {
        match choice {
            Choice::Track(id) => self.select_track(kind, *id, cx),
            Choice::Addon(url) => self.pick_addon_subtitle(url, cx),
        }
    }

    fn pick_addon_subtitle(&mut self, url: &str, cx: &mut Context<Self>) {
        let loaded = self
            .snapshot
            .tracks
            .iter()
            .find(|track| track.external_filename.as_deref() == Some(url));
        if let Some(id) = loaded.map(|track| track.id) {
            return self.select_track(TrackKind::Sub, Some(id), cx);
        }
        self.cancel_picked_subtitle();
        let subtitle = self.addon_subtitles.iter().find(|item| item.url == url);
        if let (Some(player), Some(subtitle)) = (&self.player, subtitle) {
            self.subtitle_requests += 1;
            player.add_subtitle(self.subtitle_requests, url, &subtitle.name, &subtitle.lang);
            self.picked_subtitle = Some((self.subtitle_requests, url.to_owned()));
        }
        cx.notify();
    }

    fn cancel_picked_subtitle(&mut self) {
        if let (Some(player), Some((request, _))) = (&self.player, self.picked_subtitle.take()) {
            player.cancel_subtitle(request);
        }
    }

    fn command(&self, name: &str, args: &[&str]) {
        if let Some(player) = &self.player {
            player.command(name, args);
        }
    }

    fn set(&self, property: &str, value: &str) {
        self.command("set", &[property, value]);
    }

    fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        self.set("pause", if self.snapshot.paused { "no" } else { "yes" });
        self.show_controls(cx);
    }

    fn seek_by(&mut self, seconds: i32, cx: &mut Context<Self>) {
        self.command("seek", &[&seconds.to_string(), "relative+exact"]);
        self.show_controls(cx);
    }

    fn seek_to(&mut self, position: f64, cx: &mut Context<Self>) {
        self.command("seek", &[&format!("{position:.2}"), "absolute+exact"]);
        self.show_controls(cx);
    }

    fn set_volume(&mut self, volume: f64, cx: &mut Context<Self>) {
        self.snapshot.volume = volume.clamp(0.0, 100.0).round();
        self.set("volume", &self.snapshot.volume.to_string());
        self.show_controls(cx);
        cx.notify();
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.snapshot.volume == 0.0 {
            self.set_volume(self.muted_volume, cx);
        } else {
            self.muted_volume = self.snapshot.volume;
            self.set_volume(0.0, cx);
        }
    }

    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = (self.menu != Some(menu)).then_some(menu);
        self.menu_scroll = ScrollHandle::new();
        self.show_controls(cx);
        cx.notify();
    }

    fn select_track(&mut self, kind: TrackKind, id: Option<i64>, cx: &mut Context<Self>) {
        let property = if kind == TrackKind::Audio {
            "aid"
        } else {
            self.cancel_picked_subtitle();
            "sid"
        };
        self.set(property, &id.map_or("no".into(), |id| id.to_string()));
        for track in self
            .snapshot
            .tracks
            .iter_mut()
            .filter(|track| track.kind == kind)
        {
            track.selected = Some(track.id) == id;
        }
        cx.notify();
    }

    /// Ends playback but leaves the window as it is, for the next video.
    pub fn stop(&mut self) {
        self.updates = None;
        if let Some(player) = self.player.take() {
            player.close();
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop();
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        cx.emit(PlayerEvent::Closed);
    }

    fn drag(&mut self, slider: Slider, fraction: f32, done: bool, cx: &mut Context<Self>) {
        self.dragging = (!done).then_some(slider);
        match slider {
            Slider::Volume => self.set_volume(f64::from(fraction) * 100.0, cx),
            Slider::Seek => {
                let target = f64::from(fraction) * self.snapshot.duration;
                self.seek_target = (!done).then_some(target);
                if done {
                    self.snapshot.position = target;
                    self.seek_to(target, cx);
                }
                self.show_controls(cx);
                cx.notify();
            }
        }
    }

    /// A track with a filled part and a thumb. Dragging continues outside it.
    fn slider(
        &self,
        slider: Slider,
        fraction: f32,
        (track, thumb): (f32, f32),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.entity();
        let dragging = self.dragging == Some(slider);
        let fraction = fraction.clamp(0., 1.);
        div()
            .relative()
            .w_full()
            .h(px(thumb))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .w_full()
                    .h(px(track))
                    .rounded_full()
                    .bg(alpha(theme::white(), 0.28))
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(theme::amber_400()),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(fraction))
                    .ml(px(-thumb * fraction))
                    .size(px(thumb))
                    .rounded_full()
                    .border_2()
                    .border_color(theme::zinc_900())
                    .bg(theme::amber_400()),
            )
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds: Bounds<Pixels>, hitbox, window, _| {
                        let at = move |x: Pixels| {
                            ((x - bounds.origin.x) / bounds.size.width).clamp(0., 1.)
                        };
                        let view = this.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase.bubble()
                                && event.button == MouseButton::Left
                                && hitbox.is_hovered(window)
                            {
                                cx.stop_propagation();
                                view.update(cx, |view, cx| {
                                    view.drag(slider, at(event.position.x), false, cx)
                                });
                            }
                        });
                        if !dragging {
                            return;
                        }
                        let view = this.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase.capture() {
                                view.update(cx, |view, cx| {
                                    view.drag(slider, at(event.position.x), false, cx)
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase.capture() {
                                this.update(cx, |view, cx| {
                                    view.drag(slider, at(event.position.x), true, cx)
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }

    fn top_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let fullscreen = if window.is_fullscreen() {
            "minimize"
        } else {
            "maximize"
        };
        let heading = div()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .text_size(px(18.))
                    .line_height(px(28.))
                    .font_weight(theme::SEMIBOLD)
                    .text_color(theme::white())
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(theme::zinc_300())
                    .child(describe(&self.snapshot)),
            );
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .px(px(20.))
            .pt(px(16.))
            .flex()
            .items_start()
            .justify_between()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        control("chevron-left", false)
                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    )
                    .child(heading),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(self.drawer.as_ref().map(|drawer| {
                        let count = drawer.queue.read(cx).items().len();
                        control_with("queue", false, queue_icon(count, 20., theme::zinc_100()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let open = if this.drawer_open() {
                                    DrawerOpen::Closed
                                } else {
                                    DrawerOpen::Queue
                                };
                                this.set_drawer(open, cx);
                            }))
                    }))
                    .child(
                        control(fullscreen, false)
                            .on_click(|_, window, _| window.toggle_fullscreen()),
                    ),
            )
    }

    /// The drawer, or the handle that opens it. Movies have no handle.
    fn drawer_view(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drawer = self.drawer.as_ref()?;
        let open = drawer.open != DrawerOpen::Closed;
        if !open && (drawer.episodes.is_none() || !self.controls_shown()) {
            return None;
        }
        let surface = alpha(theme::zinc_950(), 0.95);
        let handle = div()
            .id("drawer-handle")
            .occlude()
            .flex_none()
            .w(px(44.))
            .h(px(112.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_l(px(44.))
            .border_1()
            .border_r_0()
            .border_color(alpha(theme::white(), 0.1))
            .bg(surface)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let open = if open {
                    DrawerOpen::Closed
                } else {
                    DrawerOpen::Episodes
                };
                this.set_drawer(open, cx);
            }))
            .child(
                icon(
                    if open {
                        "chevron-right"
                    } else {
                        "chevron-left"
                    },
                    px(26.),
                )
                .text_color(theme::zinc_300()),
            );
        let place = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .flex()
            .items_center();
        if !open {
            return Some(place.child(handle).into_any_element());
        }
        let width = f32::from(window.viewport_size().width);
        let series = drawer.episodes.is_some();
        let queue_shown = drawer.open == DrawerOpen::Queue
            || !series
            || !drawer.queue.read(cx).items().is_empty();
        let column = |width: f32| {
            div()
                .w(px(width))
                .h_full()
                .flex_none()
                .border_l_1()
                .border_color(alpha(theme::white(), 0.1))
                .bg(surface)
        };
        let columns = div()
            .id("drawer")
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .h_full()
            .flex()
            .when(queue_shown, |columns| {
                let width = if series {
                    192.
                } else {
                    (width * 0.8).min(360.)
                };
                columns.child(column(width).child(drawer.panel.clone()))
            })
            .children(drawer.episodes.clone().map(|episodes| {
                let width = (width * 0.3).clamp(288., 576.).min(width * 0.8);
                column(width).child(episodes)
            }));
        Some(place.child(handle).child(columns).into_any_element())
    }

    fn bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Snapshot {
            duration,
            volume,
            paused,
            ..
        } = self.snapshot;
        let up_next = self.prompt.read(cx).up_next().is_some();
        let position = self.seek_target.unwrap_or(self.snapshot.position);
        let progress = if duration > 0. {
            (position / duration) as f32
        } else {
            0.
        };
        let time = |seconds: f64| {
            div()
                .min_w(px(64.))
                .text_size(px(18.))
                .text_color(theme::zinc_200())
                .child(format_time(seconds))
        };
        let menu_button = |name, menu| {
            control(name, true)
                .when(self.menu == Some(menu), |button| {
                    button.bg(alpha(theme::white(), 0.25))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(menu, cx)))
        };
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                control(if paused { "play" } else { "pause" }, true)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx))),
            )
            .when(up_next, |buttons| {
                buttons.child(
                    control("skip-forward", true)
                        .on_click(cx.listener(|this, _, _, cx| this.go_next(cx))),
                )
            })
            .child(
                control(if volume == 0. { "volume-x" } else { "volume-2" }, true)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
            )
            .child(div().flex_1())
            .child(menu_button("languages", Menu::Audio))
            .child(menu_button("captions", Menu::Subtitles));
        let volume_slider = self.slider(Slider::Volume, (volume / 100.) as f32, (4., 13.), cx);
        let seek_slider = self.slider(Slider::Seek, progress, (7., 19.), cx);
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .px(px(20.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(time(position).text_right())
                    .child(div().flex_1().child(seek_slider))
                    .child(time(duration)),
            )
            .child(
                div().relative().child(buttons).child(
                    div()
                        .absolute()
                        .left(px(if up_next { 186. } else { 124. }))
                        .top(px(18.))
                        .w(px(128.))
                        .child(volume_slider),
                ),
            )
    }

    fn track_menu(
        &self,
        menu: Menu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (title, kind) = match menu {
            Menu::Audio => ("Audio", TrackKind::Audio),
            Menu::Subtitles => ("Subtitles", TrackKind::Sub),
        };
        let tracks: Vec<&Track> = self
            .snapshot
            .tracks
            .iter()
            .filter(|track| track.kind == kind)
            .collect();
        // Loaded add-on subtitles keep their place in the add-on list.
        let (loaded, tracks): (Vec<_>, Vec<_>) =
            tracks.into_iter().partition(|track| track.external);
        let row = |choice: Choice, selected: bool, name: String, detail: String| {
            let muted = if selected {
                theme::zinc_800()
            } else {
                theme::zinc_400()
            };
            div()
                .id(SharedString::from(format!("{choice:?}")))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(theme::zinc_300())
                .when(!selected, |row| row.hover(|row| row.bg(theme::zinc_800())))
                .when(selected, |row| {
                    row.bg(theme::amber_400()).text_color(theme::zinc_950())
                })
                .on_click(cx.listener(move |this, _, _, cx| this.choose(kind, &choice, cx)))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(theme::MEDIUM)
                        .child(name),
                )
                .when(!detail.is_empty(), |row| {
                    let detail = div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(muted)
                        .child(detail);
                    row.child(detail)
                })
        };
        let rows = div()
            .id("track-list")
            .overflow_y_scroll()
            .track_scroll(&self.menu_scroll)
            .p(px(8.))
            .child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .pb(px(8.))
                    .text_size(px(14.))
                    .font_weight(theme::SEMIBOLD)
                    .child(title),
            )
            .when(menu == Menu::Subtitles, |menu| {
                let off = !tracks.iter().chain(&loaded).any(|track| track.selected);
                menu.child(row(Choice::Track(None), off, "Off".into(), String::new()))
            })
            .children(tracks.iter().map(|track| {
                let (name, detail) = track_label(track);
                row(Choice::Track(Some(track.id)), track.selected, name, detail)
            }))
            .when(menu == Menu::Subtitles, |menu| {
                menu.children(self.addon_subtitles.iter().map(|subtitle| {
                    let selected = loaded.iter().any(|track| {
                        track.selected && track.external_filename.as_ref() == Some(&subtitle.url)
                    });
                    let detail = match &self.picked_subtitle {
                        Some((request, url)) if *url == subtitle.url && !selected => {
                            if self.snapshot.failed_subtitle == Some(*request) {
                                "Could not be loaded"
                            } else {
                                "Loading…"
                            }
                        }
                        _ => "Add-on",
                    };
                    let choice = Choice::Addon(subtitle.url.clone());
                    row(choice, selected, subtitle.name.clone(), detail.into())
                }))
            });
        div()
            .id("track-menu")
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .absolute()
            .right(px(20.))
            .bottom(px(112.))
            .w(px(384.))
            .max_h(relative(0.7))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(12.))
            .border_1()
            .border_color(alpha(theme::white(), 0.1))
            .bg(alpha(theme::zinc_950(), 0.95))
            .shadow_2xl()
            .child(scrollbar(
                "track-scrollbar",
                &self.menu_scroll,
                rows,
                window,
                cx,
            ))
    }

    /// What covers the video: an error, the loading page or the spinner.
    fn message(&self) -> Option<AnyElement> {
        let page = || {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
        };
        let heading = |text: SharedString| {
            div()
                .text_size(px(20.))
                .font_weight(theme::SEMIBOLD)
                .child(text)
        };
        if let Some(error) = &self.error {
            let detail = div()
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child(error.clone());
            return Some(
                page()
                    .flex_col()
                    .gap(px(8.))
                    .bg(theme::black())
                    .child(heading("This source could not be played".into()))
                    .child(detail)
                    .into_any_element(),
            );
        }
        if !self.snapshot.first_frame {
            let title = heading(self.title.clone());
            return Some(page().bg(theme::black()).child(title).into_any_element());
        }
        (self.snapshot.buffering || self.leaving).then(|| {
            page()
                .bg(alpha(theme::black(), 0.55))
                .child(theme::spinner(48., theme::white()))
                .into_any_element()
        })
    }
}

impl Focusable for PlayerView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        // GPUI gradients have two stops, so these fall off faster than the
        // three-stop web ones.
        let scrim = |angle, strength| {
            linear_gradient(
                angle,
                linear_color_stop(alpha(theme::black(), strength), 0.),
                linear_color_stop(alpha(theme::black(), 0.), 1.),
            )
        };
        div()
            .id("player")
            .key_context("Player")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| this.toggle_playback(cx)))
            .on_action(cx.listener(|this, _: &SeekBack, _, cx| this.seek_by(-10, cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| this.seek_by(10, cx)))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| {
                this.set_volume(this.snapshot.volume + 5., cx)
            }))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| {
                this.set_volume(this.snapshot.volume - 5., cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| this.toggle_mute(cx)))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
            .on_action(
                cx.listener(|this, _: &ToggleSubtitles, _, cx| {
                    this.toggle_menu(Menu::Subtitles, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                if this.menu.take().is_some() {
                    cx.notify();
                } else if this.drawer_open() {
                    this.set_drawer(DrawerOpen::Closed, cx);
                } else if window.is_fullscreen() {
                    window.toggle_fullscreen();
                } else {
                    this.close(window, cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.show_controls(cx)))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.menu.take().is_some() {
                    cx.notify();
                } else if this.drawer_open() {
                    this.set_drawer(DrawerOpen::Closed, cx);
                } else {
                    this.toggle_playback(cx);
                }
            }))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if let Some(player) = &this.read(cx).player {
                            player.place(bounds, window);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(self.message())
            .when(self.controls_shown(), |page| {
                let edge = || div().absolute().left_0().right_0().h(px(176.));
                page.child(edge().top_0().bg(scrim(180., 0.85)))
                    .child(edge().bottom_0().bg(scrim(0., 0.95)))
                    .child(self.top_bar(window, cx))
                    .child(self.bottom_bar(cx))
            })
            .children(self.menu.map(|menu| self.track_menu(menu, window, cx)))
            .when(!self.drawer_open(), |page| {
                let corner = || div().absolute().bottom(px(144.));
                page.child(corner().left(px(24.)).child(self.skip_button.clone()))
                    .child(corner().right(px(24.)).child(self.prompt.clone()))
            })
            .children(self.drawer_view(window, cx))
    }
}

impl Drawer {
    fn new(extras: Extras, window: &mut Window, cx: &mut Context<PlayerView>) -> Self {
        let Extras { queue, episodes } = extras;
        let style = if episodes.is_some() {
            queue_panel::Style::Compact
        } else {
            queue_panel::Style::Wide
        };
        let panel = cx.new(|cx| QueuePanel::new(queue.clone(), style, cx));
        cx.subscribe(&panel, |this, _, event, cx| match event {
            QueueEvent::Play(item) => this.leave(PlayerEvent::PlayQueued(item.clone()), cx),
            QueueEvent::Close => this.set_drawer(DrawerOpen::Closed, cx),
        })
        .detach();
        // The title's page lists the sources of an episode picked here.
        if let Some(episodes) = &episodes {
            cx.subscribe_in(episodes, window, |this, _, _: &Picked, window, cx| {
                this.close(window, cx)
            })
            .detach();
        }
        Self {
            queue,
            panel,
            episodes,
            open: DrawerOpen::Closed,
        }
    }
}

/// A square icon button over the video.
fn control(name: &'static str, large: bool) -> gpui::Stateful<gpui::Div> {
    let glyph = icon(name, px(if large { 27. } else { 20. }));
    control_with(name, large, glyph.text_color(theme::zinc_100()))
}

fn control_with(
    name: &'static str,
    large: bool,
    glyph: impl IntoElement,
) -> gpui::Stateful<gpui::Div> {
    let size = if large { 50. } else { 40. };
    div()
        .id(name)
        .occlude()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(alpha(theme::black(), 0.4))
        .cursor_pointer()
        .hover(|button| button.bg(alpha(theme::white(), 0.15)))
        .child(glyph)
}

/// The name and detail line of a track in the audio and subtitle menus.
fn track_label(track: &Track) -> (String, String) {
    let title = track.title.clone().unwrap_or_default();
    let language = language_name(track.lang.as_deref(), track.title.as_deref());
    let fallback = format!("Track {}", track.id);
    if track.kind == TrackKind::Audio {
        let info = AudioTrackInfo {
            title,
            language_name: language.unwrap_or_default(),
            codec: track.codec.clone(),
            channels: None,
            channel_count: track.demux_channel_count,
            sample_rate: track.demux_samplerate,
            bitrate: track.demux_bitrate,
        };
        let display = audio_track_display(&info, &fallback);
        return (display.primary, display.secondary);
    }
    let name = [title, language.unwrap_or_default(), fallback]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default();
    let detail = [
        track.codec.as_ref().map(|codec| codec.to_uppercase()),
        track.lang.clone(),
    ]
    .into_iter()
    .flatten()
    .chain(["Embedded".to_owned()])
    .collect::<Vec<_>>()
    .join(" · ");
    (name, detail)
}

/// Sorts by language and numbers the ones that share a language.
fn name_subtitles(subtitles: Vec<Subtitle>) -> Vec<AddonSubtitle> {
    let mut named: Vec<AddonSubtitle> = subtitles
        .into_iter()
        .map(|Subtitle { url, lang }| AddonSubtitle {
            name: language_name(Some(&lang), None).unwrap_or_else(|| match lang.as_str() {
                "" => "Unknown language".into(),
                lang => lang.into(),
            }),
            url,
            lang,
        })
        .collect();
    named.sort_by(|a, b| a.name.cmp(&b.name));
    let mut previous = (String::new(), 0);
    for subtitle in &mut named {
        if subtitle.name != previous.0 {
            previous = (subtitle.name.clone(), 0);
        }
        previous.1 += 1;
        if previous.1 > 1 {
            subtitle.name = format!("{} {}", subtitle.name, previous.1);
        }
    }
    named
}

fn language_name(lang: Option<&str>, title: Option<&str>) -> Option<String> {
    let code = language::track_language_code(lang, title)?;
    let known = language::playback_languages()
        .iter()
        .find(|language| language.code == code);
    Some(known.map_or(code, |language| language.name.to_owned()))
}

fn describe(snapshot: &Snapshot) -> String {
    let codecs = [&snapshot.video_codec, &snapshot.audio_codec]
        .into_iter()
        .flatten()
        .map(|codec| codec.to_uppercase())
        .collect::<Vec<_>>()
        .join(" / ");
    [
        Some("Direct Play".to_owned()),
        // mpv lists every name of a container: "mov,mp4,m4a,...".
        snapshot
            .container
            .as_ref()
            .and_then(|names| names.split(',').next())
            .map(str::to_uppercase),
        Some(codecs).filter(|codecs| !codecs.is_empty()),
        snapshot
            .hardware_decoder
            .as_ref()
            .map(|decoder| format!("Hardware ({decoder})")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

pub fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.) as u64;
    let (hours, minutes, seconds) = (total / 3600, total % 3600 / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitles_are_sorted_and_numbered_by_language() {
        let subtitles = ["spa", "eng", "", "spa"].map(|lang| Subtitle {
            url: String::new(),
            lang: lang.into(),
        });
        let names: Vec<_> = name_subtitles(subtitles.into())
            .into_iter()
            .map(|subtitle| subtitle.name)
            .collect();
        assert_eq!(
            names,
            ["English", "Spanish", "Spanish 2", "Unknown language"]
        );
    }
}
