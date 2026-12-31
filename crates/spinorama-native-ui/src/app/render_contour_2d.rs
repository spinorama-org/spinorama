use super::{SpinoramaApp, contour_views, frequency_panel, navigation};
use crate::render::plot_text::{
    compact_axis_width, render_axis, render_compact_axis, render_glyph_text,
};
use crate::types::Colormap;
use crate::utils::ChartTheme;
use d3rs::axis::AxisConfig;
use d3rs::grid::{GridConfig, render_grid};
use d3rs::scale::LinearScale;
use d3rs::text::GlyphTextConfig;
use gpui::prelude::*;
use gpui::*;
use gpui_design::DesignSystem;
use gpui_ui_kit::theme::Theme;
use std::sync::Arc;

impl SpinoramaApp {
    /// Render a resampled contour map from the measurement grid.
    pub(super) fn render_contour_from_contour_data(
        &self,
        title: &str,
        colormap: Colormap,
        ds: &DesignSystem,
        theme: &Theme,
        probe: Option<(contour_views::ContourAxes, &mut Context<Self>)>,
    ) -> Option<Div> {
        let axis_theme = ChartTheme::from_theme(theme);

        let contour_data = self.active_contour_data()?;
        let interactive = probe.is_some();
        let texture_axes = probe.as_ref().map(|(axes, _)| *axes);

        let freq_count = contour_data.freq_count;
        let angle_count = contour_data.angle_count;

        if freq_count == 0 || angle_count == 0 {
            return None;
        }

        // Get actual angle range from data
        let angle_min = contour_data
            .angles
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let angle_max = contour_data
            .angles
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);

