use d3rs::axis::AxisConfig;
use d3rs::color::D3Color;
use d3rs::grid::{GridConfig, render_grid};
use d3rs::scale::{LinearScale, LogScale, Scale};
use d3rs::shape::{CurveType, LineConfig, LinePoint, render_line};
use d3rs::text::{GlyphTextConfig, HorizontalTextAnchor, VerticalTextAnchor};
use gpui::prelude::FluentBuilder;
use gpui::prelude::IntoElement;
use gpui::{
    AnyElement, Div, Hsla, InteractiveElement, ParentElement, PathBuilder, Role, Stateful,
    StatefulInteractiveElement, Styled, canvas, div, point, px,
};
use gpui_ui_kit::theme::Theme;

use super::types::{Annotation, BrushOverlay, PlotCurve, SecondaryAxisConfig};
use super::utils::ChartTheme;
use callouts::Callouts;
use plot_text::{
    compact_axis_width, paint_chart_text_at, render_axis, render_compact_axis, render_glyph_text,
};

mod callouts;
pub mod generic;
pub(crate) mod legend;
pub(crate) mod plot_text;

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
const MARKER_SPACING_PX: f64 = 40.0;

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

/// Draws the complete curve and a sparse overlay of measurement symbols.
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
        let markers = config.clone().point_radius(
            config.point_radius * crate::utils::markers::scale(config.point_symbol) as f32,
        );
        for point in marker_points(xs, points) {
            // A single point has no line segments, so symbols never add shortcuts
            // across peaks or dips in the full-resolution measurement curve.
            layer = layer.child(render_line(xs, ys, &[point], &markers));
        }
    }
    layer
}

