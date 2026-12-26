#!/usr/bin/env python3
"""Detect API database scrapers, fake browsers, and VPN-rotating bots in Spinorama logs.

Parses legacy Nginx combined/spinorama_bot logs, enriched TLS/Sec-Fetch spinorama_bot
logs, and spinorama-api JSONL event logs using only the Python standard library so it
can run directly on the production VPS without a virtualenv.
"""

from __future__ import annotations

import argparse
import bisect
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from datetime import datetime
import gzip
import hashlib
import ipaddress
import itertools
import json
import math
from pathlib import Path
import re
import sys
from typing import TYPE_CHECKING
from urllib.parse import unquote, urlsplit

if TYPE_CHECKING:
    from collections.abc import Iterable, Iterator

LOG_PREFIX_RE = re.compile(
    r'^(?P<ip>\S+)\s+\S+\s+\S+\s+\[(?P<time>[^\]]+)\]\s+'
    r'"(?P<request>[^"]*)"\s+(?P<status>\d{3})\s+(?P<bytes>\d+)\s+'
    r'"(?P<referer>[^"]*)"\s+"(?P<ua>[^"]*)"(?P<tail>.*)$'
)
KV_RE = re.compile(r'([a-z_]+)=(?:"([^"]*)"|(\S+))')
CHROME_MAJOR_RE = re.compile(r"Chrome/(\d+)")
FIREFOX_MAJOR_RE = re.compile(r"Firefox/(\d+)")
SAFARI_VERSION_RE = re.compile(r"Version/(\d+)\.(\d+).*Safari/")
UA_VERSION_DIGITS_RE = re.compile(r"\d+(?:\.\d+)+")

HOSTING_VPN_KEYWORDS = (
    "m247",
    "datacamp",
    "cdn77",
    "tzulo",
    "leaseweb",
    "hetzner",
    "ovh",
    "digitalocean",
    "linode",
    "akamai connected cloud",
    "choopa",
    "vultr",
    "amazon",
    "aws",
    "google cloud",
    "microsoft",
    "azure",
    "contabo",
    "scaleway",
    "mullvad",
    "proton",
    "nord",
    "surfshark",
    "private internet access",
    "cyberghost",
    "cogent",
    " Stark ",
    "hostroyale",
    "worldstream",
    "claranet",
    "hydra communications",
    "tefincom",
)

CANARY_SPEAKER_DEFAULT = "Spinorama Calibration Canary"


@dataclass(slots=True)
class AsnEntry:
    start: int
    end: int
    asn: int
    org: str
    is_hosting_or_vpn: bool


class AsnLookup:
    """In-memory binary-search IP-to-ASN table loaded from TSV/CSV."""

    def __init__(self, entries: list[AsnEntry] | None = None) -> None:
        sorted_entries = sorted(entries or [], key=lambda item: item.start)
        self._entries = sorted_entries
        self._starts = [item.start for item in sorted_entries]

    @classmethod
    def from_tsv(cls, path: Path) -> AsnLookup:
        entries: list[AsnEntry] = []
        with _open_text(path) as handle:
            for raw_line in handle:
                line = raw_line.strip()
                if not line or line.startswith("#"):
                    continue
                parts = line.split("\t") if "\t" in line else line.split(",")
                parsed = _parse_asn_row(parts)
                if parsed is not None:
                    entries.append(parsed)
        return cls(entries)

    def lookup(self, ip_text: str) -> AsnEntry | None:
        if not self._entries:
            return None
        try:
            addr_int = int(ipaddress.ip_address(ip_text))
        except ValueError:
            return None
        idx = bisect.bisect_right(self._starts, addr_int) - 1
        if idx < 0:
            return None
        candidate = self._entries[idx]
        if candidate.start <= addr_int <= candidate.end:
            return candidate
        return None


def _parse_asn_row(parts: list[str]) -> AsnEntry | None:
    if len(parts) < 2:
        return None
    first = parts[0].strip().strip('"')
    if first.lower() in ("start_ip", "network", "cidr", "range_start"):
        return None
    try:
        if "/" in first:
            net = ipaddress.ip_network(first, strict=False)
            start, end = int(net.network_address), int(net.broadcast_address)
            asn_raw = parts[1].strip().strip('"')
            org = parts[2].strip().strip('"') if len(parts) > 2 else ""
        else:
            if len(parts) < 3:
                return None
            second = parts[1].strip().strip('"')
            start = int(ipaddress.ip_address(first)) if "." in first or ":" in first else int(first)
            end = (
                int(ipaddress.ip_address(second))
                if "." in second or ":" in second
                else int(second)
            )
            asn_raw = parts[2].strip().strip('"')
            org = parts[4].strip().strip('"') if len(parts) > 4 else (
                parts[3].strip().strip('"') if len(parts) > 3 else ""
            )
        asn_digits = asn_raw.upper().removeprefix("AS")
        asn = int(asn_digits) if asn_digits.isdigit() else 0
    except ValueError:
        return None
    if asn <= 0:
        return None
    org_lower = f" {org.lower()} "
    is_vpn = any(keyword.lower() in org_lower for keyword in HOSTING_VPN_KEYWORDS)
    return AsnEntry(start=start, end=end, asn=asn, org=org, is_hosting_or_vpn=is_vpn)


