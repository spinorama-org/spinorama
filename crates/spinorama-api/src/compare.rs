//! `GET /compare.webp`: two-speaker overlay pictures, rendered on the fly.
//!
//! Rust replacement for the Python `scripts/compare_render_server.py` +
//! `spinorama/compare_render.py` pair. The overlay uses one colour per
//! curve (measurement): the first speaker draws each curve as a
//! continuous line, the second dashed, in the same colour, with one
//! marker shape per measurement; the single-speaker variant draws
//! every curve in black with the same markers. Pictures are drawn from the
//! pristine trace bundles under
//! `<spin_files>/<speaker>/<origin>/<version>/traces/<measurement>.json`,
//! encoded as lossless WebP with a source caption and cached by content hash
//! for one day: repeat requests within the day are plain file reads.
//! Renders are serialised and
//! budgeted per minute, mirroring the Python service; budget exhaustion
//! answers 503 with `Retry-After` so the frontend can fall back to the
//! side-by-side pictures.

// Rust guideline compliant 2026-10-09

use std::collections::{HashMap, VecDeque};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use base64::Engine;
use fontdue::{Font, FontSettings};
use image::{ImageEncoder, Rgb, RgbImage};
use serde_json::Value;
use sha2::{Digest, Sha256};
use spinorama_dsp::{
    GROUP_DELAY_AUDIBILITY, GROUP_DELAY_AUDIBILITY_HZ, GROUP_DELAY_RANGE_MS, group_delay_ms,
};

mod annotations;
mod contour;
mod histogram;
mod radar;
mod spider;
mod summary;

/// Cache namespace; bump when the rendered picture changes shape.
pub(crate) const COMPARE_CACHE_VERSION: &str = "compare-v39-lossless";

const CONTOUR_MEASUREMENTS: [&str; 8] = [
    "SPL Horizontal Contour",
    "SPL Horizontal Contour Normalized",
    "SPL Vertical Contour",
    "SPL Vertical Contour Normalized",
    "SPL Horizontal Contour 3D",
    "SPL Horizontal Contour Normalized 3D",
    "SPL Vertical Contour 3D",
    "SPL Vertical Contour Normalized 3D",
];
const RADAR_MEASUREMENTS: [&str; 2] = ["SPL Horizontal Radar", "SPL Vertical Radar"];
pub(crate) const HEADPHONE_MEASUREMENTS: [&str; 3] = [
    "Frequency Response",
    "Frequency Response Compensated",
    "Target Deviation",
];
const FILTER_MEASUREMENTS: [&str; 10] = [
    "filters_eq",
    "filters_eq_full",
    "filters_spin_noeq",
    "filters_spin_auto",
    "filters_on_noeq",
    "filters_on_auto",
    "filters_lw_noeq",
    "filters_lw_auto",
    "filters_pir_noeq",
    "filters_pir_auto",
];
const FILTER_HISTOGRAMS: [&str; 6] = [
    "filters_on_hist_fullrange",
    "filters_on_hist_midrange",
    "filters_lw_hist_fullrange",
    "filters_lw_hist_midrange",
    "filters_pir_hist_fullrange",
    "filters_pir_hist_midrange",
];
const GLOBE_MEASUREMENTS: [&str; 4] = [
    "SPL Horizontal Globe",
    "SPL Vertical Globe",
    "SPL Horizontal Globe Normalized",
    "SPL Vertical Globe Normalized",
];

/// Measurements the comparison view may overlay (Python whitelist).
pub(crate) const ALLOWED_MEASUREMENTS: [&str; 15] = [
    "CEA2034",
    "CEA2034 Normalized",
    "On Axis",
    "Group Delay",
    "Estimated In-Room Response",
    "Estimated In-Room Response Normalized",
    "Early Reflections",
    "Horizontal Reflections",
    "Vertical Reflections",
    "SPL Horizontal",
    "SPL Horizontal Normalized",
    "SPL Vertical",
    "SPL Vertical Normalized",
    "Horizontal Directivity",
    "Vertical Directivity",
];

/// Width buckets the frontend may request (Python whitelist).
pub(crate) const ALLOWED_WIDTHS: [u32; 2] = [900, 1400];

/// Attribution line burned into every public picture.
const ATTRIBUTION_TEXT: &str = "spinorama.org  CC BY-NC-SA 4.0";

/// Supersampling factor for anti-aliased drawing (Python `_SS`).
const SS: u32 = 2;

/// Bundle value marking "no data" in the int16 payloads.
const SENTINEL: i16 = -32768;

/// Per-speaker colours where colour still encodes the speaker
/// (spider score polygons: one trace per speaker).
const SPEAKER_COLORS: [Rgb<u8>; 2] = [Rgb([0x5c, 0x77, 0xa5]), Rgb([0xdc, 0x84, 0x2a])];

/// Fallback per-curve colours when a bundle trace carries no colour
/// of its own, indexed by a hash of the curve name.
const GRAPH_COLORS: [Rgb<u8>; 8] = [
    Rgb([31, 119, 180]),
    Rgb([214, 39, 40]),
    Rgb([44, 140, 64]),
    Rgb([148, 75, 175]),
    Rgb([210, 110, 20]),
    Rgb([20, 140, 150]),
    Rgb([140, 80, 45]),
    Rgb([190, 55, 120]),
];

/// Curve colour of the single-speaker graph: black for every curve.
const SINGLE_COLOR: Rgb<u8> = Rgb([0, 0, 0]);

/// Colour of `N/A` valid-range zones (grey, like the static graphs).
const ZONE_COLOR: Rgb<u8> = Rgb([204, 204, 204]);

const GRID: Rgb<u8> = Rgb([205, 205, 205]);
const TEXT: Rgb<u8> = Rgb([35, 35, 35]);
const AXIS: Rgb<u8> = Rgb([120, 120, 120]);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum FontFamily {
    #[default]
    Default,
    Arial,
    Helvetica,
    Georgia,
    Times,
    Courier,
}

impl FontFamily {
    fn parse(value: Option<&String>) -> Self {
        match value.map(String::as_str) {
            Some("arial") => Self::Arial,
            Some("helvetica") => Self::Helvetica,
            Some("georgia") => Self::Georgia,
            Some("times") => Self::Times,
            Some("courier") => Self::Courier,
            _ => Self::Default,
        }
    }
}

fn parse_font_color(value: Option<&String>) -> Option<Rgb<u8>> {
    let hex = value?.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    Some(Rgb([
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ]))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum LegendPosition {
    #[default]
    Default,
    Top,
    Right,
    Bottom,
    Left,
}

impl LegendPosition {
    fn parse(value: Option<&String>) -> Self {
        match value.map(String::as_str) {
            Some("top") => Self::Top,
            Some("right") => Self::Right,
            Some("bottom") => Self::Bottom,
            Some("left") => Self::Left,
            _ => Self::Default,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum LegendLabel {
    #[default]
    Default,
    Short,
    Long,
}

impl LegendLabel {
    fn parse(value: Option<&String>) -> Self {
        match value.map(String::as_str) {
            Some("short") => Self::Short,
            Some("long") => Self::Long,
            _ => Self::Default,
        }
    }

    fn format(self, name: &str) -> &str {
        const LABELS: &[(&str, &str)] = &[
            ("Linear Regression", "Reg"),
            ("Band ±1.5dB", "±1.5dB"),
            ("Band ±3dB", "±3dB"),
            ("Estimated In-Room Response", "PIR"),
            ("On Axis", "ON"),
            ("Listening Window", "LW"),
            ("Early Reflections", "ER"),
            ("Sound Power", "SP"),
            ("Early Reflections DI", "ERDI"),
            ("Sound Power DI", "SPDI"),
            ("Ceiling Bounce", "CB"),
            ("Floor Bounce", "FB"),
            ("Front Wall Bounce", "FWB"),
            ("Rear Wall Bounce", "RWB"),
            ("Side Wall Bounce", "SWB"),
            ("Ceiling Reflection", "CR"),
            ("Floor Reflection", "FR"),
            ("Front", "F"),
            ("Rear", "R"),
            ("Side", "S"),
            ("Total Early Reflection", "TER"),
            ("Total Horizontal Reflection", "THR"),
            ("Total Vertical Reflection", "TVR"),
        ];
        match self {
            Self::Default => name,
            Self::Short => LABELS
                .iter()
                .find(|(long, _)| *long == name)
                .map_or(name, |(_, short)| short),
            Self::Long => LABELS
                .iter()
                .find(|(_, short)| *short == name)
                .map_or(name, |(long, _)| long),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Palette {
    #[default]
    Default,
    Klippel,
    Vibrant,
    Pastel,
    Dark,
    Monochrome,
}

impl Palette {
    fn parse(value: Option<&String>) -> Self {
        match value.map(String::as_str) {
            Some("klippel") => Self::Klippel,
            Some("vibrant") => Self::Vibrant,
            Some("pastel") => Self::Pastel,
            Some("dark") => Self::Dark,
            Some("monochrome") => Self::Monochrome,
            _ => Self::Default,
        }
    }

    fn colors(self) -> Option<Vec<Rgb<u8>>> {
        let values: &[[u8; 3]] = match self {
            Self::Default => return None,
            Self::Klippel => &[
                [92, 119, 165],
                [220, 132, 42],
                [200, 88, 87],
                [137, 181, 177],
                [113, 161, 82],
                [186, 176, 172],
                [225, 87, 89],
                [176, 122, 161],
                [118, 183, 178],
                [255, 157, 167],
            ],
            Self::Vibrant => &[
                [217, 64, 64],
                [0, 135, 135],
                [31, 119, 180],
                [43, 140, 76],
                [202, 139, 0],
                [160, 68, 168],
                [0, 140, 112],
                [195, 94, 21],
            ],
            Self::Pastel => &[
                [190, 85, 105],
                [178, 115, 47],
                [105, 137, 55],
                [56, 141, 104],
                [85, 125, 185],
                [134, 112, 180],
                [171, 96, 145],
                [155, 116, 74],
            ],
            Self::Dark => &[
                [78, 88, 160],
                [172, 71, 57],
                [26, 125, 76],
                [153, 108, 20],
                [127, 72, 132],
                [65, 90, 130],
                [159, 69, 34],
                [59, 120, 126],
            ],
            Self::Monochrome => &[
                [35, 43, 55],
                [65, 74, 86],
                [95, 103, 113],
                [118, 126, 132],
                [145, 151, 154],
                [75, 80, 85],
                [105, 110, 115],
                [130, 135, 140],
            ],
        };
        Some(values.iter().copied().map(Rgb).collect())
    }
}

fn klippel_index(name: &str) -> Option<usize> {
    let name = name.trim().trim_start_matches('-');
    const NAMES: &[(&str, usize)] = &[
        ("Linear Regression", 0),
        ("Band ±1.5dB", 1),
        ("Band ±3dB", 1),
        ("Estimated In-Room Response", 0),
        ("On Axis", 0),
        ("Listening Window", 1),
        ("Early Reflections", 2),
        ("Sound Power", 3),
        ("Early Reflections DI", 4),
        ("Sound Power DI", 5),
        ("Ceiling Bounce", 1),
        ("Floor Bounce", 2),
        ("Front Wall Bounce", 3),
        ("Rear Wall Bounce", 4),
        ("Side Wall Bounce", 5),
        ("Ceiling Reflection", 1),
        ("Floor Reflection", 2),
        ("Front", 1),
        ("Rear", 2),
        ("Side", 3),
        ("Total Early Reflection", 7),
        ("Total Horizontal Reflection", 8),
        ("Total Vertical Reflection", 9),
        ("10°", 1),
        ("20°", 2),
        ("30°", 3),
        ("40°", 4),
        ("50°", 5),
        ("60°", 6),
        ("70°", 7),
        ("500 Hz", 1),
        ("1000 Hz", 2),
        ("2000 Hz", 3),
        ("10000 Hz", 4),
        ("15000 Hz", 5),
        ("100 Hz", 0),
        ("125 Hz", 1),
        ("160 Hz", 2),
        ("200 Hz", 3),
        ("250 Hz", 4),
        ("315 Hz", 5),
        ("400 Hz", 6),
        ("1600 Hz", 8),
        ("2500 Hz", 0),
        ("3150 Hz", 1),
        ("4000 Hz", 2),
        ("5000 Hz", 3),
        ("6000 Hz", 4),
        ("8000 Hz", 5),
    ];
    NAMES
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, index)| *index)
}

/// Display options for a rendered graph picture, supplied as query
/// parameters (`trend`, `zones`, `grid`, `legend`, `smooth`,
/// `splrange`). Mirrors the old client-side plot configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RenderOptions {
    pub dark: bool,
    pub colorful: bool,
    markers: bool,
    palette: Palette,
    contour_scale: contour::ColorScale,
    colorbar: bool,
    colorbar_thickness: u16,
    colorbar_length: u16,
    phase: bool,
    group_delay: bool,
    phase_wrap: bool,
    phase_remove_delay: bool,
    pub trend: bool,
    pub zones: bool,
    pub annotations: bool,
    pub grid: bool,
    pub legend: bool,
    legend_position: LegendPosition,
    legend_label: LegendLabel,
    legend_offset: [f64; 2],
    pub font_delta: i8,
    font_family: FontFamily,
    font_color: Option<Rgb<u8>>,
    pub margins: [u16; 4],
    /// Octave smoothing width (0 = off), applied in log-frequency.
    pub smooth_oct: f64,
    /// Force the primary Y axis to span this many dB.
    pub spl_range_db: Option<f64>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            dark: false,
            colorful: false,
            markers: true,
            palette: Palette::Default,
            contour_scale: contour::ColorScale::Default,
            colorbar: true,
            colorbar_thickness: 0,
            colorbar_length: 0,
            phase: true,
            group_delay: true,
            phase_wrap: true,
            phase_remove_delay: true,
            trend: true,
            zones: false,
            annotations: true,
            grid: true,
            legend: true,
            legend_position: LegendPosition::Default,
            legend_label: LegendLabel::Default,
            legend_offset: [0.0; 2],
            font_delta: 0,
            font_family: FontFamily::Default,
            font_color: None,
            margins: [0; 4],
            smooth_oct: 0.0,
            spl_range_db: None,
        }
    }
}

impl RenderOptions {
    fn text_color(&self) -> Rgb<u8> {
        match (self.font_color, self.dark) {
            (Some(color), true) => Rgb(color.0.map(|channel| 255 - channel)),
            (Some(color), false) => color,
            (None, _) => TEXT,
        }
    }

    fn parse(query: &HashMap<String, String>, zones_default: bool) -> Self {
        let flag = |key: &str, default: bool| {
            query
                .get(key)
                .map_or(default, |v| !matches!(v.as_str(), "0" | "false" | "off"))
        };
        let smooth_oct = query
            .get("smooth")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0)
            .unwrap_or(0.0);
        let spl_range_db = query
            .get("splrange")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && (10.0..=120.0).contains(v));
        let margin = |key: &str| {
            query
                .get(key)
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|v| *v <= 160)
                .unwrap_or(0)
        };
        let font_delta = query
            .get("fontdelta")
            .and_then(|v| v.parse::<i8>().ok())
            .filter(|v| (-6..=6).contains(v))
            .unwrap_or(0);
        let offset = |key: &str| {
            query
                .get(key)
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && (-1.0..=1.0).contains(value))
                .unwrap_or(0.0)
        };
        Self {
            dark: flag("dark", false),
            colorful: flag("colorful", false),
            markers: flag("markers", !flag("colorful", false)),
            palette: Palette::parse(query.get("palette")),
            contour_scale: contour::ColorScale::parse(query.get("contour_scale")),
            colorbar: flag("colorbar", true),
            colorbar_thickness: query
                .get("colorbar_thickness")
                .and_then(|v| v.parse().ok())
                .filter(|v| (1..=50).contains(v))
                .unwrap_or(0),
            colorbar_length: query
                .get("colorbar_length")
                .and_then(|v| v.parse().ok())
                .filter(|v| (1..=100).contains(v))
                .unwrap_or(0),
            phase: flag("phase", true),
            group_delay: flag("group_delay", true),
            phase_wrap: flag("phase_wrap", true),
            phase_remove_delay: flag("phase_remove_delay", true),
            trend: flag("trend", true),
            zones: flag("zones", zones_default),
            annotations: flag("annotations", true),
            grid: flag("grid", true),
            legend: flag("legend", true),
            legend_position: LegendPosition::parse(query.get("legend_position")),
            legend_label: LegendLabel::parse(query.get("legend_label")),
            legend_offset: [offset("legend_x"), offset("legend_y")],
            font_delta,
            font_family: FontFamily::parse(query.get("font_family")),
            font_color: parse_font_color(query.get("font_color")),
            margins: [
                margin("margin_l"),
                margin("margin_r"),
                margin("margin_t"),
                margin("margin_b"),
            ],
            smooth_oct,
            spl_range_db,
        }
    }

    /// Licence-restricted pictures: black-and-white line graphs with
    /// markers and a greyscale for contours/globes, whatever display
    /// options the client asked for. Applied before the cache key is
    /// computed so a colour render can never be served for them.
    fn force_monochrome(&mut self) {
        self.colorful = false;
        self.markers = true;
        self.palette = Palette::Default;
        self.contour_scale = contour::ColorScale::Gray;
        self.font_color = None;
    }

    /// Stable cache-key fragment; empty for the default options so
    /// existing compare cache entries stay valid.
    fn cache_key(&self) -> String {
        if *self == Self::default() {
            return String::new();
        }
        format!(
            "d{}c{}k{}p{:?}q{:?}b{}-{}-{}ph{}-{}-{}-{}t{}z{}a{}g{}l{}-{:?}-{:?}-{:.4}-{:.4}s{:.4}r{}f{}-{:?}-{:?}m{}-{}-{}-{}",
            u8::from(self.dark),
            u8::from(self.colorful),
            u8::from(self.markers),
            self.palette,
            self.contour_scale,
            u8::from(self.colorbar),
            self.colorbar_thickness,
            self.colorbar_length,
            u8::from(self.phase),
            u8::from(self.group_delay),
            u8::from(self.phase_wrap),
            u8::from(self.phase_remove_delay),
            u8::from(self.trend),
            u8::from(self.zones),
            u8::from(self.annotations),
            u8::from(self.grid),
            u8::from(self.legend),
            self.legend_position,
            self.legend_label,
            self.legend_offset[0],
            self.legend_offset[1],
            self.smooth_oct,
            self.spl_range_db.unwrap_or(0.0),
            self.font_delta,
            self.font_family,
            self.font_color,
            self.margins[0],
            self.margins[1],
            self.margins[2],
            self.margins[3],
        )
    }
}

