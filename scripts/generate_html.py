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

from glob import glob
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
from urllib.parse import quote

import argparse

from mako.lookup import TemplateLookup
from check_public_dist import (
    CATALOGUE_MANIFEST,
    HEADPHONE_GRAPH_NAMES,
    native_catalogue_manifest,
    write_app_associations,
    write_updates_manifest,
)
from update_reviewers import reviewer_options

from datas.speaker import speakers_info as extradata
from generate_common import (
    args2level,
    get_custom_logger,
    find_metadata_file,
    find_metadata_chunks,
    public_only,
    sort_metadata_per_score,
    sort_metadata_per_date,
)

import spinorama.constant_paths as cpaths
from spinorama.misc import need_update, sanitize_filename, write_if_different


def find_original_speaker_name(sanitized_name):
    """Find original speaker name from metadata given a sanitized filesystem name."""
    for speaker_name in extradata:
        if sanitize_filename(speaker_name) == sanitized_name:
            return speaker_name
    return None


SITEPROD = "https://measurements.spinorama.org"
SITEDEV = "https://dev.spinorama.org"
CACHE_VERSION = "v50"


def get_files(dir: str, ext: str) -> list[str]:
    """return a list of files matching the extension in a directory, results are stripped of paths and extensions"""
    files = []
    filenames = glob("{}/*.{}".format(dir, ext))
    for filename in filenames:
        if not os.path.isfile(filename):
            continue
        files.append(os.path.basename(filename).split(".")[-2])
    return files


WEBSITE_JS_FILES = (
    "compare",
    "comparison_images",
    "customization",
    "download",
    "error",
    "eqs",
    "eq_comparison_modal",
    "graph_options",
    "graph_preferences",
    "wasm_redirect",
    "index",
    "meta",
    "misc",
    "onload",
    "pagination",
    "plot-labels",
    "scores",
    "search",
    "similar",
    "statistics",
    "tabs",
    "theme",
    "headphone_index",
    "headphone_eqs",
    "headphone_scores",
)


def prune_obsolete_js(dist_dir: str, cache_version: str) -> list[str]:
    """Remove old owned bundle versions unused by any generated HTML page."""
    used_versions = {cache_version}
    reference = re.compile(rb"(?:/|\b)js/[\w-]+-(v[0-9]+)(?:\.min)?\.js")
    for directory, _, files in os.walk(dist_dir):
        for name in files:
            if name.endswith(".html"):
                with open(os.path.join(directory, name), "rb") as source:
                    used_versions.update(match.decode() for match in reference.findall(source.read()))
    removed = []
    for path in glob(os.path.join(dist_dir, "js", "*.js")):
        match = re.fullmatch(r"(.+)-(v[0-9]+)(?:\.min)?\.js", os.path.basename(path))
        if match and match[1] in WEBSITE_JS_FILES and match[2] not in used_versions:
            os.remove(path)
            removed.append(path)
    return sorted(removed)


def get_versions(filename: str) -> dict[str, str]:
    """get the current versions for some js libraries"""
    versions = {}
    with open(filename, "r") as fd:
        lines = fd.readlines()
        for line in lines:
            tokens = line[:-1].split("=")
            if len(tokens) != 2:
                continue
            if not (tokens[0].isalpha() and tokens[0].isupper()):
                continue
            numbers = tokens[1].split(".")
            if not (
                len(numbers) == 3
                and numbers[0].isdigit()
                and numbers[1].isdigit()
                and numbers[2].isdigit()
            ):
                continue
            versions[tokens[0]] = tokens[1]
    versions["CACHE"] = CACHE_VERSION
    # usefull when debugging FUSE itself, waiting for patches to be included post 7.0.0
    # versions["FUSE"] += '-pa2'
    # print(versions)
    return versions


def files_are_equal(first: str, second: str, chunk_size: int = 1024 * 1024) -> bool:
    """Compare file contents without relying on ``filecmp``'s stat cache."""
    if os.path.getsize(first) != os.path.getsize(second):
        return False
    with open(first, "rb") as first_file, open(second, "rb") as second_file:
        while first_chunk := first_file.read(chunk_size):
            if first_chunk != second_file.read(chunk_size):
                return False
        return second_file.read(1) == b""


def copy_if_different(source: str, destination: str) -> bool:
    """Copy a generated asset without changing its mtime when unchanged."""
    if os.path.isfile(destination) and files_are_equal(source, destination):
        return False
    os.makedirs(os.path.dirname(destination), mode=0o755, exist_ok=True)
    shutil.copyfile(source, destination)
    return True


