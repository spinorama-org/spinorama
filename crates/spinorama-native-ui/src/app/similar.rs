use super::SpinoramaApp;
use super::catalogs::CatalogFreshness;
use super::compare::{PairLayout, paired_pictures};
use super::navigation::Page;
use super::published_picture::plot_picture;
use crate::catalog::{Catalog, MeasurementRef, Metric};
use crate::comparison::{
    Comparison, ComparisonChart, GRAPHS, PairedPictures, PairedPlot, PictureOptions, Request,
    similar_website_link,
};
use crate::render::render_generic_freq_chart;
use crate::types::{GraphRenderer, graph_for_measurement, graph_for_name};
use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, FontWeight, ObjectFit, RenderImage, Role, ScrollHandle,
    SharedString, Stateful, Task, WeakEntity, Window, div, img, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::{ThemeExt, ThemeVariant};
use gpui_ui_kit::{Button, ButtonVariant, Spinner, SpinnerSize};
use std::collections::HashSet;
use std::sync::Arc;

struct Preview {
    request: Request,
    load_task: Option<Task<()>>,
    result: Option<Result<Comparison, String>>,
    picture_dark: bool,
}

pub(super) struct Similar {
    pub(super) reference: Option<String>,
    pub(super) graph: &'static str,
    pub(super) back: Page,
    pub(super) display: crate::preferences::PlotOverrides,
    scroll: ScrollHandle,
    preview_scroll: ScrollHandle,
    preview: Option<Preview>,
    generation: u64,
    inline_previews: bool,
}

impl Similar {
    pub(super) fn has_preview(&self) -> bool {
        self.preview.is_some()
    }
}

impl Default for Similar {
    fn default() -> Self {
        Self {
            reference: None,
            graph: GRAPHS[0],
            back: Page::Explore,
            display: crate::preferences::PlotOverrides::default(),
            scroll: ScrollHandle::new(),
            preview_scroll: ScrollHandle::new(),
            preview: None,
            generation: 0,
            inline_previews: false,
        }
    }
}

#[derive(Default)]
struct ThumbnailState {
    pending: Option<Task<()>>,
    result: Option<Result<Comparison, String>>,
}

#[derive(IntoElement)]
struct NeighborThumbnail {
    app: Entity<SpinoramaApp>,
    request: Request,
}

