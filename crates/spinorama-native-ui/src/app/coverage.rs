use super::SpinoramaApp;
use super::navigation::Page;
use crate::{
    api::{ContourPlotData, fetch_contour_measurement},
    catalog::MeasurementRef,
    types::{AxisLayout, GenericTrace, GraphDef, GraphRenderer, PlotData, PlotLayout, TraceKind},
};
use gpui::{App, Entity, FontWeight, IntoElement, RenderOnce, Task, Window, div, prelude::*, px};
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, Spinner, theme::ThemeExt};
use std::collections::HashSet;

const PLANES: [(&str, &str); 2] = [
    ("Horizontal", "SPL Horizontal Contour Normalized"),
    ("Vertical", "SPL Vertical Contour Normalized"),
];

const DEF: GraphDef = GraphDef {
    measurement: "-6 dB coverage",
    label: "Coverage at −6 dB",
    renderer: GraphRenderer::FrequencyChart,
    y_title: "Angle (°)",
    y_step: 45.0,
};

fn coverage_curves(data: &ContourPlotData) -> Option<PlotData> {
    let mut angles: Vec<_> = data
        .angles
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, angle)| angle.is_finite())
        .collect();
    angles.sort_by(|(_, a), (_, b)| a.abs().total_cmp(&b.abs()));
    let mut traces = Vec::new();
    for (sign, name, color) in [
        (1.0, "Positive angle", (71, 88, 169)),
        (-1.0, "Negative angle", (116, 84, 112)),
    ] {
        let mut trace = GenericTrace::new(TraceKind::Scatter, name);
        trace.color = d3rs::color::D3Color::rgb(color.0, color.1, color.2);
        trace.stroke_width = 2.0;
        trace.dash = (sign < 0.0).then(|| "dot".into());
        trace.x.clone_from(&data.freq);
        for column in 0..data.freq_count {
            let mut previous: Option<(f64, f64)> = None;
            let crossing = angles
                .iter()
                .filter(|(_, angle)| sign * angle >= 0.0)
                .find_map(|&(index, angle)| {
                    let Some(value) = data
                        .spl
                        .get(index * data.freq_count + column)
                        .copied()
                        .filter(|value| value.is_finite())
                    else {
                        previous = None;
                        return None;
                    };
                    if let Some((prior_angle, prior_value)) = previous
                        && prior_value >= -6.0
                        && value < -6.0
                    {
                        return Some(
                            prior_angle
                                + (-6.0 - prior_value) / (value - prior_value)
                                    * (angle - prior_angle),
                        );
                    }
                    previous = Some((angle, value));
                    None
                });
            trace.y.push(crossing.unwrap_or(f64::NAN));
        }
        if trace.y.iter().any(|value| value.is_finite()) {
            traces.push(trace);
        }
    }
    if traces.is_empty() {
        return None;
    }
    Some(PlotData {
        traces,
        layout: PlotLayout {
            x_axis: AxisLayout {
                log: true,
                ..Default::default()
            },
            y_axis: AxisLayout {
                range: Some((-180.0, 180.0)),
                ..Default::default()
            },
            ..Default::default()
        },
    })
}

#[derive(Default)]
struct Preview {
    task: Option<Task<()>>,
    plots: Option<[Option<PlotData>; 2]>,
}

#[derive(IntoElement)]
pub(super) struct Coverage {
    pub(super) app: Entity<SpinoramaApp>,
    pub(super) measurement: MeasurementRef,
    pub(super) width: f32,
}

