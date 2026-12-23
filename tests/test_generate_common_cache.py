"""Tests for graph-cache shard recovery."""

import logging
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import generate_common


class CacheShardRecoveryTests(unittest.TestCase):
    def test_corrupt_shard_is_quarantined_instead_of_raising(self):
        with tempfile.TemporaryDirectory() as temporary_dir:
            shard = Path(temporary_dir) / "b0.h5"
            shard.write_bytes(b"broken cache")

            with patch.object(generate_common.fl, "load", side_effect=KeyError("missing node")):
                result = generate_common._cache_fetch_worker((str(shard), logging.INFO))

            self.assertIsNone(result)
            self.assertFalse(shard.exists())
            self.assertEqual((Path(temporary_dir) / "b0.h5.corrupt").read_bytes(), b"broken cache")

    def test_quarantine_keeps_an_existing_backup(self):
        with tempfile.TemporaryDirectory() as temporary_dir:
            shard = Path(temporary_dir) / "b0.h5"
            first_backup = Path(temporary_dir) / "b0.h5.corrupt"
            shard.write_bytes(b"new failure")
            first_backup.write_bytes(b"old failure")

            quarantined = generate_common._quarantine_corrupt_cache(str(shard))

            self.assertEqual(quarantined, Path(temporary_dir) / "b0.h5.corrupt.1")
            self.assertEqual(first_backup.read_bytes(), b"old failure")
            self.assertEqual(quarantined.read_bytes(), b"new failure")


class PublicOnlyTests(unittest.TestCase):
    def test_restricted_measurements_disappear(self):
        meta = {
            "Mixed Speaker": {
                "default_measurement": "eac",
                "default_eq": "autoeq",
                "eqs": {"autoeq": {"type": "peq"}},
                "nearest": [[0.1, "Only Restricted"], [0.2, "Public Speaker"]],
                "measurements": {
                    "asr": {"origin": "ASR", "public_api": True},
                    "eac": {"origin": "ErinsAudioCorner", "public_api": False},
                },
            },
            "Only Restricted": {
                "default_measurement": "eac",
                "measurements": {
                    "eac": {"origin": "ErinsAudioCorner", "public_api": False}
                },
            },
            "Public Speaker": {
                "default_measurement": "asr",
                "nearest": [[0.3, "Only Restricted"], [0.4, "Mixed Speaker"]],
                "measurements": {"asr": {"origin": "ASR"}},
            },
        }

        public = generate_common.public_only(meta)

        self.assertNotIn("Only Restricted", public)
        mixed = public["Mixed Speaker"]
        self.assertNotIn("eac", mixed["measurements"])
        self.assertEqual(mixed["default_measurement"], "asr")
        self.assertNotIn("eqs", mixed)
        self.assertNotIn("default_eq", mixed)
        self.assertNotIn("nearest", mixed)
        self.assertEqual(
            public["Public Speaker"]["nearest"], [[0.4, "Mixed Speaker"]]
        )


if __name__ == "__main__":
    unittest.main()
