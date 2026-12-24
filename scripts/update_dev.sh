#!/bin/sh
# A library to display spinorama charts
#
# Copyright (C) 2020-2025 Pierre Aubert pierre(at)spinorama(dot)org
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <https://www.gnu.org/licenses/>.

# TARGET=$HOME/src/spinorama-org/spinorama
# TARGET=/var/www/html/spinorama-prod
# TARGET=/var/www/html/spinorama-dev
# TARGET=pierre@ch.spinorama.org:/var/www/html/spinorama-dev
# TARGET=pierre@es.spinorama.org:/var/www/html/spinorama-dev
#TARGET=pierre@dev.spinorama.org:/var/www/html/spinorama-dev
# TARGET=pierre@web:/var/www/html/spinorama-dev
HOST=web01.spin
DESTINATION=/var/www/html/spinorama-dev
TARGET=$HOST:$DESTINATION
SCRIPT_DIR=$(dirname -- "$0")
# shellcheck source=scripts/dev_deploy_common.sh
. "$SCRIPT_DIR/dev_deploy_common.sh"
# check
if grep -Fq 'www.spinorama.org' dist/*.html; then
    echo "KO found prod url in dev site"
    exit 1
elif [ "$?" -ne 1 ]; then
    exit 1
else
    echo "OK checking for prod site in dev"
fi
# the JS bundle embeds the site URL too (meta-*.js); a prod-flavoured
# build deployed to dev makes the frontend fetch prod JSON cross-origin
prod_bundles=$(grep -lF "https://www.spinorama.org" dist/js/meta-*.js 2>/dev/null)
if [ -n "$prod_bundles" ]; then
    echo "KO found prod url in dev JS bundle (dist/js/meta-*)"
    printf '%s\n' "$prod_bundles"
    echo "Rebuild for dev with: just build-dev-site"
    exit 1;
else
    echo "OK checking for prod site in dev JS bundle"
fi
if grep -Fq 'spinorama.internet-box.ch' dist/*.html; then
    echo "KO found old dev url in dev site"
    exit 1
elif [ "$?" -ne 1 ]; then
    exit 1
else
    echo "OK checking for old dev URL"
fi
echo "Validating the public build"
python3 ./scripts/check_public_dist.py ./dist || exit 1
echo "Checking available space on $HOST for $DESTINATION"
check_dev_space "$HOST" "$DESTINATION" || exit 1
# Refresh the private bundles used to render graph-option changes too.
echo "Syncing private dev graph inputs"
sh "$SCRIPT_DIR/update_graph_data_dev.sh" || exit 1
# Install and validate the dev cache policy before uploading site assets.
echo "Validating and installing the dev nginx configuration"
sh "$SCRIPT_DIR/deploy_nginx_dev.sh" || exit 1
# copy
echo "Syncing public website files to $TARGET"
# Speaker and headphone graphs are rendered dynamically via /graph-render/graph.webp on the API;
# keep dist/pictures (icons, logos, speaker/headphone photos) while excluding generated graph pictures.
dev_rsync -arvz --delete --exclude=/app/ \
    --exclude='/speakers/**.webp' --exclude='/speakers/**.png' \
    --exclude='/headphones/**.webp' --exclude='/headphones/**.png' \
    ./dist/ "$TARGET/" || exit 1
echo "Verifying public files by checksum. This can take several minutes."
changes=$(dev_rsync -rcln --delete --exclude=/app/ \
    --exclude='/speakers/**.webp' --exclude='/speakers/**.png' \
    --exclude='/headphones/**.webp' --exclude='/headphones/**.png' \
    --itemize-changes ./dist/ "$TARGET/") || exit 1
if [ -n "$changes" ]; then
    echo "KO: destination differs from the checked public tree" >&2
    printf '%s\n' "$changes" >&2
    exit 1
fi
echo "OK: destination contents verified"
echo "API code changes require: just deploy-binaries-dev, then restart spinorama-api on web01.spin."