impl RenderOnce for NeighborThumbnail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let dark = theme.variant == ThemeVariant::Dark;
        let frame = div()
            .w(px(280.0))
            .h(px(140.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.background)
            .rounded_sm()
            .overflow_hidden();
        let options = self.app.read(cx).graph_defaults(self.request.graph);
        let online = self.app.read(cx).online_requests;
        let key = format!(
            "{}:{dark}:{online}:{options:?}",
            self.request
                .website_link(crate::comparison::Presentation::Overlay)
        );
        let state = window.use_keyed_state(key, cx, |_, cx| {
            let app = self.app.read(cx);
            let assets = app.public_assets();
            let request = self.request.clone();
            let pictures = PictureOptions {
                display: options,
                dark,
                static_images: request.static_images(app.catalog.as_ref()),
                public_figures: request
                    .measurements
                    .each_ref()
                    .map(|m| app.has_public_figure_source(m)),
                restricted: request.measurements.each_ref().map(|m| {
                    app.catalog
                        .as_ref()
                        .is_some_and(|c| c.measurement_is_restricted(&m.speaker, &m.version))
                }),
                ..Default::default()
            };
            let task = app.data_task(async move { request.load(&assets, pictures).await }, cx);
            ThumbnailState {
                result: None,
                pending: Some(
                    cx.spawn(async move |preview: WeakEntity<ThumbnailState>, cx| {
                        let result = task.await;
                        let _ = preview.update(cx, |preview, cx| {
                            preview.pending = None;
                            preview.result = Some(result);
                            cx.notify();
                        });
                    }),
                ),
            }
        });
        let state = state.read(cx);
        match &state.result {
            Some(Ok(Comparison::Curves(plots))) => {
                if let Some(definition) = graph_for_measurement(self.request.graph) {
                    let mut thumb_options = options;
                    thumb_options.legend = false;
                    thumb_options.annotations = false;
                    let data = ComparisonChart::new(plots, definition, &thumb_options).overlay;
                    frame.child(render_generic_freq_chart(
                        &data,
                        definition,
                        &HashSet::new(),
                        280.0,
                        140.0,
                        &theme,
                        &thumb_options,
                    ))
                } else {
                    frame.child(
                        div()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child("Preview unavailable"),
                    )
                }
            }
            Some(Ok(Comparison::PairedData(plots))) => {
                let def = graph_for_name(self.request.graph);
                let mut thumb_options = options;
                thumb_options.legend = false;
                thumb_options.annotations = false;
                let cells: Vec<_> = plots
                    .iter()
                    .flatten()
                    .filter_map(|plot| match plot {
                        PairedPlot::Frequency(data) | PairedPlot::Polar(data) => {
                            let def = def?;
                            Some(
                                super::speaker_figure::plot_preview(
                                    data,
                                    def,
                                    thumb_options,
                                    140.0,
                                    140.0,
                                    cx,
                                )
                                .into_any_element(),
                            )
                        }
                        PairedPlot::Contour(grid) => {
                            let colors = super::contour_views::ContourColors {
                                palette: options.contour_palette,
                                bands: options.contour_bands,
                            };
                            let globe = def.is_some_and(|d| d.renderer == GraphRenderer::Sphere);
                            let rgba = super::contour_views::preview_raster(grid, colors, globe)?;
                            let image = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
                            Some(
                                img(image)
                                    .w(px(140.0))
                                    .h(px(140.0))
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element(),
                            )
                        }
                    })
                    .collect();
                if cells.is_empty() {
                    frame.child(
                        div()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child("Preview unavailable"),
                    )
                } else {
                    frame.children(cells)
                }
            }
            Some(Ok(Comparison::Overlay(image))) => frame.child(
                img(image.value.clone())
                    .w(px(280.0))
                    .h_full()
                    .object_fit(ObjectFit::Contain),
            ),
            Some(Ok(Comparison::Pair(pair))) => {
                let images: Vec<_> = match pair {
                    PairedPictures::SharedAxes(pair) => pair.iter().collect(),
                    PairedPictures::Independent(pair) => pair.iter().flatten().collect(),
                };
                if images.is_empty() {
                    frame.child(
                        div()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child("Preview unavailable"),
                    )
                } else {
                    let width = if images.len() == 2 { 140.0 } else { 280.0 };
                    frame.children(images.into_iter().map(|image| {
                        img(image.value.clone())
                            .w(px(width))
                            .h_full()
                            .object_fit(ObjectFit::Contain)
                    }))
                }
            }
            None if state.pending.is_some() => frame.child(Spinner::new().size(SpinnerSize::Sm)),
            _ => frame.child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child("Preview unavailable"),
            ),
        }
    }
}

impl Similar {
    pub(super) fn displays_restricted(&self, catalog: &Catalog) -> bool {
        if let Some(preview) = &self.preview
            && preview.request.measurements.iter().any(|measurement| {
                catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
            })
        {
            return true;
        }
        self.reference
            .as_deref()
            .and_then(|name| catalog.default_measurement(name))
            .is_some_and(|measurement| {
                catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
            })
    }

    pub(super) fn invalidate_default_display(&mut self) {
        if self
            .preview
            .as_ref()
            .is_some_and(|preview| !matches!(preview.result, Some(Ok(Comparison::Curves(_)))))
        {
            self.clear_preview();
        }
    }

    pub(super) fn clear_preview(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.preview = None;
        self.preview_scroll = ScrollHandle::new();
    }

    pub(super) fn select_reference(&mut self, name: String) {
        if self.reference.as_ref() != Some(&name) {
            self.clear_preview();
            self.scroll = ScrollHandle::new();
            self.reference = Some(name);
        }
    }

    #[cfg(any(test, target_os = "android", target_os = "ios"))]
    pub(super) fn preview_request(&self) -> Option<&Request> {
        self.preview.as_ref().map(|preview| &preview.request)
    }

    pub(super) fn seed_reference(&mut self, catalog: &Catalog) {
        if self.reference.is_none() {
            self.reference = catalog
                .names()
                .find(|name| catalog.neighbors(name).next().is_some())
                .map(str::to_owned);
        }
    }
}

fn neighbors<'a>(
    catalog: &'a Catalog,
    reference: &'a str,
) -> impl Iterator<Item = (f64, MeasurementRef)> + 'a {
    catalog
        .neighbors(reference)
        .filter_map(|(distance, neighbor)| Some((distance, catalog.default_measurement(neighbor)?)))
}

