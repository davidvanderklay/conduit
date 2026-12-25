#!/usr/bin/env bash
# Builds the app for this Mac's architecture into dist/ at the root of the
# repository: a DMG to install, and a ZIP for the update feed. Needs what building
# the app needs (see the README).
#
#   ./apps/desktop-gpui/packaging/macos/build.sh 0.2.0 https://...
#
# Without the second argument, the address of the update feed without the track,
# the app never looks for updates. VITE_API_URL sets the default server.
set -euo pipefail
export CONDUIT_VERSION=${1:?usage: build.sh <version> [feed]}
if [[ -n ${2:-} ]]; then export CONDUIT_UPDATE_FEED=$2; else unset CONDUIT_UPDATE_FEED; fi
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
gpui=$root/apps/desktop-gpui
# The oldest system the pinned libmpv runs on.
export MACOSX_DEPLOYMENT_TARGET=12.0

cd "$root"
apps/desktop/scripts/setup-macos.sh
# The app ends with minutes of work for a single core, so the engine builds
# alongside it.
nice cargo build --locked --release -p conduit-p2p --bin conduit-p2p --target-dir "$root/target" &
p2p=$!
cargo build --locked --profile dist --manifest-path "$gpui/Cargo.toml"
wait "$p2p"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The Electron version's name, so that this one takes its place in Applications.
app="$work/conduit.app"
mkdir -p "$app/Contents/"{MacOS,Frameworks,Resources}
cp "$gpui/target/dist/conduit" "$root/target/release/conduit-p2p" "$app/Contents/MacOS"
find apps/desktop/libmpv -name '*.dylib' -type f -exec cp {} "$app/Contents/Frameworks" \;
cp apps/desktop/icons/icon.icns "$app/Contents/Resources"
sed -e "s/@VERSION@/$CONDUIT_VERSION/" -e "s/@NUMBERS@/${CONDUIT_VERSION%%-*}/" \
  -e "s/@MINIMUM@/$MACOSX_DEPLOYMENT_TARGET/" "$here/Info.plist" > "$app/Contents/Info.plist"

# build.rs also points to the libraries in this repository.
install_name_tool -delete_rpath "$root/apps/desktop/libmpv" "$app/Contents/MacOS/conduit"
foreign=$(otool -L "$app"/Contents/{MacOS,Frameworks}/* | grep $'^\t' |
  grep -vE $'^\t(@rpath|/usr/lib|/System)/' || true)
if [[ -n $foreign ]]; then
  echo "These libraries are not in the app: $foreign" >&2
  exit 1
fi

# Ad hoc: there is no developer certificate yet. The app itself comes last,
# because its signature covers the others.
codesign --force --sign - "$app"/Contents/Frameworks/* "$app/Contents/MacOS/conduit-p2p"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

arch=$(uname -m)
name=dist/conduit-$CONDUIT_VERSION-macos-${arch/x86_64/x64}
mkdir -p dist
rm -f "$name.zip"
ditto -c -k --keepParent "$app" "$name.zip"
ln -s /Applications "$work/Applications"
hdiutil create -quiet -ov -format UDZO -fs HFS+ -volname "conduit" \
  -srcfolder "$work" "$name.dmg"
ls -lh "$name".*
