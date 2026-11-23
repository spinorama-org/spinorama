#!/bin/bash
# Type-check the Android host crate. Mirrors the gpui-toolkit
# showcase recipe: NDK clang is wired in through the cc env vars.
set -euo pipefail

ANDROID_DIR="$(cd "$(dirname "$0")" && pwd)"
WORKSPACE_ROOT="$(cd "$ANDROID_DIR/../../.." && pwd)"
SDK_ROOT="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/homebrew/share/android-commandlinetools}}"
NDK_VERSION="${ANDROID_NDK_VERSION:-27.2.12479018}"
BIN="$SDK_ROOT/ndk/$NDK_VERSION/toolchains/llvm/prebuilt/darwin-x86_64/bin"

CC_aarch64_linux_android="$BIN/aarch64-linux-android35-clang" \
CXX_aarch64_linux_android="$BIN/aarch64-linux-android35-clang++" \
AR_aarch64_linux_android="$BIN/llvm-ar" \
    cargo check --manifest-path "$WORKSPACE_ROOT/Cargo.toml" \
        -p spinorama-native-ui-android --target aarch64-linux-android
