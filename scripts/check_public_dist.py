#!/usr/bin/env python3
"""Reject private measurement data in a public website build.

Nginx serves ``dist/`` as a static tree. Numeric speaker/headphone
data (graph JSON, trace bundles, frequency-response CSVs and their
compressed forms) belongs in ``dist-private/`` and, once deployed,
outside every nginx root. Catalogue/manifest JSON used by the
browser itself and owner-approved examples are explicitly allowed.
"""

from __future__ import annotations

import argparse
import hashlib
import pathlib
import sys

# Only named catalogue formats may contain numeric JSON. Compressed variants
# are decoded and checked using the same schema, never trusted by directory.
import bz2
import gzip
import json
import re
import zipfile
import zlib

POLICY = json.loads(
    (pathlib.Path(__file__).resolve().parents[1] / "conf/public-data-policy.json").read_text()
)
APPROVED_EXAMPLES = {
    destination: POLICY["approved_source_blobs"][source]
    for destination, source in POLICY["approved_website_examples"].items()
}

MAX_JSON_BYTES = 32 * 1024 * 1024
CATALOGUE_MANIFEST = "native-catalog-v1.json"
NATIVE_CATALOGUE_FILES = (
    "metadata.json",
    "headphone_metadata.json",
    "eqdata.json",
    "headphone_eqdata.json",
)
APP_SIGNING = pathlib.Path(__file__).resolve().parents[1] / "conf/mobile-app-signing.json"
UPDATES_MANIFEST = pathlib.Path(__file__).resolve().parents[1] / "conf/updates.json"
UPDATES_MANIFEST_NAME = "updates.json"
MAX_UPDATES_MANIFEST_BYTES = 256 * 1024
HEX_SHA256 = re.compile(r"^[0-9a-fA-F]{64}$")
ANDROID_PACKAGE = "org.spinorama.app"
IOS_BUNDLE_ID = "org.spinorama.apps"
APPLE_ASSOCIATION = ".well-known/apple-app-site-association"
ANDROID_ASSOCIATION = ".well-known/assetlinks.json"
APP_ASSOCIATIONS = (APPLE_ASSOCIATION, ANDROID_ASSOCIATION)
APP_LINK_PATHS = (
    "/",
    "/index.html",
    "/compare.html",
    "/similar.html",
    "/scores.html",
    "/statistics.html",
    "/eqs.html",
    "/headphones.html",
    "/headphone_scores.html",
    "/headphone_eqs.html",
    "/customization.html",
    "/docs",
    "/docs/",
    "/docs/index.html",
    "/speakers/*.html",
    "/headphones/*.html",
)
CATALOGUE = re.compile(
    r"json/(?:metadata(?:-head|-20[0-9]{2})?|headphone_metadata|eqdata|headphone_eqdata)\.json$"
)
RECORD_FIELDS = set(
    [
        "amount",
        "brand",
        "connectivity_source",
        "default_eq",
        "default_measurement",
        "measurements",
        "model",
        "nearest",
        "price",
        "shape",
        "type",
        "kind",
        "score",
        "score_eq",
        "eqs",
    ]
)
MEASUREMENT_FIELDS = set(
    [
        "computed_sensitivity",
        "data_acquisition",
        "estimates",
        "estimates_eq",
        "extras",
        "format",
        "license",
        "notes",
        "origin",
        "parameters",
        "plot_images",
        "pref_rating",
        "pref_rating_eq",
        "public_api",
        "public_graphs",
        "quality",
        "review",
        "review_published",
        "reviews",
        "scaled_pref_rating",
        "scaled_pref_rating_eq",
        "specifications",
        "symmetry",
        "recommendation",
        "sensitivity_mV_94dB",
    ]
)
HEADPHONE_GRAPH_NAMES = {
    "reference": ("Frequency Response Compensated", "Target Deviation"),
    "autoeq_flat": ("Frequency Response", "Target Deviation"),
    "autoeq_score": ("Frequency Response", "Target Deviation"),
}
PUBLIC_SUFFIXES = {
    ".html",
    ".css",
    ".js",
    ".mjs",
    ".webp",
    ".png",
    ".jpg",
    ".jpeg",
    ".svg",
    ".ico",
    ".woff",
    ".woff2",
    ".xml",
    ".version",
}


