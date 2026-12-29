#!/bin/bash
# Start the Alderson ONNX shadow-mode security sidecar (loopback-only).
set -eu

SERVICE_HOME=${HOME:-/home/spin}
ALDERSON_HOME=${ALDERSON_HOME:-$SERVICE_HOME/alderson}
BIN=${ALDERSON_BIN:-$ALDERSON_HOME/bin/aldersond}
BUNDLE=${ALDERSON_BUNDLE:-$ALDERSON_HOME/models/onnx}
LOG_DIR=${ALDERSON_LOG_DIR:-$SERVICE_HOME/log}
mkdir -p "$LOG_DIR"

export LD_LIBRARY_PATH="$ALDERSON_HOME/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export ORT_DYLIB_PATH="${ORT_DYLIB_PATH:-$ALDERSON_HOME/lib/libonnxruntime.so}"

# Keep resource usage small on the 2-vCPU / 1.9 GiB production VPS.
# Override via environment in supervisor config if needed.
PRECISION=${ALDERSON_PRECISION:-int8}
THREADS=${ALDERSON_THREADS:-1}
WORKERS=${ALDERSON_WORKERS:-1}
HTTP_PORT=${ALDERSON_HTTP_PORT:-18080}
GRPC_PORT=${ALDERSON_GRPC_PORT:-18081}
TIERS=${ALDERSON_TIERS:-auto_block,incident_page,verify}
ALERTS_LOG=${ALDERSON_ALERTS_LOG:-$LOG_DIR/alderson-alerts.jsonl}

exec "$BIN" \
    --bundle "$BUNDLE" \
    --precision "$PRECISION" \
    --threads "$THREADS" \
    --workers "$WORKERS" \
    --http-port "$HTTP_PORT" \
    --grpc-port "$GRPC_PORT" \
    --trust-forwarded-headers \
    --webhook-format ocsf \
    --webhook-tiers "$TIERS" \
    --jsonl-output "$ALERTS_LOG"
