//! Shared scientific plot styling, aspect ratios, marker assignment,
//! trace classification, axis stepping, and fractional-octave smoothing.
//!
//! Used by `spinorama-generate`, `spinorama-api`, and `spinorama-native-ui`
//! (desktop, mobile, WASM, and headless batch image rendering) so every
//! plot family renders with identical geometry, symbols, colors, and math.

/// Canonical width/height aspect ratio for 2D frequency/SPL and 2D contour plot boxes.
/// Matches the inner plot area of the `1200x800` static figures (~1.6:1).
pub const FREQ_PLOT_ASPECT: f32 = 1.6;

/// Canonical outer width/height aspect ratio for 2D contour frames including colorbar (~1.82:1 -> 1.6:1 inner field).
pub const CONTOUR_FRAME_ASPECT: f32 = 1.82;

/// Canonical width/height aspect ratio for 3D surface viewports (`1200x800` = `1.5:1`).
pub const SURFACE_3D_ASPECT: f32 = 1.5;

/// Canonical 3D scene box X:Y:Z aspect ratio (`sqrt(2) : 1 : 1`).
pub const SURFACE_3D_SCENE_X_RATIO: f32 = std::f32::consts::SQRT_2;

/// Canonical width/height aspect ratio for polar, radar-cell, and globe discs (`1:1`).
pub const POLAR_ASPECT: f32 = 1.0;

/// Screen-space spacing between adjacent curve markers in CSS pixels (~25-30 markers across a plot).
pub const MARKER_SPACING_PX: f64 = 40.0;

/// Target marker count across a fixed normalized axis when pixel width is abstract.
pub const TARGET_MARKER_COUNT: usize = 30;

/// Scientific 8-color curve palette shared across single-speaker Color mode and A/B comparisons.
pub const GRAPH_COLORS: [[u8; 3]; 8] = [
    [31, 119, 180],
    [214, 39, 40],
    [44, 140, 64],
    [148, 75, 175],
    [210, 110, 20],
    [20, 140, 150],
    [140, 80, 45],
    [190, 55, 120],
];

/// Two-speaker comparison colors where color encodes speaker (e.g. spider polygons).
pub const SPEAKER_COLORS: [[u8; 3]; 2] = [[0x5c, 0x77, 0xa5], [0xdc, 0x84, 0x2a]];

/// Neutral grey used for `N/A` unmeasured/validity zones.
pub const ZONE_GRAY: [u8; 3] = [204, 204, 204];

/// Fits a `(width, height)` rectangle of constant `aspect` (`width / height`)
/// inside `(max_width, max_height)` without ever stretching horizontally into a
/// flat chart when vertical space is constrained.
#[must_use]
pub fn fit_aspect_box(max_width: f32, max_height: f32, aspect: f32, min_height: f32) -> (f32, f32) {
    let safe_aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        FREQ_PLOT_ASPECT
    };
    let max_w = max_width.max(1.0);
    let max_h = max_height.max(1.0);
    let ideal_h = max_w / safe_aspect;
    if ideal_h <= max_h {
        let h = ideal_h.max(min_height.min(max_h));
        let w = (h * safe_aspect).min(max_w);
        (w, h)
    } else {
        let h = max_h.max(min_height.min(max_h));
        let w = (h * safe_aspect).min(max_w);
        (w, h)
    }
}

/// Canonical marker shapes shared across `spinorama-generate`, `spinorama-api`, and `spinorama-native-ui`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkerKind {
    Circle,
    Square,
    Diamond,
    Cross,
    X,
    TriangleUp,
    TriangleDown,
    TriangleLeft,
    TriangleRight,
    Star,
}

impl MarkerKind {
    /// Ordered table matching `SCAN_SYMBOLS` for deterministic hash fallback.
    pub const ALL: [Self; 10] = [
        Self::Circle,
        Self::Square,
        Self::Diamond,
        Self::Cross,
        Self::X,
        Self::TriangleUp,
        Self::TriangleDown,
        Self::TriangleLeft,
        Self::TriangleRight,
        Self::Star,
    ];

    /// Plotly `marker.symbol` string representation.
    #[must_use]
    pub const fn plotly_name(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Diamond => "diamond",
            Self::Cross => "cross",
            Self::X => "x",
            Self::TriangleUp => "triangle-up",
            Self::TriangleDown => "triangle-down",
            Self::TriangleLeft => "triangle-left",
            Self::TriangleRight => "triangle-right",
            Self::Star => "star",
        }
    }
}

/// Plotly `marker.symbol` names in canonical hash-fallback order.
pub const SCAN_SYMBOLS: [&str; 10] = [
    "circle",
    "square",
    "diamond",
    "cross",
    "x",
    "triangle-up",
    "triangle-down",
    "triangle-left",
    "triangle-right",
    "star",
];

