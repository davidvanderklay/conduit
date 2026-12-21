#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
source "$repo_root/apps/mobile/scripts/p2p-build.sh"
native="$repo_root/apps/mobile/native/ios/$conduit_p2p_mode"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo_root/target}/mobile/$conduit_p2p_mode"

[[ "$(uname -s)" == "Darwin" ]] || {
  echo "iOS Rust libraries must be built on macOS with Xcode installed." >&2
  exit 1
}

# Keep rustc and native C dependencies on the minimum in iosApp/project.yml.
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"

# CI narrows this to the one slice each job links.
targets="${CONDUIT_IOS_TARGETS:-aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios}"
for target in $targets; do
  case "$target" in
    aarch64-apple-ios) slice=iosArm64 ;;
    aarch64-apple-ios-sim) slice=iosSimulatorArm64 ;;
    x86_64-apple-ios) slice=iosX64 ;;
    *) echo "Unknown iOS target: $target" >&2; exit 1 ;;
  esac
  rustup target add "$target"
  cargo build --manifest-path "$repo_root/packages/mobile-bridge/Cargo.toml" \
    --release --locked --no-default-features "${conduit_p2p_features[@]}" --target "$target"
  mkdir -p "$native/$slice"
  cp "$CARGO_TARGET_DIR/$target/release/libconduit_mobile.a" "$native/$slice/"
done

conduit_p2p_swift_condition=""
[[ "$conduit_p2p_mode" != p2p ]] || conduit_p2p_swift_condition=CONDUIT_P2P

# Xcode passes these settings to its Gradle phase and selects the matching archive.
cat > "$repo_root/apps/mobile/native/ios/build-mode.xcconfig" <<EOF
CONDUIT_P2P = ${CONDUIT_P2P:-0}
CONDUIT_STORE_BUILD = ${CONDUIT_STORE_BUILD:-0}
CONDUIT_NATIVE_MODE = $conduit_p2p_mode
SWIFT_ACTIVE_COMPILATION_CONDITIONS = \$(inherited) $conduit_p2p_swift_condition
EOF
