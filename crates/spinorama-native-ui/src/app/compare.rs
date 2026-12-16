use super::SpinoramaApp;
use super::catalogs::CatalogFreshness;
use super::contour_views::{self, ContourColors};
use super::directivity_controls;
use super::frequency_interaction::{
    FrequencyField, FrequencyInspection, chart_notes, has_chart_notes,
};
use super::navigation::{Page, matching_speakers};
use super::published_picture::plot_picture;
use super::saved_views::{SavedKind, SavedViews};
use super::text_input::with_software_keyboard;
use crate::catalog::{Catalog, MeasurementRef};
use crate::comparison::{
    self, Comparison, ComparisonChart, DIFFERENCE_GRAPH, PairedPictures, PairedPlot,
    PictureOptions, Presentation, Request,
};
use crate::links::{self, LinkAction};
use crate::preferences::{ComparisonView, PlotOverrides, SavedComparison};
use crate::render::{
    FrequencyCursor, frequency_domains, interactive_frequency_axis_height, legend::LegendLayout,
    plot_text::render_axis, primary_frequency_title, render_frequency_chart,
    render_generic_freq_chart, render_generic_polar, secondary_frequency_title,
};
use crate::types::{
    GraphDisplayOptions, GraphRenderer, LegendPosition, LoadState, PairedArrangement, PlotData,
    SplRangeOption, apply_display_options, graph_for_measurement, graph_for_name,
};
use crate::utils::ChartTheme;
use d3rs::axis::AxisConfig;
use d3rs::gpu3d::{Surface3DConfig, Surface3DElement, Surface3DState, SurfacePlotType};
use d3rs::scale::LinearScale;
use gpui::prelude::*;
use gpui::{
    AccessibleAction, AnyElement, App, Context, Div, ElementId, FontWeight, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PathBuilder, PinchEvent, RenderImage,
    Rgba, Role, ScrollDelta, ScrollHandle, ScrollWheelEvent, Stateful, Task, TouchPhase,
    WeakEntity, canvas, div, img, point, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::Select;
use gpui_ui_kit::theme::{ThemeExt, ThemeVariant};
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, Input, SelectOption, Spinner, SpinnerSize};
use std::cell::{RefCell, RefMut};
use std::sync::Arc;
use std::{collections::HashSet, rc::Rc};

// Keep the visible graph list & live options beside the comparison plot on desktop.
const COMPARE_CONTROLS_WIDTH: f32 = 236.0;
const COMPARE_PANE_GAP: f32 = 16.0;
const MIN_SIDE_PLOT_WIDTH: f32 = 520.0;
const COMPARE_CONTROL_ROW: f32 = 38.0;
const COMPARE_LABEL_ROW: f32 = 20.0;

