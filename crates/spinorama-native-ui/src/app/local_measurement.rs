//! Local frequency responses, with an explicit catalogue reference.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, PathPromptOptions, Task, div, px};
use gpui_ui_kit::theme::{Theme, ThemeExt};
use gpui_ui_kit::{Button, ButtonVariant, Input, SearchBar};

use super::navigation::{Page, dismiss_text_input};
use super::spinorama_app::SpinoramaApp;
use super::text_input::{with_software_keyboard, with_software_keyboard_search};
use crate::api::{SpeakerPlots, parse_plot};
use crate::catalog::MeasurementRef;
use crate::measurement_import::{downsample, parse_curve_text, stats};
use crate::preferences::ImportedMeasurement;
use crate::types::{AxisLayout, GenericTrace, GraphDef, GraphRenderer, PlotData, PlotLayout};

const STORED_POINTS: usize = 240;

struct ImportPreview {
    entry: ImportedMeasurement,
    point_count: usize,
}

enum ReferenceCurve {
    Loading,
    Ready(Box<GenericTrace>),
    Error(String),
}

#[derive(Default)]
enum MeasurementPanel {
    #[default]
    Closed,
    Reference(String),
    Manage,
    Rename(String),
    Delete,
}

#[derive(Default)]
pub(super) struct LocalMeasurementUi {
    index: Option<usize>,
    preview: Option<ImportPreview>,
    panel: MeasurementPanel,
    reference: Option<(MeasurementRef, ReferenceCurve)>,
    loading_reference: Option<Task<()>>,
    pub(super) status: Option<String>,
}

impl LocalMeasurementUi {
    pub(super) fn has_detail(&self) -> bool {
        self.index.is_some() || self.preview.is_some()
    }
}

impl SpinoramaApp {
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn install_local_capture(
        &mut self,
        screen: crate::visual_matrix::Screen,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        use crate::visual_matrix::Screen;
        let entry = ImportedMeasurement {
            name: "Living room measurement at the main listening position".into(),
            points: (0..STORED_POINTS)
                .map(|index| {
                    let logarithm = index as f64 / (STORED_POINTS - 1) as f64;
                    (
                        20.0 * 10f64.powf(3.0 * logarithm),
                        87.0 + 5.0 * (24.0 * logarithm).sin() * (1.0 - logarithm),
                    )
                })
                .collect(),
        };
        self.open_local_measurements_list();
        if screen == Screen::ImportPreview {
            self.local_measurement.preview = Some(ImportPreview {
                entry,
                point_count: 920,
            });
        } else {
            let index = self.local_state.values().imported_measurements.len();
            self.local_state.update(|preferences| {
                preferences.imported_measurements.push(entry);
                Ok(())
            })?;
            if screen == Screen::LocalMeasurement {
                self.open_local_measurement(index, cx);
            }
        }
        Ok(())
    }

