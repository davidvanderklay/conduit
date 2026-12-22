#!/usr/bin/env bash
# Builds a small libmpv, what it needs and libxkbcommon into /usr/local, from the
# pinned sources in sources.txt. Runs in the container.
set -euo pipefail
here=$(dirname "$(readlink -f "$0")")
mkdir -p /tmp/src && cd /tmp/src

while read -r sum url; do
  curl -sSfL --retry 3 -o archive "$url"
  echo "$sum  archive" | sha256sum --check --quiet
  tar xf archive
done < "$here/sources.txt"
# libplacebo keeps some of its sources in submodules, which its archives lack.
git clone -q --depth 1 --recurse-submodules --shallow-submodules -b v7.360.1 \
  https://github.com/haasn/libplacebo.git
test "$(git -C libplacebo rev-parse HEAD)" = cee9b076f2c63104ccfd497fa79c39a867293ec4

with_meson() {
  local source=$1
  shift
  meson setup "$source/build" "$source" --prefix=/usr/local --libdir=lib --buildtype=release "$@"
  ninja -C "$source/build" install
  ldconfig
}

# The app uses the libwayland-client of the system it runs on, so this is the
# oldest one mpv accepts.
with_meson wayland-1.21.0 -Ddocumentation=false -Dtests=false -Ddtd_validation=false
with_meson wayland-protocols-1.47 -Dtests=false
# A libva only loads drivers up to its own version, so this is the newest one.
# It looks where the common distributions keep their drivers.
with_meson libva-2.24.1 -Dwith_glx=no -Dwith_x11=yes -Dwith_wayland=yes \
  -Ddriverdir=/usr/lib/x86_64-linux-gnu/dri:/usr/lib64/dri:/usr/lib64/dri-nonfree:/usr/lib64/dri-freeworld:/usr/lib/dri:/run/opengl-driver/lib/dri
# Ubuntu's does not know every key in the files of newer systems.
with_meson libxkbcommon-xkbcommon-1.13.1 -Denable-docs=false -Denable-tools=false -Denable-xkbregistry=false \
  -Dxkb-config-root=/usr/share/X11/xkb -Dx-locale-root=/usr/share/X11/locale
with_meson libdisplay-info-0.2.0
with_meson dav1d-1.5.5 -Denable_tools=false -Denable_tests=false
with_meson libplacebo -Dvulkan=disabled -Dopengl=disabled -Ddemos=false -Dtests=false

(cd libass-0.17.5 && ./configure --prefix=/usr/local --disable-static && make -j"$(nproc)" install)
make -C nv-codec-headers-13.0.19.0 PREFIX=/usr/local install
ldconfig

# Playing only: no encoders, muxers or devices.
(cd FFmpeg-n8.1.4 && ./configure --prefix=/usr/local --enable-shared --disable-static \
  --disable-programs --disable-doc --disable-debug --disable-avdevice --disable-encoders --disable-muxers \
  --enable-version3 --enable-openssl --enable-libdav1d --enable-ffnvcodec --enable-vaapi \
  --disable-vulkan --disable-vdpau && make -j"$(nproc)" install)
ldconfig

with_meson mpv-0.41.0 -Dcplayer=false -Dlibmpv=true -Dbuild-date=false --auto-features=disabled \
  -Dalsa=enabled -Dpulse=enabled -Diconv=enabled -Dzlib=enabled -Dvector=enabled \
  -Dgl=enabled -Dplain-gl=enabled -Degl=enabled \
  -Dwayland=enabled -Degl-wayland=enabled -Dx11=enabled -Degl-x11=enabled -Ddrm=enabled \
  -Dvaapi=enabled -Dvaapi-wayland=enabled -Dvaapi-x11=enabled -Dvaapi-drm=enabled \
  -Dcuda-hwaccel=enabled -Dcuda-interop=enabled