def scalar_tree(value):
    """Metadata contains scalar properties, never sampled numeric arrays."""
    if isinstance(value, dict):
        return all(
            k not in {"x", "y", "z", "bdata", "dtype", "traces", "data"} and scalar_tree(v)
            for k, v in value.items()
        )
    if isinstance(value, list):
        return all(isinstance(v, str) for v in value)
    return value is None or isinstance(value, (str, int, float, bool))


def valid_measurement(measurement):
    if not isinstance(measurement, dict) or not set(measurement) <= MEASUREMENT_FIELDS:
        return False
    if "license" in measurement and not isinstance(measurement["license"], str):
        return False
    if "public_api" in measurement and not isinstance(measurement["public_api"], bool):
        return False
    # Licence-restricted measurements are invisible without a token:
    # they must not be named in a public catalogue at all.
    if measurement.get("public_api") is False:
        return False
    if not scalar_tree(measurement):
        return False
    if "plot_images" in measurement:
        images = measurement["plot_images"]
        if (
            not isinstance(images, dict)
            or set(images) != {"reference", "eq"}
            or not all(
                isinstance(names, list)
                and all(path_component(name) for name in names)
                and len(names) == len(set(names))
                for names in images.values()
            )
        ):
            return False
    if "public_graphs" not in measurement:
        return True
    graphs = measurement["public_graphs"]
    return isinstance(graphs, dict) and all(
        view in HEADPHONE_GRAPH_NAMES
        and isinstance(names, list)
        and names
        and all(name in HEADPHONE_GRAPH_NAMES[view] for name in names)
        for view, names in graphs.items()
    )


def valid_catalogue(value, eq):
    if not isinstance(value, dict):
        return False
    for record in value.values():
        if not isinstance(record, dict) or not set(record) <= RECORD_FIELDS:
            return False
        if not isinstance(record.get("brand"), str) or not isinstance(record.get("model"), str):
            return False
        for key, data in record.items():
            if key == "nearest":
                if not isinstance(data, list) or not all(
                    isinstance(pair, list)
                    and len(pair) == 2
                    and isinstance(pair[0], (int, float))
                    and isinstance(pair[1], str)
                    for pair in data
                ):
                    return False
            elif key == "measurements":
                if not isinstance(data, dict) or not all(
                    valid_measurement(m) for m in data.values()
                ):
                    return False
            elif key == "connectivity_source":
                if not isinstance(data, str) or not data.startswith(("https://", "http://")):
                    return False
            elif key == "eqs":
                if not eq or not isinstance(data, dict):
                    return False
                for settings in data.values():
                    if not isinstance(settings, dict) or not set(settings) <= {
                        "display_name",
                        "filename",
                        "peq",
                        "preamp_gain",
                        "type",
                    }:
                        return False
                    for field, item in settings.items():
                        if field == "peq":
                            if not isinstance(item, list) or not all(
                                isinstance(f, dict)
                                and set(f) <= {"Q", "dbGain", "freq", "srate", "type"}
                                and all(isinstance(v, (int, float)) for v in f.values())
                                for f in item
                            ):
                                return False
                        elif not scalar_tree(item):
                            return False
            elif not scalar_tree(data):
                return False
    return True


def native_catalogue_manifest(directory: pathlib.Path) -> dict | None:
    """Describe the exact public JSON files served by this website build."""
    files = {}
    for filename in NATIVE_CATALOGUE_FILES:
        path = directory / filename
        if path.is_symlink() or not path.is_file():
            return None
        with path.open("rb") as stream:
            data = stream.read(MAX_JSON_BYTES + 1)
        if not 0 < len(data) <= MAX_JSON_BYTES:
            return None
        files[filename] = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    return {"schema": 1, "files": files}


