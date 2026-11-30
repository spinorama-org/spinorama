#!/bin/bash
# Build the Rust library for Xcode's platform, or for the simulator standalone.

set -euo pipefail

ios_dir="$(cd "$(dirname "$0")" && pwd)"
workspace="$(cd "$ios_dir/../../.." && pwd)"
output="${1:-$ios_dir/lib/libspinorama_ios.a}"
[[ "$output" = /* ]] || output="$PWD/$output"

# Match project.yml when the library is built outside Xcode.
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"

case "${PLATFORM_NAME:-iphonesimulator}" in
    iphoneos) rust_target="aarch64-apple-ios" ;;
    iphonesimulator) rust_target="aarch64-apple-ios-sim" ;;
    *) echo "Unsupported Xcode platform: $PLATFORM_NAME" >&2; exit 1 ;;
esac

# Xcode launched from Finder may not inherit the shell's Cargo path.
cargo="$(command -v cargo || true)"
cargo="${cargo:-${CARGO_HOME:-$HOME/.cargo}/bin/cargo}"
if [[ ! -x "$cargo" ]]; then
    echo "Cargo was not found. Install Rust for the iOS build." >&2
    exit 1
fi

cd "$workspace"
target_dir="${CARGO_TARGET_DIR:-target}"
CARGO_TARGET_DIR="$target_dir" "$cargo" build --locked --release \
    -p spinorama-native-ui-ios --target "$rust_target"

library="$target_dir/$rust_target/release/libspinorama_ios.a"
if ! cmp -s "$library" "$output"; then
    mkdir -p "$(dirname "$output")"
    temporary="$(mktemp "$output.XXXXXX")"
    trap 'rm -f "$temporary"' EXIT
    cp "$library" "$temporary"
    mv -f "$temporary" "$output"
fi
echo "Rust library for $rust_target: $output"
