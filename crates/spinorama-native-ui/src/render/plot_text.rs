use d3rs::axis::{AxisConfig, AxisOrientation, AxisTheme, axis_layout};
use d3rs::scale::{LinearScale, Scale};
use d3rs::text::{GlyphTextConfig, measure_glyph_text};
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Pixels, Point, Window, canvas, fill, point, px, size};

pub(crate) use d3rs::text::{paint_chart_text_at, render_glyph_text};

// Keep rotated titles and tick labels clear of the edge of the axis.
const AXIS_EDGE_PADDING: f32 = 2.0;

/// Tight advance-width estimate for axis tick labels (`-180°`, `-45`, `20k`),
/// avoiding `d3rs::measure_glyph_text`'s inflated `heuristic_text_width` floor
/// so rotated vertical axis titles sit snugly next to the tick values.
fn compact_tick_label_width(label: &str, font_size: f32) -> f32 {
    label
        .chars()
        .map(|ch| match ch {
            '-' | '−' | '+' | '.' | ',' | '°' | ' ' => font_size * 0.36,
            '0'..='9' => font_size * 0.56,
            _ => font_size * 0.58,
        })
        .sum()
}

pub(crate) fn compact_axis_width(axis: &AxisConfig) -> f32 {
    let widest = axis
        .tick_values
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|&value| {
            let label = axis
                .tick_format
                .map_or_else(|| value.to_string(), |fmt| fmt(value));
            compact_tick_label_width(&label, axis.label_font_size)
        })
        .fold(0.0_f32, f32::max);
    let tick_length = if axis.ticks_inside {
        0.0
    } else {
        axis.tick_size
    };
    let title = axis
        .title
        .as_deref()
        .filter(|title| !title.is_empty())
        .map_or(0.0, |_| axis.title_font_size + axis.title_padding);
    (widest
        + axis.tick_padding
        + tick_length
        + axis.domain_line_width
        + title
        + 2.0 * AXIS_EDGE_PADDING)
        .ceil()
}

pub(crate) fn render_compact_axis(
    scale: &LinearScale,
    axis: &AxisConfig,
    height: f32,
    width: f32,
    theme: &impl AxisTheme,
) -> AnyElement {
    paint_axis(scale, axis, height, width, theme, false)
}

pub(crate) fn render_inset_bottom_axis<S, T>(
    scale: &S,
    axis: &AxisConfig,
    width: f32,
    theme: &T,
) -> AnyElement
where
    S: Scale<f64, f64>,
    T: AxisTheme,
{
    paint_axis(scale, axis, width, axis.total_size(), theme, true)
}

pub(crate) fn render_axis<S, T>(scale: &S, config: &AxisConfig, span: f32, theme: &T) -> AnyElement
where
    S: Scale<f64, f64>,
    T: AxisTheme,
{
    paint_axis(scale, config, span, config.total_size(), theme, false)
}

pub(super) fn annotation_text_width(text: &str, font_size: f32) -> f32 {
    let width = text.chars().count() as f32 * font_size * 0.62;
    width.max(d3rs::text::measure_glyph_text_width(text, font_size))
}

