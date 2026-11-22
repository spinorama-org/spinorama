#!/bin/bash
# From the checkout: --check validates against the VPS config; --apply activates it.
set -euo pipefail
mode=${1:---check}
case $mode in --check|--apply) ;; *) echo "usage: $0 [--check|--apply]" >&2; exit 2;; esac
cd "$(dirname "$0")/.."
host=${PROD_NGINX_HOST:-ovhubuntu}
COPYFILE_DISABLE=1 tar czf - conf/etc/nginx scripts/spinorama-api-start.sh scripts/install_nginx_prod.sh |
    ssh -o BatchMode=yes "$host" "sudo -n bash -c 'set -eu; d=\$(mktemp -d); trap \"rm -rf -- \\\"\$d\\\"\" EXIT; cd \"\$d\"; tar xzf -; bash scripts/install_nginx_prod.sh $mode'"
