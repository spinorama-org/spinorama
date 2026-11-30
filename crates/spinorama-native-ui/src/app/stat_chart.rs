use crate::analytics::{Axis, Chart, Marks, Sample, Scale};
use crate::render::AXIS_TITLE_PADDING;
use crate::render::legend::LegendLayout;
use crate::render::plot_text::{compact_axis_width, render_compact_axis, render_inset_bottom_axis};
use crate::types::{GraphDisplayOptions, GraphPalette};
use crate::utils::ChartTheme;
use d3rs::axis::AxisConfig;
use d3rs::grid::{GridConfig, render_grid};
use d3rs::scale::{LinearScale, Scale as _};
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Div, KeyDownEvent, PathBuilder, PinchEvent, Pixels, Point,
    PointerEvent, Rgba, Role, ScrollDelta, ScrollWheelEvent, TouchPhase, Window, canvas, div, fill,
    point, px, rgb, size,
};
use gpui_ui_kit::theme::{Theme, ThemeExt};
use std::{cell::Cell, collections::HashSet, rc::Rc};

// Category colors follow the website statistics charts.
const COLORS: [u32; 10] = [
    0x1f77b4, 0xff7f0e, 0x2ca02c, 0xd62728, 0x9467bd, 0x8c564b, 0xe377c2, 0x7f7f7f, 0xbcbd22,
    0x17becf,
];
const POINTER_PICK_RADIUS: Pixels = px(14.0);
// A touch can select marks within a 44-point diameter.
const TOUCH_PICK_RADIUS: Pixels = px(22.0);

// A short vertical-axis tick remains visible in a narrow gutter.
const LEVEL_TICK_SIZE: f32 = 4.0;

// Bound the magnification so grid intervals and offscreen geometry stay usable.
const MIN_SPAN: f64 = 1.0 / 32.0;

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct Viewport {
    origin: (f64, f64),
    span: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            origin: (0.0, 0.0),
            span: 1.0,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Navigation {
    Zoom { anchor: (f64, f64), factor: f64 },
    Pan { dx: f64, dy: f64 },
    Reset,
}

impl Navigation {
    pub(super) fn zoom(factor: f64) -> Self {
        Self::Zoom {
            anchor: (0.5, 0.5),
            factor,
        }
    }
}

impl Viewport {
    pub(super) fn zoomed(self) -> bool {
        self.span < 1.0
    }

    #[cfg(any(target_os = "android", target_os = "ios", test))]
    pub(super) fn validated(self) -> Self {
        let (x, y) = self.origin;
        if (MIN_SPAN..=1.0).contains(&self.span)
            && (0.0..=1.0 - self.span).contains(&x)
            && (0.0..=1.0 - self.span).contains(&y)
        {
            self
        } else {
            Self::default()
        }
    }

    pub(super) fn navigate(&mut self, action: Navigation) {
        let (x, y) = self.origin;
        let (x, y, span) = match action {
            Navigation::Zoom { anchor, factor } if factor.is_finite() && factor > 0.0 => {
                let span = (self.span / factor).clamp(MIN_SPAN, 1.0);
                (
                    x + (self.span - span) * anchor.0,
                    y + (self.span - span) * anchor.1,
                    span,
                )
            }
            Navigation::Pan { dx, dy } if dx.is_finite() && dy.is_finite() => {
                (x - dx * self.span, y - dy * self.span, self.span)
            }
            Navigation::Reset => (0.0, 0.0, 1.0),
            _ => return,
        };
        self.span = span;
        self.origin = (x.clamp(0.0, 1.0 - span), y.clamp(0.0, 1.0 - span));
    }

    pub(super) fn axes(self, chart: &Chart) -> (Axis, Axis) {
        if !self.zoomed() {
            return (chart.x, chart.y);
        }
        let visible = |mut axis: Axis, start| {
            // Analytics projects values into scale coordinates before rendering.
            let (low, high) = axis.domain;
            let span = high - low;
            axis.domain = (low + start * span, low + (start + self.span) * span);
            axis
        };
        (
            visible(chart.x, self.origin.0),
            visible(chart.y, self.origin.1),
        )
    }
}

pub(super) struct ChartDisplay<'a> {
    pub(super) width: f32,
    pub(super) full_height: Option<f32>,
    pub(super) theme: &'a Theme,
    pub(super) options: GraphDisplayOptions,
    pub(super) viewport: Viewport,
    pub(super) active_contact: Rc<Cell<Option<u64>>>,
    pub(super) selected: Option<(f64, f64)>,
}

