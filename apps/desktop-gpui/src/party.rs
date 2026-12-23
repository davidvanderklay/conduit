//! Watching together: the connection to a party, as in
//! `apps/web/src/lib/watch-party.ts`. The host's playback leads, and every guest
//! keeps their own player at the same position.

use crate::{
    api::{Api, Refused, Watching},
    queue::QueueItem,
    socket::Incoming,
    store,
};
use anyhow::Result;
use gpui::{AsyncApp, Context, EventEmitter, Task, WeakEntity};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;

/// The party to join again after a restart, per server and profile.
const FILE: &str = "party.json";
const CLOCK_EVERY: Duration = Duration::from_secs(15);

/// What a party watches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    #[serde(rename = "type")]
    media_type: String,
    media_id: String,
    pub video_id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode: Option<i32>,
}

impl Media {
    pub fn new(watching: &Watching) -> Self {
        let series = watching.media_type == "series";
        Self {
            media_type: if series { "series" } else { "movie" }.into(),
            media_id: watching.media_id.clone(),
            video_id: watching.video_id.clone(),
            title: watching.name.clone(),
            poster: watching.poster.clone(),
            video_title: watching.video_title.clone(),
            season: watching.season,
            episode: watching.episode,
        }
    }

    pub fn label(&self) -> String {
        match &self.video_title {
            Some(video) => format!("{} · {video}", self.title),
            None => self.title.clone(),
        }
    }

