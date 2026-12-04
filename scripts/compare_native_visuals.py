"""Compare the rendered native journeys at logical-pixel resolution."""

import argparse
import json
from pathlib import Path

from PIL import Image, ImageChops, ImageOps

GOLDENS = Path(__file__).resolve().parents[1] / "crates/spinorama-native-ui/tests/visuals"
SCREENS = ("ranking", "gallery", "full", "paired")
VIEWPORTS = {"phone": (390, 844), "desktop": (1440, 720)}


def compare(directory, *, matrix=False, approve=False):
    failures = []
    results = {}
    for style in (["public", "dark-large"] if matrix else ["public"]):
        for viewport, size in VIEWPORTS.items():
            for screen in SCREENS:
                key = Path(style, viewport, f"{screen}.png")
                with Image.open(directory / key) as actual:
                    if actual.size != (size[0] * 2, size[1] * 2):
                        raise ValueError(f"{key}: unexpected capture size {actual.size}")
                    actual = actual.convert("RGB").resize(size, Image.Resampling.LANCZOS)
                baseline = GOLDENS / key
                if approve:
                    baseline.parent.mkdir(parents=True, exist_ok=True)
                    actual.save(baseline, optimize=True)
                    continue
                with Image.open(baseline) as expected:
                    if expected.size != size:
                        raise ValueError(f"{key}: baseline size {expected.size}, expected {size}")
                    expected = expected.convert("RGB")
                channels = ImageChops.difference(expected, actual).split()
                delta = ImageChops.lighter(ImageChops.lighter(*channels[:2]), channels[2])
                # Allow minor antialiasing. Large spatial changes such as a clipped legend fail.
                changed = delta.point(lambda value: 255 if value > 24 else 0)
                fraction = changed.histogram()[255] / (size[0] * size[1])
                results[str(key)] = fraction
                if fraction > 0.003:
                    failures.append(f"{key} ({fraction:.2%} of pixels)")
                    evidence = directory / "differences" / key.with_suffix("")
                    evidence.mkdir(parents=True, exist_ok=True)
                    expected.save(evidence / "baseline.png")
                    actual.save(evidence / "actual.png")
                    marked = ImageOps.grayscale(actual).convert("RGB")
                    marked.paste((245, 30, 100), mask=changed)
                    marked.save(evidence / "difference.png")
    if not approve:
        (directory / "visual-results.json").write_text(json.dumps(results, indent=2) + "\n")
    if failures:
        raise SystemExit("Native visual differences: " + ", ".join(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--matrix", action="store_true")
    parser.add_argument("--approve", action="store_true", help="Replace the reviewed baselines")
    options = parser.parse_args()
    compare(options.directory, matrix=options.matrix, approve=options.approve)
