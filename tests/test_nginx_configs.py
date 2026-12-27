"""Validate tracked nginx configs with real `nginx -t`, structural invariants, and live routing."""

# ruff: noqa: S603 - Subprocesses invoke local nginx against test-owned temp configs.

import errno
from http.client import HTTPConnection
from pathlib import Path
import re
import shutil
import socket
import subprocess
import time

import pytest

ROOT = Path(__file__).resolve().parents[1]
NGINX_DIR = ROOT / "conf/etc/nginx"

ACTIVE_SITES = (
    "spinorama-dev",
    "measurements-dev",
    "spinorama-prod",
    "measurements-prod",
    "spinorama-api",
)

ACTIVE_CONF_D = (
    "bot-protection.conf",
    "gzip.conf",
)

ACTIVE_SNIPPETS = (
    "bot-protection-server.conf",
    "deny-repository-metadata.conf",
    "portal-redirects-dev.conf",
    "portal-redirects-prod.conf",
    "spinorama-dev-cache.conf",
)

SYNTHETIC_HEADERS_STRICT = """add_header Strict-Transport-Security "max-age=31536000; includeSubDomains" always;
add_header X-Content-Type-Options "nosniff" always;
add_header Referrer-Policy "strict-origin-when-cross-origin" always;
"""


def _strip_comments(text: str) -> str:
    return "\n".join(line.split("#", 1)[0] for line in text.splitlines())


def _extract_location_blocks(text: str) -> list[tuple[str, str]]:
    """Return (header, direct_body) for every nginx location block, excluding nested location bodies."""
    cleaned = _strip_comments(text)
    blocks: list[tuple[str, str]] = []
    pos = 0
    pattern = re.compile(r"\blocation\b[^{;]*\{")
    while True:
        match = pattern.search(cleaned, pos)
        if not match:
            break
        header = match.group(0)[:-1].strip()
        start = match.end()
        depth = 1
        i = start
        while i < len(cleaned) and depth > 0:
            if cleaned[i] == "{":
                depth += 1
            elif cleaned[i] == "}":
                depth -= 1
            i += 1
        full_body = cleaned[start : i - 1]
        # Strip nested location blocks when inspecting direct directives of this block,
        # while still recursing so nested blocks are checked on subsequent iterations.
        direct_parts: list[str] = []
        j = 0
        while j < len(full_body):
            nested = pattern.search(full_body, j)
            if not nested:
                direct_parts.append(full_body[j:])
                break
            direct_parts.append(full_body[j : nested.start()])
            ndepth = 1
            k = nested.end()
            while k < len(full_body) and ndepth > 0:
                if full_body[k] == "{":
                    ndepth += 1
                elif full_body[k] == "}":
                    ndepth -= 1
                k += 1
            j = k
        blocks.append((header, "".join(direct_parts)))
        pos = start
    return blocks


def _rewrite_for_local_nginx(
    text: str,
    etc_nginx: Path,
    web_root: Path,
    cache_dir: Path,
    port: int,
    *,
    is_site: bool = False,
) -> str:
    """Adapt host paths and TLS listeners so real local nginx can parse and serve the vhosts."""
    out_lines: list[str] = []
    replaced_listen = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith(
            (
                "ssl_certificate",
                "ssl_stapling",
                "ssl_dhparam",
                "http2 ",
                "access_log ",
                "error_log ",
            )
        ):
            continue
        if stripped.startswith("include /etc/letsencrypt/"):
            continue
        if is_site and stripped.startswith("listen "):
            if "443" in stripped:
                if not replaced_listen:
                    out_lines.append(f"    listen 127.0.0.1:{port};")
                    replaced_listen = True
                continue
            # Keep port-80 redirect servers off privileged ports during local nginx -t.
            if "[::]:80" in stripped:
                continue
            out_lines.append(f"    listen 127.0.0.1:{port + 1};")
            continue
        line = line.replace("/etc/nginx/", f"{etc_nginx}/")
        line = line.replace("/var/cache/nginx/spinorama-compare", str(cache_dir))
        line = line.replace("/var/www/html/spinorama-dev", str(web_root))
        line = line.replace("/var/www/html/spinorama-prod", str(web_root))
        line = line.replace(
            "unix:/home/spin/run/api-proxy/api.sock",
            "unix:/tmp/spinorama-nginx-test-api.sock",
        )
        out_lines.append(line)
    return "\n".join(out_lines) + "\n"