fn paint_axis<S, T>(
    scale: &S,
    config: &AxisConfig,
    span: f32,
    thickness: f32,
    theme: &T,
    inset_labels: bool,
) -> AnyElement
where
    S: Scale<f64, f64>,
    T: AxisTheme,
{
    use d3rs::text::{HorizontalTextAnchor as H, VerticalTextAnchor as V};

    let layout = axis_layout(scale, config, span).ok();
    let (first, last) = scale.range();
    let orientation = config.orientation;
    let horizontal = matches!(orientation, AxisOrientation::Bottom | AxisOrientation::Top);
    let line_width = config.domain_line_width;
    let line_color = theme.axis_line_color();
    let text_color = theme.axis_label_color();
    let font_size = config.label_font_size;
    let title_size = config.title_font_size;
    let inside = config.ticks_inside;
    let label_distance =
        line_width / 2.0 + config.tick_padding + if inside { 0.0 } else { config.tick_size };
    let outside = match orientation {
        AxisOrientation::Bottom | AxisOrientation::Right => 1.0_f32,
        AxisOrientation::Top | AxisOrientation::Left => -1.0_f32,
    };
    let title_padding = config.title_padding;
    let boundary = if outside > 0.0 {
        line_width / 2.0
    } else {
        thickness - line_width / 2.0
    };

    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let Some(layout) = &layout else {
                return;
            };
            let at = |along, across| -> Point<Pixels> {
                bounds.origin
                    + if horizontal {
                        point(px(along), px(across))
                    } else {
                        point(px(across), px(along))
                    }
            };
            let line = |window: &mut Window, a: Point<Pixels>, b: Point<Pixels>| {
                if line_width <= 0.0 || a == b {
                    return;
                }
                let half = px(line_width / 2.0);
                let origin = point(
                    a.x.min(b.x) - if a.x == b.x { half } else { px(0.0) },
                    a.y.min(b.y) - if a.y == b.y { half } else { px(0.0) },
                );
                let size = size(
                    (b.x - a.x).abs().max(px(line_width)),
                    (b.y - a.y).abs().max(px(line_width)),
                );
                window.paint_quad(fill(Bounds { origin, size }, line_color));
            };

            if layout.domain_line.is_some() {
                line(window, at(0.0, boundary), at(span, boundary));
            }
            let mut label_extents = Vec::new();
            let mut max_vertical_label_width = 0.0_f32;
            for tick in layout.all_ticks() {
                let fraction = (tick.position - first) / (last - first);
                if !(0.0..=1.0).contains(&fraction) {
                    continue;
                }
                let along = if horizontal {
                    fraction as f32 * span
                } else {
                    (1.0 - fraction) as f32 * span
                };
                let tick_length = (tick.line.end.x - tick.line.start.x).abs()
                    + (tick.line.end.y - tick.line.start.y).abs();
                let direction = if inside { -outside } else { outside };
                line(
                    window,
                    at(along, boundary),
                    at(along, boundary + direction * tick_length),
                );
                if let Some(label) = tick.label.as_deref().filter(|label| !label.is_empty()) {
                    let rotation = if horizontal {
                        tick.label_angle_degrees.to_radians()
                    } else {
                        0.0
                    };
                    let mut label_at = along;
                    if rotation == 0.0 {
                        let metrics = measure_glyph_text(label, font_size);
                        let half_extent = if horizontal {
                            metrics.width
                        } else {
                            metrics.height
                        } / 2.0;
                        let margin = half_extent + AXIS_EDGE_PADDING;
                        if inset_labels {
                            if margin * 2.0 > span {
                                continue;
                            }
                            label_at = label_at.clamp(margin, span - margin);
                        }
                        let start = label_at - margin;
                        let end = label_at + margin;
                        if label_extents.iter().any(|&(lo, hi)| start < hi && lo < end) {
                            continue;
                        }
                        label_extents.push((start, end));
                    }
                    let anchor = match orientation {
                        AxisOrientation::Bottom if rotation != 0.0 => (H::End, V::Top),
                        AxisOrientation::Bottom => (H::Middle, V::Top),
                        AxisOrientation::Top => (H::Middle, V::Bottom),
                        AxisOrientation::Left => (H::End, V::Middle),
                        AxisOrientation::Right => (H::Start, V::Middle),
                    };
                    let p = at(label_at, boundary + outside * label_distance);
                    if !horizontal {
                        max_vertical_label_width = max_vertical_label_width
                            .max(compact_tick_label_width(label, font_size));
                    }
                    let label_config = GlyphTextConfig::rotated(font_size, text_color, rotation);
                    paint_chart_text_at(
                        window,
                        cx,
                        label,
                        f32::from(p.x),
                        f32::from(p.y),
                        &label_config,
                        anchor.0,
                        anchor.1,
                    );
                }
            }
            if let Some(title) = layout.title.as_ref().filter(|title| !title.text.is_empty()) {
                let outside_center = title_size / 2.0 + AXIS_EDGE_PADDING;
                let across = if horizontal {
                    if outside > 0.0 {
                        thickness - outside_center
                    } else {
                        outside_center
                    }
                } else {
                    // Anchor rotated vertical axis titles directly beside the rendered
                    // tick labels instead of pushing them to the outer edge of the gutter.
                    let snug_offset = label_distance
                        + max_vertical_label_width
                        + title_padding
                        + title_size * 0.42;
                    if outside > 0.0 {
                        (boundary + snug_offset).min(thickness - outside_center)
                    } else {
                        (boundary - snug_offset).max(outside_center)
                    }
                };
                let p = at(span / 2.0, across);
                let rotation = if horizontal {
                    0.0
                } else {
                    -std::f32::consts::FRAC_PI_2
                };
                let title_config = GlyphTextConfig::rotated(title_size, text_color, rotation);
                paint_chart_text_at(
                    window,
                    cx,
                    &title.text,
                    f32::from(p.x),
                    f32::from(p.y),
                    &title_config,
                    H::Middle,
                    V::Middle,
                );
            }
        },
    )
    .flex_none()
    .w(px(if horizontal { span } else { thickness }))
    .h(px(if horizontal { thickness } else { span }))
    .into_any_element()
}
