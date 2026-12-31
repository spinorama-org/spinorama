//! Paired original and equalized frequency graphs for one measurement.

// Rust guideline compliant 2026-10-09

use super::{
    SpinoramaApp,
    gallery::{FigureViewport, figure_size},
};
use crate::{
    comparison::{
        Comparison, PictureOptions, Presentation, Request, align_frequency_axes, image_url,
    },
    render::{generic::render_ui_freq_chart, legend::LegendLayout},
    types::{
        GraphDef, GraphDisplayOptions, GraphRenderer, PlotData, apply_display_options,
        graph_for_measurement,
    },
};
use gpui::{
    App, Context, Div, Entity, FocusHandle, FontWeight, IntoElement, ObjectFit, Role, Window, div,
    img, prelude::*, px, uniform_list,
};
use gpui_ui_kit::{Button, ButtonSize, theme::ThemeExt};
use std::collections::HashSet;

// Frequency graphs in the website's Ref vs. EQ tab, in display order.
const PAIRED_GRAPHS: &[&str] = &[
    "CEA2034",
    "CEA2034 Normalized",
    "On Axis",
    "Group Delay",
    "Early Reflections",
    "Estimated In-Room Response",
    "Estimated In-Room Response Normalized",
    "Horizontal Reflections",
    "Vertical Reflections",
    "Horizontal Directivity",
    "Vertical Directivity",
    "SPL Horizontal",
    "SPL Vertical",
    "SPL Horizontal Normalized",
    "SPL Vertical Normalized",
];

#[derive(Default)]
struct GraphPair {
    result: Option<Result<Comparison, String>>,
    loading: Option<gpui::Task<()>>,
}

impl GraphPair {
    fn load(
        &mut self,
        app: &Entity<SpinoramaApp>,
        request: Request,
        width: f32,
        cx: &mut Context<Self>,
    ) {
        let app = app.read(cx);
        let assets = app.public_assets();
        let pictures = PictureOptions {
            display: app.paired_graph_options(request.graph),
            dark: cx.theme().variant == gpui_ui_kit::theme::ThemeVariant::Dark,
            wide: width >= 680.0,
            fit_cell: true,
            presentation: Presentation::Paired,
            public_figures: request
                .measurements
                .each_ref()
                .map(|m| app.has_public_figure_source(m)),
            restricted: request.measurements.each_ref().map(|m| {
                app.browse_catalog()
                    .is_some_and(|c| c.measurement_is_restricted(&m.speaker, &m.version))
            }),
            ..Default::default()
        };
        let task = app.data_task(
            async move {
                let mut result = request.load(&assets, pictures).await?;
                if let Comparison::Curves(plots) = &mut result
                    && let Some(def) = graph_for_measurement(request.graph)
                {
                    prepare_paired_curves(plots, def, &pictures.display);
                }
                Ok(result)
            },
            cx,
        );
        self.result = None;
        self.loading = Some(cx.spawn(async move |picture, cx| {
            let result = task.await;
            let _ = picture.update(cx, |picture, cx| {
                picture.result = Some(result);
                cx.notify();
            });
        }));
    }
}

fn prepare_paired_curves(
    [original, equalized]: &mut [PlotData; 2],
    def: &GraphDef,
    options: &GraphDisplayOptions,
) {
    *original = apply_display_options(original, options);
    *equalized = apply_display_options(equalized, options);
    align_frequency_axes(original, equalized, def, options);
}

fn parse_directivity_angle(name: &str) -> Option<f64> {
    let trimmed = name.trim();
    if trimmed.eq_ignore_ascii_case("on axis") {
        return Some(0.0);
    }
    trimmed
        .trim_end_matches('°')
        .replace('−', "-")
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|angle| angle.is_finite())
}

