"""Check when the macOS packager exposes a distribution image."""

import importlib.util
import json
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).parents[1] / "crates/spinorama-native-ui/macos/package.py"
SPEC = importlib.util.spec_from_file_location("package_macos", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
package = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(package)


class MacPackagingTest(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.output = Path(temporary.name)
        self.executable = self.output / "spinorama"
        self.executable.write_bytes(b"executable")
        self.distribution = self.output / "Spinorama-0.2.1-arm64-notarized.dmg"
        self.report = {"id": "fixture-submission", "status": "Accepted"}
        self.valid_ticket = True
        self.submitted = False
        self.stapled = False
        self.bundle_info = None
        self.enterContext(patch.object(package, "prepare_icon"))
        self.enterContext(patch.object(Path, "symlink_to"))
        self.enterContext(patch.object(subprocess, "check_output", return_value="arm64\n"))
        self.enterContext(patch.object(subprocess, "run", side_effect=self.run_tool))

    def run_tool(self, command: list[str | Path], **_: object) -> subprocess.CompletedProcess[str]:
        tool = Path(command[0]).name
        if tool == "plutil":
            with Path(command[-1]).open("rb") as plist:
                self.bundle_info = plistlib.load(plist)
        if tool == "hdiutil":
            Path(command[-1]).write_bytes(b"disk image")
        elif tool == "xcrun":
            action = command[1:3]
            if action == ["notarytool", "submit"]:
                self.submitted = True
                return subprocess.CompletedProcess(command, 0, stdout=json.dumps(self.report))
            path = Path(command[-1])
            if action == ["stapler", "staple"]:
                self.stapled = True
                path.write_bytes(path.read_bytes() + b" and ticket")
            elif action == ["stapler", "validate"] and not self.valid_ticket:
                raise subprocess.CalledProcessError(1, command)
        return subprocess.CompletedProcess(command, 0)

    def build_distribution(self) -> Path:
        return package.package_app(
            self.executable,
            "0.2.1",
            "test Developer ID",
            self.output,
            notary_profile="test-profile",
        )

    def test_only_accepted_and_validated_image_replaces_distribution(self) -> None:
        self.distribution.write_bytes(b"previous release")

        self.report["status"] = "Invalid"
        with self.assertRaisesRegex(package.NotarizationError, "Invalid.*fixture-submission"):
            self.build_distribution()
        self.assertFalse(self.stapled)
        self.assertEqual(self.distribution.read_bytes(), b"previous release")

        self.report["status"] = "Accepted"
        self.valid_ticket = False
        with self.assertRaises(subprocess.CalledProcessError):
            self.build_distribution()
        self.assertEqual(self.distribution.read_bytes(), b"previous release")

        self.valid_ticket = True
        self.assertEqual(self.build_distribution(), self.distribution)
        self.assertEqual(self.distribution.read_bytes(), b"disk image and ticket")

    def test_local_build_never_submits_or_replaces_distribution(self) -> None:
        self.distribution.write_bytes(b"previous release")
        local = package.package_app(self.executable, "0.2.1", "-", self.output)
        self.assertEqual(local.name, "Spinorama-0.2.1-arm64.dmg")
        self.assertEqual(local.read_bytes(), b"disk image")
        assert self.bundle_info is not None
        self.assertIs(self.bundle_info["ITSAppUsesNonExemptEncryption"], False)
        self.assertFalse(self.submitted)
        self.assertEqual(self.distribution.read_bytes(), b"previous release")
