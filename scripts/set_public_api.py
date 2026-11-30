#!/usr/bin/env python3
"""Set `public_api` on measurements in `datas/measurements/*/meta.toml`.

`public_api = false` marks a measurement as licence-restricted: the
public API withholds its traces, web pictures render black-and-white,
and only the authenticated native-app API serves it in colour. The
flag defaults to `true` when absent.

By default this migrates the historical hard-coded rule (origin
`ErinsAudioCorner` was blocked by the API) into explicit flags:

    python scripts/set_public_api.py [--dry-run]
    python scripts/set_public_api.py --origin SomeOrigin --value false

Edits are made with tomlkit so formatting and comments survive.
The script is idempotent: measurements that already carry the target
value are left untouched.
"""

from __future__ import annotations

import argparse
import pathlib
import sys

import tomlkit

ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_DIR = ROOT / "datas" / "measurements"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--metadata-dir", type=pathlib.Path, default=DEFAULT_DIR)
    parser.add_argument("--origin", default="ErinsAudioCorner",
                        help="only touch measurements with this origin")
    parser.add_argument("--value", choices=("true", "false"), default="false")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    value = args.value == "true"

    changed_measurements = 0
    changed_files = 0
    examined = 0
    for path in sorted(args.metadata_dir.glob("*/meta.toml")):
        document = tomlkit.parse(path.read_text(encoding="utf-8"))
        measurements = document.get("measurements")
        if measurements is None:
            continue
        dirty = False
        for measurement in measurements.values():
            examined += 1
            if measurement.get("origin") != args.origin:
                continue
            if measurement.get("public_api") is value:
                continue
            measurement["public_api"] = value
            changed_measurements += 1
            dirty = True
        if dirty:
            changed_files += 1
            if not args.dry_run:
                path.write_text(tomlkit.dumps(document), encoding="utf-8")
    print(
        f"{examined} measurements examined, "
        f"{changed_measurements} set to public_api={args.value} "
        f"in {changed_files} files"
        + (" (dry run)" if args.dry_run else "")
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
