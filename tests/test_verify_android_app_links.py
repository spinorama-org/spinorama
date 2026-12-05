"""Verify the routes and signer used by Android App Links release packages."""

import importlib.util
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from xml.etree import ElementTree  # noqa: S405 - Parses the repository's test fixture.

from scripts import check_public_dist


ANDROID_DIR = Path(__file__).parents[1] / "crates/spinorama-native-ui/android"
SPEC = importlib.util.spec_from_file_location(
    "verify_android_app_links", ANDROID_DIR / "verify_app_links.py"
)
assert SPEC is not None and SPEC.loader is not None
verifier = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(verifier)


class AndroidAppLinksTests(unittest.TestCase):
    def setUp(self) -> None:
        self.manifest = ElementTree.parse(  # noqa: S314 - Trusted local manifest.
            ANDROID_DIR / "gradle/app/src/main/AndroidManifest.xml"
        ).getroot()
        self.link_filter = self.manifest.find(
            f".//intent-filter[@{verifier.ANDROID}autoVerify='true']"
        )
        assert self.link_filter is not None
        self.android = verifier.ANDROID
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        self.assetlinks = root / "assetlinks.json"
        self.fingerprints = ["AB:" * 31 + "AB", "C0:" * 31 + "C0"]
        signing = root / "mobile-app-signing.json"
        signing.write_text(
            json.dumps({
                "apple_app_id_prefix": None,
                "android_signing_sha256": self.fingerprints,
            })
        )
        with patch.object(check_public_dist, "APP_SIGNING", signing):
            self.associations = json.loads(
                check_public_dist.app_associations()[check_public_dist.ANDROID_ASSOCIATION]
            )

    def verify_association(self, statements: list[dict]) -> set[str]:
        self.assetlinks.write_text(json.dumps(statements))
        return verifier.associated_signers(self.assetlinks, check_public_dist.ANDROID_PACKAGE)

    def test_accepts_the_manifest_and_website_generated_routes(self):
        verifier.verify_manifest(self.manifest)
        self.assertEqual(
            self.verify_association(self.associations),
            {fingerprint.replace(":", "") for fingerprint in self.fingerprints},
        )

    def test_rejects_a_release_missing_statistics(self):
        path = self.link_filter.find(f"data[@{self.android}path='/statistics.html']")
        assert path is not None
        self.link_filter.remove(path)
        with self.assertRaisesRegex(ValueError, r"Missing /statistics\.html"):
            verifier.verify_manifest(self.manifest)

    def test_rejects_a_release_claiming_all_help_articles(self):
        ElementTree.SubElement(self.link_filter, "data", {self.android + "pathPrefix": "/docs/"})
        with self.assertRaisesRegex(ValueError, "Unexpected /docs/"):
            verifier.verify_manifest(self.manifest)

    def test_rejects_a_web_filter_without_auto_verification(self):
        self.link_filter.set(self.android + "autoVerify", "false")
        with self.assertRaisesRegex(ValueError, "must auto-verify VIEW"):
            verifier.verify_manifest(self.manifest)

    def test_rejects_website_rules_missing_statistics_or_the_exclusion(self):
        components = self.associations[0]["relation_extensions"][verifier.HANDLE_URLS]
        routes = components["dynamic_app_link_components"]
        for path in ("/statistics.html", "*"):
            with self.subTest(path=path):
                components["dynamic_app_link_components"] = [
                    route for route in routes if route["/"] != path
                ]
                diagnostic = (
                    r"Missing /statistics\.html" if path == "/statistics.html" else "catch-all exclusion"
                )
                with self.assertRaisesRegex(ValueError, diagnostic):
                    self.verify_association(self.associations)

    def test_rejects_competing_dynamic_rule_sets_for_the_same_app(self):
        self.associations.append(self.associations[0].copy())
        with self.assertRaisesRegex(ValueError, "one set of Spinorama routes"):
            self.verify_association(self.associations)


if __name__ == "__main__":
    unittest.main()
