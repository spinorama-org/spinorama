import tomllib
from unittest.mock import patch

import pytest

from datas.headphones import headphones_info
from scripts import generate_headphone_datas as catalogue
from scripts.generate_headphone_datas import write_catalogue


def test_catalogue_generator_preserves_metadata(tmp_path):
    entries = {
        'Trió "Test"': {
            "brand": "Trió",
            "model": "Test",
            "shape": "in-ear",
            "default_measurement": "asr",
            "price": "99.00",
            "measurements": {
                "asr": {"origin": "ASR", "format": "csv_freq_spl", "sensitivity_mV_94dB": 42.5}
            },
        }
    }
    write_catalogue(entries, str(tmp_path))
    with (tmp_path / "headphones.toml").open("rb") as handle:
        assert tomllib.load(handle)["headphones"] == entries


def test_current_catalogue_contains_existing_measurements():
    assert headphones_info["AKG K240"]["measurements"]["asr"]["sensitivity_mV_94dB"] == 230.0


@pytest.mark.parametrize(
    ("name", "connectivity"),
    [
        ("Bowers & Wilkins P7", "wired"),
        ("HyperX Cloud Orbit S", "wired"),
        ("Edifier W830NB", "hybrid"),
        ("UGreen Max5c", "hybrid"),
        ("Soundpeats H3", "wireless"),
    ],
)
def test_catalogue_connectivity_matches_reviewed_models(name, connectivity):
    headphone = headphones_info[name]
    assert headphone["type"] == connectivity
    assert headphone["connectivity_source"].startswith("https://")


def test_failed_catalogue_replacement_preserves_existing_file(tmp_path):
    original = tmp_path / "headphones.toml"
    original.write_text("existing catalog")
    with (
        patch("scripts.generate_headphone_datas.os.replace", side_effect=OSError("disk error")),
        pytest.raises(OSError, match="disk error"),
    ):
        write_catalogue({"Example": {"brand": "Example"}}, str(tmp_path))
    assert original.read_text() == "existing catalog"
    assert sorted(path.name for path in tmp_path.iterdir()) == ["headphones.toml"]


def test_refresh_preserves_curated_entries_and_other_measurements(tmp_path, monkeypatch):
    datas = tmp_path / "datas"
    datas.mkdir()
    (tmp_path / "scripts").mkdir()
    measured = tmp_path / "measurements"
    for name in ("Acme Existing", "New Brand Model", "Old Brand IEM"):
        response = measured / name / "asr/frequency_response.csv"
        response.parent.mkdir(parents=True)
        response.write_text("frequency,spl\n100,80\n")
    original = {
        "Acme Existing": {
            "brand": "Acme",
            "model": "Existing",
            "shape": "in-ear",
            "type": "hybrid",
            "connectivity_source": "https://example.com/manual",
            "default_measurement": "other",
            "notes": "curated",
            "measurements": {
                "asr": {
                    "origin": "ASR",
                    "format": "csv_freq_spl",
                    "review": "old",
                    "notes": "keep",
                    "specifications": {"driver_size": 10.0, "noise_cancelling": False},
                },
                "other": {"origin": "Other", "format": "csv_freq_spl"},
            },
        },
        "Old Brand IEM": {
            "brand": "Old Brand",
            "model": "IEM",
            "shape": "in-ear",
            "default_measurement": "asr",
            "measurements": {
                "asr": {"origin": "ASR", "format": "csv_freq_spl", "review": "original"}
            },
        },
    }
    write_catalogue(original, str(datas))
    entries = [
        {"Brand": "Acme", "Model": "Existing", "DeviceType": "In-Ear", "ReviewLink": "new"},
        {
            "Brand": "New Brand",
            "Model": "Model",
            "DeviceType": "Over-Ear",
            "ReviewLink": "new review",
        },
    ]
    monkeypatch.setattr(catalogue, "fetch_headphone_index", lambda: entries)
    monkeypatch.setattr(catalogue.cpaths, "CPATH_DATAS_HEADPHONES", str(measured))
    monkeypatch.setattr(
        catalogue, "__file__", str(tmp_path / "scripts/generate_headphone_datas.py")
    )
    monkeypatch.setattr("sys.argv", ["generate_headphone_datas.py"])
    catalogue.main()
    with (datas / "headphones.toml").open("rb") as handle:
        result = tomllib.load(handle)["headphones"]
    assert result["Old Brand IEM"] == original["Old Brand IEM"]
    assert result["Acme Existing"]["default_measurement"] == "other"
    assert result["Acme Existing"]["notes"] == "curated"
    assert result["Acme Existing"]["type"] == "hybrid"
    assert result["Acme Existing"]["connectivity_source"] == "https://example.com/manual"
    assert (
        result["Acme Existing"]["measurements"]["other"]
        == original["Acme Existing"]["measurements"]["other"]
    )
    assert result["Acme Existing"]["measurements"]["asr"]["review"] == "new"
    assert result["Acme Existing"]["measurements"]["asr"]["notes"] == "keep"
    assert result["Acme Existing"]["measurements"]["asr"]["specifications"] == {
        "driver_size": 10.0,
        "noise_cancelling": False,
    }
    assert result["New Brand Model"]["measurements"]["asr"]["review"] == "new review"
    first_write = (datas / "headphones.toml").read_bytes()
    catalogue.main()
    assert (datas / "headphones.toml").read_bytes() == first_write
