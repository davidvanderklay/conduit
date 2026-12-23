//! The player page: mpv below, controls on top.

mod track_menu;

use crate::{
    api::Subtitle,
    episodes::{EpisodeList, Picked},
    images::FADE,
    languages::{self, Candidate, Choices, Languages, Pick},
    media_session::{MediaControlEvent, MediaSession, SeekDirection},
    opening::{self, Artwork},
    party::{Command, Party, PartyEvent, Playback},
    preferences::{self, Side},
    queue::{Queue, QueueItem, UpNext},
    queue_panel::{self, QueueEvent, QueuePanel, queue_icon},
    skip::{self, Segment, Skip, SkipButton},
    slider::{self, Look},
    sources::{EpisodeSource, SourceEvent, SourceList},
    theme::{self, alpha, icon},
    torrent::{self, Torrent},
    up_next::{self, Prompt, PromptEvent, Then},
    video::{Player, Scale, Snapshot, Source, TrackKind},
    zoom::{px, units},
};
use conduit_core::StreamCandidate;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyBinding, KeyDownEvent, Keystroke, MouseButton, PlatformInput, Render, Rgba,
    SharedString, Svg, Task, Window, WindowBackgroundAppearance, actions, canvas, div,
    linear_color_stop, linear_gradient, prelude::*,
};
use std::time::{Duration, Instant};
use track_menu::{AddonSubtitle, Menu, TrackMenus, name_subtitles, subtitle_name};

actions!(
    player,
    [
        TogglePlayback,
        SeekBack,
        SeekForward,
        SeekFarBack,
        SeekFarForward,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        ToggleFullscreen,
        ToggleSubtitles,
        SubtitleMenu,
        AudioMenu,
        Slower,
        Faster,
        PlayNext,
        Back
    ]
);

pub fn bind_keys(cx: &mut App) {
    // The same shortcuts as apps/web/src/lib/player-shortcuts.ts.
    // Typing in the drawer is not a shortcut.
    let context = Some("Player && !TextField");
    cx.bind_keys([
        KeyBinding::new("space", TogglePlayback, context),
        KeyBinding::new("k", TogglePlayback, context),
        KeyBinding::new("left", SeekBack, context),
        KeyBinding::new("right", SeekForward, context),
        KeyBinding::new("shift-left", SeekFarBack, context),
        KeyBinding::new("shift-right", SeekFarForward, context),
        KeyBinding::new("up", VolumeUp, context),
        KeyBinding::new("down", VolumeDown, context),
        KeyBinding::new("m", ToggleMute, context),
        KeyBinding::new("f", ToggleFullscreen, context),
        KeyBinding::new("c", ToggleSubtitles, context),
        KeyBinding::new("s", SubtitleMenu, context),
        KeyBinding::new("a", AudioMenu, context),
        KeyBinding::new("[", Slower, context),
        KeyBinding::new("]", Faster, context),
        KeyBinding::new("shift-n", PlayNext, context),
        KeyBinding::new("escape", Back, Some("Player")),
    ]);
}

/// How long the seek bar is held still before the video follows.
const PREVIEW_AFTER: Duration = Duration::from_millis(180);
const HIDE_CONTROLS_AFTER: Duration = Duration::from_millis(2800);
/// How long an automatic start may take, as in `stream-selection.ts` and
/// `desktop-player.tsx`.
const START_WITHIN: Duration = Duration::from_secs(8);
const START_TORRENT_WITHIN: Duration = Duration::from_secs(120);
/// The same for a switch to another source, as in `PlaybackEngine.kt`. mpv keeps
/// trying a server that accepts connections but never answers.
const SWITCH_WITHIN: Duration = Duration::from_secs(30);
/// Time for one or two frames before a video opens.
const BACKDROP_FIRST: Duration = Duration::from_millis(30);
/// Holding the mouse this long plays faster until it is let go.
const HOLD_AFTER: Duration = Duration::from_millis(450);
const HOLD_RATE: f64 = 2.;
const FLASH_FOR: Duration = Duration::from_millis(900);
const NOTICE_FOR: Duration = Duration::from_secs(3);
/// What the keyboard can set, and in which steps.
const RATES: std::ops::RangeInclusive<f64> = 0.25..=2.;
const RATE_STEP: f64 = 0.25;
const SEEK_SECONDS: i32 = 10;
/// How often a party's players compare notes, and how far apart they may be.
const PARTY_EVERY: Duration = Duration::from_secs(1);
const PARTY_DRIFT: f64 = 0.75;

pub enum PlayerEvent {
    /// Sent whenever mpv reports a new state, about four times a second.
    Progress(Progress),
    /// Play what is up next.
    Next,
    PlayQueued(QueueItem),
    /// Go on with another source for the same video.
    Switch(StreamCandidate),
    PlayEpisode(Box<EpisodeSource>),
    /// Open the party dialog.
    WatchTogether,
    /// A source with a fallback did not start. The loading page stays until
    /// the player is replaced or closed.
    Failed,
    Closed,
}

/// What the player of a signed-in title offers besides the video.
pub struct Extras {
    pub queue: Entity<Queue>,
    /// Only series have one.
    pub episodes: Option<Entity<EpisodeList>>,
    pub sources: Entity<SourceList>,
    pub artwork: Artwork,
    /// Nobody picked this source, so it may not take long to start.
    pub automatic: bool,
    /// Another source is tried when this one does not start.
    pub fallback: bool,
    pub party: Entity<Party>,
    pub video_id: String,
}

/// The party this device may be in, and the video being played.
struct Shared {
    party: Entity<Party>,
    video_id: String,
    _follow: Task<()>,
}

/// The drawer on the right edge.
struct Drawer {
    queue: Entity<Queue>,
    panel: Entity<QueuePanel>,
    episodes: Option<Entity<EpisodeList>>,
    sources: Entity<SourceList>,
    open: DrawerOpen,
}

