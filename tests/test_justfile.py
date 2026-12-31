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
        self.assertIn("GENERATE_GRAPH_BIN", result.stderr)
        self.assertNotIn("--render-webp", result.stderr)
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
                "if os.environ.get('JUST_TEST_FAIL') and 'spinorama-render-images' in sys.argv:\n"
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
                    "SPEAKER=Topping MA4", "VERSION=asr", "images",
                ],
                cwd=root, env=env, capture_output=True, text=True, check=False,
            )
            commands = [json.loads(line) for line in log.read_text().splitlines()]
            return result, commands, target

    def test_images_rebuilds_both_tools_before_rendering(self):
        result, commands, target = self.run_images()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(len(commands), 3)
        workspace, renderer, render = commands
        self.assertEqual(workspace, ["build", "--release", "--workspace"])
        self.assertEqual(renderer[renderer.index("-p") + 1], "spinorama-native-ui")
        self.assertEqual(renderer[renderer.index("--bin") + 1], "spinorama-render-images")
        self.assertNotIn("--manifest-path", renderer)
        self.assertIn("--release", renderer)
        self.assertEqual(render[render.index("--speaker") + 1], "Topping MA4")
        self.assertEqual(render[render.index("--mversion") + 1], "asr")
        self.assertEqual(render[render.index("--render-images-bin") + 1],
                         str(target / "release/spinorama-render-images"))
        for flag in ["--render-png", "--render-webp", "--force"]:
            self.assertIn(flag, render)

    def test_failed_renderer_build_prevents_image_generation(self):
        result, commands, _ = self.run_images(fail_renderer=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(any("--render-webp" in cmd for cmd in commands))


class DependencyChainTests(unittest.TestCase):
    def make_workspace(self, root, *, with_node_modules=True, with_speaker_plots=False):
        log = root / "commands.jsonl"
        stub = root / "bin/stub"
        stub.parent.mkdir(parents=True, exist_ok=True)
        stub.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, pathlib, sys\n"
            "entry = [pathlib.Path(sys.argv[0]).name, *sys.argv[1:]]\n"
            "with open(os.environ['JUST_TEST_LOG'], 'a') as output:\n"
            "    output.write(json.dumps(entry) + '\\n')\n"
            "if entry[0] == 'npm' and entry[1:2] == ['ci']:\n"
            "    pathlib.Path('node_modules').mkdir(exist_ok=True)\n"
            "if entry[0] == 'python' and any('generate_html.py' in arg for arg in entry[1:]):\n"
            "    pathlib.Path('dist').mkdir(exist_ok=True)\n"
            "    pathlib.Path('dist/index.html').write_text('ok')\n"
        )
        stub.chmod(0o755)
        target = root / "target"
        for name in ("generate-graph", "generate-meta", "generate-headphone-meta", "spinorama-api"):
            binary = target / "release" / name
            binary.parent.mkdir(parents=True, exist_ok=True)
            binary.write_bytes(stub.read_bytes())
            binary.chmod(0o755)
        for tool in ("cargo", "npm", "python"):
            path = root / "bin" / tool
            path.write_bytes(stub.read_bytes())
            path.chmod(0o755)
        for script in ("update_pictures.sh", "update_3rdparties.sh", "update_brands.sh"):
            path = root / "scripts" / script
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(
                f'#!/bin/sh\n{root / "bin/python"} {script} "$@"\n'
            )
            path.chmod(0o755)
        if with_node_modules:
            (root / "node_modules").mkdir()
        if with_speaker_plots:
            (root / "dist/speakers").mkdir(parents=True)
        (root / "Justfile").write_bytes(JUSTFILE.read_bytes())
        env = dict(
            os.environ,
            JUST_TEST_LOG=str(log),
            CARGO=str(root / "bin/cargo"),
            NPM=str(root / "bin/npm"),
            PYTHON=str(root / "bin/python"),
            CARGO_TARGET_DIR=str(target),
        )
        return log, env

    def run_recipe(self, recipe, *, with_node_modules=True, with_speaker_plots=False, prebuilt_dist=False):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            log, env = self.make_workspace(
                root,
                with_node_modules=with_node_modules,
                with_speaker_plots=with_speaker_plots,
            )
            if prebuilt_dist:
                (root / "dist").mkdir(parents=True, exist_ok=True)
                (root / "dist/index.html").write_text("existing")
            result = subprocess.run(
                ["just", recipe],
                cwd=root,
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            commands = (
                [json.loads(line) for line in log.read_text().splitlines()]
                if log.exists()
                else []
            )
            return result, commands

    def test_build_runs_all_prerequisites_in_order(self):
        result, commands = self.run_recipe("build", with_node_modules=False, with_speaker_plots=False)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        steps = [cmd[0] if cmd[0] != "python" else cmd[1] for cmd in commands]
        self.assertEqual(
            steps,
            [
                "update_pictures.sh",
                "npm",
                "update_3rdparties.sh",
                "cargo",
                "generate-meta",
                "generate-headphone-meta",
                "scripts/svg2symbols.py",
                "update_brands.sh",
                "scripts/update_reviewers.py",
                "scripts/generate_html.py",
            ],
        )
        meta_cmd = next(cmd for cmd in commands if cmd[0] == "generate-meta")
        self.assertNotIn("--public-plot-dir", meta_cmd)

    def test_metadata_indexes_public_plots_when_dist_speakers_exists(self):
        result, commands = self.run_recipe("metadata", with_speaker_plots=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        meta_cmd = next(cmd for cmd in commands if cmd[0] == "generate-meta")
        self.assertEqual(meta_cmd[meta_cmd.index("--public-plot-dir") + 1], "dist/speakers")
        self.assertEqual(
            meta_cmd[meta_cmd.index("--private-output-dir") + 1], "dist-private/json"
        )

    def test_all_build_variants_depend_on_website_prerequisites(self):
        for recipe in ("build", "build-dev", "build-dev-full", "build-dev-site"):
            result = subprocess.run(
                ["just", "--dry-run", recipe],
                cwd=JUSTFILE.parent,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(result.returncode, 0, f"{recipe}: {result.stderr}")
            for expected in (
                "scripts/update_pictures.sh",
                "scripts/update_3rdparties.sh",
                "GENERATE_META_BIN",
                "GENERATE_HEADPHONE_META_BIN",
                "scripts/svg2symbols.py",
                "scripts/update_brands.sh",
                "scripts/update_reviewers.py",
                "scripts/generate_html.py",
            ):
                self.assertIn(expected, result.stderr, f"{recipe} missing {expected}")

    def test_images_dev_depends_on_metadata_and_renderer(self):
        result = subprocess.run(
            ["just", "--dry-run", "images-dev"],
            cwd=JUSTFILE.parent,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("GENERATE_META_BIN", result.stderr)
        self.assertIn("spinorama-render-images", result.stderr)
        self.assertIn("scripts/generate_dev_graphs.mjs", result.stderr)
        self.assertLess(
            result.stderr.index("GENERATE_META_BIN"),
            result.stderr.index("scripts/generate_dev_graphs.mjs"),
        )

    def test_serve_builds_dev_when_dist_missing_and_reuses_existing_dist(self):
        result_missing, commands_missing = self.run_recipe("serve", prebuilt_dist=False)
        self.assertEqual(result_missing.returncode, 0, result_missing.stdout + result_missing.stderr)
        self.assertTrue(
            any("scripts/generate_html.py" in cmd for cmd in commands_missing),
            commands_missing,
        )
        self.assertTrue(
            any("debug_server.py" in arg for arg in commands_missing[-1]),
            commands_missing[-1],
        )

        result_present, commands_present = self.run_recipe("serve", prebuilt_dist=True)
        self.assertEqual(result_present.returncode, 0, result_present.stdout + result_present.stderr)
        self.assertFalse(
            any("scripts/generate_html.py" in cmd for cmd in commands_present),
            commands_present,
        )
        self.assertEqual(len(commands_present), 1)
        self.assertTrue(any("debug_server.py" in arg for arg in commands_present[0]))

    def test_release_and_update_recipes_dry_run_cleanly(self):
        for recipe in (
            "release-keys-check",
            "release-check",
            "updates-init-key",
            "updates-sign",
            "updates-verify",
            "verify-updates-live",
            "native-ui-macos-release",
            "release-native-local",
            "deploy-updates-dev",
            "deploy-updates-prod",
            "deploy-wasm-dev",
            "deploy-wasm-prod",
            "deploy-all-dev",
            "deploy-all-prod",
            "release-dev",
            "release-prod",
        ):
            result = subprocess.run(
                ["just", "--dry-run", recipe],
                cwd=JUSTFILE.parent,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(result.returncode, 0, f"{recipe}: {result.stderr}")

        dev_plan = subprocess.run(
            ["just", "--dry-run", "release-dev"],
            cwd=JUSTFILE.parent,
            capture_output=True,
            text=True,
            check=True,
        ).stderr
        for expected in (
            "scripts/generate_updates_manifest.py",
            "scripts/update_dev.sh",
            "scripts/deploy_binaries.sh dev",
            "DEV_WEB_TARGET/updates.json",
            "verify-updates-live",
        ):
            self.assertIn(expected, dev_plan)

        prod_plan = subprocess.run(
            ["just", "--dry-run", "release-prod"],
            cwd=JUSTFILE.parent,
            capture_output=True,
            text=True,
            check=True,
        ).stderr
        for expected in (
            "scripts/sync_version.py --check",
            "scripts/generate_updates_manifest.py",
            "scripts/update_prod_ovh.sh",
            "scripts/deploy_binaries.sh prod",
            "PROD_WEB_TARGET/app/",
            "PROD_WEB_TARGET/updates.json",
            "verify-updates-live",
        ):
            self.assertIn(expected, prod_plan)