def measurement_license(speaker_name: str, version: str, output_dir: str):
    """Publish the selected measurement's own license, if present."""
    directory = os.path.join(cpaths.CPATH_DATAS_SPEAKERS, sanitize_filename(speaker_name), version)
    if not os.path.isdir(directory):
        return None, directory, None
    preferred = {"license", "license.txt", "license.md", "licence", "licence.txt", "licence.md"}
    names = preferred | {"read license agreement.txt"}
    candidates = sorted(
        (name for name in os.listdir(directory) if name.lower() in names),
        key=lambda name: (name.lower() not in preferred, name.lower()),
    )
    if not candidates:
        return None, directory, None
    source = os.path.join(directory, candidates[0])
    if not os.path.isfile(source):
        return None, directory, None
    with open(source, "r", encoding="utf-8", errors="replace") as fd:
        text = fd.read()
    match = re.search(
        r"https?://(?:www\.)?creativecommons\.org/licenses/(by(?:-nc)?(?:-sa|-nd)?)/(\d+(?:\.\d+)?)/?",
        text,
        re.IGNORECASE,
    )
    label = f"CC {match.group(1).upper()} {match.group(2)}" if match else "View license"
    destination = os.path.join(output_dir, version, "measurement-license.txt")
    copy_if_different(source, destination)
    info = {"label": label, "url": f"{quote(version, safe='')}/measurement-license.txt"}
    return info, directory, source


def adapt_imports(jscode, versions: dict[str, str], js_files: list[str], mini: str):
    """ " replace import statements

    The source code is compatible with node / vite / vitess.
    The production code need to be browser compatible.

    Local js files go to /js and libraries go to /js3rd.

    This is very very basic.
    """
    replacements = [
        (" from 'fuse.js';", " from '/js3rd/fuse-{}.min.mjs';".format(versions["FUSE"])),
        (
            " from 'handlebars.js';",
            " from '/js3rd/handlebars-{}.min.js';".format(versions["HANDLEBARS"]),
        ),
    ]
    re_replacements = [
        (
            r"}} from '\.\/({})\.js';".format("|".join(js_files)),
            r"}} from '/js/\1-{}{}.js';".format(CACHE_VERSION, mini),
        ),
    ]
    code = jscode
    for str_from, str_to in replacements:
        code = code.replace(str_from, str_to)
    for re_from, re_to in re_replacements:
        code = re.sub(re_from, re_to, code)

    return code


FREQ_FILTER = [
    "CEA2034",
    "CEA2034 Normalized",
    "On Axis",
    "Group Delay",
    "Early Reflections",
    "Estimated In-Room Response",
    "Estimated In-Room Response Normalized",
    "Horizontal Reflections",
    "Vertical Reflections",
    "Horizontal Directivity",
    "Vertical Directivity",
    "SPL Horizontal",
    "SPL Vertical",
    "SPL Horizontal Normalized",
    "SPL Vertical Normalized",
]

CONTOUR_FILTER = [
    "SPL Horizontal Contour",
    "SPL Vertical Contour",
    "SPL Horizontal Contour Normalized",
    "SPL Vertical Contour Normalized",
    "SPL Horizontal Contour 3D",
    "SPL Vertical Contour 3D",
    "SPL Horizontal Contour Normalized 3D",
    "SPL Vertical Contour Normalized 3D",
    "SPL Horizontal Globe",
    "SPL Vertical Globe",
    "SPL Horizontal Globe Normalized",
    "SPL Vertical Globe Normalized",
]

RADAR_FILTER = [
    "SPL Horizontal Radar",
    "SPL Vertical Radar",
]


def prune_nonpublic_speaker_files(meta, catalogue=None):
    """Delete public artefacts of measurements absent from ``meta``.

    Builds are incremental and deploys never delete speaker images,
    so without this step the pages and pictures of a measurement
    that became licence-restricted would stay on the public site
    forever. Only positively identified catalogue speakers are
    touched; anything else under ``dist/speakers`` is left alone.
    Returns the removed paths.
    """
    if catalogue is None:
        catalogue = extradata
    root = cpaths.CPATH_DIST_SPEAKERS
    removed = []
    if not os.path.isdir(root):
        return removed
    for sanitized in sorted(os.listdir(root)):
        speaker_dir = os.path.join(root, sanitized)
        if not os.path.isdir(speaker_dir) or sanitized in (
            "score",
            "assets",
            "stats",
            "compare",
            "logos",
            "pictures",
        ):
            continue
        name = next(
            (c for c in catalogue if sanitize_filename(c) == sanitized), None
        )
        if name is None and sanitized in meta:
            name = sanitized
        if name is None:
            continue
        if name not in meta:
            # No public measurement at all: nothing may remain.
            shutil.rmtree(speaker_dir)
            removed.append(speaker_dir)
            continue
        public_versions = set(meta[name].get("measurements", {}))
        for origin in sorted(os.listdir(speaker_dir)):
            origin_dir = os.path.join(speaker_dir, origin)
            if not os.path.isdir(origin_dir):
                continue
            kept_version = False
            for entry in sorted(os.listdir(origin_dir)):
                path = os.path.join(origin_dir, entry)
                if os.path.isdir(path):
                    if entry.removesuffix("_eq") in public_versions:
                        kept_version = True
                    else:
                        shutil.rmtree(path)
                        removed.append(path)
                elif entry.startswith("index_") and entry.endswith(".html"):
                    version = entry[len("index_") : -len(".html")].removesuffix("_eq")
                    if version not in public_versions:
                        os.remove(path)
                        removed.append(path)
            if not kept_version:
                # Includes origin-level derived files (filters_*).
                shutil.rmtree(origin_dir)
                removed.append(origin_dir)
    return removed