fn align_preview_trace_styles(
    plot: &mut PlotData,
    def: &GraphDef,
    options: GraphDisplayOptions,
    theme: &gpui_ui_kit::theme::Theme,
) {
    match def.renderer {
        GraphRenderer::Cea2034 => {
            crate::render::adapt_plot_colors(plot, options.palette, theme);
            // Match render_cea2034.rs: DI curves inherit their parent curve's color.
            for (di, parent) in [
                ("Early Reflections DI", "Early Reflections"),
                ("Sound Power DI", "Sound Power"),
            ] {
                if let Some(color) = plot
                    .traces
                    .iter()
                    .find(|trace| trace.name == parent && trace.fill.is_none())
                    .map(|trace| trace.color)
                {
                    for trace in &mut plot.traces {
                        if trace.name == di {
                            trace.color = color;
                        }
                    }
                }
            }
        }
        GraphRenderer::Directivity => {
            // Match render_directivity.rs: rainbow angle gradient, dashed negative angles,
            // and 2.25 px On Axis / 1.8 px off-axis stroke weights.
            let angles: Vec<Option<f64>> = plot
                .traces
                .iter()
                .map(|trace| {
                    (trace.fill.is_none() && trace.unmeasured_band().is_none())
                        .then(|| parse_directivity_angle(&trace.name))
                        .flatten()
                })
                .collect();
            let max_abs_angle = angles
                .iter()
                .flatten()
                .map(|angle| angle.abs())
                .fold(0.0_f64, f64::max)
                .max(1.0);
            let width_scale = options.line_width.scale();
            for (trace, angle) in plot.traces.iter_mut().zip(angles) {
                if let Some(angle) = angle {
                    let style = super::directivity_line_style(angle, max_abs_angle);
                    trace.color = crate::render::curve_color(style.color, options.palette, theme);
                    trace.dash = style.dashed.then(|| "dash".to_owned());
                    trace.stroke_width = style.stroke_width * width_scale;
                } else {
                    trace.color = crate::render::curve_color(trace.color, options.palette, theme);
                }
            }
        }
        _ => crate::render::adapt_plot_colors(plot, options.palette, theme),
    }
}

pub(super) fn frequency_chart(
    plot: &PlotData,
    def: &GraphDef,
    options: GraphDisplayOptions,
    width: f32,
    height: f32,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let mut plot = plot.clone();
    align_preview_trace_styles(&mut plot, def, options, &theme);
    let series: Vec<_> = plot
        .traces
        .iter()
        .filter(|trace| trace.visible && trace.show_legend)
        .collect();
    let preview_options = if options.legend_position == crate::types::LegendPosition::Auto {
        GraphDisplayOptions {
            legend_position: crate::types::LegendPosition::Bottom,
            ..options
        }
    } else {
        options
    };
    let layout = LegendLayout::for_names(
        width,
        8.,
        preview_options,
        series.iter().map(|trace| trace.name.as_str()),
        cx,
    );
    let legend_height =
        if options.visible_legend().is_some() && !series.is_empty() && !layout.is_side() {
            let total_entry_width: f32 = series
                .iter()
                .map(|trace| {
                    crate::render::legend::label_width(
                        layout.labels.format(&trace.name),
                        11.0,
                        FontWeight::NORMAL,
                        cx,
                    ) + 30.0
                })
                .sum();
            if total_entry_width <= width.max(1.0) {
                28.0
            } else {
                48.0
            }
        } else {
            0.0
        };
    let legend = options
        .visible_legend()
        .filter(|_| !series.is_empty())
        .map(|_| {
            let side = layout.is_side();
            div()
                .id("graph-eq-legend")
                .max_h(px(if side { height } else { legend_height }))
                .overflow_y_scroll()
                .px_2()
                .py_1()
                .bg(theme.muted)
                .rounded_md()
                .child(
                    div()
                        .flex()
                        .when(side, |el| el.flex_col())
                        .when(!side, |el| el.flex_wrap().justify_center())
                        .gap_x_2()
                        .gap_y_0p5()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .children(series.iter().map(|trace| {
                            let color = trace.color.to_rgba();
                            let swatch = if trace.dash.is_some() {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.0))
                                    .children((0..3).map(|_| div().w(px(3.5)).h(px(2.5)).bg(color)))
                                    .into_any_element()
                            } else {
                                div().w(px(14.0)).h(px(2.5)).bg(color).into_any_element()
                            };
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(swatch)
                                .child(layout.labels.format(&trace.name).to_owned())
                        })),
                )
        });
    let axis_height = crate::render::generic::interactive_frequency_axis_height(
        layout.plot_width,
        options.text_size.scale(),
    );
    let max_chart_height = (height - legend_height - axis_height).max(1.);
    let target_aspect = if crate::render::generic::is_small_graph(width) {
        super::frequency_panel::PORTRAIT_PLOT_ASPECT
    } else {
        spinorama_dsp::plot_style::FREQ_PLOT_ASPECT
    };
    let (chart_width, chart_height) = if crate::render::generic::is_small_graph(width) {
        // Fill the compact card width instead of shrinking horizontally when the
        // axis and legend consume vertical space from the aspect-sized box.
        (
            layout.plot_width.max(1.0),
            max_chart_height
                .min(layout.plot_width / target_aspect)
                .max(1.0),
        )
    } else {
        spinorama_dsp::plot_style::fit_aspect_box(
            layout.plot_width,
            max_chart_height,
            target_aspect,
            1.0,
        )
    };
    let chart = render_ui_freq_chart(
        &plot,
        def,
        &HashSet::new(),
        chart_width,
        chart_height,
        &theme,
        &options,
    );
    layout.arrange(
        div().flex().flex_col().items_center().gap_1(),
        chart,
        legend.map(|legend| div().child(legend)),
    )
}

