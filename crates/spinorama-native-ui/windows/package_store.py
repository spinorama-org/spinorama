"""Build an x64 MSIX for submission to Microsoft Partner Center."""

# ruff: noqa: S603 - The packager runs local SDK tools with separate arguments.
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET

from PIL import Image

from check_shaders import shader_stages

WINDOWS = Path(__file__).resolve().parent
ROOT = WINDOWS.parents[2]
TARGET = "x86_64-pc-windows-msvc"
ICON = WINDOWS.parent / "ios/SpinoramaApp/Assets.xcassets/AppIcon.appiconset/Spinorama.png"
NS = {
    "": "http://schemas.microsoft.com/appx/manifest/foundation/windows10",
    "uap": "http://schemas.microsoft.com/appx/manifest/uap/windows10",
    "rescap": "http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities",
}


def sdk_tool(name: str) -> Path:
    on_path = shutil.which(name)
    if on_path:
        return Path(on_path)
    sdk = Path(
        os.environ.get(
            "WindowsSdkDir",  # noqa: SIM112 - Windows SDK environment spelling.
            Path(os.environ.get("ProgramFiles(x86)", "")) / "Windows Kits/10",  # noqa: SIM112 - SDK environment spelling
        )
    )
    candidates = list((sdk / "bin").glob(f"10.*.*.*/x64/{name}"))
    if candidates:
        return max(candidates, key=lambda path: tuple(map(int, path.parents[1].name.split("."))))
    msg = f"Install the Windows SDK or put {name} on PATH."
    raise ValueError(msg)


def store_version(value: str) -> str:
    if (
        not re.fullmatch(r"[1-9][0-9]{0,4}(?:\.(?:0|[1-9][0-9]{0,4})){2}\.0", value)
        or max(map(int, value.split("."))) > 65535
    ):
        msg = "Use major.minor.build.0, e.g. 1.0.0.0 (components 0-65535)."
        raise argparse.ArgumentTypeError(msg)
    return value


def stage_package(args: argparse.Namespace, binary: Path, stage: Path) -> None:
    data = binary.read_bytes()
    offset = int.from_bytes(data[60:64], "little")
    if (
        data[:2] != b"MZ"
        or data[offset : offset + 4] != b"PE\0\0"
        or int.from_bytes(data[offset + 4 : offset + 6], "little") != 0x8664
    ):
        msg = f"Expected an x64 Windows executable at {binary}"
        raise ValueError(msg)
    if not {0, 1} <= shader_stages(data):
        msg = "Missing Direct3D shaders. Rebuild using Windows SDK fxc.exe and a fresh Cargo target directory."
        raise ValueError(msg)
    shutil.copyfile(binary, stage / "Spinorama.exe")
    for prefix, uri in NS.items():
        ET.register_namespace(prefix, uri)
    manifest = ET.parse(WINDOWS / "AppxManifest.xml")  # noqa: S314 - Checked-in template.
    identity = manifest.find("Identity", NS)
    identity.attrib.update(Name=args.identity, Publisher=args.publisher, Version=args.version)
    manifest.find("Properties/PublisherDisplayName", NS).text = args.publisher_display_name
    manifest.find("Properties/DisplayName", NS).text = args.display_name
    manifest.find(".//uap:VisualElements", NS).set("DisplayName", args.display_name)
    manifest.write(stage / "AppxManifest.xml", encoding="utf-8", xml_declaration=True)
    assets = stage / "Assets"
    assets.mkdir()
    with Image.open(ICON) as icon:
        for name, size in (("StoreLogo", 50), ("Square44", 44), ("Square150", 150)):
            icon.resize((size, size), Image.Resampling.LANCZOS).save(assets / f"{name}.png")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--identity", required=True, help="Package/Identity/Name from Product identity"
    )
    parser.add_argument(
        "--publisher", required=True, help="Exact Package/Identity/Publisher from Partner Center"
    )
    parser.add_argument("--publisher-display-name", required=True)
    parser.add_argument("--display-name", default="Spinorama", help="Reserved Store product name")
    parser.add_argument("--version", required=True, type=store_version)
    parser.add_argument("--binary", type=Path, help="Use an existing x64 MSVC release binary")
    parser.add_argument("--certificate-thumbprint", help="Optionally sign for local installation")
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9.-]{3,50}", args.identity):
        parser.error("Use the 3-50 character package identity from Partner Center.")
    try:
        pack = sdk_tool("makeappx.exe")
        sign = sdk_tool("signtool.exe") if args.certificate_thumbprint else None
        binary = args.binary
        if binary is None:
            subprocess.run(
                [
                    os.environ.get("CARGO", "cargo"),
                    "build",
                    "--locked",
                    "--release",
                    "--target",
                    TARGET,
                    "-p",
                    "spinorama-native-ui",
                    "--bin",
                    "spinorama",
                ],
                cwd=ROOT,
                check=True,
            )
            binary = (
                Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
                / TARGET
                / "release/spinorama.exe"
            )
        output = ROOT / "build/native/windows-store"
        output.mkdir(parents=True, exist_ok=True)
        package = output / f"{args.identity}-{args.version}-x64.msix"
        with tempfile.TemporaryDirectory(dir=output) as directory:
            stage = Path(directory) / "package"
            stage.mkdir()
            stage_package(args, binary, stage)
            msix = stage.parent / package.name
            subprocess.run([pack, "pack", "/d", stage, "/p", msix, "/h", "SHA256"], check=True)
            if sign:
                subprocess.run(
                    [
                        sign,
                        "sign",
                        "/fd",
                        "SHA256",
                        "/sha1",
                        args.certificate_thumbprint,
                        "/tr",
                        "http://timestamp.digicert.com",
                        "/td",
                        "SHA256",
                        msix,
                    ],
                    check=True,
                )
                subprocess.run([sign, "verify", "/pa", msix], check=True)
            msix.replace(package)
        print(f"Microsoft Store submission package: {package}")
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