    /// It opens the way a queued video does.
    pub fn queue_item(&self) -> QueueItem {
        QueueItem {
            media_type: self.media_type.clone(),
            media_id: self.media_id.clone(),
            video_id: self.video_id.clone(),
            name: self.title.clone(),
            poster: self.poster.clone(),
            artwork: None,
            video_title: self.video_title.clone(),
            season: self.season,
            episode: self.episode,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Host,
    Guest,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub profile_id: String,
    pub role: Role,
    #[serde(default)]
    pub ready: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    mode: String,
    status: String,
    /// Whether the profile that asked is the host.
    pub is_host: bool,
    pub media: Option<Media>,
    pub member_count: usize,
    pub members: Vec<Member>,
}

impl Summary {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    /// Whether other households can be invited.
    pub fn is_shared(&self) -> bool {
        self.mode == "shared"
    }

    fn set_members(&mut self, mut members: Vec<Member>) {
        // One profile can be connected twice.
        let mut seen = HashSet::new();
        members.retain(|member| seen.insert(member.profile_id.clone()));
        self.member_count = members.len();
        self.members = members;
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Invite {
    pub url: String,
}

/// Opens one connection.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub ticket: String,
    pub socket_path: String,
}

/// What the server answers when a party is started or joined.
#[derive(Debug, Clone, Deserialize)]
pub struct Joined {
    party: Summary,
    #[serde(flatten)]
    ticket: Ticket,
    invite: Option<Invite>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Connection {
    Connecting,
    Connected,
    Lost,
}

pub enum PartyEvent {
    /// A guest is to open this video.
    Media(Media),
    /// The host's playback has changed.
    Playback,
    /// Guests wait for the host to come back.
    HostLost,
}

/// What the host's player does.
pub enum Command {
    Play,
    Pause,
    Seek(f64),
}

/// How a video plays, or is to play.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Playback {
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub rate: f64,
}

/// A profile's party, if it is in one.
pub struct Party {
    api: Api,
    profile: String,
    /// What this device plays. Guests of its party get to see it.
    playing: Option<Media>,
    session: Option<Session>,
    _rejoin: Task<()>,
}

/// What the dialog shows.
#[derive(Clone)]
pub struct Status {
    pub party: Summary,
    pub connection: Connection,
    /// The last invitation made here.
    pub invite: Option<String>,
}

struct Session {
    status: Status,
    timeline: Timeline,
    outgoing: Option<UnboundedSender<String>>,
    /// What the server was last told.
    ready: Option<bool>,
    /// The video that was last opened for this guest. They may have closed it.
    opened: Option<String>,
    share: async_channel::Sender<Option<Media>>,
    clock: Task<()>,
    _share: Task<()>,
    _connection: Task<()>,
}

impl EventEmitter<PartyEvent> for Party {}

impl Party {
    pub fn new(api: Api, profile: String, cx: &mut Context<Self>) -> Self {
        let mut party = Self {
            api,
            profile,
            playing: None,
            session: None,
            _rejoin: Task::ready(()),
        };
        party.rejoin(cx);
        party
    }

    /// Returns to the party this profile was in when the app closed.
    fn rejoin(&mut self, cx: &mut Context<Self>) {
        let Some(id) = remembered().remove(&self.key()) else {
            return;
        };
        let (api, profile) = (self.api.clone(), self.profile.clone());
        self._rejoin = cx.spawn(async move |this, cx| {
            let joined = api.join_party(&id, &profile).await;
            let _ = this.update(cx, |this, cx| match joined {
                _ if this.session.is_some() => {}
                Ok(joined) => this.enter(joined, cx),
                // It may still be there when the server is just out of reach.
                Err(error) if error.is::<Refused>() => this.remember(None),
                Err(error) => eprintln!("could not return to the party: {error:#}"),
            });
        });
    }

    fn key(&self) -> String {
        format!("{}:{}", self.api.server(), self.profile)
    }

    fn remember(&self, party: Option<&str>) {
        let mut parties = remembered();
        match party {
            Some(id) => parties.insert(self.key(), id.to_owned()),
            None => parties.remove(&self.key()),
        };
        if let Err(error) = store::write(FILE, &parties) {
            eprintln!("could not remember the party: {error:#}");
        }
    }

    pub fn status(&self) -> Option<&Status> {
        self.session.as_ref().map(|session| &session.status)
    }

    /// Connects to a party that was just started or joined.
    pub fn enter(&mut self, joined: Joined, cx: &mut Context<Self>) {
        let Joined {
            party,
            ticket,
            invite,
        } = joined;
        self.remember(Some(&party.id));
        let (api, profile, id) = (self.api.clone(), self.profile.clone(), party.id.clone());
        // One at a time, so the last one wins.
        let (share, to_share) = async_channel::unbounded::<Option<Media>>();
        let sharing = cx.spawn({
            let (api, profile, id) = (api.clone(), profile.clone(), id.clone());
            async move |_, _| {
                while let Ok(media) = to_share.recv().await {
                    if let Err(error) = api.share_media(&id, &profile, media.as_ref()).await {
                        eprintln!("could not tell the party what is playing: {error:#}");
                    }
                }
            }
        });
        self.session = Some(Session {
            status: Status {
                party,
                connection: Connection::Connecting,
                invite: invite.map(|invite| invite.url),
            },
            timeline: Timeline::default(),
            outgoing: None,
            ready: None,
            opened: None,
            share,
            clock: Task::ready(()),
            _share: sharing,
            _connection: cx.spawn(async move |this, cx| {
                stay_connected(this, api, id, profile, ticket, cx).await;
            }),
        });
        cx.notify();
    }

    /// Forgets the party. The server is told separately.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.session = None;
        self.remember(None);
        cx.notify();
    }

    pub fn set_invite(&mut self, url: String, cx: &mut Context<Self>) {
        if let Some(session) = &mut self.session {
            session.status.invite = Some(url);
            cx.notify();
        }
    }

    pub fn playing(&self) -> Option<&Media> {
        self.playing.as_ref()
    }

    /// This device plays something else now. A host shares it.
    pub fn set_playing(&mut self, media: Option<Media>) {
        if self.playing != media {
            self.playing = media;
            self.share();
        }
    }

    fn share(&self) {
        if let Some(session) = self.session.as_ref().filter(|s| s.status.party.is_host) {
            let _ = session.share.try_send(self.playing.clone());
        }
    }

    pub fn is_guest(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| !s.status.party.is_host)
    }

    /// The party, if this is the video it watches.
    fn watching(&self, video_id: &str) -> Option<&Session> {
        self.session.as_ref().filter(|session| {
            let media = session.status.party.media.as_ref();
            media.is_some_and(|media| media.video_id == video_id)
        })
    }

    /// Whether the host decides how this video plays here.
    pub fn is_led(&self, video_id: &str) -> bool {
        self.is_guest() && self.watching(video_id).is_some()
    }

    /// How a guest's video is to play right now.
    pub fn target(&self, video_id: &str) -> Option<Playback> {
        let session = self.watching(video_id).filter(|session| {
            !session.status.party.is_host && session.status.connection == Connection::Connected
        })?;
        session.timeline.playback_at(now())
    }

    /// Tells the others whether this device could play on at once.
    pub fn set_ready(&mut self, ready: bool) {
        if let Some(session) = &mut self.session
            && session.outgoing.is_some()
            && session.ready != Some(ready)
        {
            session.ready = Some(ready);
            session.send(json!({ "type": "ready", "ready": ready }));
        }
    }

    /// Sends the host's playback to the guests.
    pub fn publish(&mut self, video_id: &str, playback: Playback) {
        self.publish_message(
            video_id,
            json!({
                "type": "state",
                "position": playback.position,
                "duration": playback.duration,
                "playing": playback.playing,
                "rate": playback.rate,
            }),
        );
    }

    /// Sends what the host just did, ahead of the next `publish`.
    pub fn command(&mut self, video_id: &str, command: Command) {
        let (name, value) = match command {
            Command::Play => ("play", None),
            Command::Pause => ("pause", None),
            Command::Seek(position) => ("seek", Some(position.max(0.))),
        };
        let mut message = json!({ "type": "command", "command": name });
        if let Some(value) = value {
            message["value"] = json!(value);
        }
        self.publish_message(video_id, message);
    }

    fn publish_message(&mut self, video_id: &str, mut message: Value) {
        if self.is_guest() || self.watching(video_id).is_none() {
            return;
        }
        let Some(session) = &mut self.session else {
            return;
        };
        let timeline = &mut session.timeline;
        timeline.sent += 1;
        message["sequence"] = json!(timeline.sent);
        message["epoch"] = json!(timeline.epoch);
        message["generation"] = json!(timeline.generation);
        session.send(message);
    }

    fn connected(&mut self, outgoing: UnboundedSender<String>, cx: &mut Context<Self>) {
        let Some(session) = &mut self.session else {
            return;
        };
        session.outgoing = Some(outgoing);
        session.status.connection = Connection::Connected;
        session.ready = None;
        session.timeline.clock = None;
        session.clock = cx.spawn(async move |this, cx| {
            loop {
                let sent = this.update(cx, |this, _| {
                    if let Some(session) = &this.session {
                        session.send(json!({ "type": "clock", "clientTime": now() }));
                    }
                });
                if sent.is_err() {
                    return;
                }
                cx.background_executor().timer(CLOCK_EVERY).await;
            }
        });
        // The party may have missed what happened meanwhile.
        self.share();
        cx.notify();
    }

    fn disconnected(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &mut self.session {
            session.outgoing = None;
            session.clock = Task::ready(());
            session.status.connection = Connection::Lost;
            cx.emit(PartyEvent::HostLost);
            cx.notify();
        }
    }

    fn receive(&mut self, text: &str, cx: &mut Context<Self>) {
        let (Some(message), Some(session)) = (Message::parse(text), &mut self.session) else {
            return;
        };
        match message {
            Message::Clock {
                client_time,
                server_time,
            } => return session.timeline.set_clock(client_time, server_time, now()),
            Message::Joined {
                media,
                state,
                participants,
                epoch,
                generation,
                server_time,
            } => {
                let timeline = &mut session.timeline;
                timeline.begin(epoch, generation);
                timeline.state = state;
                timeline.guess_clock(server_time, now());
                session.status.party.set_members(participants);
                session.set_media(media, cx);
                cx.emit(PartyEvent::Playback);
            }
            Message::Media {
                media,
                epoch,
                generation,
            } => {
                session.timeline.begin(epoch, generation);
                session.set_media(media, cx);
            }
            Message::State(state) => {
                if session.timeline.set_state(state) {
                    cx.emit(PartyEvent::Playback);
                }
                return;
            }
            Message::Presence { participants } => session.status.party.set_members(participants),
            Message::HostDisconnected => cx.emit(PartyEvent::HostLost),
            Message::Ended => return self.leave(cx),
            Message::Error { message } => eprintln!("the party reports: {message}"),
            Message::Unknown => {}
        }
        cx.notify();
    }
}

impl Session {
    fn send(&self, mut message: Value) {
        message["v"] = json!(1);
        if let Some(outgoing) = &self.outgoing {
            let _ = outgoing.send(message.to_string());
        }
    }

