#!/usr/bin/env bash
# Builds the Flatpak bundle into dist/ at the root of the repository. Needs
# flatpak and flatpak-builder.
#
#   ./apps/desktop-gpui/packaging/flatpak/build.sh 0.2.0
#
# More arguments go to flatpak-builder. Where FUSE is not available it needs
# --disable-rofiles-fuse.
#
# VITE_API_URL sets the default server. The bundle belongs to no repository, so
# the app does not update itself: a newer bundle has to be installed over it.
set -euo pipefail
version=${1:?usage: build.sh <version> [options]}
here=$(dirname "$(readlink -f "$0")")
cd "$here/../../../.."

{
  echo "export CONDUIT_VERSION='$version'"
  if [[ -n ${VITE_API_URL:-} ]]; then echo "export VITE_API_URL='$VITE_API_URL'"; fi
} > "$here/release.env"
trap 'rm -f "$here/release.env"' EXIT

flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak-builder --user --install-deps-from=flathub --force-clean --default-branch=nightly "${@:2}" \
  --repo=flatpak-repo flatpak-build "$here/media.conduit.gpui.yml"
mkdir -p dist
flatpak build-bundle flatpak-repo "dist/conduit-gpui-$version-linux-x86_64.flatpak" media.conduit.gpui nightly \
  --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
ls -lh dist/*.flatpak
