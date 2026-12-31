"""Replay the native measurement journeys on loopback, using a fresh process per case."""

import argparse
import base64
import copy
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import struct
import shutil
import subprocess
import tempfile
import time
import threading
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "crates/spinorama-native-ui/tests/fixtures/cambridge-lr-s-eac-cea2034.json"
GRAPH = "Early Reflections"
SPEAKER = "Cambridge Audio LR S"
STATIC = f"/speakers/{SPEAKER}/ErinsAudioCorner"
API = f"/v1/speaker/{SPEAKER}/version"
TOKEN = "local-replay-only"
PHOTO = (ROOT / "datas/icons/icon-eac-32x32.webp").read_bytes()


def replay(binary, output, scenario, viewport, style):
    combined = json.loads(FIXTURE.read_text())
    reference = copy.deepcopy(next(t for t in combined["data"] if t["name"] == GRAPH))
    reference["name"] = "Total Early Reflection"
    corrected = copy.deepcopy(reference)
    samples = struct.iter_unpack("<d", base64.b64decode(reference["y"]["bdata"]))
    corrected["y"]["bdata"] = base64.b64encode(
        b"".join(struct.pack("<d", value + 3.0) for (value,) in samples)
    ).decode()
    requests = []
    violations = []
    photo_paths = {f"/pictures/{SPEAKER}.webp"}
    if scenario in ("stale", "catalog"):
        name = "Fixture Monitor" if scenario == "stale" else "Fixture New Monitor"
        photo_paths.add(f"/pictures/{name}.webp")
    if scenario == "scroll":
        photo_paths.update(f"/pictures/Monitor {i:02}.webp" for i in range(1, 60))
    retry_path = "/pictures/Monitor 59.webp"  # First card in the scroll replay.

    def route(path, credential):
        if scenario == "stale" and path.startswith("/v1/speaker/"):
            _, _, _, speaker, _, version, _, *graph = path.split("/")
            if not graph:
                return 200, [GRAPH]
            if graph != [GRAPH]:
                return 404, {}
            if speaker == SPEAKER and version == "eac":
                phase = "compare" if (output / "compare-start").exists() else "speaker"
                (output / f"{phase}-held").touch()
                deadline = time.monotonic() + 25
                while not (output / f"{phase}-release").exists():
                    if time.monotonic() >= deadline:
                        return 408, {}
                    time.sleep(0.01)
            marker = {"eac": 0, "vendor": 6, "vendor2": 7}[version]
            marker += 0 if speaker == SPEAKER else 10
            return 200, {"data": [{"name": "Total Early Reflection", "x": [100, 1000, 10000],
                                    "y": [marker-1, marker, marker+1]}], "layout": combined["layout"]}
        if path.startswith("/v1/app/"):
            if scenario != "keyed" or credential != f"Bearer {TOKEN}":
                violations.append(f"Unexpected credential on {path}")
                return 403, {}
            path = path.replace("/v1/app/", "/v1/", 1)
            if path == f"{API}/eac/measurements":
                return 200, [GRAPH]
            if path == f"{API}/eac/measurements/{GRAPH}":
                return 200, {"data": [reference], "layout": combined["layout"]}
        elif credential:
            violations.append(f"Credential on {path}")
            return 403, {}
        if path.startswith(("http://", "https://")):
            violations.append(f"External request {path}")
        if scenario == "catalog" and path == "/v1/catalog/speakers":
            return 200, {"Fixture New Monitor": {"brand": "Fixture", "model": "New Monitor",
                         "default_measurement": "asr", "measurements": {"asr": {"origin": "ASR", "quality": "high"}}}}
        if path.startswith("/pictures/"):
            if path not in photo_paths:
                violations.append(f"Unknown product photo {path}")
                return 404, {}
            if scenario == "scroll" and path == retry_path and [path, 503] not in requests:
                return 503, {}
            return 200, PHOTO
        if scenario == "autoeq" and path == f"{API}/eac/measurements/CEA2034":
            return 200, combined
        if scenario in ("public","studio","autoeq"):
            if path == f"{STATIC}/index_eac.html":
                return 200, b'<a href="eac/Early%20Reflections.html"></a><a href="eac_eq/Early%20Reflections.html"></a>'
            if path == f"{STATIC}/eac/CEA2034.json":
                return 200, json.dumps(combined)
            if path == f"{API}/eac_eq/measurements/{GRAPH}":
                return 200, {"data": [corrected], "layout": combined["layout"]}
        if path.endswith((".webp", ".zip")):
            violations.append(f"Requested graph image {path}")
            return 404, {}
        return 404, {"error": "Unavailable in fixture"}

    class Handler(BaseHTTPRequestHandler):
        def do_CONNECT(self):
            violations.append(f"External connection {self.path}")
            self.send_error(403)

        def do_GET(self):
            path = unquote(urlsplit(self.path).path) if self.path.startswith("/") else self.path
            status, body = route(path, self.headers.get("Authorization"))
            requests.append([path, status])
            if isinstance(body, bytes):
                content_type = "image/webp" if body == PHOTO else "text/html"
            else:
                content_type = "application/json"
                body = json.dumps(body).encode()
            try:
                self.send_response(status)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Content-Type", content_type)
                self.end_headers()
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass  # Switching tabs can cancel an in-flight request.
            finally:
                if scenario == "stale" and path == f"{API}/eac/measurements/{GRAPH}":
                    phase = "compare" if (output / "compare-start").exists() else "speaker"
                    (output / f"{phase}-done").touch()

        def log_message(self, *_):
            pass

    output.mkdir(parents=True, exist_ok=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        base = f"http://127.0.0.1:{server.server_port}"
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        env = dict(os.environ, SPINORAMA_REPLAY_STYLE=style, SPINORAMA_APP_TOKEN=TOKEN if scenario == "keyed" else "")
        for key in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"):
            env[key] = env[key.lower()] = "127.0.0.1" if key == "NO_PROXY" else base
        flags = ["--dev", base + "/v1"]
        if scenario == "catalog":
            flags = []
            env["SPINORAMA_API_BASE"] = base + "/v1"
        try:
            result = subprocess.run(
                [binary, *flags, "--capture-visuals", output,
                 "--replay", scenario, viewport], env=env, timeout=90, check=False,
            )
        finally:
            server.shutdown()
            worker.join()
            (output / "requests.json").write_text(json.dumps(requests, indent=2) + "\n")
    if violations:
        raise RuntimeError("; ".join(violations))
    result.check_returncode()
    if scenario == "public":
        for request in [[f"{API}/eac/measurements/{GRAPH}", 404],
                        [f"{STATIC}/eac/{GRAPH}.json", 404], [f"{STATIC}/eac/CEA2034.json", 200]]:
            if request not in requests:
                raise RuntimeError(f"Missing recorded request {request}")
    if scenario == "private" and any(
        path.startswith("/v1/app/") or (path.endswith(".webp") and not path.startswith("/pictures/"))
        for path, _ in requests
    ):
        raise RuntimeError(f"Private anonymous measurement made disallowed requests: {requests}")

    if scenario == "autoeq" and [f"{API}/eac/measurements/CEA2034", 200] not in requests:
        raise RuntimeError("AutoEQ did not request the original CEA2034 measurement")
    if scenario == "keyed" and [f"/v1/app/speaker/{SPEAKER}/version/eac/measurements/{GRAPH}", 200] not in requests:
        raise RuntimeError("Keyed measurement did not load its authorized numerical data")
    if scenario == "scroll":
        statuses = [status for path, status in requests if path == retry_path]
        pictures = [path for path, status in requests if path in photo_paths and status == 200]
        if statuses != [503, 200] or len(pictures) < 2 or len(set(pictures)) != len(pictures):
            raise RuntimeError(f"Unexpected photo requests: {requests}")


def run_case(binary, output, scenario, viewport, style):
    with tempfile.TemporaryDirectory() as temp:
        try:
            replay(binary, Path(temp), scenario, viewport, style)
        finally:
            shutil.copytree(temp, output, dirs_exist_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/spinorama")
    parser.add_argument("--output", type=Path, default=ROOT / "target/native-replay")
    parser.add_argument("--case", choices=["public", "private", "keyed", "stale", "scroll", "studio", "autoeq", "catalog"])
    parser.add_argument("--matrix", action="store_true", help="Also replay dark theme with large text")
    args = parser.parse_args()
    cases = [("public", "desktop"), ("public", "phone"), ("private", "desktop"),
             ("keyed", "desktop"), ("stale", "desktop"), ("scroll", "phone"), ("studio", "desktop"), ("studio", "phone"), ("autoeq", "desktop"), ("autoeq", "phone"), ("catalog", "desktop")]
    for scenario, viewport in cases:
        if args.case and args.case != scenario:
            continue
        run_case(args.binary, args.output / scenario / viewport, scenario, viewport, "light")
        if args.matrix and scenario == "public":
            run_case(args.binary, args.output / "dark-large" / viewport, scenario, viewport, "dark-large")


if __name__ == "__main__":
    main()
