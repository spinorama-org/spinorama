#!/bin/sh
# Deploy the Rust binaries to a server, per site:
#   dev  (web01): generate-graph, generate-peq, generate-meta,
#                 generate-radar, generate-eq-compare,
#                 generate-headphone-meta, generate-headphone-graph,
#                 generate-peq-headphone, spinorama-api
#   www  (ovhspin, production): spinorama-api only — it is the only
#                 binary the production services run; the generate-*
#                 tools are workstation/build-host tools.
#
# Usage: scripts/deploy_binaries.sh [dev|prod|all]
#
# The binaries are x86_64-linux and are built natively on the dev host
# (it has cargo and 12 cores). Cross-building from macOS with
# cargo-zigbuild currently fails in the upstream math-optimisation
# build script, which uses #[cfg(target_os)] inside build.rs (a host
# cfg) and therefore emits `framework=Accelerate` for Linux targets;
# the upstream fix is to read CARGO_CFG_TARGET_OS instead. The prod
# VPS (2 vCPU, 2 GB) is too small to build on, so it receives the
# dev-built binaries after a glibc check: the newest GLIBC_ symbol the
# binaries require must be <= the prod glibc version.
#
# The crates form one cargo workspace (root Cargo.toml), so the whole
# workspace skeleton (root manifest, lockfile, crates/) includes all
# native dependencies and is synced to a single remote build directory.
#
# Binaries land in ~/spinorama-bin/ on the target and are smoke-tested
# there. The GPUI renderer (spinorama-render-images) is not covered:
# gpui must be built on a Linux checkout of gpui-toolkit.

set -eu

TARGET=${1:-dev}
DEV_HOST=web01.spin
PROD_HOST=ovhspin
REMOTE_BIN=spinorama-bin
REMOTE_BUILD=spinorama-workspace-build
# shellcheck disable=SC1007
REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BINARIES_DEV="generate-graph generate-peq generate-meta generate-radar generate-eq-compare generate-headphone-meta generate-headphone-graph generate-peq-headphone spinorama-api"
BINARIES_PROD="spinorama-api"

case "$TARGET" in
    dev|prod|all) ;;
    *) echo "Usage: $0 [dev|prod|all]" >&2; exit 2 ;;
esac

echo "==> Syncing workspace sources to $DEV_HOST:~/$REMOTE_BUILD"
ssh "$DEV_HOST" "mkdir -p ~/$REMOTE_BUILD ~/$REMOTE_BIN"
rsync -az "$REPO_ROOT/Cargo.toml" "$REPO_ROOT/Cargo.lock" "$DEV_HOST:$REMOTE_BUILD/"
rsync -az --delete \
    --exclude target --exclude '*.tmp' \
    "$REPO_ROOT/crates/" "$DEV_HOST:$REMOTE_BUILD/crates/"

# Build only the packages the requested target installs: a
# --workspace build also compiles spinorama-native-ui (GPUI), whose
# fontconfig system dependency is not installed on the dev host, and
# a prod-only run needs nothing from spinorama-generate.
case "$TARGET" in
    prod) PACKAGES="-p spinorama-api" ;;
    *) PACKAGES="-p spinorama-generate -p spinorama-api" ;;
esac
echo "==> Building $PACKAGES on $DEV_HOST (native x86_64-linux)"
# A pipeline ending in tail hides Cargo's exit status in a POSIX shell.
ssh "$DEV_HOST" "cd ~/$REMOTE_BUILD && \
    if cargo build --locked --release $PACKAGES >deploy-build.log 2>&1; then \
        tail -3 deploy-build.log; \
    else \
        status=\$?; cat deploy-build.log >&2; exit \$status; \
    fi"

install_and_smoke() {
    host=$1
    if [ "$host" = "$DEV_HOST" ]; then
        bins=$BINARIES_DEV
    else
        bins=$BINARIES_PROD
    fi
    echo "==> Installing on $host:~/$REMOTE_BIN ($bins)"
    ssh "$host" "mkdir -p \$HOME/$REMOTE_BIN"
    if [ "$host" = "$DEV_HOST" ]; then
        for bin in $bins; do
            # Move the installed binary aside first: overwriting a
            # running executable in place fails with ETXTBSY
            # (spinorama-api is served by supervisor), while renaming
            # it keeps the live process on its old inode.
            ssh "$host" "mv -f ~/$REMOTE_BIN/$bin ~/$REMOTE_BIN/$bin.old 2>/dev/null || true"
            ssh "$host" "cp ~/$REMOTE_BUILD/target/release/$bin ~/$REMOTE_BIN/"
        done
    else
        tmp=$(mktemp -d)
        for bin in $bins; do
            rsync -az "$DEV_HOST:$REMOTE_BUILD/target/release/$bin" "$tmp/"
            # Same ETXTBSY guard as above before rsync overwrites.
            ssh "$host" "mv -f ~/$REMOTE_BIN/$bin ~/$REMOTE_BIN/$bin.old 2>/dev/null || true"
            rsync -az "$tmp/$bin" "$host:$REMOTE_BIN/"
        done
        rm -rf "$tmp"
    fi
    for bin in $bins; do
        ssh "$host" "chmod +x \$HOME/$REMOTE_BIN/$bin"
    done
    echo "==> Smoke test on $host"
    case " $bins " in
        *" generate-peq "*)
            ssh "$host" "\$HOME/$REMOTE_BIN/generate-peq --graphic-eq-list | head -3"
            # --version exits 0 without touching data, proving the ELF runs.
            ssh "$host" "\$HOME/$REMOTE_BIN/generate-radar --version"
            ssh "$host" "\$HOME/$REMOTE_BIN/generate-eq-compare --version"
            # The headphone bins have no --version flag; --help exits 0 without
            # touching data, proving the ELF runs.
            ssh "$host" "\$HOME/$REMOTE_BIN/generate-headphone-meta --help >/dev/null"
            ssh "$host" "\$HOME/$REMOTE_BIN/generate-headphone-graph --help >/dev/null"
            ssh "$host" "\$HOME/$REMOTE_BIN/generate-peq-headphone --help >/dev/null"
            # generate-graph without arguments must fail with its own message,
            # which proves the ELF runs under the target glibc.
            ssh "$host" "\$HOME/$REMOTE_BIN/generate-graph 2>&1 | head -2 || true"
            ;;
    esac
    ssh "$host" "\$HOME/$REMOTE_BIN/spinorama-api keys 2>&1 | head -1 || true"
    echo "API service must be restarted to use the new binary; an administrator on $host must run: sudo supervisorctl restart spinorama-api"
}

if [ "$TARGET" = "dev" ] || [ "$TARGET" = "all" ]; then
    install_and_smoke "$DEV_HOST"
fi

if [ "$TARGET" = "prod" ] || [ "$TARGET" = "all" ]; then
    required=$(ssh "$DEV_HOST" "objdump -T ~/$REMOTE_BUILD/target/release/spinorama-api | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1")
    required=${required#GLIBC_}
    prod_glibc=$(ssh "$PROD_HOST" "ldd --version | head -1 | grep -o '[0-9.]*$'")
    newest=$(printf '%s\n%s\n' "$required" "$prod_glibc" | sort -V | tail -1)
    if [ "$newest" != "$prod_glibc" ]; then
        echo "KO: binaries require glibc $required but prod has $prod_glibc; not deploying." >&2
        echo "Build on an older-glibc host or fix the upstream cross-build (see header)." >&2
        exit 1
    fi
    echo "==> glibc check OK (require $required <= prod $prod_glibc)"
    install_and_smoke "$PROD_HOST"
fi

echo "Done ($TARGET)."
