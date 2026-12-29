#!/bin/bash
# Build Alderson (divergentlabsxyz/alderson) on spin.local, download the
# SHA-256-verified ONNX Runtime library and ONNX model bundle, and install
# them under ~/alderson on dev (web01.spin) and/or prod (ovhspin).
#
# Usage: scripts/deploy_alderson.sh [dev|prod|all]
set -euo pipefail

TARGET=${1:-dev}
BUILD_HOST=${LINUX_BUILD_HOST:-pierre@spin.local}
DEV_HOST=web01.spin
DEV_ADMIN_HOST=${DEV_NGINX_HOST:-web01.local}
PROD_HOST=ovhspin
PROD_ADMIN_HOST=${PROD_NGINX_HOST:-ovhubuntu}
ALDERSON_REPO=https://github.com/divergentlabsxyz/alderson.git
HF_REPO=divergentlabs/alderson
ORT_VERSION=1.32.0
ORT_SHA256_X64=bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503
REPO_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)

case "$TARGET" in
    dev|prod|all) ;;
    *) echo "Usage: $0 [dev|prod|all]" >&2; exit 2 ;;
esac

artifact_dir=$(mktemp -d "${TMPDIR:-/tmp}/alderson-artifacts.XXXXXX")
remote_stage=
cleanup() {
    if [ -n "$remote_stage" ]; then
        ssh -o BatchMode=yes "$BUILD_HOST" "rm -rf -- '$remote_stage'" || true
    fi
    rm -rf -- "$artifact_dir"
}
trap cleanup EXIT

echo "==> Building aldersond + fetching ONNX Runtime & model bundle on $BUILD_HOST"
remote_stage=$(ssh -o BatchMode=yes "$BUILD_HOST" "mktemp -d /tmp/alderson-build.XXXXXX")
ssh -o BatchMode=yes "$BUILD_HOST" bash -s -- "$remote_stage" "$ALDERSON_REPO" "$HF_REPO" "$ORT_VERSION" "$ORT_SHA256_X64" <<'REMOTE'
set -euo pipefail
stage=$1
repo=$2
hf_repo=$3
ort_version=$4
ort_sha=$5

if [ "$(uname -sm)" != "Linux x86_64" ]; then
    echo "Expected x86_64 Linux builder" >&2
    exit 1
fi

git clone --depth 1 "$repo" "$stage/src"
# Security: aldersond binds 0.0.0.0 by default with no auth; bind strictly to loopback.
python3 - "$stage/src/rust/aldersond/src/main.rs" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
text = p.read_text()
old = "SocketAddr::from(([0, 0, 0, 0],"
new = "SocketAddr::from(([127, 0, 0, 1],"
count = text.count(old)
if count != 2:
    sys.exit(f"Expected 2 bind sites for {old!r}, found {count}")
p.write_text(text.replace(old, new))
PY

cargo build --release --manifest-path "$stage/src/rust/aldersond/Cargo.toml"
mkdir -p "$stage/pkg/bin" "$stage/pkg/lib" "$stage/pkg/models/onnx"
cp "$stage/src/rust/aldersond/target/release/aldersond" "$stage/pkg/bin/aldersond"
chmod 755 "$stage/pkg/bin/aldersond"

# Download and verify ONNX Runtime shared library.
curl -fsSL "https://github.com/microsoft/onnxruntime/releases/download/v${ort_version}/onnxruntime-linux-x64-${ort_version}.tgz" \
    -o "$stage/ort.tgz"
echo "${ort_sha}  $stage/ort.tgz" | sha256sum -c -
tar -xzf "$stage/ort.tgz" -C "$stage"
cp -a "$stage/onnxruntime-linux-x64-${ort_version}/lib/libonnxruntime.so"* "$stage/pkg/lib/"

# Download ONNX model bundle from Hugging Face without requiring pip/huggingface-hub.
python3 - "$hf_repo" "$stage/pkg/models/onnx" <<'PY'
import json, pathlib, sys, urllib.request
repo = sys.argv[1]
out = pathlib.Path(sys.argv[2])
api_url = f"https://huggingface.co/api/models/{repo}/tree/main/onnx"
with urllib.request.urlopen(api_url, timeout=30) as resp:
    entries = json.loads(resp.read().decode())
files = [e["path"] for e in entries if e.get("type") == "file"]
if not files:
    sys.exit(f"No files found at {api_url}")
for rel in files:
    name = pathlib.Path(rel).name
    url = f"https://huggingface.co/{repo}/resolve/main/{rel}"
    print(f"Downloading {rel}...")
    urllib.request.urlretrieve(url, out / name)
PY

# Verify bundle contents using aldersond's own SHA-256 check via --bench.
LD_LIBRARY_PATH="$stage/pkg/lib" \
ORT_DYLIB_PATH="$stage/pkg/lib/libonnxruntime.so" \
"$stage/pkg/bin/aldersond" --bundle "$stage/pkg/models/onnx" --precision int8 --threads 1 --workers 1 --bench --bench-iters 5 >/dev/null
echo "OK: aldersond + int8 ONNX bundle smoke test passed"
REMOTE

echo "==> Fetching artifacts from $BUILD_HOST"
rsync -arz "$BUILD_HOST:$remote_stage/pkg/" "$artifact_dir/"

install_one() {
    local host=$1
    local admin=$2
    echo "==> Installing Alderson on $host"
    ssh -o BatchMode=yes "$host" "mkdir -p ~/alderson ~/run/alderson ~/log"
    rsync -arz --delete "$artifact_dir/" "$host:~/alderson/"
    scp -o BatchMode=yes "$REPO_ROOT/scripts/alderson-start.sh" "$host:~/run/alderson/alderson-start.sh"
    ssh -o BatchMode=yes "$host" "chmod 755 ~/run/alderson/alderson-start.sh"

    echo "==> Installing supervisor config on $admin"
    scp -o BatchMode=yes "$REPO_ROOT/conf/etc/supervisor/conf.d/alderson.conf" "$admin:/tmp/alderson.conf"
    ssh -o BatchMode=yes "$admin" "sudo -n install -m 644 /tmp/alderson.conf /etc/supervisor/conf.d/alderson.conf && rm -f /tmp/alderson.conf && sudo -n supervisorctl reread && sudo -n supervisorctl update"
    ssh -o BatchMode=yes "$admin" "sudo -n supervisorctl status alderson"
}

if [ "$TARGET" = dev ] || [ "$TARGET" = all ]; then
    install_one "$DEV_HOST" "$DEV_ADMIN_HOST"
fi
if [ "$TARGET" = prod ] || [ "$TARGET" = all ]; then
    install_one "$PROD_HOST" "$PROD_ADMIN_HOST"
fi
