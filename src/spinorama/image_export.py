# -*- coding: utf-8 -*-
"""Lossless public graph images and private trace bundles."""

from __future__ import annotations

import base64
import io
import json
import math
import os
import pathlib
import struct
from typing import Any

from PIL import Image, ImageDraw, ImageFont

from spinorama import logger

ATTRIBUTION_TEXT = "spinorama.org  CC BY-NC-SA 4.0"

# Human-readable measurement sources burned into public pictures, keyed by
# the alphanumeric-normalised origin or version code used in the metadata.
_SOURCE_LABELS = {
    "asr": "Audio Science Review",
    "audiosciencereview": "Audio Science Review",
    "eac": "Erin's Audio Corner",
    "erinsaudiocorner": "Erin's Audio Corner",
    "erin": "Erin's Audio Corner",
    "princeton": "Princeton 3D3A",
    "3d3a": "Princeton 3D3A",
    "sr": "Sound & Recording",
    "pp": "Production Partners",
    "archimago": "Archimago",
    "audioxpress": "AudioXPress",
    "audioholics": "Audioholics",
    "soundstageultra": "Sound Stage Ultra",
    "ssn": "SoundStage Network",
    "soundstagenetwork": "SoundStage Network",
    "nuyes": "Nuyes",
    "stereophile": "Stereophile",
    "soundstagesolo": "SoundStage Solo",
}


def _normalised_key(value: str) -> str:
    return "".join(c.lower() for c in value if c.isalnum())


def source_label(origin: str, version: str = "") -> str:
    """Return the display name of the measurement source for a watermark.

    Accepts either the full metadata origin (``ASR``, ``ErinsAudioCorner``,
    ``Vendors-Genelec``…) or, via ``version``, the short measurement code
    (``asr``, ``eac``…), so every writer can supply whatever it already has.
    Unknown vendor origins fall back to the vendor name itself; genuinely
    unknown sources return an empty string.
    """
    raw_origin = (origin or "").strip()
    raw_version = (version or "").strip()
    version_code = raw_version.removesuffix("_eq").removesuffix("-eq")

    for candidate in (raw_origin, version_code):
        label = _SOURCE_LABELS.get(_normalised_key(candidate))
        if label:
            return label

    if raw_origin.startswith("Vendors-"):
        return raw_origin.removeprefix("Vendors-")

    if _normalised_key(raw_origin) == "misc":
        suffix = version_code.rsplit("-", 1)[-1] if "-" in version_code else version_code
        label = _SOURCE_LABELS.get(_normalised_key(suffix))
        if label:
            return label
        if version_code.startswith("misc-") and len(version_code) > 5:
            return version_code[5:].replace("-", " ").title()
        return ""

    # Misc versions encode the measurer after a dash, e.g. "misc-archimago".
    for part in reversed(version_code.replace("_", "-").split("-")):
        label = _SOURCE_LABELS.get(_normalised_key(part))
        if label:
            return label

    return raw_origin if _normalised_key(raw_origin) not in ("", "misc") else ""


def attribution_text(source: str = "") -> str:
    """Full watermark line, including the measurement source when known."""
    source = " ".join(str(source).split())
    return f"{ATTRIBUTION_TEXT}  |  {source}" if source else ATTRIBUTION_TEXT
_BUNDLE_VERSION = 3

_FONT_CANDIDATES = (
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
    "/opt/homebrew/share/fonts/DejaVuSans.ttf",
)


def _load_font(size: int) -> Any:
    env_font = os.environ.get("SPINORAMA_FONT", "")
    for candidate in (env_font, *_FONT_CANDIDATES):
        if candidate and os.path.isfile(candidate):
            try:
                return ImageFont.truetype(candidate, size)
            except OSError:
                continue
    try:
        return ImageFont.load_default(size=size)
    except TypeError:
        return ImageFont.load_default()


def attributed_webp(png_bytes: bytes, caption: str) -> bytes:
    """Encode the rendered pixels and put attribution in a separate footer."""
    original = Image.open(io.BytesIO(png_bytes)).convert("RGBA")
    width, height = original.size
    footer_height = 24
    image = Image.new("RGBA", (width, height + footer_height), "white")
    image.paste(original, (0, 0))
    draw = ImageDraw.Draw(image)
    font = _load_font(12)
    available = max(1, width - 24)
    while draw.textlength(caption, font=font) > available and len(caption) > 1:
        caption = caption[:-1]
    draw.text((12, height + 4), caption, font=font, fill=(45, 45, 45, 255))
    result = io.BytesIO()
    image.save(result, format="WEBP", lossless=True, exact=True)
    return result.getvalue()


