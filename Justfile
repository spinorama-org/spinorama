# Common development commands for Spinorama.
root := justfile_directory()
export PYTHON := env("PYTHON", if os() == "windows" { "python" } else { root / ".venv/bin/python3" })
export MATURIN := env("MATURIN", root / ".venv/bin/maturin")
export CARGO := env("CARGO", "cargo")
export RUSTUP := env("RUSTUP", "rustup")
export NPM := env("NPM", "npm")
export CARGO_HOME := env("CARGO_HOME", home_directory() / ".cargo")
export PATH := (CARGO_HOME / "bin") + PATH_VAR_SEP + env("PATH")
export PYTHONPATH := ".:./src:./src/spinorama:./src/website:./scripts"
export PYTHON_LINT_PATHS := env("PYTHON_LINT_PATHS", "src scripts tests")

export CARGO_TARGET_DIR := env("CARGO_TARGET_DIR", root / "target")
target_dir := absolute_path(CARGO_TARGET_DIR)
NATIVE_TARGET_DIR := target_dir
export RENDER_IMAGES_BIN := env("RENDER_IMAGES_BIN", target_dir / "release/spinorama-render-images")
export GENERATE_GRAPH_BIN := env("GENERATE_GRAPH_BIN", target_dir / "release/generate-graph")
export GENERATE_META_BIN := env("GENERATE_META_BIN", target_dir / "release/generate-meta")
export GENERATE_HEADPHONE_META_BIN := env("GENERATE_HEADPHONE_META_BIN", target_dir / "release/generate-headphone-meta")
export METADATA_DIR := env("METADATA_DIR", "datas/measurements")
export MEASUREMENTS_ROOT := env("MEASUREMENTS_ROOT", "datas/measurements")
export JOBS := env("JOBS", "1")
export SPEAKER := env("SPEAKER", "")
export VERSION := env("VERSION", "")
export GRAPH := env("GRAPH", "")

export DEV_HOST := env("DEV_HOST", "127.0.0.1")
export DEV_PORT := env("DEV_PORT", "8888")
export DEV_URL := env("DEV_URL", "http://localhost:" + DEV_PORT)
export GRAPH_DEV_RENDER_LIMIT := env("GRAPH_DEV_RENDER_LIMIT", "1000")
export DEV_GRAPH_COUNT := env("DEV_GRAPH_COUNT", "20")
export DEPLOY_DEV_URL := env("DEPLOY_DEV_URL", "https://measurements.dev.spinorama.org")
export WINDOWS_BINARY := env("WINDOWS_BINARY", "target/x86_64-pc-windows-msvc/release/spinorama.exe")
export LINUX_BINARY := env("LINUX_BINARY", "target/release/spinorama")
export NATIVE_REPLAY_FLAGS := env("NATIVE_REPLAY_FLAGS", "")

# Public update verification key (embedded in native builds & CI; never a secret).
export SPINORAMA_UPDATE_PUBKEY_ID := env("SPINORAMA_UPDATE_PUBKEY_ID", "spinorama-2026")
export SPINORAMA_UPDATE_PUBKEY_HEX := env("SPINORAMA_UPDATE_PUBKEY_HEX", "afe48530725352d45203e7fd4da2e0178b58f7e3a68f2f991bd6a55edfb6ccc6")
# Local signing key paths and release identities (stored outside git under ~/.config/spinorama or macOS Keychain).
export UPDATE_SIGNING_KEY := env("UPDATE_SIGNING_KEY", home_directory() / ".config/spinorama/update-signing-spinorama-2026.key")
export UPDATE_SIGNING_PUB := env("UPDATE_SIGNING_PUB", home_directory() / ".config/spinorama/update-signing-spinorama-2026.pub")
export SIMPLE_UPDATE_BIN := env("SIMPLE_UPDATE_BIN", "")
export MACOS_SIGN_IDENTITY := env("MACOS_SIGN_IDENTITY", "Developer ID Application: Pierre Aubert (RTH7ZJXLT6)")
export MACOS_NOTARY_PROFILE := env("MACOS_NOTARY_PROFILE", "spinorama-notary")
export IOS_TESTFLIGHT_PROFILE := env("IOS_TESTFLIGHT_PROFILE", home_directory() / "Library/Developer/Xcode/UserData/Provisioning Profiles/AB156325-CDCE-40A8-A43E-26BBFDF51CAA.mobileprovision")
export ANDROID_KEYSTORE := env("SPINORAMA_ANDROID_KEYSTORE", home_directory() / ".config/spinorama/android-release.jks")
export ANDROID_PASSWORD_FILE := env("ANDROID_PASSWORD_FILE", home_directory() / ".config/spinorama/android-release.password")
export DEV_WEB_TARGET := env("DEV_WEB_TARGET", "web01.spin:/var/www/html/spinorama-dev")
export PROD_WEB_TARGET := env("PROD_WEB_TARGET", "ovhspin:/var/www/html/spinorama-prod")
export DEV_UPDATES_URL := env("DEV_UPDATES_URL", "https://dev.spinorama.org/updates.json")
export PROD_UPDATES_URL := env("PROD_UPDATES_URL", "https://www.spinorama.org/updates.json")

ANNOTATIONS_MANIFEST := "crates/spinorama-annotations/Cargo.toml"
speaker_arg := if trim(SPEAKER) == "" { "" } else { "--speaker " + quote(SPEAKER) }
version_arg := if trim(VERSION) == "" { "" } else { "--mversion " + quote(VERSION) }

# List recipes and show how to override their settings.
help:
    @{{ quote(just_executable()) }} --justfile {{ quote(justfile()) }} --list
    @echo 'Example: just SPEAKER="Topping MA4" images'
    @printf 'SPEAKER and VERSION filter image generation. Defaults: RENDER_IMAGES_BIN=%s, JOBS=%s\n' "$RENDER_IMAGES_BIN" "$JOBS"

# Install Python in .venv, Rust via user-local rustup, and locked JS dependencies.
[group('install')]
install:
    ./scripts/setup.sh --install-only

# Also install Python test and lint tools.
[group('install')]
install-dev: install
    "$PYTHON" -m pip install -e '.[dev]'
    "$RUSTUP" component add rustfmt clippy

# Install dependencies, prepare website assets, and build native binaries.
[group('install')]
setup:
    ./scripts/setup.sh

# Install JavaScript dependencies from the lockfile.
[group('install')]
install-js:
    "$NPM" ci

