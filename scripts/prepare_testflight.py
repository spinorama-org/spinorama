"""Archive the iOS device app and optionally export a signed IPA for TestFlight."""

# ruff: noqa: S603, S607 - Invoke the selected Xcode toolchain with separate arguments.
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile
import uuid

from scripts.verify_ios_app_links import (
    IOS_BUNDLE_ID,
    profile_identifier,
    read_apple_plist,
    read_signed_app,
)

ROOT = Path(__file__).resolve().parents[1]
IOS = ROOT / "crates/spinorama-native-ui/ios"
OUTPUT = ROOT / "build/native/ios-store"


@dataclass(frozen=True)
class AppStoreProfile:
    uuid: str
    team: str
    identifier: str
    # SHA-1 fingerprint of the distribution certificate embedded in the
    # profile. Signing by name is ambiguous when the Keychain holds two
    # "Apple Distribution" identities for the same team.
    certificate: str


def distribution_profile(path: Path) -> AppStoreProfile:
    profile = read_apple_plist("/usr/bin/security", "cms", "-D", "-i", str(path))
    identifier = profile_identifier(profile)
    grants = profile["Entitlements"]
    if (
        "iOS" not in profile.get("Platform", [])
        or "ProvisionedDevices" in profile
        or profile.get("ProvisionsAllDevices")
        or grants.get("get-task-allow") is not False
        or not grants.get("beta-reports-active")
    ):
        msg = "TestFlight requires an iOS App Store Connect distribution profile."
        raise ValueError(msg)
    (team,) = profile["TeamIdentifier"]
    (certificate_bytes,) = profile["DeveloperCertificates"]
    certificate = hashlib.sha1(certificate_bytes).hexdigest().upper()  # noqa: S324 - Apple identity fingerprint, not a security hash.
    return AppStoreProfile(str(uuid.UUID(profile["UUID"])), team, identifier, certificate)


def install_profile(path: Path, profile_id: str) -> None:
    directory = Path.home() / "Library/Developer/Xcode/UserData/Provisioning Profiles"
    directory.mkdir(parents=True, exist_ok=True)
    destination = directory / f"{profile_id}.mobileprovision"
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


def check_app(app: Path, build: str) -> None:
    with (app / "Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    if (
        info["CFBundleIdentifier"],
        info["CFBundleVersion"],
        info["CFBundleSupportedPlatforms"],
        info.get("ITSAppUsesNonExemptEncryption"),
    ) != (IOS_BUNDLE_ID, build, ["iPhoneOS"], False):
        msg = f"Unexpected bundle ID, build number, device platform or encryption declaration in {app}"
        raise ValueError(msg)
    with (app / "PrivacyInfo.xcprivacy").open("rb") as stream:
        plistlib.load(stream)


def prepare(profile_path: Path | None, build: str) -> None:
    if not re.fullmatch(r"[1-9][0-9]{0,3}(?:\.[0-9]{1,2}){0,2}", build):
        msg = "Use an Apple build number such as 3 or 3.1.2."
        raise ValueError(msg)
    signing = ["CODE_SIGNING_ALLOWED=NO"]
    profile = distribution_profile(profile_path) if profile_path else None
    if profile and profile_path:
        install_profile(profile_path, profile.uuid)
        signing = [
            "CODE_SIGN_STYLE=Manual",
            f"DEVELOPMENT_TEAM={profile.team}",
            f"CODE_SIGN_IDENTITY={profile.certificate}",
            f"PROVISIONING_PROFILE_SPECIFIER={profile.uuid}",
        ]
    OUTPUT.mkdir(parents=True, exist_ok=True)
    # Isolate each run so a failed build cannot replace a verified archive.
    directory = Path(
        tempfile.mkdtemp(prefix=f"{'testflight' if profile else 'unsigned'}-{build}-", dir=OUTPUT)
    )
    archive = directory / "Spinorama.xcarchive"
    subprocess.run(["xcodegen", "generate", "--spec", IOS / "project.yml"], check=True)
    subprocess.run(
        [
            "xcodebuild",
            "-quiet",
            "-project",
            IOS / "Spinorama.xcodeproj",
            "-scheme",
            "Spinorama",
            "-configuration",
            "Release",
            "-destination",
            "generic/platform=iOS",
            "-derivedDataPath",
            ROOT / "build/native/ios/device",
            "-archivePath",
            archive,
            f"CURRENT_PROJECT_VERSION={build}",
            *signing,
            "archive",
        ],
        check=True,
    )
    app = archive / "Products/Applications/Spinorama.app"
    check_app(app, build)
    if not profile:
        print(f"Unsigned device archive: {archive}")
        return
    options = directory / "ExportOptions.plist"
    options.write_bytes(
        plistlib.dumps(
            {
                "method": "app-store-connect",
                "destination": "export",
                "signingStyle": "manual",
                "teamID": profile.team,
                "signingCertificate": profile.certificate,
                "provisioningProfiles": {IOS_BUNDLE_ID: profile.uuid},
                "manageAppVersionAndBuildNumber": False,
            }
        )
    )
    export = directory / "export"
    # Xcode's exportArchive invokes /usr/bin/rsync -E, which spawns `rsync` from PATH.
    # Put /usr/bin first so Homebrew's rsync (which rejects --extended-attributes) is not picked up.
    export_env = {**os.environ, "PATH": f"/usr/bin:{os.environ.get('PATH', '')}"}
    subprocess.run(
        [
            "xcodebuild",
            "-exportArchive",
            "-archivePath",
            archive,
            "-exportOptionsPlist",
            options,
            "-exportPath",
            export,
        ],
        env=export_env,
        check=True,
    )
    (ipa,) = export.glob("*.ipa")
    with tempfile.TemporaryDirectory(dir=directory) as unpacked:
        subprocess.run(["ditto", "-x", "-k", ipa, unpacked], check=True)
        (exported,) = (Path(unpacked) / "Payload").glob("*.app")
        check_app(exported, build)
        if read_signed_app(exported) != profile.identifier:
            msg = "The exported app does not match the supplied provisioning profile."
            raise ValueError(msg)
        if distribution_profile(exported / "embedded.mobileprovision") != profile:
            msg = "Xcode exported the app with a different distribution profile."
            raise ValueError(msg)
    print(f"Verified TestFlight IPA for {profile.identifier}, build {build}: {ipa}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--profile", type=Path, help="App Store Connect .mobileprovision file")
    mode.add_argument("--unsigned", action="store_true", help="Build an unsigned device archive")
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
