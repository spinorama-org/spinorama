#!/bin/bash
# Runs on the production host through deploy_nginx_prod.sh.
set -euo pipefail
case ${1:-} in --apply|--check) ;; *) exit 2;; esac
stage=$PWD
candidate=$stage/candidate
nginx_files=(nginx.conf conf.d/bot-protection.conf conf.d/brotli.conf conf.d/gzip.conf
    snippets/alderson-shadow.conf snippets/bot-protection-server.conf
    snippets/deny-repository-metadata.conf snippets/portal-redirects-prod.conf
    sites-available/spinorama-api sites-available/spinorama-prod sites-available/measurements-prod)
enabled_sites=(measurements-prod)
launch=/home/spin/run/spin-api/spinorama-api-start.sh
socket=/home/spin/run/api-proxy/api.sock
getent group spinorama-proxy >/dev/null
cp -a /etc/nginx "$candidate"
for file in "${nginx_files[@]:1}"; do install -m 644 "conf/etc/nginx/$file" "$candidate/$file"; done
for site in "${enabled_sites[@]}"; do ln -sfn "../sites-available/$site" "$candidate/sites-enabled/$site"; done
# Preserve the VPS's certificates, module set and unrelated virtual hosts.
python3 - "$candidate/nginx.conf" <<'PY'
from pathlib import Path
import re, sys
p = Path(sys.argv[1])
s = p.read_text()
directive = next(line for line in Path("conf/etc/nginx/nginx.conf").read_text().splitlines() if line.startswith("user "))
user = r"(?m)^[ \t]*user\s+[^;\n]+;[^\n]*$"
s = re.sub(user, directive, s) if re.search(user, s) else directive + "\n" + s
if not re.search(r"(?m)^\s*include\s+/etc/nginx/conf\.d/\*\.conf;", s):
    for conf in ("bot-protection.conf", "brotli.conf", "gzip.conf"):
        if not re.search(rf"(?m)^\s*include\s+/etc/nginx/conf\.d/{re.escape(conf)};", s):
            s, count = re.subn(
                r"(?m)^([ \t]*)include /etc/nginx/sites-enabled/",
                rf"\1include /etc/nginx/conf.d/{conf};\n\g<0>",
                s,
                count=1,
            )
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
for site in "${enabled_sites[@]}"; do
    if [[ -L /etc/nginx/sites-enabled/$site || -f /etc/nginx/sites-enabled/$site ]]; then
        mkdir -p "$backup/sites-enabled"
        cp -a "/etc/nginx/sites-enabled/$site" "$backup/sites-enabled/$site"
    fi
done
cp -p "$launch" "$backup/launcher"
echo "Backup: $backup"
rollback() {
    trap - ERR
    for file in "${nginx_files[@]}"; do
        if [[ -f $backup/$file ]]; then cp -p "$backup/$file" "/etc/nginx/$file"; else rm -f "/etc/nginx/$file"; fi
    done
    for site in "${enabled_sites[@]}"; do
        if [[ -L $backup/sites-enabled/$site || -f $backup/sites-enabled/$site ]]; then
            cp -a "$backup/sites-enabled/$site" "/etc/nginx/sites-enabled/$site"
        else
            rm -f "/etc/nginx/sites-enabled/$site"
        fi
    done
    cp -p "$backup/launcher" "$launch"
    supervisorctl restart spinorama-api
    nginx -t && systemctl reload-or-restart nginx
    exit 1
}
trap rollback ERR
install -d -m 2750 -o spin -g spinorama-proxy /home/spin/run/api-proxy
install -d -m 0750 -o nobody -g spinorama-proxy /var/cache/nginx/spinorama-compare
for file in "${nginx_files[@]}"; do install -m 644 "$candidate/$file" "/etc/nginx/$file"; done
for site in "${enabled_sites[@]}"; do ln -sfn "../sites-available/$site" "/etc/nginx/sites-enabled/$site"; done
install -o spin -g spin -m 755 scripts/spinorama-api-start.sh "$launch"
nginx -t
supervisorctl restart spinorama-api
for _ in {1..20}; do
    if curl -fsS --unix-socket "$socket" http://localhost/v1/speakers >/dev/null 2>&1; then break; fi
    sleep 1
done
curl -fsS --unix-socket "$socket" http://localhost/v1/speakers >/dev/null
test "$(stat -c '%G:%a' "$socket")" = spinorama-proxy:660
systemctl reload-or-restart nginx
# Wait for new workers to handle fresh TLS connections.
for _ in {1..15}; do
    if curl -fsS --resolve api.spinorama.org:443:127.0.0.1 https://api.spinorama.org/v1/speakers >/dev/null; then
        echo 'Production API reachable through nginx.'
        exit 0
    fi
    sleep 1
done
false
