#!/bin/bash
# Runs on the production host through deploy_nginx_prod.sh.
set -euo pipefail
case ${1:-} in --apply|--check) ;; *) exit 2;; esac
stage=$PWD
candidate=$stage/candidate
nginx_files=(nginx.conf conf.d/bot-protection.conf snippets/bot-protection-server.conf
    snippets/deny-repository-metadata.conf sites-available/spinorama-api sites-available/spinorama-prod)
launch=/home/spin/run/spin-api/spinorama-api-start.sh
socket=/home/spin/run/api-proxy/api.sock
getent group spinorama-proxy >/dev/null
cp -a /etc/nginx "$candidate"
for file in "${nginx_files[@]:1}"; do install -m 644 "conf/etc/nginx/$file" "$candidate/$file"; done
if [[ ! -e $candidate/snippets/spinorama-banned.conf ]]; then
    nginx_files+=(snippets/spinorama-banned.conf)
    install -m 644 conf/etc/nginx/snippets/spinorama-banned.conf "$candidate/snippets/"
fi
# Preserve the VPS's certificates, module set and unrelated virtual hosts.
python3 - "$candidate/nginx.conf" <<'PY'
from pathlib import Path
import re, sys
p = Path(sys.argv[1])
s = p.read_text()
directive = next(line for line in Path("conf/etc/nginx/nginx.conf").read_text().splitlines() if line.startswith("user "))
user = r"(?m)^[ \t]*user\s+[^;\n]+;[^\n]*$"
s = re.sub(user, directive, s) if re.search(user, s) else directive + "\n" + s
if not re.search(r"(?m)^\s*include\s+/etc/nginx/conf\.d/(?:\*|bot-protection)\.conf;", s):
    s, count = re.subn(r"(?m)^([ \t]*)include /etc/nginx/sites-enabled/", r"\1include /etc/nginx/conf.d/bot-protection.conf;\n\g<0>", s, count=1)
    if not count:
        sys.exit("Cannot locate the VPS http-scope vhost includes")
p.write_text(s)
PY
# Only the test process sees this copy mounted at /etc/nginx.
unshare --mount --propagation private bash -ec 'mount --bind "$1" /etc/nginx; nginx -t' _ "$candidate"
[[ $1 == --apply ]] || exit 0

backup=$(mktemp -d /var/backups/spinorama-nginx.XXXXXXXX)
for file in "${nginx_files[@]}"; do
    if [[ -f /etc/nginx/$file ]]; then
        mkdir -p "$backup/$(dirname "$file")"
        cp -p "/etc/nginx/$file" "$backup/$file"
    fi
done
cp -p "$launch" "$backup/launcher"
echo "Backup: $backup"
rollback() {
    trap - ERR
    for file in "${nginx_files[@]}"; do
        if [[ -f $backup/$file ]]; then cp -p "$backup/$file" "/etc/nginx/$file"; else rm -f "/etc/nginx/$file"; fi
    done
    cp -p "$backup/launcher" "$launch"
    supervisorctl restart spinorama-api
    nginx -t && systemctl reload nginx
    exit 1
}
trap rollback ERR
install -d -m 2750 -o spin -g spinorama-proxy /home/spin/run/api-proxy
install -d -m 0750 -o nobody -g spinorama-proxy /var/cache/nginx/spinorama-compare
for file in "${nginx_files[@]}"; do install -m 644 "$candidate/$file" "/etc/nginx/$file"; done
install -o spin -g spin -m 755 scripts/spinorama-api-start.sh "$launch"
nginx -t
supervisorctl restart spinorama-api
for i in {1..20}; do
    if curl -fsS --unix-socket "$socket" http://localhost/demo/v1/speakers >/dev/null 2>&1; then break; fi
    sleep 1
done
curl -fsS --unix-socket "$socket" http://localhost/demo/v1/speakers >/dev/null
test "$(stat -c '%G:%a' "$socket")" = spinorama-proxy:660
systemctl reload nginx
# Wait for new workers to handle fresh TLS connections.
for i in {1..15}; do
    if curl -fsS --resolve api.spinorama.org:443:127.0.0.1 https://api.spinorama.org/demo/v1/speakers >/dev/null; then
        echo 'Production API reachable through nginx.'
        exit 0
    fi
    sleep 1
done
false
