//! Generic Plotly trace model for every spinorama.org graph.
//!
//! [`PlotCurve`] only carries line points, so it cannot express the fills,
//! bars, polar traces, secondary axes, or annotations in the real payloads.
//! This module is the general model the generic renderers consume; the
//! specialised CEA2034/contour paths keep using their typed data.

// Rust guideline compliant 2026-02-21

use d3rs::color::D3Color;
use spinorama_dsp::{GROUP_DELAY_AUDIBILITY, GROUP_DELAY_AUDIBILITY_HZ, GroupDelayAudibility};

/// Kind of a Plotly trace, covering every graph on spinorama.org.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    /// `scatter` with a numeric (usually log-frequency) x axis.
    Scatter,
    /// `scatterpolar` with numeric angles in degrees.
    ScatterPolar,
    /// `scatterpolar` whose theta values are category labels (spider).
    ScatterPolarCategorical,
    /// `bar` with categorical x labels.
    Bar,
    /// `contour` / `heatmap` grid (z over x/y).
    Contour,
    /// `surface` grid (rendered by the existing 3D/sphere views).
    Surface,
}

/// How a scatter trace connects its points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TraceMode {
    #[default]
    Lines,
    Markers,
    LinesMarkers,
    None,
}

/// Fill rule for a scatter trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceFill {
    /// Fill down to y = 0 (`tozeroy`).
    ToZeroY,
    /// Fill to the previous trace (`tonexty`).
    ToNextY,
    /// Fill the closed polygon formed by the trace points (`toself`).
    ToSelf,
}

// The published SPL figures shade from the edge of the 20 Hz–20 kHz chart.
pub(crate) const PUBLISHED_FREQUENCY_WINDOW: (f64, f64) = (20.0, 20_000.0);

pub(crate) fn unmeasured_rectangle(x: &[f64], y: &[f64]) -> Option<(f64, f64)> {
    let [low, high, right, left] = x else {
        return None;
    };
    let [bottom, base, top, ceiling] = y else {
        return None;
    };
    let (start, end) = PUBLISHED_FREQUENCY_WINDOW;
    (*low >= start
        && *high <= end
        && (low == &start || high == &end)
        && low < high
        && high == right
        && low == left
        && bottom == base
        && top == ceiling
        && bottom.is_finite()
        && top.is_finite()
        && bottom < top)
        .then_some((*low, *high))
}

/// A single Plotly annotation (text placed at a data position).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Annotation {
    pub text: String,
    pub x: f64,
    pub y: f64,
    /// Label center in data coordinates; present for arrow callouts.
    pub label: Option<(f64, f64)>,
    pub secondary_axis: bool,
    /// At least one coordinate is a fraction of the figure or an axis domain.
    pub figure_relative: bool,
    pub color: Option<D3Color>,
}

/// Axis description taken from the Plotly layout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AxisLayout {
    pub title: String,
    pub range: Option<(f64, f64)>,
    /// `log` when the payload declares a log axis, otherwise linear.
    pub log: bool,
    pub tick_values: Vec<f64>,
    pub tick_text: Vec<String>,
}

/// One subplot cell of a Plotly `make_subplots` figure.
///
/// Domains are Plotly paper coordinates (0..1, y pointing up); the
/// renderer maps them into its canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct SubplotCell {
    /// X domain in paper coordinates.
    pub x_domain: (f64, f64),
    /// Y domain in paper coordinates.
    pub y_domain: (f64, f64),
    /// Subplot title (from a paper annotation above the cell).
    pub title: Option<String>,
    /// The cell's x axis.
    pub x_axis: AxisLayout,
    /// The cell's y axis.
    pub y_axis: AxisLayout,
}

/// Layout of a Plotly figure: axes, title, and annotations.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlotLayout {
    pub title: Option<String>,
    pub x_axis: AxisLayout,
    pub y_axis: AxisLayout,
    /// Secondary y axis (`yaxis2`), e.g. DI in CEA2034 or `filters_eq`.
    pub y_axis2: Option<AxisLayout>,
    pub annotations: Vec<Annotation>,
    pub(crate) fit_annotations: bool,
    /// Radial range for polar figures (`polar.radialaxis.range`).
    pub polar_radial_range: Option<(f64, f64)>,
    /// Payload `layout.hide_zero_line`: suppress the 0 dB reference line.
    pub hide_zero_line: bool,
    /// Subplot cells for `make_subplots` figures; empty for single plots.
    /// Traces reference their cell via `GenericTrace::subplot`.
    pub subplots: Vec<SubplotCell>,
}

