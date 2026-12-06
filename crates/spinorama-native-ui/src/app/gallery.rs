use super::SpinoramaApp;
use super::navigation::Page;
use crate::catalog::MeasurementRef;
use crate::comparison::image_url;
use crate::preferences::GalleryColumns;
use crate::types::{GRAPH_CATALOG, GraphDisplayOptions, GraphRenderer, PlotData};
use gpui::prelude::*;
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, Div, FontWeight, Image, ObjectFit, Pixels,
    Point, RenderImage, Role, Task, UniformListDecoration, UniformListScrollHandle, WeakEntity,
    Window, div, img, px, uniform_list,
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
    let width = column_width
        .min(available_height * FIGURE_ASPECT_RATIO)
        .max(1.0);
    (width, width / FIGURE_ASPECT_RATIO)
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
// Limit preview textures while keeping small graph labels readable on high-density screens.
const MAX_PREVIEW_PIXELS: u32 = 1280;
// Bound requests across scrolls and measurement switches.
const MAX_IN_FLIGHT: usize = 3;

#[derive(Clone)]
enum Preview {
    Loading,
    Plot(Arc<PlotData>),
    Surface(Arc<super::Surface3DData>),
    Ready {
        thumbnail: Arc<RenderImage>,
        saved: Option<Arc<Image>>,
    },
    Unavailable,
}

#[derive(Default)]
enum Filter {
    #[default]
    All,
    CheckingSaved,
    Saved(Rc<[usize]>),
}

impl Filter {
    fn saved_only(&self) -> bool {
        !matches!(self, Self::All)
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
    filter: Filter,
    group: Option<GraphGroup>,
    preview_overlays: Option<[bool; 3]>,
    wide_previews: bool,
    pub(super) figure_space: Option<f32>,
    generation: u64,
    visible: Vec<usize>,
    recent: std::collections::VecDeque<usize>,
    previews: Rc<HashMap<usize, Preview>>,
    // Slow online previews should not delay reading saved images.
    in_flight: [usize; 2],
    scroll: UniformListScrollHandle,
}

impl Gallery {
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn pending_previews(&self) -> usize {
        self.in_flight.iter().sum()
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
        matches!(self.previews.get(&index), Some(Preview::Ready { .. }))
    }

