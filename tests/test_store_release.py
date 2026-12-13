"""Verify artifacts and signing inputs that can be checked without store accounts."""

import argparse
from datetime import UTC, datetime, timedelta
import hashlib
from pathlib import Path
import plistlib
import runpy
import struct
import xml.etree.ElementTree as ET

from PIL import Image
import pytest

from scripts import prepare_mac_appstore as mac_store
from scripts import prepare_testflight as apple
from scripts.verify_ios_app_links import ASSOCIATED_DOMAINS, IOS_BUNDLE_ID

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = ROOT / "crates/spinorama-native-ui/windows"
IOS_INFO = ROOT / "crates/spinorama-native-ui/ios/SpinoramaApp/Info.plist"


@pytest.mark.parametrize("obstacle", ["", "other-app", "ad-hoc", "development", "enterprise"])
def test_testflight_requires_spinorama_distribution_profile(monkeypatch, tmp_path, obstacle):
    identifier = "ABCDE12345.org.spinorama.apps"
    grants = {
        "application-identifier": identifier,
        "get-task-allow": False,
        "beta-reports-active": True,
        ASSOCIATED_DOMAINS: "*",
    }
    profile = {
        "Entitlements": grants,
        "ExpirationDate": datetime.now(UTC) + timedelta(days=3),
        "UUID": "59740824-7664-4768-B1EB-6E4BCB5E0F91",
        "TeamIdentifier": ["FGHIJ12345"],
        "Platform": ["iOS"],
        "DeveloperCertificates": [b"test distribution certificate"],
    }
    if obstacle == "other-app":
        grants["application-identifier"] = "ABCDE12345.org.spinorama.sotf"
    if obstacle == "ad-hoc":
        profile["ProvisionedDevices"] = ["device"]
    if obstacle == "development":
        grants["get-task-allow"] = True
    if obstacle == "enterprise":
        profile["ProvisionsAllDevices"] = True
    monkeypatch.setattr(apple, "read_apple_plist", lambda *_args: profile)
    path = tmp_path / "Spinorama.mobileprovision"
    if obstacle:
        with pytest.raises(
            ValueError, match=r"explicit application-identifier|distribution profile"
        ):
            apple.distribution_profile(path)
    else:
        selected = apple.distribution_profile(path)
        assert selected.identifier == identifier
        assert selected.team == profile["TeamIdentifier"][0]
        assert selected.certificate == hashlib.sha1(b"test distribution certificate").hexdigest().upper()  # noqa: S324 - Apple identity fingerprint.


@pytest.mark.parametrize("obstacle", ["", "other-app", "developer-id", "development", "ios"])
def test_mac_appstore_requires_spinorama_store_profile(monkeypatch, tmp_path, obstacle):
    grants = {
        "com.apple.application-identifier": "FGHIJ12345.org.spinorama.apps",
        "get-task-allow": False,
    }
    profile = {
        "Entitlements": grants,
        "UUID": "59740824-7664-4768-B1EB-6E4BCB5E0F91",
        "TeamIdentifier": ["FGHIJ12345"],
        "Platform": ["OSX"],
        "DeveloperCertificates": [b"test distribution certificate"],
    }
    if obstacle == "other-app":
        grants["com.apple.application-identifier"] = "FGHIJ12345.org.spinorama.sotf"
    if obstacle == "developer-id":
        profile["ProvisionsAllDevices"] = True
    if obstacle == "development":
        profile["ProvisionedDevices"] = ["device"]
    if obstacle == "ios":
        profile["Platform"] = ["iOS"]
    monkeypatch.setattr(mac_store, "read_apple_plist", lambda *_args: profile)
    path = tmp_path / "Spinorama.provisionprofile"
    if obstacle:
        with pytest.raises(ValueError, match="Mac App Store Connect profile"):
            mac_store.store_profile(path)
    else:
        selected = mac_store.store_profile(path)
        assert selected.identifier == "FGHIJ12345.org.spinorama.apps"
        assert selected.certificate == hashlib.sha1(b"test distribution certificate").hexdigest().upper()  # noqa: S324 - Apple identity fingerprint.
        entitlements = mac_store.app_entitlements(selected)
        assert entitlements["com.apple.security.app-sandbox"] is True
        assert entitlements["com.apple.security.network.client"] is True
        assert "com.apple.developer.associated-domains" not in entitlements