@dataclass(slots=True)
class CatalogIndex:
    speaker_to_idx: dict[str, int]
    popular_speakers: set[str]
    total_speakers: int

    @classmethod
    def empty(cls) -> CatalogIndex:
        return cls(speaker_to_idx={}, popular_speakers=set(), total_speakers=0)

    @classmethod
    def from_metadata_json(cls, path: Path) -> CatalogIndex:
        raw = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(raw, dict):
            return cls.empty()
        names = sorted(
            name
            for name, rec in raw.items()
            if isinstance(rec, dict) and not rec.get("skip", False)
        )
        speaker_to_idx = {name: idx for idx, name in enumerate(names)}
        dated: list[tuple[str, str]] = []
        scored: list[tuple[float, str]] = []
        for name in names:
            rec = raw[name]
            default_key = rec.get("default_measurement")
            measurements = rec.get("measurements")
            if not isinstance(measurements, dict):
                continue
            latest_date = ""
            best_score = -1.0
            for m_key, meas in measurements.items():
                if not isinstance(meas, dict):
                    continue
                pub = str(meas.get("review_published", ""))
                if len(pub) == 8 and pub.isdigit() and pub > latest_date:
                    latest_date = pub
                pref = meas.get("pref_rating")
                if isinstance(pref, dict) and (m_key == default_key or best_score < 0):
                    val = pref.get("pref_score")
                    if isinstance(val, int | float) and math.isfinite(val):
                        best_score = max(best_score, float(val))
            if latest_date:
                dated.append((latest_date, name))
            if best_score >= 0.0:
                scored.append((best_score, name))
        dated.sort(reverse=True)
        scored.sort(reverse=True)
        popular = {name for _, name in dated[:100]} | {name for _, name in scored[:100]}
        return cls(
            speaker_to_idx=speaker_to_idx,
            popular_speakers=popular,
            total_speakers=len(names),
        )


@dataclass(slots=True)
class LogEvent:
    timestamp: float
    ip: str
    subnet: str
    method: str
    path: str
    status: int
    referer: str
    ua: str
    http_proto: str = ""
    ssl_proto: str = ""
    ssl_cipher: str = ""
    ssl_curves: str = ""
    sec_site: str = ""
    sec_mode: str = ""
    sec_dest: str = ""
    sec_ch_ua: str = ""
    accept_enc: str = ""
    accept_lang: str = ""
    priority: str = ""
    has_sid: int | None = None
    cohort_header: str = ""
    cache_status: str = ""
    enriched: bool = False


@dataclass(slots=True)
class RouteTarget:
    kind: str
    item: str = ""
    version: str = ""
    measurement: str = ""


def classify_route(path: str, *, canary_speaker: str = CANARY_SPEAKER_DEFAULT) -> RouteTarget:
    clean_path = urlsplit(path).path
    segments = [unquote(seg) for seg in clean_path.split("/") if seg]
    if not segments:
        return RouteTarget(kind="html")
    first = segments[0]
    if first in ("app", "pictures", "js", "js3rd", "css"):
        return RouteTarget(kind=f"ui_{first}")
    if first == "json":
        return RouteTarget(kind="ui_catalog_json")
    if first == "speakers" and len(segments) >= 2:
        speaker = segments[1]
        last = segments[-1].lower()
        if last.endswith((".json", ".json.gz", ".json.br", ".csv", ".txt", ".zip")):
            return RouteTarget(kind="static_speaker_raw_probe", item=speaker, measurement=segments[-1])
        if last.endswith((".webp", ".png", ".jpg")):
            return RouteTarget(kind="static_speaker_img", item=speaker, measurement=segments[-1])
        return RouteTarget(kind="static_speaker_html", item=speaker)
    if first in ("graph-render", "compare-render") or clean_path in (
        "/graph.webp",
        "/compare.webp",
    ):
        query_str = urlsplit(path).query
        speaker_q = ""
        for kv in query_str.split("&"):
            if kv.startswith(("speaker=", "a_speaker=")):
                speaker_q = unquote(kv.split("=", 1)[1].replace("+", " "))
                break
        return RouteTarget(kind="render_image", item=speaker_q)
    if first in ("docs", "redoc", "openapi.json"):
        return RouteTarget(kind="api_docs")
    if first != "v1":
        return RouteTarget(kind="other")
    eff = segments[2:] if len(segments) >= 2 and segments[1] == "app" else segments[1:]
    if not eff:
        return RouteTarget(kind="v1_other")
    if eff == ["session"]:
        return RouteTarget(kind="v1_session")
    if eff in (["speakers"], ["brands"], ["headphones"]) or eff[:1] == ["catalog"]:
        return RouteTarget(kind="v1_enum")
    if len(eff) >= 3 and eff[0] == "speaker":
        speaker = eff[1]
        if speaker == canary_speaker:
            return RouteTarget(kind="v1_canary", item=speaker)
        if eff[2] == "metadata":
            return RouteTarget(kind="v1_speaker_meta", item=speaker)
        if eff[2] == "versions":
            return RouteTarget(kind="v1_speaker_versions", item=speaker)
        if len(eff) == 5 and eff[2] == "version" and eff[4] == "measurements":
            return RouteTarget(
                kind="v1_speaker_meas_list",
                item=speaker,
                version=eff[3],
            )
        if len(eff) == 6 and eff[2] == "version" and eff[4] == "measurements":
            return RouteTarget(
                kind="v1_speaker_meas_data",
                item=speaker,
                version=eff[3],
                measurement=eff[5],
            )
    if len(eff) >= 3 and eff[0] == "headphone":
        if eff[1] in ("brands", "shapes"):
            return RouteTarget(kind="v1_enum")
        headphone = eff[1]
        if eff[2] == "metadata":
            return RouteTarget(kind="v1_headphone_meta", item=headphone)
        if eff[2] == "frequency_response":
            return RouteTarget(
                kind="v1_headphone_meas_data",
                item=headphone,
                measurement="frequency_response",
            )
        if len(eff) == 6 and eff[2] == "version" and eff[4] == "measurements":
            return RouteTarget(
                kind="v1_headphone_meas_data",
                item=headphone,
                version=eff[3],
                measurement=eff[5],
            )
    return RouteTarget(kind="v1_other")


