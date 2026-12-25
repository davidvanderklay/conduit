# Builds the AppImage. From the repository root:
#   docker build -f apps/desktop-gpui/packaging/linux/Dockerfile --output dist .
#
# Ubuntu 22.04 so that it runs on systems with glibc 2.35 or newer.
FROM ubuntu:22.04 AS base
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    bison build-essential ca-certificates curl git hwdata nasm ninja-build patchelf pkg-config python3-jinja2 \
    python3-pip squashfs-tools xz-utils \
    libasound2-dev libdrm-dev libegl-dev libexpat1-dev libffi-dev libfontconfig-dev libfreetype-dev \
    libfribidi-dev libgbm-dev libgl-dev libharfbuzz-dev libpulse-dev libssl-dev libx11-xcb-dev libxcb1-dev \
    libxcb-dri3-dev libxext-dev libxfixes-dev libxcb-xkb-dev libxpresent-dev \
    libxrandr-dev libxss-dev zlib1g-dev \
  && pip3 install --no-cache-dir meson==1.9.1
RUN curl -sSfL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.0
ENV PATH="/root/.cargo/bin:$PATH" CARGO_TARGET_DIR=/target
WORKDIR /conduit

FROM base AS p2p
COPY . .
# Its own registry: the app builds at the same time in another container, and
# Cargo's lock does not reach across, so they would unpack over each other.
RUN --mount=type=cache,id=p2p-registry,target=/root/.cargo/registry --mount=type=cache,target=/target \
  cargo build --locked --release -p conduit-p2p --bin conduit-p2p \
  && install -Dt /programs /target/release/conduit-p2p

FROM base AS libraries-build
COPY apps/desktop-gpui/packaging/linux/libraries.sh apps/desktop-gpui/packaging/linux/sources.txt /opt/libraries/
RUN /opt/libraries/libraries.sh && rm -rf /tmp/src

# Only what that installed. Releases replace this stage with a copy that
# release-caches.yml built, because it takes longer than building the app.
FROM scratch AS libraries
COPY --from=libraries-build /usr/local /

FROM base AS app
COPY --from=libraries / /usr/local
RUN ldconfig
# Rust's linker does not look there by itself.
ENV LIBRARY_PATH=/usr/local/lib
RUN curl -sSfL -o /opt/appimage-runtime \
    https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
  && echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  /opt/appimage-runtime" | sha256sum --check
COPY . .
# The default server, and what makes it a release: its version, and the address
# of the update feed without the track.
ARG VITE_API_URL CONDUIT_VERSION CONDUIT_UPDATE_FEED
RUN --mount=type=cache,target=/root/.cargo/registry --mount=type=cache,target=/target \
  for name in VITE_API_URL CONDUIT_VERSION CONDUIT_UPDATE_FEED; do \
    if [ -n "$(printenv "$name")" ]; then export "${name?}"; else unset "$name"; fi; \
  done \
  && cargo build --locked --profile dist --manifest-path apps/desktop-gpui/Cargo.toml \
  && install -Dt /programs /target/dist/conduit
COPY --from=p2p /programs /programs
RUN mkdir /out && apps/desktop-gpui/packaging/linux/appimage.sh /programs /out/conduit-linux-x86_64.AppImage

FROM scratch
COPY --from=app /out /
