#!/usr/bin/env python3
"""Synchronize or verify native app versions from workspace Cargo.toml."""

import argparse
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CARGO_TOML = ROOT / "Cargo.toml"
IOS_PROJECT = ROOT / "crates/spinorama-native-ui/ios/project.yml"
ANDROID_GRADLE = ROOT / "crates/spinorama-native-ui/android/gradle/app/build.gradle.kts"
WINDOWS_NSI = ROOT / "crates/spinorama-native-ui/windows/installer.nsi"
APP_MANIFEST = ROOT / "conf/native-app-v1.json"


def read_workspace_version() -> str:
    text = CARGO_TOML.read_text(encoding="utf-8")
    section = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            section = stripped == "[workspace.package]"
            continue
        if section:
            match = re.match(r'^version\s*=\s*"([^"]+)"$', stripped)
            if match:
                return match.group(1)
    raise SystemExit("Could not find [workspace.package].version in Cargo.toml")


def sync_regex(path: pathlib.Path, pattern: str, replacement: str, check: bool) -> bool:
    original = path.read_text(encoding="utf-8")
    updated, count = re.subn(pattern, replacement, original, count=1, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"Expected 1 version match in {path}, found {count}")
    if updated == original:
        return True
    if check:
        print(f"Version drift in {path.relative_to(ROOT)}", file=sys.stderr)
        return False
    path.write_text(updated, encoding="utf-8")
    return True


def sync_manifest(version: str, check: bool) -> bool:
    data = json.loads(APP_MANIFEST.read_text(encoding="utf-8"))
    expected = {
        "schema": 1,
        "latest_version": version,
        "min_supported_version": data.get("min_supported_version", "0.2.0"),
        "release_notes_url": f"https://github.com/spinorama-org/spinorama/releases/tag/v{version}",
        "downloads": {
            "macos": f"https://github.com/spinorama-org/spinorama/releases/download/v{version}/Spinorama-{version}-arm64.dmg",
            "windows": f"https://github.com/spinorama-org/spinorama/releases/download/v{version}/Spinorama-Setup-{version}-x86_64.exe",
            "linux_deb": f"https://github.com/spinorama-org/spinorama/releases/download/v{version}/spinorama_{version}_amd64.deb",
            "android_apk": f"https://github.com/spinorama-org/spinorama/releases/download/v{version}/Spinorama-{version}-arm64-v8a.apk",
        },
    }
    if data == expected:
        return True
    if check:
        print(f"Version drift in {APP_MANIFEST.relative_to(ROOT)}", file=sys.stderr)
        return False
    APP_MANIFEST.write_text(json.dumps(expected, indent=2) + "\n", encoding="utf-8")
    return True


def parse_semver(version: str) -> tuple[int, ...]:
    cleaned = version.removeprefix("v").strip()
    if not re.fullmatch(r"\d+(?:\.\d+)*", cleaned):
        raise ValueError(f"Not a numeric semantic version: {version!r}")
    return tuple(int(part) for part in cleaned.split("."))


def read_android_version_code(gradle_text: str | None = None) -> int:
    text = ANDROID_GRADLE.read_text(encoding="utf-8") if gradle_text is None else gradle_text
    match = re.search(r"^\s*versionCode\s*=\s*(\d+)\s*$", text, flags=re.MULTILINE)
    if not match:
        raise SystemExit(f"Could not find numeric versionCode in {ANDROID_GRADLE}")
    return int(match.group(1))


def check_android_version_code_monotonic(
    version: str,
    version_code: int,
    *,
    root: pathlib.Path = ROOT,
    gradle_relpath: str = "crates/spinorama-native-ui/android/gradle/app/build.gradle.kts",
) -> tuple[bool, str | None]:
    """Ensure Android versionCode is positive and strictly exceeds older release tags."""
    if version_code < 1:
        return False, f"Android versionCode must be >= 1, got {version_code}"
    try:
        current_semver = parse_semver(version)
    except ValueError:
        return True, None
    tags_proc = subprocess.run(
        ["git", "-C", str(root), "tag", "-l", "v*"],
        capture_output=True,
        text=True,
        check=False,
    )
    if tags_proc.returncode != 0:
        return True, None
    older_tags: list[tuple[tuple[int, ...], str]] = []
    for tag in tags_proc.stdout.splitlines():
        tag = tag.strip()
        if not tag:
            continue
        try:
            tag_semver = parse_semver(tag)
        except ValueError:
            continue
        if tag_semver < current_semver:
            older_tags.append((tag_semver, tag))
    if not older_tags:
        return True, None
    older_tags.sort()
    _, prev_tag = older_tags[-1]
    show_proc = subprocess.run(
        ["git", "-C", str(root), "show", f"{prev_tag}:{gradle_relpath}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if show_proc.returncode != 0:
        return True, None
    prev_code = read_android_version_code(show_proc.stdout)
    if version_code <= prev_code:
        return (
            False,
            f"Android versionCode ({version_code}) in {gradle_relpath} must be strictly greater "
            f"than previous release {prev_tag} (versionCode = {prev_code}).",
        )
    return True, None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Fail if any target drifts from Cargo.toml")
    args = parser.parse_args()

    version = read_workspace_version()
    ok = True
    ok &= sync_regex(IOS_PROJECT, r'(MARKETING_VERSION:\s*)"[^"]+"', rf'\1"{version}"', args.check)
    ok &= sync_regex(ANDROID_GRADLE, r'(versionName\s*=\s*)"[^"]+"', rf'\1"{version}"', args.check)
    ok &= sync_regex(WINDOWS_NSI, r'(!define\s+VERSION\s+)"[^"]+"', rf'\1"{version}"', args.check)
    ok &= sync_manifest(version, args.check)

    version_code = read_android_version_code()
    code_ok, code_msg = check_android_version_code_monotonic(version, version_code)
    if not code_ok:
        print(code_msg, file=sys.stderr)
        ok = False

    if not ok:
        print(f"Run 'python3 scripts/sync_version.py' to align all targets to {version}.", file=sys.stderr)
        return 1
    print(f"All native targets match workspace version {version} (Android versionCode={version_code}).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