const MARKER_BY_NAME: &[(&str, MarkerKind)] = &[
    // CEA2034 and derived views (`ON` is the SPL-plane short name).
    ("On Axis", MarkerKind::Circle),
    ("ON", MarkerKind::Circle),
    ("Listening Window", MarkerKind::Square),
    ("Early Reflections", MarkerKind::Diamond),
    ("Sound Power", MarkerKind::TriangleUp),
    ("Early Reflections DI", MarkerKind::Cross),
    ("Sound Power DI", MarkerKind::X),
    ("Estimated In-Room Response", MarkerKind::Star),
    ("Group Delay (ms)", MarkerKind::Circle),
    // SPL by angle (mirror angles share a symbol).
    ("10°", MarkerKind::Square),
    ("-10°", MarkerKind::Square),
    ("20°", MarkerKind::Diamond),
    ("-20°", MarkerKind::Diamond),
    ("30°", MarkerKind::TriangleUp),
    ("-30°", MarkerKind::TriangleUp),
    ("40°", MarkerKind::TriangleDown),
    ("-40°", MarkerKind::TriangleDown),
    ("50°", MarkerKind::Cross),
    ("-50°", MarkerKind::Cross),
    ("60°", MarkerKind::X),
    ("-60°", MarkerKind::X),
    ("70°", MarkerKind::Star),
    ("-70°", MarkerKind::Star),
    ("80°", MarkerKind::TriangleLeft),
    ("-80°", MarkerKind::TriangleLeft),
    ("90°", MarkerKind::TriangleRight),
    ("-90°", MarkerKind::TriangleRight),
    // Reflections.
    ("Ceiling Bounce", MarkerKind::Square),
    ("Floor Bounce", MarkerKind::Diamond),
    ("Front Wall Bounce", MarkerKind::TriangleUp),
    ("Rear Wall Bounce", MarkerKind::TriangleDown),
    ("Side Wall Bounce", MarkerKind::Cross),
    ("Total Early Reflection", MarkerKind::Star),
    ("Ceiling Reflection", MarkerKind::Square),
    ("Floor Reflection", MarkerKind::Diamond),
    ("Front", MarkerKind::Square),
    ("Rear", MarkerKind::Diamond),
    ("Side", MarkerKind::TriangleUp),
    ("Total Horizontal Reflection", MarkerKind::Star),
    ("Total Vertical Reflection", MarkerKind::Star),
    // -6 dB directivity crossings.
    ("+6dB", MarkerKind::Circle),
    ("-6dB", MarkerKind::Square),
];

/// Trend/regression helper trace predicate (matched against lower-cased trace name).
#[must_use]
pub fn is_trend_trace(lower_name: &str) -> bool {
    lower_name.contains("band")
        || lower_name.contains("midrange")
        || lower_name.contains("linear interpolation")
        || lower_name.contains("linear regression")
        || lower_name.contains("regression")
        || lower_name.contains("trend")
        || lower_name.ends_with(" slope")
}

/// Recommended/validity zone trace predicate (matched against lower-cased trace name).
#[must_use]
pub fn is_zone_trace(lower_name: &str) -> bool {
    lower_name.starts_with("recommended") || lower_name.ends_with(" zone")
}

/// Whether `name` denotes a helper overlay (trend line, band, confidence zone,
/// slope, phase, group-delay audibility bound, or `N/A` zone) that should not carry markers.
#[must_use]
pub fn is_helper_trace_name(name: &str) -> bool {
    if crate::GROUP_DELAY_AUDIBILITY
        .iter()
        .any(|bound| bound.label == name)
    {
        return true;
    }
    let lower = name.to_lowercase();
    lower == "n/a"
        || lower == "zero"
        || lower.starts_with("phase")
        || is_zone_trace(&lower)
        || lower.ends_with(" slope")
        || is_trend_trace(&lower)
}

/// Canonical marker for a measurement curve name, or `None` for helper traces.
/// Unknown names fall back to a deterministic djb2 hash over `MarkerKind::ALL`.
#[must_use]
pub fn marker_kind_for(name: &str) -> Option<MarkerKind> {
    if is_helper_trace_name(name) {
        return None;
    }
    if let Some((_, kind)) = MARKER_BY_NAME.iter().find(|(key, _)| *key == name) {
        return Some(*kind);
    }
    let mut hash: u32 = 5381;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(u32::from(byte));
    }
    Some(MarkerKind::ALL[(hash as usize) % MarkerKind::ALL.len()])
}

/// Plotly `marker.symbol` name for a measurement curve, or `None` for helper traces.
#[must_use]
pub fn marker_symbol_for(name: &str) -> Option<&'static str> {
    marker_kind_for(name).map(MarkerKind::plotly_name)
}

