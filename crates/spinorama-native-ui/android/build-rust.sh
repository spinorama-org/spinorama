#!/bin/bash
# Build the Rust .so for Android and stage it into the Gradle host.
# Requires: rustup target aarch64-linux-android, cargo-ndk
# (`cargo install cargo-ndk`), Android NDK 27.x (ANDROID_NDK_HOME
# or ~/Library/Android/sdk/ndk/<version>).
set -euo pipefail

ANDROID_DIR="$(cd "$(dirname "$0")" && pwd)"
WORKSPACE_ROOT="$(cd "$ANDROID_DIR/../../.." && pwd)"

if [ -z "${ANDROID_HOME:-}" ]; then
    if [ -d /opt/homebrew/share/android-commandlinetools ]; then
        ANDROID_HOME=/opt/homebrew/share/android-commandlinetools
    else
        ANDROID_HOME="$HOME/Library/Android/sdk"
    fi
fi
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    for candidate in "$ANDROID_HOME/ndk"/*; do
        [ -d "$candidate" ] && ANDROID_NDK_HOME="$candidate"
    done
fi
export ANDROID_HOME ANDROID_SDK_ROOT="$ANDROID_HOME" ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-}"

cd "$WORKSPACE_ROOT"
cargo ndk -t arm64-v8a -P 26 \
    -o "$ANDROID_DIR/gradle/app/src/main/jniLibs" \
    build -p spinorama-native-ui-android --release
echo "OK: $ANDROID_DIR/gradle/app/src/main/jniLibs/arm64-v8a/libspinorama_android.so"
