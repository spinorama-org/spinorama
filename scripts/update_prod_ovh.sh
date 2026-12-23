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

TARGET=ovhspin:/var/www/html/spinorama-prod

# check
command=$(grep dev.spinorama.org dist/*.html | wc -l)
if [ "${command}" -ne 0 ]; then
    echo "KO found DEV url in PROD site"
    exit 1;
else
    echo "OK checking for DEV site in PROD"
fi
command=$(grep -l "https://dev.spinorama.org" dist/js/meta-*.js dist/js/meta-*.min.js 2>/dev/null | wc -l)
if [ "${command}" -ne 0 ]; then
    echo "KO found DEV url in PROD JS bundle (dist/js/meta-*)"
    exit 1;
else
    echo "OK checking for DEV site in PROD JS bundle"
fi
command=$(grep spinorama.internet-box.ch dist/*.html | wc -l)
if [ "${command}" -ne 0 ]; then
    echo "KO found old dev url in prod site"
    exit 1;
else
    echo "OK checking for dev site in prod"
fi

python3 ./scripts/check_public_dist.py ./dist || exit 1

# copy
echo "Sync starts:"
# Speaker graphs are rendered dynamically via /graph-render/graph.webp on the API;
# excluding pre-rendered /speakers/**.webp keeps the VPS well within disk limits.
for target in "$TARGET"; do
    rsync -avrz --delete-before --exclude=/app/ --exclude='/speakers/**.webp' ./dist/ "$target/" || exit 1
    changes=$(rsync -rcln --delete --exclude=/app/ --exclude='/speakers/**.webp' --itemize-changes ./dist/ "$target/") || exit 1
    if [ -n "$changes" ]; then
        echo "KO: destination differs from the checked public tree" >&2
        printf '%s\n' "$changes" >&2
        exit 1
    fi
    echo "OK: destination contents verified"
done
