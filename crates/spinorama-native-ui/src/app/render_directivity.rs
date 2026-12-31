use super::{SpinoramaApp, frequency_panel, render_speaker_freq_plot};
use d3rs::color::D3Color;
use gpui::prelude::*;
use gpui::*;
use gpui_design::{DesignExt, DesignSystem};
use gpui_ui_kit::theme::{Theme, ThemeExt};

#[derive(Clone)]
struct DirectivityLegendItem {
    angle: f64,
    key: String,
    color: D3Color,
    dashed: bool,
}

#[derive(Clone, Copy)]
pub(super) struct DirectivityLineStyle {
    pub(super) color: D3Color,
    pub(super) dashed: bool,
    pub(super) stroke_width: f32,
}

type DirectivitySamples<'a> = (f64, &'a ndarray::Array1<f64>, &'a ndarray::Array1<f64>);

// Match the displayed frequency domain when choosing rows for the Curves list.
const DIRECTIVITY_SPL_FREQUENCIES: std::ops::RangeInclusive<f64> = 20.0..=20_000.0;

pub(super) fn directivity_line_style(angle: f64, max_abs_angle: f64) -> DirectivityLineStyle {
    let palette = [
        D3Color::from_hex(0x4cc9f0), // cyan
        D3Color::from_hex(0x7bd88f), // green
        D3Color::from_hex(0xf4d35e), // yellow
        D3Color::from_hex(0xf28f3b), // orange
        D3Color::from_hex(0xee6352), // red
        D3Color::from_hex(0xc77dff), // violet
        D3Color::from_hex(0xff70a6), // pink
    ];
    let t = (angle.abs() / max_abs_angle.max(1.0)).clamp(0.0, 1.0) as f32;

    DirectivityLineStyle {
        color: d3rs::color::interpolate_colors(&palette, t),
        dashed: angle < -0.05,
        stroke_width: if angle.abs() < 0.05 { 2.25 } else { 1.8 },
    }
}

impl SpinoramaApp {
    fn directivity_spl_curves(&self, plane: &str) -> Option<Vec<DirectivitySamples<'_>>> {
        let directivity = self.directivity_data.as_ref()?;
        let curves = if plane == "horizontal" {
            &directivity.horizontal
        } else {
            &directivity.vertical
        };
        let mut curves = curves
            .iter()
            .map(|curve| (curve.angle, &curve.freq, &curve.spl))
            .collect::<Vec<_>>();
        if !curves.iter().any(|(angle, _, _)| angle.abs() < 0.5)
            && let Some(on_axis) = self.cea2034_curves.get("On Axis")
        {
            curves.push((0.0, &on_axis.freq, &on_axis.spl));
        }
        curves
            .sort_by(|(a, _, _), (b, _, _)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Some(curves)
    }

    pub(super) fn directivity_curve_list(
        &self,
        plane: &str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let mut curves = self.directivity_spl_curves(plane)?;
        curves.sort_by(|(a, _, _), (b, _, _)| {
            a.abs().total_cmp(&b.abs()).then_with(|| b.total_cmp(a))
        });
        let curves = curves
            .into_iter()
            .filter(|(_, freq, spl)| {
                freq.iter()
                    .zip(spl.iter())
                    .any(|(frequency, _)| DIRECTIVITY_SPL_FREQUENCIES.contains(frequency))
            })
            .map(|(angle, _, _)| {
                let label = if angle.abs() < 0.05 {
                    "On Axis (0°)".into()
                } else {
                    format_directivity_angle(angle)
                };
                (
                    directivity_curve_key(plane, angle),
                    label,
                    D3Color::rgb(90, 104, 120),
                )
            });
        Some(self.render_curve_list(
            curves,
            &self.hidden_directivity_curves,
            |app| &mut app.hidden_directivity_curves,
            cx,
        ))
    }