pub(super) struct Compare {
    pub(super) selections: [Option<MeasurementRef>; 2],
    pub(super) graph: &'static str,
    load_task: Option<Task<()>>,
    result: Option<Result<Comparison, String>>,
    picture_dark: Option<bool>,
    pub(super) inspection: FrequencyInspection,
    pub(super) hidden: HashSet<String>,
    prepared: RefCell<Option<([GraphDisplayOptions; 2], ComparisonChart)>>,
    pub(super) surface_state: Rc<RefCell<Surface3DState>>,
    pub(super) surface_elements: RefCell<[Option<Surface3DElement>; 2]>,
    pub(super) presentation: Presentation,
    pub(super) difference_open: bool,
    pub(super) display: PlotOverrides,
    pub(super) side_display: [PlotOverrides; 2],
    layer_panel_open: bool,
    pub(super) saved: SavedViews,
    pub(super) saved_panel: bool,
    generation: u64,
    return_to: Page,
    copied: bool,
    link_error: Option<String>,
    picker: Option<Picker>,
    controls_open: bool,
    pub(super) expanded: bool,
    scroll: ScrollHandle,
    query: String,
    speaker_scroll: gpui::UniformListScrollHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Picker {
    Speaker(usize),
    Product,
    Origin(MeasurementTarget),
    Version(MeasurementTarget),
    Graph,
    Legend,
    Reference,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MeasurementTarget {
    Product,
    Compare(usize),
}

impl Compare {
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn curves_for_replay(&self) -> Option<&[crate::types::PlotData; 2]> {
        match self.result.as_ref()? {
            Ok(Comparison::Curves(curves)) => Some(curves),
            _ => None,
        }
    }

    /// Whether either compared measurement is licence-restricted.
    pub(super) fn displays_restricted(&self, catalog: &Catalog) -> bool {
        self.selections.iter().flatten().any(|measurement| {
            catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
        })
    }

    pub(super) fn new(cx: &mut Context<SpinoramaApp>) -> Self {
        Self {
            selections: [None, None],
            graph: comparison::GRAPHS[0],
            load_task: None,
            result: None,
            picture_dark: None,
            inspection: FrequencyInspection::new(cx),
            hidden: HashSet::new(),
            prepared: RefCell::new(None),
            surface_state: Rc::new(RefCell::new(Surface3DState::new(5.0, 45.0, 30.0))),
            surface_elements: RefCell::new([None, None]),
            presentation: Presentation::default(),
            difference_open: false,
            display: PlotOverrides::default(),
            side_display: Default::default(),
            layer_panel_open: false,
            saved: SavedViews::default(),
            saved_panel: false,
            generation: 0,
            return_to: Page::Browse,
            copied: false,
            link_error: None,
            picker: None,
            controls_open: false,
            expanded: false,
            scroll: ScrollHandle::new(),
            query: String::new(),
            speaker_scroll: Default::default(),
        }
    }
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn install_capture(
        &mut self,
        request: Request,
        result: Comparison,
        presentation: Presentation,
    ) {
        self.selections = request.measurements.map(Some);
        self.graph = request.graph;
        self.inspection.set_cursor(1000.0);
        self.presentation = presentation;
        self.result = Some(Ok(result));
    }

    pub(super) fn request(&self) -> Option<Request> {
        let [left, right] = &self.selections;
        Some(Request {
            measurements: [left.clone()?, right.clone()?],
            graph: self.graph,
        })
    }

    pub(super) fn invalidate_prepared(&self) {
        self.prepared.borrow_mut().take();
    }

    pub(super) fn clear_result(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.load_task = None;
        self.result = None;
        self.inspection.reset_view();
        self.hidden.clear();
        self.prepared.get_mut().take();
        self.surface_elements.get_mut().fill(None);
        self.difference_open = false;
        self.copied = false;
        self.link_error = None;
    }

    fn needs_load(&self) -> bool {
        self.load_task.is_none() && self.result.is_none()
    }

    pub(super) fn back(&self) -> Page {
        self.return_to
    }

    pub(super) fn uses_paired_charts(&self) -> bool {
        self.presentation == Presentation::Paired && !self.difference_open
    }

    pub(super) fn toggle(&mut self, picker: Picker, open: bool) {
        if open {
            self.picker = Some(picker);
            self.query.clear();
            if matches!(
                picker,
                Picker::Speaker(_) | Picker::Product | Picker::Reference
            ) {
                self.speaker_scroll = Default::default();
            }
        } else if self.picker == Some(picker) {
            self.picker = None;
        }
    }
}

impl SpinoramaApp {
    fn compare_controls_beside_plot(&self) -> bool {
        !self.compare.expanded
            && self.compare.selections.iter().all(Option::is_some)
            && self.content_width >= COMPARE_CONTROLS_WIDTH + COMPARE_PANE_GAP + MIN_SIDE_PLOT_WIDTH
            && self.content_height >= 428.0
    }

    fn comparison_plot_width(&self) -> f32 {
        if self.compare_controls_beside_plot() {
            self.content_width - COMPARE_CONTROLS_WIDTH - COMPARE_PANE_GAP
        } else {
            self.content_width
        }
    }

    pub(super) fn comparison_interactive(&self) -> bool {
        self.page == Page::Compare
            && !self.compare.saved_panel
            && self.compare.picker.is_none()
            && matches!(self.compare.result, Some(Ok(Comparison::Curves(_))))
    }

    pub(super) fn comparison_display_available(&self) -> bool {
        !self.compare.saved_panel
            && (self.comparison_interactive() || self.comparison_has_paired_pictures())
    }

    pub(super) fn comparison_has_paired_pictures(&self) -> bool {
        matches!(
            self.compare.result,
            Some(Ok(Comparison::Pair(_) | Comparison::PairedData(_)))
        )
    }

    pub(super) fn comparison_curve_list(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let Some(Ok(Comparison::Curves(curves))) = &self.compare.result else {
            return None;
        };
        let def = graph_for_measurement(self.compare.graph)?;
        let chart = self.prepared_comparison(curves, def, self.comparison_options());
        let plot = if self.compare.difference_open {
            chart
                .difference()
                .map_or(&chart.overlay, |delta| &delta.plot)
        } else {
            &chart.overlay
        };
        Some(self.render_plot_curve_list(
            plot,
            |name| comparison_curve_label(name, crate::types::LegendLabels::Full),
            &self.compare.hidden,
            |app| &mut app.compare.hidden,
            cx,
        ))
    }

    fn prepared_comparison(
        &self,
        plots: &[PlotData; 2],
        def: &crate::types::GraphDef,
        options: GraphDisplayOptions,
    ) -> RefMut<'_, ComparisonChart> {
        let options = self
            .compare
            .side_display
            .map(|side| side.apply(options.without_paired_arrangement()));
        let mut cache = self.compare.prepared.borrow_mut();
        if cache.as_ref().is_some_and(|(cached, _)| *cached != options) {
            *cache = None;
        }
        RefMut::map(cache, |cache| {
            &mut cache
                .get_or_insert_with(|| (options, ComparisonChart::with_layers(plots, def, options)))
                .1
        })
    }

    pub(super) fn set_comparison_expanded(&mut self, expanded: bool) {
        self.compare.expanded = expanded;
        self.compare.saved_panel = false;
        self.close_display_panel();
        self.compare.picker = None;
        self.compare.inspection.set_notes_open(false);
    }

    pub(super) fn comparison_options(&self) -> GraphDisplayOptions {
        self.compare
            .display
            .apply(self.comparison_defaults(self.compare.graph))
    }

    pub(super) fn comparison_defaults(&self, graph: &str) -> GraphDisplayOptions {
        let preferences = self.local_state.values();
        let base = if preferences.graph_options.is_some() {
            self.graph_options
        } else {
            GraphDisplayOptions {
                trend: false,
                zones: false,
                annotations: false,
                ..self.graph_options
            }
        };
        preferences
            .plot_families
            .get(&Self::graph_plot_family(graph))
            .copied()
            .unwrap_or_default()
            .apply(base)
    }

    pub(super) fn save_comparison_display(
        &mut self,
        family: crate::preferences::PlotFamily,
        edit: PlotOverrides,
    ) {
        let defaults = self.graph_options;
        self.update_plot_preferences(move |preferences| {
            let before = preferences
                .plot_families
                .get(&family)
                .copied()
                .unwrap_or_default();
            let base = preferences.graph_options.unwrap_or(defaults);
            let options = edit.apply(before.apply(base));
            let overrides =
                PlotOverrides::between(base, options).keep_explicit_layers(before, edit);
            preferences.plot_families.insert(family, overrides);
            Ok(())
        });
    }

    pub(super) fn comparison_layers(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !matches!(self.compare.result, Some(Ok(Comparison::Curves(_)))) {
            return None;
        }
        let base = self.comparison_options();
        let open = self.compare.layer_panel_open;
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap_2()
                .child(
                    div().flex().child(Self::plot_control_action(
                        "compare-speaker-overlays",
                        Button::new("compare-speaker-overlays", "Speaker overlays")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Secondary)
                            .expanded(open),
                        "Speaker A and B overlays",
                        cx,
                        |app, _, cx| {
                            app.compare.layer_panel_open = !app.compare.layer_panel_open;
                            cx.notify();
                        },
                    )),
                )
                .when(open, |el| {
                    el.child(
                        div().flex().flex_wrap().gap_3().children(
                            self.compare
                                .side_display
                                .iter()
                                .enumerate()
                                .map(|(side, display)| {
                                    let display = display.apply(base);
                                    let label = ["Speaker A", "Speaker B"][side];
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(label),
                                        )
                                        .children(
                                            [
                                                ("Trend", display.trend),
                                                ("Zones", display.zones),
                                                ("Annotations", display.annotations),
                                            ]
                                            .into_iter()
                                            .enumerate()
                                            .map(
                                                |(layer, (name, selected))| {
                                                    Self::plot_toggle(
                                                        format!(
                                                            "compare-side-{side}-layer-{layer}"
                                                        ),
                                                        name,
                                                        selected,
                                                        cx,
                                                        move |app, value, _| {
                                                            let base = app.comparison_options();
                                                            let mut options =
                                                                app.compare.side_display[side]
                                                                    .apply(base);
                                                            match layer {
                                                                0 => options.trend = value,
                                                                1 => options.zones = value,
                                                                _ => options.annotations = value,
                                                            }
                                                            app.compare.side_display[side] =
                                                                PlotOverrides::between(
                                                                    base, options,
                                                                );
                                                        },
                                                    )
                                                },
                                            ),
                                        )
                                }),
                        ),
                    )
                }),
        )
    }

    pub(super) fn comparison_phase_controls(&self) -> crate::types::trace::PhaseControls {
        match &self.compare.result {
            Some(Ok(Comparison::Curves(curves))) => {
                crate::types::trace::PhaseControls::for_plots(curves.iter())
            }
            _ => crate::types::trace::PhaseControls::default(),
        }
    }

    pub(super) fn comparison_has_legend_aliases(&self) -> bool {
        let Some(Ok(Comparison::Curves(curves))) = &self.compare.result else {
            return false;
        };
        curves.iter().flat_map(|plot| &plot.traces).any(|trace| {
            trace.visible && trace.show_legend && crate::types::LegendLabels::has_alias(&trace.name)
        })
    }

    pub(super) fn invalidate_comparison_display(&mut self) {
        self.compare.invalidate_prepared();
        if matches!(
            &self.compare.result,
            Some(Ok(Comparison::Overlay(_) | Comparison::Pair(_)))
        ) {
            self.compare.clear_result();
        }
    }

    fn edit_comparison_display(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut GraphDisplayOptions),
    ) {
        let defaults = self.comparison_defaults(self.compare.graph);
        let mut options = self.compare.display.apply(defaults);
        edit(&mut options);
        self.set_comparison_display(PlotOverrides::between(defaults, options), cx);
    }

    pub(super) fn set_comparison_display(
        &mut self,
        display: PlotOverrides,
        cx: &mut Context<Self>,
    ) {
        let previous = self.comparison_options();
        self.compare.display = display;
        self.compare.invalidate_prepared();
        let current = self.comparison_options();
        if previous.group_delay != current.group_delay {
            self.compare.inspection.set_notes_open(false);
            self.compare.difference_open = false;
        }
        if previous.without_paired_arrangement() != current.without_paired_arrangement()
            && matches!(
                &self.compare.result,
                Some(Ok(Comparison::Overlay(_) | Comparison::Pair(_)))
            )
        {
            self.load_comparison(cx);
        }
    }

    pub(super) fn current_catalog_measurement(&self, catalog: &Catalog) -> Option<MeasurementRef> {
        let speaker = self.selected_speaker.as_deref()?;
        match self.selected_version.as_deref() {
            Some(version) => catalog
                .measurements(speaker)
                .find(|entry| entry.version == version),
            None => catalog.default_measurement(speaker),
        }
    }

    pub(super) fn compare_current_speaker(&mut self, cx: &mut Context<Self>) {
        self.compare.selections[0] = self
            .browse_catalog()
            .and_then(|catalog| self.current_catalog_measurement(catalog));
        self.compare.clear_result();
        self.open_explore(Page::Compare, cx);
    }

    pub(super) fn open_explore(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.record_history();
        }
        if page == Page::Similar {
            if self.page != Page::Similar {
                self.similar.back = self.page;
            }
            if matches!(self.page, Page::Speaker | Page::SpeakerInfo)
                && let Some(name) = self.selected_speaker.clone()
            {
                self.similar.select_reference(name);
            }
            if let Some(catalog) = &self.catalog {
                self.similar.seed_reference(catalog);
            }
        } else if page == Page::Compare && self.page != Page::Compare {
            self.compare.return_to = self.page;
        } else if page == Page::Ranking && self.page != Page::Ranking {
            self.analysis.ranking_back = if self.page == Page::Browse {
                Page::Browse
            } else {
                Page::Explore
            };
        } else if page == Page::Statistics && self.page != Page::Statistics {
            self.analysis.statistics_back = if self.page == Page::Saved {
                Page::Saved
            } else {
                Page::Explore
            };
        }
        if self.page != page {
            self.close_display_panel();
        }
        self.page = page;
        self.compare.picker = None;
        self.load_catalog(cx);
        if page == Page::Compare && self.compare.needs_load() {
            self.load_comparison(cx);
        }
        cx.notify();
    }

    pub(super) fn close_comparison_picker(&mut self) -> bool {
        self.compare.picker.take().is_some()
    }

    pub(super) fn install_speaker_catalog(
        &mut self,
        catalog: Catalog,
        from_cache: bool,
        cx: &mut Context<Self>,
    ) {
        if self.compare.selections[0].is_none() {
            self.compare.selections[0] = self.current_catalog_measurement(&catalog);
        }
        if self.page == Page::Similar {
            self.similar.seed_reference(&catalog);
        }
        self.catalog_source_count = Some(catalog.names().count());
        self.catalog = Some(catalog);
        self.browse.invalidate_rows();
        self.catalog_load = LoadState::Loaded;
        self.catalog_freshness = CatalogFreshness::from_cache(from_cache);
        self.refresh_statistics_from_catalog();
        if self.page == Page::Compare
            && self.compare.request().is_some()
            && self.compare.needs_load()
        {
            self.load_comparison(cx);
        }
    }

    pub(super) fn load_comparison(&mut self, cx: &mut Context<Self>) {
        self.compare.clear_result();
        if self.page == Page::Compare {
            self.close_display_panel();
        }
        let Some(request) = self.compare.request() else {
            cx.notify();
            return;
        };
        let generation = self.compare.generation;
        let assets = self.public_assets();
        let mut options = self.comparison_options().without_paired_arrangement();
        let plot_width = self.comparison_plot_width();
        options.legend_position =
            LegendLayout::position_at_width(options.legend_position, plot_width);
        let pictures = PictureOptions {
            display: options,
            dark: cx.theme().variant == ThemeVariant::Dark,
            wide: plot_width > 760.0,
            fit_cell: false,
            static_images: request.static_images(self.catalog.as_ref()),
            public_figures: request
                .measurements
                .each_ref()
                .map(|m| self.has_public_figure_source(m)),
            presentation: self.compare.presentation,
        };
        self.compare.picture_dark = Some(pictures.dark);
        let task = self.data_task(async move { request.load(&assets, pictures).await }, cx);
        self.compare.load_task = Some(cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let result = task.await;
            let _ = app.update(cx, |app, cx| {
                if app.compare.generation == generation {
                    app.finish_comparison_load(result, cx);
                }
            });
        }));
        cx.notify();
    }

    fn finish_comparison_load(
        &mut self,
        result: Result<Comparison, String>,
        cx: &mut Context<Self>,
    ) {
        if self.compare.difference_open {
            let prepared = if let Ok(Comparison::Curves(curves)) = &result
                && let Some(def) = graph_for_measurement(self.compare.graph)
            {
                let options = self.comparison_options();
                let options = self.compare.side_display.map(|side| side.apply(options));
                Some((options, ComparisonChart::with_layers(curves, def, options)))
            } else {
                None
            };
            self.compare.difference_open = prepared
                .as_ref()
                .is_some_and(|(_, chart)| chart.difference().is_some());
            *self.compare.prepared.get_mut() = prepared;
        }
        self.compare.load_task = None;
        self.compare.result = Some(result);
        cx.notify();
    }

    fn paste_comparison(&mut self, cx: &mut Context<Self>) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        match Request::from_website_link(&text, catalog) {
            Ok((request, presentation)) => {
                self.open_comparison_request(request, presentation, None, cx);
            }
            Err(error) => {
                self.compare.link_error = Some(error);
                cx.notify();
            }
        }
    }

    fn open_comparison_request(
        &mut self,
        request: Request,
        presentation: Presentation,
        saved: Option<&SavedComparison>,
        cx: &mut Context<Self>,
    ) {
        self.compare.selections = request.measurements.map(Some);
        self.compare.graph = request.graph;
        self.compare.display = saved.map_or_else(PlotOverrides::default, |saved| {
            PlotOverrides::between(self.comparison_defaults(request.graph), saved.options)
        });
        self.compare.presentation = presentation;
        self.show_comparison(saved.and_then(|saved| saved.view.as_ref()), cx);
    }

    pub(super) fn open_comparison_link(
        &mut self,
        url: &reqwest::Url,
        back: Page,
        session: Option<&super::session::ComparisonSession>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let catalog = self
            .catalog
            .as_ref()
            .ok_or("The speaker catalog is unavailable.")?;
        let selection = comparison::link_selection(url, catalog)?;
        self.page = Page::Compare;
        if back != Page::Compare {
            self.compare.return_to = back;
        }
        self.compare.selections = selection.measurements;
        self.compare.graph = selection.graph;
        self.compare.display = session.map_or_else(PlotOverrides::default, |view| {
            view.display.unwrap_or_else(|| {
                PlotOverrides::between(
                    self.comparison_defaults(selection.graph),
                    view.saved.options,
                )
            })
        });
        self.compare.presentation =
            session.map_or(selection.presentation, |view| view.saved.presentation);
        self.show_comparison(session.map(|session| &session.view), cx);
        Ok(())
    }

    fn show_comparison(&mut self, view: Option<&ComparisonView>, cx: &mut Context<Self>) {
        self.compare.side_display = view.map_or_else(Default::default, |view| view.side_display);
        self.compare.controls_open = false;
        self.set_comparison_expanded(view.is_some_and(|view| view.expanded));
        self.compare.scroll.set_offset(point(px(0.0), px(0.0)));
        self.compare.saved.name = None;
        self.load_comparison(cx);
        if let Some(view) = view {
            self.compare.difference_open = view.difference_open;
            self.compare.inspection.restore(view.inspection);
            self.compare.hidden.extend(view.hidden.iter().cloned());
        }
    }

    pub(super) fn open_measurement_comparison(&mut self, request: Request, cx: &mut Context<Self>) {
        self.record_history();
        self.compare.return_to = self.page;
        self.page = Page::Compare;
        self.open_comparison_request(request, Presentation::default(), None, cx);
    }

    pub(super) fn comparison_view(&self) -> ComparisonView {
        ComparisonView {
            expanded: self.compare.expanded,
            difference_open: self.compare.difference_open,
            inspection: self.compare.inspection.session(),
            hidden: self.compare.hidden.iter().cloned().collect(),
            side_display: self.compare.side_display,
        }
    }

    pub(super) fn comparison_snapshot(
        &self,
        view: Option<ComparisonView>,
    ) -> Option<SavedComparison> {
        let request = self.compare.request()?;
        Some(SavedComparison {
            link: request.website_link(self.compare.presentation),
            options: self.comparison_options(),
            presentation: self.compare.presentation,
            view,
        })
    }

    pub(super) fn reopen_comparison(
        &mut self,
        saved: &SavedComparison,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let catalog = self
            .catalog
            .as_ref()
            .ok_or("The speaker catalog is unavailable.")?;
        let (request, _) = Request::from_website_link(&saved.link, catalog)?;
        if self.page != Page::Compare {
            self.compare.return_to = self.page;
            self.page = Page::Compare;
        }
        self.open_comparison_request(request, saved.presentation, Some(saved), cx);
        Ok(())
    }

    pub(super) fn render_explore(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let statistics_expanded =
            self.page == Page::Statistics && self.analysis.statistics_expanded;
        let compare_expanded = self.page == Page::Compare && self.compare.expanded;
        let compare_beside = self.page == Page::Compare && self.compare_controls_beside_plot();
        let compare_values =
            compare_expanded && self.frequency_values_open() && !self.chart_notes_open();
        let scroll = div()
            .id(if compare_expanded {
                "compare-expanded-scroll"
            } else if statistics_expanded {
                "statistics-expanded-scroll"
            } else if self.page == Page::RankingMeasurements {
                "ranking-measurements-scroll"
            } else if self.page == Page::Similar {
                "similar-scroll"
            } else {
                "explore-scroll"
            })
            .flex_1()
            .min_h_0()
            .when(
                self.page != Page::Ranking
                    && !compare_beside
                    && !compare_values
                    && !(self.page == Page::Statistics && self.analysis.statistics_results_open()),
                |el| el.overflow_y_scroll(),
            )
            .when(compare_values, |el| el.flex().flex_col().overflow_hidden())
            .when(
                self.page == Page::Compare && !compare_beside && !compare_expanded,
                |el| el.track_scroll(&self.compare.scroll),
            )
            .p(px(design.spacing.card_padding));
        let scroll = match &self.catalog_load {
            LoadState::Loaded if self.page == Page::Similar => self.render_similar(scroll, cx),
            LoadState::Loaded => scroll.child(match self.page {
                Page::Ranking => self.render_ranking(cx),
                Page::RankingMeasurements => self.render_ranked_measurements(cx),
                Page::Statistics => self.render_statistics(cx),
                _ => self.render_compare(cx),
            }),
            LoadState::Error(error) => scroll.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child("Could not load the speaker catalog.")
                    .child(div().text_color(theme.text_secondary).child(error.clone()))
                    .when(self.online_requests, |el| {
                        el.child(Self::catalog_refresh_button(
                            "compare-catalog-retry",
                            "Retry",
                            cx,
                        ))
                    }),
            ),
            _ => scroll.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Spinner::new().size(SpinnerSize::Sm))
                    .child("Loading speakers…"),
            ),
        };
        let ranking = self.page == Page::Ranking;
        let header = if ranking {
            let state = &self.analysis.ranking;
            self.list_header(
                super::navigation::SpeakerList::Ranking,
                state.search.active_filters(),
                self.catalog.is_some(),
                state.panel,
                cx,
            )
            .into_any_element()
        } else {
            self.render_navigation(cx).into_any_element()
        };
        let menu = self
            .analysis
            .ranking
            .panel
            .filter(|_| ranking)
            .map(|panel| {
                let card = self.list_panel_card(
                    super::navigation::SpeakerList::Ranking,
                    panel,
                    Some((self.content_height - 80.).max(120.)),
                    cx,
                );
                self.list_menu_overlay(card, cx)
            });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(header)
            .when(
                self.catalog.is_some() && !statistics_expanded && !compare_expanded,
                |el| {
                    el.children(
                        self.catalog_notice(self.catalog_freshness, "speaker catalog", cx)
                            .map(|notice| notice.px_3().py_1()),
                    )
                },
            )
            .child(scroll)
            .children(menu)
            .children(self.render_display_panel(cx))
    }

    fn set_comparison_graph(&mut self, graph: &'static str, cx: &mut Context<Self>) {
        self.compare.picker = None;
        if self.compare.graph != graph {
            self.record_history();
            let prev_family = Self::graph_plot_family(self.compare.graph);
            let next_family = Self::graph_plot_family(graph);
            self.compare.graph = graph;
            if prev_family != next_family {
                self.compare.display = PlotOverrides::default();
            }
            self.load_comparison(cx);
        } else {
            cx.notify();
        }
    }

    fn render_comparison_measurements_bar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let phone = super::use_phone_display(self.content_width);
        let side_by_side = self.content_width >= 860.0;
        let swap = Self::plot_control_action(
            "compare-swap",
            Button::new("compare-swap-button", "⇄ Swap")
                .variant(ButtonVariant::Outline)
                .size(if phone { ButtonSize::Xs } else { ButtonSize::Sm })
                .disabled(self.compare.request().is_none()),
            "Swap measurements A and B",
            cx,
            |app, _, cx| app.swap_comparison(cx),
        );
        div()
            .id("compare-measurements-bar")
            .w_full()
            .when(phone, |el| el.p_1().gap_1())
            .when(!phone, |el| el.p_2().gap_2())
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .flex()
            .when(side_by_side, |el| el.items_center())
            .when(!side_by_side, |el| el.flex_col())
            .child(div().flex_1().min_w_0().child(self.compare_path_row(0, cx)))
            .when(side_by_side, |el| el.child(div().flex_none().child(swap)))
            .child(div().flex_1().min_w_0().child(self.compare_path_row(1, cx)))
    }

    fn render_comparison_graph_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let current = self.compare.graph;
        let normalized = comparison::is_normalized(current);
        let can_normalize = comparison::graph_entry(current)
            .and_then(|entry| entry.normalized)
            .is_some();
        let mut list = div()
            .id("compare-graph-list")
            .debug_selector(|| "compare-graph-list".into())
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_secondary)
                            .child("GRAPH"),
                    )
                    .when(can_normalize, |el| {
                        el.child(Self::plot_toggle(
                            "compare-normalized",
                            "Normalized",
                            normalized,
                            cx,
                            |app, checked, cx| {
                                let target = comparison::with_normalized(app.compare.graph, checked);
                                app.set_comparison_graph(target, cx);
                            },
                        ))
                    }),
            );
        for group in comparison::GraphGroup::ALL {
            let entries = comparison::GRAPH_ENTRIES
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.group == group);
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(group.label()),
                    )
                    .children(entries.map(|(index, entry)| {
                        let selected = entry.matches(current);
                        let target = entry.resolve(normalized);
                        let is_image_only = !comparison::supports_overlay(target)
                            && !graph_for_name(target).is_some_and(|def| {
                                matches!(
                                    def.renderer,
                                    GraphRenderer::Contour
                                        | GraphRenderer::Surface3d
                                        | GraphRenderer::Sphere
                                        | GraphRenderer::PolarChart
                                )
                            });
                        div()
                            .id(("compare-graph-item", index))
                            .debug_selector(move || format!("compare-graph-item-{index}"))
                            .role(Role::Button)
                            .aria_label(target)
                            .aria_selected(selected)
                            .tab_index(0)
                            .w_full()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .text_sm()
                            .when(selected, |el| {
                                el.bg(theme.accent_muted)
                                    .text_color(theme.accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!selected, |el| {
                                el.text_color(theme.text_primary)
                                    .hover(|el| el.bg(theme.surface_hover))
                            })
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.set_comparison_graph(target, cx);
                            }))
                            .child(div().min_w_0().truncate().child(entry.label))
                            .when(is_image_only, |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Img"),
                                )
                            })
                    })),
            );
        }
        list
    }

    fn render_comparison_graph_pills(&self, cx: &mut Context<Self>) -> Div {
        let current = self.compare.graph;
        let normalized = comparison::is_normalized(current);
        let can_normalize = comparison::graph_entry(current)
            .and_then(|entry| entry.normalized)
            .is_some();
        let side_by_side = self.content_width >= 860.0;
        let phone = super::use_phone_display(self.content_width);
        let swap = (!side_by_side).then(|| {
            Self::plot_control_action(
                "compare-swap",
                Button::new("compare-swap-button", "⇄")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .disabled(self.compare.request().is_none()),
                "Swap measurements A and B",
                cx,
                |app, _, cx| app.swap_comparison(cx),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id("compare-graph-pills")
                    .debug_selector(|| "compare-graph-pills".into())
                    .w_full()
                    .overflow_x_scroll()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(
                        comparison::GRAPH_ENTRIES
                            .iter()
                            .enumerate()
                            .map(|(index, entry)| {
                                let selected = entry.matches(current);
                                let target = entry.resolve(normalized);
                                Self::plot_control_action(
                                    format!("compare-graph-pill-{index}"),
                                    Button::new(
                                        ("compare-graph-pill", index),
                                        entry.short_label,
                                    )
                                    .size(ButtonSize::Xs)
                                    .variant(if selected {
                                        ButtonVariant::Primary
                                    } else {
                                        ButtonVariant::Secondary
                                    })
                                    .selected(selected),
                                    target,
                                    cx,
                                    move |app, _, cx| app.set_comparison_graph(target, cx),
                                )
                                .aria_selected(selected)
                                .flex_none()
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .when(!phone, |el| {
                        el.child(
                            div()
                                .flex_1()
                                .min_w(px(140.0))
                                .max_w(px(240.0))
                                .child(self.graph_select(cx)),
                        )
                    })
                    .when(can_normalize, |el| {
                        el.child(Self::plot_toggle(
                            "compare-normalized",
                            if phone { "Norm" } else { "Normalized" },
                            normalized,
                            cx,
                            |app, checked, cx| {
                                let target = comparison::with_normalized(app.compare.graph, checked);
                                app.set_comparison_graph(target, cx);
                            },
                        ))
                    })
                    .children(swap)
                    .child(self.compare_edit_button(self.compare.controls_open, cx))
                    .child(self.compare_link_button(true, cx))
                    .child(self.open_saved_comparisons_button(cx)),
            )
    }

    fn render_comparison_options_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let options = self.comparison_options();
        let phase = self.comparison_phase_controls();
        let group_delay = phase.group_delay && options.group_delay;
        div()
            .id("compare-options-panel")
            .flex()
            .flex_wrap()
            .items_center()
            .rounded(px(8.))
            .bg(theme.muted)
            .p_2()
            .gap_2()
            .children(
                [
                    ("compare-trend", "Trend lines", options.trend),
                    ("compare-zones", "Recommended zones", options.zones),
                    ("compare-annotations", "Annotations", options.annotations),
                ]
                .map(|(id, label, selected)| {
                    Self::plot_toggle(id, label, selected, cx, move |app, checked, cx| {
                        app.edit_comparison_display(cx, |options| match id {
                            "compare-trend" => options.trend = checked,
                            "compare-zones" => options.zones = checked,
                            _ => options.annotations = checked,
                        });
                    })
                }),
            )
            .when(phase.show, |el| {
                let toggles = [
                    (
                        "compare-group-delay",
                        "Group delay",
                        options.group_delay,
                        phase.group_delay,
                    ),
                    ("compare-phase", "Phase", options.phase, !group_delay),
                    (
                        "compare-phase-wrap",
                        "Wrap phase",
                        options.phase_wrap,
                        !group_delay && options.phase && phase.wrap,
                    ),
                    (
                        "compare-phase-delay",
                        "Remove estimated delay",
                        options.phase_remove_delay,
                        (group_delay || options.phase) && phase.remove_delay,
                    ),
                ];
                el.children(
                    toggles
                        .into_iter()
                        .filter(|&(_, _, _, supported)| supported)
                        .map(|(id, label, active, _)| {
                            Self::plot_control_action(
                                id,
                                Button::new(id, label)
                                    .size(ButtonSize::Xs)
                                    .variant(if active {
                                        ButtonVariant::Primary
                                    } else {
                                        ButtonVariant::Secondary
                                    }),
                                format!("{label}, {}", if active { "on" } else { "off" }),
                                cx,
                                move |app, _, cx| {
                                    app.edit_comparison_display(cx, |options| match id {
                                        "compare-group-delay" => options.group_delay = !active,
                                        "compare-phase" => options.phase = !active,
                                        "compare-phase-wrap" => options.phase_wrap = !active,
                                        _ => options.phase_remove_delay = !active,
                                    });
                                },
                            )
                        }),
                )
            })
            .when(comparison::supports_overlay(self.compare.graph), |el| {
                el.child(
                    div()
                        .w(px(188.0))
                        .child(self.compare_legend_select(options, cx)),
                )
            })
            .when(self.compare.display != PlotOverrides::default(), |el| {
                el.child(Self::plot_control_action(
                    "compare-reset-display",
                    Button::new(
                        "compare-reset-display",
                        self.tr(crate::strings::Text::ResetDisplay),
                    )
                    .size(ButtonSize::Xs),
                    "Reset display",
                    cx,
                    |app, _, cx| {
                        app.set_comparison_display(PlotOverrides::default(), cx);
                    },
                ))
            })
    }

    fn render_compare(&mut self, cx: &mut Context<Self>) -> Div {
        if self.compare.saved_panel {
            return div().child(self.render_saved_views(SavedKind::Comparison, cx));
        }
        let theme = cx.theme();
        if self.compare.load_task.is_none()
            && self
                .compare
                .picture_dark
                .is_some_and(|dark| dark != (theme.variant == ThemeVariant::Dark))
            && self.compare.request().is_some()
            && !matches!(self.compare.result, Some(Ok(Comparison::Curves(_))))
        {
            self.load_comparison(cx);
        }
        if self.compare.expanded {
            return self
                .render_comparison_result(cx)
                .text_color(theme.text_secondary);
        }
        let beside = self.compare_controls_beside_plot();
        let complete = self.compare.request().is_some();
        let measurements_bar = self.render_comparison_measurements_bar(cx);
        let chart = div()
            .text_color(theme.text_secondary)
            .child(self.render_comparison_result(cx));
        let paste = Self::plot_control_action(
            "compare-paste-link",
            Button::new(
                "compare-paste-link",
                self.tr(crate::strings::Text::PasteLink),
            )
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Secondary),
            "Paste link",
            cx,
            |app, _, cx| app.paste_comparison(cx),
        );
        if beside {
            let sidebar = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.render_comparison_graph_list(cx))
                .child(
                    div()
                        .border_t_1()
                        .border_color(theme.border)
                        .pt_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .child("OPTIONS"),
                        )
                        .child(self.render_comparison_options_panel(cx)),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(theme.border)
                        .pt_2()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(self.compare_link_button(true, cx))
                        .child(paste)
                        .child(self.open_saved_comparisons_button(cx)),
                )
                .when_some(self.compare.link_error.clone(), |el, error| {
                    el.child(div().text_sm().text_color(theme.text_secondary).child(error))
                });
            return div()
                .size_full()
                .flex()
                .flex_col()
                .gap_2()
                .child(measurements_bar)
                .child(div().flex_1().min_h_0().child(self.comparison_panes(
                    sidebar, chart, cx,
                )));
        }
        // Narrow / mobile / incomplete: keep A/B bar, visible graph pills, and live chart together.
        // Toggling "Options" expands options inline WITHOUT hiding the comparison chart.
        let phone = super::use_phone_display(self.content_width);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(measurements_bar)
            .child(self.render_comparison_graph_pills(cx))
            .when(self.compare.controls_open || !complete, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .when(phone, |col| {
                            col.child(div().max_w(px(320.0)).child(self.graph_select(cx)))
                        })
                        .child(self.render_comparison_options_panel(cx))
                        .child(div().flex().flex_wrap().gap_2().child(paste)),
                )
            })
            .when_some(self.compare.link_error.clone(), |el, error| {
                el.child(div().text_sm().text_color(theme.text_secondary).child(error))
            })
            .child(chart)
    }

    fn comparison_panes(&self, controls: Div, chart: Div, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        div()
            .size_full()
            .flex()
            .gap(px(COMPARE_PANE_GAP))
            .child(
                div()
                    .id("compare-controls-pane")
                    .debug_selector(|| "compare-controls-pane".into())
                    .w(px(COMPARE_CONTROLS_WIDTH))
                    .flex_none()
                    .min_h_0()
                    .border_r_1()
                    .border_color(theme.border)
                    .pr_3()
                    .overflow_y_scroll()
                    .child(controls),
            )
            .child(
                div()
                    .id("compare-plot-pane")
                    .debug_selector(|| "compare-plot-pane".into())
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.compare.scroll)
                    .child(chart),
            )
    }

    fn swap_comparison(&mut self, cx: &mut Context<Self>) {
        if self.compare.request().is_none() {
            return;
        }
        self.compare.selections.swap(0, 1);
        self.compare.copied = false;
        if let Some(Ok(Comparison::Curves(curves))) = &mut self.compare.result {
            curves.swap(0, 1);
            self.compare.prepared.get_mut().take();
            self.compare.inspection.clear_plot_fields();
            self.compare.hidden = self
                .compare
                .hidden
                .drain()
                .map(|name| {
                    if let Some(trace) = name.strip_prefix("A · ") {
                        format!("B · {trace}")
                    } else if let Some(trace) = name.strip_prefix("B · ") {
                        format!("A · {trace}")
                    } else {
                        name
                    }
                })
                .collect();
            cx.notify();
        } else {
            self.load_comparison(cx);
        }
    }

    fn open_saved_comparisons_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        Self::plot_control(
            "compare-open-saved",
            Button::new("compare-open-saved-button", "Saved").size(ButtonSize::Sm),
            "Saved comparisons",
            cx,
            |app| {
                app.compare.saved_panel = true;
                app.compare.saved.open = true;
                app.compare.picker = None;
            },
        )
    }

    fn compare_edit_button(&self, editing: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if editing {
            "Hide options"
        } else {
            "Options"
        };
        Self::plot_control(
            "compare-edit",
            Button::new("compare-edit", label)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary)
                .selected(editing),
            label,
            cx,
            |app| {
                app.compare.controls_open = !app.compare.controls_open;
                app.compare.picker = None;
                app.compare.inspection.clear_plot_fields();
            },
        )
    }

    fn compare_legend_select(&self, options: GraphDisplayOptions, cx: &Context<Self>) -> Div {
        let app = cx.entity().downgrade();
        let label = self.tr(crate::strings::Text::Legend);
        let select = Select::new("compare-legend")
            .aria_label(label)
            .size(gpui_ui_kit::SelectSize::Sm)
            .options(
                LegendPosition::ALL
                    .map(|position| SelectOption::new(position.query_value(), position.label()))
                    .into_iter()
                    .chain([SelectOption::new("off", "Off")])
                    .collect(),
            )
            .selected(
                options
                    .visible_legend()
                    .map_or("off", LegendPosition::query_value),
            )
            .on_change(move |choice, _, cx| {
                let _ = app.update(cx, |app, cx| {
                    app.compare.picker = None;
                    let position = LegendPosition::ALL
                        .into_iter()
                        .find(|position| position.query_value() == choice.as_ref());
                    app.edit_comparison_display(cx, |options| {
                        options.legend = position.is_some();
                        if let Some(position) = position {
                            options.legend_position = position;
                        }
                    });
                    cx.notify();
                });
            });
        let current = options
            .visible_legend()
            .map_or(LegendPosition::ALL.len(), |position| {
                LegendPosition::ALL
                    .iter()
                    .position(|&known| known == position)
                    .unwrap_or_default()
            });
        self.form_field(
            label,
            self.control_select(select, Picker::Legend, current, cx),
            cx,
        )
    }

    pub(super) fn compare_link_button(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let action = LinkAction::for_link(cx, self.compare.copied);
        let button = if compact {
            Button::new("compare-copy-link", action.compact_label())
                .variant(ButtonVariant::Secondary)
        } else {
            Button::new("compare-copy-link", action.label())
                .disabled(self.compare.request().is_none())
        };
        Self::plot_control_action(
            "compare-copy-link",
            button,
            action.label(),
            cx,
            |app, _, cx| {
                if let Some(request) = app.compare.request() {
                    let url = request.website_link(app.compare.presentation);
                    app.compare.copied = links::share_or_copy_website_link(&url, cx);
                    app.compare.link_error = None;
                }
            },
        )
    }

    pub(super) fn graph_select(&self, cx: &mut Context<Self>) -> Select {
        let app = cx.entity().downgrade();
        let similar = self.page == Page::Similar;
        let (id, current) = if similar {
            ("similar-graph", self.similar.graph)
        } else {
            ("compare-graph", self.compare.graph)
        };
        let select = Select::new(id)
            .aria_label(self.tr(crate::strings::Text::Graph))
            .options(
                comparison::GRAPHS
                    .iter()
                    .map(|&graph| SelectOption::new(graph, graph))
                    .collect(),
            )
            .selected(current)
            .on_change(move |graph, _, cx| {
                let _ = app.update(cx, |app, cx| {
                    if let Some(&graph) = comparison::GRAPHS
                        .iter()
                        .find(|&&known| known == graph.as_ref())
                    {
                        app.compare.picker = None;
                        if similar {
                            app.set_similar_graph(graph, cx);
                        } else {
                            app.set_comparison_graph(graph, cx);
                        }
                    }
                });
            });
        let current = comparison::GRAPHS
            .iter()
            .position(|&graph| graph == current)
            .unwrap_or_default();
        self.control_select(select, Picker::Graph, current, cx)
    }

    fn control_select(
        &self,
        select: Select,
        picker: Picker,
        current: usize,
        cx: &Context<Self>,
    ) -> Select {
        let toggle = cx.entity().downgrade();
        let highlight = cx.entity().downgrade();
        select
            .is_open(self.compare.picker == Some(picker))
            .highlighted_index(self.menu_highlight.or(Some(current)))
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = toggle.update(cx, |app, cx| {
                    app.compare.toggle(picker, open);
                    if open {
                        app.menu_highlight = Some(current);
                    }
                    cx.notify();
                });
            })
    }

    fn select_model(&mut self, picker: Picker, name: String, cx: &mut Context<Self>) {
        self.compare.picker = None;
        match picker {
            Picker::Speaker(side) => {
                self.record_history();
                self.compare.selections[side] = self
                    .catalog
                    .as_ref()
                    .and_then(|catalog| catalog.default_measurement(&name));
                self.load_comparison(cx);
            }
            Picker::Product => {
                if self.selected_speaker.as_ref() != Some(&name) {
                    self.select_speaker(name, cx);
                }
            }
            Picker::Reference => {
                self.record_history();
                self.similar.select_reference(name);
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn speaker_picker(
        &self,
        picker: Picker,
        id: &'static str,
        label: &'static str,
        model: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.compare.picker == Some(picker);
        let query = if open {
            self.compare.query.as_str()
        } else {
            ""
        };
        let matches = if open && picker == Picker::Product && self.catalog.is_none() {
            self.browse_matches(query)
        } else if open {
            matching_speakers(
                self.catalog.iter().flat_map(|catalog| {
                    catalog.names().filter(move |name| {
                        picker != Picker::Reference || catalog.neighbors(name).next().is_some()
                    })
                }),
                query,
            )
        } else {
            Vec::new()
        };
        let matches = Rc::new(matches);
        let keys = matches.clone();
        let highlighted = self.menu_highlight.unwrap_or(0);
        let input = Input::new(id)
            .size(gpui_ui_kit::InputSize::Sm)
            .placeholder(model.unwrap_or(label).to_owned())
            .aria_label(model.map_or_else(|| label.to_owned(), |name| format!("{label}: {name}")))
            .icon_right("▾")
            .value(query.to_owned())
            .on_text_change({
                let app = cx.entity().downgrade();
                move |value, _, cx| {
                    let _ = app.update(cx, |app, cx| {
                        if app.compare.picker != Some(picker) {
                            app.compare.toggle(picker, true);
                        }
                        app.compare.query = value.to_owned();
                        app.menu_highlight = Some(0);
                        app.compare
                            .speaker_scroll
                            .scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    });
                }
            });
        let field = div()
            .id((ElementId::from(id), "field"))
            .relative()
            .min_w_0()
            .debug_selector(move || id.to_owned())
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    if app.compare.picker != Some(picker) {
                        app.compare.toggle(picker, true);
                        app.menu_highlight = Some(0);
                        cx.notify();
                    }
                }),
            )
            .capture_key_down(
                cx.listener(move |app, event: &gpui::KeyDownEvent, window, cx| {
                    if app.compare.picker != Some(picker) {
                        if matches!(event.keystroke.key.as_str(), "down" | "enter") {
                            app.compare.toggle(picker, true);
                            app.menu_highlight = Some(0);
                            cx.stop_propagation();
                            cx.notify();
                        }
                        return;
                    }
                    let current = app.menu_highlight.unwrap_or(0);
                    match event.keystroke.key.as_str() {
                        "up" | "down" if !keys.is_empty() => {
                            let index = if event.keystroke.key == "up" {
                                current.saturating_sub(1)
                            } else {
                                (current + 1).min(keys.len() - 1)
                            };
                            app.menu_highlight = Some(index);
                            app.compare
                                .speaker_scroll
                                .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
                        }
                        "enter" => {
                            if let Some(name) = keys.get(current) {
                                super::navigation::dismiss_text_input(window, cx);
                                app.select_model(picker, name.clone(), cx);
                            }
                        }
                        "tab" => {
                            app.compare.toggle(picker, false);
                            cx.notify();
                            return;
                        }
                        "escape" => {
                            app.compare.toggle(picker, false);
                            super::navigation::dismiss_text_input(window, cx);
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(with_software_keyboard(input));
        let theme = cx.theme();
        let field = field.when(open, |el| {
            let app = cx.entity().downgrade();
            let popup = div()
                .id((ElementId::from(id), "options"))
                .role(Role::ListBox)
                .aria_label(label)
                .absolute()
                .top_full()
                .left_0()
                .w_full()
                .mt_1()
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .rounded_md()
                .shadow_md()
                .occlude()
                .on_mouse_down_out(cx.listener(move |app, _, _, cx| {
                    if app.compare.picker == Some(picker) {
                        app.compare.toggle(picker, false);
                        cx.notify();
                    }
                }));
            let popup = if matches.is_empty() {
                popup.child(div().p_2().text_sm().child("No matching speakers."))
            } else {
                let height = 32.0 * matches.len().min(6) as f32;
                popup.child(
                    uniform_list(
                        (ElementId::from(id), "results"),
                        matches.len(),
                        move |range, _, cx| {
                            let theme = cx.theme();
                            range
                                .map(|index| {
                                    let name = matches[index].clone();
                                    let app = app.clone();
                                    let select = move |window: &mut gpui::Window, cx: &mut App| {
                                        let _ = app.update(cx, |app, cx| {
                                            super::navigation::dismiss_text_input(window, cx);
                                            app.select_model(picker, name.clone(), cx);
                                        });
                                    };
                                    let accessible = select.clone();
                                    div()
                                        .id((id, index))
                                        .debug_selector(move || format!("{id}-option-{index}"))
                                        .role(Role::ListBoxOption)
                                        .aria_label(matches[index].clone())
                                        .aria_selected(index == highlighted)
                                        .w_full()
                                        .h(px(32.0))
                                        .flex()
                                        .items_center()
                                        .px_2()
                                        .text_sm()
                                        .text_color(theme.text_primary)
                                        .when(index == highlighted, |el| el.bg(theme.accent_muted))
                                        .cursor_pointer()
                                        .hover(|el| el.bg(theme.surface_hover))
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            move |_, window, cx| {
                                                cx.stop_propagation();
                                                select(window, cx);
                                            },
                                        )
                                        .on_a11y_action(
                                            AccessibleAction::Click,
                                            move |_, window, cx| accessible(window, cx),
                                        )
                                        .child(div().truncate().child(matches[index].clone()))
                                })
                                .collect()
                        },
                    )
                    .track_scroll(&self.compare.speaker_scroll)
                    .h(px(height))
                    .w_full(),
                )
            };
            el.child(gpui::deferred(popup).with_priority(1))
        });
        div().min_w_0().child(field)
    }

    pub(super) fn measurement_selects(
        &self,
        target: MeasurementTarget,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let field_width = (width - 16.0) * 0.5;
        let product = self.selected_published_plot();
        let selection = match target {
            MeasurementTarget::Product => product.as_ref(),
            MeasurementTarget::Compare(side) => self.compare.selections[side].as_ref(),
        };
        let model = selection.map(|m| m.speaker.as_str());
        let measurements: Vec<_> = self
            .browse_catalog()
            .into_iter()
            .flat_map(|catalog| {
                model
                    .into_iter()
                    .flat_map(|name| catalog.measurements(name))
                    .filter(|measurement| {
                        Some(measurement) == selection
                            || !measurement.version.ends_with("_eq")
                            || catalog.has_eq_graphs(measurement)
                    })
            })
            .collect();
        let origins: Vec<_> = measurements
            .iter()
            .map(|m| m.origin.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let origin = selection.map(|m| m.origin.as_str());
        let versions: Vec<_> = measurements
            .iter()
            .filter(|m| Some(m.origin.as_str()) == origin)
            .collect();
        let origin_index = origins
            .iter()
            .position(|o| Some(*o) == origin)
            .unwrap_or_default();
        let version_index = versions
            .iter()
            .position(|m| Some(*m) == selection)
            .unwrap_or_default();
        let (origin_id, version_id, label) = match target {
            MeasurementTarget::Product => (
                ElementId::from("product-origin"),
                ElementId::from("product-measurement"),
                "Speaker",
            ),
            MeasurementTarget::Compare(side) => (
                ElementId::NamedInteger("compare-origin".into(), side as u64),
                ElementId::NamedInteger("compare-version".into(), side as u64),
                if side == 0 { "Speaker A" } else { "Speaker B" },
            ),
        };
        let field = |id: ElementId, placeholder: &'static str| {
            Select::new(id)
                .width(field_width)
                .size(gpui_ui_kit::SelectSize::Sm)
                .placeholder(placeholder)
                .disabled(selection.is_none())
        };
        let mut source = field(origin_id, "Origin")
            .aria_label(format!("{label} origin"))
            .options(
                origins
                    .iter()
                    .map(|origin| {
                        SelectOption::new(
                            (*origin).to_owned(),
                            super::speaker_info::source_name(origin).to_owned(),
                        )
                    })
                    .collect(),
            );
        let mut version = field(
            version_id,
            if field_width < 110.0 {
                "Version"
            } else {
                "Measurement"
            },
        )
        .aria_label(format!("{label} version"))
        .options(
            versions
                .iter()
                .map(|m| {
                    SelectOption::new(m.version.clone(), crate::catalog::version_label(&m.version))
                })
                .collect(),
        );
        if let Some(selection) = selection {
            source = source.selected(selection.origin.clone());
            version = version.selected(selection.version.clone());
        }
        let app = cx.entity().downgrade();
        let change = app.clone();
        let source = source.on_change(move |origin, _, cx| {
            let _ = app.update(cx, |app, cx| {
                app.change_path_measurement(target, origin, None, cx)
            });
        });
        let origin = origin.map(str::to_owned);
        let version = version.on_change(move |version, _, cx| {
            if let Some(origin) = &origin {
                let _ = change.update(cx, |app, cx| {
                    app.change_path_measurement(target, origin, Some(version), cx)
                });
            }
        });
        let version = if target == MeasurementTarget::Product && selection.is_none() {
            self.product_measurement_picker(false, field_width, cx)
        } else {
            let version = self.control_select(version, Picker::Version(target), version_index, cx);
            if target == MeasurementTarget::Product {
                version.focus_handle(Button::focus_handle_for("product-measurement", cx))
            } else {
                version
            }
        };
        let fixed = |kind, side, text: String| {
            div()
                .id((kind, side))
                .debug_selector(move || format!("compare-{kind}-{side}-value"))
                .w(px(field_width))
                .min_w_0()
                .px_1()
                .text_sm()
                .truncate()
                .child(text)
        };
        let source = if let MeasurementTarget::Compare(side) = target
            && let [origin] = origins.as_slice()
        {
            fixed(
                "origin",
                side,
                super::speaker_info::source_name(origin).to_owned(),
            )
            .into_any_element()
        } else {
            self.control_select(source, Picker::Origin(target), origin_index, cx)
                .into_any_element()
        };
        let version = if let MeasurementTarget::Compare(side) = target
            && let [only] = versions.as_slice()
        {
            fixed(
                "version",
                side,
                crate::catalog::version_label(&only.version),
            )
            .into_any_element()
        } else {
            version.into_any_element()
        };
        div()
            .w(px(width))
            .flex_none()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w_0().child(source))
            .child(Self::path_separator(cx))
            .child(div().flex_1().min_w_0().child(version))
    }

    pub(super) fn compare_path_row(&self, side: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, label, marker) = [
            ("compare-speaker-a", "Speaker A", "A"),
            ("compare-speaker-b", "Speaker B", "B"),
        ][side];
        let model = self.compare.selections[side]
            .as_ref()
            .map(|m| m.speaker.as_str());
        let side_by_side = self.content_width >= 860.0;
        let row_width = if side_by_side {
            ((self.content_width - 110.0) * 0.5).clamp(240.0, 560.0)
        } else {
            (self.content_width - 24.0).clamp(220.0, 820.0)
        };
        let swatch = comparison::side_color(self.comparison_options().palette, side).to_rgba();
        div()
            .id(("compare-measurement", side))
            .role(Role::Group)
            .aria_label(self.compare.selections[side].as_ref().map_or_else(
                || label.to_owned(),
                |measurement| comparison_label_text(side, measurement),
            ))
            .flex()
            .w_full()
            .items_center()
            .gap_1()
            .child(
                div()
                    .w(px(20.))
                    .flex_none()
                    .text_center()
                    .border_l_2()
                    .border_color(swatch)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().text_secondary)
                    .child(marker),
            )
            .child(
                div()
                    .w(gpui::relative(0.38))
                    .min_w_0()
                    .child(self.speaker_picker(Picker::Speaker(side), id, label, model, cx)),
            )
            .child(Self::path_separator(cx))
            .child(div().min_w_0().flex_1().child(self.measurement_selects(
                MeasurementTarget::Compare(side),
                (row_width * 0.60 - 32.0).max(120.0),
                cx,
            )))
    }

    fn change_path_measurement(
        &mut self,
        target: MeasurementTarget,
        origin: &str,
        version: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(catalog) = self.browse_catalog() else {
            return;
        };
        let current = match target {
            MeasurementTarget::Product => self.current_catalog_measurement(catalog),
            MeasurementTarget::Compare(side) => self.compare.selections[side].clone(),
        };
        let Some(current) = current else { return };
        let next = catalog
            .default_measurement(&current.speaker)
            .into_iter()
            .chain(catalog.measurements(&current.speaker))
            .find(|m| m.origin == origin && version.is_none_or(|version| m.version == version));
        self.compare.picker = None;
        if let Some(next) = next
            && next != current
        {
            match target {
                MeasurementTarget::Product => {
                    if version.is_some() {
                        self.select_explicit_version(&next.version, cx);
                    } else {
                        self.select_measurement_version(&next.version, cx);
                    }
                }
                MeasurementTarget::Compare(side) => {
                    self.record_history();
                    self.compare.selections[side] = Some(next);
                    self.load_comparison(cx);
                }
            }
        }
        cx.notify();
    }

    fn render_comparison_result(&self, cx: &mut Context<Self>) -> Div {
        let Some(request) = self.compare.request() else {
            return div().child(self.tr(crate::strings::Text::ChooseTwoMeasurements));
        };
        let design = cx.design();
        let expanded = self.compare.expanded;
        let width = self.comparison_plot_width();
        let gap = design.spacing.control_gap;
        let picture_layout = comparison::supports_overlay(request.graph)
            && !matches!(self.compare.result, Some(Ok(Comparison::Curves(_))));
        let panel = div()
            .flex()
            .flex_col()
            .when(
                expanded && self.frequency_values_open() && !self.chart_notes_open(),
                |el| el.flex_1().min_h_0(),
            )
            .gap(px(gap))
            .when(
                self.comparison_display_available()
                    && !expanded
                    && !super::use_phone_display(self.content_width),
                |el| {
                    el.child(self.render_graph_options_row(
                        Self::option_menu_kind_for_graph(request.graph),
                        cx,
                    ))
                },
            )
            .when(picture_layout, |el| {
                el.child(
                    div()
                        .id("compare-picture-layout")
                        .flex()
                        .items_center()
                        .gap_1()
                        .when(expanded, |el| el.h(px(COMPARE_CONTROL_ROW)))
                        .child(self.comparison_mode_control(width, false, cx)),
                )
            });
        let image_height = {
            let layout_height = if picture_layout {
                COMPARE_CONTROL_ROW + gap
            } else {
                0.0
            };
            self.content_height
                - design.spacing.card_padding * 2.0
                - COMPARE_LABEL_ROW
                - gap
                - layout_height
        };
        let picture_caption = |caption, zoom: Option<Stateful<Div>>, cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .id("compare-picture-caption")
                        .role(Role::Group)
                        .aria_label(caption)
                        .text_sm()
                        .child(caption),
                )
                .children(zoom)
                .when(!expanded, |el| el.child(Self::expand_comparison_button(cx)))
        };
        match &self.compare.result {
            None => panel.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new().size(SpinnerSize::Sm))
                    .child(self.tr(crate::strings::Text::LoadingComparison)),
            ),
            Some(Err(error)) => panel
                .child(
                    div()
                        .id("compare-image-error")
                        .role(Role::Group)
                        .aria_label(error.clone())
                        .child(error.clone()),
                )
                .child(Self::plot_control_action(
                    "compare-retry",
                    Button::new("compare-retry-button", "Retry"),
                    "Retry loading the comparison",
                    cx,
                    |app, _, cx| app.load_comparison(cx),
                )),
            Some(Ok(Comparison::Curves(plots))) => {
                panel.child(self.render_comparison_curves(&request, plots, cx))
            }
            Some(Ok(Comparison::Overlay(image))) => {
                let caption = if image.saved {
                    "Saved comparison image"
                } else {
                    "Published comparison image"
                };
                let labels_height = self.comparison_labels_height(&request, gap, cx);
                let caption_extra = COMPARE_CONTROL_ROW - COMPARE_LABEL_ROW;
                let zoom = expanded.then(|| {
                    let [a, b] = &request.measurements;
                    let title = format!(
                        "{} · A · {} · {} · B · {} · {}",
                        request.graph,
                        a.speaker,
                        a.label(),
                        b.speaker,
                        b.label(),
                    );
                    Self::picture_zoom_button("compare-overlay-zoom", &title, image, cx)
                });
                panel
                    .child(picture_caption(caption, zoom, cx))
                    .when(expanded, |el| {
                        el.child(self.expanded_comparison_labels(&request, false, gap, cx))
                    })
                    .child(plot_picture(image.value.clone(), width).max_h(px(
                        (image_height - labels_height - gap - caption_extra).max(1.),
                    )))
            }
            Some(Ok(Comparison::PairedData(plots))) => {
                let options = self.comparison_options();
                panel.child(paired_data_views(
                    &request,
                    plots,
                    width,
                    if expanded {
                        PairLayout::Expanded(image_height)
                    } else {
                        PairLayout::Inline(image_height)
                    },
                    options,
                    SurfaceOptions {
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
                let overlay_missing =
                    picture_layout && self.compare.presentation == Presentation::Overlay;
                let caption = match (images, overlay_missing) {
                    (PairedPictures::SharedAxes(_), true) => {
                        "Overlay unavailable. Paired images share axes."
                    }
                    (PairedPictures::SharedAxes(_), false) => {
                        "Paired measurement images · Shared axes"
                    }
                    (PairedPictures::Independent(_), true) => {
                        "Overlay unavailable. Paired images have independent axes."
                    }
                    (PairedPictures::Independent(_), false) => {
                        "Published measurement images · Independent axes"
                    }
                };
                panel
                    .child(picture_caption(caption, None, cx))
                    .child(paired_pictures(
                        &request,
                        images,
                        width,
                        if expanded {
                            PairLayout::Expanded(image_height)
                        } else {
                            PairLayout::Inline(image_height)
                        },
                        self.comparison_options().paired_arrangement,
                        self.catalog.as_ref(),
                        cx,
                    ))
            }
        }
    }

    fn select_comparison_layout(&mut self, presentation: Presentation, cx: &mut Context<Self>) {
        let was_difference = self.compare.difference_open;
        if self.compare.presentation == presentation && !was_difference {
            return;
        }
        self.record_history();
        self.compare.difference_open = false;
        self.compare.presentation = presentation;
        self.compare.copied = false;
        if matches!(
            self.compare.result,
            Some(Ok(Comparison::Curves(_) | Comparison::PairedData(_)))
        ) {
            self.compare.inspection.clear_plot_fields();
        } else {
            self.load_comparison(cx);
        }
    }

    fn comparison_mode_control(
        &self,
        width: f32,
        has_difference: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        if width < 330.0 {
            let selected = (!self.compare.difference_open).then_some(self.compare.presentation);
            let mut choices = vec![
                (Some(Presentation::Overlay), "Overlay".into()),
                (Some(Presentation::Paired), "Paired".into()),
            ];
            if has_difference {
                choices.push((None, "Difference".into()));
            }
            div().min_w(px(116.0)).child(
                self.choose(
                    "comparison-mode",
                    None,
                    selected,
                    choices,
                    cx,
                    |app, mode, cx| {
                        if let Some(presentation) = mode {
                            app.select_comparison_layout(presentation, cx);
                        } else {
                            app.compare.difference_open = true;
                            app.compare.inspection.set_notes_open(false);
                        }
                    },
                )
                .aria_label("Comparison mode"),
            )
        } else {
            div()
                .flex()
                .items_center()
                .gap_1()
                .children(self.comparison_layout_buttons(cx))
                .when(has_difference, |el| el.child(self.difference_button(cx)))
        }
    }

    fn comparison_layout_buttons(&self, cx: &mut Context<Self>) -> [Stateful<Div>; 2] {
        [
            (Presentation::Overlay, "compare-overlay-view", "Overlay"),
            (Presentation::Paired, "compare-paired-view", "Paired"),
        ]
        .map(|(presentation, id, label)| {
            let selected =
                presentation == self.compare.presentation && !self.compare.difference_open;
            Self::plot_control_action(
                id,
                Button::new(id, label)
                    .size(ButtonSize::Sm)
                    .variant(if selected {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .selected(selected),
                if selected {
                    format!("{label} selected")
                } else {
                    format!("Show {label}")
                },
                cx,
                move |app, _, cx| app.select_comparison_layout(presentation, cx),
            )
            .aria_selected(selected)
        })
    }

    fn difference_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.compare.difference_open;
        Self::plot_control(
            "compare-difference-view",
            Button::new(
                "compare-difference-view",
                self.tr(crate::strings::Text::Difference),
            )
            .size(ButtonSize::Sm)
            .variant(if selected {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            })
            .selected(selected),
            if selected {
                "Difference selected, B minus A"
            } else {
                "Show difference, B minus A"
            },
            cx,
            |app| {
                if !app.compare.difference_open {
                    app.compare.difference_open = true;
                    app.compare.inspection.set_notes_open(false);
                }
            },
        )
        .aria_selected(selected)
    }

    fn expand_comparison_button(cx: &mut Context<Self>) -> impl IntoElement {
        Self::plot_control(
            "compare-full-screen",
            Button::new(
                "compare-full-screen",
                crate::strings::Text::FullScreen.get(
                    cx.try_global::<gpui_ui_kit::i18n::I18nState>()
                        .map_or_default(|state| state.language),
                ),
            )
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Secondary),
            "Full-screen comparison",
            cx,
            |app| app.set_comparison_expanded(true),
        )
    }

    fn comparison_labels_height(&self, request: &Request, gap: f32, cx: &App) -> f32 {
        let ([a, b], stacked, _) = self.comparison_label_sizes(request, gap, cx);
        if stacked { a + b + gap } else { a.max(b) }
    }

    fn comparison_label_sizes(
        &self,
        request: &Request,
        gap: f32,
        cx: &App,
    ) -> ([f32; 2], bool, f32) {
        let stack_at = if self.frequency_values_open() {
            480.0
        } else {
            560.0
        };
        let stacked = self.content_width < stack_at;
        let width = self.comparison_plot_width();
        let width = (if stacked { width } else { (width - gap) / 2.0 }) - 26.0;
        let font = 13.0 * self.comparison_options().text_size.scale();
        let line_height = (font * 1.25).ceil().max(COMPARE_LABEL_ROW);
        let heights = [0, 1].map(|index| {
            let label = comparison_label_text(index, &request.measurements[index]);
            let label_width =
                crate::render::legend::label_width(&label, font, FontWeight::NORMAL, cx);
            if self.content_height >= 360.0 && label_width > width {
                line_height * 2.0
            } else {
                line_height
            }
        });
        (heights, stacked, font)
    }

    fn expanded_comparison_labels(
        &self,
        request: &Request,
        swatches: bool,
        gap: f32,
        cx: &App,
    ) -> Div {
        let (heights, stacked, font) = self.comparison_label_sizes(request, gap, cx);
        let line_height = (font * 1.25).ceil().max(COMPARE_LABEL_ROW);
        let palette = self.comparison_options().palette;
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(gap))
            .when(stacked, |el| el.flex_col())
            .children(
                request
                    .measurements
                    .iter()
                    .enumerate()
                    .map(|(index, measurement)| {
                        div()
                            .h(px(heights[index]))
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .gap_2()
                            .items_start()
                            .when(swatches, |el| {
                                el.child(comparison_swatch(
                                    comparison::side_color(palette, index).to_rgba(),
                                    index == 1,
                                ))
                            })
                            .child(
                                comparison_label(index, measurement)
                                    .min_w_0()
                                    .text_size(px(font))
                                    .line_height(px(line_height))
                                    .max_h(px(heights[index]))
                                    .when(heights[index] <= line_height, |el| el.truncate())
                                    .when(heights[index] > line_height, |el| {
                                        el.whitespace_normal().overflow_hidden()
                                    }),
                            )
                    }),
            )
    }

    fn render_comparison_curves(
        &self,
        request: &Request,
        plots: &[PlotData; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(def) = graph_for_measurement(request.graph) else {
            return div().child("This graph is unavailable.");
        };
        let options = self.comparison_options();
        let prepared = self.prepared_comparison(plots, def, options);
        let chart = &*prepared;
        let full = self.compare.expanded;
        let difference = chart.difference();
        let active_difference = difference.filter(|_| self.compare.difference_open);
        let has_notes = full
            && active_difference.is_none()
            && has_chart_notes(&chart.overlay.layout.annotations);
        let showing_notes = has_notes && self.chart_notes_open();
        let (display_plot, def, options) = match active_difference {
            Some(delta) => (
                &delta.plot,
                &DIFFERENCE_GRAPH,
                GraphDisplayOptions {
                    spl_range: SplRangeOption::Auto,
                    ..options
                },
            ),
            None => (&chart.overlay, def, options),
        };
        let domains = frequency_domains(display_plot, def, &options);
        let range = self.compare.inspection.generic_frequency_range(domains);
        let theme = cx.theme();
        let design = cx.design();
        let gap = design.spacing.control_gap;
        let paired = self.compare.uses_paired_charts();
        let plot_width = self.comparison_plot_width();
        let (wide_pair, pair_width) =
            comparison_columns(plot_width, full, options.paired_arrangement);
        let shared_toolbar = full && plot_width >= 560.0;
        let separate_layout = full && !showing_notes && !shared_toolbar && difference.is_some();
        let show_zoom = !showing_notes && range.is_some();
        let toolbar_rows = if separate_layout || (!shared_toolbar && show_zoom) {
            2.0
        } else {
            1.0
        };
        let values_open = self.frequency_values_open();
        let full_values = full && values_open && !showing_notes;
        let has_labels = !paired || values_open;
        let workspace_overhead = if full {
            0.0
        } else if self.compare_controls_beside_plot() {
            64.0
        } else {
            168.0
        };
        let mut available = self.content_height
            - design.spacing.card_padding * 2.0
            - workspace_overhead
            - toolbar_rows * (COMPARE_CONTROL_ROW + gap);
        if has_labels {
            available -= self.comparison_labels_height(request, gap, cx) + gap;
        }
        if paired && !wide_pair && !values_open && !showing_notes {
            available = (available - PAIR_GAP) * 0.5;
        }
        let frequency = self.active_frequency_cursor();
        let render_plot =
            |plot: &PlotData, width, id: &'static str, field, cx: &mut Context<Self>| {
                let position = options.visible_legend().filter(|_| {
                    plot.traces
                        .iter()
                        .any(|trace| trace.visible && trace.show_legend)
                });
                let legend_names = if paired && active_difference.is_none() {
                    &chart.overlay
                } else {
                    plot
                };
                let mut layout = LegendLayout::for_names(
                    width,
                    gap,
                    options,
                    legend_names
                        .traces
                        .iter()
                        .filter(|trace| trace.visible && trace.show_legend)
                        .map(|trace| trace.name.as_str()),
                    cx,
                );
                let legend_height = if position.is_some() && !layout.is_side() {
                    COMPARE_CONTROL_ROW + gap
                } else {
                    0.
                };
                let label_height = if paired { COMPARE_LABEL_ROW + 4. } else { 0. };
                let (width, figure_height) = super::gallery::figure_size(
                    layout.plot_width,
                    available - label_height - legend_height,
                );
                layout.plot_width = width;
                let axis = if range.is_some() {
                    interactive_frequency_axis_height(width, options.text_size.scale())
                } else {
                    crate::render::generic::preview_frequency_axis_height(
                        width,
                        options.text_size.scale(),
                    )
                };
                let height = (figure_height - axis).max(1.);
                let legend =
                    position.map(|_| self.comparison_legend(plot, field, &layout, height, cx));
                let cursor = range.map(|range| FrequencyCursor {
                    frequency,
                    range: Some(range),
                    domains: Some(domains),
                    bounds: self.compare.inspection.bounds_for(field).clone(),
                });
                let chart = div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .w(px(width))
                    .flex_none()
                    .child(render_frequency_chart(
                        plot,
                        def,
                        &self.compare.hidden,
                        (width, height),
                        &theme,
                        &options,
                        cursor,
                    ));
                let chart = self.bind_frequency_chart(chart, field, cx);
                div().flex().justify_center().child(layout.arrange(
                    div().flex().flex_col().gap(px(gap)).max_w_full(),
                    chart,
                    legend,
                ))
            };
        let body = if showing_notes {
            let sources =
                [0, 1].map(|index| comparison_label_text(index, &request.measurements[index]));
            let notes = chart
                .annotations_by_side()
                .into_iter()
                .zip(plots)
                .zip(&sources)
                .flat_map(|((annotations, plot), source)| {
                    chart_notes(
                        annotations,
                        [
                            primary_frequency_title(plot, def),
                            secondary_frequency_title(plot),
                        ],
                        Some(source),
                    )
                });
            Self::render_chart_notes(
                "compare-notes-list",
                notes,
                available.max(100.0),
                options.text_size.scale(),
                cx,
            )
        } else if values_open && let Some(frequency) = frequency {
            if let Some(delta) = active_difference {
                self.render_difference_values(chart, delta, frequency, cx)
            } else {
                self.render_comparison_values(chart, def, frequency, full, cx)
            }
        } else if paired {
            div()
                .flex()
                .gap(px(PAIR_GAP))
                .when(!wide_pair, |el| el.flex_col())
                .children(
                    chart
                        .pair()
                        .iter()
                        .zip(&request.measurements)
                        .enumerate()
                        .map(|(index, (plot, measurement))| {
                            let (id, field) = [
                                ("compare-paired-a", FrequencyField::Primary),
                                ("compare-paired-b", FrequencyField::Secondary),
                            ][index];
                            div()
                                .w(px(pair_width))
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    comparison_label(index, measurement)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .when(full, |el| {
                                            el.h(px(COMPARE_LABEL_ROW)).text_sm().truncate()
                                        }),
                                )
                                .child(render_plot(plot, pair_width, id, field, cx))
                        }),
                )
        } else {
            render_plot(
                display_plot,
                plot_width,
                if active_difference.is_some() {
                    "compare-difference-chart"
                } else {
                    "compare-native-overlay"
                },
                FrequencyField::Primary,
                cx,
            )
        };
        let panel = div()
            .id("compare-plot-panel")
            .flex()
            .flex_col()
            .when(full_values, |el| el.flex_1().min_h_0())
            .gap(px(gap))
            .when(full && has_labels, |el| {
                el.child(self.expanded_comparison_labels(
                    request,
                    active_difference.is_none(),
                    gap,
                    cx,
                ))
            })
            .child(
                div()
                    .id("compare-plot-controls")
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(full, |el| {
                        el.h(px(COMPARE_CONTROL_ROW))
                            .flex_shrink_0()
                            .overflow_x_scroll()
                            .whitespace_nowrap()
                    })
                    .when(!full, |el| el.flex_wrap())
                    .when(full && plot_width >= 520.0, |el| {
                        el.child(div().w(px(164.0)).flex_none().child(self.graph_select(cx)))
                    })
                    .child(self.comparison_mode_control(plot_width, difference.is_some(), cx))
                    .when(has_notes, |el| {
                        el.child(Self::chart_notes_button(
                            "compare-notes-toggle",
                            showing_notes,
                            cx,
                        ))
                    })
                    .when(!separate_layout && !showing_notes, |el| {
                        el.children(self.frequency_inspect_actions(cx))
                    })
                    .when(!full, |el| el.child(Self::expand_comparison_button(cx)))
                    .when(shared_toolbar && show_zoom, |el| {
                        el.child(self.comparison_zoom_controls(values_open, cx))
                    }),
            )
            .when(separate_layout, |el| {
                el.child(
                    div()
                        .id("compare-inspect-controls")
                        .h(px(COMPARE_CONTROL_ROW))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_x_scroll()
                        .whitespace_nowrap()
                        .children(self.frequency_inspect_actions(cx))
                        .when(show_zoom, |el| {
                            el.child(self.comparison_zoom_controls(values_open, cx))
                        }),
                )
            })
            .when(!separate_layout && !shared_toolbar && show_zoom, |el| {
                el.child(
                    self.comparison_zoom_controls(values_open, cx)
                        .when(full, |el| {
                            el.h(px(COMPARE_CONTROL_ROW)).flex_shrink_0().items_center()
                        }),
                )
            })
            .when(!full && values_open && paired, |el| {
                el.children(request.measurements.iter().zip(["A", "B"]).map(
                    |(measurement, side)| {
                        div().text_sm().child(format!(
                            "{side} · {} · {}",
                            measurement.speaker,
                            measurement.label()
                        ))
                    },
                ))
            })
            .child(body);
        div()
            .when(full_values, |el| el.flex().flex_col().flex_1().min_h_0())
            .child(self.bind_frequency_inputs(panel, cx))
    }

    fn comparison_zoom_controls(&self, values_open: bool, cx: &mut Context<Self>) -> Div {
        let button = |id, label| {
            Button::new(id, label)
                .size(ButtonSize::Xs)
                .variant(ButtonVariant::Secondary)
        };
        if values_open {
            return div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(Self::plot_control(
                    "compare-step-down",
                    button("compare-step-down", "‹ Hz"),
                    "Lower cursor frequency",
                    cx,
                    |app| app.step_frequency_cursor(-0.01),
                ))
                .child(Self::plot_control(
                    "compare-step-up",
                    button("compare-step-up", "Hz ›"),
                    "Raise cursor frequency",
                    cx,
                    |app| app.step_frequency_cursor(0.01),
                ));
        }
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(Self::plot_control(
                "compare-zoom-out",
                button("compare-zoom-out", "−"),
                "Zoom out on comparison",
                cx,
                |app| app.zoom_frequency(0.5, 0.5),
            ))
            .child(Self::plot_control(
                "compare-zoom-in",
                button("compare-zoom-in", "+"),
                "Zoom in on comparison",
                cx,
                |app| app.zoom_frequency(0.5, 2.0),
            ))
            .child(Self::plot_control(
                "compare-reset-view",
                button("compare-reset-view", "Reset view"),
                "Reset comparison view",
                cx,
                |app| app.compare.inspection.reset_view(),
            ))
    }

    fn comparison_legend(
        &self,
        plot: &PlotData,
        field: FrequencyField,
        layout: &LegendLayout,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let sidebar = layout.is_side();
        let options = self.comparison_options();
        let compact = !sidebar && (self.compare.expanded || self.comparison_plot_width() <= 680.0);
        let index = match field {
            FrequencyField::Primary => 0_usize,
            FrequencyField::Secondary => 1,
        };
        let row = div()
            .id(("compare-legend-row", index))
            .flex()
            .gap_2()
            .when(compact, |el| el.flex_nowrap())
            .when(!compact, |el| el.flex_wrap())
            .children(plot.traces.iter().enumerate().filter_map(|(i, trace)| {
                if !trace.visible || !trace.show_legend {
                    return None;
                }
                let striped = trace.dash.as_deref() == Some("dash");
                let color = trace.color.to_rgba();
                let hidden = self.compare.hidden.contains(&trace.name);
                let key = trace.name.clone();
                let full = comparison_curve_label(&trace.name, crate::types::LegendLabels::Full);
                let entry =
                    Self::legend_toggle(("compare-trace", i), &full, !hidden, cx, move |app| {
                        if !app.compare.hidden.remove(&key) {
                            app.compare.hidden.insert(key.clone());
                        }
                    });
                Some(
                    entry
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .when(sidebar, |el| el.w_full())
                        .when(compact, |el| el.whitespace_nowrap())
                        .cursor_pointer()
                        .rounded_sm()
                        .px_1()
                        .py_1()
                        .hover(|el| el.bg(theme.surface_hover))
                        .when(hidden, |el| el.opacity(0.45))
                        .child(comparison_swatch(color, striped))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(12.0 * options.text_size.scale()))
                                .child(comparison_curve_label(&trace.name, layout.labels)),
                        ),
                )
            }));
        if compact {
            div().child(
                div()
                    .id(("compare-legend-strip", index))
                    .when(self.compare.expanded, |el| el.h(px(COMPARE_CONTROL_ROW)))
                    .w_full()
                    .overflow_x_scroll()
                    .child(row),
            )
        } else if self.compare.expanded && sidebar {
            div().child(
                div()
                    .id(("compare-legend-sidebar", index))
                    .h(px(height))
                    .overflow_y_scroll()
                    .child(row.flex_col().items_start()),
            )
        } else {
            div().child(row)
        }
    }
}

