#!/bin/sh
# Keep dynamic graph inputs private and in sync with the public dev pictures.
set -eu

REPO_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
HOST=${DEV_API_HOST:-web01.spin}
DATA_DIR=${SPINORAMA_DATA_DIR:-/home/spin/spinorama-data/api}
RUN_DIR=/home/spin/run/spin-api
# shellcheck source=scripts/dev_deploy_common.sh
. "$REPO_ROOT/scripts/dev_deploy_common.sh"

case "$DATA_DIR" in
    /var/www|/var/www/*|*[!a-zA-Z0-9_./-]*|'')
        echo "Private graph data requires a path outside nginx roots: $DATA_DIR" >&2
        exit 2 ;;
    /*) ;;
    *) echo "SPINORAMA_DATA_DIR must be absolute" >&2; exit 2 ;;
esac
if [ ! -d "$REPO_ROOT/dist-private/speakers" ]; then
    echo "Missing private graph bundles; run just graphs before deployment." >&2
    exit 1
fi

echo "Checking available space on $HOST for $DATA_DIR"
check_dev_space "$HOST" "$DATA_DIR"
dev_ssh "$HOST" "mkdir -p '$DATA_DIR/speakers' '$DATA_DIR/assets' '$RUN_DIR/datas'"
# Sync pristine private curve JSONs and trace bundles for the API and graph renderer.
echo "Syncing speaker graph inputs. This can take several minutes."
dev_rsync -az --stats "$REPO_ROOT/dist-private/speakers/" "$HOST:$DATA_DIR/speakers/"
if [ -d "$REPO_ROOT/dist-private/headphones" ]; then
    echo "Syncing headphone graph inputs"
    dev_ssh "$HOST" "mkdir -p '$DATA_DIR/headphones-graphs'"
    dev_rsync -az "$REPO_ROOT/dist-private/headphones/" "$HOST:$DATA_DIR/headphones-graphs/"
fi
echo "Syncing catalogues, origins.toml, and API startup script"
# Full speaker catalogues live in dist-private/json; dist/json omits
# licence-restricted measurements.
dev_rsync -az --include='metadata*.json*' --include='eqdata.json*' --exclude='*' \
    "$REPO_ROOT/dist-private/json/" "$HOST:$DATA_DIR/assets/"
dev_rsync -az --include='headphone*.json*' --exclude='*' \
    "$REPO_ROOT/dist/json/" "$HOST:$DATA_DIR/assets/"
if [ -d "$REPO_ROOT/datas/headphones" ]; then
    dev_rsync -az "$REPO_ROOT/datas/headphones/" "$HOST:$DATA_DIR/assets/headphones/"
fi
dev_rsync -az "$REPO_ROOT/datas/origins.toml" "$HOST:$RUN_DIR/datas/"
dev_rsync -az "$REPO_ROOT/scripts/spinorama-api-start.sh" "$HOST:$RUN_DIR/"
echo "Updated private dev graph inputs at $HOST:$DATA_DIR"
