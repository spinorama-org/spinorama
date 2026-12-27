//! Real-data parity tests against Python-generated golden bundles.
//!
//! The fixtures under `tests/fixtures/` are v2 trace bundles produced
//! by the Python pipeline (`scripts/generate_graphs.py --speaker ...
//! --force`, Nov 2026) for the same measurements. The Rust source samples are evaluated
//! at the historical fixture frequencies for comparison.
//!
//! These tests read the real measurement data in `datas/measurements`
//! (repository root, two levels above this crate). When the data tree
//! is absent (crate copied out of the repository) they skip.

// Rust guideline compliant 2026-02-21

use std::path::PathBuf;

use base64::Engine;
use spinorama_generate::compute::cea2034::compute_spin_data;
use spinorama_generate::compute::scores::preference_score;
use spinorama_generate::loaders::{LoadedMeasurement, load_measurement};
use spinorama_generate::measurements::symmetrise_hv;
use spinorama_generate::render::trace_bundle::to_json_string;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn measurements_dir() -> Option<PathBuf> {
    let dir = repo_root().join("datas/measurements");
    if dir.join("KEF R3").is_dir() {
        Some(dir)
    } else {
        eprintln!("skipping: {} not populated", dir.display());
        None
    }
}

fn assert_bundle_parity(figure_name: &str, rust_text: &str, golden_text: &str) {
    let rust: serde_json::Value = serde_json::from_str(rust_text).unwrap();
    let golden: serde_json::Value = serde_json::from_str(golden_text).unwrap();
    let count = golden["points"].as_u64().unwrap() as usize;
    let lo = golden["freq_min"].as_f64().unwrap();
    let hi = golden["freq_max"].as_f64().unwrap();
    for trace in golden["traces"].as_array().unwrap() {
        let name = trace["name"].as_str().unwrap();
        let source = rust["traces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|value| value["name"] == name)
            .unwrap_or_else(|| panic!("{figure_name}: missing trace {name}"));
        let mut samples: Vec<_> = source["x_values"]
            .as_array()
            .unwrap()
            .iter()
            .zip(source["y_values"].as_array().unwrap())
            .filter_map(|(x, y)| Some((x.as_f64()?, y.as_f64()?)))
            .collect();
        samples.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(trace["y_int16_b64"].as_str().unwrap())
            .unwrap();
        assert_eq!(bytes.len(), 2 * count);
        let mut checked = 0;
        for (index, bytes) in bytes.as_chunks::<2>().0.iter().enumerate() {
            let expected = i16::from_le_bytes(*bytes);
            if expected == i16::MIN {
                continue;
            }
            let frequency = lo * (hi / lo).powf(index as f64 / (count - 1) as f64);
            let upper = samples.partition_point(|point| point.0 < frequency);
            let actual = if upper == 0 {
                assert!(frequency >= samples[0].0 * (1.0 - 1e-10));
                samples[0].1
            } else if upper == samples.len() {
                let (last, value) = samples[upper - 1];
                assert!(frequency <= last * (1.0 + 1e-10));
                value
            } else {
                let (f0, y0) = samples[upper - 1];
                let (f1, y1) = samples[upper];
                let fraction = (frequency.ln() - f0.ln()) / (f1.ln() - f0.ln());
                y0 + fraction * (y1 - y0)
            };
            let expected = f64::from(expected) / 100.0;
            assert!(
                (actual - expected).abs() <= 0.011,
                "{figure_name}/{name} at {frequency} Hz: {actual} differs from {expected}"
            );
            checked += 1;
        }
        assert!(checked > 0, "{figure_name}/{name}: golden trace is empty");
    }
}

fn load_spin(
    root: &std::path::Path,
    speaker: &str,
    version: &str,
    format: &str,
    symmetry: Option<&str>,
) -> (spinorama_generate::compute::cea2034::SpinData, (f64, f64)) {
    let loaded = load_measurement(format, &root.join(speaker).join(version), speaker)
        .expect("measurement loads");
    let LoadedMeasurement::Hv(hv) = loaded else {
        panic!("{format} must load as HV planes");
    };
    let hv = symmetrise_hv(&hv, symmetry).expect("symmetry applies");
    // Same valid-range derivation as generate-graph: data bounds
    // clamped to 20 Hz–20 kHz (drives the N/A zone traces).
    let data_min = hv
        .horizontal
        .freq
        .first()
        .copied()
        .unwrap_or(20.0)
        .max(hv.vertical.freq.first().copied().unwrap_or(20.0));
    let data_max = hv
        .horizontal
        .freq
        .last()
        .copied()
        .unwrap_or(20_000.0)
        .min(hv.vertical.freq.last().copied().unwrap_or(20_000.0));
    let valid_range = (data_min.max(20.0), data_max.min(20_000.0));
    (compute_spin_data(&hv).expect("spin computes"), valid_range)
}

#[test]
fn kef_r3_klippel_bundle_matches_python() {
    let Some(root) = measurements_dir() else {
        return;
    };
    let (data, valid_range) = load_spin(&root, "KEF R3", "asr", "klippel", None);
    let figures = spinorama_generate::figures::spin_figures(
        &data,
        "KEF R3",
        "Audio Science Review",
        valid_range,
    );
    for (stem, fixture) in [
        ("CEA2034", "kef-r3-asr-cea2034.bundle.json"),
        ("On Axis", "kef-r3-asr-on-axis.bundle.json"),
    ] {
        let figure = figures
            .iter()
            .find(|f| f.name == stem)
            .unwrap_or_else(|| panic!("figure {stem} generated"));
        let golden = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(fixture),
        )
        .expect("golden fixture readable");
        assert_bundle_parity(stem, &to_json_string(figure).expect("bundle"), &golden);
    }
}

#[test]
fn genelec_8351a_princeton_bundle_matches_python() {
    let Some(root) = measurements_dir() else {
        return;
    };
    let (data, valid_range) = load_spin(
        &root,
        "Genelec 8351A",
        "princeton",
        "princeton",
        Some("horizontal"),
    );
    let figures = spinorama_generate::figures::spin_figures(
        &data,
        "Genelec 8351A",
        "Princeton 3D3A",
        valid_range,
    );
    let figure = figures
        .iter()
        .find(|f| f.name == "CEA2034")
        .expect("CEA2034 generated");
    let golden = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/genelec-8351a-princeton-cea2034.bundle.json"),
    )
    .expect("golden fixture readable");
    assert_bundle_parity("CEA2034", &to_json_string(figure).expect("bundle"), &golden);
}

#[test]
fn neumann_kh80_preference_score_matches_python() {
    let Some(root) = measurements_dir() else {
        return;
    };
    let (data, _valid_range) =
        load_spin(&root, "Neumann KH 80", "asr-v3-20200711", "klippel", None);
    let metrics = preference_score(&data.cea).expect("score computes");
    // Python speaker_pref_rating on the same data (Nov 2026):
    // pref_score 5.8919, pref_score_wsub 8.2559. The Rust (AutoEQ)
    // score deviates from Python in both directions depending on the
    // speaker (KH 80: Rust +0.16; KEF R3: Rust -0.11 vs the Python
    // APO header), so this is a regression guard at 0.2, not exact
    // parity — closing the gap means aligning the NBD/SM/LFX
    // component implementations with Python.
    assert!(
        (metrics.pref_score - 5.8919).abs() <= 0.2,
        "pref_score {} vs Python 5.8919",
        metrics.pref_score
    );
}
