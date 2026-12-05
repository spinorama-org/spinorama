"""Exercise the image build pipeline without compiling or deploying anything."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


JUSTFILE = Path(__file__).resolve().parents[1] / "justfile"


class ImageBuildTests(unittest.TestCase):
    def test_website_rebuild_does_not_require_annotation_bindings(self):
        result = subprocess.run(
            ["just", "--dry-run", "rebuild"],
            cwd=JUSTFILE.parent, capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("maturin", result.stderr.lower())
        self.assertNotIn("wasm-pack", result.stderr.lower())
        self.assertIn("--render-webp", result.stderr)
        self.assertIn("scripts/generate_html.py", result.stderr)

    def run_images(self, fail_renderer=False):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            log = root / "commands.jsonl"
            stub = root / "command"
            stub.write_text(
                "#!/usr/bin/env python3\n"
                "import json, os, sys\n"
                "with open(os.environ['JUST_TEST_LOG'], 'a') as output:\n"
                "    output.write(json.dumps(sys.argv[1:]) + '\\n')\n"
                "if os.environ.get('JUST_TEST_FAIL') and 'gpui-spinorama' in sys.argv:\n"
                "    sys.exit(9)\n"
            )
            stub.chmod(0o755)
            target = root / "shared-target"
            generator = target / "release/generate-graph"
            generator.parent.mkdir(parents=True)
            generator.write_bytes(stub.read_bytes())
            generator.chmod(0o755)
            # An existing file must not suppress the image-generation command.
            (root / "images").touch()
            (root / "justfile").write_bytes(JUSTFILE.read_bytes())
            env = dict(os.environ, JUST_TEST_LOG=str(log))
            if fail_renderer:
                env["JUST_TEST_FAIL"] = "1"
            result = subprocess.run(
                [
                    "just", f"CARGO={stub}", f"CARGO_TARGET_DIR={target}",
                    "GPUI_TOOLKIT_DIR=/tmp/toolkit with spaces",
                    "SPEAKER=Topping MA4", "VERSION=asr", "images",
                ],
                cwd=root, env=env, capture_output=True, text=True, check=False,
            )
            commands = [json.loads(line) for line in log.read_text().splitlines()]
            return result, commands

    def test_images_rebuilds_both_tools_before_rendering(self):
        result, commands = self.run_images()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(len(commands), 3)
        workspace, renderer, render = commands
        self.assertEqual(workspace, ["build", "--release", "--workspace"])
        self.assertEqual(renderer[renderer.index("-p") + 1], "gpui-spinorama")
        self.assertEqual(renderer[renderer.index("--manifest-path") + 1],
                         "/tmp/toolkit with spaces/Cargo.toml")
        self.assertIn("--release", renderer)
        self.assertEqual(render[render.index("--speaker") + 1], "Topping MA4")
        self.assertEqual(render[render.index("--mversion") + 1], "asr")
        self.assertEqual(render[render.index("--render-images-bin") + 1],
                         "/tmp/toolkit with spaces/target/release/spinorama-render-images")
        for flag in ["--render-png", "--render-webp", "--force"]:
            self.assertIn(flag, render)

    def test_failed_renderer_build_prevents_image_generation(self):
        result, commands = self.run_images(fail_renderer=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(any("--render-webp" in cmd for cmd in commands))
