use super::{SpinoramaApp, headphones::Plot, navigation::Page};
use crate::{
    headphones::{GraphView, HeadphoneGraph},
    measurement_import::{parse_curve_text, sample_log},
    types::{AxisLayout, GenericTrace, GraphDef, GraphRenderer, PlotData, PlotLayout, TraceKind},
};
use gpui::{Context, Div, PathPromptOptions, div, prelude::*};
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, theme::ThemeExt};
use std::{collections::HashSet, io::Read};

#[derive(Default)]
pub(super) struct TargetPreview {
    graph: Option<HeadphoneGraph>,
    result: Option<Result<(String, [PlotData; 2]), String>>,
    deviation: bool,
    request: u64,
}

fn target_plots(raw: &GenericTrace, points: &[(f64, f64)]) -> Result<[PlotData; 2], String> {
    let band = 300.0..=3000.0;
    let target: Vec<_> = raw
        .x
        .iter()
        .map(|&frequency| sample_log(points, frequency).unwrap_or(f64::NAN))
        .collect();
    let overlap =
        raw.x
            .iter()
            .zip(raw.y.iter().zip(&target))
            .filter(|(frequency, (level, target))| {
                band.contains(*frequency) && level.is_finite() && target.is_finite()
            });
    let (count, measurement_sum, target_sum) = overlap.fold(
        (0, 0.0, 0.0),
        |(count, measurement_sum, target_sum), (_, (level, target))| {
            (count + 1, measurement_sum + level, target_sum + target)
        },
    );
    if count < 2 {
        return Err(
            "The target and measurement need at least two shared samples between 300 Hz and 3 kHz."
                .into(),
        );
    }
    let measurement_mean = measurement_sum / f64::from(count);
    let target_mean = target_sum / f64::from(count);
    let mut measurement = GenericTrace::new(TraceKind::Scatter, "Measurement");
    measurement.color = d3rs::color::D3Color::rgb(63, 106, 183);
    measurement.x.clone_from(&raw.x);
    measurement.y = raw.y.iter().map(|level| level - measurement_mean).collect();
    let mut target_curve = GenericTrace::new(TraceKind::Scatter, "Custom target");
    target_curve.color = d3rs::color::D3Color::rgb(180, 104, 50);
    target_curve.dash = Some("dash".into());
    target_curve.x.clone_from(&raw.x);
    target_curve.y = target.iter().map(|level| level - target_mean).collect();
    let mut deviation = measurement.clone();
    deviation.name = "Measurement minus target".into();
    for (level, target) in deviation.y.iter_mut().zip(&target_curve.y) {
        *level -= target;
    }
    let plot = |traces| PlotData {
        traces,
        layout: PlotLayout {
            x_axis: AxisLayout {
                log: true,
                ..Default::default()
            },
            ..Default::default()
        },
    };
    Ok([plot(vec![measurement, target_curve]), plot(vec![deviation])])
}

