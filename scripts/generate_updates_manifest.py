#!/usr/bin/env python3
"""Generate, sign, and verify the centralized simple-update manifest (`conf/updates.json`).

Uses OpenSSL's Ed25519 implementation (RFC 8410 DER encoding) so signing and
verification require only the Python standard library and `openssl`, without
ever passing private key bytes on command-line arguments or printing them.

Key format matches `simple-update`:
- Private key file (`0600`): lowercase 64-hex Ed25519 32-byte seed.
- Public key file (`0644`): lowercase 64-hex Ed25519 32-byte verifying key.
"""

from __future__ import annotations

import argparse
import base64
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_SOURCES = ROOT / "conf/updates-sources.json"
DEFAULT_OUTPUT = ROOT / "conf/updates.json"
DEFAULT_KEY_ID = "spinorama-2026"
DEFAULT_KEY_PATH = Path.home() / ".config/spinorama/update-signing-spinorama-2026.key"
DEFAULT_PUB_PATH = Path.home() / ".config/spinorama/update-signing-spinorama-2026.pub"

# RFC 8410 fixed DER prefixes for raw 32-byte Ed25519 keys.
_ED25519_PKCS8_PREFIX = bytes.fromhex("302e020100300506032b657004220420")
_ED25519_SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")
_SHA256_RE = re.compile(r"^[0-9a-f]{64}$")