/// One generic trace with everything the renderers need.
#[derive(Debug, Clone, PartialEq)]
pub struct GenericTrace {
    pub kind: TraceKind,
    pub name: String,
    /// Numeric x values (frequency, angle index, …).
    pub x: Vec<f64>,
    /// Numeric y values.
    pub y: Vec<f64>,
    pub(crate) phase: Option<std::sync::Arc<PhaseSamples>>,
    pub(crate) phase_wraps: Vec<f64>,
    /// Grid values for contour/surface traces, row-major.
    pub z: Vec<f64>,
    /// Category labels for bar / categorical-polar traces.
    pub categories: Vec<String>,
    /// Polar angles in degrees (scatterpolar traces).
    pub theta: Vec<f64>,
    /// Polar radii (scatterpolar traces).
    pub r: Vec<f64>,
    pub color: D3Color,
    pub stroke_width: f32,
    /// Plotly dash name (`solid`, `dash`, `dot`, `dashdot`, …).
    pub dash: Option<String>,
    pub mode: TraceMode,
    pub fill: Option<TraceFill>,
    pub fill_color: Option<D3Color>,
    pub opacity: f32,
    /// True when the trace is bound to `yaxis2`.
    pub secondary_axis: bool,
    /// Subplot cell index (`PlotLayout::subplots`); 0 for single plots.
    pub subplot: usize,
    pub visible: bool,
    pub show_legend: bool,
    /// Marker size for marker modes.
    pub marker_size: f32,
    /// Marker shape for marker modes (`marker.symbol`); `None` = circle.
    pub marker_symbol: Option<d3rs::shape::SymbolType>,
}

