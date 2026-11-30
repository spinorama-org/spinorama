//! Trace-bundle sample fidelity tests.

// Rust guideline compliant 2026-02-21

use spinorama_generate::figures::{Axis, Figure, SecondaryAxis, Trace};
use spinorama_generate::loaders::load_hv;
use spinorama_generate::render::trace_bundle::to_json_string;

#[test]
fn bundle_keeps_original_frequencies_values_and_gaps() {
    let figure = Figure::scatter(
        "On Axis",
        "On Axis for Test",
        vec![20.0, 203.0123456789, 2105.0, 20000.0],
        vec![Trace::new(
            "On Axis",
            vec![-3.45678901234, f64::NAN, -1.0, 0.0],
            Axis::Primary,
        )],
    );
    let bundle: serde_json::Value =
        serde_json::from_str(&to_json_string(&figure).expect("bundle encodes"))
            .expect("bundle is JSON");
    assert_eq!(bundle["v"], 3);
    assert_eq!(
        bundle["traces"][0]["x_values"],
        serde_json::json!([20.0, 203.0123456789, 2105.0, 20000.0]),
    );
    assert_eq!(
        bundle["traces"][0]["y_values"],
        serde_json::json!([-3.45678901234, null, -1.0, 0.0]),
    );
}

#[test]
fn unknown_format_is_a_hard_error() {
    let error = load_hv("no-such-format", std::path::Path::new("."), "test")
        .expect_err("unknown formats must not fall back to a default loader");
    assert!(error.to_string().contains("unknown measurement format"));
}

#[test]
fn phase_bundle_preserves_original_samples_and_degree_range() {
    let mut figure = Figure::scatter(
        "On Axis",
        "On Axis for Test",
        vec![100.0, 200.0, 400.0, 800.0],
        vec![
            Trace::new("On Axis", vec![0.0; 4], Axis::Primary),
            Trace::new(
                "Phase (deg)",
                vec![-170.0, 170.0, 160.0, 150.0],
                Axis::Secondary,
            ),
        ],
    );
    figure.secondary_axis = Some(SecondaryAxis {
        range: [-180.0, 360.0],
        title: "Phase (deg)".to_owned(),
    });
    let bundle: serde_json::Value =
        serde_json::from_str(&to_json_string(&figure).unwrap()).unwrap();
    assert_eq!(bundle["y2_range"], serde_json::json!([-180.0, 360.0]));
    assert_eq!(
        bundle["traces"][1]["y_values"],
        serde_json::json!([-170.0, 170.0, 160.0, 150.0]),
    );
}
