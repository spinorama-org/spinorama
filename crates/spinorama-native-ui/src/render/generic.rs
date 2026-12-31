//! Generic renderers for every spinorama.org graph family.
//!
//! Frequency charts support arbitrary axis titles/ticks, log or linear
//! x axes, filled traces, a secondary y axis, markers, and annotations.
//! Polar charts draw every scatterpolar trace (no frequency cap) and
//! categorical spider traces. Bar charts draw grouped categorical bars
//! with scatter overlays (histograms and `filters_eq`).

// Rust guideline compliant 2026-02-21

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use d3rs::axis::AxisConfig;
use d3rs::grid::{GridConfig, render_grid};
use d3rs::scale::{LinearScale, LogScale, Scale};
use d3rs::shape::{CurveType, LineConfig, LinePoint, StrokeDashArray, render_line};
use d3rs::text::{GlyphTextConfig, HorizontalTextAnchor, VerticalTextAnchor};
use gpui::prelude::*;
use gpui::{Bounds, Div, Hsla, PathBuilder, Pixels, Rgba, Stateful, canvas, div, point, px};
use gpui_ui_kit::theme::{Theme, ThemeExt};

use super::plot_text::{
    compact_axis_width, paint_chart_text_at, render_axis, render_compact_axis, render_glyph_text,
    render_inset_bottom_axis,
};
use crate::types::trace::{GROUP_DELAY_TITLE, axis_domain};
use crate::types::{
    Annotation, AxisLayout, GenericTrace, GraphDef, GraphDisplayOptions, PlotData, SubplotCell,
    TraceFill, TraceKind, TraceMode,
};
use crate::utils::ChartTheme;

/// Borrowed view over a full [`PlotData`] or a single subplot cell, avoiding
/// deep `GenericTrace` and `AxisLayout` clones across multi-panel sheets.
pub(crate) struct PlotView<'a> {
    traces: Vec<&'a GenericTrace>,
    x_axis: &'a AxisLayout,
    y_axis: &'a AxisLayout,
    x_title_override: Option<&'static str>,
    y_title_override: Option<&'static str>,
    y_axis2: Option<&'a AxisLayout>,
    annotations: &'a [Annotation],
    fit_annotations: bool,
    hide_zero_line: bool,
}

impl<'a> PlotView<'a> {
    fn from_plot(plot: &'a PlotData) -> Self {
        Self {
            traces: plot.traces.iter().collect(),
            x_axis: &plot.layout.x_axis,
            y_axis: &plot.layout.y_axis,
            x_title_override: None,
            y_title_override: None,
            y_axis2: plot.layout.y_axis2.as_ref(),
            annotations: &plot.layout.annotations,
            fit_annotations: plot.layout.fit_annotations,
            hide_zero_line: plot.layout.hide_zero_line,
        }
    }

    fn from_subplot(traces: Vec<&'a GenericTrace>, cell: &'a SubplotCell) -> Self {
        let is_histogram = cell
            .title
            .as_ref()
            .is_some_and(|title| title.starts_with("Histogram"));
        Self {
            traces,
            x_axis: &cell.x_axis,
            y_axis: &cell.y_axis,
            x_title_override: is_histogram.then_some("Deviation (dB)"),
            y_title_override: is_histogram.then_some("Count"),
            y_axis2: None,
            annotations: &[],
            fit_annotations: false,
            hide_zero_line: false,
        }
    }

    fn x_title(&self) -> &'a str {
        self.x_title_override.unwrap_or(&self.x_axis.title)
    }

    fn y_title(&self) -> &'a str {
        self.y_title_override.unwrap_or(&self.y_axis.title)
    }

    fn logarithmic_x(&self) -> bool {
        self.x_axis.log
            || self
                .traces
                .iter()
                .any(|trace| trace.kind == TraceKind::Scatter && trace.x.iter().any(|&x| x > 100.0))
    }

    fn extent(&self, secondary: bool, y_axis: bool) -> Option<(f64, f64)> {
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

    fn frequency_x_domain(&self) -> (f64, f64) {
        axis_domain(
            self.x_axis.range,
            self.logarithmic_x(),
            self.extent(false, false),
            (20.0, 20_000.0),
        )
    }
}

fn dash_for(name: Option<&str>) -> Option<StrokeDashArray> {
    match name {
        Some("dash") => Some(StrokeDashArray::Dashed),
        Some("dot") => Some(StrokeDashArray::Dotted),
        Some("dashdot") => Some(StrokeDashArray::DashDot),
        Some("longdash") => Some(StrokeDashArray::Custom(vec![12.0, 4.0])),
        Some("longdashdot") => Some(StrokeDashArray::Custom(vec![12.0, 4.0, 2.0, 4.0])),
        _ => None,
    }
}

fn nice_step(range: f64) -> f64 {
    spinorama_dsp::plot_style::nice_step(range)
}

fn frequency_y_step(span: f64, explicit_step: f64) -> f64 {
    spinorama_dsp::plot_style::frequency_y_step(span, explicit_step)
}

fn phase_tick_step(span: f64, height: f32, label_size: f32) -> f64 {
    const QUARTER_TURN: f64 = 90.0;
    let base = if span < 4.0 * QUARTER_TURN {
        nice_step(span).min(QUARTER_TURN)
    } else {
        QUARTER_TURN
    };
    // Leave a label-height gap between degree values on short charts.
    let min_interval = span * f64::from(2.0 * label_size / height.max(1.0));
    base * (min_interval / base).ceil().max(1.0)
}

fn ticks(domain: (f64, f64), step: f64) -> Vec<f64> {
    if step <= 0.0 {
        return Vec::new();
    }
    let start = (domain.0 / step).ceil() as i64;
    let end = (domain.1 / step).floor() as i64;
    (start..=end).map(|i| i as f64 * step).collect()
}

fn fmt0(v: f64) -> String {
    format!("{v:.0}")
}
fn fmt1(v: f64) -> String {
    format!("{v:.1}")
}
fn fmt2(v: f64) -> String {
    format!("{v:.2}")
}

fn formatter_for(domain: (f64, f64)) -> fn(f64) -> String {
    let span = (domain.1 - domain.0).abs();
    if span <= 2.0 {
        fmt2
    } else if span <= 20.0 {
        fmt1
    } else {
        fmt0
    }
}

fn level_formatter(step: f64) -> fn(f64) -> String {
    if step >= 1.0 && step.fract() == 0.0 {
        fmt0
    } else if step >= 0.1 && (step * 10.0).fract() == 0.0 {
        fmt1
    } else {
        fmt2
    }
}

fn grid_config(plot: &PlotView<'_>, log_x: bool, x_domain: (f64, f64)) -> GridConfig {
    // Thin grid lines, no dots at intersections (Python layout style).
    let mut config = GridConfig::with_lines().with_dots(false);
    if !plot.x_axis.tick_values.is_empty() {
        config = config.with_vertical_values(plot.x_axis.tick_values.clone());
    } else if log_x {
        // Grid at every log tick, 2..9 per decade (Plotly dtick="D1").
        let log_grid: Vec<f64> = (0..=3)
            .flat_map(|decade| {
                let base = 10f64.powi(decade + 1);
                (1..=9).map(move |m| f64::from(m) * base)
            })
            .filter(|f| *f >= x_domain.0 && *f <= x_domain.1)
            .collect();
        config = config.with_vertical_values(log_grid);
    }
    if !plot.y_axis.tick_values.is_empty() {
        config = config.with_horizontal_values(plot.y_axis.tick_values.clone());
    }
    config
}

/// Minimum rendered chart width before switching to the compact layout
/// (portrait aspect ratio, borderless gallery cards, no annotation callouts;
/// mirrors `graphSmall = 550` from archived `plot.js` and `LegendLayout`).
pub(crate) const SMALL_GRAPH_WIDTH: f32 = 550.0;
/// Minimum rendered chart width required to keep rotated vertical axis titles
/// (`SPL (dB)`, `DI (dB)`, `Phase (deg)`). Below this width (e.g. 390 px
/// portrait phones), vertical tick numbers stay visible while titles drop so
/// curves keep horizontal space; desktop 2-per-row gallery cards (~460-600 px)
/// stay above this threshold and retain full vertical axis titles.
pub(crate) const COMPACT_AXIS_TITLE_WIDTH: f32 = 450.0;
/// Minimum rendered chart width before also hiding vertical axis numbers
/// and minimizing side margins on very small screens.
pub(crate) const VERY_SMALL_GRAPH_WIDTH: f32 = 360.0;
/// Minimum rendered chart height required before painting inline callout boxes.
pub(crate) const SMALL_GRAPH_HEIGHT: f32 = 240.0;
/// Left and right breathing margin on narrow/mobile borderless speaker graphs (MD3 8 px grid).
pub(crate) const SMALL_GRAPH_SIDE_MARGIN: f32 = 8.0;
/// Minimal left and right margin on very small screens where vertical axis numbers are hidden.
pub(crate) const VERY_SMALL_GRAPH_SIDE_MARGIN: f32 = 2.0;

pub(crate) fn is_small_graph(chart_width: f32) -> bool {
    chart_width < SMALL_GRAPH_WIDTH
}

pub(crate) fn hide_vertical_axis_titles(chart_width: f32) -> bool {
    chart_width < COMPACT_AXIS_TITLE_WIDTH
}

pub(crate) fn is_very_small_graph(chart_width: f32) -> bool {
    chart_width < VERY_SMALL_GRAPH_WIDTH
}

/// Side margin for borderless narrow charts; shrinks to [`VERY_SMALL_GRAPH_SIDE_MARGIN`]
/// whenever the default margin would push the chart below [`VERY_SMALL_GRAPH_WIDTH`].
pub(crate) fn small_graph_side_margin(available_width: f32) -> f32 {
    if is_very_small_graph(available_width - SMALL_GRAPH_SIDE_MARGIN * 2.0) {
        VERY_SMALL_GRAPH_SIDE_MARGIN
    } else {
        SMALL_GRAPH_SIDE_MARGIN
    }
}