/// A moving average over a frequency window of the requested width.
fn smooth_octaves(frequency: &[f64], values: &[f64], octaves: f64) -> Vec<f64> {
    if !octaves.is_finite()
        || octaves <= 0.0
        || frequency.len() != values.len()
        || frequency.iter().any(|f| !f.is_finite() || *f <= 0.0)
        || !frequency.is_sorted()
    {
        return values.to_vec();
    }
    let ratio = 2.0_f64.powf(octaves / 2.0);
    frequency
        .iter()
        .zip(values)
        .map(|(&f, &value)| {
            if !value.is_finite() {
                return value;
            }
            let first = frequency.partition_point(|&sample| sample < f / ratio);
            let last = frequency.partition_point(|&sample| sample <= f * ratio);
            let (sum, count) = values[first..last]
                .iter()
                .filter(|v| v.is_finite())
                .fold((0.0, 0_u32), |(sum, count), value| (sum + value, count + 1));
            sum / f64::from(count)
        })
        .collect()
}

/// Shared compare-render state: cache directory, render budget, and the
/// one-render-at-a-time lock.
pub(crate) struct CompareState {
    cache_dir: PathBuf,
    renders: Mutex<VecDeque<Instant>>,
    render_lock: Mutex<()>,
}

impl CompareState {
    pub(crate) fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            renders: Mutex::new(VecDeque::new()),
            render_lock: Mutex::new(()),
        }
    }

    fn budget_available(&self, now: Instant, cost: usize) -> bool {
        // 60/min: one speaker page asks for ~30 unique graphs, and the
        // serialised renderer needs ~0.4 s each, so 20/min made a
        // single cold page load exhaust the budget (503s for humans).
        let limit = std::env::var("SPINORAMA_COMPARE_MAX_RENDERS_PER_MIN")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .map_or(60, |value| value.max(1));
        let mut renders = self.renders.lock().unwrap_or_else(|e| e.into_inner());
        while renders
            .front()
            .is_some_and(|first| now.duration_since(*first) > Duration::from_secs(60))
        {
            renders.pop_front();
        }
        if renders.len().saturating_add(cost) > limit {
            return false;
        }
        renders.extend(std::iter::repeat_n(now, cost));
        true
    }
}

/// A rendered (or cached) comparison picture.
pub(crate) struct ComparePicture {
    pub body: Vec<u8>,
    pub cache_hit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ComparisonLayout {
    Overlay,
    Paired,
}

/// A client-visible compare failure.
#[derive(Debug)]
pub(crate) struct CompareFailure {
    pub status: u16,
    pub message: String,
    pub retry_after: Option<u32>,
}

impl CompareFailure {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            retry_after: None,
        }
    }
}

type CompareResult<T> = std::result::Result<T, CompareFailure>;

fn fail<T>(status: u16, message: impl Into<String>) -> CompareResult<T> {
    Err(CompareFailure::new(status, message))
}

/// Trend/helper traces toggled by the `trend` option (old plot-config
/// `trendNames`, matched loosely on the lower-cased name).
fn is_trend_trace(lower_name: &str) -> bool {
    lower_name.contains("band")
        || lower_name.contains("midrange")
        || lower_name.contains("linear interpolation")
        || lower_name.contains("linear regression")
        || lower_name.contains("regression")
        || lower_name.contains("trend")
        || lower_name.ends_with(" slope")
}

/// Whether a trace is drawn without markers: trend/band helpers,
/// confidence zones, slope helpers, and `N/A` valid-range zones.
fn is_helper_trace(name: &str) -> bool {
    if GROUP_DELAY_AUDIBILITY
        .iter()
        .any(|bound| bound.label == name)
    {
        return true;
    }
    let lower = name.to_lowercase();
    lower == "n/a"
        || lower == "zero"
        || lower.starts_with("phase")
        || lower.starts_with("recommended")
        || lower.ends_with(" zone")
        || lower.ends_with(" slope")
        || is_trend_trace(&lower)
}

/// Marker shape distinguishing measurement curves that share one
/// colour. The order of [`MARKERS`] mirrors `SCAN_SYMBOLS` in
/// `spinorama-generate` (the static speaker-graph style), including
/// the hash fallback for unknown names; keep the two in sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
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

const MARKERS: [Marker; 10] = [
    Marker::Circle,
    Marker::Square,
    Marker::Diamond,
    Marker::Cross,
    Marker::X,
    Marker::TriangleUp,
    Marker::TriangleDown,
    Marker::TriangleLeft,
    Marker::TriangleRight,
    Marker::Star,
];

/// Canonical marker per measurement name (mirror of `MARKER_BY_NAME`
/// in `spinorama-generate`; keep in sync). Keyed by name, not trace
/// position, so one measurement carries the same shape for both
/// speakers. Mirror angles share a shape.
const MARKER_BY_NAME: &[(&str, Marker)] = &[
    ("On Axis", Marker::Circle),
    ("ON", Marker::Circle),
    ("Listening Window", Marker::Square),
    ("Early Reflections", Marker::Diamond),
    ("Sound Power", Marker::TriangleUp),
    ("Early Reflections DI", Marker::Cross),
    ("Sound Power DI", Marker::X),
    ("Estimated In-Room Response", Marker::Star),
    ("Group Delay (ms)", Marker::Circle),
    ("10°", Marker::Square),
    ("-10°", Marker::Square),
    ("20°", Marker::Diamond),
    ("-20°", Marker::Diamond),
    ("30°", Marker::TriangleUp),
    ("-30°", Marker::TriangleUp),
    ("40°", Marker::TriangleDown),
    ("-40°", Marker::TriangleDown),
    ("50°", Marker::Cross),
    ("-50°", Marker::Cross),
    ("60°", Marker::X),
    ("-60°", Marker::X),
    ("70°", Marker::Star),
    ("-70°", Marker::Star),
    ("80°", Marker::TriangleLeft),
    ("-80°", Marker::TriangleLeft),
    ("90°", Marker::TriangleRight),
    ("-90°", Marker::TriangleRight),
    ("Ceiling Bounce", Marker::Square),
    ("Floor Bounce", Marker::Diamond),
    ("Front Wall Bounce", Marker::TriangleUp),
    ("Rear Wall Bounce", Marker::TriangleDown),
    ("Side Wall Bounce", Marker::Cross),
    ("Total Early Reflection", Marker::Star),
    ("Ceiling Reflection", Marker::Square),
    ("Floor Reflection", Marker::Diamond),
    ("Front", Marker::Square),
    ("Rear", Marker::Diamond),
    ("Side", Marker::TriangleUp),
    ("Total Horizontal Reflection", Marker::Star),
    ("Total Vertical Reflection", Marker::Star),
    ("+6dB", Marker::Circle),
    ("-6dB", Marker::Square),
];

/// Marker for a measurement name, `None` for helper traces. Unknown
/// names fall back to a stable hash (djb2, as in `spinorama-generate`).
fn marker_for(name: &str) -> Option<Marker> {
    if is_helper_trace(name) {
        return None;
    }
    if let Some((_, marker)) = MARKER_BY_NAME.iter().find(|(key, _)| *key == name) {
        return Some(*marker);
    }
    let mut hash: u32 = 5381;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(u32::from(byte));
    }
    Some(MARKERS[(hash as usize) % MARKERS.len()])
}

/// Stable fallback colour for a curve name (same hash as the
/// renderer's `color_index`).
fn curve_color(trace_name: &str) -> Rgb<u8> {
    let hash = trace_name.bytes().fold(0usize, |hash, byte| {
        hash.wrapping_mul(33).wrapping_add(usize::from(byte))
    });
    GRAPH_COLORS[hash % GRAPH_COLORS.len()]
}

/// Colour of one trace: black for a single speaker; in a comparison,
/// one colour per curve — the bundle's own colour when it carries
/// one, else [`curve_color`] — shared by both speakers, which are
/// told apart by line style (first continuous, second dashed).
/// `N/A` zones stay grey.
fn trace_color(trace_name: &str, bundle_color: Option<Rgb<u8>>, speaker_count: usize) -> Rgb<u8> {
    if trace_name.eq_ignore_ascii_case("N/A") {
        return ZONE_COLOR;
    }
    if speaker_count >= 2 {
        bundle_color.unwrap_or_else(|| curve_color(trace_name))
    } else {
        SINGLE_COLOR
    }
}

/// One decoded bundle trace, with the bundle's per-trace colour
/// retained for comparison rendering.
#[derive(Default)]
struct Trace {
    name: String,
    axis: String,
    color: Option<Rgb<u8>>,
    frequency: Vec<f64>,
    values: Vec<f64>,
    polygon: Vec<[f64; 2]>,
    opacity: f64,
    dashed: bool,
    show_legend: bool,
    phase: Option<PhaseData>,
}

impl Trace {
    fn frequencies<'a>(&'a self, legacy_grid: &'a [f64]) -> &'a [f64] {
        if self.frequency.is_empty() {
            legacy_grid
        } else {
            &self.frequency
        }
    }
}

struct PhaseData {
    frequency: Vec<f64>,
    measured: Vec<f64>,
    corrected: Vec<f64>,
}

impl PhaseData {
    fn parse(value: &Value) -> Option<Self> {
        let numbers = |key: &str| -> Option<Vec<f64>> {
            Some(
                value
                    .get(key)?
                    .as_array()?
                    .iter()
                    .map(|v| v.as_f64().unwrap_or(f64::NAN))
                    .collect(),
            )
        };
        let frequency = numbers("freq")?;
        let measured = numbers("measured")?;
        let corrected = numbers("corrected")?;
        if frequency.len() < 2
            || measured.len() != frequency.len()
            || corrected.len() != frequency.len()
        {
            return None;
        }
        Some(Self {
            frequency,
            measured,
            corrected,
        })
    }

    fn samples(&self, options: &RenderOptions) -> Vec<(f64, f64)> {
        let values = if options.phase_remove_delay {
            &self.corrected
        } else {
            &self.measured
        };
        self.frequency
            .iter()
            .copied()
            .zip(values.iter().copied())
            .map(|(frequency, value)| {
                (
                    frequency,
                    if options.phase_wrap {
                        (value + 180.0).rem_euclid(360.0) - 180.0
                    } else {
                        value
                    },
                )
            })
            .collect()
    }

    fn group_delay(&self, options: &RenderOptions) -> Vec<(f64, f64)> {
        let values = if options.phase_remove_delay {
            &self.corrected
        } else {
            &self.measured
        };
        self.frequency
            .iter()
            .copied()
            .zip(group_delay_ms(&self.frequency, values))
            .collect()
    }
}

/// One decoded trace bundle.
struct Bundle {
    freq_min: f64,
    freq_max: f64,
    points: usize,
    y_range: Option<(f64, f64)>,
    y2_range: Option<(f64, f64)>,
    traces: Vec<Trace>,
    annotation_requests: Vec<annotations_rust::RawRequest>,
}

fn samples(value: &Value) -> Option<Vec<f64>> {
    value.as_array().map(|values| {
        values
            .iter()
            .map(|value| value.as_f64().unwrap_or(f64::NAN))
            .collect()
    })
}

fn decode_values(trace: &Value) -> Vec<f64> {
    if let Some(values) = samples(&trace["y_values"]) {
        return values;
    }
    let Some(encoded) = trace.get("y_int16_b64").and_then(Value::as_str) else {
        return Vec::new();
    };
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
        return Vec::new();
    };
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let value = i16::from_le_bytes(*pair);
            if value == SENTINEL {
                f64::NAN
            } else {
                f64::from(value) / 100.0
            }
        })
        .collect()
}

fn range_of(bundle: &Value, key: &str) -> Option<(f64, f64)> {
    let items = bundle.get(key)?.as_array()?;
    if items.len() != 2 {
        return None;
    }
    Some((items[0].as_f64()?, items[1].as_f64()?))
}

fn parse_bundle(text: &str) -> Result<Bundle> {
    let value: Value = serde_json::from_str(text).context("parsing trace bundle")?;
    let traces: Vec<Trace> = value
        .get("traces")
        .and_then(Value::as_array)
        .map(|traces| {
            traces
                .iter()
                .map(|trace| Trace {
                    name: trace
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    axis: trace
                        .get("axis")
                        .and_then(Value::as_str)
                        .unwrap_or("y")
                        .to_owned(),
                    color: trace
                        .get("color")
                        .and_then(Value::as_str)
                        .and_then(|text| parse_font_color(Some(&text.to_owned()))),
                    frequency: samples(&trace["x_values"]).unwrap_or_default(),
                    values: decode_values(trace),
                    polygon: trace
                        .get("polygon")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default(),
                    opacity: trace.get("opacity").and_then(Value::as_f64).unwrap_or(1.0),
                    dashed: trace
                        .get("dash")
                        .and_then(Value::as_str)
                        .is_some_and(|v| v != "solid"),
                    show_legend: trace
                        .get("showlegend")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    phase: trace.get("phase").and_then(PhaseData::parse),
                })
                .collect()
        })
        .unwrap_or_default();
    if value
        .get("v")
        .and_then(Value::as_u64)
        .is_some_and(|version| version >= 3)
    {
        anyhow::ensure!(
            traces.iter().all(|trace: &Trace| {
                trace.frequency.len() >= 2 && trace.frequency.len() == trace.values.len()
            }),
            "invalid trace frequencies"
        );
    }
    Ok(Bundle {
        freq_min: value.get("freq_min").and_then(Value::as_f64).unwrap_or(0.0),
        freq_max: value.get("freq_max").and_then(Value::as_f64).unwrap_or(0.0),
        points: value
            .get("points")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .try_into()
            .unwrap_or(0),
        y_range: range_of(&value, "y_range"),
        y2_range: range_of(&value, "y2_range"),
        traces,
        annotation_requests: value
            .get("annotation_requests")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default(),
    })
}

