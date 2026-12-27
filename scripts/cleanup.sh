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

# various cache files
rm -fr .sass-cache
# node stuff
rm -fr ./node_modules
# emacs stuff
rm -f ./TAGS ./*/*/TAGS
rm -f .*~ */*~ */*/*~
rm -f \.#*\# \#.*\# *.md.tmp \#*\#
# python venv
rm -fr spinorama-venv venv .venv .venv312
# python caches and packaging metadata, at any depth (never into
# .git/, the datas/ submodule or node_modules/, removed above)
find . -path ./.git -prune -o -path ./datas -prune -o -path ./node_modules -prune -o \
  -type d \( -name __pycache__ -o -name .pytest_cache -o -name .mypy_cache \
             -o -name .ruff_cache -o -name '*.egg-info' -o -name .ipynb_checkpoints \) \
  -prune -exec rm -fr {} +
find . -path ./.git -prune -o -path ./datas -prune -o -path ./node_modules -prune -o \
  -type f \( -name '*.pyc' -o -name '*.pyo' \) -exec rm -f {} +
rm -f .coverage coverage.xml
rm -fr coverage htmlcov .tox build src/build
# latex stuff
rm -fr ./book/.pytest_cache ./book/*.aux ./book/*.bbl ./book/*.blg ./book/*.lof ./book/*.out ./book/*.pdf ./book/*.toc ./book/*.back ./book/tmp ./book/*~
# Mac stuff
find . -path ./.git -prune -o -path ./datas -prune -o -name .DS_Store -exec rm -f {} +
# cython: generated C, objects, annotation HTML and extension
# modules next to each .pyx source
find src -name '*.pyx' | while read -r pyx; do
  rm -f "${pyx%.pyx}.c" "${pyx%.pyx}.o" "${pyx%.pyx}.html" \
        "${pyx%.pyx}.so" "${pyx%.pyx}".*.so
done
# legacy hand-built extension
rm -f src/spinorama/c_compute_scores.c
rm -f src/spinorama/c_compute_scores.so
rm -f src/spinorama/c_compute_scores.*.so
rm -f src/spinorama/c_compute_scores.*~
# in-place native extensions (maturin develop, build_ext --inplace)
find src -type f \( -name '*.so' -o -name '*.pyd' \) -exec rm -f {} +
# rust: ask cargo (honours CARGO_TARGET_DIR) for the workspace and
# for the excluded compute_scores_rust crate, then remove any
# stray target directories and mobile build outputs
if command -v cargo >/dev/null 2>&1; then
  cargo clean
  (cd src/spinorama/compute_scores_rust && cargo clean)
fi
rm -fr target
find crates src -maxdepth 4 -type d -name target -prune -exec rm -fr {} +
rm -fr crates/spinorama-native-ui/android/gradle/.gradle
rm -fr crates/spinorama-native-ui/android/gradle/build
rm -fr crates/spinorama-native-ui/android/gradle/app/build
rm -fr crates/spinorama-native-ui/android/gradle/app/src/main/jniLibs
rm -fr crates/spinorama-native-ui/ios/lib
# spinorama
rm -fr ./.cache
rm -fr ./dist
rm -fr ./dist-private
rm -fr ./dist-gpui
rm -fr ./build
rm -f *.log */*.log
rm -fr /tmp/ray
rm -fr **/results_*.csv
rm -f *.csv
rm -f nohup.out