/// Explicit styling mode for 2D frequency charts, replacing boolean flag
/// combinations across interactive, embedded card, and preview call sites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChartStyle {
    /// Interactive single-graph or comparison chart with optional compact band key.
    Interactive { compact_band_key: bool },
    /// Embedded UI card (gallery, details, ref-vs-EQ) with compact axes and tight gutters.
    EmbeddedCard,
    /// Settings preview box preserving the sample annotation at compact widths.
    SettingsPreview,
    /// Static/preview chart with width-scaled axis typography.
    Preview,
}

/// Complete specification for rendering a 2D frequency chart through the single
/// unified renderer (`render_frequency_chart_spec`).
pub(crate) struct FrequencyChartSpec<'a> {
    pub(crate) plot: &'a PlotData,
    pub(crate) def: &'a GraphDef,
    pub(crate) hidden: &'a HashSet<String>,
    pub(crate) size: (f32, f32),
    pub(crate) theme: &'a Theme,
    pub(crate) options: &'a GraphDisplayOptions,
    pub(crate) style: ChartStyle,
    pub(crate) cursor: Option<FrequencyCursor>,
    pub(crate) overlay: Option<gpui::AnyElement>,
}

/// Single unified entry point for all 2D frequency charts.
pub(crate) fn render_frequency_chart_spec(spec: FrequencyChartSpec<'_>) -> Div {
    let view = PlotView::from_plot(spec.plot);
    let (compact_band_key, allow_small_annotations, ui_style) = match spec.style {
        ChartStyle::Interactive { compact_band_key } => (compact_band_key, false, false),
        ChartStyle::EmbeddedCard => (false, false, true),
        ChartStyle::SettingsPreview => (false, true, true),
        ChartStyle::Preview => (false, false, false),
    };
    frequency_chart_impl(
        &view,
        spec.def,
        spec.hidden,
        spec.size,
        spec.theme,
        spec.options,
        (spec.cursor, spec.overlay),
        compact_band_key,
        allow_small_annotations,
        ui_style,
    )
}

/// Renders a generic frequency chart from a parsed Plotly payload.
pub fn render_generic_freq_chart(
    plot: &PlotData,
    def: &GraphDef,
    hidden: &HashSet<String>,
    chart_width: f32,
    chart_height: f32,
    ui_theme: &Theme,
    options: &GraphDisplayOptions,
) -> Div {
    render_frequency_chart_spec(FrequencyChartSpec {
        plot,
        def,
        hidden,
        size: (chart_width, chart_height),
        theme: ui_theme,
        options,
        style: ChartStyle::Preview,
        cursor: None,
        overlay: None,
    })
}

/// Renders an embedded UI frequency chart (gallery, details, ref-vs-EQ cards)
/// with the same compact axes, tick thinning, 11/12 px typography, tight gutters,
/// and styled validity bands as the interactive single-graph view.
pub(crate) fn render_ui_freq_chart(
    plot: &PlotData,
    def: &GraphDef,
    hidden: &HashSet<String>,
    chart_width: f32,
    chart_height: f32,
    ui_theme: &Theme,
    options: &GraphDisplayOptions,
) -> Div {
    render_frequency_chart_spec(FrequencyChartSpec {
        plot,
        def,
        hidden,
        size: (chart_width, chart_height),
        theme: ui_theme,
        options,
        style: ChartStyle::EmbeddedCard,
        cursor: None,
        overlay: None,
    })
}

pub(crate) struct FrequencyCursor {
    pub(crate) frequency: Option<f64>,
    pub(crate) range: Option<(f64, f64)>,
    pub(crate) domains: Option<FrequencyDomains>,
    pub(crate) bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

pub(super) fn cursor_layer(cursor: FrequencyCursor, x: Option<f32>, color: Rgba) -> Stateful<Div> {
    let bounds = cursor.bounds;
    div()
        .id("frequency-cursor-area")
        .debug_selector(|| "frequency-cursor-area".into())
        .absolute()
        .inset_0()
        .child(
            canvas(move |area, _, _| bounds.set(Some(area)), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .when_some(x, |el, x| {
            el.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(x))
                    .w(px(1.0))
                    .bg(color),
            )
        })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FrequencyDomains {
    pub(crate) log_x: bool,
    pub(crate) x: (f64, f64),
    pub(crate) y: (f64, f64),
    pub(crate) secondary: Option<(f64, f64)>,
}

pub(crate) fn frequency_domains(
    plot: &PlotData,
    def: &GraphDef,
    options: &GraphDisplayOptions,
) -> FrequencyDomains {
    let view = PlotView::from_plot(plot);
    frequency_domains_view(&view, def, options)
}

fn frequency_domains_view(
    plot: &PlotView<'_>,
    def: &GraphDef,
    options: &GraphDisplayOptions,
) -> FrequencyDomains {
    let log_x = plot.logarithmic_x();
    let x = plot.frequency_x_domain();
    let mut y = axis_domain(
        plot.y_axis.range,
        false,
        plot.extent(false, true),
        (-40.0, 10.0),
    );
    // Website `splrange`: force the span, anchored at the top,
    // except for angle and group-delay axes (server rule).
    if let Some(span) = options.spl_range.span_db()
        && primary_frequency_title_view(plot, def) != GROUP_DELAY_TITLE
        && !matches!(
            def.measurement,
            "Group Delay" | "Horizontal Directivity" | "Vertical Directivity"
        )
    {
        y = (y.1 - span, y.1);
    }
    let secondary = plot
        .y_axis2
        .filter(|_| plot.traces.iter().any(|t| t.secondary_axis && t.visible))
        .map(|axis| {
            let fallback = if secondary_frequency_title_view(plot) == "Phase (deg)" {
                let center = plot
                    .traces
                    .iter()
                    .filter(|trace| trace.visible && trace.secondary_axis)
                    .flat_map(|trace| &trace.y)
                    .copied()
                    .find(|sample| sample.is_finite())
                    .unwrap_or(0.0);
                (center - 180.0, center + 180.0)
            } else {
                y
            };
            axis_domain(axis.range, false, plot.extent(true, true), fallback)
        });
    FrequencyDomains {
        log_x,
        x,
        y,
        secondary,
    }
}

pub(crate) fn primary_frequency_title<'a>(plot: &'a PlotData, def: &GraphDef) -> &'a str {
    if !def.y_title.is_empty() {
        def.y_title
    } else if plot.layout.y_axis.title.is_empty() {
        "SPL (dB)"
    } else {
        &plot.layout.y_axis.title
    }
}

fn primary_frequency_title_view<'a>(plot: &PlotView<'a>, def: &GraphDef) -> &'a str {
    if !def.y_title.is_empty() {
        def.y_title
    } else if plot.y_title().is_empty() {
        "SPL (dB)"
    } else {
        plot.y_title()
    }
}

pub(crate) fn secondary_frequency_title(plot: &PlotData) -> &str {
    secondary_frequency_title_axis(plot.layout.y_axis2.as_ref())
}

fn secondary_frequency_title_view<'a>(plot: &PlotView<'a>) -> &'a str {
    secondary_frequency_title_axis(plot.y_axis2)
}

fn secondary_frequency_title_axis(y_axis2: Option<&AxisLayout>) -> &str {
    match y_axis2.map(|axis| axis.title.as_str()) {
        None | Some("") => "DI (dB)",
        Some(title) if title.starts_with("Phase") => "Phase (deg)",
        Some(title) if title.contains("DI") || title.contains("Directivity Index") => "DI (dB)",
        Some(title) => title,
    }
}

fn frequency_tick_size(width: f32) -> f32 {
    (6.0 * (width / 800.0).clamp(0.7, 1.2)).round().max(4.0)
}

fn frequency_bottom_axis(label_size: f32, title_size: f32, tick_size: f32) -> AxisConfig {
    AxisConfig::bottom()
        .with_ticks_inside(true)
        .with_label_font_size(label_size)
        .with_title_font_size(title_size)
        .with_tick_size(tick_size)
}

fn preview_axis_fonts(width: f32, text_scale: f32) -> (f32, f32) {
    let scale = (width / 800.0).clamp(0.7, 1.2);
    (
        (10.0 * scale).round() * text_scale,
        (12.0 * scale).round() * text_scale,
    )
}

pub(crate) fn preview_frequency_axis_height(width: f32, text_scale: f32) -> f32 {
    let (label, title) = preview_axis_fonts(width, text_scale);
    frequency_bottom_axis(label, title, frequency_tick_size(width))
        .with_title("Frequency (Hz)")
        .total_size()
}

pub(crate) fn interactive_frequency_axis_height(width: f32, text_scale: f32) -> f32 {
    frequency_bottom_axis(
        11.0 * text_scale,
        12.0 * text_scale,
        frequency_tick_size(width),
    )
    .with_title("Frequency (Hz)")
    .total_size()
}

