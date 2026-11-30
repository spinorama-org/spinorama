#!/usr/bin/env python3
# -*- coding: utf-8 -*-
# A library to display spinorama charts
#
# Copyright (C) 2020-2025 Pierre Aubert pierre(at)spinorama(dot)org
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <https://www.gnu.org/licenses/>.

from contextlib import chdir
import logging
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from mako.lookup import TemplateLookup
from mako.template import Template

import spinorama.constant_paths as cpaths

import generate_html
from generate_html import (
    CACHE_VERSION,
    SITEDEV,
    SITEPROD,
    WEBSITE_JS_FILES,
    adapt_imports,
    copy_if_different,
    get_files,
    get_versions,
)

def test_measurement_pages_follow_graph_origin_directory(tmp_path, monkeypatch):
    monkeypatch.setattr(cpaths, "CPATH_DIST_SPEAKERS", str(tmp_path))
    monkeypatch.setattr(generate_html, "logger", logging.getLogger(__name__), raising=False)
    monkeypatch.setattr(generate_html, "flag_optim", False, raising=False)
    monkeypatch.setattr(generate_html, "find_metadata_file", lambda: ("meta", "eq"))
    monkeypatch.setattr(generate_html, "find_metadata_chunks", lambda: {})
    monkeypatch.setattr(generate_html, "need_update", lambda *_: True)
    template = Template("test page")
    graphs = {
        name: object()
        for name in (
            "CEA2034",
            "Estimated In-Room Response Normalized",
            "Horizontal Directivity",
            "Vertical Directivity",
        )
    }
    for origin in ("SpeakerLab", "Different Vendor"):
        generate_html.generate_measurement(
            {}, {"Test Speaker": {"brand": "Test"}}, "", True, {}, "Test Speaker",
            {}, template, template, origin, {}, "v1", graphs,
        )
        assert (tmp_path / "Test Speaker" / origin / "index_v1.html").is_file()
        for name in graphs:
            assert (tmp_path / "Test Speaker" / origin / "v1" / f"{name}.html").is_file()


def test_headphone_pages_keep_the_selected_measurement_and_its_images(tmp_path, monkeypatch):
    monkeypatch.setattr(cpaths, "CPATH_DIST_HEADPHONES", str(tmp_path))
    name = "Test HP"
    default = tmp_path / name / "ASR"
    alternate = tmp_path / name / "Vendors-Lab #2"
    primary_eq = "asr_eq_autoeq_score"
    secondary = "usb #1"
    for image in (
        default / "asr" / "Frequency Response Compensated.webp",
        default / primary_eq / "Frequency Response.webp",
        alternate / secondary / "Target Deviation.webp",
        alternate / f"{secondary}_eq_autoeq_score" / "Frequency Response.webp",
    ):
        image.parent.mkdir(parents=True, exist_ok=True)
        image.touch()
    metadata = {
        name: {
            "brand": "Test",
            "model": "HP",
            "shape": "over-ear",
            "default_measurement": "asr",
            "measurements": {
                "asr": {"origin": "ASR", "notes": "Default test notes"},
                secondary: {"origin": "Vendors-Lab #2", "notes": "Alternate test notes"},
                "unpublished": {"origin": "Vendors-Lab #2"},
            },
            "eqs": {
                "autoeq_score": {
                    "display_name": "Default-test EQ preset",
                    "filename": "./datas/headphone_eq/Test HP/iir-autoeq-score.txt",
                    "preamp_gain": 0,
                    "peq": [],
                }
            },
        },
    }
    mako = TemplateLookup(directories=[cpaths.CPATH_WEBSITE, cpaths.CPATH_BUILD_WEBSITE])
    versions = get_versions(f"{cpaths.CPATH_SCRIPTS}/update_3rdparties.sh")
    generate_html.generate_headphone_pages(mako, metadata, SITEDEV, versions, "")

    measurements = metadata[name]["measurements"]
    assert measurements["asr"]["public_graphs"] == {
        "reference": ["Frequency Response Compensated"],
        "autoeq_score": ["Frequency Response"],
    }
    assert measurements[secondary]["public_graphs"] == {"reference": ["Target Deviation"]}
    assert measurements["unpublished"]["public_graphs"] == {}

    primary = (default / "index_asr.html").read_text()
    gallery = (alternate / f"index_{secondary}.html").read_text()
    graph = (alternate / secondary / "Target Deviation.html").read_text()
    assert "../Vendors-Lab%20%232/index_usb%20%231.html" in primary
    assert f"{primary_eq}/Frequency%20Response.html" in primary
    assert "Default-test EQ preset" in primary
    assert 'href="../Vendors-Lab%20%232/index_usb%20%231.html" aria-current="page"' in gallery
    assert 'href="../ASR/index_asr.html"' in gallery
    assert "usb%20%231/Target%20Deviation.html" in gallery
    assert "Alternate test notes" in gallery
    assert "Default test notes" not in gallery
    assert "Default-test EQ preset" not in gallery
    assert "index_unpublished" not in gallery
    assert not (alternate / "index_unpublished.html").exists()
    assert not (alternate / f"{secondary}_eq_autoeq_score" / "Frequency Response.html").exists()
    assert 'href="../index_usb%20%231.html"' in graph
    assert 'src="Target%20Deviation.webp"' in graph


