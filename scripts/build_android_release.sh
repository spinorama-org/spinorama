#!/usr/bin/env bash
# Build and sign the Android release APK and AAB locally.
#
# Signing credentials are read from environment variables:
#   SPINORAMA_ANDROID_KEYSTORE
#   SPINORAMA_ANDROID_STORE_PASSWORD
#   SPINORAMA_ANDROID_KEY_ALIAS
#   SPINORAMA_ANDROID_KEY_PASSWORD
#
# If none of those variables are set, falls back to the local release keystore
# under ~/.config/spinorama/android-release.jks (alias "spinorama") and
# ~/.config/spinorama/android-release.password when present.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ANDROID_DIR="$REPO_ROOT/crates/spinorama-native-ui/android"
GRADLE_DIR="$ANDROID_DIR/gradle"
OUT_DIR="$REPO_ROOT/build/native/android"

VERSION="$(python3 -c 'import sys; sys.path.insert(0, "'"$REPO_ROOT"'"); import scripts.sync_version as sv; print(sv.read_workspace_version())')"

# Android SDK & NDK detection (matching build-rust.sh)
if [ -z "${ANDROID_HOME:-}" ]; then
    if [ -d /opt/homebrew/share/android-commandlinetools ]; then
        ANDROID_HOME=/opt/homebrew/share/android-commandlinetools
    else
        ANDROID_HOME="$HOME/Library/Android/sdk"
    fi
fi
export ANDROID_HOME ANDROID_SDK_ROOT="$ANDROID_HOME"

# Prefer Android Studio's bundled JBR when JAVA_HOME is not set.
if [ -z "${JAVA_HOME:-}" ] && [ -d "/Applications/Android Studio.app/Contents/jbr/Contents/Home" ]; then
    export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
fi

# Signing credentials: honor explicit env vars, or fall back to ~/.config/spinorama/.
if [ -z "${SPINORAMA_ANDROID_KEYSTORE:-}" ] \
    && [ -z "${SPINORAMA_ANDROID_STORE_PASSWORD:-}" ] \
    && [ -z "${SPINORAMA_ANDROID_KEY_ALIAS:-}" ] \
    && [ -z "${SPINORAMA_ANDROID_KEY_PASSWORD:-}" ]; then
    DEFAULT_KEYSTORE="$HOME/.config/spinorama/android-release.jks"
    DEFAULT_PASSWORD_FILE="$HOME/.config/spinorama/android-release.password"
    if [ -f "$DEFAULT_KEYSTORE" ] && [ -f "$DEFAULT_PASSWORD_FILE" ]; then
        export SPINORAMA_ANDROID_KEYSTORE="$DEFAULT_KEYSTORE"
        export SPINORAMA_ANDROID_KEY_ALIAS="${SPINORAMA_ANDROID_KEY_ALIAS:-spinorama}"
        PASS="$(tr -d '\r\n' < "$DEFAULT_PASSWORD_FILE")"
        export SPINORAMA_ANDROID_STORE_PASSWORD="$PASS"
        export SPINORAMA_ANDROID_KEY_PASSWORD="$PASS"
        unset PASS
    fi
fi

for var in SPINORAMA_ANDROID_KEYSTORE SPINORAMA_ANDROID_STORE_PASSWORD SPINORAMA_ANDROID_KEY_ALIAS SPINORAMA_ANDROID_KEY_PASSWORD; do
    if [ -z "${!var:-}" ]; then
        echo "error: $var is not set; export all four SPINORAMA_ANDROID_* signing variables." >&2
        exit 1
    fi
done

if [ ! -f "$SPINORAMA_ANDROID_KEYSTORE" ]; then
    echo "error: keystore file not found: $SPINORAMA_ANDROID_KEYSTORE" >&2
    exit 1
fi

echo "==> Building Rust native library for Android (arm64-v8a)..."
bash "$ANDROID_DIR/build-rust.sh"

echo "==> Building signed Android APK and AAB for version $VERSION..."
(
    cd "$GRADLE_DIR"
    ./gradlew --no-daemon assembleRelease bundleRelease
)

APK_SRC="$GRADLE_DIR/app/build/outputs/apk/release/app-release.apk"
AAB_SRC="$GRADLE_DIR/app/build/outputs/bundle/release/app-release.aab"

if [ ! -f "$APK_SRC" ]; then
    echo "error: expected signed APK not found: $APK_SRC" >&2
    exit 1
fi
if [ ! -f "$AAB_SRC" ]; then
    echo "error: expected signed AAB not found: $AAB_SRC" >&2
    exit 1
fi

mkdir -p "$OUT_DIR"
APK_DST="$OUT_DIR/Spinorama-${VERSION}-arm64-v8a.apk"
AAB_DST="$OUT_DIR/Spinorama-${VERSION}.aab"
cp -f "$APK_SRC" "$APK_DST"
cp -f "$AAB_SRC" "$AAB_DST"

APKSIGNER="$(find "$ANDROID_HOME/build-tools" -maxdepth 2 -name apksigner 2>/dev/null | sort -V | tail -n 1 || true)"
if [ -n "$APKSIGNER" ] && [ -x "$APKSIGNER" ]; then
    echo "==> Verifying APK signature..."
    "$APKSIGNER" verify --print-certs "$APK_DST"
fi

echo "OK: $APK_DST"
echo "OK: $AAB_DST"
ls -lh "$APK_DST" "$AAB_DST"
