//! Exporting the currently displayed measurement curves as CSV or
//! JSON, generated locally from the loaded plot data.

use super::navigation::Page;
use super::spinorama_app::SpinoramaApp;
use crate::data_export::{CurveSeries, file_stem};
use crate::types::{GraphDef, GraphDisplayOptions, GraphRenderer, PlotData, PlotSection};
use gpui::{Context, Div, Role, Window, div, prelude::*};
use gpui_ui_kit::{Button, ButtonVariant, theme::ThemeExt};
use std::{collections::HashSet, fmt::Write};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum DataFormat {
    Csv,
    Json,
}

struct ChartImage<'a> {
    title: String,
    plot: &'a PlotData,
    definition: GraphDef,
    hidden: &'a HashSet<String>,
    options: GraphDisplayOptions,
}

impl SpinoramaApp {
    fn chart_image_source(&self) -> Option<ChartImage<'_>> {
        if self.page == Page::HeadphoneDetail {
            let super::headphones::Plot::Interactive(plot) = &self.headphones.plot else {
                return None;
            };
            let graph = self.headphone_graph()?;
            let measurement = graph.view.graph_name(graph.deviation);
            return Some(ChartImage {
                title: format!("{} · {} · {measurement}", graph.name, graph.version),
                plot,
                definition: GraphDef {
                    measurement,
                    label: measurement,
                    renderer: GraphRenderer::FrequencyChart,
                    y_title: if graph.deviation {
                        "Deviation (dB)"
                    } else {
                        "SPL (dB)"
                    },
                    y_step: 0.0,
                },
                hidden: &self.headphones.hidden_traces,
                options: self.headphone_display(),
            });
        }
        if self.page != Page::Speaker || self.pictures_only() {
            return None;
        }
        let name = self.selected_speaker.as_deref()?;
        let version = self.selected_version.as_deref()?;
        let definition = *self.current_graph();
        let (plot, hidden) = match self.current_section {
            PlotSection::CEA2034 => (self.cea_plot.as_ref()?, &self.hidden_cea2034_curves),
            PlotSection::FrequencyChart if definition.renderer == GraphRenderer::FrequencyChart => {
                (self.generic_plot.as_ref()?, &self.hidden_generic_traces)
            }
            _ => return None,
        };
        Some(ChartImage {
            title: format!("{name} · {version} · {}", definition.label),
            plot,
            definition,
            hidden,
            options: self.speaker_display(),
        })
    }

    fn export_chart_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.displays_restricted_measurement() {
            return;
        }
        let Some(source) = self.chart_image_source() else {
            return;
        };
        let filename = format!("{}.svg", file_stem(&source.title));
        let bytes = chart_svg(
            source,
            self.visible_frequency_range(),
            self.content_width,
            cx,
        );
        let task = crate::eq_export::export_bytes(cx, filename, bytes, "Chart image saved.");
        cx.spawn_in(window, async move |app, cx| {
            let status = match task.await {
                Ok(Some(message)) => message.to_owned(),
                Ok(None) => return,
                Err(error) => format!("Could not export chart image. {error}"),
            };
            let _ = app.update(cx, |app, cx| {
                app.data_export_status = Some(status);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn data_export_controls(&self, cx: &mut Context<Self>) -> Div {
        let open = self.data_export_open;
        let theme = cx.theme();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                Self::plot_control_action(
                    "open-data-export",
                    Button::new("open-data-export-button", "Export")
                        .variant(ButtonVariant::Secondary)
                        .expanded(open),
                    "Export measurement data",
                    cx,
                    |app, _, _| app.data_export_open = !app.data_export_open,
                )
                .aria_expanded(open),
            )
            .when(open, |el| {
                let restricted = self.displays_restricted_measurement();
                let image_available = !restricted && self.chart_image_source().is_some();
                el.when(restricted, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme.text_secondary)
                            .child("Export is disabled for licence-restricted measurements."),
                    )
                })
                .when(!restricted, |el| {
                    el.children(
                        [
                            (
                                "export-data-csv",
                                "CSV",
                                "Export numerical samples as CSV",
                                Some(DataFormat::Csv),
                            ),
                            (
                                "export-data-json",
                                "JSON",
                                "Export numerical samples as JSON",
                                Some(DataFormat::Json),
                            ),
                            (
                                "export-data-pdf",
                                "PDF report",
                                "Export a measurement report as PDF",
                                None,
                            ),
                        ]
                        .map(|(id, title, label, format)| {
                            Self::plot_control_action(
                                id,
                                Button::new(format!("{id}-button"), title)
                                    .variant(ButtonVariant::Secondary),
                                label,
                                cx,
                                move |app, window, cx| match format {
                                    Some(format) => app.export_current_data(format, window, cx),
                                    None => app.export_pdf_report(window, cx),
                                },
                            )
                        }),
                    )
                })
                .when(image_available, |el| el.child(Self::plot_control_action(
                    "export-chart-image",
                    Button::new("export-chart-image", "Chart SVG").variant(ButtonVariant::Secondary),
                    "Export chart image with the current frequency range and visible curves",
                    cx,
                    Self::export_chart_image,
                )))
                .child(Self::plot_control_action(
                    "close-data-export",
                    Button::new("close-data-export-button", "Done").variant(ButtonVariant::Ghost),
                    "Close export options",
                    cx,
                    |app, _, _| app.data_export_open = false,
                ))
                .child(Self::plot_control_action(
                    "export-measurement-terms",
                    Button::new("export-measurement-terms", "Measurement terms")
                        .variant(ButtonVariant::Ghost),
                    "Measurement data license and attribution",
                    cx,
                    |app, _, cx| {
                        let license = match app.page {
                            super::navigation::Page::Speaker => app.selected_speaker.as_deref()
                                .and_then(|name| app.catalog.as_ref()?.measurement_summary(name, app.selected_version.as_deref()))
                                .and_then(|row| row.license()),
                            super::navigation::Page::HeadphoneDetail => app.headphone_measurement().and_then(|measurement| measurement.license.as_deref()),
                            _ => None,
                        };
                        let url = super::speaker_info::license_url(license);
                        crate::links::open_website(
                            url.as_ref().map_or("https://www.spinorama.org/docs/05_faq.html#measurement-data-license", |url| url.as_str()),
                            cx,
                        );
                    },
                ))
            })
            .when_some(self.data_export_status.clone(), |el, status| {
                el.child(
                    div()
                        .id("data-export-status")
                        .role(Role::Group)
                        .aria_label(status.clone())
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(status),
                )
            })
    }

    /// Curves behind the plot currently on screen, when numeric data
    /// is loaded locally (not for published pictures or grids).
    pub(super) fn current_curve_series(&self) -> Option<(String, Vec<CurveSeries>)> {
        if self.page == Page::HeadphoneDetail {
            let crate::app::headphones::Plot::Interactive(plot) = &self.headphones.plot else {
                return None;
            };
            let graph = self.headphone_graph()?;
            let series = plot
                .traces
                .iter()
                .filter(|trace| !trace.x.is_empty())
                .map(|trace| CurveSeries {
                    name: trace.name.clone(),
                    x: trace.x.clone(),
                    y: trace.y.clone(),
                })
                .collect::<Vec<_>>();
            if series.is_empty() {
                return None;
            }
            return Some((
                format!("{} {} {}", graph.name, graph.version, graph.view.label()),
                series,
            ));
        }
        if self.page != Page::Speaker || self.pictures_only() {
            return None;
        }
        let speaker = self.selected_speaker.clone()?;
        let version = self.selected_version.clone().unwrap_or_default();
        if self.is_generic_section()
            || self.current_section == crate::types::PlotSection::FrequencyChart
        {
            let plot = self.generic_plot.as_ref()?;
            let series = plot
                .traces
                .iter()
                .filter(|trace| !trace.x.is_empty())
                .map(|trace| CurveSeries {
                    name: trace.name.clone(),
                    x: trace.x.clone(),
                    y: trace.y.clone(),
                })
                .collect::<Vec<_>>();
            if series.is_empty() {
                return None;
            }
            let def = self.current_graph();
            return Some((format!("{speaker} {version} {}", def.label), series));
        }
        if self.current_section == crate::types::PlotSection::CEA2034 {
            if self.cea2034_curves.is_empty() {
                return None;
            }
            let mut names: Vec<_> = self.cea2034_curves.keys().collect();
            names.sort();
            let series = names
                .into_iter()
                .map(|name| {
                    let curve = &self.cea2034_curves[name];
                    CurveSeries {
                        name: name.clone(),
                        x: curve.freq.to_vec(),
                        y: curve.spl.to_vec(),
                    }
                })
                .collect();
            return Some((format!("{speaker} {version} CEA2034"), series));
        }
        if let Some(data) = &self.directivity_data {
            let curves = match self.current_section {
                crate::types::PlotSection::VerticalSPL => &data.vertical,
                _ => &data.horizontal,
            };
            if curves.is_empty() {
                return None;
            }
            let series = curves
                .iter()
                .map(|curve| CurveSeries {
                    name: format!("{}°", curve.angle),
                    x: curve.freq.to_vec(),
                    y: curve.spl.to_vec(),
                })
                .collect();
            return Some((
                format!("{speaker} {version} {}", self.current_graph().label),
                series,
            ));
        }
        None
    }

    pub(super) fn has_curve_data(&self) -> bool {
        if self.page == Page::HeadphoneDetail {
            return matches!(
                self.headphones.plot,
                crate::app::headphones::Plot::Interactive(_)
            );
        }
        if self.page != Page::Speaker || self.pictures_only() {
            return false;
        }
        if self.is_generic_section()
            || self.current_section == crate::types::PlotSection::FrequencyChart
        {
            return self.generic_plot.is_some();
        }
        if self.current_section == crate::types::PlotSection::CEA2034 {
            return !self.cea2034_curves.is_empty();
        }
        self.directivity_data.is_some()
    }

    pub(super) fn export_pdf_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.displays_restricted_measurement() {
            return;
        }
        let Some((title, series)) = self.current_curve_series() else {
            return;
        };
        let (source, license) = self.current_attribution();
        let points: usize = series.iter().map(|curve| curve.x.len()).sum();
        let mut facts = vec![
            ("Curves".to_owned(), series.len().to_string()),
            ("Samples".to_owned(), points.to_string()),
        ];
        if let Some(src) = source {
            facts.push(("Measured by".to_owned(), src));
        }
        facts.push(("License".to_owned(), license));
        let contents = crate::pdf_report::measurement_report(&title, &facts, &series);
        let filename = format!("{}.pdf", file_stem(&title));
        let task = crate::eq_export::export_bytes(cx, filename, contents, "PDF report saved.");
        cx.spawn_in(window, async move |app, cx| {
            let status = match task.await {
                Ok(Some(message)) => Some(message.to_owned()),
                Ok(None) => None,
                Err(error) => Some(format!("Could not export PDF. {error}")),
            };
            if let Some(status) = status {
                let _ = app.update(cx, |app, cx| {
                    app.data_export_status = Some(status);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn export_current_data(
        &mut self,
        format: DataFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.displays_restricted_measurement() {
            return;
        }
        let Some((title, series)) = self.current_curve_series() else {
            return;
        };
        let (source, license) = self.current_attribution();
        let attribution = crate::data_export::ExportAttribution {
            source: source.as_deref(),
            license: &license,
        };
        let (extension, contents) = match format {
            DataFormat::Csv => (
                "csv",
                crate::data_export::to_csv_with_attribution(&title, &series, &attribution),
            ),
            DataFormat::Json => (
                "json",
                crate::data_export::to_json_with_attribution(&title, &series, &attribution),
            ),
        };
        let filename = format!("{}.{}", file_stem(&title), extension);
        let task = crate::eq_export::export_text(cx, filename, contents, "Data file saved.");
        cx.spawn_in(window, async move |app, cx| {
            let status = match task.await {
                Ok(Some(message)) => Some(message.to_owned()),
                Ok(None) => None,
                Err(error) => Some(format!("Could not export data. {error}")),
            };
            if let Some(status) = status {
                let _ = app.update(cx, |app, cx| {
                    app.data_export_status = Some(status);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

fn svg_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn css_color(color: gpui::Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (255.0 * color.r).round() as u8,
        (255.0 * color.g).round() as u8,
        (255.0 * color.b).round() as u8
    )
}

fn chart_svg(
    source: ChartImage<'_>,
    zoom: Option<(f64, f64)>,
    width: f32,
    cx: &gpui::App,
) -> Vec<u8> {
    use crate::render::{frequency_domains, legend::LegendLayout};
    use crate::types::{TraceKind, TraceMode};
    let width = width.clamp(320.0, 1200.0);
    let theme = cx.theme();
    let mut plot = crate::types::apply_display_options(source.plot, &source.options);
    crate::render::adapt_plot_colors(&mut plot, source.options.palette, &theme);
    let domains = frequency_domains(&plot, &source.definition, &source.options);
    let range = zoom.unwrap_or(domains.x);
    let traces: Vec<_> = plot
        .traces
        .iter()
        .filter(|trace| {
            trace.kind == TraceKind::Scatter
                && trace.visible
                && trace.mode != TraceMode::None
                && trace.fill.is_none()
                && !source.hidden.contains(&trace.name)
        })
        .collect();
    let labels = traces.iter().filter(|trace| trace.show_legend);
    let legend = LegendLayout::for_names(
        width - 24.0,
        12.0,
        source.options,
        labels.clone().map(|trace| trace.name.as_str()),
        cx,
    );
    let font = 12.0 * source.options.text_size.scale();
    let ink = css_color(theme.text_primary);
    let grid = css_color(theme.border);
    let background = css_color(theme.surface);
    let row_height = font * 1.5;
    let legend_position = if legend.is_side() {
        source.options.legend_position
    } else if source.options.legend_position == crate::types::LegendPosition::Top
        || source.options.legend_position == crate::types::LegendPosition::Left
    {
        crate::types::LegendPosition::Top
    } else {
        crate::types::LegendPosition::Bottom
    };
    let left_legend = legend_position == crate::types::LegendPosition::Left;
    let legend_width = (width - 24.0 - legend.plot_width).max(0.0);
    let mut legend_entries = Vec::new();
    let mut row = 0;
    let mut column = 0.0;
    if source.options.legend {
        for trace in labels {
            let label = legend.labels.format(&trace.name);
            let entry_width =
                crate::render::legend::label_width(label, font, gpui::FontWeight::NORMAL, cx)
                    + 32.0;
            if column > 0.0 && column + entry_width > width - 24.0 {
                row += 1;
                column = 0.0;
            }
            legend_entries.push((column, row, trace.color, label));
            if legend.is_side() {
                row += 1;
            } else {
                column += entry_width;
            }
        }
    }
    let legend_height = legend_entries
        .last()
        .map_or(0.0, |(_, index, _, _)| (*index + 1) as f32 * row_height);
    let legend_above = legend_position == crate::types::LegendPosition::Top;
    let left = 56.0 + if left_legend { legend_width } else { 0.0 };
    let top = 54.0 + if legend_above { legend_height } else { 0.0 };
    let right = width
        - if domains.secondary.is_some() {
            56.0
        } else {
            24.0
        }
        - if legend.is_side() && !left_legend {
            legend_width
        } else {
            0.0
        };
    let plot_width = right - left;
    let plot_height = plot_width / spinorama_dsp::plot_style::FREQ_PLOT_ASPECT;
    let bottom = top + plot_height;
    let height = if legend.is_side() {
        (bottom + 56.0).max(top + legend_height + 12.0)
    } else {
        plot_height + 110.0 + legend_height
    };
    let to_x = |frequency: f64| {
        let fraction = if domains.log_x {
            (frequency / range.0).ln() / (range.1 / range.0).ln()
        } else {
            (frequency - range.0) / (range.1 - range.0)
        };
        left + fraction as f32 * plot_width
    };
    let to_y =
        |value: f64, (lo, hi): (f64, f64)| top + ((hi - value) / (hi - lo)) as f32 * plot_height;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><rect width=\"100%\" height=\"100%\" fill=\"{background}\"/><defs><clipPath id=\"chart\"><rect x=\"{left}\" y=\"{top}\" width=\"{plot_width}\" height=\"{plot_height}\"/></clipPath></defs><g fill=\"{ink}\" font-family=\"sans-serif\" font-size=\"{font}\">",
    );
    let title = svg_text(&source.title);
    let _ = write!(
        svg,
        "<text x=\"12\" y=\"24\" font-weight=\"bold\">{title}</text>"
    );
    for index in 0..=5 {
        let fraction = f64::from(index) / 5.0;
        let level = domains.y.0 + (domains.y.1 - domains.y.0) * fraction;
        let y = to_y(level, domains.y);
        if source.options.grid {
            let _ = write!(svg, "<path stroke=\"{grid}\" d=\"M{left} {y}H{right}\"/>");
        }
        let _ = write!(
            svg,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\">{level:.1}</text>",
            left - 6.0,
            y + font / 3.0
        );
        if let Some((low, high)) = domains.secondary {
            let level = low + (high - low) * fraction;
            let _ = write!(
                svg,
                "<text x=\"{}\" y=\"{}\">{level:.1}</text>",
                right + 6.0,
                y + font / 3.0
            );
        }
        let frequency = if domains.log_x {
            range.0 * (range.1 / range.0).powf(fraction)
        } else {
            range.0 + (range.1 - range.0) * fraction
        };
        let x = to_x(frequency);
        if source.options.grid {
            let _ = write!(svg, "<path stroke=\"{grid}\" d=\"M{x} {top}V{bottom}\"/>");
        }
        let _ = write!(
            svg,
            "<text x=\"{x}\" y=\"{}\" text-anchor=\"middle\">{frequency:.0}</text>",
            bottom + font + 4.0
        );
    }
    let unit = svg_text(crate::render::primary_frequency_title(
        &plot,
        &source.definition,
    ));
    let _ = write!(
        svg,
        "<text x=\"{left}\" y=\"{}\">{unit}</text><text x=\"{}\" y=\"{}\" text-anchor=\"middle\">Frequency (Hz)</text>",
        top - 5.0,
        (left + right) / 2.0,
        bottom + font * 2.3
    );
    if domains.secondary.is_some() {
        let title = crate::render::secondary_frequency_title(&plot);
        let _ = write!(
            svg,
            "<text x=\"{right}\" y=\"{}\" text-anchor=\"end\">{}</text>",
            top - 5.0,
            svg_text(title)
        );
    }
    svg.push_str("</g><g clip-path=\"url(#chart)\" fill=\"none\">");
    for trace in traces {
        let y_range = if trace.secondary_axis {
            domains.secondary.unwrap_or(domains.y)
        } else {
            domains.y
        };
        let color = css_color(trace.color.to_rgba());
        let dash = match trace.dash.as_deref() {
            Some("dot") => " stroke-dasharray=\"2 4\"",
            Some("dash") => " stroke-dasharray=\"7 4\"",
            _ => "",
        };
        let _ = write!(
            svg,
            "<path stroke=\"{color}\" stroke-width=\"{}\"{dash} d=\"",
            trace.stroke_width
        );
        let mut open = false;
        for (&frequency, &level) in trace.x.iter().zip(&trace.y) {
            let (x, y) = (to_x(frequency), to_y(level, y_range));
            if x.is_finite() && y.is_finite() {
                let command = if open { 'L' } else { 'M' };
                let _ = write!(svg, "{command}{x:.2} {y:.2}");
                open = true;
            } else {
                open = false;
            }
        }
        svg.push_str("\"/>");
    }
    svg.push_str("</g>");
    let legend_top = if legend.is_side() {
        top + font
    } else if legend_above {
        42.0
    } else {
        bottom + font * 3.5
    };
    let legend_left = if legend.is_side() && !left_legend {
        right + 36.0
    } else {
        12.0
    };
    for (column, row, color, label) in legend_entries {
        let x = legend_left + column;
        let y = legend_top + row as f32 * row_height;
        let _ = write!(
            svg,
            "<path stroke=\"{}\" stroke-width=\"2\" d=\"M{x} {}h16\"/><text fill=\"{ink}\" font-family=\"sans-serif\" font-size=\"{font}\" x=\"{}\" y=\"{y}\">{}</text>",
            css_color(color.to_rgba()),
            y - font / 4.0,
            x + 22.0,
            svg_text(label)
        );
    }
    let _ = write!(
        svg,
        "<text fill=\"{ink}\" fill-opacity=\"0.7\" font-family=\"sans-serif\" font-size=\"10\" x=\"12\" y=\"{}\">Data: spinorama.org · CC BY-NC-SA 4.0 unless otherwise stated</text>",
        height - 4.0
    );
    svg.push_str("</svg>");
    svg.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::super::navigation::Page;
    use super::super::spinorama_app::SpinoramaApp;
    use crate::api::Curve;
    use crate::types::PlotSection;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    async fn export_pdf_writes_a_report_file(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("report.pdf");
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.current_section = PlotSection::CEA2034;
            app.cea2034_curves.insert(
                "On Axis".into(),
                Curve {
                    freq: ndarray::arr1(&[20.0, 100.0, 1_000.0, 20_000.0]),
                    spl: ndarray::arr1(&[70.0, 85.0, 86.0, 80.0]),
                },
            );
            app.data_load_state = crate::types::LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let actions = cx
            .debug_bounds("speaker-graph-actions-trigger")
            .unwrap()
            .center();
        cx.simulate_click(actions, Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        let at = cx
            .debug_bounds("export-data-pdf")
            .expect("pdf export button")
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| Some(destination.clone()));
        cx.run_until_parked();
        let written = std::fs::read(&destination).expect("report written");
        assert!(written.starts_with(b"%PDF-1.4"), "pdf header");
        assert!(
            String::from_utf8_lossy(&written).contains("KEF R3 asr CEA2034"),
            "report title"
        );
    }

    #[gpui::test]
    async fn chart_image_uses_the_current_zoom_and_legend_visibility(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        let trace = |name: &str| {
            let mut trace = crate::types::GenericTrace::new(crate::types::TraceKind::Scatter, name);
            trace.x = vec![20.0, 100.0, 1000.0, 20000.0];
            trace.y = vec![-7.0, -2.0, 0.0, -2.0];
            trace
        };
        let plot = crate::types::PlotData {
            traces: vec![trace("On Axis"), trace("Hidden curve")],
            layout: crate::types::PlotLayout::default(),
        };
        cx.update(|cx| {
            let svg = String::from_utf8(super::chart_svg(
                super::ChartImage {
                    title: "Speaker A & B".to_owned(),
                    plot: &plot,
                    definition: *crate::types::graph_for_measurement("On Axis").unwrap(),
                    hidden: &std::collections::HashSet::from(["Hidden curve".to_owned()]),
                    options: Default::default(),
                },
                Some((100.0, 1000.0)),
                390.0,
                cx,
            ))
            .unwrap();
            assert!(svg.contains("Speaker A &amp; B"));
            assert!(svg.contains(">100</text>") && svg.contains(">1000</text>"));
            assert!(svg.contains("On Axis") && !svg.contains("Hidden curve"));
            assert!(!svg.contains(">20000</text>"));
        });
    }
}
