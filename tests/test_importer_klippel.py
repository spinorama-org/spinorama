from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


IMPORTER = Path(__file__).resolve().parents[1] / "src/importer/klippel/klippel2hv.py"


class TestKlippelImporter(unittest.TestCase):
    def test_preserves_final_sample_of_plain_phase_table(self):
        table = "Freq[Hz]     dBSPL  Phase[Deg]\n20 67 -98\n20000 74 33\n"
        with tempfile.TemporaryDirectory() as folder:
            parent = Path(folder)
            originals = parent / "Originals"
            originals.mkdir()
            (originals / "Example PHI090THETA005.txt").write_text(table)
            subprocess.run(
                [sys.executable, str(IMPORTER), "Example"],
                cwd=originals,
                check=True,
                capture_output=True,
            )
            self.assertEqual((parent / "Example _V 5.txt").read_text(), table)

    def test_preserves_signed_angles_and_legacy_wrapped_angles(self):
        inputs = {
            "Phi0Theta-10.txt": "100 70 -10",
            "Phi0Theta10.txt": "100 80 10",
            "Phi0Theta-180.txt": "100 60 -180",
            "Phi0Theta180.txt": "100 61 180",
            "Phi90Theta350.txt": "100 71 -10",
            "Phi90Theta180.txt": "100 62 180",
            "Phi90Theta0.txt": "100 82 0",
            "Phi90Theta360.txt": "100 83 0",
        }
        expected = {
            "_H -10": "100 70 -10",
            "_H 10": "100 80 10",
            "_H -180": "100 60 -180",
            "_H 180": "100 61 180",
            "_V -10": "100 71 -10",
            "_V -180": "100 62 180",
            "_V 180": "100 62 180",
            "_V 0": "100 82 0",
        }
        with tempfile.TemporaryDirectory() as folder:
            parent = Path(folder)
            originals = parent / "Originals"
            originals.mkdir()
            for filename, data in inputs.items():
                (originals / filename).write_text(f"Curve=[\n{data}\n];\n")
            subprocess.run(
                [sys.executable, str(IMPORTER), "Example"],
                cwd=originals,
                check=True,
                capture_output=True,
            )
            outputs = {
                path.stem.removeprefix("Example "): path.read_text().splitlines()[1]
                for path in parent.glob("*.txt")
            }
            self.assertEqual(outputs, expected)


if __name__ == "__main__":
    unittest.main()