pub(super) fn render_chart(
    chart: Rc<Chart>,
    display: ChartDisplay<'_>,
    on_select: impl Fn(Vec<Sample>, &mut App) + 'static,
    on_navigate: impl Fn(Navigation, &mut App) -> bool + 'static,
) -> Div {
    let ChartDisplay {
        width,
        full_height,
        theme,
        options,
        viewport,
        active_contact,
        selected,
    } = display;
    let style = ChartTheme::from_theme(theme);
    let gap = 8.0;
    let placement = options
        .visible_legend()
        .filter(|_| !chart.series.is_empty());
    let layout = LegendLayout::new(width, gap, placement);
    let text_scale = options.text_size.scale();
    let legend_row_height = 24.0 * text_scale;
    let h = full_height.map_or_else(
        || (layout.plot_width * 0.52).clamp(190.0, 420.0),
        |budget| {
            // Leave space for the x-axis and one scrollable legend row.
            let legend = if placement.is_some() && !layout.is_side() {
                legend_row_height + gap
            } else {
                0.0
            };
            (budget - 50.0 * text_scale - legend).max(100.0)
        },
    );
    let axes @ (x, y) = viewport.axes(&chart);
    let label_size = 11.0 * text_scale;
    let title_size = 12.0 * text_scale;
    let y_ticks = ticks(y, h, label_size * 2.8);
    let y_labels = AxisConfig::left()
        .with_title(y.label)
        .with_label_font_size(label_size)
        .with_title_font_size(title_size)
        .with_title_padding(AXIS_TITLE_PADDING)
        .with_tick_size(LEVEL_TICK_SIZE)
        .with_tick_values(y_ticks.clone())
        .with_formatter(formatter(y));
    let left = vertical_gutter(chart.y, &y_labels);
    let w = (layout.plot_width - left).max(1.0);
    let xs = LinearScale::new()
        .domain(x.domain.0, x.domain.1)
        .range(0.0, f64::from(w));
    let ys = LinearScale::new()
        .domain(y.domain.0, y.domain.1)
        .range(f64::from(h), 0.0);
    let categorical = chart.categories().next().is_some();
    let x_ticks = if categorical || x.label.is_empty() {
        Vec::new()
    } else {
        ticks(x, w, label_size * 3.5)
    };
    let x_labels = AxisConfig::bottom()
        .with_title(x.label)
        .with_label_font_size(label_size)
        .with_title_font_size(title_size)
        .with_tick_values(x_ticks.clone())
        .with_formatter(formatter(x));
    let grid = GridConfig::with_lines()
        .with_vertical_values(x_ticks)
        .with_horizontal_values(y_ticks);
    let hitbox = Rc::new(Cell::new(None));
    let paint_hitbox = hitbox.clone();
    let visible = chart.clone();
    let ink = theme.text_primary;
    let marks = canvas(
        move |bounds, _, _| paint_hitbox.set(Some(bounds)),
        move |bounds, _, window, _| paint(&visible, axes, bounds, ink, options, selected, window),
    )
    .absolute()
    .inset_0();
    let interactive = chart.speaker_points().next().is_some();
    let hit_chart = chart.clone();
    let click_hitbox = hitbox.clone();
    let click_contact = active_contact.clone();
    let click = move |event: &ClickEvent, _: &mut Window, cx: &mut App| {
        let Some(hitbox) = click_hitbox.get() else {
            return;
        };
        let radius = match event {
            ClickEvent::Touch(_) => TOUCH_PICK_RADIUS,
            // UIKit probes horizontal drags with a mouse click before the finger lifts.
            ClickEvent::Mouse(_) if click_contact.get().is_none() => POINTER_PICK_RADIUS,
            ClickEvent::Mouse(_) => return,
            ClickEvent::Keyboard(_) => return,
        };
        on_select(
            hit_samples(&hit_chart, axes, hitbox, event.position(), radius),
            cx,
        );
    };
    let down = active_contact.clone();
    let end = move |event: &PointerEvent, _: &mut Window, _: &mut App| {
        if active_contact.get() == Some(event.pointer_id) {
            active_contact.set(None);
        }
    };
    let legend = placement.map(|_| {
        let compact = full_height.is_some();
        let side = layout.is_side();
        let keys = div()
            .flex()
            .when(side, |el| el.flex_col())
            .when(compact, |el| el.flex_nowrap())
            .when(!compact, |el| el.flex_wrap())
            .gap_2()
            .children(chart.series.iter().enumerate().take(16).map(|(index, s)| {
                div()
                    .flex()
                    .when(compact && !side, |el| el.flex_none().whitespace_nowrap())
                    .items_center()
                    .gap_1()
                    .child(div().w(px(11.0)).h(px(4.0)).bg(series_color(
                        index,
                        &s.label,
                        ink,
                        options.palette,
                    )))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(14.0 * text_scale))
                            .text_color(theme.text_secondary)
                            .child(s.label.clone()),
                    )
            }))
            .when(chart.series.len() > 16, |el| {
                el.child(format!("+ {} more groups", chart.series.len() - 16))
            });
        if !compact {
            return keys;
        }
        div().child(
            div()
                .id("statistics-legend")
                .debug_selector(|| "statistics-legend".into())
                .w_full()
                .when(side, |el| el.h(px(h)).overflow_y_scroll())
                .when(!side, |el| el.h(px(legend_row_height)).overflow_x_scroll())
                .child(keys),
        )
    });
    let plot = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_start()
                .child(render_compact_axis(&ys, &y_labels, h, left, &style))
                .child(
                    div()
                        .id("statistics-chart")
                        .debug_selector(|| "statistics-chart".into())
                        .role(Role::Group)
                        .aria_label(if x.label.is_empty() {
                            format!("{} chart", y.label)
                        } else {
                            format!("{} by {}", y.label, x.label)
                        })
                        .relative()
                        .w(px(w))
                        .h(px(h))
                        .overflow_hidden()
                        .bg(theme.surface)
                        .when(options.grid, |el| {
                            el.child(render_grid(&xs, &ys, &grid, w, h, &style))
                        })
                        .child(marks)
                        .when(interactive, |el| {
                            el.cursor_pointer()
                                .on_pointer_down(move |event, _, _| {
                                    down.set(Some(event.pointer_id))
                                })
                                .on_pointer_up(end.clone())
                                .on_pointer_cancel(end)
                                .on_click(click)
                        })
                        .when(full_height.is_some(), |el| {
                            bind_navigation(el, hitbox, on_navigate)
                        }),
                ),
        )
        .when(categorical || !x.label.is_empty(), |el| {
            let axis = if categorical {
                render_category_axis(&chart, &xs, w, label_size, theme.text_secondary)
                    .into_any_element()
            } else {
                render_inset_bottom_axis(&xs, &x_labels, w, &style)
            };
            el.child(
                div()
                    .flex()
                    .child(div().flex_none().w(px(left)))
                    .child(axis),
            )
        });
    layout.arrange(div().flex().flex_col().gap(px(gap)), plot, legend)
}

