"""Check Spinorama's signed Android APK and generated website association."""

# ruff: noqa: S603

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
from xml.etree.ElementTree import Element, SubElement  # noqa: S405 - Builds elements from aapt2.

# Keep the documented file invocation independent of the working directory.
if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parents[3]))

from scripts.check_public_dist import ANDROID_PACKAGE, APP_LINK_PATHS, android_app_link_components  # noqa: E402

HANDLE_URLS = "delegate_permission/common.handle_all_urls"
FINGERPRINT = re.compile(r"(?:[0-9A-Fa-f]{2}:){31}[0-9A-Fa-f]{2}")
APK_DIGEST = re.compile(r"^Signer #\d+ certificate SHA-256 digest: ([0-9A-Fa-f]{64})$", re.M)
APK_PACKAGE = re.compile(r"^package: name='([^']+)'", re.M)
ANDROID_NAMESPACE = "http://schemas.android.com/apk/res/android"
ANDROID = f"{{{ANDROID_NAMESPACE}}}"
AAPT_ELEMENT = re.compile(r"^( *)E: (\S+)")
AAPT_ATTRIBUTE = re.compile(rf"^ +A: {re.escape(ANDROID_NAMESPACE)}:(\w+)\(0x[\da-fA-F]+\)=(.+)")
HOST = "www.spinorama.org"
ACTIVITY = "dev.gpui.mobile.GpuiActivity"
WEB_SCHEMES = {"http", "https"}
VIEW = "android.intent.action.VIEW"
LINK_CATEGORIES = {"android.intent.category.BROWSABLE", "android.intent.category.DEFAULT"}
PATH_ATTRIBUTES = {ANDROID + "path", ANDROID + "pathPrefix"}
DATA_ATTRIBUTES = {*PATH_ATTRIBUTES, ANDROID + "scheme", ANDROID + "host"}


