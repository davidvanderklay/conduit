#!/usr/bin/env bash
# Puts the built programs and their libraries into an AppImage.
# Runs in the container: appimage.sh <folder with the programs> <output file>
set -euo pipefail
here=$(dirname "$(readlink -f "$0")")
programs=$1 output=$2
dir=$(mktemp -d)

install -Dm755 -t "$dir/usr/bin" "$programs/conduit-gpui" "$programs/conduit-p2p"
install -Dm644 "$here/media.conduit.gpui.desktop" -t "$dir"
install -Dm644 "$here/../../../desktop/icons/icon.png" "$dir/media.conduit.gpui.png"
install -Dm644 "$here/sources.txt" "$dir/usr/share/doc/conduit/libraries.txt"
ln -s media.conduit.gpui.png "$dir/.DirIcon"
ln -s usr/bin/conduit-gpui "$dir/AppRun"

# These come from the system: its C library, graphics drivers and what those
# load too, and fonts. A second copy would clash with them. The list is
# https://github.com/AppImageCommunity/pkg2appimage/blob/master/excludelist,
# reduced to what this app uses.
system='^(ld-linux-x86-64|lib(c|dl|m|mvec|pthread|resolv|rt|util|stdc\+\+|gcc_s|EGL|GLdispatch|drm|gbm|X11|X11-xcb|xcb|wayland-client|asound|fontconfig|freetype|harfbuzz|fribidi|expat|uuid|z))\.so'
libraries=$(ldd "$dir"/usr/bin/*)
if grep 'not found' <<< "$libraries" >&2; then exit 1; fi
# Not everything ldd lists: some of it only serves the system's libraries.
bundle() {
  local name path
  for name in $(patchelf --print-needed "$1"); do
    [[ $name =~ $system || -e $dir/usr/lib/$name ]] && continue
    path=$(awk -v name="$name" '$1 == name {print $3; exit}' <<< "$libraries")
    install -Dm644 "$path" "$dir/usr/lib/$name"
    bundle "$path"
  done
}
for program in "$dir"/usr/bin/*; do bundle "$program"; done

strip --strip-unneeded "$dir"/usr/lib/*
# Not LD_LIBRARY_PATH: the browser and other programs the app opens would
# load these libraries too.
patchelf --set-rpath '$ORIGIN/../lib' "$dir"/usr/bin/*
for library in "$dir"/usr/lib/*; do patchelf --set-rpath '$ORIGIN' "$library"; done

mksquashfs "$dir" /tmp/app.squashfs -root-owned -noappend -quiet -comp zstd -Xcompression-level 19
cat /opt/appimage-runtime /tmp/app.squashfs > "$output"
chmod +x "$output"