fn render_category_axis(
    chart: &Chart,
    scale: &LinearScale,
    width: f32,
    font_size: f32,
    color: Rgba,
) -> Div {
    // Each band is one scale unit. Leave room for at least a few characters
    // before displaying a label. Zooming widens narrow bands.
    let min_width = font_size * 3.0;
    div()
        .relative()
        .w(px(width))
        .h(px(font_size * 1.5))
        .children(chart.categories().filter_map(|(index, center, label)| {
            let left = (scale.scale(center - 0.5) as f32).max(0.0);
            let right = (scale.scale(center + 0.5) as f32).min(width);
            let span = right - left;
            (span >= min_width).then(|| {
                div()
                    .id(("statistics-category", index))
                    .debug_selector(move || format!("statistics-category-{index}"))
                    .role(Role::Paragraph)
                    .aria_label(label.to_owned())
                    .absolute()
                    .left(px(left))
                    .w(px(span))
                    .px_1()
                    .truncate()
                    .text_center()
                    .text_size(px(font_size))
                    .text_color(color)
                    .child(label.to_owned())
            })
        }))
}

fn bind_navigation(
    chart: gpui::Stateful<Div>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    navigate: impl Fn(Navigation, &mut App) -> bool + 'static,
) -> gpui::Stateful<Div> {
    let navigate = Rc::new(navigate);
    let pinch_bounds = bounds.clone();
    let pinch = navigate.clone();
    let scroll = navigate.clone();
    chart
        .tab_index(0)
        .aria_description("Use the zoom controls. When zoomed, swipe or use arrow keys to pan.")
        .capture_pinch(move |event: &PinchEvent, _, cx| {
            let Some(bounds) = pinch_bounds
                .get()
                .filter(|bounds| bounds.contains(&event.position))
            else {
                return;
            };
            if event.phase == TouchPhase::Moved {
                let offset = event.position - bounds.origin;
                let anchor = (
                    f64::from(offset.x / bounds.size.width),
                    1.0 - f64::from(offset.y / bounds.size.height),
                );
                pinch(
                    Navigation::Zoom {
                        anchor,
                        factor: 1.0 + f64::from(event.delta),
                    },
                    cx,
                );
            }
            cx.stop_propagation();
        })
        .on_scroll_wheel(move |event: &ScrollWheelEvent, _, cx| {
            let (Some(bounds), ScrollDelta::Pixels(delta)) = (bounds.get(), event.delta) else {
                return;
            };
            let pan = Navigation::Pan {
                dx: f64::from(delta.x / bounds.size.width),
                dy: -f64::from(delta.y / bounds.size.height),
            };
            if scroll(pan, cx) {
                cx.stop_propagation();
            }
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            // Move by a quarter of the current view per key press.
            const STEP: f64 = 0.25;
            let action = match event.keystroke.key.as_str() {
                "+" | "=" => Navigation::zoom(2.0),
                "-" => Navigation::zoom(0.5),
                "0" => Navigation::Reset,
                "left" => Navigation::Pan { dx: STEP, dy: 0.0 },
                "right" => Navigation::Pan { dx: -STEP, dy: 0.0 },
                "up" => Navigation::Pan { dx: 0.0, dy: -STEP },
                "down" => Navigation::Pan { dx: 0.0, dy: STEP },
                _ => return,
            };
            if navigate(action, cx) {
                cx.stop_propagation();
            }
        })
}