def installed_signers(apk: Path, build_tools: Path) -> tuple[str, set[str]]:
    badging = subprocess.run(
        [build_tools / "aapt2", "dump", "badging", apk],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    package = APK_PACKAGE.search(badging)
    if package is None or re.search(r"^application-debuggable\b", badging, re.M):
        message = "Use a release APK with a readable, non-debuggable manifest."
        raise ValueError(message)
    signature = subprocess.run(
        [build_tools / "apksigner", "verify", "--print-certs", apk],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    signers = {digest.upper() for digest in APK_DIGEST.findall(signature)}
    if not signers:
        message = "apksigner returned no SHA-256 certificate fingerprints."
        raise ValueError(message)
    return package[1], signers


def decode_manifest(tree: str) -> Element:
    document = Element("dump")
    parents = [(-1, document)]
    for line in tree.splitlines():
        if element := AAPT_ELEMENT.match(line):
            indent = len(element[1])
            while parents[-1][0] >= indent:
                parents.pop()
            parents.append((indent, SubElement(parents[-1][1], element[2])))
        elif attribute := AAPT_ATTRIBUTE.match(line):
            value = attribute[2].partition(" (Raw: ")[0].removeprefix('"').removesuffix('"')
            parents[-1][1].set(ANDROID + attribute[1], value)
    manifest = document.find("manifest")
    if manifest is None:
        message = "aapt2 returned no Android manifest."
        raise ValueError(message)
    return manifest


def verify_manifest(manifest: Element) -> None:
    app = manifest.find("application")
    if (
        app is None
        or app.get(ANDROID + "enabled", "true") != "true"
        or app.get(ANDROID + "permission")
    ):
        message = "The APK must expose an enabled application for browser links."
        raise ValueError(message)

    routes = {scheme: set() for scheme in WEB_SCHEMES}
    for activity in [*app.findall("activity"), *app.findall("activity-alias")]:
        for intent in activity.findall("intent-filter"):
            data = intent.findall("data")
            schemes = {scheme for entry in data if (scheme := entry.get(ANDROID + "scheme"))}
            if schemes.isdisjoint(WEB_SCHEMES):
                continue
            if (
                activity.get(ANDROID + "name") != ACTIVITY
                or activity.get(ANDROID + "exported") != "true"
                or activity.get(ANDROID + "enabled", "true") != "true"
                or activity.get(ANDROID + "permission")
            ):
                message = f"Web links must reach the exported, enabled {ACTIVITY}."
                raise ValueError(message)
            paths = verified_filter_paths(intent, schemes)
            for scheme in schemes:
                routes[scheme].update(paths)

    expected = {
        ("pathPrefix", path.removesuffix("*.html")) if path.endswith("*.html") else ("path", path)
        for path in APP_LINK_PATHS
    }
    for scheme, paths in sorted(routes.items()):
        missing = ", ".join(path for _, path in sorted(expected - paths))
        extra = ", ".join(path for _, path in sorted(paths - expected))
        if missing or extra:
            message = f"APK App Links routes for {scheme}://{HOST} differ."
            if missing:
                message += f" Missing {missing}."
            if extra:
                message += f" Unexpected {extra}."
            raise ValueError(message)


def verified_filter_paths(intent: Element, schemes: set[str]) -> set[tuple[str, str]]:
    data = intent.findall("data")
    hosts = {host for entry in data if (host := entry.get(ANDROID + "host"))}
    actions = {action.get(ANDROID + "name") for action in intent.findall("action")}
    categories = {category.get(ANDROID + "name") for category in intent.findall("category")}
    if (
        intent.get(ANDROID + "autoVerify") != "true"
        or not schemes <= WEB_SCHEMES
        or hosts != {HOST}
        or VIEW not in actions
        or not LINK_CATEGORIES <= categories
    ):
        message = f"APK web filters must auto-verify VIEW with DEFAULT and BROWSABLE for {HOST}."
        raise ValueError(message)
    # Android combines all data elements within one filter.
    paths = {
        (name.removeprefix(ANDROID), value)
        for entry in data
        for name, value in entry.attrib.items()
        if name in PATH_ATTRIBUTES
    }
    if (
        not paths
        or any(entry.attrib.keys() - DATA_ATTRIBUTES for entry in data)
        or intent.find("uri-relative-filter-group") is not None
    ):
        message = f"APK filters for {HOST} must use the supported paths and product prefixes."
        raise ValueError(message)
    return paths


def associated_signers(assetlinks: Path, package: str) -> set[str]:
    statements = json.loads(assetlinks.read_text(encoding="utf-8"))
    if not isinstance(statements, list):
        message = "Expected an assetlinks.json statement array."
        raise TypeError(message)
    signers = set()
    rule_sets = []
    for statement in statements:
        if not isinstance(statement, dict):
            continue
        relation = statement.get("relation")
        target = statement.get("target")
        if (
            not isinstance(relation, list)
            or HANDLE_URLS not in relation
            or not isinstance(target, dict)
            or target.get("namespace") != "android_app"
            or target.get("package_name") != package
        ):
            continue
        fingerprints = target.get("sha256_cert_fingerprints")
        if not isinstance(fingerprints, list) or any(
            not isinstance(value, str) or not FINGERPRINT.fullmatch(value) for value in fingerprints
        ):
            message = f"Invalid assetlinks.json certificate fingerprints for {package}."
            raise ValueError(message)
        signers.update(fingerprint.replace(":", "").upper() for fingerprint in fingerprints)
        extensions = statement.get("relation_extensions", {})
        rules = extensions.get(HANDLE_URLS, {}) if isinstance(extensions, dict) else None
        if not isinstance(rules, dict):
            message = f"Invalid App Links relation extensions for {package}."
            raise ValueError(message)
        if "dynamic_app_link_components" in rules:
            rule_sets.append(rules["dynamic_app_link_components"])
    expected_rules = android_app_link_components()
    if signers and (rule_sets != [expected_rules] or rule_sets[0][-1]["exclude"] is not True):
        message = (
            f"assetlinks.json must declare one set of Spinorama routes for {package}, "
            "followed by the catch-all exclusion. Rebuild the website association."
        )
        if len(rule_sets) == 1 and isinstance(rule_sets[0], list):
            missing = ", ".join(
                rule["/"] for rule in expected_rules[:-1] if rule not in rule_sets[0]
            )
            if missing:
                message += f" Missing {missing}."
        raise ValueError(message)
    return signers


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-tools", required=True, type=Path, help="SDK build-tools directory")
    parser.add_argument("apk", type=Path)
    parser.add_argument("assetlinks", type=Path)
    args = parser.parse_args()
    try:
        apk = args.apk.resolve()
        build_tools = args.build_tools.resolve()
        package, installed = installed_signers(apk, build_tools)
        if package != ANDROID_PACKAGE:
            message = f"Expected a signed {ANDROID_PACKAGE} release, got {package}."
            raise ValueError(message)
        manifest = subprocess.run(
            [build_tools / "aapt2", "dump", "xmltree", "--file", "AndroidManifest.xml", apk],
            check=True,
            capture_output=True,
            text=True,
        ).stdout
        verify_manifest(decode_manifest(manifest))
        associated = associated_signers(args.assetlinks, package)
    except subprocess.CalledProcessError as error:
        diagnostic = error.stderr.strip() or error.stdout.strip()
        tool = Path(error.cmd[0]).name
        parser.exit(1, f"{tool} failed to verify the APK.\n{diagnostic}\n")
    except (OSError, TypeError, ValueError) as error:
        parser.exit(1, f"{error}\n")
    if missing := installed - associated:
        fingerprints = ", ".join(
            bytes.fromhex(digest).hex(":").upper() for digest in sorted(missing)
        )
        parser.exit(
            1, f"assetlinks.json is missing {package} signer fingerprints {fingerprints}.\n"
        )
    print(f"The APK and assetlinks.json match the Spinorama routes and signer for {package}.")


if __name__ == "__main__":
    main()