impl SpinoramaApp {
    pub(super) fn open_similar_link(
        &mut self,
        name: &str,
        graph: &'static str,
        back: Page,
        neighbor: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let catalog = self
            .catalog
            .as_ref()
            .ok_or("Speaker catalog unavailable.")?;
        let reference = catalog.default_measurement(name);
        if !name.is_empty() && reference.is_none() {
            return Err("This speaker is missing from the catalog.".into());
        }
        let preview = reference.and_then(|reference| {
            let neighbor = neighbor?;
            let (index, (_, neighbor)) = neighbors(catalog, &reference.speaker)
                .enumerate()
                .find(|(_, (_, candidate))| candidate.speaker == neighbor)?;
            Some((
                index,
                Request {
                    measurements: [reference, neighbor],
                    graph,
                },
            ))
        });
        if neighbor.is_some()
            && preview.is_none()
            && self.catalog_freshness != CatalogFreshness::Current
            && self.catalog_refreshing
        {
            return Err("This preview is missing from the saved catalog.".into());
        }

        self.similar.clear_preview();
        self.similar.scroll = ScrollHandle::new();
        self.similar.reference = (!name.is_empty()).then(|| name.to_owned());
        self.similar.graph = graph;
        self.page = back;
        self.open_explore(Page::Similar, cx);
        if !name.is_empty() {
            self.similar.select_reference(name.to_owned());
        }
        if let Some((index, request)) = preview {
            self.load_similar_preview(request, cx);
            // The reference, graph, and share controls occupy the first child.
            self.similar.scroll.scroll_to_top_of_item(index + 1);
        }
        Ok(())
    }

    pub(super) fn set_similar_graph(&mut self, graph: &'static str, cx: &mut Context<Self>) {
        if self.similar.graph == graph {
            return;
        }
        self.similar.graph = graph;
        if let Some(preview) = &self.similar.preview {
            let request = Request {
                graph,
                ..preview.request.clone()
            };
            self.load_similar_preview(request, cx);
        }
        cx.notify();
    }