impl GenericTrace {
    /// Creates an empty scatter trace with default styling.
    pub fn new(kind: TraceKind, name: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
            x: Vec::new(),
            y: Vec::new(),
            phase: None,
            phase_wraps: Vec::new(),
            z: Vec::new(),
            categories: Vec::new(),
            theta: Vec::new(),
            r: Vec::new(),
            color: D3Color::rgb(128, 128, 128),
            stroke_width: 2.0,
            dash: None,
            mode: TraceMode::default(),
            fill: None,
            fill_color: None,
            opacity: 1.0,
            secondary_axis: false,
            subplot: 0,
            visible: true,
            show_legend: true,
            marker_size: 5.0,
            marker_symbol: None,
        }
    }

    pub(crate) fn is_phase(&self) -> bool {
        self.name.eq_ignore_ascii_case("Phase (deg)")
    }

    pub(crate) fn group_delay_reference(&self) -> Option<&'static GroupDelayAudibility> {
        GROUP_DELAY_AUDIBILITY
            .iter()
            .find(|reference| reference.label == self.name)
    }

    pub(crate) fn unmeasured_band(&self) -> Option<(f64, f64)> {
        let name = self
            .name
            .strip_prefix("A · ")
            .or_else(|| self.name.strip_prefix("B · "))
            .unwrap_or(&self.name);
        if name == "N/A"
            && self.kind == TraceKind::Scatter
            && self.mode == TraceMode::None
            && self.fill == Some(TraceFill::ToSelf)
            && !self.secondary_axis
        {
            unmeasured_rectangle(&self.x, &self.y)
        } else {
            None
        }
    }

    pub(crate) fn display_phase(&mut self, wrap: bool, remove_delay: bool) {
        let Some(phase) = &self.phase else {
            return;
        };
        let values = phase.unwrapped(remove_delay);
        self.x.clear();
        self.y.clear();
        self.phase_wraps.clear();
        for (&frequency, &sample) in phase.frequency.iter().zip(values) {
            let value = if wrap {
                (sample + 180.0).rem_euclid(360.0) - 180.0
            } else {
                sample
            };
            if wrap
                && let Some((last, previous)) = self.x.last().copied().zip(self.y.last())
                && (value - previous).abs() > 180.0
            {
                let (next, boundary) = if value > *previous {
                    (value - 360.0, -180.0)
                } else {
                    (value + 360.0, 180.0)
                };
                let fraction = if next == *previous {
                    0.5
                } else {
                    (boundary - previous) / (next - previous)
                };
                let crossing = last * (frequency / last).powf(fraction.clamp(0.0, 1.0));
                self.phase_wraps.push(crossing);
                // Break the stroke at the preceding frequency. Both real samples
                // stay available to the cursor, with no interpolation across the wrap.
                self.x.push(last);
                self.y.push(f64::NAN);
            }
            self.x.push(frequency);
            self.y.push(value);
        }
    }

    /// Line points as `(x, y)` pairs, dropping non-finite samples.
    pub fn points(&self) -> Vec<(f64, f64)> {
        self.x
            .iter()
            .zip(&self.y)
            .filter(|(a, b)| a.is_finite() && b.is_finite())
            .map(|(&a, &b)| (a, b))
            .collect()
    }

    pub(crate) fn sample_at(&self, x: f64, logarithmic: bool) -> Option<(f64, bool)> {
        let upper = self.x.partition_point(|value| *value < x);
        let (&right, &right_value) = (self.x.get(upper)?, self.y.get(upper)?);
        if right == x {
            return right_value.is_finite().then_some((right_value, true));
        }
        let lower = upper.checked_sub(1)?;
        let (&left, &left_value) = (self.x.get(lower)?, self.y.get(lower)?);
        let fraction = if logarithmic {
            (x / left).ln() / (right / left).ln()
        } else {
            (x - left) / (right - left)
        };
        let value = left_value + fraction * (right_value - left_value);
        value.is_finite().then_some((value, false))
    }

    /// Polar points as `(theta_deg, r)` pairs.
    pub fn polar_points(&self) -> Vec<(f64, f64)> {
        self.theta
            .iter()
            .zip(&self.r)
            .filter(|(a, b)| a.is_finite() && b.is_finite())
            .map(|(&a, &b)| (a, b))
            .collect()
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct PhaseSamples {
    pub(crate) frequency: Vec<f64>,
    pub(crate) measured: Vec<f64>,
    pub(crate) corrected: Vec<f64>,
    pub(crate) delay_seconds: Option<f64>,
}

impl PhaseSamples {
    fn unwrapped(&self, remove_delay: bool) -> &[f64] {
        if remove_delay && self.delay_seconds.is_some() {
            &self.corrected
        } else {
            &self.measured
        }
    }

    fn supports_group_delay(&self) -> bool {
        let continuous = |phase: &[f64]| {
            phase
                .windows(2)
                .any(|pair| pair.iter().all(|value| value.is_finite()))
        };
        continuous(&self.measured) && continuous(self.unwrapped(true))
    }
}

#[derive(Default)]
pub(crate) struct PhaseControls {
    pub(crate) show: bool,
    pub(crate) wrap: bool,
    pub(crate) remove_delay: bool,
    pub(crate) group_delay: bool,
}

impl PhaseControls {
    pub(crate) fn for_plots<'a>(plots: impl IntoIterator<Item = &'a PlotData>) -> Self {
        let mut controls = Self::default();
        let mut all_variants = true;
        let mut all_support_delay = true;
        for plot in plots {
            let mut supports_delay = false;
            for trace in plot.traces.iter().filter(|trace| trace.is_phase()) {
                controls.show = true;
                all_variants &= trace.phase.is_some();
                if let Some(phase) = &trace.phase {
                    controls.remove_delay |= phase.delay_seconds.is_some();
                    supports_delay |= trace.visible && phase.supports_group_delay();
                }
            }
            all_support_delay &= supports_delay;
        }
        controls.wrap = controls.show && all_variants;
        controls.remove_delay &= controls.wrap;
        controls.group_delay = controls.show && all_support_delay;
        controls
    }
}

/// A parsed Plotly figure: traces plus layout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlotData {
    pub traces: Vec<GenericTrace>,
    pub layout: PlotLayout,
}

pub(crate) const GROUP_DELAY_TITLE: &str = "Group Delay (ms)";