pub(super) struct ExpandedGraph {
    pub(super) plot: PlotData,
    def: &'static GraphDef,
    options: GraphDisplayOptions,
    title: String,
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
}

impl ExpandedGraph {
    pub(super) fn render(&self, width: f32, height: f32, cx: &mut Context<SpinoramaApp>) -> Div {
        div().child(
            div()
                .id("expanded-eq-graph")
                .debug_selector(|| "expanded-eq-graph".into())
                .role(Role::Dialog)
                .aria_label(self.title.clone())
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        app.close_expanded_eq_graph(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .flex()
                .flex_col()
                .p_2()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(SpinoramaApp::plot_control_action(
                            "expanded-eq-done",
                            Button::new("expanded-eq-done", "Done").size(ButtonSize::Sm),
                            "Close enlarged graph",
                            cx,
                            SpinoramaApp::close_expanded_eq_graph,
                        ))
                        .child(self.title.clone()),
                )
                .child(frequency_chart(
                    &self.plot,
                    self.def,
                    self.options,
                    (width - 16.).max(1.),
                    (height - 64.).max(85.),
                    cx,
                )),
        )
    }
}

fn enlargeable(
    url: String,
    graph: &'static str,
    label: &'static str,
    content: impl IntoElement,
    open: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let click = open.clone();
    let keyboard = open.clone();
    div()
        .id(url)
        .debug_selector(move || format!("graph-eq-{graph}-{label}"))
        .size_full()
        .flex()
        .justify_center()
        .items_center()
        .cursor_pointer()
        .tab_index(0)
        .role(Role::Button)
        .aria_label(format!("Enlarge {graph} {label}"))
        .on_click(move |_, window, cx| click(window, cx))
        .on_key_down(move |event, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                keyboard(window, cx);
                cx.stop_propagation();
            }
        })
        .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
            open(window, cx)
        })
        .child(content)
}

#[derive(IntoElement)]
struct PairedGraphCell {
    app: Entity<SpinoramaApp>,
    request: Request,
    state: Entity<GraphPair>,
    index: usize,
    label: &'static str,
    width: f32,
}

impl RenderOnce for PairedGraphCell {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let graph = self.request.graph;
        let url = image_url(&self.request.measurements[self.index], graph);
        let title = format!("{graph} · {}", self.label);
        let theme = cx.theme();
        let label = self.label;
        let result = self.state.read(cx).result.as_ref();
        let plot = match result {
            Some(Ok(Comparison::Curves(plots))) => {
                graph_for_measurement(graph).map(|def| (&plots[self.index], def))
            }
            _ => None,
        };
        let picture = match result {
            Some(Ok(Comparison::Pair(pictures))) => pictures.images()[self.index],
            _ => None,
        };
        let height = self.width / super::gallery::FIGURE_ASPECT_RATIO;
        let mut frame = div()
            .w_full()
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.surface)
            .rounded_md();
        frame = match (plot, picture, result.is_some()) {
            (Some((plot, def)), _, _) => {
                let options = self.app.read(cx).paired_graph_options(graph);
                let chart = frequency_chart(plot, def, options, self.width, height, cx);
                frame.child(enlargeable(url, graph, label, chart, move |window, cx| {
                    let Some(Ok(Comparison::Curves(plots))) = &self.state.read(cx).result else {
                        return;
                    };
                    let plot = plots[self.index].clone();
                    self.app.update(cx, |app, cx| {
                        let focus = cx.focus_handle();
                        app.expanded_eq_graph = Some(ExpandedGraph {
                            plot,
                            def,
                            options,
                            title: title.clone(),
                            focus: focus.clone(),
                            return_focus: window.focused(cx),
                        });
                        window.focus(&focus, cx);
                        cx.notify();
                    });
                }))
            }
            (_, Some(picture), _) => {
                let image = picture.value.clone();
                let saved = picture.saved;
                let content = img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain);
                frame.child(enlargeable(
                    url,
                    graph,
                    label,
                    content,
                    move |window, cx| {
                        self.app.update(cx, |app, cx| {
                            app.open_picture_viewer(image.clone(), title.clone(), saved, window, cx)
                        });
                    },
                ))
            }
            (_, _, true) => frame.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child("Graph unavailable")
                    .when(self.app.read(cx).online_requests, |el| {
                        el.child(Button::new(url, "Retry").size(ButtonSize::Sm).on_click(
                            move |_, cx| {
                                self.state.update(cx, |picture, cx| {
                                    picture.load(&self.app, self.request.clone(), self.width, cx);
                                    cx.notify();
                                });
                            },
                        ))
                    }),
            ),
            (_, _, false) => {
                frame.child(gpui_ui_kit::Spinner::new().size(gpui_ui_kit::SpinnerSize::Sm))
            }
        };
        div()
            .w(px(self.width))
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(label),
            )
            .child(frame)
    }
}