class JSImportTests(unittest.TestCase):
    def setUp(self):
        self.versions = get_versions("{}/update_3rdparties.sh".format(cpaths.CPATH_SCRIPTS))
        self.jsfiles = get_files(cpaths.CPATH_WEBSITE, "js")
        self.mini = ".min"

    def test_import_misc(self):
        code = "import { show } from './misc.js';"
        transformed = adapt_imports(code, self.versions, self.jsfiles, self.mini)
        self.assertIn("/js", transformed)

    def test_import_fuse(self):
        code = "import Fuse from 'fuse.js';"
        transformed = adapt_imports(code, self.versions, self.jsfiles, self.mini)
        self.assertIn("/js3rd", transformed)
        self.assertIn(self.versions["FUSE"], transformed)

    def test_unregistered_library_import_is_preserved(self):
        code = "import ExternalLibrary from 'external-library';"
        transformed = adapt_imports(code, self.versions, self.jsfiles, self.mini)
        self.assertEqual(transformed, code)

    def test_import_multi(self):
        code = """
// import Fuse from 'fuse.js';

import {
    urlSite
} from './meta.js';
import {
    getMetadata,
    assignOptions,
    getAllSpeakers,
    getSpeakerData
} from './download.js';
import {
    buildGraphUrl,
    initGraphOptions,
} from './graph_options.js';
        """

        minimized = adapt_imports(code, self.versions, self.jsfiles, self.mini)
        self.assertIn("/js3rd", minimized)
        self.assertIn("/js/download-{}.min.js".format(CACHE_VERSION), minimized)
        self.assertIn("/js/meta-{}.min.js".format(CACHE_VERSION), minimized)
        self.assertIn("/js/graph_options-{}.min.js".format(CACHE_VERSION), minimized)
        self.assertIn(self.versions["FUSE"], minimized)

        transformed = adapt_imports(code, self.versions, self.jsfiles, "")
        self.assertIn("/js3rd", transformed)
        self.assertIn("/js/download-{}.js".format(CACHE_VERSION), transformed)
        self.assertIn("/js/meta-{}.js".format(CACHE_VERSION), transformed)
        self.assertIn("/js/graph_options-{}.js".format(CACHE_VERSION), transformed)
        self.assertIn(self.versions["FUSE"], transformed)

    def test_meta_template_compiles(self):
        template = Template(filename=f"{cpaths.CPATH_WEBSITE}/meta.js")
        rendered = template.render(
            site="https://www.spinorama.org",
            metadata_filename_head="json/metadata.json",
            metadata_filename_chunks='["json/metadata-0.json"]',
            eqdata_filename="json/eqdata.json",
        )

        self.assertIn("startsWith('$' + '{')", rendered)
        self.assertIn('JSON.parse(metadataFilenameChunksValue)', rendered)

    def test_bundled_modules_have_sources(self):
        for module in WEBSITE_JS_FILES:
            self.assertTrue(Path(cpaths.CPATH_WEBSITE, f"{module}.js").is_file(), module)

    def test_copy_if_different_preserves_mtime_for_identical_output(self):
        with tempfile.TemporaryDirectory() as temporary_dir:
            source = Path(temporary_dir) / "source.js"
            destination = Path(temporary_dir) / "destination.js"
            source.write_text("const value = 1;\n", encoding="utf-8")

            self.assertTrue(copy_if_different(str(source), str(destination)))
            stats = destination.stat()
            os.utime(
                destination,
                ns=(stats.st_atime_ns, stats.st_mtime_ns + 1_000_000),
            )
            unchanged_mtime = destination.stat().st_mtime_ns

            self.assertFalse(copy_if_different(str(source), str(destination)))
            self.assertEqual(destination.stat().st_mtime_ns, unchanged_mtime)

            source.write_text("const value = 2;\n", encoding="utf-8")
            self.assertTrue(copy_if_different(str(source), str(destination)))

    def test_cached_bundles_follow_site_changes(self):
        meta_source = Path(cpaths.CPATH_WEBSITE, "meta.js").resolve()
        versions_source = Path(cpaths.CPATH_SCRIPTS, "update_3rdparties.sh").resolve()

        # Exercise the optimized output path without requiring Node/terser in Python tests.
        def copy_minifier_input(command, *, stdout, **kwargs):
            stdout.write(Path(command[-1]).read_text(encoding="utf-8"))
            return subprocess.CompletedProcess(command, 0)

        for optimized in (False, True):
            with self.subTest(optimized=optimized), tempfile.TemporaryDirectory() as temporary_dir:
                root = Path(temporary_dir)
                for directory in ("src/website", "scripts", "build/website", "dist/json"):
                    (root / directory).mkdir(parents=True)
                shutil.copyfile(meta_source, root / "src/website/meta.js")
                shutil.copyfile(versions_source, root / "scripts/update_3rdparties.sh")
                (root / "src/website/misc.js").write_text("export const unchanged = true;\n")
                for name in ("metadata", "metadata-head", "metadata-0000", "eqdata"):
                    (root / "dist/json" / f"{name}.json").write_text("{}")
                for name in (
                    "index.html",
                    "eqs.html",
                    "compare.html",
                    "customization.html",
                    "scores.html",
                    "similar.html",
                    "statistics.html",
                    "robots.txt",
                    "sitemap.xml",
                    "spinorama.css",
                    "manifest.json",
                ):
                    (root / "src/website" / name).write_text("${site}")

                with (
                    chdir(root),
                    patch.multiple(
                        generate_html,
                        flag_dev=True,
                        flag_optim=optimized,
                        skip_speakers=True,
                        site=SITEDEV,
                        logger=logging.getLogger(__name__),
                        WEBSITE_JS_FILES=("meta", "misc"),
                        create=True,
                    ),
                    patch.object(generate_html.subprocess, "run", side_effect=copy_minifier_input),
                ):
                    suffix = ".min" if optimized else ""
                    output = Path(f"dist/js/meta-{CACHE_VERSION}{suffix}.js")
                    static_output = Path(f"dist/js/misc-{CACHE_VERSION}{suffix}.js")
                    static_mtime = None
                    for site in (SITEDEV, SITEPROD, "http://localhost:8888", SITEPROD):
                        generate_html.site = site
                        with self.assertRaises(SystemExit) as exit_status:
                            generate_html.main()
                        self.assertEqual(exit_status.exception.code, 0)
                        self.assertIn(f"export const urlSite = '{site}' + '/';", output.read_text())
                        if static_mtime is None:
                            static_mtime = static_output.stat().st_mtime_ns
                        self.assertEqual(static_output.stat().st_mtime_ns, static_mtime)

                    unchanged_mtime = output.stat().st_mtime_ns
                    with self.assertRaises(SystemExit) as exit_status:
                        generate_html.main()
                    self.assertEqual(exit_status.exception.code, 0)
                    self.assertEqual(output.stat().st_mtime_ns, unchanged_mtime)


