# Mobile development and release

Conduit has a shared Compose Multiplatform client for Android and iOS. The
mobile app is no longer an architecture-only spike: it has the product account,
profile, catalog, library, history, and playback flows and is in release
preparation. The current distribution path is a signed universal Android APK
and an unsigned iOS IPA. Neither build is published to Google Play or the App
Store yet.

## Current product scope

The mobile client currently supports:

- first-run server selection with health and authentication-capability checks;
- the default hosted endpoint or a user-provided self-hosted endpoint;
- local sign-in, registration, recovery-code password recovery, and sign-out;
- Google or configured OpenID Connect sign-in through the system browser with
  PKCE and the `conduit://oauth/callback` deep link;
- first-account recovery-code display and household creation;
- household profiles, profile switching, profile creation/editing, kids
  profiles, avatars, [PINs](profile-pins.md), [age limits](age-limits.md), and add-ons linked or copied
  between profiles;
- synchronized profile state for installed add-ons, library items, watch
  status, history, and continue watching;
- home catalogs with per-profile order, titles, and visibility, catalog
  discovery, genre filtering, catalog search, media details, seasons,
  episodes, trailers when supplied by an add-on, stream selection, and add-on
  subtitle discovery;
- native playback with resume position, progress synchronization, seeking,
  playback speed, audio and subtitle selection, subtitle presentation options,
  touch gestures, episode navigation, background audio, and lock-screen media
  controls;
- add-on installation, enable/disable, reorder, refresh, and removal;
- profile JSON export and import with server preview, merge, and confirmed replacement;
- device preferences for appearance, navigation, playback, subtitles, and
  diagnostics;
- [notifications for new episodes](episode-notifications.md); and
- an encrypted cached profile snapshot for limited offline access to the
  synchronized library, history, and profile state.

After one successful online launch, a matching session with a known future
expiry can restore an encrypted account/profile shell and cached library and
history without waiting for the server. Older installs need an online launch
to create that shell. Library and Watch history show a stationary offline or
sync-error row with the last successful synchronization time and a Retry action.
A confirmed 401 requires sign-in again. A passed local session expiry only blocks
the cached shell until the server is reachable. Signing out
cancels pending screen work and clears the account shell, profile snapshots,
queue edits, and local progress for that account before attempting remote
session revocation.

Offline snapshots do not contain media files. Catalog, metadata, stream, and subtitle requests still go directly
from the device to the installed add-on or media source. The Conduit server
synchronizes account and profile data but does not proxy video.

On phones and tablets, **Download** on a source saves the movie or
episode for offline viewing, with its subtitles. Downloads are listed under
Library and Settings. Only links to a single file can be saved: torrents and segmented
streams (HLS, DASH) are marked as such, and so are unencrypted `http://` links,
which the app's network rules block. Transfers continue in the background, wait
for a connection, and pick up where they stopped when the source supports range
requests. Files live in private app storage, are left out of backups, and belong
to one profile of one account; signing out deletes them. Progress watched
offline syncs on the next connection and never replaces newer progress from
another device.

Android downloads one file at a time in a foreground service. On iOS the system
does the transfers itself, also while the app is suspended. Closing the app from
the app switcher stops them, and they continue once it is open again.

The following are deliberately outside the current mobile release scope:

- downloads on Android TV, and downloading torrents or segmented streams;
- casting and remote-control integrations;
- PiP validation across the physical-device matrix;
- connecting Trakt, Simkl, or MDBList in the app: that is done on web or desktop,
  and the server then syncs mobile playback too;
- debrid provider, Jellyfin, or Plex integrations;
- push notifications and background catalog refresh ([new episodes](episode-notifications.md)
  are scheduled on the device from dates the app already has); and
- store distribution, automated store submission, and production signing for
  iOS.

## Repository layout

- `apps/mobile/composeApp`: shared Compose UI, account and profile flows,
  networking, state, preferences, and the expect/actual player boundary;
- `apps/mobile/iosApp`: the small Swift/UIKit host and generated Xcode project;
- `packages/mobile-bridge`: the Rust C ABI used by live domain calls, the
  retained local architecture fixture, and native bridge tests;
- `packages/core`: shared Rust add-on, stream selection, progress, episode,
  library, calendar, and track policy;
- `packages/p2p`: the torrent engine for P2P sources; and
- `apps/mobile/scripts`: native Rust library and iOS IPA packaging helpers.

The iOS host directory and target retain the historical `ConduitMobileSpike`
name. The product bundle identifier on both platforms is
`media.conduit.mobile`.