def headphone_graph_files_exist(catalogue, root):
    for name, record in catalogue.items():
        for version, measurement in record.get("measurements", {}).items():
            graphs = measurement.get("public_graphs", {})
            if not graphs:
                continue
            origin = measurement.get("origin")
            if any(
                not isinstance(part, str) or not part
                or pathlib.Path(part).is_absolute() or ".." in pathlib.Path(part).parts
                for part in (name, origin, version)
            ):
                return False
            directory = root / "headphones" / name / origin
            if not (directory / f"index_{version}.html").is_file():
                return False
            for view, names in graphs.items():
                variant = version if view == "reference" else f"{version}_eq_{view}"
                if not all(
                    (directory / variant / f"{label}.{extension}").is_file()
                    for label in names for extension in ("html", "webp")
                ):
                    return False
    return True


def path_component(value):
    return (
        isinstance(value, str)
        and value not in {"", ".", ".."}
        and not re.search(r'[|:<>"\\/?*\x00-\x1f]', value)
    )


def speaker_graph_files_exist(catalogue, root):
    for name, record in catalogue.items():
        slug = re.sub(r'[|:<>"\\/?*]', "_", name)
        for version, measurement in record.get("measurements", {}).items():
            images = measurement.get("plot_images")
            if not images or not any(images.values()):
                continue
            origin = measurement.get("origin")
            if isinstance(origin, str):
                origin = origin.removeprefix("Vendors-")
            if not all(path_component(part) for part in (slug, origin, version)):
                return False
            directory = root / "speakers" / slug / origin
            for variant, names in ((version, images["reference"]), (f"{version}_eq", images["eq"])):
                if names and not (directory / f"index_{variant}.html").is_file():
                    return False
                if not all(
                    (directory / variant / f"{graph}.{extension}").is_file()
                    for graph in names for extension in ("webp", "html")
                ):
                    return False
    return True


def valid_app_release_manifest(path):
    try:
        with path.open("rb") as stream:
            raw = stream.read(4097)
        if len(raw) > 4096:
            return False
        data = json.loads(raw)
        if not isinstance(data, dict) or data.get("schema") != 1:
            return False
        for key in ("latest_version", "min_supported_version", "release_notes_url"):
            if not isinstance(data.get(key), str) or not data[key]:
                return False
        if not data["release_notes_url"].startswith("https://"):
            return False
        downloads = data.get("downloads", {})
        if not isinstance(downloads, dict):
            return False
        return all(
            isinstance(k, str) and isinstance(v, str) and v.startswith("https://")
            for k, v in downloads.items()
        )
    except (OSError, ValueError, RecursionError):
        return False