        // Get frequency range from data
        let freq_min = contour_data
            .freq
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let freq_max = contour_data
            .freq
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);

        // Fixed axis ranges based on data or reasonable defaults
        let log_freq_min = freq_min.max(20.0).ln();
        let log_freq_max = freq_max.min(20000.0).ln();
        let raster_axes =
            texture_axes.or_else(|| contour_views::ContourAxes::from_grid(contour_data));

        // Keep a constant 1.6 width/height ratio on desktop/static pictures,
        // and a taller 1.25 aspect on narrow portrait screens so the angle axis
        // keeps readable height without leaving empty space below the plot.
        let max_h = if self.chart_only {
            self.content_height * 0.72
        } else if self.page == navigation::Page::Speaker {
            self.content_height * 0.65
        } else {
            self.content_height * 0.58
        };
        let contour_aspect = if !self.chart_only
            && self.content_width < frequency_panel::NARROW_PORTRAIT_WIDTH
            && self.content_height >= self.content_width
        {
            frequency_panel::PORTRAIT_PLOT_ASPECT
        } else {
            spinorama_dsp::plot_style::CONTOUR_FRAME_ASPECT
        };
        let (fitted_w, desired_height) = spinorama_dsp::plot_style::fit_aspect_box(
            self.content_width,
            max_h,
            contour_aspect,
            frequency_panel::MIN_FIELD_HEIGHT,
        );
        let available_width = fitted_w.max(self.content_width.min(220.0));
        let font_scale = (available_width / 800.0).clamp(0.7, 1.2);
        let display = self.speaker_display();
        let colors = contour_views::ContourColors {
            palette: colormap,
            bands: interactive && display.contour_bands,
        };
        let text_scale = display.text_size.scale();
        let label_sz = if probe.is_some() {
            11.0
        } else {
            (10.0 * font_scale).round()
        } * text_scale;
        let title_sz = if probe.is_some() {
            12.0
        } else {
            (12.0 * font_scale).round()
        } * text_scale;
        let compact = self.compact_contour_plot() || self.compact_contour_views();
        let gap = if compact {
            ds.spacing.control_gap
        } else {
            ds.spacing.section_gap
        };

        // Frequency ticks stay on the same log grid as the field.
        let freq_ticks: Vec<f64> = (1..=9)
            .map(|i| f64::from(i) * 100.0)
            .chain((1..=9).map(|i| f64::from(i) * 1000.0))
            .chain([10_000.0, 20_000.0])
            .filter(|&f| f >= freq_min / 1.05 && f <= freq_max * 1.05)
            .map(f64::ln)
            .collect();
        let angle_axis_estimate = contour_angle_axis_width(&contour_angle_axis_config(
            label_sz,
            title_sz,
            vec![angle_min, angle_max],
        ));
        let frequency_labels = if texture_axes.is_some() {
            let plot_width = available_width - angle_axis_estimate;
            let minimum_gap = f64::from(label_sz * 3.2 / plot_width.max(1.0));
            let marks = [
                20.0_f64, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0,
            ];
            let mut previous = f64::NEG_INFINITY;
            let labels: Vec<_> = marks
                .into_iter()
                .map(f64::ln)
                .filter(|&f| (log_freq_min..=log_freq_max + 0.001).contains(&f))
                .filter(|&f| {
                    let spaced = (f - previous) / (log_freq_max - log_freq_min) >= minimum_gap;
                    if spaced {
                        previous = f;
                    }
                    spaced
                })
                .collect();
            if labels.is_empty() {
                vec![log_freq_min, log_freq_max]
            } else {
                labels
            }
        } else {
            freq_ticks.clone()
        };
        let frequency_axis = AxisConfig::bottom()
            .with_tick_values(frequency_labels)
            .with_formatter(|log_f| {
                let f = log_f.exp();
                if f >= 1000.0 {
                    format!("{:.0}k", f / 1000.0)
                } else {
                    format!("{f:.0}")
                }
            })
            .with_title("Frequency (Hz)")
            .with_label_font_size(label_sz)
            .with_title_font_size(title_sz);

        let side_colorbar = interactive
            && display.colorbar
            && available_width >= 680.0
            && available_width > self.content_height;
        let auto_thickness = if side_colorbar {
            10.0
        } else {
            (9.0 * font_scale).clamp(7.0, 10.0)
        };
        let colorbar_thickness = display.contour_scale_thickness.pixels(auto_thickness);
        let colorbar_gap = if side_colorbar { 4.0 } else { gap };
        let colorbar_column = vertical_colorbar_column(colorbar_thickness, label_sz);
        let chart_width = if self.chart_only {
            available_width
        } else {
            (available_width
                - angle_axis_estimate
                - if side_colorbar {
                    colorbar_column + colorbar_gap + 2.0
                } else {
                    0.0
                })
            .max(1.0)
        };
        let colorbar_layout = ColorbarLayout::new(
            display,
            self.content_width,
            chart_width * 0.75,
            label_sz,
            auto_thickness,
            compact.then_some(gap),
        );
        let (chart_width, chart_height) = if compact {
            let colorbar = if display.colorbar && !side_colorbar {
                gap + colorbar_layout.height()
            } else {
                0.0
            };
            let available = (self.content_height
                - frequency_panel::graph_picker_height(ds)
                - gap
                - frequency_axis.total_size()
                - colorbar)
                .max(1.0);
            let min_h = (frequency_panel::MIN_FIELD_HEIGHT - 24.0)
                .min(available)
                .max(1.0);
            let (fw, fh) = spinorama_dsp::plot_style::fit_aspect_box(
                chart_width,
                desired_height.min(available),
                spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
                min_h,
            );
            (fw.max(chart_width.min(180.0)), fh)
        } else {
            let field_aspect = frequency_panel::plot_aspect_for_viewport(
                self.content_width,
                self.content_height,
                self.chart_only,
            );
            spinorama_dsp::plot_style::fit_aspect_box(
                chart_width,
                desired_height,
                field_aspect,
                frequency_panel::MIN_FIELD_HEIGHT,
            )
        };

        let angle_ticks: Vec<f64> = (-180..=180)
            .step_by(30)
            .map(f64::from)
            .filter(|&a| a >= angle_min && a <= angle_max)
            .collect();
        let angle_labels = if compact {
            let step = (((angle_max - angle_min) / 30.0)
                * f64::from((label_sz + 3.0) / chart_height))
            .ceil()
            .max(1.0)
                * 30.0;
            angle_ticks
                .iter()
                .copied()
                .filter(|a| a % step == 0.0)
                .collect()
        } else {
            angle_ticks.clone()
        };
        let angle_axis_config = contour_angle_axis_config(label_sz, title_sz, angle_labels);
        let angle_axis_width = contour_angle_axis_width(&angle_axis_config);

        // Create scales with data-driven ranges
        let freq_scale = LinearScale::new()
            .domain(log_freq_min, log_freq_max)
            .range(0.0, f64::from(chart_width));

        let angle_scale = LinearScale::new()
            .domain(angle_min, angle_max)
            .range(0.0, f64::from(chart_height));

        let field = div()
            .w(px(chart_width))
            .h(px(chart_height))
            .relative()
            .bg(theme.surface)
            .when_some(
                raster_axes.and_then(|axes| self.contour_texture(axes, colors)),
                |el, raster| {
                    el.child(
                        img(raster)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                },
            )
            // Grid over the filled field, aligned
            // with the axis ticks.
            .child(render_grid(
                &freq_scale,
                &angle_scale,
                &GridConfig::lines_only()
                    .with_vertical_values(freq_ticks.clone())
                    .with_horizontal_values(angle_ticks.clone()),
                chart_width,
                chart_height,
                &axis_theme,
            ));
        let show_title = !compact && probe.is_none();
        let field = if let Some((axes, cx)) = probe {
            self.bind_contour_map(field, axes, cx)
        } else {
            field
        };

        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(gap))
                .when(show_title, |el| {
                    el.child(
                        div()
                            .text_size(px(ds.typography.large_size * font_scale))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(title.to_string()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .gap(px(colorbar_gap))
                        .when(side_colorbar, |el| el.pr(px(2.0)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .child(render_compact_axis(
                                            &angle_scale,
                                            &angle_axis_config,
                                            chart_height,
                                            angle_axis_width,
                                            &axis_theme,
                                        ))
                                        .child(field),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .child(
                                            div()
                                                .when(!self.chart_only, |el| el.flex_none())
                                                .w(px(angle_axis_width)),
                                        )
                                        .child(render_axis(
                                            &freq_scale,
                                            &frequency_axis,
                                            chart_width,
                                            &axis_theme,
                                        )),
                                ),
                        )
                        .when(side_colorbar, |el| {
                            el.child(render_vertical_colorbar(
                                colorbar_layout,
                                colors,
                                chart_height,
                                colorbar_column,
                                true,
                                theme,
                            ))
                        }),
                )
                .when(display.colorbar && !side_colorbar, |el| {
                    el.child(render_contour_colorbar(
                        colorbar_layout,
                        interactive,
                        ColorbarColors::Contour(colors),
                        theme,
                    ))
                }),
        )
    }
}

