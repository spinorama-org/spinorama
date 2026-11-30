"""Measure presented-frame intervals during a Spinorama frequency cursor drag."""

from __future__ import annotations

import argparse
import contextlib
import itertools
import json
import math
import re
import shlex
import statistics
import subprocess
import time
import uuid
import xml.etree.ElementTree as ET
from dataclasses import dataclass

NANOSECONDS_PER_MILLISECOND = 1_000_000
PENDING_FENCE = (1 << 63) - 1
SETTLE_SECONDS = 0.2
CURSOR = re.compile(r"Show values at (\d+(?:\.\d+)?) hertz")
BOUNDS = re.compile(r"\[(\d+),(\d+)\]\[(\d+),(\d+)\]")


@dataclass(frozen=True)
class FrameHistory:
    refresh_ns: int
    presented_ns: tuple[int, ...]


def frame_history(output: str) -> FrameHistory:
    lines = output.strip().splitlines()
    if not lines or not lines[0].isdecimal() or int(lines[0]) <= 0:
        msg = "SurfaceFlinger returned no display refresh period"
        raise ValueError(msg)
    timestamps = set()
    for line in lines[1:]:
        fields = line.split()
        if len(fields) != 3 or not all(value.isdecimal() for value in fields):
            msg = "SurfaceFlinger returned an invalid frame history row"
            raise ValueError(msg)
        actual_present = int(fields[1])
        if 0 < actual_present < PENDING_FENCE:
            timestamps.add(actual_present)
    return FrameHistory(int(lines[0]), tuple(sorted(timestamps)))


def fresh_intervals(before: FrameHistory, after: FrameHistory) -> tuple[int, list[float]]:
    if before.refresh_ns != after.refresh_ns:
        msg = "Display refresh period changed during the trial"
        raise ValueError(msg)
    if not before.presented_ns or before.presented_ns[-1] not in after.presented_ns:
        msg = "Frame history lost its start marker. Retry with a shorter drag"
        raise ValueError(msg)
    boundary = after.presented_ns.index(before.presented_ns[-1])
    presents = after.presented_ns[boundary + 1 :]
    if len(presents) < 2:
        msg = "The chart presented fewer than two frames during the drag"
        raise ValueError(msg)
    intervals = [
        (right - left) / NANOSECONDS_PER_MILLISECOND for left, right in itertools.pairwise(presents)
    ]
    return len(presents), intervals


def candidate_layers(output: str, package: str) -> list[str]:
    # Recent Android versions enclose names in RequestedLayerState and include
    # parent metadata. Match buffer-layer names, avoiding input and activity tokens.
    activity = re.escape(f"{package}/dev.gpui.mobile.GpuiActivity")
    layer_name = re.compile(rf"({activity}#\d+|SurfaceView\[{activity}\][^#]*#\d+)(?:[ }}]|$)")
    layers = []
    for line in output.splitlines():
        match = layer_name.match(line.strip().removeprefix("RequestedLayerState{"))
        if match:
            layers.append(match[1])
    return layers


class Android:
    def __init__(self, adb: str, serial: str, package: str) -> None:
        self.adb = [adb, "-s", serial]
        self.package = package
        self.xml_path = f"/data/local/tmp/spinorama-frames-{uuid.uuid4().hex}.xml"

    def shell(self, *args: str) -> str:
        return subprocess.run(  # noqa: S603 - User selects adb. Remote arguments are quoted.
            [*self.adb, "shell", shlex.join(args)],
            capture_output=True,
            check=True,
            text=True,
            timeout=30,
        ).stdout.strip()

    def timeline(self, layer: str) -> FrameHistory:
        return frame_history(self.shell("dumpsys", "SurfaceFlinger", "--latency", layer))

    def settled_timeline(self, layer: str) -> FrameHistory:
        previous = self.timeline(layer)
        for _ in range(10):
            time.sleep(SETTLE_SECONDS)
            current = self.timeline(layer)
            if current == previous:
                return current
            previous = current
        msg = "Chart frames did not settle between interactions"
        raise ValueError(msg)

    def find_layer(self) -> str:
        candidates = candidate_layers(
            self.shell("dumpsys", "SurfaceFlinger", "--list"), self.package
        )
        ready = [layer for layer in candidates if self.timeline(layer).presented_ns]
        if len(ready) != 1:
            msg = f"Expected one native chart layer with frames, found {ready}. Use --layer"
            raise ValueError(msg)
        return ready[0]

    def plot(self) -> tuple[tuple[int, int, int, int], float | None]:
        self.shell("rm", "-f", self.xml_path)
        self.shell("uiautomator", "dump", self.xml_path)
        tree = ET.fromstring(self.shell("cat", self.xml_path))  # noqa: S314 - Local emulator/device XML.
        labels = {
            node.get("content-desc", ""): node
            for node in tree.iter("node")
            if node.get("package") == self.package
        }
        chart = next(
            (node for label, node in labels.items() if label.startswith("Frequency plot.")), None
        )
        bounds = None if chart is None else BOUNDS.fullmatch(chart.get("bounds", ""))
        if bounds is None:
            msg = "Open a full-screen native speaker frequency plot before measuring"
            raise ValueError(msg)
        left, top, right, bottom = (int(coordinate) for coordinate in bounds.groups())
        if right <= left or bottom <= top:
            msg = "The frequency plot is outside the visible viewport"
            raise ValueError(msg)
        label = next((match for label in labels if (match := CURSOR.fullmatch(label))), None)
        return (left, top, right, bottom), None if label is None else float(label[1])