def ip_subnet(ip_text: str) -> str:
    try:
        addr = ipaddress.ip_address(ip_text)
    except ValueError:
        return ip_text
    if isinstance(addr, ipaddress.IPv4Address):
        net = ipaddress.IPv4Network(f"{addr}/24", strict=False)
        return str(net)
    net6 = ipaddress.IPv6Network(f"{addr}/48", strict=False)
    return str(net6)


def ua_skeleton(ua: str) -> str:
    if not ua or ua == "-":
        return "empty"
    return UA_VERSION_DIGITS_RE.sub("X", ua.strip())[:160]


def soft_fingerprint(event: LogEvent) -> str:
    material = "|".join(
        [
            ua_skeleton(event.ua),
            event.http_proto,
            event.ssl_cipher,
            event.ssl_curves,
            event.accept_enc,
            event.accept_lang,
            str(event.has_sid if event.has_sid is not None else -1),
        ]
    )
    return hashlib.sha256(material.encode("utf-8")).hexdigest()[:12]


def detect_fake_browser_signals(event: LogEvent, route: RouteTarget) -> set[str]:
    reasons: set[str] = set()
    ua = event.ua
    claims_browser = "Mozilla/5.0" in ua and not ua.startswith("SpinoramaNative/")
    if not claims_browser:
        return reasons
    is_v1_data = route.kind.startswith("v1_") and route.kind != "v1_session"
    if not is_v1_data:
        return reasons

    ref_path = urlsplit(event.referer).path if event.referer and event.referer != "-" else ""
    from_swagger = ref_path in ("/docs", "/redoc")

    if route.kind in ("v1_enum", "v1_speaker_meta", "v1_headphone_meta") and not from_swagger:
        reasons.add("browser_ua_on_non_ui_enum_endpoint")

    if event.ssl_proto and event.http_proto == "HTTP/1.1":
        reasons.add("browser_ua_over_http1_tls")

    chrome_match = CHROME_MAJOR_RE.search(ua)
    chrome_major = int(chrome_match.group(1)) if chrome_match else 0
    firefox_match = FIREFOX_MAJOR_RE.search(ua)
    firefox_major = int(firefox_match.group(1)) if firefox_match else 0
    safari_match = SAFARI_VERSION_RE.search(ua)
    safari_major = int(safari_match.group(1)) if safari_match else 0

    if event.enriched:
        if (chrome_major >= 84 or firefox_major >= 90 or safari_major >= 17) and (
            not event.sec_mode or event.sec_mode == "-"
        ):
            reasons.add("missing_sec_fetch_headers")
        if event.sec_site == "none" and not from_swagger:
            reasons.add("direct_navigation_to_v1_json")
        if chrome_major >= 124:
            if not event.sec_ch_ua or event.sec_ch_ua == "-":
                reasons.add("chrome_missing_sec_ch_ua")
            if event.accept_enc and "zstd" not in event.accept_enc.lower():
                reasons.add("chrome124_missing_zstd_encoding")
        if (
            event.ssl_curves
            and event.ssl_curves != "-"
            and (chrome_major >= 100 or firefox_major >= 100 or safari_major >= 16)
            and "X25519" not in event.ssl_curves
            and "x25519" not in event.ssl_curves
        ):
            reasons.add("tls_curves_mismatch_for_browser")
        if (
            event.has_sid == 0
            and not from_swagger
            and route.kind in (
                "v1_speaker_meas_data",
                "v1_speaker_meas_list",
                "v1_headphone_meas_data",
            )
        ):
            reasons.add("browser_v1_without_wasm_session")

    return reasons


