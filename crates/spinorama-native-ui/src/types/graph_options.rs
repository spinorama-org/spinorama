//! Graph display options: the native counterpart of the website's
//! graph-options bar (`graph.html`/`speaker.html` forms driven by
//! `graph_options.js`, defaults from `graph_preferences.js`).
//!
//! Options are applied at render time to a copy of the data, so
//! defaults reproduce the app's previous rendering exactly. Choice
//! values mirror the website parameter names (`smooth`, `splrange`,
//! `palette`, …) and trace classification mirrors the server
//! renderer (`is_trend_trace` / zone rule in `spinorama-api`
//! `compare.rs`).

// Rust guideline compliant 2026-02-21

use d3rs::color::D3Color;
use serde::{Deserialize, Serialize};

use super::enums::Colormap;
use super::trace::{PlotData, TraceKind, TraceMode};

/// Octave smoothing choices, matching the website `<select>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SmoothOption {
    /// No smoothing (website default `0`).
    #[default]
    None,
    /// 1/24 octave.
    Oct24,
    /// 1/12 octave.
    Oct12,
    /// 1/6 octave.
    Oct6,
    /// 1/3 octave.
    Oct3,
    /// 1/2 octave.
    Oct2,
    /// 1 octave.
    Oct1,
}

impl SmoothOption {
    /// Every choice, in menu order.
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Oct24,
        Self::Oct12,
        Self::Oct6,
        Self::Oct3,
        Self::Oct2,
        Self::Oct1,
    ];

    /// Menu label.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Oct24 => "1/24 oct",
            Self::Oct12 => "1/12 oct",
            Self::Oct6 => "1/6 oct",
            Self::Oct3 => "1/3 oct",
            Self::Oct2 => "1/2 oct",
            Self::Oct1 => "1 oct",
        }
    }

    /// Smoothing width in octaves (website `smooth` values).
    #[must_use]
    pub fn octaves(&self) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Oct24 => 0.0417,
            Self::Oct12 => 0.0833,
            Self::Oct6 => 0.1667,
            Self::Oct3 => 0.3333,
            Self::Oct2 => 0.5,
            Self::Oct1 => 1.0,
        }
    }
}

/// Forced primary-Y span, matching the website `splrange` select.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SplRangeOption {
    /// Automatic range (website default).
    #[default]
    Auto,
    /// 20 dB span.
    Db20,
    /// 30 dB span.
    Db30,
    /// 40 dB span.
    Db40,
    /// 50 dB span.
    Db50,
    /// 60 dB span.
    Db60,
    /// 80 dB span.
    Db80,
    /// 100 dB span.
    Db100,
}

impl SplRangeOption {
    /// Every choice, in menu order.
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::Db20,
        Self::Db30,
        Self::Db40,
        Self::Db50,
        Self::Db60,
        Self::Db80,
        Self::Db100,
    ];

    /// Menu label.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Db20 => "20 dB",
            Self::Db30 => "30 dB",
            Self::Db40 => "40 dB",
            Self::Db50 => "50 dB",
            Self::Db60 => "60 dB",
            Self::Db80 => "80 dB",
            Self::Db100 => "100 dB",
        }
    }

    /// Span in dB, `None` for automatic.
    #[must_use]
    pub fn span_db(&self) -> Option<f64> {
        match self {
            Self::Auto => None,
            Self::Db20 => Some(20.0),
            Self::Db30 => Some(30.0),
            Self::Db40 => Some(40.0),
            Self::Db50 => Some(50.0),
            Self::Db60 => Some(60.0),
            Self::Db80 => Some(80.0),
            Self::Db100 => Some(100.0),
        }
    }
}

/// Curve colour palette, mirroring the server renderer's `palette`
/// values (same RGB tables as `spinorama-api` `compare.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GraphPalette {
    /// Keep the payload / view colours.
    #[default]
    Default,
    /// Klippel-style colours.
    Klippel,
    /// Saturated colours.
    Vibrant,
    /// Muted colours.
    Pastel,
    /// Dark colours.
    Dark,
    /// Greys only; pair with markers to tell curves apart.
    Monochrome,
}

impl GraphPalette {
    /// Every choice, in menu order.
    pub const ALL: [Self; 6] = [
        Self::Default,
        Self::Klippel,
        Self::Vibrant,
        Self::Pastel,
        Self::Dark,
        Self::Monochrome,
    ];

    /// Menu label.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Klippel => "Klippel",
            Self::Vibrant => "Vibrant",
            Self::Pastel => "Pastel",
            Self::Dark => "Dark",
            Self::Monochrome => "Monochrome",
        }
    }

    /// Colour for curve `index`, `None` for the default palette.
    #[must_use]
    pub fn color(&self, index: usize) -> Option<D3Color> {
        let table: &[[u8; 3]] = match self {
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
        let [r, g, b] = table[index % table.len()];
        Some(D3Color::rgb(r, g, b))
    }
}