impl PlotData {
    pub(crate) fn logarithmic_x(&self) -> bool {
        self.layout.x_axis.log
            || self
                .traces
                .iter()
                .any(|trace| trace.kind == TraceKind::Scatter && trace.x.iter().any(|&x| x > 100.0))
    }

    pub(crate) fn frequency_x_domain(&self) -> (f64, f64) {
        axis_domain(
            self.layout.x_axis.range,
            self.logarithmic_x(),
            self.extent(false, false),
            (20.0, 20_000.0),
        )
    }

    pub(crate) fn group_delay_plot(&self, remove_delay: bool) -> Option<Self> {
        let traces = self
            .traces
            .iter()
            .filter(|trace| trace.visible && trace.is_phase())
            .filter_map(|trace| {
                let phase = trace
                    .phase
                    .as_ref()
                    .filter(|phase| phase.supports_group_delay())?;
                let delay =
                    spinorama_dsp::group_delay_ms(&phase.frequency, phase.unwrapped(remove_delay));
                let mut curve = GenericTrace::new(TraceKind::Scatter, GROUP_DELAY_TITLE);
                curve.x.clone_from(&phase.frequency);
                curve.y = delay;
                curve.color = trace.color;
                Some(curve)
            })
            .collect::<Vec<_>>();
        if traces.is_empty() {
            return None;
        }
        let mut x_axis = self.layout.x_axis.clone();
        // Keep the On Axis frequency viewport even when phase covers a smaller band.
        x_axis.log = self.logarithmic_x();
        let (lo, hi) = self.frequency_x_domain();
        x_axis.range = Some(if x_axis.log && hi < 10.0 {
            (lo.log10(), hi.log10())
        } else {
            (lo, hi)
        });
        let [bottom, top] = spinorama_dsp::GROUP_DELAY_RANGE_MS;
        Some(Self {
            traces,
            layout: PlotLayout {
                x_axis,
                y_axis: AxisLayout {
                    title: GROUP_DELAY_TITLE.into(),
                    range: Some((bottom, top)),
                    ..Default::default()
                },
                ..Default::default()
            },
        })
    }

    pub(crate) fn fill_group_delay_references(&mut self) {
        if !self.traces.iter().any(|trace| {
            trace.kind == TraceKind::Scatter
                && trace.group_delay_reference().is_none()
                && trace.y.iter().any(|value| value.is_finite())
        }) {
            return;
        }
        let frequencies = GROUP_DELAY_AUDIBILITY_HZ;
        let end = frequencies.len();
        for reference in &GROUP_DELAY_AUDIBILITY {
            if self
                .traces
                .iter()
                .any(|trace| trace.name == reference.label)
            {
                continue;
            }
            // Match the published graph. The first and last intervals extend the tested bounds.
            for (range, extension) in [(1..end - 1, false), (0..2, true), (end - 2..end, true)] {
                let mut trace = GenericTrace::new(TraceKind::Scatter, reference.label);
                trace.x = frequencies[range.clone()].to_vec();
                trace.y = reference.ms[range].to_vec();
                let [r, g, b] = reference.rgb;
                trace.color = D3Color::rgb(r, g, b);
                trace.dash = extension.then(|| "dash".into());
                trace.show_legend = !extension;
                self.traces.push(trace);
            }
        }
    }

    /// Visible traces of one kind, in payload (legend) order.
    #[allow(dead_code, reason = "public query helper for generic consumers")]
    pub fn visible(&self, kind: TraceKind) -> Vec<&GenericTrace> {
        self.traces
            .iter()
            .filter(|t| t.visible && t.kind == kind)
            .collect()
    }