if __name__ == "__main__":
    unittest.main()


def test_obsolete_bundles_are_pruned_only_after_all_html_references_disappear(tmp_path):
    scripts = tmp_path / "js"
    scripts.mkdir()
    (tmp_path / "index.html").write_text('<script src="/js/meta-v8.min.js"></script>')
    (tmp_path / "legacy.html").write_text('<script src="/js/search-v6.min.js"></script>')
    for name in ["meta-v8.min.js", "meta-v7.min.js", "search-v7.min.js",
                 "search-v6.min.js", "meta-v6.min.js", "external-v7.min.js"]:
        (scripts / name).write_text("synthetic")
    removed = generate_html.prune_obsolete_js(str(tmp_path), "v8")
    assert sorted(Path(path).name for path in removed) == ["meta-v7.min.js", "search-v7.min.js"]
    assert (scripts / "meta-v8.min.js").exists()
    assert (scripts / "meta-v6.min.js").exists(), "Retain dependencies of any referenced bundle version"
    assert (scripts / "external-v7.min.js").exists(), "Do not delete assets outside the generated module list"


def test_required_speaker_render_failure_is_fatal(monkeypatch):
    def fail_render(*args):
        raise KeyError("synthetic required output")

    monkeypatch.setattr(generate_html, "generate_measurement", fail_render)
    with unittest.TestCase().assertRaises(KeyError):
        generate_html.generate_speaker(
            {}, {}, "", False, {}, "Synthetic", {"Lab": {"v1": {}}}, None, None
        )