/// Text scale for plot labels, legends, and readouts.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum PlotTextSize {
    #[default]
    Standard,
    Large,
}

impl PlotTextSize {
    pub(crate) fn scale(self) -> f32 {
        match self {
            Self::Standard => 1.0,
            Self::Large => 1.3,
        }
    }
}

/// Relative width of measurement curves.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum PlotLineWidth {
    /// Use thinner strokes for dense plots.
    Thin,
    /// Use the graph's original widths.
    #[default]
    Standard,
    /// Increase stroke visibility.
    Thick,
}

impl PlotLineWidth {
    pub(crate) const ALL: [Self; 3] = [Self::Thin, Self::Standard, Self::Thick];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Thin => "Thin",
            Self::Standard => "Standard",
            Self::Thick => "Thick",
        }
    }

    pub(crate) fn scale(self) -> f32 {
        match self {
            Self::Thin => 0.75,
            Self::Standard => 1.0,
            Self::Thick => 1.5,
        }
    }
}

/// Placement of a visible curve legend.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum LegendPosition {
    #[default]
    Auto,
    Bottom,
    Top,
    Left,
    Right,
}

impl LegendPosition {
    pub(crate) const ALL: [Self; 5] =
        [Self::Bottom, Self::Top, Self::Left, Self::Right, Self::Auto];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Bottom => "Below plot",
            Self::Top => "Above plot",
            Self::Left => "Left (wide screens)",
            Self::Right => "Right (wide screens)",
        }
    }

    pub(crate) fn query_value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Bottom => "bottom",
            Self::Top => "top",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// Names displayed in a plot legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LegendLabels {
    /// Shorten known labels when full labels crowd the chart.
    Auto,
    /// Use the trace label supplied by the measurement.
    #[default]
    Published,
    /// Use the same abbreviations as the website.
    Short,
    /// Expand known abbreviations.
    Full,
}

impl LegendLabels {
    pub(crate) const ALL: [Self; 4] = [Self::Published, Self::Short, Self::Full, Self::Auto];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Published => "As published",
            Self::Short => "Short",
            Self::Full => "Full",
        }
    }

    pub(crate) fn query_value(self) -> &'static str {
        match self {
            Self::Auto => "default",
            Self::Published => "default",
            Self::Short => "short",
            Self::Full => "long",
        }
    }

    pub(crate) fn format(self, name: &str) -> &str {
        let side = match self {
            Self::Auto | Self::Published => return name,
            Self::Short => 0,
            Self::Full => 1,
        };
        LEGEND_ALIASES
            .iter()
            .find(|labels| labels[side] == name)
            .map_or(name, |labels| labels[1 - side])
    }

    pub(crate) fn has_alias(name: &str) -> bool {
        LEGEND_ALIASES.iter().any(|labels| labels.contains(&name))
    }
}

// Matches labelShort in src/website/plot-labels.js.
const LEGEND_ALIASES: &[[&str; 2]] = &[
    ["Linear Regression", "Reg"],
    ["Band ±1.5dB", "±1.5dB"],
    ["Band ±3dB", "±3dB"],
    ["Estimated In-Room Response", "PIR"],
    ["On Axis", "ON"],
    ["Listening Window", "LW"],
    ["Early Reflections", "ER"],
    ["Sound Power", "SP"],
    ["Early Reflections DI", "ERDI"],
    ["Sound Power DI", "SPDI"],
    ["Ceiling Bounce", "CB"],
    ["Floor Bounce", "FB"],
    ["Front Wall Bounce", "FWB"],
    ["Rear Wall Bounce", "RWB"],
    ["Side Wall Bounce", "SWB"],
    ["Ceiling Reflection", "CR"],
    ["Floor Reflection", "FR"],
    ["Front", "F"],
    ["Rear", "R"],
    ["Side", "S"],
    ["Total Early Reflection", "TER"],
    ["Total Horizontal Reflection", "THR"],
    ["Total Vertical Reflection", "TVR"],
];

/// Preferred arrangement for two plots shown together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PairedArrangement {
    /// Adapt to the viewport.
    #[default]
    Auto,
    /// Use the full available width for each plot.
    Stacked,
    /// Place plots beside each other when both fit.
    SideBySide,
}

impl PairedArrangement {
    /// Choices in display order.
    pub const ALL: [Self; 3] = [Self::Auto, Self::Stacked, Self::SideBySide];

    /// Display label for an arrangement.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Stacked => "Stacked",
            Self::SideBySide => "Side by side",
        }
    }
}

