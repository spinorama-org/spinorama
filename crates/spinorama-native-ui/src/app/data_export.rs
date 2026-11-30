//! Exporting the currently displayed measurement curves as CSV or
//! JSON, generated locally from the loaded plot data.

use super::navigation::Page;
use super::spinorama_app::SpinoramaApp;
use crate::data_export::{CurveSeries, file_stem, to_csv, to_json};
use gpui::{Context, Window};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum DataFormat {
    Csv,
    Json,
}

impl SpinoramaApp {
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
        let Some((title, series)) = self.current_curve_series() else {
            return;
        };
        let points: usize = series.iter().map(|curve| curve.x.len()).sum();
        let facts = vec![
            ("Curves".to_owned(), series.len().to_string()),
            ("Samples".to_owned(), points.to_string()),
            ("Range".to_owned(), "20 Hz - 20 kHz".to_owned()),
        ];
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
        let Some((title, series)) = self.current_curve_series() else {
            return;
        };
        let (extension, contents) = match format {
            DataFormat::Csv => ("csv", to_csv(&series)),
            DataFormat::Json => ("json", to_json(&title, &series)),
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
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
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
}