@dataclass
class CohortStats:
    cohort_id: str
    kind: str
    ips: set[str] = field(default_factory=set)
    subnets: set[str] = field(default_factory=set)
    asns: set[int] = field(default_factory=set)
    asn_orgs: set[str] = field(default_factory=set)
    vpn_hosting_hits: int = 0
    user_agents: Counter[str] = field(default_factory=Counter)
    v1_requests: int = 0
    session_bootstraps: int = 0
    ui_asset_requests: int = 0
    picture_requests: int = 0
    render_image_requests: int = 0
    enum_requests: int = 0
    canary_hits: int = 0
    rate_limited_429: int = 0
    speaker_touch_counts: Counter[str] = field(default_factory=Counter)
    speaker_measurements: dict[str, set[str]] = field(
        default_factory=lambda: defaultdict(set)
    )
    headphone_touch_counts: Counter[str] = field(default_factory=Counter)
    fake_browser_reasons: Counter[str] = field(default_factory=Counter)
    v1_timestamps: list[float] = field(default_factory=list)
    ordered_speaker_events: list[tuple[float, str, str]] = field(default_factory=list)


@dataclass(slots=True)
class ScoredCohort:
    cohort_id: str
    kind: str
    score: int
    verdict: str
    reasons: list[str]
    unique_speakers: int
    unique_headphones: int
    v1_requests: int
    ui_asset_requests: int
    distinct_ips: int
    distinct_subnets: int
    asns: list[str]
    sample_ips: list[str]
    top_user_agent: str
    sample_speakers: list[str]


def _open_text(path: Path):
    if path.suffix == ".gz":
        return gzip.open(path, "rt", encoding="utf-8", errors="replace")
    return path.open("r", encoding="utf-8", errors="replace")


def _parse_nginx_time(raw: str) -> float:
    try:
        return datetime.strptime(raw, "%d/%b/%Y:%H:%M:%S %z").timestamp()
    except ValueError:
        return 0.0


def parse_log_lines(lines: Iterable[str]) -> Iterator[LogEvent]:
    for raw_line in lines:
        line = raw_line.strip()
        if not line:
            continue
        if line.startswith("{"):
            event = _parse_api_jsonl(line)
            if event is not None:
                yield event
            continue
        match = LOG_PREFIX_RE.match(line)
        if not match:
            continue
        req = match.group("request")
        req_parts = req.split(" ")
        if len(req_parts) >= 2:
            method, path = req_parts[0], req_parts[1]
        else:
            method, path = "GET", "/"
        http_proto = req_parts[2] if len(req_parts) >= 3 else ""
        tail = match.group("tail") or ""
        kvs: dict[str, str] = {}
        for kv_match in KV_RE.finditer(tail):
            key = kv_match.group(1)
            val = kv_match.group(2) if kv_match.group(2) is not None else kv_match.group(3)
            kvs[key] = val or ""
        ip = match.group("ip")
        enriched = "proto" in kvs or "sec_site" in kvs or "ssl_curves" in kvs
        has_sid_raw = kvs.get("has_sid")
        has_sid = int(has_sid_raw) if has_sid_raw in ("0", "1") else None
        yield LogEvent(
            timestamp=_parse_nginx_time(match.group("time")),
            ip=ip,
            subnet=ip_subnet(ip),
            method=method,
            path=path,
            status=int(match.group("status")),
            referer=match.group("referer"),
            ua=match.group("ua"),
            http_proto=kvs.get("proto") or http_proto,
            ssl_proto=kvs.get("ssl_proto", ""),
            ssl_cipher=kvs.get("ssl_cipher", ""),
            ssl_curves=kvs.get("ssl_curves", ""),
            sec_site=kvs.get("sec_site", ""),
            sec_mode=kvs.get("sec_mode", ""),
            sec_dest=kvs.get("sec_dest", ""),
            sec_ch_ua=kvs.get("sec_ch_ua", ""),
            accept_enc=kvs.get("accept_enc", ""),
            accept_lang=kvs.get("accept_lang", ""),
            priority=kvs.get("priority", ""),
            has_sid=has_sid,
            cohort_header=kvs.get("cohort", ""),
            cache_status=kvs.get("cache", ""),
            enriched=enriched,
        )