impl SpinoramaApp {
    fn import_headphone_target(&mut self, cx: &mut Context<Self>) {
        let Some(graph) = self.headphone_graph() else {
            return;
        };
        let Plot::Interactive(plot) = &self.headphones.plot else {
            return;
        };
        let Some(raw) = plot
            .traces
            .iter()
            .find(|trace| trace.kind == TraceKind::Scatter && trace.visible && !trace.x.is_empty())
            .cloned()
        else {
            return;
        };
        let request = self.headphones.custom_target.request.wrapping_add(1);
        self.headphones.custom_target.request = request;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import headphone target".into()),
            extensions: vec!["csv".into(), "txt".into()],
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
                    const MAX_BYTES: usize = 2 * 1024 * 1024;
                    let mut text = String::new();
                    std::fs::File::open(&path)
                        .and_then(|file| {
                            file.take((MAX_BYTES + 1) as u64).read_to_string(&mut text)
                        })
                        .map_err(|error| format!("Could not read target. {error}"))?;
                    if text.len() > MAX_BYTES {
                        return Err("The target file exceeds 2 MB.".into());
                    }
                    let points = parse_curve_text(&text)?;
                    let name = path.file_name().map_or_else(
                        || "Custom target".to_owned(),
                        |name| name.to_string_lossy().into_owned(),
                    );
                    Ok((name, target_plots(&raw, &points)?))
                })
                .await;
            let _ = app.update(cx, |app, cx| {
                if app.page == Page::HeadphoneDetail
                    && app.headphones.custom_target.request == request
                    && app.headphone_graph().as_ref() == Some(&graph)
                {
                    app.headphones.custom_target = TargetPreview {
                        graph: Some(graph),
                        result: Some(result),
                        request,
                        deviation: false,
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn headphone_target_controls(
        &self,
        graph: &HeadphoneGraph,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if cfg!(target_family = "wasm")
            || graph.view != GraphView::Reference
            || graph.deviation
            || !matches!(&self.headphones.plot, Plot::Interactive(_))
        {
            return None;
        }
        let preview = &self.headphones.custom_target;
        let result = preview
            .result
            .as_ref()
            .filter(|_| preview.graph.as_ref() == Some(graph));
        let theme = cx.theme();
        let width = self.content_width.min(1000.0);
        let mut body = div().flex().flex_col().gap_2().child(
            div().flex().child(Self::plot_control_action(
                "import-headphone-target",
                Button::new("import-headphone-target", "Import target")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm),
                "Open a custom target CSV",
                cx,
                |app, _, cx| app.import_headphone_target(cx),
            )),
        );
        if let Some(result) = result {
            match result {
                Err(error) => {
                    body = body.child(div().text_sm().text_color(theme.error).child(error.clone()))
                }
                Ok((name, plots)) => {
                    let deviation = preview.deviation;
                    let graph = GraphDef {
                        measurement: "Custom headphone target",
                        label: if deviation {
                            "Target deviation"
                        } else {
                            "Measurement and target"
                        },
                        renderer: GraphRenderer::FrequencyChart,
                        y_title: if deviation {
                            "Deviation (dB)"
                        } else {
                            "Relative SPL (dB)"
                        },
                        y_step: 0.0,
                    };
                    let options = self.headphone_display();
                    let mut plot = plots[usize::from(deviation)].clone();
                    crate::render::adapt_plot_colors(&mut plot, options.palette, &theme);
                    body = body
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .child(name.clone())
                                .child(Self::plot_toggle(
                                    "custom-target-deviation",
                                    "Deviation",
                                    deviation,
                                    cx,
                                    |app, checked, _| {
                                        app.headphones.custom_target.deviation = checked
                                    },
                                ))
                                .child(Self::plot_control_action(
                                    "clear-headphone-target",
                                    Button::new("clear-headphone-target", "Remove target")
                                        .size(ButtonSize::Sm),
                                    "Remove custom target",
                                    cx,
                                    |app, _, _| {
                                        app.headphones.custom_target.result = None;
                                        app.headphones.custom_target.request =
                                            app.headphones.custom_target.request.wrapping_add(1);
                                    },
                                )),
                        )
                        .child({
                            let (target_w, target_h) = spinorama_dsp::plot_style::fit_aspect_box(
                                width,
                                360.0,
                                spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
                                130.0,
                            );
                            div().flex().justify_center().child(
                                crate::render::generic::render_generic_freq_chart(
                                    &plot,
                                    &graph,
                                    &HashSet::new(),
                                    target_w,
                                    target_h,
                                    &theme,
                                    &options,
                                ),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .children(plot.traces.iter().map(|trace| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_sm()
                                        .child(Self::legend_swatch(None, trace.color))
                                        .child(trace.name.clone())
                                })),
                        );
                }
            }
        }
        Some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_uses_log_interpolation_and_does_not_extrapolate() {
        let mut raw = GenericTrace::new(TraceKind::Scatter, "Headphone");
        raw.x = vec![200.0, 300.0, 900.0, 2700.0, 4000.0];
        raw.y = vec![71.0, 70.0, 73.0, 76.0, 81.0];
        let [overlay, deviation] = target_plots(&raw, &[(300.0, -6.0), (2700.0, 0.0)]).unwrap();
        for (actual, expected) in overlay.traces[1].y[1..4].iter().zip([-3.0, 0.0, 3.0]) {
            assert!((actual - expected).abs() < 1e-10);
        }
        assert!(
            deviation.traces[0].y[1..4]
                .iter()
                .all(|value| value.abs() < 1e-10)
        );
        assert!(deviation.traces[0].y[0].is_nan() && deviation.traces[0].y[4].is_nan());
    }
}
