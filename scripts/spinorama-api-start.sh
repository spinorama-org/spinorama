#!/bin/bash
# Start the Rust spinorama API server (replaces gunicorn_start.sh).
#
# Single process, thread-per-connection, no worker pool: the API
# serves a few requests per second and the goal is a small resident
# set on the 2 GB VPS, not throughput.
set -eu

DIR=${SPINORAMA_API_DIR:-/home/spin/run/spin-api}
# Supervisor does not set $HOME, so default from the service home.
SERVICE_HOME=${HOME:-/home/spin}
BIN=${SPINORAMA_API_BIN:-$SERVICE_HOME/spinorama-bin/spinorama-api}
# Private data read by this binary only; never below an nginx root.
DATA_DIR=${SPINORAMA_DATA_DIR:-$SERVICE_HOME/spinorama-data/api}

export SPINORAMA_API_FILES="${SPINORAMA_API_FILES:-$DATA_DIR}"
export SPINORAMA_SPINFILES="${SPINORAMA_SPINFILES:-$SPINORAMA_API_FILES/speakers}"
export SPINORAMA_ORIGINS_TOML="${SPINORAMA_ORIGINS_TOML:-$DIR/datas/origins.toml}"
# The setgid proxy directory gives the socket its nginx-accessible group.
export SPINORAMA_API_BIND="${SPINORAMA_API_BIND:-unix:/home/spin/run/api-proxy/api.sock}"
# On-the-fly /compare.webp pictures are cached here (content-hashed);
# the API renders at most SPINORAMA_COMPARE_MAX_RENDERS_PER_MIN per
# minute (default 60) and answers 503 + Retry-After beyond that.
export SPINORAMA_COMPARE_CACHE="${SPINORAMA_COMPARE_CACHE:-$DIR/cache/compare}"
# Native-app API (/v1/app/*: the only access to licence-restricted
# `public_api = false` measurements): set to the hex SHA-256 of the
# app bearer token to enable; unset disables the routes (404).
# export SPINORAMA_APP_TOKEN_SHA256="$(printf %s "$TOKEN" | sha256sum | cut -d' ' -f1)"
# Anti-scraping cohort detector: "enforce" (default, returns 429 on
# bulk database scraping / fake browsers / VPN rotation), "audit"
# (log http.scraper.detected events without blocking), or "off".
export SPINORAMA_BOT_MODE="${SPINORAMA_BOT_MODE:-enforce}"
export SPINORAMA_BOT_BLOCK_SCORE="${SPINORAMA_BOT_BLOCK_SCORE:-100}"
export SPINORAMA_POW_BITS="${SPINORAMA_POW_BITS:-16}"

cd "$DIR"
exec "$BIN" serve
