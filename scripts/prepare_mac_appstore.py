"""Build a signed Mac App Store package for Spinorama.

Builds the desktop binary with the app-store distribution channel,
assembles a sandboxed app bundle signed with the certificate from a
Mac App Store Connect provisioning profile, and wraps it in an
installer package signed for upload with Transporter.
"""

# ruff: noqa: S603, S607 - Invoke the selected toolchain with separate arguments.
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile
import uuid

from scripts.verify_ios_app_links import read_apple_plist

ROOT = Path(__file__).resolve().parents[1]
MACOS = ROOT / "crates/spinorama-native-ui/macos"
IOS_APP = ROOT / "crates/spinorama-native-ui/ios/SpinoramaApp"
OUTPUT = ROOT / "build/native/macos-store"
BUNDLE_ID = "org.spinorama.apps"
EXECUTABLE = "spinorama"


@dataclass(frozen=True)
class MacStoreProfile:
    uuid: str
    team: str
    identifier: str
    certificate: str
    entitlements: dict


def store_profile(path: Path) -> MacStoreProfile:
    profile = read_apple_plist("/usr/bin/security", "cms", "-D", "-i", str(path))
    grants = profile["Entitlements"]
    (team,) = profile["TeamIdentifier"]
    identifier = f"{team}.{BUNDLE_ID}"
    if (
        "OSX" not in profile.get("Platform", [])
        or "ProvisionedDevices" in profile
        or profile.get("ProvisionsAllDevices")
        or grants.get("get-task-allow") is not False
        or grants.get("com.apple.application-identifier") != identifier
    ):
        msg = f"Mac App Store upload requires a Mac App Store Connect profile for {BUNDLE_ID}."
        raise ValueError(msg)
    (certificate_bytes,) = profile["DeveloperCertificates"]
    certificate = hashlib.sha1(certificate_bytes).hexdigest().upper()  # noqa: S324 - Apple identity fingerprint, not a security hash.
    return MacStoreProfile(str(uuid.UUID(profile["UUID"])), team, identifier, certificate, grants)


def install_profile(path: Path, profile_id: str) -> None:
    directory = Path.home() / "Library/Developer/Xcode/UserData/Provisioning Profiles"
    directory.mkdir(parents=True, exist_ok=True)
    destination = directory / f"{profile_id}.provisionprofile"
    # Publish only complete profiles, including when two builds start together.
    with tempfile.NamedTemporaryFile(dir=directory) as temporary:
        with path.open("rb") as source:
            shutil.copyfileobj(source, temporary)
        temporary.flush()
        try:
            os.link(temporary.name, destination)
        except FileExistsError:
            if destination.read_bytes() != path.read_bytes():
                msg = f"A different provisioning profile already uses {destination}"
                raise ValueError(msg) from None


def app_entitlements(profile: MacStoreProfile) -> dict:
    entitlements: dict = {
        "com.apple.application-identifier": profile.identifier,
        "com.apple.developer.team-identifier": profile.team,
        "com.apple.security.app-sandbox": True,
        "com.apple.security.network.client": True,
        "com.apple.security.files.user-selected.read-write": True,
    }
    # Optional capabilities are claimable only when the profile grants them.
    for key in ("com.apple.developer.associated-domains", "keychain-access-groups"):
        if key in profile.entitlements:
            entitlements[key] = profile.entitlements[key]
    return entitlements


def bundle_info(version: str, build: str) -> dict:
    return {
        "CFBundleDisplayName": "Spinorama",
        "CFBundleExecutable": EXECUTABLE,
        "CFBundleIconFile": "Spinorama.icns",
        "CFBundleIdentifier": BUNDLE_ID,
        "CFBundleName": "Spinorama",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": build,
        "CFBundleURLTypes": [
            {
                "CFBundleTypeRole": "Viewer",
                "CFBundleURLName": BUNDLE_ID,
                "CFBundleURLSchemes": ["spinorama"],
            }
        ],
        "ITSAppUsesNonExemptEncryption": False,
        "LSApplicationCategoryType": "public.app-category.utilities",
        "LSMinimumSystemVersion": "11.0",
        "NSHighResolutionCapable": True,
    }


def installer_identity() -> str:
    result = subprocess.run(
        ["/usr/bin/security", "find-identity", "-v"],
        check=True,
        capture_output=True,
        text=True,
    )
    matches = [
        match.group(1)
        for match in re.finditer(
            r'"(3rd Party Mac Developer Installer: [^"]+)"', result.stdout
        )
    ]
    (identity,) = matches
    return identity


