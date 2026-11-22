#!/usr/bin/env python3
# -*- coding: utf-8 -*-
# A library to display spinorama charts
#
# Copyright (C) 2020-2024 Pierre Aubert pierre(at)spinorama(dot)org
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

import argparse
from pathlib import Path
import re
import shutil


ANGLES = re.compile(r"Phi(\d+)Theta([+-]?\d+)\.txt$", re.IGNORECASE)
CURVE_START = re.compile(r"^[ \t]*Curve\s*=\s*\[", re.MULTILINE)


def write_curve(source, destination):
    content = source.read_text()
    if start := CURVE_START.search(content):
        content, end, _ = content[start.end() :].partition("];")
        if not end:
            raise ValueError(f"{source} has no closing ]; for its curve")
    else:
        first, _, rest = content.partition("\n")
        if first.strip().lower().startswith("freq[hz]"):
            content = rest
    rows = content.strip("\n")
    destination.write_text(f"Freq[Hz]     dBSPL  Phase[Deg]\n{rows}\n")


def process(speakername, swap_hv=False):
    orientations = {0: "_V", 90: "_H"} if swap_hv else {0: "_H", 90: "_V"}
    inputs = {}
    for source in sorted(Path(".").glob("*.txt")):
        match = ANGLES.search(source.name)
        if match is None:
            continue
        phi, theta = map(int, match.groups())
        if phi not in orientations or theta == 360:
            continue
        if theta > 180:
            theta -= 360
        key = (orientations[phi], theta)
        if key in inputs:
            raise ValueError(f"{inputs[key]} and {source} both map to {key[0]} {theta}°")
        inputs[key] = source

    for (orient, theta), source in inputs.items():
        destination = Path("..") / f"{speakername} {orient} {theta}.txt"
        write_curve(source, destination)
        if abs(theta) == 180 and (orient, -theta) not in inputs:
            shutil.copy(destination, Path("..") / f"{speakername} {orient} {-theta}.txt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("speakername")
    parser.add_argument(
        "--swap-hv",
        action="store_true",
        help="swap horizontal and vertical measurement output labels",
    )
    args = parser.parse_args()
    try:
        process(args.speakername, args.swap_hv)
    except ValueError as error:
        parser.error(str(error))