/// Preferred contour color scale length.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum ContourScaleLength {
    /// Keep the chart’s responsive width.
    #[default]
    Auto,
    /// Use 40 percent of the available width.
    Percent40,
    /// Use 60 percent of the available width.
    Percent60,
    /// Use 80 percent of the available width.
    Percent80,
    /// Use the full available width.
    Percent100,
}

impl ContourScaleLength {
    /// Choices in display order.
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Percent40,
        Self::Percent60,
        Self::Percent80,
        Self::Percent100,
    ];

    /// Display label for the choice.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Percent40 => "40%",
            Self::Percent60 => "60%",
            Self::Percent80 => "80%",
            Self::Percent100 => "100%",
        }
    }

    /// Fraction of the available width, or the view default.
    pub(crate) fn width(self, available: f32, auto: f32) -> f32 {
        match self {
            Self::Auto => auto,
            Self::Percent40 => available * 0.4,
            Self::Percent60 => available * 0.6,
            Self::Percent80 => available * 0.8,
            Self::Percent100 => available * 1.0,
        }
    }
}

/// Preferred contour color scale thickness.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum ContourScaleThickness {
    /// Keep the chart’s responsive thickness.
    #[default]
    Auto,
    /// Use eight logical pixels.
    Px8,
    /// Use 16 logical pixels.
    Px16,
    /// Use 24 logical pixels.
    Px24,
    /// Use 32 logical pixels.
    Px32,
    /// Use 50 logical pixels.
    Px50,
}

impl ContourScaleThickness {
    /// Choices in display order.
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Px8,
        Self::Px16,
        Self::Px24,
        Self::Px32,
        Self::Px50,
    ];

    /// Display label for the choice.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Px8 => "8 px",
            Self::Px16 => "16 px",
            Self::Px24 => "24 px",
            Self::Px32 => "32 px",
            Self::Px50 => "50 px",
        }
    }

    /// Thickness in logical pixels, or the view default.
    pub(crate) fn pixels(self, auto: f32) -> f32 {
        match self {
            Self::Auto => auto,
            Self::Px8 => 8.0,
            Self::Px16 => 16.0,
            Self::Px24 => 24.0,
            Self::Px32 => 32.0,
            Self::Px50 => 50.0,
        }
    }
}
/// The full display-option set shown in the options bar.
///
/// Defaults are the website's (`graph_preferences.js`), except
/// `markers`, which defaults off to preserve the app's plain-line
/// look (the website turns markers on in black-and-white mode).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GraphDisplayOptions {
    /// Show trend / regression / band helper traces.
    pub trend: bool,
    /// Show recommended-zone traces.
    pub zones: bool,
    /// Show payload annotations.
    pub annotations: bool,
    /// Show grid lines.
    pub grid: bool,
    /// Show the curve legend.
    pub legend: bool,
    /// Where the legend sits relative to the chart.
    #[serde(default)]
    pub legend_position: LegendPosition,
    /// Label style for known acoustic traces.
    #[serde(default)]
    pub legend_labels: LegendLabels,
    /// Arrange paired plots in Compare and Similar.
    #[serde(default)]
    pub paired_arrangement: PairedArrangement,
    /// Show contour colour bars.
    pub colorbar: bool,
    /// Length of the contour color scale.
    #[serde(default)]
    pub contour_scale_length: ContourScaleLength,
    /// Thickness of the contour color scale.
    #[serde(default)]
    pub contour_scale_thickness: ContourScaleThickness,
    /// Show the phase trace where a payload carries one.
    pub phase: bool,
    /// Wrap phase into the principal interval, when phase variants are published.
    #[serde(default = "enabled")]
    pub phase_wrap: bool,
    /// Use the phase with estimated delay removed, when available.
    #[serde(default = "enabled")]
    pub phase_remove_delay: bool,
    /// Use the group-delay view for On Axis figures with unwrapped phase samples.
    #[serde(default)]
    pub group_delay: bool,
    /// Draw marker symbols on curves.
    pub markers: bool,
    /// Octave smoothing width.
    pub smooth: SmoothOption,
    /// Forced SPL axis span.
    pub spl_range: SplRangeOption,
    /// Curve colour palette.
    pub palette: GraphPalette,
    /// Scale of chart text.
    #[serde(default)]
    pub text_size: PlotTextSize,
    /// Relative width of curve strokes.
    #[serde(default)]
    pub line_width: PlotLineWidth,
    /// Color scale used by contour, surface, and globe views.
    #[serde(default)]
    pub contour_palette: Colormap,
    /// Use 3 dB color bands in the interactive contour map.
    #[serde(default)]
    pub contour_bands: bool,
}

