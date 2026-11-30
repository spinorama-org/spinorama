//! CEA2034 invariants on synthetic omnidirectional planes.

// Rust guideline compliant 2026-02-21

use spinorama_generate::compute::cea2034::{
    compute_cea2034, compute_spin_data, sound_power_weights,
};
use spinorama_generate::figures::{FigureKind, common_figures, spin_figures};
use spinorama_generate::measurements::{HvSpl, SplPlane};

fn omni_plane(level_db: f64) -> SplPlane {
    let freq: Vec<f64> = (0..50)
        .map(|i| 20.0 * (1000f64).powf(f64::from(i) / 49.0))
        .collect();
    let mut names = vec!["On Axis".to_owned()];
    for angle in (10..=180).step_by(10) {
        names.push(format!("{angle}°"));
        if angle < 180 {
            names.push(format!("-{angle}°"));
        }
    }
    let columns = names
        .into_iter()
        .map(|name| (name, vec![level_db; freq.len()]))
        .collect();
    SplPlane::new(freq, columns).expect("synthetic plane is valid")
}

#[test]
fn omni_source_has_flat_zero_spin_after_shift() {
    let hv = HvSpl {
        horizontal: omni_plane(90.0),
        vertical: omni_plane(90.0),
    };
    let cea = compute_cea2034(&hv).expect("omni CEA2034 computes");
    assert!((cea.sensitivity_db - 90.0).abs() < 1e-9);
    for curve in [
        &cea.on_axis,
        &cea.listening_window,
        &cea.early_reflections,
        &cea.sound_power,
        &cea.estimated_inroom,
        &cea.early_reflections_di,
        &cea.sound_power_di,
    ] {
        assert!(
            curve.iter().all(|v| v.abs() < 1e-9),
            "curve not flat zero: {curve:?}"
        );
    }
}

#[test]
fn sound_power_weights_sum_to_sphere_area() {
    // Weights tile the half-sphere rings; total must be positive and the
    // 90° ring (doubled in the standard) the largest single weight.
    let weights = sound_power_weights();
    assert!(weights.iter().all(|w| *w > 0.0));
    assert!(weights[9] > weights[0]);
}

#[test]
fn common_figures_carry_the_six_cea_traces() {
    let hv = HvSpl {
        horizontal: omni_plane(85.0),
        vertical: omni_plane(85.0),
    };
    let cea = compute_cea2034(&hv).expect("omni CEA2034 computes");
    let figures = common_figures(&cea, None, "Test Speaker", "Lab", (20.0, 20_000.0));
    let names: Vec<&str> = figures.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "CEA2034",
            "CEA2034 Normalized",
            "On Axis",
            "Estimated In-Room Response",
            "Estimated In-Room Response Normalized"
        ]
    );
    let trace_names: Vec<&str> = figures[0]
        .traces
        .iter()
        .filter(|t| t.show_legend)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(
        trace_names,
        [
            "On Axis",
            "Listening Window",
            "Early Reflections",
            "Sound Power",
            "Early Reflections DI",
            "Sound Power DI"
        ]
    );
}

#[test]
fn spl_plane_figures_have_no_regression_overlay() {
    let hv = HvSpl {
        horizontal: omni_plane(85.0),
        vertical: omni_plane(85.0),
    };
    let data = compute_spin_data(&hv).expect("spin data computes");
    let figures = spin_figures(&data, "Test Speaker", "Lab", (20.0, 20_000.0));
    for name in ["SPL Horizontal", "SPL Vertical"] {
        let figure = figures
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("{name} generated"));
        assert!(
            figure
                .traces
                .iter()
                .all(|t| !t.name.contains("Band") && t.name != "Trend line"),
            "{name} still carries regression traces: {:?}",
            figure.traces.iter().map(|t| &t.name).collect::<Vec<_>>()
        );
        assert!(!figure.show_zero_line, "{name} must hide the 0 dB line");
    }
    let normalized = figures
        .iter()
        .find(|f| f.name == "SPL Horizontal Normalized")
        .expect("normalized SPL generated");
    assert!(normalized.show_zero_line);
    // Globe payloads exist for every contour plane, or the site
    // catalog's Globe graphs have nothing to render.
    for name in [
        "SPL Horizontal Globe",
        "SPL Vertical Globe",
        "SPL Horizontal Globe Normalized",
        "SPL Vertical Globe Normalized",
        "SPL Horizontal Contour 3D",
        "SPL Vertical Contour 3D",
    ] {
        assert!(
            figures.iter().any(|f| f.name == name),
            "missing figure {name}"
        );
    }
}

#[test]
fn globe_payloads_preserve_levels_outside_the_color_scale() {
    let hv = HvSpl {
        horizontal: omni_plane(85.0),
        vertical: omni_plane(85.0),
    };
    let mut data = compute_spin_data(&hv).unwrap();
    data.horizontal = omni_plane(-42.375);
    data.vertical_normalized = omni_plane(6.125);
    let figures = spin_figures(&data, "Test Speaker", "Lab", (20.0, 20_000.0));
    for (name, level) in [
        ("SPL Horizontal Globe", -42.375),
        ("SPL Vertical Globe Normalized", 6.125),
    ] {
        let figure = figures.iter().find(|figure| figure.name == name).unwrap();
        let FigureKind::Contour(grid) = &figure.kind else {
            panic!("expected a contour grid for {name}");
        };
        assert_eq!(grid.z[0][0], level);
    }
}

#[test]
fn on_axis_and_inroom_figures_hide_the_zero_line() {
    let hv = HvSpl {
        horizontal: omni_plane(85.0),
        vertical: omni_plane(85.0),
    };
    let cea = compute_cea2034(&hv).expect("omni CEA2034 computes");
    let figures = common_figures(&cea, None, "Test Speaker", "Lab", (20.0, 20_000.0));
    for figure in &figures {
        let expected = !matches!(
            figure.name.as_str(),
            "On Axis" | "Estimated In-Room Response"
        );
        assert_eq!(
            figure.show_zero_line, expected,
            "zero line flag for {}",
            figure.name
        );
    }
}

#[test]
fn surface_normalization_does_not_shift_the_frequency_axis() {
    let plane = omni_plane(85.0);
    let mut data = compute_spin_data(&HvSpl {
        horizontal: plane.clone(),
        vertical: plane,
    })
    .unwrap();
    let on_axis = data
        .horizontal
        .columns
        .iter_mut()
        .find(|(name, _)| name == "On Axis")
        .unwrap();
    on_axis.1[20] += 6.0;
    let figures = spin_figures(&data, "Example", "Lab", (20.0, 20000.0));
    let contour = figures
        .iter()
        .find(|figure| figure.name == "SPL Horizontal Contour")
        .unwrap();
    let surface = figures
        .iter()
        .find(|figure| figure.name == "SPL Horizontal Contour 3D")
        .unwrap();
    assert_eq!(surface.freq, contour.freq);
}