def generate_measurement(
    dataframe,
    meta,
    site,
    use_search,
    versions,
    speaker_name,
    origins,
    speaker_html,
    graph_html,
    origin,
    measurements,
    key,
    dfs,
):
    logger.debug("generate %s %s %s", speaker_name, origin, key)
    freq = {k: dfs[k] for k in FREQ_FILTER if k in dfs}
    contour = {k: dfs[k] for k in CONTOUR_FILTER if k in dfs}
    radar = {k: dfs[k] for k in RADAR_FILTER if k in dfs}
    # eq
    eq = None
    if key != "default_eq":
        eq_filter = [
            "ref_vs_eq",
        ]
        # TODO
        eq = {k: dfs[k] for k in eq_filter if k in dfs}
    # get index.html filename
    # `origin` is the directory discovered under dist/speakers. Vendor
    # prefixes have already been removed by graph generation.
    dirname = os.path.join(cpaths.CPATH_DIST_SPEAKERS, sanitize_filename(speaker_name), origin)
    index_name = "{0}/index_{1}.html".format(dirname, key)
    spider_filename = "{}/{}/spider.webp".format(
        cpaths.CPATH_DIST_SPEAKERS, sanitize_filename(speaker_name)
    )
    spider_private_json = "{}/{}/spider.json".format(
        cpaths.CPATH_PRIVATE_SPEAKERS, sanitize_filename(speaker_name)
    )

    # ensure directory exists
    os.makedirs(os.path.dirname(index_name), mode=0o755, exist_ok=True)

    measurement_versions = meta.get(speaker_name, {}).get("measurements", {})
    source_version = key
    if source_version not in measurement_versions and source_version.endswith("_eq"):
        source_version = source_version[:-3]
    license_info, measurement_dir, license_source = measurement_license(
        speaker_name, source_version, dirname
    )

    meta_file, eq_file = find_metadata_file()
    index_deps = [
        "./scripts/generate_html.py",
        "./src/website/speaker.html",
        "./src/website/tabs_header.html",
        "./src/website/speaker_desc.html",
        "./src/website/nav_simple.html",
        "./src/website/nav_menu.html",
        "./src/website/banner.html",
        "./src/website/utils.py",
        "./datas/speaker.py",
        measurement_dir,
        *([license_source] if license_source else []),
        meta_file,
        eq_file,
        *find_metadata_chunks().values(),
        *glob("./src/website/*.js"),
    ]
    if need_update(index_name, index_deps):
        logger.info("Writing %s for %s", index_name, speaker_name)
        speaker_content = speaker_html.render(
            speaker=speaker_name,
            g_freq=freq,
            g_contour=contour,
            g_radar=radar,
            g_key=key,
            g_eq=eq,
            has_eq_graphs=bool(measurements.get(key.removesuffix("_eq") + "_eq")),
            has_spider=os.path.isfile(spider_private_json) or os.path.isfile(spider_filename),
            meta=meta,
            origin=origin,
            site=site,
            use_search=use_search,
            min=".min" if flag_optim else "",
            versions=versions,
            measurement_license=license_info,
        )
        write_if_different(speaker_content, index_name, force=True)

    # write a small file per graph to render the json generated by Vega
    for kind in [freq, contour, radar]:
        for graph_name in kind:
            graph_filename = "{0}/{1}/{2}.html".format(dirname, key, graph_name)
            graph_deps = [
                "./scripts/generate_html.py",
                "./src/website/graph.html",
                "./src/website/head.html",
                *glob("./src/website/*.js"),
                "./src/website/nav_simple.html",
                "./src/website/nav_menu.html",
                "./src/website/banner.html",
                "./src/website/utils.py",
                *glob(
                    "./datas/measurements/{}/{}/*.*".format(sanitize_filename(speaker_name), key)
                ),
                *glob("./src/spinorama/*.py"),
            ]
            if need_update(graph_filename, graph_deps):
                logger.info("Writing %s/%s for %s", key, graph_filename, speaker_name)
                graph_content = graph_html.render(
                    speaker=speaker_name,
                    graph=graph_name,
                    has_group_delay="Group Delay" in freq,
                    public_api=measurement_versions.get(source_version, {}).get(
                        "public_api", True
                    ),
                    meta=meta,
                    site=site,
                    min=".min" if flag_optim else "",
                    versions=versions,
                )
                os.makedirs(os.path.dirname(graph_filename), mode=0o755, exist_ok=True)
                write_if_different(graph_content, graph_filename, force=True)


