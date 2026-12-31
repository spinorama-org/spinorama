use super::SpinoramaApp;
use super::navigation::Page;
use crate::catalog::MeasurementRef;
use crate::preferences::GalleryColumns;
use crate::types::{GRAPH_CATALOG, GraphDisplayOptions, GraphRenderer, PlotData};
use gpui::prelude::*;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, Div, FontWeight, Pixels, Point,
    RenderImage, Role, Task, UniformListDecoration, UniformListScrollHandle, WeakEntity, Window,
    div, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize, Spinner};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

// Keep chart labels legible in the published thumbnails. Narrow windows use one column.
const MIN_CARD_WIDTH: f32 = 256.0;
// Speaker galleries on the website use a 1200 × 800 figure canvas.
pub(super) const FIGURE_ASPECT_RATIO: f32 = 1200. / 800.;

pub(super) fn figure_size(column_width: f32, available_height: f32) -> (f32, f32) {
    let aspect = if crate::render::generic::is_small_graph(column_width) {
        super::frequency_panel::PORTRAIT_PLOT_ASPECT
    } else {
        FIGURE_ASPECT_RATIO
    };
    let width = column_width.min(available_height * aspect).max(1.0);
    (width, width / aspect)
}

// The list receives the remaining height after the wrapping toolbar and headers are laid out.
// Subtract the measured row chrome so titles and captions fit alongside the complete figure.
pub(super) struct FigureViewport {
    pub(super) app: WeakEntity<SpinoramaApp>,
    pub(super) frame_height: f32,
    pub(super) frames_per_row_height: usize,
}

impl UniformListDecoration for FigureViewport {
    fn compute(
        &self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: Point<Pixels>,
        item_height: Pixels,
        _: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let chrome = f32::from(item_height) - self.frame_height * self.frames_per_row_height as f32;
        let available = (f32::from(bounds.size.height) - chrome.max(0.))
            .floor()
            .max(1.);
        if let Some(app) = self.app.upgrade()
            && app.read(cx).gallery.figure_space != Some(available)
        {
            cx.defer(move |cx| {
                app.update(cx, |app, cx| {
                    if app.gallery.figure_space != Some(available) {
                        app.gallery.figure_space = Some(available);
                        cx.notify();
                    }
                })
            });
        }
        div().size_0().into_any_element()
    }
}
// Bound requests across scrolls and measurement switches.
const MAX_IN_FLIGHT: usize = 3;

#[derive(Clone)]
enum Preview {
    Loading,
    Plot(Arc<PlotData>),
    Contour {
        grid: Arc<crate::api::ContourPlotData>,
        raster: Arc<RenderImage>,
    },
    Globe {
        axes: super::contour_views::ContourAxes,
        raster: Arc<RenderImage>,
    },
    Surface(Arc<super::Surface3DData>),
    Unavailable(String),
}