def is_lossless_webp(filename: str) -> bool:
    try:
        with open(filename, "rb") as image:
            header = image.read(16)
    except FileNotFoundError:
        return False
    return header[:4] == b"RIFF" and header[8:] == b"WEBPVP8L"


def _atomic_write_bytes(filename: str, content: bytes) -> None:
    target = pathlib.Path(filename)
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_suffix(target.suffix + ".tmp")
    tmp.write_bytes(content)
    tmp.replace(target)


def write_public_webp(fig: Any, filename: str, source: str = "") -> bool:
    """Render ``fig`` to a lossless WebP at ``filename`` (atomic write)."""
    import plotly.io as pio  # noqa: PLC0415 -- heavy; keeps compare imports light

    try:
        width = int(getattr(fig.layout, "width", None) or 1200)
        height = int(getattr(fig.layout, "height", None) or 800)
        png_bytes = pio.to_image(fig, format="png", width=width, height=height)
        webp_bytes = attributed_webp(png_bytes, attribution_text(source))
    except Exception:
        logger.exception("public image export failed for %s", filename)
        return False
    _atomic_write_bytes(filename, webp_bytes)
    return True


def write_public_webp_batch(items: list[tuple[Any, str, str]]) -> int:
    """Render many figures to lossless WebP in one Kaleido session.

    ``items`` holds ``(figure, filename, source)`` tuples.
    Batching reuses one browser instead of restarting it per picture
    (measured ~0.4 s/image instead of ~1.4 s/image). Falls back to
    per-figure rendering if the batch call fails. Returns the number
    of pictures written.
    """
    if not items:
        return 0
    import plotly.io as pio  # noqa: PLC0415 -- heavy; keeps compare imports light

    written = 0
    first_parent = pathlib.Path(items[0][1]).parent
    first_parent.mkdir(parents=True, exist_ok=True)
    tmp_root = first_parent / f".kaleido-tmp-{os.getpid()}"

    def figure_size(fig: Any) -> tuple[int, int]:
        return (
            int(getattr(fig.layout, "width", None) or 1200),
            int(getattr(fig.layout, "height", None) or 800),
        )

    groups: dict[tuple[int, int], list[tuple[Any, str, str]]] = {}
    for item in items:
        groups.setdefault(figure_size(item[0]), []).append(item)

    try:
        chunk_size = 32
        for (fig_width, fig_height), group in groups.items():
            for start in range(0, len(group), chunk_size):
                chunk = group[start:start + chunk_size]
                tmp_root.mkdir(parents=True, exist_ok=True)
                png_paths = [str(tmp_root / f"{i}.png") for i in range(len(chunk))]
                figs = [item[0] for item in chunk]
                try:
                    pio.write_images(figs, png_paths, format="png", width=fig_width, height=fig_height)  # pyright: ignore[reportArgumentType]
                except Exception:
                    logger.exception("batch image export failed; falling back per figure")
                    for fig, filename, source in chunk:
                        written += bool(write_public_webp(fig, filename, source=source))
                    continue
                for (_fig, filename, source), png_path in zip(chunk, png_paths, strict=True):
                    try:
                        png_bytes = pathlib.Path(png_path).read_bytes()
                        webp_bytes = attributed_webp(png_bytes, attribution_text(source))
                        _atomic_write_bytes(filename, webp_bytes)
                        written += 1
                    except Exception:
                        logger.exception("public image encoding failed for %s", filename)
                for png_path in png_paths:
                    pathlib.Path(png_path).unlink(missing_ok=True)
    finally:
        try:
            tmp_root.rmdir()
        except OSError:
            pass
    return written


_BDATA_DTYPES = {"f8": "d", "f4": "f", "i1": "b", "i2": "h", "i4": "i", "i8": "q", "u1": "B", "u2": "H", "u4": "I", "u8": "Q"}