def generate_speaker(
    dataframe,
    meta,
    site,
    use_search,
    versions,
    speaker_name,
    origins,
    speaker_html,
    graph_html,
):
    for origin, measurements in origins.items():
        for key, dfs in measurements.items():
            try:
                # print('DEBUG: '+speaker_name+' origin='+origin+' version='+key)
                generate_measurement(
                    dataframe,
                    meta,
                    site,
                    use_search,
                    versions,
                    speaker_name,
                    origins,
                    speaker_html,
                    graph_html,
                    origin,
                    measurements,
                    key,
                    dfs,
                )
            except KeyError as key_error:
                print(
                    "generate_speaker: a file per speaker for {} failed with {}".format(
                        speaker_name, key_error
                    )
                )
                print("Regenerate graph payloads and metadata with:")
                print(
                    f'just SPEAKER="{speaker_name}" graphs'
                )
                print("./target/release/generate-meta --metadata-dir datas/measurements")
                raise


def generate_speakers(mako, dataframe, meta, site, use_search, versions):
    """For each speaker, generates a set of HTML files driven by templates"""
    speaker_html = mako.get_template("speaker.html")
    graph_html = mako.get_template("graph.html")
    for speaker_name, origins in dataframe.items():
        logger.debug("html generation for speaker_name %s", speaker_name)
        if speaker_name in extradata and extradata[speaker_name].get("skip", False):
            logger.debug("skipping %s", speaker_name)
            continue
        generate_speaker(
            dataframe,
            meta,
            site,
            use_search,
            versions,
            speaker_name,
            origins,
            speaker_html,
            graph_html,
        )

    return 0


def generate_headphone_pages(mako, meta, site, versions, min_suffix):
    """Render the headphone pages and record their public graphs in metadata."""
    gallery = mako.get_template("headphone.html")
    graph = mako.get_template("graph.html")
    root = Path(cpaths.CPATH_DIST_HEADPHONES)
    private_root = Path(cpaths.CPATH_PRIVATE_HEADPHONES)

    for name, headphone in meta.items():
        if headphone.get("skip"):
            continue
        default = headphone.get("default_measurement", "asr")
        measurements = headphone.get("measurements") or {default: {"origin": "ASR"}}
        available = {}
        for version, measurement in measurements.items():
            measurement["public_graphs"] = {}
            origin = measurement.get("origin", "ASR")
            directory = root / name / origin / version
            private_dir = private_root / name / origin / version
            images = [
                label for label in HEADPHONE_GRAPH_NAMES["reference"]
                if (private_dir / f"{label}.json").is_file()
                or (directory / f"{label}.webp").is_file()
            ]
            if images:
                available[version] = (origin, images)

        links = {
            version: (origin, f"../{quote(origin, safe='')}/index_{quote(version, safe='')}.html")
            for version, (origin, _) in available.items()
        }
        for version, (origin, images) in available.items():
            directory = root / name / origin
            private_origin_dir = private_root / name / origin
            eq_graphs = {}
            if version == default:
                for eq in ("autoeq_flat", "autoeq_score"):
                    variant = f"{version}_eq_{eq}"
                    eq_graphs[eq] = (
                        variant,
                        [
                            label for label in HEADPHONE_GRAPH_NAMES[eq]
                            if (private_origin_dir / variant / f"{label}.json").is_file()
                            or (directory / variant / f"{label}.webp").is_file()
                        ],
                    )
            flat_key, flat = eq_graphs.get("autoeq_flat", (None, []))
            score_key, score = eq_graphs.get("autoeq_score", (None, []))
            content = gallery.render(
                headphone=name,
                g_freq=images,
                g_key=version,
                meta=meta,
                origin=origin,
                measurement_links=links,
                default_measurement=default,
                has_eq_flat=bool(flat),
                has_eq_score=bool(score),
                eq_flat_key=flat_key,
                eq_score_key=score_key,
                g_eq_flat=flat,
                g_eq_score=score,
                site=site,
                use_search=False,
                min=min_suffix,
                versions=versions,
            )
            index = f"index_{version}.html"
            write_if_different(content, str(directory / index), force=False)
            measurement_link = (f"../{quote(index, safe='')}", origin.removeprefix("Vendors-"), version)
            for view, (variant, graph_names) in (("reference", (version, images)), *eq_graphs.items()):
                for label in graph_names:
                    content = graph.render(
                        speaker=name,
                        graph=label,
                        public_api=measurements[version].get("public_api", True),
                        measurement_link=measurement_link,
                        meta=meta,
                        site=site,
                        min=min_suffix,
                        versions=versions,
                    )
                    write_if_different(content, str(directory / variant / f"{label}.html"), force=False)
                if graph_names:
                    measurements[version]["public_graphs"][view] = graph_names


