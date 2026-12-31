use super::SpinoramaApp;
use super::catalogs::CatalogFreshness;
use super::frequency_interaction::FrequencyInspection;
use super::headphone_plot::HEADPHONE_PLOT_HEADER_HEIGHT;
use super::navigation::{Page, dismiss_text_input, product_result_row};
use super::plot_preferences::toggle_pin;
use super::published_picture::plot_picture;
use super::speaker_info::{
    fact_section, format_value, license_button, license_url, published_reviews, source_name,
};
use super::text_input::{with_software_keyboard, with_software_keyboard_search};
use crate::catalog::{Number, SITE, measurement_reviews};
use crate::catalog_search::{scores, website_id};
use crate::eq::EqKind;
use crate::headphones::{
    Facet, GraphView, Headphone, HeadphoneCatalog, HeadphoneGraph, HeadphoneGraphKind,
    HeadphoneMeasurement, HeadphoneSpecifications, Sort,
};
use crate::preferences::{PlotOverrides, Units};
use crate::public_assets::PlotImage;
use crate::speaker_search::QUALITIES;
use crate::types::{LoadState, PlotData};
use gpui::prelude::*;
use gpui::{
    App, Context, Div, ElementId, FontWeight, Role, ScrollStrategy, Stateful, Task,
    UniformListScrollHandle, WeakEntity, Window, div, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant, Input, SelectOption, Spinner, SpinnerSize};
use gpui_ui_kit::{SearchBar, Select};
use std::collections::{BTreeSet, HashSet};

const FILTERS: [(Facet, &str); 4] = [
    (Facet::Brand, "headphone-brand"),
    (Facet::Category, "headphone-category"),
    (Facet::Connectivity, "headphone-connectivity"),
    (Facet::Reviewer, "headphone-reviewer"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeadphoneList {
    Browse,
    Ranking,
    Equalizer,
}

impl HeadphoneList {
    pub(super) fn page(self) -> Page {
        match self {
            Self::Browse => Page::HeadphoneBrowse,
            Self::Ranking => Page::HeadphoneRanking,
            Self::Equalizer => Page::EqLibrary,
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Browse => "headphones.html",
            Self::Ranking => "headphone_scores.html",
            Self::Equalizer => EqKind::Headphone.path(),
        }
    }
}

#[derive(Default)]
pub(super) struct HeadphoneSearch {
    pub(super) words: String,
    pub(super) filters: HeadphoneFilters,
    pub(super) scroll: UniformListScrollHandle,
    /// Current result page, 1-based (0 is treated as 1).
    pub(super) page: usize,
}

/// Headphones per page, matching the website list pagination.
pub(super) const HEADPHONE_PAGE_SIZE: usize = 20;

#[derive(Clone, Default, PartialEq)]
pub(super) struct HeadphoneFilters {
    facets: [String; FILTERS.len()],
    quality: [bool; QUALITIES.len()],
    price_min: String,
    price_max: String,
    pub(super) sort: Sort,
    pub(super) reverse: bool,
}

impl HeadphoneSearch {
    pub(super) fn reset_scroll(&mut self) {
        self.page = 1;
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
    }

    pub(super) fn from_params(params: &crate::links::Params) -> Self {
        let get = |key| crate::links::value(params, key);
        let quality = QUALITIES.map(|label| {
            get("quality")
                .split(',')
                .any(|value| value.trim().eq_ignore_ascii_case(label))
        });
        Self {
            words: get("search").to_owned(),
            filters: HeadphoneFilters {
                facets: FILTERS.map(|(facet, _)| {
                    let value = get(facet.parameter());
                    // Older app links used `connectivity` for the website's `power` filter.
                    if facet == Facet::Connectivity && !params.contains_key(facet.parameter()) {
                        get("connectivity").to_owned()
                    } else {
                        value.to_owned()
                    }
                }),
                quality,
                price_min: get("priceMin").to_owned(),
                price_max: get("priceMax").to_owned(),
                sort: Sort::ALL
                    .into_iter()
                    .find(|sort| get("sort") == sort.parameter())
                    .unwrap_or_default(),
                reverse: get("reverse") == "true",
            },
            ..Self::default()
        }
    }

    pub(super) fn share_url(&self, list: HeadphoneList) -> Option<String> {
        let mut url = reqwest::Url::parse(SITE).ok()?.join(list.path()).ok()?;
        {
            let mut params = url.query_pairs_mut();
            params.append_pair("sort", self.filters.sort.parameter());
            if self.filters.reverse && !self.filters.sort.uses_relevance(&self.words) {
                params.append_pair("reverse", "true");
            }
            let quality = QUALITIES
                .into_iter()
                .zip(self.filters.quality)
                .filter(|&(_, selected)| selected)
                .map(|(label, _)| label.to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(",");
            for (key, value) in [
                ("search", self.words.as_str()),
                ("quality", quality.as_str()),
                ("priceMin", self.filters.price_min.trim()),
                ("priceMax", self.filters.price_max.trim()),
            ]
            .into_iter()
            .chain(
                FILTERS
                    .into_iter()
                    .zip(&self.filters.facets)
                    .map(|((facet, _), value)| (facet.parameter(), value.as_str())),
            ) {
                if !value.is_empty() {
                    params.append_pair(key, value);
                }
            }
        }
        Some(url.into())
    }

    pub(super) fn active_filters(&self) -> usize {
        self.filters
            .facets
            .iter()
            .filter(|value| !value.is_empty())
            .count()
            + usize::from(self.filters.quality.into_iter().any(|selected| selected))
            + usize::from(
                [&self.filters.price_min, &self.filters.price_max]
                    .into_iter()
                    .any(|value| !value.trim().is_empty()),
            )
    }

    fn clear_filters(&mut self) {
        self.filters.facets = Default::default();
        self.filters.quality = Default::default();
        self.filters.price_min.clear();
        self.filters.price_max.clear();
        self.reset_scroll();
    }

    pub(super) fn reset_filters_and_sort(&mut self) {
        self.clear_filters();
        self.filters.sort = Sort::default();
        self.filters.reverse = false;
    }

    fn price_bounds(&self) -> Result<(Option<f64>, Option<f64>), &'static str> {
        let bound = |text: &str| {
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .map(Some)
                .ok_or("Enter a finite price in USD.")
        };
        let min = bound(&self.filters.price_min)?;
        let max = bound(&self.filters.price_max)?;
        if min.zip(max).is_some_and(|(min, max)| min > max) {
            return Err("The minimum price exceeds the maximum.");
        }
        Ok((min, max))
    }

    fn rows<'a>(
        &self,
        catalog: &'a HeadphoneCatalog,
    ) -> Result<Vec<(&'a str, &'a Headphone)>, &'static str> {
        self.rows_scope(catalog, |_| true)
    }

    pub(super) fn rows_scope<'a>(
        &self,
        catalog: &'a HeadphoneCatalog,
        includes: impl Fn(&str) -> bool,
    ) -> Result<Vec<(&'a str, &'a Headphone)>, &'static str> {
        self.filtered_rows(catalog, &self.words, includes)
    }

    pub(super) fn rows_for_query<'a>(
        &self,
        catalog: &'a HeadphoneCatalog,
        query: &str,
    ) -> Result<Vec<(&'a str, &'a Headphone)>, &'static str> {
        self.filtered_rows(catalog, query, |_| true)
    }

    fn filtered_rows<'a>(
        &self,
        catalog: &'a HeadphoneCatalog,
        query: &str,
        includes: impl Fn(&str) -> bool,
    ) -> Result<Vec<(&'a str, &'a Headphone)>, &'static str> {
        let (min, max) = self.price_bounds()?;
        let records = catalog.search_fields().filter(|(name, _)| includes(name));
        let scores = scores(records, query);
        let use_quality = self.filters.quality.into_iter().any(|selected| selected);
        let mut rows: Vec<_> = catalog
            .entries()
            .filter(|(name, headphone)| {
                includes(name)
                    && scores
                        .as_ref()
                        .is_none_or(|scores| scores.contains_key(*name))
                    && FILTERS
                        .iter()
                        .zip(&self.filters.facets)
                        .all(|((facet, _), value)| facet.matches(headphone, value))
                    && (!use_quality
                        || QUALITIES
                            .into_iter()
                            .zip(self.filters.quality)
                            .any(|(label, selected)| selected && headphone.has_quality(label)))
                    && min.is_none_or(|min| headphone.price().is_some_and(|price| price >= min))
                    && max.is_none_or(|max| headphone.price().is_some_and(|price| price <= max))
            })
            .collect();
        if let (Sort::Recent, Some(scores)) = (self.filters.sort, scores) {
            rows.sort_by(|(a, _), (b, _)| {
                scores[a]
                    .total_cmp(&scores[b])
                    .then_with(|| website_id(a).cmp(&website_id(b)))
            });
        } else {
            rows.sort_by(|(a_name, a), (b_name, b)| {
                a.sort_value(self.filters.sort)
                    .total_cmp(&b.sort_value(self.filters.sort))
                    .then_with(|| website_id(a_name).cmp(&website_id(b_name)))
            });
            if (self.filters.sort != Sort::Brand) != self.filters.reverse {
                rows.reverse();
            }
        }
        Ok(rows)
    }
}

#[derive(Default)]
struct Selection {
    name: String,
    version: String,
    view: GraphView,
    deviation: bool,
}

impl Selection {
    pub(super) fn name(&self) -> Option<&str> {
        (!self.name.is_empty()).then_some(self.name.as_str())
    }
}

pub(super) struct Headphones {
    pub(super) catalog: Option<HeadphoneCatalog>,
    pub(super) load: LoadState,
    pub(super) freshness: CatalogFreshness,
    /// Product pictures for the catalogue gallery.
    pub(super) pictures: super::navigation::ProductPictures,
    pub(super) browse: HeadphoneSearch,
    pub(super) ranking: HeadphoneSearch,
    pub(super) filter_draft: Option<(HeadphoneList, HeadphoneSearch)>,
    selection: Selection,
    pub(super) plot: Plot,
    pub(super) inspection: FrequencyInspection,
    pub(super) hidden_traces: HashSet<String>,
    pub(super) display: PlotOverrides,
    pub(super) custom_target: super::headphone_target::TargetPreview,
    details_open: bool,
    generation: u64,
    saved_images: Vec<HeadphoneGraphKind>,
    saved_images_check: Option<Task<()>>,
    pub(super) back: Page,
    pub(super) filters_back: Page,
}

impl Headphones {
    pub(super) fn selected_name(&self) -> Option<String> {
        self.selection.name().map(str::to_owned)
    }
}

pub(super) enum Plot {
    Loading,
    Interactive(Box<PlotData>),
    Picture(PlotImage),
    Unavailable,
}

impl Headphones {
    pub(super) fn new(cx: &mut Context<SpinoramaApp>) -> Self {
        Self {
            catalog: None,
            load: LoadState::Idle,
            freshness: CatalogFreshness::Current,
            pictures: Default::default(),
            browse: HeadphoneSearch::default(),
            ranking: HeadphoneSearch::default(),
            filter_draft: None,
            selection: Selection::default(),
            plot: Plot::Unavailable,
            inspection: FrequencyInspection::new(cx),
            hidden_traces: HashSet::new(),
            display: PlotOverrides::default(),
            custom_target: Default::default(),
            details_open: false,
            generation: 0,
            saved_images: Vec::new(),
            saved_images_check: None,
            back: Page::HeadphoneBrowse,
            filters_back: Page::HeadphoneBrowse,
        }
    }

    /// Whether the selected measurement is licence-restricted
    /// (`public_api = false`).
    pub(super) fn active_attribution(&self) -> Option<(String, Option<String>)> {
        let catalog = self.catalog.as_ref()?;
        let hp = catalog.0.get(&self.selection.name)?;
        let version = if self.selection.version.is_empty() {
            hp.default_measurement.as_str()
        } else {
            self.selection.version.as_str()
        };
        let m = hp.measurements.get(version)?;
        Some((
            crate::catalog::origin_label(&m.origin, version, false).to_owned(),
            m.license.clone(),
        ))
    }

    pub(super) fn displayed_is_restricted(&self) -> bool {
        self.catalog.as_ref().is_some_and(|catalog| {
            catalog.measurement_is_restricted(&self.selection.name, &self.selection.version)
        })
    }

    pub(super) fn reset_plot_view(&mut self) {
        self.inspection.reset_view();
        self.hidden_traces.clear();
    }
}

