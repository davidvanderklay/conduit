# Conduit desktop

The desktop app, on GPUI 0.3 and `conduit-core`, with video from libmpv. It runs on Linux,
Windows and macOS. It has its own workspace, lockfile and dev shell, apart from the rest of the repository.

## Running it

### Linux

From the repository root:

```sh
nix develop ./apps/desktop-gpui -c cargo run --release --manifest-path apps/desktop-gpui/Cargo.toml
```

Run it from a terminal on your desktop. Elsewhere, such as the T3 Code terminal, put
`WAYLAND_DISPLAY=wayland-0` before the command. The app needs it to find your desktop. Under X11 it is
`DISPLAY=:0`.

### Windows

This needs Rust 1.100 or newer and the Visual Studio C++ build tools. CMake and NASM are not needed. From the
repository root:

```powershell
./apps/desktop/scripts/setup-windows.ps1   # once, downloads the pinned libmpv
cd apps/desktop-gpui
cargo run --release
```

`build.rs` links that libmpv and copies its DLL next to the program.

### macOS

This needs Rust 1.100 or newer and Xcode, whose Metal compiler builds GPUI's shaders. A Homebrew mpv is not needed.
From the repository root:

```sh
./apps/desktop/scripts/setup-macos.sh   # once, downloads the pinned libmpv
cd apps/desktop-gpui
cargo run --release
```

If `xcode-select -p` shows the command line tools, put `DEVELOPER_DIR=/Applications/Xcode.app` before the last
command. A GCC from Nix that comes before `/usr/bin` in `PATH` breaks the build.

### Using it

Pick a server with "Change server" below the form, then sign in with an email and password, or through the
browser if the server offers Google or OpenID Connect. The default server is `VITE_API_URL` at build time,
as for the web app, or else `http://localhost:3000`. To play one file without a server, add
`-- <file or URL>`.

The app keeps its files in `~/.config/conduit-gpui`, `%LOCALAPPDATA%\conduit-gpui` on Windows, or
`~/Library/Application Support/conduit-gpui` on macOS. It leaves the data of the Electron app
that came before it alone:

- `session.json`: who is signed in
- `server.json`: the chosen server, unless it is the default one
- `titles.json`: the audio, subtitles and subtitle delay picked per title
- `preferences.json`: the settings of this device
- `profile.json`: the profile that was open last
- `updates.json`: the dismissed update notices
- `app-updates.json`: the update track, and whether the app checks by itself
- `party.json`: the watch party to return to

### Torrents

Torrents play through `conduit-p2p`, a separate helper program. Without it their sources
show "Not supported yet". Build it once from the repository root, on Linux inside
`nix develop ./apps/desktop-gpui`:

```sh
cargo build --release -p conduit-p2p --bin conduit-p2p --target-dir apps/desktop-gpui/target
```

This puts it next to the app, where the app looks for it. `CONDUIT_P2P_HELPER` names another place. What it
downloads goes to `~/.cache/conduit-gpui/p2p`, `%LOCALAPPDATA%\conduit-gpui\p2p`, or
`~/Library/Caches/conduit-gpui/p2p`, and is deleted when the video closes. It is a separate program so that this app
does not have to build a torrent engine.

## Packages

`.github/workflows/release.yml` builds these for every desktop release, stable or nightly. They keep the app ID,
names and folders of the Electron app they replaced, so they install over it. The commands below make the same
packages, in `dist` at the root of the repository unless they say otherwise.

### AppImage

```sh
docker build -f apps/desktop-gpui/packaging/linux/Dockerfile --output dist \
  --build-arg VITE_API_URL=https://... --build-arg CONDUIT_VERSION=0.2.0 --build-arg CONDUIT_UPDATE_FEED=https://... .
```

All three arguments are optional. It runs on x86-64 with glibc 2.35 or newer and brings its own libmpv, built by
`packaging/linux/libraries.sh` from the pinned sources in `sources.txt`. The graphics drivers, Wayland, X11, ALSA and
fonts come from the system.