/// Stable fallback RGB color from [`GRAPH_COLORS`] for `trace_name`.
#[must_use]
pub fn fallback_curve_rgb(trace_name: &str) -> [u8; 3] {
    let hash = trace_name.bytes().fold(0usize, |hash, byte| {
        hash.wrapping_mul(33).wrapping_add(usize::from(byte))
    });
    GRAPH_COLORS[hash % GRAPH_COLORS.len()]
}

/// True fractional-octave moving-average smoothing over a frequency axis in Hz.
///
/// Averages finite samples inside `[f / 2^(octaves/2), f * 2^(octaves/2)]`,
/// working accurately on log-spaced, linear-spaced, and hybrid frequency grids
/// while preserving `NaN` gaps.
#[must_use]
pub fn smooth_octaves(frequency: &[f64], values: &[f64], octaves: f64) -> Vec<f64> {
    if !octaves.is_finite()
        || octaves <= 0.0
        || values.len() < 3
        || frequency.len() != values.len()
        || frequency.iter().any(|f| !f.is_finite() || *f <= 0.0)
    {
        return values.to_vec();
    }
    if !frequency.is_sorted() {
        return values.to_vec();
    }
    let ratio = 2.0_f64.powf(octaves / 2.0);
    frequency
        .iter()
        .zip(values)
        .map(|(&f, &value)| {
            if !value.is_finite() {
                return f64::NAN;
            }
            let first = frequency.partition_point(|&sample| sample < f / ratio);
            let last = frequency.partition_point(|&sample| sample <= f * ratio);
            let (sum, count) = values[first..last]
                .iter()
                .filter(|v| v.is_finite())
                .fold((0.0, 0_u32), |(sum, count), &v| (sum + v, count + 1));
            if count > 0 {
                sum / f64::from(count)
            } else {
                f64::NAN
            }
        })
        .collect()
}

/// Scientific 1-2-5-10 axis step targeting ~5 major intervals across `range`.
#[must_use]
pub fn nice_step(range: f64) -> f64 {
    let raw = range / 5.0;
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    for step in [1.0, 2.0, 5.0, 10.0] {
        if mag * step >= raw {
            return mag * step;
        }
    }
    mag * 10.0
}

/// Primary Y-axis tick step for SPL / frequency charts (5 dB standard scientific grid
/// on spans up to 60 dB, finer 1-2 dB on zoomed narrow spans).
#[must_use]
pub fn frequency_y_step(span: f64, explicit_step: f64) -> f64 {
    if explicit_step > 0.0 {
        explicit_step
    } else if span <= 60.0 {
        nice_step(span).min(5.0)
    } else {
        nice_step(span)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_aspect_box_never_produces_flat_graphs() {
        // Wide monitor with short available height (e.g. 1500x450): width shrinks to preserve 1.6:1!
        let (w, h) = fit_aspect_box(1500.0, 450.0, FREQ_PLOT_ASPECT, 96.0);
        assert!((h - 450.0).abs() < 1e-3);
        assert!((w - 720.0).abs() < 1e-3);
        assert!(((w / h) - FREQ_PLOT_ASPECT).abs() < 1e-3);

        // Narrow viewport (e.g. 400x800): height shrinks to preserve 1.6:1!
        let (w2, h2) = fit_aspect_box(400.0, 800.0, FREQ_PLOT_ASPECT, 96.0);
        assert!((w2 - 400.0).abs() < 1e-3);
        assert!((h2 - 250.0).abs() < 1e-3);
        assert!(((w2 / h2) - FREQ_PLOT_ASPECT).abs() < 1e-3);
    }

    #[test]
    fn canonical_markers_match_across_known_and_helper_traces() {
        assert_eq!(marker_symbol_for("On Axis"), Some("circle"));
        assert_eq!(marker_symbol_for("Listening Window"), Some("square"));
        assert_eq!(marker_symbol_for("Early Reflections"), Some("diamond"));
        assert_eq!(marker_symbol_for("Sound Power"), Some("triangle-up"));
        assert_eq!(marker_symbol_for("N/A"), None);
        assert_eq!(marker_symbol_for("recommended zone"), None);
        assert_eq!(marker_symbol_for("On Axis slope"), None);
    }

    #[test]
    fn smooth_octaves_preserves_nans_and_handles_hybrid_grids() {
        let freq = [100.0, 105.0, 110.0, 200.0, 400.0, 800.0];
        let vals = [0.0, 6.0, 12.0, f64::NAN, 10.0, 20.0];
        let out = smooth_octaves(&freq, &vals, 0.5);
        assert_eq!(out.len(), vals.len());
        assert!(out[3].is_nan());
        assert!((out[0] - 6.0).abs() < 1e-9);
    }
}
