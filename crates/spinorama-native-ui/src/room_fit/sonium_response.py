"""Compute Spinorama's ear-height pressure slice and seat sweep with sonium-py."""
import json
import sys

import numpy as np
from sonium.core import (
    BoundaryConfig, FrequencyConfig, Point3D, RectangularRoom,
    RoomSimulation, Source, SurfaceConfig,
)
from sonium.room import run_fast_hybrid

request = json.loads(sys.argv[1])
scene = request["scene"]
width, depth, height = scene["dims"]
room = RectangularRoom(width, depth, height)
sources = [Source.omnidirectional(Point3D(*p), name=f"Sub {i + 1}")
           for i, p in enumerate(request["sources"])]
surface = SurfaceConfig.absorption(request["absorption"])
walls = BoundaryConfig(floor=surface, ceiling=surface, walls=surface)


def response(points, frequencies):
    sim = RoomSimulation(room, sources, points, frequencies, boundaries=walls, speed_of_sound=343.0)
    # Sum coherent source pressures. A unit free-field monopole at 1 m is 1/(4π).
    pressure = run_fast_hybrid(sim).pressures.sum(axis=1)
    return 20 * np.log10(np.maximum(4 * np.pi * np.abs(pressure), 1e-9))


n = request["grid"]
points = [Point3D((x + 0.5) * width / n, (y + 0.5) * depth / n, scene["seat"][2])
          for y in range(n) for x in range(n)]
field = response(points, FrequencyConfig(scene["hz"], scene["hz"], 1))[0]
sweep = response([Point3D(*scene["seat"])], FrequencyConfig(20, 200, request["samples"]))[:, 0]
print(json.dumps({"field": field.tolist(), "seat_db": sweep.tolist()}, allow_nan=False))