impl Default for GraphDisplayOptions {
    fn default() -> Self {
        Self {
            trend: true,
            zones: true,
            annotations: true,
            grid: true,
            legend: true,
            legend_position: LegendPosition::Auto,
            legend_labels: LegendLabels::Auto,
            paired_arrangement: PairedArrangement::Auto,
            colorbar: true,
            contour_scale_length: ContourScaleLength::Auto,
            contour_scale_thickness: ContourScaleThickness::Auto,
            phase: true,
            phase_wrap: true,
            phase_remove_delay: true,
            group_delay: false,
            markers: false,
            smooth: SmoothOption::None,
            spl_range: SplRangeOption::Auto,
            palette: GraphPalette::Default,
            text_size: PlotTextSize::Standard,
            line_width: PlotLineWidth::Standard,
            contour_palette: Colormap::default(),
            contour_bands: false,
        }
    }
}

const fn enabled() -> bool {
    true
}

impl GraphDisplayOptions {
    pub(crate) fn visible_legend(self) -> Option<LegendPosition> {
        self.legend.then_some(self.legend_position)
    }

    pub(crate) fn without_paired_arrangement(self) -> Self {
        Self {
            paired_arrangement: PairedArrangement::Auto,
            ..self
        }
    }
}

/// Moving-average smoothing over a log-spaced frequency axis,
/// mirroring `smooth_octaves` in the server renderer: the window
/// spans `octaves` of the sampled grid and `NaN`s are preserved.
#[must_use]
pub fn smooth_octaves_xy(freq: &[f64], values: &[f64], octaves: f64) -> Vec<f64> {
    if octaves <= 0.0 || values.len() < 3 || freq.len() != values.len() {
        return values.to_vec();
    }
    let (fmin, fmax) = (freq[0], freq[freq.len() - 1]);
    if fmin <= 0.0 || fmax <= fmin {
        return values.to_vec();
    }
    #[expect(clippy::cast_precision_loss, reason = "point counts fit in f64")]
    let points_per_octave = values.len() as f64 / (fmax / fmin).log2();
    #[expect(clippy::cast_possible_truncation, reason = "window size is small")]
    #[expect(clippy::cast_sign_loss, reason = "window size is positive")]
    let half = ((octaves * points_per_octave) / 2.0).round() as usize;
    if half == 0 {
        return values.to_vec();
    }
    let mut out = Vec::with_capacity(values.len());
    for i in 0..values.len() {
        if !values[i].is_finite() {
            out.push(f64::NAN);
            continue;
        }
        let lo = i.saturating_sub(half);
        let hi = (i + half).min(values.len() - 1);
        let (mut sum, mut count) = (0.0, 0_usize);
        for v in &values[lo..=hi] {
            if v.is_finite() {
                sum += v;
                count += 1;
            }
        }
        #[expect(clippy::cast_precision_loss, reason = "window size fits in f64")]
        out.push(if count > 0 {
            sum / count as f64
        } else {
            f64::NAN
        });
    }
    out
}

/// Trend/helper trace test, matching the server renderer (name is
/// matched loosely on the lower-cased trace name).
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

/// Recommended-zone test, matching the server renderer.
#[must_use]
pub fn is_zone_trace(lower_name: &str) -> bool {
    lower_name.starts_with("recommended") || lower_name.ends_with(" zone")
}

fn is_freq_axis(x: &[f64]) -> bool {
    x.len() >= 8 && x.iter().all(|v| v.is_finite() && *v > 0.0) && x.windows(2).all(|w| w[0] < w[1])
}

