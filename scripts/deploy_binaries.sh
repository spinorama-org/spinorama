#!/bin/sh
# Build the server binaries on an x86-64 Linux builder, fetch them locally,
# and install them under ~/spinorama-bin on the requested deployment host.
# Usage: scripts/deploy_binaries.sh [dev|prod|all]

set -eu

TARGET=${1:-dev}
BUILD_HOST=${LINUX_BUILD_HOST:-pierre@horn.local}
DEV_HOST=web01.spin
PROD_HOST=ovhspin
REMOTE_BIN=spinorama-bin
REMOTE_BUILD=.cache/spinorama/linux-deploy
REPO_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
# shellcheck source=scripts/dev_deploy_common.sh
. "$REPO_ROOT/scripts/dev_deploy_common.sh"

BINARIES_DEV="generate-graph generate-peq generate-meta generate-radar generate-eq-compare generate-headphone-meta generate-headphone-graph generate-peq-headphone spinorama-api"
BINARIES_PROD=spinorama-api

case "$TARGET" in
    dev|all) build_bins=$BINARIES_DEV ;;
    prod) build_bins=$BINARIES_PROD ;;
    *) echo "Usage: $0 [dev|prod|all]" >&2; exit 2 ;;
esac

builder_stage=
install_host=
install_stage=
artifact_dir=
artifacts_ready=no
cleanup() {
    if [ -n "$install_stage" ]; then
        dev_ssh "$install_host" rm -rf -- "$install_stage" || :
    fi
    if [ -n "$builder_stage" ]; then
        dev_ssh "$BUILD_HOST" rm -rf -- "$builder_stage" || :
    fi
    if [ -n "$artifact_dir" ] && [ "$artifacts_ready" = no ]; then
        rm -rf -- "$artifact_dir"
    fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "==> Preparing Linux build on $BUILD_HOST"
builder_stage=$(dev_ssh "$BUILD_HOST" sh -s -- "$REMOTE_BUILD" <<'REMOTE'
set -eu
if [ "$(uname -sm)" != 'Linux x86_64' ]; then
    echo "The Linux builder must run on x86-64 Linux" >&2
    exit 1
fi
mkdir -p "$1"
mktemp -d "$1/run.XXXXXXXX"
REMOTE
)
case "$builder_stage" in
    *[!a-zA-Z0-9./-]*) builder_stage=; exit 1 ;;
    "$REMOTE_BUILD"/run.????????) ;;
    *) builder_stage=; exit 1 ;;
esac

echo "==> Syncing Cargo workspace sources to $BUILD_HOST"
dev_rsync -az "$REPO_ROOT/Cargo.toml" "$REPO_ROOT/Cargo.lock" "$BUILD_HOST:$builder_stage/"
dev_rsync -az \
    --exclude .git --exclude target --exclude '*.tmp' \
    --exclude '/spinorama-native-ui/android/gradle/.gradle/' \
    --exclude '/spinorama-native-ui/android/gradle/build/' \
    --exclude '/spinorama-native-ui/android/gradle/app/build/' \
    --exclude '/spinorama-native-ui/ios/lib/' \
    "$REPO_ROOT/crates/" "$BUILD_HOST:$builder_stage/crates/"

echo "==> Building Linux release binaries on $BUILD_HOST"
# Use isolated source uploads, then serialize builds and artifact collection
# around the shared Cargo cache on the builder.
# shellcheck disable=SC2086
dev_ssh "$BUILD_HOST" flock "$REMOTE_BUILD/build.lock" sh -s -- \
    "$REMOTE_BUILD" "$builder_stage" "$TARGET" $build_bins <<'REMOTE'
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/$1/target"
cd "$2"
mode=$3
shift 3
if [ "$mode" = prod ]; then
    cargo build --locked --release -p spinorama-api
else
    cargo build --locked --release -p spinorama-generate -p spinorama-api
fi

mkdir artifacts
for bin do
    cp "$CARGO_TARGET_DIR/release/$bin" artifacts/
done
if [ "$mode" != dev ]; then
    symbols=$(objdump -T artifacts/spinorama-api)
    printf '%s\n' "$symbols" | sed -n 's/.*(GLIBC_\([0-9.]*\)).*/\1/p' \
        | sort -V | tail -n 1 > artifacts/glibc-required
    test -s artifacts/glibc-required
fi
REMOTE

echo "==> Fetching Linux binaries from $BUILD_HOST to this machine"
artifact_root=$REPO_ROOT/build/linux-x86_64
mkdir -p "$artifact_root"
artifact_dir=$(mktemp -d "$artifact_root/build.XXXXXXXX")
dev_rsync -az "$BUILD_HOST:$builder_stage/artifacts/" "$artifact_dir/"
for bin in $build_bins; do
    test -s "$artifact_dir/$bin" && test -x "$artifact_dir/$bin" || {
        echo "KO: missing or incomplete Linux binary: $bin" >&2
        exit 1
    }
done
artifacts_ready=yes
echo "==> Linux binaries saved to $artifact_dir"

install_and_smoke() {
    install_host=$1
    bins=$2
    if [ "$install_host" = "$PROD_HOST" ]; then
        required=$(cat "$artifact_dir/glibc-required")
        available=$(dev_ssh "$install_host" getconf GNU_LIBC_VERSION)
        available=${available#glibc }
        newest=$(printf '%s\n%s\n' "$required" "$available" | sort -V | tail -n 1)
        if [ "$newest" != "$available" ]; then
            echo "KO: spinorama-api needs glibc $required; $install_host has $available" >&2
            exit 1
        fi
    fi

    echo "==> Staging local Linux binaries on $install_host"
    check_dev_space "$install_host" "$REMOTE_BIN"
    install_stage=$(dev_ssh "$install_host" "mkdir -p $REMOTE_BIN && mktemp -d $REMOTE_BIN/.incoming.XXXXXXXX")
    case "$install_stage" in
        *[!a-zA-Z0-9./-]*) install_stage=; exit 1 ;;
        "$REMOTE_BIN"/.incoming.????????) ;;
        *) install_stage=; exit 1 ;;
    esac

    for bin in $bins; do printf '%s\n' "$bin"; done \
        | dev_rsync -az --files-from=- "$artifact_dir/" "$install_host:$install_stage/"

    echo "==> Smoke testing and installing on $install_host"
    dev_ssh "$install_host" flock "$REMOTE_BIN/.install.lock" sh -s -- "$install_stage" "$REMOTE_BIN" <<'REMOTE'
set -eu
stage=$1
directory=$2
for binary in "$stage"/*; do
    "$binary" --help >/dev/null
done
for binary in "$stage"/*; do
    installed=$directory/${binary##*/}
    # Keep a rollback copy and replace by rename so a running API keeps its inode.
    if [ -f "$installed" ]; then
        ln -f -- "$installed" "$installed.old"
    fi
    mv -f -- "$binary" "$installed"
done
rmdir "$stage"
REMOTE
    install_stage=
    echo "Installed on $install_host:~/$REMOTE_BIN"
    echo "An administrator can activate the new API with: sudo supervisorctl restart spinorama-api"
}

if [ "$TARGET" = dev ] || [ "$TARGET" = all ]; then
    install_and_smoke "$DEV_HOST" "$BINARIES_DEV"
fi
if [ "$TARGET" = prod ] || [ "$TARGET" = all ]; then
    install_and_smoke "$PROD_HOST" "$BINARIES_PROD"
fi
