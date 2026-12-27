use d3rs::axis::AxisConfig;
use d3rs::color::D3Color;
use d3rs::scale::Scale;
use d3rs::shape::{
    LineConfig, LinePoint, PathCommand, StrokeDashArray, Symbol, SymbolType, render_line,
};
use gpui::prelude::IntoElement;
use gpui::{
    BorderStyle, Bounds, Corners, Div, Edges, InteractiveElement, PaintQuad, ParentElement,
    PathBuilder, Rgba, Role, Stateful, StatefulInteractiveElement, Styled, canvas, div, px,
    transparent_black,
};
use gpui_ui_kit::theme::Theme;
use std::collections::HashSet;

use super::types::{
    Annotation, AxisLayout, BrushOverlay, GenericTrace, GraphDef, GraphDisplayOptions,
    GraphRenderer, PlotCurve, PlotData, PlotLayout, PlotTextSize, SecondaryAxisConfig,
    SplRangeOption, TraceFill, TraceKind, TraceMode,
};

mod callouts;
pub mod generic;
pub(crate) mod legend;
pub(crate) mod plot_text;
pub(crate) mod raster_cache;

pub(crate) fn curve_color(
    color: D3Color,
    palette: crate::types::GraphPalette,
    theme: &Theme,
) -> D3Color {
    if palette != crate::types::GraphPalette::Default
        || theme.variant != gpui_ui_kit::theme::ThemeVariant::Dark
    {
        return color;
    }
    let luminance = |color: gpui::Rgba| {
        let linear = |value: f32| {
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let minimum = 3.0 * (luminance(theme.surface) + 0.05) - 0.05;
    let mut candidate = color.to_rgba();
    while luminance(candidate) < minimum && candidate.r.min(candidate.g).min(candidate.b) < 0.98 {
        candidate.r += (1.0 - candidate.r) * 0.24;
        candidate.g += (1.0 - candidate.g) * 0.24;
        candidate.b += (1.0 - candidate.b) * 0.24;
    }
    D3Color::from_rgba(candidate)
}

pub(crate) fn adapt_plot_colors(
    plot: &mut crate::types::PlotData,
    palette: crate::types::GraphPalette,
    theme: &Theme,
) {
    for trace in &mut plot.traces {
        if trace.mode != crate::types::TraceMode::None && trace.fill.is_none() {
            trace.color = curve_color(trace.color, palette, theme);
        }
    }
}

/// Leaves roughly two dozen symbols across a typical frequency plot.
/// Selection happens in screen space so linear and log grids behave alike.
const MARKER_SPACING_PX: f64 = spinorama_dsp::plot_style::MARKER_SPACING_PX;

fn marker_points<XS: Scale<f64, f64>>(xs: &XS, points: &[LinePoint]) -> Vec<LinePoint> {
    let (a, b) = xs.range();
    let mut last = None;
    points
        .iter()
        .copied()
        .filter(|point| {
            let x = xs.scale(point.x);
            if !x.is_finite() || !point.y.is_finite() || x < a.min(b) || x > a.max(b) {
                return false;
            }
            if last.is_some_and(|previous: f64| (x - previous).abs() < MARKER_SPACING_PX) {
                return false;
            }
            last = Some(x);
            true
        })
        .collect()
}

/// Projects sparse marker points into normalized `(0..=1, 0..=1)` plot
/// coordinates matching `d3rs::shape::render_line`'s y-axis convention,
/// dropping markers outside the visible plot region.
fn normalized_marker_positions<XS, YS>(xs: &XS, ys: &YS, markers: &[LinePoint]) -> Vec<(f32, f32)>
where
    XS: Scale<f64, f64>,
    YS: Scale<f64, f64>,
{
    let (x_min, x_max) = xs.range();
    let (y_min, y_max) = ys.range();
    let x_range_span = x_max - x_min;
    let y_range_span = y_max - y_min;

    markers
        .iter()
        .filter_map(|point| {
            let x_range = xs.scale(point.x);
            let x_rel = if x_range_span == 0.0 {
                0.5_f32
            } else {
                ((x_range - x_min) / x_range_span) as f32
            };
            let y_range = ys.scale(point.y);
            let y_rel = if y_range_span == 0.0 {
                0.5_f32
            } else if y_min > y_max {
                ((y_range - y_max) / (y_min - y_max)) as f32
            } else {
                ((y_range - y_min) / y_range_span) as f32
            };
            ((0.0..=1.0).contains(&x_rel) && (0.0..=1.0).contains(&y_rel)).then_some((x_rel, y_rel))
        })
        .collect()
}

/// Renders all measurement markers for a curve in a single batched GPUI
/// `canvas` element (instead of spawning one `render_line` element per marker).
fn render_batched_markers(rel_points: Vec<(f32, f32)>, config: &LineConfig) -> impl IntoElement {
    let point_symbol = config.point_symbol;
    let point_radius = config.point_radius * crate::utils::markers::scale(point_symbol) as f32;
    let point_fill = config
        .point_fill_color
        .as_ref()
        .unwrap_or(&config.stroke_color)
        .to_rgba();
    let color_with_opacity = Rgba {
        r: point_fill.r,
        g: point_fill.g,
        b: point_fill.b,
        a: point_fill.a * config.opacity,
    };

    canvas(
        move |_bounds, _window, _cx| (),
        move |bounds, (), window, _cx| {
            let width: f32 = bounds.size.width.into();
            let height: f32 = bounds.size.height.into();
            let origin_x: f32 = bounds.origin.x.into();
            let origin_y: f32 = bounds.origin.y.into();

            if point_symbol == SymbolType::Circle {
                let diameter = px(point_radius * 2.0);
                let radii = Corners::all(px(point_radius));
                for &(x_rel, y_rel) in &rel_points {
                    let px_x = origin_x + x_rel * width;
                    let px_y = origin_y + y_rel * height;
                    window.paint_quad(PaintQuad {
                        bounds: Bounds {
                            origin: gpui::point(px(px_x - point_radius), px(px_y - point_radius)),
                            size: gpui::size(diameter, diameter),
                        },
                        corner_radii: radii,
                        background: color_with_opacity.into(),
                        border_widths: Edges::default(),
                        border_color: transparent_black(),
                        border_style: BorderStyle::default(),
                    });
                }
            } else {
                let size = f64::from(point_radius) * 2.0;
                let symbol = Symbol::new(point_symbol, size * size);
                let mut builder = PathBuilder::fill();
                let mut any = false;
                for &(x_rel, y_rel) in &rel_points {
                    let cx = f64::from(origin_x + x_rel * width);
                    let cy = f64::from(origin_y + y_rel * height);
                    for cmd in symbol.generate_at(cx, cy).commands() {
                        match *cmd {
                            PathCommand::MoveTo { x, y } => {
                                builder.move_to(gpui::point(px(x as f32), px(y as f32)));
                                any = true;
                            }
                            PathCommand::LineTo { x, y } => {
                                builder.line_to(gpui::point(px(x as f32), px(y as f32)));
                            }
                            PathCommand::ClosePath => builder.close(),
                            _ => {}
                        }
                    }
                }
                if any && let Ok(path) = builder.build() {
                    window.paint_path(path, color_with_opacity);
                }
            }
        },
    )
    .size_full()
    .absolute()
    .inset_0()
}

/// Draws the complete curve and a sparse batched overlay of measurement symbols.
fn render_marked_line<XS, YS>(xs: &XS, ys: &YS, points: &[LinePoint], config: &LineConfig) -> Div
where
    XS: Scale<f64, f64>,
    YS: Scale<f64, f64>,
{
    let line = config.clone().show_points(false);
    let runs = points.split(|point| !point.x.is_finite() || !point.y.is_finite());
    let mut layer = div().absolute().inset_0().children(
        runs.filter(|run| !run.is_empty())
            .map(|run| render_line(xs, ys, run, &line)),
    );
    if config.show_points {
        let markers = marker_points(xs, points);
        let rel_points = normalized_marker_positions(xs, ys, &markers);
        if !rel_points.is_empty() {
            layer = layer.child(render_batched_markers(rel_points, config));
        }
    }
    layer
}

/// Padding between a vertical axis title and its tick values.
///
/// Kept small so the SPL/DI titles sit close to the values on both the
/// left and right axes; used by every axis config (and the matching
/// margin computations) so widths stay consistent.
pub(crate) const AXIS_TITLE_PADDING: f32 = 2.0;
// Leave room for the final frequency label when the plot has no right axis.
const SINGLE_AXIS_PADDING: f32 = 10.0;
pub(crate) use generic::{
    FrequencyCursor, FrequencyDomains, frequency_domains, interactive_frequency_axis_height,
    primary_frequency_title, render_frequency_chart, secondary_frequency_title,
};
pub use generic::{
    render_generic_bars, render_generic_freq_chart, render_generic_polar, render_generic_subplots,
};

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreqSplPlotMargins {
    pub left_axis_width: f32,
    pub right_axis_width: f32,
}

fn freq_spl_plot_axis_sizes(chart_width: f32, text_scale: f32) -> (f32, f32, f32) {
    let scale = (chart_width / 800.0).clamp(0.7, 1.2);
    let label_size = (10.0 * scale).round() * text_scale;
    let title_size = (12.0 * scale).round() * text_scale;
    let tick_size = (6.0 * scale).round().max(4.0);

    (label_size, title_size, tick_size)
}

fn freq_spl_bottom_axis(chart_width: f32, text_scale: f32) -> AxisConfig {
    let (label_size, title_size, tick_size) = freq_spl_plot_axis_sizes(chart_width, text_scale);
    AxisConfig::bottom()
        .with_ticks_inside(true)
        .with_formatter(|f| {
            if f >= 1000.0 {
                format!("{:.0}k", f / 1000.0)
            } else {
                format!("{f:.0}")
            }
        })
        .with_title("Frequency (Hz)")
        .with_label_font_size(label_size)
        .with_title_font_size(title_size)
        .with_tick_size(tick_size)
}

pub(crate) fn freq_spl_bottom_axis_height(chart_width: f32, text_scale: f32) -> f32 {
    freq_spl_bottom_axis(chart_width, text_scale).total_size()
}

#[cfg(test)]
pub fn freq_spl_plot_margins(
    chart_width: f32,
    has_secondary_axis: bool,
    text_scale: f32,
) -> FreqSplPlotMargins {
    let (label_size, title_size, tick_size) = freq_spl_plot_axis_sizes(chart_width, text_scale);
    let left_axis_width = AxisConfig::left()
        .with_title("SPL (dB)")
        .with_label_font_size(label_size)
        .with_title_font_size(title_size)
        .with_tick_size(tick_size)
        .with_title_padding(AXIS_TITLE_PADDING)
        .total_size();
    // Always reserve the secondary (DI) axis width, even on charts
    // without one, so every SPL-vs-frequency graph has the same plot
    // width and graphs line up when compared side by side.
    let _ = has_secondary_axis;
    let right_axis_width = AxisConfig::right()
        .with_title("DI (dB)")
        .with_label_font_size(label_size)
        .with_title_font_size(title_size)
        .with_tick_size(tick_size)
        .with_title_padding(AXIS_TITLE_PADDING)
        .total_size();

    FreqSplPlotMargins {
        left_axis_width,
        right_axis_width,
    }
}

/// Width of the plot area itself: `total_width` minus both Y axes.
///
/// Callers pass the total available width; the axes live inside it.
/// Using the total as the plot width instead makes the chart row wider
/// than its container, and flex shrink then scales the chart row and
/// the bottom-axis row by different factors, drifting the frequency
/// labels away from the grid lines and curves.
#[cfg(test)]
pub(crate) fn plot_area_width(total_width: f32, margins: &FreqSplPlotMargins) -> f32 {
    (total_width - margins.left_axis_width - margins.right_axis_width).max(1.0)
}

fn frequency_band(
    index: usize,
    (low, high): (f64, f64),
    domain: (f64, f64),
    side: Option<&str>,
    x_to_px: impl Fn(f64) -> f32,
) -> Option<Stateful<Div>> {
    let visible_low = low.max(domain.0);
    let visible_high = high.min(domain.1);
    if visible_low >= visible_high {
        return None;
    }
    let left = x_to_px(visible_low);
    let right = x_to_px(visible_high);
    let prefix = side.map_or_else(String::new, |side| format!("{side} · "));
    Some(
        div()
            .id(("frequency-unmeasured", index))
            .debug_selector(move || format!("frequency-unmeasured-{index}"))
            .role(Role::Group)
            .aria_label(format!(
                "{prefix}Outside valid frequency range, {low} to {high} Hz"
            ))
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(left))
            .w(px(right - left))
            // Match the published light-green fill at 30% opacity.
            .bg(gpui::rgba(0x90ee904d)),
    )
}

pub(crate) fn frequency_band_key_height(text_scale: f32) -> f32 {
    (11.0 * text_scale * 1.25).ceil()
}

fn frequency_band_key(theme: &Theme, text_scale: f32) -> Div {
    let height = px(frequency_band_key_height(text_scale));
    div()
        .flex_none()
        .h(height)
        .text_size(px(11.0 * text_scale))
        .line_height(height)
        .text_color(theme.text_secondary)
        .child("Shading lies outside the valid range.")
}

/// Renders a reusable frequency/SPL plot with optional secondary Y-axis
///
/// This is the common chart used for CEA2034, horizontal SPL, and vertical SPL plots.
/// All use a log frequency X-axis and linear SPL Y-axis.
///
/// `chart_width` is the total width including the left (and optional
/// right) Y axis; the plot area is what remains after subtracting them,
/// so the bottom axis, grid, and curves share one coordinate system.
#[allow(
    clippy::too_many_arguments,
    reason = "chart dimensions, domains and overlays are all required"
)]
pub fn render_freq_spl_plot(
    curves: Vec<PlotCurve>,
    annotations: &[Annotation],
    unmeasured: &[(f64, f64)],
    freq_domain: (f64, f64),
    spl_domain: (f64, f64),
    grid_tickvals: Option<&(Vec<f64>, Vec<f64>)>,
    secondary_axis: Option<SecondaryAxisConfig>,
    chart_width: f32,
    chart_height: f32,
    brush_overlay: Option<BrushOverlay>,
    ui_theme: &Theme,
    show_grid: bool,
    text_scale: f32,
    clip_plot: bool,
    compact: bool,
    cursor: Option<FrequencyCursor>,
) -> Div {
    let mut traces = Vec::with_capacity(unmeasured.len() + curves.len());
    for &(low, high) in unmeasured {
        let mut band = GenericTrace::new(TraceKind::Scatter, "N/A");
        band.x = vec![low, high, high, low];
        band.y = vec![spl_domain.0, spl_domain.0, spl_domain.1, spl_domain.1];
        band.mode = TraceMode::None;
        band.fill = Some(TraceFill::ToSelf);
        band.color = D3Color::from_hex(0x90ee90);
        band.fill_color = Some(D3Color::from_hex(0x90ee90));
        band.opacity = 0.3;
        band.show_legend = false;
        traces.push(band);
    }

    for curve in curves {
        if curve.points.is_empty() && curve.fill.is_none() {
            continue;
        }
        let mut trace = GenericTrace::new(TraceKind::Scatter, curve.name);
        trace.x = curve.points.iter().map(|p| p.x).collect();
        trace.y = curve.points.iter().map(|p| p.y).collect();
        trace.color = curve.color;
        trace.stroke_width = curve.stroke_width;
        trace.secondary_axis = curve.use_secondary_axis;
        trace.dash = match curve.dash_array {
            Some(StrokeDashArray::Dashed) => Some("dash".into()),
            Some(StrokeDashArray::Dotted) => Some("dot".into()),
            Some(StrokeDashArray::DashDot) => Some("dashdot".into()),
            _ => None,
        };
        if let Some((fill_color, opacity)) = curve.fill {
            let closed = curve.points.len() > 2
                && curve
                    .points
                    .first()
                    .zip(curve.points.last())
                    .is_some_and(|(a, b)| (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6);
            trace.fill = Some(if closed {
                TraceFill::ToSelf
            } else {
                TraceFill::ToZeroY
            });
            trace.fill_color = Some(fill_color);
            trace.opacity = opacity;
            trace.show_legend = false;
        }
        if let Some(symbol) = curve.marker_symbol {
            trace.marker_symbol = Some(symbol);
            trace.marker_size = curve.marker_size;
            trace.mode = if curve.stroke_width <= 0.0 {
                TraceMode::Markers
            } else {
                TraceMode::LinesMarkers
            };
        } else if curve.stroke_width <= 0.0 {
            trace.mode = TraceMode::None;
        } else {
            trace.mode = TraceMode::Lines;
        }
        traces.push(trace);
    }

    let (x_ticks, y_ticks) = grid_tickvals
        .map(|(x, y)| (x.clone(), y.clone()))
        .unwrap_or_default();
    let secondary_domain = secondary_axis.as_ref().map(|cfg| cfg.domain);
    let y_axis2 = secondary_axis.map(|cfg| AxisLayout {
        title: cfg.title.into(),
        range: Some(cfg.domain),
        log: false,
        tick_values: cfg.tick_values,
        tick_text: Vec::new(),
    });
    let plot = PlotData {
        traces,
        layout: PlotLayout {
            title: None,
            x_axis: AxisLayout {
                title: "Frequency (Hz)".into(),
                range: Some(freq_domain),
                log: true,
                tick_values: x_ticks,
                tick_text: Vec::new(),
            },
            y_axis: AxisLayout {
                title: "SPL (dB)".into(),
                range: Some(spl_domain),
                log: false,
                tick_values: y_ticks,
                tick_text: Vec::new(),
            },
            y_axis2,
            annotations: annotations.to_vec(),
            fit_annotations: clip_plot,
            polar_radial_range: None,
            hide_zero_line: false,
            subplots: Vec::new(),
        },
    };
    let def = GraphDef {
        measurement: "CEA2034",
        label: "CEA2034",
        renderer: GraphRenderer::FrequencyChart,
        y_title: "SPL (dB)",
        y_step: 5.0,
    };
    let text_size = if text_scale > 1.15 {
        PlotTextSize::Large
    } else {
        PlotTextSize::Standard
    };
    let options = GraphDisplayOptions {
        grid: show_grid,
        text_size,
        spl_range: SplRangeOption::Auto,
        ..GraphDisplayOptions::default()
    };
    let domains = FrequencyDomains {
        log_x: true,
        x: freq_domain,
        y: spl_domain,
        secondary: secondary_domain,
    };
    let cursor = cursor.map(|mut c| {
        c.range = Some(freq_domain);
        c.domains = Some(domains);
        c
    });
    let overlay = brush_overlay.map(|overlay| {
        let sel = overlay.selection;
        div()
            .absolute()
            .left(px(sel.x0 as f32))
            .top(px(sel.y0 as f32))
            .w(px(sel.width() as f32))
            .h(px(sel.height() as f32))
            .bg(ui_theme.accent_muted)
            .border_1()
            .border_color(ui_theme.accent)
            .into_any_element()
    });
    generic::frequency_chart_full(
        &plot,
        &def,
        &HashSet::new(),
        (chart_width, chart_height),
        ui_theme,
        &options,
        (cursor, overlay),
        compact,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freq_spl_plot_margins_track_axis_config() {
        let without_secondary = freq_spl_plot_margins(800.0, false, 1.0);
        let with_secondary = freq_spl_plot_margins(800.0, true, 1.0);

        assert!(without_secondary.left_axis_width > 0.0);
        // The DI axis width is reserved on every chart so plot widths
        // match with and without a secondary axis.
        assert!(without_secondary.right_axis_width > 0.0);
        assert_eq!(
            with_secondary.left_axis_width,
            without_secondary.left_axis_width
        );
        assert_eq!(
            with_secondary.right_axis_width,
            without_secondary.right_axis_width
        );
    }

    #[test]
    fn plot_area_width_subtracts_both_axes() {
        // The bottom axis, grid, and curves must share the plot-area
        // width; using the total width drifts the frequency labels
        // away from the grid (flex shrink scales the rows differently).
        let without_secondary = freq_spl_plot_margins(1200.0, false, 1.0);
        assert_eq!(
            plot_area_width(1200.0, &without_secondary),
            1200.0 - without_secondary.left_axis_width - without_secondary.right_axis_width
        );
        let with_secondary = freq_spl_plot_margins(1200.0, true, 1.0);
        assert_eq!(
            plot_area_width(1200.0, &with_secondary),
            1200.0 - with_secondary.left_axis_width - with_secondary.right_axis_width
        );
        // Same plot width either way: graphs align in comparisons.
        assert_eq!(
            plot_area_width(1200.0, &with_secondary),
            plot_area_width(1200.0, &without_secondary)
        );
        // Degenerate widths clamp to a positive plot area.
        assert_eq!(plot_area_width(10.0, &with_secondary), 1.0);
    }

    #[test]
    fn freq_spl_plot_margins_scale_with_chart_width() {
        let narrow = freq_spl_plot_margins(400.0, true, 1.0);
        let wide = freq_spl_plot_margins(1200.0, true, 1.0);

        assert!(wide.left_axis_width > narrow.left_axis_width);
        assert!(wide.right_axis_width > narrow.right_axis_width);
    }
}

#[cfg(test)]
mod marker_tests {
    use super::*;
    use d3rs::scale::{LinearScale, LogScale};

    #[test]
    fn markers_use_screen_spacing_without_changing_curve_samples() {
        let xs = LogScale::new().domain(20.0, 20000.0).range(0.0, 960.0);
        for count in [301, 3001] {
            let points: Vec<_> = (0..count)
                .map(|i| {
                    LinePoint::new(
                        20.0 * 1000_f64.powf(f64::from(i) / f64::from(count - 1)),
                        f64::from(i),
                    )
                })
                .collect();
            let markers = marker_points(&xs, &points);
            assert!((23..=25).contains(&markers.len()));
            assert!(
                markers
                    .windows(2)
                    .all(|w| xs.scale(w[1].x) - xs.scale(w[0].x) >= MARKER_SPACING_PX)
            );
            assert_eq!(points.len(), count as usize);
            assert!(
                markers
                    .iter()
                    .all(|m| points.iter().any(|p| p.x == m.x && p.y == m.y))
            );
        }
    }

    #[test]
    fn markers_skip_offscreen_points_and_handle_reversed_axes() {
        let points: Vec<_> = (-1..=11)
            .map(|i| LinePoint::new(f64::from(i), 0.0))
            .collect();
        for range in [(0.0, 100.0), (100.0, 0.0)] {
            let xs = LinearScale::new().domain(0.0, 10.0).range(range.0, range.1);
            let markers = marker_points(&xs, &points);
            assert_eq!(
                markers.iter().map(|p| p.x).collect::<Vec<_>>(),
                [0.0, 4.0, 8.0]
            );
        }
        assert!(marker_points(&LinearScale::new(), &[]).is_empty());
    }

    #[test]
    fn normalized_marker_positions_clips_out_of_domain_y_and_inverts_y_axis() {
        let xs = LinearScale::new().domain(0.0, 100.0).range(0.0, 500.0);
        let ys = LinearScale::new().domain(-40.0, 10.0).range(300.0, 0.0);
        let markers = [
            LinePoint::new(50.0, 10.0),  // top edge -> y_rel = 0.0
            LinePoint::new(50.0, -40.0), // bottom edge -> y_rel = 1.0
            LinePoint::new(50.0, 25.0),  // above top -> clipped
            LinePoint::new(50.0, -60.0), // below bottom -> clipped
        ];
        let rel = normalized_marker_positions(&xs, &ys, &markers);
        assert_eq!(rel.len(), 2);
        assert!((rel[0].0 - 0.5).abs() < 1e-6 && rel[0].1.abs() < 1e-6);
        assert!((rel[1].0 - 0.5).abs() < 1e-6 && (rel[1].1 - 1.0).abs() < 1e-6);
    }
}