The shared app uses Kotlin 2.3.0, Compose Multiplatform 1.10.0, Android Gradle
Plugin 8.10.1, and Ktor 3.5.1. Android playback uses Media3 1.10.1 with an
experimental libmpv fallback. iOS playback uses the pinned NuvioMedia MPVKit
revision in `apps/mobile/iosApp/project.yml`.

## Platform-neutral checks

Run these from the repository root:

```sh
cargo test -p conduit-core -p conduit-mobile
cargo fmt --all -- --check
cargo clippy -p conduit-mobile --all-targets -- -D warnings
cd apps/mobile
./gradlew :composeApp:compileCommonMainKotlinMetadata
```

The Gradle tasks require JDK 17. iOS compilation and packaging require macOS
and Xcode. The mobile workflows run common checks in CI through the Android and
iOS-specific workflows:

- `.github/workflows/mobile-android.yml` builds the Rust Android libraries,
  runs JVM tests, and assembles a debug APK;
- `.github/workflows/mobile-ios.yml` builds the Rust Apple libraries and runs
  the iOS simulator test target; and
- `.github/workflows/release-android.yml` packages the universal Android APK;
- `.github/workflows/release-ios.yml` packages the iOS IPA. Each accepts its own
  component tag or a manual build-only run.

## Android development

Install Android Studio, JDK 17, SDK Platform 36, Build Tools 36, NDK
28.2.13676358, Rust through `rustup`, and the pinned `cargo-ndk`:

```sh
cargo install cargo-ndk --version 3.5.4 --locked
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358" \
  apps/mobile/scripts/build-rust-android.sh
cd apps/mobile
./gradlew :composeApp:installDebug
adb shell am start -n media.conduit.mobile/.MainActivity
```

Android supports API 26 and newer. The debug build includes ARM64, 32-bit
ARM, and x86_64 native libraries. Keep SDK paths in `local.properties`; do not
commit them.

For an emulator connected to a development server on the host, use
`http://10.0.2.2:3000` as the server URL. The app accepts HTTP for local
development addresses and requires HTTPS for non-local servers.

If the emulator cannot reach the host through `10.0.2.2`, forward the local API
port over adb and use `http://localhost:3000` in the app:

```sh
adb -s emulator-5554 reverse tcp:3000 tcp:3000
```

Replace the serial with the device from `adb devices` and both ports with your
API port if different. Each emulator needs its own forwarding rule. Remove it
when finished with `adb -s emulator-5554 reverse --remove tcp:3000`.

### Release build

The release build uses R8. `composeApp/proguard-rules.pro` keeps only what native
code finds by name, so add a rule there when a new library calls back into Kotlin
from C or Rust. Test the signed release APK on a device after changing it, because
a missing rule compiles and then fails at runtime. For local testing, point the
`ANDROID_KEYSTORE_FILE`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and
`ANDROID_KEY_PASSWORD` variables at a debug keystore.

`composeApp/src/androidMain/baselineProfiles/home.txt` lists the code that Android
compiles ahead of time for launch and Home scrolling. Stale entries are ignored,
so refresh it only after large Home or startup changes. This needs Android 14 or
newer:

1. Locally, set `isMinifyEnabled = false` and empty `home.txt`. Build and install
   the release APK, then sign in.
2. Run `adb shell cmd package compile --reset media.conduit.mobile` to clear old
   profile data. Relaunch the app twice, and scroll Home down, up, and along its
   rows.
3. Save the profile, wait a few seconds, and copy it off the device:

   ```sh
   adb shell am broadcast -a androidx.profileinstaller.action.SAVE_PROFILE \
     media.conduit.mobile/androidx.profileinstaller.ProfileInstallReceiver
   adb shell pm dump-profiles --dump-classes-and-methods media.conduit.mobile
   adb shell cat /data/misc/profman/media.conduit.mobile-primary.prof.txt > raw.txt
   ```

4. Restore `isMinifyEnabled = true`, but leave `home.txt` empty. In `apps/mobile`,
   run `./gradlew :composeApp:expandReleaseArtProfileWildcards`, then
   `scripts/update-baseline-profile.py raw.txt`. The script writes `home.txt`
   without the rules that libraries already ship.

The focused Android checks are:

```sh
cd apps/mobile
./gradlew :composeApp:testDebugUnitTest :composeApp:assembleDebug
./gradlew :composeApp:connectedDebugAndroidTest
```

Exercise server validation, local sign-in and registration, recovery codes,
household creation, profile switching, add-on installation, catalog search,
stream selection, playback, watch progress, subtitle and audio selection,
background audio and notification controls, rotation, and the OAuth deep link. Verify
that the cached library and history remain visible after stopping the server,
and that signing out removes access to the cached session.

