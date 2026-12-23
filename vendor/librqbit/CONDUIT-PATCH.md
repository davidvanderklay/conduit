# Conduit patch

Vendored from the crates.io release of librqbit 9.1.0.
Upstream: https://github.com/ikatson/rqbit
License: Apache-2.0, retained in LICENSE.

Upstream keeps everything it downloads, so a video needs as much free space as
its size. The patch adds what a rolling cache needs:

- `ManagedTorrent::forget_piece` drops a downloaded piece and deletes its data.
  The piece is downloaded again when a stream needs it.
- `ManagedTorrent::set_stream_lookahead` sets how far ahead of a stream to
  download. Upstream always uses 32 MiB.
- Seeking a stream wakes peers that have nothing to request. Upstream leaves
  them asleep for up to 5 seconds.

Every change is marked "Conduit patch" in `src`. Examples, test fixtures, the web UI,
and dev-dependencies are left out because Conduit does not build them.

Remove this Cargo patch when an upstream release can delete pieces it no longer needs.
