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

"""Generate the headphone TOML catalogue from the ASR API and local measurements."""

import argparse
from contextlib import suppress
from copy import deepcopy
import logging
import os
import tempfile
import tomllib

import requests
import tomlkit

import spinorama.constant_paths as cpaths

if __package__:
    from .asr_headphone_index import validate_headphone_index
else:
    from asr_headphone_index import validate_headphone_index

logger = logging.getLogger("spinorama")

ASR_HEADPHONE_API = "https://www.audiosciencereview.com/asrdata/api/list/headphoneall"

HEADERS = {
    "User-Agent": "spinorama-scraper/1.0 (headphone measurement collector)",
}

DEVICE_TYPE_MAP: dict[str, str] = {
    "Over-Ear": "over-ear",
    "Wireless Over-Ear": "over-ear",
    "Wireless In-Ear": "in-ear",
    "On-Ear": "on-ear",
    "In-Ear": "in-ear",
}

SKIP_DEVICE_TYPES = {"Cable", "Cable (IEM)"}


def fetch_headphone_index() -> list[dict]:
    """Fetch the full headphone review index from the ASR JSON API."""
    resp = requests.get(
        ASR_HEADPHONE_API,
        params={"start": "0", "recperpage": "-1"},
        headers=HEADERS,
        timeout=30,
    )
    resp.raise_for_status()
    data = resp.json()
    entries = validate_headphone_index(data)
    logger.info(
        "ASR API returned %d headphones (total: %d)",
        len(entries),
        data.get("totalRecordCount", len(entries)),
    )
    return entries


def build_headphones_from_api(entries: list[dict]) -> dict:
    """Build headphones dict from API entries matched against local CSV files."""
    headphones: dict = {}

    for entry in entries:
        device_type = entry.get("DeviceType", "")
        if device_type in SKIP_DEVICE_TYPES:
            continue
        shape = DEVICE_TYPE_MAP.get(device_type)
        if shape is None:
            logger.warning(
                "Unknown DeviceType %r for %s %s",
                device_type,
                entry.get("Brand"),
                entry.get("Model"),
            )
            continue

        brand = entry.get("Brand", "").strip()
        model = entry.get("Model", "").strip()
        if not brand or not model:
            continue

        full_name = f"{brand} {model}"
        csv_path = f"{cpaths.CPATH_DATAS_HEADPHONES}/{full_name}/asr/frequency_response.csv"
        if not os.path.exists(csv_path):
            continue

        meas: dict = {
            "origin": "ASR",
            "format": "csv_freq_spl",
        }

        review_url = entry.get("ReviewLink", "")
        if review_url:
            meas["review"] = review_url

        review_date = entry.get("ReviewDate", "").replace("-", "")
        if review_date:
            meas["review_published"] = review_date

        sensitivity = entry.get("Sensitivty_mV_for_94dB_SPL", "")
        if sensitivity:
            with suppress(ValueError):
                meas["sensitivity_mV_94dB"] = float(sensitivity)

        recommendation = entry.get("Recommendation", "")
        if recommendation:
            meas["recommendation"] = recommendation

        hp: dict = {
            "brand": brand,
            "model": model,
            "shape": shape,
            "default_measurement": "asr",
            "measurements": {"asr": meas},
        }

        price = entry.get("Price_Each_USD", "")
        if price:
            hp["price"] = str(price)

        headphones[full_name] = hp

    return headphones


def add_filesystem_headphones(headphones: dict) -> None:
    """Add any local headphone directories not found in the API."""
    base = cpaths.CPATH_DATAS_HEADPHONES
    if not os.path.isdir(base):
        return

    for name in sorted(os.listdir(base)):
        if name in headphones:
            continue
        csv_path = os.path.join(base, name, "asr", "frequency_response.csv")
        if not os.path.exists(csv_path):
            continue

        parts = name.split(" ", 1)
        brand = parts[0]
        model = parts[1] if len(parts) > 1 else name

        headphones[name] = {
            "brand": brand,
            "model": model,
            "shape": "over-ear",
            "default_measurement": "asr",
            "measurements": {
                "asr": {
                    "origin": "ASR",
                    "format": "csv_freq_spl",
                }
            },
        }
        logger.info("Added %s from filesystem (not in API)", name)


def merge_catalogue(existing: dict, refreshed: dict) -> dict:
    """Refresh ASR fields while retaining catalog-only metadata and measurements."""
    merged = deepcopy(existing)
    for name, updated in refreshed.items():
        current = merged.setdefault(name, {})
        for key, value in updated.items():
            if key == "measurements":
                measurements = current.setdefault("measurements", {})
                for version, measurement in value.items():
                    measurements.setdefault(version, {}).update(measurement)
            elif key != "default_measurement" or key not in current:
                current[key] = value
    return merged


def read_catalogue(datas_dir: str) -> dict:
    """Read the existing catalog; reject invalid data instead of replacing it."""
    filepath = os.path.join(datas_dir, "headphones.toml")
    try:
        with open(filepath, "rb") as handle:
            document = tomllib.load(handle)
    except FileNotFoundError:
        return {}
    headphones = document.get("headphones")
    if not isinstance(headphones, dict):
        message = f"Invalid headphone catalogue: {filepath}"
        raise ValueError(message)
    return headphones


def write_catalogue(headphones: dict, datas_dir: str) -> None:
    """Write the catalogue in a stable order for Python and Rust consumers."""
    filepath = os.path.join(datas_dir, "headphones.toml")
    content = tomlkit.dumps({"headphones": dict(sorted(headphones.items()))})
    fd, temporary = tempfile.mkstemp(dir=datas_dir, prefix=".headphones-", suffix=".tmp")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write(
                "# Headphone metadata for spinorama.org. Generated by scripts/generate_headphone_datas.py.\n"
            )
            handle.write(content)
        os.chmod(temporary, 0o644)
        os.replace(temporary, filepath)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)
    logger.info("Wrote %s (%d headphones)", filepath, len(headphones))


def main():
    parser = argparse.ArgumentParser(description="Generate datas/headphones.toml from ASR API")
    parser.add_argument("--log-level", type=str, default="INFO", help="Logging level")
    args = parser.parse_args()

    logging.basicConfig(level=getattr(logging, args.log_level.upper(), logging.INFO))

    # Fetch ASR index
    entries = fetch_headphone_index()

    datas_dir = os.path.join(os.path.dirname(__file__), "../datas")
    # Keep curated metadata and other measurements while refreshing ASR fields.
    refreshed = build_headphones_from_api(entries)
    logger.info("Matched %d headphones from API to local CSVs", len(refreshed))
    headphones = merge_catalogue(read_catalogue(datas_dir), refreshed)

    # Add any filesystem-only entries
    add_filesystem_headphones(headphones)
    logger.info("Total: %d headphones", len(headphones))

    write_catalogue(headphones, datas_dir)
    print(f"Generated catalogue for {len(headphones)} headphones")


if __name__ == "__main__":
    main()