#[derive(Clone, Copy, PartialEq)]
enum DrawerOpen {
    Closed,
    /// The episodes, and the queue beside them when it is not empty.
    Episodes,
    /// Always with the queue.
    Queue,
    /// Of the current video, or of an episode picked in the list.
    Sources,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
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

/// The mouse button on the video.
enum Hold {
    Up,
    /// Turns into `Fast` when the task ends.
    Down(#[expect(dead_code, reason = "dropping it cancels it")] Task<()>),
    /// Playing faster, with the speed to go back to.
    Fast(f64),
    /// It was held, so letting go is not a click.
    Released,
}

pub struct PlayerView {
    focus: FocusHandle,
    title: SharedString,
    artwork: Artwork,
    /// What mpv opened.
    url: String,
    player: Option<Player>,
    /// Where the video comes from when it is a torrent.
    torrent: Option<Torrent>,
    media_session: Option<(MediaSession, Task<()>)>,
    snapshot: Snapshot,
    /// When `snapshot` was taken.
    snapshot_at: Instant,
    error: Option<SharedString>,
    /// Runs out while an automatic start is still loading.
    start_limit: Option<Task<()>>,
    automatic: bool,
    fallback: bool,
    /// The last position that was played, or else where to start.
    reached: f64,
    controls: bool,
    hide_controls: Option<Task<()>>,
    /// Whether the last frame had the controls.
    controls_drawn: bool,
    /// How visible they were then, and when that was.
    controls_opacity: f32,
    controls_faded: Instant,
    menus: TrackMenus,
    dragging: Option<Slider>,
    /// Where the seek bar is held during a drag.
    seek_target: Option<f64>,
    /// Seeks once the bar is held still.
    preview: Option<Task<()>>,
    /// Whether the window was fullscreen before there was a player.
    pub was_fullscreen: bool,
    muted_volume: f64,
    scale: Scale,
    /// The time on the right counts down.
    remaining: bool,
    hold: Hold,
    /// Confirms what the keyboard did, for a moment.
    flash: Option<(SharedString, Task<()>)>,
    /// What the subtitle shortcut turns back on.
    last_subtitle: Option<Choice>,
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
    shared: Option<Shared>,
    /// Whether the host of a party decided the speed.
    led: bool,
    /// Another video was asked for, and this one waits to be replaced.
    leaving: bool,
}

impl EventEmitter<PlayerEvent> for PlayerView {}

fn toward(direction: SeekDirection, seconds: i32) -> i32 {
    match direction {
        SeekDirection::Forward => seconds,
        SeekDirection::Backward => -seconds,
    }
}

/// Closing the window drops the view without calling `PlayerView::close`.
impl Drop for PlayerView {
    fn drop(&mut self) {
        if let Some(player) = self.player.take() {
            player.close();
        }
    }
}

impl PlayerView {
    /// `start` has to follow. It can fail at once, which nobody would hear
    /// about before they have subscribed.
    pub fn new(
        source: &Source,
        title: Option<(String, Extras)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let preferences = preferences::get();
        let (title_key, extras) = title.unzip();
        let artwork = extras.as_ref().map(|extras| extras.artwork.clone());
        let automatic = extras.as_ref().is_some_and(|extras| extras.automatic);
        let fallback = extras.as_ref().is_some_and(|extras| extras.fallback);
        let shared = extras.as_ref().map(|extras| Shared::new(extras, cx));
        let drawer = extras.map(|extras| Drawer::new(extras, cx));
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
        let languages = languages::for_title(preferences.languages(), title_key.as_deref());
        let delay = title_key.as_deref().map_or(0, languages::subtitle_delay);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Whatever had the keyboard may close, such as the queue in the drawer.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();

        Self {
            focus,
            title: source.title.clone().into(),
            artwork: artwork.unwrap_or_default(),
            url: String::new(),
            player: None,
            torrent: None,
            media_session: None,
            snapshot: Snapshot {
                volume: source.volume.unwrap_or(preferences.volume.into()),
                rate: source.rate.unwrap_or(1.),
                ..Default::default()
            },
            snapshot_at: Instant::now(),
            error: None,
            start_limit: None,
            automatic,
            fallback,
            reached: source.start,
            controls: true,
            hide_controls: None,
            controls_drawn: true,
            controls_opacity: 1.,
            controls_faded: Instant::now(),
            menus: TrackMenus::new(delay),
            dragging: None,
            seek_target: None,
            preview: None,
            was_fullscreen: false,
            muted_volume: 100.0,
            scale: source.scale,
            remaining: false,
            hold: Hold::Up,
            flash: None,
            last_subtitle: None,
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
            updates: None,
            prompt,
            segments: Vec::new(),
            skip_button,
            drawer,
            shared,
            led: false,
            leaving: false,
        }
    }

