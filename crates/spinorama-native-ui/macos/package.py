"""Build a Spinorama disk image for Finder installation."""

# The caller selects the Cargo command. Packaging invokes macOS tools directly.
# ruff: noqa: S603

import argparse
import json
from pathlib import Path
import plistlib
import shlex
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[3]
PACKAGE = "spinorama-native-ui"
EXECUTABLE = "spinorama"
BUNDLE_ID = "org.spinorama.app"
DEVELOPER_ID_APPLICATION = (
    "=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
)


class NotarizationError(RuntimeError):
    def __init__(self, status: str | None = None, submission: str = "unknown") -> None:
        message = (
            "Apple notarization did not return a submission status."
            if status is None
            else f"Apple notarization status: {status} (submission {submission})."
        )
        super().__init__(message)


def cargo_release(cargo: list[str]) -> tuple[Path, str]:
    metadata = json.loads(
        subprocess.check_output([*cargo, "metadata", "--no-deps", "--format-version=1"], cwd=ROOT)
    )
    package = next(item for item in metadata["packages"] if item["name"] == PACKAGE)
    executable = None
    with subprocess.Popen(
        [
            *cargo,
            "build",
            "--release",
            "-p",
            PACKAGE,
            "--bin",
            EXECUTABLE,
            "--message-format=json-render-diagnostics",
        ],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        text=True,
    ) as build:
        for line in build.stdout:
            message = json.loads(line)
            if (
                message["reason"] == "compiler-artifact"
                and message["package_id"] == package["id"]
                and message.get("executable")
                and message["target"]["name"] == EXECUTABLE
            ):
                executable = Path(message["executable"])
        if build.wait():
            raise subprocess.CalledProcessError(build.returncode, build.args)
    if executable is None:
        sys.exit("Cargo did not report the Spinorama release executable.")
    return executable, package["version"]


def prepare_icon(staging: Path, resources: Path) -> None:
    iconset = staging / "Spinorama.iconset"
    iconset.mkdir()
    favicon = ROOT / "datas/icons/favicon.ico"
    for points in (16, 32, 128, 256, 512):
        for scale, suffix in ((1, ""), (2, "@2x")):
            dimension = str(points * scale)
            subprocess.run(
                [
                    "/usr/bin/sips",
                    "-s",
                    "format",
                    "png",
                    "-z",
                    dimension,
                    dimension,
                    favicon,
                    "--out",
                    iconset / f"icon_{points}x{points}{suffix}.png",
                ],
                check=True,
                stdout=subprocess.DEVNULL,
            )
    subprocess.run(
        ["/usr/bin/iconutil", "-c", "icns", "-o", resources / "Spinorama.icns", iconset],
        check=True,
    )


def notarize(image: Path, profile: str) -> None:
    """Staple the ticket to an accepted Developer ID disk image."""
    verification = [
        "/usr/bin/codesign",
        "--verify",
        "--strict",
        "--test-requirement",
        DEVELOPER_ID_APPLICATION,
        image,
    ]
    subprocess.run(verification, check=True)
    print(f"Submitting {image.name} to Apple for notarization.", file=sys.stderr, flush=True)
    result = subprocess.run(
        [
            "/usr/bin/xcrun",
            "notarytool",
            "submit",
            image,
            "--keychain-profile",
            profile,
            "--wait",
            "--output-format",
            "json",
        ],
        check=False,
        stdout=subprocess.PIPE,
        text=True,
    )
    try:
        report = json.loads(result.stdout)
    except json.JSONDecodeError:
        raise NotarizationError() from None
    report = report if isinstance(report, dict) else {}
    status = report.get("status")
    submission = report.get("id", "unknown")
    if result.returncode or status != "Accepted":
        raise NotarizationError(status, submission)
    print(f"Apple accepted submission {submission}.", file=sys.stderr, flush=True)
    subprocess.run(["/usr/bin/xcrun", "stapler", "staple", image], check=True)
    subprocess.run(["/usr/bin/xcrun", "stapler", "validate", image], check=True)
    subprocess.run(verification, check=True)