    fn select(&mut self, measurement: MeasurementRef, cx: &mut App) {
        if self.measurement.as_ref() != Some(&measurement) {
            self.measurement = Some(measurement);
            self.filter = Filter::All;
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

    fn clear_previews(&mut self, cx: &mut App) {
        self.generation = self.generation.wrapping_add(1);
        self.visible.clear();
        self.recent.clear();
        let old = std::mem::take(&mut self.previews);
        cx.defer(move |cx| {
            for preview in old.values() {
                if let Preview::Ready { thumbnail, .. } = preview {
                    cx.drop_image(thumbnail.clone(), None);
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

    fn toggle_saved_gallery(&mut self, cx: &mut Context<Self>) {
        self.gallery.reset_view(cx);
        if self.gallery.filter.saved_only() {
            self.gallery.filter = Filter::All;
            cx.notify();
            return;
        }
        let Some(measurement) = self.gallery.measurement.as_ref() else {
            return;
        };
        let task =
            self.scan_saved_speaker_images(measurement, self.speaker_image_graphs(measurement), cx);
        self.gallery.filter = Filter::CheckingSaved;
        let generation = self.gallery.generation;
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let graphs = task.await;
            let _ = app.update(cx, |app, cx| {
                if app.gallery.generation == generation {
                    app.gallery.filter = Filter::Saved(graphs.into());
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn scan_saved_speaker_images(
        &self,
        measurement: &MeasurementRef,
        graphs: Vec<usize>,
        cx: &Context<Self>,
    ) -> Task<Vec<usize>> {
        let measurement = measurement.clone();
        let assets = self.public_assets().offline();
        cx.background_executor().spawn(async move {
            graphs
                .into_iter()
                .filter(|&index| {
                    let url = image_url(&measurement, GRAPH_CATALOG[index].picture_measurement());
                    assets.has_saved_picture(&url)
                })
                .collect()
        })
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
                || (self.gallery.recent.contains(index) && !matches!(preview, Preview::Unavailable))
            {
                return true;
            }
            if let Preview::Ready { thumbnail, .. } = preview {
                cx.drop_image(thumbnail.clone(), None);
            }
            false
        });
        self.load_visible_gallery_previews(cx);
    }

    fn load_visible_gallery_previews(&mut self, cx: &mut Context<Self>) {
        let Some(measurement) = self.gallery.measurement.as_ref() else {
            return;
        };
        let saved_only = self.gallery.filter.saved_only();
        let queue = usize::from(saved_only);
        while self.gallery.in_flight[queue] < MAX_IN_FLIGHT {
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
            self.gallery.in_flight[queue] += 1;
            let mut assets = self.public_assets();
            assets.online &= !saved_only;
            let display = self.gallery_graph_options(graph);
            let pictures = crate::comparison::PictureOptions {
                display,
                dark: cx.theme().variant == gpui_ui_kit::theme::ThemeVariant::Dark,
                wide: self.gallery.wide_previews,
                fit_cell: true,
                ..Default::default()
            };
            let public = self.has_public_figure_source(&measurement);
            let image_available = self
                .browse_catalog()
                .and_then(|catalog| catalog.plot_images(&measurement))
                .is_some_and(|images| images.iter().any(|name| name == graph));
            let interactive = assets.online && !saved_only && !self.picture_mode;
            let task = self.data_task(
                async move {
                    if interactive {
                        let source = crate::api::SpeakerPlots {
                            speaker: &measurement.speaker,
                            version: &measurement.version,
                            online: true,
                            public_source: public.then_some(&measurement),
                        };
                        if let Ok(payload) =
                            source.measurement(GRAPH_CATALOG[index].measurement).await
                            && let Ok(preview) = preview_from_plot(&payload, index, display)
                        {
                            return Ok(preview);
                        }
                    }
                    if interactive && public && !image_available {
                        return Err("This measurement has no published data for this graph.".into());
                    }
                    let picture = if !saved_only && crate::comparison::supports_overlay(graph) {
                        crate::comparison::load_picture(
                            &assets,
                            &measurement,
                            graph,
                            pictures,
                            None,
                        )
                        .await?
                    } else {
                        assets.picture(image_url(&measurement, graph)).await?
                    };
                    let thumbnail = decode_preview(&picture.value.bytes)?;
                    Ok(Preview::Ready {
                        thumbnail,
                        saved: saved_only.then_some(picture.value),
                    })
                },
                cx,
            );
            cx.spawn(async move |app: WeakEntity<Self>, cx| {
                let preview = task.await.unwrap_or(Preview::Unavailable);
                let _ = app.update(cx, |app, cx| {
                    app.gallery.in_flight[queue] -= 1;
                    if app.gallery.generation == generation {
                        let store = Rc::make_mut(&mut app.gallery.previews);
                        let visible = app.gallery.visible.contains(&index);
                        if visible
                            || app.gallery.recent.contains(&index)
                                && !matches!(preview, Preview::Unavailable)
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
                    let images = self
                        .browse_catalog()
                        .and_then(|catalog| catalog.plot_images(measurement))
                        .unwrap_or_default();
                    let mut graphs = self.ordered_speaker_graphs();
                    graphs.retain(|&i| {
                        let graph = &GRAPH_CATALOG[i];
                        names.iter().any(|name| {
                            name == graph.measurement
                                || (graph.measurement == "Early Reflections" && name == "CEA2034")
                        }) || images
                            .iter()
                            .any(|name| name == graph.picture_measurement())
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
        let columns = fitted_columns(
            self.local_state.values().gallery_columns,
            self.content_width,
            gap,
        );
        let row_width = self.content_width;
        let column_width = (row_width - gap * (columns - 1) as f32) / columns as f32;
        let (plot_width, height) = figure_size(
            column_width - 2.,
            self.gallery.figure_space.unwrap_or(self.content_height),
        );
        let width = plot_width + 2.;
        let wide_previews = width >= 680.0;
        if self.gallery.wide_previews != wide_previews && !self.gallery.filter.saved_only() {
            self.gallery.wide_previews = wide_previews;
            if self.online_requests {
                self.gallery.clear_previews(cx);
            }
        }
        let saved_only = self.gallery.filter.saved_only();
        if !saved_only {
            self.load_gallery_inventory(&measurement, cx);
        }
        let loading = !saved_only && self.loading_gallery_inventory(&measurement);
        let inventory: Rc<[usize]> = match &self.gallery.filter {
            Filter::All => self.gallery_graphs(&measurement).into(),
            Filter::CheckingSaved => Rc::from([]),
            Filter::Saved(graphs) => graphs.clone(),
        };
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
        let measure_label = format!("{} · {}", measurement.speaker, measurement.label());
        let preview_display = (self.online_requests
            && !saved_only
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

        div().size_full().flex().flex_col().child(header).child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(design.spacing.control_gap))
                .p(px(design.spacing.card_padding))
                .children(eq_actions)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .children(group_picker)
                        .children(columns_picker)
                        .children(preview_display)
                        .when(self.local_state.public_asset_directory().is_some(), |el| {
                            let text = if saved_only {
                                "All graphs"
                            } else {
                                "Saved images"
                            };
                            el.child(Self::plot_control_action(
                                "gallery-saved-filter",
                                Button::new("gallery-saved-filter", text)
                                    .size(ButtonSize::Sm)
                                    .variant(gpui_ui_kit::ButtonVariant::Secondary)
                                    .selected(saved_only),
                                text,
                                cx,
                                |app, _, cx| app.toggle_saved_gallery(cx),
                            ))
                        }),
                )
                .when(matches!(self.gallery.filter, Filter::CheckingSaved), |el| {
                    el.child(div().child("Checking saved images…"))
                })
                .when(loading, |el| el.child(Spinner::new()))
                .when(rows == 0 && !saved_only && !loading, |el| {
                    el.child(
                        div()
                            .id("gallery-no-public-plots")
                            .role(Role::Group)
                            .aria_label("No graphs available for this measurement.")
                            .text_color(theme.text_secondary)
                            .child("No graphs available for this measurement."),
                    )
                })
                .when(
                    matches!(&self.gallery.filter, Filter::Saved(graphs) if graphs.is_empty()),
                    |el| {
                        el.child(
                            div()
                                .id("gallery-no-saved-images")
                                .debug_selector(|| "gallery-no-saved-images".into())
                                .role(Role::Group)
                                .aria_label("No saved images for this measurement.")
                                .text_color(theme.text_secondary)
                                .child("No saved images for this measurement."),
                        )
                    },
                )
                .when(saved_only && !graphs.is_empty(), |el| {
                    let count = graphs.len();
                    let status = if count == 1 {
                        "1 saved image".into()
                    } else {
                        format!("{count} saved images")
                    };
                    el.child(
                        div()
                            .id("gallery-saved-count")
                            .role(Role::Status)
                            .aria_label(status.clone())
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(status),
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
                                                        saved_only
                                                            .then_some(measure_label.as_str()),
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

fn fitted_columns(choice: GalleryColumns, width: f32, gap: f32) -> usize {
    [4, 2, 1]
        .into_iter()
        .find(|&count| {
            count <= choice.count()
                && count as f32 * MIN_CARD_WIDTH + (count - 1) as f32 * gap <= width
        })
        .unwrap_or(1)
}

fn decode_preview(bytes: &[u8]) -> Result<Arc<RenderImage>, String> {
    let image = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    let mut pixels = if image.width().max(image.height()) > MAX_PREVIEW_PIXELS {
        image
            .resize(
                MAX_PREVIEW_PIXELS,
                MAX_PREVIEW_PIXELS,
                image::imageops::FilterType::Triangle,
            )
            .into_rgba8()
    } else {
        image.into_rgba8()
    };
    // GPUI's RenderImage stores BGRA pixels.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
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
            Ok(Preview::Surface(Arc::new(super::contour_surface_data(
                &grid, None,
            ))))
        }
        GraphRenderer::Contour | GraphRenderer::Sphere => {
            let grid = crate::api::contour_plot_data(payload)?;
            let colors = super::contour_views::ContourColors {
                palette: display.contour_palette,
                bands: display.contour_bands,
            };
            let rgba = super::contour_views::preview_raster(
                &grid,
                colors,
                graph.renderer == GraphRenderer::Sphere,
            )
            .ok_or("No measured contour")?;
            Ok(Preview::Ready {
                thumbnail: Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])),
                saved: None,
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

fn graph_card(
    index: usize,
    app: &WeakEntity<SpinoramaApp>,
    preview: Option<&Preview>,
    (width, height): (f32, f32),
    saved_label: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Stateful<Div> {
    let theme = cx.theme();
    let graph = &GRAPH_CATALOG[index];
    let entity = app.clone();
    let saved = match preview {
        Some(Preview::Ready {
            saved: Some(image), ..
        }) => Some(image.clone()),
        _ => None,
    };
    let graph_type = GraphGroup::for_graph(index).label();
    let availability = if saved.is_some() || saved_label.is_some() {
        "Saved image"
    } else {
        graph_type
    };
    let openable = saved_label.is_none() || saved.is_some();
    let label = saved_label.map(|measurement| format!("{} · {measurement}", graph.label));
    let open = move |window: &mut Window, cx: &mut App| {
        let _ = entity.update(cx, |app, cx| {
            if let Some((image, label)) = saved.as_ref().zip(label.as_ref()) {
                app.open_picture_viewer(image.clone(), label.clone(), true, window, cx);
            } else if openable {
                app.open_full_plot();
                let changed = app.select_speaker_graph(index);
                if changed || (app.online_requests && !app.pictures_only()) {
                    app.load_speaker_data(cx);
                }
                cx.notify();
            }
        });
    };
    let accessible = open.clone();
    let keyboard = open.clone();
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
        .map(|app| app.read(cx).gallery_graph_options(graph.picture_measurement()))
        .unwrap_or_default();
    let picture =
        match preview {
            Some(Preview::Plot(plot)) => picture.child(
                super::speaker_figure::plot_preview(plot, graph, live_options, width - 2., height, cx),
            ),
            Some(Preview::Surface(data)) => {
                let generation = app
                    .upgrade()
                    .map(|app| app.read(cx).gallery.generation)
                    .unwrap_or_default();
                let surface = window.use_keyed_state(
                    format!(
                        "gallery-surface-{generation}-{index}-{:?}-{}-{}-{}",
                        live_options.contour_palette,
                        live_options.contour_bands,
                        live_options.grid,
                        live_options.colorbar,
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
                            .show_grid(live_options.grid)
                            .show_colorbar(live_options.colorbar)
                            .camera_position(7.8, 45., 30.);
                        super::Surface3DElement::new((**data).clone(), config)
                    },
                );
                picture.child(surface.read(cx).clone())
            }
            Some(Preview::Ready { thumbnail, .. }) => picture.child(
                img(thumbnail.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            ),
            Some(Preview::Unavailable) => picture.child("Preview unavailable"),
            Some(Preview::Loading) | None => picture.child(Spinner::new()),
        };
    div()
        .id(("gallery-graph", index))
        .debug_selector(move || format!("gallery-graph-{index}"))
        .role(if openable { Role::Button } else { Role::Group })
        .aria_label(if saved_label.is_some() {
            format!("Saved image · {}", graph.label)
        } else {
            format!("Open {}", graph.label)
        })
        .w(px(width))
        .flex_shrink_0()
        .overflow_hidden()
        .border_1()
        .border_color(theme.border)
        .rounded_md()
        .bg(theme.surface)
        .hover(|el| el.bg(theme.surface_hover))
        .focus(|el| el.border_color(theme.focus_ring))
        .when(openable, |el| {
            el.tab_index(0)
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
        })
        .child(
            div()
                .px_3()
                .py_2()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(graph.label),
        )
        .child(
            div()
                .text_sm()
                .px_3()
                .pb_1()
                .truncate()
                .text_color(theme.text_secondary)
                .child(availability),
        )
        .child(picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};
    use sha2::{Digest, Sha256};

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"))
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }
    /// Opens a toolkit Select and picks an option by keyboard,
    /// stepping from the current selection (negative = up).
    fn pick_open(cx: &mut VisualTestContext, steps: i32) {
        let key = if steps < 0 { "up" } else { "down" };
        for _ in 0..steps.unsigned_abs() {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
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
            assert!((w - 1.5 * h).abs() <= 2., "preview at {width}: {w} × {h}");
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
    async fn saved_images_use_the_exact_measurement_and_keep_the_gallery_open(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let catalog = Catalog::parse(
            br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr","measurements":{
                "asr":{"origin":"ASR","plot_images":{"reference":["CEA2034","On Axis","SPL Horizontal"],"eq":[]}},
                "eac":{"origin":"ErinsAudioCorner","plot_images":{"reference":["CEA2034"],"eq":[]}}
            }}}"#,
        )
        .unwrap();
        let asr = catalog.default_measurement("KEF R3").unwrap();
        let eac = catalog
            .measurements("KEF R3")
            .find(|m| m.version == "eac")
            .unwrap();
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let cache_path = |measurement, graph| {
            cache.join(format!(
                "{:x}.asset",
                Sha256::digest(image_url(measurement, graph))
            ))
        };
        for path in [cache_path(&asr, "On Axis"), cache_path(&eac, "CEA2034")] {
            image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]))
                .save_with_format(path, image::ImageFormat::Png)
                .unwrap();
        }
        std::fs::write(
            cache_path(&asr, "SPL Horizontal"),
            b"RIFF\x00\x00\x00\x00WEBP",
        )
        .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(catalog);
            app.open_catalog_speaker("KEF R3", cx);
            app.open_gallery(cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "gallery-saved-filter");
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("1 saved image"));
            assert!(!tree.contains("Saved image · SPL Horizontal"));
        }
        click(&mut cx, "gallery-graph-2");
        assert!(cx.debug_bounds("picture-viewer-viewport").is_some());
        click(&mut cx, "picture-viewer-done");
        assert!(cx.debug_bounds("gallery-graph-2").is_some());
        assert!(cx.debug_bounds("gallery-graph-0").is_none());
        click(&mut cx, "gallery-saved-filter");
        assert!(cx.debug_bounds("gallery-graph-0").is_some());
        std::fs::remove_file(cache_path(&asr, "On Axis")).unwrap();
        click(&mut cx, "gallery-saved-filter");
        assert!(cx.debug_bounds("gallery-no-saved-images").is_some());
        assert!(cx.debug_bounds("gallery-graph-2").is_none());
    }

    #[gpui::test]
    async fn speaker_picker_marks_saved_images_for_the_exact_variant(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let catalog = Catalog::parse(br#"{"KEF R3":{"brand":"KEF","default_measurement":"asr","measurements":{
            "asr":{"origin":"ASR","plot_images":{"reference":["CEA2034","On Axis"],"eq":["CEA2034","On Axis"]}}
        }}}"#).unwrap();
        let reference = catalog.default_measurement("KEF R3").unwrap();
        let eq = catalog
            .measurements("KEF R3")
            .find(|m| m.version == "asr_eq")
            .unwrap();
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let cache_path = |measurement, graph| {
            cache.join(format!(
                "{:x}.asset",
                Sha256::digest(image_url(measurement, graph))
            ))
        };
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        for path in [
            cache_path(&reference, "On Axis"),
            cache_path(&eq, "CEA2034"),
        ] {
            picture
                .save_with_format(path, image::ImageFormat::Png)
                .unwrap();
        }
        std::fs::write(
            cache_path(&reference, "CEA2034"),
            b"RIFF\x00\x00\x00\x00WEBP",
        )
        .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(catalog);
            app.open_website_link(
                "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/CEA2034.html",
                cx,
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let assert_labels = |cx: &mut VisualTestContext, saved: &str, missing: &str| {
            if let Some(tree) = window
                .update(cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
            {
                assert!(tree.contains(&format!("Saved image · {saved}")), "{tree}");
                assert!(
                    !tree.contains(&format!("Saved image · {missing}")),
                    "{tree}"
                );
            }
        };
        click(&mut cx, "speaker-graph-picker-trigger");
        assert_labels(&mut cx, "On Axis", "CEA2034");
        pick_open(&mut cx, 1);
        assert!(cx.debug_bounds("speaker-picture-zoom").is_some());
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.picture_measurement(), "On Axis");
                app.open_website_link(
                    "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr_eq/On%20Axis.html",
                    cx,
                );
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "speaker-graph-picker-trigger");
        assert_labels(&mut cx, "CEA2034", "On Axis");
        pick_open(&mut cx, -1);
        assert!(cx.debug_bounds("speaker-picture-zoom").is_some());
    }

    #[gpui::test]
    async fn saved_gallery_columns_fit_the_window_and_open_the_exact_graph(
        cx: &mut TestAppContext,
    ) {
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
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        for graph in &GRAPH_CATALOG[..4] {
            let url = image_url(&measurement, graph.picture_measurement());
            image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]))
                .save_with_format(
                    cache.join(format!("{:x}.asset", Sha256::digest(url))),
                    image::ImageFormat::Png,
                )
                .unwrap();
        }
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
                assert!(matches!(
                    app.gallery.previews.get(&2),
                    Some(Preview::Ready { .. })
                ));
                assert_eq!(app.gallery.in_flight, [0, 0]);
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
}