    pub fn start(&mut self, mut source: Source, window: &mut Window, cx: &mut Context<Self>) {
        source.volume = Some(self.snapshot.volume);
        source.audio_language = Some(self.languages.audio.clone());
        source.subtitle_delay = self.menus.delay as f64 / 1000.;
        let torrent = torrent::is_magnet(&source.url);
        if self.automatic || self.fallback {
            let limit = match (torrent, self.automatic) {
                (true, _) => START_TORRENT_WITHIN,
                (false, true) => START_WITHIN,
                (false, false) => SWITCH_WITHIN,
            };
            self.start_limit = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(limit).await;
                let _ = this.update(cx, |this, cx| this.fail("It took too long.".into(), cx));
            }));
        }
        if torrent {
            self.open_torrent(source, window, cx);
        } else {
            // Nothing is drawn while a video opens, most of all while the
            // window turns transparent. The backdrop is there by then.
            self.updates = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(BACKDROP_FIRST).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.open(&source, window, cx);
                    cx.notify();
                });
            }));
        }
    }

    /// Shows what went wrong, unless another source can still be tried.
    fn fail(&mut self, error: SharedString, cx: &mut Context<Self>) {
        if self.fallback && !self.snapshot.first_frame {
            eprintln!("this source did not start: {error}");
            self.stop();
            cx.emit(PlayerEvent::Failed);
        } else {
            self.error = Some(error);
        }
        cx.notify();
    }

    fn open(&mut self, source: &Source, window: &mut Window, cx: &mut Context<Self>) {
        self.url = source.url.clone();
        // Lets the video below the window through.
        window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        match Player::open(source, window, cx) {
            Ok(player) => {
                let changes = player.changes();
                self.updates = Some(cx.spawn_in(window, async move |this, cx| {
                    while changes.recv().await.is_ok() {
                        if this
                            .update_in(cx, |this, window, cx| this.refresh(window, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
                self.player = Some(player);
                self.media_session = self.start_media_session(window, cx);
            }
            Err(error) => self.fail(format!("{error:#}").into(), cx),
        }
    }

    fn start_media_session(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(MediaSession, Task<()>)> {
        let poster = self.artwork.poster.clone();
        let (session, events) = MediaSession::new(&self.title, poster, window)?;
        let listen = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let handled = this.update_in(cx, |this, window, cx| {
                    this.media_event(event, window, cx);
                });
                if handled.is_err() {
                    break;
                }
            }
        });
        Some((session, listen))
    }

    fn media_event(
        &mut self,
        event: MediaControlEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.leaving || !self.snapshot.first_frame {
            return;
        }
        let paused = self.snapshot.paused;
        match event {
            MediaControlEvent::Play if paused => self.toggle_playback(cx),
            MediaControlEvent::Pause | MediaControlEvent::Stop if !paused => {
                self.toggle_playback(cx)
            }
            MediaControlEvent::Toggle => self.toggle_playback(cx),
            MediaControlEvent::Next => self.go_next(cx),
            MediaControlEvent::Seek(direction) => self.seek_by(toward(direction, SEEK_SECONDS), cx),
            MediaControlEvent::SeekBy(direction, by) => {
                self.seek_by(toward(direction, by.as_secs() as i32), cx)
            }
            MediaControlEvent::SetPosition(position) if !self.is_led(cx) => {
                self.seek_to(position.0.as_secs_f64(), cx)
            }
            MediaControlEvent::Raise => window.activate_window(),
            _ => {}
        }
    }

    /// Opens the video once enough of the torrent is there.
    fn open_torrent(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        let (torrent, address) = Torrent::start(&source.url);
        self.torrent = Some(torrent);
        self.updates = Some(cx.spawn_in(window, async move |this, cx| {
            let address = address.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match address {
                    Ok(url) => {
                        let volume = Some(this.snapshot.volume);
                        let source = Source {
                            url,
                            volume,
                            ..source
                        };
                        this.open(&source, window, cx);
                    }
                    Err(error) => this.fail(error.to_string().into(), cx),
                }
                cx.notify();
            });
        }));
    }

    /// The next video goes on with the same volume, speed and scale.
    pub fn hand_over(&self, source: &mut Source, cx: &App) {
        source.volume = Some(self.snapshot.volume);
        source.rate = (!self.is_led(cx)).then(|| self.chosen_rate());
        source.scale = self.scale;
    }

    /// Whether the source plays, as far as anyone can tell.
    pub fn works(&self) -> bool {
        self.snapshot.first_frame && self.error.is_none()
    }

    /// Where another source for this video goes on.
    pub fn reached(&self) -> f64 {
        if self.snapshot.first_frame {
            self.position()
        } else {
            self.reached
        }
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

    /// Asks for another video, once.
    fn leave(&mut self, event: PlayerEvent, cx: &mut Context<Self>) {
        if !self.leaving {
            self.wait_for_next(cx);
            cx.emit(event);
        }
    }

    /// Pauses this video until another one replaces it.
    pub fn wait_for_next(&mut self, cx: &mut Context<Self>) {
        self.leaving = true;
        self.set("pause", "yes");
        self.set_drawer(DrawerOpen::Closed, cx);
        self.follow_playback(cx);
        cx.notify();
    }

    /// Whether this is a guest, for whom nothing is skipped or started.
    fn is_guest(&self, cx: &App) -> bool {
        let shared = self.shared.as_ref();
        shared.is_some_and(|shared| shared.party.read(cx).is_guest())
    }

    /// Whether the host of a party decides what this video does.
    fn is_led(&self, cx: &App) -> bool {
        let shared = self.shared.as_ref();
        shared.is_some_and(|shared| shared.party.read(cx).is_led(&shared.video_id))
    }

    /// Tells guests what was just done here.
    fn command_party(&self, command: Command, cx: &mut Context<Self>) {
        if let Some(Shared {
            party, video_id, ..
        }) = &self.shared
        {
            party.update(cx, |party, _| party.command(video_id, command));
        }
    }

    /// Sends this playback to the party, or brings it in line with the host's.
    fn sync_party(&mut self, cx: &mut Context<Self>) {
        let led = self.is_led(cx);
        if std::mem::replace(&mut self.led, led) && !led {
            self.set_rate(1., cx);
        }
        let Some(shared) = &self.shared else { return };
        let Snapshot {
            duration,
            rate,
            paused,
            buffering,
            first_frame,
            ..
        } = self.snapshot;
        let ready = first_frame && !buffering && !self.leaving;
        let playback = Playback {
            position: self.position(),
            duration,
            playing: !paused && ready,
            rate,
        };
        let target = shared.party.update(cx, |party, _| {
            party.set_ready(ready);
            if first_frame && duration > 0. && !self.leaving {
                party.publish(&shared.video_id, playback);
            }
            party.target(&shared.video_id)
        });
        let Some(target) = target.filter(|_| ready) else {
            return;
        };
        if (playback.position - target.position).abs() > PARTY_DRIFT {
            self.command(
                "seek",
                &[&format!("{:.2}", target.position), "absolute+exact"],
            );
            self.snapshot.position = target.position;
            self.snapshot_at = Instant::now();
        }
        if paused == target.playing {
            self.set("pause", if target.playing { "no" } else { "yes" });
        }
        if (rate - target.rate).abs() > 0.001 {
            self.set("speed", &target.rate.to_string());
        }
    }

    fn follow_playback(&mut self, cx: &mut Context<Self>) {
        let Snapshot {
            position, duration, ..
        } = self.snapshot;
        let free =
            self.snapshot.first_frame && !self.leaving && !self.drawer_open() && !self.is_guest(cx);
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
        self.menus.close();
        cx.notify();
    }

    /// Lists the sources of the current video in the drawer.
    fn open_sources(&mut self, cx: &mut Context<Self>) {
        if let Some(drawer) = &self.drawer {
            let sources = &drawer.sources;
            sources.update(cx, |list, cx| list.show_current(false, cx));
        }
        self.set_drawer(DrawerOpen::Sources, cx);
    }

    /// Lists them below the title.
    fn toggle_source_menu(&mut self, cx: &mut Context<Self>) {
        let open = self.menus.open == Some(Menu::Sources);
        self.set_drawer(DrawerOpen::Closed, cx);
        if let Some(drawer) = self.drawer.as_ref().filter(|_| !open) {
            let sources = &drawer.sources;
            sources.update(cx, |list, cx| list.show_current(true, cx));
            self.toggle_menu(Menu::Sources, cx);
        }
    }

    fn source_event(&mut self, event: &SourceEvent, cx: &mut Context<Self>) {
        match event {
            SourceEvent::Back => self.set_drawer(DrawerOpen::Episodes, cx),
            SourceEvent::PlayEpisode(picked) => {
                self.leave(PlayerEvent::PlayEpisode(picked.clone()), cx);
            }
            SourceEvent::Switch(source) => {
                let drawer = self.drawer.as_ref();
                let current =
                    drawer.is_some_and(|drawer| drawer.sources.read(cx).is_current(source, cx));
                // Picking a source that failed tries it again.
                if current && self.error.is_none() {
                    self.set_drawer(DrawerOpen::Closed, cx);
                } else {
                    self.leave(PlayerEvent::Switch(source.as_ref().clone()), cx);
                }
            }
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = &self.player else { return };
        let next = player.snapshot();
        let started = next.first_frame && !self.snapshot.first_frame;
        // Some add-ons answer with a short clip, such as "still downloading".
        // Its end is not the end of the video.
        if !self.snapshot.first_frame && next.duration > 0. && next.duration < self.reached {
            self.stop();
            return self.fail("It is shorter than the video should be.".into(), cx);
        }
        // Position alone does not matter while the controls are hidden, so
        // GPUI stays idle and only the video surface updates.
        let visible_change = self.controls_shown()
            || started
            || next.paused != self.snapshot.paused
            || next.buffering != self.snapshot.buffering
            || next.error != self.snapshot.error;
        self.snapshot = next;
        self.snapshot_at = Instant::now();
        if started {
            self.start_limit = None;
        }
        let Snapshot {
            paused,
            ended,
            first_frame,
            position,
            duration,
            ..
        } = self.snapshot;
        let playing = first_frame && !paused && !ended;
        player.keep_awake(playing);
        if let Some((session, _)) = &mut self.media_session
            && first_frame
        {
            session.update(playing, position, duration);
        }
        if let Some(error) = self.snapshot.error.clone() {
            self.fail(error.into(), cx);
            if self.player.is_none() {
                return;
            }
        }
        // Before the first picture the position is not where playback resumes.
        if self.snapshot.first_frame {
            self.reached = self.snapshot.position;
            cx.emit(PlayerEvent::Progress(Progress {
                position: self.snapshot.position,
                duration: self.snapshot.duration,
                paused: self.snapshot.paused,
            }));
        }
        if self.snapshot.ended && !self.leaving {
            if stopped_early(self.snapshot.position, self.snapshot.duration) {
                return self.fail("The connection was lost. Go back and try again.".into(), cx);
            }
            let prompt = self.prompt.read(cx);
            // A guest waits for what the host plays next.
            let stop = prompt.up_next().is_none() || prompt.dismissed() || self.is_guest(cx);
            if stop || up_next::then() != Then::Continue {
                return self.close(window, cx);
            }
            up_next::started_alone();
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

    /// Where playback is right now, in seconds. The snapshot is up to a quarter
    /// of a second old.
    fn position(&self) -> f64 {
        let moving = !self.snapshot.paused && !self.snapshot.buffering;
        let since = if moving {
            self.snapshot_at.elapsed().as_secs_f64()
        } else {
            0.
        };
        self.snapshot.position + since
    }

    fn controls_shown(&self) -> bool {
        self.controls
            || self.snapshot.paused
            || !self.snapshot.first_frame
            || self.menus.open.is_some()
            || self.drawer_open()
            || self.dragging.is_some()
    }

    /// Moves the controls a frame closer to being shown or hidden. Turning
    /// around halfway goes on from there.
    fn fade_controls(&mut self, shown: bool, window: &Window, cx: &App) {
        if self.controls_drawn != shown {
            self.controls_faded = Instant::now();
        }
        self.controls_drawn = shown;
        let goal = f32::from(u8::from(shown));
        let step = self.controls_faded.elapsed().div_duration_f32(FADE);
        self.controls_faded = Instant::now();
        let opacity = self.controls_opacity;
        self.controls_opacity = if cx.reduce_motion() {
            goal
        } else {
            goal.clamp(opacity - step, opacity + step)
        };
        if self.controls_opacity != goal {
            window.request_animation_frame();
        }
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
        self.remember(remembered, cx);
        if kind == TrackKind::Audio {
            self.choose_audio = false;
        } else {
            self.choose_subtitle = false;
        }
        self.apply(kind, choice, cx);
    }

    /// Keeps a choice for the next time this title plays.
    fn remember(&self, choice: Choices, cx: &Context<Self>) {
        if let Some(key) = &self.title_key {
            languages::remember(key, choice);
            cx.background_executor()
                .spawn(async { languages::save() })
                .detach();
        }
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
        if !self.is_led(cx) {
            let (value, command) = if self.snapshot.paused {
                ("no", Command::Play)
            } else {
                ("yes", Command::Pause)
            };
            self.set("pause", value);
            self.command_party(command, cx);
        }
        self.show_controls(cx);
    }

    fn seek_by(&mut self, seconds: i32, cx: &mut Context<Self>) {
        if !self.is_led(cx) {
            self.command("seek", &[&seconds.to_string(), "relative+exact"]);
            let position = self.position() + f64::from(seconds);
            self.command_party(Command::Seek(position), cx);
        }
        self.show_controls(cx);
    }

    fn seek_to(&mut self, position: f64, cx: &mut Context<Self>) {
        self.command("seek", &[&format!("{position:.2}"), "absolute+exact"]);
        self.command_party(Command::Seek(position), cx);
        self.show_controls(cx);
    }

    fn set_volume(&mut self, volume: f64, cx: &mut Context<Self>) {
        self.snapshot.volume = volume.clamp(0.0, 100.0).round();
        self.set("volume", &self.snapshot.volume.to_string());
        self.show_controls(cx);
        cx.notify();
    }

    fn step_volume(&mut self, change: f64, cx: &mut Context<Self>) {
        self.set_volume(self.snapshot.volume + change, cx);
        self.flash(format!("Volume {}%", self.snapshot.volume), cx);
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.snapshot.volume == 0.0 {
            self.set_volume(self.muted_volume, cx);
        } else {
            self.muted_volume = self.snapshot.volume;
            self.set_volume(0.0, cx);
        }
    }

    fn chosen_rate(&self) -> f64 {
        match self.hold {
            Hold::Fast(before) => before,
            _ => self.snapshot.rate,
        }
    }

    fn set_rate(&mut self, rate: f64, cx: &mut Context<Self>) {
        self.set("speed", &rate.to_string());
        self.snapshot.rate = rate;
        cx.notify();
    }

    /// For the menu and the keyboard. A guest follows the host's speed.
    fn choose_rate(&mut self, rate: f64, cx: &mut Context<Self>) {
        if !self.is_led(cx) {
            self.set_rate(rate, cx);
            self.sync_party(cx);
        }
    }

    fn step_rate(&mut self, change: f64, cx: &mut Context<Self>) {
        if !self.is_led(cx) {
            let rate = (self.snapshot.rate + change).clamp(*RATES.start(), *RATES.end());
            self.choose_rate(rate, cx);
            self.flash(format!("{rate}×"), cx);
        }
    }

    fn press(&mut self, cx: &mut Context<Self>) {
        self.hold = Hold::Up;
        let watching = self.snapshot.first_frame && !self.menus.is_open() && !self.drawer_open();
        if !watching || self.is_led(cx) {
            return;
        }
        self.hold = Hold::Down(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                this.hold = Hold::Fast(this.snapshot.rate);
                this.choose_rate(HOLD_RATE, cx);
            });
        }));
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        match self.hold {
            Hold::Fast(before) => {
                self.hold = Hold::Released;
                self.choose_rate(before, cx);
            }
            Hold::Down(_) => self.hold = Hold::Up,
            Hold::Up | Hold::Released => {}
        }
    }

    fn change_scale(&mut self, cx: &mut Context<Self>) {
        self.scale = self.scale.next();
        for (name, value) in self.scale.mpv_options() {
            self.set(name, value);
        }
        self.flash(format!("Video scale: {}", self.scale.label()), cx);
        self.show_controls(cx);
    }

    fn flash(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.flash_for(FLASH_FOR, text, cx);
    }

    pub fn show_notice(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.flash_for(NOTICE_FOR, text, cx);
    }

    fn flash_for(&mut self, time: Duration, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |this, cx| {
                this.flash = None;
                cx.notify();
            });
        });
        self.flash = Some((text.into(), timer));
        cx.notify();
    }

    /// Turns the subtitles off, or the ones from before back on.
    fn toggle_subtitles(&mut self, cx: &mut Context<Self>) {
        let mut tracks = self.snapshot.tracks.iter();
        let selected = tracks.find(|track| track.kind == TrackKind::Sub && track.selected);
        if let Some(track) = selected {
            self.last_subtitle = Some(Choice::Track(Some(track.id)));
            self.choose(TrackKind::Sub, &Choice::Track(None), cx);
            self.flash("Subtitles off", cx);
        } else if let Some(choice) = self.last_subtitle.clone() {
            let tracks = &self.snapshot.tracks;
            let name = tracks
                .iter()
                .find(|track| choice == Choice::Track(Some(track.id)))
                .and_then(subtitle_name);
            let name = name.unwrap_or_else(|| "Subtitles on".into());
            self.choose(TrackKind::Sub, &choice, cx);
            self.flash(name, cx);
        } else {
            // Nothing to go back to.
            self.toggle_menu(Menu::Subtitles, cx);
        }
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
        self.start_limit = None;
        if let Some(player) = self.player.take() {
            player.close();
        }
        self.media_session = None;
        self.torrent = None;
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop();
        if window.is_fullscreen() && !self.was_fullscreen {
            window.toggle_fullscreen();
        }
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        cx.emit(PlayerEvent::Closed);
    }

    fn drag(&mut self, slider: Slider, fraction: f32, done: bool, cx: &mut Context<Self>) {
        if slider == Slider::Seek && self.is_led(cx) {
            return self.show_controls(cx);
        }
        self.dragging = (!done).then_some(slider);
        match slider {
            Slider::Volume => self.set_volume(f64::from(fraction) * 100.0, cx),
            Slider::Seek => {
                let target = f64::from(fraction) * self.snapshot.duration;
                self.seek_target = (!done).then_some(target);
                self.preview = None;
                if done {
                    self.snapshot.position = target;
                    self.seek_to(target, cx);
                } else {
                    self.preview = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(PREVIEW_AFTER).await;
                        let _ = this.update(cx, |this, cx| this.seek_to(target, cx));
                    }));
                }
                self.show_controls(cx);
                cx.notify();
            }
        }
    }

    fn slider(
        &self,
        slider: Slider,
        fraction: f32,
        look: Look,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.entity();
        let dragging = self.dragging == Some(slider);
        slider::slider(dragging, fraction, look, move |fraction, done, cx| {
            this.update(cx, |this, cx| this.drag(slider, fraction, done, cx));
        })
    }

    /// The name of the source, which opens the menu with the others.
    fn source_button(&self, zoom: f32, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let name = self.drawer.as_ref()?.sources.read(cx).current_name(cx)?;
        let open = self.menus.open == Some(Menu::Sources);
        let button = div()
            .id("source")
            .occlude()
            .flex_none()
            .h(px(SOURCE_BUTTON * zoom))
            .max_w(px(260. * zoom))
            .px(px(8. * zoom))
            .flex()
            .items_center()
            .gap(px(4. * zoom))
            .rounded(px(7. * zoom))
            .bg(alpha(theme::white(), if open { 0.28 } else { 0.16 }))
            .hover(|button| button.bg(alpha(theme::white(), 0.28)))
            .cursor_pointer()
            .text_size(px(12. * zoom))
            .font_weight(theme::SEMIBOLD)
            .text_color(theme::white())
            .child(div().min_w_0().truncate().child(name))
            .child(
                icon("chevron-down", px(14. * zoom))
                    .flex_none()
                    .text_color(theme::white()),
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_source_menu(cx)));
        Some(if open {
            button
        } else {
            button.tooltip(theme::tip("Change source"))
        })
    }

    fn top_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let fullscreen = if window.is_fullscreen() {
            "minimize"
        } else {
            "maximize"
        };
        let fullscreen_label = if window.is_fullscreen() {
            "Exit fullscreen"
        } else {
            "Fullscreen"
        };
        let back = cx.listener(|this, _: &ClickEvent, window, cx| this.close(window, cx));
        let zoom = zoom(window);
        top_row()
            .child(heading(
                self.title.clone(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8. * zoom))
                    .children(self.source_button(zoom, cx))
                    .child(detail(describe(&self.snapshot), zoom)),
                back,
                zoom,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8. * zoom))
                    .children(self.drawer.as_ref().map(|drawer| {
                        let count = drawer.queue.read(cx).items().len();
                        let size = SMALL * zoom;
                        let shadow = icon("list-video", px(size));
                        control_with(shadow, queue_icon(count, size, theme::zinc_100()), zoom)
                            .id("queue")
                            .tooltip(theme::tip("Queue"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let open = if this.drawer_open() {
                                    DrawerOpen::Closed
                                } else {
                                    DrawerOpen::Queue
                                };
                                this.set_drawer(open, cx);
                            }))
                    }))
                    .children(self.shared.as_ref().map(|shared| {
                        let active = shared.party.read(cx).status().is_some();
                        let color = if active {
                            theme::amber_300()
                        } else {
                            theme::zinc_100()
                        };
                        control("users-round", SMALL, color, zoom)
                            .id("watch-together")
                            .tooltip(theme::tip("Watch together"))
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(PlayerEvent::WatchTogether)),
                            )
                    }))
                    .child(
                        control(fullscreen, SMALL, theme::zinc_100(), zoom)
                            .id("fullscreen")
                            .tooltip(theme::tip(fullscreen_label))
                            .on_click(|_, window, _| window.toggle_fullscreen()),
                    ),
            )
    }

    /// The drawer, or the handle that opens it: on the episodes of a series,
    /// or on the sources of a movie.
    fn drawer_view(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drawer = self.drawer.as_ref()?;
        let open = drawer.open != DrawerOpen::Closed;
        // The handle would cover an open menu.
        let handle_shown = self.controls_opacity > 0. && self.menus.open.is_none();
        if !open && !handle_shown {
            return None;
        }
        let surface = alpha(theme::zinc_950(), 0.95);
        let series = drawer.episodes.is_some();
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
            // Beside the open drawer it is part of it.
            .bg(if open {
                surface
            } else {
                alpha(theme::zinc_950(), 0.55)
            })
            .when(!open, |handle| {
                handle.hover(|handle| handle.bg(alpha(theme::zinc_950(), 0.8)))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if open {
                    this.set_drawer(DrawerOpen::Closed, cx);
                } else if series {
                    this.set_drawer(DrawerOpen::Episodes, cx);
                } else {
                    this.open_sources(cx);
                }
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
                .text_color(theme::zinc_100()),
            );
        let place = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .flex()
            .items_center();
        if !open {
            let label = if series { "Episodes" } else { "Sources" };
            let handle = handle.tooltip(theme::tip(label));
            let place = place.opacity(self.controls_opacity);
            return Some(place.child(handle).into_any_element());
        }
        let width = units(window.viewport_size().width);
        let sources = drawer.open == DrawerOpen::Sources;
        let queued = !drawer.queue.read(cx).items().is_empty();
        let queue_shown = drawer.open == DrawerOpen::Queue || series && queued;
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
            .map(|columns| {
                let width = (width * 0.3).clamp(288., 576.).min(width * 0.8);
                match &drawer.episodes {
                    _ if sources => columns.child(column(width).child(drawer.sources.clone())),
                    Some(episodes) => columns.child(column(width).child(episodes.clone())),
                    None => columns,
                }
            });
        Some(place.child(handle).child(columns).into_any_element())
    }

    fn bottom_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Snapshot {
            duration,
            buffered,
            volume,
            rate,
            paused,
            ..
        } = self.snapshot;
        let zoom = zoom(window);
        let size = |length: f32| px(length * zoom);
        let up_next = self.prompt.read(cx).up_next().map(UpNext::label);
        let position = self.seek_target.unwrap_or_else(|| self.reached());
        let part = |seconds: f64| {
            if duration > 0. {
                (seconds / duration) as f32
            } else {
                0.
            }
        };
        let volume_look = Look {
            track: 4. * zoom,
            thumb: 12. * zoom,
            color: theme::zinc_100(),
            buffered: 0.,
            ring: false,
        };
        let seek_look = Look {
            track: 5. * zoom,
            thumb: 15. * zoom,
            color: theme::amber_400(),
            buffered: part(buffered),
            ring: false,
        };
        let fraction = (volume / 100.) as f32;
        let volume_slider = self.slider(Slider::Volume, fraction, volume_look, cx);
        let seek_slider = self.slider(Slider::Seek, part(position), seek_look, cx);
        let time = |text: String| {
            div()
                .min_w(size(52.))
                .text_size(size(15.))
                .line_height(size(24.))
                .text_color(theme::zinc_100())
                .child(text)
        };
        let end = if self.remaining {
            format!("-{}", format_time(duration - position))
        } else {
            format_time(duration)
        };
        let end = time(end)
            .id("end-time")
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.remaining = !this.remaining;
                this.show_controls(cx);
                cx.notify();
            }));
        let button = |id: &'static str, glyph, label: SharedString| {
            let large = matches!(glyph, "play-filled" | "pause");
            let icon_size = if large { LARGE } else { MEDIUM };
            control(glyph, icon_size, theme::zinc_100(), zoom)
                .id(id)
                // A menu has the name in its heading.
                .when(self.menus.open.is_none(), |button| {
                    button.tooltip(theme::tip(label))
                })
        };
        let open = self.menus.open;
        let menu_button = |id: &'static str, glyph, label: &'static str, menu| {
            button(id, glyph, label.into())
                .when(open == Some(menu), |button| button.bg(active_fill()))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(menu, cx)))
        };
        let normal = rate == 1.;
        let speed_color = if normal {
            theme::zinc_100()
        } else {
            theme::amber_300()
        };
        let speed = control("gauge", MEDIUM, speed_color, zoom)
            .id("speed")
            .when(open.is_none(), |button| {
                button.tooltip(theme::tip("Playback speed"))
            })
            .when(open == Some(Menu::Speed), |button| button.bg(active_fill()))
            .when(!normal, |button| {
                button.w_auto().px(size(12.)).gap(size(7.)).child(
                    div()
                        .text_size(size(15.))
                        .font_weight(theme::MEDIUM)
                        .text_color(speed_color)
                        .child(format!("{rate}×")),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.is_led(cx) {
                    this.toggle_menu(Menu::Speed, cx);
                }
            }));
        let (play_icon, play_label) = if paused {
            ("play-filled", "Play")
        } else {
            ("pause", "Pause")
        };
        let (volume_icon, volume_label) = if volume == 0. {
            ("volume-x", "Unmute")
        } else {
            ("volume-2", "Mute")
        };
        let buttons = div()
            .flex()
            .items_center()
            .gap(size(BUTTON_GAP))
            .child(
                button("play", play_icon, play_label.into())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx))),
            )
            .children(up_next.map(|label| {
                button("next", "skip-forward", label.into())
                    .on_click(cx.listener(|this, _, _, cx| this.go_next(cx)))
            }))
            .child(
                button("mute", volume_icon, volume_label.into())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
            )
            .child(div().w(size(104.)).pl(size(4.)).child(volume_slider))
            .child(div().flex_1())
            .child(speed)
            .child(menu_button("audio", "languages", "Audio", Menu::Audio))
            .child(menu_button(
                "subtitles",
                "captions",
                "Subtitles",
                Menu::Subtitles,
            ))
            .child(
                button("scale", "scaling", "Video scale".into())
                    .on_click(cx.listener(|this, _, _, cx| this.change_scale(cx))),
            );
        div()
            .id("bottom-bar")
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .px(size(SIDE))
            .pb(size(14.))
            .flex()
            .flex_col()
            .gap(size(8.))
            // A near miss does not pause the video.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(size(6.))
                    .flex()
                    .items_center()
                    .gap(size(12.))
                    .child(time(format_time(position)).text_right())
                    .child(div().flex_1().child(seek_slider))
                    .child(end),
            )
            .child(buttons)
    }

    fn flash_view(&self, window: &Window) -> Option<impl IntoElement + use<>> {
        let text = match (&self.hold, &self.flash) {
            (Hold::Fast(_), _) => format!("» {HOLD_RATE}×").into(),
            (_, Some((text, _))) => text.clone(),
            _ => return None,
        };
        let bubble = div()
            .px(px(14.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(alpha(theme::black(), 0.72))
            .text_size(px(16.))
            .line_height(px(22.))
            .font_weight(theme::SEMIBOLD)
            .text_color(theme::white())
            .child(text);
        // Below the title while that is shown.
        let top = if self.controls_shown() {
            BELOW_TITLE * zoom(window)
        } else {
            24.
        };
        Some(
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(bubble),
        )
    }

    /// What covers the video: an error, the loading page or the spinner.
    fn message(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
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
            let title = if self.torrent.is_some() {
                "Could not stream torrent"
            } else {
                "This source could not be played"
            };
            let detail = div()
                .text_size(px(14.))
                .text_color(theme::zinc_400())
                .child(error.clone());
            let choose = self.drawer.as_ref().map(|_| {
                theme::secondary_button("choose-source", "Choose another source").on_click(
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_sources(cx);
                    }),
                )
            });
            return Some(
                page()
                    .flex_col()
                    .gap(px(8.))
                    .bg(theme::black())
                    .child(heading(title.into()))
                    .child(detail)
                    .children(choose.map(|button| div().mt(px(12.)).child(button)))
                    .into_any_element(),
            );
        }
        if !self.snapshot.first_frame {
            let page = opening::page(&self.artwork, &self.title, window, cx);
            return Some(page.into_any_element());
        }
        (self.snapshot.buffering || self.leaving).then(|| {
            page()
                .bg(alpha(theme::black(), 0.55))
                .child(theme::spinner(48., theme::white()))
                .into_any_element()
        })
    }
}