def _parse_api_jsonl(line: str) -> LogEvent | None:
    try:
        payload = json.loads(line)
    except json.JSONDecodeError:
        return None
    if not isinstance(payload, dict):
        return None
    resource = payload.get("resource")
    if not isinstance(resource, str) or not resource:
        return None
    ip = str(payload.get("client_ip") or "local")
    ts_ms = payload.get("timestamp_unix_ms")
    ts = float(ts_ms) / 1000.0 if isinstance(ts_ms, int | float) else 0.0
    has_sid_val = payload.get("has_session")
    has_sid = (
        1 if has_sid_val is True else (0 if has_sid_val is False else None)
    )
    return LogEvent(
        timestamp=ts,
        ip=ip,
        subnet=ip_subnet(ip),
        method=str(payload.get("method") or "GET"),
        path="/" + resource.lstrip("/"),
        status=int(payload.get("status") or 200),
        referer=str(payload.get("referer") or ""),
        ua=str(payload.get("ua") or ""),
        http_proto=str(payload.get("http_proto") or ""),
        ssl_proto=str(payload.get("ssl_proto") or ""),
        ssl_cipher=str(payload.get("ssl_cipher") or ""),
        ssl_curves=str(payload.get("ssl_curves") or ""),
        has_sid=has_sid,
        cohort_header=str(payload.get("cohort") or ""),
        enriched=bool(payload.get("http_proto") or has_sid is not None),
    )


def _record_event(
    stats: CohortStats,
    event: LogEvent,
    route: RouteTarget,
    fake_reasons: set[str],
    asn_entry: AsnEntry | None,
) -> None:
    stats.ips.add(event.ip)
    stats.subnets.add(event.subnet)
    if event.ua:
        stats.user_agents[event.ua] += 1
    if asn_entry is not None:
        stats.asns.add(asn_entry.asn)
        if asn_entry.org:
            stats.asn_orgs.add(f"AS{asn_entry.asn} {asn_entry.org}")
        if asn_entry.is_hosting_or_vpn:
            stats.vpn_hosting_hits += 1
    if event.status == 429:
        stats.rate_limited_429 += 1

    if route.kind in ("ui_app", "ui_catalog_json", "ui_js", "ui_css", "ui_js3rd"):
        stats.ui_asset_requests += 1
        return
    if route.kind == "ui_pictures":
        stats.picture_requests += 1
        stats.ui_asset_requests += 1
        return
    if route.kind == "render_image":
        stats.render_image_requests += 1
        has_self_ref = "spinorama.org" in event.referer
        ua_low = event.ua.lower()
        is_bot_ua = any(
            m in ua_low
            for m in (
                "wiimspeakerinventory",
                "googlebot",
                "bingbot",
                "applebot",
                "elevenlabscrawler",
                "exasearchbot",
                "shapbot",
                "lyraeq",
            )
        )
        if not has_self_ref or is_bot_ua:
            stats.v1_requests += 1
            if route.item:
                stats.speaker_touch_counts[route.item] += 1
                stats.ordered_speaker_events.append((event.timestamp, event.subnet, route.item))
            if event.timestamp > 0:
                stats.v1_timestamps.append(event.timestamp)
        return
    if route.kind == "v1_session":
        stats.session_bootstraps += 1
        return
    if route.kind.startswith("static_speaker_"):
        has_self_ref = "spinorama.org" in event.referer
        # Direct no-referer sweeps or raw .json/.txt/.csv probes after API migration.
        if route.kind == "static_speaker_raw_probe" and (not has_self_ref or event.status in (301, 404, 429)):
            stats.v1_requests += 1
            stats.speaker_touch_counts[route.item] += 1
            if route.measurement:
                stats.speaker_measurements[route.item].add(route.measurement)
            if event.timestamp > 0:
                stats.v1_timestamps.append(event.timestamp)
            stats.ordered_speaker_events.append((event.timestamp, event.subnet, route.item))
        elif not has_self_ref and route.kind in ("static_speaker_html", "static_speaker_img"):
            stats.v1_requests += 1
            stats.speaker_touch_counts[route.item] += 1
            if event.timestamp > 0:
                stats.v1_timestamps.append(event.timestamp)
            stats.ordered_speaker_events.append((event.timestamp, event.subnet, route.item))
        return
    if not route.kind.startswith("v1_"):
        return

    stats.v1_requests += 1
    if event.timestamp > 0:
        stats.v1_timestamps.append(event.timestamp)
    for reason in fake_reasons:
        stats.fake_browser_reasons[reason] += 1

    if route.kind == "v1_canary":
        stats.canary_hits += 1
    elif route.kind in ("v1_enum", "v1_speaker_meta", "v1_headphone_meta"):
        stats.enum_requests += 1
        if route.item and route.kind == "v1_speaker_meta":
            stats.speaker_touch_counts[route.item] += 1
            stats.ordered_speaker_events.append((event.timestamp, event.subnet, route.item))
        elif route.item and route.kind == "v1_headphone_meta":
            stats.headphone_touch_counts[route.item] += 1
    elif route.kind in ("v1_speaker_meas_data", "v1_speaker_meas_list", "v1_speaker_versions"):
        stats.speaker_touch_counts[route.item] += 1
        if route.measurement:
            stats.speaker_measurements[route.item].add(route.measurement)
        stats.ordered_speaker_events.append((event.timestamp, event.subnet, route.item))
    elif route.kind == "v1_headphone_meas_data":
        stats.headphone_touch_counts[route.item] += 1