pub(crate) fn render_frequency_chart(
    plot: &PlotData,
    def: &GraphDef,
    hidden: &HashSet<String>,
    dimensions: (f32, f32),
    ui_theme: &Theme,
    options: &GraphDisplayOptions,
    cursor: Option<FrequencyCursor>,
) -> Div {
    render_frequency_chart_spec(FrequencyChartSpec {
        plot,
        def,
        hidden,
        size: dimensions,
        theme: ui_theme,
        options,
        style: ChartStyle::Interactive {
            compact_band_key: false,
        },
        cursor,
        overlay: None,
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal unified 2D frequency chart implementation"
)]
fn frequency_chart_impl(
    plot: &PlotView<'_>,
    def: &GraphDef,
    hidden: &HashSet<String>,
    (chart_width, chart_height): (f32, f32),
    ui_theme: &Theme,
    options: &GraphDisplayOptions,
    (cursor, overlay): (Option<FrequencyCursor>, Option<gpui::AnyElement>),
    compact_band_key: bool,
    allow_small_annotations: bool,
    ui_style: bool,
) -> Div {
    let theme = ChartTheme::from_theme(ui_theme);
    let scale = (chart_width / 800.0).clamp(0.7, 1.2);
    let interactive = cursor.is_some();
    let styled_ui = interactive || ui_style;
    let compact_axes = styled_ui || chart_width < 420.;
    let text_scale = options.text_size.scale();
    let (label_size, title_size) = if styled_ui {
        (11.0 * text_scale, 12.0 * text_scale)
    } else {
        preview_axis_fonts(chart_width, text_scale)
    };
    let tick_size = frequency_tick_size(chart_width);

    let domains = cursor
        .as_ref()
        .and_then(|c| c.domains)
        .unwrap_or_else(|| frequency_domains_view(plot, def, options));
    let log_x = domains.log_x;
    let x_domain = cursor.as_ref().and_then(|c| c.range).unwrap_or(domains.x);
    let y_domain = domains.y;
    let has_secondary = domains.secondary.is_some();
    let y2_domain = domains.secondary.unwrap_or(y_domain);
    let secondary_title = secondary_frequency_title_view(plot);
    let phase_axis = has_secondary && secondary_title == "Phase (deg)";
    let y_title = primary_frequency_title_view(plot, def);
    let y_step = frequency_y_step(y_domain.1 - y_domain.0, def.y_step);
    let fmt = formatter_for(y_domain);
    let vertical_axis = |axis: AxisConfig, domain: (f64, f64), step: f64| {
        let step = if compact_axes {
            // Keep the original tick interval as a base so labels align with the grid.
            let label_spacing = f64::from(label_size) * 1.35;
            let min_interval =
                (domain.1 - domain.0) * label_spacing / f64::from(chart_height.max(1.0));
            step * (min_interval / step).ceil().max(1.0)
        } else {
            step
        };
        axis.with_ticks_inside(true)
            .with_tick_values(ticks(domain, step))
            .with_formatter(if compact_axes {
                level_formatter(step)
            } else {
                fmt
            })
            .with_label_font_size(label_size)
            .with_title_font_size(title_size)
            .with_tick_size(tick_size)
            .with_title_padding(super::AXIS_TITLE_PADDING)
    };
    let compact_small = is_small_graph(chart_width);
    let omit_vertical_titles = hide_vertical_axis_titles(chart_width);
    let hide_vertical_numbers = is_very_small_graph(chart_width);
    let left_axis = vertical_axis(AxisConfig::left(), y_domain, y_step)
        .with_title(if omit_vertical_titles { "" } else { y_title });
    let mut right_axis_top_tick: Option<f64> = None;
    let right_axis = has_secondary.then(|| {
        let title = match secondary_title {
            title @ ("DI (dB)" | "Phase (deg)") => title,
            title if compact_axes => title,
            _ => "Secondary",
        };
        let step = match title {
            "Phase (deg)" => phase_tick_step(y2_domain.1 - y2_domain.0, chart_height, label_size),
            "DI (dB)" => 5.0,
            _ => nice_step(y2_domain.1 - y2_domain.0),
        };
        let mut axis = vertical_axis(AxisConfig::right(), y2_domain, step)
            .with_title(if omit_vertical_titles { "" } else { title });
        if let Some(explicit_ticks) = plot
            .y_axis2
            .map(|a| &a.tick_values)
            .filter(|t| !t.is_empty())
        {
            let mut filtered = explicit_ticks.clone();
            if compact_axes {
                let label_spacing = f64::from(label_size) * 1.35;
                let min_interval =
                    (y2_domain.1 - y2_domain.0) * label_spacing / f64::from(chart_height.max(1.0));
                let eff_step = step * (min_interval / step).ceil().max(1.0);
                if eff_step > step {
                    filtered.retain(|v| (*v % eff_step).abs() < f64::EPSILON);
                }
            }
            right_axis_top_tick = filtered.last().copied();
            axis = axis.with_tick_values(filtered);
        } else if title == "DI (dB)" && y2_domain.1 > 20.0 {
            // Scientific CEA2034 convention: label DI ticks up to 20 dB so the
            // upper SPL curve region stays uncluttered.
            let label_spacing = f64::from(label_size) * 1.35;
            let eff_step = if compact_axes {
                let min_interval =
                    (y2_domain.1 - y2_domain.0) * label_spacing / f64::from(chart_height.max(1.0));
                step * (min_interval / step).ceil().max(1.0)
            } else {
                step
            };
            let di_ticks = ticks((y2_domain.0, 20.0), eff_step);
            right_axis_top_tick = di_ticks.last().copied();
            axis = axis.with_tick_values(di_ticks);
        }
        if phase_axis {
            axis.with_formatter(level_formatter(step))
        } else {
            axis
        }
    });
    // Curves, annotations, grid, and the cursor share the width between the axes.
    // In compact mode (< 550 px), keep vertical tick numbers and drop only their titles.
    // On very small screens (< 360 px), hide both side axes and place the SPL/DI ranges
    // in a 3-item bottom footer row.
    let left_axis_width = if hide_vertical_numbers {
        0.0
    } else if compact_axes || compact_small {
        compact_axis_width(&left_axis)
    } else {
        left_axis.total_size()
    };
    let right_axis_width = if hide_vertical_numbers {
        0.0
    } else if compact_axes || phase_axis || compact_small {
        right_axis.as_ref().map_or(
            super::SINGLE_AXIS_PADDING.max((label_size * 1.45).ceil()),
            compact_axis_width,
        )
    } else {
        // Exported frequency images reserve the DI gutter even without a DI axis.
        AxisConfig::right()
            .with_title("DI (dB)")
            .with_title_font_size(title_size)
            .with_title_padding(super::AXIS_TITLE_PADDING)
            .total_size()
    };
    let plot_width = (chart_width - left_axis_width - right_axis_width).max(1.0);
    let spl = y_title == "SPL (dB)";
    let mut grid = grid_config(plot, log_x, x_domain);
    if spl && plot.y_axis.tick_values.is_empty() {
        grid = grid.with_horizontal_values(ticks(y_domain, 5.0));
    }
    let minor_grid = (options.grid
        && spl
        && f64::from(chart_height) >= (y_domain.1 - y_domain.0) * 4.0)
        .then(|| {
            GridConfig::with_lines()
                .with_vertical_lines(false)
                .with_dots(false)
                .with_line_opacity(0.18)
                .with_horizontal_values(
                    ticks(y_domain, 1.0)
                        .into_iter()
                        .filter(|tick| tick.rem_euclid(5.0) != 0.0)
                        .collect(),
                )
        });

    // Fill polygons (pixel space) painted under the lines.
    let x_to_px = |v: f64| -> f32 {
        if log_x {
            let (lo, hi) = (x_domain.0.ln(), x_domain.1.ln());
            ((v.ln() - lo) / (hi - lo)) as f32 * plot_width
        } else {
            ((v - x_domain.0) / (x_domain.1 - x_domain.0)) as f32 * plot_width
        }
    };
    let y_to_px_for = |v: f64, domain: (f64, f64)| -> f32 {
        ((domain.1 - v) / (domain.1 - domain.0)) as f32 * chart_height
    };
    type FillPoly = (Vec<(f32, f32)>, gpui::Rgba, f32);
    let mut fills: Vec<FillPoly> = Vec::new();
    let visible_scatter: Vec<&GenericTrace> = plot
        .traces
        .iter()
        .copied()
        .filter(|t| t.visible && t.kind == TraceKind::Scatter && !hidden.contains(&t.name))
        .collect();
    for (idx, trace) in visible_scatter.iter().enumerate() {
        let Some(fill) = trace.fill else { continue };
        if styled_ui && trace.unmeasured_band().is_some() {
            continue;
        }
        let fill_domain = if trace.secondary_axis && has_secondary {
            y2_domain
        } else {
            y_domain
        };
        let color = trace.fill_color.unwrap_or(trace.color).to_rgba();
        let mut poly: Vec<(f32, f32)> = trace
            .points()
            .iter()
            .map(|&(x, y)| (x_to_px(x), y_to_px_for(y, fill_domain)))
            .collect();
        match fill {
            TraceFill::ToSelf => {}
            TraceFill::ToZeroY => {
                if let (Some(&(fx, _)), Some(&(lx, _))) = (poly.first(), poly.last()) {
                    let zero =
                        y_to_px_for(0.0_f64.clamp(fill_domain.0, fill_domain.1), fill_domain);
                    poly.push((lx, zero));
                    poly.push((fx, zero));
                }
            }
            TraceFill::ToNextY => {
                if idx > 0 {
                    let prev: Vec<(f32, f32)> = visible_scatter[idx - 1]
                        .points()
                        .iter()
                        .rev()
                        .map(|&(x, y)| (x_to_px(x), y_to_px_for(y, fill_domain)))
                        .collect();
                    poly.extend(prev);
                }
            }
        }
        // Fill traces are closed data polygons (e.g. the ±3 dB zone is
        // built from frequencies beyond the axis range and a sloped
        // regression line); GPUI does not clip canvas paint to the chart
        // area, so clip here or the zone spills past the axes instead of
        // reading as a rectangle inside the plot.
        let poly = clip_poly_to_rect(&poly, plot_width, chart_height);
        if poly.len() >= 3 {
            fills.push((poly, color, trace.opacity));
        }
    }

    let fill_canvas = canvas(
        move |_b, _w, _c| fills.clone(),
        move |bounds, polys, window, _cx| {
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();
            for (poly, color, opacity) in &polys {
                let mut builder = PathBuilder::fill();
                for (i, &(x, y)) in poly.iter().enumerate() {
                    if i == 0 {
                        builder.move_to(point(px(ox + x), px(oy + y)));
                    } else {
                        builder.line_to(point(px(ox + x), px(oy + y)));
                    }
                }
                builder.close();
                if let Ok(path) = builder.build() {
                    let mut c = *color;
                    c.a *= opacity;
                    window.paint_path(path, c);
                }
            }
        },
    )
    .absolute()
    .inset_0();

    // 0 dB reference line, slightly thicker than the grid,
    // painted above the grid but below the curves.
    let make_zero_line = || {
        (!plot.hide_zero_line && y_domain.0 <= 0.0 && 0.0 <= y_domain.1).then(|| {
            let zero_y = ((y_domain.1 / (y_domain.1 - y_domain.0)) as f32) * chart_height;
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(zero_y - 0.75))
                .h(px(1.5))
                .bg(theme.line_color)
        })
    };
    let bands: Vec<_> = if styled_ui {
        visible_scatter
            .iter()
            .enumerate()
            .filter_map(|(index, trace)| {
                let band = trace.unmeasured_band()?;
                let side = trace.name.split_once(" · ").map(|(side, _)| side);
                super::frequency_band(index, band, x_domain, side, x_to_px)
            })
            .collect()
    } else {
        Vec::new()
    };
    let has_bands = !bands.is_empty();
    let phase_markers = visible_scatter.iter().filter_map(|trace| {
        let positions: Vec<_> = trace
            .phase_wraps
            .iter()
            .copied()
            .filter(|frequency| x_domain.0 <= *frequency && *frequency <= x_domain.1)
            .map(x_to_px)
            .collect();
        if positions.is_empty() {
            return None;
        }
        let color = trace.color.to_rgba().opacity(0.6);
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let mut line = PathBuilder::stroke(px(1.0));
                    for position in &positions {
                        let x = bounds.origin.x + px(*position);
                        for offset in (0..chart_height as usize).step_by(5) {
                            line.move_to(point(x, bounds.origin.y + px(offset as f32)));
                            line.line_to(point(
                                x,
                                bounds.origin.y + px((offset as f32 + 2.0).min(chart_height)),
                            ));
                        }
                    }
                    if let Ok(line) = line.build() {
                        window.paint_path(line, color);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    });
    let chart_area = div()
        .w(px(plot_width))
        .h(px(chart_height))
        .relative()
        .bg(ui_theme.surface)
        .children(bands)
        .child(fill_canvas)
        .children(phase_markers);
    let chart_area = if log_x {
        let xs = LogScale::new()
            .domain(x_domain.0, x_domain.1)
            .range(0.0, f64::from(plot_width));
        let ys = LinearScale::new()
            .domain(y_domain.0, y_domain.1)
            .range(f64::from(chart_height), 0.0);
        let ys2 = LinearScale::new()
            .domain(y2_domain.0, y2_domain.1)
            .range(f64::from(chart_height), 0.0);
        let area = if options.grid {
            chart_area.child(render_grid(
                &xs,
                &ys,
                &grid,
                plot_width,
                chart_height,
                &theme,
            ))
        } else {
            chart_area
        };
        let area = area.when_some(minor_grid.as_ref(), |el, grid| {
            el.child(render_grid(
                &xs,
                &ys,
                grid,
                plot_width,
                chart_height,
                &theme,
            ))
        });
        let area = if let Some(line) = make_zero_line() {
            area.child(line)
        } else {
            area
        };
        add_lines(area, &visible_scatter, &xs, &ys, &ys2, has_secondary)
    } else {
        let xs = LinearScale::new()
            .domain(x_domain.0, x_domain.1)
            .range(0.0, f64::from(plot_width));
        let ys = LinearScale::new()
            .domain(y_domain.0, y_domain.1)
            .range(f64::from(chart_height), 0.0);
        let ys2 = LinearScale::new()
            .domain(y2_domain.0, y2_domain.1)
            .range(f64::from(chart_height), 0.0);
        let area = if options.grid {
            chart_area.child(render_grid(
                &xs,
                &ys,
                &grid,
                plot_width,
                chart_height,
                &theme,
            ))
        } else {
            chart_area
        };
        let area = area.when_some(minor_grid.as_ref(), |el, grid| {
            el.child(render_grid(
                &xs,
                &ys,
                grid,
                plot_width,
                chart_height,
                &theme,
            ))
        });
        let area = if let Some(line) = make_zero_line() {
            area.child(line)
        } else {
            area
        };
        add_lines(area, &visible_scatter, &xs, &ys, &ys2, has_secondary)
    };
    let mut fitted = plot
        .fit_annotations
        .then(|| super::callouts::Callouts::new(plot_width, chart_height, 3.0 * scale));
    let clear_of_curves = |(center_x, center_y): (f32, f32), (width, height): (f32, f32)| {
        let left = center_x - width * 0.5;
        let top = center_y - height * 0.5 - 2.0;
        let bottom = center_y + height * 0.5 + 2.0;
        visible_scatter
            .iter()
            .filter(|trace| trace.fill.is_none() && trace.mode != TraceMode::None)
            .all(|trace| {
                let range = if trace.secondary_axis {
                    y2_domain
                } else {
                    y_domain
                };
                let mut previous: Option<f32> = None;
                for index in 0..=8 {
                    let ratio = f64::from((left + width * index as f32 / 8.0) / plot_width);
                    let frequency = if log_x {
                        x_domain.0 * (x_domain.1 / x_domain.0).powf(ratio)
                    } else {
                        x_domain.0 + ratio * (x_domain.1 - x_domain.0)
                    };
                    let y = trace.sample_at(frequency, log_x).map(|(value, _)| {
                        ((range.1 - value) / (range.1 - range.0)) as f32 * chart_height
                    });
                    if let Some(y) = y {
                        let prior = previous.unwrap_or(y);
                        if prior.min(y) <= bottom && prior.max(y) >= top {
                            return false;
                        }
                    }
                    previous = y;
                }
                true
            })
    };
    // Omit callout boxes on small charts (whether interactive or multi-column)
    // so curves stay unobstructed.
    let show_annotations = allow_small_annotations
        || (!compact_small
            && plot_width >= SMALL_GRAPH_WIDTH
            && chart_height >= SMALL_GRAPH_HEIGHT);
    let annotation_layer = div().absolute().inset_0().children(
        plot.annotations
            .iter()
            .filter(|_| show_annotations)
            .filter_map(|a| {
                let range = if a.secondary_axis {
                    y2_domain
                } else {
                    y_domain
                };
                if a.x < x_domain.0 || a.x > x_domain.1 || a.y < range.0 || a.y > range.1 {
                    return None;
                }
                let y_px = |v: f64| ((range.1 - v) / (range.1 - range.0)) as f32 * chart_height;
                let color = a
                    .color
                    .unwrap_or(d3rs::color::D3Color::from_hex(0x222222))
                    .to_rgba();
                let is_dark = ui_theme.variant == gpui_ui_kit::theme::ThemeVariant::Dark;
                let text_color = if is_dark {
                    Hsla::from(ui_theme.text_primary)
                } else {
                    Hsla::from(color)
                };
                let box_bg = if is_dark {
                    ui_theme.background
                } else {
                    gpui::rgba(0xffffffe0)
                };
                let font_size = (10.0 * scale).round();
                let cfg = GlyphTextConfig::horizontal(font_size, text_color);
                let anchor = (x_to_px(a.x), y_px(a.y));
                let preferred = a.label.map(|(x, y)| (x_to_px(x), y_px(y))).or_else(|| {
                    plot.fit_annotations
                        .then_some((anchor.0 + 30.0, anchor.1 - 30.0))
                });
                let Some((lx, ly)) = preferred else {
                    return Some(
                        div()
                            .absolute()
                            .left(px(anchor.0))
                            .top(px(anchor.1 - 12.0))
                            .child(render_glyph_text(&a.text, &cfg)),
                    );
                };
                let width = (super::plot_text::annotation_text_width(&a.text, font_size)
                    + 12.0 * scale)
                    .min(plot_width);
                let height = (font_size * 1.35 + 12.0 * scale).min(chart_height);
                let center = if let Some(fitted) = fitted.as_mut() {
                    fitted.place_where((lx, ly), anchor, (width, height), |center| {
                        clear_of_curves(center, (width, height))
                    })?
                } else {
                    (
                        lx.clamp(width / 2.0, plot_width - width / 2.0),
                        ly.clamp(height / 2.0, chart_height - height / 2.0),
                    )
                };
                let (dx, dy) = (anchor.0 - center.0, anchor.1 - center.1);
                let edge_t = ((width / 2.0) / dx.abs())
                    .min((height / 2.0) / dy.abs())
                    .min(1.0);
                let start = (center.0 + dx * edge_t, center.1 + dy * edge_t);
                let leader = canvas(
                    move |_b, _w, _c| (),
                    move |bounds, (), window, _cx| {
                        let ox: f32 = bounds.origin.x.into();
                        let oy: f32 = bounds.origin.y.into();
                        let mut path = PathBuilder::stroke(px(scale));
                        path.move_to(point(px(ox + start.0), px(oy + start.1)));
                        path.line_to(point(px(ox + anchor.0), px(oy + anchor.1)));
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                        let length = dx.hypot(dy).max(1.0);
                        let (ux, uy) = (dx / length, dy / length);
                        let mut head = PathBuilder::fill();
                        head.move_to(point(px(ox + anchor.0), px(oy + anchor.1)));
                        head.line_to(point(
                            px(ox + anchor.0 - ux * 6.0 * scale - uy * 3.0 * scale),
                            px(oy + anchor.1 - uy * 6.0 * scale + ux * 3.0 * scale),
                        ));
                        head.line_to(point(
                            px(ox + anchor.0 - ux * 6.0 * scale + uy * 3.0 * scale),
                            px(oy + anchor.1 - uy * 6.0 * scale - ux * 3.0 * scale),
                        ));
                        head.close();
                        if let Ok(path) = head.build() {
                            window.paint_path(path, color);
                        }
                    },
                )
                .absolute()
                .inset_0();
                let annotation_text = a.text.clone();
                let label_text = canvas(
                    move |_b, _w, _c| (),
                    move |bounds, (), window, cx| {
                        let x: f32 = bounds.origin.x.into();
                        let y: f32 = bounds.origin.y.into();
                        paint_chart_text_at(
                            window,
                            cx,
                            &annotation_text,
                            x + width / 2.0,
                            y + height / 2.0,
                            &cfg,
                            HorizontalTextAnchor::Middle,
                            VerticalTextAnchor::Middle,
                        );
                    },
                )
                .absolute()
                .inset_0();
                Some(
                    div().absolute().inset_0().child(leader).child(
                        div()
                            .absolute()
                            .left(px(center.0 - width / 2.0))
                            .top(px(center.1 - height / 2.0))
                            .w(px(width))
                            .h(px(height))
                            .bg(box_bg)
                            .border_1()
                            .border_color(color)
                            .child(label_text),
                    ),
                )
            }),
    );
    let chart_area = chart_area
        .child(annotation_layer)
        .children(overlay)
        .when_some(cursor, |el, cursor| {
            let x = cursor
                .frequency
                .filter(|f| (x_domain.0..=x_domain.1).contains(f))
                .map(x_to_px);
            el.overflow_hidden()
                .child(cursor_layer(cursor, x, ui_theme.text_primary))
        });
    let y_scale_axis = LinearScale::new()
        .domain(y_domain.0, y_domain.1)
        .range(f64::from(chart_height), 0.0);

    let mut bottom_ticks: Vec<f64> = if log_x {
        [
            20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0,
        ]
        .iter()
        .copied()
        .filter(|&f| f >= x_domain.0 && f <= x_domain.1)
        .collect()
    } else if !plot.x_axis.tick_values.is_empty() {
        plot.x_axis.tick_values.clone()
    } else {
        ticks(x_domain, nice_step(x_domain.1 - x_domain.0))
    };
    if compact_axes {
        bottom_ticks.retain(|f| (x_domain.0..=x_domain.1).contains(f));
    }
    if bottom_ticks.is_empty() {
        bottom_ticks = ticks(x_domain, nice_step(x_domain.1 - x_domain.0));
    }
    if compact_axes {
        let mut previous = f32::NEG_INFINITY;
        bottom_ticks.retain(|&frequency| {
            let at = x_to_px(frequency);
            if at - previous < label_size * 3.6 {
                return false;
            }
            previous = at;
            true
        });
    }

    let mut top = div().flex().items_start();
    if !hide_vertical_numbers {
        top = top.child(if compact_axes || compact_small {
            render_compact_axis(
                &y_scale_axis,
                &left_axis,
                chart_height,
                left_axis_width,
                &theme,
            )
        } else {
            render_axis(&y_scale_axis, &left_axis, chart_height, &theme)
        });
    }
    top = top.child(chart_area);
    if !hide_vertical_numbers && let Some(axis) = right_axis {
        let y2_scale = LinearScale::new()
            .domain(y2_domain.0, y2_domain.1)
            .range(f64::from(chart_height), 0.0);
        top = top.child(if compact_axes || phase_axis || compact_small {
            render_compact_axis(&y2_scale, &axis, chart_height, right_axis_width, &theme)
        } else {
            render_axis(&y2_scale, &axis, chart_height, &theme)
        });
    }

    let x_axis_title = plot.x_title();
    let mut x_title = if hide_vertical_numbers {
        String::new()
    } else if log_x || x_axis_title.contains("Hz") || x_axis_title.is_empty() {
        "Frequency (Hz)".to_owned()
    } else {
        x_axis_title.to_owned()
    };
    if compact_band_key && has_bands && !compact_small {
        x_title = "Frequency (Hz) · Shading outside the valid range".to_owned();
    }
    let compact_frequency_labels = interactive && x_domain.1 - x_domain.0 < 1000.0;
    let x_formatter = if styled_ui {
        formatter_for(x_domain)
    } else {
        fmt
    };
    let bottom_axis = frequency_bottom_axis(label_size, title_size, tick_size);
    let bottom_axis = if x_title.is_empty() {
        bottom_axis
    } else {
        bottom_axis.with_title(x_title)
    };
    let compact_footer = hide_vertical_numbers.then(|| {
        let secondary = has_secondary.then_some((secondary_title, y2_domain, right_axis_top_tick));
        let (left_label, center_label, right_label) = compact_x_axis_labels(
            y_title,
            y_domain,
            x_axis_title,
            log_x,
            plot_width,
            secondary,
        );
        let footer_height = (frequency_bottom_axis(label_size, title_size, tick_size)
            .with_title("Frequency (Hz)")
            .total_size()
            - bottom_axis.total_size())
        .max(title_size.max(9.0) + 2.0);
        div()
            .flex()
            .h(px(footer_height))
            .items_center()
            .child(div().flex_none().w(px(left_axis_width)))
            .child(
                div()
                    .w(px(plot_width))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(title_size.max(9.0)))
                    .line_height(px(title_size.max(9.0) + 2.0))
                    .text_color(ui_theme.text_secondary)
                    .child(div().flex_1().min_w_0().truncate().child(left_label))
                    .child(div().flex_none().px_1().child(center_label))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_end()
                            .truncate()
                            .children(right_label),
                    ),
            )
    });
    div()
        .flex()
        .flex_col()
        .child(top)
        .child(
            div()
                .flex()
                .child(div().flex_none().w(px(left_axis_width)))
                .child(if log_x {
                    let xs = LogScale::new()
                        .domain(x_domain.0, x_domain.1)
                        .range(0.0, f64::from(plot_width));
                    let axis_cfg = bottom_axis
                        .with_tick_values(bottom_ticks)
                        .with_minor_tick_values(
                            (0..=3)
                                .flat_map(|decade| {
                                    let base = 10f64.powi(decade + 1);
                                    (2..=9).map(move |m| f64::from(m) * base)
                                })
                                .filter(|f| *f >= x_domain.0 && *f <= x_domain.1)
                                .collect::<Vec<f64>>(),
                        )
                        .with_formatter(if compact_frequency_labels {
                            x_formatter
                        } else {
                            |f| {
                                if f >= 1000.0 {
                                    format!("{:.0}k", f / 1000.0)
                                } else {
                                    format!("{f:.0}")
                                }
                            }
                        });
                    if hide_vertical_numbers {
                        render_inset_bottom_axis(&xs, &axis_cfg, plot_width, &theme)
                    } else {
                        render_axis(&xs, &axis_cfg, plot_width, &theme)
                    }
                    .into_any_element()
                } else {
                    let xs = LinearScale::new()
                        .domain(x_domain.0, x_domain.1)
                        .range(0.0, f64::from(plot_width));
                    let axis_cfg = bottom_axis
                        .with_tick_values(bottom_ticks)
                        .with_formatter(x_formatter);
                    if hide_vertical_numbers {
                        render_inset_bottom_axis(&xs, &axis_cfg, plot_width, &theme)
                    } else {
                        render_axis(&xs, &axis_cfg, plot_width, &theme)
                    }
                    .into_any_element()
                }),
        )
        .children(compact_footer)
        .when(has_bands && !compact_band_key, |el| {
            el.child(super::frequency_band_key(ui_theme, text_scale))
        })
}