/// Hides the mouse cursor until it moves. GPUI only does this for typing, so
/// this types nothing.
fn hide_cursor(window: &mut Window, cx: &mut App) {
    let keystroke = Keystroke {
        key_char: Some(String::new()),
        ..Default::default()
    };
    let event = KeyDownEvent {
        keystroke,
        is_held: false,
        prefer_character_input: false,
    };
    window.dispatch_event(PlatformInput::KeyDown(event), cx);
}

impl Focusable for PlayerView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let zoom = zoom(window);
        let controls = self.controls_shown();
        if self.controls_drawn && !controls && window.is_window_hovered() {
            window.defer(cx, hide_cursor);
        }
        self.fade_controls(controls, window, cx);
        // The icons have no backing of their own. GPUI gradients have two stops,
        // so several of them make one soft edge.
        let scrim = |angle, layers: &[(f32, f32)]| {
            let layers = layers.iter().map(|(height, strength)| {
                let edge = div().absolute().left_0().right_0().h(px(height * zoom));
                let edge = if angle == 0. {
                    edge.bottom_0()
                } else {
                    edge.top_0()
                };
                edge.bg(linear_gradient(
                    angle,
                    linear_color_stop(alpha(theme::black(), *strength), 0.),
                    linear_color_stop(alpha(theme::black(), 0.), 1.),
                ))
            });
            layers.collect::<Vec<_>>()
        };
        div()
            .id("player")
            .key_context("Player")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| this.toggle_playback(cx)))
            .on_action(cx.listener(|this, _: &SeekBack, _, cx| this.seek_by(-SEEK_SECONDS, cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| this.seek_by(SEEK_SECONDS, cx)))
            .on_action(cx.listener(|this, _: &SeekFarBack, _, cx| this.seek_by(-30, cx)))
            .on_action(cx.listener(|this, _: &SeekFarForward, _, cx| this.seek_by(30, cx)))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| this.step_volume(5., cx)))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| this.step_volume(-5., cx)))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| {
                this.toggle_mute(cx);
                let muted = this.snapshot.volume == 0.;
                this.flash(if muted { "Muted" } else { "Unmuted" }, cx);
            }))
            .on_action(cx.listener(|this, _: &Slower, _, cx| this.step_rate(-RATE_STEP, cx)))
            .on_action(cx.listener(|this, _: &Faster, _, cx| this.step_rate(RATE_STEP, cx)))
            .on_action(cx.listener(|this, _: &PlayNext, _, cx| this.go_next(cx)))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|this, _: &ToggleSubtitles, _, cx| this.toggle_subtitles(cx)))
            .on_action(
                cx.listener(|this, _: &SubtitleMenu, _, cx| this.toggle_menu(Menu::Subtitles, cx)),
            )
            .on_action(cx.listener(|this, _: &AudioMenu, _, cx| this.toggle_menu(Menu::Audio, cx)))
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                let episodes = this
                    .drawer
                    .as_ref()
                    .and_then(|drawer| drawer.episodes.clone());
                if this.menus.close() {
                    cx.notify();
                } else if episodes.is_some_and(|list| EpisodeList::escape(&list, window, cx)) {
                    // It cleared the search.
                } else if this.drawer_open() {
                    this.set_drawer(DrawerOpen::Closed, cx);
                } else if window.is_fullscreen() {
                    window.toggle_fullscreen();
                } else {
                    this.close(window, cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, _, _, cx| this.show_controls(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.press(cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release(cx)),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if matches!(this.hold, Hold::Fast(_) | Hold::Released) {
                    // It was held to play faster.
                } else if this.menus.close() {
                    cx.notify();
                } else if this.drawer_open() {
                    this.set_drawer(DrawerOpen::Closed, cx);
                } else {
                    this.toggle_playback(cx);
                }
            }))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        if let Some(player) = &this.read(cx).player {
                            player.place(bounds, window);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(self.message(window, cx))
            .when(self.controls_opacity > 0., |page| {
                let controls = div()
                    .absolute()
                    .inset_0()
                    .opacity(self.controls_opacity)
                    .children(scrim(180., &[(150., 0.65), (90., 0.4)]))
                    .children(scrim(0., &[(260., 0.5), (170., 0.5), (90., 0.4)]))
                    .child(self.top_bar(window, cx))
                    .child(self.bottom_bar(window, cx));
                page.child(controls)
            })
            .children(self.track_menu(window, cx))
            .when(!self.drawer_open(), |page| {
                let corner = || div().absolute().bottom(px(132. * zoom));
                let skip = self.skip_button.clone();
                let left = preferences::get().skip_button_placement == Side::Left;
                let right = corner()
                    .right(px(24.))
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(12.));
                if left {
                    page.child(corner().left(px(24.)).child(skip))
                        .child(right.child(self.prompt.clone()))
                } else {
                    page.child(right.child(skip).child(self.prompt.clone()))
                }
            })
            .children(self.sync_card(cx))
            .children(self.drawer_view(window, cx))
            .children(self.flash_view(window))
    }
}