def _timing_cv(timestamps: list[float]) -> float | None:
    if len(timestamps) < 12:
        return None
    ordered = sorted(timestamps)
    # Collapse parallel HTTP/2 bursts (< 0.2s apart) into user-click groups.
    clicks: list[float] = [ordered[0]]
    for ts in ordered[1:]:
        if ts - clicks[-1] >= 0.25:
            clicks.append(ts)
    if len(clicks) < 8:
        return None
    deltas = [b - a for a, b in itertools.pairwise(clicks) if 0.0 < (b - a) < 1800.0]
    if len(deltas) < 6:
        return None
    mean = sum(deltas) / len(deltas)
    if mean <= 0.0:
        return None
    variance = sum((d - mean) ** 2 for d in deltas) / len(deltas)
    return math.sqrt(variance) / mean


def _catalog_adjacency_stats(
    ordered_events: list[tuple[float, str, str]],
    catalog: CatalogIndex,
) -> tuple[int, int]:
    """Return (adjacent_steps, cross_subnet_adjacent_steps) over distinct consecutive speakers."""
    if not catalog.speaker_to_idx or len(ordered_events) < 4:
        return 0, 0
    events = sorted(ordered_events, key=lambda item: item[0])
    dedup: list[tuple[str, int]] = []
    for _, subnet, speaker in events:
        idx = catalog.speaker_to_idx.get(speaker)
        if idx is None:
            continue
        if not dedup or dedup[-1][1] != idx:
            dedup.append((subnet, idx))
    adjacent = 0
    cross_subnet_adjacent = 0
    for (sub_a, idx_a), (sub_b, idx_b) in itertools.pairwise(dedup):
        if 1 <= abs(idx_b - idx_a) <= 4:
            adjacent += 1
            if sub_a != sub_b:
                cross_subnet_adjacent += 1
    return adjacent, cross_subnet_adjacent


