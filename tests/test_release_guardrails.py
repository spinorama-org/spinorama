"""Guardrails for release packaging, versionCode monotonicity, NTFS legality, and EQ symlinks."""

# ruff: noqa: S603 - Subprocesses invoke git and local Python scripts on repo/temp paths.

from pathlib import Path
import re
import shutil
import subprocess
import sys

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import sync_version  # noqa: E402

RELEASE_WORKFLOW = ROOT / ".github/workflows/release.yml"

NTFS_ILLEGAL_CHARS = set('<>:"|?*')
WINDOWS_RESERVED_STEMS = frozenset(
    {
        "CON",
        "PRN",
        "AUX",
        "NUL",
        *(f"COM{i}" for i in range(1, 10)),
        *(f"LPT{i}" for i in range(1, 10)),
    }
)

# Pre-existing defects from the initial data snapshot (commit c511420).
# Any NEW broken or missing default EQ symlink fails CI immediately; removing
# an entry here after fixing the data tightens the ratchet permanently.
KNOWN_LEGACY_DANGLING_EQ_SYMLINKS = frozenset(
    {
        "datas/eq/Kali LP-6/iir.txt",
        "datas/eq/Revel W226Be/iir.txt",
    }
)
KNOWN_LEGACY_MISSING_DEFAULT_EQ = frozenset(
    {
        "datas/eq/Sonus Faber Picolo",
        "datas/eq/Vanatoo Transparent Zero Plus",
    }
)


def _find_ntfs_illegal_paths(paths: list[str]) -> list[str]:
    bad: list[str] = []
    for rel in paths:
        for part in Path(rel).parts:
            if any(ch in NTFS_ILLEGAL_CHARS or ord(ch) < 32 for ch in part):
                bad.append(f"{rel} (illegal char in {part!r})")
                break
            if part.endswith((" ", ".")):
                bad.append(f"{rel} (trailing space/dot in {part!r})")
                break
            stem = part.split(".", 1)[0].upper()
            if stem in WINDOWS_RESERVED_STEMS:
                bad.append(f"{rel} (reserved Windows name {part!r})")
                break
    return bad


def _parse_windows_sparse_checkout_paths(workflow_text: str) -> list[str]:
    match = re.search(
        r"sparse-checkout:\s*\|\n((?:[ \t]+\S+\n)+)",
        workflow_text,
    )
    assert match, "Could not find sparse-checkout list in .github/workflows/release.yml"
    return [line.strip() for line in match.group(1).splitlines() if line.strip()]


def _scan_eq_symlinks(root: Path) -> tuple[set[str], set[str]]:
    """Return (dangling_symlinks, dirs_with_autoeq_missing_default_iir)."""
    dangling: set[str] = set()
    missing_default: set[str] = set()
    for base_rel in ("datas/eq", "datas/headphone_eq"):
        base = root / base_rel
        if not base.is_dir():
            continue
        for entry in base.rglob("*"):
            if entry.is_symlink() and not entry.exists():
                dangling.add(entry.relative_to(root).as_posix())
    eq_root = root / "datas/eq"
    if eq_root.is_dir():
        for speaker_dir in eq_root.iterdir():
            if not speaker_dir.is_dir():
                continue
            autoeq = speaker_dir / "iir-autoeq.txt"
            default = speaker_dir / "iir.txt"
            if autoeq.exists() and not default.exists():
                missing_default.add(speaker_dir.relative_to(root).as_posix())
    return dangling, missing_default