fn hit_samples(
    chart: &Chart,
    axes: (Axis, Axis),
    bounds: Bounds<Pixels>,
    at: Point<Pixels>,
    radius: Pixels,
) -> Vec<Sample> {
    let limit = f32::from(radius).powi(2);
    let mut hits: Vec<_> = chart
        .series
        .iter()
        .flat_map(|series| {
            let (samples, columns) = match &series.marks {
                Marks::Points(samples) => (samples.as_slice(), false),
                Marks::Columns(samples) => (samples.as_slice(), true),
                _ => (&[][..], false),
            };
            samples.iter().filter_map(move |sample| {
                let mut hit = project(axes, bounds, sample.xy);
                if columns {
                    let base = project(axes, bounds, (sample.xy.0, bar_baseline(chart.y))).y;
                    hit.y = at.y.clamp(hit.y.min(base), hit.y.max(base));
                }
                if !bounds.contains(&hit) {
                    return None;
                }
                let distance = f32::from(hit.x - at.x).powi(2) + f32::from(hit.y - at.y).powi(2);
                (distance <= limit).then(|| {
                    // The highlighted frontier marker is drawn above other points.
                    let on_frontier = chart.frontier.iter().any(|p| p.name == sample.name);
                    (distance, !on_frontier, sample)
                })
            })
        })
        .collect();
    hits.sort_unstable_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.name.cmp(&b.2.name))
    });
    let mut seen = HashSet::new();
    hits.into_iter()
        .filter(|(_, _, sample)| seen.insert(sample.name.as_str()))
        .map(|(_, _, sample)| sample.clone())
        .collect()
}

fn vertical_gutter(axis: Axis, labels: &AxisConfig) -> f32 {
    let (low, high) = axis.domain;
    // Keep room for the full range and the precision at maximum zoom.
    let detailed = Axis {
        domain: (low, low + (high - low) * MIN_SPAN),
        ..axis
    };
    // Include values just inside the endpoints. Whole numbers can be shorter
    // than the nearby fractional tick labels shown while zoomed in.
    let hundredth = 0.01_f64.min((high - low) / 2.0);
    let ends = labels
        .clone()
        .with_tick_values(vec![low, low + hundredth, high - hundredth, high]);
    compact_axis_width(labels)
        .max(compact_axis_width(
            &ends.clone().with_formatter(formatter(axis)),
        ))
        .max(compact_axis_width(
            &ends.with_formatter(formatter(detailed)),
        ))
}

