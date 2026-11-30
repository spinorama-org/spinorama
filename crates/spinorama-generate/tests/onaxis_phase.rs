//! Phase preservation in generated On Axis plots.

use spinorama_generate::compute::cea2034::compute_spin_data;
use spinorama_generate::figures::{apply_black_marker_style, spin_figures};
use spinorama_generate::measurements::{HvSpl, SplPlane};
use spinorama_generate::render::plotly_json::to_json_string;
use spinorama_generate::render::trace_bundle;

fn figure(freq: Vec<f64>, phase: Option<Vec<f64>>) -> serde_json::Value {
    let columns = (-180..=180)
        .step_by(10)
        .map(|angle| {
            (
                if angle == 0 {
                    "On Axis".to_owned()
                } else {
                    format!("{angle}°")
                },
                vec![85.0; freq.len()],
            )
        })
        .collect();
    let mut plane = SplPlane::new(freq, columns).unwrap();
    plane.phase_on_axis = phase;
    let data = compute_spin_data(&HvSpl {
        horizontal: plane.clone(),
        vertical: plane,
    })
    .unwrap();
    let mut onaxis = spin_figures(&data, "Test", "Test", (20.0, 20000.0))
        .into_iter()
        .find(|figure| figure.name == "On Axis")
        .unwrap();
    apply_black_marker_style(&mut onaxis);
    serde_json::from_str(&to_json_string(&onaxis).unwrap()).unwrap()
}

