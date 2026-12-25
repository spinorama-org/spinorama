#!/usr/bin/env python3
"""Serve the local site, optionally with the graph-rendering API."""

import argparse
import http.client
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

ROOT = Path(__file__).resolve().parents[1]


class UnixHTTPConnection(http.client.HTTPConnection):
    def __init__(self, path):
        super().__init__("localhost", timeout=120)
        self.path = path

    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(self.timeout)
        self.sock.connect(self.path)


class CORSRequestHandler(SimpleHTTPRequestHandler):
    """Serve local files and forward graph requests to the local API."""

    graph_socket = None
    live_graph_scripts = True

    def do_GET(self):
        path_only = self.path.split("?", 1)[0]
        if self.graph_socket and (path_only.startswith("/v1/") or path_only in (
            "/graph-render/graph.webp",
            "/compare-render/compare.webp",
            "/compare-render/paired-v1.zip",
        )):
            self.proxy_graph()
            return
        if self.graph_socket and re.fullmatch(
            r"/js/meta-v[0-9]+(?:\.min)?\.js", self.path.split("?", 1)[0]
        ):
            path = Path(self.translate_path(self.path))
            if path.is_file():
                source = path.read_text(encoding="utf-8")
                host, port = self.server.server_address[:2]
                source = re.sub(
                    r"export\s+const\s+urlSite\s*=[^;]+;",
                    f"export const urlSite = 'http://{host}:{port}/';",
                    source,
                    count=1,
                )
                self.send_javascript(source.encode("utf-8"))
                return
        if self.graph_socket and self.live_graph_scripts:
            match = re.fullmatch(
                r"/js/(theme|customization|graph_options|graph_preferences|wasm_redirect)(?:-v[0-9]+(?:\.min)?)?\.js",
                self.path.split("?", 1)[0],
            )
            if match:
                source = (ROOT / "src/website" / f"{match.group(1)}.js").read_text(encoding="utf-8")
                self.send_javascript(source.encode("utf-8"))
                return
        super().do_GET()

    def send_javascript(self, data):
        self.send_response(200)
        self.send_header("Content-Type", "text/javascript; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        path_only = self.path.split("?", 1)[0]
        if self.graph_socket and path_only.startswith("/v1/"):
            self.proxy_graph(method="POST")
            return
        self.send_error(405, "Method Not Allowed")

    def proxy_graph(self, method="GET"):
        connection = UnixHTTPConnection(self.graph_socket)
        try:
            body_out = None
            if method == "POST":
                length = int(self.headers.get("Content-Length") or "0")
                body_out = self.rfile.read(length) if length > 0 else b""
            forwarded = {}
            for name in (
                "Authorization",
                "Cookie",
                "Content-Type",
                "User-Agent",
                "Referer",
                "Origin",
                "Accept-Encoding",
                "Accept-Language",
                "Sec-Fetch-Site",
                "Sec-Fetch-Mode",
                "Sec-Fetch-Dest",
                "Sec-CH-UA",
                "Priority",
                "X-Spin-Session",
            ):
                value = self.headers.get(name)
                if value:
                    forwarded[name] = value
            if body_out is not None:
                forwarded["Content-Length"] = str(len(body_out))
            client_ip = self.client_address[0] if getattr(self, "client_address", None) else "127.0.0.1"
            forwarded["X-Real-IP"] = client_ip
            connection.request(method, self.path, body=body_out, headers=forwarded)
            response = connection.getresponse()
            body = response.read()
            self.send_response(response.status)
            for name in ("Content-Type", "Retry-After", "Link", "Set-Cookie"):
                value = response.getheader(name)
                if value:
                    self.send_header(name, value)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except OSError as error:
            self.send_error(502, f"Graph API unavailable: {error}")
        finally:
            connection.close()

    def do_OPTIONS(self):
        self.send_response(204)
        self.end_headers()

    def end_headers(self):
        origin = self.headers.get("Origin")
        self.send_header("Access-Control-Allow-Origin", origin or "*")
        if origin:
            self.send_header("Vary", "Origin")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, HEAD, OPTIONS")
        requested_headers = self.headers.get("Access-Control-Request-Headers")
        if requested_headers:
            self.send_header("Access-Control-Allow-Headers", requested_headers)
        self.send_header("Access-Control-Max-Age", "600")
        self.send_header("Cache-Control", "no-store, no-cache, must-revalidate")
        super().end_headers()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ip", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--graph-api", type=Path, help="local spinorama-api executable")
    parser.add_argument(
        "--built-graph-scripts",
        action="store_true",
        help="serve built JavaScript instead of source files",
    )
    args = parser.parse_args()
    if args.graph_api and args.ip not in ("127.0.0.1", "localhost", "::1"):
        parser.error("graph development mode must bind to localhost")
    with tempfile.TemporaryDirectory(prefix="spin-graph-") as temp:
        process = None
        try:
            if args.graph_api:
                # Prefer the full catalogue so restricted measurements
                # stay reachable while developing; dist/json omits them.
                metadata = ROOT / "dist-private/json/metadata.json"
                if not metadata.is_file():
                    metadata = ROOT / "dist/json/metadata.json"
                if not metadata.is_file():
                    parser.error("dist/json/metadata.json is missing; build the site first")
                root = Path(temp)
                (root / "assets").mkdir()
                (root / "assets/metadata.json").symlink_to(metadata)
                headphones = ROOT / "dist/json/headphone_metadata.json"
                if headphones.is_file():
                    (root / "assets/headphone_metadata.json").symlink_to(headphones)
                    (root / "assets/headphones").symlink_to(ROOT / "datas/headphones")
                socket_path = root / "api.sock"
                env = os.environ.copy()
                env.update(
                    {
                        "SPINORAMA_API_FILES": str(root),
                        "SPINORAMA_SPINFILES": str(ROOT / "dist-private/speakers"),
                        "SPINORAMA_HEADPHONE_GRAPH_FILES": str(ROOT / "dist-private/headphones"),
                        "SPINORAMA_API_BIND": f"unix:{socket_path}",
                        "SPINORAMA_COMPARE_CACHE": str(root / "cache"),
                    }
                )
                process = subprocess.Popen([str(args.graph_api.resolve()), "serve"], env=env)  # noqa: S603
                for _ in range(200):
                    if process.poll() is not None:
                        message = "graph API exited during startup"
                        raise RuntimeError(message)
                    if socket_path.exists():
                        break
                    time.sleep(0.05)
                else:
                    message = "graph API did not start"
                    raise RuntimeError(message)
                CORSRequestHandler.graph_socket = str(socket_path)
                CORSRequestHandler.live_graph_scripts = not args.built_graph_scripts
            with ThreadingHTTPServer((args.ip, args.port), CORSRequestHandler) as server:
                print(f"Serving http://{args.ip}:{args.port}", flush=True)
                server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            if process:
                process.terminate()
                process.wait(timeout=5)
    return 0


if __name__ == "__main__":
    sys.exit(main())