    fn set_media(&mut self, media: Option<Media>, cx: &mut Context<Party>) {
        // The server has forgotten who was ready.
        self.ready = None;
        let video = media.as_ref().map(|media| media.video_id.clone());
        let new = self.opened != video;
        self.opened = video;
        self.status.party.media = media.clone();
        if let Some(media) = media.filter(|_| new && !self.status.party.is_host) {
            cx.emit(PartyEvent::Media(media));
        }
    }
}

/// Connects, and connects again with a new ticket when the connection is lost.
async fn stay_connected(
    this: WeakEntity<Party>,
    api: Api,
    id: String,
    profile: String,
    mut ticket: Ticket,
    cx: &mut AsyncApp,
) {
    let mut attempt = 0;
    loop {
        if let Ok(socket) = api.party_socket(&ticket).await {
            attempt = 0;
            let outgoing = socket.outgoing;
            if this
                .update(cx, |this, cx| this.connected(outgoing, cx))
                .is_err()
            {
                return;
            }
            while let Ok(incoming) = socket.incoming.recv().await {
                let _ = this.update(cx, |this, cx| match incoming {
                    Incoming::Text(text) => this.receive(&text, cx),
                    // The party is over, or this profile is no longer in it.
                    Incoming::Closed(Some(1000 | 1008)) => this.leave(cx),
                    Incoming::Closed(_) => {}
                });
            }
            let _ = this.update(cx, |this, cx| this.disconnected(cx));
        }
        ticket = loop {
            cx.background_executor().timer(retry_after(attempt)).await;
            attempt += 1;
            match api.party_ticket(&id, &profile).await {
                Ok(ticket) => break ticket,
                Err(error) if is_over(&error) => {
                    let _ = this.update(cx, |this, cx| this.leave(cx));
                    return;
                }
                Err(_) => {}
            }
        };
    }
}

fn retry_after(attempt: u32) -> Duration {
    Duration::from_millis(500 << attempt.min(5)).min(Duration::from_secs(10))
}

fn is_over(error: &anyhow::Error) -> bool {
    let refused = error.downcast_ref::<Refused>();
    refused.is_some_and(|refused| matches!(refused.status.as_u16(), 403 | 404))
}

fn remembered() -> BTreeMap<String, String> {
    store::read(FILE).unwrap_or_default()
}

/// Milliseconds on a clock that nobody can set.
fn now() -> f64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs_f64() * 1000.
}