    pub(super) fn open_local_measurements_list(&mut self) {
        self.record_history();
        self.local_measurement.index = None;
        self.local_measurement.preview = None;
        self.local_measurement.panel = MeasurementPanel::Closed;
        self.page = Page::LocalMeasurement;
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn local_measurement_entry(&self) -> Option<&ImportedMeasurement> {
        let index = self.local_measurement.index?;
        self.local_state.values().imported_measurements.get(index)
    }

    pub(super) fn open_local_measurement(&mut self, index: usize, cx: &mut Context<Self>) {
        self.record_history();
        self.local_measurement = LocalMeasurementUi {
            index: Some(index),
            ..Default::default()
        };
        self.page = Page::LocalMeasurement;
        cx.notify();
    }

    pub(super) fn import_measurement(&mut self, cx: &mut Context<Self>) {
        let origin = self.page;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(gpui::SharedString::from("Import measurement")),
            extensions: vec!["txt".into(), "csv".into()],
            initial_directory: None,
        });
        let executor = cx.background_executor().clone();
        cx.spawn(async move |app, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = executor
                .spawn(async move {
                    let name = path
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Imported measurement".into());
                    let text = std::fs::read_to_string(path)
                        .map_err(|error| format!("Could not read the file. {error}"))?;
                    let points = parse_curve_text(&text)?;
                    Ok::<_, String>(ImportPreview {
                        point_count: points.len(),
                        entry: ImportedMeasurement {
                            name,
                            points: downsample(&points, STORED_POINTS),
                        },
                    })
                })
                .await;
            let _ = app.update(cx, |app, cx| {
                if app.page != origin {
                    return;
                }
                match result {
                    Ok(preview) => {
                        app.local_measurement = LocalMeasurementUi {
                            preview: Some(preview),
                            ..Default::default()
                        };
                        app.page = Page::LocalMeasurement;
                    }
                    Err(error) => {
                        app.local_measurement.status = Some(error);
                        if app.page != Page::LocalMeasurement {
                            app.open_local_measurements_list();
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_import(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = &self.local_measurement.preview else {
            return;
        };
        let mut entry = preview.entry.clone();
        entry.name = entry.name.trim().into();
        if entry.name.is_empty() {
            return;
        }
        let mut index = 0;
        match self.local_state.update(|preferences| {
            index = preferences.imported_measurements.len();
            preferences.imported_measurements.push(entry);
            Ok(())
        }) {
            Ok(()) => self.open_local_measurement(index, cx),
            Err(error) => {
                self.local_measurement.status =
                    Some(format!("Could not save the measurement. {error}"));
                cx.notify();
            }
        }
    }

    fn change_local_measurement(
        &mut self,
        index: usize,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let original = self
            .local_state
            .values()
            .imported_measurements
            .get(index)
            .cloned();
        match self.local_state.update(|preferences| {
            let entry = preferences
                .imported_measurements
                .get_mut(index)
                .filter(|entry| Some(&**entry) == original.as_ref())
                .ok_or("The stored measurement changed. Reopen it from Saved.")?;
            if let Some(name) = &name {
                entry.name.clone_from(name);
            } else {
                preferences.imported_measurements.remove(index);
            }
            Ok(())
        }) {
            Ok(()) if name.is_none() => {
                self.local_measurement = LocalMeasurementUi::default();
                self.open_local_measurements_list();
            }
            Ok(()) => {
                self.local_measurement.panel = MeasurementPanel::Closed;
                self.local_measurement.status = None;
            }
            Err(error) => self.local_measurement.status = Some(error),
        }
        cx.notify();
    }

    pub(super) fn local_reference_is_restricted(&self) -> bool {
        let Some((measurement, ReferenceCurve::Ready(_))) = &self.local_measurement.reference
        else {
            return false;
        };
        self.catalog.as_ref().is_some_and(|catalog| {
            catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
        })
    }

    fn set_local_reference(&mut self, reference: MeasurementRef, cx: &mut Context<Self>) {
        self.local_measurement.panel = MeasurementPanel::Closed;
        self.local_measurement.loading_reference = None;
        let label = reference_label(&reference);
        let current = self
            .catalog
            .as_ref()
            .and_then(|catalog| self.current_catalog_measurement(catalog));
        if current.as_ref() == Some(&reference)
            && let Some(curve) = self.cea2034_curves.get("On Axis")
        {
            let mut trace = GenericTrace::new(crate::types::TraceKind::Scatter, label);
            trace.x = curve.freq.to_vec();
            trace.y = curve.spl.to_vec();
            trace.color = d3rs::color::D3Color::rgb(213, 88, 36);
            self.local_measurement.reference =
                Some((reference, ReferenceCurve::Ready(Box::new(trace))));
            cx.notify();
            return;
        }
        self.local_measurement.reference = Some((reference.clone(), ReferenceCurve::Loading));
        let public = self.has_public_figure_source(&reference);
        let online = self.online_requests;
        let work = self.data_task(
            async move {
                let plot = SpeakerPlots {
                    speaker: &reference.speaker,
                    version: &reference.version,
                    public_source: public.then_some(&reference),
                    online,
                }
                .measurement("CEA2034")
                .await?;
                let mut trace = parse_plot(&plot)?
                    .traces
                    .into_iter()
                    .find(|trace| trace.name.as_str() == "On Axis" && !trace.x.is_empty())
                    .ok_or("This measurement has no on-axis curve.")?;
                trace.name = label;
                trace.color = d3rs::color::D3Color::rgb(213, 88, 36);
                Ok(trace)
            },
            cx,
        );
        self.local_measurement.loading_reference = Some(cx.spawn(async move |app, cx| {
            let curve = match work.await {
                Ok(trace) => ReferenceCurve::Ready(Box::new(trace)),
                Err(error) => ReferenceCurve::Error(error),
            };
            let _ = app.update(cx, |app, cx| {
                if let Some((_, previous)) = &mut app.local_measurement.reference {
                    *previous = curve;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn local_name_input(
        &self,
        id: &'static str,
        value: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        let input = with_software_keyboard(
            Input::new(id)
                .aria_label("Measurement name")
                .size(gpui_ui_kit::InputSize::Sm)
                .value(value)
                .on_text_change(move |name, _, cx| {
                    let _ = entity.update(cx, |app, cx| {
                        if let Some(preview) = &mut app.local_measurement.preview {
                            preview.entry.name = name.to_owned();
                        } else if let MeasurementPanel::Rename(current) =
                            &mut app.local_measurement.panel
                        {
                            *current = name.to_owned();
                        }
                        cx.notify();
                    });
                }),
        );
        self.form_field("Measurement name", input, cx)
    }

    fn local_status(&self, theme: &Theme) -> Option<Div> {
        self.local_measurement.status.clone().map(|status| {
            div()
                .text_sm()
                .text_color(theme.text_secondary)
                .child(status)
        })
    }

    fn render_import_preview(&self, preview: &ImportPreview, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let points = &preview.entry.points;
        let (first, last) = (points[0].0, points[points.len() - 1].0);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                gpui_ui_kit::StepIndicator::new(
                    "import-measurement-steps",
                    vec![
                        gpui_ui_kit::StepItem::new("Choose file")
                            .status(gpui_ui_kit::StepItemStatus::Completed),
                        gpui_ui_kit::StepItem::new("Review & save")
                            .status(gpui_ui_kit::StepItemStatus::Active),
                        gpui_ui_kit::StepItem::new("Analyze & EQ")
                            .status(gpui_ui_kit::StepItemStatus::NotVisited),
                    ],
                )
                .size(gpui_ui_kit::StepIndicatorSize::Sm),
            )
            .child(div().font_weight(FontWeight::BOLD).child("Import preview"))
            .child(self.local_name_input("import-measurement-name", preview.entry.name.clone(), cx))
            .child(format!(
                "{} points · {first:.1}–{last:.1} Hz · Frequency in Hz, level in dB SPL",
                preview.point_count
            ))
            .when(preview.point_count > points.len(), |el| {
                el.child(format!(
                    "The stored curve will contain {} resampled points.",
                    points.len()
                ))
            })
            .children(self.local_status(&theme))
            .child(local_chart(
                &preview.entry,
                None,
                self.content_width,
                190.0,
                &theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("save-import", "Save measurement")
                            .variant(ButtonVariant::Primary)
                            .disabled(preview.entry.name.trim().is_empty())
                            .on_click_event(cx.listener(|app, _, window, cx| {
                                dismiss_text_input(window, cx);
                                app.save_import(cx);
                            })),
                    )
                    .child(self.choose_import_file(cx))
                    .child(
                        Button::new("cancel-import", "Cancel").on_click_event(cx.listener(
                            |app, _, window, cx| {
                                dismiss_text_input(window, cx);
                                app.local_measurement = LocalMeasurementUi::default();
                                app.open_local_measurements_list();
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    pub(super) fn choose_import_file(&self, cx: &mut Context<Self>) -> Button {
        Button::new("retry-import", "Choose another file").on_click_event(cx.listener(
            |app, _, window, cx| {
                dismiss_text_input(window, cx);
                app.import_measurement(cx);
            },
        ))
    }

    fn render_reference_picker(&self, query: &str, cx: &mut Context<Self>) -> Div {
        let entity = cx.entity().downgrade();
        let matches: Vec<_> = self
            .catalog
            .as_ref()
            .into_iter()
            .flat_map(|catalog| {
                self.browse_matches(query)
                    .into_iter()
                    .take(6)
                    .flat_map(move |name| catalog.measurements(&name).collect::<Vec<_>>())
            })
            .take(18)
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(with_software_keyboard_search(
                SearchBar::new("local-reference-search")
                    .aria_label("Find a catalogue reference")
                    .placeholder("Find a speaker by brand or model")
                    .value(query.to_owned())
                    .on_change(move |text, _, cx| {
                        let _ = entity.update(cx, |app, cx| {
                            app.local_measurement.panel =
                                MeasurementPanel::Reference(text.to_owned());
                            cx.notify();
                        });
                    }),
            ))
            .when(matches.is_empty(), |el| {
                el.child(if self.catalog.is_some() {
                    "No matching interactive measurements."
                } else {
                    "Load the speaker catalogue to choose a reference."
                })
            })
            .children(matches.into_iter().enumerate().map(|(index, reference)| {
                let label = reference_label(&reference);
                Button::new(format!("local-reference-{index}"), label).on_click_event(cx.listener(
                    move |app, _, window, cx| {
                        dismiss_text_input(window, cx);
                        app.set_local_reference(reference.clone(), cx);
                    },
                ))
            }))
    }

    fn render_measurement_management(
        &self,
        entry: &ImportedMeasurement,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let panel = &self.local_measurement.panel;
        let content = div().flex().flex_col().gap_2();
        match panel {
            MeasurementPanel::Manage => {
                let name = entry.name.clone();
                Some(
                    content.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("rename-local-measurement", "Rename").on_click_event(
                                    cx.listener(move |app, _, _, cx| {
                                        app.local_measurement.panel =
                                            MeasurementPanel::Rename(name.clone());
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                Button::new("delete-local-measurement", "Delete")
                                    .variant(ButtonVariant::Destructive)
                                    .on_click_event(cx.listener(|app, _, _, cx| {
                                        app.local_measurement.panel = MeasurementPanel::Delete;
                                        cx.notify();
                                    })),
                            ),
                    ),
                )
            }
            MeasurementPanel::Rename(value) => {
                let name = value.trim().to_owned();
                Some(
                    content
                        .child(self.local_name_input(
                            "rename-local-measurement-input",
                            value.clone(),
                            cx,
                        ))
                        .child(
                            Button::new("save-local-measurement-name", "Save name")
                                .disabled(name.is_empty())
                                .on_click_event(cx.listener(move |app, _, window, cx| {
                                    dismiss_text_input(window, cx);
                                    app.change_local_measurement(index, Some(name.clone()), cx);
                                })),
                        ),
                )
            }
            MeasurementPanel::Delete => Some(
                content
                    .child(format!("Delete the stored measurement ‘{}’?", entry.name))
                    .child(
                        Button::new("confirm-delete-local-measurement", "Delete measurement")
                            .variant(ButtonVariant::Destructive)
                            .on_click_event(cx.listener(move |app, _, _, cx| {
                                app.change_local_measurement(index, None, cx);
                            })),
                    ),
            ),
            _ => None,
        }
        .map(|content| {
            content.child(
                Button::new("close-local-measurement-management", "Cancel").on_click_event(
                    cx.listener(|app, _, window, cx| {
                        dismiss_text_input(window, cx);
                        app.local_measurement.panel = MeasurementPanel::Closed;
                        cx.notify();
                    }),
                ),
            )
        })
    }

    pub(super) fn render_local_measurement(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let body = div()
            .id("local-measurement-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_3();
        let content = if let Some(preview) = &self.local_measurement.preview {
            self.render_import_preview(preview, cx)
        } else if let Some((index, entry)) = self.local_measurement.index.and_then(|index| {
            self.local_state
                .values()
                .imported_measurements
                .get(index)
                .cloned()
                .map(|entry| (index, entry))
        }) {
            let reference = self.local_measurement.reference.as_ref();
            let overlay = reference.and_then(|(_, curve)| match curve {
                ReferenceCurve::Ready(trace) => Some(trace.as_ref()),
                _ => None,
            });
            let summary = stats(&entry.points);
            let frequency =
                |value: Option<f64>| value.map_or_else(|| "—".into(), |v| format!("{v:.0} Hz"));
            let details = div()
                .id("local-measurement-stats")
                .debug_selector(|| "local-measurement-stats".into())
                .text_sm()
                .text_color(theme.text_secondary)
                .child(format!(
                    "{} stored points · Mean level {:.1} dB · Bass extension {} · Treble {} · 100 Hz–10 kHz peak-to-peak {:.1} dB",
                    entry.points.len(),
                    summary.mean_level,
                    frequency(summary.low_3db),
                    frequency(summary.high_3db),
                    summary.band_deviation,
                ));
            let plot = local_chart(
                &entry,
                overlay,
                if self.content_width >= 800.0 {
                    self.content_width - 220.0
                } else {
                    self.content_width
                },
                320.0,
                &theme,
            );
            div()
                .child(
                    div()
                        .id("local-measurement")
                        .debug_selector(|| "local-measurement".into())
                        .size_0(),
                )
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child("Local file"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("local-reference-picker", "Reference").on_click_event(
                                cx.listener(|app, _, window, cx| {
                                    dismiss_text_input(window, cx);
                                    app.local_measurement.panel = match app.local_measurement.panel
                                    {
                                        MeasurementPanel::Reference(_) => MeasurementPanel::Closed,
                                        _ => MeasurementPanel::Reference(String::new()),
                                    };
                                    cx.notify();
                                }),
                            ),
                        )
                        .children(reference.map(|_| {
                            Button::new("clear-local-reference", "Clear reference").on_click_event(
                                cx.listener(|app, _, _, cx| {
                                    app.local_measurement.loading_reference = None;
                                    app.local_measurement.reference = None;
                                    cx.notify();
                                }),
                            )
                        }))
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
                                    .disabled(self.eq.generating)
                                    .on_click_event(
                                        cx.listener(|app, _, _, cx| app.show_generation_setup(cx)),
                                    ),
                                )
                            }
                            #[cfg(target_family = "wasm")]
                            {
                                None::<Button>
                            }
                        })
                        .child(
                            Button::new("manage-local-measurement", "More")
                                .aria_label("More measurement actions")
                                .on_click_event(cx.listener(|app, _, window, cx| {
                                    dismiss_text_input(window, cx);
                                    app.local_measurement.panel = MeasurementPanel::Manage;
                                    cx.notify();
                                })),
                        ),
                )
                .children(self.render_measurement_management(&entry, index, cx))
                .children(self.local_status(&theme))
                .children(self.eq_job_status())
                .children({
                    #[cfg(not(target_family = "wasm"))]
                    {
                        self.render_generation_setup(cx)
                    }
                    #[cfg(target_family = "wasm")]
                    {
                        None::<Div>
                    }
                })
                .when_some(reference, |content, (measurement, curve)| {
                    let label = reference_label(measurement);
                    content.child(match curve {
                        ReferenceCurve::Loading => format!("{label} · Loading…"),
                        ReferenceCurve::Ready(_) => {
                            format!("{label} · On axis · No level normalization")
                        }
                        ReferenceCurve::Error(error) => format!("{label} · {error}"),
                    })
                })
                .when_some(
                    match &self.local_measurement.panel {
                        MeasurementPanel::Reference(query) => Some(query),
                        _ => None,
                    },
                    |content, query| content.child(self.render_reference_picker(query, cx)),
                )
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .when(self.content_width < 800.0, |el| el.flex_col())
                        .child(plot)
                        .child(div().flex_1().min_w_0().child("Details").child(details)),
                )
        } else {
            self.render_local_measurements_section(cx)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(body.child(content))
    }
}

fn reference_label(reference: &MeasurementRef) -> String {
    format!("{} · {}", reference.speaker, reference.label())
}

fn local_chart(
    entry: &ImportedMeasurement,
    overlay: Option<&GenericTrace>,
    width: f32,
    height: f32,
    theme: &Theme,
) -> impl IntoElement {
    let mut trace = GenericTrace::new(crate::types::TraceKind::Scatter, entry.name.clone());
    trace.x = entry.points.iter().map(|point| point.0).collect();
    trace.y = entry.points.iter().map(|point| point.1).collect();
    trace.color = d3rs::color::D3Color::rgb(31, 119, 180);
    let mut traces = vec![trace];
    traces.extend(overlay.cloned());
    let plot = PlotData {
        traces,
        layout: PlotLayout {
            x_axis: AxisLayout {
                title: "Frequency (Hz)".into(),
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
    let graph = GraphDef {
        measurement: "Frequency Response",
        label: "Imported measurement",
        renderer: GraphRenderer::FrequencyChart,
        y_title: "SPL (dB)",
        y_step: 0.0,
    };
    crate::render::generic::render_generic_freq_chart(
        &plot,
        &graph,
        &std::collections::HashSet::new(),
        width,
        height,
        theme,
        &crate::types::GraphDisplayOptions::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::super::navigation::Page;
    use super::super::spinorama_app::SpinoramaApp;
    use crate::preferences::{ImportedMeasurement, LocalState};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    async fn import_requires_saving_the_preview(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("Office sweep.csv");
        let csv = (20..300)
            .map(|frequency| format!("{frequency},80\n"))
            .collect::<String>();
        std::fs::write(&file, csv).unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.open_local_measurements_list();
            app
        });
        window
            .update(cx, |app, _, cx| app.import_measurement(cx))
            .unwrap();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        window
            .update(cx, |app, _, cx| {
                assert_eq!(app.page, Page::LocalMeasurement);
                assert!(app.local_measurement.preview.is_none());
                assert!(app.local_measurement.status.is_none());
                app.import_measurement(cx);
            })
            .unwrap();

        cx.simulate_path_prompt_response(|options| {
            assert!(
                options
                    .extensions
                    .iter()
                    .any(|extension| extension.as_str() == "csv")
            );
            Some(vec![file])
        });
        cx.run_until_parked();
        window
            .update(cx, |app, _, cx| {
                assert_eq!(app.page, Page::LocalMeasurement);
                let preview = app
                    .local_measurement
                    .preview
                    .as_ref()
                    .expect("import preview");
                assert_eq!(preview.point_count, 280);
                assert_eq!(preview.entry.points.len(), 240);
                assert_eq!(preview.entry.points.last().unwrap().0, 299.0);
                assert!(app.local_state.values().imported_measurements.is_empty());
                app.save_import(cx);
                assert!(app.local_measurement.preview.is_none());
            })
            .unwrap();
        let restored = LocalState::open(Some(directory.path()));
        let persisted = restored.values();
        assert_eq!(persisted.imported_measurements[0].name, "Office sweep");
        assert_eq!(persisted.imported_measurements[0].points.len(), 240);
    }

    #[gpui::test]
    async fn imported_measurement_uses_only_an_explicit_reference(cx: &mut TestAppContext) {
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
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.selected_speaker = Some("A Pair".into());
            let plot =
                serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                    .unwrap();
            app.cea2034_curves =
                crate::api::extract_cea2034_curves_original(&plot, "CEA2034").unwrap();
            app.open_local_measurements_list();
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
                assert!(app.local_measurement.reference.is_none());
            })
            .unwrap();
        assert!(cx.debug_bounds("local-measurement-stats").is_some());
        window
            .update(&mut cx, |app, _, cx| {
                let reference = app
                    .catalog
                    .as_ref()
                    .unwrap()
                    .default_measurement("A Pair")
                    .unwrap();
                app.set_local_reference(reference.clone(), cx);
                let (selected, curve) = app.local_measurement.reference.as_ref().unwrap();
                assert_eq!(selected, &reference);
                assert!(
                    matches!(curve, super::ReferenceCurve::Ready(trace) if !trace.x.is_empty())
                );
            })
            .unwrap();
    }
}