#[test]
fn onaxis_phase_has_degree_axis_and_connects_wraps() {
    let plot = figure(
        vec![100.0, 500.0, 1000.0, 2000.0, 5000.0],
        Some(vec![-170.0, -190.0, -350.0, -530.0, -550.0]),
    );
    let trace = plot["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|trace| trace["name"] == "Phase (deg)")
        .expect("phase trace");
    assert_eq!(trace["yaxis"], "y2");
    assert_eq!(
        trace["x"],
        serde_json::json!([100.0, 500.0, 1000.0, 2000.0, 5000.0])
    );
    assert_eq!(
        trace["y"],
        serde_json::json!([-170.0, 170.0, 10.0, -170.0, 170.0])
    );
    let variants = &trace["meta"]["spinorama_phase"];
    assert_eq!(variants["freq"], trace["x"]);
    assert_eq!(
        variants["measured"],
        serde_json::json!([-170.0, -190.0, -350.0, -530.0, -550.0])
    );
    assert_eq!(variants["measured"], variants["corrected"]);
    assert!(variants["delay_seconds"].is_null());
    assert_eq!(
        plot["layout"]["yaxis2"]["range"],
        serde_json::json!([-180.0, 360.0])
    );
    assert!(
        plot["layout"]["yaxis2"]["title"]["text"]
            .as_str()
            .unwrap()
            .contains("Phase (deg")
    );
    assert!(
        trace.get("marker").is_none(),
        "phase is a line, not a measurement marker series"
    );
}

#[test]
fn onaxis_phase_removes_high_frequency_delay() {
    let freq = vec![
        100.0, 500.0, 1000.0, 12000.0, 12500.0, 13000.0, 13500.0, 14000.0, 14500.0, 15000.0,
        15500.0, 16000.0,
    ];
    for wrapped in [false, true] {
        let phase = freq
            .iter()
            .map(|f| {
                let value: f64 = 37.0 - 360.0 * f * 0.0002;
                if wrapped {
                    (value + 180.0).rem_euclid(360.0) - 180.0
                } else {
                    value
                }
            })
            .collect();
        let plot = figure(freq.clone(), Some(phase));
        let trace = plot["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|trace| trace["name"] == "Phase (deg)")
            .expect("phase trace");
        assert!(
            trace["y"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| (v.as_f64().unwrap() - 37.0).abs() < 1e-8)
        );
        let variants = &trace["meta"]["spinorama_phase"];
        assert!((variants["delay_seconds"].as_f64().unwrap() - 0.0002).abs() < 1e-12);
        for (i, &f) in freq.iter().enumerate() {
            let raw = variants["measured"][i].as_f64().unwrap();
            let corrected = variants["corrected"][i].as_f64().unwrap();
            assert!((corrected - raw - 360.0 * f * 0.0002).abs() < 1e-8);
        }
        assert!(
            plot["layout"]["yaxis2"]["title"]["text"]
                .as_str()
                .unwrap()
                .contains("0.20 ms delay removed")
        );
    }
}

#[test]
fn onaxis_without_measured_phase_has_no_phase_axis() {
    let plot = figure(vec![100.0, 500.0, 1000.0, 2000.0, 5000.0], None);
    assert!(plot["layout"].get("yaxis2").is_none());
}

#[test]
fn phase_bundle_preserves_measured_and_corrected_unwrapped_samples() {
    let freq = vec![
        100.0, 500.0, 1000.0, 12000.0, 12500.0, 13000.0, 13500.0, 14000.0, 14500.0, 15000.0,
        15500.0, 16000.0,
    ];
    let phase: Vec<f64> = freq.iter().map(|f| 37.0 - 360.0 * f * 0.0002).collect();
    let columns = (-180..=180)
        .step_by(10)
        .map(|angle| {
            (
                if angle == 0 {
                    "On Axis".to_owned()
                } else {
                    format!("{angle}°")
                },
                vec![85.0; freq.len()],
            )
        })
        .collect();
    let mut plane = SplPlane::new(freq.clone(), columns).unwrap();
    plane.phase_on_axis = Some(phase.clone());
    let data = compute_spin_data(&HvSpl {
        horizontal: plane.clone(),
        vertical: plane,
    })
    .unwrap();
    let figure = spin_figures(&data, "Test", "Test", (20.0, 20000.0))
        .into_iter()
        .find(|f| f.name == "On Axis")
        .unwrap();
    let bundle: serde_json::Value =
        serde_json::from_str(&trace_bundle::to_json_string(&figure).unwrap()).unwrap();
    let metadata = &bundle["traces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Phase (deg)")
        .unwrap()["phase"];
    assert_eq!(metadata["freq"], serde_json::json!(freq));
    assert_eq!(metadata["measured"], serde_json::json!(phase));
    assert!((metadata["delay_seconds"].as_f64().unwrap() - 0.0002).abs() < 1e-10);
    assert!(
        metadata["corrected"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| (v.as_f64().unwrap() - 37.0).abs() < 1e-8)
    );
}

#[test]
fn group_delay_graph_uses_milliseconds_and_preserves_values() {
    let freq = vec![100.0, 200.0, 400.0, 600.0, 2000.0];
    let columns = (-180..=180)
        .step_by(10)
        .map(|angle| {
            (
                if angle == 0 {
                    "On Axis".to_owned()
                } else {
                    format!("{angle}°")
                },
                vec![85.0; freq.len()],
            )
        })
        .collect();
    let mut plane = SplPlane::new(freq.clone(), columns).unwrap();
    plane.phase_on_axis = Some(
        freq.iter()
            .map(|frequency| -360.0 * frequency * 0.001)
            .collect(),
    );
    let data = compute_spin_data(&HvSpl {
        horizontal: plane.clone(),
        vertical: plane,
    })
    .unwrap();
    let graph = spin_figures(&data, "Test", "Test", (20.0, 20000.0))
        .into_iter()
        .find(|f| f.name == "Group Delay")
        .unwrap();
    assert!(
        graph.traces[0]
            .values
            .iter()
            .all(|value| (value - 1.0).abs() < 1e-10)
    );
    let layout: serde_json::Value = serde_json::from_str(&to_json_string(&graph).unwrap()).unwrap();
    assert_eq!(
        layout["layout"]["yaxis"]["title"]["text"],
        "Group delay (ms)"
    );
    assert_eq!(
        layout["layout"]["yaxis"]["range"],
        serde_json::json!([-5.0, 20.0])
    );
    let traces = layout["data"].as_array().unwrap();
    for (name, first, last) in [
        ("GD audibility warning", 0.77, 0.25),
        ("GD audibility alarm", 1.47, 0.69),
    ] {
        let reference: Vec<_> = traces
            .iter()
            .filter(|trace| trace["name"] == name)
            .collect();
        assert_eq!(reference.len(), 3, "{name}");
        assert_eq!(
            reference[0]["x"],
            serde_json::json!([500.0, 1000.0, 2000.0, 3000.0, 4000.0])
        );
        assert_eq!(reference[0]["showlegend"], true);
        assert_eq!(reference[1]["line"]["dash"], "dash");
        assert_eq!(reference[1]["y"], serde_json::json!([first, first]));
        assert_eq!(reference[2]["line"]["dash"], "dash");
        assert_eq!(reference[2]["y"], serde_json::json!([last, last]));
    }
    let bundle: serde_json::Value =
        serde_json::from_str(&trace_bundle::to_json_string(&graph).unwrap()).unwrap();
    assert_eq!(bundle["traces"].as_array().unwrap().len(), 1);
    assert_eq!(bundle["y_range"], serde_json::json!(graph.y_range.unwrap()));
    assert_eq!(
        bundle["traces"][0]["x_values"],
        serde_json::json!(graph.traces[0].x.as_ref().unwrap_or(&graph.freq))
    );
    assert_eq!(
        bundle["traces"][0]["y_values"],
        serde_json::json!(graph.traces[0].values)
    );
}
