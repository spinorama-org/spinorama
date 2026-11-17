import tomllib

from datas.headphones import headphones_info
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