pub(super) fn vertical_colorbar_column(thickness: f32, font: f32) -> f32 {
    let title_w = (font * 3.8).ceil();
    let bar_and_ticks = thickness + 4.0 + (font * 2.1).ceil();
    bar_and_ticks.max(title_w).ceil()
}

pub(super) fn render_vertical_colorbar(
    layout: ColorbarLayout,
    colors: contour_views::ContourColors,
    height: f32,
    column: f32,
    with_debug_ids: bool,
    theme: &Theme,
) -> Div {
    let font = layout.font;
    let title_h = (font * 1.35).ceil();
    let length = layout.width.min((height - title_h - 4.0).max(40.0));
    let palette = colors.palette.color_scale();
    let fractions: Vec<_> = colors.colorbar_fractions().collect();
    let labels = if length < font * 11.0 {
        &[3, -12, -30][..]
    } else {
        &[3, -3, -9, -15, -21, -27, -30][..]
    };
    let gradient = div()
        .when(with_debug_ids, |el| {
            el.debug_selector(|| "contour-colorbar-gradient".into())
        })
        .w(px(layout.thickness))
        .h(px(length))
        .border_1()
        .border_color(theme.border_hover)
        .flex()
        .flex_col()
        .children(
            fractions
                .into_iter()
                .rev()
                .map(|fraction| div().w_full().flex_1().bg(palette(fraction).to_rgba())),
        );
    div()
        .when(with_debug_ids, |el| {
            el.debug_selector(|| "contour-colorbar".into())
        })
        .flex()
        .flex_col()
        .justify_center()
        .gap_1()
        .flex_none()
        .w(px(column))
        .child(
            div()
                .text_size(px(font))
                .line_height(px(font * 1.15))
                .whitespace_nowrap()
                .text_color(theme.text_secondary)
                .child("dB SPL"),
        )
        .child(
            div().flex().gap_1().child(gradient).child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(length))
                    .children(labels.iter().map(|value| {
                        let fraction = (3 - value) as f32 / 33.0;
                        let top =
                            (length * fraction - font / 2.0).clamp(0.0, (length - font).max(0.0));
                        div()
                            .absolute()
                            .top(px(top))
                            .text_size(px(font))
                            .line_height(px(font))
                            .whitespace_nowrap()
                            .text_color(theme.text_primary)
                            .child(value.to_string())
                    })),
            ),
        )
}