def _write_mode_0600(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        os.write(fd, data)
    finally:
        os.close(fd)
    os.chmod(path, 0o600)


def _decode_32byte_hex(raw: str, label: str) -> bytes:
    cleaned = raw.strip().lower()
    if not _SHA256_RE.fullmatch(cleaned):
        raise ValueError(f"{label} must be 64 lowercase hex characters")
    return bytes.fromhex(cleaned)


def generate_keypair(key_path: Path, pub_path: Path, *, force: bool = False) -> str:
    """Generate an Ed25519 keypair, write private (0600) and public (0644), return pub hex."""
    if key_path.exists() and not force:
        raise FileExistsError(
            f"Refusing to overwrite existing signing key at {key_path} (pass --force to replace)"
        )
    priv_der = subprocess.run(
        ["openssl", "genpkey", "-algorithm", "ED25519", "-outform", "DER"],
        check=True,
        capture_output=True,
    ).stdout
    if len(priv_der) != 48 or not priv_der.startswith(_ED25519_PKCS8_PREFIX):
        raise RuntimeError(f"Unexpected Ed25519 PKCS#8 DER length: {len(priv_der)}")
    priv_seed = priv_der[16:48]

    pub_der = subprocess.run(
        ["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
        input=priv_der,
        check=True,
        capture_output=True,
    ).stdout
    if len(pub_der) != 44 or not pub_der.startswith(_ED25519_SPKI_PREFIX):
        raise RuntimeError(f"Unexpected Ed25519 SPKI DER length: {len(pub_der)}")
    pub_bytes = pub_der[12:44]

    _write_mode_0600(key_path, (priv_seed.hex() + "\n").encode("ascii"))
    pub_path.parent.mkdir(parents=True, exist_ok=True)
    pub_path.write_text(pub_bytes.hex() + "\n", encoding="ascii")
    os.chmod(pub_path, 0o644)
    return pub_bytes.hex()


def derive_public_key_hex(priv_seed: bytes) -> str:
    """Derive the 32-byte Ed25519 public key hex from a 32-byte private seed."""
    priv_der = _ED25519_PKCS8_PREFIX + priv_seed
    pub_der = subprocess.run(
        ["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
        input=priv_der,
        check=True,
        capture_output=True,
    ).stdout
    if len(pub_der) != 44 or not pub_der.startswith(_ED25519_SPKI_PREFIX):
        raise RuntimeError(f"Unexpected Ed25519 SPKI DER length: {len(pub_der)}")
    return pub_der[12:44].hex()


def sign_ed25519_base64(payload: bytes, priv_seed: bytes) -> str:
    """Sign raw bytes with Ed25519 using a temporary 0600 DER keyfile; return base64."""
    priv_der = _ED25519_PKCS8_PREFIX + priv_seed
    with tempfile.TemporaryDirectory(prefix="spinorama-sign-") as tmp:
        tmp_dir = Path(tmp)
        os.chmod(tmp_dir, 0o700)
        key_file = tmp_dir / "key.der"
        msg_file = tmp_dir / "msg.bin"
        sig_file = tmp_dir / "sig.bin"
        _write_mode_0600(key_file, priv_der)
        msg_file.write_bytes(payload)
        subprocess.run(
            [
                "openssl",
                "pkeyutl",
                "-sign",
                "-rawin",
                "-keyform",
                "DER",
                "-inkey",
                str(key_file),
                "-in",
                str(msg_file),
                "-out",
                str(sig_file),
            ],
            check=True,
            capture_output=True,
        )
        sig_bytes = sig_file.read_bytes()
    if len(sig_bytes) != 64:
        raise RuntimeError(f"Expected 64-byte Ed25519 signature, got {len(sig_bytes)}")
    return base64.b64encode(sig_bytes).decode("ascii")


def verify_ed25519_base64(payload: bytes, sig_b64: str, pub_bytes: bytes) -> bool:
    """Verify a base64 Ed25519 signature over raw payload bytes."""
    try:
        sig_bytes = base64.b64decode(sig_b64.strip(), validate=True)
    except ValueError:
        return False
    if len(sig_bytes) != 64:
        return False
    pub_der = _ED25519_SPKI_PREFIX + pub_bytes
    with tempfile.TemporaryDirectory(prefix="spinorama-verify-") as tmp:
        tmp_dir = Path(tmp)
        pub_file = tmp_dir / "pub.der"
        msg_file = tmp_dir / "msg.bin"
        sig_file = tmp_dir / "sig.bin"
        pub_file.write_bytes(pub_der)
        msg_file.write_bytes(payload)
        sig_file.write_bytes(sig_bytes)
        result = subprocess.run(
            [
                "openssl",
                "pkeyutl",
                "-verify",
                "-rawin",
                "-pubin",
                "-keyform",
                "DER",
                "-inkey",
                str(pub_file),
                "-in",
                str(msg_file),
                "-sigfile",
                str(sig_file),
            ],
            check=False,
            capture_output=True,
        )
    return result.returncode == 0


def build_cyclonedx_sbom(
    *,
    app_id: str,
    version: str,
    platform: str,
    filename: str,
    download_url: str,
    sha256_hex: str,
    generated_at: str,
) -> str:
    """Construct a compact deterministic CycloneDX 1.5 JSON SBOM bound to the package SHA-256."""
    doc = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "timestamp": generated_at,
            "component": {
                "type": "application",
                "name": app_id,
                "version": version,
            },
        },
        "components": [
            {
                "type": "application",
                "name": filename,
                "version": version,
                "description": f"{app_id} {version} binary artifact for {platform}",
                "hashes": [
                    {
                        "alg": "SHA-256",
                        "content": sha256_hex,
                    }
                ],
                "externalReferences": [
                    {
                        "type": "distribution",
                        "url": download_url,
                    }
                ],
            }
        ],
    }
    return json.dumps(doc, separators=(",", ":"), sort_keys=True)


def generate_manifest(
    sources: dict,
    priv_seed: bytes,
    *,
    key_id: str | None = None,
    generated_at: str | None = None,
) -> dict:
    """Build and sign a `simple-update` schema v1 manifest from source definitions."""
    timestamp = generated_at or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    effective_key_id = key_id or sources.get("public_key_id") or DEFAULT_KEY_ID
    apps_out: dict[str, dict] = {}

    for app_id, app_src in sources["apps"].items():
        version = app_src["latest_version"]
        platforms_out: dict[str, dict] = {}
        for platform, pkg_src in app_src.get("platforms", {}).items():
            url = pkg_src["url"]
            if not url.startswith("https://"):
                raise ValueError(f"{app_id}/{platform}: URL must be https://")
            pkg_sha = pkg_src["sha256"].strip().lower()
            if not _SHA256_RE.fullmatch(pkg_sha):
                raise ValueError(f"{app_id}/{platform}: invalid sha256 digest")
            size_bytes = int(pkg_src["size_bytes"])
            if size_bytes <= 0:
                raise ValueError(f"{app_id}/{platform}: size_bytes must be positive")
            filename = url.rsplit("/", 1)[-1]
            sbom_inline = build_cyclonedx_sbom(
                app_id=app_id,
                version=version,
                platform=platform,
                filename=filename,
                download_url=url,
                sha256_hex=pkg_sha,
                generated_at=timestamp,
            )
            sbom_bytes = sbom_inline.encode("utf-8")
            sbom_sha = hashlib.sha256(sbom_bytes).hexdigest()
            signature = sign_ed25519_base64(sbom_bytes, priv_seed)
            platforms_out[platform] = {
                "url": url,
                "sha256": pkg_sha,
                "size_bytes": size_bytes,
                "sbom": {
                    "format": "cyclonedx-json",
                    "inline": sbom_inline,
                    "sha256": sbom_sha,
                    "signature": signature,
                    "public_key_id": effective_key_id,
                },
            }

        entry: dict = {
            "latest_version": version,
            "channel": app_src.get("channel", "stable"),
        }
        for optional_key in ("github_repo", "release_notes_url", "notes", "min_supported_version"):
            if optional_key in app_src and app_src[optional_key] is not None:
                entry[optional_key] = app_src[optional_key]
        entry["platforms"] = platforms_out
        apps_out[app_id] = entry

    return {
        "schema_version": 1,
        "generated_at": timestamp,
        "default_source": sources.get("default_source", "manifest"),
        "apps": apps_out,
    }


def verify_manifest(manifest: dict, trusted_keys: dict[str, bytes]) -> tuple[int, list[str]]:
    """Verify every app/platform SBOM digest, Ed25519 signature, and package hash binding."""
    errors: list[str] = []
    verified_count = 0
    if manifest.get("schema_version") != 1:
        errors.append(f"unexpected schema_version: {manifest.get('schema_version')!r}")
    if manifest.get("default_source", "manifest") not in {"manifest", "github"}:
        errors.append(f"invalid default_source: {manifest.get('default_source')!r}")
    apps = manifest.get("apps")
    if not isinstance(apps, dict) or not apps:
        return 0, [*errors, "manifest must contain a non-empty apps object"]

    for app_id, entry in apps.items():
        if not isinstance(entry, dict) or not isinstance(entry.get("latest_version"), str):
            errors.append(f"{app_id}: missing latest_version")
            continue
        platforms = entry.get("platforms", {})
        if not isinstance(platforms, dict):
            errors.append(f"{app_id}: platforms must be an object")
            continue
        for platform, pkg in platforms.items():
            label = f"{app_id}/{platform}"
            pkg_sha = str(pkg.get("sha256", "")).lower()
            if not _SHA256_RE.fullmatch(pkg_sha):
                errors.append(f"{label}: invalid package sha256")
                continue
            sbom = pkg.get("sbom")
            if not isinstance(sbom, dict):
                errors.append(f"{label}: missing sbom")
                continue
            if sbom.get("format") != "cyclonedx-json":
                errors.append(f"{label}: unsupported sbom format {sbom.get('format')!r}")
                continue
            inline = sbom.get("inline")
            if not isinstance(inline, str) or not inline:
                errors.append(f"{label}: missing inline sbom payload")
                continue
            sbom_bytes = inline.encode("utf-8")
            actual_sbom_sha = hashlib.sha256(sbom_bytes).hexdigest()
            if actual_sbom_sha != str(sbom.get("sha256", "")).lower():
                errors.append(f"{label}: sbom sha256 mismatch")
                continue
            key_id = sbom.get("public_key_id")
            pub_bytes = trusted_keys.get(key_id)
            if pub_bytes is None:
                errors.append(f"{label}: untrusted public_key_id {key_id!r}")
                continue
            if not verify_ed25519_base64(sbom_bytes, str(sbom.get("signature", "")), pub_bytes):
                errors.append(f"{label}: Ed25519 signature verification failed")
                continue
            try:
                parsed = json.loads(inline)
            except ValueError as err:
                errors.append(f"{label}: invalid CycloneDX JSON: {err}")
                continue
            if parsed.get("bomFormat") != "CycloneDX" or not isinstance(
                parsed.get("components"), list
            ):
                errors.append(f"{label}: invalid CycloneDX structure")
                continue
            bound = any(
                any(
                    isinstance(h, dict)
                    and str(h.get("alg", "")).upper() == "SHA-256"
                    and str(h.get("content", "")).lower() == pkg_sha
                    for h in comp.get("hashes", [])
                )
                for comp in parsed["components"]
                if isinstance(comp, dict)
            )
            if not bound:
                errors.append(f"{label}: SBOM does not reference package SHA-256 {pkg_sha}")
                continue
            verified_count += 1
    return verified_count, errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--init-key",
        action="store_true",
        help="Generate a new Ed25519 signing keypair and exit without modifying updates.json.",
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="Allow --init-key to overwrite an existing key file.",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Verify an existing updates.json manifest using the public key only.",
    )
    parser.add_argument("--sources", type=Path, default=DEFAULT_SOURCES)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--key-id", default=DEFAULT_KEY_ID)
    parser.add_argument("--key-file", type=Path, default=DEFAULT_KEY_PATH)
    parser.add_argument("--pub-file", type=Path, default=DEFAULT_PUB_PATH)
    parser.add_argument("--public-key-hex", default=None)
    args = parser.parse_args(argv)

    if args.init_key:
        pub_hex = generate_keypair(args.key_file, args.pub_file, force=args.force)
        print(f"key_id={args.key_id}")
        print(f"private_key_path={args.key_file}")
        print(f"public_key_path={args.pub_file}")
        print(f"public_key_hex={pub_hex}")
        return 0

    if args.verify:
        pub_hex = (
            args.public_key_hex
            if args.public_key_hex
            else args.pub_file.read_text(encoding="ascii").strip()
        )
        pub_bytes = _decode_32byte_hex(pub_hex, "public_key_hex")
        manifest = json.loads(args.output.read_text(encoding="utf-8"))
        count, errors = verify_manifest(manifest, {args.key_id: pub_bytes})
        if errors:
            for err in errors:
                print(f"KO: {err}", file=sys.stderr)
            return 1
        print(f"OK: verified {count} signed platform SBOMs in {args.output} with {args.key_id}")
        return 0

    priv_seed = _decode_32byte_hex(
        args.key_file.read_text(encoding="ascii"),
        f"private key {args.key_file}",
    )
    pub_hex = derive_public_key_hex(priv_seed)
    sources = json.loads(args.sources.read_text(encoding="utf-8"))
    manifest = generate_manifest(sources, priv_seed, key_id=args.key_id)
    count, errors = verify_manifest(manifest, {args.key_id: bytes.fromhex(pub_hex)})
    if errors:
        for err in errors:
            print(f"KO self-verify: {err}", file=sys.stderr)
        return 1

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {args.output} ({count} signed platform SBOMs, key_id={args.key_id})")
    print(f"public_key_hex={pub_hex}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