def valid_updates_manifest(path):
    """Validate top-level `updates.json` (`simple-update` schema v1)."""
    try:
        with path.open("rb") as stream:
            raw = stream.read(MAX_UPDATES_MANIFEST_BYTES + 1)
        if len(raw) > MAX_UPDATES_MANIFEST_BYTES:
            return False
        data = json.loads(raw)
        if not isinstance(data, dict) or data.get("schema_version") != 1:
            return False
        if not set(data) <= {"schema_version", "generated_at", "default_source", "apps"}:
            return False
        if "default_source" in data and data["default_source"] not in {"manifest", "github"}:
            return False
        if "generated_at" in data and not isinstance(data["generated_at"], str):
            return False
        apps = data.get("apps")
        if not isinstance(apps, dict) or not apps:
            return False
        for app_id, entry in apps.items():
            if not isinstance(app_id, str) or not app_id or not isinstance(entry, dict):
                return False
            if not set(entry) <= {
                "latest_version",
                "channel",
                "github_repo",
                "release_notes_url",
                "notes",
                "min_supported_version",
                "platforms",
            }:
                return False
            if not isinstance(entry.get("latest_version"), str) or not entry["latest_version"]:
                return False
            if "channel" in entry and entry["channel"] not in {"stable", "beta", "alpha"}:
                return False
            for opt in ("github_repo", "notes", "min_supported_version"):
                if opt in entry and not isinstance(entry[opt], str):
                    return False
            if "release_notes_url" in entry and (
                not isinstance(entry["release_notes_url"], str)
                or not entry["release_notes_url"].startswith("https://")
            ):
                return False
            platforms = entry.get("platforms", {})
            if not isinstance(platforms, dict):
                return False
            for platform_key, pkg in platforms.items():
                if not isinstance(platform_key, str) or not isinstance(pkg, dict):
                    return False
                if not set(pkg) <= {"url", "sha256", "size_bytes", "sbom"}:
                    return False
                url = pkg.get("url")
                sha256 = pkg.get("sha256")
                if not isinstance(url, str) or not url.startswith("https://"):
                    return False
                if not isinstance(sha256, str) or not HEX_SHA256.fullmatch(sha256):
                    return False
                if "size_bytes" in pkg and (
                    isinstance(pkg["size_bytes"], bool)
                    or not isinstance(pkg["size_bytes"], int)
                    or pkg["size_bytes"] <= 0
                ):
                    return False
                sbom = pkg.get("sbom")
                if not isinstance(sbom, dict):
                    return False
                if not set(sbom) <= {
                    "format",
                    "url",
                    "inline",
                    "sha256",
                    "signature",
                    "public_key_id",
                }:
                    return False
                if sbom.get("format") not in {"cyclonedx-json", "spdx-json"}:
                    return False
                if not isinstance(sbom.get("sha256"), str) or not HEX_SHA256.fullmatch(
                    sbom["sha256"]
                ):
                    return False
                if not isinstance(sbom.get("signature"), str) or not sbom["signature"]:
                    return False
                if not isinstance(sbom.get("public_key_id"), str) or not sbom["public_key_id"]:
                    return False
                if "url" in sbom and (
                    not isinstance(sbom["url"], str) or not sbom["url"].startswith("https://")
                ):
                    return False
                if "inline" in sbom and (not isinstance(sbom["inline"], str) or not sbom["inline"]):
                    return False
                if "url" not in sbom and "inline" not in sbom:
                    return False
        return True
    except (OSError, ValueError, RecursionError):
        return False