fn compact_x_axis_labels(
    y_title: &str,
    y_domain: (f64, f64),
    x_title: &str,
    log_x: bool,
    plot_width: f32,
    secondary: Option<(&str, (f64, f64), Option<f64>)>,
) -> (String, String, Option<String>) {
    let left = if y_title == "SPL (dB)" {
        format!("SPL {:.0},{:.0}dB", y_domain.0, y_domain.1)
    } else {
        format!("{y_title} {:.0},{:.0}", y_domain.0, y_domain.1)
    };
    let center = if log_x || x_title.contains("Hz") || x_title.is_empty() {
        if plot_width < 220.0 {
            "Hz".to_owned()
        } else {
            "Frequency (Hz)".to_owned()
        }
    } else {
        x_title.to_owned()
    };
    let right = secondary.map(|(title, domain, top_tick)| match title {
        "DI (dB)" => {
            let high = top_tick.unwrap_or_else(|| domain.1.min(15.0));
            format!("DI {:.0},{:.0}dB", domain.0, high)
        }
        "Phase (deg)" => format!("Phase {:.0},{:.0}°", domain.0, domain.1),
        other => format!("{other} {:.0},{:.0}", domain.0, domain.1),
    });
    (left, center, right)
}

fn add_lines<XS: Scale<f64, f64>, YS: Scale<f64, f64>>(
    mut area: Div,
    traces: &[&GenericTrace],
    xs: &XS,
    ys: &YS,
    ys2: &YS,
    has_secondary: bool,
) -> Div {
    for trace in traces {
        if trace.mode == TraceMode::None {
            continue;
        }
        let points: Vec<LinePoint> = trace
            .x
            .iter()
            .zip(&trace.y)
            .map(|(&x, &y)| LinePoint::new(x, y))
            .collect();
        if points.is_empty() {
            continue;
        }
        let mut config = LineConfig::new()
            .stroke_color(trace.color)
            .stroke_width(trace.stroke_width)
            .curve(CurveType::Linear);
        if let Some(dash) = dash_for(trace.dash.as_deref()) {
            config = config.dash_array(dash);
        }
        if matches!(trace.mode, TraceMode::Markers | TraceMode::LinesMarkers) {
            config = config
                .show_points(true)
                .point_radius((trace.marker_size / 2.0).max(1.5))
                .point_symbol(trace.marker_symbol.unwrap_or_default());
        }
        let scale_y: &YS = if trace.secondary_axis && has_secondary {
            ys2
        } else {
            ys
        };
        area = area.child(super::render_marked_line(xs, scale_y, &points, &config));
    }
    area
}