def score_cohort(
    stats: CohortStats,
    catalog: CatalogIndex,
) -> ScoredCohort:
    score = 0
    reasons: list[str] = []
    unique_speakers = len(stats.speaker_touch_counts)
    unique_headphones = len(stats.headphone_touch_counts)
    total_unique_items = unique_speakers + unique_headphones
    distinct_subnets = len(stats.subnets)
    distinct_ips = len(stats.ips)
    is_global_fp = stats.kind == "soft_fingerprint"

    if stats.canary_hits > 0:
        score += 120
        reasons.append(f"canary_speaker_hit({stats.canary_hits})")

    # Fake-browser protocol & header mismatches (cap combined score contribution at 120).
    if stats.fake_browser_reasons:
        fb_score = 0
        for reason, count in stats.fake_browser_reasons.most_common():
            weight = 35 if reason != "browser_v1_without_wasm_session" else 25
            fb_score = min(120, fb_score + weight)
            reasons.append(f"{reason}({count})")
        score += fb_score

    # Cardinality: normal users inspect 1-15 items; database scrapers sweep dozens/hundreds.
    if not is_global_fp:
        if total_unique_items >= 80:
            score += 75
            reasons.append(f"bulk_item_cardinality({total_unique_items})")
        elif total_unique_items >= 35:
            score += 50
            reasons.append(f"high_item_cardinality({total_unique_items})")
        elif total_unique_items >= 18:
            score += 25
            reasons.append(f"elevated_item_cardinality({total_unique_items})")

    top_ua = stats.user_agents.most_common(1)[0][0] if stats.user_agents else ""
    is_native_app_cohort = top_ua.startswith("SpinoramaNative/")
    is_declared_crawler = any(
        marker in top_ua.lower()
        for marker in (
            "bingbot",
            "googlebot",
            "baiduspider",
            "semrushbot",
            "seranking",
            "awariobot",
            "keenablebot",
            "chatgpt-user",
            "claude-user",
            "meta-externalagent",
            "applebot",
            "yandexbot",
            "ahrefsbot",
        )
    )
    if is_declared_crawler:
        reasons.append("declared_search_or_ai_crawler_ua")

    # Cross-subnet VPN rotation signals (exempt multi-user SpinoramaNative cohorts unless
    # cross-IP catalog-index adjacency proves one coordinated loop).
    if distinct_subnets >= 3 and total_unique_items >= 12:
        if stats.kind == "session_or_upstream":
            score += 60
            reasons.append(
                f"session_rotated_across_subnets({distinct_subnets}_subnets,{total_unique_items}_items)"
            )
        elif (
            is_global_fp
            and not is_native_app_cohort
            and not is_declared_crawler
            and (
                stats.fake_browser_reasons
                or stats.ui_asset_requests == 0
                or stats.session_bootstraps >= distinct_subnets
            )
        ):
            score += 50
            reasons.append(
                f"vpn_subnet_rotation_same_fingerprint({distinct_subnets}_subnets,{total_unique_items}_items)"
            )
            if total_unique_items >= 40:
                score += 35
                reasons.append(f"distributed_catalog_sweep({total_unique_items}_items)")

    if is_global_fp and stats.session_bootstraps >= 6 and distinct_subnets >= 4:
        score += 45
        reasons.append(
            f"cookie_wipe_session_mint_flood({stats.session_bootstraps}_sessions/{distinct_subnets}_subnets)"
        )

    # Orphan API diet: scraping /v1/ JSON without loading /app/, /json/, or /pictures/.
    if stats.v1_requests >= 20 and stats.ui_asset_requests == 0 and total_unique_items >= 10:
        score += 25
        reasons.append(f"orphan_v1_api_only({stats.v1_requests}_v1,0_ui_assets)")

    # Exhaustive per-speaker measurement harvesting (pulling >= 10 curves per speaker).
    exhaustive_speakers = sum(
        1 for curves in stats.speaker_measurements.values() if len(curves) >= 10
    )
    if exhaustive_speakers >= 6:
        score += 35
        reasons.append(f"exhaustive_curves_per_speaker({exhaustive_speakers}_speakers>=10_plots)")

    # Monotonic zero-revisit sweep across many speakers.
    total_speaker_touches = sum(stats.speaker_touch_counts.values())
    if unique_speakers >= 20 and total_speaker_touches > 0:
        avg_meas = sum(len(m) for m in stats.speaker_measurements.values()) / max(
            1, unique_speakers
        )
        # If every speaker was touched roughly the same number of times with no revisits:
        counts = list(stats.speaker_touch_counts.values())
        if len(set(counts)) <= 2 and avg_meas >= 1.0:
            score += 20
            reasons.append(f"uniform_per_speaker_harvest(touches={sorted(set(counts))})")

    # Catalog alphabetical adjacency & cross-subnet sequential stitching.
    adjacent, cross_sub_adj = _catalog_adjacency_stats(stats.ordered_speaker_events, catalog)
    if cross_sub_adj >= 3 or (cross_sub_adj >= 2 and adjacent >= 6):
        score += 75
        reasons.append(
            f"cross_ip_sequential_catalog_walk({cross_sub_adj}_cross_subnet/{adjacent}_adj)"
        )
    elif adjacent >= 6:
        score += 45
        reasons.append(f"sequential_alphabetical_catalog_walk({adjacent}_adjacent_steps)")

    # Shuffled catalog detection via cold / long-tail speaker ratio.
    if catalog.popular_speakers and unique_speakers >= 15:
        cold = sum(1 for s in stats.speaker_touch_counts if s not in catalog.popular_speakers)
        cold_ratio = cold / unique_speakers
        if cold_ratio >= 0.80:
            score += 30
            reasons.append(f"high_long_tail_cold_speaker_ratio({cold}/{unique_speakers}={cold_ratio:.0%})")

    # Metronomic automated pacing.
    cv = _timing_cv(stats.v1_timestamps)
    if cv is not None and cv < 0.60 and total_unique_items >= 12:
        score += 25
        reasons.append(f"metronomic_request_pacing(cv={cv:.2f})")

    # VPN / Datacenter ASN risk multiplier (never blocks normal browsing on its own).
    if stats.vpn_hosting_hits > 0 and score >= 35:
        score += 20
        reasons.append(f"vpn_or_hosting_asn({stats.vpn_hosting_hits}_reqs)")

    if is_declared_crawler and score >= 60:
        verdict = "DECLARED_CRAWLER"
    elif score >= 100:
        verdict = (
            "VPN_ROTATING_BOT"
            if distinct_subnets >= 3
            else ("FAKE_BROWSER_BOT" if stats.fake_browser_reasons else "DATABASE_SCRAPER")
        )
    elif score >= 60:
        verdict = "SUSPICIOUS"
    else:
        verdict = "NORMAL_BROWSING"

    return ScoredCohort(
        cohort_id=stats.cohort_id,
        kind=stats.kind,
        score=score,
        verdict=verdict,
        reasons=reasons,
        unique_speakers=unique_speakers,
        unique_headphones=unique_headphones,
        v1_requests=stats.v1_requests,
        ui_asset_requests=stats.ui_asset_requests,
        distinct_ips=distinct_ips,
        distinct_subnets=distinct_subnets,
        asns=sorted(stats.asn_orgs)[:5],
        sample_ips=sorted(stats.ips)[:6],
        top_user_agent=top_ua,
        sample_speakers=list(stats.speaker_touch_counts.keys())[:6],
    )