fn comparison_label(index: usize, measurement: &MeasurementRef) -> Stateful<Div> {
    let label = comparison_label_text(index, measurement);
    div()
        .id(("comparison-measurement-label", index))
        .role(Role::Paragraph)
        .aria_label(label.clone())
        .child(label)
}

fn comparison_label_text(index: usize, measurement: &MeasurementRef) -> String {
    let side = ["A", "B"][index];
    format!("{side} · {} · {}", measurement.speaker, measurement.label())
}

fn comparison_curve_label(name: &str, labels: crate::types::LegendLabels) -> String {
    for prefix in ["A · ", "B · "] {
        if let Some(name) = name.strip_prefix(prefix) {
            return format!("{prefix}{}", labels.format(name));
        }
    }
    labels.format(name).to_owned()
}

fn comparison_swatch(color: Rgba, dashed: bool) -> Div {
    if dashed {
        div()
            .flex()
            .flex_none()
            .gap(px(2.0))
            .children((0..3).map(|_| div().w(px(4.0)).h(px(2.0)).bg(color)))
    } else {
        div().flex_none().w(px(16.0)).h(px(2.0)).bg(color)
    }
}

const PAIR_GAP: f32 = 12.0;
// Leave room for the frequency axes, legend, and measurement label in each column.
const MIN_PAIR_COLUMN_WIDTH: f32 = 264.0;

