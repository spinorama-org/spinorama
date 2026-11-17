"""Headphone metadata loaded from the TOML catalogue."""

import tomllib
from pathlib import Path

from . import HeadphoneDatabase

with (Path(__file__).resolve().parent / "headphones.toml").open("rb") as handle:
    headphones_info: HeadphoneDatabase = tomllib.load(handle)["headphones"]
