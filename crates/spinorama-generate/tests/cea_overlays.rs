//! Parity with the original Python CEA2034 overlays on synthetic curves.

use serde_json::Value;
use spinorama_generate::{
    compute::cea2034::Cea2034,
    figures::common_figures,
    render::{plotly_json, trace_bundle},
};

#[test]
fn cea_overlays_match_original_python_algorithms() {
    let reference: Value =
        serde_json::from_str(include_str!("fixtures/cea_overlays_python.json")).unwrap();
    let curve = |name: &str| serde_json::from_value(reference["curves"][name].clone()).unwrap();
    let cea = Cea2034 {
        freq: serde_json::from_value(reference["freq"].clone()).unwrap(),
        on_axis: curve("On Axis"),
        listening_window: curve("Listening Window"),
        early_reflections: curve("Early Reflections"),
        sound_power: curve("Sound Power"),
        early_reflections_di: curve("Early Reflections DI"),
        sound_power_di: curve("Sound Power DI"),
        estimated_inroom: curve("On Axis"),
        sensitivity_db: 90.0,
    };
    let figures = common_figures(&cea, None, "Synthetic", "Lab", (20.0, 20000.0));
    let figure = &figures[0];
    for (name, expected) in reference["overlays"].as_object().unwrap() {
        let actual = figure
            .traces
            .iter()
            .find(|t| &t.name == name)
            .expect("original overlay exists");
        for (key, values) in [("x", actual.x.as_ref().unwrap()), ("y", &actual.values)] {
            let expected: Vec<f64> = serde_json::from_value(expected[key].clone()).unwrap();
            assert_eq!(values.len(), expected.len());
            for (a, b) in values.iter().zip(expected) {
                assert!((a - b).abs() < 1e-9, "{name}: {key} {a} != {b}");
            }
        }
        assert!(
            !actual.show_legend,
            "helper overlays do not clutter the legend"
        );
    }
    let bundle: Value =
        serde_json::from_str(&trace_bundle::to_json_string(figure).unwrap()).unwrap();
    assert_eq!(bundle["annotation_requests"].as_array().unwrap().len(), 6);
    for request in bundle["annotation_requests"].as_array().unwrap() {
        let metrics = &reference["metrics"][request[0].as_str().unwrap()];
        assert_eq!(
            request[4],
            format!(
                "{:.2} db/oct sm {:.2}",
                metrics[0].as_f64().unwrap(),
                metrics[1].as_f64().unwrap()
            )
        );
    }
    let plot: Value = serde_json::from_str(&plotly_json::to_json_string(figure).unwrap()).unwrap();
    let annotations = plot["layout"]["annotations"].as_array().unwrap();
    assert_eq!(annotations.len(), 6);
    assert_eq!(annotations.iter().filter(|a| a["yref"] == "y2").count(), 2);
    assert!(
        annotations
            .iter()
            .all(|a| a["axref"] == "x" && a["showarrow"] == true)
    );
    let zone = bundle["traces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "recommended LW zone")
        .unwrap();
    assert_eq!(
        zone["polygon"].as_array().unwrap().len(),
        5,
        "polygon geometry survives bundle encoding"
    );
}

#[test]
fn cea_overlays_slope_di_uses_listening_window_not_on_axis() {
    // ANSI/CTA-2034-A Section 5.4: SP_DI = LW - SP, so DI slope is slope(LW) - slope(SP).
    // Wolfram Engine reference for ON = -1 dB/oct, LW = 0 dB/oct, SP = -1 dB/oct:
    //   slope_di = ln(2) = 0.6931471805599453
    //   SPDI bounds = [0.5431471805599453, 0.8431471805599453] dB/oct
    let n = 20usize;
    let freq: Vec<f64> = (0..n)
        .map(|i| 100.0 * (120.0_f64).powf(i as f64 / (n - 1) as f64))
        .collect();
    let oct = |f: f64| (f / 100.0).log2();
    let on_axis: Vec<f64> = freq.iter().map(|&f| 85.0 - 1.0 * oct(f)).collect();
    let listening_window = vec![85.0; n];
    let early_reflections: Vec<f64> = freq.iter().map(|&f| 85.0 - 0.5 * oct(f)).collect();
    let sound_power: Vec<f64> = freq.iter().map(|&f| 85.0 - 1.0 * oct(f)).collect();
    let early_reflections_di: Vec<f64> = listening_window
        .iter()
        .zip(&early_reflections)
        .map(|(lw, er)| lw - er)
        .collect();
    let sound_power_di: Vec<f64> = listening_window
        .iter()
        .zip(&sound_power)
        .map(|(lw, sp)| lw - sp)
        .collect();
    let cea = Cea2034 {
        freq: freq.clone(),
        on_axis,
        listening_window: listening_window.clone(),
        early_reflections,
        sound_power,
        early_reflections_di,
        sound_power_di,
        estimated_inroom: listening_window,
        sensitivity_db: 85.0,
    };
    let figures = common_figures(&cea, None, "Synthetic", "Lab", (100.0, 12_000.0));
    let spdi_zone = figures[0]
        .traces
        .iter()
        .find(|t| t.name == "recommended SPDI zone")
        .expect("recommended SPDI zone present");
    let octaves = (12_000.0_f64 / 100.0).log2();
    let start = 0.0_f64;
    let exp_min = 0.5431471805599453_f64;
    let exp_max = 0.8431471805599453_f64;
    assert!((spdi_zone.values[1] - (start - 1.0 + exp_min * octaves)).abs() < 1e-9);
    assert!((spdi_zone.values[2] - (start + 1.0 + exp_max * octaves)).abs() < 1e-9);
}