#[derive(Clone, Copy)]
pub(super) enum ColorbarColors {
    Contour(contour_views::ContourColors),
    RelativeContour(contour_views::ContourColors),
}

#[derive(Clone, Copy)]
pub(super) struct ColorbarLayout {
    width: f32,
    font: f32,
    thickness: f32,
    inline_gap: Option<f32>,
}

impl ColorbarLayout {
    const LABEL_GAP: f32 = 2.0;

    pub(super) fn new(
        display: crate::types::GraphDisplayOptions,
        available: f32,
        auto_width: f32,
        font: f32,
        auto_thickness: f32,
        inline_gap: Option<f32>,
    ) -> Self {
        let width = display.contour_scale_length.width(available, auto_width);
        Self {
            width,
            font,
            thickness: display.contour_scale_thickness.pixels(auto_thickness),
            // Leave room for the SPL unit when it appears beside the scale.
            inline_gap: inline_gap.filter(|&gap| width + 6.0 * font + gap <= available),
        }
    }

    pub(super) fn thickness(self) -> f32 {
        self.thickness
    }

    pub(super) fn height(self) -> f32 {
        let strip_and_ticks = self.thickness + self.font * 1.4 + Self::LABEL_GAP;
        let title = (self.font * 1.25).ceil();
        if self.inline_gap.is_some() {
            strip_and_ticks.max(title)
        } else {
            strip_and_ticks + Self::LABEL_GAP + title
        }
    }
}

pub(super) fn render_contour_colorbar(
    layout: ColorbarLayout,
    interactive: bool,
    colors: ColorbarColors,
    theme: &Theme,
) -> Div {
    let ColorbarLayout {
        width: bar_w,
        font: font_sz,
        thickness,
        inline_gap,
    } = layout;
    let font_config = GlyphTextConfig::horizontal(font_sz, Hsla::from(theme.text_primary));
    let colorbar_gap = ColorbarLayout::LABEL_GAP;
    let colorbar_tick_height = font_sz * 1.4;
    let colorbar_title_height = (font_sz * 1.25).ceil();
    let (colors, unit) = match colors {
        ColorbarColors::Contour(colors) => (colors, "dB (SPL)"),
        ColorbarColors::RelativeContour(colors) => (colors, "dB re on-axis"),
    };
    let scale = colors.palette.color_scale();
    let bar = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(colorbar_gap))
        .child(
            div()
                .id("contour-colorbar-gradient")
                .debug_selector(|| "contour-colorbar-gradient".into())
                .w(px(bar_w))
                .h(px(thickness))
                .flex()
                .children(colors.colorbar_fractions().map(|fraction| {
                    let color = scale(fraction);
                    let (r, g, b) = (
                        (color.r * 255.0).round() as u32,
                        (color.g * 255.0).round() as u32,
                        (color.b * 255.0).round() as u32,
                    );
                    div().flex_1().h_full().bg(rgb((r << 16) | (g << 8) | b))
                })),
        )
        .child(
            div()
                .relative()
                .w(px(bar_w))
                .h(px(colorbar_tick_height))
                .children(
                    if interactive && bar_w < 12.0 * font_sz {
                        vec![-30, 3]
                    } else if interactive && bar_w < 18.0 * font_sz {
                        vec![-30, -15, 3]
                    } else if interactive && bar_w < 31.0 * font_sz {
                        if colors.bands {
                            vec![-30, -21, -12, -3, 3]
                        } else {
                            vec![-30, -20, -10, 0, 3]
                        }
                    } else {
                        (-30..=3).step_by(3).collect::<Vec<_>>()
                    }
                    .into_iter()
                    .map(|value| {
                        let label = format!("{value}");
                        let half_w = label.len() as f32 * font_sz * 0.28;
                        let mark = if interactive {
                            bar_w * (value + 30) as f32 / 33.0
                        } else {
                            bar_w * ((value + 30) / 3) as f32 / 11.0
                        };
                        let left = (mark - half_w).clamp(0.0, (bar_w - half_w * 2.0).max(0.0));
                        div()
                            .absolute()
                            .left(px(left))
                            .child(render_glyph_text(&label, &font_config))
                    }),
                ),
        );
    let title = render_glyph_text(unit, &font_config);
    if let Some(gap) = inline_gap {
        div().child(
            div()
                .id("contour-colorbar")
                .debug_selector(|| "contour-colorbar".into())
                .flex()
                .items_center()
                .justify_center()
                .gap(px(gap))
                .child(div().h(px(colorbar_title_height)).child(title))
                .child(bar),
        )
    } else if interactive {
        bar.child(div().h(px(colorbar_title_height)).child(title))
    } else {
        bar.child(title)
    }
}