impl Shared {
    fn new(extras: &Extras, cx: &mut Context<PlayerView>) -> Self {
        let party = extras.party.clone();
        cx.observe(&party, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&party, |this, _, event, cx| match event {
            PartyEvent::Playback => this.sync_party(cx),
            PartyEvent::HostLost if this.is_led(cx) => this.set("pause", "yes"),
            PartyEvent::HostLost | PartyEvent::Media(_) => {}
        })
        .detach();
        Self {
            party,
            video_id: extras.video_id.clone(),
            _follow: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(PARTY_EVERY).await;
                    if this.update(cx, |this, cx| this.sync_party(cx)).is_err() {
                        return;
                    }
                }
            }),
        }
    }
}

impl Drawer {
    fn new(extras: Extras, cx: &mut Context<PlayerView>) -> Self {
        let Extras {
            queue,
            episodes,
            sources,
            ..
        } = extras;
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
        cx.subscribe(&sources, |this, _, event, cx| this.source_event(event, cx))
            .detach();
        if let Some(episodes) = &episodes {
            let sources = sources.clone();
            cx.subscribe(episodes, move |this, _, Picked(index), cx| {
                sources.update(cx, |list, cx| list.show_episode(*index, cx));
                this.set_drawer(DrawerOpen::Sources, cx);
            })
            .detach();
        }
        Self {
            queue,
            panel,
            episodes,
            sources,
            open: DrawerOpen::Closed,
        }
    }
}