def package_app(
    executable: Path,
    version: str,
    identity: str,
    output: Path,
    *,
    notary_profile: str | None = None,
) -> Path:
    archs = subprocess.check_output(["/usr/bin/lipo", "-archs", executable], text=True).split()
    suffix = "-notarized" if notary_profile is not None else ""
    image_name = f"Spinorama-{version}-{'-'.join(archs)}{suffix}.dmg"
    output.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix=".spinorama-", dir=output) as temporary:
        staging = Path(temporary)
        volume = staging / "volume"
        app = volume / "Spinorama.app"
        contents = app / "Contents"
        macos = contents / "MacOS"
        resources = contents / "Resources"
        macos.mkdir(parents=True)
        resources.mkdir()
        shutil.copy2(executable, macos / EXECUTABLE)
        prepare_icon(staging, resources)
        release = version.partition("-")[0].partition("+")[0]
        info = contents / "Info.plist"
        with info.open("wb") as plist:
            plistlib.dump(
                {
                    "CFBundleDisplayName": "Spinorama",
                    "CFBundleExecutable": EXECUTABLE,
                    "CFBundleIconFile": "Spinorama.icns",
                    "CFBundleIdentifier": BUNDLE_ID,
                    "CFBundleName": "Spinorama",
                    "CFBundlePackageType": "APPL",
                    "CFBundleShortVersionString": release,
                    "CFBundleVersion": release,
                    "CFBundleURLTypes": [
                        {
                            "CFBundleTypeRole": "Viewer",
                            "CFBundleURLName": BUNDLE_ID,
                            "CFBundleURLSchemes": ["spinorama"],
                        }
                    ],
                    "ITSAppUsesNonExemptEncryption": False,
                    "NSHighResolutionCapable": True,
                },
                plist,
            )
        subprocess.run(["/usr/bin/plutil", "-lint", info], check=True)
        signing_options = [] if identity == "-" else ["--options", "runtime", "--timestamp"]
        subprocess.run(
            ["/usr/bin/codesign", "--force", "--sign", identity, *signing_options, app], check=True
        )
        subprocess.run(["/usr/bin/codesign", "--verify", "--strict", app], check=True)
        (volume / "Applications").symlink_to("/Applications")
        image = staging / image_name
        subprocess.run(
            [
                "/usr/bin/hdiutil",
                "create",
                "-volname",
                "Spinorama",
                "-format",
                "UDZO",
                "-srcfolder",
                volume,
                image,
            ],
            check=True,
        )
        if identity != "-":
            subprocess.run(
                ["/usr/bin/codesign", "--sign", identity, "--timestamp", image], check=True
            )
            subprocess.run(["/usr/bin/codesign", "--verify", image], check=True)
        if notary_profile is not None:
            notarize(image, notary_profile)
        image.replace(output / image_name)
    return output / image_name


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cargo", default="cargo", help="Cargo command")
    parser.add_argument("--output", type=Path, default=ROOT / "build/native/macos")
    parser.add_argument("--sign-identity", default="-", help="Developer ID or '-' for ad hoc")
    parser.add_argument(
        "--notary-profile",
        metavar="PROFILE",
        help="submit the signed disk image to Apple using a notarytool Keychain profile",
    )
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("macOS packaging requires macOS.")
    if args.notary_profile is not None and (
        not args.notary_profile.strip() or args.sign_identity == "-"
    ):
        parser.error(
            "--notary-profile requires a profile name and a Developer ID signing identity."
        )
    cargo = shlex.split(args.cargo)
    if not cargo:
        parser.error("--cargo requires a command.")
    executable, version = cargo_release(cargo)
    try:
        image = package_app(
            executable,
            version,
            args.sign_identity,
            args.output.resolve(),
            notary_profile=args.notary_profile,
        )
    except NotarizationError as error:
        parser.exit(1, f"{error}\n")
    print(image)


if __name__ == "__main__":
    main()