def test_ios_info_plist_declares_no_non_exempt_encryption():
    with IOS_INFO.open("rb") as plist:
        info = plistlib.load(plist)
    assert info["ITSAppUsesNonExemptEncryption"] is False


def test_testflight_check_app_requires_no_non_exempt_encryption_declaration(tmp_path):
    app = tmp_path / "Spinorama.app"
    app.mkdir()
    info = {
        "CFBundleIdentifier": IOS_BUNDLE_ID,
        "CFBundleVersion": "5",
        "CFBundleSupportedPlatforms": ["iPhoneOS"],
    }
    with (app / "PrivacyInfo.xcprivacy").open("wb") as plist:
        plistlib.dump({}, plist)
    with (app / "Info.plist").open("wb") as plist:
        plistlib.dump(info, plist)
    with pytest.raises(ValueError, match="encryption declaration"):
        apple.check_app(app, "5")

    info["ITSAppUsesNonExemptEncryption"] = False
    with (app / "Info.plist").open("wb") as plist:
        plistlib.dump(info, plist)
    apple.check_app(app, "5")


def test_mac_appstore_bundle_info_declares_no_non_exempt_encryption():
    info = mac_store.bundle_info("0.2.2", "5")
    assert info["CFBundleIdentifier"] == mac_store.BUNDLE_ID
    assert info["CFBundleShortVersionString"] == "0.2.2"
    assert info["CFBundleVersion"] == "5"
    assert info["ITSAppUsesNonExemptEncryption"] is False


def test_windows_store_stages_identity_icons_and_protocol(tmp_path, monkeypatch):
    monkeypatch.syspath_prepend(str(WINDOWS))
    store = runpy.run_path(str(WINDOWS / "package_store.py"))
    binary = tmp_path / "app.exe"
    stage = tmp_path / "msix payload"
    stage.mkdir()
    args = argparse.Namespace(
        identity="Example.Spinorama",
        publisher="CN=Test Publisher",
        version="1.2.3.0",
        publisher_display_name="Research & Audio",
        display_name="Spinorama",
    )
    # Small PE header and two DXBC shader containers exercise the release checks.
    contents = bytearray(128)
    contents[:2] = b"MZ"
    struct.pack_into("<I", contents, 60, 64)
    struct.pack_into("<4sH", contents, 64, b"PE\x00\x00", 0x8664)
    binary.write_bytes(contents)
    with pytest.raises(ValueError, match="Missing Direct3D shaders"):
        store["stage_package"](args, binary, stage)
    for shader_type in (0, 1):
        contents.extend(b"DXBC" + bytes(16) + struct.pack("<IIII", 1, 56, 1, 36))
        contents.extend(struct.pack("<4sIIII", b"SHDR", 12, (shader_type << 16) | 0x41, 3, 0))
    binary.write_bytes(contents)
    store["stage_package"](args, binary, stage)
    manifest = ET.fromstring((stage / "AppxManifest.xml").read_bytes())  # noqa: S314 - Test output.
    ns = store["NS"]
    assert manifest.find("Identity", ns).attrib == {
        "Name": args.identity,
        "Publisher": args.publisher,
        "Version": args.version,
        "ProcessorArchitecture": "x64",
    }
    assert manifest.findtext("Properties/PublisherDisplayName", namespaces=ns) == "Research & Audio"
    assert manifest.find(".//uap:Protocol", ns).get("Name") == "spinorama"
    assert manifest.find(".//rescap:Capability", ns).get("Name") == "runFullTrust"
    assert (
        stage / manifest.find("Applications/Application", ns).get("Executable")
    ).read_bytes() == contents
    for name, size in (("StoreLogo", 50), ("Square44", 44), ("Square150", 150)):
        with Image.open(stage / "Assets" / f"{name}.png") as logo:
            assert logo.size == (size, size)
    assert store["store_version"]("1.2.3.0") == "1.2.3.0"
    for invalid in ("0.2.1.0", "1.2.3.1", "1.65536.0.0"):
        with pytest.raises(argparse.ArgumentTypeError):
            store["store_version"](invalid)