/// Formats a radial tick value without trailing zeros (`0.5`, `-30`).
fn format_radial_value(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "checked integral and bounded"
        )]
        let int = value as i64;
        format!("{int}")
    } else {
        format!("{value:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

/// Renders a generic polar chart: every scatterpolar trace, numeric or
/// categorical (spider). No trace-count cap.
pub fn render_generic_polar(
    plot: &PlotData,
    hidden: &HashSet<String>,
    chart_size: f32,
    ui_theme: &Theme,
    options: Option<&GraphDisplayOptions>,
) -> Div {
    // Category and radial labels scale with the chart so published
    // pictures (rendered large) keep readable text.
    let (text_scale, show_grid) = options.map_or((1.0, true), |o| (o.text_size.scale(), o.grid));
    let label_px = (chart_size * 0.028).clamp(15.0, 26.0) * text_scale;
    let radial_px = label_px * 0.78;
    let center = chart_size / 2.0;
    let outer = (chart_size / 2.0 - label_px * 3.4).max(40.0);
    let traces: Vec<&GenericTrace> = plot
        .traces
        .iter()
        .filter(|t| {
            t.visible
                && matches!(
                    t.kind,
                    TraceKind::ScatterPolar | TraceKind::ScatterPolarCategorical
                )
                && !hidden.contains(&t.name)
        })
        .collect();
    let categorical = traces
        .first()
        .is_some_and(|t| t.kind == TraceKind::ScatterPolarCategorical);
    let categories: Vec<String> = if categorical {
        traces.first().map_or_default(|t| t.categories.clone())
    } else {
        Vec::new()
    };
    let (r_min, r_max) = plot.layout.polar_radial_range.unwrap_or_else(|| {
        let mut lo = 0.0f64;
        let mut hi = 1.0f64;
        for t in &traces {
            for &v in &t.r {
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
        }
        if hi <= lo { (lo, lo + 1.0) } else { (lo, hi) }
    });
    type PolarSeries = (Vec<(f32, f32)>, gpui::Rgba, f32);
    let mut series: Vec<PolarSeries> = Vec::new();
    for trace in &traces {
        let pts: Vec<(f32, f32)> = if categorical {
            let n = categories.len().max(1) as f64;
            trace
                .r
                .iter()
                .enumerate()
                .filter(|(_, v)| v.is_finite())
                .map(|(i, &v)| {
                    let ang = (i as f64 / n) * std::f64::consts::TAU - std::f64::consts::FRAC_PI_2;
                    let radius = ((v - r_min) / (r_max - r_min)).clamp(0.0, 1.0) as f32 * outer;
                    (
                        center + radius * ang.cos() as f32,
                        center + radius * ang.sin() as f32,
                    )
                })
                .collect()
        } else {
            trace
                .polar_points()
                .iter()
                .map(|&(deg, v)| {
                    let ang = (deg - 90.0).to_radians();
                    let radius = ((v - r_min) / (r_max - r_min)).clamp(0.0, 1.0) as f32 * outer;
                    (
                        center + radius * ang.cos() as f32,
                        center + radius * ang.sin() as f32,
                    )
                })
                .collect()
        };
        if pts.len() >= 2 {
            series.push((pts, trace.color.to_rgba(), trace.stroke_width));
        }
    }
    let grid_radii: Vec<f32> = [0.25, 0.5, 0.75, 1.0]
        .into_iter()
        .filter(|_| show_grid)
        .map(|t| t * outer)
        .collect();
    let spokes: Vec<f64> = if !show_grid {
        Vec::new()
    } else if categorical && !categories.is_empty() {
        (0..categories.len())
            .map(|i| (i as f64 / categories.len() as f64) * std::f64::consts::TAU)
            .collect()
    } else {
        (0..12)
            .map(|i| f64::from(i) * 30.0_f64.to_radians())
            .collect()
    };
    // Radial scale: grid circles carry value labels along the top
    // spoke. Spiders use the grid fractions of their (usually
    // normalised) range; numeric radars get nice round steps.
    let radial_ticks: Vec<(f32, String)> = if categorical {
        [0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|&t| {
                let value = r_min + t * (r_max - r_min);
                #[expect(clippy::cast_possible_truncation, reason = "radius fits in f32")]
                let radius = (t * f64::from(outer)) as f32;
                (radius, format_radial_value(value))
            })
            .collect()
    } else {
        let span = r_max - r_min;
        let step = [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0]
            .into_iter()
            .find(|step| span / step <= 5.0)
            .unwrap_or(50.0);
        let mut ticks = Vec::new();
        let mut value = (r_min / step).ceil() * step;
        while value <= r_max + 1e-9 {
            if value > r_min {
                #[expect(clippy::cast_possible_truncation, reason = "radius fits in f32")]
                let radius = ((value - r_min) / span) as f32 * outer;
                ticks.push((radius, format_radial_value(value)));
            }
            value += step;
        }
        ticks
    };

    let polar_canvas = canvas(
        move |_b, _w, _c| (series.clone(), grid_radii.clone(), spokes.clone()),
        move |bounds, (series, radii, spokes), window, cx| {
            let theme = cx.theme();
            let grid = Hsla::from(theme.border);
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();
            for &r in &radii {
                let mut b = PathBuilder::stroke(px(1.0));
                for i in 0..=72 {
                    let a = (i as f32 / 72.0) * std::f32::consts::TAU;
                    let (x, y) = (ox + center + r * a.cos(), oy + center + r * a.sin());
                    if i == 0 {
                        b.move_to(point(px(x), px(y)));
                    } else {
                        b.line_to(point(px(x), px(y)));
                    }
                }
                if let Ok(p) = b.build() {
                    window.paint_path(p, grid);
                }
            }
            for &a in &spokes {
                let mut b = PathBuilder::stroke(px(1.0));
                b.move_to(point(px(ox + center), px(oy + center)));
                b.line_to(point(
                    px(ox + center + outer * a.cos() as f32),
                    px(oy + center + outer * a.sin() as f32),
                ));
                if let Ok(p) = b.build() {
                    window.paint_path(p, grid);
                }
            }
            for (pts, color, width) in &series {
                let mut b = PathBuilder::stroke(px(*width));
                for (i, &(x, y)) in pts.iter().enumerate() {
                    if i == 0 {
                        b.move_to(point(px(ox + x), px(oy + y)));
                    } else {
                        b.line_to(point(px(ox + x), px(oy + y)));
                    }
                }
                if let Some(&(x, y)) = pts.first() {
                    b.line_to(point(px(ox + x), px(oy + y)));
                }
                if let Ok(p) = b.build() {
                    window.paint_path(p, *color);
                }
            }
        },
    )
    .w(px(chart_size))
    .h(px(chart_size));

    let label_cfg = GlyphTextConfig::horizontal(label_px, Hsla::from(ui_theme.text_primary));
    let radial_cfg = GlyphTextConfig::horizontal(radial_px, Hsla::from(ui_theme.text_secondary));
    // Glyph advance is roughly half the font size; centre each label
    // on its spoke point with that estimate.
    let centred = |text: &str, x: f32, y: f32, font: f32| {
        #[expect(clippy::cast_precision_loss, reason = "label length fits in f32")]
        let est_width = text.chars().count() as f32 * font * 0.52;
        (x - est_width / 2.0, y - font * 0.55)
    };
    let mut label_divs: Vec<Div> = if categorical {
        categories
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let ang = (i as f64 / categories.len().max(1) as f64) * std::f64::consts::TAU
                    - std::f64::consts::FRAC_PI_2;
                let r = outer + label_px * 1.1;
                let (left, top) = centred(
                    label,
                    center + r * ang.cos() as f32,
                    center + r * ang.sin() as f32,
                    label_px,
                );
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .child(render_glyph_text(label, &label_cfg))
            })
            .collect()
    } else {
        (0..12)
            .map(|i| {
                let deg = f64::from(i) * 30.0;
                let ang = (deg - 90.0).to_radians();
                let r = outer + label_px * 0.9;
                let shown = if deg <= 180.0 {
                    deg as i32
                } else {
                    deg as i32 - 360
                };
                let text = format!("{shown}°");
                let (left, top) = centred(
                    &text,
                    center + r * ang.cos() as f32,
                    center + r * ang.sin() as f32,
                    label_px,
                );
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .child(render_glyph_text(&text, &label_cfg))
            })
            .collect()
    };
    // Radial scale labels along the top spoke, right of the line.
    for (radius, text) in &radial_ticks {
        label_divs.push(
            div()
                .absolute()
                .left(px(center + radial_px * 0.35))
                .top(px(center - radius - radial_px * 0.55))
                .child(render_glyph_text(text, &radial_cfg)),
        );
    }
    let labels = div().absolute().inset_0().children(label_divs);

    div()
        .relative()
        .w(px(chart_size))
        .h(px(chart_size))
        .child(polar_canvas)
        .child(labels)
}

type BatchedBarSeries = (gpui::Rgba, Vec<[f32; 4]>);

struct BarLayout<'a> {
    categories: Vec<&'a str>,
    cat_index: HashMap<&'a str, usize>,
    slot: f32,
    batches: Arc<[BatchedBarSeries]>,
}

