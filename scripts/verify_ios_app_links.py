"""Check Spinorama's iOS signing entitlements and generated website association."""

from __future__ import annotations

import argparse
import datetime
import json
import pathlib
import plistlib
import re
import subprocess

from scripts.check_public_dist import IOS_BUNDLE_ID, apple_app_association

ASSOCIATED_DOMAINS = "com.apple.developer.associated-domains"
DOMAIN = "applinks:www.spinorama.org"
APPLICATION_IDENTIFIER = re.compile(rf"[A-Z0-9]{{10}}\.{re.escape(IOS_BUNDLE_ID)}")


def read_apple_plist(tool: str, *args: str) -> dict:
    result = subprocess.run(  # noqa: S603 - Uses macOS tools with resolved file paths.
        [tool, *args], capture_output=True, check=True
    )
    value = plistlib.loads(result.stdout)
    if not isinstance(value, dict):
        message = f"{pathlib.Path(tool).name} returned a plist without a dictionary"
        raise TypeError(message)
    return value


def application_identifier(entitlements: dict, source: str) -> str:
    identifier = entitlements.get("application-identifier")
    if not isinstance(identifier, str) or APPLICATION_IDENTIFIER.fullmatch(identifier) is None:
        message = f"{source} must have an explicit application-identifier for {IOS_BUNDLE_ID}"
        raise ValueError(message)
    return identifier


def profile_identifier(profile: dict) -> str:
    expiration = profile.get("ExpirationDate")
    if not isinstance(expiration, datetime.datetime):
        message = "Provisioning profile has no expiration date"
        raise TypeError(message)
    if expiration.replace(tzinfo=datetime.UTC) <= datetime.datetime.now(datetime.UTC):
        message = "Provisioning profile has expired"
        raise ValueError(message)
    entitlements = profile.get("Entitlements", {})
    identifier = application_identifier(entitlements, "Provisioning profile")
    domains = entitlements.get(ASSOCIATED_DOMAINS, [])
    if domains != "*" and not (isinstance(domains, list) and (DOMAIN in domains or "*" in domains)):
        message = f"Enable Associated Domains for {IOS_BUNDLE_ID} so the profile permits {DOMAIN}"
        raise ValueError(message)
    return identifier


def signed_app_identifier(entitlements: dict, provisioned_identifier: str) -> str:
    identifier = application_identifier(entitlements, "Signed app")
    if identifier != provisioned_identifier:
        message = "Signed app and embedded profile have different application identifiers"
        raise ValueError(message)
    domains = entitlements.get(ASSOCIATED_DOMAINS, [])
    if not isinstance(domains, list) or DOMAIN not in domains:
        message = f"Signed app must include the {DOMAIN} entitlement"
        raise ValueError(message)
    return identifier


def read_profile(path: pathlib.Path) -> str:
    return profile_identifier(read_apple_plist("/usr/bin/security", "cms", "-D", "-i", str(path)))


def read_signed_app(app: pathlib.Path) -> str:
    with (app / "Info.plist").open("rb") as file:
        info = plistlib.load(file)
    is_device_app = info.get("CFBundleSupportedPlatforms") == ["iPhoneOS"]
    if info.get("CFBundleIdentifier") != IOS_BUNDLE_ID or not is_device_app:
        message = f"Expected an {IOS_BUNDLE_ID} app built for iOS devices"
        raise ValueError(message)
    subprocess.run(  # noqa: S603 - Uses codesign with a resolved app path.
        ["/usr/bin/codesign", "--verify", "--strict", "-R=anchor apple generic", str(app)],
        capture_output=True,
        check=True,
    )
    entitlements = read_apple_plist(
        "/usr/bin/codesign", "--display", "--entitlements", "-", "--xml", str(app)
    )
    profile = read_profile(app / "embedded.mobileprovision")
    return signed_app_identifier(entitlements, profile)


def verify_association(document: dict, identifier: str) -> None:
    expected = apple_app_association(identifier)
    if document != expected:
        message = (
            f"Website association must use {identifier} and the supported Spinorama routes. "
            "Check apple_app_id_prefix in conf/mobile-app-signing.json and rebuild the website"
        )
        raise ValueError(message)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    profile = commands.add_parser("profile", help="Check a provisioning profile before archiving")
    profile.add_argument("path", type=pathlib.Path, metavar="PROFILE")
    profile.add_argument("association", type=pathlib.Path, nargs="?")
    app = commands.add_parser("app", help="Check the signed iOS device app and website association")
    app.add_argument("path", type=pathlib.Path, metavar="APP")
    app.add_argument("association", type=pathlib.Path)
    args = parser.parse_args()

    try:
        path = args.path.resolve()
        identifier = read_profile(path) if args.command == "profile" else read_signed_app(path)
        if args.association:
            document = json.loads(args.association.read_text(encoding="utf-8"))
            verify_association(document, identifier)
    except subprocess.CalledProcessError as error:
        diagnostic = error.stderr.decode(errors="replace").strip()
        parser.exit(1, f"{diagnostic or 'Apple signing tool failed to read or verify the file'}\n")
    except (OSError, TypeError, ValueError, plistlib.InvalidFileException) as error:
        parser.exit(1, f"{error}\n")
    prefix = identifier.split(".", 1)[0]
    print(f"Verified {identifier} with {DOMAIN}. App ID prefix is {prefix}.")
    if args.association:
        print("The website association matches the app identifier and supported routes.")


if __name__ == "__main__":
    main()
