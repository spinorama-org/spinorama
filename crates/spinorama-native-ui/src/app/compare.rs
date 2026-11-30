use super::SpinoramaApp;
use super::catalogs::CatalogFreshness;
use super::frequency_interaction::{
    FrequencyField, FrequencyInspection, chart_notes, has_chart_notes,
};
use super::navigation::{Page, matching_speakers};
use super::published_picture::plot_picture;
use super::saved_views::{SavedKind, SavedViews};
use super::text_input::with_software_keyboard;
use crate::catalog::{Catalog, MeasurementRef};
use crate::comparison::{
    self, Comparison, ComparisonChart, DIFFERENCE_GRAPH, PairedPictures, PictureOptions,
    Presentation, Request,
};
use crate::links::{self, LinkAction};
use crate::preferences::{ComparisonView, PlotOverrides, SavedComparison};
use crate::render::{
    FrequencyCursor, frequency_domains, interactive_frequency_axis_height, legend::LegendLayout,
    primary_frequency_title, render_frequency_chart, secondary_frequency_title,
};
use crate::types::{
    GraphDisplayOptions, LegendPosition, LoadState, PairedArrangement, PlotData, SplRangeOption,
    graph_for_measurement,
};
use gpui::prelude::*;
use gpui::{
    AccessibleAction, App, Context, Div, ElementId, FontWeight, Rgba, Role, ScrollHandle, Stateful,
    Task, WeakEntity, div, point, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::Select;
use gpui_ui_kit::theme::{ThemeExt, ThemeVariant};
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, Input, SelectOption, Spinner, SpinnerSize};
use std::cell::{RefCell, RefMut};
use std::{collections::HashSet, rc::Rc};

// Keep the graph picker usable and leave enough width for side-by-side plots.
const COMPARE_CONTROLS_WIDTH: f32 = 264.0;
const COMPARE_PANE_GAP: f32 = 16.0;
const MIN_SIDE_PLOT_WIDTH: f32 = 684.0;
const COMPARE_CONTROL_ROW: f32 = 38.0;
const COMPARE_LABEL_ROW: f32 = 20.0;

pub(super) struct Compare {
    selections: [Option<MeasurementRef>; 2],
    pub(super) graph: &'static str,
    load_task: Option<Task<()>>,
    result: Option<Result<Comparison, String>>,
    picture_dark: Option<bool>,
    pub(super) inspection: FrequencyInspection,
    pub(super) hidden: HashSet<String>,
    prepared: RefCell<Option<(GraphDisplayOptions, ComparisonChart)>>,
    presentation: Presentation,
    pub(super) difference_open: bool,
    pub(super) display: PlotOverrides,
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Picker {
    Speaker(usize),
    Version(usize),
    Graph,
    Legend,
    Reference,
}

impl Compare {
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
            presentation: Presentation::default(),
            difference_open: false,
            display: PlotOverrides::default(),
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

    pub(super) fn clear_result(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.load_task = None;
        self.result = None;
        self.inspection.reset_view();
        self.hidden.clear();
        self.prepared.get_mut().take();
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

    fn toggle(&mut self, picker: Picker, open: bool) {
        if open {
            self.picker = Some(picker);
            self.query.clear();
        } else if self.picker == Some(picker) {
            self.picker = None;
        }
    }
}

impl SpinoramaApp {
    fn compare_controls_beside_plot(&self) -> bool {
        !self.compare.expanded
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
            && (self.compare.expanded || self.content_width > 680.0 || !self.compare.controls_open)
            && self.compare.picker.is_none()
            && matches!(self.compare.result, Some(Ok(Comparison::Curves(_))))
    }

    pub(super) fn comparison_display_available(&self) -> bool {
        self.compare.expanded
            && (self.comparison_interactive() || self.comparison_has_paired_pictures())
    }

    pub(super) fn comparison_has_paired_pictures(&self) -> bool {
        matches!(self.compare.result, Some(Ok(Comparison::Pair(_))))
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
        let options = options.without_paired_arrangement();
        let mut cache = self.compare.prepared.borrow_mut();
        if cache.as_ref().is_some_and(|(cached, _)| *cached != options) {
            *cache = None;
        }
        RefMut::map(cache, |cache| {
            &mut cache
                .get_or_insert_with(|| (options, ComparisonChart::new(plots, def, &options)))
                .1
        })
    }

