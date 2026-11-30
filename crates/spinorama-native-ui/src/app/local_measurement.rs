//! User-imported measurement files: parse, persist (downsampled),
//! and plot with headline statistics. Everything stays on device.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, PathPromptOptions, Window, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant};

use super::navigation::Page;
use super::spinorama_app::SpinoramaApp;
use crate::measurement_import::{downsample, parse_curve_text, stats};
use crate::preferences::ImportedMeasurement;
use crate::types::{AxisLayout, GenericTrace, GraphDef, GraphRenderer, PlotData, PlotLayout};

impl SpinoramaApp {
    pub(super) fn open_local_measurement(&mut self, index: usize, cx: &mut Context<Self>) {
        self.local_measurement_index = Some(index);
        self.page = Page::LocalMeasurement;
        cx.notify();
    }

    /// Picks a measurement file, parses it, persists a downsampled
    /// copy in preferences, and opens it.
    pub(super) fn import_measurement(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(gpui::SharedString::from("Import measurement")),
            extensions: vec!["txt".into(), "csv".into()],
            initial_directory: None,
        });
        cx.spawn(async move |app, cx| {
            let paths = match prompt.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => paths,
                _ => return,
            };
            let path = paths.into_iter().next().unwrap();
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Imported measurement".into());
            let parsed = std::fs::read_to_string(&path)
                .map_err(|error| format!("Could not read the file. {error}"))
                .and_then(|text| parse_curve_text(&text));
            let _ = app.update(cx, |app, cx| match parsed {
                Ok(points) => {
                    let entry = ImportedMeasurement {
                        name,
                        points: downsample(&points, 240),
                    };
                    let index = {
                        let mut stored = None;
                        let _ = app.local_state.update(|preferences| {
                            preferences.imported_measurements.push(entry.clone());
                            stored = Some(preferences.imported_measurements.len() - 1);
                            Ok(())
                        });
                        stored
                    };
                    if let Some(index) = index {
                        app.import_status = None;
                        app.open_local_measurement(index, cx);
                    }
                }
                Err(error) => {
                    app.import_status = Some(error);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn delete_local_measurement(&mut self, index: usize, cx: &mut Context<Self>) {
        let _ = self.local_state.update(|preferences| {
            if index < preferences.imported_measurements.len() {
                preferences.imported_measurements.remove(index);
            }
            Ok(())
        });
        self.local_measurement_index = None;
        self.page = Page::Explore;
        cx.notify();
    }

    pub(super) fn render_local_measurement(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let values = self.local_state.values();
        let Some(entry) = self
            .local_measurement_index
            .and_then(|index| values.imported_measurements.get(index).cloned())
        else {
            return div()
                .p_4()
                .child("This imported measurement is no longer stored.");
        };
        let summary = stats(&entry.points);
        let mut traces = vec![{
            let mut trace = GenericTrace::new(crate::types::TraceKind::Scatter, entry.name.clone());
            trace.x = entry.points.iter().map(|point| point.0).collect();
            trace.y = entry.points.iter().map(|point| point.1).collect();
            trace.color = d3rs::color::D3Color::rgb(31, 119, 180);
            trace
        }];
        // Overlay the selected speaker's on-axis curve when loaded,
        // so an imported curve can be compared with the catalogue.
        if let Some(on_axis) = self.cea2034_curves.get("On Axis") {
            let mut trace =
                GenericTrace::new(crate::types::TraceKind::Scatter, "Catalogue On Axis");
            trace.x = on_axis.freq.to_vec();
            trace.y = on_axis.spl.to_vec();
            trace.color = d3rs::color::D3Color::rgb(255, 69, 0);
            traces.push(trace);
        }
        let plot = PlotData {
            traces,
            layout: PlotLayout {
                title: Some(entry.name.clone()),
                x_axis: AxisLayout {
                    title: "Frequency (Hz)".into(),
                    range: Some((20.0, 20_000.0)),
                    log: true,
                    ..Default::default()
                },
                y_axis: AxisLayout {
                    title: "SPL (dB)".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        };
        let def = GraphDef {
            measurement: "Frequency Response",
            label: "Imported measurement",
            renderer: GraphRenderer::FrequencyChart,
            y_title: "SPL (dB)",
            y_step: 0.0,
        };
        let index = self.local_measurement_index.unwrap_or_default();
        let chart = crate::render::generic::render_generic_freq_chart(
            &plot,
            &def,
            &std::collections::HashSet::new(),
            self.content_width,
            320.0,
            &theme,
            &crate::types::GraphDisplayOptions::default(),
        );
        let range = |value: Option<f64>| value.map_or_else(|| "—".into(), |v| format!("{v:.0} Hz"));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("local-measurement")
                    .debug_selector(|| "local-measurement".into())
                    .size_0(),
            )
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(cx.design().typography.large_size))
                            .font_weight(FontWeight::BOLD)
                            .child(entry.name.clone()),
                    )
                    .children({
                        #[cfg(not(target_family = "wasm"))]
                        {
                            Some(
                        Button::new(
                            "generate-room-eq",
                            if self.eq.generating {
                                "Generating…"
                            } else {
                                "Generate room EQ"
                            },
                        )
                        .on_click_event(cx.listener(move |app, _, window, cx| {
                            let Some(entry) = app
                                .local_state
                                .values()
                                .imported_measurements
                                .get(index)
                                .cloned()
                            else {
                                return;
                            };
                            app.generate_room_eq(&entry, window, cx);
                        })),
                            )
                        }
                        #[cfg(target_family = "wasm")]
                        {
                            None::<Button>
                        }
                    })
                    .child(
                        Button::new("delete-local-measurement", "Delete")
                            .variant(ButtonVariant::Destructive)
                            .on_click_event(cx.listener(move |app, _, _, cx| {
                                app.delete_local_measurement(index, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("local-measurement-stats")
                    .debug_selector(|| "local-measurement-stats".into())
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(format!(
                        "Mean level {:.1} dB · Bass extension {} · Treble {} · 100 Hz–10 kHz deviation ±{:.1} dB",
                        summary.mean_level,
                        range(summary.low_3db),
                        range(summary.high_3db),
                        summary.band_deviation / 2.0,
                    )),
            )
            .child(chart)
    }
}

#[cfg(test)]
mod tests {
    use super::super::navigation::Page;
    use super::super::spinorama_app::SpinoramaApp;
    use crate::preferences::{ImportedMeasurement, LocalState};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    async fn imported_measurement_opens_from_explore_with_stats(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let mut local = LocalState::open(Some(directory.path()));
        local
            .update(|preferences| {
                preferences.imported_measurements.push(ImportedMeasurement {
                    name: "REW sweep".into(),
                    points: vec![(20.0, 80.0), (100.0, 88.0), (1000.0, 90.0), (10000.0, 84.0)],
                });
                Ok(())
            })
            .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.page = Page::Explore;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let at = cx
            .debug_bounds("local-measurement-0")
            .expect("entry")
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::LocalMeasurement);
            })
            .unwrap();
        assert!(cx.debug_bounds("local-measurement-stats").is_some());
    }
}
