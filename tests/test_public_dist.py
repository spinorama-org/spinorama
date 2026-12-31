"""Public website trees must not contain private measurement data."""

import bz2
import gzip
import json
import zipfile
import importlib.util
import pathlib
import tempfile
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET

_SCRIPT = pathlib.Path(__file__).parents[1] / "scripts" / "check_public_dist.py"
_SPEC = importlib.util.spec_from_file_location("check_public_dist", _SCRIPT)
assert _SPEC is not None and _SPEC.loader is not None
check_public_dist = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(check_public_dist)


class PublicDistTests(unittest.TestCase):
    def test_build_publishes_only_configured_mobile_associations(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp) / "public"
            config = root.with_name("mobile-app-signing.json")
            signing = {"apple_app_id_prefix": None, "android_signing_sha256": []}
            config.write_text(json.dumps(signing))
            apple = root / check_public_dist.APPLE_ASSOCIATION
            android = root / check_public_dist.ANDROID_ASSOCIATION
            with patch.object(check_public_dist, "APP_SIGNING", config):
                check_public_dist.write_app_associations(root, production=True)
                self.assertFalse(apple.exists())
                self.assertFalse(android.exists())

                signing["apple_app_id_prefix"] = "ABCDE12345"
                config.write_text(json.dumps(signing))
                check_public_dist.write_app_associations(root, production=True)
                self.assertTrue(apple.exists())
                self.assertFalse(android.exists())

                fingerprint = ":".join(["ab"] * 32)
                signing["android_signing_sha256"] = [fingerprint]
                config.write_text(json.dumps(signing))
                check_public_dist.write_app_associations(root, production=True)
                self.assertEqual(check_public_dist.find_private_data(root), [])
                apple_app = json.loads(apple.read_text())["applinks"]["details"][0]
                self.assertEqual(apple_app["appIDs"], ["ABCDE12345.org.spinorama.apps"])
                android_app = json.loads(android.read_text())[0]
                self.assertEqual(android_app["target"]["package_name"], "org.spinorama.app")
                self.assertEqual(
                    android_app["target"]["sha256_cert_fingerprints"], [fingerprint.upper()]
                )
                android_rules = android_app["relation_extensions"][android_app["relation"][0]][
                    "dynamic_app_link_components"
                ]
                self.assertEqual(
                    android_rules, [*apple_app["components"], {"/": "*", "exclude": True}]
                )

                android.write_text(android.read_text().replace('"/compare.html"', '"/*"'))
                self.assertEqual(check_public_dist.find_private_data(root), [android])
                signing["android_signing_sha256"] = ["invalid"]
                config.write_text(json.dumps(signing))
                with self.assertRaisesRegex(ValueError, "android_signing_sha256"):
                    check_public_dist.write_app_associations(root, production=True)
                check_public_dist.write_app_associations(root, production=False)
                self.assertFalse(apple.exists())
                self.assertFalse(android.exists())

    def test_android_app_link_filter_matches_association_routes(self) -> None:
        manifest = (
            _SCRIPT.parents[1]
            / "crates/spinorama-native-ui/android/gradle/app/src/main/AndroidManifest.xml"
        )
        namespace = "{http://schemas.android.com/apk/res/android}"
        parsed = ET.parse(manifest)  # noqa: S314 - Reads the checked-in Android manifest.
        intent_filter = next(
            entry
            for entry in parsed.iter("intent-filter")
            if entry.get(namespace + "autoVerify") == "true"
        )
        declared = {key: set() for key in ("scheme", "host", "path", "pathPrefix")}
        for data in intent_filter.findall("data"):
            for name, values in declared.items():
                if value := data.get(namespace + name):
                    values.add(value)
        self.assertEqual(declared["scheme"], {"http", "https"})
        self.assertEqual(declared["host"], {"www.spinorama.org"})
        self.assertEqual(
            declared["path"], {path for path in check_public_dist.APP_LINK_PATHS if "*" not in path}
        )
        self.assertEqual(
            declared["pathPrefix"],
            {
                path.removesuffix("*.html")
                for path in check_public_dist.APP_LINK_PATHS
                if "*" in path
            },
        )

    def test_native_catalogue_manifest_only_accepts_the_files_in_this_build(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            folder = root / "json"
            folder.mkdir()
            for name in check_public_dist.NATIVE_CATALOGUE_FILES:
                (folder / name).write_text('{}\n', encoding="utf-8")
            manifest = folder / check_public_dist.CATALOGUE_MANIFEST
            manifest.write_text(json.dumps(check_public_dist.native_catalogue_manifest(folder)))
            self.assertEqual(check_public_dist.find_private_data(root), [])

            # A same-length change is enough to invalidate the whole release.
            (folder / "metadata.json").write_text('{ }', encoding="utf-8")
            self.assertEqual(check_public_dist.find_private_data(root), [manifest])

    def test_rejects_graph_json_bundles_and_csv(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            private = [
                "speakers/Test Speaker/ASR/asr/CEA2034.json",
                "speakers/Test Speaker/ASR/asr/traces/CEA2034.json",
                "speakers/Test Speaker/ASR/asr/traces/CEA2034.webp",
                "headphones/Test/asr/frequency_response.csv",
                "headphones/Test/asr/Frequency Response.JSON.GZ",
                "unexpected/measurement.json",
            ]
            public = [
                "speakers/Test Speaker/ASR/asr/CEA2034.webp",
                "speakers/Test Speaker/ASR/asr/CEA2034.html",
                "speakers/Test Speaker/ASR/asr/measurement-license.txt",
                "json/metadata.json",
                "json/metadata.json.bz2",
                "manifest.json",
                "docs/search.json",
            ]
            for relative in private + public:
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                if relative.endswith(".bz2"):
                    path.write_bytes(bz2.compress(b"{}"))
                elif relative == "docs/search.json":
                    path.write_text("[]")
                elif relative.endswith(".txt") and relative in public:
                    path.write_text("Measurement license")
                else:
                    path.write_text("{}\n", encoding="utf-8")

            found = {
                path.relative_to(root).as_posix()
                for path in check_public_dist.find_private_data(root)
            }
            self.assertEqual(found, set(private))
            self.assertEqual(check_public_dist.main([str(root)]), 1)

    def test_accepts_webp_and_catalogue_only_tree(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            for relative in (
                "speakers/Test Speaker/ASR/asr/CEA2034.webp",
                "json/headphone_metadata.json",
                "manifest.json",
            ):
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("{}\n", encoding="utf-8")

            self.assertEqual(check_public_dist.find_private_data(root), [])
            self.assertEqual(check_public_dist.main([str(root)]), 0)

    def test_headphone_catalogue_must_match_its_public_graphs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            metadata = root / "json/headphone_metadata.json"
            metadata.parent.mkdir()
            graphs = {"reference": ["Target Deviation"]}
            catalogue = {
                "Test HP": {
                    "brand": "Test",
                    "model": "HP",
                    "connectivity_source": "https://example.org/specifications",
                    "measurements": {
                        "alt": {"origin": "Other Lab", "public_graphs": graphs},
                        "none": {"origin": "ASR", "public_graphs": {}},
                    },
                }
            }
            metadata.write_text(json.dumps(catalogue))
            origin = root / "headphones/Test HP/Other Lab"
            figure = origin / "alt/Target Deviation.webp"
            figure.parent.mkdir(parents=True)
            (origin / "index_alt.html").write_text("<p>Gallery</p>")
            figure.with_suffix(".html").write_text("<p>Graph</p>")
            self.assertEqual(check_public_dist.find_private_data(root), [metadata])
            figure.touch()
            self.assertEqual(check_public_dist.find_private_data(root), [])
            graphs["reference"] = ["Frequency Response"]
            metadata.write_text(json.dumps(catalogue))
            self.assertEqual(check_public_dist.find_private_data(root), [metadata])

    def test_rejects_symlink_escaping_public_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = pathlib.Path(tmp)
            root = base / "dist"
            private = base / "private" / "CEA2034.json"
            private.parent.mkdir(parents=True)
            private.write_text("{}\n", encoding="utf-8")
            link = root / "speakers" / "Test Speaker" / "CEA2034.webp"
            link.parent.mkdir(parents=True)
            link.symlink_to(private)

            self.assertEqual(check_public_dist.find_private_data(root), [link])

    def test_rejects_archives_compressed_data_and_unrecognized_catalogues(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            names = [
                "docs/data/template.tar",
                "json/private.bundle.json",
                "speakers/Test/response.txt",
                "speakers/Test/data.csv.gz",
                "json/metadata.json.br",
                "json/metadata.json.bz2",
            ]
            for name in names:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"100 80\n200 82\n")
            self.assertEqual(len(check_public_dist.find_private_data(root)), len(names))

    def test_accepts_generated_speaker_metadata_with_license(self):
        catalogue = {
            "Test Speaker": {
                "brand": "Test",
                "model": "Speaker",
                "measurements": {
                    "asr": {
                        "origin": "ASR",
                        "license": "https://creativecommons.org/licenses/by-nc-sa/4.0/",
                    }
                },
            }
        }
        raw = json.dumps(catalogue).encode()
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp) / "dist"
            folder = root / "json"
            folder.mkdir(parents=True)
            for name in ("metadata.json", "metadata-head.json", "metadata-2026.json"):
                (folder / name).write_bytes(raw)
                for suffix, compression in (
                    ("zip", zipfile.ZIP_DEFLATED),
                    ("bz2", zipfile.ZIP_BZIP2),
                ):
                    path = folder / f"{name}.{suffix}"
                    with zipfile.ZipFile(path, "w", compression) as archive:
                        archive.writestr(f"dist/json/{name}", raw)

            self.assertEqual(check_public_dist.find_private_data(root), [])

    def test_rejects_restricted_measurements_in_public_catalogue(self):
        catalogue = {
            "Test Speaker": {
                "brand": "Test",
                "model": "Speaker",
                "measurements": {
                    "eac": {"origin": "ErinsAudioCorner", "public_api": False}
                },
            }
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp) / "dist"
            folder = root / "json"
            folder.mkdir(parents=True)
            metadata = folder / "metadata.json"
            metadata.write_text(json.dumps(catalogue))

            self.assertEqual(check_public_dist.find_private_data(root), [metadata])

    def test_checks_payload_schema_inside_every_supported_container(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            folder = root / "json"
            folder.mkdir()
            valid = {
                "Example": {
                    "brand": "Example",
                    "model": "Synthetic",
                    "measurements": {
                        "test": {
                            "origin": "Lab",
                            "license": "https://creativecommons.org/licenses/by-nc-sa/4.0/",
                        }
                    },
                }
            }
            for payload, count in [
                (valid, 0),
                (
                    {
                        "Example": {
                            **valid["Example"],
                            "measurements": {"test": {"origin": "Lab", "license": ["a", "b"]}},
                        }
                    },
                    4,
                ),
                (
                    {
                        "Example": {
                            **valid["Example"],
                            "measurements": {"test": {"x": [1, 2], "y": [80, 81]}},
                        }
                    },
                    4,
                ),
            ]:
                raw = json.dumps(payload).encode()
                (folder / "metadata.json").write_bytes(raw)
                (folder / "metadata.json.bz2").write_bytes(bz2.compress(raw))
                (folder / "metadata.json.gz").write_bytes(gzip.compress(raw))
                with zipfile.ZipFile(folder / "metadata.json.zip", "w") as archive:
                    archive.writestr("dist/json/metadata.json", raw)
                self.assertEqual(len(check_public_dist.find_private_data(root)), count)
            with zipfile.ZipFile(folder / "metadata.json.zip", "w") as archive:
                archive.writestr("metadata.json", json.dumps(valid))
                archive.writestr("hidden.csv", "100,80")
            self.assertIn(folder / "metadata.json.zip", check_public_dist.find_private_data(root))

    def test_speaker_plot_inventory_matches_reference_and_eq_assets(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            metadata = root / "json/metadata.json"
            metadata.parent.mkdir()
            plots = {"reference": [], "eq": ["Estimated In-Room Response Normalized"]}
            data = {
                "Test / One": {
                    "brand": "Test",
                    "model": "One",
                    "measurements": {"r1": {"origin": "Vendors-Lab #2", "plot_images": plots}},
                }
            }
            relative = metadata.relative_to(root)
            metadata.write_text(json.dumps(data))
            self.assertFalse(check_public_dist.valid_json(metadata, relative))
            gallery = root / "speakers/Test _ One/Lab #2"
            measurement = gallery / "r1_eq"
            measurement.mkdir(parents=True)
            (gallery / "index_r1_eq.html").touch()
            (measurement / "Estimated In-Room Response Normalized.webp").touch()
            self.assertFalse(check_public_dist.valid_json(metadata, relative))
            (measurement / "Estimated In-Room Response Normalized.html").touch()
            self.assertTrue(check_public_dist.valid_json(metadata, relative))
            plots["eq"].append("../hidden")
            metadata.write_text(json.dumps(data))
            self.assertFalse(check_public_dist.valid_json(metadata, relative))

    def test_accepts_only_the_exact_approved_documentation_archive(self):
        source = _SCRIPT.parents[1] / "datas/private-support/docs/template Spinorama.tar"
        if not source.is_file():
            self.skipTest("approved documentation fixture unavailable")
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            archive = root / "docs/data/template Spinorama.tar"
            archive.parent.mkdir(parents=True)
            approved = source.read_bytes()
            archive.write_bytes(approved)
            self.assertEqual(check_public_dist.find_private_data(root), [])
            archive.write_bytes(approved + b"changed")
            self.assertEqual(check_public_dist.find_private_data(root), [archive])
            archive.write_bytes(approved)
            unapproved = archive.with_name("unapproved.tar")
            unapproved.write_bytes(approved)
            self.assertEqual(check_public_dist.find_private_data(root), [unapproved])

    def test_updates_manifest_validation_accepts_signed_manifest_and_rejects_tampering(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            check_public_dist.write_updates_manifest(root)
            manifest_path = root / check_public_dist.UPDATES_MANIFEST_NAME
            self.assertTrue(manifest_path.is_file())
            self.assertEqual(check_public_dist.find_private_data(root), [])

            # Non-HTTPS download URL must be rejected.
            tampered = json.loads(manifest_path.read_text(encoding="utf-8"))
            tampered["apps"]["spinorama"]["platforms"]["macos-aarch64"]["url"] = (
                "http://insecure.example/Spinorama.dmg"
            )
            manifest_path.write_text(json.dumps(tampered), encoding="utf-8")
            self.assertEqual(check_public_dist.find_private_data(root), [manifest_path])

            # Unexpected private data key at top level must be rejected.
            manifest_path.write_text(
                json.dumps({"schema_version": 1, "apps": {}, "traces": [1, 2, 3]}),
                encoding="utf-8",
            )
            self.assertEqual(check_public_dist.find_private_data(root), [manifest_path])

    def test_missing_root_is_an_error(self) -> None:
        self.assertEqual(check_public_dist.main(["/definitely/missing"]), 2)


if __name__ == "__main__":
    unittest.main()