On NixOS, Android's generic Linux binaries may need an FHS environment. If
AAPT2 or the NDK compiler cannot start, stop existing Gradle daemons and run
the Gradle command inside an appropriate `steam-run` or equivalent FHS shell.

## Android TV

Android TV and Google TV support is very experimental. For installation and
phone sign-in, see [TV setup](installation.md#android-tv-and-google-tv).

The same APK runs on Android TV and Google TV. `MainActivity` detects the
television UI mode and installs the TV presentation
(`composeApp/src/androidMain/kotlin/media/conduit/mobile/tv`); phones and tablets
keep the mobile interface. The manifest declares the Leanback launcher entry, a
home-screen banner, and optional touch input.

The TV screens are a separate presentation over the shared logic. Account,
profile sync, stream resolution, and the playback session stay in the shared
composables, which hand their state to `TvPresentation` at a few render points
(`TvPresentation.kt` in `commonMain`). Add TV behavior there rather than
forking the shared logic.

Every control must work with a remote:

- D-pad moves focus, Select activates, Back closes the top layer first.
- White marks focus and nothing else. The accent color (`TvColors.Amber`) marks
  what is selected, on, or in progress.
- Closing a panel returns focus to the control that opened it.
- A long press of Select, or the Menu key, opens the action menu for a title.
- In the player, with controls hidden, Left and Right seek, Select toggles
  playback, and Up or Down shows the controls.
- Text fields open the on-screen keyboard on Select and release focus on Up
  and Down.

Test with real key events, not accessibility clicks:

```sh
adb shell input keyevent KEYCODE_DPAD_DOWN
adb shell input keyevent KEYCODE_DPAD_CENTER
adb shell input keyevent --longpress KEYCODE_DPAD_CENTER
adb shell input keyevent KEYCODE_BACK
```

Events injected this way come from a virtual keyboard, so TV code must not
depend on the input device reporting a D-pad source.

A TV usually has no browser, clipboard, or share sheet. Sign-in with a phone
uses the pairing flow in [Authentication](authentication.md#television-sign-in),
and watch-party invitations are shared and received through QR codes
([Watch parties](watch-parties.md#joining-from-a-tv)). The mini player, touch
gestures, and hold-to-speed are not offered on TV. Profile import and export
use a system document picker when available, with a phone/browser handoff
otherwise. See [Profile import and export](#profile-import-and-export).
Web-only preferences are not offered on TV.

Hardware decoding, HDR, audio passthrough, and real remotes still need a
physical-device pass; the emulator covers navigation and ordinary playback.

## iOS development

Install Xcode and its command-line tools, XcodeGen, JDK 17, and Rust through
`rustup`:

```sh
apps/mobile/scripts/build-rust-ios.sh
cd apps/mobile
./gradlew :composeApp:allTests
cd iosApp
xcodegen generate
open ConduitMobileSpike.xcodeproj
```

The generated project resolves the pinned MPVKit package through Swift Package
Manager. The first Xcode build downloads its package and binary framework
dependencies. The Compose app owns the shared UI and playback controls while
the Swift/UIKit host owns the native player, decoded frames, audio session,
PiP, and orientation handoff.

The app requires iOS 15 or newer. The normal app is portrait-oriented; the
player takes ownership of both landscape orientations and restores portrait
when playback closes. For a device build, select a development team in Xcode.
No signing identity is committed to the repository.

iOS Settings > Playback > Player includes **Play audio alongside other apps**.
It is off by default and saved on this device. Off uses exclusive playback
so Conduit can show lock-screen and Control Center controls. On mixes with
other apps, including while locked, and disables those system controls.
Changing the setting updates the active player without reloading the stream.
Both the host audio session and mpv use the selected policy; locking and
unlocking no longer change it.

To check this on a physical device, enable the setting, start audio in another
app, then play Conduit. Confirm both remain audible after switching apps,
entering PiP, and locking the device. Disable it and confirm Conduit's
lock-screen play, pause, and seek controls work. Repeat with an audio-track
change to exercise mpv output reinitialization, and reopen the app to confirm
the preference persists. Turning mixing back on does not automatically resume
audio paused in another app.

Exercise the same account, profile, add-on, catalog, playback, progress,
subtitle, audio, and OAuth cases as Android. Also test background/foreground,
lock-screen and Control Center commands, rotation, interruptions, repeated
player open/close cycles, PiP, and memory cleanup on a physical iPhone and iPad. The Apple mobile target is
GPLv3; see [`apps/mobile/iosApp/LICENSE`](https://github.com/davidvanderklay/conduit/blob/main/apps/mobile/iosApp/LICENSE) and
[`THIRD_PARTY_NOTICES.md`](https://github.com/davidvanderklay/conduit/blob/main/THIRD_PARTY_NOTICES.md) before distributing a
release.

## Mobile authentication and storage

The app stores the selected server and device preferences in platform settings.
The bearer session, pending OAuth request, and cached profile snapshot use the
platform secure store:

- Android uses an AES-GCM value encrypted by a non-exportable Android Keystore
  key;
- iOS uses a Keychain item scoped to this device; and
- both platforms keep the server URL with the session, so a token is never
  sent to a different selected server.

Mobile OAuth uses the system browser. The app creates a PKCE verifier, starts a
short-lived request at `/v1/auth/mobile/start`, saves the pending request before
opening the browser, and receives only a one-time code at
`conduit://oauth/callback`. The app verifies the request ID and exchanges the
code and verifier at `/v1/auth/mobile/exchange` for a mobile bearer
session. A cancelled, mismatched, expired, or replayed callback must not create
a session.

The server-side authentication model is documented in
[Authentication and account recovery](authentication.md).

## Release packaging

Create a component tag to release one mobile app:

```sh
git tag android/v0.2.0
git push origin android/v0.2.0
# Use ios/v0.2.0 for an independent iOS release.
```

The very experimental TV implementation uses the same Android module, app ID,
signing key, and universal APK as phones. `android/v*` releases cover both
phone and TV support. There is no separate TV flavor to
package.

Each component workflow publishes its artifact with its own GitHub release:

- `conduit-<version>-android-universal.apk`, a signed APK containing ARM64,
  32-bit ARM, and x86_64 native libraries, plus a SHA-256 checksum;
- `conduit-<version>-ios-unsigned.ipa`, an arm64 device IPA, plus a SHA-256
  checksum.

Android release signing requires the four `ANDROID_KEYSTORE_*` Actions secrets
described in [Releases](releases.md#android). The same keystore must be kept
for every update. iOS packaging intentionally disables code signing and is
useful for sideloading environments or a later signing step. It is not a
store-ready submission.

To build without publishing a tag, run **Android release** or **iOS release**
manually. For local IPA packaging, use
the commands in [Releases](releases.md#ios).

### Mobile hardening checks

Foreground and connectivity events share a coalesced refresh queue. Periodic
profile and continue-watching refreshes stop when the application is inactive;
failed profile refreshes back off to at most sixteen minutes. Authentication
failures preserve queued progress edits without consuming retry attempts.
The app's Reduce animations preference and the operating system motion setting
both disable optional shared transitions and fades. Screen readers keep player controls
from automatically hiding. Shared loading indicators are stationary.

New offline-state labels and library/history labels use Compose resources.
English remains the only translation. Other screens still contain inline
English strings and need migration before a translated release.

The Android workflow runs the encrypted cold-start/cache UI test on an emulator.
For a focused local run, use a dedicated emulator with no server listening on
its loopback port 18745:

```sh
cd apps/mobile
./gradlew :composeApp:connectedDebugAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.class=media.conduit.mobile.OfflineExperienceTest
```

The test writes synthetic account/profile fixtures to the test app's stores and
verifies Library, Watch history, Retry, and activity recreation. Capture screenshots
separately through the Device panel. Use an isolated emulator rather than an
installation containing real data.
Physical-device battery, codecs, interruption handling, PiP, and repeated-player
memory checks are still required before calling the hardening milestone complete.
iOS native changes require the existing macOS simulator workflow and device pass.

### Previous-session diagnostics

Mobile diagnostics retain the current process session and two previous sessions,
up to 128 KiB each. Copy Logs, Share Logs, and Copy Reproduction include previous
sessions without applying the current screen's filters. Clear Logs clears the
current buffer and both retained sessions. Android stores these files outside
app backups; iOS stores them in Application Support. Logs are local and redacted
before persistence.

The serial writer publishes an atomic snapshot at most every 250 ms during
continuous logging. A crash may lose the most recent pending events, but cannot
partially overwrite the last completed snapshot. Previous sessions have an
unknown termination cause: force-stop, OS eviction, and a crash are not
distinguished. Verbose events still require Debug logging. Native iOS events
include player identity and whether they originated on the main thread.

To verify on a device, generate logs, force-stop and reopen the app, then export
logs from Settings. Repeat through four launches to check that only two previous
sessions remain. Clear Logs, wait for the writer, and reopen to confirm old
events are gone. Check playback replacement with Debug logging enabled; the
export should contain native player create/load/destroy markers.

## Profile import and export

Open Settings > Profile data, then choose Export profile or Import profile.
Android and iOS use their system document pickers. Imports accept UTF-8 JSON
up to 10 MiB and show the server preview before applying changes. Merge is
the default. Replace requires confirmation because it removes the target
profile's library, history, and add-ons. Both modes update the profile name
and kids setting. Device preferences remain local.

Add-on URLs are excluded from exports unless explicitly selected because they
can contain credentials. Mobile clients preserve optional archive fields when
sending a selected file to the server. See [Portable profile format](portable-profile-format.md).

Android TV checks for document picker activities and excludes the stock TV
framework stubs. TVs without a picker show a phone/browser handoff with the
web address advertised by `/v1/auth/config`. Sign in on that device, select
the same profile, and open profile data in Settings. Older servers without
`webUrl` still show these instructions. TV users can also choose this route
when their installed file picker is difficult to use with a remote.

## Optional P2P builds

GitHub Android APK and iOS IPA releases include P2P. Local builds exclude it
unless enabled explicitly. To include the native torrent engine locally, use
the same flag for the Rust build and Gradle invocation:

```sh
CONDUIT_P2P=1 apps/mobile/scripts/build-rust-android.sh
cd apps/mobile
CONDUIT_P2P=1 ./gradlew :composeApp:assembleDebug
```

The iOS Rust build script accepts the same flag. `CONDUIT_P2P=0` selects an
engine-free native library and disabled Kotlin sources. Artifacts and host JNI
libraries live in separate `direct` and `p2p` directories. Never copy libraries
between modes. `CONDUIT_STORE_BUILD=1` rejects `CONDUIT_P2P=1` in both scripts
and Gradle. App Store and Play Store builds must set `CONDUIT_STORE_BUILD=1`
and `CONDUIT_P2P=0`. Store builds remain direct-playback builds; exclusion alone does
not establish store policy compliance.

In enabled builds, **Settings > Playback > Allow P2P sources** is on by default.
Turning it off makes torrents unplayable and stops an active transfer. Direct
builds show the switch disabled.

Enabled builds accept add-on info hashes, magnets, file indices, and tracker
hints. They resolve one torrent, use its largest file when it is supported video, or
present file selection when necessary, and feed a token-protected loopback URL to the
existing native player. Add-on HTTP headers are not forwarded to that endpoint.
Direct URLs retain the existing playback path. The desktop app runs the same
engine in a separate helper program. The web app plays HTTP sources only.

Torrents play on any network, like other streams.
The engine finds peers through DHT, the torrent's trackers, and a few public
trackers, and connects over TCP and uTP. It disables uploads, inbound TCP, LAN
discovery, and UPnP. It limits peers to 80, download speed to 8 MiB/s, and
concurrent HTTP readers to four.

A torrent gets 90 seconds to start before the error panel appears, and other sources
get 30. The opening cover shows what a torrent is waiting for. It keeps loading behind
the panel, so Retry goes on waiting instead of starting over.

Storage is temporary. Only the selected file is downloaded, along with the pieces
it shares with its neighbors. The cache holds up to 2 GiB, or less when that would
leave under 512 MiB free. A video that fits is downloaded whole. When playback starts
on mobile data, a hotspot, or in Low Data Mode, the cache is 512 MiB, so that less is
downloaded and never watched.

A larger video is kept only around the viewer (`packages/p2p/src/cache.rs`). Three
quarters of the cache are for the part ahead, shared between open readers. Every
500 ms the engine deletes the pieces farthest from the viewer until the cache fits,
except at the start and end of the video, where players read the index. It frees
their space inside the file, and downloads them again when a reader needs them. This
uses a patched librqbit; see `vendor/librqbit/CONDUIT-PATCH.md`. Playback needs room
for a 256 MiB cache. On a filesystem that cannot free part of a file, the whole
video must fit.

Playback stops when other apps leave under 256 MiB free. Closing, switching,
cancellation, or turning off P2P sources stops the engine and deletes its session
directory. The next engine start sweeps abandoned directories
under an exclusive cache lock.

For a local, owned-video integration fixture:

```sh
CONDUIT_FIXTURE_HOST=10.0.2.2 cargo run -p conduit-p2p --example local-swarm -- /path/to/video.mp4
```

The example prints an emulator-accessible source URL. Supply it as the
`p2pFixture` instrumentation argument to `media.conduit.mobile.P2pPlaybackTest`.
That test exercises both Android players, seeks, pause/resume, policy shutdown,
and cache cleanup. Android and iOS CI compile both build modes, but iOS pull
requests only build with P2P on; the other mode runs after merging to `main`.
iOS playback still needs verification on macOS and physical devices.