fn bar_y_domain(bar_traces: &[&GenericTrace], y_range: Option<(f64, f64)>) -> (f64, f64) {
    let (mut y_min, mut y_max) = (0.0f64, 1.0f64);
    for trace in bar_traces {
        for &v in &trace.y {
            if v.is_finite() {
                y_min = y_min.min(v);
                y_max = y_max.max(v);
            }
        }
    }
    if let Some((a, b)) = y_range {
        y_min = a;
        y_max = b;
    }
    if y_max <= y_min {
        y_max = y_min + 1.0;
    }
    (y_min, y_max)
}

/// Build deduplicated categories, an O(1) category index map, and per-series
/// batched bar rectangles in O(S * C) time instead of O(S * C^2).
fn build_bar_layout<'a>(
    bar_traces: &[&'a GenericTrace],
    (y_min, y_max): (f64, f64),
    chart_width: f32,
    chart_height: f32,
) -> BarLayout<'a> {
    let mut categories: Vec<&'a str> = Vec::new();
    let mut cat_index: HashMap<&'a str, usize> = HashMap::new();
    for trace in bar_traces {
        for cat in &trace.categories {
            let key = cat.as_str();
            if !cat_index.contains_key(key) {
                let idx = categories.len();
                cat_index.insert(key, idx);
                categories.push(key);
            }
        }
    }
    if categories.is_empty() {
        categories.push("");
        cat_index.insert("", 0);
    }

    let slot = chart_width / categories.len() as f32;
    let series_n = bar_traces.len().max(1) as f32;
    let bar_w = (slot * 0.8 / series_n).max(1.0);
    let draw_w = bar_w * 0.9;
    let y0 = ((y_max - 0.0) / (y_max - y_min)) as f32 * chart_height;

    let mut seen_in_trace = vec![false; categories.len()];
    let mut batches: Vec<BatchedBarSeries> = Vec::with_capacity(bar_traces.len());
    for (si, trace) in bar_traces.iter().enumerate() {
        seen_in_trace.fill(false);
        let mut rects: Vec<[f32; 4]> =
            Vec::with_capacity(trace.categories.len().min(categories.len()));
        for (cat, &v) in trace.categories.iter().zip(&trace.y) {
            let Some(&ci) = cat_index.get(cat.as_str()) else {
                continue;
            };
            // Match `position()` first-occurrence semantics if a trace repeats a category.
            if seen_in_trace[ci] {
                continue;
            }
            seen_in_trace[ci] = true;
            if !v.is_finite() {
                continue;
            }
            let x = ci as f32 * slot + slot * 0.1 + si as f32 * bar_w;
            let y1 = ((y_max - v) / (y_max - y_min)) as f32 * chart_height;
            rects.push([x, y0.min(y1), draw_w, (y0 - y1).abs().max(1.0)]);
        }
        if !rects.is_empty() {
            batches.push((trace.color.to_rgba(), rects));
        }
    }

    BarLayout {
        categories,
        cat_index,
        slot,
        batches: Arc::from(batches),
    }
}