/// Applies the data-side options (trend/zones/phase filtering,
/// annotations, smoothing, palette, markers) to a copy of `plot`
/// for the generic renderers. Grid/legend/SPL-range are view-side
/// and handled by the renderers.
#[must_use]
pub fn apply_display_options(plot: &PlotData, options: &GraphDisplayOptions) -> PlotData {
    let defaults = GraphDisplayOptions::default();
    let customized = GraphDisplayOptions {
        legend_labels: defaults.legend_labels,
        legend_position: defaults.legend_position,
        ..*options
    } != defaults;
    if !customized && !plot.traces.iter().any(|trace| trace.phase.is_some()) {
        return plot.clone();
    }
    let mut out = if options.group_delay {
        plot.group_delay_plot(options.phase_remove_delay)
            .unwrap_or_else(|| plot.clone())
    } else {
        plot.clone()
    };
    out.traces.retain(|trace| {
        let name = trace.name.to_lowercase();
        if !options.phase && trace.is_phase() {
            return false;
        }
        if !options.zones && is_zone_trace(&name) {
            return false;
        }
        if !options.trend && is_trend_trace(&name) {
            return false;
        }
        true
    });
    if !options.annotations {
        out.layout.annotations.clear();
    }
    if out
        .traces
        .iter()
        .any(|trace| trace.visible && trace.phase.is_some())
        && let Some(axis) = &mut out.layout.y_axis2
    {
        axis.title = "Phase (deg)".into();
        axis.range = options.phase_wrap.then_some((-180.0, 180.0));
        axis.tick_values.clear();
        axis.tick_text.clear();
    }
    let octaves = options.smooth.octaves();
    let mut palette_index = 0_usize;
    for trace in &mut out.traces {
        if let Some(reference) = trace.group_delay_reference() {
            trace.stroke_width *= options.line_width.scale();
            if options.palette == GraphPalette::Monochrome {
                let gray = reference.gray;
                trace.color = D3Color::rgb(gray, gray, gray);
            }
            continue;
        }
        let phase = trace.is_phase();
        if phase {
            trace.display_phase(options.phase_wrap, options.phase_remove_delay);
        } else if octaves > 0.0 && trace.kind == TraceKind::Scatter && is_freq_axis(&trace.x) {
            trace.y = smooth_octaves_xy(&trace.x, &trace.y, octaves);
        }
        let name = trace.name.to_lowercase();
        let helper = is_trend_trace(&name) || is_zone_trace(&name) || trace.fill.is_some();
        if matches!(
            trace.kind,
            TraceKind::Scatter | TraceKind::ScatterPolar | TraceKind::ScatterPolarCategorical
        ) {
            trace.stroke_width *= options.line_width.scale();
        }
        let recolorable = !helper
            && matches!(
                trace.kind,
                TraceKind::Scatter
                    | TraceKind::ScatterPolar
                    | TraceKind::ScatterPolarCategorical
                    | TraceKind::Bar
            );
        if recolorable {
            if let Some(color) = options.palette.color(palette_index) {
                trace.color = color;
            }
            palette_index += 1;
        }
        if customized && trace.kind == TraceKind::Scatter && !helper && !phase {
            trace.mode = match (options.markers, trace.mode) {
                (true, TraceMode::Lines) => TraceMode::LinesMarkers,
                (false, TraceMode::LinesMarkers) => TraceMode::Lines,
                (_, mode) => mode,
            };
        }
    }
    out
}

/// One control in the options bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionMenu {
    /// Trend lines on/off.
    Trend,
    /// Recommended zones on/off.
    Zones,
    /// Annotations on/off.
    Annotations,
    /// Grid on/off.
    Grid,
    /// Legend on/off.
    Legend,
    /// Length of known legend labels.
    LegendLabels,
    /// Arrangement of two comparison plots.
    PairedArrangement,
    /// Phase trace on/off.
    Phase,
    /// Wrap phase into the principal interval.
    PhaseWrap,
    /// Remove the estimated linear time delay.
    PhaseDelay,
    /// Switch between the On Axis response and group delay.
    GroupDelay,
    /// Markers on/off.
    Markers,
    /// Contour colour bar on/off.
    Colorbar,
    /// Length of the contour color scale.
    ContourScaleLength,
    /// Thickness of the contour color scale.
    ContourScaleThickness,
    /// Switch the interactive contour map between smooth color and 3 dB bands.
    ContourBands,
    /// Smoothing choice.
    Smooth,
    /// SPL range choice.
    SplRange,
    /// Palette choice.
    Palette,
    /// Text scale choice.
    TextSize,
    /// Curve width choice.
    LineWidth,
    /// Contour colourscale choice (drives the existing `Colormap`).
    Colorscale,
    /// Contour render mode (isoline / surface / heatmap), moved
    /// from the in-view toggle row.
    RenderMode,
    /// Polar directivity plane (horizontal / vertical).
    Plane,
    /// Polar directivity frequency selection (multi-toggle).
    Frequencies,
    /// 3D surface wireframe.
    Wireframe,
    /// 3D surface isolines.
    Isolines,
    /// 3D surface axis grid.
    SurfaceGrid,
    /// 3D surface opacity.
    Opacity,
    /// Sphere frequency (standard bands, snapped to the data grid).
    Frequency,
}

impl OptionMenu {
    /// Whether the bar renders this menu as a one-click toggle
    /// chip (plain on/off) instead of a dropdown.
    #[must_use]
    pub fn is_toggle(&self) -> bool {
        matches!(
            self,
            Self::Trend
                | Self::Zones
                | Self::Annotations
                | Self::Grid
                | Self::Phase
                | Self::PhaseWrap
                | Self::PhaseDelay
                | Self::GroupDelay
                | Self::Markers
                | Self::Colorbar
                | Self::ContourBands
                | Self::Wireframe
                | Self::Isolines
                | Self::SurfaceGrid
        )
    }

