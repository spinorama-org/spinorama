//! Embedded speaker graphs for the Details tab and graph gallery.

use super::SpinoramaApp;
use crate::{
    api::{SpeakerPlots, parse_plot},
    catalog::MeasurementRef,
    comparison::detail_image_url,
    public_assets::PlotImage,
    render::generic::{render_generic_bars, render_generic_polar, render_generic_subplots},
    types::{GraphRenderer, PlotData, apply_display_options, graph_for_measurement},
};
use gpui::{App, Entity, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px};
use gpui_ui_kit::theme::ThemeExt;
use std::collections::HashSet;

enum Figure {
    Loading { _task: gpui::Task<()> },
    Plot(&'static crate::types::GraphDef, Box<PlotData>),
    Image(PlotImage),
    Unavailable,
}

#[derive(IntoElement)]
pub(super) struct SpeakerFigure {
    app: Entity<SpinoramaApp>,
    measurement: MeasurementRef,
    graph: String,
    label: String,
    width: f32,
}

impl SpeakerFigure {
    pub(super) fn new(
        app: Entity<SpinoramaApp>,
        measurement: MeasurementRef,
        graph: &str,
        label: &str,
        width: f32,
    ) -> Self {
        Self {
            app,
            measurement,
            graph: graph.into(),
            label: label.into(),
            width,
        }
    }
}

impl RenderOnce for SpeakerFigure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let app = self.app.read(cx);
        let (width, height) = super::gallery::figure_size(
            self.width,
            (app.content_height - super::navigation::TOOLBAR_HEIGHT).max(1.),
        );
        let public = app.has_public_figure_source(&self.measurement);
        let assets = app.public_assets();
        let url = detail_image_url(&self.measurement, &self.graph);
        let def = graph_for_measurement(&self.graph);
        let live = def.filter(|def| {
            !matches!(
                def.renderer,
                GraphRenderer::Contour | GraphRenderer::Sphere | GraphRenderer::Surface3d
            )
        });
        let options = crate::types::GraphDisplayOptions {
            // Each thumbnail represents its named graph, including the separate Group Delay graph.
            group_delay: false,
            ..app.graph_defaults(&self.graph)
        };
        let key = format!(
            "figure:{}:{url}:{}",
            self.measurement.version, assets.online
        );
        let state = window.use_keyed_state(key, cx, |_, cx| {
            let measurement = self.measurement;
            let graph = self.graph;
            let task = self.app.read(cx).data_task(
                async move {
                    let source = SpeakerPlots {
                        speaker: &measurement.speaker,
                        version: &measurement.version,
                        online: assets.online,
                        public_source: public.then_some(&measurement),
                    };
                    if let Some(def) = live
                        && let Ok(plot) = source
                            .measurement(&graph)
                            .await
                            .and_then(|value| parse_plot(&value))
                        && !plot.traces.is_empty()
                    {
                        return Ok(Figure::Plot(def, Box::new(plot)));
                    }
                    assets.picture(url).await.map(Figure::Image)
                },
                cx,
            );
            let task = cx.spawn(async move |state, cx| {
                let result = task.await.unwrap_or(Figure::Unavailable);
                let _ = state.update(cx, |state, cx| {
                    *state = result;
                    cx.notify();
                });
            });
            Figure::Loading { _task: task }
        });
        let graph_id = format!("speaker-figure-{}", self.label);
        let body = div()
            .id(graph_id.clone())
            .debug_selector(move || graph_id.clone())
            .w(px(width))
            .max_w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.label),
            );
        div().child(match state.read(cx) {
            Figure::Loading { .. } => body.child(gpui_ui_kit::Spinner::new()),
            Figure::Image(image) => body.child(
                super::published_picture::plot_picture(image.value.clone(), width)
                    .max_h(px(height)),
            ),
            Figure::Plot(def, data) => {
                body.child(plot_preview(data, def, options, width, height, cx))
            }
            Figure::Unavailable => return div(),
        })
    }
}

pub(super) fn plot_preview(
    data: &PlotData,
    def: &crate::types::GraphDef,
    options: crate::types::GraphDisplayOptions,
    width: f32,
    height: f32,
    cx: &App,
) -> gpui::Div {
    let mut plot = apply_display_options(data, &options);
    if !matches!(
        def.renderer,
        GraphRenderer::BarChart | GraphRenderer::PolarChart | GraphRenderer::Subplot
    ) {
        return super::graph_eq::frequency_chart(&plot, def, options, width, height, cx);
    }
    let theme = cx.theme();
    crate::render::adapt_plot_colors(&mut plot, options.palette, &theme);
    let hidden = HashSet::new();
    match def.renderer {
        GraphRenderer::BarChart => {
            if def.measurement.contains("_hist_") {
                plot.layout.x_axis.title = "Deviation (dB)".into();
                plot.layout.y_axis.title = "Count".into();
            }
            render_generic_bars(&plot, &hidden, width, height, &theme, options.grid)
        }
        GraphRenderer::PolarChart => {
            render_generic_polar(&plot, &hidden, width.min(height), &theme, Some(&options))
        }
        _ => render_generic_subplots(&plot, def, &hidden, width, height, &theme, &options),
    }
}