fn ticks(axis: Axis, span: f32, label_space: f32) -> Vec<f64> {
    let (a, b) = axis.domain;
    let count = ((span / label_space) as usize).clamp(2, 10);
    let mut ticks = if axis.scale == Scale::Log && b - a >= 0.5 {
        let multiples = if b - a < 2.5 {
            &[1.0_f64, 2.0, 5.0][..]
        } else {
            &[1.0][..]
        };
        let min_spacing = (b - a) / count as f64;
        let mut ticks = Vec::new();
        for decade in a.floor() as i32..=b.floor() as i32 {
            for &multiple in multiples {
                let tick = f64::from(decade) + multiple.log10();
                if (a..=b).contains(&tick)
                    && ticks
                        .last()
                        .is_none_or(|previous| tick - previous >= min_spacing * 0.8)
                {
                    ticks.push(tick);
                }
            }
        }
        ticks
    } else {
        LinearScale::new()
            .domain(axis.scale.value(a), axis.scale.value(b))
            .ticks(count)
            .into_iter()
            .filter_map(|tick| axis.scale.position(tick))
            .collect()
    };
    if axis.label == "Count" {
        for tick in &mut ticks {
            *tick = tick.round();
        }
        ticks.retain(|tick| (a..=b).contains(tick));
        ticks.dedup();
    }
    ticks
}

fn formatter(axis: Axis) -> fn(f64) -> String {
    if axis.scale == Scale::Log {
        |v| number_label(10_f64.powf(v))
    } else if axis.label == "Count" {
        |v| format!("{v:.0}")
    } else if axis.domain.1 - axis.domain.0 < 0.5 {
        |v| decimal_label(v, 2)
    } else {
        number_label
    }
}

fn number_label(value: f64) -> String {
    if value.abs() >= 1000.0 {
        format!("{}k", decimal_label(value / 1000.0, 1))
    } else if value.abs() >= 100.0 {
        format!("{value:.0}")
    } else if value != 0.0 && value.abs() < 0.01 {
        format!("{value:.2e}")
    } else if value.abs() < 1.0 {
        decimal_label(value, 2)
    } else {
        decimal_label(value, 1)
    }
}

fn decimal_label(value: f64, precision: usize) -> String {
    let mut label = format!("{value:.precision$}");
    label.truncate(label.trim_end_matches('0').trim_end_matches('.').len());
    label
}

fn project(
    (x_axis, y_axis): (Axis, Axis),
    bounds: Bounds<Pixels>,
    (x, y): (f64, f64),
) -> Point<Pixels> {
    let (x0, x1) = x_axis.domain;
    let (y0, y1) = y_axis.domain;
    point(
        bounds.origin.x + bounds.size.width * ((x - x0) / (x1 - x0)) as f32,
        bounds.origin.y + bounds.size.height * ((y1 - y) / (y1 - y0)) as f32,
    )
}

fn series_color(i: usize, label: &str, ink: Rgba, palette: GraphPalette) -> Rgba {
    if let Some(color) = palette.color(i) {
        return color.to_rgba();
    }
    match label {
        "Pareto (best value)" => rgb(0xe04e42),
        "Pareto (worst value)" => rgb(0x32954c),
        "Trend line" => ink,
        _ => rgb(COLORS[i % COLORS.len()]),
    }
}

fn bar_baseline(axis: Axis) -> f64 {
    if axis.scale == Scale::Log {
        axis.domain.0
    } else {
        axis.domain.0.max(0.0)
    }
}