    /// Short bar label (kept compact so the bar fits on one line).
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Trend => "Trend",
            Self::Zones => "Zones",
            Self::Annotations => "Notes",
            Self::Grid => "Grid",
            Self::Legend => "Legend",
            Self::LegendLabels => "Legend labels",
            Self::PairedArrangement => "Paired plots",
            Self::Phase => "Phase",
            Self::PhaseWrap => "Wrap phase",
            Self::PhaseDelay => "Remove estimated delay",
            Self::GroupDelay => "Group delay",
            Self::Markers => "Markers",
            Self::Colorbar => "Colorbar",
            Self::ContourScaleLength => "Scale length",
            Self::ContourScaleThickness => "Scale thickness",
            Self::ContourBands => "3 dB bands",
            Self::Smooth => "Smooth",
            Self::SplRange => "SPL",
            Self::Palette => "Palette",
            Self::TextSize => "Plot text",
            Self::LineWidth => "Curve width",
            Self::Colorscale => "Scale",
            Self::RenderMode => "Render",
            Self::Plane => "Plane",
            Self::Frequencies => "Freqs",
            Self::Wireframe => "Wireframe",
            Self::Isolines => "Isolines",
            Self::SurfaceGrid => "Grid",
            Self::Opacity => "Opacity",
            Self::Frequency => "Freq",
        }
    }

    /// Stable element-id stem for the dropdown.
    #[must_use]
    pub fn id(&self) -> &'static str {
        match self {
            Self::Trend => "trend",
            Self::Zones => "zones",
            Self::Annotations => "annotations",
            Self::Grid => "grid",
            Self::Legend => "legend",
            Self::LegendLabels => "legend-labels",
            Self::PairedArrangement => "paired-arrangement",
            Self::Phase => "phase",
            Self::PhaseWrap => "phase-wrap",
            Self::PhaseDelay => "phase-delay",
            Self::GroupDelay => "group-delay",
            Self::Markers => "markers",
            Self::Colorbar => "colorbar",
            Self::ContourScaleLength => "scale-length",
            Self::ContourScaleThickness => "scale-thickness",
            Self::ContourBands => "contour-bands",
            Self::Smooth => "smooth",
            Self::SplRange => "splrange",
            Self::Palette => "palette",
            Self::TextSize => "text-size",
            Self::LineWidth => "line-width",
            Self::Colorscale => "colorscale",
            Self::RenderMode => "render",
            Self::Plane => "plane",
            Self::Frequencies => "freqs",
            Self::Wireframe => "wireframe",
            Self::Isolines => "isolines",
            Self::SurfaceGrid => "surfacegrid",
            Self::Opacity => "opacity",
            Self::Frequency => "frequency",
        }
    }
}

/// Which family of graph is on screen; selects the bar's menus so
/// each graph type only offers options its renderer honours
/// (the website shows the same small set per graph page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionMenuKind {
    /// CEA2034 specialised view (typed curves, no payload helpers).
    Cea,
    /// SPL-vs-frequency angle curves (horizontal/vertical SPL).
    DirectivitySpl,
    /// Generic frequency chart from a Plotly payload.
    GenericFreq,
    /// Generic polar chart (radar / spider).
    GenericPolar,
    /// Generic bar chart (EQ histograms…).
    GenericBar,
    /// 2D contour view.
    Contour,
    /// Polar-contour view.
    PolarContour,
    /// Angular slice through a contour grid.
    ContourCut,
    /// 3D surface view.
    Surface,
    /// Sphere view.
    Sphere,
    /// Measured directivity in polar coordinates.
    Globe,
    /// Polar directivity view.
    PolarDirectivity,
}

/// Menus for one graph family, in bar order. `has_phase` adds the
/// phase toggle to the generic frequency set when the loaded
/// payload actually carries a phase trace.
#[must_use]
pub fn menus_for(kind: OptionMenuKind, has_phase: bool) -> Vec<OptionMenu> {
    use OptionMenu as M;
    match kind {
        OptionMenuKind::Cea => vec![
            M::Trend,
            M::Zones,
            M::Annotations,
            M::Smooth,
            M::SplRange,
            M::Grid,
            M::Legend,
            M::Palette,
            M::Markers,
        ],
        OptionMenuKind::DirectivitySpl => {
            vec![M::Smooth, M::SplRange, M::Grid, M::Legend]
        }
        OptionMenuKind::GenericFreq => {
            let mut menus = vec![
                M::Trend,
                M::Zones,
                M::Annotations,
                M::Grid,
                M::Legend,
                M::Smooth,
                M::SplRange,
                M::Palette,
                M::Markers,
            ];
            if has_phase {
                menus.push(M::Phase);
            }
            menus
        }
        OptionMenuKind::GenericPolar => vec![M::Legend, M::Palette],
        OptionMenuKind::GenericBar => vec![M::Grid, M::Legend, M::Palette],
        OptionMenuKind::Contour => vec![M::Colorscale, M::Colorbar],
        OptionMenuKind::PolarContour => vec![M::Colorscale, M::Colorbar],
        OptionMenuKind::Globe => vec![M::Colorscale, M::Colorbar, M::Grid, M::ContourBands],
        OptionMenuKind::ContourCut => vec![M::Colorscale, M::Grid],
        OptionMenuKind::Surface => vec![
            M::Colorscale,
            M::Colorbar,
            M::Wireframe,
            M::Isolines,
            M::SurfaceGrid,
            M::Opacity,
        ],
        OptionMenuKind::Sphere => vec![
            M::Colorscale,
            M::Colorbar,
            M::Wireframe,
            M::Isolines,
            M::Opacity,
            M::Frequency,
        ],
        OptionMenuKind::PolarDirectivity => {
            vec![M::Plane, M::Frequencies, M::Grid, M::Legend]
        }
    }
}