/// The strip along the top edge.
pub fn top_row() -> Div {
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
}

/// The back button, and what is playing.
pub fn heading(
    title: SharedString,
    detail: impl IntoElement,
    back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    zoom: f32,
) -> Div {
    div()
        .flex()
        .min_w_0()
        .items_start()
        .gap(px(12. * zoom))
        .child(
            control("chevron-left", MEDIUM, theme::zinc_100(), zoom)
                .id("back")
                .tooltip(theme::tip("Back"))
                .on_click(back),
        )
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(px(18. * zoom))
                        .line_height(px(28. * zoom))
                        .font_weight(theme::SEMIBOLD)
                        .text_color(theme::white())
                        .child(title),
                )
                .child(detail),
        )
}

/// The small line below the title.
pub fn detail(text: impl Into<SharedString>, zoom: f32) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(12. * zoom))
        .line_height(px(16. * zoom))
        .text_color(theme::zinc_300())
        .child(text.into())
}

/// Icon sizes, and the button around them.
const SMALL: f32 = 20.;
const MEDIUM: f32 = 22.;
const LARGE: f32 = 25.;
const BUTTON: f32 = 44.;
/// Between the buttons at the bottom, and beside them.
const BUTTON_GAP: f32 = 6.;
const SIDE: f32 = 20.;
const SOURCE_BUTTON: f32 = 24.;
/// Where messages go while the title is shown.
pub const BELOW_TITLE: f32 = 84.;