_ensure-js:
    @test -d node_modules || {{ quote(just_executable()) }} --justfile {{ quote(justfile()) }} install-js

# Build the optional Python annotation wheel with Maturin.
[group('build')]
annotation-wheel:
    "$MATURIN" build --release --manifest-path {{ quote(ANNOTATIONS_MANIFEST) }} --features python

# Build and install the optional Python annotation extension with Maturin.
[group('build')]
rust-python:
    "$MATURIN" develop --release --manifest-path {{ quote(ANNOTATIONS_MANIFEST) }} --features python

# Install optional extensions for Python reference and parity tests.
[group('build')]
python-reference:
    "$PYTHON" -m pip install -e '.[dev,reference]'
    cd src/spinorama/compute_scores_cython && "$PYTHON" setup.py build_ext --inplace
    "$MATURIN" develop --release --manifest-path src/spinorama/compute_scores_rust/Cargo.toml
    "$MATURIN" develop --release --manifest-path {{ quote(ANNOTATIONS_MANIFEST) }} --features python

# Type-check the whole Rust workspace.
[group('build')]
workspace-check:
    "$CARGO" check --workspace

# Check formatting of the whole Rust workspace.
[group('build')]
workspace-fmt:
    "$CARGO" fmt --all -- --check

# Lint the whole Rust workspace and deny warnings.
[group('lint')]
workspace-clippy:
    "$CARGO" clippy --workspace --all-targets -- -D warnings

# Run all Rust workspace tests.
[group('test')]
workspace-test:
    "$CARGO" test --workspace

# Build all release binaries of the Rust workspace.
[group('build')]
workspace-build:
    "$CARGO" build --release --workspace

# Build the macOS release GPUI image renderer from this workspace.
[group('build')]
renderer-build:
    "$CARGO" build --release -p spinorama-native-ui --bin spinorama-render-images --features capture-bench

# Generate private graph payloads; optional SPEAKER and VERSION filters.
[group('generate')]
graphs: workspace-build
    "$GENERATE_GRAPH_BIN" --metadata-dir "$METADATA_DIR" --measurements-root "$MEASUREMENTS_ROOT" {{ speaker_arg }} {{ version_arg }} --jobs "$JOBS"

# Rebuild both binaries and regenerate PNG/WebP; optional SPEAKER and VERSION.
[group('generate')]
images: workspace-build renderer-build
    "$GENERATE_GRAPH_BIN" --metadata-dir "$METADATA_DIR" --measurements-root "$MEASUREMENTS_ROOT" {{ speaker_arg }} {{ version_arg }} --jobs "$JOBS" --render-images-bin "$RENDER_IMAGES_BIN" --render-png --render-webp --force

# Generate speaker and headphone JSON metadata catalogues.
[group('generate')]
metadata: workspace-build
    if [ -d dist/speakers ]; then "$GENERATE_META_BIN" --metadata-dir "$METADATA_DIR" --measurements-root "$MEASUREMENTS_ROOT" --output-dir dist/json --private-output-dir dist-private/json --public-plot-dir dist/speakers; else "$GENERATE_META_BIN" --metadata-dir "$METADATA_DIR" --measurements-root "$MEASUREMENTS_ROOT" --output-dir dist/json --private-output-dir dist-private/json; fi
    "$GENERATE_HEADPHONE_META_BIN" --datas-dir ./datas --output-dir dist/json

# Regenerate graphs for the first 20 speakers on the local home page.
[group('generate')]
images-dev: metadata renderer-build
    node scripts/generate_dev_graphs.mjs "dist/json/metadata.json" "$GENERATE_GRAPH_BIN" "$MEASUREMENTS_ROOT" "$RENDER_IMAGES_BIN" "$JOBS" "$DEV_GRAPH_COUNT"

# Validate speaker metadata with the Rust generator.
[group('generate')]
check-meta: workspace-build
    "$GENERATE_GRAPH_BIN" --metadata-dir "$METADATA_DIR" --check-meta

# Validate metadata and load measurement files; optional SPEAKER and VERSION filters.
[group('generate')]
check-meta-files: workspace-build
    "$GENERATE_GRAPH_BIN" --metadata-dir "$METADATA_DIR" --check-meta --check-files {{ speaker_arg }} {{ version_arg }}

# Reject private graph data in the public website tree.
[group('generate')]
check-public-dist:
    "$PYTHON" scripts/check_public_dist.py dist

# Build the macOS app and package it in a disk image.
[group('native')]
native-ui-macos:
    python3 crates/spinorama-native-ui/macos/package.py --cargo "$CARGO"

# Build, Developer ID sign, Apple-notarize, and staple the macOS release DMG.
[group('release')]
native-ui-macos-release:
    python3 crates/spinorama-native-ui/macos/package.py \
        --cargo "$CARGO" \
        --sign-identity "$MACOS_SIGN_IDENTITY" \
        --notary-profile "$MACOS_NOTARY_PROFILE"

# Package the Windows x86-64 release binary (override with WINDOWS_BINARY).
[group('native')]
native-ui-windows:
    @test -f "$WINDOWS_BINARY" || { echo "Build the Windows release binary first."; exit 1; }
    python3 crates/spinorama-native-ui/windows/check_shaders.py "$WINDOWS_BINARY"
    mkdir -p build/native/windows-x86_64
    makensis -NOCD -DBINARY={{ quote(absolute_path(WINDOWS_BINARY)) }} \
        -DOUTPUT={{ quote(root / "build/native/windows-x86_64/Spinorama-Setup-x86_64.exe") }} \
        crates/spinorama-native-ui/windows/installer.nsi

# Build, install and launch on a booted iOS simulator (or pass its device UUID).
[group('mobile')]
ios-sim device="booted":
    #!/usr/bin/env bash
    set -euo pipefail
    device={{ quote(device) }}
    if [[ $device != booted ]]; then xcrun simctl bootstatus "$device" -b; fi
    udid=$(xcrun simctl getenv "$device" SIMULATOR_UDID)
    products="$PWD/build/native/ios/simulator/Build/Products/Release-iphonesimulator"
    xcodegen generate --spec crates/spinorama-native-ui/ios/project.yml
    xcodebuild -quiet -project crates/spinorama-native-ui/ios/Spinorama.xcodeproj -scheme Spinorama \
        -configuration Release -destination "id=$udid" -derivedDataPath build/native/ios/simulator \
        CONFIGURATION_BUILD_DIR="$products" build
    app="$products/Spinorama.app"
    xcrun simctl install "$udid" "$app"
    xcrun simctl launch "$udid" "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$app/Info.plist")"
    developer_dir=${DEVELOPER_DIR:-$(xcode-select -p)}
    device_hub="$developer_dir/../Applications/DeviceHub.app"
    if [[ -d $device_hub ]]; then
        open -a "$device_hub" "devices://device/open?id=$udid"
    else
        open -a "$developer_dir/Applications/Simulator.app" --args -CurrentDeviceUDID "$udid"
    fi