    pub(super) fn load_similar_preview(&mut self, request: Request, cx: &mut Context<Self>) {
        self.similar.clear_preview();
        let generation = self.similar.generation;
        let pictures = PictureOptions {
            display: self.graph_defaults(request.graph),
            dark: cx.theme().variant == ThemeVariant::Dark,
            wide: self.content_width > 760.0,
            static_images: request.static_images(self.catalog.as_ref()),
            public_figures: request
                .measurements
                .each_ref()
                .map(|m| self.has_public_figure_source(m)),
            restricted: request.measurements.each_ref().map(|m| {
                self.catalog
                    .as_ref()
                    .is_some_and(|c| c.measurement_is_restricted(&m.speaker, &m.version))
            }),
            ..Default::default()
        };
        let picture_dark = pictures.dark;
        let plot_request = request.clone();
        let assets = self.public_assets();
        let task = self.data_task(
            async move { plot_request.load(&assets, pictures).await },
            cx,
        );
        let load_task = cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let result = task.await;
            let _ = app.update(cx, |app, cx| {
                if app.similar.generation != generation {
                    return;
                }
                if let Some(preview) = &mut app.similar.preview {
                    preview.load_task = None;
                    preview.result = Some(result);
                    cx.notify();
                }
            });
        });
        self.similar.preview = Some(Preview {
            request,
            load_task: Some(load_task),
            result: None,
            picture_dark,
        });
        cx.notify();
    }

    fn render_similar_preview(
        &self,
        preview: &Preview,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let [reference, neighbor] = &preview.request.measurements;
        let measurements = format!(
            "A · {} ({})   B · {} ({})",
            reference.speaker,
            reference.label(),
            neighbor.speaker,
            neighbor.label(),
        );
        let design = cx.design();
        let available_height = (self.content_height
            - 2. * design.spacing.card_padding
            - 2. * super::navigation::TOOLBAR_HEIGHT
            - 3. * design.spacing.control_gap)
            .max(1.);
        let paired = matches!(preview.result, Some(Ok(Comparison::Pair(_))));
        let status = |text: SharedString| {
            div()
                .id("similar-preview-status")
                .role(Role::Status)
                .aria_label(text.clone())
                .child(text)
        };
        let panel = div()
            .id("similar-preview-plot")
            .debug_selector(|| "similar-preview-plot".into())
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("similar-preview-measurements")
                    .when(!paired, |el| {
                        el.role(Role::Paragraph).aria_label(measurements.clone())
                    })
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(measurements),
            )
            .when(
                !super::use_phone_display(self.content_width)
                    && preview.result.as_ref().is_some_and(Result::is_ok),
                |el| {
                    el.child(self.render_graph_options_row(
                        Self::option_menu_kind_for_graph(preview.request.graph),
                        cx,
                    ))
                },
            );
        match &preview.result {
            None => panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Spinner::new().size(SpinnerSize::Sm))
                    .child(status("Loading preview…".into())),
            ),
            Some(Err(error)) => {
                let request = preview.request.clone();
                panel.child(status(error.clone().into())).child(
                    Button::new("similar-retry-preview", "Retry preview").on_click_event(
                        cx.listener(move |app, _, _, cx| {
                            app.load_similar_preview(request.clone(), cx);
                        }),
                    ),
                )
            }

            Some(Ok(Comparison::Curves(plots))) => {
                let Some(definition) = graph_for_measurement(preview.request.graph) else {
                    return panel.child(status("Graph unavailable.".into()));
                };
                let options = self.similar_display(preview.request.graph);
                let data = ComparisonChart::new(plots, definition, &options).overlay;
                let (width, figure_height) = super::gallery::figure_size(width, available_height);
                let axis = crate::render::generic::preview_frequency_axis_height(
                    width,
                    options.text_size.scale(),
                );
                panel
                    .child(
                        div()
                            .id("similar-preview-line-styles")
                            .role(Role::Paragraph)
                            .aria_label("A is solid. B is dashed.")
                            .child("A is solid. B is dashed."),
                    )
                    .child(
                        div().flex().justify_center().child(
                            div()
                                .debug_selector(|| "similar-curve-figure".into())
                                .w(px(width))
                                .child(render_generic_freq_chart(
                                    &data,
                                    definition,
                                    &HashSet::new(),
                                    width,
                                    (figure_height - axis).max(1.),
                                    &theme,
                                    &options,
                                )),
                        ),
                    )
            }
            Some(Ok(Comparison::Overlay(image))) => {
                let title = format!(
                    "{} · A · {} · {} · B · {} · {}",
                    preview.request.graph,
                    reference.speaker,
                    reference.label(),
                    neighbor.speaker,
                    neighbor.label(),
                );
                panel
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .when(image.saved, |el| {
                                el.child(status("Saved comparison image".into()).text_sm())
                            })
                            .child(Self::picture_zoom_button(
                                "similar-overlay-zoom",
                                &title,
                                image,
                                cx,
                            )),
                    )
                    .child(plot_picture(image.value.clone(), width).max_h(px(available_height)))
            }
            Some(Ok(Comparison::PairedData(plots))) => {
                let options = self.graph_defaults(preview.request.graph);
                panel.child(super::compare::paired_data_views(
                    &preview.request,
                    plots,
                    width,
                    PairLayout::Preview(available_height),
                    options,
                    super::compare::SurfaceOptions {
                        wireframe: self.surface_wireframe,
                        isolines: self.surface_isolines,
                        show_grid: self.surface_show_grid,
                        opacity: self.surface_opacity,
                    },
                    self.compare.surface_state.clone(),
                    &self.compare.surface_elements,
                    cx,
                ))
            }
            Some(Ok(Comparison::Pair(images))) => {
                let axes = match images {
                    PairedPictures::SharedAxes(_) => "Shared axes",
                    PairedPictures::Independent(_) => "Independent axes",
                };
                panel
                    .child(
                        div()
                            .id("similar-preview-axes")
                            .role(Role::Status)
                            .aria_label(axes)
                            .text_sm()
                            .child(axes),
                    )
                    .child(paired_pictures(
                        &preview.request,
                        images,
                        width,
                        PairLayout::Preview(available_height),
                        self.graph_defaults(preview.request.graph)
                            .paired_arrangement,
                        self.catalog.as_ref(),
                        cx,
                    ))
            }
        }
    }

    pub(super) fn similar_preview_focused(&self) -> bool {
        self.similar.preview.is_some() && self.content_width < 800.0
    }

    fn similar_share_button(&self, reference: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        self.website_link_button(
            "similar-copy-link",
            similar_website_link(reference, self.similar.graph),
            |action| {
                Button::new("similar-copy-link", action.label()).variant(ButtonVariant::Secondary)
            },
            cx,
        )
    }

    fn similar_preview_controls(
        &self,
        preview: &Preview,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let request = preview.request.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().max_w(px(360.0)).child(self.graph_select(cx)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::plot_control_action(
                        format!("similar-preview-{index}"),
                        Button::new("similar-preview-close", "Back to matches"),
                        "Back to matches",
                        cx,
                        |app, _, cx| {
                            app.similar.clear_preview();
                            cx.notify();
                        },
                    ))
                    .child(Self::plot_control_action(
                        format!("similar-compare-{index}"),
                        Button::new("similar-preview-compare", "Compare"),
                        "Open full comparison",
                        cx,
                        move |app, _, cx| app.open_measurement_comparison(request.clone(), cx),
                    ))
                    .child(self.similar_share_button(&preview.request.measurements[0].speaker, cx)),
            )
    }

    pub(super) fn render_similar(
        &mut self,
        body: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if let Some(preview) = &self.similar.preview
            && preview.picture_dark != (cx.theme().variant == ThemeVariant::Dark)
            && !matches!(preview.result, Some(Ok(Comparison::Curves(_))))
        {
            self.load_similar_preview(preview.request.clone(), cx);
        }
        let Some(catalog) = self.catalog.as_ref() else {
            return body;
        };
        let design = cx.design();
        let theme = cx.theme();
        let controls = div()
            .flex()
            .flex_col()
            .gap(px(design.spacing.control_gap))
            .when(self.similar.preview.is_none(), |el| {
                el.child(div().max_w(px(360.0)).child(self.graph_select(cx)))
            });
        let Some(reference) = self
            .similar
            .reference
            .as_deref()
            .and_then(|name| catalog.default_measurement(name))
        else {
            return body
                .child(controls)
                .child("Choose a speaker to find its closest matches.");
        };
        let mut rows = neighbors(catalog, &reference.speaker).peekable();
        if rows.peek().is_none() {
            return body
                .child(controls)
                .child("No published neighbors for this speaker.");
        }
        let preview = self.similar.preview.as_ref();
        if let Some(preview) = preview.filter(|_| self.similar_preview_focused()) {
            let index = neighbors(catalog, &reference.speaker)
                .position(|(_, neighbor)| neighbor == preview.request.measurements[1])
                .unwrap_or_default();
            return body
                .flex()
                .flex_col()
                .gap_2()
                .track_scroll(&self.similar.preview_scroll)
                .child(self.similar_preview_controls(preview, index, cx))
                .child(self.render_similar_preview(preview, self.content_width, cx));
        }
        let can_preview_inline = self.content_width >= 800.0;
        let inline_switch = can_preview_inline.then(|| {
            Self::plot_toggle(
                "similar-inline-previews",
                "Show comparison thumbnails",
                self.similar.inline_previews,
                cx,
                |app, value, _| {
                    app.similar.inline_previews = value;
                    app.similar.clear_preview();
                },
            )
        });
        if can_preview_inline && self.similar.inline_previews {
            let app = cx.entity().clone();
            let graph = self.similar.graph;
            let rows: Vec<_> = rows.collect();
            return body
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_hidden()
                .child(controls)
                .children(inline_switch)
                .child(
                    uniform_list("similar-inline-matches", rows.len(), move |range, _, _| {
                        range
                            .map(|index| {
                                let (distance, neighbor) = &rows[index];
                                let request = Request {
                                    measurements: [reference.clone(), neighbor.clone()],
                                    graph,
                                };
                                let compare = app.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .h(px(160.0))
                                    .child(NeighborThumbnail {
                                        app: app.clone(),
                                        request: request.clone(),
                                    })
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .truncate()
                                                    .child(neighbor.speaker.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .child(format!("Distance {distance:.2}")),
                                            )
                                            .child(
                                                div().flex().child(
                                                    Button::new(
                                                        ("similar-inline-compare", index),
                                                        "Compare",
                                                    )
                                                    .on_click(move |_, cx| {
                                                        compare.update(cx, |app, cx| {
                                                            app.open_measurement_comparison(
                                                                request.clone(),
                                                                cx,
                                                            )
                                                        })
                                                    }),
                                                ),
                                            ),
                                    )
                            })
                            .collect()
                    })
                    .flex_1()
                    .min_h_0(),
                );
        }
        let mut list = div().id("similar-matches")
            .flex().flex_col().gap(px(design.spacing.control_gap))
            .child(controls
                .children(inline_switch)
                .child(div().text_sm().text_color(theme.text_secondary).child(format!(
                    "Reference measurement · {}", reference.label(),
                )))
                .child(div().text_sm().text_color(theme.text_secondary).child(
                    "Ranked by catalogue similarity distance. Lower is closer. Both products use their default measurements.",
                ))
                .when(preview.is_none(), |el| {
                    el.child(self.similar_share_button(&reference.speaker, cx))
                }));
        for (index, (distance, neighbor)) in rows.enumerate() {
            let name = neighbor.speaker.clone();
            let neighbor_label = format!("{name}, distance {distance:.2}");
            let product = name.clone();
            let price = catalog
                .measurement_summary(&name, Some(&neighbor.version))
                .and_then(|summary| summary.value(Metric::Price))
                .map(|price| format!("USD {price:.0}"));
            let request = Request {
                measurements: [reference.clone(), neighbor],
                graph: self.similar.graph,
            };
            let preview = self
                .similar
                .preview
                .as_ref()
                .filter(|preview| preview.request == request);
            let preview_open = preview.is_some();
            let request_to_preview = request.clone();
            let preview_id = format!("similar-preview-{index}");
            let compare_id = format!("similar-compare-{index}");
            let preview_label = if preview_open {
                "Hide preview"
            } else {
                "Preview"
            };
            list = list.child(
                div()
                    .id(("similar-neighbor", index))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(Self::plot_control_action(
                                format!("similar-open-speaker-{index}"),
                                Button::new(("similar-open-speaker", index), name.clone()),
                                format!("Open details for {neighbor_label}"),
                                cx,
                                move |app, _, cx| app.open_catalog_speaker(&product, cx),
                            )))
                            .child(
                                div()
                                    .flex_none()
                                    .text_sm()
                                    .text_color(theme.text_secondary)
                                    .child(format!("Distance {distance:.2}"))
                                    .children(price),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Self::plot_control_action(
                                    preview_id.clone(),
                                    Button::new(preview_id, preview_label),
                                    format!("{preview_label} {name}"),
                                    cx,
                                    move |app, _, cx| {
                                        if preview_open {
                                            app.similar.clear_preview();
                                        } else {
                                            app.load_similar_preview(
                                                request_to_preview.clone(),
                                                cx,
                                            );
                                        }
                                    },
                                )
                                .aria_expanded(preview_open),
                            )
                            .child(Self::plot_control_action(
                                compare_id.clone(),
                                Button::new(compare_id, "Compare"),
                                format!("Compare {name}"),
                                cx,
                                move |app, _, cx| {
                                    app.open_measurement_comparison(request.clone(), cx)
                                },
                            )),
                    ),
            );
        }
        if let Some(preview) = preview {
            let list_width = (self.content_width * 0.24).clamp(216.0, 280.0);
            let gap = design.spacing.control_gap;
            let preview_width = self.content_width - list_width - gap;
            body.flex()
                .gap(px(gap))
                .overflow_hidden()
                .child(
                    list.w(px(list_width))
                        .flex_none()
                        .overflow_y_scroll()
                        .track_scroll(&self.similar.scroll),
                )
                .child(
                    div()
                        .id("similar-preview-pane")
                        .flex_1()
                        .min_w_0()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(div().max_w(px(360.0)).child(self.graph_select(cx)))
                                .child(self.similar_share_button(&reference.speaker, cx))
                                .child(self.render_similar_preview(preview, preview_width, cx)),
                        ),
                )
        } else {
            body.child(
                list.track_scroll(&self.similar.scroll)
                    .overflow_y_scroll()
                    .size_full(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::LoadState;
    use gpui::{
        Modifiers, MouseButton, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
        VisualTestContext, point, size,
    };

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn android_recreation_returns_to_the_open_similar_preview(cx: &mut TestAppContext) {
        use super::super::session::ActivitySession;

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let link = similar_website_link("A & B / One", "SPL Horizontal Contour");
        let before = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str(crate::catalog::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.open_website_link(&link, cx);
            app
        });
        cx.simulate_window_resize(before.into(), size(px(390.0), px(844.0)));
        let mut phone = VisualTestContext::from_window(before.into(), cx);
        phone.run_until_parked();
        click(&mut phone, "similar-preview-1");
        let (saved, request) = before
            .update(&mut phone, |app, _, _| {
                let request = app.similar.preview_request().unwrap().clone();
                let saved = app
                    .activity_session()
                    .and_then(|session| session.encode())
                    .expect("the activity saves the open Similar preview");
                (saved, request)
            })
            .unwrap();
        assert_eq!(request.measurements[1].speaker, "Other One");

        let restored = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog_load = LoadState::Loading;
            app.restore_activity_session(ActivitySession::decode(&saved).unwrap(), cx);
            app
        });
        cx.simulate_window_resize(restored.into(), size(px(390.0), px(455.0)));
        restored
            .update(cx, |app, _, cx| {
                assert_eq!(app.page, Page::OpenLink);
                assert_eq!(app.activity_session().unwrap().encode().unwrap(), saved);
                let mut catalog: serde_json::Value =
                    serde_json::from_str(crate::catalog::FIXTURE).unwrap();
                catalog["A & B / One"]["nearest"] = serde_json::json!([[0.2, "Other Two"]]);
                app.catalog = Some(serde_json::from_value(catalog.clone()).unwrap());
                app.catalog_load = LoadState::Loaded;
                app.catalog_freshness = CatalogFreshness::Saved;
                app.catalog_refreshing = true;
                app.advance_website_link(cx);
                assert_eq!(app.page, Page::OpenLink);
                assert_eq!(app.activity_session().unwrap().encode().unwrap(), saved);

                catalog["New Match"] = catalog["Other Two"].clone();
                catalog["A & B / One"]["nearest"] =
                    serde_json::json!([[0.2, "Other Two"], [0.3, "New Match"], [0.4, "Other One"]]);
                app.catalog = Some(serde_json::from_value(catalog).unwrap());
                app.catalog_freshness = CatalogFreshness::Current;
                app.catalog_refreshing = false;
                app.advance_website_link(cx);
                assert_eq!(app.page, Page::Similar);
                assert_eq!(app.similar.preview_request(), Some(&request));
            })
            .unwrap();

        let mut phone = VisualTestContext::from_window(restored.into(), cx);
        phone.run_until_parked();
        let preview = phone.debug_bounds("similar-preview-plot").unwrap();
        assert!(
            preview.top() > px(52.0) && preview.bottom() < px(455.0),
            "{preview:?}"
        );
        click(&mut phone, "similar-compare-2");
        restored
            .update(&mut phone, |app, _, _| {
                assert_eq!(app.page, Page::Compare);
                assert_eq!(app.compare.request().as_ref(), Some(&request));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn phone_can_zoom_saved_similar_images_and_return_to_the_preview(
        cx: &mut TestAppContext,
    ) {
        use crate::preferences::LocalState;
        use sha2::{Digest, Sha256};

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(directory.path()));
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let catalog = Catalog::parse(
            br#"{
                "Test A":{"brand":"Test","model":"A","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"}},"nearest":[[0.5,"Test B"]]},
                "Test B":{"brand":"Test","model":"B","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"}}}
            }"#,
        )
        .unwrap();
        let overlay = concat!(
            "https://www.spinorama.org/compare-render/compare.webp?",
            "a_speaker=Test%20A&a_origin=ASR&a_version=asr&b_speaker=Test%20B&b_origin=ASR&b_version=asr",
            "&measurement=On%20Axis&w=900&trend=1&zones=1&annotations=0&grid=1&legend=1&phase=1&markers=0&smooth=0&splrange=0&colorful=1",
        );
        let contour = "SPL Horizontal Contour";
        let side_a =
            crate::comparison::image_url(&catalog.default_measurement("Test A").unwrap(), contour);
        for url in [overlay, &side_a] {
            image::RgbaImage::from_pixel(16, 8, image::Rgba([42, 90, 180, 255]))
                .save_with_format(
                    cache.join(format!("{:x}.asset", Sha256::digest(url))),
                    image::ImageFormat::Png,
                )
                .unwrap();
        }

        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(catalog);
            app.catalog_load = LoadState::Loaded;
            app.open_website_link(&similar_website_link("Test A", "On Axis"), cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "similar-preview-0");
        let preview_bounds = cx.debug_bounds("similar-preview-0").unwrap();
        click(&mut cx, "similar-overlay-zoom");
        assert!(
            cx.debug_bounds("picture-viewer-viewport")
                .unwrap()
                .size
                .width
                > px(350.0)
        );
        click(&mut cx, "picture-viewer-zoom-in");
        click(&mut cx, "picture-viewer-done");
        assert_eq!(
            cx.debug_bounds("similar-preview-0").unwrap(),
            preview_bounds
        );
        assert!(cx.debug_bounds("similar-overlay-zoom").is_some());

        window
            .update(&mut cx, |app, _, cx| app.set_similar_graph(contour, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("compare-picture-b").is_some());
        assert!(cx.debug_bounds("compare-picture-b-zoom").is_none());
        click(&mut cx, "compare-picture-a-zoom");
        assert!(cx.debug_bounds("picture-viewer-viewport").is_some());
        click(&mut cx, "picture-viewer-done");
        assert!(cx.debug_bounds("compare-picture-a-zoom").is_some());

        cx.simulate_window_resize(window.into(), size(px(1180.0), px(900.0)));
        cx.run_until_parked();
        let a = cx.debug_bounds("compare-picture-a").unwrap();
        let b = cx.debug_bounds("compare-picture-b").unwrap();
        assert_eq!(a.top(), b.top());
        assert!(a.right() <= b.left());
        window
            .update(&mut cx, |app, _, cx| {
                let family = SpinoramaApp::graph_plot_family(contour);
                app.edit_plot_defaults(Some(family), |options| {
                    options.paired_arrangement = crate::types::PairedArrangement::Stacked;
                });
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let a = cx.debug_bounds("compare-picture-a").unwrap();
        let b = cx.debug_bounds("compare-picture-b").unwrap();
        assert_eq!(a.left(), b.left());
        assert!(a.bottom() <= b.top());
        assert!(cx.debug_bounds("compare-picture-a-zoom").is_some());
    }

    #[gpui::test]
    async fn a_phone_preview_opens_compare_with_the_same_measurements_and_graph(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::catalog::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "open-explore");
        click(&mut cx, "explore-similar");
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Reference speaker: A & B / One"));
            assert!(tree.contains("Open details for Other Two"));
        }
        click(&mut cx, "similar-open-speaker-0");
        window
            .update(&mut cx, |app, window, cx| {
                assert_eq!(app.page, Page::GraphGallery);
                app.system_back(window, cx);
                assert_eq!(app.page, Page::Similar);
                assert_eq!(app.similar.reference.as_deref(), Some("A & B / One"));
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "similar-preview-0");
        click(&mut cx, "similar-graph-trigger");
        cx.simulate_keystrokes("down enter");
        let (request, fixture) = window
            .update(&mut cx, |app, _, cx| {
                let raw = serde_json::from_str(include_str!(
                    "../../tests/fixtures/kef-r3-asr-cea2034.json"
                ))
                .unwrap();
                let curve = crate::api::parse_plot(&raw).unwrap();
                app.similar.generation = app.similar.generation.wrapping_add(1);
                let preview = app.similar.preview.as_mut().unwrap();
                let request = preview.request.clone();
                preview.result = Some(Ok(Comparison::Curves(Box::new([curve.clone(), curve]))));
                cx.notify();
                (request, preview.result.is_some())
            })
            .unwrap();
        assert!(fixture);
        assert_eq!(request.graph, "CEA2034 Normalized");
        assert_eq!(request.measurements[0].version, "v2");
        assert_eq!(request.measurements[1].speaker, "Other Two");
        cx.run_until_parked();
        assert!(cx.debug_bounds("similar-preview-plot").unwrap().size.width <= px(390.0));
        for (w, h) in [(390., 844.), (1440., 480.), (390., 844.)] {
            cx.simulate_window_resize(window.into(), size(px(w), px(h)));
            cx.run_until_parked();
            let figure = cx.debug_bounds("similar-curve-figure").unwrap();
            let fw = f32::from(figure.size.width);
            let fh = f32::from(figure.size.height);
            let expected_aspect = if crate::render::generic::is_small_graph(w) {
                super::super::frequency_panel::PORTRAIT_PLOT_ASPECT
            } else {
                super::super::gallery::FIGURE_ASPECT_RATIO
            };
            assert!(
                (fw - fh * expected_aspect).abs() < 2.,
                "Similar figure {figure:?}"
            );
            assert!(figure.size.height <= px(h) && figure.right() <= px(w));
        }
        click(&mut cx, "similar-copy-link");
        let shared = cx.read_from_clipboard().unwrap().text().unwrap();
        let url = crate::links::website_url(&shared).unwrap();
        let params = crate::links::params(&url);
        assert_eq!(url.path(), "/similar.html");
        assert_eq!(params["speaker0"], request.measurements[0].speaker);
        assert_eq!(params["measurement"], request.graph);

        cx.simulate_window_resize(window.into(), size(px(390.0), px(360.0)));
        cx.run_until_parked();
        let compare_position =
            |cx: &mut VisualTestContext| cx.debug_bounds("similar-compare-0").unwrap().center();
        let initial = compare_position(&mut cx);
        cx.simulate_event(ScrollWheelEvent {
            position: point(px(180.0), px(278.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-24.0))),
            modifiers: Modifiers::default(),
            touch_phase: TouchPhase::Moved,
        });
        cx.run_until_parked();
        let scrolled = compare_position(&mut cx);
        assert!(scrolled.y < initial.y);
        click(&mut cx, "similar-compare-0");
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.page, Page::Compare);
                assert_eq!(app.compare.request().as_ref(), Some(&request));
                app.open_website_link(&request.website_link(Default::default()), cx);
                assert_eq!(app.page, Page::Compare);
                assert_eq!(app.compare.request().as_ref(), Some(&request));
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("similar-preview-plot").is_some());
        assert_eq!(compare_position(&mut cx), scrolled);
        window
            .update(&mut cx, |app, _, cx| {
                app.similar.select_reference("Other Two".into());
                app.similar.graph = GRAPHS[0];
                app.open_website_link(&shared, cx);
                assert_eq!(app.page, Page::Similar);
                assert_eq!(
                    app.similar.reference.as_deref(),
                    Some(request.measurements[0].speaker.as_str())
                );
                assert_eq!(app.similar.graph, request.graph);
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        window
            .update(&mut cx, |app, _, _| assert_eq!(app.page, Page::Explore))
            .unwrap();
    }
}