fn comparison_columns(width: f32, expanded: bool, arrangement: PairedArrangement) -> (bool, f32) {
    let wide = match arrangement {
        PairedArrangement::Auto => width > if expanded { 600.0 } else { 680.0 },
        PairedArrangement::Stacked => false,
        PairedArrangement::SideBySide => width >= 2.0 * MIN_PAIR_COLUMN_WIDTH + PAIR_GAP,
    };
    (
        wide,
        if wide {
            (width - PAIR_GAP) / 2.0
        } else {
            width
        },
    )
}

pub(super) enum PairLayout {
    Inline(f32),
    Preview(f32),
    Expanded(f32),
}

#[derive(Clone, Copy)]
pub(super) struct SurfaceOptions {
    pub(super) wireframe: bool,
    pub(super) isolines: bool,
    pub(super) show_grid: bool,
    pub(super) opacity: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paired_data_views(
    request: &Request,
    plots: &[Option<PairedPlot>; 2],
    width: f32,
    layout: PairLayout,
    options: GraphDisplayOptions,
    surface: SurfaceOptions,
    surface_state: Rc<RefCell<Surface3DState>>,
    surface_elements: &RefCell<[Option<Surface3DElement>; 2]>,
    cx: &mut Context<SpinoramaApp>,
) -> Div {
    let (wide, pane_width) = comparison_columns(
        width,
        matches!(layout, PairLayout::Expanded(_)),
        options.paired_arrangement,
    );
    let expanded = matches!(layout, PairLayout::Expanded(_));
    let height = match layout {
        PairLayout::Inline(h) | PairLayout::Preview(h) | PairLayout::Expanded(h) => h,
    };
    let per_pane = if !wide && expanded {
        (height - PAIR_GAP) * 0.5
    } else {
        height
    };
    let plot_height = (per_pane - COMPARE_CONTROL_ROW - COMPARE_LABEL_ROW - 16.).max(200.0);
    let def = graph_for_name(request.graph);
    let theme = cx.theme();
    let bg = theme.surface;

    div()
        .flex()
        .gap(px(PAIR_GAP))
        .when(!wide, |el| el.flex_col())
        .children(
            plots
                .iter()
                .zip(&request.measurements)
                .enumerate()
                .map(|(index, (plot, measurement))| {
                    let (side, id) =
                        [("A", "compare-data-a"), ("B", "compare-data-b")][index];
                    let identity =
                        format!("{side} · {} · {}", measurement.speaker, measurement.label());
                    let header = div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(expanded, |el| el.text_sm().truncate())
                                .child(identity.clone()),
                        );

                    let content: AnyElement = match (plot, def.map(|d| d.renderer)) {
                        (Some(PairedPlot::Contour(grid)), Some(GraphRenderer::Surface3d)) => {
                            let config = Surface3DConfig::new()
                                .colormap(options.contour_palette.surface_colormap())
                                .color_bands(if options.contour_bands {
                                    contour_views::CONTOUR_BAND_COUNT
                                } else {
                                    0
                                })
                                .wireframe(surface.wireframe)
                                .isolines(surface.isolines)
                                .show_grid(surface.show_grid)
                                .opacity(surface.opacity)
                                .background_color(bg.r, bg.g, bg.b)
                                .axis_text_scale(options.text_size.scale())
                                .show_colorbar(options.colorbar)
                                .plot_type(SurfacePlotType::Cartesian)
                                .camera_position(5.0, 45.0, 30.0);
                            let mut elements = surface_elements.borrow_mut();
                            let element = if let Some(existing) = elements[index].as_mut() {
                                existing.set_config(config);
                                existing.clone()
                            } else {
                                let data = super::contour_surface_data(grid, None);
                                let created = Surface3DElement::new(data, config)
                                    .with_state(surface_state.clone());
                                elements[index] = Some(created.clone());
                                created
                            };
                            let (surface_w, surface_h) =
                                spinorama_dsp::plot_style::fit_aspect_box(
                                    pane_width,
                                    plot_height,
                                    spinorama_dsp::plot_style::SURFACE_3D_ASPECT,
                                    160.0,
                                );
                            let down_state = surface_state.clone();
                            let up_state = surface_state.clone();
                            let move_state = surface_state.clone();
                            let scroll_state = surface_state.clone();
                            let pinch_state = surface_state.clone();
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .id(("compare-surface-3d", index))
                                        .debug_selector(move || {
                                            format!("compare-surface-3d-{index}")
                                        })
                                        .w(px(surface_w))
                                        .h(px(surface_h))
                                        .bg(bg)
                                        .overflow_hidden()
                                        .child(element)
                                        .capture_pinch(cx.listener(
                                            move |_app, event: &PinchEvent, _, cx| {
                                                let factor = 1.0 + event.delta;
                                                if event.phase == TouchPhase::Moved {
                                                    let mut state = pinch_state.borrow_mut();
                                                    state.dragging = false;
                                                    state.last_mouse = None;
                                                    directivity_controls::zoom_orbit(
                                                        &mut state, factor,
                                                    );
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(
                                                move |_app, event: &MouseDownEvent, _, cx| {
                                                    let mut state = down_state.borrow_mut();
                                                    state.dragging = true;
                                                    state.last_mouse = Some(event.position);
                                                    cx.notify();
                                                },
                                            ),
                                        )
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            cx.listener(move |_app, _: &MouseUpEvent, _, cx| {
                                                let mut state = up_state.borrow_mut();
                                                state.dragging = false;
                                                state.last_mouse = None;
                                                cx.notify();
                                            }),
                                        )
                                        .on_mouse_move(cx.listener(
                                            move |_app, event: &MouseMoveEvent, _, cx| {
                                                let mut state = move_state.borrow_mut();
                                                if state.dragging
                                                    && let Some(from) =
                                                        state.last_mouse.replace(event.position)
                                                {
                                                    directivity_controls::rotate_orbit(
                                                        &mut state,
                                                        from,
                                                        event.position,
                                                    );
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .on_scroll_wheel(cx.listener(
                                            move |_app, event: &ScrollWheelEvent, _, cx| {
                                                let mut state = scroll_state.borrow_mut();
                                                let delta = match event.delta {
                                                    ScrollDelta::Lines(lines) => lines.y * 0.5,
                                                    ScrollDelta::Pixels(pixels) => {
                                                        let py: f32 = pixels.y.into();
                                                        py * 0.01
                                                    }
                                                };
                                                state.controls.zoom(delta);
                                                state.update_camera();
                                                cx.notify();
                                            },
                                        )),
                                )
                                .into_any_element()
                        }
                        (Some(PairedPlot::Contour(grid)), Some(GraphRenderer::Contour)) => {
                            render_paired_contour_2d(grid, pane_width, plot_height, options, &theme)
                                .into_any_element()
                        }
                        (Some(PairedPlot::Contour(grid)), Some(GraphRenderer::Sphere)) => {
                            render_paired_globe(grid, pane_width, plot_height, options, &theme)
                                .into_any_element()
                        }
                        (Some(PairedPlot::Frequency(plot)), _) => {
                            if let Some(def) = def {
                                let mut styled = apply_display_options(plot, &options);
                                crate::render::adapt_plot_colors(
                                    &mut styled,
                                    options.palette,
                                    &theme,
                                );
                                let hidden = HashSet::new();
                                let (freq_w, freq_h) =
                                    spinorama_dsp::plot_style::fit_aspect_box(
                                        pane_width,
                                        plot_height,
                                        spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
                                        120.0,
                                    );
                                div()
                                    .flex()
                                    .justify_center()
                                    .child(render_generic_freq_chart(
                                        &styled,
                                        def,
                                        &hidden,
                                        freq_w,
                                        freq_h,
                                        &theme,
                                        &options,
                                    ))
                                    .into_any_element()
                            } else {
                                div()
                                    .text_sm()
                                    .text_color(theme.text_secondary)
                                    .child("No measurement data available for this graph.")
                                    .into_any_element()
                            }
                        }
                        (Some(PairedPlot::Polar(plot)), _) => {
                            let mut styled = apply_display_options(plot, &options);
                            crate::render::adapt_plot_colors(&mut styled, options.palette, &theme);
                            let hidden = HashSet::new();
                            let size = pane_width.min(plot_height);
                            div()
                                .flex()
                                .justify_center()
                                .child(render_generic_polar(
                                    &styled,
                                    &hidden,
                                    size,
                                    &theme,
                                    Some(&options),
                                ))
                                .into_any_element()
                        }
                        _ => div()
                            .id(("missing-comparison-data", index))
                            .role(Role::Group)
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child("No measurement data available for this graph.")
                            .into_any_element(),
                    };

                    div()
                        .id(id)
                        .debug_selector(move || id.into())
                        .role(Role::Group)
                        .aria_label(identity)
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(header)
                        .child(content)
                }),
        )
}

fn render_paired_colorbar(
    options: GraphDisplayOptions,
    bar_width: f32,
    theme: &gpui_ui_kit::theme::Theme,
) -> Div {
    let color_scale = options.contour_palette.color_scale();
    let steps = 44usize;
    let bar_width = bar_width.clamp(120.0, 320.0);
    let label_size = (10.0 * options.text_size.scale()).clamp(9.0, 14.0);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(
            div()
                .flex()
                .w(px(bar_width))
                .h(px(10.0))
                .rounded_sm()
                .overflow_hidden()
                .border_1()
                .border_color(theme.border)
                .children((0..steps).map(|i| {
                    let t = i as f64 / (steps - 1) as f64;
                    let color = color_scale(t).to_rgba();
                    div().flex_1().h_full().bg(color)
                })),
        )
        .child(
            div()
                .w(px(bar_width))
                .flex()
                .justify_between()
                .text_size(px(label_size))
                .text_color(theme.text_secondary)
                .child("-30 dB")
                .child("-15 dB")
                .child("0 dB")
                .child("+3 dB"),
        )
}

fn render_paired_contour_2d(
    grid: &crate::api::ContourPlotData,
    width: f32,
    height: f32,
    options: GraphDisplayOptions,
    theme: &gpui_ui_kit::theme::Theme,
) -> Div {
    if grid.freq_count == 0 || grid.angle_count == 0 {
        return div()
            .text_sm()
            .text_color(theme.text_secondary)
            .child("No contour data available for this measurement.");
    }
    let colors = ContourColors {
        palette: options.contour_palette,
        bands: options.contour_bands,
    };
    let Some(rgba) = contour_views::preview_raster(grid, colors, false) else {
        return div()
            .text_sm()
            .text_color(theme.text_secondary)
            .child("No contour data available for this measurement.");
    };
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
    let axis_theme = ChartTheme::from_theme(theme);
    let scale = options.text_size.scale();
    let label_sz = (10.5 * scale).clamp(9.0, 14.0);
    let title_sz = (11.5 * scale).clamp(10.0, 15.0);

    let freq_min = grid.freq.iter().copied().fold(f64::INFINITY, f64::min).max(20.0);
    let freq_max = grid.freq.iter().copied().fold(f64::NEG_INFINITY, f64::max).min(20_000.0);
    let log_freq_min = freq_min.ln();
    let log_freq_max = freq_max.max(freq_min * 1.01).ln();

    let angle_min = grid.angles.iter().copied().fold(f64::INFINITY, f64::min);
    let angle_max = grid.angles.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    let freq_ticks: Vec<f64> = [20.0_f64, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0]
        .into_iter()
        .filter(|&f| f >= freq_min * 0.99 && f <= freq_max * 1.01)
        .map(f64::ln)
        .collect();
    let angle_ticks: Vec<f64> = (-180..=180)
        .step_by(60)
        .map(f64::from)
        .filter(|&a| a >= angle_min && a <= angle_max)
        .collect();

    let y_axis = AxisConfig::left()
        .with_tick_values(angle_ticks)
        .with_formatter(|a| format!("{a:.0}°"))
        .with_title("Angle (°)")
        .with_label_font_size(label_sz)
        .with_title_font_size(title_sz);
    let x_axis = AxisConfig::bottom()
        .with_tick_values(freq_ticks)
        .with_formatter(|log_f| {
            let f = log_f.exp();
            if f >= 1000.0 {
                format!("{:.0}k", f / 1000.0)
            } else {
                format!("{f:.0}")
            }
        })
        .with_title("Frequency (Hz)")
        .with_label_font_size(label_sz)
        .with_title_font_size(title_sz);

    let colorbar_h = if options.colorbar { 30.0 } else { 0.0 };
    let y_axis_w = y_axis.total_size();
    let x_axis_h = x_axis.total_size();
    let max_field_w = (width - y_axis_w).max(120.0);
    let max_field_h = (height - x_axis_h - colorbar_h - 8.0).max(120.0);
    let (field_w, field_h) = spinorama_dsp::plot_style::fit_aspect_box(
        max_field_w,
        max_field_h,
        spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
        120.0,
    );

    let x_scale = LinearScale::new()
        .domain(log_freq_min, log_freq_max)
        .range(0.0, f64::from(field_w));
    let y_scale = LinearScale::new()
        .domain(angle_min, angle_max)
        .range(f64::from(field_h), 0.0);

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_start()
                        .child(render_axis(&y_scale, &y_axis, field_h, &axis_theme))
                        .child(
                            div()
                                .w(px(field_w))
                                .h(px(field_h))
                                .border_1()
                                .border_color(theme.border)
                                .overflow_hidden()
                                .child(
                                    img(image)
                                        .w(px(field_w))
                                        .h(px(field_h))
                                        .object_fit(ObjectFit::Fill),
                                ),
                        ),
                )
                .child(
                    div()
                        .pl(px(y_axis_w))
                        .child(render_axis(&x_scale, &x_axis, field_w, &axis_theme)),
                ),
        )
        .when(options.colorbar, |el| {
            el.child(render_paired_colorbar(options, field_w * 0.75, theme))
        })
}

fn render_paired_globe(
    grid: &crate::api::ContourPlotData,
    width: f32,
    height: f32,
    options: GraphDisplayOptions,
    theme: &gpui_ui_kit::theme::Theme,
) -> Div {
    let colors = ContourColors {
        palette: options.contour_palette,
        bands: options.contour_bands,
    };
    let Some(rgba) = contour_views::preview_raster(grid, colors, true) else {
        return div()
            .text_sm()
            .text_color(theme.text_secondary)
            .child("No globe data available for this measurement.");
    };
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
    let colorbar_h = if options.colorbar { 30.0 } else { 0.0 };
    let label_margin = 20.0;
    let size = width
        .min(height - colorbar_h - 8.0)
        .max(140.0);
    let disc = (size - 2.0 * label_margin).max(100.0);
    let label_size = (10.0 * options.text_size.scale()).clamp(9.0, 13.0);
    let grid_color = Hsla::from(theme.border);

    let freq_min = grid.freq.iter().copied().fold(f64::INFINITY, f64::min).max(20.0);
    let freq_max = grid.freq.iter().copied().fold(f64::NEG_INFINITY, f64::max).min(20_000.0);
    let log_min = freq_min.ln();
    let log_max = freq_max.max(freq_min * 1.01).ln();
    let radius = disc * 0.5;
    let radii: Vec<f32> = [100.0_f64, 1000.0, 10_000.0]
        .into_iter()
        .filter(|&f| f > freq_min && f < freq_max)
        .map(|f| (((f.ln() - log_min) / (log_max - log_min)) as f32) * radius)
        .collect();

    let overlay = canvas(
        move |_bounds, _window, _cx| radii.clone(),
        move |bounds, radii, window, _cx| {
            let cx_f: f32 = f32::from(bounds.origin.x) + disc * 0.5;
            let cy_f: f32 = f32::from(bounds.origin.y) + disc * 0.5;
            for r in radii.into_iter().chain(std::iter::once(radius)) {
                let mut builder = PathBuilder::stroke(px(1.0));
                let segments = 72;
                for i in 0..=segments {
                    let theta = (i as f32 / segments as f32) * std::f32::consts::TAU;
                    let pt = point(px(cx_f + r * theta.cos()), px(cy_f + r * theta.sin()));
                    if i == 0 {
                        builder.move_to(pt);
                    } else {
                        builder.line_to(pt);
                    }
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, grid_color);
                }
            }
            for step in 0..12 {
                let theta = (step as f32 * 30.0).to_radians();
                let mut builder = PathBuilder::stroke(px(1.0));
                builder.move_to(point(px(cx_f), px(cy_f)));
                builder.line_to(point(
                    px(cx_f + radius * theta.cos()),
                    px(cy_f + radius * theta.sin()),
                ));
                if let Ok(path) = builder.build() {
                    window.paint_path(path, grid_color);
                }
            }
        },
    )
    .size(px(disc));

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(
            div()
                .relative()
                .w(px(size))
                .h(px(size))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .relative()
                        .w(px(disc))
                        .h(px(disc))
                        .child(
                            img(image)
                                .w(px(disc))
                                .h(px(disc))
                                .object_fit(ObjectFit::Contain),
                        )
                        .when(options.grid, |el| {
                            el.child(div().absolute().inset_0().child(overlay))
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .text_size(px(label_size))
                        .text_color(theme.text_secondary)
                        .child("0°"),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(2.0))
                        .text_size(px(label_size))
                        .text_color(theme.text_secondary)
                        .child("±180°"),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(2.0))
                        .text_size(px(label_size))
                        .text_color(theme.text_secondary)
                        .child("+90°"),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(2.0))
                        .text_size(px(label_size))
                        .text_color(theme.text_secondary)
                        .child("-90°"),
                ),
        )
        .when(options.colorbar, |el| {
            el.child(render_paired_colorbar(options, disc * 0.8, theme))
        })
}