/// Bracket `v` in a monotonic axis, returning the lower index and the
/// fraction toward the next sample. Works for ascending and
/// descending axes; positions outside the axis clamp to the ends.
pub(super) fn axis_bracket(axis: &[f64], v: f64) -> (usize, f64) {
    if axis.len() < 2 {
        return (0, 0.0);
    }
    let ascending = axis[axis.len() - 1] >= axis[0];
    let idx = if ascending {
        axis.partition_point(|a| *a < v)
    } else {
        axis.partition_point(|a| *a > v)
    };
    let lo = idx.saturating_sub(1).min(axis.len() - 2);
    let span = axis[lo + 1] - axis[lo];
    let t = if span == 0.0 {
        0.0
    } else {
        ((v - axis[lo]) / span).clamp(0.0, 1.0)
    };
    (lo, t)
}

pub(super) fn interpolate_spl(left: f64, right: f64, fraction: f64) -> f64 {
    // Unused endpoints must not erase an exact sample beside a gap.
    if fraction == 0.0 {
        left
    } else if fraction == 1.0 {
        right
    } else {
        left + (right - left) * fraction
    }
}

pub(super) fn sample_contour_triangle(values: [f64; 4], x: f64, y: f64) -> f64 {
    // Match the mesh split and keep the measured triangle beside a gap.
    let diagonal = x + y;
    let weights = if !values[1].is_finite() || !values[2].is_finite() {
        [1.0 - x.max(y), (x - y).max(0.0), (y - x).max(0.0), x.min(y)]
    } else if diagonal <= 1.0 {
        [1.0 - diagonal, x, y, 0.0]
    } else {
        [0.0, 1.0 - y, 1.0 - x, diagonal - 1.0]
    };
    values
        .into_iter()
        .zip(weights)
        .filter(|&(_, weight)| weight > 0.0)
        .map(|(value, weight)| value * weight)
        .sum()
}

pub(super) fn sample_contour_cell(values: [f64; 4], x: f64, y: f64) -> f64 {
    let [top_left, top_right, bottom_left, bottom_right] = values;
    let top = interpolate_spl(top_left, top_right, x);
    let bottom = interpolate_spl(bottom_left, bottom_right, x);
    let bilinear = interpolate_spl(top, bottom, y);
    if bilinear.is_finite() || values.iter().filter(|value| value.is_finite()).count() < 3 {
        bilinear
    } else {
        // Require a measured triangle before interpolating on the cell diagonal.
        sample_contour_triangle(values, x, y)
    }
}

pub(super) fn sample_spl_field(
    xs: &[f64],
    ys: &[f64],
    values: &[f64],
    out_xs: &[f64],
    out_ys: &[f64],
) -> Vec<f64> {
    let width = xs.len();
    let x_brackets: Vec<_> = out_xs.iter().map(|x| axis_bracket(xs, *x)).collect();
    let mut out = Vec::with_capacity(out_xs.len() * out_ys.len());
    for y in out_ys {
        let (ylo, ty) = axis_bracket(ys, *y);
        let row0 = ylo * width;
        let row1 = (ylo + 1).min(ys.len() - 1) * width;
        for (xlo, tx) in &x_brackets {
            let xhi = (*xlo + 1).min(width - 1);
            let cell = [
                values[row0 + xlo],
                values[row0 + xhi],
                values[row1 + xlo],
                values[row1 + xhi],
            ];
            let v = sample_contour_cell(cell, *tx, ty);
            out.push(v);
        }
    }
    out
}