impl Preview {
    fn image_texture(&self) -> Option<Arc<RenderImage>> {
        match self {
            Self::Contour { raster, .. } | Self::Globe { raster, .. } => Some(raster.clone()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GraphGroup {
    Response,
    Directivity,
    TimePhase,
    Eq,
}

impl GraphGroup {
    const ALL: [Self; 4] = [Self::Response, Self::Directivity, Self::TimePhase, Self::Eq];

    fn for_graph(index: usize) -> Self {
        use crate::types::GraphRenderer;
        let graph = &GRAPH_CATALOG[index];
        if graph.measurement.starts_with("filters_")
            || matches!(graph.measurement, "eq_compare" | "EQ Plot")
            || graph.renderer == GraphRenderer::Subplot
        {
            Self::Eq
        } else if matches!(
            graph.renderer,
            GraphRenderer::Directivity
                | GraphRenderer::Contour
                | GraphRenderer::Surface3d
                | GraphRenderer::Sphere
                | GraphRenderer::PolarChart
        ) || graph.measurement.contains("Directivity")
        {
            Self::Directivity
        } else if graph.measurement.contains("Phase")
            || graph.measurement.contains("Delay")
            || graph.measurement.contains("Impulse")
        {
            Self::TimePhase
        } else {
            Self::Response
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Response => "Response",
            Self::Directivity => "Directivity",
            Self::TimePhase => "Time and phase",
            Self::Eq => "EQ",
        }
    }
}

enum Inventory {
    Loading { _task: Task<()> },
    Loaded(Vec<String>),
    Unavailable,
}

#[derive(Default)]
pub(super) struct Gallery {
    inventories: HashMap<MeasurementRef, Inventory>,
    measurement: Option<MeasurementRef>,
    group: Option<GraphGroup>,
    preview_overlays: Option<[bool; 3]>,
    wide_previews: bool,
    pub(super) figure_space: Option<f32>,
    generation: u64,
    visible: Vec<usize>,
    recent: std::collections::VecDeque<usize>,
    previews: Rc<HashMap<usize, Preview>>,
    in_flight: usize,
    scroll: UniformListScrollHandle,
}

impl Gallery {
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn pending_previews(&self) -> usize {
        self.in_flight
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn plotted_preview(&self, index: usize) -> Option<&PlotData> {
        match self.previews.get(&index)? {
            Preview::Plot(plot) => Some(plot),
            _ => None,
        }
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn picture_preview(&self, index: usize) -> bool {
        matches!(
            self.previews.get(&index),
            Some(Preview::Contour { .. } | Preview::Globe { .. })
        )
    }

    fn select(&mut self, measurement: MeasurementRef, cx: &mut App) {
        if self.measurement.as_ref() != Some(&measurement) {
            self.measurement = Some(measurement);
            self.group = None;
            self.preview_overlays = None;
            self.reset_view(cx);
        }
    }

    fn reset_view(&mut self, cx: &mut App) {
        self.clear_previews(cx);
        self.scroll = UniformListScrollHandle::default();
    }

    pub(super) fn invalidate_display(&mut self) {
        self.preview_overlays = None;
        self.generation = self.generation.wrapping_add(1);
        self.visible.clear();
        self.recent.clear();
        // Keep raw Plot/Surface data since they read display options live at render time;
        // drop pre-rasterized Ready thumbnails (contours/spheres/pictures) so they re-render.
        Rc::make_mut(&mut self.previews)
            .retain(|_, preview| matches!(preview, Preview::Plot(_) | Preview::Surface(_)));
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn invalidate_for_auth_change(&mut self, cx: &mut App) {
        self.inventories.clear();
        self.clear_previews(cx);
    }

    fn clear_previews(&mut self, cx: &mut App) {
        self.generation = self.generation.wrapping_add(1);
        self.visible.clear();
        self.recent.clear();
        let old = std::mem::take(&mut self.previews);
        cx.defer(move |cx| {
            for preview in old.values() {
                if let Some(texture) = preview.image_texture() {
                    cx.drop_image(texture, None);
                }
            }
        });
    }
}

struct VisibleGraphs {
    app: WeakEntity<SpinoramaApp>,
    generation: u64,
    graphs: Rc<[usize]>,
    columns: usize,
}

impl UniformListDecoration for VisibleGraphs {
    fn compute(
        &self,
        rows: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        _: Pixels,
        _: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let start = (rows.start * self.columns).min(self.graphs.len());
        let end = (rows.end * self.columns).min(self.graphs.len());
        let graphs = self.graphs[start..end].to_vec();
        let app = self.app.clone();
        let generation = self.generation;
        cx.defer(move |cx| {
            let _ = app.update(cx, |app, cx| {
                app.update_gallery_visibility(generation, graphs, cx)
            });
        });
        div().size_0().into_any_element()
    }
}

impl SpinoramaApp {
    pub(super) fn gallery_graph_options(&self, graph: &str) -> GraphDisplayOptions {
        let mut display = self.graph_defaults(graph);
        if let Some([trend, zones, annotations]) = self.gallery.preview_overlays {
            display.trend = trend;
            display.zones = zones;
            display.annotations = annotations;
        }
        display
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn install_gallery_capture(
        &mut self,
        figures: &[(&str, serde_json::Value)],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let measurement = self
            .selected_published_plot()
            .ok_or("No gallery measurement")?;
        self.gallery.select(measurement, cx);
        for (name, payload) in figures {
            let index = GRAPH_CATALOG
                .iter()
                .position(|graph| graph.picture_measurement() == *name)
                .ok_or("Unknown fixture graph")?;
            let preview = preview_from_plot(payload, index, self.gallery_graph_options(name))?;
            Rc::make_mut(&mut self.gallery.previews).insert(index, preview);
        }
        Ok(())
    }

    pub(super) fn open_full_plot(&mut self) {
        self.record_history();
        if self.page == Page::GraphGallery {
            self.gallery_return = true;
        }
        self.page = Page::Speaker;
        self.options_menu_open = None;
    }

    pub(super) fn open_gallery(&mut self, cx: &mut Context<Self>) {
        if let Some(measurement) = self.selected_published_plot() {
            self.gallery_return = false;
            self.gallery.select(measurement, cx);
            self.page = Page::GraphGallery;
            cx.notify();
        }
    }

    fn update_gallery_visibility(
        &mut self,
        generation: u64,
        graphs: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::GraphGallery
            || self.gallery.generation != generation
            || self.gallery.visible == graphs
        {
            return;
        }
        super::navigation::remember_departed(
            &mut self.gallery.recent,
            &self.gallery.visible,
            &graphs,
            6,
        );
        self.gallery.visible = graphs;
        Rc::make_mut(&mut self.gallery.previews).retain(|index, preview| {
            if matches!(preview, Preview::Loading)
                || self.gallery.visible.contains(index)
                || (self.gallery.recent.contains(index)
                    && !matches!(preview, Preview::Unavailable(_)))
            {
                return true;
            }
            if let Some(texture) = preview.image_texture() {
                cx.drop_image(texture, None);
            }
            false
        });
        self.load_visible_gallery_previews(cx);
    }

    fn retry_gallery_preview(&mut self, index: usize, cx: &mut Context<Self>) {
        Rc::make_mut(&mut self.gallery.previews).remove(&index);
        if !self.gallery.visible.contains(&index) {
            self.gallery.visible.push(index);
        }
        self.load_visible_gallery_previews(cx);
        cx.notify();
    }

    fn load_visible_gallery_previews(&mut self, cx: &mut Context<Self>) {
        let Some(measurement) = self.gallery.measurement.as_ref() else {
            return;
        };
        while self.gallery.in_flight < MAX_IN_FLIGHT {
            let Some(index) = self
                .gallery
                .visible
                .iter()
                .copied()
                .find(|index| !self.gallery.previews.contains_key(index))
            else {
                break;
            };
            let graph = GRAPH_CATALOG[index].picture_measurement();
            let measurement = measurement.clone();
            let generation = self.gallery.generation;
            Rc::make_mut(&mut self.gallery.previews).insert(index, Preview::Loading);
            self.gallery.in_flight += 1;
            let assets = self.public_assets();
            let display = self.gallery_graph_options(graph);
            let public = self.has_public_figure_source(&measurement);
            let restricted = self.browse_catalog().is_some_and(|catalog| {
                catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
            });
            let online = assets.online;
            let interactive = online && !self.picture_mode;
            let task = self.data_task(
                async move {
                    if interactive {
                        let source = crate::api::SpeakerPlots {
                            speaker: &measurement.speaker,
                            version: &measurement.version,
                            online: true,
                            public_source: public.then_some(&measurement),
                        };
                        let payload = source.measurement(GRAPH_CATALOG[index].measurement).await?;
                        return preview_from_plot(&payload, index, display);
                    }
                    Err("Connect to load speaker measurements.".to_owned())
                },
                cx,
            );
            cx.spawn(async move |app: WeakEntity<Self>, cx| {
                let preview = match task.await {
                    Ok(preview) => preview,
                    Err(error) => {
                        Preview::Unavailable(format_preview_error(&error, online, restricted))
                    }
                };
                let _ = app.update(cx, |app, cx| {
                    app.gallery.in_flight -= 1;
                    if app.gallery.generation == generation {
                        let store = Rc::make_mut(&mut app.gallery.previews);
                        let visible = app.gallery.visible.contains(&index);
                        if visible
                            || app.gallery.recent.contains(&index)
                                && !matches!(preview, Preview::Unavailable(_))
                        {
                            store.insert(index, preview);
                            if visible {
                                cx.notify();
                            }
                        } else {
                            store.remove(&index);
                        }
                    }
                    if app.page == Page::GraphGallery {
                        app.load_visible_gallery_previews(cx);
                    }
                });
            })
            .detach();
        }
    }

    pub(super) fn load_gallery_inventory(
        &mut self,
        measurement: &MeasurementRef,
        cx: &mut Context<Self>,
    ) {
        if !self.online_requests
            || self.picture_mode
            || self.gallery.inventories.contains_key(measurement)
        {
            return;
        }
        let model = &measurement.speaker;
        self.gallery
            .inventories
            .retain(|key, _| &key.speaker == model);
        let source = measurement.clone();
        let public = self.has_public_figure_source(measurement);
        let request = self.data_task(
            async move {
                crate::api::SpeakerPlots {
                    speaker: &source.speaker,
                    version: &source.version,
                    public_source: public.then_some(&source),
                    online: true,
                }
                .names()
                .await
            },
            cx,
        );
        let key = measurement.clone();
        let task = cx.spawn(async move |app, cx| {
            let inventory = match request.await {
                Ok(names) => Inventory::Loaded(names),
                Err(_) => Inventory::Unavailable,
            };
            let _ = app.update(cx, |app, cx| {
                app.gallery.inventories.insert(key, inventory);
                cx.notify();
            });
        });
        self.gallery
            .inventories
            .insert(measurement.clone(), Inventory::Loading { _task: task });
    }

    pub(super) fn gallery_graphs(&self, measurement: &MeasurementRef) -> Vec<usize> {
        if self.online_requests && !self.picture_mode {
            match self.gallery.inventories.get(measurement) {
                Some(Inventory::Loaded(names)) => {
                    let mut graphs = self.ordered_speaker_graphs();
                    graphs.retain(|&i| {
                        let graph = &GRAPH_CATALOG[i];
                        names.iter().any(|name| {
                            name == graph.measurement
                                || (graph.measurement == "Early Reflections" && name == "CEA2034")
                        })
                    });
                    return graphs;
                }
                Some(Inventory::Loading { .. }) => return Vec::new(),
                _ => {}
            }
        }
        if measurement.version.ends_with("_eq")
            && self
                .browse_catalog()
                .is_some_and(|c| !c.has_eq_graphs(measurement))
        {
            return Vec::new();
        }
        self.speaker_image_graphs(measurement)
    }

    pub(super) fn loading_gallery_inventory(&self, measurement: &MeasurementRef) -> bool {
        self.online_requests
            && !self.picture_mode
            && matches!(
                self.gallery.inventories.get(measurement),
                Some(Inventory::Loading { .. })
            )
    }

    pub(super) fn render_gallery(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let header = self.render_navigation(cx);
        #[cfg(not(target_family = "wasm"))]
        let setup_open = self.speaker_section == super::product_workspace::Section::Eq
            && !self.root_menu_open
            && self.generation_setup_open();
        #[cfg(target_family = "wasm")]
        let setup_open = false;
        let eq_actions = (self.speaker_section == super::product_workspace::Section::Eq
            && !self.root_menu_open)
            .then(|| {
                self.product_eq_actions(
                    crate::eq::EqKind::Speaker,
                    self.selected_speaker.clone(),
                    cx,
                )
            });
        let selected = self.selected_published_plot();
        let Some(measurement) = selected.filter(|m| {
            !setup_open
                && (self.speaker_section != super::product_workspace::Section::Eq
                    || m.version.ends_with("_eq"))
        }) else {
            return div().size_full().flex().flex_col().child(header).child(
                div()
                    .id("gallery-measurement-actions")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p(px(design.spacing.card_padding))
                    .children(eq_actions)
                    .when(!setup_open, |el| {
                        el.child(gpui_ui_kit::EmptyState::new(
                            "No graphs available for this measurement",
                        ))
                    }),
            );
        };
        self.gallery.select(measurement.clone(), cx);
        let gap = design.spacing.control_gap;
        let full_width = self.content_width + design.spacing.card_padding * 2.0;
        let edge_to_edge = full_width < crate::render::generic::SMALL_GRAPH_WIDTH;
        let side_margin = crate::render::generic::small_graph_side_margin(full_width);
        let columns = if edge_to_edge {
            1
        } else {
            fitted_columns(
                self.local_state.values().gallery_columns,
                self.content_width,
                gap,
            )
        };
        let row_width = if edge_to_edge {
            (full_width - side_margin * 2.0).max(200.0)
        } else {
            self.content_width
        };
        let column_width = (row_width - gap * (columns - 1) as f32) / columns as f32;
        let border_inset = if edge_to_edge { 0.0 } else { 2.0 };
        let (plot_width, height) = figure_size(
            column_width - border_inset,
            self.gallery.figure_space.unwrap_or(self.content_height),
        );
        let width = plot_width + border_inset;
        let wide_previews = width >= 680.0;
        if self.gallery.wide_previews != wide_previews {
            self.gallery.wide_previews = wide_previews;
            if self.online_requests {
                // Keep live API plots and 3D surfaces across resizes; only drop
                // rasterized thumbnails whose resolution depended on card width.
                Rc::make_mut(&mut self.gallery.previews)
                    .retain(|_, preview| matches!(preview, Preview::Plot(_) | Preview::Surface(_)));
            }
        }
        self.load_gallery_inventory(&measurement, cx);
        let loading = self.loading_gallery_inventory(&measurement);
        let inventory: Rc<[usize]> = self.gallery_graphs(&measurement).into();
        let groups: Vec<_> = GraphGroup::ALL
            .into_iter()
            .filter(|&group| {
                inventory
                    .iter()
                    .any(|&index| GraphGroup::for_graph(index) == group)
            })
            .collect();
        let active_group = self.gallery.group.filter(|group| groups.contains(group));
        let graphs: Rc<[usize]> = match active_group {
            Some(group) => inventory
                .iter()
                .copied()
                .filter(|&index| GraphGroup::for_graph(index) == group)
                .collect(),
            None => inventory,
        };
        let group_picker = (!groups.is_empty()).then(|| {
            self.choose(
                "gallery-graph-group",
                None,
                active_group,
                std::iter::once((None, "All graph types".into()))
                    .chain(
                        groups
                            .into_iter()
                            .map(|group| (Some(group), group.label().into())),
                    )
                    .collect(),
                cx,
                |app, group, _| {
                    app.gallery.group = group;
                    app.gallery.scroll = UniformListScrollHandle::default();
                },
            )
            .aria_label("Graph type")
            .size(gpui_ui_kit::SelectSize::Sm)
            .width(self.content_width.min(260.0))
        });
        let columns_picker = (graphs.len() > 1
            && fitted_columns(GalleryColumns::Four, self.content_width, gap) > 1)
            .then(|| {
                self.choose(
                    "gallery-columns",
                    None,
                    self.local_state.values().gallery_columns,
                    GalleryColumns::ALL
                        .map(|columns| (columns, format!("{} per row", columns.count())))
                        .into(),
                    cx,
                    |app, columns, _| {
                        app.settings.notice = app
                            .local_state
                            .update(|preferences| {
                                preferences.gallery_columns = columns;
                                Ok(())
                            })
                            .err();
                        app.gallery.scroll = UniformListScrollHandle::default();
                    },
                )
                .aria_label("Graphs per row")
                .size(gpui_ui_kit::SelectSize::Sm)
                .width(124.0)
            });
        // Match `frequency_chart_impl`'s inner plot_width annotation gate (card width minus ~100 px axes).
        let small_cards = crate::render::generic::is_small_graph(plot_width - 100.0)
            || height < crate::render::generic::SMALL_GRAPH_HEIGHT;
        let preview_display = (self.online_requests
            && graphs.iter().any(|&index| {
                crate::comparison::supports_overlay(GRAPH_CATALOG[index].picture_measurement())
            }))
        .then(|| {
            let defaults = self.speaker_display();
            let flags = self.gallery.preview_overlays.unwrap_or([
                defaults.trend,
                defaults.zones,
                defaults.annotations,
            ]);
            div().flex().flex_wrap().gap_2().children(
                ["Trend", "Zones", "Annotations"]
                    .into_iter()
                    .enumerate()
                    .filter(|&(index, _)| !(small_cards && index == 2))
                    .map(|(index, label)| {
                        Self::plot_toggle(
                            format!("gallery-overlay-{index}"),
                            label,
                            flags[index],
                            cx,
                            move |app, value, cx| {
                                let flags = app.gallery.preview_overlays.get_or_insert(flags);
                                flags[index] = value;
                                app.gallery.clear_previews(cx);
                            },
                        )
                    }),
            )
        });
        let rows = graphs.len().div_ceil(columns);
        let previews = self.gallery.previews.clone();
        let app = cx.entity().downgrade();
        let visible = VisibleGraphs {
            app: app.clone(),
            generation: self.gallery.generation,
            graphs: graphs.clone(),
            columns,
        };
        let (_, base_meta_line) =
            crate::catalog::format_measurement_title("", &measurement, self.browse_catalog());
        let speaker_name = measurement.speaker.clone();
        let chrome_px = px(if edge_to_edge {
            (design.spacing.card_padding - side_margin).max(0.0)
        } else {
            0.0
        });

        div().size_full().flex().flex_col().child(header).child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(design.spacing.control_gap))
                .when(!edge_to_edge, |el| el.p(px(design.spacing.card_padding)))
                .when(edge_to_edge, |el| {
                    el.py(px(design.spacing.card_padding)).px(px(side_margin))
                })
                .children(eq_actions.map(|el| div().px(chrome_px).child(el)))
                .child(
                    div()
                        .px(chrome_px)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .children(group_picker)
                        .children(columns_picker)
                        .children(preview_display),
                )
                .when(loading, |el| {
                    el.child(div().px(chrome_px).child(Spinner::new()))
                })
                .when(rows == 0 && !loading, |el| {
                    el.child(
                        div()
                            .id("gallery-no-public-plots")
                            .px(chrome_px)
                            .role(Role::Group)
                            .aria_label("No graphs available for this measurement.")
                            .text_color(theme.text_secondary)
                            .child("No graphs available for this measurement."),
                    )
                })
                .when(rows != 0, |el| {
                    el.child(
                        uniform_list("gallery-rows", rows, move |range, window, cx| {
                            range
                                .map(|row| {
                                    div()
                                        .w(px(row_width))
                                        .flex()
                                        .justify_center()
                                        .gap(px(gap))
                                        .pb(px(gap))
                                        .children(
                                            graphs[row * columns
                                                ..((row + 1) * columns).min(graphs.len())]
                                                .iter()
                                                .map(|&index| {
                                                    graph_card(
                                                        index,
                                                        &app,
                                                        previews.get(&index),
                                                        (width, height),
                                                        edge_to_edge,
                                                        &speaker_name,
                                                        &base_meta_line,
                                                        window,
                                                        cx,
                                                    )
                                                }),
                                        )
                                })
                                .collect()
                        })
                        .track_scroll(&self.gallery.scroll)
                        .with_decoration(visible)
                        .with_decoration(FigureViewport {
                            app: cx.entity().downgrade(),
                            frame_height: height,
                            frames_per_row_height: 1,
                        })
                        .flex_1()
                        .min_h_0(),
                    )
                }),
        )
    }
}

fn format_preview_error(error: &str, online: bool, restricted: bool) -> String {
    if restricted && !online {
        return "Online connection required for restricted measurements".into();
    }
    if !online {
        return "Offline: no cached image".into();
    }
    if error.contains("401") || error.contains("Unauthorized") {
        return "API key required (401)".into();
    }
    if error.contains("404") || error.contains("Not Found") {
        return "Graph unavailable from API (404)".into();
    }
    let detail = error.trim();
    if detail.is_empty() {
        "Preview unavailable".into()
    } else if detail.chars().count() > 80 {
        let short: String = detail.chars().take(79).collect();
        format!("Preview unavailable: {short}…")
    } else {
        format!("Preview unavailable: {detail}")
    }
}

fn fitted_columns(choice: GalleryColumns, width: f32, gap: f32) -> usize {
    [4, 2, 1]
        .into_iter()
        .find(|&count| {
            count <= choice.count()
                && count as f32 * MIN_CARD_WIDTH + (count - 1) as f32 * gap <= width
        })
        .unwrap_or(1)
}

fn preview_from_plot(
    payload: &serde_json::Value,
    index: usize,
    display: GraphDisplayOptions,
) -> Result<Preview, String> {
    let graph = &GRAPH_CATALOG[index];
    match graph.renderer {
        GraphRenderer::Surface3d => {
            let grid = crate::api::contour_plot_data(payload)?;
            let axes = super::contour_views::ContourAxes::from_grid(&grid);
            Ok(Preview::Surface(Arc::new(super::contour_surface_data(
                &grid, axes,
            ))))
        }
        GraphRenderer::Contour => {
            let grid = crate::api::contour_plot_data(payload)?;
            let colors = super::contour_views::ContourColors {
                palette: display.contour_palette,
                bands: display.contour_bands,
            };
            let rgba = super::contour_views::preview_raster(&grid, colors, false)
                .ok_or("No measured contour")?;
            Ok(Preview::Contour {
                grid: Arc::new(grid),
                raster: Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])),
            })
        }
        GraphRenderer::Sphere => {
            let grid = crate::api::contour_plot_data(payload)?;
            let axes =
                super::contour_views::ContourAxes::from_grid(&grid).ok_or("No measured globe")?;
            let colors = super::contour_views::ContourColors {
                palette: display.contour_palette,
                bands: display.contour_bands,
            };
            let rgba = super::contour_views::preview_raster(&grid, colors, true)
                .ok_or("No measured contour")?;
            Ok(Preview::Globe {
                axes,
                raster: Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])),
            })
        }
        _ => {
            let mut plot = crate::api::parse_plot(payload)?;
            if plot.traces.is_empty() {
                return Err("No measured traces".into());
            }
            if graph.measurement == "Group Delay" {
                plot.fill_group_delay_references();
            }
            Ok(Preview::Plot(Arc::new(plot)))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn graph_card(
    index: usize,
    app: &WeakEntity<SpinoramaApp>,
    preview: Option<&Preview>,
    (width, height): (f32, f32),
    edge_to_edge: bool,
    speaker_name: &str,
    meta_line: &str,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Stateful<Div> {
    let theme = cx.theme();
    let graph = &GRAPH_CATALOG[index];
    let entity = app.clone();
    let title_line = if speaker_name.is_empty() {
        graph.label.to_owned()
    } else {
        format!("{} {speaker_name}", graph.label)
    };
    let subtitle_line = meta_line.to_owned();
    let open = move |_window: &mut Window, cx: &mut App| {
        let _ = entity.update(cx, |app, cx| {
            app.open_full_plot();
            let changed = app.select_speaker_graph(index);
            if changed || (app.online_requests && !app.pictures_only()) {
                app.load_speaker_data(cx);
            }
            cx.notify();
        });
    };
    let accessible = open.clone();
    let keyboard = open.clone();
    let plot_w = if edge_to_edge { width } else { width - 2. };
    let picture = div()
        .debug_selector(move || format!("gallery-preview-{index}"))
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .text_color(theme.text_secondary);
    let live_options = app
        .upgrade()
        .map(|app| {
            app.read(cx)
                .gallery_graph_options(graph.picture_measurement())
        })
        .unwrap_or_default();
    let picture = match preview {
        Some(Preview::Plot(plot)) => picture.child(super::speaker_figure::plot_preview(
            plot,
            graph,
            live_options,
            plot_w,
            height,
            cx,
        )),
        Some(Preview::Contour { grid, raster }) => picture.child(super::render_contour_2d_preview(
            grid,
            raster.clone(),
            live_options,
            (plot_w, height),
            &theme,
        )),
        Some(Preview::Globe { axes, raster }) => {
            picture.child(super::contour_views::globe::render_globe_preview(
                *axes,
                raster.clone(),
                live_options,
                (plot_w, height),
                &theme,
            ))
        }
        Some(Preview::Surface(data)) => {
            let generation = app
                .upgrade()
                .map(|app| app.read(cx).gallery.generation)
                .unwrap_or_default();
            let bg = theme.surface;
            let surface = window.use_keyed_state(
                format!(
                    "gallery-surface-{generation}-{index}-{:?}-{:?}-{}-{}-{}-{:?}",
                    theme.variant,
                    live_options.contour_palette,
                    live_options.contour_bands,
                    live_options.grid,
                    live_options.colorbar,
                    live_options.text_size,
                ),
                cx,
                |_, _| {
                    let config = super::Surface3DConfig::new()
                        .colormap(live_options.contour_palette.surface_colormap())
                        .color_bands(if live_options.contour_bands {
                            super::contour_views::CONTOUR_BAND_COUNT
                        } else {
                            0
                        })
                        .background_color(bg.r, bg.g, bg.b)
                        .axis_text_scale(live_options.text_size.scale())
                        .show_grid(live_options.grid)
                        .show_colorbar(live_options.colorbar)
                        .plot_type(super::SurfacePlotType::Cartesian)
                        .camera_position(5.4, 45., 30.);
                    super::Surface3DElement::new((**data).clone(), config)
                },
            );
            picture.child(surface.read(cx).clone())
        }
        Some(Preview::Unavailable(reason)) => {
            let retry_app = app.clone();
            picture.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .child(
                        div()
                            .id(format!("gallery-error-{index}"))
                            .debug_selector(move || format!("gallery-error-{index}"))
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(reason.clone()),
                    )
                    .child(
                        div()
                            .id(format!("gallery-retry-{index}"))
                            .debug_selector(move || format!("gallery-retry-{index}"))
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                Button::new(format!("gallery-retry-btn-{index}"), "Retry")
                                    .size(ButtonSize::Sm)
                                    .variant(gpui_ui_kit::ButtonVariant::Secondary)
                                    .on_click(move |_, cx| {
                                        let _ = retry_app.update(cx, |app, cx| {
                                            app.retry_gallery_preview(index, cx);
                                        });
                                    }),
                            ),
                    ),
            )
        }
        Some(Preview::Loading) | None => picture.child(Spinner::new()),
    };
    div()
        .id(("gallery-graph", index))
        .debug_selector(move || format!("gallery-graph-{index}"))
        .role(Role::Button)
        .aria_label(format!("Open {title_line}"))
        .w(px(width))
        .flex_shrink_0()
        .overflow_hidden()
        .when(!edge_to_edge, |el| {
            el.border_1()
                .border_color(theme.border)
                .rounded_md()
                .bg(theme.surface)
                .hover(|el| el.bg(theme.surface_hover))
                .focus(|el| el.border_color(theme.focus_ring))
        })
        .when(edge_to_edge, |el| {
            el.border_b_1()
                .border_color(theme.border)
                .bg(theme.background)
        })
        .tab_index(0)
        .cursor_pointer()
        .on_click(move |_, window, cx| open(window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            accessible(window, cx)
        })
        .on_key_down(move |event, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                keyboard(window, cx);
                cx.stop_propagation();
            }
        })
        .child(
            div()
                .when(!edge_to_edge, |el| el.px_3())
                .pt_2()
                .pb_0p5()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title_line),
        )
        .child(
            div()
                .text_sm()
                .when(!edge_to_edge, |el| el.px_3())
                .pb_1()
                .truncate()
                .text_color(theme.text_secondary)
                .child(subtitle_line),
        )
        .child(picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"))
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    fn pick(cx: &mut VisualTestContext, trigger: &'static str, steps: i32) {
        click(cx, trigger);
        let key = if steps < 0 { "up" } else { "down" };
        for _ in 0..steps.unsigned_abs() {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn gallery_shows_the_public_plots_for_the_selected_variant(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(Catalog::parse(
                br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr",
                     "measurements":{"asr":{"origin":"ASR",
                     "plot_images":{"reference":["On Axis"],"eq":["CEA2034"]}},
                     "archive":{"origin":"Vendors-Metadata","plot_images":{"reference":[],"eq":[]}}}}}"#,
            ).unwrap());
            app.open_catalog_speaker("KEF R3", cx);
            assert_eq!(app.picture_measurement(), "On Axis");
            app.open_gallery(cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("gallery-graph-2").is_some());
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
        click(&mut cx, "gallery-graph-2");
        click(&mut cx, "open-root-menu");
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Copy link"));
        }
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.picture_measurement(), "On Axis");
                let eq = app
                    .catalog
                    .as_ref()
                    .unwrap()
                    .measurements("KEF R3")
                    .find(|m| m.version == "asr_eq")
                    .unwrap();
                app.show_catalog_variant(eq, None, cx);
                app.open_gallery(cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("gallery-graph-0").is_some());
        assert!(cx.debug_bounds("gallery-graph-2").is_none());
        for (width, height) in [(1465., 1100.), (1465., 620.), (844., 390.), (390., 844.)] {
            cx.simulate_window_resize(window.into(), size(px(width), px(height)));
            cx.run_until_parked();
            let card = cx.debug_bounds("gallery-graph-0").unwrap();
            assert!(
                card.left() >= px(0.)
                    && card.right() <= px(width)
                    && card.top() >= px(0.)
                    && card.bottom() <= px(height),
                "card {card:?} at {width} × {height}"
            );
            let frame = cx.debug_bounds("gallery-preview-0").unwrap().size;
            let (w, h) = (f32::from(frame.width), f32::from(frame.height));
            let expected_aspect = if crate::render::generic::is_small_graph(width) {
                super::super::frequency_panel::PORTRAIT_PLOT_ASPECT
            } else {
                FIGURE_ASPECT_RATIO
            };
            assert!(
                (w - expected_aspect * h).abs() <= 2.,
                "preview at {width}: {w} × {h}"
            );
        }
        window
            .update(&mut cx, |app, _, cx| {
                app.open_website_link(
                    "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
                    cx,
                );
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.picture_measurement(), "CEA2034");
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("copy-speaker-link").is_none());
        window
            .update(&mut cx, |app, _, cx| {
                app.open_website_link(
                    "https://www.spinorama.org/speakers/KEF%20R3/Metadata/index_archive.html",
                    cx,
                );
                app.open_gallery(cx);
            })
            .unwrap();
        cx.run_until_parked();
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("No graphs available for this measurement."));
        }
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
    }

    #[gpui::test]
    async fn gallery_columns_fit_the_window_and_open_the_exact_graph(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let catalog = Catalog::parse(
            br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr",
                           "measurements":{"asr":{"origin":"ASR"},"eac":{"origin":"ErinsAudioCorner"}}}}"#,
        )
        .unwrap();
        let measurement = catalog.default_measurement("KEF R3").unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(catalog);
            app.page = Page::Browse;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1440.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("open-root-menu").is_none());
        click(&mut cx, "open-settings");
        click(&mut cx, "settings-charts");
        pick(&mut cx, "settings-gallery-columns-trigger", 2);
        let saved = LocalState::open(Some(temporary.path()));
        assert_eq!(saved.values().gallery_columns, GalleryColumns::Four);

        click(&mut cx, "navigation-back");
        click(&mut cx, "browse-speaker-0");
        click(&mut cx, "product-graphs");
        let card = |cx: &mut VisualTestContext, selector| cx.debug_bounds(selector).unwrap().origin;
        let first = card(&mut cx, "gallery-graph-0");
        let fourth = card(&mut cx, "gallery-graph-3");
        assert_eq!(first.y, fourth.y);
        assert!(fourth.x > first.x);
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.gallery.in_flight, 0);
            })
            .unwrap();

        click(&mut cx, "gallery-graph-2");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.picture_measurement(), "On Axis");
                assert_eq!(app.selected_published_plot(), Some(measurement));
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");

        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        let first = card(&mut cx, "gallery-graph-0");
        let second = card(&mut cx, "gallery-graph-1");
        assert_eq!(first.x, second.x);
        assert!(second.y > first.y);
    }

    #[test]
    fn format_preview_error_distinguishes_auth_missing_and_offline() {
        assert_eq!(
            format_preview_error("HTTP 401 Unauthorized", true, false),
            "API key required (401)"
        );
        assert_eq!(
            format_preview_error("HTTP 404 Not Found", true, false),
            "Graph unavailable from API (404)"
        );
        assert_eq!(
            format_preview_error("missing", false, false),
            "Offline: no cached image"
        );
        assert_eq!(
            format_preview_error("missing", false, true),
            "Online connection required for restricted measurements"
        );
    }

    #[gpui::test]
    async fn failed_preview_shows_reason_and_retry_button(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(
                Catalog::parse(
                    br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr",
                     "measurements":{"asr":{"origin":"ASR",
                     "plot_images":{"reference":["CEA2034"],"eq":[]}}}}}"#,
                )
                .unwrap(),
            );
            app.open_catalog_speaker("KEF R3", cx);
            app.open_gallery(cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(900.0), px(700.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, cx| {
                Rc::make_mut(&mut app.gallery.previews).insert(
                    0,
                    Preview::Unavailable(format_preview_error(
                        "HTTP 401 Unauthorized",
                        true,
                        false,
                    )),
                );
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("gallery-error-0").is_some());
        assert!(cx.debug_bounds("gallery-retry-0").is_some());
    }

    #[gpui::test]
    async fn multi_column_and_narrow_cards_shift_to_small_graph_layout(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let catalog = Catalog::parse(
            br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr",
                 "measurements":{"asr":{"origin":"ASR",
                 "plot_images":{"reference":["CEA2034","On Axis"],"eq":[]}}}}}"#,
        )
        .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            let measurement = catalog.default_measurement("KEF R3").unwrap();
            app.catalog = Some(catalog);
            app.open_catalog_speaker("KEF R3", cx);
            app.open_gallery(cx);
            // Pre-populate inventory and previews before enabling online_requests
            // so the deterministic GPUI test scheduler never spawns Tokio tasks.
            app.gallery.inventories.insert(
                measurement,
                Inventory::Loaded(vec!["CEA2034".into(), "On Axis".into()]),
            );
            let previews = Rc::make_mut(&mut app.gallery.previews);
            for index in [0, 2, 3] {
                previews.insert(index, Preview::Plot(Arc::new(PlotData::default())));
            }
            // Prevent live network spawns under GPUI's deterministic test scheduler.
            app.gallery.in_flight = MAX_IN_FLIGHT;
            app.online_requests = true;
            app
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        // Narrow 390px window: 1 column uses 8 px margin per side (374px width) -> small-graph aspect & no Annotations toggle.
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        let narrow = cx.debug_bounds("gallery-preview-0").unwrap();
        let (nw, nh) = (f32::from(narrow.size.width), f32::from(narrow.size.height));
        let margin = crate::render::generic::SMALL_GRAPH_SIDE_MARGIN;
        assert!((f32::from(narrow.left()) - margin).abs() <= 1.0);
        assert!((nw - (390.0 - 2.0 * margin)).abs() <= 1.0);
        assert!((nw - super::super::frequency_panel::PORTRAIT_PLOT_ASPECT * nh).abs() <= 2.0);
        assert!(cx.debug_bounds("gallery-overlay-2").is_none());

        // 900px window with 2 per row -> each card is ~430 px (< 550 px) -> small-graph aspect.
        window
            .update(&mut cx, |app, _, cx| {
                let _ = app.local_state.update(|preferences| {
                    preferences.gallery_columns = GalleryColumns::Two;
                    Ok(())
                });
                cx.notify();
            })
            .unwrap();
        cx.simulate_window_resize(window.into(), size(px(900.0), px(844.0)));
        cx.run_until_parked();
        let two_col = cx.debug_bounds("gallery-preview-0").unwrap().size;
        let (tw, th) = (f32::from(two_col.width), f32::from(two_col.height));
        assert!(crate::render::generic::is_small_graph(tw));
        assert!((tw - super::super::frequency_panel::PORTRAIT_PLOT_ASPECT * th).abs() <= 2.0);
        assert!(cx.debug_bounds("gallery-overlay-2").is_none());

        // Switching the same 900px window to 1 per row -> card >= 550 px -> standard 1.5 aspect & Annotations toggle visible.
        window
            .update(&mut cx, |app, _, cx| {
                let _ = app.local_state.update(|preferences| {
                    preferences.gallery_columns = GalleryColumns::One;
                    Ok(())
                });
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let one_col = cx.debug_bounds("gallery-preview-0").unwrap().size;
        let (ow, oh) = (f32::from(one_col.width), f32::from(one_col.height));
        assert!(!crate::render::generic::is_small_graph(ow));
        assert!((ow - FIGURE_ASPECT_RATIO * oh).abs() <= 2.0);
        assert!(cx.debug_bounds("gallery-overlay-2").is_some());

        // Reset online_requests before teardown.
        window
            .update(&mut cx, |app, _, _| {
                app.online_requests = false;
            })
            .unwrap();
    }
}