/// Renders grouped categorical bars with optional scatter overlays.
///
/// Categories are the union of bar-trace categories in payload order;
/// each bar trace is one series. Scatter traces (e.g. in `filters_eq`)
/// are drawn as lines over the category index axis.
pub fn render_generic_bars(
    plot: &PlotData,
    hidden: &HashSet<String>,
    chart_width: f32,
    chart_height: f32,
    ui_theme: &Theme,
    show_grid: bool,
) -> Div {
    let view = PlotView::from_plot(plot);
    render_generic_bars_view(
        &view,
        hidden,
        chart_width,
        chart_height,
        ui_theme,
        show_grid,
    )
}

fn render_generic_bars_view(
    plot: &PlotView<'_>,
    hidden: &HashSet<String>,
    chart_width: f32,
    chart_height: f32,
    ui_theme: &Theme,
    show_grid: bool,
) -> Div {
    let theme = ChartTheme::from_theme(ui_theme);
    let scale = (chart_width / 800.0).clamp(0.7, 1.2);
    let label_size = (10.0 * scale).round();
    let title_size = (12.0 * scale).round();
    let tick_size = (6.0 * scale).round().max(4.0);
    let bar_traces: Vec<&GenericTrace> = plot
        .traces
        .iter()
        .copied()
        .filter(|t| t.visible && t.kind == TraceKind::Bar && !hidden.contains(&t.name))
        .collect();
    let (y_min, y_max) = bar_y_domain(&bar_traces, plot.y_axis.range);
    let y_step = nice_step(y_max - y_min);
    let y_title = if plot.y_title().is_empty() {
        "Value"
    } else {
        plot.y_title()
    };
    let y_axis_config = AxisConfig::left()
        .with_tick_values(ticks((y_min, y_max), y_step))
        .with_formatter(formatter_for((y_min, y_max)))
        .with_title(y_title)
        .with_label_font_size(label_size)
        .with_title_font_size(title_size)
        .with_title_padding(super::AXIS_TITLE_PADDING)
        .with_tick_size(tick_size);
    let axis_w = compact_axis_width(&y_axis_config);
    let chart_width = (chart_width - axis_w).max(1.0);
    let BarLayout {
        categories,
        cat_index,
        slot,
        batches,
    } = build_bar_layout(&bar_traces, (y_min, y_max), chart_width, chart_height);

    let bar_canvas = canvas(
        move |_b, _w, _c| Arc::clone(&batches),
        move |bounds, batches, window, _cx| {
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();
            // One filled PathBuilder per bar series instead of one per bar.
            for (color, rects) in batches.iter() {
                let mut b = PathBuilder::fill();
                for &[x, y, w, h] in rects {
                    b.move_to(point(px(ox + x), px(oy + y)));
                    b.line_to(point(px(ox + x + w), px(oy + y)));
                    b.line_to(point(px(ox + x + w), px(oy + y + h)));
                    b.line_to(point(px(ox + x), px(oy + y + h)));
                    b.close();
                }
                if let Ok(p) = b.build() {
                    window.paint_path(p, *color);
                }
            }
        },
    )
    .absolute()
    .inset_0();

    let xs = LinearScale::new()
        .domain(0.0, categories.len() as f64)
        .range(0.0, f64::from(chart_width));
    let ys = LinearScale::new()
        .domain(y_min, y_max)
        .range(f64::from(chart_height), 0.0);
    let mut area = div()
        .w(px(chart_width))
        .h(px(chart_height))
        .relative()
        .bg(ui_theme.surface)
        .when(show_grid, |el| {
            el.child(render_grid(
                &xs,
                &ys,
                &GridConfig::with_lines(),
                chart_width,
                chart_height,
                &theme,
            ))
        })
        .child(bar_canvas);
    // Scatter overlays (filters_eq combines bars and lines).
    for trace in plot
        .traces
        .iter()
        .copied()
        .filter(|t| t.visible && t.kind == TraceKind::Scatter && !hidden.contains(&t.name))
    {
        let points: Vec<LinePoint> = if trace.categories.is_empty() {
            trace
                .points()
                .iter()
                .map(|&(x, y)| LinePoint::new(x, y))
                .collect()
        } else {
            trace
                .categories
                .iter()
                .zip(&trace.y)
                .filter_map(|(cat, &y)| {
                    cat_index
                        .get(cat.as_str())
                        .map(|&i| LinePoint::new(i as f64 + 0.5, y))
                })
                .collect()
        };
        if points.is_empty() {
            continue;
        }
        let mut config = LineConfig::new()
            .stroke_color(trace.color)
            .stroke_width(trace.stroke_width)
            .curve(CurveType::Linear);
        if let Some(dash) = dash_for(trace.dash.as_deref()) {
            config = config.dash_array(dash);
        }
        area = area.child(render_line(&xs, &ys, &points, &config));
    }

    let label_stride = ((label_size * 3.0 / slot).ceil() as usize).max(1);
    let x_title = plot.x_title();
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_start()
                .child(render_compact_axis(
                    &ys,
                    &y_axis_config,
                    chart_height,
                    axis_w,
                    &theme,
                ))
                .child(area),
        )
        // Category labels sit in slots of the same width as the bar
        // slots above, offset by the y-axis width, so each label stays
        // centred under its bar group.
        .child(
            div()
                .flex()
                .child(div().w(px(axis_w)).flex_none())
                .child(div().flex().children(categories.iter().enumerate().map(
                    |(index, &cat)| {
                        div()
                            .w(px(slot))
                            .flex_none()
                            .text_center()
                            .text_size(px(label_size))
                            .text_color(ui_theme.text_secondary)
                            .children(index.is_multiple_of(label_stride).then(|| cat.to_owned()))
                    },
                ))),
        )
        .when(!x_title.is_empty(), |el| {
            el.child(
                div()
                    .w(px(chart_width + axis_w))
                    .text_center()
                    .text_size(px(title_size))
                    .text_color(ui_theme.text_secondary)
                    .child(x_title.to_owned()),
            )
        })
}

fn subplot_view(plot: &PlotData, index: usize) -> Option<PlotView<'_>> {
    let cell = plot.layout.subplots.get(index)?;
    let traces: Vec<&GenericTrace> = plot
        .traces
        .iter()
        .filter(|trace| trace.subplot == index)
        .collect();
    (!traces.is_empty()).then(|| PlotView::from_subplot(traces, cell))
}

fn render_subplot_view(
    plot: &PlotView<'_>,
    def: &GraphDef,
    hidden: &HashSet<String>,
    (width, height): (f32, f32),
    theme: &Theme,
    options: &GraphDisplayOptions,
) -> Div {
    if plot
        .traces
        .iter()
        .any(|trace| trace.visible && trace.kind == TraceKind::Bar)
    {
        render_generic_bars_view(plot, hidden, width, height, theme, options.grid)
    } else {
        frequency_chart_impl(
            plot,
            def,
            hidden,
            (width, height),
            theme,
            options,
            (None, None),
            false,
            false,
            false,
        )
    }
}

pub(crate) fn render_generic_subplot(
    plot: &PlotData,
    index: usize,
    def: &GraphDef,
    hidden: &HashSet<String>,
    dimensions: (f32, f32),
    theme: &Theme,
    options: &GraphDisplayOptions,
) -> Div {
    subplot_view(plot, index).map_or_else(
        || div().child("No data is available for this panel."),
        |cell| render_subplot_view(&cell, def, hidden, dimensions, theme, options),
    )
}

