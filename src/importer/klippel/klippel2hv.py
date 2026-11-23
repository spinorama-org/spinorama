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
import sys


ANGLES = re.compile(r"Phi(\d+)Theta([+-]?\d+)\.txt$", re.IGNORECASE)
CURVE_START = re.compile(r"^[ \t]*Curve\s*=\s*\[", re.MULTILINE)
COORD_X2 = re.compile(r"Param_Coord_x2\s*=\s*([+-]?[0-9.]+)", re.IGNORECASE)
COORD_X3 = re.compile(r"Param_Coord_x3\s*=\s*([+-]?[0-9.]+)", re.IGNORECASE)
COORD_FRONT = re.compile(
    r"Param_Coord_Front\s*=\s*['\"]?\s*([+-]?[0-9.]+)\s*,\s*([+-]?[0-9.]+)",
    re.IGNORECASE,
)
COORD_TOP = re.compile(
    r"Param_Coord_Top\s*=\s*['\"]?\s*([+-]?[0-9.]+)\s*,\s*([+-]?[0-9.]+)",
    re.IGNORECASE,
)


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


def _angle(value):
    degrees = float(value)
    if degrees != round(degrees):
        raise ValueError(f"coordinate angle {value} is not a whole number of degrees")
    return round(degrees) % 360


def _header_orientation(phi, theta, source):
    """Orientation implied by one file's Param_Coord_* header, or None.

    Returns (vertical_phi, up_sign): files with this phi (mod 180) form the
    vertical plane, and up_sign is the theta sign pointing at the speaker
    top. Which of x2/x3 is theta is derived by matching the header values
    against the angles in the filename.
    """
    with source.open() as handle:
        header = handle.read(4096)
    top = COORD_TOP.search(header)
    if top is None:
        return None
    x2, x3 = COORD_X2.search(header), COORD_X3.search(header)
    if x2 is None or x3 is None:
        raise ValueError(f"{source} has Param_Coord_Top but no Param_Coord_x2/x3")
    if phi == theta % 360:
        return None
    first, second = _angle(x2.group(1)), _angle(x3.group(1))
    if (first, second) == (theta % 360, phi):
        top_theta, top_phi = _angle(top.group(1)), _angle(top.group(2))
    elif (first, second) == (phi, theta % 360):
        top_phi, top_theta = _angle(top.group(1)), _angle(top.group(2))
    else:
        raise ValueError(f"{source} coordinates disagree with its filename angles")
    if front := COORD_FRONT.search(header):
        front_theta = _angle(front.group(1) if first == theta % 360 else front.group(2))
        if front_theta != 0:
            raise ValueError(f"{source} front is not at theta 0°")
    vertical_phi = top_phi % 180
    if vertical_phi not in (0, 90):
        raise ValueError(f"{source} top is in unknown plane phi {top_phi}°")
    # A top phi beyond 180° names the same plane from its other side.
    up_theta = top_theta if top_phi < 180 else (360 - top_theta) % 360
    if up_theta == 90:
        return vertical_phi, 1
    if up_theta == 270:
        return vertical_phi, -1
    raise ValueError(f"{source} top is not 90° away from the front direction")


def _detect_orientation(candidates):
    detected = None
    for phi, theta, source in candidates:
        orientation = _header_orientation(phi, theta, source)
        if orientation is None:
            continue
        if detected is not None and detected != orientation:
            raise ValueError(
                f"{source} top disagrees with the other files: cannot pick H/V planes"
            )
        detected = orientation
    return detected


def process(speakername, swap_hv=None):
    candidates = []
    for source in sorted(Path(".").glob("*.txt")):
        match = ANGLES.search(source.name)
        if match is None:
            continue
        phi, theta = map(int, match.groups())
        if phi not in (0, 90) or theta == 360:
            continue
        candidates.append((phi, theta, source))

    up_sign = 1
    if swap_hv is not None:
        orientations = {0: "_V", 90: "_H"} if swap_hv else {0: "_H", 90: "_V"}
    elif detected := _detect_orientation(candidates):
        vertical_phi, up_sign = detected
        orientations = {vertical_phi: "_V", (vertical_phi + 90) % 180: "_H"}
        print(
            f"note: Param_Coord_Top puts the top in the Phi{vertical_phi} plane: "
            f"Phi{vertical_phi} -> _V (use --swap-hv/--no-swap-hv to override)",
            file=sys.stderr,
        )
    else:
        orientations = {0: "_H", 90: "_V"}
        print(
            "warning: no Param_Coord_Top header found: assuming Phi0 is the "
            "horizontal plane (use --swap-hv for native Klippel exports, "
            "where Phi0 is vertical)",
            file=sys.stderr,
        )

    inputs = {}
    for phi, theta, source in candidates:
        if theta > 180:
            theta -= 360
        if orientations[phi] == "_V":
            theta *= up_sign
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
        action=argparse.BooleanOptionalAction,
        default=None,
        help="swap horizontal and vertical measurement output labels "
        "(Phi0 becomes _V); by default the planes are detected from the "
        "Param_Coord_Top header when present",
    )
    args = parser.parse_args()
    try:
        process(args.speakername, args.swap_hv)
    except ValueError as error:
        parser.error(str(error))