def valid_json(path, relative):
    name = relative.as_posix()
    if name == UPDATES_MANIFEST_NAME:
        return valid_updates_manifest(path)
    if name == "json/native-app-v1.json":
        return valid_app_release_manifest(path)
    if name == f"json/{CATALOGUE_MANIFEST}":
        try:
            with path.open("rb") as stream:
                manifest = stream.read(4097)
            if len(manifest) > 4096:
                return False
            expected = native_catalogue_manifest(path.parent)
            value = json.loads(manifest)
            # JSON booleans and integral floats compare equal to integers in Python.
            return expected is not None and json.dumps(value, sort_keys=True) == json.dumps(
                expected, sort_keys=True
            )
        except (OSError, ValueError, RecursionError):
            return False
    base = re.sub(r"\.(bz2|gz|zip)$", "", name)
    if not (CATALOGUE.fullmatch(base) or base in {"manifest.json", "docs/search.json"}):
        return False
    try:
        if name.endswith(".zip") or (name.endswith(".bz2") and zipfile.is_zipfile(path)):
            with zipfile.ZipFile(path) as archive:
                entries = archive.infolist()
                if len(entries) != 1 or entries[0].filename not in {
                    pathlib.PurePosixPath(base).name,
                    base,
                    "dist/" + base,
                }:
                    return False
                with archive.open(entries[0]) as stream:
                    raw = stream.read(MAX_JSON_BYTES + 1)
        else:
            opener = (
                bz2.open if name.endswith(".bz2") else gzip.open if name.endswith(".gz") else open
            )
            with opener(path, "rb") as stream:
                raw = stream.read(MAX_JSON_BYTES + 1)
        if len(raw) > MAX_JSON_BYTES:
            return False
        value = json.loads(raw)
        if CATALOGUE.fullmatch(base):
            if not valid_catalogue(value, "eqdata" in base):
                return False
            if base == "json/headphone_metadata.json":
                return headphone_graph_files_exist(value, path.parent.parent)
            if base.startswith("json/metadata"):
                return speaker_graph_files_exist(value, path.parent.parent)
            return True
        if base == "docs/search.json":
            return isinstance(value, list) and all(
                isinstance(v, dict)
                and set(v) <= {"objectID", "href", "title", "section", "text", "crumbs"}
                and all(
                    isinstance(t, str)
                    if k != "crumbs"
                    else isinstance(t, list) and all(isinstance(c, str) for c in t)
                    for k, t in v.items()
                )
                for v in value
            )
        return (
            isinstance(value, dict)
            and set(value)
            <= {
                "manifest_version",
                "name",
                "short_name",
                "description",
                "version",
                "start_url",
                "display",
                "theme_color",
                "background_color",
                "icons",
                "scope",
                "orientation",
            }
            and all(scalar_tree(v) for k, v in value.items() if k != "icons")
            and all(
                isinstance(icon, dict)
                and set(icon) <= {"src", "sizes", "type", "purpose"}
                and all(isinstance(v, str) for v in icon.values())
                for icon in value.get("icons", [])
            )
        )
    except (
        OSError,
        ValueError,
        TypeError,
        RuntimeError,
        NotImplementedError,
        EOFError,
        zipfile.BadZipFile,
        zlib.error,
    ):
        return False


def matches_approved_blob(path, expected):
    # Git object IDs identify the exact public examples approved by the owner.
    digest = hashlib.sha1(usedforsecurity=False)
    digest.update(f"blob {path.stat().st_size}\0".encode())
    with path.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest() == expected


def apple_app_association(application_identifier: str) -> dict:
    return {
        "applinks": {
            "details": [
                {
                    "appIDs": [application_identifier],
                    "components": [{"/": path} for path in APP_LINK_PATHS],
                }
            ]
        }
    }


def android_app_link_components() -> list[dict]:
    """List the supported paths before the catch-all exclusion."""
    return [{"/": path} for path in APP_LINK_PATHS] + [{"/": "*", "exclude": True}]


def app_associations() -> dict[str, str]:
    """Build both associations from the public identifiers of the signed releases."""
    signing = json.loads(APP_SIGNING.read_text(encoding="utf-8"))
    if not isinstance(signing, dict) or signing.keys() != {
        "apple_app_id_prefix",
        "android_signing_sha256",
    }:
        message = (
            "Expected apple_app_id_prefix and android_signing_sha256 in mobile-app-signing.json"
        )
        raise ValueError(message)

    apple_prefix = signing["apple_app_id_prefix"]
    if apple_prefix is not None and (
        not isinstance(apple_prefix, str) or not re.fullmatch(r"[A-Z0-9]{10}", apple_prefix)
    ):
        message = "apple_app_id_prefix must be a 10-character Apple App ID prefix or null"
        raise ValueError(message)

    fingerprints = signing["android_signing_sha256"]
    sha256 = re.compile(r"[0-9A-Fa-f]{2}(?::[0-9A-Fa-f]{2}){31}")
    if not isinstance(fingerprints, list) or any(
        not isinstance(value, str) or not sha256.fullmatch(value) for value in fingerprints
    ):
        message = "android_signing_sha256 must list colon-separated SHA-256 fingerprints"
        raise ValueError(message)

    result = {}
    if apple_prefix is not None:
        result[APPLE_ASSOCIATION] = apple_app_association(f"{apple_prefix}.{IOS_BUNDLE_ID}")
    if fingerprints:
        relation = "delegate_permission/common.handle_all_urls"
        result[ANDROID_ASSOCIATION] = [
            {
                "relation": [relation],
                "target": {
                    "namespace": "android_app",
                    "package_name": ANDROID_PACKAGE,
                    "sha256_cert_fingerprints": sorted({value.upper() for value in fingerprints}),
                },
                "relation_extensions": {
                    relation: {
                        "dynamic_app_link_components": android_app_link_components()
                    }
                },
            }
        ]
    return {name: json.dumps(document, indent=2) + "\n" for name, document in result.items()}