fn encode_float_samples(values: &[f64]) -> Value {
    let bytes: Vec<_> = values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    serde_json::json!({
        "dtype": "f8",
        "bdata": base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

/// Reads a generated headphone bundle as a frequency figure.
///
/// # Errors
/// Returns an error when the bundle is missing, corrupt, or has no usable curves.
pub(crate) fn headphone_figure(path: &Path) -> Result<Value> {
    let bundle = parse_bundle(&std::fs::read_to_string(path)?)?;
    // Bound the reconstructed grid for earlier bundle versions.
    anyhow::ensure!(bundle.points <= 100_000, "invalid headphone frequency grid");
    let legacy_grid = bundle.freqs();
    let traces: Vec<_> = bundle
        .traces
        .into_iter()
        .filter(|trace| {
            let frequencies = trace.frequencies(&legacy_grid);
            trace.axis == "y" && frequencies.len() >= 2 && trace.values.len() == frequencies.len()
        })
        .map(|trace| {
            let color = trace
                .color
                .map(|Rgb([r, g, b])| format!("#{r:02x}{g:02x}{b:02x}"));
            let dash = if trace.name == "Zero" {
                "dot"
            } else if trace.dashed {
                "dash"
            } else {
                "solid"
            };
            serde_json::json!({
                "type": "scatter",
                "mode": "lines",
                "name": trace.name,
                "x": encode_float_samples(trace.frequencies(&legacy_grid)),
                "y": encode_float_samples(&trace.values),
                "line": {"color": color, "dash": dash},
                "opacity": trace.opacity,
                "showlegend": trace.show_legend,
            })
        })
        .collect();
    anyhow::ensure!(!traces.is_empty(), "missing headphone curves");
    let has_zero = traces.iter().any(|trace| trace["name"] == "Zero");
    Ok(serde_json::json!({
        "data": traces,
        "layout": {
            "xaxis": {"type": "log", "range": [bundle.freq_min.max(20.0).log10(), bundle.freq_max.log10()], "title": "Frequency (Hz)"},
            "yaxis": {"range": bundle.y_range, "title": "SPL (dB)"},
            "hide_zero_line": has_zero,
        },
    }))
}

fn parse_eq_comparison(text: &str) -> Result<Bundle> {
    let value: Value = serde_json::from_str(text).context("parsing EQ comparison")?;
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .context("missing EQ curves")?;
    let first = data.first().context("no EQ curves")?;
    let frequencies: Vec<f64> = first
        .get("x")
        .and_then(Value::as_array)
        .context("missing EQ frequencies")?
        .iter()
        .map(|v| v.as_f64().unwrap_or(f64::NAN))
        .collect();
    if frequencies.len() < 2 || frequencies.len() > 100_000 {
        anyhow::bail!("invalid EQ frequencies");
    }
    let freq_min = frequencies[0];
    let freq_max = frequencies[frequencies.len() - 1];
    if !freq_min.is_finite() || !freq_max.is_finite() || freq_min <= 0.0 || freq_max <= freq_min {
        anyhow::bail!("invalid EQ frequency range");
    }
    #[expect(clippy::cast_precision_loss, reason = "point count is bounded")]
    for (i, frequency) in frequencies.iter().enumerate() {
        let expected =
            freq_min * (freq_max / freq_min).powf(i as f64 / (frequencies.len() - 1) as f64);
        if !frequency.is_finite() || (frequency / expected - 1.0).abs() > 1e-6 {
            anyhow::bail!("EQ frequencies must be logarithmically spaced");
        }
    }
    let mut traces = Vec::with_capacity(data.len());
    for item in data {
        let x = item
            .get("x")
            .and_then(Value::as_array)
            .context("missing EQ frequencies")?;
        let y = item
            .get("y")
            .and_then(Value::as_array)
            .context("missing EQ values")?;
        if x.len() != frequencies.len()
            || y.len() != frequencies.len()
            || x.iter()
                .zip(&frequencies)
                .any(|(a, b)| a.as_f64().is_none_or(|v| (v / b - 1.0).abs() > 1e-6))
        {
            anyhow::bail!("EQ curves have incompatible frequency grids");
        }
        traces.push(Trace {
            name: item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("EQ")
                .to_owned(),
            axis: "y".to_owned(),
            frequency: x
                .iter()
                .map(|value| value.as_f64().unwrap_or(f64::NAN))
                .collect(),
            values: y.iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect(),
            opacity: 1.0,
            show_legend: true,
            ..Trace::default()
        });
    }
    Ok(Bundle {
        freq_min,
        freq_max,
        points: frequencies.len(),
        y_range: value
            .get("layout")
            .and_then(|v| v.get("yaxis"))
            .and_then(|v| range_of(v, "range")),
        y2_range: None,
        traces,
        annotation_requests: Vec::new(),
    })
}

impl Bundle {
    fn freqs(&self) -> Vec<f64> {
        if self.points < 2 || self.freq_min <= 0.0 || self.freq_max <= self.freq_min {
            return Vec::new();
        }
        let ratio = self.freq_max / self.freq_min;
        (0..self.points)
            .map(|i| {
                #[expect(clippy::cast_precision_loss, reason = "point counts fit in f64")]
                let t = i as f64 / (self.points - 1) as f64;
                self.freq_min * ratio.powf(t)
            })
            .collect()
    }

    fn visible_traces(&self, opts: &RenderOptions, comparison: bool) -> Vec<&Trace> {
        self.traces
            .iter()
            .filter(|trace| {
                let name = trace.name.to_lowercase();
                if name == "phase (deg)" && !opts.phase {
                    return false;
                }
                // Filled bands lose their polygon geometry in trace bundles.
                // Keep short reference lines such as Midrange Band +3dB.
                if comparison && name.starts_with("band ") {
                    return false;
                }
                let is_zone = name.starts_with("recommended") || name.ends_with(" zone");
                if is_zone && !opts.zones {
                    return false;
                }
                if is_trend_trace(&name) && !opts.trend {
                    return false;
                }
                true
            })
            .collect()
    }
}

/// Union of the bundles' layout ranges for one axis, else data range.
fn axis_range(bundles: &[&Bundle], axis: &str) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (None::<f64>, None::<f64>);
    for bundle in bundles {
        let range = if axis == "y" {
            bundle.y_range
        } else {
            bundle.y2_range
        };
        if let Some((r_lo, r_hi)) = range {
            lo = Some(lo.map_or(r_lo, |v: f64| v.min(r_lo)));
            hi = Some(hi.map_or(r_hi, |v: f64| v.max(r_hi)));
        }
    }
    if let (Some(lo), Some(hi)) = (lo, hi)
        && hi > lo
    {
        return Some((lo, hi));
    }
    let mut values: Vec<f64> = Vec::new();
    for bundle in bundles {
        for trace in &bundle.traces {
            if trace.axis == axis {
                values.extend(trace.values.iter().copied().filter(|v| v.is_finite()));
            }
        }
    }
    if values.is_empty() {
        return None;
    }
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let pad = ((hi - lo) * 0.08).max(1.0);
    Some((lo - pad, hi + pad))
}

/// Formats a tick like Python's `%g` (no trailing zeros).
fn fmt_tick(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "checked integral and bounded"
        )]
        let int = value as i64;
        format!("{int}")
    } else {
        format!("{value:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

fn nice_ticks(lo: f64, hi: f64) -> Vec<f64> {
    let span = hi - lo;
    let mut step = 50.0;
    for candidate in [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0] {
        step = candidate;
        if span / step <= 10.0 {
            break;
        }
    }
    if span / step > 10.0 {
        let magnitude = 10_f64.powf((span / 10.0).log10().floor());
        step = [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .map(|factor| factor * magnitude)
            .find(|candidate| span / candidate <= 10.0)
            .unwrap_or(10.0 * magnitude);
    }
    let mut ticks = Vec::new();
    let mut value = (lo / step).ceil() * step;
    while value <= hi + 1e-9 {
        ticks.push(value);
        value += step;
    }
    ticks
}

/// Loads the first usable font from the candidate paths.
fn load_font(family: FontFamily) -> Option<Font> {
    let env_font = std::env::var("SPINORAMA_FONT").unwrap_or_default();
    let selected: &[&str] = match family {
        FontFamily::Default => &[],
        FontFamily::Arial => &[
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/arial.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ],
        FontFamily::Helvetica => &[
            "/System/Library/Fonts/Helvetica.ttc",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ],
        FontFamily::Georgia => &[
            "/System/Library/Fonts/Supplemental/Georgia.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/georgia.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        ],
        FontFamily::Times => &[
            "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/times.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSerif-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        ],
        FontFamily::Courier => &[
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/cour.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationMono-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ],
    };
    let mut candidates: Vec<PathBuf> = selected.iter().map(PathBuf::from).collect();
    if !env_font.is_empty() {
        candidates.push(PathBuf::from(env_font));
    }
    candidates.extend(
        [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/opt/homebrew/share/fonts/DejaVuSans.ttf",
        ]
        .into_iter()
        .map(PathBuf::from),
    );
    for candidate in candidates {
        if let Ok(bytes) = std::fs::read(&candidate)
            && let Ok(font) = Font::from_bytes(bytes, FontSettings::default())
        {
            return Some(font);
        }
    }
    None
}

fn text_width(font: &Font, text: &str, px: f32) -> f64 {
    text.chars()
        .map(|c| f64::from(font.metrics(c, px).advance_width))
        .sum()
}

/// Draws text at horizontal origin `x` and baseline `y`, alpha-blended.
fn draw_text(img: &mut RgbImage, font: &Font, text: &str, px: f32, x: f64, y: f64, color: Rgb<u8>) {
    let mut cursor = x;
    for c in text.chars() {
        let (metrics, bitmap) = font.rasterize(c, px);
        for (i, &coverage) in bitmap.iter().enumerate() {
            if coverage == 0 || metrics.width == 0 {
                continue;
            }
            #[expect(clippy::cast_possible_truncation, reason = "bitmap fits in i32")]
            #[expect(clippy::cast_possible_wrap, reason = "bitmap fits in i32")]
            let bx = (i % metrics.width) as i32;
            #[expect(clippy::cast_possible_truncation, reason = "bitmap fits in i32")]
            #[expect(clippy::cast_possible_wrap, reason = "bitmap fits in i32")]
            let by = (i / metrics.width) as i32;
            let px_x = cursor.round() as i32 + metrics.xmin + bx;
            let px_y = y.round() as i32 - metrics.ymin - metrics.height as i32 + by;
            if px_x < 0 || px_y < 0 {
                continue;
            }
            if let (Ok(ux), Ok(uy)) = (u32::try_from(px_x), u32::try_from(px_y))
                && let Some(pixel) = img.get_pixel_mut_checked(ux, uy)
            {
                let alpha = f64::from(coverage) / 255.0;
                for (channel, target) in pixel.0.iter_mut().zip(color.0.iter()) {
                    #[expect(clippy::cast_possible_truncation, reason = "blend stays in 0..=255")]
                    let blended = (f64::from(*channel) * (1.0 - alpha) + f64::from(*target) * alpha)
                        .round() as u8;
                    *channel = blended;
                }
            }
        }
        cursor += f64::from(metrics.advance_width);
    }
}

/// Baseline that centers the actual glyph ink around `center`.
fn centered_baseline(font: &Font, text: &str, px: f32, center: f64) -> f64 {
    let top = text
        .chars()
        .map(|c| {
            let m = font.metrics(c, px);
            m.ymin + m.height as i32
        })
        .max()
        .unwrap_or(0);
    let bottom = text
        .chars()
        .map(|c| font.metrics(c, px).ymin)
        .min()
        .unwrap_or(0);
    center + f64::from(top + bottom) / 2.0
}

fn fit_text(font: &Font, text: &str, px: f32, width: f64) -> f32 {
    px * (width / text_width(font, text, px).max(1.0)).min(1.0) as f32
}

fn draw_axis_title(
    img: &mut RgbImage,
    font: &Font,
    text: &str,
    px: f32,
    x: f64,
    center_y: f64,
    style: (bool, Rgb<u8>, Rgb<u8>),
) {
    let (right, text_color, background) = style;
    let width = text_width(font, text, px).ceil() as u32 + 4;
    let height = (px * 1.5).ceil() as u32;
    let mut label = RgbImage::from_pixel(width, height, background);
    let baseline = centered_baseline(font, text, px, f64::from(height) / 2.0);
    draw_text(&mut label, font, text, px, 2.0, baseline, text_color);
    let rotated = if right {
        image::imageops::rotate90(&label)
    } else {
        image::imageops::rotate270(&label)
    };
    image::imageops::overlay(
        img,
        &rotated,
        (x - f64::from(rotated.width()) / 2.0).round() as i64,
        (center_y - f64::from(rotated.height()) / 2.0).round() as i64,
    );
}

/// Encodes a plot losslessly with an attribution footer below the graph.
fn attributed_webp(image: &RgbImage, caption: &str, font: Option<&Font>) -> Result<Vec<u8>> {
    let mut output;
    let graph = if let Some(font) = font {
        let width = image.width();
        let height = image.height();
        let background = *image.get_pixel(0, height - 1);
        let text_color = if background
            .0
            .iter()
            .map(|&channel| u16::from(channel))
            .sum::<u16>()
            > 384
        {
            Rgb([45, 45, 45])
        } else {
            Rgb([220, 220, 220])
        };
        const FOOTER_HEIGHT: u32 = 24;
        output = RgbImage::from_pixel(width, height + FOOTER_HEIGHT, background);
        image::imageops::overlay(&mut output, image, 0, 0);
        let px = fit_text(font, caption, 12.0, f64::from(width.saturating_sub(24)));
        draw_text(
            &mut output,
            font,
            caption,
            px,
            12.0,
            f64::from(height) + 15.0,
            text_color,
        );
        &output
    } else {
        image
    };
    let mut bytes = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes).write_image(
        graph.as_raw(),
        graph.width(),
        graph.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(bytes)
}

/// Serves one public overlay or paired-image request.
///
/// `spin_files` is the pristine speakers tree; bundles are read from
/// `traces/` subdirectories and never exposed directly.
#[cfg(test)]
pub(crate) fn serve(
    spin_files: &Path,
    state: &CompareState,
    query: &HashMap<String, String>,
    layout: ComparisonLayout,
) -> CompareResult<ComparePicture> {
    serve_with_access(spin_files, state, query, layout, false)
}

/// [`serve`] with licence gating: `force_monochrome` renders the
/// picture black-and-white regardless of the requested options.
pub(crate) fn serve_with_access(
    spin_files: &Path,
    state: &CompareState,
    query: &HashMap<String, String>,
    layout: ComparisonLayout,
    force_monochrome: bool,
) -> CompareResult<ComparePicture> {
    let measurement = query.get("measurement").map_or("", String::as_str);
    let paired_contour = layout == ComparisonLayout::Paired
        && CONTOUR_MEASUREMENTS.contains(&measurement)
        && !measurement.ends_with(" 3D");
    if !ALLOWED_MEASUREMENTS.contains(&measurement) && !paired_contour {
        return fail(400, "measurement not allowed for comparison");
    }
    let width: u32 = query.get("w").map_or(1400, |w| w.parse().unwrap_or(0));
    if !ALLOWED_WIDTHS.contains(&width) {
        return fail(400, "width must be one of 900, 1400");
    }
    let param = |key: &str| query.get(key).map_or("", String::as_str);
    let safe = |value: &str| {
        !value.is_empty() && !value.contains('/') && !value.contains('\\') && !value.contains("..")
    };
    let mut sides: Vec<(String, String, String)> = Vec::new();
    for prefix in ["a", "b"] {
        let (speaker, origin, version) = (
            param(&format!("{prefix}_speaker")),
            param(&format!("{prefix}_origin")),
            param(&format!("{prefix}_version")),
        );
        if !safe(speaker) || !safe(origin) || !safe(version) {
            return fail(400, "invalid speaker, origin, or version");
        }
        sides.push((
            speaker.to_owned(),
            origin.strip_prefix("Vendors-").unwrap_or(origin).to_owned(),
            version.to_owned(),
        ));
    }

    let mut paths: Vec<PathBuf> = Vec::new();
    for (speaker, origin, version) in &sides {
        let directory = spin_files.join(speaker).join(origin).join(version);
        let directory = if paired_contour {
            directory
        } else {
            directory.join("traces")
        };
        let Some(path) = crate::safe_path(&directory, &[&format!("{measurement}.json")]) else {
            return fail(400, "invalid speaker, origin, or version");
        };
        paths.push(path);
    }
    if paths.iter().any(|p| !p.is_file()) {
        return fail(404, "comparison data not available");
    }
    let bundle_bytes: Vec<Vec<u8>> = paths
        .iter()
        .map(|p| std::fs::read(p).unwrap_or_default())
        .collect();

    let mut opts = RenderOptions::parse(query, false);
    if force_monochrome {
        opts.force_monochrome();
    }
    let mut digest = Sha256::new();
    digest.update(
        format!(
            "{COMPARE_CACHE_VERSION}|{measurement}|{width}|{}|",
            opts.cache_key()
        )
        .as_bytes(),
    );
    if layout == ComparisonLayout::Paired {
        digest.update(b"paired-v1");
        for (speaker, origin, version) in &sides {
            for part in [speaker, origin, version] {
                digest.update(part.len().to_le_bytes());
                digest.update(part.as_bytes());
            }
        }
    }
    for bytes in &bundle_bytes {
        if layout == ComparisonLayout::Paired {
            digest.update(bytes.len().to_le_bytes());
        }
        digest.update(bytes);
    }
    let (extension, cost) = match layout {
        ComparisonLayout::Overlay => ("webp", 1),
        ComparisonLayout::Paired => ("zip", 2),
    };
    let cache_file = state
        .cache_dir
        .join(format!("{:x}.{extension}", digest.finalize()));
    cached_render(state, &cache_file, cost, || {
        let name_a = format!("{} ({})", sides[0].0, sides[0].1);
        let name_b = format!("{} ({})", sides[1].0, sides[1].1);
        let source_a = source_label(&sides[0].1, &sides[0].2);
        let source_b = source_label(&sides[1].1, &sides[1].2);
        let names = [name_a.as_str(), name_b.as_str()];
        let sources = [source_a.as_str(), source_b.as_str()];
        let texts = [
            std::str::from_utf8(&bundle_bytes[0])?,
            std::str::from_utf8(&bundle_bytes[1])?,
        ];
        if paired_contour {
            return encode_pair(contour::render_pair(
                texts,
                names,
                measurement,
                width,
                sources,
                &opts,
            )?);
        }
        let [bundle_a, bundle_b] = texts.map(parse_bundle);
        let bundles = [&bundle_a?, &bundle_b?];
        match layout {
            ComparisonLayout::Overlay => {
                render_bundles(&bundles, &names, measurement, width, &sources, &opts)
            }
            ComparisonLayout::Paired => {
                render_pair(&bundles, &names, measurement, width, &sources, &opts)
            }
        }
    })
}

fn render_pair(
    bundles: &[&Bundle; 2],
    names: &[&str; 2],
    measurement: &str,
    width: u32,
    sources: &[&str; 2],
    options: &RenderOptions,
) -> Result<Vec<u8>> {
    let mut phase = false;
    let mut directivity = false;
    for trace in bundles
        .iter()
        .flat_map(|bundle| bundle.visible_traces(options, false))
    {
        if trace.axis == "y2" {
            phase |= trace.name == "Phase (deg)";
            directivity |= trace.name != "Phase (deg)";
        }
    }
    anyhow::ensure!(
        !(phase && directivity),
        "incompatible secondary axes for paired plots"
    );

    let [left, right] = [0, 1].map(|index| {
        render_bundles_on_frame(
            &bundles[index..=index],
            &names[index..=index],
            measurement,
            width,
            &sources[index..=index],
            options,
            bundles,
        )
    });
    encode_pair([left?, right?])
}

fn encode_pair(panels: [Vec<u8>; 2]) -> Result<Vec<u8>> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (entry, panel) in ["a.webp", "b.webp"].into_iter().zip(panels) {
        archive.start_file(
            entry,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )?;
        archive.write_all(&panel)?;
    }
    Ok(archive.finish()?.into_inner())
}

/// Rendered pictures are reused for one day; older cache files are
/// re-rendered so renderer changes reach users without a manual
/// cache purge.
const CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

fn read_fresh_cache(cache_file: &Path) -> Option<Vec<u8>> {
    let fresh = std::fs::metadata(cache_file)
        .and_then(|meta| meta.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age < CACHE_TTL));
    if !fresh {
        return None;
    }
    let body = std::fs::read(cache_file).ok()?;
    (!body.is_empty()).then_some(body)
}

/// Cache lookup + one-render lock + budget + atomic cache write,
/// shared by the compare and single-graph endpoints.
fn cached_render(
    state: &CompareState,
    cache_file: &Path,
    cost: usize,
    render: impl FnOnce() -> Result<Vec<u8>>,
) -> CompareResult<ComparePicture> {
    if let Some(body) = read_fresh_cache(cache_file) {
        return Ok(ComparePicture {
            body,
            cache_hit: true,
        });
    }

    // Wait briefly for the serialised renderer instead of answering
    // 503 at the first overlap: a speaker page fires ~30 graph
    // requests at once, and renders take only ~0.4 s each, so a short
    // queue turns most "renderer busy" 503s into slightly slow 200s.
    let _guard = {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match state.render_lock.try_lock() {
                Ok(guard) => break guard,
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => {
                    let mut failure = CompareFailure::new(503, "renderer busy");
                    failure.retry_after = Some(5);
                    return Err(failure);
                }
            }
        }
    };
    // Re-check under the lock: another request may have rendered it.
    if let Some(body) = read_fresh_cache(cache_file) {
        return Ok(ComparePicture {
            body,
            cache_hit: true,
        });
    }
    if !state.budget_available(Instant::now(), cost) {
        let mut failure = CompareFailure::new(503, "render budget exhausted");
        failure.retry_after = Some(30);
        return Err(failure);
    }

    let body = match render() {
        Ok(body) => body,
        Err(error) => return fail(500, format!("render failed: {error:#}")),
    };
    if let Some(parent) = cache_file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut tmp = cache_file.as_os_str().to_owned();
    tmp.push(".tmp");
    if std::fs::write(&tmp, &body).is_ok() {
        let _ = std::fs::rename(&tmp, cache_file);
    }
    Ok(ComparePicture {
        body,
        cache_hit: false,
    })
}

fn contour_text(data: &[u8], frequency_data: Option<&[u8]>) -> Result<String> {
    let Some(bytes) = frequency_data else {
        return Ok(std::str::from_utf8(data)?.to_owned());
    };
    let mut surface: Value = serde_json::from_slice(data)?;
    let plane: Value = serde_json::from_slice(bytes)?;
    let frequencies = plane
        .get("data")
        .and_then(Value::as_array)
        .and_then(|data| data.first())
        .and_then(|trace| trace.get("x"))
        .cloned()
        .context("missing contour frequency axis")?;
    surface
        .get_mut("data")
        .and_then(Value::as_array_mut)
        .and_then(|data| data.first_mut())
        .and_then(Value::as_object_mut)
        .context("missing surface trace")?
        .insert("x".to_owned(), frequencies);
    Ok(serde_json::to_string(&surface)?)
}

/// Exports local theme and palette variants from one speaker's graph data.
pub(crate) fn export_graph_variants(
    spin_files: &Path,
    output: &Path,
    speaker: &str,
    version_filter: Option<&str>,
    graph_filter: Option<&str>,
) -> Result<usize> {
    let directory_name: String = speaker
        .chars()
        .map(|c| if "|:<>\"\\/?*".contains(c) { '_' } else { c })
        .collect();
    let speaker_dir = spin_files.join(&directory_name);
    if !speaker_dir.is_dir() {
        anyhow::bail!("no traces for {speaker}; run just SPEAKER=\"{speaker}\" graphs");
    }
    let mut count = 0;
    let mut origins = std::fs::read_dir(&speaker_dir)?.collect::<std::io::Result<Vec<_>>>()?;
    origins.sort_by_key(std::fs::DirEntry::file_name);
    for origin in origins {
        if !origin.path().is_dir() {
            continue;
        }
        let origin_name = origin.file_name().to_string_lossy().into_owned();
        let mut versions =
            std::fs::read_dir(origin.path())?.collect::<std::io::Result<Vec<_>>>()?;
        versions.sort_by_key(std::fs::DirEntry::file_name);
        for version in versions {
            let version_name = version.file_name().to_string_lossy().into_owned();
            if version_filter.is_some_and(|v| {
                version_name != v
                    && version_name != format!("{v}_eq")
                    && !(version_name == "filters"
                        && origin.path().join(format!("{v}_eq")).is_dir())
            }) {
                continue;
            }
            for measurement in ALLOWED_MEASUREMENTS
                .into_iter()
                .chain(["Group Delay"])
                .chain(CONTOUR_MEASUREMENTS)
                .chain(RADAR_MEASUREMENTS)
                .chain(GLOBE_MEASUREMENTS)
                .chain(FILTER_MEASUREMENTS)
                .chain(FILTER_HISTOGRAMS)
                .chain([summary::MEASUREMENT])
            {
                if (FILTER_MEASUREMENTS.contains(&measurement)
                    || FILTER_HISTOGRAMS.contains(&measurement)
                    || measurement == summary::MEASUREMENT)
                    != (version_name == "filters")
                {
                    continue;
                }
                if graph_filter.is_some_and(|g| g != measurement) {
                    continue;
                }
                let is_contour = CONTOUR_MEASUREMENTS.contains(&measurement);
                let is_radar = RADAR_MEASUREMENTS.contains(&measurement);
                let is_globe = GLOBE_MEASUREMENTS.contains(&measurement);
                let is_histogram = FILTER_HISTOGRAMS.contains(&measurement);
                let is_summary = measurement == summary::MEASUREMENT;
                let directory = version.path();
                let path = if is_contour || is_radar || is_globe || is_histogram || is_summary {
                    directory.clone()
                } else {
                    directory.join("traces")
                }
                .join(format!("{measurement}.json"));
                if !path.is_file() {
                    continue;
                }
                let bytes =
                    std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
                let frequency = if let Some(base) = measurement.strip_suffix(" 3D") {
                    Some(std::fs::read(directory.join(format!("{base}.json")))?)
                } else {
                    None
                };
                let text = if is_contour {
                    contour_text(&bytes, frequency.as_deref())?
                } else {
                    std::str::from_utf8(&bytes)?.to_owned()
                };
                let bundle = if is_contour || is_radar || is_globe || is_histogram || is_summary {
                    None
                } else {
                    Some(
                        parse_bundle(&text)
                            .with_context(|| format!("parsing {}", path.display()))?,
                    )
                };
                let name = format!("{speaker} ({origin_name})");
                let source = source_label(&origin_name, &version_name);
                let summary_inputs = if is_summary {
                    Some(summary::load(&directory)?)
                } else {
                    None
                };
                let destination = output
                    .join(&directory_name)
                    .join(&origin_name)
                    .join(&version_name)
                    .join(measurement);
                std::fs::create_dir_all(&destination)?;
                for (dark, theme) in [(false, "light"), (true, "dark")] {
                    for (colorful, palette) in [(false, "black-markers"), (true, "colors")] {
                        let options = RenderOptions {
                            dark,
                            colorful,
                            markers: !colorful,
                            zones: true,
                            ..RenderOptions::default()
                        };
                        let image = if let Some(bundle) = &bundle {
                            render_bundles(
                                &[bundle],
                                &[&name],
                                measurement,
                                1400,
                                &[&source],
                                &options,
                            )?
                        } else if let Some(inputs) = &summary_inputs {
                            summary::render(&text, inputs, &name, 1400, &source, &options)?
                        } else if is_histogram {
                            histogram::render(&text, &name, 1400, &source, &options)?
                        } else if is_radar {
                            radar::render(&text, &name, measurement, 1400, &source, &options)?
                        } else if is_globe {
                            contour::render_globe(
                                &text,
                                &name,
                                measurement,
                                1400,
                                &source,
                                &options,
                            )?
                        } else {
                            contour::render(&text, &name, measurement, 1400, &source, &options)?
                        };
                        let file = destination.join(format!("{theme}-{palette}.webp"));
                        std::fs::write(&file, image)
                            .with_context(|| format!("writing {}", file.display()))?;
                        println!("{}", file.display());
                        count += 1;
                    }
                }
            }
        }
    }
    for measurement in ["eq_compare", "spider"] {
        if graph_filter.is_some_and(|g| g != measurement) {
            continue;
        }
        let path = speaker_dir.join(format!("{measurement}.json"));
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let value: Value = serde_json::from_str(&text)?;
        if value["data"].as_array().is_none_or(Vec::is_empty) {
            continue;
        }
        let bundle = if measurement == "eq_compare" {
            Some(parse_eq_comparison(&text)?)
        } else {
            None
        };
        let destination = output
            .join(&directory_name)
            .join("overview")
            .join(measurement);
        std::fs::create_dir_all(&destination)?;
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            for (colorful, palette) in [(false, "black-markers"), (true, "colors")] {
                let options = RenderOptions {
                    dark,
                    colorful,
                    markers: !colorful,
                    zones: true,
                    ..RenderOptions::default()
                };
                let image = if let Some(bundle) = &bundle {
                    render_bundles(&[bundle], &[speaker], measurement, 1400, &[""], &options)?
                } else {
                    spider::render(&text, speaker, 1400, &options)?
                };
                let file = destination.join(format!("{theme}-{palette}.webp"));
                std::fs::write(&file, image)
                    .with_context(|| format!("writing {}", file.display()))?;
                println!("{}", file.display());
                count += 1;
            }
        }
    }
    if count == 0 {
        anyhow::bail!("no supported graph traces found for {speaker}");
    }
    Ok(count)
}

/// Single-speaker dynamic graph (`/graph-render/graph.webp`): renders
/// one measurement bundle with display options, cached like compare.
#[cfg(test)]
pub(crate) fn serve_graph(
    spin_files: &Path,
    state: &CompareState,
    query: &HashMap<String, String>,
) -> CompareResult<ComparePicture> {
    serve_graph_with_access(spin_files, state, query, false)
}

/// [`serve_graph`] with licence gating: `force_monochrome` renders
/// the picture black-and-white regardless of the requested options.
pub(crate) fn serve_graph_with_access(
    spin_files: &Path,
    state: &CompareState,
    query: &HashMap<String, String>,
    force_monochrome: bool,
) -> CompareResult<ComparePicture> {
    let measurement = query.get("measurement").map_or("", String::as_str);
    let is_headphone = match query.get("kind").map(String::as_str) {
        None | Some("speaker") | Some("speaker-overview") => false,
        Some("headphone") => true,
        _ => return fail(400, "invalid graph kind"),
    };
    let is_overview = query
        .get("kind")
        .is_some_and(|kind| kind == "speaker-overview");
    if is_overview && !["eq_compare", "spider"].contains(&measurement) {
        return fail(400, "measurement not allowed for speaker overview");
    }
    if is_headphone && !HEADPHONE_MEASUREMENTS.contains(&measurement) {
        return fail(400, "measurement not allowed for headphone graph rendering");
    }
    if !is_headphone
        && !is_overview
        && !ALLOWED_MEASUREMENTS.contains(&measurement)
        && !CONTOUR_MEASUREMENTS.contains(&measurement)
        && !RADAR_MEASUREMENTS.contains(&measurement)
        && !GLOBE_MEASUREMENTS.contains(&measurement)
        && !FILTER_MEASUREMENTS.contains(&measurement)
        && !FILTER_HISTOGRAMS.contains(&measurement)
        && measurement != summary::MEASUREMENT
        && measurement != "Group Delay"
    {
        return fail(400, "measurement not allowed for graph rendering");
    }
    let width: u32 = query.get("w").map_or(1400, |w| w.parse().unwrap_or(0));
    if !ALLOWED_WIDTHS.contains(&width) {
        return fail(400, "width must be one of 900, 1400");
    }
    let param = |key: &str| query.get(key).map_or("", String::as_str);
    let safe = |value: &str| {
        !value.is_empty() && !value.contains('/') && !value.contains('\\') && !value.contains("..")
    };
    let (speaker, origin, version) = (param("speaker"), param("origin"), param("version"));
    if !safe(speaker) || !safe(origin) || !safe(version) {
        return fail(400, "invalid speaker, origin, or version");
    }
    if (FILTER_MEASUREMENTS.contains(&measurement)
        || FILTER_HISTOGRAMS.contains(&measurement)
        || measurement == summary::MEASUREMENT)
        != (version == "filters")
    {
        return fail(400, "invalid graph version");
    }
    let origin = origin.strip_prefix("Vendors-").unwrap_or(origin);
    let is_contour = CONTOUR_MEASUREMENTS.contains(&measurement);
    let is_radar = RADAR_MEASUREMENTS.contains(&measurement);
    let is_globe = GLOBE_MEASUREMENTS.contains(&measurement);
    let is_histogram = FILTER_HISTOGRAMS.contains(&measurement);
    let is_summary = measurement == summary::MEASUREMENT;
    if is_overview && (origin != "overview" || version != "overview") {
        return fail(400, "invalid speaker overview path");
    }
    let directory = if is_overview {
        spin_files.join(speaker)
    } else {
        spin_files.join(speaker).join(origin).join(version)
    };
    let Some(path) = crate::safe_path(
        &if is_contour || is_radar || is_globe || is_histogram || is_summary || is_overview {
            directory
        } else {
            directory.join("traces")
        },
        &[&format!("{measurement}.json")],
    ) else {
        return fail(400, "invalid speaker, origin, or version");
    };
    if !path.is_file() {
        return fail(404, "graph data not available");
    }
    let bundle_bytes = std::fs::read(&path).unwrap_or_default();
    let summary_inputs = if is_summary {
        match summary::load(path.parent().expect("graph has parent")) {
            Ok(inputs) => Some(inputs),
            Err(_) => return fail(404, "EQ summary data not available"),
        }
    } else {
        None
    };
    let frequency_bytes = if is_contour && measurement.ends_with(" 3D") {
        let base = measurement.strip_suffix(" 3D").expect("suffix checked");
        let Some(frequency_path) = crate::safe_path(
            path.parent().expect("graph has parent"),
            &[&format!("{base}.json")],
        ) else {
            return fail(400, "invalid contour path");
        };
        match std::fs::read(frequency_path) {
            Ok(bytes) => Some(bytes),
            Err(_) => return fail(404, "contour frequency data not available"),
        }
    } else {
        None
    };
    let mut opts = RenderOptions::parse(query, true);
    if force_monochrome {
        opts.force_monochrome();
    }
    let mut digest = Sha256::new();
    digest.update(
        format!(
            "{COMPARE_CACHE_VERSION}|graph|{is_headphone}|{is_overview}|{measurement}|{width}|{}|",
            opts.cache_key()
        )
        .as_bytes(),
    );
    for identity in [speaker, origin, version] {
        digest.update((identity.len() as u64).to_le_bytes());
        digest.update(identity.as_bytes());
    }
    digest.update(&bundle_bytes);
    if measurement == "Group Delay" {
        digest.update(b"gd-audibility-v1");
    }
    if is_globe {
        digest.update(b"globe-polar-v1");
    }
    if is_radar && width == 900 {
        digest.update(b"radar-stacked-v1");
    }
    if let Some(inputs) = &summary_inputs {
        for bytes in inputs {
            digest.update((bytes.len() as u64).to_le_bytes());
            digest.update(bytes);
        }
    }
    if let Some(bytes) = &frequency_bytes {
        digest.update(bytes);
    }
    let cache_file = state
        .cache_dir
        .join("graph")
        .join(format!("{:x}.webp", digest.finalize()));
    let speaker = speaker.to_owned();
    let origin = origin.to_owned();
    let version = version.to_owned();
    cached_render(state, &cache_file, 1, || {
        let name = if is_overview {
            speaker.clone()
        } else {
            format!("{speaker} ({origin})")
        };
        let source = if is_overview {
            String::new()
        } else {
            source_label(&origin, &version)
        };
        if is_overview && measurement == "spider" {
            return spider::render(std::str::from_utf8(&bundle_bytes)?, &name, width, &opts);
        }
        if let Some(inputs) = &summary_inputs {
            return summary::render(
                std::str::from_utf8(&bundle_bytes)?,
                inputs,
                &name,
                width,
                &source,
                &opts,
            );
        }
        if is_histogram {
            return histogram::render(
                std::str::from_utf8(&bundle_bytes)?,
                &name,
                width,
                &source,
                &opts,
            );
        }
        if is_globe {
            return contour::render_globe(
                std::str::from_utf8(&bundle_bytes)?,
                &name,
                measurement,
                width,
                &source,
                &opts,
            );
        }
        if is_radar {
            return radar::render(
                std::str::from_utf8(&bundle_bytes)?,
                &name,
                measurement,
                width,
                &source,
                &opts,
            );
        }
        if is_contour {
            let text = contour_text(&bundle_bytes, frequency_bytes.as_deref())?;
            return contour::render(&text, &name, measurement, width, &source, &opts);
        }
        let mut bundle = if is_overview {
            parse_eq_comparison(std::str::from_utf8(&bundle_bytes)?)?
        } else {
            parse_bundle(std::str::from_utf8(&bundle_bytes)?)?
        };
        if is_headphone {
            // Legacy bundles contain speaker-specific fixed SPL ranges.
            // Headphone curves may instead be absolute levels near 90 dB.
            bundle.y_range = None;
        }
        render_bundles(
            &[&bundle],
            &[name.as_str()],
            measurement,
            width,
            &[source.as_str()],
            &opts,
        )
    })
}

/// Stamps a filled disc of `radius` at (`x`, `y`).
fn stamp(img: &mut RgbImage, x: f64, y: f64, radius: f64, color: Rgb<u8>) {
    let r = radius.ceil() as i32;
    for dy in -r..=r {
        for dx in -r..=r {
            if f64::from(dx * dx + dy * dy) > radius * radius + radius {
                continue;
            }
            let (px_x, px_y) = (x.round() as i32 + dx, y.round() as i32 + dy);
            if px_x < 0 || px_y < 0 {
                continue;
            }
            if let (Ok(ux), Ok(uy)) = (u32::try_from(px_x), u32::try_from(px_y))
                && let Some(pixel) = img.get_pixel_mut_checked(ux, uy)
            {
                *pixel = color;
            }
        }
    }
}

fn draw_segment(img: &mut RgbImage, a: (f64, f64), b: (f64, f64), color: Rgb<u8>, width: f64) {
    let dist = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let steps = (dist / 0.5).ceil().max(1.0);
    for i in 0..=steps as i32 {
        let t = f64::from(i) / steps;
        stamp(
            img,
            a.0 + (b.0 - a.0) * t,
            a.1 + (b.1 - a.1) * t,
            width / 2.0,
            color,
        );
    }
}

/// Fills a convex-or-star polygon scanline by scanline.
fn fill_polygon(img: &mut RgbImage, verts: &[(f64, f64)], color: Rgb<u8>) {
    if verts.len() < 3 {
        return;
    }
    let y_lo = verts
        .iter()
        .map(|v| v.1)
        .fold(f64::INFINITY, f64::min)
        .ceil();
    let y_hi = verts
        .iter()
        .map(|v| v.1)
        .fold(f64::NEG_INFINITY, f64::max)
        .floor();
    let mut y = y_lo;
    while y <= y_hi {
        let mut xs: Vec<f64> = Vec::new();
        for i in 0..verts.len() {
            let (x0, y0) = verts[i];
            let (x1, y1) = verts[(i + 1) % verts.len()];
            if (y0 <= y && y < y1) || (y1 <= y && y < y0) {
                xs.push(x0 + (y - y0) / (y1 - y0) * (x1 - x0));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks(2) {
            if pair.len() == 2 {
                draw_segment(img, (pair[0], y), (pair[1], y), color, 1.6);
            }
        }
        y += 1.0;
    }
}

/// Convex-hull area at unit radius for each marker's geometry.
fn marker_hull_area(marker: Marker) -> f64 {
    use std::f64::consts::PI;
    let d = (2.2 - 0.45) / 2.0;
    let cap = 0.45 / 2.0;
    match marker {
        Marker::Circle => PI,
        Marker::Square => 4.0,
        Marker::Diamond => 2.5,
        Marker::TriangleUp
        | Marker::TriangleDown
        | Marker::TriangleLeft
        | Marker::TriangleRight => 2.2 * 2.05 / 2.0,
        Marker::Star => 2.5 * 1.3_f64.powi(2) * (2.0 * PI / 5.0).sin(),
        // The stroked cross/X hulls are a diamond/square expanded by the
        // round line caps: A + perimeter * cap radius + pi * radius².
        Marker::Cross => 2.0 * d * d + 4.0 * d * 2.0_f64.sqrt() * cap + PI * cap * cap,
        Marker::X => 4.0 * d * d + 8.0 * d * cap + PI * cap * cap,
    }
}

/// Draws markers with the small triangle's convex-hull area.
fn draw_marker(img: &mut RgbImage, x: f64, y: f64, r: f64, marker: Marker, color: Rgb<u8>) {
    let r = r * (marker_hull_area(Marker::TriangleUp) / marker_hull_area(marker)).sqrt();
    match marker {
        Marker::Circle => stamp(img, x, y, r, color),
        Marker::Square => fill_polygon(
            img,
            &[
                (x - r, y - r),
                (x + r, y - r),
                (x + r, y + r),
                (x - r, y + r),
            ],
            color,
        ),
        Marker::Diamond => fill_polygon(
            img,
            &[(x, y - r * 1.25), (x + r, y), (x, y + r * 1.25), (x - r, y)],
            color,
        ),
        Marker::TriangleUp => fill_polygon(
            img,
            &[
                (x, y - r * 1.15),
                (x + r * 1.1, y + r * 0.9),
                (x - r * 1.1, y + r * 0.9),
            ],
            color,
        ),
        Marker::TriangleDown => fill_polygon(
            img,
            &[
                (x, y + r * 1.15),
                (x - r * 1.1, y - r * 0.9),
                (x + r * 1.1, y - r * 0.9),
            ],
            color,
        ),
        Marker::TriangleLeft => fill_polygon(
            img,
            &[
                (x - r * 1.15, y),
                (x + r * 0.9, y - r * 1.1),
                (x + r * 0.9, y + r * 1.1),
            ],
            color,
        ),
        Marker::TriangleRight => fill_polygon(
            img,
            &[
                (x + r * 1.15, y),
                (x - r * 0.9, y + r * 1.1),
                (x - r * 0.9, y - r * 1.1),
            ],
            color,
        ),
        Marker::Star => {
            let mut verts: Vec<(f64, f64)> = Vec::with_capacity(10);
            for i in 0..10 {
                let angle =
                    -std::f64::consts::FRAC_PI_2 + f64::from(i) * std::f64::consts::PI / 5.0;
                let radius = if i % 2 == 0 { r * 1.3 } else { r * 0.55 };
                verts.push((x + angle.cos() * radius, y + angle.sin() * radius));
            }
            fill_polygon(img, &verts, color);
        }
        Marker::Cross => {
            let w = r * 0.45;
            let d = (2.2 * r - w) / 2.0;
            draw_segment(img, (x - d, y), (x + d, y), color, w);
            draw_segment(img, (x, y - d), (x, y + d), color, w);
        }
        Marker::X => {
            let w = r * 0.45;
            let d = (2.2 * r - w) / 2.0;
            draw_segment(img, (x - d, y - d), (x + d, y + d), color, w);
            draw_segment(img, (x - d, y + d), (x + d, y - d), color, w);
        }
    }
}

/// Stamps markers along one curve, roughly evenly spaced in screen
/// space and clipped to the plot rectangle. The dense bundle grid
/// (1024 points) would merge into a solid band if every point got a
/// marker, so placement is by travelled distance.
fn draw_markers(
    img: &mut RgbImage,
    points: &[(f64, f64)],
    marker: Marker,
    color: Rgb<u8>,
    plot: (f64, f64, f64, f64),
) {
    let spacing = 30.0 * f64::from(SS);
    let radius = 4.5 * f64::from(SS);
    let (x0, y0, x1, y1) = plot;
    let mut last: Option<(f64, f64)> = None;
    for &point in points {
        if !(point.0.is_finite() && point.1.is_finite()) {
            continue;
        }
        if point.0 < x0 || point.0 > x1 || point.1 < y0 || point.1 > y1 {
            continue;
        }
        let due = last.is_none_or(|prev| {
            ((point.0 - prev.0).powi(2) + (point.1 - prev.1).powi(2)).sqrt() >= spacing
        });
        if due {
            draw_marker(img, point.0, point.1, radius, marker, color);
            last = Some(point);
        }
    }
}

/// Display name of a measurement source (Python `source_label` table,
/// common cases; unknown vendors fall back to the vendor name).
fn source_label(origin: &str, version: &str) -> String {
    let labels: &[(&str, &str)] = &[
        ("asr", "Audio Science Review"),
        ("audiosciencereview", "Audio Science Review"),
        ("eac", "Erin's Audio Corner"),
        ("erinsaudiocorner", "Erin's Audio Corner"),
        ("princeton", "Princeton 3D3A"),
        ("3d3a", "Princeton 3D3A"),
        ("miscsr", "Sound & Recording"),
        ("miscpp", "Production Partner"),
        ("miscarchimago", "Archimago"),
        ("miscnapilopez", "Napilopez"),
        ("miscspeakerdata2034", "SpeakerData2034"),
        ("mischificompass", "HiFiCompass"),
        ("miscsoundstage", "SoundStage!"),
        ("miscaudioholics", "Audioholics"),
        ("miscstereophile", "Stereophile"),
    ];
    let key = |text: &str| {
        let stripped = text.strip_suffix("_eq").unwrap_or(text);
        stripped
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    for candidate in [version, origin] {
        if let Some((_, label)) = labels.iter().find(|(k, _)| *k == key(candidate)) {
            return (*label).to_owned();
        }
    }
    origin
        .strip_prefix("Vendors-")
        .map_or_else(|| origin.to_owned(), ToOwned::to_owned)
}

fn attribution_text(source: &str) -> String {
    let source = source.split_whitespace().collect::<Vec<_>>().join(" ");
    if source.is_empty() {
        ATTRIBUTION_TEXT.to_owned()
    } else {
        format!("{ATTRIBUTION_TEXT}  |  {source}")
    }
}

fn eq_response_range(bundles: &[&Bundle]) -> (f64, f64) {
    let has_eq = bundles
        .iter()
        .flat_map(|bundle| &bundle.traces)
        .any(|trace| trace.axis == "y" && trace.name.eq_ignore_ascii_case("autoeq"));
    let (min, max) = bundles
        .iter()
        .flat_map(|bundle| &bundle.traces)
        .filter(|trace| trace.axis == "y" && (!has_eq || trace.name.eq_ignore_ascii_case("autoeq")))
        .flat_map(|trace| &trace.values)
        .copied()
        .filter(|value| value.is_finite())
        .fold((0.0_f64, 0.0_f64), |(min, max), value| {
            (min.min(value), max.max(value))
        });
    (
        ((min / 5.0).floor() * 5.0).min(-5.0),
        ((max / 5.0).ceil() * 5.0).max(5.0),
    )
}

fn di_display_range(bundles: &[&Bundle], axis: (f64, f64)) -> (f64, f64) {
    let (min, max) = bundles
        .iter()
        .flat_map(|bundle| &bundle.traces)
        .filter(|trace| trace.axis == "y2" && !trace.name.to_lowercase().contains("zone"))
        .flat_map(|trace| &trace.values)
        .copied()
        .filter(|value| value.is_finite())
        .fold((0.0_f64, 0.0_f64), |(min, max), value| {
            (min.min(value), max.max(value))
        });
    (
        ((min / 5.0).floor() * 5.0).min(-5.0).max(axis.0),
        ((max / 5.0).ceil() * 5.0).max(5.0).min(axis.1),
    )
}

/// Renders one or two bundles (single graph, or A solid / B dashed
/// overlay) at `width`, then hardens the result to WebP bytes.
fn render_bundles(
    bundles: &[&Bundle],
    names: &[&str],
    graph_name: &str,
    width: u32,
    sources: &[&str],
    opts: &RenderOptions,
) -> Result<Vec<u8>> {
    render_bundles_on_frame(bundles, names, graph_name, width, sources, opts, bundles)
}

fn render_bundles_on_frame(
    bundles: &[&Bundle],
    names: &[&str],
    graph_name: &str,
    width: u32,
    sources: &[&str],
    opts: &RenderOptions,
    frame_bundles: &[&Bundle],
) -> Result<Vec<u8>> {
    let has_y2 = frame_bundles.iter().any(|b| {
        b.visible_traces(opts, bundles.len() > 1)
            .iter()
            .any(|t| t.axis == "y2")
    });
    let is_directivity = matches!(
        graph_name,
        "Horizontal Directivity" | "Vertical Directivity"
    );
    let is_eq_response = matches!(graph_name, "filters_eq" | "filters_eq_full");
    let is_group_delay = graph_name == "Group Delay";
    let audibility_traces: Vec<_> = GROUP_DELAY_AUDIBILITY
        .iter()
        .filter(|_| is_group_delay)
        .map(|bound| Trace {
            name: bound.label.to_owned(),
            show_legend: true,
            ..Trace::default()
        })
        .collect();
    let [gd_min, gd_max] = GROUP_DELAY_RANGE_MS;
    let mut y_range = if is_directivity {
        (-180.0, 180.0)
    } else if is_eq_response {
        eq_response_range(frame_bundles)
    } else if is_group_delay {
        (gd_min, gd_max)
    } else {
        axis_range(frame_bundles, "y").unwrap_or((-40.0, 10.0))
    };
    if !is_group_delay
        && !is_directivity
        && !is_eq_response
        && let Some(span) = opts.spl_range_db
    {
        y_range = (y_range.1 - span, y_range.1);
    }
    let y_range = y_range;
    let phase_axis = frame_bundles.iter().any(|bundle| {
        bundle
            .visible_traces(opts, bundles.len() > 1)
            .iter()
            .any(|trace| trace.axis == "y2" && trace.name == "Phase (deg)")
    });
    let show_group = graph_name == "On Axis" && opts.group_delay;
    if (phase_axis && (!opts.phase_wrap || !opts.phase_remove_delay) || show_group)
        && frame_bundles
            .iter()
            .flat_map(|bundle| &bundle.traces)
            .any(|trace| trace.name == "Phase (deg)" && trace.phase.is_none())
    {
        anyhow::bail!("phase data must be regenerated for these settings");
    }
    let phase_range = if phase_axis {
        if opts.phase_wrap {
            Some((-180.0, 180.0))
        } else {
            let (min, max) = frame_bundles
                .iter()
                .flat_map(|bundle| &bundle.traces)
                .filter_map(|trace| trace.phase.as_ref())
                .flat_map(|phase| phase.samples(opts))
                .map(|(_, value)| value)
                .filter(|value| value.is_finite())
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), value| {
                    (min.min(value), max.max(value))
                });
            if min.is_finite() && max.is_finite() {
                let padding = ((max - min) * 0.05).max(10.0);
                Some((min - padding, max + padding))
            } else {
                Some((-180.0, 180.0))
            }
        }
    } else if has_y2 {
        Some((-5.0, 45.0))
    } else {
        None
    };
    let phase_has_data = graph_name == "On Axis"
        && frame_bundles
            .iter()
            .flat_map(|bundle| &bundle.traces)
            .any(|trace| trace.phase.is_some());
    let y2_range = if phase_axis && phase_has_data {
        phase_range.map(|(min, max)| (min, min + 2.0 * (max - min)))
    } else {
        phase_range
    };
    let n_traces = frame_bundles
        .iter()
        .map(|b| {
            b.visible_traces(opts, bundles.len() > 1)
                .iter()
                .filter(|t| t.show_legend)
                .count()
                + usize::from(show_group && b.traces.iter().any(|trace| trace.phase.is_some()))
        })
        .max()
        .unwrap_or(0)
        + audibility_traces.len();
    #[expect(clippy::cast_precision_loss, reason = "trace counts fit in f64")]
    #[expect(clippy::cast_possible_truncation, reason = "bundle count fits in u32")]
    // Per speaker the legend needs its entry rows plus ~3 extra
    // rows: the speaker title and the gaps around it. Reserving only
    // the entry rows made the legend crowd the axis and the next
    // speaker's title.
    let legend_rows = if opts.legend {
        (((n_traces as f64 / 3.0).ceil() as u32).max(1) + 3) * (bundles.len() as u32) + 2
    } else {
        1
    };
    let side_legend = opts.legend
        && matches!(
            opts.legend_position,
            LegendPosition::Left | LegendPosition::Right
        );
    let side_rows = (n_traces as u32 + 3) * bundles.len() as u32;
    #[expect(clippy::cast_possible_truncation, reason = "height fits in u32")]
    #[expect(clippy::cast_sign_loss, reason = "height is positive")]
    let height = ((f64::from(width) * 2.0 / 3.0) as u32 + legend_rows * 22).max(if side_legend {
        120 + side_rows * 22
    } else {
        0
    });

    let s = |v: f64| v * f64::from(SS);
    let (w_px, h_px) = (width * SS, height * SS);
    let mut img = RgbImage::from_pixel(w_px, h_px, Rgb([255, 255, 255]));
    let color_index = |name: &str| {
        if FILTER_MEASUREMENTS.contains(&graph_name) || graph_name == "eq_compare" {
            bundles[0]
                .traces
                .iter()
                .position(|trace| trace.name == name)
                .unwrap_or(0)
        } else {
            name.bytes().fold(0usize, |hash, byte| {
                hash.wrapping_mul(33).wrapping_add(usize::from(byte))
            })
        }
    };
    let prepare_color = |color: Rgb<u8>| {
        if opts.dark {
            // The image is inverted for dark mode after drawing.
            Rgb(color.0.map(|channel| {
                let light = u16::from(channel) + (255 - u16::from(channel)) * 2 / 5;
                u8::try_from(255 - light).unwrap_or(0)
            }))
        } else {
            color
        }
    };
    let graph_color = |name: &str, speaker: usize| {
        if is_group_delay
            && let Some(bound) = GROUP_DELAY_AUDIBILITY
                .iter()
                .find(|bound| bound.label == name)
        {
            return if opts.colorful {
                prepare_color(Rgb(bound.rgb))
            } else {
                Rgb([bound.gray; 3])
            };
        }
        if opts.colorful
            && !name.eq_ignore_ascii_case("N/A")
            && let Some(colors) = opts.palette.colors()
        {
            let index = if bundles.len() == 1 && opts.palette == Palette::Klippel {
                klippel_index(name).unwrap_or_else(|| color_index(name))
            } else {
                color_index(name)
            };
            let color = colors[index % colors.len()];
            return prepare_color(color);
        }
        if bundles.len() > 1 && !name.eq_ignore_ascii_case("N/A") {
            // One colour per curve, shared by both speakers (first
            // continuous, second dashed): the bundle's own colour
            // when present, else the per-curve fallback palette.
            let bundle_color = bundles
                .get(speaker)
                .and_then(|bundle| bundle.traces.iter().find(|trace| trace.name == name))
                .and_then(|trace| trace.color);
            prepare_color(trace_color(name, bundle_color, bundles.len()))
        } else if opts.colorful && bundles.len() == 1 && !name.eq_ignore_ascii_case("N/A") {
            prepare_color(GRAPH_COLORS[color_index(name) % GRAPH_COLORS.len()])
        } else {
            let bundle_color = bundles
                .first()
                .and_then(|bundle| bundle.traces.iter().find(|trace| trace.name == name))
                .and_then(|trace| trace.color);
            let color = trace_color(name, bundle_color, bundles.len());
            if opts.colorful && !name.eq_ignore_ascii_case("N/A") {
                prepare_color(color)
            } else {
                color
            }
        }
    };
    let font = load_font(opts.font_family);
    let text_color = opts.text_color();
    #[expect(clippy::cast_precision_loss, reason = "width fits in f32")]
    let (font_px, small_px, title_px) = (
        ((width / 64).max(18) as f32 + f32::from(opts.font_delta)) * SS as f32,
        ((width / 80).max(15) as f32 + f32::from(opts.font_delta)) * SS as f32,
        ((width / 48).max(22) as f32 + f32::from(opts.font_delta)) * SS as f32,
    );

    let side_width = if side_legend {
        f64::from(width) * 0.26
    } else {
        0.0
    };
    let top_legend = opts.legend && opts.legend_position == LegendPosition::Top;
    let legend_space = if top_legend {
        ((n_traces.div_ceil(3) + 1) * bundles.len() + 1) as f64 * 22.0
    } else if opts.legend && !side_legend {
        f64::from(legend_rows) * 22.0
    } else {
        0.0
    };
    let margin_l = 76.0
        + f64::from(opts.margins[0])
        + if opts.legend_position == LegendPosition::Left {
            side_width
        } else {
            0.0
        };
    let margin_r = (if has_y2 { 76.0 } else { 18.0 })
        + f64::from(opts.margins[1])
        + if opts.legend_position == LegendPosition::Right {
            side_width
        } else {
            0.0
        };
    let margin_t = (if names.len() > 1 { 94.0 } else { 64.0 })
        + f64::from(opts.margins[2])
        + if top_legend { legend_space } else { 0.0 };
    let margin_b = 72.0 + f64::from(opts.margins[3]) + if top_legend { 0.0 } else { legend_space };
    let (plot_x0, plot_y0) = (s(margin_l), s(margin_t));
    let (plot_x1, plot_y1) = (
        s(f64::from(width) - margin_r),
        s(f64::from(height) - margin_b),
    );
    let (plot_w, plot_h) = (plot_x1 - plot_x0, plot_y1 - plot_y0);

    let freq_lo = frame_bundles
        .iter()
        .map(|b| b.freq_min)
        .fold(f64::INFINITY, f64::min);
    let freq_hi = frame_bundles
        .iter()
        .map(|b| b.freq_max)
        .fold(f64::NEG_INFINITY, f64::max);
    let (log_lo, log_hi) = (freq_lo.max(1.0).log10(), freq_hi.log10());
    let x_of = |freq: f64| plot_x0 + (freq.log10() - log_lo) / (log_hi - log_lo) * plot_w;
    let y_of =
        |value: f64, range: (f64, f64)| plot_y1 - (value - range.0) / (range.1 - range.0) * plot_h;

    let graph_title = match graph_name {
        "eq_compare" => "EQ comparison",
        "filters_eq" => "PEQ details",
        "filters_eq_full" => "PEQ vs Target",
        "filters_spin_noeq" => "Spinorama without EQ",
        "filters_spin_auto" => "Spinorama with EQ",
        "filters_on_noeq" => "On Axis without EQ",
        "filters_on_auto" => "On Axis with EQ",
        "filters_lw_noeq" => "Listening Window without EQ",
        "filters_lw_auto" => "Listening Window with EQ",
        "filters_pir_noeq" => "Estimated In-Room Response without EQ",
        "filters_pir_auto" => "Estimated In-Room Response with EQ",
        _ => graph_name,
    };
    let title_lines = if names.len() > 1 {
        vec![
            format!("{graph_name}: {}", names[0]),
            format!("vs {}", names[1]),
        ]
    } else {
        vec![format!(
            "{graph_title} for {}",
            names.first().copied().unwrap_or_default()
        )]
    };
    if let Some(font) = &font {
        let title_size = title_lines
            .iter()
            .map(|line| fit_text(font, line, title_px, plot_w))
            .fold(title_px, f32::min);
        for (row, line) in title_lines.iter().enumerate() {
            draw_text(
                &mut img,
                font,
                line,
                title_size,
                plot_x0,
                s(14.0) + f64::from(title_size) + row as f64 * s(30.0),
                text_color,
            );
        }
    }
    for (speaker_idx, bundle) in bundles.iter().enumerate() {
        for trace in bundle.visible_traces(opts, bundles.len() > 1) {
            if trace.polygon.is_empty() {
                continue;
            }
            let range = if trace.axis == "y2" {
                y2_range.unwrap_or(y_range)
            } else {
                y_range
            };
            let polygon: Vec<_> = trace
                .polygon
                .iter()
                .map(|p| {
                    (
                        x_of(p[0]).clamp(plot_x0, plot_x1),
                        y_of(p[1], range).clamp(plot_y0, plot_y1),
                    )
                })
                .collect();
            let is_band = trace.name.to_lowercase().starts_with("band ");
            let (color, opacity) = if is_band {
                (Rgb([140, 140, 140]), trace.opacity.min(0.35))
            } else {
                (graph_color(&trace.name, speaker_idx), trace.opacity)
            };
            annotations::fill_zone(&mut img, &polygon, color, opacity);
        }
    }
    for freq in [
        20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0,
    ] {
        if freq_lo <= freq && freq <= freq_hi {
            let x = x_of(freq);
            if opts.grid {
                draw_segment(&mut img, (x, plot_y0), (x, plot_y1), GRID, f64::from(SS));
            }
            if let Some(font) = &font {
                let label = if freq >= 1_000.0 {
                    format!("{}k", (freq / 1_000.0) as i64)
                } else {
                    format!("{freq:.0}")
                };
                draw_text(
                    &mut img,
                    font,
                    &label,
                    small_px,
                    x - s(10.0),
                    plot_y1 + s(6.0) + f64::from(small_px),
                    text_color,
                );
            }
        }
    }
    let primary_ticks = if is_directivity {
        vec![-180.0, -90.0, 0.0, 90.0, 180.0]
    } else {
        nice_ticks(y_range.0, y_range.1)
    };
    for tick in primary_ticks {
        let y = y_of(tick, y_range);
        if opts.grid {
            draw_segment(&mut img, (plot_x0, y), (plot_x1, y), GRID, f64::from(SS));
        }
        if let Some(font) = &font {
            draw_text(
                &mut img,
                font,
                &fmt_tick(tick),
                small_px,
                plot_x0 - s(6.0) - text_width(font, &fmt_tick(tick), small_px),
                centered_baseline(font, &fmt_tick(tick), small_px, y),
                text_color,
            );
        }
    }
    if let (Some(range), Some(font)) = (y2_range, &font) {
        let ticks = if phase_axis && opts.phase_wrap {
            vec![-180.0, -90.0, 0.0, 90.0, 180.0]
        } else if phase_axis {
            let (min, max) = phase_range.unwrap_or(range);
            nice_ticks(min, max)
        } else {
            let (min, max) = di_display_range(frame_bundles, range);
            let mut ticks = Vec::new();
            let mut tick = min;
            while tick <= max {
                ticks.push(tick);
                tick += 5.0;
            }
            ticks
        };
        for tick in ticks {
            let y = y_of(tick, range);
            draw_text(
                &mut img,
                font,
                &fmt_tick(tick),
                small_px,
                plot_x1 + s(6.0),
                centered_baseline(font, &fmt_tick(tick), small_px, y),
                text_color,
            );
        }
    }
    for (a, b) in [
        ((plot_x0, plot_y0), (plot_x1, plot_y0)),
        ((plot_x1, plot_y0), (plot_x1, plot_y1)),
        ((plot_x1, plot_y1), (plot_x0, plot_y1)),
        ((plot_x0, plot_y1), (plot_x0, plot_y0)),
    ] {
        draw_segment(&mut img, a, b, AXIS, f64::from(SS));
    }
    if let Some(font) = &font {
        draw_axis_title(
            &mut img,
            font,
            if graph_name == "Group Delay" {
                "Group delay (ms)"
            } else if is_directivity {
                "Angle (deg)"
            } else {
                "SPL (dB)"
            },
            small_px,
            s(15.0),
            (plot_y0 + plot_y1) / 2.0,
            (false, text_color, Rgb([255, 255, 255])),
        );
        if has_y2 {
            draw_axis_title(
                &mut img,
                font,
                if phase_axis { "Phase (deg)" } else { "DI (dB)" },
                small_px,
                if side_legend && opts.legend_position == LegendPosition::Right {
                    plot_x1 + s(40.0)
                } else {
                    s(f64::from(width) - 15.0)
                },
                if phase_axis {
                    (plot_y0 + plot_y1) / 2.0
                } else {
                    let (min, max) = di_display_range(frame_bundles, y2_range.unwrap_or(y_range));
                    y_of((min + max) / 2.0, y2_range.unwrap_or(y_range))
                },
                (true, text_color, Rgb([255, 255, 255])),
            );
        }
        draw_text(
            &mut img,
            font,
            "Frequency (Hz)",
            small_px,
            plot_x0 + plot_w / 2.0 - s(40.0),
            s(f64::from(height) - margin_b + 28.0) + f64::from(small_px),
            text_color,
        );
    }

    if is_group_delay {
        let frequencies = GROUP_DELAY_AUDIBILITY_HZ;
        for bound in GROUP_DELAY_AUDIBILITY {
            let color = graph_color(bound.label, 0);
            for (index, (f, y)) in frequencies.windows(2).zip(bound.ms.windows(2)).enumerate() {
                let (x0, x1) = (x_of(f[0]), x_of(f[1]));
                let (lo, hi) = (x0.max(plot_x0), x1.min(plot_x1));
                if lo >= hi {
                    continue;
                }
                let value_at = |x| y_of(y[0] + (y[1] - y[0]) * ((x - x0) / (x1 - x0)), y_range);
                let extrapolated = index == 0 || index + 2 == frequencies.len();
                draw_polyline(
                    &mut img,
                    &[(lo, value_at(lo)), (hi, value_at(hi))],
                    color,
                    extrapolated,
                    1.5 * f64::from(SS),
                );
            }
        }
    }

    for (speaker_idx, bundle) in bundles.iter().enumerate() {
        let legacy_grid = bundle.freqs();
        let dashed = speaker_idx == 1;
        for trace in bundle.visible_traces(opts, bundles.len() > 1) {
            if !trace.polygon.is_empty() {
                continue;
            }
            let range = if trace.axis == "y2" {
                y2_range.unwrap_or(y_range)
            } else {
                y_range
            };
            // One colour per curve, shared across speakers; the
            // speakers differ by line style (first continuous,
            // second dashed) and share the curve's marker shape.
            let color = graph_color(&trace.name, speaker_idx);
            let is_phase = phase_axis && trace.axis == "y2";
            if is_phase && let Some(phase) = &trace.phase {
                let mut points = Vec::new();
                let mut previous = None;
                for (frequency, value) in phase.samples(opts) {
                    if !frequency.is_finite()
                        || frequency < freq_lo
                        || frequency > freq_hi
                        || !value.is_finite()
                    {
                        points.push((f64::NAN, f64::NAN));
                        previous = None;
                        continue;
                    }
                    if opts.phase_wrap
                        && previous.is_some_and(|last: f64| (value - last).abs() > 180.0)
                    {
                        points.push((f64::NAN, f64::NAN));
                        let x = x_of(frequency);
                        let mut y = y_of(180.0, range);
                        let end = y_of(-180.0, range);
                        while y < end {
                            draw_segment(
                                &mut img,
                                (x, y),
                                (x, (y + s(2.0)).min(end)),
                                color,
                                f64::from(SS),
                            );
                            y += s(6.0);
                        }
                    }
                    points.push((x_of(frequency), y_of(value, range)));
                    previous = Some(value);
                }
                draw_polyline(&mut img, &points, color, true, 2.0 * f64::from(SS));
                continue;
            }
            let freqs = trace.frequencies(&legacy_grid);
            let values = if is_phase || is_group_delay {
                trace.values.clone()
            } else {
                smooth_octaves(freqs, &trace.values, opts.smooth_oct)
            };
            let points: Vec<(f64, f64)> = freqs
                .iter()
                .zip(&values)
                .map(|(f, v)| {
                    if f.is_finite() && *f > 0.0 && v.is_finite() {
                        (x_of(*f), y_of(*v, range))
                    } else {
                        (f64::NAN, f64::NAN)
                    }
                })
                .collect();
            let clipped = clip_vertical(&points, plot_y0, plot_y1);
            draw_polyline(
                &mut img,
                &clipped,
                color,
                dashed || is_phase || trace.dashed,
                2.0 * f64::from(SS),
            );
            if opts.markers
                && let Some(marker) = marker_for(&trace.name)
            {
                draw_markers(
                    &mut img,
                    &points,
                    marker,
                    color,
                    (plot_x0, plot_y0, plot_x1, plot_y1),
                );
            }
        }
    }

    if show_group {
        let scale = (gd_min, gd_min + 2.0 * (gd_max - gd_min));
        let group_top = y_of(gd_max, scale);
        for (speaker_idx, bundle) in bundles.iter().enumerate() {
            for phase in bundle
                .traces
                .iter()
                .filter_map(|trace| trace.phase.as_ref())
            {
                let points: Vec<_> = phase
                    .group_delay(opts)
                    .into_iter()
                    .map(|(frequency, value)| {
                        if frequency.is_finite()
                            && frequency >= freq_lo
                            && frequency <= freq_hi
                            && value.is_finite()
                        {
                            (x_of(frequency), y_of(value, scale))
                        } else {
                            (f64::NAN, f64::NAN)
                        }
                    })
                    .collect();
                let color = graph_color("Group Delay (ms)", speaker_idx);
                let clipped = clip_vertical(&points, group_top, plot_y1);
                draw_polyline(&mut img, &clipped, color, true, 2.0 * f64::from(SS));
                if opts.markers {
                    draw_markers(
                        &mut img,
                        &points,
                        Marker::Circle,
                        color,
                        (plot_x0, group_top, plot_x1, plot_y1),
                    );
                }
            }
        }
    }

    if opts.annotations
        && bundles.len() == 1
        && let Some(font) = &font
    {
        annotations::draw_annotations(
            &mut img,
            font,
            bundles[0],
            opts,
            (plot_x0, plot_y0, plot_x1, plot_y1),
            (log_lo, log_hi),
            y_range,
            y2_range.unwrap_or(y_range),
            12.0 * SS as f32,
        );
    }

    if opts.legend
        && let Some(font) = &font
    {
        let legend_width = if side_legend {
            s(side_width - 28.0)
        } else {
            plot_w
        };
        let legend_x = match opts.legend_position {
            LegendPosition::Left => s(10.0),
            LegendPosition::Right => plot_x1 + s(if has_y2 { 62.0 } else { 16.0 }),
            _ => plot_x0,
        } + opts.legend_offset[0] * plot_w;
        let mut legend_y = if top_legend {
            s(if names.len() > 1 { 88.0 } else { 54.0 })
        } else if side_legend {
            plot_y0
        } else {
            plot_y1 + s(50.0)
        } - opts.legend_offset[1] * plot_h;
        let columns = if side_legend { 1 } else { 3 };
        for (speaker_idx, bundle) in bundles.iter().enumerate() {
            let name = names[speaker_idx];
            let label = if speaker_idx == 1 {
                format!("{name} (dashed)")
            } else {
                name.to_owned()
            };
            draw_text(
                &mut img,
                font,
                &label,
                fit_text(font, &label, font_px, legend_width),
                legend_x,
                legend_y + f64::from(font_px),
                text_color,
            );
            // Real gap between the speaker title and its first
            // legend row (the old fixed advance was smaller than
            // the title's own font height).
            legend_y += f64::from(font_px) * 1.25;
            let group_trace = Trace {
                name: "Group Delay (ms)".to_owned(),
                show_legend: true,
                ..Trace::default()
            };
            let group_label = format!("Group Delay ({gd_min:.0} to {gd_max:.0} ms)");
            let visible = bundle.visible_traces(opts, bundles.len() > 1);
            let include_group =
                show_group && bundle.traces.iter().any(|trace| trace.phase.is_some());
            for (trace_idx, trace) in visible
                .into_iter()
                .filter(|t| t.show_legend)
                .chain(include_group.then_some(&group_trace))
                .chain(audibility_traces.iter().filter(|_| speaker_idx == 0))
                .enumerate()
            {
                let label = if include_group && trace.name == "Group Delay (ms)" {
                    &group_label
                } else {
                    opts.legend_label.format(&trace.name)
                };
                let x = legend_x + (trace_idx % columns) as f64 * legend_width / columns as f64;
                let label_px = fit_text(
                    font,
                    label,
                    small_px,
                    legend_width / columns as f64 - s(40.0),
                );
                // Uniform baseline for the whole row: centering per
                // label (with its fitted size) staggered the columns.
                let baseline = centered_baseline(font, label, small_px, legend_y + s(9.0));
                let color = graph_color(&trace.name, speaker_idx);
                draw_polyline(
                    &mut img,
                    &[(x, legend_y + s(9.0)), (x + s(26.0), legend_y + s(9.0))],
                    color,
                    speaker_idx == 1
                        || (include_group && trace.name == "Group Delay (ms)")
                        || trace.name == "Phase (deg)",
                    2.0 * f64::from(SS),
                );
                if opts.markers
                    && let Some(marker) = marker_for(&trace.name)
                {
                    draw_marker(
                        &mut img,
                        x + s(13.0),
                        legend_y + s(9.0),
                        4.5 * f64::from(SS),
                        marker,
                        color,
                    );
                }
                draw_text(
                    &mut img,
                    font,
                    label,
                    label_px,
                    x + s(32.0),
                    baseline,
                    text_color,
                );
                if (trace_idx + 1) % columns == 0 {
                    legend_y += s(22.0);
                }
            }
            // Separation before the next speaker's title.
            legend_y += s(30.0);
        }
    }

    if opts.dark {
        for pixel in img.pixels_mut() {
            for channel in &mut pixel.0 {
                *channel = 255 - *channel;
            }
        }
    }
    let img = image::imageops::resize(&img, width, height, image::imageops::FilterType::Lanczos3);
    let sources = sources
        .iter()
        .copied()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" + ");
    attributed_webp(&img, &attribution_text(&sources), font.as_ref())
}

/// Draws a polyline; NaN points break it. `dashed` walks the same
/// dash/gap pattern as the Python renderer.
fn clip_vertical(points: &[(f64, f64)], top: f64, bottom: f64) -> Vec<(f64, f64)> {
    let mut clipped = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
            continue;
        }
        let dy = b.1 - a.1;
        let (start, end) = if dy == 0.0 {
            if a.1 < top || a.1 > bottom {
                continue;
            }
            (0.0_f64, 1.0_f64)
        } else {
            let t0 = (top - a.1) / dy;
            let t1 = (bottom - a.1) / dy;
            (t0.min(t1).max(0.0), t0.max(t1).min(1.0))
        };
        if start > end {
            continue;
        }
        let point = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + dy * t);
        clipped.extend([point(start), point(end), (f64::NAN, f64::NAN)]);
    }
    clipped
}