def test_sync_version_check_passes_on_repository():
    result = subprocess.run(
        [sys.executable, str(ROOT / "scripts/sync_version.py"), "--check"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stdout + result.stderr


def test_android_version_code_monotonicity_rejects_unbumped_code(tmp_path):
    """Forgetting to bump versionCode on a release bump breaks Google Play uploads."""
    git = shutil.which("git")
    if not git:
        pytest.skip("git unavailable")

    def run_git(*args: str) -> None:
        subprocess.run([git, *args], cwd=tmp_path, check=True, capture_output=True)

    gradle_rel = "crates/spinorama-native-ui/android/gradle/app/build.gradle.kts"
    gradle = tmp_path / gradle_rel
    gradle.parent.mkdir(parents=True)
    gradle.write_text('android {\n    defaultConfig {\n        versionCode = 5\n        versionName = "0.2.4"\n    }\n}\n')
    run_git("init", "--quiet")
    run_git("config", "user.email", "test@example.org")
    run_git("config", "user.name", "Test")
    run_git("config", "commit.gpgsign", "false")
    run_git("config", "tag.gpgSign", "false")
    run_git("add", ".")
    run_git("commit", "--quiet", "-m", "v0.2.4")
    run_git("tag", "v0.2.4")

    ok, msg = sync_version.check_android_version_code_monotonic("0.2.5", 5, root=tmp_path)
    assert not ok
    assert msg is not None and "v0.2.4" in msg

    ok_higher, msg_higher = sync_version.check_android_version_code_monotonic("0.2.5", 6, root=tmp_path)
    assert ok_higher, msg_higher

    ok_zero, _ = sync_version.check_android_version_code_monotonic("0.2.5", 0, root=tmp_path)
    assert not ok_zero


def test_windows_sparse_checkout_paths_are_ntfs_legal():
    """Every tracked file in the Windows release sparse-checkout must be legal on NTFS."""
    workflow_text = RELEASE_WORKFLOW.read_text(encoding="utf-8")
    sparse_paths = _parse_windows_sparse_checkout_paths(workflow_text)
    assert sparse_paths
    result = subprocess.run(
        ["git", "-C", str(ROOT), "ls-files", "--", *sparse_paths],
        capture_output=True,
        text=True,
        check=True,
    )
    tracked = [line for line in result.stdout.splitlines() if line]
    assert tracked, f"No tracked files matched sparse-checkout paths: {sparse_paths}"
    illegal = _find_ntfs_illegal_paths(tracked)
    assert not illegal, "NTFS-illegal paths in Windows sparse-checkout:\n" + "\n".join(illegal)


def test_ntfs_path_validator_catches_known_illegal_patterns():
    bad = _find_ntfs_illegal_paths(
        [
            "datas/icons/bad:name.ico",
            "crates/spinorama-native-ui/src/foo?.rs",
            "scripts/CON.py",
            "scripts/trailing ",
            "crates/spinorama-native-ui/src/ok.rs",
        ]
    )
    assert len(bad) == 4


def test_release_workflow_preserves_windows_and_linux_packaging_invariants():
    """Guard against regressing past release.yml failures (NTFS index, cygpath, libdbus, nsis)."""
    text = RELEASE_WORKFLOW.read_text(encoding="utf-8")
    assert "core.protectNTFS" in text and "GIT_CONFIG_VALUE_0: 'false'" in text
    assert "libdbus-1-dev" in text
    assert "choco install nsis" in text
    assert "cygpath -w" in text


def test_eq_symlinks_have_no_new_dangling_or_missing_defaults():
    """Catch missing or broken iir.txt default EQ symlinks without breaking on legacy snapshot gaps."""
    dangling, missing_default = _scan_eq_symlinks(ROOT)
    new_dangling = sorted(dangling - KNOWN_LEGACY_DANGLING_EQ_SYMLINKS)
    new_missing = sorted(missing_default - KNOWN_LEGACY_MISSING_DEFAULT_EQ)
    assert not new_dangling, f"New dangling EQ symlinks found: {new_dangling}"
    assert not new_missing, (
        f"Speaker EQ directories with iir-autoeq.txt but no iir.txt symlink: {new_missing}"
    )


def test_eq_symlink_scanner_catches_dangling_and_missing_default(tmp_path):
    """Negative self-test proving the EQ symlink scanner catches both bug classes."""
    broken_dir = tmp_path / "datas/eq/Broken Speaker"
    broken_dir.mkdir(parents=True)
    (broken_dir / "iir.txt").symlink_to("iir-autoeq.txt")

    missing_dir = tmp_path / "datas/eq/Missing Link Speaker"
    missing_dir.mkdir(parents=True)
    (missing_dir / "iir-autoeq.txt").write_text("Filter 1: ON PK Fc 100 Hz Gain -2.0 dB Q 1.0\n")

    good_dir = tmp_path / "datas/eq/Good Speaker"
    good_dir.mkdir(parents=True)
    (good_dir / "iir-autoeq.txt").write_text("Filter 1: ON PK Fc 100 Hz Gain -2.0 dB Q 1.0\n")
    (good_dir / "iir.txt").symlink_to("iir-autoeq.txt")

    dangling, missing_default = _scan_eq_symlinks(tmp_path)
    assert dangling == {"datas/eq/Broken Speaker/iir.txt"}
    assert missing_default == {"datas/eq/Missing Link Speaker"}


def test_updates_manifest_matches_embedded_pubkey_and_workspace_version():
    """conf/updates.json signatures must verify against the embedded Rust public key."""
    import json
    import generate_updates_manifest

    update_rs = (ROOT / "crates/spinorama-native-ui/src/app/update.rs").read_text(encoding="utf-8")
    id_match = re.search(r'DEFAULT_UPDATE_PUBKEY_ID:\s*&str\s*=\s*"([^"]+)"', update_rs)
    hex_match = re.search(
        r'DEFAULT_UPDATE_PUBKEY_HEX:\s*&str\s*=\s*\n?\s*"([0-9a-f]{64})"',
        update_rs,
    )
    assert id_match and hex_match, "Expected DEFAULT_UPDATE_PUBKEY_ID/HEX constants in update.rs"
    key_id = id_match.group(1)
    pub_hex = hex_match.group(1)

    workflow_text = RELEASE_WORKFLOW.read_text(encoding="utf-8")
    assert f"SPINORAMA_UPDATE_PUBKEY_ID: {key_id}" in workflow_text
    assert f"SPINORAMA_UPDATE_PUBKEY_HEX: {pub_hex}" in workflow_text

    justfile_text = (ROOT / "Justfile").read_text(encoding="utf-8")
    assert f'env("SPINORAMA_UPDATE_PUBKEY_ID", "{key_id}")' in justfile_text
    assert f'env("SPINORAMA_UPDATE_PUBKEY_HEX", "{pub_hex}")' in justfile_text

    manifest = json.loads((ROOT / "conf/updates.json").read_text(encoding="utf-8"))
    count, errors = generate_updates_manifest.verify_manifest(
        manifest, {key_id: bytes.fromhex(pub_hex)}
    )
    assert not errors, f"conf/updates.json verification failed: {errors}"
    assert count >= 15
    assert manifest["apps"]["spinorama"]["latest_version"] == sync_version.read_workspace_version()
