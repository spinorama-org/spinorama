# shellcheck shell=sh
# Shared transfer settings for the dev website and its private graph inputs.

dev_ssh() {
    ssh -oBatchMode=yes -oConnectTimeout=10 -oServerAliveInterval=15 -oServerAliveCountMax=3 "$@"
}

dev_rsync() {
    rsync --timeout=180 -e 'ssh -oBatchMode=yes -oConnectTimeout=10 -oServerAliveInterval=15 -oServerAliveCountMax=3' "$@"
}

check_dev_space() {
    dev_ssh "$1" sh -s -- "$2" <<'REMOTE'
set -eu
destination=$1
directory=$destination
while [ ! -d "$directory" ]; do
    directory=$(dirname -- "$directory")
done
space=$(df -Pk "$directory")
if ! printf '%s\n' "$space" | awk 'NR == 2 && $4 > 0 { writable = 1 } END { exit !writable }'; then
    printf 'KO: no writable disk space on %s for %s\n' "$(hostname)" "$destination" >&2
    df -h "$directory" >&2
    exit 1
fi
REMOTE
}
