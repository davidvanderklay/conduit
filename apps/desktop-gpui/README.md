# Conduit desktop in GPUI (experiment)

A native desktop client on GPUI 0.3 and `conduit-core`, with video from libmpv. Linux with Wayland only.
It has its own workspace, lockfile and dev shell, so no existing build includes it.

From the repository root:

```sh
nix develop ./apps/desktop-gpui -c cargo run --release --manifest-path apps/desktop-gpui/Cargo.toml
```

Run it from a terminal on your desktop. Elsewhere, such as the T3 Code terminal, put
`WAYLAND_DISPLAY=wayland-0` before the command. The app needs it to find your desktop.

Type a server address, then sign in with an email and password, or through the browser if the server
offers Google or OpenID Connect. To play one file without a server, add `-- <file or URL>`.
The session is saved in `~/.config/conduit-gpui/session.json`; it does not touch the Electron app's data.

## How video works

mpv draws with its OpenGL render API on its own thread into a Wayland subsurface that sits below the
transparent GPUI window (`src/video/wayland.rs`). The compositor blends the controls over it. A new video
frame never makes GPUI redraw, and GPUI is not patched.

Windows and macOS each need their own version of that file: a child surface under the window, fed by mpv.

## Logic that is not in the Rust core

"Here" is what this crate has: a full or reduced Rust port, or nothing. Every row except the last three exists
twice today, once in TypeScript and once in Kotlin.

| Logic | TypeScript (`apps/web/src/lib`) | Kotlin (`apps/mobile`) | Here |
|---|---|---|---|
| Continue Watching labels and order | `continue-watching.ts` | `ContinueWatching.kt` | reduced |
| Home rows and catalog titles | `home-rows.ts`, `catalog-title.ts` | `HomeRows.kt`, `CatalogTitle.kt` | reduced |
| Saving progress | `progress.ts` | `PlaybackProgressOutbox.kt`, `IncrementalProgressRepository.kt` | reduced, no offline outbox |
| Resuming the saved source | `stream-selection.ts` | `PlaybackResume.kt` | reduced |
| Audio and subtitle memory per title | `title-playback.ts` | `TitlePlayback.kt` | none |
| Automatic subtitle choice | `subtitle-selection.ts` | `SubtitleSelection.kt` | none |
| Skip intro and credits | `skip-segments.ts` | `SkipSegments.kt` | none |
| Track names | `track-display.ts` | `AudioTrackDisplay.kt` | reduced |
| Queue | `queue.ts` | `PlaybackQueue.kt` | none |
| Watch party | `watch-party.ts` | `WatchPartySession.kt` | none |
| Metadata clean-up, episode order and next episode | `metadata.ts` | not compared | reduced |
| Server API client and types | `api.ts` | not compared | reduced |
| Browser sign-in | `desktop-auth.ts` | not compared | full |

Two gaps in `conduit-core` itself: its HTTP client only builds for WebAssembly, and one malformed catalog
item makes the whole list fail to parse, so this crate parses items one by one.

## Test hooks

- `CONDUIT_GPUI_MPV="name=value,..."` sets mpv options.
- `CONDUIT_GPUI_STATS=1` prints presented and discarded frame counts when a player closes.
