from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


IMPORTER = Path(__file__).resolve().parents[1] / "src/importer/klippel/klippel2hv.py"


def klippel_curve(phi, theta, top, data="100 80 10"):
    return (
        "Param_Coord_x1 = 2\n"
        f"Param_Coord_x2 = {theta}\n"
        f"Param_Coord_x3 = {phi}\n"
        "Param_Coord_Type = Spherical\n"
        "Param_Coord_Front = '0,0'\n"
        f"Param_Coord_Top = '{top}'\n"
        f"Curve=[\n{data}\n];\n"
    )


class TestKlippelImporter(unittest.TestCase):
    def run_importer(self, parent, inputs, *flags):
        originals = parent / "Originals"
        originals.mkdir()
        for filename, content in inputs.items():
            (originals / filename).write_text(content)
        return subprocess.run(
            [sys.executable, str(IMPORTER), "Example", *flags],
            cwd=originals,
            capture_output=True,
            text=True,
        )

    def outputs(self, parent):
        return {
            path.stem.removeprefix("Example "): path.read_text().splitlines()[1]
            for path in parent.glob("*.txt")
        }

    def test_detects_vertical_plane_from_klippel_top_header(self):
        inputs = {
            "Phi0Theta30.txt": klippel_curve(0, 30, "90,0", "100 70 0"),
            "Phi90Theta30.txt": klippel_curve(90, 30, "90,0", "100 80 0"),
        }
        with tempfile.TemporaryDirectory() as folder:
            parent = Path(folder)
            result = self.run_importer(parent, inputs)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                self.outputs(parent), {"_V 30": "100 70 0", "_H 30": "100 80 0"}
            )

    def test_detects_top_in_phi90_plane(self):
        inputs = {
            "Phi0Theta30.txt": klippel_curve(0, 30, "90,90", "100 70 0"),
            "Phi90Theta30.txt": klippel_curve(90, 30, "90,90", "100 80 0"),
        }
        with tempfile.TemporaryDirectory() as folder:
            parent = Path(folder)
            result = self.run_importer(parent, inputs)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                self.outputs(parent), {"_H 30": "100 70 0", "_V 30": "100 80 0"}
            )

    def test_up_at_negative_theta_flips_vertical_sign(self):
        inputs = {
            "Phi0Theta30.txt": klippel_curve(0, 30, "-90,0", "100 70 0"),
            "Phi0Theta-30.txt": klippel_curve(0, -30, "-90,0", "100 71 0"),
            "Phi90Theta30.txt": klippel_curve(90, 30, "-90,0", "100 80 0"),
        }
        with tempfile.TemporaryDirectory() as folder:
            parent = Path(folder)
            result = self.run_importer(parent, inputs)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                self.outputs(parent),
                {"_V -30": "100 70 0", "_V 30": "100 71 0", "_H 30": "100 80 0"},
            )

    def test_explicit_flags_override_top_header(self):
        inputs = {
            "Phi0Theta30.txt": klippel_curve(0, 30, "90,0", "100 70 0"),
            "Phi90Theta30.txt": klippel_curve(90, 30, "90,0", "100 80 0"),
        }
        with tempfile.TemporaryDirectory() as folder:
            parent = Path(folder)
            result = self.run_importer(parent, inputs, "--no-swap-hv")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                self.outputs(parent), {"_H 30": "100 70 0", "_V 30": "100 80 0"}
            )

    def test_inconsistent_top_headers_are_rejected(self):
        inputs = {
            "Phi0Theta30.txt": klippel_curve(0, 30, "90,0"),
            "Phi90Theta30.txt": klippel_curve(90, 30, "90,90"),
        }
        with tempfile.TemporaryDirectory() as folder:
            parent = Path(folder)
            result = self.run_importer(parent, inputs)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(self.outputs(parent), {})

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