def trial(device: Android, layer: str, drag_ms: int, budget_ms: float, forward: bool) -> dict:
    bounds, _ = device.plot()
    left, top, right, bottom = bounds
    start, finish = left + (right - left) * 3 // 10, left + (right - left) * 7 // 10
    if not forward:
        start, finish = finish, start
    y = (top + bottom) // 2

    device.shell("input", "tap", str(start), str(y))
    seeded, initial = device.plot()
    if initial is None or seeded != bounds:
        msg = "Settling the cursor did not leave the same frequency plot visible"
        raise ValueError(msg)
    before = device.settled_timeline(layer)
    device.shell("input", "swipe", str(start), str(y), str(finish), str(y), str(drag_ms))
    after = device.settled_timeline(layer)
    final_bounds, final = device.plot()
    if final is None or final_bounds != bounds or (final - initial) * (finish - start) <= 0:
        msg = "The drag did not move the cursor in the expected direction"
        raise ValueError(msg)

    presented, intervals = fresh_intervals(before, after)
    ordered = sorted(intervals)
    return {
        "drag": [start, y, finish, y],
        "start_frequency_hz": initial,
        "end_frequency_hz": final,
        "refresh_period_ms": before.refresh_ns / NANOSECONDS_PER_MILLISECOND,
        "present_timestamps_ns": after.presented_ns[-presented:],
        "presented_frames": presented,
        "intervals_ms": intervals,
        "median_interval_ms": statistics.median(intervals),
        "p95_interval_ms": ordered[math.ceil(0.95 * len(ordered)) - 1],
        "intervals_within_budget": sum(interval <= budget_ms for interval in intervals),
    }


def run(device: Android, args: argparse.Namespace) -> dict:
    # Affirm the correct screen before choosing a layer or taking over the cursor.
    device.plot()
    layer = args.layer or device.find_layer()
    if args.layer and (f"{args.package}/" not in layer or not device.timeline(layer).presented_ns):
        msg = f"The requested layer is not a presenting surface for {args.package}: {layer}"
        raise ValueError(msg)
    results = []
    for index in range(args.runs):
        try:
            results.append(trial(device, layer, args.drag_ms, args.budget_ms, index % 2 == 0))
        except (ET.ParseError, ValueError, subprocess.SubprocessError) as error:
            results.append({"error": str(error)})
    failed = sum("error" in result for result in results)
    return {
        "device": device.shell("getprop", "ro.product.model"),
        "android_release": device.shell("getprop", "ro.build.version.release"),
        "emulator": device.shell("getprop", "ro.kernel.qemu") == "1",
        "package": args.package,
        "layer": layer,
        "drag_ms": args.drag_ms,
        "budget_ms": args.budget_ms,
        "failed_trials": failed,
        "trials": results,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True, help="ADB device serial")
    parser.add_argument("--adb", default="adb", help="Path to adb")
    parser.add_argument("--package", default="org.spinorama.app")
    parser.add_argument("--layer", help="Exact SurfaceFlinger layer name to override discovery")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--drag-ms", type=int, default=1000)
    parser.add_argument("--budget-ms", type=float, default=16.7)
    args = parser.parse_args()
    if (
        args.runs < 1
        or args.drag_ms < 1
        or not math.isfinite(args.budget_ms)
        or args.budget_ms <= 0
    ):
        parser.error("--runs, --drag-ms and --budget-ms must be positive")
    device = Android(args.adb, args.serial, args.package)
    try:
        report = run(device, args)
    except (ET.ParseError, ValueError, OSError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Android frame timing failed: {error}\n")
    finally:
        with contextlib.suppress(OSError, subprocess.SubprocessError):
            device.shell("rm", "-f", device.xml_path)
    print(json.dumps(report, indent=2))
    if report["failed_trials"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