/// Renders a `make_subplots` figure: one mini chart per subplot cell.
///
/// Each cell reuses the frequency-chart or bar renderer with the
/// cell's own axes, positioned by the cell's paper domain. This draws
/// the combined `filters_auto_eq` sheet (8x2 cells of PEQ details,
/// spin curves, per-curve regressions and error histograms).
pub fn render_generic_subplots(
    plot: &PlotData,
    def: &GraphDef,
    hidden: &HashSet<String>,
    chart_width: f32,
    chart_height: f32,
    ui_theme: &Theme,
    options: &GraphDisplayOptions,
) -> Div {
    let theme = ChartTheme::from_theme(ui_theme);
    let title_size = (chart_width / 800.0).clamp(0.7, 1.2) * 10.0;
    let mut container = div().relative().w(px(chart_width)).h(px(chart_height));

    // Bucket borrowed trace refs by subplot index in one O(T) pass (zero PlotData clones).
    let mut buckets: Vec<Vec<&GenericTrace>> = vec![Vec::new(); plot.layout.subplots.len()];
    for trace in &plot.traces {
        if let Some(bucket) = buckets.get_mut(trace.subplot) {
            bucket.push(trace);
        }
    }

    for (cell, cell_traces) in plot.layout.subplots.iter().zip(buckets) {
        if cell_traces.is_empty() {
            continue;
        }
        let cell_view = PlotView::from_subplot(cell_traces, cell);
        let left = cell.x_domain.0 as f32 * chart_width;
        let top = (1.0 - cell.y_domain.1) as f32 * chart_height;
        let width = ((cell.x_domain.1 - cell.x_domain.0) as f32 * chart_width).max(40.0);
        let height = ((cell.y_domain.1 - cell.y_domain.0) as f32 * chart_height).max(40.0);
        let title_h = if cell.title.is_some() { 15.0 } else { 0.0 };
        let chart = render_subplot_view(
            &cell_view,
            def,
            hidden,
            (width, (height - title_h).max(30.0)),
            ui_theme,
            options,
        );
        let mut cell_div = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col();
        if let Some(title) = &cell.title {
            cell_div = cell_div.child(
                div()
                    .pl(px(16.0))
                    .text_size(px(title_size))
                    .text_color(theme.label_color)
                    .child(title.clone()),
            );
        }
        container = container.child(cell_div.child(chart));
    }
    container
}

/// Clips a pixel-space polygon to the chart rectangle
/// (`0..=width`, `0..=height`) with Sutherland–Hodgman clipping.
///
/// Fill polygons are built from data coordinates that can exceed the
/// axis domain (frequencies above 20 kHz, band edges beyond the y
/// range); without clipping they paint outside the plot area.
fn clip_poly_to_rect(poly: &[(f32, f32)], width: f32, height: f32) -> Vec<(f32, f32)> {
    // One clip edge: (point inside test, intersection with the edge).
    fn clip_edge(
        poly: &[(f32, f32)],
        inside: impl Fn((f32, f32)) -> bool,
        intersect: impl Fn((f32, f32), (f32, f32)) -> (f32, f32),
    ) -> Vec<(f32, f32)> {
        let mut out = Vec::with_capacity(poly.len());
        for (index, &current) in poly.iter().enumerate() {
            let previous = poly[(index + poly.len() - 1) % poly.len()];
            let (current_in, previous_in) = (inside(current), inside(previous));
            if current_in {
                if !previous_in {
                    out.push(intersect(previous, current));
                }
                out.push(current);
            } else if previous_in {
                out.push(intersect(previous, current));
            }
        }
        out
    }
    // Intersection factor along `a -> b` for one coordinate; the caller
    // only invokes this when the segment crosses the edge, so the
    // denominator is non-zero.
    fn cross(a: (f32, f32), b: (f32, f32), edge: f32, horizontal: bool) -> (f32, f32) {
        let (a_edge, b_edge) = if horizontal { (a.1, b.1) } else { (a.0, b.0) };
        let t = (edge - a_edge) / (b_edge - a_edge);
        (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
    }
    let mut clipped = poly.to_vec();
    clipped = clip_edge(&clipped, |p| p.0 >= 0.0, |a, b| cross(a, b, 0.0, false));
    clipped = clip_edge(&clipped, |p| p.0 <= width, |a, b| cross(a, b, width, false));
    clipped = clip_edge(&clipped, |p| p.1 >= 0.0, |a, b| cross(a, b, 0.0, true));
    clipped = clip_edge(
        &clipped,
        |p| p.1 <= height,
        |a, b| cross(a, b, height, true),
    );
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_ticks_fit_wide_and_narrow_ranges_at_phone_height() {
        let (height, label_size) = (100.0, 14.0);
        for domain in [(-2100.0, 90.0), (21.0, 48.0)] {
            let span = domain.1 - domain.0;
            let labels = ticks(domain, phase_tick_step(span, height, label_size));
            assert!(labels.len() >= 2, "{domain:?}: {labels:?}");
            assert!(labels.windows(2).all(|pair| {
                (pair[1] - pair[0]) * f64::from(height) / span >= 2.0 * f64::from(label_size)
            }));
        }
        let wrapped = ticks((-180.0, 180.0), phase_tick_step(360.0, 150.0, 7.0));
        assert_eq!(wrapped, [-180.0, -90.0, 0.0, 90.0, 180.0]);
    }

    #[test]
    fn frequency_tick_labels_cover_small_difference_ranges() {
        assert_eq!(
            ticks((-2.0, 2.0), frequency_y_step(4.0, 0.0)),
            [-2.0, -1.0, 0.0, 1.0, 2.0]
        );
        assert_eq!(frequency_y_step(50.0, 0.0), 5.0);
        assert_eq!(frequency_y_step(50.0, 10.0), 10.0);
    }

    #[test]
    fn clip_keeps_polygon_inside_the_chart() {
        let poly = vec![(10.0, 10.0), (90.0, 10.0), (90.0, 90.0), (10.0, 90.0)];
        assert_eq!(clip_poly_to_rect(&poly, 100.0, 100.0), poly);
    }

    #[test]
    fn clip_cuts_band_polygon_at_the_chart_edges() {
        // ±dB zone built from out-of-domain points: wider than the
        // chart on both sides and taller than the y range at the top.
        let poly = vec![(-20.0, -10.0), (120.0, -30.0), (120.0, 60.0), (-20.0, 60.0)];
        let clipped = clip_poly_to_rect(&poly, 100.0, 50.0);
        assert!(clipped.len() >= 3);
        assert!(
            clipped
                .iter()
                .all(|&(x, y)| (0.0..=100.0).contains(&x) && (0.0..=50.0).contains(&y)),
            "clipped polygon escapes the chart: {clipped:?}"
        );
    }

    #[test]
    fn clip_drops_polygon_fully_outside() {
        let poly = vec![(200.0, 10.0), (300.0, 10.0), (300.0, 90.0)];
        assert!(clip_poly_to_rect(&poly, 100.0, 100.0).len() < 3);
    }

    #[test]
    fn small_chart_footer_formats_three_aligned_items() {
        assert!(is_small_graph(305.0));
        assert!(is_small_graph(549.0));
        assert!(!is_small_graph(550.0));
        assert!(hide_vertical_axis_titles(390.0));
        assert!(hide_vertical_axis_titles(449.0));
        assert!(!hide_vertical_axis_titles(450.0));
        assert!(!hide_vertical_axis_titles(520.0));
        assert!(is_very_small_graph(305.0));
        assert!(is_very_small_graph(359.0));
        assert!(!is_very_small_graph(360.0));
        assert_eq!(small_graph_side_margin(320.0), VERY_SMALL_GRAPH_SIDE_MARGIN);
        assert_eq!(small_graph_side_margin(360.0), VERY_SMALL_GRAPH_SIDE_MARGIN);
        assert_eq!(small_graph_side_margin(390.0), SMALL_GRAPH_SIDE_MARGIN);
        let with_title = AxisConfig::left()
            .with_tick_values(vec![-45.0, 5.0])
            .with_label_font_size(11.0)
            .with_title_font_size(12.0)
            .with_title_padding(super::super::AXIS_TITLE_PADDING)
            .with_title("SPL (dB)");
        let without_title = AxisConfig::left()
            .with_tick_values(vec![-45.0, 5.0])
            .with_label_font_size(11.0)
            .with_title_font_size(12.0)
            .with_title_padding(super::super::AXIS_TITLE_PADDING)
            .with_title("");
        assert_eq!(
            compact_axis_width(&with_title) - compact_axis_width(&without_title),
            12.0 + super::super::AXIS_TITLE_PADDING
        );
        assert_eq!(
            compact_x_axis_labels(
                "SPL (dB)",
                (-45.0, 5.0),
                "Frequency (Hz)",
                true,
                320.0,
                Some(("DI (dB)", (-5.0, 45.0), Some(15.0))),
            ),
            (
                "SPL -45,5dB".to_owned(),
                "Frequency (Hz)".to_owned(),
                Some("DI -5,15dB".to_owned()),
            )
        );
        assert_eq!(
            compact_x_axis_labels(
                "SPL (dB)",
                (-45.0, 5.0),
                "Frequency (Hz)",
                true,
                320.0,
                None
            ),
            ("SPL -45,5dB".to_owned(), "Frequency (Hz)".to_owned(), None)
        );
        assert_eq!(
            compact_x_axis_labels(
                "SPL (dB)",
                (-45.0, 5.0),
                "Frequency (Hz)",
                true,
                180.0,
                None
            ),
            ("SPL -45,5dB".to_owned(), "Hz".to_owned(), None)
        );
    }

    #[test]
    fn bar_layout_indexes_categories_and_batches_by_series() {
        let mut s1 = GenericTrace::new(TraceKind::Bar, "A");
        s1.categories = vec!["C1".into(), "C2".into(), "C1".into()];
        s1.y = vec![2.0, 4.0, 99.0];

        let mut s2 = GenericTrace::new(TraceKind::Bar, "B");
        s2.categories = vec!["C2".into(), "C3".into()];
        s2.y = vec![1.0, 3.0];

        let traces = [&s1, &s2];
        let domain = bar_y_domain(&traces, None);
        let layout = build_bar_layout(&traces, domain, 300.0, 100.0);
        assert_eq!(layout.categories, vec!["C1", "C2", "C3"]);
        assert_eq!(layout.cat_index.get("C1"), Some(&0));
        assert_eq!(layout.cat_index.get("C2"), Some(&1));
        assert_eq!(layout.cat_index.get("C3"), Some(&2));
        // Batched into one entry per series; duplicate C1 in s1 keeps only first occurrence.
        assert_eq!(layout.batches.len(), 2);
        assert_eq!(layout.batches[0].1.len(), 2);
        assert_eq!(layout.batches[1].1.len(), 2);
    }
}