### Flatpak

The manifest is `flatpak/media.conduit.desktop.yml`. It reads the version, feed and server from `release.env` next to
it. An empty one makes a development build:

```sh
touch flatpak/release.env
flatpak-builder --user --install --install-deps-from=flathub --force-clean flatpak-build flatpak/media.conduit.desktop.yml
```

For a release, it holds `export CONDUIT_VERSION=...`, `export CONDUIT_UPDATE_FEED=...` and `export VITE_API_URL=...`.
Flatpak installs the updates, the app only announces them.

### Windows installer

Set up the build as above and install NSIS (`winget install NSIS.NSIS`), then:

```powershell
$env:VITE_API_URL = "https://..."
./apps/desktop-gpui/packaging/windows/build.ps1 -Version 0.2.0 -Feed https://...
```

It installs for the current user, without administrator rights. It is not signed. If it finds the Electron app, it
runs that app's uninstaller first, which keeps the user's data and shortcuts.

### macOS app

Set up the build as above, then:

```sh
VITE_API_URL=https://... ./apps/desktop-gpui/packaging/macos/build.sh 0.2.0 https://...
```

This makes a DMG to install and a ZIP for the update feed, for the architecture of the Mac it runs on. They need
macOS 12 or newer. The app brings its own libmpv and `conduit-p2p`. It is only signed ad hoc, so macOS blocks a
downloaded copy until it is allowed under Privacy & Security in System Settings. Avoiding that takes a Developer ID
certificate and notarization.

### Updates

`CONDUIT_UPDATE_FEED` is the address of the feed without the track, such as
`https://raw.githubusercontent.com/conduit-media/conduit/update-feeds/desktop`. Without both variables the app
never looks for updates, so a build from source does not replace itself with a release.

The app checks at the start and every 12 hours, downloads when asked to, and compares the SHA-512 sum. The AppImage
replaces its own file, and on Windows the app runs the new installer. On macOS it unpacks the ZIP next to itself,
checks the signature for damage and swaps the two apps, which needs write access to the folder it is in.

## How video works

mpv draws on its own thread into a surface that sits below the transparent GPUI window, and the system blends
the controls over it. A new video frame never makes GPUI redraw. X11 is the exception.

- **Linux with Wayland** (`src/video/wayland.rs`): mpv's OpenGL render API draws into a subsurface.
- **Linux with X11** (`src/video/x11.rs`): GPUI uses this when there is no Wayland. mpv draws off screen, and
  GPUI paints every frame. Blending two windows would need a compositor, which many window managers do not have.
  1080p60 costs about a fifth of a CPU core. 4K60 in a 4K window costs a whole one and drops a few frames.
- **Windows** (`src/video/windows.rs`): mpv presents with Direct3D 11 into a child window. The child window is
  disabled, so the mouse goes to GPUI. mpv shuts down on its own thread: it destroys its window then, and
  Windows involves the thread that owns the parent, so waiting for it on the UI thread would deadlock.
- **macOS** (`src/video/macos.rs`): mpv's OpenGL render API draws into a layer whose view sits below GPUI's, as in the
  Electron app. GPUI's view covers it, so the mouse goes to GPUI. HDR video is shown brighter than SDR white when the
  screen can do that. It does not use GPUI's `NativeView`, which takes the mouse and has to be an element of the player.