impl RenderOnce for Coverage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = format!(
            "coverage-{}-{}",
            self.measurement.speaker, self.measurement.version
        );
        let state = window.use_keyed_state(key, cx, |_, _| Preview::default());
        let theme = cx.theme();
        let width = self.width.min(1120.0);
        let app_ref = self.app.read(cx);
        let side_by_side = width >= 680.0 && app_ref.content_width > app_ref.content_height;
        let cell = if side_by_side {
            (width - 12.0) / 2.0
        } else {
            width
        };
        let current = state.read(cx);
        let body = div().min_w_0().flex().flex_col().gap_2();
        if let Some(plots) = current.plots.as_ref() {
            if plots.iter().all(Option::is_none) {
                return body.child("No −6 dB crossings in the available contour data.");
            }
            return body.child(
                div()
                    .flex()
                    .gap_3()
                    .when(!side_by_side, |el| el.flex_col())
                    .children(
                        plots
                            .iter()
                            .zip(PLANES)
                            .filter_map(|(plot, (label, graph))| {
                                let mut plot = plot.as_ref()?.clone();
                                let options = self.app.read(cx).graph_defaults(graph);
                                crate::render::adapt_plot_colors(
                                    &mut plot,
                                    options.palette,
                                    &theme,
                                );
                                let app = self.app.clone();
                                let measurement = self.measurement.clone();
                                Some(
                                    div()
                                        .w(px(cell))
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(format!("{label} coverage at −6 dB")),
                                        )
                                        .child({
                                            let (cov_w, cov_h) =
                                                spinorama_dsp::plot_style::fit_aspect_box(
                                                    cell,
                                                    260.0,
                                                    spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
                                                    110.0,
                                                );
                                            crate::render::generic::render_generic_freq_chart(
                                                &plot,
                                                &DEF,
                                                &HashSet::new(),
                                                cov_w,
                                                cov_h,
                                                &theme,
                                                &options,
                                            )
                                        })
                                        .child(
                                            div().flex().children(
                                                crate::types::GRAPH_CATALOG
                                                    .iter()
                                                    .position(|def| def.measurement == graph)
                                                    .map(|index| {
                                                        Button::new(
                                                            ("coverage-contour", index),
                                                            format!("Open {label} contour"),
                                                        )
                                                        .size(ButtonSize::Sm)
                                                        .variant(ButtonVariant::Secondary)
                                                        .on_click(move |_, cx| {
                                                            app.update(cx, |app, cx| {
                                                                app.speaker_back =
                                                                    Page::SpeakerInfo;
                                                                app.show_catalog_variant(
                                                                    measurement.clone(),
                                                                    Some(index),
                                                                    cx,
                                                                );
                                                            })
                                                        })
                                                    }),
                                            ),
                                        ),
                                )
                            }),
                    ),
            );
        }
        if current.task.is_some() {
            return body.child(Spinner::new());
        }
        let app = self.app;
        let measurement = self.measurement;
        body.child(
            div().flex().child(
                Button::new("show-coverage", "Show coverage by frequency")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Secondary)
                    .on_click(move |_, cx| {
                        let measurement = measurement.clone();
                        let task = app.read(cx).data_task(
                            async move {
                                let fetch = |graph| {
                                    fetch_contour_measurement(
                                        &measurement.speaker,
                                        &measurement.version,
                                        graph,
                                    )
                                };
                                let [(_, horizontal), (_, vertical)] = PLANES;
                                #[cfg(not(target_family = "wasm"))]
                                let (left, right) =
                                    tokio::join!(fetch(horizontal), fetch(vertical));
                                #[cfg(target_family = "wasm")]
                                let (left, right) =
                                    (fetch(horizontal).await, fetch(vertical).await);
                                Ok([left, right]
                                    .map(|data| data.ok().as_ref().and_then(coverage_curves)))
                            },
                            cx,
                        );
                        state.update(cx, |preview, cx| {
                            preview.task = Some(cx.spawn(async move |preview, cx| {
                                let result = task.await.unwrap_or_default();
                                let _ = preview.update(cx, |preview, cx| {
                                    preview.plots = Some(result);
                                    preview.task = None;
                                    cx.notify();
                                });
                            }));
                            cx.notify();
                        });
                    }),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_interpolates_each_crossing_without_filling_missing_angles() {
        let data = ContourPlotData {
            freq: vec![500.0, 1000.0],
            angles: vec![-45.0, 0.0, 45.0, 90.0],
            spl: vec![-12.0, f64::NAN, 0.0, 0.0, -4.0, -2.0, -8.0, -4.0],
            freq_count: 2,
            angle_count: 4,
        };
        let plot = coverage_curves(&data).unwrap();
        assert_eq!(plot.traces[0].y[0], 67.5);
        assert_eq!(plot.traces[1].y[0], -22.5);
        assert!(plot.traces.iter().all(|trace| trace.y[1].is_nan()));
    }
}