/// The token of an invitation, which people paste as a link.
pub fn invite_token(input: &str, server: &str) -> Result<String> {
    let input = input.trim();
    if !input.contains("://") {
        return Ok(input.to_owned());
    }
    let link = url::Url::parse(input).ok();
    let host = url::Url::parse(server).ok();
    let token = link.as_ref().and_then(|link| {
        let here = link.host_str() == host.as_ref()?.host_str();
        let web = matches!(link.scheme(), "http" | "https");
        link.path().strip_prefix("/party/").filter(|_| here && web)
    });
    match token {
        Some(token) => Ok(token.to_owned()),
        None => anyhow::bail!("This invitation belongs to another server"),
    }
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
enum Message {
    Joined {
        media: Option<Media>,
        state: Option<State>,
        participants: Vec<Member>,
        epoch: String,
        generation: u64,
        server_time: f64,
    },
    Media {
        media: Option<Media>,
        epoch: String,
        generation: u64,
    },
    State(State),
    Presence {
        participants: Vec<Member>,
    },
    Clock {
        client_time: f64,
        server_time: f64,
    },
    Ended,
    HostDisconnected,
    Error {
        message: String,
    },
    #[serde(other)]
    Unknown,
}

impl Message {
    fn parse(text: &str) -> Option<Self> {
        let message: Value = serde_json::from_str(text).ok()?;
        if message["v"] != 1 {
            return None;
        }
        serde_json::from_value(message).ok()
    }
}

/// The host's playback when the server heard of it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    position: f64,
    duration: f64,
    playing: bool,
    rate: f64,
    sequence: u64,
    server_time: f64,
    epoch: String,
    generation: u64,
}

#[derive(Debug, Clone, Copy)]
struct Clock {
    /// The server's time minus ours.
    offset: f64,
    round_trip: f64,
}

#[derive(Default)]
struct Timeline {
    /// These two change with every video, and whenever the server restarts.
    epoch: String,
    generation: u64,
    state: Option<State>,
    clock: Option<Clock>,
    /// The last sequence number this host has used.
    sent: u64,
}

impl Timeline {
    fn begin(&mut self, epoch: String, generation: u64) {
        self.epoch = epoch;
        self.generation = generation;
        self.state = None;
    }

    /// `false` for a message that arrived too late.
    fn set_state(&mut self, state: State) -> bool {
        let latest = self.state.as_ref().map(|state| state.sequence);
        let current = state.epoch == self.epoch && state.generation == self.generation;
        if !current || latest.is_some_and(|latest| state.sequence <= latest) {
            return false;
        }
        self.state = Some(state);
        true
    }