    pub(super) fn set_comparison_expanded(&mut self, expanded: bool) {
        self.compare.expanded = expanded;
        self.compare.saved_panel = false;
        if !expanded {
            self.compare.difference_open = false;
        }
        self.close_display_panel();
        self.compare.picker = None;
        self.compare.inspection.set_notes_open(false);
    }

    pub(super) fn comparison_options(&self) -> GraphDisplayOptions {
        self.compare
            .display
            .apply(self.graph_defaults(self.compare.graph))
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
        if !matches!(&self.compare.result, Some(Ok(Comparison::Curves(_)))) {
            self.compare.clear_result();
        }
    }

    fn edit_comparison_display(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut GraphDisplayOptions),
    ) {
        let defaults = self.graph_defaults(self.compare.graph);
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
        let current = self.comparison_options();
        if previous.group_delay != current.group_delay {
            self.compare.inspection.set_notes_open(false);
            self.compare.difference_open = false;
        }
        if previous.without_paired_arrangement() != current.without_paired_arrangement()
            && !matches!(&self.compare.result, Some(Ok(Comparison::Curves(_))))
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

    pub(super) fn render_speaker_actions(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .pb_3()
            .when(self.catalog.is_some(), |el| {
                el.child(
                    div()
                        .id("speaker-info-area")
                        .debug_selector(|| "open-speaker-info".into())
                        .child(
                            Button::new(
                                "open-speaker-info",
                                self.tr(crate::strings::Text::DataAndEq),
                            )
                            .on_click_event(cx.listener(
                                |app, _, _, cx| {
                                    app.page = Page::SpeakerInfo;
                                    cx.notify();
                                },
                            )),
                        ),
                )
            })
            .child(
                Button::new(
                    "compare-current-speaker",
                    self.tr(crate::strings::Text::CompareThisMeasurement),
                )
                .on_click_event(cx.listener(|app, _, _, cx| {
                    app.compare.selections[0] = app
                        .catalog
                        .as_ref()
                        .and_then(|catalog| app.current_catalog_measurement(catalog));
                    app.compare.clear_result();
                    app.open_explore(Page::Compare, cx);
                })),
            )
            .child(
                Button::new(
                    "similar-current-speaker",
                    self.tr(crate::strings::Text::FindSimilarSpeakers),
                )
                .on_click_event(cx.listener(|app, _, _, cx| app.open_explore(Page::Similar, cx))),
            )
            .when_some(self.selected_speaker.clone(), |el, name| {
                let price = self
                    .catalog
                    .as_ref()
                    .and_then(|catalog| catalog.summaries().find(|summary| summary.name == name))
                    .and_then(|summary| summary.value(crate::catalog::Metric::Price));
                el.child(self.render_collection_buttons("speaker", name, price, cx))
            })
            .when(self.selected_speaker.is_some(), |el| {
                el.child(
                    Button::new(
                        "eq-current-speaker",
                        self.tr(crate::strings::Text::EqPresets),
                    )
                    .on_click_event(cx.listener(|app, _, _, cx| {
                        app.open_eq(crate::eq::EqKind::Speaker, app.selected_speaker.clone(), cx);
                    })),
                )
            })
            .when(self.has_curve_data(), |el| {
                #[cfg(not(target_family = "wasm"))]
                let el = el.child(
                    Button::new(
                        "generate-eq",
                        if self.eq.generating {
                            "Generating EQ…"
                        } else {
                            "Generate EQ"
                        },
                    )
                    .on_click_event(cx.listener(|app, _, window, cx| {
                        app.generate_eq_on_device(window, cx);
                    })),
                );
                let status = self.data_export_status.clone();
                el.child(
                    div()
                        .id("export-data-csv-area")
                        .debug_selector(|| "export-data-csv".into())
                        .child(
                            Button::new("export-data-csv-button", "Export CSV").on_click_event(
                                cx.listener(|app, _, window, cx| {
                                    app.export_current_data(
                                        super::data_export::DataFormat::Csv,
                                        window,
                                        cx,
                                    );
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .id("export-data-json-area")
                        .debug_selector(|| "export-data-json".into())
                        .child(
                            Button::new("export-data-json-button", "Export JSON").on_click_event(
                                cx.listener(|app, _, window, cx| {
                                    app.export_current_data(
                                        super::data_export::DataFormat::Json,
                                        window,
                                        cx,
                                    );
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .id("export-data-pdf-area")
                        .debug_selector(|| "export-data-pdf".into())
                        .child(
                            Button::new("export-data-pdf-button", "Export PDF").on_click_event(
                                cx.listener(|app, _, window, cx| {
                                    app.export_pdf_report(window, cx);
                                }),
                            ),
                        ),
                )
                .when_some(status, |el, status| el.child(div().text_sm().child(status)))
            })
    }

    pub(super) fn open_explore(&mut self, page: Page, cx: &mut Context<Self>) {
        if page == Page::Similar {
            if self.page != Page::Similar {
                self.similar.back = self.page;
            }
            if self.page == Page::Speaker
                && let Some(name) = self.selected_speaker.clone()
            {
                self.similar.select_reference(name);
            }
            if let Some(catalog) = &self.catalog {
                self.similar.seed_reference(catalog);
            }
        } else if page == Page::Compare && self.page != Page::Compare {
            self.compare.return_to = self.page;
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

    pub(super) fn close_comparison_picker(&mut self) {
        self.compare.picker = None;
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
        self.catalog = Some(catalog);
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
            static_images: request.static_images(self.catalog.as_ref()),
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
                Some((options, ComparisonChart::new(curves, def, &options)))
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
            PlotOverrides::between(self.graph_defaults(request.graph), saved.options)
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
                PlotOverrides::between(self.graph_defaults(selection.graph), view.saved.options)
            })
        });
        self.compare.presentation =
            session.map_or(selection.presentation, |view| view.saved.presentation);
        self.show_comparison(session.map(|session| &session.view), cx);
        Ok(())
    }

    fn show_comparison(&mut self, view: Option<&ComparisonView>, cx: &mut Context<Self>) {
        self.compare.controls_open = false;
        self.set_comparison_expanded(view.is_some_and(|view| view.expanded));
        self.compare.scroll.set_offset(point(px(0.0), px(0.0)));
        self.compare.saved.name = None;
        self.load_comparison(cx);
        if let Some(view) = view {
            self.compare.difference_open = view.expanded && view.difference_open;
            self.compare.inspection.restore(view.inspection);
            self.compare.hidden.extend(view.hidden.iter().cloned());
        }
    }

    pub(super) fn open_measurement_comparison(&mut self, request: Request, cx: &mut Context<Self>) {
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
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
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
            .children(self.render_display_panel(cx))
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
        let design = cx.design();
        let beside = self.compare_controls_beside_plot();
        let wide = self.content_width > 680.0 && !beside;
        let request = self.compare.request();
        let compact = !beside && !wide && request.is_some();
        let editing = self.compare.controls_open;
        let options = self.comparison_options();
        let native_curves = matches!(self.compare.result, Some(Ok(Comparison::Curves(_))));
        let phase = self.comparison_phase_controls();
        let group_delay = phase.group_delay && options.group_delay;
        let result = |cx: &mut Context<Self>| {
            div()
                .text_color(theme.text_secondary)
                .child(self.render_comparison_result(cx))
        };
        if let Some(request) = request.filter(|_| compact && !editing) {
            let paired = (self.compare.uses_paired_charts() && native_curves)
                || matches!(self.compare.result, Some(Ok(Comparison::Pair(_))));
            return div()
                .flex()
                .flex_col()
                .gap(px(design.spacing.control_gap))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("compare-compact-graph")
                                .role(Role::Heading)
                                .aria_level(2)
                                .aria_label(request.graph)
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(request.graph),
                        )
                        .child(self.compare_link_button(true, cx))
                        .child(self.compare_edit_button(false, cx)),
                )
                .when(!paired, |el| {
                    el.children(request.measurements.iter().enumerate().map(
                        |(index, measurement)| {
                            div()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(native_curves, |el| {
                                    el.child(comparison_swatch(
                                        comparison::side_color(options.palette, index).to_rgba(),
                                        index == 1,
                                    ))
                                })
                                .child(comparison_label(index, measurement).min_w_0().text_sm())
                        },
                    ))
                })
                .child(result(cx));
        }
        let copy = self.compare_link_button(false, cx);
        let paste = Self::plot_control_action(
            "compare-paste-link",
            Button::new(
                "compare-paste-link",
                self.tr(crate::strings::Text::PasteLink),
            ),
            "Paste link",
            cx,
            |app, _, cx| app.paste_comparison(cx),
        );
        let controls = div()
            .flex()
            .flex_col()
            .gap(px(design.spacing.section_gap))
            .when(compact, |el| el.child(self.compare_edit_button(true, cx)))
            .child(
                div()
                    .flex()
                    .gap(px(design.spacing.control_gap))
                    .when(!wide, |el| el.flex_col())
                    .child(self.render_side(0, cx))
                    .child(self.render_side(1, cx)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(wide, |el| el.items_end())
                    .when(!wide, |el| el.flex_col())
                    .child(div().flex_1().min_w_0().child(self.graph_select(cx)))
                    .child(div().flex().gap_2().child(copy).child(paste)),
            )
            .when_some(self.compare.link_error.clone(), |el, error| {
                el.child(div().text_color(theme.text_secondary).child(error))
            })
            .child(self.render_saved_views(SavedKind::Comparison, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_2()
                    .children(
                        [
                            ("compare-trend", "Trend", options.trend),
                            ("compare-zones", "Zones", options.zones),
                            ("compare-annotations", "Annotations", options.annotations),
                        ]
                        .map(|(id, label, selected)| {
                            Self::plot_control_action(
                                id,
                                Button::new(id, label).selected(selected),
                                format!("{label}, {}", if selected { "on" } else { "off" }),
                                cx,
                                move |app, _, cx| {
                                    app.edit_comparison_display(cx, |options| match id {
                                        "compare-trend" => options.trend = !options.trend,
                                        "compare-zones" => options.zones = !options.zones,
                                        _ => options.annotations = !options.annotations,
                                    });
                                },
                            )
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
                        el.children(toggles.into_iter().filter_map(
                            |(id, label, active, supported)| {
                                supported.then(|| {
                                    Self::plot_control_action(
                                        id,
                                        Button::new(id, label).variant(if active {
                                            ButtonVariant::Primary
                                        } else {
                                            ButtonVariant::Secondary
                                        }),
                                        format!("{label}, {}", if active { "on" } else { "off" }),
                                        cx,
                                        move |app, _, cx| {
                                            app.edit_comparison_display(cx, |options| match id {
                                                "compare-group-delay" => {
                                                    options.group_delay = !active
                                                }
                                                "compare-phase" => options.phase = !active,
                                                "compare-phase-wrap" => {
                                                    options.phase_wrap = !active
                                                }
                                                _ => options.phase_remove_delay = !active,
                                            });
                                        },
                                    )
                                })
                            },
                        ))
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
                            ),
                            "Reset display",
                            cx,
                            |app, _, cx| {
                                app.set_comparison_display(PlotOverrides::default(), cx);
                            },
                        ))
                    }),
            );
        if beside {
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
                        .child(result(cx)),
                )
        } else {
            controls.when(!compact, |el| el.child(result(cx)))
        }
    }

    fn compare_edit_button(&self, editing: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if editing {
            "Show comparison"
        } else {
            "Edit comparison"
        };
        Self::plot_control(
            "compare-edit",
            Button::new("compare-edit", label),
            label,
            cx,
            |app| {
                app.compare.controls_open = !app.compare.controls_open;
                app.compare.picker = None;
                app.compare.inspection.clear_plot_fields();
                app.compare.scroll.set_offset(point(px(0.0), px(0.0)));
            },
        )
    }

    fn compare_legend_select(&self, options: GraphDisplayOptions, cx: &Context<Self>) -> Select {
        let app = cx.entity().downgrade();
        let select = Select::new("compare-legend")
            .label(self.tr(crate::strings::Text::Legend))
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
        self.control_select(select, Picker::Legend, current, cx)
    }

    fn compare_link_button(&self, compact: bool, cx: &mut Context<Self>) -> Stateful<Div> {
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
            .label(self.tr(crate::strings::Text::Graph))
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
                        } else if app.compare.graph != graph {
                            app.compare.graph = graph;
                            app.compare.display = PlotOverrides::default();
                            app.load_comparison(cx);
                        } else {
                            cx.notify();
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
                self.compare.selections[side] = self
                    .catalog
                    .as_ref()
                    .and_then(|catalog| catalog.default_measurement(&name));
                self.load_comparison(cx);
            }
            Picker::Reference => self.similar.select_reference(name),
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
        let opened = self.compare.picker == Some(picker);
        let choice = model.unwrap_or("Choose a speaker").to_owned();
        let options: Vec<gpui_ui_kit::ComboboxOption> = if opened {
            self.catalog
                .iter()
                .flat_map(|catalog| {
                    catalog.names().filter(move |name| {
                        picker != Picker::Reference || catalog.neighbors(name).next().is_some()
                    })
                })
                .map(|name| gpui_ui_kit::ComboboxOption::new(name.to_owned(), name.to_owned()))
                .collect()
        } else {
            Vec::new()
        };
        let app = cx.entity().downgrade();
        let toggle = app.clone();
        let highlight = app.clone();
        let query_app = app.clone();
        div().flex().flex_col().gap_2().child(
            div()
                .id(format!("{id}-area"))
                .debug_selector(move || id.to_string())
                // The embedded Input swallows Enter/Escape before
                // the Combobox sees them; handle both in capture.
                .capture_key_down(cx.listener(
                    move |app, event: &gpui::KeyDownEvent, _window, cx| {
                        match event.keystroke.key.as_str() {
                            "enter" if app.compare.picker == Some(picker) => {
                                let names: Vec<String> = app
                                    .catalog
                                    .iter()
                                    .flat_map(|catalog| {
                                        catalog.names().filter(|name| {
                                            picker != Picker::Reference
                                                || catalog.neighbors(name).next().is_some()
                                        })
                                    })
                                    .map(str::to_owned)
                                    .collect();
                                let matches = matching_speakers(
                                    names.iter().map(String::as_str),
                                    &app.compare.query,
                                );
                                let index = app.menu_highlight.unwrap_or(0);
                                if let Some(name) = matches.get(index).cloned() {
                                    app.select_model(picker, name, cx);
                                    cx.stop_propagation();
                                }
                            }
                            "escape" if app.compare.picker == Some(picker) => {
                                app.compare.toggle(picker, false);
                                cx.stop_propagation();
                                cx.notify();
                            }
                            _ => {}
                        }
                    },
                ))
                .child(
                    gpui_ui_kit::Combobox::new(id)
                        .label(label)
                        .placeholder(choice)
                        .options(options)
                        .selected(model.map(gpui::SharedString::from))
                        .query(self.compare.query.clone())
                        .is_open(opened)
                        .highlighted_index(self.menu_highlight.or(Some(0)))
                        .empty_text("No matching speakers.")
                        .filter(|query, option| {
                            let name = option.label.to_lowercase();
                            query
                                .to_lowercase()
                                .split_whitespace()
                                .all(|word| name.contains(word))
                        })
                        .on_highlight(move |index, _, cx| {
                            let _ = highlight.update(cx, |app, _| app.menu_highlight = Some(index));
                        })
                        .on_query_change(move |text, _, cx| {
                            let _ = query_app.update(cx, |app, cx| {
                                app.compare.query = text.to_string();
                                app.menu_highlight = Some(0);
                                cx.notify();
                            });
                        })
                        .on_toggle(move |open, _, cx| {
                            let _ = toggle.update(cx, |app, cx| {
                                app.compare.toggle(picker, open);
                                if open {
                                    app.menu_highlight = Some(0);
                                }
                                cx.notify();
                            });
                        })
                        .on_select(move |value, _, cx| {
                            let _ = app.update(cx, |app, cx| {
                                app.select_model(picker, value.to_string(), cx);
                            });
                        }),
                ),
        )
    }

    fn render_side(&self, side: usize, cx: &mut Context<Self>) -> Div {
        let select = &self.compare.selections[side];
        let model = select
            .as_ref()
            .map(|measurement| measurement.speaker.as_str());
        let measurements: Vec<_> = self
            .catalog
            .as_ref()
            .zip(model)
            .map(|(catalog, name)| catalog.measurements(name).collect())
            .unwrap_or_default();
        let (id, label) = [
            ("compare-speaker-a", "Speaker A"),
            ("compare-speaker-b", "Speaker B"),
        ][side];
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.speaker_picker(Picker::Speaker(side), id, label, model, cx))
            .when_some(select.as_ref(), |el, selection| {
                let app = cx.entity().downgrade();
                let current = measurements
                    .iter()
                    .position(|m| m.version == selection.version)
                    .unwrap_or_default();
                let choices = measurements
                    .iter()
                    .map(|m| SelectOption::new(m.version.clone(), m.label()))
                    .collect();
                let select = Select::new(ElementId::NamedInteger(
                    "compare-version".into(),
                    side as u64,
                ))
                .aria_label(if side == 0 {
                    "Speaker A origin and version"
                } else {
                    "Speaker B origin and version"
                })
                .options(choices)
                .selected(selection.version.clone())
                .on_change(move |value, _, cx| {
                    let _ = app.update(cx, |app, cx| {
                        if let Some(measurement) =
                            measurements.iter().find(|m| m.version == value.as_ref())
                        {
                            app.compare.selections[side] = Some(measurement.clone());
                            app.compare.picker = None;
                            app.load_comparison(cx);
                        }
                    });
                });
                el.child(self.control_select(select, Picker::Version(side), current, cx))
            })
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
            .when(picture_layout, |el| {
                el.child(
                    div()
                        .id("compare-picture-layout")
                        .flex()
                        .items_center()
                        .gap_1()
                        .when(expanded, |el| el.h(px(COMPARE_CONTROL_ROW)))
                        .children(self.comparison_layout_buttons(cx)),
                )
            });
        let image_height = expanded.then(|| {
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
        });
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
            Some(Err(error)) => panel.child(
                div()
                    .id("compare-image-error")
                    .role(Role::Group)
                    .aria_label(error.clone())
                    .child(error.clone()),
            ),
            Some(Ok(Comparison::Curves(plots))) => {
                panel.child(self.render_comparison_curves(&request, plots, cx))
            }
            Some(Ok(Comparison::Overlay(image))) => {
                let caption = if image.saved {
                    "Saved comparison image"
                } else {
                    "Published comparison image"
                };
                let labels_height = self.comparison_labels_height(gap);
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
                        el.child(self.expanded_comparison_labels(&request, false, gap))
                    })
                    .child(plot_picture(image.value.clone(), width).when_some(
                        image_height,
                        |el, height| {
                            el.max_h(px((height - labels_height - gap - caption_extra).max(100.0)))
                        },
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
                        image_height.map_or(PairLayout::Inline, PairLayout::Expanded),
                        self.comparison_options().paired_arrangement,
                        self.catalog.as_ref(),
                        cx,
                    ))
            }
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
                move |app, _, cx| {
                    let was_difference = std::mem::take(&mut app.compare.difference_open);
                    if app.compare.presentation == presentation && !was_difference {
                        return;
                    }
                    app.compare.presentation = presentation;
                    app.compare.copied = false;
                    if matches!(app.compare.result, Some(Ok(Comparison::Curves(_)))) {
                        app.compare.inspection.clear_plot_fields();
                    } else {
                        app.load_comparison(cx);
                    }
                },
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

    fn comparison_labels_height(&self, gap: f32) -> f32 {
        if self.content_width >= 560.0 {
            COMPARE_LABEL_ROW
        } else {
            COMPARE_LABEL_ROW * 2.0 + gap
        }
    }

    fn expanded_comparison_labels(&self, request: &Request, swatches: bool, gap: f32) -> Div {
        // Values can use two truncated labels on a shorter, narrower landscape screen.
        let stack_at = if self.frequency_values_open() {
            480.0
        } else {
            560.0
        };
        let palette = self.comparison_options().palette;
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(gap))
            .when(self.content_width < stack_at, |el| el.flex_col())
            .children(
                request
                    .measurements
                    .iter()
                    .enumerate()
                    .map(|(index, measurement)| {
                        div()
                            .h(px(COMPARE_LABEL_ROW))
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .gap_2()
                            .items_center()
                            .when(swatches, |el| {
                                el.child(comparison_swatch(
                                    comparison::side_color(palette, index).to_rgba(),
                                    index == 1,
                                ))
                            })
                            .child(
                                comparison_label(index, measurement)
                                    .min_w_0()
                                    .text_sm()
                                    .truncate(),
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
        let difference = full.then(|| chart.difference()).flatten();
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
        let mut available = self.content_height
            - design.spacing.card_padding * 2.0
            - toolbar_rows * (COMPARE_CONTROL_ROW + gap);
        if has_labels {
            available -= self.comparison_labels_height(gap) + gap;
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
                let layout = LegendLayout::new(width, gap, position);
                let width = layout.plot_width;
                let height = if full {
                    let legend = if position.is_some() && !layout.is_side() {
                        COMPARE_CONTROL_ROW + gap
                    } else {
                        0.0
                    };
                    let label = if paired { COMPARE_LABEL_ROW + 4.0 } else { 0.0 };
                    let axis = interactive_frequency_axis_height(width, options.text_size.scale());
                    (available - label - axis - legend).max(100.0)
                } else if paired {
                    (width * 0.52).clamp(130.0, 320.0)
                } else {
                    (width * 0.60).clamp(180.0, 540.0)
                };
                let legend = position
                    .map(|_| self.comparison_legend(plot, field, layout.is_side(), height, cx));
                let cursor = range.map(|range| FrequencyCursor {
                    frequency,
                    range: Some(range),
                    domains: Some(domains),
                    bounds: self.compare.inspection.bounds_for(field).clone(),
                });
                let chart =
                    div()
                        .id(id)
                        .debug_selector(move || id.into())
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
                layout.arrange(div().flex().flex_col().gap(px(gap)), chart, legend)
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
                el.child(self.expanded_comparison_labels(request, active_difference.is_none(), gap))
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
                    .children(self.comparison_layout_buttons(cx))
                    .when(difference.is_some(), |el| {
                        el.child(self.difference_button(cx))
                    })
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
        sidebar: bool,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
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
                                .child(comparison_curve_label(&trace.name, options.legend_labels)),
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
    Inline,
    Preview,
    Expanded(f32),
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
    let (height, show_zoom) = match layout {
        PairLayout::Inline => (None, false),
        PairLayout::Preview => (None, true),
        PairLayout::Expanded(height) => {
            let per_image = if wide {
                height
            } else {
                (height - PAIR_GAP) * 0.5
            };
            // The speaker label and offline provenance stay outside the image.
            let height = (per_image - COMPARE_CONTROL_ROW - COMPARE_LABEL_ROW - 16.0).max(100.0);
            (Some(height), true)
        }
    };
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
                                        .when(height.is_some(), |el| el.text_sm().truncate())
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
                                        .when(height.is_some(), |el| el.h(px(COMPARE_LABEL_ROW)))
                                        .child("Saved measurement image"),
                                )
                            })
                            .child(
                                plot_picture(image.value.clone(), width)
                                    .when_some(height, |el, height| el.max_h(px(height))),
                            )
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
                assert!(!app.comparison_options().trend);
                assert_eq!(app.comparison_options().text_size, PlotTextSize::Large);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "compare-reset-display");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.comparison_options().trend);
                assert_eq!(app.comparison_options().text_size, PlotTextSize::Large);
            })
            .unwrap();
        click(&mut cx, "compare-trend");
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

        let mut restored_cx = VisualTestContext::from_window(restored.into(), &mut cx);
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
                for identity in ["A · Test A · ASR", "B · Test B · ASR"] {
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
            assert!(tree.contains("On Axis · B · Test B · ASR"));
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
        assert!(cx.debug_bounds("compare-native-overlay").is_none());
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
        pick(&mut cx, "compare-legend-labels-trigger", 1);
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
                let defaults = app.graph_defaults(app.compare.graph);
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
        assert!(cx.debug_bounds("compare-graph-trigger").unwrap().right() < plot.left());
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
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("browse-search").is_some());
    }
}