def main():
    # create some directories
    for dir in (
        cpaths.CPATH_DIST,
        cpaths.CPATH_DIST_JS,
        cpaths.CPATH_DIST_JS3RD,
        cpaths.CPATH_DIST_JSON,
        cpaths.CPATH_DIST_CSS,
    ):
        os.makedirs(dir, mode=0o755, exist_ok=True)

    # load all metadata from generated json file
    metadata_json_filename, eqdata_json_filename = find_metadata_file()
    metadata_json_chunks = find_metadata_chunks()
    for radical, json_check in (
        ("metadata", metadata_json_filename),
        ("eqdata", eqdata_json_filename),
    ):
        if json_check is None:
            logger.error(
                "Cannot find %s, you should run ./scripts/generate_meta.py again!", radical
            )
            sys.exit(1)

    meta = None
    with open(metadata_json_filename, "r") as f:
        meta = json.load(f)

    with open(eqdata_json_filename, "r") as f:
        meta_eqs = json.load(f)
        for k, v in meta_eqs.items():
            if "eqs" in v and k in meta:
                meta[k]["eqs"] = v["eqs"]

    # Licence-restricted measurements never appear on the public site.
    meta = public_only(meta)

    # Keep the filter in sync when building without just update-website.
    os.makedirs(cpaths.CPATH_BUILD_WEBSITE, exist_ok=True)
    write_if_different(
        "\n".join(reviewer_options(meta)) + "\n",
        os.path.join(cpaths.CPATH_BUILD_WEBSITE, "reviewers.html"),
    )

    # load versions for various css and js files
    versions = get_versions("{}/update_3rdparties.sh".format(cpaths.CPATH_SCRIPTS))

    # get a list of js files
    jsfiles = get_files(cpaths.CPATH_WEBSITE, "js")

    # Remove stale public artefacts of non-public measurements first,
    # so the scan below (and the deployed tree) cannot resurrect them.
    pruned = prune_nonpublic_speaker_files(meta)
    if pruned:
        logger.info("Pruned %d non-public speaker artefact paths", len(pruned))

    # only build a dictionnary will all graphs
    main_df = {}
    for scan_root in (cpaths.CPATH_PRIVATE_SPEAKERS, cpaths.CPATH_DIST_SPEAKERS):
        speakers = glob("{}/*".format(scan_root))
        for speaker in speakers:
            if not os.path.isdir(speaker):
                continue
            # humm annoying
            speaker_name = speaker.replace(scan_root + "/", "")
            if speaker_name in ("score", "assets", "stats", "compare", "logos", "pictures"):
                continue
            # Map sanitized filesystem name back to original metadata name
            original_name = find_original_speaker_name(speaker_name)
            if original_name is not None:
                speaker_name = original_name
            main_df.setdefault(speaker_name, {})
            origins = glob(speaker + "/*")
            for origin in origins:
                if not os.path.isdir(origin):
                    continue
                origin_name = os.path.basename(origin)
                main_df[speaker_name].setdefault(origin_name, {})
                defaults = glob(origin + "/*")
                for default in defaults:
                    if not os.path.isdir(default):
                        continue
                    default_name = os.path.basename(default)
                    if default_name == "filters":
                        continue
                    main_df[speaker_name][origin_name].setdefault(default_name, {})
                    graphs = glob(default + "/*.webp") + glob(default + "/*.json")
                    for graph in graphs:
                        g = os.path.splitext(os.path.basename(graph))[0]
                        main_df[speaker_name][origin_name][default_name][g] = {}

    # Never generate pages for measurements missing from the public
    # catalogue: stale graph directories of restricted measurements
    # must not resurrect them on the site.
    for speaker_name in list(main_df):
        public_versions = set(meta.get(speaker_name, {}).get("measurements", {}))
        for origin_name in list(main_df[speaker_name]):
            for default_name in list(main_df[speaker_name][origin_name]):
                base = default_name.removesuffix("_eq")
                if base not in public_versions:
                    del main_df[speaker_name][origin_name][default_name]
            if not main_df[speaker_name][origin_name]:
                del main_df[speaker_name][origin_name]
        if not main_df[speaker_name]:
            del main_df[speaker_name]

    # configure Mako
    mako_templates = TemplateLookup(
        directories=[cpaths.CPATH_WEBSITE, cpaths.CPATH_BUILD_WEBSITE],
        module_directory=cpaths.CPATH_BUILD_MAKO,
    )

    # write index.html
    logger.info("Write index.html")
    index_html = mako_templates.get_template("index.html")
    meta_sorted_date = sort_metadata_per_date(meta)

    try:
        html_content = index_html.render(
            df=main_df,
            meta=meta_sorted_date,
            site=site,
            use_search=True,
            min=".min" if flag_optim else "",
            versions=versions,
        )
        html_filename = f"{cpaths.CPATH_DIST}/index.html"
        write_if_different(html_content, html_filename, force=False)
    except KeyError as key_error:
        print("Generating index.html failed with {}".format(key_error))
        sys.exit(1)

    # write eqs.html
    logger.info("Write eqs.html")
    eqs_html = mako_templates.get_template("eqs.html")

    try:
        eqs_content = eqs_html.render(
            df=main_df,
            meta=meta_sorted_date,
            site=site,
            use_search=True,
            min=".min" if flag_optim else "",
            versions=versions,
        )
        eqs_filename = f"{cpaths.CPATH_DIST}/eqs.html"
        if isinstance(eqs_content, str):
            write_if_different(eqs_content, eqs_filename, force=False)
        else:
            print("Generating eqs.html failed, template generation failed")
            sys.exit(1)
    except KeyError as key_error:
        print("Generating eqs.html failed with {}".format(key_error))
        sys.exit(1)

    # write various html files
    meta_sorted_score = sort_metadata_per_score(meta)
    try:
        for item in (
            "compare",
            "customization",
            "scores",
            "similar",
            "statistics",
        ):
            item_name = "{0}.html".format(item)
            logger.info("Write %s", item_name)
            item_html = mako_templates.get_template(item_name)
            use_search = False
            if item in ("scores", "similar"):
                use_search = True
            item_content = item_html.render(
                df=main_df,
                meta=meta_sorted_score,
                site=site,
                use_search=use_search,
                min=".min" if flag_optim else "",
                versions=versions,
            )
            item_filename = cpaths.CPATH_DIST + "/" + item_name
            write_if_different(item_content, item_filename, force=False)

        # Write portal page (dist/portal/index.html) and its assets,
        # plus the measurements subdomain sunset & app-download landing page.
        portal_src_dir = Path(cpaths.CPATH_WEBSITE) / "portal"
        portal_dst_dir = Path(cpaths.CPATH_DIST) / "portal"
        portal_dst_dir.mkdir(parents=True, exist_ok=True)
        if portal_src_dir.is_dir():
            for asset in portal_src_dir.iterdir():
                if asset.is_file():
                    shutil.copy2(asset, portal_dst_dir / asset.name)
        portal_html = mako_templates.get_template("portal.html")
        write_if_different(
            portal_html.render(site=site, is_dev=flag_dev, versions=versions),
            str(portal_dst_dir / "index.html"),
            force=False,
        )
        measurements_home_html = mako_templates.get_template("measurements_home.html")
        write_if_different(
            measurements_home_html.render(site=site, is_dev=flag_dev, versions=versions),
            f"{cpaths.CPATH_DIST}/measurements_home.html",
            force=False,
        )

    except KeyError as key_error:
        print("Generating various html files failed with {}".format(key_error))
        sys.exit(1)

    # write headphone html pages
    logger.info("Write headphone pages")
    try:
        hp_meta = None
        hp_meta_file = cpaths.CPATH_DIST_HEADPHONE_METADATA_JSON
        if os.path.isfile(hp_meta_file):
            with open(hp_meta_file, "r") as f:
                hp_meta = json.load(f)

        if hp_meta:
            hp_eqdata_file = cpaths.CPATH_DIST_HEADPHONE_EQDATA_JSON
            if os.path.isfile(hp_eqdata_file):
                with open(hp_eqdata_file, "r") as f:
                    hp_eqs = json.load(f)
                    for k, v in hp_eqs.items():
                        if k in hp_meta and "eqs" in v:
                            hp_meta[k]["eqs"] = v["eqs"]
                        if k in hp_meta and "default_eq" in v:
                            hp_meta[k]["default_eq"] = v["default_eq"]

            hp_meta = public_only(hp_meta)

            # headphone index page
            for hp_page in ("headphone_index", "headphone_eqs", "headphone_scores"):
                hp_page_name = "{}.html".format(hp_page)
                logger.info("Write %s", hp_page_name)
                hp_page_html = mako_templates.get_template(hp_page_name)
                hp_content = hp_page_html.render(
                    df={},
                    meta=hp_meta,
                    site=site,
                    use_search=True,
                    min=".min" if flag_optim else "",
                    versions=versions,
                )
                # headphone_index.html -> /headphones.html etc
                dist_name = hp_page_name.replace("headphone_index", "headphones").replace(
                    "headphone_", "headphone_"
                )
                hp_filename = f"{cpaths.CPATH_DIST}/{dist_name}"
                write_if_different(hp_content, hp_filename, force=False)

            generate_headphone_pages(
                mako_templates, hp_meta, site, versions, ".min" if flag_optim else ""
            )
            public_meta = {
                name: {key: value for key, value in record.items() if key != "eqs"}
                for name, record in hp_meta.items()
            }
            write_if_different(json.dumps(public_meta), hp_meta_file)
    except Exception as error:
        raise SystemExit(f"Generating headphone pages failed: {error}") from error

    # write a file per speaker
    if not skip_speakers:
        logger.info("Write a file per speaker")
        try:
            generate_speakers(
                mako_templates, main_df, meta=meta, site=site, use_search=False, versions=versions
            )
        except KeyError as key_error:
            print("Generating a file per speaker failed with {}".format(key_error))
            sys.exit(1)
    else:
        logger.info("Skip speaker html generation!")

    # copy all icons (png, jpg, webp, svg, ico) to dist/pictures
    for file_in in glob("{}/*".format(cpaths.CPATH_DATAS_ICONS)):
        if file_in.endswith((".png", ".jpg", ".jpeg", ".webp", ".svg", ".ico")):
            f = os.path.basename(file_in)
            file_out = cpaths.CPATH_DIST + "/pictures/" + f
            copy_if_different(file_in, file_out)

    # copy custom css and manifest
    for file, sub in [
        ("spinorama.css", "css/"),
        ("manifest.json", "/"),
    ]:
        file_in = "{}/{}".format(cpaths.CPATH_WEBSITE, file)
        file_out = "{}/{}{}".format(cpaths.CPATH_DIST, sub, file)
        copy_if_different(file_in, file_out)

    # copy css/js files
    logger.info("Copy js files to %s", cpaths.CPATH_DIST_JS)
    for item in WEBSITE_JS_FILES:
        try:
            # remove the ./dist parts
            len_dist = len("/dist/")
            metadata_filename = metadata_json_filename[len_dist:]
            metadata_filename_head = metadata_json_chunks["head"][len_dist:]
            js_chunks = json.dumps(
                [v[len_dist:] for k, v in metadata_json_chunks.items() if k != "head"]
            )
            # pipeline
            item_name = "{}.js".format(item)
            item_original = "{}/{}.js".format(cpaths.CPATH_WEBSITE, item)
            # if item == "misc":
            #     item_original = "{}/{}.js.tmpl".format(cpaths.CPATH_WEBSITE, item)
            item_mako_tmpl = "{}-0-copy.js".format(item)
            item_post_copy = "{}/{}-0-copy.js".format(cpaths.CPATH_BUILD_WEBSITE, item)
            item_post_mako = "{}/{}-1-mako.js".format(cpaths.CPATH_BUILD_WEBSITE, item)
            item_post_import = "{}/{}-2-import.js".format(cpaths.CPATH_BUILD_WEBSITE, item)
            item_post_terser = "{}/{}-3-terser.js".format(cpaths.CPATH_BUILD_WEBSITE, item)
            if flag_optim:
                item_dist = "{}/{}-{}.min.js".format(cpaths.CPATH_DIST_JS, item, CACHE_VERSION)
            else:
                item_dist = "{}/{}-{}.js".format(cpaths.CPATH_DIST_JS, item, CACHE_VERSION)

            item_deps = [
                item_original,
                "./scripts/generate_html.py",
                "./scripts/update_3rdparties.sh",
                "./package.json",
                "./package-lock.json",
                *glob("./src/website/*.js"),
            ]
            if item == "meta":
                item_deps.extend([metadata_json_filename, eqdata_json_filename])
                item_deps.extend(metadata_json_chunks.values())
            # meta.js embeds the selected site URL, which can change without any
            # source file changing. Always render it; identical output keeps its mtime.
            if item != "meta" and not need_update(item_dist, item_deps):
                logger.debug("Skip unchanged JavaScript bundle %s", item_dist)
                continue

            copy_if_different(item_original, item_post_copy)

            # build first generation with metadata expension, now only useful for meta.js
            if item == "meta":
                item_html = mako_templates.get_template(item_mako_tmpl)
                eqdata_filename = eqdata_json_filename[len_dist:]
                item_content = item_html.render(
                    df=main_df,
                    meta=meta_sorted_score,
                    site=site,
                    metadata_filename=metadata_filename,
                    metadata_filename_head=metadata_filename_head,
                    metadata_filename_chunks=js_chunks,
                    eqdata_filename=eqdata_filename,
                    min=".min" if flag_optim else "",
                    versions=versions,
                )
                if item_content:
                    write_if_different(str(item_content), item_post_mako, force=True)
            else:
                shutil.copy(item_post_copy, item_post_mako)

            # change import to match prod/dev and browser requirements
            with open(item_post_mako, "r") as fd:
                item_content = "".join(fd.readlines())
                item_content = adapt_imports(
                    item_content, versions, jsfiles, ".min" if flag_optim else ""
                )
                write_if_different(item_content, item_post_import, force=True)

            # compress files with terser
            if flag_optim:
                terser_command = "{0} --module {1}".format(
                    "./node_modules/.bin/terser", item_post_import
                )
                # remove stale terser output before running
                if os.path.exists(item_post_terser):
                    os.remove(item_post_terser)
                try:
                    with open(item_post_terser, "w") as item_post_terser_fd:
                        status = subprocess.run(  # noqa: S603
                            shlex.split(terser_command),
                            shell=False,
                            check=True,
                            stdout=item_post_terser_fd,
                        )
                        if status.returncode != 0:
                            print("terser failed for item {}".format(item))
                except subprocess.CalledProcessError as e:
                    print("terser failed for item {} with {}".format(item, e))
                    # remove failed terser output
                    if os.path.exists(item_post_terser):
                        os.remove(item_post_terser)

                # copy terser output if it exists, otherwise fall back to uncompressed
                if os.path.exists(item_post_terser):
                    copy_if_different(item_post_terser, item_dist)
                else:
                    copy_if_different(item_post_import, item_dist)
            else:
                # copy last file
                copy_if_different(item_post_import, item_dist)
                # remove stale terser output to avoid confusion
                if os.path.exists(item_post_terser):
                    os.remove(item_post_terser)

        except KeyError as key_error:
            print("Generating {} js file failed with {}".format(item, key_error))
            sys.exit(1)

    # generate robots.txt and sitemap.xml
    logger.info("Copy robots/sitemap files to %s", cpaths.CPATH_DIST)
    try:
        for item_name in (
            "robots.txt",
            "sitemap.xml",
        ):
            logger.info("Write %s", item_name)
            item_html = mako_templates.get_template(item_name)
            item_content = item_html.render(
                df=main_df,
                meta=meta_sorted_score,
                site=site,
                isProd=(site == SITEPROD),
                min=".min" if flag_optim else "",
                versions=versions,
            )
            item_filename = cpaths.CPATH_DIST + "/" + item_name
            write_if_different(str(item_content), item_filename, force=False)
    except KeyError as key_error:
        print("Copying robots files failed with {}".format(key_error))
        sys.exit(1)

    prune_obsolete_js(cpaths.CPATH_DIST, CACHE_VERSION)
    catalogue_directory = Path(cpaths.CPATH_DIST_JSON)
    manifest_path = catalogue_directory / CATALOGUE_MANIFEST
    manifest = native_catalogue_manifest(catalogue_directory)
    if manifest is None:
        manifest_path.unlink(missing_ok=True)
    else:
        write_if_different(json.dumps(manifest, sort_keys=True) + "\n", str(manifest_path))
    try:
        write_app_associations(Path(cpaths.CPATH_DIST), production=not flag_dev)
        write_updates_manifest(Path(cpaths.CPATH_DIST))
    except (OSError, ValueError) as error:
        message = f"Could not write native app metadata: {error}"
        raise SystemExit(message) from error
    sys.exit(0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Generate HTML website for spinorama data.")
    parser.add_argument(
        "--version", action="version", version="./scripts/generate_html.py version 1.23"
    )
    parser.add_argument(
        "--dev",
        action="store_true",
        help="Generate the dev website (disables optimizations unless overridden).",
    )
    parser.add_argument(
        "--optim", action="store_true", help="Generate an optimised build (minification, etc.)."
    )
    parser.add_argument(
        "--sitedev",
        type=str,
        help="Base URL for dev site (e.g., http://localhost:8000/dist). Used if --dev is active.",
    )
    parser.add_argument(
        "--log-level",
        default="WARNING",
        choices=["DEBUG", "INFO", "WARNING", "ERROR"],
        help="Set the logging level (default: WARNING).",
    )
    parser.add_argument(
        "--skip-speakers",
        action="store_true",
        help="Skip speaker HTML page generation (useful for debugging, only effective with --dev).",
    )

    parsed_args = parser.parse_args()

    flag_dev = parsed_args.dev
    flag_optim = parsed_args.optim
    site = SITEPROD  # Default site URL
    skip_speakers = False  # Default for skipping speaker page generation

    if flag_dev:
        site = SITEDEV  # Default dev site URL
        if parsed_args.sitedev is not None:
            site = parsed_args.sitedev
            if not site.startswith("http"):
                print(f"Error: --sitedev URL '{site}' must start with http:// or https://")
                sys.exit(1)
        skip_speakers = parsed_args.skip_speakers
    # If not --dev, flag_optim remains as set by parsed_args.optim

    logger = get_custom_logger(level=args2level(parsed_args), duplicate=True)
    main()  # main() uses the module-level flags set above