#[derive(IntoElement)]
struct PairedGraphRow {
    app: Entity<SpinoramaApp>,
    request: Request,
    width: f32,
    stacked: bool,
    gap: f32,
}

impl RenderOnce for PairedGraphRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let graph = self.request.graph;
        let key = format!(
            "{}:{}:{:?}:{:?}",
            image_url(&self.request.measurements[0], graph),
            self.width >= 680.0,
            cx.theme().variant,
            self.app.read(cx).paired_graph_options(graph),
        );
        let state = window.use_keyed_state(key, cx, |_, cx| {
            let mut pair = GraphPair::default();
            pair.load(&self.app, self.request.clone(), self.width, cx);
            pair
        });
        div()
            .w_full()
            .pb_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(graph),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(px(self.gap))
                    .when(self.stacked, |el| el.flex_col().items_center())
                    .children(["Original", "With EQ"].into_iter().enumerate().map(
                        |(index, label)| PairedGraphCell {
                            app: self.app.clone(),
                            request: self.request.clone(),
                            state: state.clone(),
                            index,
                            label,
                            width: self.width,
                        },
                    )),
            )
    }
}

impl SpinoramaApp {
    pub(super) fn close_expanded_eq_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self
            .expanded_eq_graph
            .take()
            .and_then(|view| view.return_focus)
        {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    fn paired_graph_options(&self, graph: &str) -> GraphDisplayOptions {
        // The paired gallery has a dedicated Group Delay row.
        GraphDisplayOptions {
            group_delay: false,
            ..self.graph_defaults(graph)
        }
    }

    pub(super) fn graph_eq_gallery(&mut self, cx: &mut Context<Self>) -> Div {
        let body = div().flex_1().min_h_0().flex().flex_col().p_3();
        let empty = || {
            gpui_ui_kit::EmptyState::new("No paired EQ graphs for this measurement")
                .description("Switch to the EQ tab or run AutoEQ to generate a correction preset for this speaker.")
        };
        let Some(pair) = self
            .selected_speaker
            .as_deref()
            .zip(self.selected_version.as_deref())
            .and_then(|(name, version)| self.speaker_gallery_pair(name, version))
        else {
            return body.child(empty());
        };
        for measurement in &pair {
            self.load_gallery_inventory(measurement, cx);
        }
        if pair.iter().any(|m| self.loading_gallery_inventory(m)) {
            return body.child(gpui_ui_kit::Spinner::new());
        }
        let available = pair.each_ref().map(|m| self.gallery_graphs(m));
        let graphs: Vec<_> = PAIRED_GRAPHS
            .iter()
            .copied()
            .filter(|graph| {
                available.iter().all(|indices| {
                    indices
                        .iter()
                        .any(|&i| crate::types::GRAPH_CATALOG[i].measurement == *graph)
                })
            })
            .collect();
        if graphs.is_empty() {
            return body.child(empty());
        }
        let stacked = self.content_width < 600.;
        let gap = 12.;
        let column_width = if stacked {
            self.content_width
        } else {
            (self.content_width - gap) / 2.
        };
        let (width, height) = figure_size(
            column_width,
            self.gallery.figure_space.unwrap_or(self.content_height),
        );
        let app = cx.entity().clone();
        body.child(
            uniform_list(
                format!(
                    "graph-eq-rows-{}",
                    crate::comparison::image_url(&pair[0], graphs[0])
                ),
                graphs.len(),
                move |range, _, _| {
                    range
                        .map(|index| {
                            let graph = graphs[index];
                            PairedGraphRow {
                                app: app.clone(),
                                request: Request {
                                    measurements: pair.clone(),
                                    graph,
                                },
                                width,
                                stacked,
                                gap,
                            }
                        })
                        .collect()
                },
            )
            .with_decoration(FigureViewport {
                app: cx.entity().downgrade(),
                frame_height: height,
                frames_per_row_height: if stacked { 2 } else { 1 },
            })
            .flex_1()
            .min_h_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::Catalog, comparison::image_url, preferences::LocalState};
    use gpui::{Modifiers, TestAppContext, VisualTestContext, size};
    use sha2::{Digest, Sha256};

    #[gpui::test]
    async fn selected_measurement_opens_matching_eq_images_at_desktop_and_phone_widths(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temp = tempfile::tempdir().unwrap();
        let mut local = LocalState::open(Some(temp.path()));
        local
            .update(|settings| {
                settings.gallery_columns = crate::preferences::GalleryColumns::Two;
                Ok(())
            })
            .unwrap();
        let catalog = Catalog::parse(br#"{
            "Model One":{"default_measurement":"asr","measurements":{
                "asr":{"origin":"ASR","plot_images":{"reference":["CEA2034","On Axis"],"eq":["CEA2034"]}},
                "vendor":{"origin":"Vendor","plot_images":{"reference":["CEA2034"],"eq":[]}}}},
            "Model Two":{"default_measurement":"other","measurements":{"other":{"origin":"Vendor","plot_images":{"reference":[],"eq":[]}}}}
        }"#).unwrap();
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        for (index, measurement) in catalog
            .measurements("Model One")
            .filter(|m| m.origin == "ASR")
            .enumerate()
        {
            let path = cache.join(format!(
                "{:x}.asset",
                Sha256::digest(image_url(&measurement, "CEA2034"))
            ));
            image::RgbaImage::from_pixel(3, 2, image::Rgba([index as u8, 42, 80, 255]))
                .save_with_format(path, image::ImageFormat::Png)
                .unwrap();
        }
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog_preview = Some(catalog);
            app.open_catalog_speaker("Model One", cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.), px(900.)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, id: &'static str| {
            let at = cx.debug_bounds(id).expect(id).center();
            cx.simulate_click(at, Modifiers::default());
            cx.run_until_parked();
        };
        assert!(cx.debug_bounds("gallery-graph-0").is_some());
        assert!(cx.debug_bounds("gallery-graph-2").is_some());
        click(&mut cx, "product-eq");
        assert!(cx.debug_bounds("gallery-graph-2").is_none());
        click(&mut cx, "gallery-graph-0");
        assert!(cx.debug_bounds("speaker-graph-picker-trigger").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.selected_version.as_deref(), Some("asr_eq"));
                assert_eq!(app.picture_measurement(), "CEA2034");
            })
            .unwrap();
        click(&mut cx, "product-graphs");
        click(&mut cx, "gallery-graph-0");
        assert!(cx.debug_bounds("speaker-graph-picker-trigger").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.selected_version.as_deref(), Some("asr"));
            })
            .unwrap();
        click(&mut cx, "product-graph-eq");
        let panels = |cx: &mut VisualTestContext| {
            ["graph-eq-CEA2034-Original", "graph-eq-CEA2034-With EQ"]
                .map(|id| cx.debug_bounds(id).expect(id))
        };
        let [original, equalized] = panels(&mut cx);
        assert_eq!(original.top(), equalized.top());
        assert!(original.right() < equalized.left());
        assert_eq!(original.size, equalized.size);
        assert!(cx.debug_bounds("graph-eq-On Axis-Original").is_none());
        cx.simulate_window_resize(window.into(), size(px(1600.), px(500.)));
        cx.run_until_parked();
        let [left, right] = panels(&mut cx);
        assert_eq!(left.size, right.size);
        assert_eq!(left.top(), right.top());
        assert!(left.bottom() <= px(500.));
        assert!((f32::from(left.size.width) - 1.5 * f32::from(left.size.height)).abs() <= 2.);
        click(&mut cx, "graph-eq-CEA2034-With EQ");
        assert!(cx.debug_bounds("picture-viewer-viewport").is_some());
        click(&mut cx, "picture-viewer-done");
        cx.simulate_window_resize(window.into(), size(px(320.), px(640.)));
        cx.run_until_parked();
        let [original, equalized] = panels(&mut cx);
        assert!(original.bottom() < equalized.top());
        assert_eq!(original.left(), equalized.left());
        assert!(equalized.right() <= px(320.));
        click(&mut cx, "product-measurement-trigger");
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("graph-eq-CEA2034-Original").is_none());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.selected_version.as_deref(), Some("vendor"));
            })
            .unwrap();
        click(&mut cx, "product-model");
        cx.simulate_input("Model Two");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.selected_speaker.as_deref(), Some("Model Two"));
                assert_eq!(app.selected_version.as_deref(), Some("other"));
                let full = app.catalog_preview.take().unwrap();
                app.install_speaker_catalog(full, false, cx);
                assert_eq!(app.selected_version.as_deref(), Some("other"));
                assert_eq!(
                    app.speaker_section,
                    super::super::product_workspace::Section::GraphEq
                );
            })
            .unwrap();
    }

    #[gpui::test]
    async fn live_on_axis_panels_enlarge_the_selected_spl_and_return_to_the_pair(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(
                Catalog::parse(
                    br#"{
                "Example":{"default_measurement":"lab","measurements":{"lab":{
                    "origin":"Lab","plot_images":{"reference":["On Axis"],"eq":["On Axis"]}}}}
            }"#,
                )
                .unwrap(),
            );
            app.graph_options.group_delay = true;
            app.open_catalog_speaker("Example", cx);
            app
        });
        let options = window
            .update(cx, |app, _, _| app.paired_graph_options("On Axis"))
            .unwrap();
        // Supply the two API figures at the async load boundary. Only the original has phase.
        let _figures = cx.update(|cx| {
            cx.observe_new(move |pair: &mut GraphPair, _, cx| {
                let mut data = serde_json::json!({"data":[
                {"name":"On Axis","x":[100,200,300],"y":[70,72,74]},
                {"name":"Phase (deg)","x":[100,200,300],"y":[0,0,0],"yaxis":"y2",
                 "meta":{"spinorama_phase":{"freq":[100,200,300],"measured":[-36,-72,-108],
                   "corrected":[0,0,0],"delay_seconds":0.001}}}
            ],"layout":{"yaxis":{"title":"SPL (dB)"},"yaxis2":{"title":"Phase (deg)"}}});
                let original = crate::api::parse_plot(&data).unwrap();
                data["data"].as_array_mut().unwrap().pop();
                data["data"][0]["y"] = serde_json::json!([80, 82, 84]);
                let equalized = crate::api::parse_plot(&data).unwrap();
                let mut curves = Box::new([original, equalized]);
                prepare_paired_curves(
                    &mut curves,
                    graph_for_measurement("On Axis").unwrap(),
                    &options,
                );
                pair.loading = None;
                pair.result = Some(Ok(Comparison::Curves(curves)));
                cx.notify();
            })
        });
        cx.simulate_window_resize(window.into(), size(px(1200.), px(900.)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, id| {
            let at = cx.debug_bounds(id).expect(id).center();
            cx.simulate_click(at, Modifiers::default());
            cx.run_until_parked();
        };
        click(&mut cx, "product-graph-eq");
        for (cell, level) in [
            ("graph-eq-On Axis-Original", 70.),
            ("graph-eq-On Axis-With EQ", 80.),
        ] {
            click(&mut cx, cell);
            assert!(cx.debug_bounds("expanded-eq-graph").is_some());
            window
                .update(&mut cx, |app, _, _| {
                    let plot = &app.expanded_eq_graph.as_ref().unwrap().plot;
                    assert_eq!(plot.traces[0].name, "On Axis");
                    assert_eq!(plot.traces[0].y[0], level);
                    assert_eq!(app.selected_version.as_deref(), Some("lab"));
                })
                .unwrap();
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert!(cx.debug_bounds(cell).is_some());
        }
    }
}
