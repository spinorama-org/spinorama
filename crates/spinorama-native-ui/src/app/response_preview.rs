use super::SpinoramaApp;
use crate::catalog::MeasurementRef;
use crate::types::{
    AxisLayout, GenericTrace, GraphDef, GraphRenderer, PlotData, PlotLayout, TraceKind,
};
use gpui::{Context, Div, div, prelude::*};
use gpui_ui_kit::theme::ThemeExt;

pub(super) fn trace(
    name: &str,
    frequencies: Vec<f64>,
    values: Vec<f64>,
    color: (u8, u8, u8),
) -> GenericTrace {
    let mut trace = GenericTrace::new(TraceKind::Scatter, name);
    trace.x = frequencies;
    trace.y = values;
    trace.color = d3rs::color::D3Color::rgb(color.0, color.1, color.2);
    trace
}

impl SpinoramaApp {
    pub(super) fn response_preview(
        &self,
        traces: Vec<GenericTrace>,
        y_title: &'static str,
        width: f32,
        editor: Option<((f64, f64), gpui::AnyElement)>,
        cx: &Context<Self>,
    ) -> Div {
        let plot = PlotData {
            traces,
            layout: PlotLayout {
                x_axis: AxisLayout {
                    title: "Frequency (Hz)".into(),
                    log: true,
                    range: editor.as_ref().map(|_| (10., 22_000.)),
                    ..Default::default()
                },
                y_axis: AxisLayout {
                    title: y_title.into(),
                    range: editor.as_ref().map(|(range, _)| *range),
                    ..Default::default()
                },
                ..Default::default()
            },
        };
        let def = GraphDef {
            measurement: "Frequency Response",
            label: "Frequency response",
            renderer: GraphRenderer::FrequencyChart,
            y_title,
            y_step: 0.,
        };
        let options = self.plot_defaults(crate::preferences::PlotFamily::Frequency);
        let legend = super::settings_preview::preview_legend(&plot, options, &cx.theme());
        let theme = cx.theme();
        let hidden = Default::default();
        let chart = crate::render::generic::render_frequency_chart_spec(
            crate::render::generic::FrequencyChartSpec {
                plot: &plot,
                def: &def,
                hidden: &hidden,
                size: (
                    width.min(1000.),
                    (self.content_height * 0.34).clamp(190., 320.),
                ),
                theme: &theme,
                options: &options,
                style: crate::render::generic::ChartStyle::Interactive {
                    compact_band_key: false,
                },
                cursor: None,
                overlay: editor.map(|(_, layer)| layer),
            },
        );
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(chart)
            .children(legend)
    }

    pub(super) fn load_reference_curves(
        &self,
        reference: MeasurementRef,
        cx: &Context<Self>,
    ) -> gpui::Task<Result<Vec<GenericTrace>, String>> {
        if self.selected_published_plot().as_ref() == Some(&reference)
            && !self.cea2034_curves.is_empty()
        {
            let traces: Vec<_> = [
                "On Axis",
                "Listening Window",
                "Early Reflections",
                "Sound Power",
            ]
            .into_iter()
            .filter_map(|name| {
                let curve = self.cea2034_curves.get(name)?;
                Some(trace(
                    name,
                    curve.freq.to_vec(),
                    curve.spl.to_vec(),
                    (60, 130, 195),
                ))
            })
            .collect();
            if !traces.is_empty() {
                return gpui::Task::ready(Ok(traces));
            }
        }
        let online = self.online_requests;
        let public = self.has_public_figure_source(&reference);
        let fetch = self.data_task(
            async move {
                let source = crate::api::SpeakerPlots {
                    speaker: &reference.speaker,
                    version: &reference.version,
                    public_source: public.then_some(&reference),
                    online,
                };
                for graph in ["CEA2034", "On Axis"] {
                    let payload = match source.measurement(graph).await {
                        Ok(payload) => payload,
                        Err(error) if graph == "On Axis" => return Err(error),
                        Err(_) => continue,
                    };
                    let curves: Vec<_> = crate::api::parse_plot(&payload)?
                        .traces
                        .into_iter()
                        .filter(|t| {
                            [
                                "On Axis",
                                "Listening Window",
                                "Sound Power",
                                "Early Reflections",
                            ]
                            .contains(&t.name.as_str())
                                && t.x.len() >= 2
                                && t.x.len() == t.y.len()
                        })
                        .collect();
                    if !curves.is_empty() {
                        return Ok(curves);
                    }
                }
                Err("No measured response curves available.".into())
            },
            cx,
        );
        cx.spawn(async move |_, _| fetch.await)
    }
}
