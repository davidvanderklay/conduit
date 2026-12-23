# Project roadmap

This roadmap communicates direction, not release guarantees. Security,
portability, reliable playback, and a coherent film/television experience take
priority over feature count.

## Recently finished

- A native desktop app that replaces the Electron one
- An Android TV interface with remote navigation, phone sign-in, and profiles
- Trakt, Simkl, and MDBList sync
- Watch parties
- Home row customization, and add-ons shared between profiles
- Separate Stable and Nightly releases for each component

## Current: mobile release hardening

The shared iOS and Android clients are in use, and the near-term work is
[release hardening](https://github.com/davidvanderklay/conduit/issues/9):

- Device-matrix testing across real Android hardware, emulators, and supported
  iOS versions
- Production crash, playback, lifecycle, and memory validation
- App signing, store metadata, sideloading, and distribution decisions
- Accessibility, localization, and release-quality polish
- Clear user-facing handling for unsupported streams and unavailable add-ons

The current client already includes shared browsing, profiles, library,
history, progress synchronization, secure session storage, OAuth callbacks,
native playback, track controls, deep-link return from OAuth, and encrypted
offline profile snapshots. The snapshots do not include media downloads.

The mobile client remains a native product surface rather than a wrapped web
page. Playback, lifecycle, orientation, and secure storage use platform-native
adapters behind shared Compose presentation.

## Current: experimental Android TV

The Android APK now includes a very experimental Android TV and Google TV
interface with remote navigation, phone sign-in, profile selection, browsing,
playback, and watch-party QR handoff. See [TV setup](installation.md#android-tv-and-google-tv).
Physical-device validation for hardware decoding, HDR, audio passthrough, and
real remotes is still needed.

## Next: tvOS

tvOS remains a planned target. It would follow the Android TV interface, whose
remaining work is large-screen accessibility and reliable long-form playback on
real devices.

## Open requests

These are open for discussion and have no order or date:

- [Notify about new episodes](https://github.com/davidvanderklay/conduit/issues/335)
- [Cloudstream plugins](https://github.com/davidvanderklay/conduit/issues/330)
- [Offline downloads](https://github.com/davidvanderklay/conduit/issues/328)
- [More themes and layout options](https://github.com/davidvanderklay/conduit/issues/326)
- [Profile PINs and content rating limits](https://github.com/davidvanderklay/conduit/issues/324)
- [Collections](https://github.com/davidvanderklay/conduit/issues/323)

## Public access

An optional default public Conduit instance is a longer-term goal. It requires
substantial operational work before launch:

- Abuse prevention and rate limits
- Capacity planning
- Privacy and retention policies
- Moderation and legal review
- Reliable account recovery
- Observability without logging sensitive add-on or authentication data
- Clear separation from independent add-ons and media sources

Self-hosting will remain a core deployment model.

## Jellyfin and Plex

Jellyfin and Plex integration is a high-value future direction because it keeps
Conduit focused on film and television while unifying personal and add-on-based
libraries.

Potential capabilities:

- Browse personal server libraries alongside add-on catalogs
- Resolve duplicate titles across sources
- Synchronize watch state and continue-watching progress
- Choose between local-server and add-on streams
- Send supported downloads into a user's own Jellyfin/Plex library workflow
- Preserve a single Conduit progress view while respecting source ownership

Downloading from add-on sources into a media server requires careful technical,
security, and legal design. Any implementation must be explicit, user-controlled,
compatible with the source, and must not imply that Conduit supplies content.

Local-file support may arrive through the same personal-media abstraction rather
than as an unrelated file browser.

## Supporting platform work

- Invitations and account approval
- Multiple carefully scoped instance administrators
- Improved linked-account and OAuth-rotation controls
- Passkeys
- [Signed and notarized macOS releases](https://github.com/davidvanderklay/conduit/issues/25)
- Backup/restore tooling and audit events
- Performance and accessibility work across clients

## Explicitly outside the current scope

Conduit is not currently planning to become a general-purpose media inbox or
personal knowledge application. These are intentionally outside the roadmap:

- YouTube subscriptions
- RSS reading
- Podcast management
- Audiobook libraries
- General music playback

Those areas have different metadata, playback, queue, discovery, and rights
models. Expanding into them would dilute the film/television experience without
enough shared value. The scope can be reconsidered only if a future use case
fits Conduit's core model rather than adding an unrelated product.
