"""Restricted measurements lose their public speaker artefacts."""

import spinorama.constant_paths as cpaths
import generate_html


def _touch(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("x")


def test_prune_removes_restricted_versions_and_dropped_speakers(tmp_path, monkeypatch):
    root = tmp_path / "speakers"
    monkeypatch.setattr(cpaths, "CPATH_DIST_SPEAKERS", str(root))

    mixed = root / "Mixed Speaker"
    _touch(mixed / "ASR" / "asr" / "CEA2034.webp")
    _touch(mixed / "ASR" / "index_asr.html")
    _touch(mixed / "ErinsAudioCorner" / "eac" / "CEA2034.webp")
    _touch(mixed / "ErinsAudioCorner" / "eac_eq" / "CEA2034.webp")
    _touch(mixed / "ErinsAudioCorner" / "index_eac.html")
    _touch(mixed / "ErinsAudioCorner" / "filters_eq.webp")
    _touch(mixed / "spider.webp")

    dropped = root / "Only Restricted"
    _touch(dropped / "ErinsAudioCorner" / "eac" / "CEA2034.webp")
    _touch(dropped / "spider.webp")
    _touch(dropped / "eq_compare.webp")

    unknown = root / "Manual Folder"
    _touch(unknown / "keep.txt")

    catalogue = {
        "Mixed Speaker": {"measurements": {"asr": {}, "eac": {}}},
        "Only Restricted": {"measurements": {"eac": {}}},
    }
    meta = {
        "Mixed Speaker": {
            "measurements": {"asr": {"origin": "ASR", "public_api": True}}
        }
    }

    removed = generate_html.prune_nonpublic_speaker_files(meta, catalogue)

    assert (mixed / "ASR" / "asr" / "CEA2034.webp").is_file()
    assert (mixed / "ASR" / "index_asr.html").is_file()
    # Speaker-level summaries stay: generate-radar/-eq-compare own them.
    assert (mixed / "spider.webp").is_file()
    assert not (mixed / "ErinsAudioCorner").exists()
    assert not dropped.exists()
    assert (unknown / "keep.txt").is_file()
    assert removed
