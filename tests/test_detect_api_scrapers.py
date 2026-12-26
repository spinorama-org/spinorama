"""Unit tests for the API database-scraper and VPN-rotation log detector."""

from __future__ import annotations

import json
from pathlib import Path
from urllib.parse import quote

from scripts.detect_api_scrapers import (
    AsnLookup,
    CatalogIndex,
    analyze_events,
    main,
    parse_log_lines,
)

CHROME_UA = (
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) "
    "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
)


def _nginx_line(
    ip: str,
    second_offset: int,
    path: str,
    *,
    ua: str = CHROME_UA,
    referer: str = "https://measurements.spinorama.org/app/",
    proto: str = "HTTP/2.0",
    ssl_proto: str = "TLSv1.3",
    ssl_curves: str = "X25519MLKEM768:X25519:P-256",
    sec_site: str = "same-origin",
    sec_mode: str = "cors",
    sec_ch_ua: str = '"Chromium";v="131"',
    accept_enc: str = "gzip, deflate, br, zstd",
    accept_lang: str = "en-US,en;q=0.9",
    has_sid: int = 1,
    cohort: str = "",
) -> str:
    minute = (second_offset // 60) % 60
    hour = (14 + second_offset // 3600) % 24
    sec = second_offset % 60
    ts = f"25/Dec/2026:{hour:02d}:{minute:02d}:{sec:02d} +0000"
    return (
        f'{ip} - - [{ts}] "GET {path} {proto}" 200 4096 "{referer}" "{ua}" '
        f"limit=- cache=MISS request_id=abc upstream_request_id=def "
        f'proto="{proto}" ssl_proto="{ssl_proto}" '
        f'ssl_cipher="TLS_AES_128_GCM_SHA256" ssl_curves="{ssl_curves}" '
        f'ssl_reused="r" sec_site="{sec_site}" sec_mode="{sec_mode}" '
        f'sec_dest="empty" sec_ch_ua=\'{sec_ch_ua}\' '
        f'accept_enc="{accept_enc}" accept_lang="{accept_lang}" '
        f'priority="u=1, i" has_sid={has_sid} cohort="{cohort}"'
    )


def _sample_catalog(tmp_path) -> CatalogIndex:
    speakers = {}
    for idx in range(60):
        name = f"Brand{idx:02d} Speaker{idx:02d}"
        pub = "20261201" if idx < 5 else "20180101"
        score = 8.5 if idx < 5 else 3.0
        speakers[name] = {
            "brand": f"Brand{idx:02d}",
            "model": f"Speaker{idx:02d}",
            "default_measurement": "asr",
            "measurements": {
                "asr": {
                    "origin": "ASR",
                    "review_published": pub,
                    "pref_rating": {"pref_score": score},
                }
            },
        }
    meta = tmp_path / "metadata.json"
    meta.write_text(json.dumps(speakers), encoding="utf-8")
    return CatalogIndex.from_metadata_json(meta)


def test_normal_human_browsing_even_on_vpn_is_not_flagged(tmp_path):
    catalog = _sample_catalog(tmp_path)
    asn_file = tmp_path / "asn.tsv"
    asn_file.write_text("185.159.157.0/24\tAS9009\tM247 Europe SRL\n", encoding="utf-8")
    asn_lookup = AsnLookup.from_tsv(asn_file)

    ip = "185.159.157.42"
    lines = [
        _nginx_line(ip, 0, "/app/index.html", cohort="hum1"),
        _nginx_line(ip, 1, "/json/native-catalog-v1.json", cohort="hum1"),
        _nginx_line(ip, 2, "/json/metadata.json?v=abc", cohort="hum1"),
    ]
    for pic_idx in range(12):
        lines.append(
            _nginx_line(ip, 3, f"/pictures/Brand{pic_idx:02d}%20Speaker{pic_idx:02d}.webp", cohort="hum1")
        )
    # Human browses 4 popular speakers with long reading pauses.
    offsets = [10, 45, 130, 290]
    for offset, idx in zip(offsets, [0, 2, 1, 3], strict=True):
        sp = quote(f"Brand{idx:02d} Speaker{idx:02d}")
        lines.append(_nginx_line(ip, offset, f"/v1/speaker/{sp}/version/asr/measurements", cohort="hum1"))
        lines.append(
            _nginx_line(ip, offset, f"/v1/speaker/{sp}/version/asr/measurements/CEA2034", cohort="hum1")
        )
        lines.append(
            _nginx_line(ip, offset, f"/v1/speaker/{sp}/version/asr/measurements/On%20Axis", cohort="hum1")
        )

    results = analyze_events(parse_log_lines(lines), catalog=catalog, asn_lookup=asn_lookup)
    assert results
    for item in results:
        assert item.verdict == "NORMAL_BROWSING", item
        assert item.score < 60


def test_fake_browser_python_bot_rotating_vpn_ips_is_detected(tmp_path):
    catalog = _sample_catalog(tmp_path)
    asn_file = tmp_path / "asn.tsv"
    asn_file.write_text(
        "185.159.156.0/24\tAS9009\tM247 Ltd\n"
        "193.32.126.0/24\tAS60068\tDatacamp Limited\n"
        "146.70.99.0/24\tAS9009\tM247 Ltd\n"
        "212.102.35.0/24\tAS60068\tDatacamp Limited\n",
        encoding="utf-8",
    )
    asn_lookup = AsnLookup.from_tsv(asn_file)
    vpn_ips = ["185.159.156.10", "193.32.126.22", "146.70.99.77", "212.102.35.8"]

    # Python requests spoofing Chrome UA: HTTP/1.1, OpenSSL curves, no zstd, no Sec-Fetch,
    # no spin_sid cookie, rotating VPN IP every 5 speakers in alphabetical order!
    lines = []
    for idx in range(24):
        ip = vpn_ips[(idx // 6) % len(vpn_ips)]
        sp = quote(f"Brand{idx + 10:02d} Speaker{idx + 10:02d}")
        lines.append(
            _nginx_line(
                ip,
                idx * 2,
                f"/v1/speaker/{sp}/version/asr/measurements/CEA2034",
                proto="HTTP/1.1",
                ssl_curves="P-256:P-384:P-521",
                sec_site="",
                sec_mode="",
                sec_ch_ua="",
                accept_enc="gzip, deflate",
                has_sid=0,
            )
        )

    results = analyze_events(parse_log_lines(lines), catalog=catalog, asn_lookup=asn_lookup)
    fp_hits = [r for r in results if r.kind == "soft_fingerprint"]
    assert fp_hits, "expected cross-IP soft_fingerprint cohort"
    top = fp_hits[0]
    assert top.verdict == "VPN_ROTATING_BOT"
    assert top.score >= 150
    assert top.distinct_subnets == 4
    assert top.unique_speakers == 24
    joined = " ".join(top.reasons)
    assert "cross_ip_sequential_catalog_walk" in joined
    assert "browser_ua_over_http1_tls" in joined
    assert "chrome124_missing_zstd_encoding" in joined
    assert "browser_v1_without_wasm_session" in joined


def test_canary_speaker_and_cli_json_output(tmp_path, capsys):
    log_path = tmp_path / "access.log"
    log_path.write_text(
        _nginx_line(
            "203.0.113.9",
            10,
            "/v1/speaker/Spinorama%20Calibration%20Canary/version/asr/measurements/CEA2034",
            has_sid=0,
        )
        + "\n",
        encoding="utf-8",
    )
    rc = main([str(log_path), "--json"])
    assert rc == 0
    payload = json.loads(capsys.readouterr().out)
    assert len(payload) == 1
    assert payload[0]["score"] >= 120
    assert any("canary_speaker_hit" in r for r in payload[0]["reasons"])


def test_robots_txt_disallows_graph_render_and_bulk_scrapers():
    robots_src = (
        Path(__file__).resolve().parents[1] / "src/website/robots.txt"
    ).read_text(encoding="utf-8")
    for expected in (
        "Disallow: /graph-render/",
        "Disallow: /compare-render/",
        "Disallow: /graph.webp",
        "Disallow: /compare.webp",
        "Disallow: /v1/",
        "User-agent: WiiMSpeakerInventory",
        "User-agent: ElevenlabsCrawler",
        "User-agent: ExaSearchBot",
        "User-agent: ShapBot",
    ):
        assert expected in robots_src


def test_no_referer_graph_render_harvest_is_flagged(tmp_path):
    catalog = _sample_catalog(tmp_path)
    lines = [
        _nginx_line(
            "38.84.166.48",
            idx * 2,
            f"/graph-render/graph.webp?measurement=CEA2034&speaker={quote(f'Brand{idx + 10:02d} Speaker{idx + 10:02d}')}&origin=ASR&version=asr&w=1400",
            ua="WiiMSpeakerInventory",
            referer="-",
        )
        for idx in range(40)
    ]
    results = analyze_events(parse_log_lines(lines), catalog=catalog)
    assert results
    assert results[0].score >= 140
    assert results[0].unique_speakers == 40