/// One filled polygon for a curve, in plot-area coordinates.
/// Closed polygons (first point repeated at the end, as in the
/// recommended-zone payload traces) fill to themselves; open
/// curves fill down to the domain-clamped zero line.
fn fill_element(
    curve: &PlotCurve,
    freq_domain: (f64, f64),
    y_domain: (f64, f64),
    plot_width: f32,
    chart_height: f32,
) -> Option<AnyElement> {
    let (color, opacity) = curve.fill?;
    if curve.points.is_empty() {
        return None;
    }
    let mut poly: Vec<(f32, f32)> = curve
        .points
        .iter()
        .map(|p| {
            (
                ((p.x.ln() - freq_domain.0.ln()) / (freq_domain.1.ln() - freq_domain.0.ln()))
                    as f32
                    * plot_width,
                ((y_domain.1 - p.y) / (y_domain.1 - y_domain.0)) as f32 * chart_height,
            )
        })
        .collect();
    let closed = poly.len() > 2
        && poly.first().zip(poly.last()).is_some_and(|(first, last)| {
            (first.0 - last.0).abs() < 0.01 && (first.1 - last.1).abs() < 0.01
        });
    if !closed && let (Some(&(fx, _)), Some(&(lx, _))) = (poly.first(), poly.last()) {
        let base = 0.0f64.clamp(y_domain.0, y_domain.1);
        let by = ((y_domain.1 - base) / (y_domain.1 - y_domain.0)) as f32 * chart_height;
        poly.push((lx, by));
        poly.push((fx, by));
    }
    let fill = color.to_rgba();
    Some(
        canvas(
            move |_b, _w, _c| (poly.clone(), fill, opacity),
            move |bounds, (poly, fill, opacity), window, _cx| {
                let ox: f32 = bounds.origin.x.into();
                let oy: f32 = bounds.origin.y.into();
                let mut b = PathBuilder::fill();
                for (i, &(x, y)) in poly.iter().enumerate() {
                    if i == 0 {
                        b.move_to(point(px(ox + x), px(oy + y)));
                    } else {
                        b.line_to(point(px(ox + x), px(oy + y)));
                    }
                }
                b.close();
                if let Ok(path) = b.build() {
                    let mut c = fill;
                    c.a *= opacity;
                    window.paint_path(path, c);
                }
            },
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

/// Annotation callouts (text boxes with leader lines) over the plot
/// area, mirroring the generic renderer's annotation layer.
#[allow(clippy::too_many_arguments, reason = "chart scales and dimensions")]
fn annotation_layer(
    annotations: &[Annotation],
    freq_scale: &LogScale,
    spl_scale: &LinearScale,
    secondary_scale: Option<&LinearScale>,
    plot_width: f32,
    chart_height: f32,
    scale: f32,
    adaptive_theme: Option<&Theme>,
) -> Div {
    let mut fitted = adaptive_theme.map(|_| Callouts::new(plot_width, chart_height, 3.0 * scale));
    div()
        .absolute()
        .inset_0()
        .children(annotations.iter().filter_map(|a| {
            let y_scale = if a.secondary_axis {
                secondary_scale?
            } else {
                spl_scale
            };
            let anchor = (freq_scale.scale(a.x) as f32, y_scale.scale(a.y) as f32);
            if !anchor.0.is_finite()
                || !anchor.1.is_finite()
                || anchor.0 < 0.0
                || anchor.0 > plot_width
                || anchor.1 < 0.0
                || anchor.1 > chart_height
            {
                return None;
            }
            let color = a
                .color
                .unwrap_or(d3rs::color::D3Color::from_hex(0x222222))
                .to_rgba();
            let font_size = (10.0 * scale).round();
            let cfg = GlyphTextConfig::horizontal(font_size, Hsla::from(color));
            let Some((lx, ly)) = a.label else {
                return Some(
                    div()
                        .absolute()
                        .left(px(anchor.0))
                        .top(px(anchor.1 - 12.0))
                        .child(render_glyph_text(&a.text, &cfg)),
                );
            };
            let label_anchor = (freq_scale.scale(lx) as f32, y_scale.scale(ly) as f32);
            let text_width = plot_text::annotation_text_width(&a.text, font_size);
            let box_width = text_width + 12.0 * scale;
            let box_height = font_size * 1.35 + 12.0 * scale;
            let width = box_width.min(plot_width);
            let height = box_height.min(chart_height);
            let center = if let Some(fitted) = &mut fitted {
                fitted.place(label_anchor, anchor, (box_width, box_height))?
            } else {
                (
                    label_anchor.0.clamp(width / 2.0, plot_width - width / 2.0),
                    label_anchor
                        .1
                        .clamp(height / 2.0, chart_height - height / 2.0),
                )
            };
            let cfg = adaptive_theme.map_or(cfg, |theme| {
                GlyphTextConfig::horizontal(font_size, theme.text_primary)
            });
            let background =
                adaptive_theme.map_or_else(|| gpui::rgba(0xffffffe0), |theme| theme.background);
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
                        .bg(background)
                        .border_1()
                        .border_color(color)
                        .child(label_text),
                ),
            )
        }))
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

fn db_tick_step(domain: (f64, f64), height: f32, label_size: f32) -> f64 {
    // Keep a little space between vertically adjacent labels, on the 5 dB grid.
    let spacing =
        f64::from(label_size + 3.0) * (domain.1 - domain.0).abs() / f64::from(height.max(1.0));
    (spacing / 5.0).ceil().max(1.0) * 5.0
}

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
    let theme = ChartTheme::from_theme(ui_theme);

    // Scale font sizes relative to a 800px reference width, clamped to [8, 14] range
    let scale = (chart_width / 800.0).clamp(0.7, 1.2);
    let (label_size, title_size, tick_size) = freq_spl_plot_axis_sizes(chart_width, text_scale);
    // All possible major frequency ticks
    let all_major_ticks = [
        20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0,
    ];

    // Filter ticks to those within the current domain
    let major_freq_ticks: Vec<f64> = all_major_ticks
        .iter()
        .copied()
        .filter(|&f| f >= freq_domain.0 && f <= freq_domain.1)
        .collect();

    // All possible minor frequency ticks
    let all_minor_ticks: Vec<f64> = vec![
        // 20-100 range
        30.0, 40.0, 60.0, 70.0, 80.0, 90.0, // 100-1000 range
        300.0, 400.0, 600.0, 700.0, 800.0, 900.0, // 1000-10000 range
        3000.0, 4000.0, 6000.0, 7000.0, 8000.0, 9000.0,
    ];

    // Filter minor ticks to those within the current domain
    let minor_freq_ticks: Vec<f64> = all_minor_ticks
        .iter()
        .copied()
        .filter(|&f| f >= freq_domain.0 && f <= freq_domain.1)
        .collect();

    let spl_step = if clip_plot {
        db_tick_step(spl_domain, chart_height, label_size)
    } else {
        5.0
    };
    let spl_ticks: Vec<f64> = {
        let start = (spl_domain.0 / spl_step).ceil() as i32;
        let end = (spl_domain.1 / spl_step).floor() as i32;
        (start..=end).map(|i| f64::from(i) * spl_step).collect()
    };

    let vertical_axis = |axis: AxisConfig| {
        axis.with_ticks_inside(true)
            .with_formatter(|v| format!("{v:.0}"))
            .with_label_font_size(label_size)
            .with_title_font_size(title_size)
            .with_tick_size(tick_size)
            .with_title_padding(AXIS_TITLE_PADDING)
    };
    let left_axis = vertical_axis(AxisConfig::left())
        .with_tick_values(spl_ticks)
        .with_title("SPL (dB)");
    let level_scale = |domain: (f64, f64)| {
        LinearScale::new()
            .domain(domain.0, domain.1)
            .range(f64::from(chart_height), 0.0)
    };
    let secondary = secondary_axis.map(|cfg| {
        let mut ticks = cfg.tick_values;
        let step = db_tick_step(cfg.domain, chart_height, label_size);
        if clip_plot && step > 5.0 {
            ticks.retain(|value| (value % step).abs() < f64::EPSILON);
        }
        let axis = vertical_axis(AxisConfig::right())
            .with_tick_values(ticks)
            .with_title(cfg.title);
        (cfg.domain, level_scale(cfg.domain), axis)
    });
    let margins = if clip_plot {
        FreqSplPlotMargins {
            left_axis_width: compact_axis_width(&left_axis),
            right_axis_width: secondary
                .as_ref()
                .map_or(SINGLE_AXIS_PADDING, |(_, _, axis)| compact_axis_width(axis)),
        }
    } else {
        freq_spl_plot_margins(chart_width, secondary.is_some(), text_scale)
    };
    let plot_width = plot_area_width(chart_width, &margins);
    let freq_scale = LogScale::new()
        .domain(freq_domain.0, freq_domain.1)
        .range(0.0, f64::from(plot_width));
    let spl_scale = level_scale(spl_domain);
    let secondary_scale = secondary.as_ref().map(|(_, scale, _)| scale);
    let draw_vertical_axis = |scale: &LinearScale, axis: &AxisConfig, width| {
        if clip_plot {
            render_compact_axis(scale, axis, chart_height, width, &theme)
        } else {
            render_axis(scale, axis, chart_height, &theme)
        }
    };

    let has_bands = unmeasured
        .iter()
        .any(|&(low, high)| low < freq_domain.1 && high > freq_domain.0);
    let mut bottom_axis = freq_spl_bottom_axis(chart_width, text_scale)
        .with_tick_values(major_freq_ticks)
        .with_minor_tick_values(minor_freq_ticks)
        .with_minor_tick_size((3.0 * scale).max(2.0));
    if compact && has_bands {
        bottom_axis = bottom_axis.with_title("Frequency (Hz) · Shading outside the valid range");
    }

    let primary_curves: Vec<&PlotCurve> = curves.iter().filter(|c| !c.use_secondary_axis).collect();
    let secondary_curves: Vec<&PlotCurve> =
        curves.iter().filter(|c| c.use_secondary_axis).collect();

    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_start()
                // Left Y-axis (SPL)
                .child(draw_vertical_axis(
                    &spl_scale,
                    &left_axis,
                    margins.left_axis_width,
                ))
                // Chart area
                .child(
                    div()
                        .w(px(plot_width))
                        .h(px(chart_height))
                        .relative()
                        .when(clip_plot, |el| el.overflow_hidden())
                        .bg(ui_theme.surface)
                        .children(unmeasured.iter().enumerate().filter_map(|(index, &band)| {
                            frequency_band(index, band, freq_domain, None, |x| {
                                freq_scale.scale(x) as f32
                            })
                        }))
                        .when(show_grid, |el| {
                            el.child(render_grid(
                                &freq_scale,
                                &spl_scale,
                                &{
                                    // Thin lines at every log tick (2..9 per
                                    // decade, Python dtick="D1"), no dots at
                                    // intersections.
                                    let mut log_grid_values: Vec<f64> = (0..=3)
                                        .flat_map(|decade| {
                                            let base = 10f64.powi(decade + 1);
                                            (1..=9).map(move |m| f64::from(m) * base)
                                        })
                                        .filter(|f| *f >= freq_domain.0 && *f <= freq_domain.1)
                                        .collect();
                                    log_grid_values.sort_by(f64::total_cmp);
                                    let mut config = GridConfig::with_lines()
                                        .with_dots(false)
                                        .with_vertical_values(log_grid_values);
                                    if let Some((x_vals, y_vals)) = grid_tickvals {
                                        if !x_vals.is_empty() {
                                            config = config.with_vertical_values(
                                                x_vals
                                                    .iter()
                                                    .copied()
                                                    .filter(|f| {
                                                        *f >= freq_domain.0 && *f <= freq_domain.1
                                                    })
                                                    .collect(),
                                            );
                                        }
                                        if !y_vals.is_empty() {
                                            config = config.with_horizontal_values(
                                                y_vals
                                                    .iter()
                                                    .copied()
                                                    .filter(|v| {
                                                        *v >= spl_domain.0 && *v <= spl_domain.1
                                                    })
                                                    .collect(),
                                            );
                                        }
                                    }
                                    config
                                },
                                plot_width,
                                chart_height,
                                &theme,
                            ))
                        })
                        // 0 dB reference line: black, slightly thicker
                        // than the grid (Python layouts draw the eye to
                        // the 0 dB axis first).
                        .when(spl_domain.0 <= 0.0 && 0.0 <= spl_domain.1, |el| {
                            let zero_y = ((spl_domain.1 / (spl_domain.1 - spl_domain.0)) as f32)
                                * chart_height;
                            el.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(zero_y - 0.75))
                                    .h(px(1.5))
                                    .bg(gpui::black()),
                            )
                        })
                        // Filled curves (recommended zones / bands)
                        .children(primary_curves.iter().filter_map(|curve| {
                            fill_element(curve, freq_domain, spl_domain, plot_width, chart_height)
                        }))
                        .children(secondary_curves.iter().filter_map(|curve| {
                            let (domain, _, _) = secondary.as_ref()?;
                            fill_element(curve, freq_domain, *domain, plot_width, chart_height)
                        }))
                        // Render primary axis curves
                        .children(primary_curves.iter().filter_map(|curve| {
                            if curve.points.is_empty() || curve.stroke_width <= 0.0 {
                                return None;
                            }
                            let mut line_config = LineConfig::new()
                                .stroke_color(curve.color)
                                .stroke_width(curve.stroke_width)
                                .curve(CurveType::Linear);
                            if let Some(dash_array) = curve.dash_array.clone() {
                                line_config = line_config.dash_array(dash_array);
                            }
                            if let Some(symbol) = curve.marker_symbol {
                                line_config = line_config
                                    .show_points(true)
                                    .point_symbol(symbol)
                                    .point_radius((curve.marker_size / 2.0).max(1.5));
                            }
                            Some(render_marked_line(
                                &freq_scale,
                                &spl_scale,
                                &curve.points,
                                &line_config,
                            ))
                        }))
                        // Render secondary axis curves
                        .children(secondary_curves.iter().filter_map(|curve| {
                            let sec_scale = secondary_scale?;
                            if curve.points.is_empty() || curve.stroke_width <= 0.0 {
                                return None;
                            }
                            let mut line_config = LineConfig::new()
                                .stroke_color(curve.color)
                                .stroke_width(curve.stroke_width)
                                .curve(CurveType::Linear);
                            if let Some(dash_array) = curve.dash_array.clone() {
                                line_config = line_config.dash_array(dash_array);
                            }
                            if let Some(symbol) = curve.marker_symbol {
                                line_config = line_config
                                    .show_points(true)
                                    .point_symbol(symbol)
                                    .point_radius((curve.marker_size / 2.0).max(1.5));
                            }
                            Some(render_marked_line(
                                &freq_scale,
                                sec_scale,
                                &curve.points,
                                &line_config,
                            ))
                        }))
                        .child(annotation_layer(
                            annotations,
                            &freq_scale,
                            &spl_scale,
                            secondary_scale,
                            plot_width,
                            chart_height,
                            scale,
                            clip_plot.then_some(ui_theme),
                        ))
                        .when_some(cursor, |el, cursor| {
                            let x = cursor
                                .frequency
                                .map(|frequency| freq_scale.scale(frequency) as f32);
                            el.child(generic::cursor_layer(cursor, x, ui_theme.text_primary))
                        })
                        // Brush selection overlay (when dragging)
                        .when_some(brush_overlay, |el, overlay| {
                            let sel = overlay.selection;
                            el.child(
                                div()
                                    .absolute()
                                    .left(px(sel.x0 as f32))
                                    .top(px(sel.y0 as f32))
                                    .w(px(sel.width() as f32))
                                    .h(px(sel.height() as f32))
                                    .bg(ui_theme.accent_muted)
                                    .border_1()
                                    .border_color(ui_theme.accent),
                            )
                        }),
                )
                // Right Y-axis (optional, for DI curves)
                .when_some(secondary.as_ref(), |el, (_, scale, axis)| {
                    el.child(draw_vertical_axis(scale, axis, margins.right_axis_width))
                }),
        )
        // Bottom axis
        .child(
            div()
                .flex()
                .child(div().flex_none().w(px(margins.left_axis_width)))
                .child(render_axis(&freq_scale, &bottom_axis, plot_width, &theme))
                .when(margins.right_axis_width > 0.0, |el| {
                    el.child(div().flex_none().w(px(margins.right_axis_width)))
                }),
        )
        .when(has_bands && !compact, |el| {
            el.child(frequency_band_key(ui_theme, text_scale))
        })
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
}
