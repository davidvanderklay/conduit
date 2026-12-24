# Conduit

Conduit is a self-hosted film and television app built around Stremio-compatible
add-ons. The server synchronizes accounts, household profiles, libraries, and
watch progress. Clients fetch catalogs and media directly from add-ons and sources.

## Get started

- [Install Conduit](installation.md) on desktop, mobile, or Android TV and choose
  Stable or Nightly. Android TV support is very experimental.
- [Self-host with Docker](deployment.md#docker-compose-quick-start) using published
  server and web images.
- [Set up accounts](authentication.md) and save recovery codes.
- [Update your installation](updates.md) or [join a watch party](watch-parties.md).

![Web app showing Home with Continue Watching and add-on catalogs](assets/screenshots/web-home.png)

## What you can do

- **Profiles.** Everyone in the household has their own library, history,
  Continue Watching, and settings.
- **Add-ons.** Browse, search, and play from Stremio-compatible add-ons.
  Profiles can [share them](#sharing-add-ons-between-profiles).
- **Collections.** Put add-on catalogs, genres, and single titles together in one
  row on Home, in **Settings > Content & discovery**, or with **Add to
  collection** in a title's menu. TV shows collections but does not edit them.
  On a server with [TMDB](integrations.md#tmdb), they can also have a franchise,
  everything from an actor or director, or the shows of a network.
- **Home rows.** Reorder, rename, or hide the rows on Home for each profile, in
  **Settings > Content & discovery**, or **Settings > Home rows** on TV.
- **Library, calendar, and queue.** Save titles, see upcoming episodes, and line
  up what plays next.
- **New episodes.** [Get a notification](episode-notifications.md) on your phone or
  tablet when a show in your library has one.
- **Watch parties.** [Watch in sync](watch-parties.md) with your household or guests.
- **Trakt, Simkl, and MDBList.** [Sync history and watchlists](integrations.md).
- **Your data.** [Export a profile](portable-profile-format.md), or bring one over
  from Stremio or Nuvio with the web or desktop app.

### Sharing add-ons between profiles

A profile can use another profile's add-ons instead of keeping its own list.
Open **Add-ons**, or edit the profile, on any client:

- **Link** to a profile to always use its current add-ons. Changes there apply
  to every linked profile. When you stop linking, your own add-ons come back. If
  you had none, you keep a copy of the linked ones.
- **Copy** a profile's add-ons once, next to your own or in place of them. Later
  changes are not shared.

Both work between profiles of the same household. Linking to any profile needs a
server newer than `0.1.6`. Older servers can only link to the household's first
profile.

## Desktop app

The app for Windows, macOS, and Linux is a native program written in Rust. It
plays video with libmpv, so it handles formats and codecs that browsers do not.
See [Media compatibility](media-compatibility.md#packaged-desktop-app).

![Desktop player with its controls showing](assets/screenshots/desktop-player.jpg)

It has everything listed above, and:

- switches source or episode while you watch, and tries another source when one fails
- plays torrent sources, or opens a direct source in another player
- styles, delays, and auto-syncs subtitles, and remembers audio and subtitle
  choices per title
- skips intros and credits where the times are known, and plays the next episode
- responds to media keys
- signs in through your browser when the server uses Google or OpenID Connect
- downloads and installs [updates](updates.md) when you ask, except on Flatpak,
  which handles them itself

Administration at `/admin` is only in the web app. Watch-party invitations are
pasted into the app; it does not open their links.

These player shortcuts work on desktop and web:

| Key | Action |
| --- | --- |
| Space or K | Play or pause |
| Left / Right | Seek 10 seconds, or 30 with Shift |
| Up / Down | Volume |
| M | Mute |
| F | Fullscreen |
| C | Subtitles on or off |
| S / A | Subtitle or audio menu |
| [ / ] | Slower or faster |
| Shift+N | Next episode or queued title |

Outside the player, Tab and Shift+Tab move between buttons, Enter presses one,
and Escape goes back.

On desktop, Ctrl and + or - makes everything larger or smaller, and Ctrl+0 goes
back to the normal size. On macOS it is Cmd. The app remembers the size.

## Build and contribute

Start with [Contributing](contributing.md) to find work, ask questions, report
bugs, or help test on a device.
Use the [development guide](development.md) for the repository setup, or
[mobile and TV development](mobile-development.md) for native toolchains.
[Releases](releases.md) explains packaging and publication;
[the roadmap](roadmap.md) covers current work and planned platforms.

Conduit is under active development. Keep profile exports and instance backups.