    /// Data extent over visible scatter/bar traces for one axis.
    pub fn extent(&self, secondary: bool, y_axis: bool) -> Option<(f64, f64)> {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for trace in &self.traces {
            if !trace.visible
                || trace.secondary_axis != secondary
                || trace.group_delay_reference().is_some()
            {
                continue;
            }
            let values: &[f64] = if y_axis { &trace.y } else { &trace.x };
            for &v in values {
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
        }
        (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
    }
}

pub(crate) fn axis_domain(
    layout_range: Option<(f64, f64)>,
    log: bool,
    extent: Option<(f64, f64)>,
    fallback: (f64, f64),
) -> (f64, f64) {
    if let Some((a, b)) = layout_range {
        // Plotly log axes store exponents (e.g. [1.3, 4.3] for 20 Hz–20 kHz).
        if log && a < b && a.abs() < 10.0 && b.abs() < 10.0 {
            return (10f64.powf(a), 10f64.powf(b));
        }
        if a < b && (!log || a > 0.0) {
            return (a, b);
        }
    }
    if let Some((a, b)) = extent {
        if log {
            return if b > a.max(1.0) {
                (a.max(1.0), b)
            } else {
                fallback
            };
        }
        let pad = ((b - a) * 0.05).max(0.5);
        return (a - pad, b + pad);
    }
    fallback
}

/// Parses a Plotly colour (`#rrggbb`, `rgb(r,g,b)`, `rgba(r,g,b,a)`).
///
/// Returns the colour and its alpha (1.0 when unspecified).
pub fn parse_plotly_color(text: &str) -> Option<(D3Color, f32)> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((D3Color::rgb(r, g, b), 1.0));
        }
        return None;
    }
    let inner = text
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
        .map(|s| (s, true))
        .or_else(|| {
            text.strip_prefix("rgb(")
                .and_then(|s| s.strip_suffix(')'))
                .map(|s| (s, false))
        })?;
    let parts: Vec<f32> = inner
        .0
        .split(',')
        .map(|p| p.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .ok()?;
    if parts.len() < 3 {
        return None;
    }
    let alpha = if inner.1 && parts.len() >= 4 {
        parts[3].clamp(0.0, 1.0)
    } else {
        1.0
    };
    Some((
        D3Color::rgb(
            parts[0].clamp(0.0, 255.0) as u8,
            parts[1].clamp(0.0, 255.0) as u8,
            parts[2].clamp(0.0, 255.0) as u8,
        ),
        alpha,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_group_delay_plots_gain_references_without_extending_the_measurement() {
        let mut measurement = GenericTrace::new(TraceKind::Scatter, GROUP_DELAY_TITLE);
        measurement.x = vec![200.0, 2_000.0];
        measurement.y = vec![3.0, 1.0];
        let mut plot = PlotData {
            traces: vec![measurement],
            ..PlotData::default()
        };
        plot.fill_group_delay_references();
        assert_eq!(plot.frequency_x_domain(), (200.0, 2_000.0));
        assert_eq!(plot.extent(false, true), Some((1.0, 3.0)));

        let options = crate::types::GraphDisplayOptions {
            smooth: crate::types::SmoothOption::Oct1,
            palette: crate::types::GraphPalette::Vibrant,
            markers: true,
            ..Default::default()
        };
        let customized = crate::types::apply_display_options(&plot, &options);
        for reference in &GROUP_DELAY_AUDIBILITY {
            let segments = |plot: &PlotData| {
                plot.traces
                    .iter()
                    .filter(|trace| trace.name == reference.label)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let original = segments(&plot);
            assert_eq!(original, segments(&customized));
            assert_eq!(original.iter().filter(|trace| trace.show_legend).count(), 1);
            assert_eq!(
                original
                    .iter()
                    .filter(|trace| trace.dash.as_deref() == Some("dash"))
                    .count(),
                2
            );
        }
        assert_eq!(customized.traces[0].mode, TraceMode::LinesMarkers);
        let filled = plot.clone();
        plot.fill_group_delay_references();
        assert_eq!(plot, filled);
    }

    #[test]
    fn parses_hex_and_rgba_colors() {
        assert_eq!(
            parse_plotly_color("#ff8000"),
            Some((D3Color::rgb(255, 128, 0), 1.0))
        );
        assert_eq!(
            parse_plotly_color("rgba(10, 20, 30, 0.5)"),
            Some((D3Color::rgb(10, 20, 30), 0.5))
        );
        assert_eq!(parse_plotly_color("not-a-color"), None);
    }

    #[test]
    fn points_drop_non_finite_samples() {
        let mut trace = GenericTrace::new(TraceKind::Scatter, "t");
        trace.x = vec![100.0, f64::NAN, 1000.0];
        trace.y = vec![1.0, 2.0, 3.0];
        assert_eq!(trace.points(), vec![(100.0, 1.0), (1000.0, 3.0)]);
    }
}