def cargo_release() -> tuple[Path, str]:
    target_dir = OUTPUT / "target"
    env = {**os.environ, "SPINORAMA_DIST_CHANNEL": "appstore"}
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--format-version=1"], cwd=ROOT, env=env
        )
    )
    package = next(p for p in metadata["packages"] if p["name"] == "spinorama-native-ui")
    subprocess.run(
        [
            "cargo",
            "build",
            "--locked",
            "--release",
            "-p",
            "spinorama-native-ui",
            "--bin",
            EXECUTABLE,
            "--target-dir",
            target_dir,
        ],
        cwd=ROOT,
        env=env,
        check=True,
    )
    return target_dir / "release" / EXECUTABLE, package["version"]


def prepare_icon(staging: Path, resources: Path) -> None:
    spec = importlib.util.spec_from_file_location("macos_package", MACOS / "package.py")
    if spec is None or spec.loader is None:
        msg = "Could not load the macOS disk image packager for its icon builder."
        raise ValueError(msg)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.prepare_icon(staging, resources)


def check_app(app: Path, profile: MacStoreProfile, version: str, build: str) -> None:
    with (app / "Contents/Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    if (
        info["CFBundleIdentifier"],
        info["CFBundleShortVersionString"],
        info["CFBundleVersion"],
        info.get("ITSAppUsesNonExemptEncryption"),
    ) != (BUNDLE_ID, version, build, False):
        msg = f"Unexpected bundle ID, version or encryption declaration in {app}"
        raise ValueError(msg)
    embedded = read_apple_plist(
        "/usr/bin/security", "cms", "-D", "-i", str(app / "Contents/embedded.provisionprofile")
    )
    if str(uuid.UUID(embedded["UUID"])) != profile.uuid:
        msg = "The app embeds a different provisioning profile than the one supplied."
        raise ValueError(msg)
    result = subprocess.run(
        ["/usr/bin/codesign", "-d", "--entitlements", "-", "--xml", str(app)],
        check=True,
        capture_output=True,
    )
    signed = plistlib.loads(result.stdout)
    if signed.get("com.apple.security.app-sandbox") is not True:
        msg = "The signed app is missing the App Sandbox entitlement."
        raise ValueError(msg)


def prepare(profile_path: Path, build: str) -> None:
    if not re.fullmatch(r"[1-9][0-9]{0,3}(?:\.[0-9]{1,2}){0,2}", build):
        msg = "Use an Apple build number such as 5 or 5.1.2."
        raise ValueError(msg)
    profile = store_profile(profile_path)
    install_profile(profile_path, profile.uuid)
    signer = installer_identity()
    executable, version = cargo_release()

    OUTPUT.mkdir(parents=True, exist_ok=True)
    # Isolate each run so a failed build cannot replace a verified package.
    directory = Path(tempfile.mkdtemp(prefix=f"appstore-{build}-", dir=OUTPUT))
    app = directory / "Spinorama.app"
    contents = app / "Contents"
    macos = contents / "MacOS"
    resources = contents / "Resources"
    macos.mkdir(parents=True)
    resources.mkdir()
    shutil.copy2(executable, macos / EXECUTABLE)
    prepare_icon(directory, resources)
    shutil.copy2(IOS_APP / "PrivacyInfo.xcprivacy", resources / "PrivacyInfo.xcprivacy")
    shutil.copy2(profile_path, contents / "embedded.provisionprofile")
    with (contents / "Info.plist").open("wb") as plist:
        plistlib.dump(bundle_info(version, build), plist)
    entitlements_path = directory / "Spinorama.entitlements"
    with entitlements_path.open("wb") as plist:
        plistlib.dump(app_entitlements(profile), plist)
    subprocess.run(
        [
            "/usr/bin/codesign",
            "--force",
            "--options",
            "runtime",
            "--entitlements",
            entitlements_path,
            "--sign",
            profile.certificate,
            app,
        ],
        check=True,
    )
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app], check=True)
    check_app(app, profile, version, build)

    package = directory / f"Spinorama-{version}-{build}.pkg"
    subprocess.run(
        [
            "/usr/bin/productbuild",
            "--component",
            app,
            "/Applications",
            "--sign",
            signer,
            package,
        ],
        check=True,
    )
    subprocess.run(["/usr/sbin/pkgutil", "--check-signature", package], check=True)
    print(f"Verified Mac App Store package for {profile.identifier}, build {build}: {package}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", type=Path, required=True, help="Mac App Store Connect .provisionprofile file")
    parser.add_argument("build", help="CFBundleVersion for this release")
    args = parser.parse_args()
    try:
        prepare(args.profile, args.build)
    except subprocess.CalledProcessError as error:
        detail = (error.stderr or b"").decode(errors="replace").strip()
        parser.exit(1, f"{error.cmd[0]} failed ({error.returncode}). {detail}\n")
    except (KeyError, OSError, TypeError, ValueError, plistlib.InvalidFileException) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