def _numeric_list(value: Any) -> list[float] | None:
    if value is None:
        return None
    tolist = getattr(value, "tolist", None)
    if callable(tolist):
        value = tolist()
    if isinstance(value, dict):
        dtype = value.get("dtype")
        bdata = value.get("bdata")
        fmt = _BDATA_DTYPES.get(dtype) if isinstance(dtype, str) else None
        if fmt is None or not isinstance(bdata, str):
            return None
        raw = base64.b64decode(bdata)
        size = struct.calcsize("<" + fmt)
        if size == 0 or len(raw) % size:
            return None
        return [float(v) for v in struct.unpack(f"<{len(raw) // size}{fmt}", raw)]
    try:
        return [math.nan if v is None else float(v) for v in value]
    except (TypeError, ValueError):
        return None


def extract_trace_bundle(fig: Any, graph_name: str) -> dict[str, Any] | None:
    """Store each visible frequency trace on its original sample grid."""
    traces = []
    xmin, xmax = math.inf, -math.inf
    ymin, ymax = math.inf, -math.inf
    for trace in getattr(fig, "data", []) or []:
        if getattr(trace, "type", None) not in (None, "scatter", "scattergl"):
            continue
        if getattr(trace, "visible", True) in (False, "legendonly"):
            continue
        meta = getattr(trace, "meta", None)
        if isinstance(meta, dict) and meta.get("spinorama_render_only") is True:
            continue
        xs = _numeric_list(getattr(trace, "x", None))
        ys = _numeric_list(getattr(trace, "y", None))
        if xs is None or ys is None or len(xs) != len(ys) or len(xs) < 2:
            continue
        axis = "y2" if getattr(trace, "yaxis", None) == "y2" else "y"
        for frequency, value in zip(xs, ys, strict=True):
            if math.isfinite(frequency) and frequency > 0 and math.isfinite(value):
                xmin = min(xmin, frequency)
                xmax = max(xmax, frequency)
                if axis == "y":
                    ymin = min(ymin, value)
                    ymax = max(ymax, value)
        frequencies = [value if math.isfinite(value) else None for value in xs]
        values = [value if math.isfinite(value) else None for value in ys]
        line = getattr(trace, "line", None)
        entry = {
            "name": str(getattr(trace, "name", "") or f"trace{len(traces)}"),
            "color": str(getattr(line, "color", "") or ""),
            "dash": str(getattr(line, "dash", "") or "solid"),
            "axis": axis,
            "x_values": frequencies,
            "y_values": values,
            "showlegend": getattr(trace, "showlegend", None) is not False,
        }
        opacity = getattr(trace, "opacity", None)
        if opacity is not None:
            entry["opacity"] = opacity
        if getattr(trace, "fill", None) not in (None, "none"):
            entry["polygon"] = list(zip(frequencies, values, strict=True))
        if isinstance(meta, dict) and "spinorama_phase" in meta:
            entry["phase"] = meta["spinorama_phase"]
        traces.append(entry)
    if xmax <= xmin:
        return None

    layout_title = getattr(getattr(fig, "layout", None), "title", None)
    title = str(getattr(layout_title, "text", "") or "")

    def axis_range(attr: str) -> list[float] | None:
        axis_obj = getattr(getattr(fig, "layout", None), attr, None)
        rng = getattr(axis_obj, "range", None)
        if rng is None:
            return None
        try:
            values = [float(v) for v in rng]
        except (TypeError, ValueError):
            return None
        return values if len(values) == 2 else None

    return {
        "v": _BUNDLE_VERSION,
        "graph": graph_name,
        "title": title,
        "freq_min": xmin,
        "freq_max": xmax,
        "y_min": ymin if math.isfinite(ymin) else None,
        "y_max": ymax if math.isfinite(ymax) else None,
        "y_range": axis_range("yaxis"),
        "y2_range": axis_range("yaxis2"),
        "traces": traces,
    }


def write_trace_bundle(fig: Any, graph_name: str, filename: str) -> bool:
    bundle = extract_trace_bundle(fig, graph_name)
    if bundle is None:
        return False
    target = pathlib.Path(filename)
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_suffix(target.suffix + ".tmp")
    tmp.write_text(json.dumps(bundle), encoding="utf-8")
    tmp.replace(target)
    return True


def is_current_trace_bundle(filename: str) -> bool:
    try:
        with open(filename, encoding="utf-8") as bundle:
            value = json.load(bundle)
    except (FileNotFoundError, ValueError):
        return False
    return isinstance(value, dict) and value.get("v") == _BUNDLE_VERSION