/// Render a full 2D contour preview (heatmap, overlaid grid, angle/frequency axes,
/// and SPL colorbar) sized to fit an embedded gallery or details card.
pub(super) fn render_contour_2d_preview(
    contour_data: &crate::api::ContourPlotData,
    raster: Arc<RenderImage>,
    display: crate::types::GraphDisplayOptions,
    (width, height): (f32, f32),
    theme: &Theme,
) -> Div {
    let axis_theme = ChartTheme::from_theme(theme);
    let angle_min = contour_data
        .angles
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let angle_max = contour_data
        .angles
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let freq_min = contour_data
        .freq
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let freq_max = contour_data
        .freq
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    if !angle_min.is_finite()
        || !angle_max.is_finite()
        || !freq_min.is_finite()
        || !freq_max.is_finite()
        || angle_min >= angle_max
        || freq_min >= freq_max
    {
        return div()
            .size_full()
            .child(img(raster).size_full().object_fit(ObjectFit::Contain));
    }

    let log_freq_min = freq_min.max(20.0).ln();
    let log_freq_max = freq_max.min(20000.0).ln();
    let card_scale = (width / 460.0).clamp(0.78, 1.0);
    let text_scale = display.text_size.scale() * card_scale;
    let label_sz = (11.0 * text_scale).round().max(8.0);
    let title_sz = (12.0 * text_scale).round().max(9.0);
    let gap = 4.0_f32;
    let colors = contour_views::ContourColors {
        palette: display.contour_palette,
        bands: display.contour_bands,
    };

    let angle_axis_estimate = contour_angle_axis_width(&contour_angle_axis_config(
        label_sz,
        title_sz,
        vec![angle_min, angle_max],
    ));
    let chart_width = (width - angle_axis_estimate - 8.0).max(40.0);

    let colorbar_layout = ColorbarLayout::new(
        display,
        width.max(40.0),
        (chart_width * 0.78).max(80.0),
        (label_sz * 0.92).round().max(8.0),
        (8.0 * card_scale).round().max(7.0),
        Some(gap),
    );
    let colorbar_height = if display.colorbar {
        gap + colorbar_layout.height()
    } else {
        0.0
    };

    let freq_ticks: Vec<f64> = (1..=9)
        .map(|i| f64::from(i) * 100.0)
        .chain((1..=9).map(|i| f64::from(i) * 1000.0))
        .chain([10_000.0, 20_000.0])
        .filter(|&f| f >= freq_min / 1.05 && f <= freq_max * 1.05)
        .map(f64::ln)
        .collect();
    let minimum_gap = f64::from(label_sz * 3.2 / chart_width.max(1.0));
    let marks = [
        20.0_f64, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0,
    ];
    let mut previous = f64::NEG_INFINITY;
    let frequency_labels: Vec<f64> = marks
        .into_iter()
        .map(f64::ln)
        .filter(|&f| (log_freq_min..=log_freq_max + 0.001).contains(&f))
        .filter(|&f| {
            let spaced = (f - previous) / (log_freq_max - log_freq_min).max(1e-6) >= minimum_gap;
            if spaced {
                previous = f;
            }
            spaced
        })
        .collect();
    let frequency_labels = if frequency_labels.is_empty() {
        vec![log_freq_min, log_freq_max]
    } else {
        frequency_labels
    };
    let frequency_axis = AxisConfig::bottom()
        .with_tick_values(frequency_labels)
        .with_formatter(|log_f| {
            let f = log_f.exp();
            if f >= 1000.0 {
                format!("{:.0}k", f / 1000.0)
            } else {
                format!("{f:.0}")
            }
        })
        .with_title("Frequency (Hz)")
        .with_label_font_size(label_sz)
        .with_title_font_size(title_sz);

    let chart_height = (height - frequency_axis.total_size() - colorbar_height - gap).max(40.0);

    let angle_ticks: Vec<f64> = (-180..=180)
        .step_by(30)
        .map(f64::from)
        .filter(|&a| a >= angle_min && a <= angle_max)
        .collect();
    let angle_step = (((angle_max - angle_min) / 30.0)
        * f64::from((label_sz + 3.0) / chart_height.max(1.0)))
    .ceil()
    .max(1.0)
        * 30.0;
    let angle_labels: Vec<f64> = angle_ticks
        .iter()
        .copied()
        .filter(|a| a % angle_step == 0.0)
        .collect();
    let angle_axis_config = contour_angle_axis_config(label_sz, title_sz, angle_labels);
    let angle_axis_width = contour_angle_axis_width(&angle_axis_config);

    let freq_scale = LinearScale::new()
        .domain(log_freq_min, log_freq_max)
        .range(0.0, f64::from(chart_width));
    let angle_scale = LinearScale::new()
        .domain(angle_min, angle_max)
        .range(0.0, f64::from(chart_height));

    let field = div()
        .w(px(chart_width))
        .h(px(chart_height))
        .relative()
        .bg(theme.surface)
        .child(
            img(raster)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill),
        )
        .when(display.grid, |el| {
            el.child(render_grid(
                &freq_scale,
                &angle_scale,
                &GridConfig::lines_only()
                    .with_vertical_values(freq_ticks.clone())
                    .with_horizontal_values(angle_ticks.clone()),
                chart_width,
                chart_height,
                &axis_theme,
            ))
        });

    div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(gap))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .child(render_compact_axis(
                            &angle_scale,
                            &angle_axis_config,
                            chart_height,
                            angle_axis_width,
                            &axis_theme,
                        ))
                        .child(field),
                )
                .child(
                    div()
                        .flex()
                        .child(div().flex_none().w(px(angle_axis_width)))
                        .child(render_axis(
                            &freq_scale,
                            &frequency_axis,
                            chart_width,
                            &axis_theme,
                        )),
                ),
        )
        .when(display.colorbar, |el| {
            el.child(render_contour_colorbar(
                colorbar_layout,
                true,
                ColorbarColors::Contour(colors),
                theme,
            ))
        })
}

