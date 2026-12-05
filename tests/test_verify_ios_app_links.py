"""Check the identity and routes used by the iOS app links preflight."""

from datetime import UTC, datetime, timedelta
import plistlib
import unittest

from scripts import verify_ios_app_links as verifier
from scripts.check_public_dist import apple_app_association

APP_IDENTIFIER = "ABCDE12345.org.spinorama.apps"


def entitlements(identifier=APP_IDENTIFIER, domains=None):
    return {
        "application-identifier": identifier,
        verifier.ASSOCIATED_DOMAINS: [verifier.DOMAIN] if domains is None else domains,
    }


class IosAppLinksTests(unittest.TestCase):
    def test_current_profile_permits_spinorama_app_links(self):
        for domains in ([verifier.DOMAIN], ["*"], "*"):
            with self.subTest(domains=domains):
                profile = {
                    "ExpirationDate": datetime.now(UTC).replace(tzinfo=None) + timedelta(days=1),
                    "Entitlements": entitlements(domains=domains),
                }
                decoded = plistlib.loads(plistlib.dumps(profile))
                self.assertEqual(verifier.profile_identifier(decoded), APP_IDENTIFIER)

    def test_profile_rejects_missing_requirements(self):
        cases = (
            (-1, entitlements(), "has expired"),
            (1, entitlements("ABCDE12345.*"), "explicit application-identifier"),
            (1, entitlements(domains=[]), "Enable Associated Domains"),
        )
        for days_remaining, grants, message in cases:
            with self.subTest(message=message):
                profile = {
                    "ExpirationDate": datetime.now(UTC).replace(tzinfo=None)
                    + timedelta(days=days_remaining),
                    "Entitlements": grants,
                }
                with self.assertRaisesRegex(ValueError, message):
                    verifier.profile_identifier(profile)

    def test_signed_app_requires_exact_host_and_profile_identity(self):
        self.assertEqual(
            verifier.signed_app_identifier(entitlements(), APP_IDENTIFIER), APP_IDENTIFIER
        )
        with self.assertRaisesRegex(ValueError, "different application identifiers"):
            verifier.signed_app_identifier(entitlements(), "ZYXWV12345.org.spinorama.apps")
        with self.assertRaisesRegex(ValueError, "must include"):
            verifier.signed_app_identifier(
                entitlements(domains=[f"{verifier.DOMAIN}?mode=developer", "*"]), APP_IDENTIFIER
            )

    def test_website_association_requires_correct_prefix_and_routes(self):
        association = apple_app_association(APP_IDENTIFIER)
        verifier.verify_association(association, APP_IDENTIFIER)
        with self.assertRaisesRegex(ValueError, "apple_app_id_prefix"):
            verifier.verify_association(association, "ZYXWV12345.org.spinorama.apps")
        association["applinks"]["details"][0]["components"].remove({"/": "/compare.html"})
        with self.assertRaisesRegex(ValueError, "supported Spinorama routes"):
            verifier.verify_association(association, APP_IDENTIFIER)