    /// Takes the answer that travelled fastest, which is off by the least.
    fn set_clock(&mut self, asked_at: f64, server_time: f64, now: f64) {
        let round_trip = now - asked_at;
        let best = self
            .clock
            .is_none_or(|clock| round_trip <= clock.round_trip);
        if round_trip >= 0. && best {
            self.clock = Some(Clock {
                offset: server_time - (now + asked_at) / 2.,
                round_trip,
            });
        }
    }

    /// Good enough until the first answer.
    fn guess_clock(&mut self, server_time: f64, now: f64) {
        self.clock.get_or_insert(Clock {
            offset: server_time - now,
            round_trip: f64::INFINITY,
        });
    }

    fn playback_at(&self, now: f64) -> Option<Playback> {
        let (state, clock) = (self.state.as_ref()?, self.clock?);
        let elapsed = (now + clock.offset - state.server_time).max(0.) / 1000.;
        let mut position = state.position;
        if state.playing {
            position += elapsed * state.rate;
        }
        if state.duration > 0. {
            position = position.min(state.duration);
        }
        Some(Playback {
            position,
            duration: state.duration,
            playing: state.playing,
            rate: state.rate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(sequence: u64, generation: u64) -> State {
        State {
            position: 10.,
            duration: 100.,
            playing: true,
            rate: 1.,
            sequence,
            server_time: 5_000.,
            epoch: "e".into(),
            generation,
        }
    }

    #[test]
    fn messages_of_the_server_are_understood() {
        let joined = r#"{"v":1,"type":"joined","partyId":"p","profileId":"a","role":"guest",
            "media":{"type":"movie","mediaId":"m","videoId":"m","title":"M"},
            "participants":[{"profileId":"a","role":"guest","ready":false,"connected":true}],
            "epoch":"e","generation":2,"serverTime":1700000000000}"#;
        let Some(Message::Joined {
            media,
            state,
            participants,
            generation,
            ..
        }) = Message::parse(joined)
        else {
            panic!("not understood");
        };
        assert_eq!(media.unwrap().label(), "M");
        assert_eq!((state, participants.len(), generation), (None, 1, 2));

        let playing = r#"{"v":1,"type":"state","position":3,"duration":60,"playing":true,"rate":1,
            "sequence":4,"serverTime":1700000000000,"epoch":"e","generation":2}"#;
        assert!(
            matches!(Message::parse(playing), Some(Message::State(state)) if state.position == 3.)
        );
        let ended = r#"{"v":1,"type":"ended","reason":"Party ended"}"#;
        assert_eq!(Message::parse(ended), Some(Message::Ended));
        assert_eq!(
            Message::parse(r#"{"v":1,"type":"new"}"#),
            Some(Message::Unknown)
        );
        assert_eq!(Message::parse(r#"{"v":2,"type":"ended"}"#), None);
    }

    #[test]
    fn late_messages_are_ignored() {
        let mut timeline = Timeline::default();
        timeline.begin("e".into(), 1);
        assert!(timeline.set_state(state(2, 1)));
        assert!(!timeline.set_state(state(2, 1)));
        assert!(!timeline.set_state(state(3, 0)));
        timeline.begin("e".into(), 2);
        assert!(timeline.set_state(state(1, 2)));
    }

    #[test]
    fn a_guest_plays_where_the_host_is_now() {
        let mut timeline = Timeline::default();
        timeline.begin("e".into(), 1);
        timeline.set_state(state(1, 1));
        assert_eq!(timeline.playback_at(0.), None);
        // The server's clock is 4000 ahead. The slow answer after it is worse.
        timeline.set_clock(1_000., 5_050., 1_100.);
        timeline.set_clock(1_000., 9_000., 2_000.);
        let position = |timeline: &Timeline, now| timeline.playback_at(now).unwrap().position;
        assert_eq!(position(&timeline, 3_000.), 12.);
        assert_eq!(position(&timeline, 500_000.), 100.);
        timeline.state.as_mut().unwrap().playing = false;
        assert_eq!(position(&timeline, 3_000.), 10.);
    }

    #[test]
    fn invitations_of_other_servers_are_refused() {
        let token = |input| invite_token(input, "https://tv.example").ok();
        assert_eq!(token(" abc ").as_deref(), Some("abc"));
        assert_eq!(
            token("https://tv.example/party/abc?x=1").as_deref(),
            Some("abc")
        );
        assert_eq!(token("https://other.example/party/abc"), None);
        assert_eq!(token("https://tv.example/title/abc"), None);
    }
}