# Build an unsigned iOS device archive for local release checks.
[group('mobile')]
ios-archive build="2":
    "$PYTHON" -m scripts.prepare_testflight --unsigned {{ quote(build) }}

# Export and verify a signed IPA using the App Store Connect profile and an unused build number.
[group('mobile')]
testflight profile build:
    "$PYTHON" -m scripts.prepare_testflight --profile {{ quote(profile) }} {{ quote(build) }}

# Export and verify a signed TestFlight IPA using IOS_TESTFLIGHT_PROFILE.
[group('release')]
testflight-release build:
    "$PYTHON" -m scripts.prepare_testflight --profile "$IOS_TESTFLIGHT_PROFILE" {{ quote(build) }}

# Build and verify a signed Mac App Store package using the App Store Connect profile and an unused build number.
[group('mobile')]
mac-appstore profile build:
    "$PYTHON" -m scripts.prepare_mac_appstore --profile {{ quote(profile) }} {{ quote(build) }}

# Build the x64 MSIX with the Windows SDK. Run just microsoft-store --help for Partner Center inputs.
[group('mobile')]
[positional-arguments]
microsoft-store *args:
    @"$PYTHON" crates/spinorama-native-ui/windows/package_store.py "$@"

# Package the Linux release binary for Debian or Ubuntu.
[group('native')]
native-ui-linux-deb:
    sh crates/spinorama-native-ui/linux/package-deb.sh {{ quote(absolute_path(LINUX_BINARY)) }}

# Build and sign the Android release APK and AAB locally from env signing variables.
[group('mobile')]
native-ui-android-release:
    bash scripts/build_android_release.sh

# Rebuild all locally buildable native app targets (macOS, iOS archive, Android, WASM).
[group('native')]
native-ui-all: native-ui-macos ios-archive native-ui-android-release build-wasm
    @echo "Built macOS DMG, unsigned iOS archive, Android APK/AAB, and WASM bundle under build/."
    @echo "Windows and Linux installers require their platform binaries (just native-ui-windows / just native-ui-linux-deb)."

# Type-check the iOS and Android host crates (needs NDK for Android).
[group('mobile')]
native-ui-check-mobile:
    "$CARGO" check -p spinorama-native-ui-ios --target aarch64-apple-ios-sim
    bash crates/spinorama-native-ui/android/check.sh

# Copy website pictures from the sibling spinorama-pictures/web checkout.
[group('generate')]
pictures:
    sh scripts/update_pictures.sh

# Copy third-party JavaScript libraries and compile Bulma CSS into dist.
[group('generate')]
third-party: _ensure-js
    sh scripts/update_3rdparties.sh

# Generate SVG symbols and brand/reviewer filter partials into build/website.
[group('generate')]
website-partials: metadata
    mkdir -p build/website
    "$PYTHON" scripts/svg2symbols.py > build/website/symbols.html.tmp && mv build/website/symbols.html.tmp build/website/symbols.html
    sh scripts/update_brands.sh || { rm -f build/website/brands.html; exit 1; }
    "$PYTHON" scripts/update_reviewers.py dist/json/metadata.json > build/website/reviewers.html.tmp && mv build/website/reviewers.html.tmp build/website/reviewers.html

_website-deps: pictures third-party metadata website-partials

# Build the complete optimized production website.
[group('generate')]
build: _website-deps
    "$PYTHON" scripts/generate_html.py --optim

# Build fast local assets and reuse existing speaker pages.
[group('dev')]
build-dev: _website-deps
    "$PYTHON" scripts/generate_html.py --dev --sitedev="$DEV_URL" --skip-speakers

# Build the complete local website, including speaker pages.
[group('dev')]
build-dev-full: _website-deps
    "$PYTHON" scripts/generate_html.py --dev --sitedev="$DEV_URL"

# Build optimized assets for dev.spinorama.org (web01.local).
[group('deploy')]
build-dev-site: _website-deps
    "$PYTHON" scripts/generate_html.py --dev --optim --sitedev="$DEPLOY_DEV_URL"

# Rebuild Rust binaries, graph data, and the complete local site.
[group('generate')]
rebuild: graphs build-dev-full

# Build local assets and serve the site with the local API on DEV_URL.
[group('deploy')]
deploy-local: build-dev graph-dev

# Build and deploy the dev website and nginx policy to web01.local (web01.spin).
[group('deploy')]
deploy-dev: updates-verify build-dev-site
    sh scripts/update_dev.sh

# Build and deploy the production website to ovh (ovhspin).
[group('deploy')]
deploy-prod: updates-verify build
    sh scripts/update_prod_ovh.sh