/// Credential-store account holding the JSON-encoded options.
#[cfg_attr(
    any(target_family = "wasm", test),
    allow(dead_code, reason = "wasm/test builds do not use the OS store")
)]
pub const OPTIONS_ACCOUNT: &str = "graph-options-v1";

/// In-memory options used only in unit tests, so parallel GPUI
/// tests never touch the real credential store.
#[cfg(test)]
static TEST_OPTIONS: std::sync::Mutex<Option<GraphDisplayOptions>> = std::sync::Mutex::new(None);

/// Loads persisted options, falling back to the website defaults.
#[must_use]
pub fn load_graph_options() -> GraphDisplayOptions {
    load_stored_graph_options().unwrap_or_default()
}

#[allow(
    clippy::needless_return,
    reason = "cfg-gated test/wasm stores return early"
)]
pub(crate) fn load_stored_graph_options() -> Option<GraphDisplayOptions> {
    #[cfg(test)]
    {
        return TEST_OPTIONS.lock().ok().and_then(|guard| *guard);
    }
    #[cfg(all(not(test), not(target_family = "wasm")))]
    {
        let stored = keyring::Entry::new("gpui-spinorama", OPTIONS_ACCOUNT)
            .ok()
            .and_then(|entry| entry.get_password().ok());
        return stored.and_then(|text| serde_json::from_str(&text).ok());
    }
    #[cfg(target_family = "wasm")]
    {
        None
    }
}