GPUI normally draws below child windows on Windows. `vendor/gpui_renderer_d3d11` is the 0.3.0 crate with one
change: `CreateTargetForHwnd(hwnd, true)`. Linux does not compile it. Drop it once GPUI has
[an option for this](https://github.com/zed-industries/gpui/pull/640).

## Logic that is not in the Rust core

"Here" is what this crate has: a full or reduced Rust port, or nothing. Every row except the last three exists
twice today, once in TypeScript and once in Kotlin.

| Logic | TypeScript (`apps/web/src/lib`) | Kotlin (`apps/mobile`) | Here |
|---|---|---|---|
| Continue Watching labels and order | `continue-watching.ts` | `ContinueWatching.kt` | reduced |
| Home rows and catalog titles | `home-rows.ts`, `catalog-title.ts` | `HomeRows.kt`, `CatalogTitle.kt` | full |
| Collections | `collections.ts` | `Collections.kt` | full |
| Saving progress | `progress.ts` | `PlaybackProgressOutbox.kt`, `IncrementalProgressRepository.kt` | reduced, no offline outbox |
| Resuming the saved source, and the source tried when it fails | `stream-selection.ts` | `PlaybackResume.kt` | full |
| Switching sources while watching | not there | `PlaybackSession.kt` | full, a clip that ends before the current position counts as failed |
| Asking whether to resume | `preferences.ts`, saved but not used | `PlaybackResume.kt` | full |
| Opening a source in another player | `external-player.ts`, `main.ts` in `apps/desktop/electron` | not compared | full, a failure is not noticed on Windows |
| Audio and subtitle memory per title | `title-playback.ts` | `TitlePlayback.kt` | full |
| Automatic subtitle choice | `subtitle-selection.ts` | `SubtitleSelection.kt` | full |
| Subtitle groups and auto sync | `subtitle-groups.ts`, `subtitle-auto-sync.ts` | not compared | full, the matching is in the core |
| Skip intro and credits | `skip-segments.ts` | `SkipSegments.kt` | full |
| Track names | `track-display.ts` | `AudioTrackDisplay.kt` | reduced |
| Search across add-ons | `search.ts` | not compared | full |
| Queue | `queue.ts`, `use-queue.ts` | `PlaybackQueue.kt` | full |
| Up-next prompt and autoplay | `player-series.tsx`, `still-watching.ts` | not compared | reduced |
| Library, watched state and marking | `library.ts`, `watch-actions.ts` | not compared | full |
| Discover | `discover-view.tsx` in `components` | not compared | full |
| Calendar | `calendar.ts` | not compared | full |
| Switching and adding profiles | `profile-preference.ts` | not compared | full, a color of your own is typed instead of picked |
| Settings | `preferences.ts`, `settings-view.tsx`, `migrate-settings.tsx` in `components` | not compared | reduced |
| Trakt, Simkl and MDBList | `integrations.ts` | not compared | full, the server does the syncing |
| Installing, ordering and removing add-ons | `addons-view.tsx` in `components` | not compared | full, no SVG logos |
| Linking and copying add-ons between profiles | `addon-sharing.ts`, `addon-source.tsx` in `components` | `AddonSharing.kt`, `AddonSourceSheet.kt` | full |
| Versions and updates | `updates.ts`, `updates-view.tsx` in `components`, `updates.ts` in `apps/desktop/electron` | not compared | full |
| Torrents | `stream-selection.ts`, `torrent.ts` in `apps/desktop/electron` | not compared | full, through the same helper |
| Media keys and what is playing | `media-session.ts` | not compared | full, through the `souvlaki` crate |
| Watch party | `watch-party.ts`, `watch-party-dialog.tsx` in `components` | `WatchPartySession.kt` | full, invitation links are pasted, not opened |
| Metadata clean-up, filling Cinemeta's gaps, episode order and next episode | `metadata.ts`, `cinemeta.ts` | not compared | reduced |
| Server API client and types | `api.ts` | not compared | reduced |
| Browser sign-in | `desktop-auth.ts` | not compared | full |

Two gaps in `conduit-core` itself: its HTTP client only builds for WebAssembly, and one malformed catalog
item makes the whole list fail to parse, so this crate parses items one by one.

## Test hooks

- `CONDUIT_GPUI_MPV="name=value,..."` sets mpv options.
- `CONDUIT_GPUI_STATS=1` prints frame counts when a player closes: presented and discarded on Wayland, drawn and
  skipped on X11, dropped on Windows and macOS.