/// Left angle-axis configuration for contour charts. The frequency
/// axis below the field is offset by [`contour_angle_axis_width`],
/// so both the left axis and spacer stay aligned while keeping the
/// vertical title snug against the degree labels.
pub(super) fn contour_angle_axis_config(
    label_sz: f32,
    title_sz: f32,
    ticks: Vec<f64>,
) -> AxisConfig {
    AxisConfig::left()
        .with_tick_values(ticks)
        .with_formatter(|v| format!("{v:.0}°"))
        .with_title("Angle (deg)")
        .with_label_font_size(label_sz)
        .with_title_font_size(title_sz)
        .with_tick_size(4.0)
        .with_tick_padding(2.0)
        .with_title_padding(crate::render::AXIS_TITLE_PADDING)
}

/// Tight pixel width for a contour angle axis, measured from its actual tick
/// labels instead of `AxisConfig::total_size()`'s hardcoded 60 px label slot.
pub(super) fn contour_angle_axis_width(axis: &AxisConfig) -> f32 {
    if axis.tick_values.as_deref().is_none_or(<[f64]>::is_empty) {
        let probe = axis.clone().with_tick_values(vec![-180.0, 180.0]);
        compact_axis_width(&probe)
    } else {
        compact_axis_width(axis)
    }
}

#[cfg(test)]
mod contour_axis_alignment_tests {
    use super::{contour_angle_axis_config, contour_angle_axis_width, vertical_colorbar_column};

    #[test]
    fn angle_axis_width_is_compact_and_removes_excess_title_gap() {
        let label_sz = 11.0_f32;
        let title_sz = 12.0_f32;
        let config = contour_angle_axis_config(label_sz, title_sz, vec![-180.0, 0.0, 180.0]);
        let compact = contour_angle_axis_width(&config);
        // Compact width measures actual "-180°" labels + AXIS_TITLE_PADDING instead
        // of d3rs's legacy default (60 px label slot + 20 px title padding + 12 px = 92 px),
        // keeping the "Angle (deg)" title snug against the degree ticks.
        let legacy_default = d3rs::axis::AxisConfig::left()
            .with_title("Angle (deg)")
            .with_label_font_size(label_sz)
            .with_title_font_size(title_sz)
            .total_size();
        assert!(
            compact <= legacy_default - 16.0,
            "compact width {compact} should save >=16 px over legacy total_size {legacy_default}"
        );
        assert!(
            compact < config.total_size(),
            "compact width {compact} should be narrower than config.total_size() {}",
            config.total_size()
        );
        assert!(
            (48.0..=66.0).contains(&compact),
            "unexpected compact angle-axis width: {compact}"
        );
        // Empty-tick probe matches the populated-tick width for the full ±180° range.
        let empty = contour_angle_axis_config(label_sz, title_sz, Vec::new());
        assert_eq!(contour_angle_axis_width(&empty), compact);
    }

    #[test]
    fn vertical_colorbar_column_is_slim() {
        let col = vertical_colorbar_column(10.0, 11.0);
        assert!(
            (36.0..=48.0).contains(&col),
            "slim vertical colorbar column expected in 36..=48 px, got {col}"
        );
    }
}