/// Persists options (best effort: unavailable stores keep the
/// selection in memory only, like the website without storage).
pub fn save_graph_options(options: &GraphDisplayOptions) {
    #[cfg(test)]
    {
        if let Ok(mut guard) = TEST_OPTIONS.lock() {
            *guard = Some(*options);
        }
    }
    #[cfg(all(not(test), not(target_family = "wasm")))]
    {
        if let (Ok(entry), Ok(text)) = (
            keyring::Entry::new("gpui-spinorama", OPTIONS_ACCOUNT),
            serde_json::to_string(options),
        ) {
            let _ = entry.set_password(&text);
        }
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = options;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legend_aliases_match_the_website() {
        let labels = include_str!("../../../../src/website/plot-labels.js");
        let (_, labels) = labels.split_once("export const labelShort = {").unwrap();
        let (labels, _) = labels.split_once("};").unwrap();
        let pairs = labels
            .lines()
            .filter_map(|line| line.trim().split_once(": "));
        assert_eq!(pairs.clone().count(), LEGEND_ALIASES.len());
        for (name, short) in pairs {
            let name = name.trim_matches('\'');
            let short = short.trim_end_matches(',').trim_matches('\'');
            assert_eq!(LegendLabels::Short.format(name), short);
            assert_eq!(LegendLabels::Full.format(short), name);
        }
        assert_eq!(LegendLabels::Short.format("70°"), "70°");
    }
    use crate::types::trace::{Annotation, GenericTrace, PlotData};

    fn trace(name: &str) -> GenericTrace {
        let mut trace = GenericTrace::new(TraceKind::Scatter, name);
        trace.x = (0..64)
            .map(|i| 20.0 * (1000f64).powf(i as f64 / 63.0))
            .collect();
        trace.y = (0..64)
            .map(|i| if i % 2 == 0 { 80.0 } else { 84.0 })
            .collect();
        trace
    }

    #[test]
    fn defaults_match_website_and_are_identity() {
        let defaults = GraphDisplayOptions::default();
        assert!(defaults.trend && defaults.zones && defaults.annotations);
        assert!(defaults.grid && defaults.legend && defaults.colorbar && defaults.phase);
        assert_eq!(defaults.smooth, SmoothOption::None);
        assert_eq!(defaults.spl_range, SplRangeOption::Auto);
        let plot = PlotData {
            traces: vec![trace("On Axis")],
            ..Default::default()
        };
        assert_eq!(apply_display_options(&plot, &defaults), plot);
    }

    #[test]
    fn smooth_averages_and_keeps_nan() {
        let freq: Vec<f64> = (0..701)
            .map(|i| 20.0 * (1000f64).powf(i as f64 / 700.0))
            .collect();
        let mut values = vec![0.0; 701];
        values[350] = 10.0;
        let out = smooth_octaves_xy(&freq, &values, 1.0 / 24.0);
        assert!(out[350] < 10.0 && out[350] > 0.0, "peak is averaged down");
        assert_eq!(smooth_octaves_xy(&freq, &values, 0.0)[350], 10.0);
        values[10] = f64::NAN;
        assert!(smooth_octaves_xy(&freq, &values, 1.0)[10].is_nan());
    }

    #[test]
    fn apply_filters_trend_zones_phase_and_annotations() {
        let mut plot = PlotData {
            traces: vec![
                trace("On Axis"),
                trace("Linear Regression"),
                trace("Recommended Zone"),
                trace("Phase (deg)"),
            ],
            ..Default::default()
        };
        plot.layout.annotations.push(Annotation {
            text: "note".into(),
            x: 100.0,
            y: 80.0,
            ..Default::default()
        });
        let options = GraphDisplayOptions {
            trend: false,
            zones: false,
            phase: false,
            annotations: false,
            palette: GraphPalette::Vibrant,
            markers: true,
            smooth: SmoothOption::Oct6,
            ..Default::default()
        };
        let out = apply_display_options(&plot, &options);
        assert_eq!(out.traces.len(), 1, "only the measurement curve remains");
        assert_eq!(out.traces[0].name, "On Axis");
        assert!(out.layout.annotations.is_empty());
        assert_eq!(out.traces[0].color, D3Color::rgb(217, 64, 64));
        assert_eq!(out.traces[0].mode, TraceMode::LinesMarkers);
        let mid = out.traces[0].y[32];
        assert!(
            (mid - 82.0).abs() < 1.5,
            "smoothing pulls the ripple to 82: {mid}"
        );
    }

    #[test]
    fn only_on_off_menus_are_toggles() {
        assert!(OptionMenu::Trend.is_toggle());
        assert!(OptionMenu::Zones.is_toggle());
        assert!(OptionMenu::Annotations.is_toggle());
        assert!(OptionMenu::Grid.is_toggle());
        assert!(!OptionMenu::Smooth.is_toggle());
        assert!(!OptionMenu::Palette.is_toggle());
        assert!(!OptionMenu::Plane.is_toggle());
        assert!(!OptionMenu::Frequencies.is_toggle());
        assert!(!OptionMenu::RenderMode.is_toggle());
    }

    #[test]
    fn menus_are_per_graph_type() {
        let cea = menus_for(OptionMenuKind::Cea, false);
        assert_eq!(
            &cea[..3],
            [
                OptionMenu::Trend,
                OptionMenu::Zones,
                OptionMenu::Annotations
            ],
            "CEA2034 offers the trend, zone and annotation toggles first"
        );
        assert!(cea.contains(&OptionMenu::Palette));
        let generic = menus_for(OptionMenuKind::GenericFreq, true);
        assert!(generic.contains(&OptionMenu::Trend));
        assert!(generic.contains(&OptionMenu::Phase));
        assert!(
            !menus_for(OptionMenuKind::GenericFreq, false).contains(&OptionMenu::Phase),
            "phase menu only when the payload has a phase trace"
        );
        assert_eq!(
            menus_for(OptionMenuKind::Contour, false),
            vec![OptionMenu::Colorscale, OptionMenu::Colorbar],
            "contours render as a raster: no render-mode menu"
        );
        assert_eq!(
            menus_for(OptionMenuKind::PolarContour, false),
            vec![OptionMenu::Colorscale, OptionMenu::Colorbar]
        );
        assert!(menus_for(OptionMenuKind::Surface, false).contains(&OptionMenu::Wireframe));
        assert!(menus_for(OptionMenuKind::Surface, false).contains(&OptionMenu::SurfaceGrid));
        assert!(menus_for(OptionMenuKind::Sphere, false).contains(&OptionMenu::Frequency));
        assert!(!menus_for(OptionMenuKind::Sphere, false).contains(&OptionMenu::SurfaceGrid));
        assert_eq!(
            menus_for(OptionMenuKind::PolarDirectivity, false),
            vec![
                OptionMenu::Plane,
                OptionMenu::Frequencies,
                OptionMenu::Grid,
                OptionMenu::Legend
            ]
        );
    }
}