#[cfg(all(target_os = "macos", feature = "capture-bench"))]
impl Headphones {
    pub(super) fn install_capture(
        &mut self,
        catalog: HeadphoneCatalog,
        graph: HeadphoneGraph,
        plot: PlotData,
    ) {
        self.catalog = Some(catalog);
        self.load = LoadState::Loaded;
        self.selection = Selection {
            name: graph.name,
            version: graph.version,
            view: graph.view,
            deviation: graph.deviation,
        };
        self.plot = Plot::Interactive(Box::new(plot));
    }
}

impl SpinoramaApp {
    pub(super) fn headphone_frequency_active(&self) -> bool {
        self.page == Page::HeadphoneDetail
            && self.headphone_section == super::product_workspace::Section::Graphs
            && matches!(self.headphones.plot, Plot::Interactive(_))
    }

    pub(super) fn headphone_curve_list(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let Plot::Interactive(plot) = &self.headphones.plot else {
            return None;
        };
        let plot = crate::types::apply_display_options(plot, &self.headphone_display());
        Some(self.render_plot_curve_list(
            &plot,
            str::to_owned,
            &self.headphones.hidden_traces,
            |app| &mut app.headphones.hidden_traces,
            cx,
        ))
    }

    pub(super) fn open_headphones(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.record_history();
        }
        self.close_analysis_select();
        if page == Page::HeadphoneBrowse {
            self.show_catalog_kind(Some(super::navigation::ProductGallery::Headphones), cx);
        } else {
            self.page = page;
        }
        self.load_headphones(cx);
        cx.notify();
    }

    pub(super) fn load_headphones(&mut self, cx: &mut Context<Self>) {
        if self.headphones.catalog.is_none() {
            self.refresh_catalog(cx);
        }
    }

    pub(super) fn install_headphone_catalog(
        &mut self,
        result: Result<HeadphoneCatalog, String>,
        saved: bool,
        report_missing: bool,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(catalog) => {
                let detail = self.page == Page::HeadphoneDetail;
                let previous = detail.then(|| self.headphone_graph()).flatten();
                let previous_public = self.headphone_plot_publication();
                self.headphones.catalog = Some(catalog);
                self.browse.invalidate_rows();
                self.headphones.load = LoadState::Loaded;
                self.headphones.freshness = CatalogFreshness::from_cache(saved);
                if detail
                    && (previous != self.headphone_graph()
                        || previous_public != self.headphone_plot_publication())
                {
                    self.load_headphone_plot(cx);
                }
            }
            Err(error) if report_missing && self.headphones.catalog.is_none() => {
                self.headphones.load = LoadState::Error(error);
            }
            Err(_) if report_missing && !saved => self.headphones.freshness.retain_after_failure(),
            Err(_) => {}
        }
    }

    pub(super) fn open_headphone(&mut self, name: String, cx: &mut Context<Self>) {
        self.record_history();
        let Some(record) = self
            .headphones
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.0.get(&name))
        else {
            return;
        };
        let mut measurement = record
            .measurements
            .get_key_value(&record.default_measurement)
            .or_else(|| record.measurements.first_key_value());
        if !self.can_fetch_headphone_data()
            && measurement.is_some_and(|(_, value)| value.has_public_graphs() == Some(false))
        {
            measurement = record
                .measurements
                .iter()
                .find(|(_, value)| value.has_public_graphs() == Some(true))
                .or(measurement);
        }
        let selection = Selection {
            name,
            version: measurement.map_or_else(String::new, |(version, _)| version.clone()),
            ..Selection::default()
        };
        let back = self.page;
        self.show_headphone(selection, false, back, cx);
        if matches!(back, Page::Browse | Page::HeadphoneBrowse | Page::Saved) {
            self.headphone_section = super::product_workspace::Section::Summary;
        }
    }

    pub(super) fn open_headphone_measurement(
        &mut self,
        name: String,
        version: String,
        cx: &mut Context<Self>,
    ) {
        let back = self.page;
        self.show_headphone(
            Selection {
                name,
                version,
                ..Selection::default()
            },
            false,
            back,
            cx,
        );
    }

    pub(super) fn open_headphone_graph(
        &mut self,
        graph: HeadphoneGraph,
        full: bool,
        back: Page,
        cx: &mut Context<Self>,
    ) {
        self.show_headphone(
            Selection {
                name: graph.name,
                version: graph.version,
                view: graph.view,
                deviation: graph.deviation,
            },
            full,
            back,
            cx,
        );
    }

    fn show_headphone(
        &mut self,
        selection: Selection,
        exact: bool,
        back: Page,
        cx: &mut Context<Self>,
    ) {
        self.headphones.selection = selection;
        self.headphone_section = super::product_workspace::Section::Graphs;
        self.product_chart_expanded = false;
        if !exact {
            self.prefer_public_headphone_plot();
        }
        self.headphones.back = back;
        self.headphones.reset_plot_view();
        self.headphones.display = PlotOverrides::default();
        self.headphones.details_open = false;
        self.page = Page::HeadphoneDetail;
        self.load_eq(EqKind::Headphone, cx);
        self.load_headphone_plot(cx);
    }

    pub(super) fn headphone_measurement(&self) -> Option<&HeadphoneMeasurement> {
        let selection = &self.headphones.selection;
        let record = self.headphones.catalog.as_ref()?.0.get(&selection.name)?;
        record.measurements.get(&selection.version)
    }

    fn can_fetch_headphone_data(&self) -> bool {
        self.online_requests
    }

    pub(super) fn headphone_versions(&self) -> Vec<super::measurement_picker::Version> {
        let selection = &self.headphones.selection;
        let Some(headphone) = self
            .headphones
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.0.get(&selection.name))
        else {
            return Vec::new();
        };
        headphone
            .measurements
            .iter()
            .map(|(key, measurement)| {
                let mut details = vec![format!("Measurement quality {}", measurement.quality)];
                if measurement.has_public_graphs() == Some(false) {
                    details.push("No public plots".into());
                }
                super::measurement_picker::Version {
                    key: key.clone(),
                    title: format!("{} · {key}", source_name(&measurement.origin)),
                    details: details.join(" · "),
                    default: key == &headphone.default_measurement,
                    selected: key == &selection.version,
                    origin: Some(measurement.origin.clone()),
                }
            })
            .collect()
    }

    pub(super) fn switch_headphone_version(&mut self, version: &str, cx: &mut Context<Self>) {
        let selection = &mut self.headphones.selection;
        if selection.version == version {
            return;
        }
        selection.version = version.to_owned();
        selection.view = GraphView::Reference;
        self.prefer_public_headphone_plot();
        self.headphones.reset_plot_view();
        self.headphones.display = PlotOverrides::default();
        self.load_headphone_plot(cx);
    }

    fn prefer_public_headphone_plot(&mut self) {
        let selection = &self.headphones.selection;
        if !self.can_fetch_headphone_data()
            && let Some((view, deviation)) = self.headphone_measurement().and_then(|measurement| {
                measurement.preferred_public_graph(selection.view, selection.deviation)
            })
        {
            self.headphones.selection.view = view;
            self.headphones.selection.deviation = deviation;
        }
    }

    fn headphone_plot_publication(&self) -> Option<bool> {
        let selection = &self.headphones.selection;
        self.headphone_measurement()?
            .public_graph(selection.view, selection.deviation)
    }

    pub(super) fn headphone_graph(&self) -> Option<HeadphoneGraph> {
        let selection = &self.headphones.selection;
        let measurement = self.headphone_measurement()?;
        Some(HeadphoneGraph {
            name: selection.name.clone(),
            origin: measurement.origin.clone(),
            version: selection.version.clone(),
            view: selection.view,
            deviation: selection.deviation,
        })
    }

    fn load_headphone_plot(&mut self, cx: &mut Context<Self>) {
        self.display_open = false;
        self.options_menu_open = None;
        self.graph_dropdown_open = false;
        self.headphones.generation = self.headphones.generation.wrapping_add(1);
        self.headphones.saved_images.clear();
        self.headphones.saved_images_check = None;
        self.headphones.inspection.clear_plot_fields();
        let Some(graph) = self.headphone_graph() else {
            self.headphones.plot = Plot::Unavailable;
            cx.notify();
            return;
        };
        self.headphones.plot = Plot::Loading;
        cx.notify();
        let generation = self.headphones.generation;
        let restricted = self.headphones.displayed_is_restricted();
        let public_figure = self
            .headphones
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.allows_public_figure(&graph));
        let display = self.headphone_display();
        let dark = cx.theme().variant.is_dark();
        let assets = self.public_assets();
        let task = self.data_task(
            async move {
                if assets.online {
                    let plot = crate::api::fetch_headphone_plot(&graph, public_figure).await?;
                    if !restricted {
                        let measurement = graph.view.graph_name(graph.deviation);
                        let def = crate::types::GraphDef {
                            measurement,
                            label: measurement,
                            renderer: crate::types::GraphRenderer::FrequencyChart,
                            y_title: if graph.deviation {
                                "Deviation (dB)"
                            } else {
                                "SPL (dB)"
                            },
                            y_step: 0.0,
                        };
                        if let Some(bytes) = crate::render::raster_cache::render_plot_raster(
                            &plot, &def, &display, dark, 900, 560,
                        ) {
                            let _ =
                                assets.save_generated_picture(&graph.url("webp"), &bytes, false);
                        }
                    }
                    return Ok(Plot::Interactive(Box::new(plot)));
                }
                // Offline-only: read locally generated raster cache for unrestricted headphones.
                assets
                    .read_cached_picture(&graph.url("webp"), restricted)
                    .map(Plot::Picture)
                    .ok_or_else(|| "Connect to load headphone measurements.".into())
            },
            cx,
        );
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let plot = task.await.unwrap_or(Plot::Unavailable);
            let _ = app.update(cx, |app, cx| {
                if app.headphones.generation == generation {
                    app.headphones.plot = plot;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn check_saved_headphone_images(
        &mut self,
        candidates: Vec<HeadphoneGraphKind>,
        cx: &mut Context<Self>,
    ) {
        let Some(mut graph) = self.headphone_graph() else {
            return;
        };
        if self.local_state.public_asset_directory().is_none() {
            return;
        }
        self.headphones.saved_images.clear();
        let assets = self.public_assets();
        let scan = cx.background_executor().spawn(async move {
            candidates
                .into_iter()
                .filter(|kind| {
                    graph.view = kind.view;
                    graph.deviation = kind.deviation;
                    assets.has_saved_picture(&graph.url("webp"))
                })
                .collect()
        });
        self.headphones.saved_images_check = Some(cx.spawn(async move |app, cx| {
            let saved = scan.await;
            let _ = app.update(cx, |app, cx| {
                app.headphones.saved_images = saved;
                cx.notify();
            });
        }));
    }

    pub(super) fn headphone_graph_search_choices(
        &self,
    ) -> Vec<crate::headphones::HeadphoneGraphKind> {
        let Some(graph) = self.headphone_graph() else {
            return Vec::new();
        };
        let Some(headphone) = self
            .headphones
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.0.get(&graph.name))
        else {
            return Vec::new();
        };
        let Some(measurement) = headphone.measurements.get(&graph.version) else {
            return Vec::new();
        };
        let can_fetch_data = self.can_fetch_headphone_data();
        let is_default = graph.version == headphone.default_measurement;
        let mut choices: Vec<_> = GraphView::ALL
            .into_iter()
            .flat_map(|view| [false, true].map(|deviation| HeadphoneGraphKind { view, deviation }))
            .filter(|kind| {
                let published = measurement.public_graph(kind.view, kind.deviation);
                let has_eq = kind.view.eq_key().is_none_or(|key| {
                    is_default
                        && self
                            .eq
                            .has_preset(EqKind::Headphone, &graph.name, key)
                            .unwrap_or(headphone.default_eq.as_deref() == Some(key))
                });
                published == Some(true) || ((can_fetch_data || published.is_none()) && has_eq)
            })
            .collect();
        let pins = &self.local_state.values().pinned_headphone_graphs;
        choices.sort_by_key(|kind| {
            pins.iter()
                .position(|pin| pin == kind)
                .unwrap_or(usize::MAX)
        });
        choices
    }

    pub(super) fn headphone_graph_is_saved(&self, kind: HeadphoneGraphKind) -> bool {
        self.headphones.saved_images.contains(&kind)
    }

    pub(super) fn select_headphone_graph(
        &mut self,
        kind: HeadphoneGraphKind,
        cx: &mut Context<Self>,
    ) {
        let selection = &mut self.headphones.selection;
        if selection.view == kind.view && selection.deviation == kind.deviation {
            return;
        }
        selection.view = kind.view;
        selection.deviation = kind.deviation;
        self.load_headphone_plot(cx);
    }

    fn headphone_list(&self) -> HeadphoneList {
        match self.page {
            Page::HeadphoneFilters(list) => list,
            Page::HeadphoneRanking => HeadphoneList::Ranking,
            Page::EqLibrary => HeadphoneList::Equalizer,
            _ => HeadphoneList::Browse,
        }
    }

    pub(super) fn open_headphone_filters(&mut self, list: HeadphoneList) {
        let search = match list {
            HeadphoneList::Browse => &self.headphones.browse,
            HeadphoneList::Ranking => &self.headphones.ranking,
            HeadphoneList::Equalizer => &self.eq.headphones,
        };
        self.headphones.filter_draft = Some((
            list,
            HeadphoneSearch {
                words: if self.page == Page::Browse {
                    self.browse.query.clone()
                } else {
                    search.words.clone()
                },
                filters: search.filters.clone(),
                ..HeadphoneSearch::default()
            },
        ));
        self.headphones.filters_back = self.page;
        self.page = Page::HeadphoneFilters(list);
    }

    pub(super) fn apply_headphone_filters(&mut self) {
        let Some((list, draft)) = self.headphones.filter_draft.take() else {
            return;
        };
        let search = match list {
            HeadphoneList::Browse => &mut self.headphones.browse,
            HeadphoneList::Ranking => &mut self.headphones.ranking,
            HeadphoneList::Equalizer => &mut self.eq.headphones,
        };
        if search.filters != draft.filters {
            search.filters = draft.filters;
            search.reset_scroll();
            if self.headphones.filters_back == Page::Browse {
                self.browse.reset_scroll();
            }
        }
    }

    fn headphone_search(&self) -> &HeadphoneSearch {
        if let Some((list, draft)) = &self.headphones.filter_draft
            && self.page == Page::HeadphoneFilters(*list)
        {
            return draft;
        }
        match self.headphone_list() {
            HeadphoneList::Browse => &self.headphones.browse,
            HeadphoneList::Ranking => &self.headphones.ranking,
            HeadphoneList::Equalizer => &self.eq.headphones,
        }
    }

    fn headphone_search_mut(&mut self) -> &mut HeadphoneSearch {
        let list = self.headphone_list();
        if let Some((draft_list, draft)) = &mut self.headphones.filter_draft
            && self.page == Page::HeadphoneFilters(*draft_list)
        {
            return draft;
        }
        match list {
            HeadphoneList::Browse => &mut self.headphones.browse,
            HeadphoneList::Ranking => &mut self.headphones.ranking,
            HeadphoneList::Equalizer => &mut self.eq.headphones,
        }
    }

    pub(super) fn open_headphones_link(
        &mut self,
        page: Page,
        query: &crate::links::Params,
        cx: &mut Context<Self>,
    ) {
        self.page = page;
        let search = HeadphoneSearch::from_params(query);
        if page == Page::HeadphoneBrowse {
            self.browse.query.clone_from(&search.words);
            self.browse.reset_scroll();
        }
        *self.headphone_search_mut() = search;
        self.open_headphones(page, cx);
    }

    pub(super) fn render_headphones(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let detail = self.page == Page::HeadphoneDetail;
        let full_values = self.frequency_values_open();
        let body = match &self.headphones.load {
            LoadState::Loaded => match self.page {
                Page::HeadphoneDetail => self.render_headphone_detail(cx),
                Page::HeadphoneFilters(list) => self.render_headphone_filters(list, cx),
                _ => self.render_headphone_list(cx),
            },
            LoadState::Error(error) => div()
                .flex()
                .flex_col()
                .gap_2()
                .child("Could not load the headphone catalog.")
                .child(div().text_color(theme.text_secondary).child(error.clone()))
                .when(self.online_requests, |el| {
                    el.child(Self::catalog_refresh_button(
                        "headphones-retry",
                        "Retry",
                        cx,
                    ))
                }),
            _ => div()
                .flex()
                .items_center()
                .gap_2()
                .child(Spinner::new().size(SpinnerSize::Sm))
                .child("Loading headphones…"),
        };
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("headphones-body")
                    .when(self.headphone_frequency_active(), |el| {
                        self.bind_frequency_inputs(el, cx)
                    })
                    .flex_1()
                    .min_h_0()
                    .when(detail && !full_values, |el| el.overflow_y_scroll())
                    .when(full_values, |el| el.overflow_hidden())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p(px(design.spacing.card_padding))
                    .when(
                        self.headphones.catalog.is_some()
                            && !matches!(self.page, Page::HeadphoneFilters(_)),
                        |el| {
                            el.children(self.catalog_notice(
                                self.headphones.freshness,
                                "headphone catalog",
                                cx,
                            ))
                        },
                    )
                    .child(body),
            )
            .children(self.render_display_panel(cx))
    }

    fn render_headphone_list(&self, cx: &mut Context<Self>) -> Div {
        let Some(catalog) = self.headphones.catalog.as_ref() else {
            return div();
        };
        let theme = cx.theme();
        let search = self.headphone_search();
        let list = self.headphone_list();
        let ranking = list == HeadphoneList::Ranking;
        let results = search.rows(catalog);
        let error = results.as_ref().err().copied();
        let share = search.share_url(list).filter(|_| error.is_none());
        let results = results.unwrap_or_default();
        // Website-style ranking table data (headphone_scores columns).
        let ranking_rows: Vec<_> = if ranking {
            results
                .iter()
                .map(|(name, headphone)| {
                    let number = |value: Option<f64>| {
                        value.map_or_else(|| "—".to_string(), |v| format!("{v:.1}"))
                    };
                    (
                        name.to_string(),
                        Facet::Category.display(&headphone.shape),
                        number(headphone.score),
                        number(headphone.score_eq),
                        headphone
                            .price()
                            .map_or_else(|| "?".into(), |p| format!("{p:.0}")),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let rows: Vec<_> = results
            .into_iter()
            .enumerate()
            .map(|(index, (name, headphone))| {
                let category = Facet::Category.display(&headphone.shape);
                let subtitle = if ranking {
                    format!(
                        "{category} · Score {} · With EQ {}",
                        display_score(headphone.score),
                        display_score(headphone.score_eq)
                    )
                } else if headphone.connectivity.is_empty() {
                    category
                } else {
                    format!(
                        "{category} · {}",
                        Facet::Connectivity.display(&headphone.connectivity)
                    )
                };
                let price = headphone.price().map_or_else(
                    || "Price unavailable".into(),
                    |price| format!("USD {price:.0}"),
                );
                let score = if ranking {
                    String::new()
                } else {
                    format!(
                        " · {} score {}",
                        headphone.target(),
                        display_score(headphone.score)
                    )
                };
                let label = if ranking {
                    format!("{}. {name}", index + 1)
                } else {
                    name.into()
                };
                (
                    name.to_owned(),
                    label,
                    format!("{subtitle} · {price}{score}"),
                )
            })
            .collect();
        let count = rows.len();
        let filter_count = search.active_filters();
        let filters = if filter_count == 0 {
            "Filters and sort".into()
        } else {
            format!("Filters ({filter_count})")
        };
        let status = match (error, count) {
            (Some(error), _) => error.into(),
            (None, 0) => "No headphones match your search.".into(),
            (None, 1) => "1 headphone".into(),
            (None, count) => format!("{count} headphones"),
        };
        let (other_list, switch_label) = if ranking {
            (HeadphoneList::Browse, "Browse headphones")
        } else {
            (HeadphoneList::Ranking, "Headphone ranking")
        };
        let app = cx.entity().downgrade();
        let input = app.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(with_software_keyboard_search(
                SearchBar::new("headphone-search")
                    .value(search.words.clone())
                    .aria_label("Search headphones")
                    .placeholder("Search by brand or model")
                    .on_change(move |value, _, cx| {
                        let _ = input.update(cx, |app, cx| {
                            let search = app.headphone_search_mut();
                            search.words = value.into();
                            search.reset_scroll();
                            cx.notify();
                        });
                    }),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::plot_control_action(
                        "headphone-filter-button",
                        Button::new("headphone-filter-button", filters.clone())
                            .variant(ButtonVariant::Secondary),
                        filters,
                        cx,
                        move |app, window, cx| {
                            dismiss_text_input(window, cx);
                            app.close_analysis_select();
                            app.open_headphone_filters(list);
                        },
                    ))
                    .child(Self::plot_control_action(
                        "headphone-switch-list",
                        Button::new("headphone-switch-list", switch_label)
                            .variant(ButtonVariant::Secondary),
                        switch_label,
                        cx,
                        move |app, window, cx| {
                            dismiss_text_input(window, cx);
                            app.open_headphones(other_list.page(), cx);
                        },
                    ))
                    .when(!ranking, |el| {
                        el.child(Self::plot_control_action(
                            "headphone-layout",
                            Button::new(
                                "headphone-layout",
                                if self.browse.grid { "Grid" } else { "List" },
                            )
                            .variant(ButtonVariant::Secondary),
                            if self.browse.grid {
                                "Grid view. Switch to list"
                            } else {
                                "List view. Switch to grid"
                            },
                            cx,
                            |app, _, cx| {
                                app.browse.grid = !app.browse.grid;
                                app.browse.reset_scroll();
                                app.headphone_search_mut().reset_scroll();
                                cx.notify();
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("headphone-result-count")
                            .role(Role::Group)
                            .aria_label(status.clone())
                            .flex_1()
                            .text_color(theme.text_secondary)
                            .child(status),
                    )
                    .when_some(share, |row, url| {
                        row.child(self.website_link_button(
                            "headphone-copy-list",
                            url,
                            |action| {
                                Button::new("headphone-copy-list", action.label())
                                    .variant(ButtonVariant::Secondary)
                            },
                            cx,
                        ))
                    }),
            )
            .when(count > 0, |el| {
                let total_pages = count.div_ceil(HEADPHONE_PAGE_SIZE).max(1);
                let page = search.page.clamp(1, total_pages);
                let index_offset = (page - 1) * HEADPHONE_PAGE_SIZE;
                let el = if ranking {
                    el
                } else {
                    let design = cx.design();
                    let grid = self.browse.grid;
                    let super::navigation::ProductLayout {
                        columns,
                        width: card_w,
                        height: row_h,
                        gap,
                    } = super::navigation::ProductLayout::new(
                        self.content_width,
                        grid,
                        design.spacing.control_gap,
                    );
                    let grid_rows = rows.len().div_ceil(columns);
                    let names: std::rc::Rc<[String]> =
                        rows.iter().map(|(name, _, _)| name.clone()).collect();
                    let cards: std::rc::Rc<[(String, String, String)]> = rows.into();
                    let pictures = self.headphones.pictures.loaded.clone();
                    let app_entity = cx.entity().downgrade();
                    let visible = super::navigation::VisibleProductCards {
                        app: cx.entity().downgrade(),
                        names,
                        columns,
                        target: super::navigation::ProductGallery::Headphones,
                    };
                    let theme = cx.theme();
                    return el.child(
                        uniform_list("headphone-results", grid_rows, move |range, _, _cx| {
                            range
                                .map(|grid_row| {
                                    let first = grid_row * columns;
                                    div().h(px(row_h)).flex().gap(px(gap)).pb(px(gap)).children(
                                        (first..(first + columns).min(cards.len())).map(|index| {
                                            let (name, label, summary) = &cards[index];
                                            let name = name.clone();
                                            let picture = pictures.get(&name);
                                            let app = app_entity.clone();
                                            let opened = name.clone();
                                            let global = index;
                                            let app_click = app.clone();
                                            let app_a11y = app.clone();
                                            let app_key = app;
                                            let opened_click = opened.clone();
                                            let opened_a11y = opened.clone();
                                            let opened_key = opened;
                                            div()
                                                .id(gpui::ElementId::NamedInteger(
                                                    "headphone-result".into(),
                                                    global as u64,
                                                ))
                                                .debug_selector(move || {
                                                    format!("headphone-result-{global}")
                                                })
                                                .role(Role::Button)
                                                .aria_label(format!("{label}. {summary}"))
                                                .tab_index(0)
                                                .w(px(card_w))
                                                .flex_none()
                                                .flex()
                                                .when(grid, |el| {
                                                    el.flex_col().rounded_md().border_1()
                                                })
                                                .when(!grid, |el| {
                                                    el.items_center().px_2().border_b_1()
                                                })
                                                .overflow_hidden()
                                                .border_color(theme.border)
                                                .bg(theme.surface)
                                                .cursor_pointer()
                                                .hover(|el| el.bg(theme.surface_hover))
                                                .focus(|el| el.border_color(theme.focus_ring))
                                                .on_click(move |_, window, cx| {
                                                    dismiss_text_input(window, cx);
                                                    let _ = app_click.update(cx, |app, cx| {
                                                        app.open_headphone(opened_click.clone(), cx);
                                                    });
                                                })
                                                .on_a11y_action(
                                                    gpui::AccessibleAction::Click,
                                                    move |_, window, cx| {
                                                        dismiss_text_input(window, cx);
                                                        let _ = app_a11y.update(cx, |app, cx| {
                                                            app.open_headphone(
                                                                opened_a11y.clone(),
                                                                cx,
                                                            );
                                                        });
                                                    },
                                                )
                                                .on_key_down(move |event, window, cx| {
                                                    if matches!(
                                                        event.keystroke.key.as_str(),
                                                        "enter" | "space" | " "
                                                    ) {
                                                        dismiss_text_input(window, cx);
                                                        let _ = app_key.update(cx, |app, cx| {
                                                            app.open_headphone(
                                                                opened_key.clone(),
                                                                cx,
                                                            );
                                                        });
                                                        cx.stop_propagation();
                                                    }
                                                })
                                                .child(super::navigation::product_thumbnail(
                                                    picture,
                                                    super::navigation::ProductGallery::Headphones,
                                                    grid,
                                                    _cx,
                                                ))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .min_w_0()
                                                        .flex_1()
                                                        .p_2()
                                                        .child(
                                                            div()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .truncate()
                                                                .child(label.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .text_color(theme.text_secondary)
                                                                .child(summary.clone()),
                                                        ),
                                                )
                                        }),
                                    )
                                })
                                .collect()
                        })
                        .track_scroll(&search.scroll)
                        .with_decoration(visible)
                        .flex_1()
                        .min_h_0(),
                    );
                };
                let entity = cx.entity().downgrade();
                let open_entity = entity.clone();
                let page_slice: Vec<_> = ranking_rows
                    .iter()
                    .skip(index_offset)
                    .take(HEADPHONE_PAGE_SIZE)
                    .cloned()
                    .collect();
                let sort_state = {
                    let column = match search.filters.sort {
                        Sort::Brand => Some("brand"),
                        Sort::Price => Some("price"),
                        Sort::Score => Some("score"),
                        Sort::ScoreEq => Some("eq"),
                        Sort::Recent => None,
                    };
                    column.map(|column_id| {
                        let direction = match (search.filters.sort, search.filters.reverse) {
                            (Sort::Brand, false) | (_, true) => {
                                gpui_ui_kit::table::SortDirection::Ascending
                            }
                            _ => gpui_ui_kit::table::SortDirection::Descending,
                        };
                        gpui_ui_kit::table::SortState {
                            column_id: column_id.into(),
                            direction,
                        }
                    })
                };
                let compact_table = self.content_width < 560.0;
                let mut table = gpui_ui_kit::Table::new("headphone-results", page_slice)
                    .aria_label("Headphone ranking");
                if !compact_table {
                    table = table.column(
                        gpui_ui_kit::table::Column::new("rank", "#")
                            .width(px(44.0))
                            .cell_render(move |_, index, _, _| {
                                format!("{}", index_offset + index + 1)
                            }),
                    );
                }
                table = table.column(
                    gpui_ui_kit::table::Column::new("brand", "Name")
                        .min_width(px(if compact_table { 160.0 } else { 180.0 }))
                        .cell_render(
                            move |row: &(String, String, String, String, String), index, _, _| {
                                let global = index_offset + index;
                                let name = row.0.clone();
                                let open = open_entity.clone();
                                let label = if compact_table {
                                    format!("{}. {}", global + 1, row.0)
                                } else {
                                    row.0.clone()
                                };
                                div()
                                    .id(gpui::ElementId::NamedInteger(
                                        "headphone-result-cell".into(),
                                        global as u64,
                                    ))
                                    .debug_selector(move || format!("headphone-result-{global}"))
                                    .child(
                                        Button::new(
                                            gpui::ElementId::NamedInteger(
                                                "headphone-result".into(),
                                                global as u64,
                                            ),
                                            label,
                                        )
                                        .variant(ButtonVariant::Ghost)
                                        .full_width(true)
                                        .on_click(
                                            move |_, cx| {
                                                let _ = open.update(cx, |app, cx| {
                                                    app.open_headphone(name.clone(), cx);
                                                });
                                            },
                                        ),
                                    )
                                    .into_any_element()
                            },
                        ),
                );
                if compact_table {
                    let active_sort = search.filters.sort;
                    let (col_id, col_label) = match active_sort {
                        Sort::ScoreEq => ("eq", "w/EQ"),
                        Sort::Price => ("price", "Price"),
                        _ => ("score", "Score"),
                    };
                    table = table.column(
                        gpui_ui_kit::table::Column::new(col_id, col_label)
                            .width(px(84.0))
                            .cell_render(
                                move |row: &(String, String, String, String, String), _, _, _| {
                                    match active_sort {
                                        Sort::ScoreEq => row.3.clone(),
                                        Sort::Price => row.4.clone(),
                                        _ => row.2.clone(),
                                    }
                                },
                            ),
                    );
                } else {
                    table = table
                        .column(
                            gpui_ui_kit::table::Column::new("shape", "Shape")
                                .width(px(110.0))
                                .cell_render(
                                    |row: &(String, String, String, String, String), _, _, _| {
                                        row.1.clone()
                                    },
                                ),
                        )
                        .column(
                            gpui_ui_kit::table::Column::new("score", "Score")
                                .width(px(64.0))
                                .cell_render(
                                    |row: &(String, String, String, String, String), _, _, _| {
                                        row.2.clone()
                                    },
                                ),
                        )
                        .column(
                            gpui_ui_kit::table::Column::new("eq", "w/EQ")
                                .width(px(64.0))
                                .cell_render(
                                    |row: &(String, String, String, String, String), _, _, _| {
                                        row.3.clone()
                                    },
                                ),
                        )
                        .column(
                            gpui_ui_kit::table::Column::new("price", "Price")
                                .width(px(72.0))
                                .cell_render(
                                    |row: &(String, String, String, String, String), _, _, _| {
                                        row.4.clone()
                                    },
                                ),
                        );
                }
                table = table
                    .pagination(gpui_ui_kit::table::PaginationState {
                        current_page: page - 1,
                        page_size: HEADPHONE_PAGE_SIZE,
                        total_items: count,
                    })
                    .on_page_change(cx.listener(|app, next: &usize, _window, cx| {
                        app.headphone_search_mut().page = next + 1;
                        cx.notify();
                    }))
                    .on_sort(cx.listener(
                        |app, state: &gpui_ui_kit::table::SortState, _window, cx| {
                            let sort = match state.column_id.as_ref() {
                                "brand" => Sort::Brand,
                                "price" => Sort::Price,
                                "score" => Sort::Score,
                                "eq" => Sort::ScoreEq,
                                _ => return,
                            };
                            let search = app.headphone_search_mut();
                            search.filters.sort = sort;
                            search.filters.reverse = match sort {
                                Sort::Brand => {
                                    state.direction == gpui_ui_kit::table::SortDirection::Descending
                                }
                                _ => {
                                    state.direction == gpui_ui_kit::table::SortDirection::Ascending
                                }
                            };
                            search.reset_scroll();
                            cx.notify();
                        },
                    ));
                if let Some(sort_state) = sort_state {
                    table = table.sort(sort_state);
                }
                let _ = entity;
                el.child(
                    div()
                        .id("headphone-pagination-area")
                        .debug_selector(|| "headphone-pagination".into())
                        .flex_1()
                        .min_h_0()
                        .border_1()
                        .border_color(theme.border)
                        .rounded_md()
                        .overflow_hidden()
                        .child(table),
                )
            })
    }

    pub(super) fn headphone_sort_controls(&self, cx: &mut Context<Self>) -> Div {
        let search = self.headphone_search();
        let words = if self.page == Page::Browse {
            &self.browse.query
        } else {
            &search.words
        };
        div()
            .flex()
            .items_end()
            .max_w(px(620.0))
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    self.choose(
                        "headphone-sort",
                        "Sort by",
                        search.filters.sort,
                        Sort::ALL
                            .into_iter()
                            .map(|sort| (sort, sort.label(words).into()))
                            .collect(),
                        cx,
                        |app, sort, _cx| {
                            let search = app.headphone_search_mut();
                            search.filters.sort = sort;
                            search.reset_scroll();
                            if app.page == Page::Browse {
                                app.browse.reset_scroll();
                            }
                        },
                    ),
                ),
            )
            .when(!search.filters.sort.uses_relevance(words), |row| {
                row.child(Self::plot_toggle(
                    "headphone-reverse",
                    "Reverse order",
                    search.filters.reverse,
                    cx,
                    |app, value, _cx| {
                        let search = app.headphone_search_mut();
                        search.filters.reverse = value;
                        search.reset_scroll();
                        if app.page == Page::Browse {
                            app.browse.reset_scroll();
                        }
                    },
                ))
            })
    }

    fn render_headphone_filters(&self, list: HeadphoneList, cx: &mut Context<Self>) -> Div {
        let Some(catalog) = self.headphones.catalog.as_ref() else {
            return div();
        };
        let search = self.headphone_search();
        let library = if list == HeadphoneList::Equalizer {
            self.eq.library(EqKind::Headphone)
        } else {
            None
        };
        let includes = |name: &str| library.is_none_or(|library| library.includes(name));
        let changed = cx.entity().downgrade();
        let results = search
            .rows_scope(catalog, includes)
            .map(|rows| match rows.len() {
                1 => "Show 1 headphone".into(),
                count => format!("Show {count} headphones"),
            })
            .map_err(str::to_owned);
        let controls = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.headphone_sort_controls(cx))
            .children(
                FILTERS
                    .into_iter()
                    .enumerate()
                    .filter_map(|(index, (facet, id))| {
                        let selected = &search.filters.facets[index];
                        let mut values: BTreeSet<_> = catalog
                            .entries()
                            .filter(|(name, _)| includes(name))
                            .flat_map(|(_, headphone)| facet.values(headphone))
                            .map(|value| value.into_owned())
                            .collect();
                        if values.is_empty() && selected.is_empty() {
                            return None;
                        }
                        let selected = values
                            .iter()
                            .find(|value| {
                                matches!(facet, Facet::Brand | Facet::Reviewer)
                                    && value.eq_ignore_ascii_case(selected)
                            })
                            .unwrap_or(selected)
                            .clone();
                        if !selected.is_empty() {
                            values.insert(selected.clone());
                        }
                        let choices = std::iter::once((String::new(), "Any".into()))
                            .chain(values.into_iter().map(|value| {
                                let label = facet.display(&value);
                                (value, label)
                            }))
                            .collect();
                        Some(self.form_select(
                            id,
                            facet.label(),
                            selected,
                            choices,
                            cx,
                            move |app, value, _cx| {
                                let search = app.headphone_search_mut();
                                search.filters.facets[index] = value;
                                search.reset_scroll();
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Measurement quality"),
            )
            .child(div().flex().flex_wrap().gap_2().children(
                QUALITIES.into_iter().enumerate().map(|(index, label)| {
                    Self::plot_toggle(
                        format!("headphone-quality-{index}"),
                        label,
                        search.filters.quality[index],
                        cx,
                        move |app, value, _cx| {
                            let search = app.headphone_search_mut();
                            search.filters.quality[index] = value;
                            search.reset_scroll();
                        },
                    )
                }),
            ))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Price (USD)"))
            .child(
                div().flex().gap_2().children(
                    [
                        (
                            true,
                            "headphone-price-min",
                            "Min price (USD)",
                            &search.filters.price_min,
                        ),
                        (
                            false,
                            "headphone-price-max",
                            "Max price (USD)",
                            &search.filters.price_max,
                        ),
                    ]
                    .map(|(min, id, prompt, value)| {
                        let changed = changed.clone();
                        div().flex_1().min_w_0().child(with_software_keyboard(
                            Input::new(id)
                                .aria_label(prompt)
                                .placeholder(if min { "Minimum" } else { "Maximum" })
                                .value(value.clone())
                                .on_text_change(move |value, _, cx| {
                                    let _ = changed.update(cx, |app, cx| {
                                        let search = app.headphone_search_mut();
                                        let bound = if min {
                                            &mut search.filters.price_min
                                        } else {
                                            &mut search.filters.price_max
                                        };
                                        *bound = value.into();
                                        search.reset_scroll();
                                        cx.notify();
                                    });
                                }),
                        ))
                    }),
                ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("headphone-filter-controls")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(controls),
            )
            .child(Self::filter_footer(
                ["headphone-clear-filters", "headphone-show-results"],
                results,
                list.page(),
                cx,
                |app, _| {
                    app.headphone_search_mut().clear_filters();
                    app.close_analysis_select();
                },
            ))
    }

    fn headphone_facts(
        &self,
        headphone: &Headphone,
        measurement: &HeadphoneMeasurement,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let theme = cx.theme();
        let notes = measurement
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty());
        let specs = measurement
            .specifications
            .as_ref()
            .map_or_else(Vec::new, |specs| {
                headphone_specifications(specs, self.local_state.values().units)
            });
        let source = headphone
            .connectivity_source
            .as_deref()
            .and_then(|url| reqwest::Url::parse(url).ok())
            .filter(|url| matches!(url.scheme(), "http" | "https"));
        let license = license_url(measurement.license.as_deref());
        if notes.is_none() && specs.is_empty() && source.is_none() && license.is_none() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .items_start()
                .child(
                    Self::plot_control(
                        "headphone-measurement-details",
                        Button::new("headphone-measurement-details", "Measurement details")
                            .variant(ButtonVariant::Secondary)
                            .selected(self.headphones.details_open),
                        "Measurement details",
                        cx,
                        |app| app.headphones.details_open = !app.headphones.details_open,
                    )
                    .aria_expanded(self.headphones.details_open),
                )
                .when(self.headphones.details_open, |el| {
                    el.child(
                        div()
                            .id("headphone-measurement-facts")
                            .debug_selector(|| "headphone-measurement-facts".into())
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .p_3()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.surface)
                            .when_some(notes.map(str::to_owned), |facts, note| {
                                facts.child(
                                    div()
                                        .id("headphone-measurement-note")
                                        .role(Role::Group)
                                        .aria_label(note.clone())
                                        .text_sm()
                                        .child(note),
                                )
                            })
                            .when(!specs.is_empty(), |facts| {
                                facts.child(fact_section("Specifications", specs))
                            })
                            .when_some(license, |facts, url| {
                                facts.child(div().flex().child(license_button(
                                    "headphone-measurement-license",
                                    url,
                                    cx,
                                )))
                            })
                            .when_some(source, |facts, url| {
                                facts.child(
                                    div().flex().child(Self::plot_control_action(
                                        "headphone-connectivity-source",
                                        Button::new(
                                            "headphone-connectivity-source",
                                            "Connectivity source",
                                        )
                                        .variant(ButtonVariant::Secondary),
                                        "Connectivity source",
                                        cx,
                                        move |_, _, cx| {
                                            crate::links::open_website(url.as_str(), cx)
                                        },
                                    )),
                                )
                            }),
                    )
                }),
        )
    }

    fn headphone_graph_picker(
        &self,
        current: HeadphoneGraphKind,
        kinds: Vec<HeadphoneGraphKind>,
        current_available: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let field = div().flex_1().min_w_0();
        if kinds.len() == 1 {
            return field.text_sm().truncate().child(current.label());
        }
        let options = kinds
            .iter()
            .enumerate()
            .map(|(index, &kind)| {
                let mut label = kind.label();
                if self.headphones.saved_images.contains(&kind) {
                    label.push_str(" · Saved image");
                }
                if kind == current && !current_available {
                    label.push_str(", unavailable");
                }
                SelectOption::new(index.to_string(), label)
                    .disabled(kind == current && !current_available)
            })
            .collect();
        let selected = kinds.iter().position(|&kind| kind == current).unwrap_or(0);
        let candidates: Vec<_> = kinds
            .iter()
            .copied()
            .filter(|&kind| kind != current || current_available)
            .collect();
        let toggle = cx.entity().downgrade();
        let change = toggle.clone();
        let highlight = toggle.clone();
        field
            .flex()
            .items_center()
            .gap_1()
            .child(
                div().flex_1().min_w_0().child(
                    Select::new("headphone-graph-picker")
                        .aria_label("Headphone graph")
                        .is_open(self.graph_dropdown_open)
                        .highlighted_index(self.menu_highlight.or(Some(selected)))
                        .options(options)
                        .selected(selected.to_string())
                        .on_highlight(move |index, _, cx| {
                            let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
                        })
                        .on_toggle(move |open, _, cx| {
                            let _ = toggle.update(cx, |app, cx| {
                                app.graph_dropdown_open = open;
                                if open {
                                    app.menu_highlight = Some(selected);
                                    app.display_open = false;
                                    app.options_menu_open = None;
                                    app.check_saved_headphone_images(candidates.clone(), cx);
                                }
                                cx.notify();
                            });
                        })
                        .on_change(move |value, _, cx| {
                            if let Some(&kind) =
                                value.parse::<usize>().ok().and_then(|i| kinds.get(i))
                            {
                                let _ = change
                                    .update(cx, |app, cx| app.select_headphone_graph(kind, cx));
                            }
                        }),
                ),
            )
            .child(self.graph_search_button(cx))
    }

    fn render_headphone_detail(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let full_values = self.frequency_values_open();
        // Short landscape windows use the compact composition of the
        // former full-screen plot: controls, plot, then info.
        use super::product_workspace::Section;
        let section = self.headphone_section;
        let compact = section == Section::Graphs
            && (self.content_height < 360.0 || self.product_chart_expanded);
        let selection = &self.headphones.selection;
        let body = div().flex().flex_col().gap_3();
        let Some(headphone) = self
            .headphones
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.0.get(&selection.name))
        else {
            return body.child("This model is no longer in the published catalog.");
        };
        let Some(graph) = self.headphone_graph() else {
            return body
                .child("This measurement is unavailable. Go back to choose another measurement.");
        };
        let measurement = &headphone.measurements[&graph.version];
        let is_public = measurement.public_graph(graph.view, graph.deviation);
        let can_fetch_data = self.can_fetch_headphone_data();
        let is_default = graph.version == headphone.default_measurement;
        let current = graph.kind();
        let available = self.headphone_graph_search_choices();
        let graph_available = |kind| available.contains(&kind);
        let current_available = graph_available(current);
        let mut choices = available.clone();
        if !current_available {
            choices.push(current);
        }
        let pins = &self.local_state.values().pinned_headphone_graphs;
        let pinned = pins.contains(&current);
        let picker = self.headphone_graph_picker(current, choices, current_available, cx);
        let quick_links: Vec<_> = pins
            .iter()
            .copied()
            .filter(|&kind| graph_available(kind))
            .map(|kind| {
                let label = kind.label();
                let id = format!("headphone-pinned-{label}");
                let selected = kind == current;
                Self::plot_control_action(
                    id.clone(),
                    Button::new(id, label.clone())
                        .variant(ButtonVariant::Secondary)
                        .selected(selected),
                    label,
                    cx,
                    move |app, _, cx| app.select_headphone_graph(kind, cx),
                )
                .aria_selected(selected)
            })
            .collect();
        let pin_button = graph_available(current).then(|| {
            let (text, label) = if pinned {
                ("Unpin", "Unpin graph")
            } else {
                ("Pin", "Pin graph")
            };
            Self::plot_control_action(
                "toggle-headphone-graph-pin",
                Button::new("toggle-headphone-graph-pin", text).variant(ButtonVariant::Secondary),
                label,
                cx,
                move |app, _, cx| {
                    app.change_graph_pins(
                        |preferences| toggle_pin(&mut preferences.pinned_headphone_graphs, current),
                        cx,
                    );
                },
            )
        });
        if section == Section::Eq {
            return body
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(headphone.target().to_owned()),
                )
                .child(self.product_eq_actions(EqKind::Headphone, Some(graph.name.clone()), cx));
        }
        let graph_controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(picker)
            .children(pin_button)
            .when(
                !compact && !full_values && self.content_width < 500.0,
                |el| el.child(self.product_expand_button(cx)),
            );
        let body = body.when(
            !full_values
                && !compact
                && (section != Section::Graphs
                    || matches!(self.headphones.plot, Plot::Unavailable)),
            |el| {
                let mut model = Facet::Category.display(&headphone.shape);
                if !headphone.connectivity.is_empty() {
                    let connection = Facet::Connectivity.display(&headphone.connectivity);
                    model.push_str(&format!(" · {connection}"));
                }
                if let Some(price) = headphone.price() {
                    model.push_str(&format!(" · ${price:.2}"));
                }
                let score = if is_default {
                    "Score"
                } else {
                    "Default measurement score"
                };
                let mut quality = format!("Measurement quality {}", measurement.quality);
                if let Some(recommendation) = &measurement.recommendation {
                    quality.push_str(&format!(" · Recommended {recommendation}"));
                }
                if let Some(mv) = measurement
                    .sensitivity_mv
                    .as_ref()
                    .and_then(Number::value)
                    .filter(|mv| *mv > 0.0)
                {
                    quality.push_str(&format!(" · {mv} mV at 94 dB SPL"));
                }
                el.child(
                    div()
                        .id("headphone-model-facts")
                        .role(Role::Group)
                        .aria_label(model.clone())
                        .text_color(theme.text_secondary)
                        .child(model),
                )
                .when(
                    headphone.score.is_some() || headphone.score_eq.is_some(),
                    |el| {
                        let scores = format!(
                            "{score} {} · With EQ {}",
                            display_score(headphone.score),
                            display_score(headphone.score_eq),
                        );
                        el.child(
                            div()
                                .id("headphone-detail-scores")
                                .role(Role::Group)
                                .aria_label(scores.clone())
                                .text_color(theme.text_secondary)
                                .child(scores),
                        )
                    },
                )
                .child(
                    div()
                        .id("headphone-measurement-quality")
                        .role(Role::Group)
                        .aria_label(quality.clone())
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(quality),
                )
                .when(
                    section == Section::Details
                        || matches!(self.headphones.plot, Plot::Unavailable),
                    |el| {
                        el.child(
                            div().flex().flex_wrap().gap_2().children(
                                published_reviews(measurement_reviews(
                                    measurement.review.as_deref(),
                                    measurement.reviews.as_ref(),
                                ))
                                .enumerate()
                                .map(|(index, (label, url))| {
                                    let id = format!("headphone-review-{index}");
                                    Self::plot_control_action(
                                        id.clone(),
                                        Button::new(id, label.clone()),
                                        label,
                                        cx,
                                        move |_, _, cx| {
                                            crate::links::open_website(url.as_str(), cx)
                                        },
                                    )
                                }),
                            ),
                        )
                        .children(self.headphone_facts(
                            headphone,
                            measurement,
                            cx,
                        ))
                    },
                )
            },
        );
        let mut measurement_labels = vec![
            crate::catalog::origin_label(&measurement.origin, &graph.version, false).to_owned(),
            headphone.target().to_owned(),
        ];
        if is_default {
            measurement_labels.push("Default measurement".into());
        }
        if measurement.has_public_graphs() == Some(false) {
            measurement_labels.push("No public plots".into());
        }
        if self.headphones.freshness.is_saved() {
            measurement_labels.push("Saved headphone catalog".into());
        }
        let measurement_label = measurement_labels.join(" · ");
        let measurement_info = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("current-measurement")
                    .role(Role::Group)
                    .aria_label(measurement_label.clone())
                    .min_w_0()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(measurement_label.clone()),
            )
            .when(
                !is_default
                    && headphone
                        .measurements
                        .contains_key(&headphone.default_measurement),
                |el| {
                    let version = headphone.default_measurement.clone();
                    el.child(
                        div().flex().child(Self::plot_control_action(
                            "headphone-default-measurement",
                            Button::new(
                                "headphone-default-measurement",
                                "Open default measurement",
                            )
                            .size(gpui_ui_kit::ButtonSize::Sm)
                            .variant(ButtonVariant::Secondary),
                            "Open default headphone measurement",
                            cx,
                            move |app, _, cx| app.switch_headphone_version(&version, cx),
                        )),
                    )
                },
            )
            .when(!quick_links.is_empty(), |el| {
                el.child(div().flex().flex_wrap().gap_2().children(quick_links))
            })
            .when_some(self.settings.notice.clone(), |el, notice| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(notice),
                )
            });
        if section == Section::Summary || section == Section::Details {
            return body
                .child(measurement_info)
                .when(section == Section::Summary, |el| {
                    el.child(self.render_collection_buttons(
                        "headphone",
                        selection.name.clone(),
                        headphone.price(),
                        cx,
                    ))
                });
        }
        let plot = match &self.headphones.plot {
            Plot::Loading => div()
                .flex()
                .items_center()
                .gap_2()
                .child(Spinner::new().size(SpinnerSize::Sm))
                .child("Loading plot…"),
            Plot::Interactive(plot) => {
                // HeadphoneDetail provides plot display options via the header's Display
                // popover button; avoid duplicating an inline options wall above the chart.
                self.render_interactive_headphone_plot(plot, &graph, compact, cx)
            }
            Plot::Picture(image) => {
                let caption = if image.saved {
                    "Saved measurement image"
                } else {
                    "Published measurement image"
                };
                div()
                    .map(|el| {
                        let title = format!(
                            "{} · {} · {} · {} · {}",
                            graph.name,
                            current.label(),
                            source_name(&graph.origin),
                            graph.version,
                            measurement_label
                        );
                        el.child(Self::picture_zoom_button(
                            "headphone-picture-zoom",
                            &title,
                            image,
                            cx,
                        ))
                    })
                    .child(plot_picture(image.value.clone(), self.content_width))
                    .child(
                        div()
                            .id("headphone-picture-source")
                            .role(Role::Group)
                            .aria_label(caption)
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(caption),
                    )
            }
            Plot::Unavailable => {
                let message = match is_public {
                    Some(false) => "No public plot is published for this graph.",
                    _ if self.online_requests => "The published plot is unavailable.",
                    _ => "Connect to load this plot.",
                };
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("headphone-plot-unavailable")
                            .role(Role::Group)
                            .aria_label(message)
                            .child(message),
                    )
                    .when(
                        self.online_requests && (is_public != Some(false) || can_fetch_data),
                        |el| {
                            el.child(Button::new("headphone-plot-retry", "Retry").on_click_event(
                                cx.listener(|app, _, _, cx| app.load_headphone_plot(cx)),
                            ))
                        },
                    )
            }
        };
        let share = (is_public != Some(false)).then(|| {
            use crate::links::{self, LinkAction};
            let url = graph.url("html");
            let action = LinkAction::for_link(cx, false);
            let label = if matches!(action, LinkAction::Share) {
                "Share graph link"
            } else {
                "Copy graph link"
            };
            Self::plot_control_action(
                "headphone-graph-share",
                Button::new(
                    "headphone-graph-share",
                    if full_values { action.label() } else { label },
                ),
                label,
                cx,
                move |_, _, cx| {
                    links::share_or_copy_website_link(&url, cx);
                },
            )
        });
        if full_values || compact {
            return body
                .flex_1()
                .min_h_0()
                .gap_1()
                .child(
                    graph_controls
                        .h(px(HEADPHONE_PLOT_HEADER_HEIGHT))
                        .flex_shrink_0(),
                )
                .child(plot)
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .child(measurement_info.flex_1().min_w_0())
                        .children(share),
                );
        }
        let body = body
            .child(measurement_info)
            .child(graph_controls)
            .when(self.has_curve_data(), |el| {
                el.child(self.data_export_controls(cx))
            })
            .child(plot)
            .children(self.headphone_target_controls(&graph, cx));
        body.children(share)
    }
}

fn headphone_specifications(
    specs: &HeadphoneSpecifications,
    units: Units,
) -> Vec<(&'static str, String)> {
    // Headphone weights are stored in grams and are light enough to display in ounces.
    const GRAMS_PER_OUNCE: f64 = 28.349_523_125;
    let mut facts: Vec<_> = [
        ("Impedance", specs.impedance.as_ref(), "Ω"),
        ("Sensitivity", specs.sensitivity.as_ref(), "dB"),
        ("Driver size", specs.driver_size.as_ref(), "mm"),
    ]
    .into_iter()
    .filter_map(|(label, number, unit)| {
        let value = format_value(number?.value()?);
        Some((label, format!("{value} {unit}")))
    })
    .collect();
    if let Some(grams) = specs.weight.as_ref().and_then(Number::value) {
        let weight = match units {
            Units::Metric => format!("{} g", format_value(grams)),
            Units::Imperial => format!("{} oz", format_value(grams / GRAMS_PER_OUNCE)),
        };
        facts.push(("Weight", weight));
    }
    if let Some(anc) = specs.noise_cancelling {
        facts.push((
            "Active noise cancellation",
            if anc { "Yes" } else { "No" }.into(),
        ));
    }
    if let Some(codecs) = &specs.bluetooth_codecs {
        let codecs = codecs
            .iter()
            .map(|codec| codec.trim())
            .filter(|codec| !codec.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        if !codecs.is_empty() {
            facts.push(("Bluetooth codecs", codecs));
        }
    }
    facts
}

fn display_score(score: Option<f64>) -> String {
    score.map_or_else(|| "—".into(), |score| format!("{score:.1}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::published_catalog::CatalogFile;
    use gpui::{
        Modifiers, MouseButton, PinchEvent, PointerDevice, PointerEvent, PointerPhase,
        TestAppContext, TouchPhase, VisualTestContext, point, size,
    };

    const CATALOG: &str = r#"{
        "Acme Buds": {
            "brand": "Acme", "shape": "in-ear", "type": "wireless", "price": "220.0", "default_measurement": "new",
            "default_eq": "autoeq_score", "score": 78.21, "score_eq": 90.57,
            "measurements": {
                "old": {
                    "origin": "Review A", "quality": "medium", "notes": "Revision one ear tips.",
                    "specifications": {"driver_size": 7, "noise_cancelling": false}
                },
                "new": {
                    "origin": "Review B", "quality": "high", "notes": "Revision two ear tips.",
                    "review": "https://example.com/lab",
                    "reviews": {"Lab": "https://example.com/lab", "Listening": "https://example.com/listening", "Invalid": "file:///path"},
                    "specifications": {"driver_size": 10, "weight": 30, "noise_cancelling": true, "bluetooth_codecs": ["AAC", "SBC"]}
                }
            }
        },
        "Basic Phones": {
            "brand": "Basic", "shape": "over-ear", "type": "wired", "price": "40.0", "default_measurement": "asr",
            "measurements": {"asr":{"origin":"ASR"}}
        }
    }"#;

    #[test]
    fn headphone_link_matches_a_misspelling_and_the_published_connectivity_parameter() {
        let catalog = serde_json::from_str(CATALOG).unwrap();
        let restore = |query: &str| {
            let url = reqwest::Url::parse(&format!(
                "https://www.spinorama.org/headphone_scores.html?{query}"
            ))
            .unwrap();
            HeadphoneSearch::from_params(&crate::links::params(&url))
        };
        let search =
            restore("search=acme+bds&power=wireless&quality=low,high&priceMax=220&sort=scoreEQ");
        let rows = search.rows(&catalog).unwrap();
        assert_eq!(
            rows.iter().map(|row| row.0).collect::<Vec<_>>(),
            ["Acme Buds"]
        );
        let shared =
            reqwest::Url::parse(&search.share_url(HeadphoneList::Ranking).unwrap()).unwrap();
        let params = crate::links::params(&shared);
        assert_eq!(shared.path(), "/headphone_scores.html");
        assert_eq!(params["power"], "wireless");
        assert_eq!(params["quality"], "high,low");
        assert_eq!(params["priceMax"], "220");
        assert_eq!(params["sort"], "scoreEQ");
        let wired = restore("search=acme+bds&power=wired");
        assert!(wired.rows(&catalog).unwrap().is_empty());
        let legacy = restore("connectivity=wired");
        assert_eq!(legacy.rows(&catalog).unwrap()[0].0, "Basic Phones");
        let invalid = restore("priceMin=220&priceMax=219");
        assert_eq!(
            invalid.rows(&catalog).err(),
            Some("The minimum price exceeds the maximum.")
        );
    }

    #[test]
    fn rankings_keep_unscored_models_and_filter_by_the_displayed_price() {
        let catalog: HeadphoneCatalog = serde_json::from_str(CATALOG).unwrap();
        let mut search = HeadphoneSearch {
            filters: super::HeadphoneFilters {
                sort: Sort::ScoreEq,
                ..Default::default()
            },
            ..HeadphoneSearch::default()
        };
        let rows = search.rows(&catalog).unwrap();
        assert_eq!(
            rows.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            ["Acme Buds", "Basic Phones"]
        );
        assert_eq!(display_score(rows[1].1.score), "—");
        search.filters.price_max = "115".into();
        assert_eq!(search.rows(&catalog).unwrap()[0].0, "Basic Phones");
        search.filters.facets[3] = "Review B".into();
        search.filters.price_max.clear();
        let rows = search.rows(&catalog).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "Acme Buds");
    }

    #[gpui::test]
    async fn headphone_ranking_filters_can_be_changed_and_shared(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.headphones.catalog = Some(serde_json::from_str(CATALOG).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.open_link(
                "https://www.spinorama.org/headphone_scores.html?search=acme+bds&power=wireless&quality=high,low&priceMax=220",
                None,
                cx,
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        assert!(cx.debug_bounds("headphone-result-0").is_some());
        assert!(cx.debug_bounds("headphone-pagination").unwrap().size.width > px(320.0));
        assert!(cx.debug_bounds("headphone-result-1").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(tree.contains("1 headphone"), "{tree}");
            assert!(tree.contains("Browse headphones"), "{tree}");
        }
        click(&mut cx, "headphone-filter-button");
        assert!(cx.debug_bounds("headphone-connectivity-trigger").is_some());
        click(&mut cx, "headphone-quality-0");
        click(&mut cx, "headphone-quality-1");
        click(&mut cx, "headphone-show-results");
        assert!(cx.debug_bounds("headphone-result-0").is_some());
        click(&mut cx, "headphone-copy-list");
        let copied = cx.read_from_clipboard().unwrap().text().unwrap();
        let url = reqwest::Url::parse(&copied).unwrap();
        let params = crate::links::params(&url);
        assert_eq!(params["quality"], "medium,low");
        assert_eq!(params["power"], "wireless");
        assert_eq!(params["search"], "acme bds");
        assert_eq!(params["priceMax"], "220");
        click(&mut cx, "headphone-result-0");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::HeadphoneDetail);
                assert_eq!(app.headphones.back, Page::HeadphoneRanking);
                assert_eq!(app.headphones.selection.version, "new");
            })
            .unwrap();
    }

    #[gpui::test]
    async fn headphone_plot_links_return_to_the_scrolled_ranking(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let catalog = || {
            let mut catalog: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
            let headphone = catalog["Acme Buds"].clone();
            for index in 1..=20 {
                catalog[format!("Acme Buds {index:02}")] = headphone.clone();
            }
            serde_json::from_value(catalog).unwrap()
        };
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.headphones.catalog = Some(catalog());
            app.headphones.load = LoadState::Loaded;
            app.open_website_link(
                "https://www.spinorama.org/headphone_scores.html?search=Acme&power=wireless&sort=scoreEQ",
                cx,
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(700.0)));
        let mut phone = VisualTestContext::from_window(window.into(), cx);
        phone.run_until_parked();
        let first = phone.debug_bounds("headphone-result-0").unwrap();
        let scrolled = phone.debug_bounds("headphone-result-7").unwrap();
        assert!(scrolled.top() >= first.top() && scrolled.bottom() < px(700.0));

        window
            .update(&mut phone, |app, _, cx| {
                app.open_website_link(
                    "spinorama://open/headphones/Acme%20Buds/Review%20A/old/Target%20Deviation.html",
                    cx,
                );
                assert_eq!(app.page, Page::HeadphoneDetail);
                assert_eq!(app.headphones.selection.version, "old");
            })
            .unwrap();
        phone.run_until_parked();

        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        click(&mut phone, "context-help");
        phone.write_to_clipboard(gpui::ClipboardItem::new_string(
            "https://www.spinorama.org/headphones/Acme%20Buds/Review%20B/new/Target%20Deviation.html"
                .into(),
        ));
        click(&mut phone, "paste-website-link");
        let saved = window
            .update(&mut phone, |app, _, _| {
                assert_eq!(app.page, Page::HeadphoneDetail);
                assert_eq!(app.headphones.selection.version, "new");
                app.activity_session().unwrap().encode().unwrap()
            })
            .unwrap();

        let check_ranking = |app: &mut SpinoramaApp| {
            assert_eq!(app.page, Page::HeadphoneRanking);
            let ranking = app.headphone_search();
            assert_eq!(ranking.words, "Acme");
            assert_eq!(ranking.filters.facets[2], "wireless");
            assert_eq!(ranking.filters.sort, Sort::ScoreEq);
        };
        window
            .update(&mut phone, |app, _, _| {
                assert_eq!(app.headphones.back, Page::HeadphoneRanking);
            })
            .unwrap();
        click(&mut phone, "navigation-back");
        window
            .update(&mut phone, |app, _, _| check_ranking(app))
            .unwrap();
        assert_eq!(phone.debug_bounds("headphone-result-7"), Some(scrolled));

        let restored = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.headphones.catalog = Some(catalog());
            app.headphones.load = LoadState::Loaded;
            let session = crate::app::session::ActivitySession::decode(&saved).unwrap();
            app.restore_activity_session(session, cx);
            app
        });
        cx.simulate_window_resize(restored.into(), size(px(390.0), px(700.0)));
        let mut recreated = VisualTestContext::from_window(restored.into(), cx);
        recreated.run_until_parked();
        restored
            .update(&mut recreated, |app, _, _| {
                assert_eq!(app.page, Page::HeadphoneDetail);
                assert_eq!(app.headphones.selection.version, "new");
            })
            .unwrap();
        restored
            .update(&mut recreated, |app, _, _| {
                assert_eq!(app.headphones.back, Page::HeadphoneRanking);
            })
            .unwrap();
        click(&mut recreated, "navigation-back");
        restored
            .update(&mut recreated, |app, _, _| check_ranking(app))
            .unwrap();
        assert_eq!(recreated.debug_bounds("headphone-result-7"), Some(scrolled));
    }

    #[gpui::test]
    async fn phone_ranking_opens_the_exact_default_measurement_from_disk(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let local = crate::preferences::LocalState::open(Some(directory.path()));
        let mut catalog: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
        catalog["Acme Buds"]["measurements"]["new"]["license"] =
            "https://example.org/new-measurement-license".into();
        catalog["Acme Buds"]["measurements"]["old"]["license"] = "file:///local-license".into();
        std::fs::write(
            local.catalog_cache_path(CatalogFile::Headphones).unwrap(),
            serde_json::to_vec(&catalog).unwrap(),
        )
        .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.page = Page::Browse;
            app.headphones.ranking.filters.sort = Sort::ScoreEq;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        for selector in [
            "open-explore",
            "explore-headphone-ranking",
            "headphone-result-0",
        ] {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        }
        let graph = window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::HeadphoneDetail);
                assert_eq!(app.headphones.freshness, CatalogFreshness::Saved);
                app.headphone_graph().unwrap()
            })
            .unwrap();
        assert_eq!(graph.name, "Acme Buds");
        assert_eq!(graph.origin, "Review B");
        assert_eq!(graph.version, "new");
        assert_eq!(graph.view, GraphView::Reference);

        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        assert!(cx.debug_bounds("headphone-measurement-facts").is_none());
        click(&mut cx, "open-speaker-info");
        click(&mut cx, "headphone-measurement-details");
        assert!(cx.debug_bounds("headphone-measurement-facts").is_some());
        click(&mut cx, "headphone-measurement-license");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://example.org/new-measurement-license")
        );
        assert!(cx.debug_bounds("headphone-review-1").is_some());
        assert!(cx.debug_bounds("headphone-review-2").is_none());
        let accessible = std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0");
        let tree = |cx: &mut VisualTestContext| {
            window
                .update(cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree")
        };
        if accessible {
            let current = tree(&mut cx);
            for text in [
                "Acme Buds",
                "Wireless",
                "Default",
                "Revision two ear tips.",
                "10 mm",
                "AAC, SBC",
                "Measurement quality high",
            ] {
                assert!(current.contains(text), "missing {text}");
            }
        }
        click(&mut cx, "product-measurement-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("headphone-measurement-facts").is_some());
        assert!(cx.debug_bounds("headphone-measurement-license").is_none());
        assert!(cx.debug_bounds("headphone-review-0").is_none());
        if accessible {
            let alternate = tree(&mut cx);
            for text in [
                "Default measurement score",
                "Revision one ear tips.",
                "7 mm",
                "Active noise cancellation, No",
                "Review A · old",
            ] {
                assert!(alternate.contains(text), "missing {text}");
            }
            assert!(!alternate.contains("Revision two ear tips."));
            assert!(!alternate.contains("AAC, SBC"));
        }
    }

    #[gpui::test]
    async fn headphone_catalogue_can_switch_to_compact_rows(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut catalog: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
            let headphone = catalog["Acme Buds"].clone();
            for index in 1..=3 {
                catalog[format!("Acme Buds {index:02}")] = headphone.clone();
            }
            let mut app = SpinoramaApp::new_offline(cx);
            app.headphones.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.page = Page::HeadphoneBrowse;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let search = cx.debug_bounds("headphone-search").unwrap();
        let first = cx.debug_bounds("headphone-result-0").unwrap();
        let second = cx.debug_bounds("headphone-result-1").unwrap();
        assert!(search.bottom() <= first.top(), "{search:?} vs {first:?}");
        assert_eq!(first.top(), second.top());
        let layout = cx.debug_bounds("headphone-layout").unwrap().center();
        cx.simulate_mouse_down(layout, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(layout, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let first = cx.debug_bounds("headphone-result-0").unwrap();
        let second = cx.debug_bounds("headphone-result-1").unwrap();
        assert_eq!(first.size.height, px(88.0));
        assert!(first.bottom() <= second.top());
        // Tapping a row opens the headphone on the merged detail page.
        let at = first.center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::HeadphoneDetail);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn headphone_picker_guides_users_to_published_plots(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut metadata: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
            let measurements = &mut metadata["Acme Buds"]["measurements"];
            measurements["new"]["public_graphs"] = serde_json::json!({});
            measurements["old"]["public_graphs"] =
                serde_json::json!({"reference": ["Target Deviation"]});
            let mut app = SpinoramaApp::new_offline(cx);
            app.headphones.catalog = Some(serde_json::from_value(metadata).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.open_headphone("Acme Buds".into(), cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        let graph = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.headphone_graph().unwrap())
                .unwrap()
        };
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        assert_eq!(graph(&mut cx).version, "old");
        assert!(graph(&mut cx).deviation);
        click(&mut cx, "headphone-graph-share");
        assert!(
            cx.read_from_clipboard()
                .unwrap()
                .text()
                .unwrap()
                .ends_with("/old/Target%20Deviation.html")
        );

        click(&mut cx, "product-measurement-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        assert_eq!(graph(&mut cx).version, "new");
        assert!(cx.debug_bounds("headphone-measurement-details").is_some());
        assert!(cx.debug_bounds("headphone-graph-share").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("No public plots"), "{tree}");
        }

        window.update(&mut cx, |app, _, cx| app.open_link(
            "https://www.spinorama.org/headphones/Acme%20Buds/Review%20A/old/Frequency%20Response%20Compensated.html",
            None,
            cx,
        )).unwrap();
        cx.run_until_parked();
        assert_eq!(graph(&mut cx).version, "old");
        assert!(!graph(&mut cx).deviation);
        assert!(cx.debug_bounds("headphone-graph-share").is_none());

        let picker = "headphone-graph-picker-trigger";
        let trigger = cx.debug_bounds(picker).expect("graph picker");
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: trigger.center(),
            delta: gpui::ScrollDelta::Lines(gpui::Point::new(0.0, -20.0)),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds(picker).unwrap().top() < px(500.0));
        click(&mut cx, picker);
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Frequency response, unavailable"), "{tree}");
            assert!(!tree.contains("EQ for Harman"), "{tree}");
        }
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(graph(&mut cx).version, "old");
        assert!(graph(&mut cx).deviation);
        assert!(cx.debug_bounds("headphone-graph-picker-option-1").is_none());
        assert!(cx.debug_bounds("headphone-graph-share").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::HeadphoneDetail)
            })
            .unwrap();
    }

    #[gpui::test]
    async fn headphone_picker_labels_the_images_saved_for_each_measurement(
        cx: &mut TestAppContext,
    ) {
        use crate::preferences::LocalState;
        use sha2::{Digest, Sha256};

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temporary = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temporary.path()));
        let cache = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&cache).unwrap();
        let asset = |origin: &str, version: &str, deviation| {
            let url = HeadphoneGraph {
                name: "Acme Buds".into(),
                origin: origin.into(),
                version: version.into(),
                view: GraphView::Reference,
                deviation,
            }
            .url("webp");
            cache.join(format!("{:x}.asset", Sha256::digest(url)))
        };
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([42, 90, 180, 255]));
        for path in [
            asset("Review B", "new", true),
            asset("Review A", "old", false),
        ] {
            picture
                .save_with_format(path, image::ImageFormat::Png)
                .unwrap();
        }
        std::fs::write(asset("Review B", "new", false), b"RIFF\x00\x00\x00\x00WEBP").unwrap();
        let window = cx.add_window(|_, cx| {
            let mut catalog: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
            for version in ["new", "old"] {
                catalog["Acme Buds"]["measurements"][version]["public_graphs"] = serde_json::json!({
                    "reference": ["Frequency Response Compensated", "Target Deviation"]
                });
            }
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.headphones.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.open_headphone("Acme Buds".into(), cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        let assert_labels = |cx: &mut VisualTestContext, saved: &str, missing: &str| {
            if let Some(tree) = window
                .update(cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
            {
                assert!(tree.contains(&format!("{saved} · Saved image")), "{tree}");
                assert!(
                    !tree.contains(&format!("{missing} · Saved image")),
                    "{tree}"
                );
            }
        };
        let frequency = "Reference · Frequency response";
        let deviation = "Reference · Target deviation";
        let picker = "headphone-graph-picker-trigger";
        window
            .update(&mut cx, |app, _, _| {
                assert!(matches!(app.headphones.plot, Plot::Unavailable));
            })
            .unwrap();
        click(&mut cx, picker);
        assert_labels(&mut cx, deviation, frequency);
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert!(matches!(&app.headphones.plot, Plot::Picture(image) if image.saved));
            })
            .unwrap();
        click(&mut cx, "product-measurement-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        click(&mut cx, picker);
        assert_labels(&mut cx, frequency, deviation);
    }

    #[gpui::test]
    async fn headphone_graph_pins_reorder_and_open_the_exact_available_view(
        cx: &mut TestAppContext,
    ) {
        use crate::preferences::LocalState;

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let headphone = |cx: &mut Context<SpinoramaApp>| {
            let mut metadata: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
            let measurements = &mut metadata["Acme Buds"]["measurements"];
            measurements["new"]["public_graphs"] = serde_json::json!({
                "reference": ["Frequency Response Compensated"],
                "autoeq_score": ["Target Deviation"]
            });
            measurements["old"]["public_graphs"] =
                serde_json::json!({"reference": ["Frequency Response Compensated"]});
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.headphones.catalog = Some(serde_json::from_value(metadata).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.open_headphone("Acme Buds".into(), cx);
            app
        };
        let window = cx.add_window(|_, cx| headphone(cx));
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let position = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        let frequency = "headphone-pinned-Reference · Frequency response";
        let harman = "headphone-pinned-EQ for Harman · Target deviation";
        let pin = "toggle-headphone-graph-pin";
        click(&mut cx, pin);
        click(&mut cx, "headphone-graph-picker-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        click(&mut cx, pin);
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.headphones.selection.view, GraphView::HarmanEq);
                assert!(app.headphones.selection.deviation);
                app.page = Page::Settings;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "settings-pins");
        click(&mut cx, "pin-Move up-EQ for Harman · Target deviation");

        let reopened = cx.add_window(|_, cx| headphone(cx));
        cx.simulate_window_resize(reopened.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(reopened.into(), &cx);
        cx.run_until_parked();
        let first = cx.debug_bounds(harman).unwrap();
        let second = cx.debug_bounds(frequency).unwrap();
        assert!(first.top() < second.top() || first.left() < second.left());
        click(&mut cx, harman);
        click(&mut cx, "headphone-graph-share");
        assert!(
            cx.read_from_clipboard()
                .unwrap()
                .text()
                .unwrap()
                .ends_with("/new_eq_autoeq_score/Target%20Deviation.html")
        );
        click(&mut cx, "product-measurement-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds(harman).is_none());
        assert!(cx.debug_bounds(frequency).is_some());
        click(&mut cx, "product-measurement-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds(harman).is_some());
        click(&mut cx, harman);
        click(&mut cx, pin);
        assert!(cx.debug_bounds(harman).is_none());
    }

    #[gpui::test]
    async fn headphone_detail_offers_on_device_eq_generation(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::HeadphoneDetail;
            app.headphones.catalog = Some(serde_json::from_str(CATALOG).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.headphones.selection = Selection {
                name: "Acme Buds".into(),
                version: "new".into(),
                ..Selection::default()
            };
            let figure = serde_json::json!({
                "data":[
                    {"name":"Response","x":[20.0,200.0,2000.0,20000.0],"y":[0.0,1.0,2.0,3.0]},
                    {"name":"Target","x":[20.0,2000.0,20000.0],"y":[1.0,3.0,4.0]}
                ],
                "layout":{"xaxis":{"type":"log","range":[20.0_f64.log10(),20000.0_f64.log10()]}}
            });
            app.headphones.plot =
                Plot::Interactive(Box::new(crate::api::parse_plot(&figure).unwrap()));
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let at = cx.debug_bounds("product-eq").unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        let at = cx
            .debug_bounds("generate-product-eq")
            .expect("generate EQ button")
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let confirm = cx.debug_bounds("confirm-generate-eq").unwrap().center();
        cx.simulate_click(confirm, Modifiers::default());
        cx.run_until_parked();
        // Generation runs on the background executor; by the time the
        // test parks it has stored a preset and opened it.
        let stored = window
            .update(&mut cx, |app, _, _| {
                app.local_state.values().generated_eq.iter().any(|entry| {
                    entry.kind == crate::eq::EqKind::Headphone.key() && entry.product == "Acme Buds"
                })
            })
            .unwrap();
        assert!(stored, "generated preset is stored for the headphone");
    }

    #[gpui::test]
    async fn phone_plot_inspects_a_log_frequency_and_discards_protected_data(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx).with_safe_area(|| gpui::Edges {
                bottom: px(24.0),
                ..gpui::Edges::default()
            });
            app.local_state = crate::preferences::LocalState::open(Some(directory.path()));
            app.page = Page::HeadphoneDetail;
            app.headphones.catalog = Some(serde_json::from_str(CATALOG).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.headphones.selection = Selection {
                name: "Acme Buds".into(),
                version: "new".into(),
                ..Selection::default()
            };
            let figure = serde_json::json!({
                "data":[
                    {"name":"Response","x":[20.0,200.0,2000.0,20000.0],"y":[0.0,1.0,2.0,3.0]},
                    {"name":"Target","x":[20.0,2000.0,20000.0],"y":[1.0,3.0,4.0]}
                ],
                "layout":{"xaxis":{"type":"log","range":[20.0_f64.log10(),20000.0_f64.log10()]}}
            });
            app.headphones.plot =
                Plot::Interactive(Box::new(crate::api::parse_plot(&figure).unwrap()));
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let area = cx
            .debug_bounds("frequency-cursor-area")
            .expect("chart cursor area");
        assert!(area.size.width < px(390.0));
        cx.simulate_mouse_down(area.center(), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(area.center(), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                let frequency = app.active_frequency_cursor().expect("probe selected");
                assert!((frequency - 632.4555).abs() < 0.5, "{frequency}");
            })
            .unwrap();
        let reset = cx.debug_bounds("headphone-reset-view").unwrap();
        assert!(
            reset.right() <= px(390.0),
            "reset extends beyond the phone: {reset:?}"
        );
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        window
            .update(&mut cx, |app, _, cx| {
                app.headphones.inspection.set_cursor(20_000.0);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let controls = cx.debug_bounds("headphone-plot-controls").unwrap();
        for id in [
            "plot-inspect-toggle",
            "plot-values-toggle",
            "headphone-zoom-in",
            "headphone-zoom-out",
            "headphone-reset-view",
        ] {
            let action = cx.debug_bounds(id).expect(id);
            assert!(
                action.left() >= controls.left() && action.right() <= controls.right(),
                "{id}: {action:?} outside {controls:?}"
            );
        }
        window
            .update(&mut cx, |app, _, cx| {
                app.headphones.inspection.set_cursor(632.4555);
                cx.notify();
            })
            .unwrap();
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();

        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        let cursor = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.active_frequency_cursor())
                .unwrap()
        };
        let range = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.visible_frequency_range())
                .unwrap()
                .unwrap()
        };
        let initial = cursor(&mut cx);
        cx.simulate_keystrokes("right");
        assert!(cursor(&mut cx) > initial);
        click(&mut cx, "plot-values-toggle");
        assert!(cx.debug_bounds("plot-values-list").is_some());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            window
                .update(&mut cx, |app, _, cx| {
                    app.headphones.inspection.set_cursor(200.0);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(tree.contains("Response, SPL, 1.00 dB · Sample"), "{tree}");
            assert!(
                tree.contains("Target, SPL, 2.00 dB · Interpolated"),
                "{tree}"
            );
        }
        let before_reading = cursor(&mut cx);
        click(&mut cx, "headphone-higher-frequency");
        assert!(cursor(&mut cx) > before_reading);
        click(&mut cx, "plot-values-toggle");
        click(&mut cx, "plot-inspect-toggle");

        let area = cx.debug_bounds("frequency-cursor-area").unwrap();
        let whole = range(&mut cx);
        cx.simulate_mouse_move(area.center(), None, Modifiers::default());
        cx.simulate_event(PinchEvent {
            position: area.center(),
            delta: 1.0,
            phase: TouchPhase::Moved,
            modifiers: Modifiers::default(),
        });
        let zoomed = range(&mut cx);
        assert!(zoomed.0 > whole.0 && zoomed.1 < whole.1);
        let swipe = |cx: &mut VisualTestContext, phase, dx| {
            cx.simulate_event(PointerEvent {
                phase,
                device: PointerDevice::Touch,
                pointer_id: 1,
                timestamp_ns: 0,
                position: area.center() + point(px(dx), px(0.0)),
                pressure: None,
                buttons: Vec::new(),
                modifiers: Modifiers::default(),
            });
            cx.run_until_parked();
        };
        swipe(&mut cx, PointerPhase::Down, 0.0);
        swipe(&mut cx, PointerPhase::Move, 48.0);
        swipe(&mut cx, PointerPhase::Up, 48.0);
        let panned = range(&mut cx);
        assert!(panned.0 < zoomed.0 && panned.1 < zoomed.1);
        assert!(cursor(&mut cx).is_none());

        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        let chart = cx
            .debug_bounds("headphone-frequency-chart")
            .expect("landscape chart with both axes");
        assert!(chart.bottom() <= px(360.0), "{chart:?}");
        assert_eq!(range(&mut cx), panned);
        click(&mut cx, "headphone-reset-view");
        assert_eq!(range(&mut cx), whole);
        click(&mut cx, "plot-inspect-toggle");
        click(&mut cx, "plot-values-toggle");
        // The merged detail page scrolls; bring the values list into view.
        let toggle = cx.debug_bounds("plot-values-toggle").unwrap();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: toggle.center(),
            delta: gpui::ScrollDelta::Lines(gpui::Point::new(0.0, -20.0)),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-values-list").is_some());
        cx.simulate_window_resize(window.into(), size(px(620.0), px(320.0)));
        cx.run_until_parked();
        let values = cx.debug_bounds("plot-values-list").unwrap();
        let stepper = cx.debug_bounds("headphone-higher-frequency").unwrap();
        let share = cx.debug_bounds("headphone-graph-share").unwrap();
        assert!(stepper.bottom() <= values.top(), "{stepper:?}, {values:?}");
        assert!(values.size.height >= px(40.0), "{values:?}, {share:?}");
        assert!(
            values.bottom() <= share.top() && share.bottom() <= px(296.0),
            "{values:?}, {share:?}"
        );
        click(&mut cx, "headphone-graph-share");
        assert!(cx.read_from_clipboard().unwrap().text().unwrap().ends_with(
            "/headphones/Acme%20Buds/Review%20B/new/Frequency%20Response%20Compensated.html"
        ));
        let first = cx.debug_bounds("plot-value-row-0").unwrap();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: values.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-80.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-value-row-0").unwrap().top() < first.top());
        assert_eq!(cx.debug_bounds("headphone-higher-frequency"), Some(stepper));
        assert_eq!(cx.debug_bounds("headphone-graph-share"), Some(share));

        click(&mut cx, "plot-values-toggle");
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        click(&mut cx, "headphone-zoom-in");
        let inspected_range = range(&mut cx);
        assert!(inspected_range.0 > whole.0 && inspected_range.1 < whole.1);
        assert!(cx.debug_bounds("headphone-trace-0").is_some());
        click(&mut cx, "headphone-display");
        click(&mut cx, "headphone-legend-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("headphone-trace-0").is_none());
        assert_eq!(range(&mut cx), inspected_range);
        assert!(!directory.path().join("preferences.json").exists());
        let inspected = cursor(&mut cx);
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        cx.run_until_parked();
        click(&mut cx, "display-curves");
        let curve = cx.debug_bounds("plot-curve-0").unwrap();
        assert!(curve.size.height >= px(44.0) && curve.right() <= px(320.0));
        assert!(cx.debug_bounds("headphone-frequency-chart").is_none());
        click(&mut cx, "plot-curve-0");
        assert_eq!(cursor(&mut cx), inspected);
        assert_eq!(range(&mut cx), inspected_range);
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Show Response"), "{tree}");
            assert!(!tree.contains("Close inspection"), "{tree}");
        }
        click(&mut cx, "display-curves");
        assert!(cx.debug_bounds("headphone-legend-trigger").is_some());
        click(&mut cx, "headphone-display");
        // The merged detail page scrolls; bring the plot controls up.
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: gpui::Point::new(px(160.0), px(300.0)),
            delta: gpui::ScrollDelta::Lines(gpui::Point::new(0.0, -30.0)),
            ..Default::default()
        });
        cx.run_until_parked();
        click(&mut cx, "plot-values-toggle");
        click(&mut cx, "headphone-display");
        click(&mut cx, "display-curves");
        click(&mut cx, "plot-curve-0");
        click(&mut cx, "close-plot-curves");
        let curves = cx.debug_bounds("plot-values-toggle").unwrap();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: curves.center(),
            delta: gpui::ScrollDelta::Lines(gpui::Point::new(0.0, -20.0)),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-values-list").is_some());
        click(&mut cx, "plot-values-toggle");
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        click(&mut cx, "headphone-display");
        click(&mut cx, "opt-reset");
        assert!(cx.debug_bounds("headphone-trace-0").is_some());
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        let panel = cx.debug_bounds("headphone-display-panel").unwrap();
        assert!(panel.bottom() <= px(360.0), "{panel:?}");
        click(&mut cx, "headphone-legend-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("headphone-trace-0").is_none());
        let save = cx.debug_bounds("save-family-display").unwrap();
        assert!(save.bottom() < px(360.0), "{save:?}");
        click(&mut cx, "save-family-display");
        assert!(cx.debug_bounds("headphone-legend-trigger").is_none());
        let saved = crate::preferences::LocalState::open(Some(directory.path()));
        let (family, overrides) = saved.values().plot_families.iter().next().unwrap();
        assert_eq!(*family, crate::preferences::PlotFamily::Headphone);
        assert_eq!(saved.values().plot_families.len(), 1);
        assert!(
            !overrides
                .apply(crate::types::GraphDisplayOptions::default())
                .legend
        );

        click(&mut cx, "headphone-display");
        window
            .update(&mut cx, |app, _, cx| {
                app.close_display_panel();
                app.headphones.plot = Plot::Unavailable;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-values-list").is_none());
        assert!(cx.debug_bounds("headphone-display-panel").is_none());
        assert!(cx.debug_bounds("headphone-display").is_none());
    }

    #[test]
    fn generated_catalog_orders_and_public_graph_paths_match() {
        let Ok(path) = std::env::var("SPINORAMA_HEADPHONE_CATALOG_FIXTURE") else {
            return;
        };
        let catalog: HeadphoneCatalog =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        if let Ok(path) = std::env::var("SPINORAMA_HEADPHONE_ORDER_FIXTURE") {
            let expected: Vec<Vec<String>> =
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            for (sort, expected) in Sort::ALL.into_iter().zip(&expected) {
                let search = HeadphoneSearch {
                    filters: super::HeadphoneFilters {
                        sort,
                        ..Default::default()
                    },
                    ..HeadphoneSearch::default()
                };
                assert_eq!(
                    search
                        .rows(&catalog)
                        .unwrap()
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect::<Vec<_>>(),
                    *expected,
                    "{sort:?}"
                );
            }
        }
        if let Ok(path) = std::env::var("SPINORAMA_HEADPHONE_SEARCH_FIXTURE") {
            let cases: Vec<(String, Vec<String>)> =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            for (address, expected) in cases {
                let url = reqwest::Url::parse(&address).unwrap();
                let search = HeadphoneSearch::from_params(&crate::links::params(&url));
                let actual: Vec<_> = search
                    .rows(&catalog)
                    .unwrap()
                    .into_iter()
                    .map(|(name, _)| name)
                    .collect();
                assert_eq!(actual, expected, "{address}");
            }
        }
        if let Ok(path) = std::env::var("SPINORAMA_HEADPHONE_DIST_FIXTURE") {
            let name = "1More P50";
            let headphone = &catalog.0[name];
            let version = &headphone.default_measurement;
            for view in GraphView::ALL {
                for deviation in [false, true] {
                    let graph = HeadphoneGraph {
                        name: name.into(),
                        origin: headphone.measurements[version].origin.clone(),
                        version: version.clone(),
                        view,
                        deviation,
                    };
                    for extension in ["html", "webp"] {
                        let url = reqwest::Url::parse(&graph.url(extension)).unwrap();
                        let relative =
                            urlencoding::decode(url.path().trim_start_matches('/')).unwrap();
                        assert!(
                            std::path::Path::new(&path).join(&*relative).is_file(),
                            "{relative}"
                        );
                    }
                }
            }
        }
    }
}