def _build_local_nginx_tree(tmp_path: Path, port: int, sites: tuple[str, ...] = ACTIVE_SITES) -> Path:
    etc_nginx = tmp_path / "etc/nginx"
    web_root = tmp_path / "www"
    cache_dir = tmp_path / "cache"
    for sub in ("conf.d", "snippets", "sites-available"):
        (etc_nginx / sub).mkdir(parents=True, exist_ok=True)
    web_root.mkdir(parents=True, exist_ok=True)
    cache_dir.mkdir(parents=True, exist_ok=True)

    (etc_nginx / "conf.d/headers-strict.conf").write_text(SYNTHETIC_HEADERS_STRICT)
    for name in ACTIVE_CONF_D:
        text = (NGINX_DIR / "conf.d" / name).read_text()
        (etc_nginx / "conf.d" / name).write_text(
            _rewrite_for_local_nginx(text, etc_nginx, web_root, cache_dir, port)
        )
    for name in ACTIVE_SNIPPETS:
        text = (NGINX_DIR / "snippets" / name).read_text()
        (etc_nginx / "snippets" / name).write_text(
            _rewrite_for_local_nginx(text, etc_nginx, web_root, cache_dir, port)
        )
    for name in sites:
        text = (NGINX_DIR / "sites-available" / name).read_text()
        (etc_nginx / "sites-available" / name).write_text(
            _rewrite_for_local_nginx(text, etc_nginx, web_root, cache_dir, port, is_site=True)
        )

    site_includes = "\n".join(
        f"    include {etc_nginx}/sites-available/{name};" for name in sites
    )
    main_conf = tmp_path / "nginx.conf"
    main_conf.write_text(
        f"""daemon off;
pid {tmp_path}/nginx.pid;
error_log {tmp_path}/error.log warn;
events {{ worker_connections 128; }}
http {{
    default_type application/octet-stream;
    access_log off;
    client_body_temp_path {tmp_path}/body;
    proxy_temp_path {tmp_path}/proxy;
    fastcgi_temp_path {tmp_path}/fastcgi;
    uwsgi_temp_path {tmp_path}/uwsgi;
    scgi_temp_path {tmp_path}/scgi;
    include {etc_nginx}/conf.d/bot-protection.conf;
    include {etc_nginx}/conf.d/gzip.conf;
{site_includes}
}}
"""
    )
    return main_conf


def test_every_location_with_add_header_reincludes_headers_strict():
    """In nginx, any location-level add_header drops all server-level add_header directives."""
    targets = [NGINX_DIR / "sites-available" / s for s in ACTIVE_SITES] + [
        NGINX_DIR / "snippets" / s for s in ACTIVE_SNIPPETS
    ]
    violations: list[str] = []
    for path in targets:
        text = path.read_text()
        for header, body in _extract_location_blocks(text):
            if not re.search(r"\badd_header\b", body):
                continue
            if "include /etc/nginx/conf.d/headers-strict.conf;" not in body:
                violations.append(f"{path.relative_to(ROOT)} :: {header}")
    assert not violations, (
        "Location blocks using add_header must re-include "
        "/etc/nginx/conf.d/headers-strict.conf so HSTS/CSP/nosniff are not silently dropped:\n"
        + "\n".join(violations)
    )


def test_no_unsupported_brotli_directives_in_active_configs():
    """Neither dev nor prod nginx loads ngx_http_brotli; brotli_static breaks nginx -t."""
    targets = (
        [NGINX_DIR / "sites-available" / s for s in ACTIVE_SITES]
        + [NGINX_DIR / "snippets" / s for s in ACTIVE_SNIPPETS]
        + [NGINX_DIR / "conf.d" / c for c in ACTIVE_CONF_D]
    )
    violations: list[str] = []
    for path in targets:
        cleaned = _strip_comments(path.read_text())
        if re.search(r"\bbrotli(?:_static|_types|_comp_level)?\b", cleaned):
            violations.append(str(path.relative_to(ROOT)))
    assert not violations, f"Unsupported brotli directive found in: {violations}"