pub(super) fn paired_pictures(
    request: &Request,
    images: &PairedPictures,
    width: f32,
    layout: PairLayout,
    arrangement: PairedArrangement,
    catalog: Option<&Catalog>,
    cx: &mut Context<SpinoramaApp>,
) -> Div {
    let published = request.static_images(catalog);
    let (wide, width) = comparison_columns(
        width,
        matches!(layout, PairLayout::Expanded(_)),
        arrangement,
    );
    let show_zoom = !matches!(layout, PairLayout::Inline(_));
    let expanded = matches!(layout, PairLayout::Expanded(_));
    let height = match layout {
        PairLayout::Inline(h) | PairLayout::Preview(h) | PairLayout::Expanded(h) => h,
    };
    let per_image = if !wide && expanded {
        (height - PAIR_GAP) * 0.5
    } else {
        height
    };
    let image_height = (per_image - COMPARE_CONTROL_ROW - COMPARE_LABEL_ROW - 16.).max(1.);
    div()
        .flex()
        .gap(px(PAIR_GAP))
        .when(!wide, |el| el.flex_col())
        .children(
            images
                .images()
                .into_iter()
                .zip(&request.measurements)
                .enumerate()
                .map(|(index, (image, measurement))| {
                    let (side, id) =
                        [("A", "compare-picture-a"), ("B", "compare-picture-b")][index];
                    let identity =
                        format!("{side} · {} · {}", measurement.speaker, measurement.label());
                    let zoom = image.filter(|_| show_zoom).map(|image| {
                        let title = format!("{} · {identity}", request.graph);
                        let id = ["compare-picture-a-zoom", "compare-picture-b-zoom"][index];
                        SpinoramaApp::picture_zoom_button(id, &title, image, cx)
                    });
                    div()
                        .id(id)
                        .debug_selector(move || id.into())
                        .role(Role::Group)
                        .aria_label(identity.clone())
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .min_w_0()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .when(expanded, |el| el.text_sm().truncate())
                                        .child(identity),
                                )
                                .children(zoom),
                        )
                        .when_some(image, |el, image| {
                            el.when(image.saved, |el| {
                                el.child(
                                    div()
                                        .id("comparison-picture-source")
                                        .role(Role::Status)
                                        .aria_label(format!("{side} · Saved measurement image"))
                                        .text_sm()
                                        .when(expanded, |el| el.h(px(COMPARE_LABEL_ROW)))
                                        .child("Saved measurement image"),
                                )
                            })
                            .child(plot_picture(image.value.clone(), width).max_h(px(image_height)))
                        })
                        .when(image.is_none(), |el| {
                            let status = if published[index] == Some(false) {
                                "No published plot image for this measurement."
                            } else {
                                "Graph image unavailable."
                            };
                            el.child(
                                div()
                                    .id(("missing-comparison-image", index))
                                    .role(Role::Group)
                                    .aria_label(format!("{side} · {status}"))
                                    .child(status),
                            )
                        })
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::{FrequencyField, Page, PairedPictures, SavedKind, SpinoramaApp};
    use crate::preferences::{LocalState, PlotFamily, PlotOverrides};
    use crate::types::{
        GraphDisplayOptions, LoadState, PairedArrangement, PlotLineWidth, PlotTextSize,
    };
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let position = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }
    fn pick(cx: &mut VisualTestContext, trigger: &'static str, downs: usize) {
        click(cx, trigger);
        for _ in 0..downs {
            cx.simulate_keystrokes("down");
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn android_recreation_keeps_difference_and_inspection_during_catalog_refresh(
        cx: &mut TestAppContext,
    ) {
        use crate::api::parse_plot;
        use crate::app::session::ActivitySession;
        use crate::catalog::{Catalog, FIXTURE};
        use crate::comparison::Comparison;

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let open_catalog = |cx: &mut gpui::Context<SpinoramaApp>| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str(FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        };
        let window = cx.add_window(|_, cx| open_catalog(cx));
        let restored = cx.add_window(|_, cx| open_catalog(cx));
        let raw =
            serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                .unwrap();
        let fixture = parse_plot(&raw).unwrap();
        let curves = || Comparison::Curves(Box::new([fixture.clone(), fixture.clone()]));
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.simulate_window_resize(restored.into(), size(px(680.0), px(360.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        window.update(&mut cx, |app, _, cx| {
            app.open_website_link(
                "https://www.spinorama.org/compare.html?speaker0=A%20%26%20B%20%2F%20One&speaker1=Other%20Two&layout=paired",
                cx,
            );
            app.compare.generation += 1;
            app.finish_comparison_load(Ok(curves()), cx);
        }).unwrap();
        cx.run_until_parked();
        click(&mut cx, "compare-edit");
        click(&mut cx, "compare-trend");
        window
            .update(&mut cx, |app, _, cx| {
                app.edit_plot_defaults(Some(PlotFamily::Spinorama), |options| {
                    options.text_size = PlotTextSize::Large;
                });
                assert!(app.comparison_options().trend);
                assert_eq!(app.comparison_options().text_size, PlotTextSize::Large);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "compare-reset-display");
        window
            .update(&mut cx, |app, _, _| {
                assert!(!app.comparison_options().trend);
                assert_eq!(app.comparison_options().text_size, PlotTextSize::Large);
            })
            .unwrap();
        click(&mut cx, "compare-edit");
        click(&mut cx, "compare-full-screen");
        click(&mut cx, "compare-difference-view");
        click(&mut cx, "plot-inspect-toggle");
        click(&mut cx, "compare-zoom-in");
        click(&mut cx, "plot-values-toggle");
        let (saved, cursor, range) = window
            .update(&mut cx, |app, _, _| {
                (
                    app.activity_session().unwrap().encode().unwrap(),
                    app.active_frequency_cursor().unwrap(),
                    app.visible_frequency_range().unwrap(),
                )
            })
            .unwrap();

        let mut restored_cx = VisualTestContext::from_window(restored.into(), &cx);
        restored
            .update(&mut restored_cx, |app, _, cx| {
                app.restore_activity_session(ActivitySession::decode(&saved).unwrap(), cx);
                assert!(!app.comparison_options().trend);
                assert_eq!(app.comparison_options().text_size, PlotTextSize::default());
                let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
                app.install_speaker_catalog(catalog, false, cx);
                app.compare.generation += 1;
                app.finish_comparison_load(Ok(curves()), cx);
            })
            .unwrap();
        restored_cx.run_until_parked();
        assert!(restored_cx.debug_bounds("plot-values-list").is_some());
        click(&mut restored_cx, "plot-values-toggle");
        assert!(
            restored_cx
                .debug_bounds("compare-difference-chart")
                .is_some()
        );
        assert!(restored_cx.debug_bounds("compare-edit").is_none());
        restored
            .update(&mut restored_cx, |app, _, _| {
                assert_eq!(app.active_frequency_cursor(), Some(cursor));
                assert_eq!(app.visible_frequency_range(), Some(range));
            })
            .unwrap();
        click(&mut restored_cx, "compare-paired-view");
        assert!(restored_cx.debug_bounds("compare-paired-a").is_some());

        let mut legacy: serde_json::Value = serde_json::from_str(&saved).unwrap();
        legacy["view"]["Compare"]
            .as_object_mut()
            .unwrap()
            .remove("display");
        restored
            .update(&mut restored_cx, |app, _, cx| {
                app.restore_activity_session(
                    ActivitySession::decode(&legacy.to_string()).unwrap(),
                    cx,
                );
                assert!(!app.comparison_options().trend);
                assert_eq!(app.comparison_options().text_size, PlotTextSize::Large);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn public_comparison_switches_and_restores_its_paired_layout(cx: &mut TestAppContext) {
        use crate::comparison::{Comparison, Presentation};
        use sha2::{Digest, Sha256};

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(directory.path()));
        let catalog = br#"{
            "Test A":{"brand":"Test","model":"A","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"}}},
            "Test B":{"brand":"Test","model":"B","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"}}}
        }"#;
        let link = "https://www.spinorama.org/compare.html?speaker0=Test%20A&speaker1=Test%20B&measurement=On%20Axis";
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let overlay = concat!(
            "https://www.spinorama.org/compare-render/compare.webp?",
            "a_speaker=Test%20A&a_origin=ASR&a_version=asr&b_speaker=Test%20B&b_origin=ASR&b_version=asr",
            "&measurement=On%20Axis&w=900&trend=1&zones=1&annotations=1&grid=1&legend=1&phase=1&markers=0&smooth=0&splrange=0",
        );
        let save_image = |url: &str| {
            image::RgbaImage::from_pixel(2, 2, image::Rgba([42, 90, 180, 255]))
                .save_with_format(
                    cache.join(format!("{:x}.asset", Sha256::digest(url))),
                    image::ImageFormat::Png,
                )
                .unwrap();
        };
        save_image(overlay);
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.catalog = Some(crate::catalog::Catalog::parse(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.open_website_link(link, cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        window.update(&mut cx, |app, _, _| {
            assert!(matches!(&app.compare.result, Some(Ok(Comparison::Overlay(image))) if image.saved));
        }).unwrap();
        let assert_measurements = |cx: &mut VisualTestContext| {
            if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
                let tree = window
                    .update(cx, |_, window, _| window.debug_a11y_tree_json())
                    .unwrap()
                    .expect("enabled accessibility tree");
                for identity in [
                    "A · Test A · Audio Science Review",
                    "B · Test B · Audio Science Review",
                ] {
                    assert!(tree.contains(identity), "Missing {identity} in {tree}");
                }
            }
        };
        assert_measurements(&mut cx);
        click(&mut cx, "compare-full-screen");
        assert_measurements(&mut cx);
        assert!(cx.debug_bounds("compare-difference-view").is_none());
        assert!(cx.debug_bounds("compare-display").is_none());
        click(&mut cx, "compare-overlay-zoom");
        assert!(cx.debug_bounds("picture-viewer-viewport").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("compare-overlay-zoom").is_some());
        click(&mut cx, "compare-paired-view");
        window.update(&mut cx, |app, _, _| {
            assert!(matches!(&app.compare.result, Some(Err(message)) if message == "Connect to load the individual plot images."));
        }).unwrap();
        save_image("https://www.spinorama.org/speakers/Test%20A/ASR/asr/On%20Axis.webp");
        save_image("https://www.spinorama.org/speakers/Test%20B/ASR/asr/On%20Axis.webp");
        click(&mut cx, "compare-overlay-view");
        click(&mut cx, "compare-paired-view");
        let generation = window.update(&mut cx, |app, _, _| {
            assert!(matches!(&app.compare.result, Some(Ok(Comparison::Pair(PairedPictures::Independent([Some(a), Some(b)])))) if a.saved && b.saved));
            assert_eq!(app.comparison_snapshot(None).unwrap().presentation, Presentation::Paired);
            app.compare.generation
        }).unwrap();
        assert_measurements(&mut cx);
        let a = cx.debug_bounds("compare-picture-a").unwrap();
        let b = cx.debug_bounds("compare-picture-b").unwrap();
        assert_eq!(a.left(), b.left());
        assert!(b.top() >= a.bottom());
        click(&mut cx, "compare-picture-b-zoom");
        let viewport = cx.debug_bounds("picture-viewer-viewport").unwrap();
        assert!(viewport.size.width > px(350.0));
        click(&mut cx, "picture-viewer-zoom-in");
        for phase in [
            gpui::TouchPhase::Started,
            gpui::TouchPhase::Moved,
            gpui::TouchPhase::Ended,
        ] {
            cx.simulate_event(gpui::PinchEvent {
                position: viewport.center(),
                delta: if phase == gpui::TouchPhase::Moved {
                    1.0
                } else {
                    0.0
                },
                phase,
                modifiers: Modifiers::default(),
            });
        }
        cx.run_until_parked();
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(tree.contains("On Axis · B · Test B · Audio Science Review"));
            assert!(tree.contains("400% zoom"));
        }
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("picture-viewer-viewport")
                .unwrap()
                .size
                .width
                > px(700.0)
        );
        click(&mut cx, "picture-viewer-done");
        let a = cx.debug_bounds("compare-picture-a").unwrap();
        let b = cx.debug_bounds("compare-picture-b").unwrap();
        assert_eq!(a.top(), b.top());
        assert!(b.left() >= a.right());
        click(&mut cx, "compare-display");
        assert!(cx.debug_bounds("display-curves").is_none());
        assert!(cx.debug_bounds("compare-legend-trigger").is_none());
        pick(&mut cx, "compare-paired-arrangement-trigger", 1);
        click(&mut cx, "compare-display");
        let a = cx.debug_bounds("compare-picture-a").unwrap();
        let b = cx.debug_bounds("compare-picture-b").unwrap();
        assert_eq!(a.left(), b.left());
        assert!(b.top() >= a.bottom());
        let saved = window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.compare.generation, generation);
                assert_eq!(
                    app.comparison_options().paired_arrangement,
                    PairedArrangement::Stacked
                );
                app.activity_session().unwrap().encode().unwrap()
            })
            .unwrap();
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        click(&mut cx, "navigation-back");
        click(&mut cx, "compare-edit");
        click(&mut cx, "compare-copy-link");
        let shared = cx.read_from_clipboard().unwrap().text().unwrap();
        let url = crate::links::website_url(&shared).unwrap();
        let params = crate::links::params(&url);
        assert_eq!(params["layout"], "paired");
        assert_eq!(params["measurement"], "On Axis");
        assert_eq!(params["version0"], "asr");
        assert_eq!(params["origin1"], "ASR");
        click(&mut cx, "compare-edit");
        click(&mut cx, "compare-full-screen");
        click(&mut cx, "compare-overlay-view");
        window
            .update(&mut cx, |app, _, _| {
                assert!(matches!(
                    &app.compare.result,
                    Some(Ok(Comparison::Overlay(_)))
                ));
            })
            .unwrap();

        window
            .update(&mut cx, |app, _, cx| app.open_website_link(&shared, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("compare-picture-b").is_some());
        window
            .update(&mut cx, |app, _, cx| app.open_website_link(link, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("compare-picture-b").is_none());
        click(&mut cx, "compare-edit");
        click(&mut cx, "compare-paste-link");
        assert!(cx.debug_bounds("compare-picture-b").is_some());

        let restored = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.catalog = Some(crate::catalog::Catalog::parse(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.restore_activity_session(
                crate::app::session::ActivitySession::decode(&saved).unwrap(),
                cx,
            );
            app
        });
        cx.run_until_parked();
        restored
            .update(&mut cx, |app, _, _| {
                assert!(app.compare.expanded);
                assert_eq!(
                    app.comparison_options().paired_arrangement,
                    PairedArrangement::Stacked
                );
                assert!(matches!(
                    &app.compare.result,
                    Some(Ok(Comparison::Pair(PairedPictures::Independent([
                        Some(_),
                        Some(_)
                    ]))))
                ));
            })
            .unwrap();

        let mut session: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert!(session["view"]["Compare"].get("difference_open").is_none());
        session["view"]["Compare"]["difference_open"] = serde_json::Value::Bool(true);
        restored
            .update(&mut cx, |app, _, cx| {
                use crate::app::session::ActivitySession;
                app.restore_activity_session(
                    ActivitySession::decode(&session.to_string()).unwrap(),
                    cx,
                );
            })
            .unwrap();
        cx.run_until_parked();
        restored
            .update(&mut cx, |app, _, _| {
                assert!(app.compare.expanded);
                assert!(app.compare.uses_paired_charts());
                assert!(matches!(
                    &app.compare.result,
                    Some(Ok(Comparison::Pair(PairedPictures::Independent([
                        Some(_),
                        Some(_)
                    ]))))
                ));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn saved_comparison_reopens_the_zoomed_view_after_restart(cx: &mut TestAppContext) {
        use crate::api::parse_plot;
        use crate::comparison::Comparison;

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let raw =
            serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                .unwrap();
        let fixture = parse_plot(&raw).unwrap();
        let curves = || Comparison::Curves(Box::new([fixture.clone(), fixture.clone()]));
        let initial = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            let catalog: crate::catalog::Catalog =
                serde_json::from_str(crate::catalog::FIXTURE).unwrap();
            app.compare.selections = [
                catalog
                    .measurements("A & B / One")
                    .find(|measurement| measurement.version == "v2_eq"),
                catalog.default_measurement("Other Two"),
            ];
            app.page = Page::Compare;
            app.catalog = Some(catalog);
            app.catalog_load = LoadState::Loaded;
            app.compare.graph = "CEA2034";
            app.compare.presentation = super::Presentation::Paired;
            let defaults = app.graph_defaults(app.compare.graph);
            app.compare.display = PlotOverrides::between(
                defaults,
                GraphDisplayOptions {
                    trend: false,
                    ..defaults
                },
            );
            app.compare.result = Some(Ok(curves()));
            app
        });
        cx.simulate_window_resize(initial.into(), size(px(390.0), px(844.0)));
        let mut phone = VisualTestContext::from_window(initial.into(), cx);
        phone.run_until_parked();
        click(&mut phone, "compare-full-screen");
        click(&mut phone, "compare-difference-view");
        click(&mut phone, "plot-inspect-toggle");
        click(&mut phone, "compare-zoom-in");
        initial
            .update(&mut phone, |app, _, _| {
                app.compare.hidden.insert("Sound Power".into());
            })
            .unwrap();
        click(&mut phone, "plot-values-toggle");
        let (cursor, range) = initial
            .update(&mut phone, |app, _, _| {
                assert!(app.compare.difference_open);
                (
                    app.active_frequency_cursor().unwrap(),
                    app.visible_frequency_range().unwrap(),
                )
            })
            .unwrap();
        click(&mut phone, "compare-saved-panel");
        click(&mut phone, "save-current");
        click(&mut phone, "saved-view-name");
        phone.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        phone.simulate_input("  Listening room  ");
        phone.run_until_parked();
        click(&mut phone, "confirm-save");
        assert!(phone.debug_bounds("saved-comparison-0").is_some());
        click(&mut phone, "navigation-back");
        assert!(phone.debug_bounds("plot-values-list").is_some());
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Compare;
            app.catalog = Some(serde_json::from_str(crate::catalog::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.edit_plot_defaults(Some(PlotFamily::Spinorama), |options| {
                options.text_size = PlotTextSize::Large;
            });
            app.compare.saved.open = true;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "compare-open-saved");
        assert!(cx.debug_bounds("saved-comparison-0").is_some());
        window
            .update(&mut cx, |app, _, cx| {
                let saved = app.local_state.values().comparisons["Listening room"].clone();
                app.reopen_comparison(&saved, cx).unwrap();
                // Finish the saved view's request with the same comparison curves.
                app.compare.generation += 1;
                app.finish_comparison_load(Ok(curves()), cx);
                let restored = app.compare.request().unwrap();
                assert_eq!(restored.graph, "CEA2034");
                assert_eq!(restored.measurements[0].origin, "Vendors-A & B");
                assert_eq!(restored.measurements[0].version, "v2_eq");
                assert_eq!(restored.measurements[1].speaker, "Other Two");
                assert!(!app.comparison_options().trend);
                assert_eq!(app.comparison_options().text_size, PlotTextSize::default());
                assert_eq!(app.compare.presentation, super::Presentation::Paired);
                assert!(app.graph_options.trend);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("compare-difference-view").is_some());
        assert!(cx.debug_bounds("plot-values-list").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.compare.difference_open);
                assert_eq!(app.active_frequency_cursor(), Some(cursor));
                assert_eq!(app.visible_frequency_range(), Some(range));
                assert!(app.compare.hidden.contains("Sound Power"));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn compare_chooses_each_origin_and_its_versions_independently(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Compare;
            app.catalog = Some(serde_json::from_str(crate::catalog::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        for (speaker, origin, version) in [
            (
                "compare-speaker-a",
                "compare-origin-0-trigger",
                "compare-version-0-trigger",
            ),
            (
                "compare-speaker-b",
                "compare-origin-1-trigger",
                "compare-version-1-trigger",
            ),
        ] {
            let field = cx.debug_bounds(speaker).unwrap();
            let source = cx.debug_bounds(origin).unwrap();
            let version = cx.debug_bounds(version).unwrap();
            assert!(field.right() <= source.left() && source.right() <= version.left());
            assert!(source.center().y >= field.top() && source.center().y <= field.bottom());
        }
        click(&mut cx, "compare-speaker-a");
        click(&mut cx, "compare-speaker-a-option-0");
        click(&mut cx, "compare-speaker-b");
        cx.simulate_input("Other Two");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        click(&mut cx, "compare-origin-0-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        click(&mut cx, "compare-version-0-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                let [a, b] = app.compare.request().unwrap().measurements;
                assert_eq!(
                    (a.speaker.as_str(), a.origin.as_str(), a.version.as_str()),
                    ("A & B / One", "ASR", "v1_eq")
                );
                assert_eq!(
                    (b.speaker.as_str(), b.origin.as_str(), b.version.as_str()),
                    ("Other Two", "ASR", "asr")
                );
            })
            .unwrap();
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        cx.run_until_parked();
        for ids in [
            [
                "compare-speaker-a",
                "compare-origin-0-trigger",
                "compare-version-0-trigger",
            ],
            [
                "compare-speaker-b",
                "compare-origin-1-value",
                "compare-version-1-value",
            ],
        ] {
            let [model, origin, version] = ids.map(|id| cx.debug_bounds(id).expect(id));
            assert!(model.right() <= origin.left() && origin.right() <= version.left());
            assert!(version.right() <= px(320.0));
            assert!(model.top() <= version.center().y && model.bottom() >= version.center().y);
        }
        click(&mut cx, "breadcrumb-home");
        assert!(cx.debug_bounds("browse-search").is_some());
    }

    #[gpui::test]
    async fn compare_opens_from_browse_and_selects_a_measurement_on_a_phone(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx).with_safe_area(|| gpui::Edges {
                bottom: px(24.0),
                ..gpui::Edges::default()
            });
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::catalog::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        let recreated = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::catalog::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        let mut restored_cx = VisualTestContext::from_window(recreated.into(), cx);
        restored_cx.simulate_window_resize(recreated.into(), size(px(680.0), px(360.0)));
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "open-compare");
        click(&mut cx, "compare-speaker-a");
        cx.simulate_input("one a & b");
        cx.simulate_keystrokes("enter");

        let selection = window
            .update(&mut cx, |app, _, _| app.compare.selections[0].clone())
            .unwrap()
            .unwrap();
        assert_eq!(selection.speaker, "A & B / One");
        assert_eq!(selection.origin, "Vendors-A & B");
        assert_eq!(selection.version, "v2");
        assert!(cx.debug_bounds("compare-version-0-trigger").is_some());

        click(&mut cx, "compare-graph-trigger");
        cx.simulate_keystrokes("down enter");
        let graph = window
            .update(&mut cx, |app, _, _| app.compare.graph)
            .unwrap();
        assert_eq!(graph, "CEA2034 Normalized");
        let raw =
            serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                .unwrap();
        let mut plot = crate::api::parse_plot(&raw).unwrap();
        plot.layout.annotations.push(crate::types::Annotation {
            text: "Reference reviewer note".into(),
            x: 40.0,
            y: 73.0,
            ..Default::default()
        });
        let mut other = plot.clone();
        other.layout.annotations[0].text = "Alternate reviewer note".into();
        window
            .update(&mut cx, |app, _, cx| {
                app.compare.selections[1] = app
                    .catalog
                    .as_ref()
                    .unwrap()
                    .default_measurement("Other Two");
                app.compare.result = Some(Ok(super::Comparison::Curves(Box::new([
                    plot.clone(),
                    other,
                ]))));
                app.edit_comparison_display(cx, |options| options.annotations = true);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let chart = cx
            .debug_bounds("compare-native-overlay")
            .expect("native overlay is rendered");
        assert!(chart.size.width <= px(390.0));
        assert!(chart.bottom() <= px(844.0));
        click(&mut cx, "frequency-cursor-area");
        let frequency = window
            .update(&mut cx, |app, _, _| app.active_frequency_cursor())
            .unwrap();
        assert!(frequency.is_some_and(|frequency| (500.0..800.0).contains(&frequency)));
        click(&mut cx, "compare-edit");
        assert!(cx.debug_bounds("compare-version-0-trigger").is_some());
        assert!(cx.debug_bounds("compare-native-overlay").is_some());
        click(&mut cx, "compare-edit");
        assert!(cx.debug_bounds("compare-native-overlay").is_some());
        assert_eq!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap(),
            frequency
        );
        click(&mut cx, "compare-paired-view");
        let a = cx.debug_bounds("compare-paired-a").expect("chart A");
        let b = cx.debug_bounds("compare-paired-b").expect("chart B");
        assert!(a.bottom() < b.top());
        assert_eq!(a.left(), b.left());

        let mut at = b.center();
        at.x = b.left() + b.size.width * 0.65;
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let paired_frequency = window
            .update(&mut cx, |app, _, _| app.active_frequency_cursor())
            .unwrap();
        assert!(paired_frequency.is_some_and(|f| f > 1000.0));

        let read_pair = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| {
                    (
                        app.compare.request().unwrap().measurements,
                        app.active_frequency_cursor(),
                    )
                })
                .unwrap()
        };
        let (original, cursor) = read_pair(&mut cx);
        click(&mut cx, "compare-swap");
        assert_eq!(
            read_pair(&mut cx),
            ([original[1].clone(), original[0].clone()], cursor)
        );
        click(&mut cx, "compare-swap");
        assert_eq!(read_pair(&mut cx), (original, cursor));

        let (range, field) = window
            .update(&mut cx, |app, _, _| {
                (
                    app.visible_frequency_range().unwrap(),
                    app.compare
                        .inspection
                        .bounds_for(FrequencyField::Secondary)
                        .get()
                        .unwrap(),
                )
            })
            .unwrap();
        cx.simulate_event(gpui::PinchEvent {
            position: at,
            delta: 1.0,
            phase: gpui::TouchPhase::Moved,
            modifiers: Modifiers::default(),
        });
        cx.run_until_parked();
        let zoomed = window
            .update(&mut cx, |app, _, _| app.visible_frequency_range().unwrap())
            .unwrap();
        assert!(zoomed.0 > range.0 && zoomed.1 < range.1);
        assert!(field.contains(&at));

        click(&mut cx, "plot-values-toggle");
        assert!(cx.debug_bounds("plot-values-list").is_some());
        click(&mut cx, "compare-step-up");
        let stepped = window
            .update(&mut cx, |app, _, _| app.active_frequency_cursor())
            .unwrap();
        assert!(stepped.unwrap() > paired_frequency.unwrap());
        click(&mut cx, "plot-values-toggle");

        click(&mut cx, "compare-full-screen");
        assert!(cx.debug_bounds("compare-edit").is_none());
        let a = cx.debug_bounds("compare-paired-a").unwrap();
        let b = cx.debug_bounds("compare-paired-b").unwrap();
        for bounds in [a, b] {
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            assert!(
                (width - height * super::super::gallery::FIGURE_ASPECT_RATIO).abs() < 2.,
                "Paired figure {bounds:?}"
            );
        }
        assert!(a.bottom() < b.top() && b.bottom() <= px(844.0));
        click(&mut cx, "compare-notes-toggle");
        assert!(cx.debug_bounds("compare-notes-list").unwrap().bottom() <= px(844.0));
        assert!(cx.debug_bounds("compare-paired-a").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(
                tree.contains("Reference reviewer note · A · A & B / One"),
                "{tree}"
            );
            assert!(
                tree.contains("Alternate reviewer note · B · Other Two"),
                "{tree}"
            );
        }
        click(&mut cx, "compare-notes-toggle");
        assert!(cx.debug_bounds("compare-paired-a").is_some());

        click(&mut cx, "compare-display");
        assert!(cx.debug_bounds("compare-splrange-trigger").is_some());
        assert!(
            cx.debug_bounds("compare-paired-arrangement-trigger")
                .is_some()
        );
        pick(&mut cx, "compare-legend-labels-trigger", 2);
        pick(&mut cx, "compare-text-size-trigger", 1);
        pick(&mut cx, "compare-line-width-trigger", 1);
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.comparison_options().text_size, PlotTextSize::Large);
                assert_eq!(app.comparison_options().line_width, PlotLineWidth::Thick);
                assert_eq!(
                    app.graph_defaults(app.compare.graph).text_size,
                    PlotTextSize::Standard
                );
                assert_eq!(app.active_frequency_cursor(), stepped);
                assert_eq!(app.visible_frequency_range(), Some(zoomed));
                let plot_width = |field| {
                    app.compare
                        .inspection
                        .bounds_for(field)
                        .get()
                        .unwrap()
                        .size
                        .width
                };
                let left = plot_width(FrequencyField::Primary);
                assert!(left >= px(250.0), "Paired plot uses only {left:?}");
                assert_eq!(plot_width(FrequencyField::Secondary), left);
            })
            .unwrap();

        cx.simulate_window_resize(window.into(), size(px(680.0), px(360.0)));
        cx.run_until_parked();
        let panel = cx.debug_bounds("compare-display-panel").unwrap();
        assert!(panel.right() <= px(680.0) && panel.bottom() <= px(360.0));
        let change_arrangement = |cx: &mut VisualTestContext| {
            pick(cx, "compare-paired-arrangement-trigger", 1);
        };
        change_arrangement(&mut cx);
        let a = cx.debug_bounds("compare-paired-a").unwrap();
        let b = cx.debug_bounds("compare-paired-b").unwrap();
        assert_eq!(a.left(), b.left());
        assert!(a.bottom() < b.top());
        change_arrangement(&mut cx);
        cx.simulate_window_resize(window.into(), size(px(580.0), px(360.0)));
        cx.run_until_parked();
        let a = cx.debug_bounds("compare-paired-a").unwrap();
        let b = cx.debug_bounds("compare-paired-b").unwrap();
        assert_eq!(a.top(), b.top());
        assert!(a.right() < b.left());
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        let a = cx.debug_bounds("compare-paired-a").unwrap();
        let b = cx.debug_bounds("compare-paired-b").unwrap();
        assert_eq!(a.left(), b.left());
        assert!(b.top() > a.bottom());
        change_arrangement(&mut cx);
        cx.simulate_window_resize(window.into(), size(px(680.0), px(360.0)));
        cx.run_until_parked();
        click(&mut cx, "display-curves");
        let curves = cx.debug_bounds("plot-curve-list").unwrap();
        assert!(curves.bottom() <= px(360.0), "{curves:?}");
        assert!(cx.debug_bounds("compare-paired-a").is_none());
        click(&mut cx, "plot-curve-0");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.compare.hidden.contains("A · On Axis"));
                assert!(!app.compare.hidden.contains("B · On Axis"));
                assert_eq!(app.active_frequency_cursor(), stepped);
                assert_eq!(app.visible_frequency_range(), Some(zoomed));
            })
            .unwrap();
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Show A · On Axis"), "{tree}");
            assert!(!tree.contains("Saved comparisons"), "{tree}");
        }
        let first = cx.debug_bounds("plot-curve-0").unwrap();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: curves.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-160.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-curve-0").unwrap().top() < first.top());
        click(&mut cx, "display-curves");
        click(&mut cx, "save-family-display");
        assert!(cx.debug_bounds("compare-display-panel").is_none());
        window
            .update(&mut cx, |app, _, _| {
                let defaults = app.comparison_defaults(app.compare.graph);
                assert_eq!(defaults.text_size, PlotTextSize::Large);
                assert_eq!(defaults.line_width, PlotLineWidth::Thick);
                assert_eq!(defaults.legend_labels, crate::types::LegendLabels::Short);
                assert_eq!(app.comparison_options(), defaults);
                assert_eq!(app.active_frequency_cursor(), stepped);
                assert_eq!(app.visible_frequency_range(), Some(zoomed));
            })
            .unwrap();

        let a = cx.debug_bounds("compare-paired-a").unwrap();
        let b = cx.debug_bounds("compare-paired-b").unwrap();
        assert_eq!(a.top(), b.top());
        assert!(a.right() < b.left() && b.right() <= px(680.0));
        assert!(b.bottom() < px(360.0));
        click(&mut cx, "plot-values-toggle");
        assert!(cx.debug_bounds("plot-values-list").unwrap().bottom() <= px(360.0));
        let session = window
            .update(&mut cx, |app, _, _| {
                app.activity_session().unwrap().encode().unwrap()
            })
            .unwrap();
        recreated
            .update(&mut restored_cx, |app, _, cx| {
                let session = super::super::session::ActivitySession::decode(&session).unwrap();
                app.restore_activity_session(session, cx);
            })
            .unwrap();
        restored_cx.run_until_parked();
        recreated
            .update(&mut restored_cx, |app, _, cx| {
                assert_eq!(app.page, Page::Compare);
                assert_eq!(app.compare.request().unwrap().measurements[0], selection);
                assert!(app.compare.expanded);
                assert_eq!(app.compare.presentation, super::Presentation::Paired);
                // The fixture supplies the response for this request.
                app.compare.generation = app.compare.generation.wrapping_add(1);
                app.compare.result = Some(Ok(super::Comparison::Curves(Box::new([
                    plot.clone(),
                    plot,
                ]))));
                cx.notify();
            })
            .unwrap();
        restored_cx.run_until_parked();
        assert!(restored_cx.debug_bounds("plot-values-list").is_some());
        click(&mut restored_cx, "plot-values-toggle");
        assert!(restored_cx.debug_bounds("compare-paired-a").is_some());
        assert!(restored_cx.debug_bounds("compare-paired-b").is_some());
        assert!(restored_cx.debug_bounds("compare-edit").is_none());
        recreated
            .update(&mut restored_cx, |app, _, _| {
                assert_eq!(app.active_frequency_cursor(), stepped);
                let (low, high) = app.visible_frequency_range().unwrap();
                for (restored, saved) in [(low, zoomed.0), (high, zoomed.1)] {
                    assert!((restored - saved).abs() <= saved * f64::EPSILON);
                }
            })
            .unwrap();
        click(&mut cx, "plot-values-toggle");
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        click(&mut cx, "compare-difference-view");
        assert!(cx.debug_bounds("compare-notes-toggle").is_none());
        assert!(
            cx.debug_bounds("compare-difference-chart")
                .unwrap()
                .bottom()
                <= px(844.0)
        );
        assert!(cx.debug_bounds("compare-paired-a").is_none());
        click(&mut cx, "compare-display");
        assert!(cx.debug_bounds("compare-splrange-trigger").is_none());
        assert!(cx.debug_bounds("compare-text-size-trigger").is_some());
        click(&mut cx, "display-curves");
        click(&mut cx, "plot-curve-0");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.compare.hidden.contains("On Axis"));
                assert!(app.compare.hidden.contains("A · On Axis"));
            })
            .unwrap();
        click(&mut cx, "plot-curve-0");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-curves-screen").is_none());
        assert!(cx.debug_bounds("plot-values-toggle").unwrap().right() <= px(390.0));
        click(&mut cx, "plot-values-toggle");
        assert!(cx.debug_bounds("plot-values-list").is_some());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("B − A, 0.00 dB"), "{tree}");
        }
        cx.simulate_window_resize(window.into(), size(px(680.0), px(360.0)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-values-list").unwrap().bottom() <= px(360.0));
        cx.simulate_window_resize(window.into(), size(px(540.0), px(320.0)));
        cx.run_until_parked();
        for mode in [
            "compare-difference-view",
            "compare-overlay-view",
            "compare-paired-view",
        ] {
            click(&mut cx, mode);
            let list = cx.debug_bounds("plot-values-list").expect(mode);
            let stepper = cx.debug_bounds("compare-step-down").unwrap();
            assert!(
                stepper.bottom() <= list.top(),
                "{mode}: {stepper:?}, {list:?}"
            );
            assert!(
                list.size.height >= px(40.0) && list.bottom() <= px(296.0),
                "{mode} values must fit above the safe area: {list:?}"
            );
        }
        let list = cx.debug_bounds("plot-values-list").unwrap();
        let stepper = cx.debug_bounds("compare-step-down").unwrap();
        let first = cx.debug_bounds("compare-value-row-0").unwrap();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: list.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-80.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("compare-value-row-0").unwrap().top() < first.top());
        assert_eq!(cx.debug_bounds("compare-step-down"), Some(stepper));
        cx.simulate_window_resize(window.into(), size(px(680.0), px(360.0)));
        cx.run_until_parked();
        click(&mut cx, "plot-values-toggle");
        click(&mut cx, "compare-paired-view");
        assert!(cx.debug_bounds("compare-paired-a").is_some());
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("compare-full-screen").is_some());

        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        cx.run_until_parked();
        let controls = cx.debug_bounds("compare-controls-pane").unwrap();
        let plot = cx.debug_bounds("compare-plot-pane").unwrap();
        assert!(controls.right() < plot.left());
        assert!(cx.debug_bounds("compare-graph-list").unwrap().right() < plot.left());
        let a = cx
            .debug_bounds("compare-paired-a")
            .expect("desktop chart A");
        let b = cx
            .debug_bounds("compare-paired-b")
            .expect("desktop chart B");
        assert_eq!(a.top(), b.top());
        assert!(a.right() < b.left());
        assert!(b.right() <= plot.right());
        click(&mut cx, "compare-overlay-view");
        assert!(cx.debug_bounds("compare-native-overlay").is_some());
        assert_eq!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap(),
            stepped
        );
        assert_eq!(
            window
                .update(&mut cx, |app, _, _| app.visible_frequency_range())
                .unwrap(),
            Some(zoomed)
        );
        click(&mut cx, "compare-reset-view");
        assert_eq!(
            window
                .update(&mut cx, |app, _, _| app.visible_frequency_range())
                .unwrap(),
            Some(range)
        );
        click(&mut cx, "breadcrumb-home");
        assert!(cx.debug_bounds("browse-search").is_some());
    }

    #[gpui::test]
    async fn desktop_compare_shows_categorized_graphs_normalized_toggle_and_live_options(
        cx: &mut TestAppContext,
    ) {
        use crate::analytics::FIXTURE;
        use crate::api::parse_plot;
        use crate::catalog::Catalog;
        use crate::comparison::Comparison;

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let raw =
            serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                .unwrap();
        let fixture = parse_plot(&raw).unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
            app.compare.selections = [
                catalog.default_measurement("A Pair"),
                catalog.default_measurement("B Single"),
            ];
            app.catalog = Some(catalog);
            app.catalog_load = LoadState::Loaded;
            app.page = Page::Compare;
            app.compare.graph = "CEA2034";
            app.compare.result = Some(Ok(Comparison::Curves(Box::new([
                fixture.clone(),
                fixture.clone(),
            ]))));
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        // Visible categorized graph list and live options sit beside the live chart.
        let list = cx.debug_bounds("compare-graph-list").expect("graph list");
        let plot = cx.debug_bounds("compare-plot-pane").expect("plot pane");
        assert!(list.right() < plot.left());
        assert!(cx.debug_bounds("compare-native-overlay").is_some());
        assert!(cx.debug_bounds("compare-trend").is_some());

        // Toggling Normalized switches CEA2034 -> CEA2034 Normalized while keeping the chart visible.
        click(&mut cx, "compare-normalized");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.compare.graph, "CEA2034 Normalized");
            })
            .unwrap();

        // Clicking a graph item directly switches graphs without a dropdown.
        click(&mut cx, "compare-graph-item-1");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.compare.graph, "On Axis");
            })
            .unwrap();
    }
}