def analyze_events(
    events: Iterable[LogEvent],
    *,
    catalog: CatalogIndex | None = None,
    asn_lookup: AsnLookup | None = None,
    canary_speaker: str = CANARY_SPEAKER_DEFAULT,
) -> list[ScoredCohort]:
    cat = catalog or CatalogIndex.empty()
    asn_db = asn_lookup or AsnLookup()
    actor_cohorts: dict[str, CohortStats] = {}
    fp_cohorts: dict[str, CohortStats] = {}

    for event in events:
        route = classify_route(event.path, canary_speaker=canary_speaker)
        fake_reasons = detect_fake_browser_signals(event, route)
        asn_entry = asn_db.lookup(event.ip)

        if event.cohort_header and event.cohort_header != "-":
            actor_key = f"sid:{event.cohort_header}"
            actor_kind = "session_or_upstream"
        else:
            actor_key = f"net:{event.subnet}"
            actor_kind = "subnet"

        actor_stats = actor_cohorts.get(actor_key)
        if actor_stats is None:
            actor_stats = CohortStats(cohort_id=actor_key, kind=actor_kind)
            actor_cohorts[actor_key] = actor_stats
        _record_event(actor_stats, event, route, fake_reasons, asn_entry)

        fp_key = f"fp:{soft_fingerprint(event)}"
        fp_stats = fp_cohorts.get(fp_key)
        if fp_stats is None:
            fp_stats = CohortStats(cohort_id=fp_key, kind="soft_fingerprint")
            fp_cohorts[fp_key] = fp_stats
        _record_event(fp_stats, event, route, fake_reasons, asn_entry)

    scored: list[ScoredCohort] = []
    for stats in actor_cohorts.values():
        if stats.v1_requests > 0 or stats.canary_hits > 0:
            scored.append(score_cohort(stats, cat))
    for stats in fp_cohorts.values():
        # Include cross-IP soft-fingerprint cohorts when they span >= 2 subnets.
        if len(stats.subnets) >= 2 and (stats.v1_requests > 0 or stats.canary_hits > 0):
            scored.append(score_cohort(stats, cat))

    scored.sort(key=lambda item: (item.score, item.unique_speakers, item.v1_requests), reverse=True)
    return scored


def _iter_input_lines(paths: list[Path]) -> Iterator[str]:
    for path in paths:
        if str(path) == "-":
            yield from sys.stdin
        else:
            with _open_text(path) as handle:
                yield from handle


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "logs",
        nargs="+",
        type=Path,
        help="Nginx access log(s), .gz rotated logs, spinorama-api JSONL logs, or '-' for stdin",
    )
    parser.add_argument(
        "--metadata",
        type=Path,
        default=None,
        help="Path to metadata.json for alphabetical adjacency and long-tail scoring",
    )
    parser.add_argument(
        "--asn-tsv",
        type=Path,
        default=None,
        help="Optional offline IP-to-ASN TSV/CSV table for VPN/hosting ASN attribution",
    )
    parser.add_argument(
        "--canary-speaker",
        default=CANARY_SPEAKER_DEFAULT,
        help="Canary speaker name used as a zero-false-positive scraper trap",
    )
    parser.add_argument(
        "--min-score",
        type=int,
        default=60,
        help="Minimum risk score to display (default: 60)",
    )
    parser.add_argument(
        "--top",
        type=int,
        default=25,
        help="Maximum number of flagged cohorts to report (default: 25)",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON output",
    )
    args = parser.parse_args(argv)

    meta_path = args.metadata
    if meta_path is None:
        default_meta = Path("dist/json/metadata.json")
        if default_meta.is_file():
            meta_path = default_meta
    catalog = CatalogIndex.from_metadata_json(meta_path) if meta_path else CatalogIndex.empty()
    asn_lookup = AsnLookup.from_tsv(args.asn_tsv) if args.asn_tsv else AsnLookup()

    results = analyze_events(
        parse_log_lines(_iter_input_lines(args.logs)),
        catalog=catalog,
        asn_lookup=asn_lookup,
        canary_speaker=args.canary_speaker,
    )
    flagged = [item for item in results if item.score >= args.min_score][: args.top]

    if args.json:
        payload = [
            {
                "cohort_id": item.cohort_id,
                "kind": item.kind,
                "score": item.score,
                "verdict": item.verdict,
                "reasons": item.reasons,
                "unique_speakers": item.unique_speakers,
                "unique_headphones": item.unique_headphones,
                "v1_requests": item.v1_requests,
                "ui_asset_requests": item.ui_asset_requests,
                "distinct_ips": item.distinct_ips,
                "distinct_subnets": item.distinct_subnets,
                "asns": item.asns,
                "sample_ips": item.sample_ips,
                "top_user_agent": item.top_user_agent,
                "sample_speakers": item.sample_speakers,
            }
            for item in flagged
        ]
        sys.stdout.write(json.dumps(payload, indent=2) + "\n")
        return 0

    if not flagged:
        sys.stdout.write(f"No scraper cohorts above score >= {args.min_score}.\n")
        return 0

    for item in flagged:
        sys.stdout.write(
            f"[{item.verdict}] score={item.score} {item.cohort_id} ({item.kind})\n"
            f"  speakers={item.unique_speakers} headphones={item.unique_headphones} "
            f"v1_reqs={item.v1_requests} ui_assets={item.ui_asset_requests} "
            f"ips={item.distinct_ips} subnets={item.distinct_subnets}\n"
            f"  ips_sample={', '.join(item.sample_ips)}\n"
        )
        if item.asns:
            sys.stdout.write(f"  asns={', '.join(item.asns)}\n")
        if item.top_user_agent:
            sys.stdout.write(f"  ua={item.top_user_agent[:120]}\n")
        sys.stdout.write(f"  reasons={', '.join(item.reasons)}\n\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