    pub(super) fn render_directivity_plot(&mut self, plane: &str, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let display = self.speaker_display();
        let Some(display_curves) = self.directivity_spl_curves(plane) else {
            return div().flex().items_center().justify_center().h_full().child(
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .text_color(theme.text_secondary)
                    .child("No directivity data available for this speaker."),
            );
        };

        if display_curves.is_empty() {
            return div().flex().items_center().justify_center().h_full().child(
                div()
                    .text_size(px(ds.typography.base_size * s))
                    .text_color(theme.text_secondary)
                    .child(format!("No {plane} directivity data available.")),
            );
        }

        let unmeasured = &self.directivity_unmeasured[usize::from(plane != "horizontal")];
        let angle_names: Vec<_> = display_curves
            .iter()
            .map(|(angle, _, _)| format_directivity_angle(*angle))
            .collect();
        let panel = self.frequency_panel(0.6, angle_names.iter().map(String::as_str), cx);
        let chart_width = panel.legend.plot_width;
        let chart_height = panel.height;

        // Generate colors for different angles and build GenericTrace list
        let max_abs_angle = display_curves
            .iter()
            .map(|(angle, _, _)| angle.abs())
            .fold(0.0_f64, f64::max)
            .max(1.0);
        let mut visible_curves = Vec::with_capacity(display_curves.len());
        let mut legend_items = Vec::with_capacity(display_curves.len());
        for (angle, freq, spl) in display_curves {
            let style = directivity_line_style(angle, max_abs_angle);
            let color = crate::render::curve_color(style.color, display.palette, &theme);

            let smoothed = crate::types::smooth_octaves_xy(
                freq.as_slice().unwrap_or(&[]),
                spl.as_slice().unwrap_or(&[]),
                display.smooth.octaves(),
            );
            let mut x = Vec::with_capacity(freq.len());
            let mut y = Vec::with_capacity(freq.len());
            for (&f, &val) in freq.iter().zip(smoothed.iter()) {
                if DIRECTIVITY_SPL_FREQUENCIES.contains(&f) {
                    x.push(f);
                    y.push(val);
                }
            }

            if x.is_empty() {
                continue;
            }

            let key = directivity_curve_key(plane, angle);
            legend_items.push(DirectivityLegendItem {
                angle,
                key: key.clone(),
                color,
                dashed: style.dashed,
            });
            if !self.hidden_directivity_curves.contains(&key) {
                let mut trace =
                    crate::types::GenericTrace::new(crate::types::TraceKind::Scatter, "");
                trace.x = x;
                trace.y = y;
                trace.color = color;
                trace.stroke_width = style.stroke_width * display.line_width.scale();
                if style.dashed {
                    trace.dash = Some("dash".into());
                }
                visible_curves.push((angle, trace));
            }
        }
        visible_curves.sort_by(|(a, _), (b, _)| {
            let a_group = i32::from(*a < -0.05);
            let b_group = i32::from(*b < -0.05);
            a_group
                .cmp(&b_group)
                .then_with(|| {
                    a.abs()
                        .partial_cmp(&b.abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
        });
        let plot_traces: Vec<crate::types::GenericTrace> = visible_curves
            .into_iter()
            .enumerate()
            .map(|(index, (angle, mut trace))| {
                let label: String = if angle.abs() < 0.05 {
                    "On Axis".into()
                } else {
                    format!("{angle:.0}°")
                };
                trace.name = label.clone();
                if display.markers {
                    let symbol_name = spinorama_dsp::plot_style::marker_symbol_for(&label)
                        .unwrap_or(
                            spinorama_dsp::plot_style::SCAN_SYMBOLS
                                [index % spinorama_dsp::plot_style::SCAN_SYMBOLS.len()],
                        );
                    let symbol = crate::api::plotly_symbol(symbol_name)
                        .unwrap_or(d3rs::shape::SymbolType::Circle);
                    trace.marker_symbol = Some(symbol);
                    trace.marker_size = 7.0;
                    trace.mode = crate::types::TraceMode::LinesMarkers;
                }
                trace
            })
            .collect();
        let direction = if plane == "horizontal" {
            "Horizontal"
        } else {
            "Vertical"
        };
        let title = self.speaker_graph_title_lines(&format!("{direction} SPL"));
        let header = self.frequency_header(&panel, title, None, false, cx);
        if self.frequency_values_open() {
            return self.render_frequency_values(header, plot_traces.iter(), cx);
        }

        // Create the chart (`splrange` as in the CEA2034 view).
        let mut spl_domain = self.freq_spl_zoom.y_domain();
        if spl_domain == self.freq_spl_zoom.original_y_domain()
            && let Some(span) = display.spl_range.span_db()
        {
            spl_domain = (spl_domain.1 - span, spl_domain.1);
        }
        let chart = render_speaker_freq_plot(
            plot_traces,
            &[],
            unmeasured,
            self.freq_spl_zoom.x_domain(),
            spl_domain,
            None, // No dense grid override for directivity plots
            None, // No secondary axis for directivity plots
            (chart_width, chart_height),
            &theme,
            display,
            !self.chart_only,
            self.compact_frequency_plot(),
            self.speaker_frequency_cursor(),
        );

        // Wrap with interactive handlers
        let interactive_chart = self.wrap_frequency_chart(chart, cx);

        let legend = display
            .legend
            .then(|| self.render_directivity_legend(&legend_items, &ds, &theme, cx));
        self.finish_frequency_panel(panel, header, interactive_chart, legend, &theme, &ds)
    }

    fn render_directivity_legend(
        &self,
        legend_items: &[DirectivityLegendItem],
        ds: &DesignSystem,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let font_size = (11.0 * self.font_scale()).round();
        let (gap, padding, minimum) = frequency_panel::compact_legend_spacing(
            self.content_width,
            self.compact_frequency_plot(),
            ds,
        );
        let row_height = (font_size * 1.25).ceil().max(minimum);
        let marker_width = 18.0;
        let marker_height = 3.0;
        let marker_top = ((row_height - marker_height) * 0.5).round();

        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(px(gap))
            .p(px(padding))
            .bg(theme.muted)
            .rounded(px(ds.corners.md))
            .children(legend_items.iter().enumerate().map(|(idx, item)| {
                let key = item.key.clone();
                let angle_label = format_directivity_angle(item.angle);
                let is_hidden = self.hidden_directivity_curves.contains(&key);
                let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
                let (r, g, b) = (
                    channel(item.color.r),
                    channel(item.color.g),
                    channel(item.color.b),
                );
                let marker_color = rgb((r << 16) | (g << 8) | b);
                let marker = div()
                    .relative()
                    .flex_none()
                    .w(px(marker_width))
                    .h(px(row_height));
                let marker = if item.dashed {
                    marker.children((0..3).map(|index| {
                        div()
                            .absolute()
                            .left(px(index as f32 * 7.0))
                            .top(px(marker_top))
                            .w(px(4.0))
                            .h(px(marker_height))
                            .bg(marker_color)
                    }))
                } else {
                    marker.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(marker_top))
                            .w(px(marker_width))
                            .h(px(marker_height))
                            .bg(marker_color),
                    )
                };

                Self::legend_toggle(
                    ("directivity-angle", idx),
                    &angle_label,
                    !is_hidden,
                    cx,
                    move |this| {
                        if !this.hidden_directivity_curves.insert(key.clone()) {
                            this.hidden_directivity_curves.remove(&key);
                        }
                    },
                )
                .flex()
                .h(px(row_height))
                .px_1()
                .gap(px(ds.spacing.control_gap))
                .rounded(px(ds.corners.sm))
                .cursor_pointer()
                .opacity(if is_hidden { 0.35 } else { 1.0 })
                .hover(|el| el.bg(theme.surface_hover))
                .child(marker)
                .child(
                    div()
                        .h(px(row_height))
                        .line_height(px(row_height))
                        .text_size(px(font_size))
                        .text_color(theme.text_primary)
                        .child(angle_label),
                )
            }))
    }
}

fn directivity_curve_key(plane: &str, angle: f64) -> String {
    format!("{plane}:{angle:.3}")
}

fn format_directivity_angle(angle: f64) -> String {
    let rounded = angle.round();
    if (angle - rounded).abs() < 0.05 {
        format!("{rounded:.0}°")
    } else {
        format!("{angle:.1}°")
    }
}