def test_nginx_syntax_check_passes_for_all_dev_and_prod_configs(tmp_path):
    """Run real `nginx -t` over all tracked dev and prod vhosts and snippets."""
    nginx = shutil.which("nginx")
    if not nginx:
        pytest.skip("nginx unavailable")
    main_conf = _build_local_nginx_tree(tmp_path, port=18080)
    result = subprocess.run(
        [nginx, "-t", "-e", str(tmp_path / "error.log"), "-p", str(tmp_path), "-c", str(main_conf)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stdout + result.stderr


@pytest.mark.parametrize(
    "bad_snippet",
    [
        "location /bad/ { brotli_static on; }",
        r"location ~* \.(?:[0-9a-f]{8,}\.wasm)$ { return 200; }",
    ],
    ids=["brotli_static_without_module", "unquoted_regex_quantifier_brace"],
)
def test_nginx_syntax_harness_rejects_known_past_breakages(tmp_path, bad_snippet):
    """Negative self-test: prove our nginx -t harness catches past production breakages."""
    nginx = shutil.which("nginx")
    if not nginx:
        pytest.skip("nginx unavailable")
    conf = tmp_path / "bad.conf"
    conf.write_text(
        f"""pid {tmp_path}/nginx.pid;
error_log {tmp_path}/error.log warn;
events {{ worker_connections 64; }}
http {{
    server {{
        listen 127.0.0.1:18089;
        {bad_snippet}
    }}
}}
"""
    )
    result = subprocess.run(
        [nginx, "-t", "-e", str(tmp_path / "error.log"), "-p", str(tmp_path), "-c", str(conf)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode != 0, f"Expected nginx -t to reject: {bad_snippet}"


def test_live_nginx_portal_redirects_and_wasm_headers(tmp_path):
    """Boot real nginx with dev & prod vhosts and verify /app/ redirects and COOP/COEP + HSTS."""
    nginx = shutil.which("nginx")
    if not nginx:
        pytest.skip("nginx unavailable")
    try:
        with socket.socket() as s1, socket.socket() as s2:
            s1.bind(("127.0.0.1", 0))
            port = s1.getsockname()[1]
            # Reserve port+1 for the rewritten HTTP->HTTPS redirect servers if available.
            try:
                s2.bind(("127.0.0.1", port + 1))
            except OSError:
                pass
    except OSError as exc:
        if exc.errno in (errno.EACCES, errno.EPERM):
            pytest.skip("local socket binding is not permitted")
        raise

    sites = ("spinorama-dev", "measurements-dev", "spinorama-prod", "measurements-prod")
    main_conf = _build_local_nginx_tree(tmp_path, port=port, sites=sites)
    web_root = tmp_path / "www"
    (web_root / "portal").mkdir(parents=True, exist_ok=True)
    (web_root / "portal/index.html").write_text("portal-root")
    (web_root / "measurements_home.html").write_text("measurements-home")
    (web_root / "app").mkdir(parents=True, exist_ok=True)
    (web_root / "app/index.html").write_text("wasm-app")
    (web_root / "app/spinorama_bg.0123456789.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00")

    proc = subprocess.Popen(
        [nginx, "-e", str(tmp_path / "error.log"), "-p", str(tmp_path), "-c", str(main_conf)],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    try:
        for _ in range(100):
            if proc.poll() is not None:
                pytest.fail(proc.stderr.read().decode())
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=0.1):
                    break
            except OSError:
                time.sleep(0.02)

        def get(host: str, path: str):
            conn = HTTPConnection("127.0.0.1", port, timeout=2)
            conn.request("GET", path, headers={"Host": host})
            resp = conn.getresponse()
            body = resp.read()
            headers = {k.lower(): v for k, v in resp.getheaders()}
            conn.close()
            return resp.status, headers, body

        # 1. Portal hosts must 301-redirect /app/ to measurements.* (never shadowed by ^~ /app/).
        status, headers, _ = get("dev.spinorama.org", "/app/")
        assert status == 301
        assert headers["location"] == "https://measurements.dev.spinorama.org/app/"

        status, headers, _ = get("www.spinorama.org", "/app/")
        assert status == 301
        assert headers["location"] == "https://measurements.spinorama.org/app/"

        # 2. Portal root vs measurements root.
        status, _, body = get("dev.spinorama.org", "/")
        assert status == 200 and body == b"portal-root"

        status, _, body = get("measurements.dev.spinorama.org", "/")
        assert status == 200 and body == b"measurements-home"

        # 3. /app/ and hashed WASM bundles on both dev and prod measurements hosts must serve
        # COOP + COEP + CORP AND preserve headers-strict.conf (HSTS, X-Content-Type-Options).
        for host, entry_cache in (
            ("measurements.dev.spinorama.org", "no-store"),
            ("measurements.spinorama.org", "public, no-cache"),
        ):
            status, headers, body = get(host, "/app/")
            assert status == 200, (host, status)
            assert body == b"wasm-app"
            assert headers.get("cross-origin-opener-policy") == "same-origin"
            assert headers.get("cross-origin-embedder-policy") == "require-corp"
            assert headers.get("cross-origin-resource-policy") == "same-origin"
            assert "strict-transport-security" in headers
            assert headers.get("x-content-type-options") == "nosniff"
            assert headers.get("cache-control") == entry_cache

            status, headers, _ = get(host, "/app/spinorama_bg.0123456789.wasm")
            assert status == 200, (host, status)
            assert headers.get("cross-origin-opener-policy") == "same-origin"
            assert headers.get("cross-origin-embedder-policy") == "require-corp"
            assert headers.get("cross-origin-resource-policy") == "same-origin"
            assert "strict-transport-security" in headers
            assert headers.get("x-content-type-options") == "nosniff"
            assert "immutable" in headers.get("cache-control", "")
    finally:
        proc.terminate()
        proc.wait(timeout=5)


def test_install_nginx_prod_uses_reload_or_restart():
    """systemctl reload fails when nginx is stopped; reload-or-restart handles both states."""
    text = (ROOT / "scripts/install_nginx_prod.sh").read_text()
    assert "systemctl reload-or-restart nginx" in text
    assert not re.search(r"\bsystemctl\s+reload\s+nginx\b", text)


def test_build_wasm_staging_directory_is_world_readable():
    """mktemp -d defaults to 0700, which causes nginx 403 Forbidden once rsynced to /var/www."""
    justfile = (ROOT / "Justfile").read_text()
    match = re.search(r"^build-wasm:\n((?:    .*\n|\n)+)", justfile, re.MULTILINE)
    assert match, "build-wasm recipe not found in Justfile"
    body = match.group(1)
    assert "mktemp -d" in body
    assert re.search(r"\bchmod\s+(?:755|0755|a\+rX)\b", body), (
        "build-wasm must chmod its mktemp -d staging directory to 755 (or a+rX) "
        "before syncing to nginx"
    )
