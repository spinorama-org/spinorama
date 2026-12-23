//! Embedded speaker graphs for the Details tab, EQ overview, and graph gallery.

use super::SpinoramaApp;
use crate::{
    api::{SpeakerPlots, contour_plot_data, parse_plot},
    catalog::MeasurementRef,
    comparison::image_url,
    public_assets::PlotImage,
    render::generic::{render_generic_bars, render_generic_polar, render_generic_subplots},
    types::{GraphRenderer, PlotData, apply_display_options, graph_for_measurement},
};
use d3rs::gpu3d::{Surface3DConfig, Surface3DElement, SurfacePlotType};
use gpui::{
    App, Entity, FontWeight, IntoElement, ObjectFit, RenderImage, RenderOnce, Window, div, img,
    prelude::*, px,
};
use gpui_ui_kit::theme::ThemeExt;
use std::collections::HashSet;
use std::sync::Arc;

enum Figure {
    Loading { _task: gpui::Task<()> },
    Plot(&'static crate::types::GraphDef, Box<PlotData>),
    Raster(Arc<RenderImage>),
    Surface(Arc<super::Surface3DData>),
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
        let restricted = app.browse_catalog().is_some_and(|catalog| {
            catalog.measurement_is_restricted(&self.measurement.speaker, &self.measurement.version)
        });
        let assets = app.public_assets();
        let def = graph_for_measurement(&self.graph);
        let cache_url = image_url(
            &self.measurement,
            def.map_or(self.graph.as_str(), |d| d.picture_measurement()),
        );
        let options = crate::types::GraphDisplayOptions {
            // Each thumbnail represents its named graph, including the separate Group Delay graph.
            group_delay: false,
            ..app.graph_defaults(&self.graph)
        };
        let dark = cx.theme().variant.is_dark();
        let key = format!(
            "figure:{}:{}:{}:{}:{}",
            self.measurement.speaker,
            self.measurement.version,
            self.graph,
            assets.online,
            restricted
        );
        let state = window.use_keyed_state(key, cx, |_, cx| {
            let measurement = self.measurement;
            let task = self.app.read(cx).data_task(
                async move {
                    if assets.online {
                        let source = SpeakerPlots {
                            speaker: &measurement.speaker,
                            version: &measurement.version,
                            online: true,
                            public_source: public.then_some(&measurement),
                        };
                        if let Some(def) = def {
                            let value = source.measurement(def.measurement).await?;
                            match def.renderer {
                                GraphRenderer::Surface3d => {
                                    let grid = contour_plot_data(&value)?;
                                    return Ok(Figure::Surface(Arc::new(
                                        super::contour_surface_data(&grid, None),
                                    )));
                                }
                                GraphRenderer::Contour | GraphRenderer::Sphere => {
                                    let grid = contour_plot_data(&value)?;
                                    let colors = super::contour_views::ContourColors {
                                        palette: options.contour_palette,
                                        bands: options.contour_bands,
                                    };
                                    let globe = def.renderer == GraphRenderer::Sphere;
                                    let rgba =
                                        super::contour_views::preview_raster(&grid, colors, globe)
                                            .ok_or("No measured contour")?;
                                    if !restricted
                                        && let Some(bytes) =
                                            crate::render::raster_cache::encode_bgra_png(&rgba)
                                    {
                                        let _ = assets
                                            .save_generated_picture(&cache_url, &bytes, false);
                                    }
                                    return Ok(Figure::Raster(Arc::new(RenderImage::new(vec![
                                        image::Frame::new(rgba),
                                    ]))));
                                }
                                _ => {
                                    let plot = parse_plot(&value)?;
                                    if !plot.traces.is_empty() {
                                        if !restricted
                                            && let Some(bytes) =
                                                crate::render::raster_cache::render_plot_raster(
                                                    &plot, def, &options, dark, 900, 560,
                                                )
                                        {
                                            let _ = assets
                                                .save_generated_picture(&cache_url, &bytes, false);
                                        }
                                        return Ok(Figure::Plot(def, Box::new(plot)));
                                    }
                                }
                            }
                        }
                        return Err("Graph data unavailable from API.".into());
                    }
                    // Offline-only: read locally generated cached raster for unrestricted measurements.
                    assets
                        .read_cached_picture(&cache_url, restricted)
                        .map(Figure::Image)
                        .ok_or_else(|| "Offline image unavailable.".into())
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
            Figure::Raster(raster) => body.child(
                img(raster.clone())
                    .w(px(width))
                    .h(px(height))
                    .object_fit(ObjectFit::Contain),
            ),
            Figure::Surface(data) => {
                let bg = cx.theme().surface;
                let config = Surface3DConfig::new()
                    .colormap(options.contour_palette.surface_colormap())
                    .background_color(bg.r, bg.g, bg.b)
                    .plot_type(SurfacePlotType::Cartesian)
                    .show_colorbar(false);
                body.child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .child(Surface3DElement::new((**data).clone(), config)),
                )
            }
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