fn draw_polyline(
    img: &mut RgbImage,
    points: &[(f64, f64)],
    color: Rgb<u8>,
    dashed: bool,
    width: f64,
) {
    let dash = 14.0 * f64::from(SS);
    let gap = 9.0 * f64::from(SS);
    let mut remaining = dash;
    let mut drawing = true;
    let mut prev: Option<(f64, f64)> = None;
    for &point in points {
        if !(point.0.is_finite() && point.1.is_finite()) {
            prev = None;
            continue;
        }
        if let Some(prev_point) = prev {
            let dist = ((point.0 - prev_point.0).powi(2) + (point.1 - prev_point.1).powi(2)).sqrt();
            if !dashed {
                draw_segment(img, prev_point, point, color, width);
            } else {
                let mut travelled = 0.0;
                while travelled < dist {
                    let step = remaining.min(dist - travelled);
                    if drawing && step > 0.0 && dist > 0.0 {
                        let a = (
                            prev_point.0 + (point.0 - prev_point.0) * (travelled / dist),
                            prev_point.1 + (point.1 - prev_point.1) * (travelled / dist),
                        );
                        let b = (
                            prev_point.0 + (point.0 - prev_point.0) * ((travelled + step) / dist),
                            prev_point.1 + (point.1 - prev_point.1) * ((travelled + step) / dist),
                        );
                        draw_segment(img, a, b, color, width);
                    }
                    travelled += step;
                    remaining -= step;
                    if remaining <= 0.0 {
                        drawing = !drawing;
                        remaining = if drawing { dash } else { gap };
                    }
                }
            }
        }
        prev = Some(point);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_clipped_at_graph_edges() {
        let clipped = clip_vertical(&[(0.0, -5.0), (10.0, 5.0), (20.0, 15.0)], 0.0, 10.0);
        let visible: Vec<_> = clipped.into_iter().filter(|p| p.0.is_finite()).collect();
        assert_eq!(
            visible,
            vec![(5.0, 0.0), (10.0, 5.0), (10.0, 5.0), (15.0, 10.0)]
        );
    }

    fn bundle_json(values_a: &[i16], values_b: &[i16]) -> String {
        let encode = |values: &[i16]| {
            let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
            base64::engine::general_purpose::STANDARD.encode(bytes)
        };
        format!(
            r##"{{"freq_min":20.0,"freq_max":20000.0,"points":{},"y_range":[-45,5],"traces":[
              {{"name":"On Axis","axis":"y","color":"#ff0000","y_int16_b64":"{}"}},
              {{"name":"Recommended Zone","axis":"y","color":"","y_int16_b64":"{}"}}
            ]}}"##,
            values_a.len(),
            encode(values_a),
            encode(values_b),
        )
    }

    #[test]
    fn decode_values_maps_sentinel_to_nan() {
        let bundle = parse_bundle(&bundle_json(&[0, 100, SENTINEL], &[0, 0, 0])).expect("bundle");
        let opts = RenderOptions::default();
        let values = &bundle.traces[0].values;
        assert_eq!(values[1], 1.0);
        assert!(values[2].is_nan());
        // Recommended zones are dropped from the overlay.
        assert_eq!(bundle.visible_traces(&opts, true).len(), 1);
        assert_eq!(bundle.freqs().len(), 3);
    }

    #[test]
    fn a_shared_axis_cannot_mix_phase_and_directivity() {
        let json = bundle_json(&[0, -100, -200], &[0, 0, 0]);
        let mut phase = parse_bundle(&json).unwrap();
        let mut directivity = parse_bundle(&json).unwrap();
        phase.traces[0].axis = "y2".into();
        phase.traces[0].name = "Phase (deg)".into();
        directivity.traces[0].axis = "y2".into();
        directivity.traces[0].name = "Sound Power DI".into();
        let error = render_pair(
            &[&phase, &directivity],
            &["A", "B"],
            "On Axis",
            900,
            &["Lab", "Lab"],
            &RenderOptions {
                phase: true,
                ..RenderOptions::default()
            },
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "incompatible secondary axes for paired plots"
        );
    }

    #[test]
    fn opaque_bands_remain_readable_in_both_themes_and_palettes() {
        let mut value: Value =
            serde_json::from_str(&bundle_json(&[0, 0, 0, 0], &[0, 0, 0, 0])).unwrap();
        value["traces"] = serde_json::json!([{
            "name": "Band ±1.5dB",
            "axis": "y",
            "polygon": [[20.0, -44.0], [20000.0, -44.0], [20000.0, 4.0], [20.0, 4.0]],
            "opacity": 1.0,
            "showlegend": false
        }]);
        let bundle = parse_bundle(&value.to_string()).unwrap();
        for dark in [false, true] {
            for colorful in [false, true] {
                let options = RenderOptions {
                    dark,
                    colorful,
                    grid: false,
                    legend: false,
                    ..RenderOptions::default()
                };
                let bytes =
                    render_bundles(&[&bundle], &["Example"], "On Axis", 900, &["Lab"], &options)
                        .unwrap();
                let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
                let pixel = image.get_pixel(450, 250).0;
                let brightness = pixel[0];
                assert!(
                    if dark {
                        (15..=100).contains(&brightness)
                    } else {
                        (160..=240).contains(&brightness)
                    },
                    "{dark} {colorful}: {pixel:?}"
                );
                assert!(
                    pixel.iter().max().unwrap() - pixel.iter().min().unwrap() < 8,
                    "band should be neutral: {pixel:?}"
                );
            }
        }
    }

    #[test]
    fn export_writes_all_four_appearance_variants() {
        let root = std::env::temp_dir().join(format!("graph-variants-test-{}", std::process::id()));
        let traces = root.join("input/Example/Lab/test/traces");
        std::fs::create_dir_all(&traces).unwrap();
        std::fs::write(
            traces.join("On Axis.json"),
            bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0]),
        )
        .unwrap();
        let output = root.join("output");
        let count = export_graph_variants(
            &root.join("input"),
            &output,
            "Example",
            Some("test"),
            Some("On Axis"),
        )
        .unwrap();
        assert_eq!(count, 4);
        let files = output.join("Example/Lab/test/On Axis");
        let mut pictures = std::collections::HashSet::new();
        for name in [
            "light-black-markers.webp",
            "light-colors.webp",
            "dark-black-markers.webp",
            "dark-colors.webp",
        ] {
            let bytes = std::fs::read(files.join(name)).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            assert!(
                pictures.insert(bytes),
                "appearance variants should differ: {name}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn export_writes_surface_variants_with_the_correct_frequency_axis() {
        let root =
            std::env::temp_dir().join(format!("surface-variants-test-{}", std::process::id()));
        let graphs = root.join("input/Example/Lab/test");
        std::fs::create_dir_all(&graphs).unwrap();
        std::fs::write(
            graphs.join("SPL Horizontal Contour.json"),
            r#"{"data":[{"x":[100,20000]}]}"#,
        )
        .unwrap();
        std::fs::write(graphs.join("SPL Horizontal Contour 3D.json"), r#"{"data":[{"type":"surface","x":[1,2],"y":[-180,180],"z":[[-45,0],[-10,-30]],"cmin":-30,"cmax":3}],"layout":{"scene":{"zaxis":{"range":[-50,0]}}}}"#).unwrap();
        let output = root.join("output");
        let count = export_graph_variants(
            &root.join("input"),
            &output,
            "Example",
            Some("test"),
            Some("SPL Horizontal Contour 3D"),
        )
        .unwrap();
        assert_eq!(count, 4);
        let dir = output.join("Example/Lab/test/SPL Horizontal Contour 3D");
        let light = std::fs::read(dir.join("light-colors.webp")).unwrap();
        let dark = std::fs::read(dir.join("dark-colors.webp")).unwrap();
        assert_eq!(&light[..4], b"RIFF");
        assert_ne!(light, dark);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn comparison_palette_changes_the_rendered_image() {
        let a = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        let b = parse_bundle(&bundle_json(&[-50, -150, -250, -350], &[0, 0, 0, 0])).unwrap();
        let render = |palette| {
            render_bundles(
                &[&a, &b],
                &["A", "B"],
                "CEA2034",
                900,
                &["Lab", "Lab"],
                &RenderOptions {
                    colorful: true,
                    palette,
                    ..RenderOptions::default()
                },
            )
            .unwrap()
        };
        assert_ne!(
            render(Palette::Vibrant),
            render(Palette::Pastel),
            "curve colours come from the selected palette"
        );
    }

    #[test]
    fn dark_compare_shares_the_curve_colour() {
        let a = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        let b = parse_bundle(&bundle_json(&[-50, -150, -250, -350], &[0, 0, 0, 0])).unwrap();
        let options = RenderOptions {
            dark: true,
            colorful: true,
            ..RenderOptions::default()
        };
        let count = |body: &[u8], predicate: fn(u8, u8, u8) -> bool| {
            image::load_from_memory(body)
                .unwrap()
                .to_rgb8()
                .pixels()
                .filter(|p| predicate(p[0], p[1], p[2]))
                .count()
        };
        let blue = |r: u8, g: u8, b: u8| b > r.saturating_add(20) && b > g.saturating_add(8);
        // The bundle's pure-red curve colour, lightened by the dark
        // prepare/invert pair, lands as a light red.
        let light_red = |r: u8, g: u8, b: u8| {
            r > g.saturating_add(80) && (60..=175).contains(&g) && (60..=175).contains(&b)
        };
        let single = render_bundles(&[&a], &["A"], "filters_eq", 900, &["Lab"], &options).unwrap();
        assert!(count(&single, blue) > 40, "single graph should retain blue");
        let comparison = render_bundles(
            &[&a, &b],
            &["A", "B"],
            "CEA2034",
            900,
            &["Lab", "Lab"],
            &options,
        )
        .unwrap();
        assert!(
            count(&comparison, light_red) > 40,
            "both speakers share the curve colour in dark mode"
        );
    }

    #[test]
    fn eq_axes_round_outward_in_five_db_steps() {
        let mut bundle = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        bundle.traces[0].values = vec![-4.1, 4.9];
        assert_eq!(eq_response_range(&[&bundle]), (-5.0, 5.0));
        bundle.traces[0].values = vec![-7.0, 7.0];
        assert_eq!(eq_response_range(&[&bundle]), (-10.0, 10.0));
        bundle.traces[0].values = vec![-1.0, 7.0];
        assert_eq!(eq_response_range(&[&bundle]), (-5.0, 10.0));
        bundle.traces[0].name = "autoEQ".into();
        bundle.traces.push(Trace {
            name: "error ON".into(),
            axis: "y".into(),
            values: vec![50.0],
            ..Trace::default()
        });
        assert_eq!(eq_response_range(&[&bundle]), (-5.0, 10.0));
    }

    #[test]
    fn di_labels_cover_data_without_changing_the_axis_mapping() {
        let mut bundle = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        bundle.traces.push(Trace {
            name: "Sound Power DI".into(),
            axis: "y2".into(),
            values: vec![0.0, 11.56],
            ..Trace::default()
        });
        assert_eq!(di_display_range(&[&bundle], (-5.0, 45.0)), (-5.0, 15.0));
        bundle.traces.last_mut().unwrap().values.push(17.0);
        assert_eq!(di_display_range(&[&bundle], (-5.0, 45.0)), (-5.0, 20.0));
    }

    #[test]
    fn marker_options_change_graphs_in_both_modes() {
        let bundle = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        for colorful in [false, true] {
            let default = RenderOptions::parse(
                &HashMap::from([("colorful".into(), u8::from(colorful).to_string())]),
                true,
            );
            assert_eq!(default.markers, !colorful);
            let changed = RenderOptions {
                markers: !default.markers,
                ..default
            };
            let render = |options: &RenderOptions| {
                render_bundles(&[&bundle], &["Example"], "CEA2034", 900, &["Lab"], options).unwrap()
            };
            assert_ne!(render(&default), render(&changed));
            assert_ne!(default.cache_key(), changed.cache_key());
        }
    }

    #[test]
    fn klippel_palette_matches_the_archived_measurement_colors() {
        let colors = Palette::Klippel.colors().unwrap();
        assert_eq!(colors.len(), 10);
        for (name, index, rgb) in [
            ("On Axis", 0, [92, 119, 165]),
            ("Listening Window", 1, [220, 132, 42]),
            ("Early Reflections", 2, [200, 88, 87]),
            ("Total Vertical Reflection", 9, [255, 157, 167]),
        ] {
            assert_eq!(klippel_index(name), Some(index));
            assert_eq!(colors[index], Rgb(rgb));
        }
    }

    #[test]
    fn selected_palettes_change_single_and_comparison_images() {
        let a = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        let b = parse_bundle(&bundle_json(&[-50, -150, -250, -350], &[0, 0, 0, 0])).unwrap();
        for comparison in [false, true] {
            let bundles = if comparison { vec![&a, &b] } else { vec![&a] };
            let names = if comparison {
                vec!["A", "B"]
            } else {
                vec!["A"]
            };
            let origins = vec!["Lab"; bundles.len()];
            let mut images = std::collections::HashSet::new();
            for name in ["default", "vibrant", "pastel", "dark", "monochrome"] {
                let opts = RenderOptions::parse(
                    &HashMap::from([
                        ("colorful".into(), "1".into()),
                        ("palette".into(), name.into()),
                    ]),
                    false,
                );
                let image =
                    render_bundles(&bundles, &names, "CEA2034", 900, &origins, &opts).unwrap();
                assert!(images.insert(image), "{name} should have a distinct image");
            }
        }
    }

    #[test]
    fn layout_options_change_the_image_and_cache_key() {
        let bundle = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        let render = |options: &RenderOptions| {
            render_bundles(&[&bundle], &["Example"], "On Axis", 900, &["Lab"], options).unwrap()
        };
        let default = RenderOptions::default();
        let margin =
            RenderOptions::parse(&HashMap::from([("margin_l".into(), "80".into())]), false);
        let font = RenderOptions::parse(&HashMap::from([("fontdelta".into(), "6".into())]), false);
        let original = render(&default);
        assert_ne!(original, render(&margin));
        assert_ne!(original, render(&font));
        assert_ne!(default.cache_key(), margin.cache_key());
        assert_ne!(margin.cache_key(), font.cache_key());
    }

    #[test]
    fn phase_options_use_measured_or_corrected_unwrapped_samples() {
        let mut value: Value =
            serde_json::from_str(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        value["traces"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "Phase (deg)", "axis": "y2",
            "phase": {"freq": [100.0, 1000.0, 10000.0], "measured": [-450.0, -900.0, -1350.0], "corrected": [90.0, 180.0, 270.0]}
        }));
        let bundle = parse_bundle(&value.to_string()).unwrap();
        let raw = RenderOptions::parse(
            &HashMap::from([
                ("phase_wrap".into(), "0".into()),
                ("phase_remove_delay".into(), "0".into()),
            ]),
            false,
        );
        let phase = bundle.traces.last().unwrap().phase.as_ref().unwrap();
        assert_eq!(phase.samples(&raw)[1], (1000.0, -900.0));
        assert_eq!(
            phase.samples(&RenderOptions::default())[1],
            (1000.0, -180.0)
        );
        let render = |opts: &RenderOptions| {
            render_bundles(&[&bundle], &["Example"], "On Axis", 900, &["Lab"], opts).unwrap()
        };
        assert_ne!(render(&raw), render(&RenderOptions::default()));
        let hidden = RenderOptions {
            phase: false,
            ..RenderOptions::default()
        };
        assert_ne!(render(&hidden), render(&RenderOptions::default()));
    }

    #[test]
    fn old_phase_bundles_reject_options_that_require_missing_measurements() {
        let mut value: Value = serde_json::from_str(&bundle_json(&[0, -100], &[0, 0])).unwrap();
        value["traces"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name": "Phase (deg)", "axis": "y2"}));
        let bundle = parse_bundle(&value.to_string()).unwrap();
        let options = RenderOptions {
            phase_wrap: false,
            ..RenderOptions::default()
        };
        assert!(
            render_bundles(&[&bundle], &["Example"], "On Axis", 900, &["Lab"], &options).is_err()
        );
    }

    #[test]
    fn group_delay_overlay_uses_the_selected_phase_and_can_be_shown_without_phase() {
        let phase = PhaseData {
            frequency: vec![100.0, 200.0, 300.0],
            measured: vec![0.0, -36.0, -72.0],
            corrected: vec![0.0, 0.0, 0.0],
        };
        let measured = RenderOptions {
            phase_remove_delay: false,
            ..RenderOptions::default()
        };
        assert!(
            phase
                .group_delay(&measured)
                .iter()
                .all(|(_, value)| (value - 1.0).abs() < 1e-12)
        );
        assert!(
            phase
                .group_delay(&RenderOptions::default())
                .iter()
                .all(|(_, value)| value.abs() < 1e-12)
        );
        let mut value: Value =
            serde_json::from_str(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        value["traces"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "Phase (deg)", "axis": "y2",
            "phase": {"freq": [100.0, 200.0, 300.0], "measured": [0.0, -36.0, -72.0], "corrected": [0.0, 0.0, 0.0]}
        }));
        let bundle = parse_bundle(&value.to_string()).unwrap();
        let with_group = RenderOptions {
            phase: false,
            phase_remove_delay: false,
            ..RenderOptions::default()
        };
        let without_group = RenderOptions {
            group_delay: false,
            ..with_group
        };
        let render = |opts: &RenderOptions| {
            render_bundles(&[&bundle], &["Example"], "On Axis", 900, &["Lab"], opts).unwrap()
        };
        assert_ne!(render(&with_group), render(&without_group));
        assert_ne!(with_group.cache_key(), without_group.cache_key());
        let compare = |opts: &RenderOptions| {
            render_bundles(
                &[&bundle, &bundle],
                &["A", "B"],
                "On Axis",
                900,
                &["Lab", "Lab"],
                opts,
            )
            .unwrap()
        };
        assert_ne!(compare(&with_group), compare(&without_group));
    }

    #[test]
    fn invalid_layout_options_use_defaults() {
        let options = RenderOptions::parse(
            &HashMap::from([
                ("fontdelta".into(), "7".into()),
                ("margin_l".into(), "161".into()),
                ("margin_r".into(), "-1".into()),
            ]),
            false,
        );
        assert_eq!(options.font_delta, 0);
        assert_eq!(options.margins, [0; 4]);
    }

    #[test]
    fn large_phase_ranges_have_readable_tick_counts() {
        let ticks = nice_ticks(-1_200.0, 50.0);
        assert!(
            ticks.len() <= 10,
            "large phase ranges should not crowd axis labels"
        );
        assert!(ticks.contains(&0.0));
    }

    #[test]
    fn legend_layout_and_labels_change_rendered_graphs() {
        let a = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        let b = parse_bundle(&bundle_json(&[-50, -150, -250, -350], &[0, 0, 0, 0])).unwrap();
        let render = |opts: &RenderOptions| {
            render_bundles(
                &[&a, &b],
                &["A", "B"],
                "On Axis",
                900,
                &["Lab", "Lab"],
                opts,
            )
            .unwrap()
        };
        let default = RenderOptions::default();
        let baseline = render(&default);
        for position in ["top", "left", "right"] {
            let opts = RenderOptions::parse(
                &HashMap::from([("legend_position".into(), position.into())]),
                false,
            );
            assert_ne!(baseline, render(&opts), "{position} should move the legend");
            assert_ne!(default.cache_key(), opts.cache_key());
        }
        let short = RenderOptions::parse(
            &HashMap::from([
                ("legend_label".into(), "short".into()),
                ("legend_x".into(), "0.1".into()),
            ]),
            false,
        );
        assert_eq!(short.legend_label.format("On Axis"), "ON");
        assert_eq!(LegendLabel::Long.format("ON"), "On Axis");
        assert_ne!(baseline, render(&short));
    }

    #[test]
    fn group_delay_uses_full_precision_values_from_the_bundle() {
        let trace = serde_json::json!({ "y_values": [400.0, null, -500.0] });
        let values = decode_values(&trace);
        assert_eq!(values[0], 400.0);
        assert!(values[1].is_nan());
        assert_eq!(values[2], -500.0);
    }

    #[test]
    fn custom_font_and_color_change_the_graph_and_work_in_dark_mode() {
        let bundle = parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).unwrap();
        let custom = RenderOptions::parse(
            &HashMap::from([
                ("font_family".into(), "courier".into()),
                ("font_color".into(), "#b02040".into()),
            ]),
            false,
        );
        assert_eq!(custom.font_family, FontFamily::Courier);
        assert_eq!(custom.font_color, Some(Rgb([176, 32, 64])));
        let dark = RenderOptions {
            dark: true,
            ..custom
        };
        assert_eq!(dark.text_color(), Rgb([79, 223, 191]));
        let render = |opts: &RenderOptions| {
            render_bundles(&[&bundle], &["Example"], "CEA2034", 900, &["Lab"], opts).unwrap()
        };
        assert_ne!(render(&RenderOptions::default()), render(&custom));
        assert_ne!(render(&custom), render(&dark));
        assert!(parse_font_color(Some(&"#xyz123".to_owned())).is_none());
    }

    #[test]
    fn rotated_axis_title_respects_dark_background_and_text_color() {
        let font = load_font(FontFamily::Default).unwrap();
        let background = Rgb([20, 20, 20]);
        let foreground = Rgb([240, 80, 100]);
        let mut image = RgbImage::from_pixel(100, 200, background);
        draw_axis_title(
            &mut image,
            &font,
            "Angle",
            20.0,
            30.0,
            100.0,
            (false, foreground, background),
        );
        assert!(image.pixels().any(|pixel| pixel.0[0] > pixel.0[1] + 20));
        assert!(image.pixels().all(|pixel| pixel.0[1] < 150));
    }

    #[test]
    fn render_produces_webp_bytes() {
        let bundle_a =
            parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).expect("bundle a");
        let bundle_b =
            parse_bundle(&bundle_json(&[-50, -150, -250, -350], &[0, 0, 0, 0])).expect("bundle b");
        let body = render_bundles(
            &[&bundle_a, &bundle_b],
            &["A (ASR)", "B (ASR)"],
            "CEA2034",
            900,
            &["Audio Science Review", "Audio Science Review"],
            &RenderOptions::default(),
        )
        .expect("render");
        assert_eq!(&body[..4], b"RIFF");
        assert_eq!(&body[8..12], b"WEBP");
    }

    #[test]
    fn serve_validates_params_and_caches() {
        let root = std::env::temp_dir().join(format!("compare-test-{}", std::process::id()));
        let traces = root.join("files/Spk A/ASR/asr/traces");
        let traces_b = root.join("files/Spk B/ASR/asr/traces");
        std::fs::create_dir_all(&traces).expect("mkdir");
        std::fs::create_dir_all(&traces_b).expect("mkdir");
        let json = bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0]);
        std::fs::write(traces.join("CEA2034.json"), &json).expect("write a");
        std::fs::write(traces_b.join("CEA2034.json"), &json).expect("write b");
        let state = CompareState::new(root.join("cache"));
        let query: HashMap<String, String> = [
            ("measurement", "CEA2034"),
            ("a_speaker", "Spk A"),
            ("a_origin", "ASR"),
            ("a_version", "asr"),
            ("b_speaker", "Spk B"),
            ("b_origin", "ASR"),
            ("b_version", "asr"),
            ("w", "900"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let first = serve(
            &root.join("files"),
            &state,
            &query,
            ComparisonLayout::Overlay,
        )
        .expect("first serve");
        assert!(!first.cache_hit);
        let second = serve(
            &root.join("files"),
            &state,
            &query,
            ComparisonLayout::Overlay,
        )
        .expect("second serve");
        assert!(second.cache_hit);
        assert_eq!(first.body, second.body);

        let mut bad = query.clone();
        bad.insert("measurement".to_owned(), "SPL Horizontal Globe".to_owned());
        assert_eq!(
            serve(&root.join("files"), &state, &bad, ComparisonLayout::Overlay)
                .err()
                .map(|e| e.status),
            Some(400)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn comparison_omits_bands_but_keeps_trends_and_short_reference_lines() {
        let mut bundle = parse_bundle(&bundle_json(&[0, 0], &[0, 0])).unwrap();
        bundle.traces = [
            "Band ±3dB",
            "Band ±1.5dB",
            "Midrange ±3dB",
            "Midrange Band +3dB",
            "Midrange Band -3dB",
            "Linear Regression",
            "On Axis",
        ]
        .into_iter()
        .map(|name| Trace {
            name: name.to_owned(),
            axis: "y".to_owned(),
            values: vec![0.0; 2],
            show_legend: true,
            ..Default::default()
        })
        .collect();
        let opts = RenderOptions::default();
        let names: Vec<_> = bundle
            .visible_traces(&opts, true)
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Midrange ±3dB",
                "Midrange Band +3dB",
                "Midrange Band -3dB",
                "Linear Regression",
                "On Axis"
            ]
        );
        assert_eq!(bundle.visible_traces(&opts, false).len(), 7);
    }

    #[test]
    fn text_ink_is_centered_on_ticks_and_legend_samples() {
        let font = load_font(FontFamily::Default).expect("font for renderer tests");
        for text in ["-45", "0", "20", "On Axis", "Sound Power DI"] {
            let mut img = RgbImage::from_pixel(400, 80, Rgb([255, 255, 255]));
            let baseline = centered_baseline(&font, text, 24.0, 40.0);
            draw_text(&mut img, &font, text, 24.0, 10.0, baseline, TEXT);
            let rows: Vec<_> = (0..80)
                .filter(|&y| (0..400).any(|x| img.get_pixel(x, y).0[0] < 128))
                .collect();
            let center = f64::from(rows[0] + rows[rows.len() - 1]) / 2.0;
            assert!(
                (center - 40.0).abs() <= 1.0,
                "{text}: ink centered at {center}"
            );
        }
    }

    #[test]
    fn markers_are_shared_per_measurement_and_helpers_have_none() {
        // Same measurement, same shape for both speakers, keyed by name.
        assert_eq!(marker_for("On Axis"), Some(Marker::Circle));
        assert_eq!(marker_for("ON"), marker_for("On Axis"));
        assert_eq!(marker_for("Listening Window"), Some(Marker::Square));
        assert_ne!(marker_for("On Axis"), marker_for("Listening Window"));
        assert_eq!(marker_for("30°"), marker_for("-30°"));
        assert_eq!(marker_for("Band ±3dB"), None);
        assert_eq!(marker_for("recommended LW zone"), None);
        assert_eq!(marker_for("On Axis slope"), None);
        assert_eq!(marker_for("N/A"), None);
        // Unknown measurements are stable across calls.
        assert_eq!(marker_for("Custom Curve"), marker_for("Custom Curve"));
        assert!(marker_for("Custom Curve").is_some());
    }

    #[test]
    fn trace_colors_are_black_single_and_one_per_curve_compared() {
        assert_eq!(trace_color("On Axis", None, 1), Rgb([0, 0, 0]));
        // A single speaker ignores bundle colours: black curves.
        assert_eq!(
            trace_color("On Axis", Some(Rgb([255, 0, 0])), 1),
            Rgb([0, 0, 0])
        );
        // In a comparison both speakers share the curve's colour:
        // the bundle colour when present, else the fallback palette.
        assert_eq!(
            trace_color("On Axis", Some(Rgb([255, 0, 0])), 2),
            Rgb([255, 0, 0])
        );
        assert_eq!(trace_color("On Axis", None, 2), curve_color("On Axis"));
        assert_ne!(
            trace_color("On Axis", None, 2),
            trace_color("Sound Power", None, 2),
            "different curves get different colours"
        );
        assert_eq!(trace_color("N/A", None, 2), ZONE_COLOR);
    }

    #[test]
    fn rendered_pictures_use_curve_colors_in_compare_and_black_single() {
        // Chromatic predicates, not raw distance: grey axes/text sit
        // within a loose distance of the blue, but have no chroma.
        fn count_where(body: &[u8], pred: impl Fn(u8, u8, u8) -> bool) -> usize {
            let img = image::load_from_memory(body)
                .expect("decode webp")
                .to_rgb8();
            img.pixels().filter(|p| pred(p[0], p[1], p[2])).count()
        }
        let is_pure_red =
            |r: u8, g: u8, b: u8| r > g.saturating_add(120) && r > b.saturating_add(120) && g < 70;
        let is_black = |r: u8, g: u8, b: u8| r < 45 && g < 45 && b < 45;
        // Bundle traces carry pure red as their per-curve colour.
        let bundle_a =
            parse_bundle(&bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0])).expect("bundle a");
        let bundle_b =
            parse_bundle(&bundle_json(&[-50, -150, -250, -350], &[0, 0, 0, 0])).expect("bundle b");
        let compared = render_bundles(
            &[&bundle_a, &bundle_b],
            &["A (ASR)", "B (ASR)"],
            "CEA2034",
            900,
            &["", ""],
            &RenderOptions {
                colorful: true,
                ..RenderOptions::default()
            },
        )
        .expect("compare render");
        assert!(
            count_where(&compared, is_pure_red) > 40,
            "both speakers share the curve colour"
        );

        let single = render_bundles(
            &[&bundle_a],
            &["A (ASR)"],
            "CEA2034",
            900,
            &[""],
            &RenderOptions::default(),
        )
        .expect("single render");
        assert!(count_where(&single, is_black) > 40, "black curves");
        // The single view ignores bundle colours: black curves only.
        assert_eq!(count_where(&single, is_pure_red), 0, "bundle colour leaked");
    }

    #[test]
    fn rendered_marker_hulls_match_the_small_triangles() {
        use d3rs::polygon::{polygon_area, polygon_hull};
        let mut areas = Vec::new();
        for marker in [
            Marker::Circle,
            Marker::Square,
            Marker::Diamond,
            Marker::TriangleUp,
            Marker::TriangleDown,
            Marker::TriangleLeft,
            Marker::TriangleRight,
            Marker::Star,
            Marker::Cross,
            Marker::X,
        ] {
            let mut img = RgbImage::from_pixel(201, 201, Rgb([255, 255, 255]));
            draw_marker(&mut img, 100.0, 100.0, 30.0, marker, Rgb([0, 0, 0]));
            let points: Vec<_> = img
                .enumerate_pixels()
                .filter(|(_, _, p)| p[0] < 128)
                .map(|(x, y, _)| (f64::from(x), f64::from(y)))
                .collect();
            areas.push(polygon_area(&polygon_hull(&points)).abs());
        }
        let triangle = areas[3];
        assert!(
            areas
                .iter()
                .all(|area| (area / triangle - 1.0).abs() < 0.12),
            "rasterized hull areas: {areas:?}"
        );
    }

    #[test]
    fn marker_shapes_draw_distinct_glyphs() {
        // Square fills its corner; diamond and triangle-up do not.
        let probe = |marker: Marker| {
            let mut img = RgbImage::from_pixel(41, 41, Rgb([255, 255, 255]));
            draw_marker(&mut img, 20.0, 20.0, 10.0, marker, Rgb([0, 0, 0]));
            (
                *img.get_pixel(13, 13),
                *img.get_pixel(20, 20),
                *img.get_pixel(20, 9),
            )
        };
        let (square_corner, square_centre, _) = probe(Marker::Square);
        let (diamond_corner, _, diamond_top) = probe(Marker::Diamond);
        assert_eq!(square_corner, Rgb([0, 0, 0]));
        assert_eq!(square_centre, Rgb([0, 0, 0]));
        assert_eq!(diamond_corner, Rgb([255, 255, 255]));
        assert_eq!(diamond_top, Rgb([0, 0, 0]));
    }

    #[test]
    fn smooth_octaves_averages_and_keeps_nan() {
        let frequency = [99.8, 100.0, 100.2, 201.0, 299.5, 300.0, 301.0];
        let values = [0.0, 10.0, 0.0, f64::NAN, 0.0, 10.0, 0.0];
        let out = smooth_octaves(&frequency, &values, 1.0 / 48.0);
        assert!(out[3].is_nan());
        // The spikes are pulled toward their neighbours.
        assert!(out[1] < 10.0 && out[1] > 0.0);
        // Zero smoothing is the identity.
        assert_eq!(smooth_octaves(&frequency, &values, 0.0)[1], 10.0);
    }

    #[test]
    fn serve_graph_renders_and_caches_with_options() {
        let root = std::env::temp_dir().join(format!("graph-test-{}", std::process::id()));
        let traces = root.join("files/Spk A/ASR/asr/traces");
        std::fs::create_dir_all(&traces).expect("mkdir");
        let json = bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0]);
        std::fs::write(traces.join("CEA2034.json"), &json).expect("write");
        let state = CompareState::new(root.join("cache"));
        let base: HashMap<String, String> = [
            ("measurement", "CEA2034"),
            ("speaker", "Spk A"),
            ("origin", "ASR"),
            ("version", "asr"),
            ("w", "900"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let first = serve_graph(&root.join("files"), &state, &base).expect("render");
        assert!(!first.cache_hit);
        assert_eq!(&first.body[..4], b"RIFF");
        let second = serve_graph(&root.join("files"), &state, &base).expect("cached");
        assert!(second.cache_hit);
        // Different options render a different picture.
        let mut no_grid = base.clone();
        no_grid.insert("grid".to_owned(), "0".to_owned());
        let third = serve_graph(&root.join("files"), &state, &no_grid).expect("render no grid");
        assert!(!third.cache_hit);
        assert_ne!(third.body, first.body);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_render_expires_after_a_day() {
        let root = std::env::temp_dir().join(format!("cache-ttl-test-{}", std::process::id()));
        let cache_file = root.join("cache/pic.webp");
        std::fs::create_dir_all(cache_file.parent().unwrap()).unwrap();
        std::fs::write(&cache_file, b"stale").unwrap();
        let state = CompareState::new(root.join("cache"));
        // Fresh file: served from cache, the render closure is unused.
        let hit = cached_render(&state, &cache_file, 1, || Ok(b"new".to_vec())).expect("cache hit");
        assert!(hit.cache_hit);
        assert_eq!(hit.body, b"stale");
        // Two-day-old file: re-rendered and overwritten.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&cache_file)
            .unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(2 * 24 * 60 * 60))
            .unwrap();
        let miss =
            cached_render(&state, &cache_file, 1, || Ok(b"new".to_vec())).expect("re-render");
        assert!(!miss.cache_hit);
        assert_eq!(miss.body, b"new");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn eq_comparison_renders_preferences_from_private_speaker_data() {
        let root = std::env::temp_dir().join(format!("eq-comparison-{}", std::process::id()));
        let directory = root.join("files/Example");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("eq_compare.json"), r#"{"data":[{"name":"First","x":[20,200,2000],"y":[0,1,-1]},{"name":"Second","x":[20,200,2000],"y":[1,-1,0]}],"layout":{"yaxis":{"range":[-5,5]}}}"#).unwrap();
        let state = CompareState::new(root.join("cache"));
        let mut query: HashMap<String, String> = [
            ("kind", "speaker-overview"),
            ("measurement", "eq_compare"),
            ("speaker", "Example"),
            ("origin", "overview"),
            ("version", "overview"),
            ("w", "900"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
        let light = serve_graph(&root.join("files"), &state, &query).expect("light EQ comparison");
        query.insert("dark".to_owned(), "1".to_owned());
        query.insert("colorful".to_owned(), "1".to_owned());
        let dark = serve_graph(&root.join("files"), &state, &query).expect("dark EQ comparison");
        assert_eq!(&dark.body[..4], b"RIFF");
        assert_ne!(light.body, dark.body);
        query.insert("measurement".to_owned(), "CEA2034".to_owned());
        assert_eq!(
            serve_graph(&root.join("files"), &state, &query)
                .err()
                .map(|error| error.status),
            Some(400)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn headphone_graph_uses_absolute_spl_range_and_separate_cache_identity() {
        let root =
            std::env::temp_dir().join(format!("headphone-graph-test-{}", std::process::id()));
        let data = r#"{"freq_min":20,"freq_max":20000,"points":3,"y_range":[-45,5],"traces":[{"name":"Frequency Response","y_values":[80,90,85]}]}"#;
        for name in ["A", "B"] {
            let directory = root.join("files").join(name).join("ASR/asr/traces");
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("Frequency Response.json"), data).unwrap();
        }
        let mut bundle = parse_bundle(data).unwrap();
        bundle.y_range = None;
        let range = axis_range(&[&bundle], "y").unwrap();
        assert!(range.0 < 80.0 && range.1 > 90.0);
        let state = CompareState::new(root.join("cache"));
        let mut query: HashMap<String, String> = [
            ("kind", "headphone"),
            ("measurement", "Frequency Response"),
            ("speaker", "A"),
            ("origin", "ASR"),
            ("version", "asr"),
            ("w", "900"),
            ("dark", "1"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
        let first = serve_graph(&root.join("files"), &state, &query).expect("headphone image");
        assert_eq!(&first.body[..4], b"RIFF");
        query.insert("speaker".to_owned(), "B".to_owned());
        let second =
            serve_graph(&root.join("files"), &state, &query).expect("second headphone image");
        assert!(!second.cache_hit);
        assert_ne!(first.body, second.body);
        query.insert("kind".to_owned(), "speaker".to_owned());
        assert_eq!(
            serve_graph(&root.join("files"), &state, &query)
                .err()
                .map(|error| error.status),
            Some(400)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn eq_response_uses_origin_filter_bundle_and_checks_version() {
        let root = std::env::temp_dir().join(format!("filter-graph-test-{}", std::process::id()));
        let traces = root.join("files/Example/Lab/filters/traces");
        std::fs::create_dir_all(&traces).unwrap();
        std::fs::write(
            traces.join("filters_eq_full.json"),
            bundle_json(&[0, -100, -200, -300], &[0, 0, 0, 0]),
        )
        .unwrap();
        let state = CompareState::new(root.join("cache"));
        let mut query: HashMap<String, String> = [
            ("measurement", "filters_eq_full"),
            ("speaker", "Example"),
            ("origin", "Lab"),
            ("version", "filters"),
            ("w", "900"),
            ("dark", "1"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
        let picture = serve_graph(&root.join("files"), &state, &query).expect("render EQ graph");
        assert_eq!(&picture.body[..4], b"RIFF");
        query.insert("version".to_owned(), "other".to_owned());
        assert_eq!(
            serve_graph(&root.join("files"), &state, &query)
                .err()
                .map(|error| error.status),
            Some(400)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn surface_uses_the_companion_contours_frequency_axis_and_cache_key() {
        let root = std::env::temp_dir().join(format!("surface-graph-test-{}", std::process::id()));
        let folder = root.join("files/Example/Lab/test");
        std::fs::create_dir_all(&folder).unwrap();
        let surface = r#"{"data":[{"type":"surface","x":[1,2],"y":[-180,180],"z":[[-45,0],[-10,-30]],"cmin":-30,"cmax":3}],"layout":{"scene":{"zaxis":{"range":[-50,0]}}}}"#;
        std::fs::write(folder.join("SPL Horizontal Contour 3D.json"), surface).unwrap();
        let companion = folder.join("SPL Horizontal Contour.json");
        std::fs::write(&companion, r#"{"data":[{"x":[100,20000]}]}"#).unwrap();
        let state = CompareState::new(root.join("cache"));
        let query = HashMap::from([
            ("measurement".into(), "SPL Horizontal Contour 3D".into()),
            ("speaker".into(), "Example".into()),
            ("origin".into(), "Lab".into()),
            ("version".into(), "test".into()),
            ("w".into(), "900".into()),
        ]);
        let first = serve_graph(&root.join("files"), &state, &query).unwrap();
        assert!(!first.cache_hit);
        assert!(
            serve_graph(&root.join("files"), &state, &query)
                .unwrap()
                .cache_hit
        );
        std::fs::write(companion, r#"{"data":[{"x":[100,1000]}]}"#).unwrap();
        let changed = serve_graph(&root.join("files"), &state, &query).unwrap();
        assert!(!changed.cache_hit);
        assert_ne!(first.body, changed.body);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn cea_overlay_switches_render_distinct_pictures_and_cache_keys() {
        let mut value: Value =
            serde_json::from_str(&bundle_json(&[0, -100, -200, -300], &[0, 100, 200, 300]))
                .unwrap();
        let trend_source: Value =
            serde_json::from_str(&bundle_json(&[300, 100, -100, -500], &[0, 0, 0, 0])).unwrap();
        let mut trend = trend_source["traces"][0].clone();
        trend["name"] = serde_json::json!("Listening Window slope");
        trend["dash"] = serde_json::json!("dash");
        trend["showlegend"] = serde_json::json!(false);
        let mut zone = value["traces"][0].clone();
        zone["name"] = serde_json::json!("recommended LW zone");
        zone["polygon"] = serde_json::json!([
            [100.0, -5.0],
            [12000.0, -10.0],
            [12000.0, 2.0],
            [100.0, 2.0]
        ]);
        zone["opacity"] = serde_json::json!(0.25);
        zone["showlegend"] = serde_json::json!(false);
        value["traces"]
            .as_array_mut()
            .unwrap()
            .extend([trend, zone]);
        value["annotation_requests"] = serde_json::json!([[
            "On Axis",
            3.0,
            -1.5,
            "y",
            "-0.48 db/oct sm 0.50",
            100,
            ["top", "upper"],
            "above"
        ]]);
        let bundle = parse_bundle(&value.to_string()).unwrap();
        let mut pictures = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for mask in 0..8 {
            let query = HashMap::from([
                ("trend".to_owned(), (mask & 1).to_string()),
                ("zones".to_owned(), ((mask >> 1) & 1).to_string()),
                ("annotations".to_owned(), ((mask >> 2) & 1).to_string()),
            ]);
            let options = RenderOptions::parse(&query, true);
            assert!(keys.insert(options.cache_key()));
            let picture =
                render_bundles(&[&bundle], &["Example"], "CEA2034", 900, &["Lab"], &options)
                    .unwrap();
            assert!(
                pictures.insert(picture),
                "each overlay switch changes the rendered picture: {mask}"
            );
        }
    }
}