fn paint(
    chart: &Chart,
    axes: (Axis, Axis),
    bounds: Bounds<Pixels>,
    ink: Rgba,
    options: GraphDisplayOptions,
    selected: Option<(f64, f64)>,
    window: &mut Window,
) {
    let coord = |p| project(axes, bounds, p);
    let stroke = Some(px(1.8 * options.line_width.scale()));
    for (i, series) in chart.series.iter().enumerate() {
        let color = series_color(i, &series.label, ink, options.palette);
        match &series.marks {
            Marks::Points(samples) => {
                for sample in samples {
                    let p = coord(sample.xy);
                    if !bounds.contains(&p) {
                        continue;
                    }
                    rect(
                        window,
                        point(p.x - px(2.5), p.y - px(2.5)),
                        point(p.x + px(2.5), p.y + px(2.5)),
                        color.opacity(0.72),
                    );
                }
            }
            Marks::Columns(samples) => {
                let baseline = bar_baseline(chart.y);
                let half = px(2.0);
                for sample in samples {
                    let p = coord(sample.xy);
                    let base = coord((sample.xy.0, baseline));
                    rect(
                        window,
                        point(p.x - half, p.y),
                        point(p.x + half, base.y),
                        color.opacity(0.8),
                    );
                }
            }
            Marks::Bins { bins, .. } => {
                for bin in bins {
                    let count = bin.members.len();
                    if count > 0 {
                        rect(
                            window,
                            coord((bin.lower, count as f64)),
                            coord((bin.upper, 0.0)),
                            color.opacity(0.48),
                        );
                    }
                }
            }
            Marks::Line(points) => path(window, points.iter().copied().map(&coord), color, stroke),
            Marks::Violin { points, summary } if summary.quantiles[0] == summary.quantiles[4] => {
                // A constant group has no fill area. Keep its value visible.
                if let Some((&left, &right)) = points.first().zip(points.last()) {
                    rect(window, coord(left), coord(right), color);
                }
            }
            Marks::Violin { points, .. } => path(
                window,
                points.iter().copied().map(&coord),
                color.opacity(0.52),
                None,
            ),
            Marks::Box { summary } => {
                let [low, q1, median, q3, high] = summary.quantiles;
                let x = summary.center;
                path(window, [coord((x, low)), coord((x, high))], color, stroke);
                rect(
                    window,
                    coord((x - 0.25, q3)),
                    coord((x + 0.25, q1)),
                    color.opacity(0.52),
                );
                path(
                    window,
                    [coord((x - 0.25, median)), coord((x + 0.25, median))],
                    color,
                    stroke,
                );
            }
        }
    }
    let frontier_color = chart
        .series
        .iter()
        .position(|series| series.label == "Pareto (best value)")
        .map_or(rgb(0xe04e42), |i| {
            series_color(i, &chart.series[i].label, ink, options.palette)
        });
    for sample in &chart.frontier {
        let p = coord(sample.xy);
        rect(
            window,
            point(p.x - px(4.0), p.y - px(4.0)),
            point(p.x + px(4.0), p.y + px(4.0)),
            frontier_color,
        );
    }
    if let Some(selected) = selected {
        let center = coord(selected);
        let radius = px(7.0);
        let steps = (0..=32).map(|step| {
            let angle = std::f32::consts::TAU * step as f32 / 32.0;
            point(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            )
        });
        path(window, steps, ink, Some(px(1.8)));
    }
}

fn rect(window: &mut Window, a: Point<Pixels>, b: Point<Pixels>, color: Rgba) {
    let origin = point(a.x.min(b.x), a.y.min(b.y));
    let size = size(
        (a.x - b.x).abs().max(px(1.0)),
        (a.y - b.y).abs().max(px(1.0)),
    );
    window.paint_quad(fill(Bounds { origin, size }, color));
}

fn path(
    window: &mut Window,
    points: impl IntoIterator<Item = Point<Pixels>>,
    color: Rgba,
    stroke: Option<Pixels>,
) {
    let mut points = points.into_iter();
    let Some(first) = points.next() else {
        return;
    };
    let mut path = match stroke {
        Some(width) => PathBuilder::stroke(width),
        None => PathBuilder::fill(),
    };
    path.move_to(first);
    for point in points {
        path.line_to(point);
    }
    if stroke.is_none() {
        path.close();
    }
    if let Ok(done) = path.build() {
        window.paint_path(done, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::Series;

    #[test]
    fn touch_picks_more_of_a_cluster_and_ties_keep_each_speaker() {
        let sample = |name: &str, x| Sample {
            name: name.into(),
            xy: (x, 0.5),
        };
        let axis = Axis {
            label: "Score",
            scale: Scale::Linear,
            domain: (0.0, 1.0),
        };
        let chart = Chart {
            x: axis,
            y: axis,
            series: vec![
                Series {
                    label: "A".into(),
                    marks: Marks::Points(vec![
                        sample("Alpha", 0.4),
                        sample("Frontier", 0.4),
                        sample("Nearby", 0.59),
                        sample("Far", 0.75),
                    ]),
                },
                Series {
                    label: "B".into(),
                    marks: Marks::Points(vec![sample("Alpha", 0.45)]),
                },
            ],
            sample_count: 5,
            frontier: vec![sample("Frontier", 0.4)],
        };
        let bounds = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(100.0), px(100.0)),
        };
        let at = point(px(40.0), px(50.0));
        let names = |radius| {
            hit_samples(&chart, (chart.x, chart.y), bounds, at, radius)
                .into_iter()
                .map(|sample| sample.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(POINTER_PICK_RADIUS), ["Frontier", "Alpha"]);
        assert_eq!(names(TOUCH_PICK_RADIUS), ["Frontier", "Alpha", "Nearby"]);
    }
}