def write_updates_manifest(root: pathlib.Path) -> None:
    """Copy the checked-in signed `conf/updates.json` into the public website root."""
    destination = root / UPDATES_MANIFEST_NAME
    if UPDATES_MANIFEST.is_file():
        if not valid_updates_manifest(UPDATES_MANIFEST):
            message = f"Invalid updates manifest at {UPDATES_MANIFEST}"
            raise ValueError(message)
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(UPDATES_MANIFEST.read_bytes())


def write_app_associations(root: pathlib.Path, *, production: bool) -> None:
    """Reconcile the two association files in a reused website build tree."""
    associations = app_associations() if production else {}
    for name in APP_ASSOCIATIONS:
        destination = root / name
        if name in associations:
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_text(associations[name], encoding="utf-8")
        else:
            destination.unlink(missing_ok=True)


def valid_app_association(path: pathlib.Path, name: str) -> bool:
    try:
        document = app_associations().get(name)
        if document is None:
            return False
        expected = document.encode("utf-8")
        with path.open("rb") as stream:
            return stream.read(len(expected) + 1) == expected
    except (OSError, ValueError, RecursionError):
        return False


def _is_private_data(relative, path):
    if expected := APPROVED_EXAMPLES.get(relative.as_posix()):
        return not matches_approved_blob(path, expected)
    if relative.as_posix() in APP_ASSOCIATIONS:
        return not valid_app_association(path, relative.as_posix())
    lower = pathlib.PurePosixPath(str(relative).lower())
    if "traces" in lower.parts:
        return True
    if ".json" in lower.name:
        return not valid_json(path, relative)
    if lower.name == "robots.txt" and str(lower) in {"robots.txt", "docs/robots.txt"}:
        return False
    if lower.name == "measurement-license.txt":
        # License text may be public; numeric response rows may not.
        return bool(
            re.search(r"(?m)^\s*[+-]?[0-9.]+[\s,;]+[+-]?[0-9.]+", path.read_text(errors="replace"))
        )
    return lower.suffix not in PUBLIC_SUFFIXES


def find_private_data(root: pathlib.Path) -> list[pathlib.Path]:
    """Return private measurement files found below a public root."""
    found: list[pathlib.Path] = []
    for path in root.rglob("*"):
        if path.is_symlink():
            found.append(path)
            continue
        if path.is_dir() and not path.is_symlink():
            continue
        relative = pathlib.PurePosixPath(path.relative_to(root).as_posix())
        if _is_private_data(relative, path):
            found.append(path)
    return sorted(found)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "root",
        nargs="?",
        type=pathlib.Path,
        default=pathlib.Path("dist"),
        help="public website tree to inspect (default: dist)",
    )
    args = parser.parse_args(argv)
    root = args.root
    if not root.is_dir():
        print(f"KO public dist check: {root} is not a directory", file=sys.stderr)
        return 2
    found = find_private_data(root)
    if not found:
        print(f"OK public dist check: no private measurement data under {root}")
        return 0
    print(
        f"KO public dist check: {len(found)} private measurement file(s) under {root}:",
        file=sys.stderr,
    )
    for path in found[:50]:
        print(f"  {path.relative_to(root)}", file=sys.stderr)
    if len(found) > 50:
        print(f"  ... and {len(found) - 50} more", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