# Verify local signing keys, update pubkey consistency, and Apple/Android release credentials.
[group('release')]
release-keys-check:
    #!/usr/bin/env bash
    set -euo pipefail
    fail=0
    check_file() {
        local label=$1 path=$2
        if [[ -f "$path" ]]; then
            echo "OK: $label ($path)"
        else
            echo "MISSING: $label ($path)" >&2
            fail=1
        fi
    }
    check_file "Update Ed25519 signing key" "$UPDATE_SIGNING_KEY"
    check_file "Update Ed25519 public key" "$UPDATE_SIGNING_PUB"
    if [[ -f "$UPDATE_SIGNING_KEY" ]]; then
        mode=$(stat -f '%Lp' "$UPDATE_SIGNING_KEY" 2>/dev/null || stat -c '%a' "$UPDATE_SIGNING_KEY")
        if [[ "$mode" != "600" ]]; then
            echo "BAD PERMS: $UPDATE_SIGNING_KEY is $mode (expected 600)" >&2
            fail=1
        fi
    fi
    if [[ -f "$UPDATE_SIGNING_PUB" ]]; then
        actual_pub=$(tr -d '[:space:]' < "$UPDATE_SIGNING_PUB")
        if [[ "$actual_pub" != "$SPINORAMA_UPDATE_PUBKEY_HEX" ]]; then
            echo "MISMATCH: $UPDATE_SIGNING_PUB does not match SPINORAMA_UPDATE_PUBKEY_HEX" >&2
            fail=1
        else
            echo "OK: Update public key matches SPINORAMA_UPDATE_PUBKEY_ID=$SPINORAMA_UPDATE_PUBKEY_ID"
        fi
    fi
    if [[ -n "${SPINORAMA_ANDROID_KEYSTORE:-}" && -n "${SPINORAMA_ANDROID_STORE_PASSWORD:-}" && -n "${SPINORAMA_ANDROID_KEY_ALIAS:-}" && -n "${SPINORAMA_ANDROID_KEY_PASSWORD:-}" ]]; then
        check_file "Android release keystore (env)" "$SPINORAMA_ANDROID_KEYSTORE"
    else
        check_file "Android release keystore" "$ANDROID_KEYSTORE"
        check_file "Android release password file" "$ANDROID_PASSWORD_FILE"
    fi
    if [[ "$(uname -s)" == "Darwin" ]]; then
        if security find-identity -v -p codesigning | grep -Fq "$MACOS_SIGN_IDENTITY"; then
            echo "OK: macOS Developer ID identity ($MACOS_SIGN_IDENTITY)"
        else
            echo "MISSING: macOS Developer ID identity ($MACOS_SIGN_IDENTITY)" >&2
            fail=1
        fi
        if xcrun notarytool history --keychain-profile "$MACOS_NOTARY_PROFILE" >/dev/null 2>&1; then
            echo "OK: macOS notarytool profile ($MACOS_NOTARY_PROFILE)"
        else
            echo "MISSING/UNREACHABLE: macOS notarytool profile ($MACOS_NOTARY_PROFILE)" >&2
            fail=1
        fi
        check_file "iOS TestFlight provisioning profile" "$IOS_TESTFLIGHT_PROFILE"
    fi
    exit "$fail"

# Generate a new Ed25519 update-signing keypair outside git (refuses to overwrite existing key).
[group('release')]
updates-init-key:
    python3 scripts/generate_updates_manifest.py --init-key \
        --key-id "$SPINORAMA_UPDATE_PUBKEY_ID" \
        --key-file "$UPDATE_SIGNING_KEY" \
        --pub-file "$UPDATE_SIGNING_PUB"

# Sign conf/updates.json from conf/updates-sources.json, verify it, and mirror into dist/ if present.
[group('release')]
updates-sign:
    #!/usr/bin/env bash
    set -euo pipefail
    python3 scripts/generate_updates_manifest.py \
        --key-id "$SPINORAMA_UPDATE_PUBKEY_ID" \
        --key-file "$UPDATE_SIGNING_KEY"
    python3 scripts/generate_updates_manifest.py --verify \
        --key-id "$SPINORAMA_UPDATE_PUBKEY_ID" \
        --public-key-hex "$SPINORAMA_UPDATE_PUBKEY_HEX"
    if [[ -d dist ]]; then
        cp conf/updates.json dist/updates.json
    fi

# Verify conf/updates.json offline against SPINORAMA_UPDATE_PUBKEY_ID and SPINORAMA_UPDATE_PUBKEY_HEX.
[group('release')]
updates-verify:
    python3 scripts/generate_updates_manifest.py --verify \
        --key-id "$SPINORAMA_UPDATE_PUBKEY_ID" \
        --public-key-hex "$SPINORAMA_UPDATE_PUBKEY_HEX"

# Verify a live updates.json endpoint (HTTP 200, simple-update check, trusted download + fail-closed rejection).
[group('release')]
verify-updates-live url=PROD_UPDATES_URL:
    #!/usr/bin/env bash
    set -euo pipefail
    url={{ quote(url) }}
    echo "==> Checking HTTP status for $url"
    curl -fsSI -A simple-update/0.1.0 "$url" | head -n 10
    su_bin="${SIMPLE_UPDATE_BIN:-}"
    if [[ -z "$su_bin" ]]; then
        if command -v simple-update >/dev/null 2>&1; then
            su_bin=$(command -v simple-update)
        elif [[ -x "$PWD/../../simple-update/target/release/simple-update" ]]; then
            su_bin="$PWD/../../simple-update/target/release/simple-update"
        elif [[ -x "$PWD/../simple-update/target/release/simple-update" ]]; then
            su_bin="$PWD/../simple-update/target/release/simple-update"
        fi
    fi
    if [[ -z "$su_bin" || ! -x "$su_bin" ]]; then
        echo "NOTE: simple-update CLI not found (set SIMPLE_UPDATE_BIN to run full SBOM download verification)."
        exit 0
    fi
    echo "==> Running simple-update check via $su_bin"
    "$su_bin" check --app spinorama --current 0.0.1 --config-url "$url"
    "$su_bin" check --app sotf --current 0.0.1 --config-url "$url"
    "$su_bin" check --app sotf-systemwide --current 0.0.1 --config-url "$url"
    tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/simple-update-verify.XXXXXX")
    trap 'rm -rf "$tmp_dir"' EXIT
    echo "==> Verifying trusted download + signed SBOM"
    "$su_bin" download-and-verify \
        --app spinorama \
        --current 0.0.1 \
        --config-url "$url" \
        --trusted-key "$SPINORAMA_UPDATE_PUBKEY_ID:$SPINORAMA_UPDATE_PUBKEY_HEX" \
        --out-dir "$tmp_dir/ok" \
        --json
    echo "==> Confirming fail-closed rejection with untrusted key"
    if "$su_bin" download-and-verify \
        --app spinorama \
        --current 0.0.1 \
        --config-url "$url" \
        --trusted-key "untrusted-key:$SPINORAMA_UPDATE_PUBKEY_HEX" \
        --out-dir "$tmp_dir/bad" \
        --json >/dev/null 2>&1; then
        echo "KO: untrusted key was unexpectedly accepted" >&2
        exit 1
    fi
    echo "OK: live simple-update verification passed for $url"

# Run version sync, local signing keys check, updates.json verification, and release guardrail tests.
[group('release')]
release-check: release-keys-check updates-verify
    python3 scripts/sync_version.py --check
    "$PYTHON" -m pytest -q tests/test_release_guardrails.py tests/test_public_dist.py