/// The controls grow with the window, as on the web.
pub fn zoom(window: &Window) -> f32 {
    let size = window.viewport_size();
    let spacious = size.width >= px(1200.) && size.height >= px(700.);
    if window.is_fullscreen() || spacious {
        1.2
    } else {
        1.
    }
}

fn active_fill() -> Rgba {
    alpha(theme::white(), 0.18)
}

/// A round icon button over the video.
fn control(name: &'static str, size: f32, color: Rgba, zoom: f32) -> Div {
    let glyph = || icon(name, px(size * zoom));
    control_with(glyph(), glyph().text_color(color), zoom)
}

/// `shadow` is drawn below the icon, for edges that show on a bright picture.
fn control_with(shadow: Svg, glyph: impl IntoElement, zoom: f32) -> Div {
    div()
        .occlude()
        .flex_none()
        .size(px(BUTTON * zoom))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|button| button.bg(alpha(theme::white(), 0.16)))
        .child(
            div()
                .relative()
                .child(
                    shadow
                        .absolute()
                        .top(px(1.))
                        .left_0()
                        .text_color(alpha(theme::black(), 0.45)),
                )
                .child(glyph),
        )
}

/// mpv also calls it the end when a source stops sending.
fn stopped_early(position: f64, duration: f64) -> bool {
    position < duration * 0.9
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
    fn a_lost_connection_is_not_the_end() {
        assert!(stopped_early(83., 150.));
        assert!(!stopped_early(149.5, 150.));
        assert!(!stopped_early(12., 0.));
    }
}