# Build all locally signed release artifacts (notarized macOS DMG, signed Android APK/AAB, WASM).
[group('release')]
release-native-local: release-keys-check native-ui-macos-release native-ui-android-release build-wasm
    @echo "Built signed & notarized macOS DMG, signed Android APK/AAB, and WASM bundle under build/."
    @echo "For TestFlight iOS IPA, run: just testflight-release <build-number>"

# Verify and deploy conf/updates.json to dev (web01.spin) and confirm HTTP 200.
[group('deploy')]
deploy-updates-dev: updates-verify
    rsync -avz conf/updates.json "$DEV_WEB_TARGET/updates.json"
    curl -fsSI -A simple-update/0.1.0 "$DEV_UPDATES_URL" | head -n 5

# Verify and deploy conf/updates.json to prod (ovhspin) and confirm HTTP 200.
[group('deploy')]
deploy-updates-prod: updates-verify
    rsync -avz conf/updates.json "$PROD_WEB_TARGET/updates.json"
    curl -fsSI -A simple-update/0.1.0 "$PROD_UPDATES_URL" | head -n 5

# Install and validate only the dev nginx configuration on web01.local.
[group('deploy')]
deploy-nginx-dev:
    sh scripts/deploy_nginx_dev.sh

# Build the GPUI WebGPU/WASM web bundle into build/wasm (multithreaded, hashed, external fonts, pre-gzip + pre-brotli).
[group('generate')]
build-wasm:
    #!/usr/bin/env bash
    set -euo pipefail
    RUSTUP_TOOLCHAIN=nightly CARGO_UNSTABLE_BUILD_STD=std,panic_abort \
        cargo build --profile wasm-release -p spinorama-native-ui --bin spinorama --target wasm32-unknown-unknown
    mkdir -p build
    stage=$(mktemp -d build/.wasm.XXXXXX)
    chmod 755 "$stage"
    trap 'rm -rf "$stage"' EXIT
    mkdir -p "$stage/fonts"
    wasm-bindgen --target web --out-dir "$stage" --no-typescript \
        target/wasm32-unknown-unknown/wasm-release/spinorama.wasm
    if command -v wasm-opt >/dev/null 2>&1; then
        wasm-opt -Oz \
            --enable-threads \
            --enable-bulk-memory \
            --enable-bulk-memory-opt \
            --enable-mutable-globals \
            --enable-nontrapping-float-to-int \
            --enable-sign-ext \
            --enable-reference-types \
            --enable-multivalue \
            --enable-simd \
            -o "$stage/spinorama_bg.opt.wasm" "$stage/spinorama_bg.wasm"
        mv "$stage/spinorama_bg.opt.wasm" "$stage/spinorama_bg.wasm"
    fi
    # Stage the deferred UI/mono/fallback TTFs from the pinned gpui-miniapp crate
    # (only IBMPlexSans-Regular.ttf stays embedded inside the WASM binary).
    python3 - "$stage" <<'PY'
    import hashlib, json, pathlib, shutil, subprocess, sys

    meta = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--format-version",
                "1",
                "--offline",
                "--filter-platform",
                "wasm32-unknown-unknown",
            ],
            text=True,
        )
    )
    miniapp_manifest = next(
        pathlib.Path(pkg["manifest_path"])
        for pkg in meta["packages"]
        if pkg["name"] == "gpui-miniapp"
    )
    fonts_root = miniapp_manifest.parent.parent / "assets" / "fonts"
    out_dir = pathlib.Path(sys.argv[1])
    fonts_out = out_dir / "fonts"
    deferred_fonts = [
        "ibm-plex-sans/IBMPlexSans-SemiBold.ttf",
        "ibm-plex-sans/IBMPlexSans-Italic.ttf",
        "ibm-plex-sans/IBMPlexSans-SemiBoldItalic.ttf",
        "lilex/Lilex-Regular.ttf",
        "lilex/Lilex-Bold.ttf",
        "lilex/Lilex-Italic.ttf",
        "lilex/Lilex-BoldItalic.ttf",
        "dejavu/DejaVuSans.ttf",
    ]
    for rel in deferred_fonts:
        src = fonts_root / rel
        if not src.is_file():
            raise SystemExit(f"missing deferred font: {src}")
        shutil.copy2(src, fonts_out / src.name)

    wasm_path = out_dir / "spinorama_bg.wasm"
    wasm_hash = hashlib.sha256(wasm_path.read_bytes()).hexdigest()[:10]
    hashed_wasm = f"spinorama_bg.{wasm_hash}.wasm"
    wasm_path.rename(out_dir / hashed_wasm)

    js_path = out_dir / "spinorama.js"
    js_text = js_path.read_text(encoding="utf-8")
    if "'spinorama_bg.wasm'" not in js_text:
        raise SystemExit("expected 'spinorama_bg.wasm' reference in spinorama.js")
    js_text = js_text.replace("'spinorama_bg.wasm'", f"'{hashed_wasm}'")
    js_hash = hashlib.sha256(js_text.encode("utf-8")).hexdigest()[:10]
    hashed_js = f"spinorama.{js_hash}.js"
    (out_dir / hashed_js).write_text(js_text, encoding="utf-8")
    js_path.unlink()

    html_src = pathlib.Path("crates/spinorama-native-ui/web/index.html").read_text(encoding="utf-8")
    html_out = (
        html_src
        .replace("__SPINORAMA_JS__", hashed_js)
        .replace("__SPINORAMA_WASM__", hashed_wasm)
    )
    (out_dir / "index.html").write_text(html_out, encoding="utf-8")
    PY
    files=("$stage"/index.html "$stage"/spinorama.*.js "$stage"/spinorama_bg.*.wasm "$stage"/fonts/*.ttf)
    gzip -9 -k -f "${files[@]}"
    brotli -q 11 -k -f "${files[@]}"
    rm -rf build/wasm
    mv "$stage" build/wasm
    ls -lh build/wasm/ build/wasm/fonts/

# Build and deploy the GPUI WebGPU/WASM preview to web01.spin (dev.spinorama.org/app/).
[group('deploy')]
deploy-wasm-dev: build-wasm
    rsync -arvz --delay-updates --delete-after -e 'ssh -oBatchMode=yes -oConnectTimeout=10' \
        ./build/wasm/ "$DEV_WEB_TARGET/app/"

# Build and deploy the GPUI WebGPU/WASM app to ovhspin (www.spinorama.org/app/).
[group('deploy')]
deploy-wasm-prod: build-wasm
    rsync -arvz --delay-updates --delete-after -e 'ssh -oBatchMode=yes -oConnectTimeout=10' \
        ./build/wasm/ "$PROD_WEB_TARGET/app/"

# Build the Linux toolchain on spin.local, fetch it locally, and install it on dev (web01.spin).
[group('deploy')]
deploy-binaries-dev:
    sh scripts/deploy_binaries.sh dev

# Rebuild the dev site, WASM app, Linux server binaries, and updates.json, then push everything to dev.
[group('deploy')]
deploy-all-dev: deploy-dev deploy-wasm-dev deploy-binaries-dev deploy-updates-dev
    @echo "Dev deployment complete. To activate an updated API binary on web01.spin, run:"
    @echo "  ssh web01.spin 'sudo supervisorctl restart spinorama-api'"

# Rebuild the prod site, WASM app, Linux server binaries, and updates.json, then push everything to prod.
[group('deploy')]
deploy-all-prod: deploy-prod deploy-wasm-prod deploy-binaries-prod deploy-updates-prod
    @echo "Prod deployment complete. To activate an updated API binary on ovhspin, run:"
    @echo "  ssh ovhspin 'sudo supervisorctl restart spinorama-api'"

# Sign updates.json, deploy site + WASM + binaries + updates.json to dev, and verify live.
[group('release')]
release-dev: release-keys-check updates-sign deploy-all-dev
    {{ quote(just_executable()) }} --justfile {{ quote(justfile()) }} verify-updates-live "$DEV_UPDATES_URL"
    @echo "Dev release complete. Restart API if updated: ssh web01.spin 'sudo supervisorctl restart spinorama-api'"

# Run release checks, sign updates.json, deploy site + WASM + binaries + updates.json to prod, and verify live.
[group('release')]
release-prod: release-keys-check updates-sign release-check deploy-all-prod
    {{ quote(just_executable()) }} --justfile {{ quote(justfile()) }} verify-updates-live "$PROD_UPDATES_URL"
    @echo "Prod release complete. Restart API if updated: ssh ovhspin 'sudo supervisorctl restart spinorama-api'"

# Build the Linux API on spin.local, fetch it locally, and install it on prod (ovhspin).
[group('deploy')]
deploy-binaries-prod:
    sh scripts/deploy_binaries.sh prod

# Build on spin.local and install locally fetched binaries on both dev and prod.
[group('deploy')]
deploy-binaries-all:
    sh scripts/deploy_binaries.sh all

# Stage private API data and nginx files on prod (ovhspin); prints activation commands.
[group('deploy')]
stage-api-prod:
    bash scripts/update_api_ovh.sh

_ensure-dist:
    @test -f dist/index.html || {{ quote(just_executable()) }} --justfile {{ quote(justfile()) }} build-dev

# Serve dist locally with CORS and disabled caching on DEV_HOST:DEV_PORT.
[group('dev')]
serve: _ensure-dist
    @echo "Serving $PWD/dist at $DEV_URL"
    @cd dist && "$PYTHON" {{ quote(root / "scripts/debug_server.py") }} --ip="$DEV_HOST" --port="$DEV_PORT"

# Serve existing graphs locally with the API and live graph preference scripts.
[group('dev')]
graph-dev: workspace-build _ensure-dist
    @test -d dist-private/speakers || { echo "Graph traces missing; run just graphs first"; exit 1; }
    @cd dist && SPINORAMA_COMPARE_MAX_RENDERS_PER_MIN="$GRAPH_DEV_RENDER_LIMIT" "$PYTHON" {{ quote(root / "scripts/debug_server.py") }} --ip="$DEV_HOST" --port="$DEV_PORT" --graph-api={{ quote(target_dir / "release/spinorama-api") }}

_require-speaker:
    @test -n "$SPEAKER" || { echo 'Set SPEAKER, e.g. just SPEAKER="Moondrop MM3A" graph-variants' >&2; exit 1; }

# Generate four theme/color pictures per graph for SPEAKER.
[group('generate')]
graph-variants: _require-speaker graphs
    {{ quote(target_dir / "release/spinorama-api") }} graph-variants "$SPEAKER" ${VERSION:+--version "$VERSION"} ${GRAPH:+--graph "$GRAPH"}

# Check real graph preference images against a running graph-dev server.
[group('generate')]
test-graph-dev:
    SPINORAMA_GRAPH_URL="$DEV_URL" node scripts/check_graph_preferences.mjs

# Alias for deploy-local.
[group('dev')]
dev: deploy-local

# Alias for deploy-local.
[group('dev')]
run: deploy-local

# Run Rust, Python, and frontend test suites.
[group('test')]
test: workspace-test test-python test-js

# Replay native interactions on a Metal-capable Mac and compare reviewed screenshots.
[group('test')]
test-native-replay:
    "$CARGO" build -p spinorama-native-ui --features capture-bench --bin spinorama
    "$PYTHON" scripts/test_native_replay.py --binary {{ quote(NATIVE_TARGET_DIR / "debug/spinorama") }} --output {{ quote(NATIVE_TARGET_DIR / "native-replay") }} $NATIVE_REPLAY_FLAGS
    "$PYTHON" scripts/compare_native_visuals.py {{ quote(NATIVE_TARGET_DIR / "native-replay") }} $NATIVE_REPLAY_FLAGS

# Capture a curated native UX review set across desktop, ultrawide, tablet, and phone viewports.
[group('test')]
visual-review-native out="target/visual-review-native":
    "$CARGO" build -p spinorama-native-ui --features capture-bench --bin spinorama
    mkdir -p {{ quote(out) }}
    for f in \
        native-browse-desktop-wide-dark-standard \
        native-browse-desktop-ultrawide-dark-standard \
        native-browse-tablet-landscape-dark-standard \
        native-browse-narrow-dark-standard \
        native-headphone-browse-desktop-wide-dark-standard \
        native-cea2034-desktop-wide-dark-standard \
        native-cea2034-narrow-dark-standard \
        native-compare-desktop-wide-dark-standard \
        native-compare-narrow-dark-standard \
        native-statistics-desktop-wide-dark-standard \
        native-room-fit-desktop-wide-dark-standard \
        native-settings-index-desktop-wide-dark-standard \
        native-settings-index-narrow-dark-standard; do \
        {{ quote(NATIVE_TARGET_DIR / "debug/spinorama") }} --capture-visuals {{ quote(out) }} --filter "$f"; \
    done

# Serve build/wasm with COOP/COEP headers and run Playwright WebGPU visual smoke captures.
[group('test')]
test-wasm-visuals out="target/visual-review-wasm": _ensure-js
    node scripts/test_wasm_visuals.mjs --output {{ quote(out) }}

# Run the complete Python test suite.
[group('test')]
test-python:
    "$PYTHON" -m pytest tests

# Run the frontend Vitest suite once.
[group('test')]
test-js: _ensure-js
    "$NPM" test -- --run

# Run Vitest browser checks against dev; override SPINORAMA_TEST_URL for another site.
[group('test')]
test-dev: _ensure-js
    "$NPM" run test:dev

# Open the editor for per-speaker TOML metadata; optional SPEAKER.
[group('metadata')]
metaedit: workspace-build
    SPINORAMA_GENERATE_GRAPH="$GENERATE_GRAPH_BIN" "$PYTHON" -m metaedit.app --metadata-dir "$METADATA_DIR" {{ speaker_arg }}

# Test TOML editing and saves with the native validator.
[group('metadata')]
test-metaedit: workspace-build
    SPINORAMA_GENERATE_GRAPH="$GENERATE_GRAPH_BIN" "$PYTHON" -m pytest tests/test_metaedit.py tests/test_metaedit_toml.py

# Run CI-critical Ruff checks over Python source and tests.
[group('lint')]
lint-python:
    "$PYTHON" -m ruff check --select E9,F63,F7,F82,F811,E711,E712 $PYTHON_LINT_PATHS

# Run every Ruff rule configured in pyproject.toml.
[group('lint')]
lint-python-strict:
    "$PYTHON" -m ruff check $PYTHON_LINT_PATHS

# Run JavaScript lint checks.
[group('lint')]
lint-js: _ensure-js
    "$NPM" run lint

# Run Rust, Python, and JavaScript lint checks.
[group('lint')]
lint: workspace-fmt workspace-clippy lint-python lint-js

# Run Rust, Python, and frontend checks.
[group('test')]
check: lint test

# Render annotated images for one speaker (requires SPEAKER=...).
[group('generate')]
annotations: _require-speaker images

# Run the repository cleanup script.
[group('chores')]
clean:
    ./scripts/cleanup.sh

# Inventory confidential blobs in fetched Git history (fails until cleanup).

[group('chores')]
check-public-history:
    "$PYTHON" scripts/check_public_history.py

# Print the Bash/Zsh commands that activate this checkout. Use eval "$(just env)".
[group('install')]
env:
    #!/usr/bin/env bash
    printf 'export SPIN=%q\n' "$PWD"
    cat <<'ACTIVATE'
    if [ ! -d "$SPIN/.venv" ]; then
        echo "Run just install in $SPIN before activating the environment." >&2
        false
    elif ! "$SPIN/.venv/bin/python" -c 'import sys; sys.exit(sys.version_info[:2] != (3, 12))'; then
        echo "$SPIN/.venv must use Python 3.12; move it aside and run just install." >&2
        false
    elif source "$SPIN/.venv/bin/activate" && mkdir -p "$SPIN/build"; then
        export PYTHONPATH="$SPIN:$SPIN/src:$SPIN/src/website:$SPIN/scripts"
        export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
        case ":$PATH:" in *":$CARGO_HOME/bin:"*) ;; *) export PATH="$CARGO_HOME/bin:$PATH";; esac
        case ":$PATH:" in *":$SPIN/node_modules/.bin:"*) ;; *) export PATH="$SPIN/node_modules/.bin:$PATH";; esac
        if [ -d /opt/homebrew/opt/imagemagick ]; then
            export MAGICK_HOME=/opt/homebrew/opt/imagemagick
        elif [ -d /opt/homebrew/opt/imagemagick@7 ]; then
            export MAGICK_HOME=/opt/homebrew/opt/imagemagick@7
        fi
        printf 'Spinorama: %s\nPython: %s\n' "$SPIN" "$(python --version)"
    else
        false
    fi
    ACTIVATE

# Rebuild the full website and deploy to dev by default. Pass --help for options.
[group('deploy')]
[positional-arguments]
update-website *args:
    @{{ quote(just_executable()) }} _update website "$@"

# Refresh headphone data, EQs, graphs and pages, then deploy. Pass --help for options.
[group('headphones')]
[positional-arguments]
update-headphones *args:
    @{{ quote(just_executable()) }} _update headphones "$@"

[positional-arguments]
_update workflow *args:
    #!/usr/bin/env bash
    # Copyright (C) 2020-2025 Pierre Aubert. SPDX-License-Identifier: GPL-3.0-or-later
    set -eo pipefail
    workflow=$1
    shift
    site=dev
    build=1
    deploy=1
    refresh=1
    check_html=1
    force=()
    limit=()
    headphone=()
    eq_selection=()
    graph_selection=()
    usage() {
        echo "Usage: just update-$workflow [dev|prod] [--force] [--skip-build] [--skip-deploy]"
        if [[ $workflow == headphones ]]; then
            echo '       [--headphone NAME] [--jobs N] [--skip-catalogue-refresh] [--skip-check-html]'
        else
            echo '       [--limit N]'
        fi
    }
    while (($#)); do
        case "$workflow:$1" in
            *:dev|*:prod) site=$1 ;;
            *:--force) force=(--force) ;;
            *:--skip-build) build=0 ;;
            *:--skip-deploy) deploy=0 ;;
            *:--help|*:-h) usage; exit 0 ;;
            headphones:--skip-catalogue-refresh) refresh=0 ;;
            headphones:--skip-check-html) check_html=0 ;;
            headphones:--headphone)
                [[ -n ${2:-} && $2 != --* ]] || { echo '--headphone requires a name' >&2; exit 2; }
                headphone=(--headphone "$2"); eq_selection=(--only "$2"); graph_selection=(--speaker "$2")
                shift ;;
            headphones:--jobs|website:--limit)
                [[ ${2:-} =~ ^[0-9]+$ ]] || { echo "$1 requires a non-negative integer" >&2; exit 2; }
                if [[ $1 == --jobs ]]; then JOBS=$2; else limit=(--limit "$2"); fi
                shift ;;
            *) echo "Unknown argument: $1" >&2; usage >&2; exit 2 ;;
        esac
        shift
    done
    if [[ $workflow == headphones && ! $JOBS =~ ^[0-9]+$ ]]; then
        echo '--jobs requires a non-negative integer' >&2; exit 2
    fi

    # Both workflows publish the same catalogues. Hold the lock across the entire run.
    mkdir -p .cache build/website
    lock=.cache/update_website.lock
    if ! mkdir "$lock" 2>/dev/null; then
        echo "Cannot acquire $lock. Check for an active website update before removing a stale lock." >&2
        exit 1
    fi
    trap 'rm -f "$lock/pid"; rmdir "$lock"' EXIT
    trap 'exit 130' HUP INT TERM
    printf '%s\n' "$$" > "$lock/pid"
    elapsed() { printf '%02d:%02d %s\n' "$((SECONDS / 60))" "$((SECONDS % 60))" "$1"; }
    step() { elapsed "$1"; shift; "$@"; }
    elapsed "Updating $workflow for $site"

    export SPINORAMA_RENDER_IMAGES="${SPINORAMA_RENDER_IMAGES:-$RENDER_IMAGES_BIN}"
    export SPINORAMA_EMIT_PUBLIC_IMAGES="${SPINORAMA_EMIT_PUBLIC_IMAGES:-0}"
    export PYTHONPATH=src:src/website:src/spinorama:.
    if [[ $workflow == website || -z ${THEPYTHON:-} ]]; then
        if [[ -x .venv312/bin/python ]]; then THEPYTHON=.venv312/bin/python
        elif [[ -x .venv/bin/python ]]; then THEPYTHON=.venv/bin/python
        else THEPYTHON=python3
        fi
    fi
    export THEPYTHON
    release="$CARGO_TARGET_DIR/release"
    if ((build)); then
        if [[ $SPINORAMA_EMIT_PUBLIC_IMAGES == 1 ]]; then
            {{ quote(just_executable()) }} workspace-build renderer-build
        else
            {{ quote(just_executable()) }} workspace-build
        fi
    fi
    if [[ $SPINORAMA_EMIT_PUBLIC_IMAGES == 1 ]]; then
        [[ -x $SPINORAMA_RENDER_IMAGES ]] || { echo "Missing renderer: $SPINORAMA_RENDER_IMAGES" >&2; exit 1; }
    fi

    if [[ $workflow == website ]]; then
        step 'Checking speaker metadata' "$release/generate-graph" --metadata-dir datas/measurements --check-meta
        ./scripts/update_pictures.sh
        speaker_image_flags=()
        headphone_image_flags=(--no-public-images)
        if [[ $SPINORAMA_EMIT_PUBLIC_IMAGES == 1 ]]; then
            speaker_image_flags=(--render-png --render-webp)
            headphone_image_flags=(--render-images-bin "$SPINORAMA_RENDER_IMAGES" --render-webp)
        fi
        step 'Generating speaker graphs' "$THEPYTHON" scripts/website_speaker_graphs.py "$release/generate-graph" \
            --metadata-dir datas/measurements --data-dir . "${force[@]}" "${limit[@]}" "${speaker_image_flags[@]}"
        "$release/generate-meta" --metadata-dir datas/measurements --output-dir dist/json --private-output-dir dist-private/json --public-plot-dir dist/speakers
        step 'Computing headphone EQ' "$release/generate-peq-headphone" --batch "${force[@]}"
        "$release/generate-headphone-meta" --datas-dir ./datas --output-dir dist/json
        "$release/generate-headphone-graph" --headphones "${headphone_image_flags[@]}" "${force[@]}"
        step 'Generating radar graphs' "$release/generate-radar" --data-dir . "${force[@]}"
        "$release/generate-eq-compare" --data-dir . "${force[@]}" "${limit[@]}"
        "$THEPYTHON" ./scripts/generate_stats.py --print=eq_csv --log-level=ERROR > "build/spinorama.org-$(date +%F).csv" 2>&1
    else
        for binary in generate-headphone-meta generate-headphone-graph generate-peq-headphone; do
            [[ -x $release/$binary ]] || { echo "Missing executable: $release/$binary (run without --skip-build)" >&2; exit 1; }
        done
        if ((refresh)); then
            "$THEPYTHON" ./scripts/scrape_asr_headphones.py --rescrape-bad "${headphone[@]}"
            "$THEPYTHON" ./scripts/generate_headphone_datas.py
        fi
        step 'Computing headphone EQ' "$release/generate-peq-headphone" --batch --jobs "$JOBS" "${eq_selection[@]}" "${force[@]}"
        "$release/generate-headphone-meta" --datas-dir ./datas --output-dir dist/json
        headphone_image_flags=(--no-public-images)
        if [[ $SPINORAMA_EMIT_PUBLIC_IMAGES == 1 ]]; then
            headphone_image_flags=(--render-images-bin "$SPINORAMA_RENDER_IMAGES" --render-webp)
        fi
        "$release/generate-headphone-graph" --headphones --data-dir . --jobs "$JOBS" \
            "${headphone_image_flags[@]}" "${graph_selection[@]}" "${force[@]}"
    fi

    "$THEPYTHON" ./scripts/svg2symbols.py > build/website/symbols.html || { rm -f build/website/symbols.html; exit 1; }
    html=(--optim)
    if [[ $site == dev ]]; then html=(--dev --optim "--sitedev=$DEPLOY_DEV_URL"); fi
    if [[ $workflow == website ]]; then
        ./scripts/update_brands.sh || { rm -f build/website/brands.html; exit 1; }
        ./scripts/update_reviewers.sh || { rm -f build/website/reviewers.html; exit 1; }
    else
        html+=(--skip-speakers)
    fi
    step 'Building HTML' "$THEPYTHON" ./scripts/generate_html.py "${html[@]}"
    if [[ $workflow == website ]]; then
        if command -v quarto >/dev/null 2>&1; then
            step 'Building manual' quarto render manual --to html
        else
            echo "WARNING: quarto not found on PATH; skipping manual build." >&2
        fi
    elif ((check_html)); then
        ./scripts/check_html.sh
    fi
    "$THEPYTHON" ./scripts/check_public_dist.py ./dist
    if ((!deploy)); then elapsed "Skipping deployment to $site"
    elif [[ $site == prod ]]; then ./scripts/update_prod_ovh.sh
    else ./scripts/update_dev.sh
    fi
    elapsed 'Update complete'
