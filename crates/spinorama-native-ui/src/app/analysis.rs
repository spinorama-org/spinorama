use super::SpinoramaApp;
use super::navigation::{
    Page, SpeakerList, SpeakerListState, dismiss_text_input, product_result_row,
};
use super::saved_views::{SavedKind, SavedViews};
use super::stat_chart::{ChartDisplay, Navigation, Viewport, render_chart};
use super::text_input::{with_software_keyboard, with_software_keyboard_search};
use crate::analytics::{
    Aggregate, Chart, Filter, Group, Kind, Marks, Query, Rank, Sample, Scale, View,
};
use crate::catalog::{Metric, Number, Summary};
use crate::links;
use crate::preferences::{PlotFamily, PlotOverrides, SavedStatistics};
use crate::speaker_search::{QUALITIES, SpeakerSearch};
use crate::types::GraphDisplayOptions;
use gpui::prelude::*;
use gpui::{
    AccessibleAction, Context, Div, ElementId, FontWeight, Role, ScrollStrategy,
    UniformListScrollHandle, div, px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::table::{Column, PaginationState, SortDirection, SortState};
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant, Input, SelectOption};
use gpui_ui_kit::{SearchBar, Select, Table};
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

pub(super) struct Analysis {
    pub(super) statistics_back: super::navigation::Page,
    pub(super) ranking: SpeakerListState,
    pub(super) ranking_back: Page,
    pub(super) rank_measurements: Option<String>,
    pub(super) ranking_measurements_back: Page,
    stats_filter: Filter,
    pub(super) saved: SavedViews,
    query: Query,
    numbers: [String; 8],
    statistics_draft: Option<StatisticsDraft>,
    chart: Option<Result<Rc<Chart>, String>>,
    pub(super) display: PlotOverrides,
    viewport: Viewport,
    chart_contact: Rc<Cell<Option<u64>>>,
    picked: Vec<Sample>,
    pending_inspection: Option<StatisticsInspection>,
    pub(super) statistics_expanded: bool,
    statistics_screen: StatisticsScreen,
    results: StatisticsResults,
    nearby: StatisticsResults,
    members: StatisticsResults,
    show_filters: bool,
    show_query_options: bool,
    dropdown: Option<&'static str>,
    /// Keyboard highlight of the open toolkit Select (one at a time).
    dropdown_highlight: Option<usize>,
}

impl Default for Analysis {
    fn default() -> Self {
        Self {
            statistics_back: super::navigation::Page::Explore,
            ranking: SpeakerListState {
                search: SpeakerSearch {
                    quality: QUALITIES.map(|quality| quality == "High"),
                    sort: Rank::Metric(Metric::Score),
                    ..SpeakerSearch::default()
                },
                ..SpeakerListState::default()
            },
            ranking_back: Page::Explore,
            rank_measurements: None,
            ranking_measurements_back: Page::Ranking,
            stats_filter: Filter::default(),
            saved: SavedViews::default(),
            query: Query::default(),
            numbers: Default::default(),
            statistics_draft: None,
            chart: None,
            display: PlotOverrides::default(),
            viewport: Viewport::default(),
            chart_contact: Rc::default(),
            picked: Vec::new(),
            pending_inspection: None,
            statistics_expanded: false,
            statistics_screen: StatisticsScreen::Chart,
            results: StatisticsResults::default(),
            nearby: StatisticsResults::default(),
            members: StatisticsResults::default(),
            show_filters: false,
            show_query_options: false,
            dropdown: None,
            dropdown_highlight: None,
        }
    }
}

struct StatisticsDraft {
    query: Query,
    numbers: [String; 8],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatisticsScreen {
    Chart,
    Results,
    Nearby,
    Members(Aggregate),
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
struct StatisticsInspection {
    speakers: Vec<String>,
    drill_down: Option<DrillDown>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
enum DrillDown {
    Nearby(String),
    Members { cohort: Cohort, query: String },
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
struct Cohort {
    label: String,
    // Preserve the exact bin edges when the mobile session is serialized.
    edges: Option<(u64, u64)>,
}

impl Cohort {
    fn find(&self, chart: &Chart) -> Option<Aggregate> {
        chart.series.iter().enumerate().find_map(|(series, entry)| {
            if entry.label != self.label {
                return None;
            }
            match (&entry.marks, self.edges) {
                (Marks::Bins { bins, .. }, Some(edges)) => bins
                    .iter()
                    .position(|bin| (bin.lower.to_bits(), bin.upper.to_bits()) == edges)
                    .map(|index| Aggregate::Bin { series, index }),
                (Marks::Box { .. } | Marks::Violin { .. }, None) => {
                    Some(Aggregate::Group { series })
                }
                _ => None,
            }
            .filter(|&aggregate| {
                chart
                    .aggregate(aggregate)
                    .is_some_and(|row| !row.members.is_empty())
            })
        })
    }
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(super) struct StatisticsSession {
    saved: SavedStatistics,
    #[serde(flatten)]
    view: StatisticsView,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct StatisticsView {
    expanded: bool,
    show_filters: bool,
    #[serde(default)]
    show_query_options: bool,
    results_query: Option<String>,
    #[serde(default)]
    viewport: Viewport,
    #[serde(default)]
    display: PlotOverrides,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inspection: Option<StatisticsInspection>,
    #[serde(default)]
    scroll: StatisticsScroll,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
struct StatisticsScroll {
    results: f32,
    nearby: f32,
    members: f32,
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
impl StatisticsSession {
    pub(super) fn clear_inspection(&mut self) {
        self.view.inspection = None;
    }
}

#[derive(Default)]
struct StatisticsResults {
    query: String,
    scroll: UniformListScrollHandle,
}

impl StatisticsResults {
    fn reset(&mut self) {
        self.query.clear();
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
    }

    fn offset_y(&self) -> f32 {
        self.scroll.0.borrow().base_handle.offset().y.into()
    }

    fn restore_offset(&self, y: f32) {
        let mut scroll = self.scroll.0.borrow_mut();
        let y = if y.is_finite() { y.min(0.0) } else { 0.0 };
        scroll.deferred_scroll_to_item = None;
        scroll.base_handle.set_offset(gpui::point(px(0.0), px(y)));
    }
}

#[derive(Clone, Copy)]
enum Field {
    PriceMin,
    PriceMax,
    ScoreMin,
    ScoreMax,
    Bins,
    BinWidth,
    BinStart,
    BinEnd,
}

impl Field {
    const VALUE: [Self; 4] = [
        Self::PriceMin,
        Self::PriceMax,
        Self::ScoreMin,
        Self::ScoreMax,
    ];
    const HISTOGRAM: [Self; 4] = [Self::Bins, Self::BinWidth, Self::BinStart, Self::BinEnd];
    fn label(self) -> &'static str {
        match self {
            Self::PriceMin => "Minimum price",
            Self::PriceMax => "Maximum price",
            Self::ScoreMin => "Minimum score",
            Self::ScoreMax => "Maximum score",
            Self::Bins => "Number of bins",
            Self::BinWidth => "Bin width",
            Self::BinStart => "Start",
            Self::BinEnd => "End",
        }
    }
}

impl Analysis {
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn install_benchmark_query(&mut self) {
        self.restore(SavedStatistics {
            query: Query {
                view: View::Custom,
                x: Metric::Price,
                y: Metric::Score,
                x_scale: Scale::Log,
                group: Group::Shape,
                pareto: true,
                ..Query::default()
            },
            filter: Filter::default(),
            view: None,
        });
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn benchmark_chart(&self) -> Option<(usize, usize, bool)> {
        let chart = self.chart.as_ref()?.as_ref().ok()?;
        let has_trend = chart
            .series
            .iter()
            .any(|series| series.label == "Trend line");
        Some((chart.sample_count, chart.series.len(), has_trend))
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn install_capture(&mut self, screen: crate::visual_matrix::Screen) {
        use crate::visual_matrix::Screen;
        let full = screen == Screen::StatisticsExpanded;
        let bins = screen == Screen::StatisticsBins;
        self.query.view = if full || bins {
            View::Distribution
        } else {
            View::Value
        };
        self.statistics_expanded = full;
        self.statistics_screen = if bins {
            StatisticsScreen::Results
        } else {
            StatisticsScreen::Chart
        };
        if screen == Screen::StatisticsConfigure {
            self.query.view = View::Custom;
            self.statistics_draft = Some(StatisticsDraft {
                query: self.query,
                numbers: self.numbers.clone(),
            });
        }
        if bins {
            self.results
                .scroll
                .scroll_to_item_strict(16, ScrollStrategy::Top);
        }
    }

    pub(super) fn ranking_measurements_title(&self) -> String {
        self.rank_measurements
            .clone()
            .unwrap_or_else(|| "Measurements".into())
    }

    fn query(&self) -> Result<Query, String> {
        Self::parse_query(self.query, &self.numbers)
    }

    fn parse_query(mut query: Query, numbers: &[String; 8]) -> Result<Query, String> {
        let number = |field: Field| -> Result<Option<f64>, String> {
            let text = numbers[field as usize].trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Some)
                .ok_or_else(|| format!("Enter a number for {}.", field.label().to_lowercase()))
        };
        if query.view == View::Value {
            query.price_range = (number(Field::PriceMin)?, number(Field::PriceMax)?);
            query.score_range = (number(Field::ScoreMin)?, number(Field::ScoreMax)?);
            for (lo, hi) in [query.price_range, query.score_range] {
                if lo.zip(hi).is_some_and(|(lo, hi)| hi < lo) {
                    return Err("Maximum must be at least the minimum.".into());
                }
            }
        }
        if query.view == View::Custom && query.kind == Kind::Histogram {
            let count = number(Field::Bins)?.unwrap_or(20.0);
            if count.fract() != 0.0 || !(1.0..=200.0).contains(&count) {
                return Err("Enter a whole number between 1 and 200 bins.".into());
            }
            query.bins.count = count as usize;
            query.bins.width = number(Field::BinWidth)?;
            if query.bins.width.is_some_and(|width| width <= 0.0) {
                return Err("Bin width must be positive.".into());
            }
            query.bins.start = number(Field::BinStart)?;
            query.bins.end = number(Field::BinEnd)?;
            if query
                .bins
                .start
                .zip(query.bins.end)
                .is_some_and(|(start, end)| start >= end)
            {
                return Err("The last bin edge must be above the first.".into());
            }
        }
        Ok(query)
    }

    pub(super) fn statistics_draft_open(&self) -> bool {
        self.statistics_draft.is_some()
    }

    pub(super) fn cancel_statistics_draft(&mut self) {
        self.statistics_draft = None;
        self.dropdown = None;
    }

    fn draft_query_mut(&mut self) -> &mut Query {
        self.statistics_draft
            .as_mut()
            .map_or(&mut self.query, |draft| &mut draft.query)
    }

    fn changed(&mut self) {
        self.invalidate_chart();
        self.pending_inspection = None;
        self.nearby.reset();
        self.members.reset();
        self.viewport = Viewport::default();
        self.results.reset();
    }

    fn invalidate_chart(&mut self) {
        self.chart = None;
        self.chart_contact.set(None);
        self.picked.clear();
        if matches!(
            self.statistics_screen,
            StatisticsScreen::Nearby | StatisticsScreen::Members(_)
        ) {
            self.statistics_screen = StatisticsScreen::Results;
        }
    }

    fn refresh_chart(&mut self) {
        let inspection = self.pending_inspection.take().or_else(|| self.inspection());
        self.invalidate_chart();
        self.pending_inspection = inspection;
    }

    fn inspection(&self) -> Option<StatisticsInspection> {
        let drill_down = match self.statistics_screen {
            StatisticsScreen::Nearby => Some(DrillDown::Nearby(self.nearby.query.clone())),
            StatisticsScreen::Members(aggregate) => {
                let chart = self.chart.as_ref()?.as_ref().ok()?;
                chart.aggregate(aggregate).map(|row| DrillDown::Members {
                    cohort: Cohort {
                        label: row.label.to_owned(),
                        edges: row.bounds.map(|(a, b)| (a.to_bits(), b.to_bits())),
                    },
                    query: self.members.query.clone(),
                })
            }
            _ => None,
        };
        (!self.picked.is_empty() || drill_down.is_some()).then(|| StatisticsInspection {
            speakers: self
                .picked
                .iter()
                .map(|sample| sample.name.clone())
                .collect(),
            drill_down,
        })
    }

    fn restore_inspection(&mut self, chart: &Chart, inspection: StatisticsInspection) {
        if !inspection.speakers.is_empty() {
            let points: HashMap<_, _> = chart
                .speaker_points()
                .map(|point| (point.name.as_str(), point))
                .collect();
            self.picked = inspection
                .speakers
                .iter()
                .filter_map(|name| points.get(name.as_str()).copied())
                .cloned()
                .collect();
        }
        match inspection.drill_down {
            Some(DrillDown::Nearby(query)) if !self.picked.is_empty() => {
                self.nearby.query = query;
                self.statistics_screen = StatisticsScreen::Nearby;
            }
            Some(DrillDown::Members { cohort, query }) => {
                if let Some(aggregate) = cohort.find(chart) {
                    self.members.query = query;
                    self.statistics_screen = StatisticsScreen::Members(aggregate);
                }
            }
            _ => {}
        }
    }

    pub(super) fn snapshot(&self) -> Result<SavedStatistics, String> {
        Ok(SavedStatistics {
            query: self.query()?,
            filter: self.stats_filter.clone(),
            view: None,
        })
    }

    pub(super) fn snapshot_view(&self) -> Result<SavedStatistics, String> {
        let mut saved = self.snapshot()?;
        saved.view = Some(self.statistics_view());
        Ok(saved)
    }

    fn statistics_view(&self) -> StatisticsView {
        StatisticsView {
            expanded: self.statistics_expanded,
            show_filters: self.show_filters,
            show_query_options: self.show_query_options,
            results_query: self
                .statistics_results_open()
                .then(|| self.results.query.clone()),
            viewport: self.viewport,
            display: self.display,
            inspection: self
                .pending_inspection
                .clone()
                .or_else(|| self.inspection()),
            scroll: StatisticsScroll {
                results: self.results.offset_y(),
                nearby: self.nearby.offset_y(),
                members: self.members.offset_y(),
            },
        }
    }

    #[cfg(any(target_os = "android", target_os = "ios", test))]
    pub(super) fn session(&self) -> Option<StatisticsSession> {
        Some(StatisticsSession {
            saved: self.snapshot().ok()?,
            view: self.statistics_view(),
        })
    }

    #[cfg(any(target_os = "android", target_os = "ios", test))]
    pub(super) fn restore_session(&mut self, session: StatisticsSession) {
        self.restore(session.saved);
        self.apply_statistics_view(session.view);
    }

    fn apply_statistics_view(&mut self, view: StatisticsView) {
        self.statistics_expanded = view.expanded;
        self.show_filters = view.show_filters;
        self.show_query_options = view.show_query_options && !view.show_filters;
        self.viewport = view.viewport.validated();
        self.display = view.display;
        self.pending_inspection = view.inspection;
        self.results.restore_offset(view.scroll.results);
        self.nearby.restore_offset(view.scroll.nearby);
        self.members.restore_offset(view.scroll.members);
        if let Some(query) = view.results_query {
            self.statistics_screen = StatisticsScreen::Results;
            self.results.query = query;
        }
    }

    pub(super) fn restore(&mut self, saved: SavedStatistics) {
        let query = saved.query;
        let text = |value: Option<f64>| value.map(|value| value.to_string()).unwrap_or_default();
        for (field, value) in [
            (Field::PriceMin, text(query.price_range.0)),
            (Field::PriceMax, text(query.price_range.1)),
            (Field::ScoreMin, text(query.score_range.0)),
            (Field::ScoreMax, text(query.score_range.1)),
            (Field::Bins, query.bins.count.to_string()),
            (Field::BinWidth, text(query.bins.width)),
            (Field::BinStart, text(query.bins.start)),
            (Field::BinEnd, text(query.bins.end)),
        ] {
            self.numbers[field as usize] = value;
        }
        self.query = query;
        self.cancel_statistics_draft();
        self.display = PlotOverrides::default();
        self.statistics_expanded = false;
        self.statistics_screen = StatisticsScreen::Chart;
        self.show_filters = false;
        self.show_query_options = false;
        self.stats_filter = saved.filter;
        self.dropdown = None;
        self.changed();
        if let Some(view) = saved.view {
            self.apply_statistics_view(view);
        }
    }

    pub(super) fn statistics_results_open(&self) -> bool {
        self.statistics_screen != StatisticsScreen::Chart
    }

    pub(super) fn statistics_members_open(&self) -> bool {
        matches!(self.statistics_screen, StatisticsScreen::Members(_))
    }

    pub(super) fn close_statistics_members(&mut self) {
        self.statistics_screen = StatisticsScreen::Results;
    }

    fn open_members(&mut self, shown_chart: &Rc<Chart>, aggregate: Aggregate) {
        if let Some(Ok(chart)) = &self.chart
            && Rc::ptr_eq(chart, shown_chart)
            && chart
                .aggregate(aggregate)
                .is_some_and(|row| !row.members.is_empty())
        {
            self.members.reset();
            self.statistics_screen = StatisticsScreen::Members(aggregate);
        }
    }

    pub(super) fn display_chart(&self) -> Option<&Chart> {
        if self.statistics_results_open() {
            return None;
        }
        self.chart.as_ref()?.as_ref().ok().map(Rc::as_ref)
    }

    pub(super) fn breadcrumb_view(&self) -> &'static str {
        if self.query.view == View::Value {
            "Pareto"
        } else {
            self.query.view.label()
        }
    }

    pub(super) fn breadcrumb_panel(&self) -> Option<&'static str> {
        if self.statistics_draft_open() {
            Some("Configure chart")
        } else if self.statistics_results_open() {
            Some("Results")
        } else if self.show_query_options {
            Some("Options")
        } else {
            None
        }
    }

    #[cfg(any(test, target_os = "android"))]
    pub(super) fn picker_open(&self) -> bool {
        self.dropdown.is_some()
    }

    pub(super) fn open_statistics_overview(&mut self) {
        self.cancel_statistics_draft();
        self.close_statistics_view();
        self.show_filters = false;
        self.show_query_options = true;
    }

    pub(super) fn open_statistics_chart(&mut self) {
        self.cancel_statistics_draft();
        self.show_filters = false;
        self.show_query_options = false;
        self.close_statistics_results();
    }

    pub(super) fn statistics_view_title(&self) -> &'static str {
        self.query.view.label()
    }

    pub(super) fn close_statistics_view(&mut self) {
        self.statistics_expanded = false;
        self.close_statistics_results();
    }

    pub(super) fn close_statistics_results(&mut self) {
        self.statistics_screen = StatisticsScreen::Chart;
        self.chart_contact.set(None);
        if let Some(inspection) = &mut self.pending_inspection {
            inspection.drill_down = None;
        }
    }

    pub(super) fn open_pareto(&mut self) {
        self.cancel_statistics_draft();
        self.query.view = View::Value;
        self.close_statistics_view();
        self.show_filters = true;
        self.changed();
    }

    fn statistics_filter_count(&self) -> usize {
        let filter = &self.stats_filter;
        let categories = [&filter.brand, &filter.shape, &filter.power, &filter.quality]
            .iter()
            .filter(|value| !value.is_empty())
            .count();
        let bounds = if self.query.view == View::Value {
            Field::VALUE
                .iter()
                .filter(|&&field| !self.numbers[field as usize].trim().is_empty())
                .count()
        } else {
            0
        };
        categories + bounds
    }
}

impl SpinoramaApp {
    pub(super) fn statistics_display(&self) -> GraphDisplayOptions {
        self.analysis
            .display
            .apply(self.plot_defaults(PlotFamily::Summary))
    }

    pub(super) fn refresh_statistics_from_catalog(&mut self) {
        self.analysis.refresh_chart();
    }

    pub(super) fn close_analysis_select(&mut self) {
        self.analysis.dropdown = None;
    }

    /// One toolkit `Select` dropdown for an enum-like choice; the
    /// single shared open/highlight state lives in `Analysis`.
    pub(super) fn choose<T: Clone + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: impl Into<Option<&'static str>>,
        value: T,
        choices: Vec<(T, String)>,
        cx: &Context<Self>,
        set: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
    ) -> Select {
        self.choice_picker(
            id,
            label.into(),
            Some(value),
            choices,
            cx,
            move |app, value, _, cx| {
                set(app, value, cx);
                if app.page == Page::Statistics && !app.analysis.statistics_draft_open() {
                    app.analysis.changed();
                }
            },
        )
    }

    pub(super) fn form_width(&self, cx: &gpui::App) -> f32 {
        if matches!(self.page, Page::Browse | Page::Ranking) {
            // Browse/Ranking forms are rendered inside a max-600px anchored panel on desktop.
            self.content_width.min(600.0)
        } else if self.page == Page::Settings && !super::use_phone_display(self.content_width) {
            self.content_width
                - super::settings::SETTINGS_INDEX_WIDTH
                - cx.design().spacing.section_gap
        } else {
            self.content_width
        }
    }

    pub(super) fn form_select<T: Clone + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: &'static str,
        value: T,
        choices: Vec<(T, String)>,
        cx: &Context<Self>,
        set: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
    ) -> Div {
        let select = self
            .choose(id, None, value, choices, cx, set)
            .aria_label(label);
        self.form_field(label, select.size(gpui_ui_kit::SelectSize::Sm), cx)
    }

    pub(super) fn form_field(
        &self,
        label: &'static str,
        control: impl IntoElement,
        cx: &gpui::App,
    ) -> Div {
        let inline = self.form_width(cx) >= 460.0;
        div()
            .w_full()
            .max_w(px(440.0))
            .flex()
            .gap_1()
            .when(inline, |row| row.items_center().gap_3())
            .when(!inline, |row| row.flex_col())
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().text_secondary)
                    .when(inline, |label| label.w(px(156.0)).flex_none())
                    .child(label),
            )
            .child(
                div()
                    .min_w_0()
                    .when(inline, |field| field.flex_1())
                    .child(control),
            )
    }

    pub(super) fn choice_picker<T: Clone + PartialEq + 'static>(
        &self,
        id: &'static str,
        label: Option<&'static str>,
        value: Option<T>,
        choices: Vec<(T, String)>,
        cx: &Context<Self>,
        set: impl Fn(&mut Self, T, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Select {
        let selected = choices
            .iter()
            .position(|(choice, _)| Some(choice) == value.as_ref());
        let options = choices
            .iter()
            .enumerate()
            .map(|(i, (_, label))| SelectOption::new(i.to_string(), label.clone()))
            .collect();
        let app = cx.entity().downgrade();
        let toggle = app.clone();
        let highlight = app.clone();
        let open = self.analysis.dropdown == Some(id);
        let mut select = Select::new(id)
            .options(options)
            .is_open(open)
            .highlighted_index(self.analysis.dropdown_highlight.or(selected))
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| {
                    app.analysis.dropdown_highlight = index;
                });
            })
            .on_toggle(move |opened, _, cx| {
                let _ = toggle.update(cx, |app, cx| {
                    if opened {
                        app.analysis.dropdown = Some(id);
                        app.analysis.dropdown_highlight = selected;
                    } else if app.analysis.dropdown == Some(id) {
                        app.analysis.dropdown = None;
                    }
                    cx.notify();
                });
            })
            .on_change(move |key, window, cx| {
                let Some((value, _)) = key.parse::<usize>().ok().and_then(|i| choices.get(i))
                else {
                    return;
                };
                let _ = app.update(cx, |app, cx| {
                    app.analysis.dropdown = None;
                    set(app, value.clone(), window, cx);
                    cx.notify();
                });
            });
        if let Some(label) = label {
            select = select.label(label);
        }
        if let Some(selected) = selected {
            select = select.selected(selected.to_string());
        }
        select
    }

    fn filters(&self, cx: &Context<Self>) -> Div {
        let filter = &self.analysis.stats_filter;
        let groups = [
            (Group::Brand, "analytics-brand", &filter.brand),
            (Group::Shape, "analytics-shape", &filter.shape),
            (Group::Power, "analytics-power", &filter.power),
            (Group::Quality, "analytics-quality", &filter.quality),
        ];
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(groups.map(|(group, id, current)| {
                let mut values: BTreeSet<_> = self
                    .catalog
                    .iter()
                    .flat_map(|catalog| catalog.summaries())
                    .map(|row| group.value(row))
                    .filter(|value| !value.is_empty())
                    .collect();
                if !current.is_empty() {
                    values.insert(current.as_str());
                }
                let choices = std::iter::once((String::new(), "All".into()))
                    .chain(
                        values
                            .into_iter()
                            .map(|value| (value.to_owned(), value.to_owned())),
                    )
                    .collect();
                div().flex_1().min_w(px(140.0)).child(self.choose(
                    id,
                    group.label(),
                    current.clone(),
                    choices,
                    cx,
                    move |app, value, _cx| {
                        let filter = &mut app.analysis.stats_filter;
                        match group {
                            Group::Brand => filter.brand = value,
                            Group::Shape => filter.shape = value,
                            Group::Power => filter.power = value,
                            Group::Quality => filter.quality = value,
                            Group::All => {}
                        }
                    },
                ))
            }))
    }

    pub(super) fn render_ranking(&self, cx: &mut Context<Self>) -> Div {
        let Some(catalog) = self.catalog.as_ref() else {
            return div();
        };
        let ranking = &self.analysis.ranking;
        let search = &ranking.search;
        let theme = cx.theme();
        let (rows, status, valid) = match search.search(catalog, &ranking.query) {
            Ok(rows) => {
                let status = match rows.len() {
                    0 => "No speakers match these filters.".into(),
                    1 => "1 speaker".into(),
                    count => format!("{count} speakers"),
                };
                (rows, status, true)
            }
            Err(error) => (Vec::new(), error, false),
        };
        let count = rows.len();
        let metrics_width: f32 = RANKING_METRICS.iter().map(|(_, _, width)| width).sum();
        let spare_width = self.content_width
            - 2.
            - metrics_width
            - RANKING_PRICE_WIDTH
            - RANKING_MODEL_MIN_WIDTH
            - RANKING_REVIEW_MIN_WIDTH;
        let compact = spare_width < 0.;
        let review_width = RANKING_REVIEW_MIN_WIDTH + (spare_width * 0.4).clamp(0., 112.);
        let status = if compact {
            format!("{status} · Default measurements")
        } else {
            format!("{status} · Default measurement in bold")
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("ranking-result-count")
                            .role(Role::Group)
                            .aria_label(status.clone())
                            .flex_1()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(status),
                    )
                    .when(valid, |el| el.children(self.ranking_link_button(cx))),
            )
            .when(count > 0, |el| {
                // The full comparison table needs more width than the compact result view.
                const PAGE_SIZE: usize = 20;
                let lead = match search.sort {
                    Rank::Metric(metric) => metric,
                    _ => Metric::Score,
                };
                let total_pages = count.div_ceil(PAGE_SIZE).max(1);
                let page = ranking.page.clamp(1, total_pages);
                let offset = (page - 1) * PAGE_SIZE;
                let page_rows: Vec<_> = rows
                    .into_iter()
                    .skip(offset)
                    .take(PAGE_SIZE)
                    .map(|row| RankingRow::new(row, lead))
                    .collect();
                let entity = cx.entity().downgrade();
                let open_entity = entity.clone();
                let versions_entity = entity.clone();
                let review_entity = entity.clone();
                let metric_cell = |column: usize| {
                    move |row: &RankingRow,
                          row_index: usize,
                          _: &mut gpui::Window,
                          _: &mut gpui::App| {
                        div().w_full().min_w_0().flex().flex_col().children(
                            row.versions.iter().enumerate().map(
                                |(version, (is_default, cells))| {
                                    div()
                                        .debug_selector(move || {
                                            format!("ranking-metric-{row_index}-{version}-{column}")
                                        })
                                        .h_6()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .when(*is_default, |cell| {
                                            cell.font_weight(FontWeight::BOLD)
                                        })
                                        .child(div().truncate().child(cells[column].clone()))
                                },
                            ),
                        )
                    }
                };
                let mut table = Table::new("ranking-results", page_rows)
                    .aria_label("Speaker ranking")
                    .column(
                        Column::new("brand", "Brand Model")
                            .min_width(px(if compact { 0. } else { RANKING_MODEL_MIN_WIDTH }))
                            .cell_render(move |row: &RankingRow, index, _, _| {
                                let global = offset + index;
                                let name = row.name.clone();
                                let open = open_entity.clone();
                                let versions = (row.measurement_count > 1).then(|| {
                                    let name = row.name.clone();
                                    let label = format!("{} measurements", row.measurement_count);
                                    let entity = versions_entity.clone();
                                    ranking_action(
                                        ("ranking-versions", global),
                                        label.clone(),
                                        format!("{label} for {}", row.name),
                                        move |window, cx| {
                                            dismiss_text_input(window, cx);
                                            let _ = entity.update(cx, |app, cx| {
                                                app.close_analysis_select();
                                                app.analysis.rank_measurements = Some(name.clone());
                                                app.analysis.ranking_measurements_back =
                                                    Page::Ranking;
                                                app.page = Page::RankingMeasurements;
                                                cx.notify();
                                            });
                                        },
                                    )
                                    .debug_selector(move || format!("ranking-versions-{global}"))
                                    .text_xs()
                                });
                                div()
                                    .debug_selector(move || format!("rank-speaker-{global}"))
                                    .flex()
                                    .w_full()
                                    .min_w_0()
                                    .flex_col()
                                    .justify_center()
                                    .child(ranking_action(
                                        ("rank-speaker", global),
                                        row.name.clone(),
                                        row.name.clone(),
                                        move |_, cx| {
                                            let _ = open.update(cx, |app, cx| {
                                                app.open_catalog_speaker(&name, cx);
                                            });
                                        },
                                    ))
                                    .children(versions)
                                    .into_any_element()
                            }),
                    );
                if compact {
                    let column = ranking_sort_column(Rank::Metric(lead));
                    let title = RANKING_METRICS
                        .iter()
                        .find_map(|(id, title, _)| (Some(*id) == column).then_some(*title))
                        .unwrap_or(lead.label());
                    table = table.column(
                        Column::new("leading-value", title)
                            .width(px(116.0))
                            .sortable(false)
                            .cell_render(move |row: &RankingRow, _, _, _| {
                                ranking_number(row.leading_value)
                            }),
                    );
                } else {
                    table = table
                        .column(
                            Column::new("price", "USD")
                                .width(px(RANKING_PRICE_WIDTH))
                                .cell_render(|row: &RankingRow, _, _, _| row.price.clone()),
                        )
                        .column(
                            Column::new("reviews", "Reviews")
                                .width(px(review_width))
                                .sortable(false)
                                .cell_render(move |row: &RankingRow, row_index, _, _| {
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .children(row.reviews.iter().cloned().enumerate().map(
                                            |(index, measurement)| {
                                                let app = review_entity.clone();
                                                let label = row.review_label(&measurement);
                                                ranking_action(
                                                    format!("ranking-source-{row_index}-{index}"),
                                                    label,
                                                    format!("Open {}", measurement.label()),
                                                    move |_, cx| {
                                                        let _ = app.update(cx, |app, cx| {
                                                            app.speaker_back = Page::Ranking;
                                                            app.show_catalog_variant(
                                                                measurement.clone(),
                                                                None,
                                                                cx,
                                                            );
                                                        });
                                                    },
                                                )
                                                .debug_selector(move || {
                                                    format!("ranking-review-{row_index}-{index}")
                                                })
                                                .h_6()
                                                .line_height(gpui::rems(1.5))
                                                .when(row.versions[index].0, |cell| {
                                                    cell.font_weight(FontWeight::BOLD)
                                                })
                                                .flex_none()
                                                .text_sm()
                                            },
                                        ))
                                        .into_any_element()
                                }),
                        );
                    for (index, (id, title, width)) in RANKING_METRICS.into_iter().enumerate() {
                        table = table.column(
                            Column::new(id, title)
                                .width(px(width))
                                .cell_render(metric_cell(index)),
                        );
                    }
                }
                table = table
                    .pagination(PaginationState {
                        current_page: page - 1,
                        page_size: PAGE_SIZE,
                        total_items: count,
                    })
                    .on_page_change(cx.listener(|app, next: &usize, _window, cx| {
                        app.analysis.ranking.page = next + 1;
                        cx.notify();
                    }))
                    .on_sort(cx.listener(|app, state: &SortState, _window, cx| {
                        if let Some(sort) = ranking_column_sort(state.column_id.as_ref()) {
                            let ranking = &mut app.analysis.ranking;
                            ranking.search.sort = sort;
                            ranking.search.reverse = match sort {
                                Rank::Name => state.direction == SortDirection::Descending,
                                _ => state.direction == SortDirection::Ascending,
                            };
                            ranking.reset_scroll();
                            cx.notify();
                        }
                    }));
                if let Some(column) = ranking_sort_column(search.sort) {
                    let direction = match (search.sort, search.reverse) {
                        (Rank::Name, false) | (_, true) => SortDirection::Ascending,
                        _ => SortDirection::Descending,
                    };
                    table = table.sort(SortState {
                        column_id: column.into(),
                        direction,
                    });
                }
                el.child(
                    div()
                        .id("ranking-table-area")
                        .debug_selector(|| "ranking-table".into())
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

    fn ranking_link_button(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        let ranking = &self.analysis.ranking;
        let url = links::speaker_search_url("scores.html", &ranking.search, &ranking.query)?;
        Some(self.website_link_button(
            "ranking-copy-link",
            url,
            |action| {
                Button::new("ranking-copy-link", action.label()).variant(ButtonVariant::Secondary)
            },
            cx,
        ))
    }

    pub(super) fn render_ranked_measurements(&self, cx: &mut Context<Self>) -> Div {
        let mut content = div().flex().flex_col().gap_3();
        let Some((catalog, name)) = self
            .catalog
            .as_ref()
            .zip(self.analysis.rank_measurements.as_deref())
        else {
            return content.child("No published measurements are available.");
        };
        let default = catalog.default_measurement(name);
        let mut measurements: Vec<_> = catalog.published_measurements(name).collect();
        if measurements.is_empty() {
            return content.child("No published measurements are available.");
        }
        measurements.sort_by_key(|measurement| Some(measurement) != default.as_ref());
        let theme = cx.theme();
        let mut reviews = div().flex().flex_wrap().gap_2();
        let mut review_urls = BTreeSet::new();
        for (index, measurement) in measurements.into_iter().enumerate() {
            let Some(summary) = catalog.measurement_summary(name, Some(&measurement.version))
            else {
                continue;
            };
            let label = measurement.label();
            let is_default = Some(&measurement) == default.as_ref();
            let title = if is_default {
                format!("{label}, default measurement")
            } else {
                label.clone()
            };
            let metrics: Vec<_> = Metric::SCORES
                .into_iter()
                .chain([Metric::F3, Metric::Flatness])
                .map(|metric| (metric.label(), summary.value(metric)))
                .collect();
            let metrics_label = metrics
                .iter()
                .map(|(label, value)| {
                    let spoken = value.map_or_else(
                        || "not published".into(),
                        |number| ranking_number(Some(number)),
                    );
                    format!("{label} {spoken}")
                })
                .collect::<Vec<_>>()
                .join(". ");
            for (review, (text, url)) in
                super::speaker_info::published_reviews(summary.review_links()).enumerate()
            {
                if !review_urls.insert(url.as_str().to_owned()) {
                    continue;
                }
                let id = format!("ranking-review-{index}-{review}");
                reviews = reviews.child(Self::plot_control_action(
                    id.clone(),
                    Button::new(id, text.clone()).variant(ButtonVariant::Secondary),
                    text,
                    cx,
                    move |_, _, cx| links::open_website(url.as_str(), cx),
                ));
            }
            let id = format!("ranking-open-measurement-{index}");
            let open_label = format!("Open {name}, {label}");
            content = content.child(
                div()
                    .id(("ranking-measurement", index))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .rounded_md()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .id("measurement-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(title)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label)
                            .when(is_default, |el| {
                                el.child(
                                    div()
                                        .text_sm()
                                        .text_color(theme.text_secondary)
                                        .child("Default measurement"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("measurement-metrics")
                            .role(Role::Group)
                            .aria_label(metrics_label)
                            .flex()
                            .flex_wrap()
                            .gap_x_4()
                            .gap_y_2()
                            .children(metrics.into_iter().map(|(label, value)| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .text_sm()
                                    .child(div().text_color(theme.text_secondary).child(label))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(ranking_number(value)),
                                    )
                            })),
                    )
                    .child(div().flex().child(Self::plot_control_action(
                        id.clone(),
                        Button::new(id, "Open graphs"),
                        open_label,
                        cx,
                        move |app, window, cx| {
                            dismiss_text_input(window, cx);
                            app.speaker_back = Page::RankingMeasurements;
                            app.show_catalog_variant(measurement.clone(), None, cx);
                        },
                    ))),
            );
        }
        content.when(!review_urls.is_empty(), |el| {
            el.child(
                div()
                    .id("ranking-review-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label("Reviews")
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Reviews"),
            )
            .child(reviews)
        })
    }

    /// One-click versions of the website's curated statistics
    /// charts (score distributions, LFX, narrow-band deviations).
    fn statistics_preset_buttons(&self, cx: &mut Context<Self>) -> Div {
        let presets: [(&'static str, &'static str); 6] = [
            (
                "statistics-preset-score",
                self.tr(crate::strings::Text::ScoreDistribution),
            ),
            (
                "statistics-preset-sub",
                self.tr(crate::strings::Text::ScoreWithSub),
            ),
            ("statistics-preset-lfx", "LFX"),
            ("statistics-preset-nbd-on", "NBD on-axis"),
            ("statistics-preset-nbd-room", "NBD in-room"),
            (
                "statistics-preset-smooth",
                self.tr(crate::strings::Text::Smoothness),
            ),
        ];
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(presets.into_iter().map(|(id, label)| {
                Self::plot_control_action(
                    id,
                    Button::new(id, label).variant(ButtonVariant::Secondary),
                    label,
                    cx,
                    move |app, _, cx| {
                        let query = &mut app.analysis.query;
                        match id {
                            "statistics-preset-score" => {
                                query.view = View::Distribution;
                                query.subwoofer = false;
                            }
                            "statistics-preset-sub" => {
                                query.view = View::Distribution;
                                query.subwoofer = true;
                            }
                            "statistics-preset-lfx" => {
                                query.view = View::Custom;
                                query.kind = Kind::Histogram;
                                query.x = Metric::Lfx;
                            }
                            "statistics-preset-nbd-on" => {
                                query.view = View::Custom;
                                query.kind = Kind::Histogram;
                                query.x = Metric::NbdOn;
                            }
                            "statistics-preset-nbd-room" => {
                                query.view = View::Custom;
                                query.kind = Kind::Histogram;
                                query.x = Metric::NbdRoom;
                            }
                            _ => {
                                query.view = View::Custom;
                                query.kind = Kind::Histogram;
                                query.x = Metric::SmoothRoom;
                            }
                        }
                        app.analysis.dropdown = None;
                        app.analysis.changed();
                        cx.notify();
                    },
                )
            }))
    }

    fn configure_statistics_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Self::plot_control_action(
            "statistics-configure",
            Button::new("statistics-configure", "Configure chart"),
            "Configure chart",
            cx,
            |app, window, cx| {
                dismiss_text_input(window, cx);
                app.analysis.dropdown = None;
                app.analysis.statistics_draft = Some(StatisticsDraft {
                    query: app.analysis.query,
                    numbers: app.analysis.numbers.clone(),
                });
                cx.notify();
            },
        )
    }

    fn render_statistics_draft(&self, draft: &StatisticsDraft, cx: &mut Context<Self>) -> Div {
        let error = Analysis::parse_query(draft.query, &draft.numbers).err();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.plot_controls(cx))
            .children(error.as_ref().map(|message| {
                div()
                    .id("statistics-draft-error")
                    .role(Role::Status)
                    .child(message.clone())
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::plot_control_action(
                        "statistics-apply-chart",
                        Button::new("statistics-apply-chart", "Apply")
                            .variant(ButtonVariant::Primary)
                            .disabled(error.is_some()),
                        "Apply chart configuration",
                        cx,
                        |app, window, cx| {
                            if let Some(draft) = app.analysis.statistics_draft.take() {
                                dismiss_text_input(window, cx);
                                app.analysis.query = draft.query;
                                app.analysis.numbers = draft.numbers;
                                app.analysis.close_statistics_view();
                                app.analysis.changed();
                                cx.notify();
                            }
                        },
                    ))
                    .child(Self::plot_control_action(
                        "statistics-cancel-chart",
                        Button::new("statistics-cancel-chart", "Cancel"),
                        "Cancel chart configuration",
                        cx,
                        |app, window, cx| {
                            dismiss_text_input(window, cx);
                            app.analysis.cancel_statistics_draft();
                            cx.notify();
                        },
                    )),
            )
    }

    pub(super) fn render_statistics(&mut self, cx: &mut Context<Self>) -> Div {
        if let Some(draft) = &self.analysis.statistics_draft {
            return self.render_statistics_draft(draft, cx);
        }
        let theme = cx.theme();
        let view = self.analysis.query.view;
        if let Some(catalog) = self.catalog.as_ref()
            && self.analysis.chart.is_none()
        {
            let chart = self
                .analysis
                .query()
                .and_then(|query| query.chart(catalog, &self.analysis.stats_filter));
            if let (Some(inspection), Ok(chart)) = (self.analysis.pending_inspection.take(), &chart)
            {
                self.analysis.restore_inspection(chart, inspection);
            }
            self.analysis.chart = Some(chart.map(Rc::new));
        }
        let chart = self.analysis.chart.clone();
        if self.analysis.statistics_results_open() {
            return match chart {
                Some(Ok(chart)) => match self.analysis.statistics_screen {
                    StatisticsScreen::Members(aggregate) => {
                        self.render_statistics_members(&chart, aggregate, cx)
                    }
                    _ if chart.speaker_points().next().is_some() => {
                        self.render_statistics_results(&chart, cx)
                    }
                    _ => self.render_statistics_aggregate(chart, cx),
                },
                Some(Err(error)) => self.statistics_screen_picker(cx).child(error),
                None => self.statistics_screen_picker(cx),
            };
        }
        if self.analysis.statistics_expanded {
            let body = div().flex().flex_col().gap_2().child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(self.statistics_screen_picker(cx))
                    .when(matches!(&chart, Some(Ok(_))), |row| {
                        row.child(self.statistics_zoom_controls(cx))
                    }),
            );
            return match chart {
                Some(Ok(chart)) => body.child(self.render_statistics_chart(&chart, cx)),
                Some(Err(error)) => body.child(error),
                None => body,
            };
        }
        let compact = super::use_phone_display(self.content_width);
        let have_chart = matches!(&chart, Some(Ok(_)));
        // Segmented control (toolkit ButtonSet) instead of tab
        // buttons; option wrappers keep the per-view debug ids.
        let views_entity = cx.entity().clone();
        let views = div().flex().flex_wrap().gap_2().child(
            gpui_ui_kit::ButtonSet::new("statistics-views")
                .options(
                    View::CHOICES
                        .iter()
                        .map(|tab| gpui_ui_kit::ButtonSetOption::new(tab.label(), tab.label()))
                        .collect(),
                )
                .selected(view.label())
                .size(gpui_ui_kit::ButtonSetSize::Sm)
                .option_wrapper(|index, segment| {
                    let label = View::CHOICES[index].label();
                    div()
                        .id(label)
                        .debug_selector(move || label.to_string())
                        .flex_none()
                        .child(segment)
                        .into_any_element()
                })
                .on_change(move |value, _, cx| {
                    let Some(&tab) = View::CHOICES
                        .iter()
                        .find(|tab| tab.label() == value.as_ref())
                    else {
                        return;
                    };
                    views_entity.update(cx, |app, cx| {
                        app.analysis.query.view = tab;
                        app.analysis.dropdown = None;
                        app.analysis.changed();
                        cx.notify();
                    });
                }),
        );
        let filters = self.analysis.statistics_filter_count();
        let filter_label = if filters == 0 {
            "Filters".into()
        } else {
            format!("Filters ({filters})")
        };
        let filter_button = Self::plot_control_action(
            "statistics-filters",
            Button::new("statistics-filters", filter_label.clone())
                .variant(ButtonVariant::Secondary)
                .expanded(self.analysis.show_filters),
            filter_label,
            cx,
            |app, window, cx| {
                dismiss_text_input(window, cx);
                app.analysis.show_filters = !app.analysis.show_filters;
                if app.analysis.show_filters {
                    app.analysis.show_query_options = false;
                }
                app.analysis.dropdown = None;
            },
        )
        .aria_expanded(self.analysis.show_filters);
        let body = div().flex().flex_col().gap_3();
        let body = if compact {
            let picker = self
                .choose(
                    "statistics-chart-view-picker",
                    None,
                    view,
                    View::CHOICES
                        .iter()
                        .map(|&tab| (tab, tab.label().into()))
                        .collect(),
                    cx,
                    |app, view, _cx| app.analysis.query.view = view,
                )
                .aria_label("Chart view");
            let options_open = self.analysis.show_query_options;
            body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(picker))
                    .child(filter_button.flex_none()),
            )
            .child(
                self.statistics_screen_actions(have_chart, true, cx).child(
                    Self::plot_control_action(
                        "statistics-query-options",
                        Button::new("statistics-query-options", "Options")
                            .variant(ButtonVariant::Secondary)
                            .expanded(options_open),
                        "Query options",
                        cx,
                        |app, window, cx| {
                            dismiss_text_input(window, cx);
                            app.analysis.show_query_options = !app.analysis.show_query_options;
                            if app.analysis.show_query_options {
                                app.analysis.show_filters = false;
                            }
                            app.analysis.dropdown = None;
                        },
                    )
                    .aria_expanded(options_open),
                ),
            )
            .when(options_open, |panel| {
                let queries = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(self.statistics_preset_buttons(cx))
                    .when(view == View::Custom, |el| {
                        el.child(self.configure_statistics_button(cx))
                    })
                    .child(self.render_saved_views(SavedKind::Statistics, cx))
                    .children(self.statistics_link_button(cx));
                panel.child(queries)
            })
        } else {
            body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(views)
                    .child(self.statistics_preset_buttons(cx))
                    .when(view == View::Custom, |el| {
                        el.child(self.configure_statistics_button(cx))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .when(have_chart, |el| el.child(self.statistics_screen_picker(cx)))
                    .child(self.render_saved_views(SavedKind::Statistics, cx))
                    .child(filter_button)
                    .children(self.statistics_link_button(cx)),
            )
        };
        let body = body
            .when(self.analysis.show_filters, |el| el.child(self.filters(cx)))
            .when(
                view != View::Custom && (view != View::Value || self.analysis.show_filters),
                |el| el.child(self.plot_controls(cx)),
            );
        let chart = match chart {
            Some(Ok(chart)) => chart,
            Some(Err(error)) => {
                return body.child(div().text_color(theme.text_secondary).child(error));
            }
            None => return body,
        };
        body.child(self.render_statistics_chart(&chart, cx)).when(
            !chart.frontier.is_empty(),
            |el| {
                el.child(div().font_weight(FontWeight::BOLD).child("Pareto frontier"))
                    .children(chart.frontier.iter().enumerate().map(|(i, point)| {
                        let name = point.name.clone();
                        let x = chart.x.scale.value(point.xy.0);
                        let y = chart.y.scale.value(point.xy.1);
                        let description = if view == View::Value {
                            format!("{name} · ${x:.0} · {y:.2}")
                        } else {
                            format!("{name} · {x:.2} · {y:.2}")
                        };
                        let [x, y] = statistics_values(&chart, point);
                        Self::plot_control_action(
                            format!("statistics-frontier-{i}"),
                            Button::new(
                                ElementId::NamedInteger("statistics-frontier".into(), i as u64),
                                description,
                            )
                            .full_width(true)
                            .variant(ButtonVariant::Secondary),
                            format!("{name}. {x}. {y}"),
                            cx,
                            move |app, _, cx| app.open_catalog_speaker(&name, cx),
                        )
                    }))
            },
        )
    }

    fn render_statistics_chart(&self, chart: &Rc<Chart>, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let options = self.statistics_display();
        let selected = self.analysis.picked.first();
        let wide_selection = self.content_width >= 560.0;
        let inspection_slot =
            self.analysis.statistics_expanded && chart.speaker_points().next().is_some();
        let inspection_height = if wide_selection { 56.0 } else { 96.0 };
        let app = cx.entity().downgrade();
        let navigation = app.clone();
        let show_count =
            !inspection_slot && (!self.analysis.statistics_expanded || self.content_height > 420.0);
        let height = self.analysis.statistics_expanded.then(|| {
            // Reserve space for the controls and fixed inspection row.
            let mut controls = if show_count { 136.0 } else { 108.0 };
            if self.content_width < 560.0 {
                controls += 38.0;
            }
            let inspection = if inspection_slot {
                inspection_height
            } else {
                0.0
            };
            self.content_height - controls - inspection
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(show_count, |el| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(statistics_sample_count(chart.sample_count)),
                )
            })
            .when(inspection_slot, |el| {
                let inspection = selected.map_or_else(
                    || {
                        div()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(format!(
                                "{} · Tap a point to inspect speakers",
                                statistics_sample_count(chart.sample_count)
                            ))
                    },
                    |sample| self.render_statistics_selection(chart, sample, wide_selection, cx),
                );
                el.child(
                    div()
                        .h(px(inspection_height))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(inspection),
                )
            })
            .child(render_chart(
                chart.clone(),
                ChartDisplay {
                    width: self.content_width,
                    full_height: height,
                    theme: &theme,
                    options,
                    viewport: height.map_or_else(Viewport::default, |_| self.analysis.viewport),
                    active_contact: self.analysis.chart_contact.clone(),
                    selected: selected.map(|sample| sample.xy),
                },
                move |samples, cx| {
                    let _ = app.update(cx, |app, cx| {
                        app.analysis.picked = samples;
                        app.analysis.nearby.reset();
                        cx.notify();
                    });
                },
                move |action, cx| {
                    navigation
                        .update(cx, |app, cx| {
                            let view = &mut app.analysis.viewport;
                            if matches!(action, Navigation::Pan { .. }) && !view.zoomed() {
                                return false;
                            }
                            let previous = *view;
                            view.navigate(action);
                            if *view != previous {
                                cx.notify();
                            }
                            true
                        })
                        .unwrap_or(false)
                },
            ))
            .when_some(selected.filter(|_| !inspection_slot), |el, sample| {
                el.child(self.render_statistics_selection(chart, sample, wide_selection, cx))
            })
    }

    fn statistics_zoom_controls(&self, cx: &mut Context<Self>) -> Div {
        let zoomed = self.analysis.viewport.zoomed();
        div().flex().flex_wrap().gap_2().children(
            [
                (
                    "statistics-zoom-out",
                    "Zoom out",
                    Navigation::zoom(0.5),
                    !zoomed,
                ),
                (
                    "statistics-zoom-in",
                    "Zoom in",
                    Navigation::zoom(2.0),
                    false,
                ),
                (
                    "statistics-reset-view",
                    "Reset view",
                    Navigation::Reset,
                    !zoomed,
                ),
            ]
            .map(|(id, label, action, disabled)| {
                Self::plot_control(
                    id,
                    Button::new(id, label)
                        .variant(ButtonVariant::Secondary)
                        .disabled(disabled),
                    label,
                    cx,
                    move |app| app.analysis.viewport.navigate(action),
                )
            }),
        )
    }

    fn render_statistics_selection(
        &self,
        chart: &Chart,
        sample: &Sample,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let name = sample.name.clone();
        let values = statistics_values(chart, sample).join(" · ");
        let n = self.analysis.picked.len();
        div().child(
            div()
                .id("statistics-selection")
                .debug_selector(|| "statistics-selection".into())
                .flex()
                .when(wide, |el| el.items_center().justify_between())
                .when(!wide, |el| el.flex_col())
                .gap_1()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .child(
                    div()
                        .id("statistics-selected-values")
                        .when(wide, |el| el.flex_1())
                        .min_w_0()
                        .role(Role::Group)
                        .aria_label(format!("{name}. {values}"))
                        .text_sm()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_color(theme.text_secondary)
                                .truncate()
                                .child(values),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(Self::plot_control_action(
                            "statistics-open-selected",
                            Button::new("statistics-open-selected", "Open speaker"),
                            format!("Open {name}"),
                            cx,
                            move |app, _, cx| app.open_catalog_speaker(&name, cx),
                        ))
                        .when(n > 1, |el| {
                            el.child(Self::plot_control(
                                "statistics-nearby",
                                Button::new("statistics-nearby", format!("Nearby ({n})"))
                                    .variant(ButtonVariant::Secondary),
                                format!("Show {n} nearby speakers"),
                                cx,
                                |app| {
                                    app.close_display_panel();
                                    app.analysis.statistics_screen = StatisticsScreen::Nearby;
                                },
                            ))
                        }),
                ),
        )
    }

    fn statistics_screen_picker(&self, cx: &mut Context<Self>) -> Div {
        self.statistics_screen_actions(true, false, cx)
    }

    fn statistics_screen_actions(
        &self,
        show_actions: bool,
        compact_inline: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let results_open = self.analysis.statistics_results_open();
        let expanded = self.analysis.statistics_expanded;
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(
                [
                    ("statistics-chart-view", "Chart", false),
                    ("statistics-results-view", "Results", true),
                ]
                .into_iter()
                .filter(|(_, _, show_results)| show_actions && (!compact_inline || *show_results))
                .map(|(id, label, show_results)| {
                    Self::plot_control_action(
                        id,
                        Button::new(id, label)
                            .variant(statistics_tab_variant(results_open == show_results))
                            .selected(results_open == show_results),
                        label,
                        cx,
                        move |app, window, cx| {
                            let screen = if show_results {
                                StatisticsScreen::Results
                            } else {
                                StatisticsScreen::Chart
                            };
                            if app.analysis.statistics_screen != screen {
                                dismiss_text_input(window, cx);
                                app.close_display_panel();
                                app.analysis.chart_contact.set(None);
                            }
                            app.analysis.statistics_screen = screen;
                        },
                    )
                }),
            )
            .when(show_actions && (!results_open || expanded), |el| {
                let label = if expanded {
                    "Exit full screen"
                } else {
                    "Full screen"
                };
                el.child(Self::plot_control_action(
                    "statistics-full-screen",
                    Button::new("statistics-full-screen", label).variant(ButtonVariant::Secondary),
                    label,
                    cx,
                    move |app, window, cx| {
                        dismiss_text_input(window, cx);
                        app.close_display_panel();
                        app.analysis.statistics_expanded = !expanded;
                        app.analysis.statistics_screen = StatisticsScreen::Chart;
                        app.analysis.chart_contact.set(None);
                        app.analysis.dropdown = None;
                    },
                ))
            })
    }

    fn statistics_link_button(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        let url = links::statistics_url(&self.analysis.snapshot().ok()?)?;
        Some(self.website_link_button(
            "statistics-copy-link",
            url,
            |action| {
                Button::new("statistics-copy-link", action.label())
                    .variant(ButtonVariant::Secondary)
            },
            cx,
        ))
    }

    fn render_statistics_aggregate(&self, chart: Rc<Chart>, cx: &mut Context<Self>) -> Div {
        enum Values {
            Bin {
                index: usize,
                lower: f64,
                upper: f64,
                count: usize,
            },
            Summary {
                quantiles: [f64; 5],
                count: usize,
            },
        }
        let theme = cx.theme();
        let app = cx.entity().downgrade();
        let text_scale = self
            .plot_defaults(crate::preferences::PlotFamily::Summary)
            .text_size
            .scale();
        let histogram = chart
            .series
            .iter()
            .any(|s| matches!(s.marks, Marks::Bins { .. }));
        let omit_empty = chart.series.len() > 2;
        let mut rows = Vec::new();
        for (i, series) in chart.series.iter().enumerate() {
            match &series.marks {
                Marks::Bins { bins, .. } => {
                    rows.extend(bins.iter().enumerate().filter_map(|(index, bin)| {
                        let count = bin.members.len();
                        (!omit_empty || count > 0).then_some((
                            i,
                            Values::Bin {
                                index,
                                lower: bin.lower,
                                upper: bin.upper,
                                count,
                            },
                        ))
                    }))
                }
                Marks::Box { summary, .. } | Marks::Violin { summary, .. } => {
                    rows.push((
                        i,
                        Values::Summary {
                            quantiles: summary.quantiles,
                            count: summary.members.len(),
                        },
                    ));
                }
                _ => {}
            }
        }
        if histogram && !omit_empty {
            rows.sort_by_key(|(_, values)| match values {
                Values::Bin { index, .. } => *index,
                Values::Summary { .. } => 0,
            });
        }
        let heading = if histogram {
            let label = if omit_empty {
                "Populated bins"
            } else {
                "Histogram bins"
            };
            format!("{label} · {}", chart.x.label)
        } else {
            chart.y.label.to_owned()
        };
        let count = rows.len();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.statistics_screen_picker(cx))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(heading),
            )
            .when(count == 0, |el| {
                el.child("No samples fall inside these bins.")
            })
            .when(count > 0, |el| {
                el.child(
                    uniform_list("statistics-aggregate", count, move |range, _, _| {
                        range
                            .map(|i| {
                                let &(series, ref values) = &rows[i];
                                let (aggregate, count, lines) = match *values {
                                    Values::Bin {
                                        index,
                                        lower,
                                        upper,
                                        count,
                                    } => (
                                        Aggregate::Bin { series, index },
                                        count,
                                        vec![
                                            statistics_bin_range(index, lower, upper),
                                            format!("Count {count}"),
                                        ],
                                    ),
                                    Values::Summary { quantiles, count } => {
                                        let [min, q1, median, q3, max] =
                                            quantiles.map(|coordinate| {
                                                statistics_number(chart.y.scale.value(coordinate))
                                            });
                                        (
                                            Aggregate::Group { series },
                                            count,
                                            vec![
                                                format!(
                                                    "{} · Median {median}",
                                                    statistics_sample_count(count)
                                                ),
                                                format!("25th–75th percentile {q1}–{q3}"),
                                                format!("Minimum {min} · Maximum {max}"),
                                            ],
                                        )
                                    }
                                };
                                let series = &chart.series[series];
                                let label = format!("{}. {}", series.label, lines.join(". "));
                                let selectable = count > 0;
                                let text = div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_size(px(16.0 * text_scale))
                                            .truncate()
                                            .child(series.label.clone()),
                                    )
                                    .children(lines.into_iter().map(|line| {
                                        div()
                                            .text_size(px(14.0 * text_scale))
                                            .text_color(theme.text_secondary)
                                            .child(line)
                                    }));
                                div()
                                    .id(ElementId::NamedInteger(
                                        "statistics-aggregate-row".into(),
                                        i as u64,
                                    ))
                                    .debug_selector(move || format!("statistics-aggregate-{i}"))
                                    .role(if selectable {
                                        Role::Button
                                    } else {
                                        Role::Group
                                    })
                                    .aria_label(label)
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .h(px(if histogram { 84.0 } else { 106.0 } * text_scale))
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .px_2()
                                    .py_1()
                                    .child(text)
                                    .when(selectable, |el| {
                                        let app = app.clone();
                                        let chart = chart.clone();
                                        let activate = move |cx: &mut gpui::App| {
                                            let _ = app.update(cx, |app, cx| {
                                                app.analysis.open_members(&chart, aggregate);
                                                cx.notify();
                                            });
                                        };
                                        let click = activate.clone();
                                        let accessible = activate.clone();
                                        el.tab_index(0)
                                            .cursor_pointer()
                                            .hover(|el| el.bg(theme.surface))
                                            .focus(|el| el.bg(theme.surface))
                                            .on_click(move |_, _, cx| click(cx))
                                            .on_a11y_action(
                                                AccessibleAction::Click,
                                                move |_, _, cx| accessible(cx),
                                            )
                                            .on_key_down(move |event, _, cx| {
                                                if matches!(
                                                    event.keystroke.key.as_str(),
                                                    "enter" | "space" | " "
                                                ) {
                                                    activate(cx);
                                                    cx.stop_propagation();
                                                }
                                            })
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .text_lg()
                                                    .text_color(theme.text_secondary)
                                                    .child("›"),
                                            )
                                    })
                            })
                            .collect()
                    })
                    .track_scroll(&self.analysis.results.scroll)
                    .flex_1()
                    .min_h_0(),
                )
            })
    }

    fn render_statistics_members(
        &self,
        chart: &Rc<Chart>,
        aggregate: Aggregate,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(cohort) = chart.aggregate(aggregate) else {
            return self.render_statistics_aggregate(chart.clone(), cx);
        };
        let theme = cx.theme();
        let mut heading = cohort.label.to_owned();
        if cohort.label != cohort.metric {
            heading.push_str(" · ");
            heading.push_str(cohort.metric);
        }
        if let (Aggregate::Bin { index, .. }, Some((lower, upper))) = (aggregate, cohort.bounds) {
            heading.push_str(" · ");
            heading.push_str(&statistics_bin_range(index, lower, upper));
        }
        let search = &self.analysis.members;
        let query = search.query.to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        let rows: Vec<_> = if terms.is_empty() {
            (0..cohort.members.len()).collect()
        } else {
            cohort
                .members
                .iter()
                .enumerate()
                .filter_map(|(index, member)| {
                    let name = member.name.to_lowercase();
                    terms
                        .iter()
                        .all(|term| name.contains(term))
                        .then_some(index)
                })
                .collect()
        };
        let status = match (rows.len(), cohort.members.len()) {
            (1, 1) => "1 speaker".into(),
            (count, total) if count == total => format!("{count} speakers"),
            (count, total) => format!("{count} of {total} speakers"),
        };
        let app = cx.entity().downgrade();
        let input = app.clone();
        let chart = chart.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("statistics-member-heading")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(heading.clone())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            )
            .child(with_software_keyboard_search(
                SearchBar::new("statistics-member-search")
                    .aria_label("Search speakers in this result")
                    .placeholder("Search by brand or model")
                    .value(search.query.clone())
                    .on_change(move |text, _, cx| {
                        let _ = input.update(cx, |app, cx| {
                            let members = &mut app.analysis.members;
                            members.query = text.to_owned();
                            members.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                            cx.notify();
                        });
                    }),
            ))
            .child(
                div()
                    .id("statistics-member-count")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(status),
            )
            .when(!rows.is_empty(), |el| {
                el.child(
                    uniform_list("statistics-members", rows.len(), move |range, _, cx| {
                        let Some(cohort) = chart.aggregate(aggregate) else {
                            return Vec::new();
                        };
                        range
                            .map(|index| {
                                let member = &cohort.members[rows[index]];
                                let name = member.name.clone();
                                let values = statistics_reading(cohort.metric, member.value);
                                let app = app.clone();
                                product_result_row(
                                    "statistics-member",
                                    index,
                                    name.clone(),
                                    values,
                                    cx,
                                    move |window, cx| {
                                        dismiss_text_input(window, cx);
                                        let _ = app.update(cx, |app, cx| {
                                            app.open_catalog_speaker(&name, cx)
                                        });
                                    },
                                )
                            })
                            .collect()
                    })
                    .track_scroll(&search.scroll)
                    .flex_1()
                    .min_h_0(),
                )
            })
    }

    fn render_statistics_results(&self, chart: &Rc<Chart>, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let app = cx.entity().downgrade();
        let search = app.clone();
        let nearby = self.analysis.statistics_screen == StatisticsScreen::Nearby;
        let (results, mut rows): (_, Vec<_>) = if nearby {
            (&self.analysis.nearby, self.analysis.picked.clone())
        } else {
            (
                &self.analysis.results,
                chart.speaker_points().cloned().collect(),
            )
        };
        let query = results.query.to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        if !terms.is_empty() {
            rows.retain(|sample| {
                let name = sample.name.to_lowercase();
                terms.iter().all(|term| name.contains(term))
            });
        }
        if !nearby {
            rows.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        }
        let count = rows.len();
        let chart = chart.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.statistics_screen_picker(cx))
            .when(nearby, |el| {
                el.child(Self::plot_control_action(
                    "statistics-all-speakers",
                    Button::new("statistics-all-speakers", "All plotted speakers")
                        .variant(ButtonVariant::Secondary),
                    "All plotted speakers",
                    cx,
                    |app, window, cx| {
                        dismiss_text_input(window, cx);
                        app.analysis.statistics_screen = StatisticsScreen::Results;
                    },
                ))
            })
            .child(with_software_keyboard(
                Input::new(if nearby {
                    "statistics-nearby-search"
                } else {
                    "statistics-results-search"
                })
                .aria_label(if nearby {
                    "Search nearby speakers"
                } else {
                    "Search plotted speakers"
                })
                .placeholder("Search by brand or model")
                .value(results.query.clone())
                .on_text_change(move |text, _, cx| {
                    let _ = search.update(cx, |app, cx| {
                        let results = if nearby {
                            &mut app.analysis.nearby
                        } else {
                            &mut app.analysis.results
                        };
                        results.query = text.to_owned();
                        results.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                        cx.notify();
                    });
                }),
            ))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(match (nearby, count) {
                        (true, 0) => "No nearby speakers match your search.".into(),
                        (true, 1) => "1 nearby speaker".into(),
                        (true, count) => format!("{count} nearby speakers"),
                        (false, 0) => "No plotted speakers match your search.".into(),
                        (false, 1) => "1 plotted speaker".into(),
                        (false, count) => format!("{count} plotted speakers"),
                    }),
            )
            .when(count > 0, |el| {
                el.child(
                    uniform_list("statistics-results", count, move |range, _, _| {
                        range
                            .map(|i| {
                                let sample = &rows[i];
                                let name = sample.name.clone();
                                let [x, y] = statistics_values(&chart, sample);
                                let label = format!("{name}. {x}. {y}");
                                let app = app.clone();
                                let open = move |window: &mut gpui::Window, cx: &mut gpui::App| {
                                    dismiss_text_input(window, cx);
                                    let _ = app
                                        .update(cx, |app, cx| app.open_catalog_speaker(&name, cx));
                                };
                                let accessible = open.clone();
                                let click = open.clone();
                                div()
                                    .id(ElementId::NamedInteger(
                                        "statistics-result-row".into(),
                                        i as u64,
                                    ))
                                    .debug_selector(move || format!("statistics-result-{i}"))
                                    .role(Role::Button)
                                    .aria_label(label)
                                    .on_a11y_action(
                                        AccessibleAction::Click,
                                        move |_, window, cx| accessible(window, cx),
                                    )
                                    .on_click(move |_, window, cx| click(window, cx))
                                    .tab_index(0)
                                    .on_key_down(move |event, window, cx| {
                                        if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                        {
                                            open(window, cx);
                                        }
                                    })
                                    .cursor_pointer()
                                    .hover(|el| el.bg(theme.surface))
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .h(px(84.0))
                                    .px_2()
                                    .py_1()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(sample.name.clone()),
                                    )
                                    .child(
                                        div().text_sm().text_color(theme.text_secondary).child(x),
                                    )
                                    .child(
                                        div().text_sm().text_color(theme.text_secondary).child(y),
                                    )
                            })
                            .collect()
                    })
                    .track_scroll(&results.scroll)
                    .flex_1()
                    .min_h_0(),
                )
            })
    }

    fn plot_controls(&self, cx: &mut Context<Self>) -> Div {
        let q = self
            .analysis
            .statistics_draft
            .as_ref()
            .map_or(self.analysis.query, |draft| draft.query);
        match q.view {
            View::Value => div().when(self.analysis.show_filters, |el| {
                el.child(self.numeric_controls(&Field::VALUE, cx))
            }),
            View::Distribution => div()
                .flex()
                .gap_2()
                .children([false, true].map(|subwoofer| {
                    let (id, label) = if subwoofer {
                        ("statistics-with-subwoofer", "With subwoofer")
                    } else {
                        ("statistics-speaker-alone", "Speaker alone")
                    };
                    Self::plot_control(
                        id,
                        Button::new(id, label)
                            .variant(statistics_tab_variant(q.subwoofer == subwoofer))
                            .selected(q.subwoofer == subwoofer),
                        label,
                        cx,
                        move |app| {
                            app.analysis.query.subwoofer = subwoofer;
                            app.analysis.changed();
                        },
                    )
                })),
            View::Components => div().child(
                self.form_select(
                    "statistics-component",
                    "Component",
                    q.component,
                    View::COMPONENTS
                        .iter()
                        .map(|&metric| (metric, metric.label().into()))
                        .collect(),
                    cx,
                    |app, value, _cx| app.analysis.query.component = value,
                ),
            ),
            View::Custom => {
                let metrics = || {
                    Metric::CUSTOM
                        .iter()
                        .map(|&metric| (metric, metric.label().into()))
                        .collect()
                };
                let chart = self.choose(
                    "statistics-chart-kind",
                    "Chart type",
                    q.kind,
                    Kind::CHOICES
                        .iter()
                        .map(|&k| (k, k.label().into()))
                        .collect(),
                    cx,
                    |app, kind, _cx| app.analysis.draft_query_mut().kind = kind,
                );
                let x = self.choose(
                    "statistics-x",
                    "X axis",
                    q.x,
                    metrics(),
                    cx,
                    |app, metric, _cx| app.analysis.draft_query_mut().x = metric,
                );
                let y = self.choose(
                    "statistics-y",
                    "Y axis",
                    q.y,
                    metrics(),
                    cx,
                    |app, metric, _cx| app.analysis.draft_query_mut().y = metric,
                );
                let group = self.choose(
                    "statistics-group",
                    "Color by",
                    q.group,
                    Group::CHOICES
                        .iter()
                        .map(|&g| (g, g.label().into()))
                        .collect(),
                    cx,
                    |app, group, _cx| app.analysis.draft_query_mut().group = group,
                );
                let toggles = [
                    ("statistics-log-x", "Log X", q.x_scale == Scale::Log),
                    ("statistics-log-y", "Log Y", q.y_scale == Scale::Log),
                    ("statistics-trend", "Trend line", q.trend),
                    ("statistics-pareto", "Pareto curves", q.pareto),
                ];
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [chart, x, y, group]
                                .map(|select| div().flex_1().min_w(px(150.0)).child(select)),
                        ),
                    )
                    .when(q.kind == Kind::Histogram, |el| {
                        el.child(self.numeric_controls(&Field::HISTOGRAM, cx))
                    })
                    .when(q.kind != Kind::Histogram, |el| {
                        el.child(
                            div().flex().flex_wrap().gap_2().children(
                                toggles
                                    .into_iter()
                                    .filter(|(id, _, _)| {
                                        matches!(q.kind, Kind::Scatter | Kind::Bar)
                                            || *id == "statistics-log-y"
                                    })
                                    .map(|(id, label, enabled)| {
                                        let button = Self::plot_control(
                                            id,
                                            Button::new(id, label)
                                                .variant(statistics_tab_variant(enabled))
                                                .selected(enabled),
                                            format!(
                                                "{label}, {}",
                                                if enabled { "on" } else { "off" }
                                            ),
                                            cx,
                                            move |app| {
                                                let q = app.analysis.draft_query_mut();
                                                let scale = if enabled {
                                                    Scale::Linear
                                                } else {
                                                    Scale::Log
                                                };
                                                match id {
                                                    "statistics-log-x" => q.x_scale = scale,
                                                    "statistics-log-y" => q.y_scale = scale,
                                                    "statistics-trend" => q.trend = !enabled,
                                                    _ => q.pareto = !enabled,
                                                }
                                                if !app.analysis.statistics_draft_open() {
                                                    app.analysis.changed();
                                                }
                                            },
                                        );
                                        #[cfg(all(target_os = "macos", feature = "capture-bench"))]
                                        let button = button.relative().when(
                                            id == "statistics-trend",
                                            |el| {
                                                el.children(crate::ui_bench::anchor(
                                                    crate::ui_bench::Workload::Statistics,
                                                    cx,
                                                ))
                                            },
                                        );
                                        button
                                    }),
                            ),
                        )
                    })
            }
        }
    }

    fn numeric_controls(&self, fields: &[Field], cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(fields.iter().map(|&field| {
                let label = field.label();
                let app = cx.entity().downgrade();
                div()
                    .flex_1()
                    .min_w(px(130.0))
                    .child(with_software_keyboard(
                        Input::new(label)
                            .aria_label(label)
                            .label(label)
                            .value(
                                self.analysis
                                    .statistics_draft
                                    .as_ref()
                                    .map_or(&self.analysis.numbers, |draft| &draft.numbers)
                                    [field as usize]
                                    .clone(),
                            )
                            .on_text_change(move |text, _, cx| {
                                let _ = app.update(cx, |app, cx| {
                                    if let Some(draft) = &mut app.analysis.statistics_draft {
                                        draft.numbers[field as usize] = text.to_owned();
                                    } else {
                                        app.analysis.numbers[field as usize] = text.to_owned();
                                        app.analysis.changed();
                                    }
                                    cx.notify();
                                });
                            }),
                    ))
            }))
    }
}

fn statistics_tab_variant(selected: bool) -> ButtonVariant {
    if selected {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    }
}

fn statistics_number(value: f64) -> String {
    if value != 0.0 && (value.abs() < 1e-6 || value.abs() >= 1e9) {
        format!("{value:.6e}")
    } else {
        format!("{value:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

fn statistics_sample_count(count: usize) -> String {
    if count == 1 {
        "1 sample".into()
    } else {
        format!("{count} samples")
    }
}

fn statistics_bin_range(index: usize, lower: f64, upper: f64) -> String {
    let start = if index == 0 { "≥" } else { ">" };
    let lower = statistics_number(lower);
    let upper = statistics_number(upper);
    format!("{start}{lower} to ≤{upper}")
}

fn statistics_reading(label: &str, value: f64) -> String {
    if label == Metric::Price.label() {
        format!("{label} ${value:.2}")
    } else {
        let value = format!("{value:.3}");
        let value = value.trim_end_matches('0').trim_end_matches('.');
        format!("{label} {value}")
    }
}

fn statistics_values(chart: &Chart, sample: &Sample) -> [String; 2] {
    [(chart.x, sample.xy.0), (chart.y, sample.xy.1)]
        .map(|(axis, coordinate)| statistics_reading(axis.label, axis.scale.value(coordinate)))
}

// Column widths include the toolkit table's padding, sort indicator and header gap.
const RANKING_MODEL_MIN_WIDTH: f32 = 180.;
const RANKING_REVIEW_MIN_WIDTH: f32 = 192.;
const RANKING_PRICE_WIDTH: f32 = 84.;
const RANKING_METRICS: [(&str, &str, f32); 6] = [
    ("f3", "-3dB", 88.),
    ("flatness", "Flat.", 94.),
    ("tone", "Tone", 86.),
    ("sub", "w/sub", 90.),
    ("eq", "w/eq", 84.),
    ("both", "w/both", 98.),
];

fn ranking_action(
    id: impl Into<ElementId>,
    label: String,
    accessible_label: String,
    activate: impl Fn(&mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> gpui::Stateful<Div> {
    let click = activate.clone();
    let accessible = activate.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(accessible_label)
        .tab_index(0)
        .w_full()
        .min_w_0()
        .truncate()
        .cursor_pointer()
        .hover(|style| style.underline())
        .focus_visible(|style| style.underline())
        .on_click(move |_, window, cx| click(window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            accessible(window, cx)
        })
        .on_key_down(move |event, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space" | " ") {
                activate(window, cx);
                cx.stop_propagation();
            }
        })
        .child(label)
}

/// One speaker in the ranking table, mirroring the website scores
/// table: metric cells stack every measurement version, with the
/// default measurement's scores in bold.
struct RankingRow {
    name: String,
    price: String,
    reviews: Vec<crate::catalog::MeasurementRef>,
    /// Per-version cells: -3dB, flatness, tone, w/sub, w/eq, w/both.
    versions: Vec<(bool, [String; 6])>,
    measurement_count: usize,
    leading_value: Option<f64>,
}

fn ranking_number(value: Option<f64>) -> String {
    value.map_or_else(|| "—".into(), |v| format!("{v:.1}"))
}

impl RankingRow {
    fn review_label(&self, measurement: &crate::catalog::MeasurementRef) -> String {
        let source = crate::catalog::origin_label(&measurement.origin, &measurement.version, true);
        if !self
            .reviews
            .iter()
            .any(|other| other.origin == measurement.origin && other.version != measurement.version)
        {
            return source.to_owned();
        }
        let version = if measurement.origin.starts_with("Vendors-") {
            measurement
                .version
                .strip_prefix("vendor-")
                .unwrap_or(&measurement.version)
        } else {
            &measurement.version
        };
        let label = crate::catalog::version_label(version);
        if label.split(" · ").next() == Some(source) {
            label
        } else {
            format!("{source} · {label}")
        }
    }

    fn new(row: Summary<'_>, lead: Metric) -> Self {
        let meaningful = row.score_is_meaningful();
        let price = row
            .value(Metric::Price)
            .map_or_else(|| "?".into(), |p| format!("{p:.0}"));
        let (reviews, versions) = row.ranking_cells(meaningful);
        Self {
            name: row.name.to_owned(),
            price,
            reviews,
            versions,
            measurement_count: row.measurement_count(),
            leading_value: if Metric::SCORES.contains(&lead) && !meaningful {
                None
            } else {
                row.value(lead)
            },
        }
    }
}

/// Metric column ids of the ranking table, in website order.
fn ranking_sort_column(sort: Rank) -> Option<&'static str> {
    Some(match sort {
        Rank::Name => "brand",
        Rank::Metric(Metric::Price) => "price",
        Rank::Metric(Metric::F3) => "f3",
        Rank::Metric(Metric::Flatness) => "flatness",
        Rank::Metric(Metric::Score) => "tone",
        Rank::Metric(Metric::ScoreSub) => "sub",
        Rank::Metric(Metric::ScoreEq) => "eq",
        Rank::Metric(Metric::ScoreEqSub) => "both",
        _ => return None,
    })
}

fn ranking_column_sort(column_id: &str) -> Option<Rank> {
    Some(match column_id {
        "brand" => Rank::Name,
        "price" => Rank::Metric(Metric::Price),
        "f3" => Rank::Metric(Metric::F3),
        "flatness" => Rank::Metric(Metric::Flatness),
        "tone" => Rank::Metric(Metric::Score),
        "sub" => Rank::Metric(Metric::ScoreSub),
        "eq" => Rank::Metric(Metric::ScoreEq),
        "both" => Rank::Metric(Metric::ScoreEqSub),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        Field, Filter, Group, Kind, Metric, Page, SavedKind, Scale, SpinoramaApp,
        StatisticsSession, View,
    };
    use crate::preferences::{LocalState, PlotFamily, PlotOverrides};
    use crate::types::LoadState;
    use gpui::{
        Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size,
    };

    fn click_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx.debug_bounds(selector).expect(selector).center();
        click_at(cx, at);
    }
    /// Opens a toolkit Select and picks an option by keyboard
    /// (`downs` steps from the current selection), like a user.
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
    async fn ranking_links_apply_reviewer_and_numeric_bounds(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.open_link(
                "https://www.spinorama.org/scores.html?sort=score&quality=High&reviewer=ASR&priceMin=100&priceMax=100&f3Min=50&f3Max=60",
                None,
                cx,
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "ranking-copy-link");
        let shared = cx.read_from_clipboard().unwrap().text().unwrap();
        let url = reqwest::Url::parse(&shared).unwrap();
        assert_eq!(url.path(), "/scores.html");
        let parameters: std::collections::BTreeMap<_, _> = url.query_pairs().collect();
        assert_eq!(parameters["quality"], "high");
        assert_eq!(parameters["reviewer"], "ASR");
        assert_eq!(parameters["f3Min"], "50");
        assert_eq!(parameters["priceMax"], "100");

        click(&mut cx, "ranking-filters");
        assert!(cx.debug_bounds("browse-reviewer-trigger").is_some());
        assert!(cx.debug_bounds("browse-range-0").is_some());
        assert!(cx.debug_bounds("browse-show-results").is_some());
        let inverted = shared.replace("priceMax=100", "priceMax=99");
        window
            .update(&mut cx, |app, _, cx| app.open_link(&inverted, None, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("ranking-copy-link").is_none());
        click(&mut cx, "ranking-filters");
        assert!(cx.debug_bounds("browse-show-results").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(
                tree.contains("The minimum exceeds the maximum for Price each (USD)."),
                "{tree}"
            );
        }
        click(&mut cx, "speaker-clear-filters");
        click(&mut cx, "browse-show-results");
        assert!(cx.debug_bounds("ranking-versions-0").is_none());
        window
            .update(&mut cx, |app, _, cx| app.open_link(&shared, None, cx))
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "ranking-versions-0");
        click(&mut cx, "ranking-open-measurement-0");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair"));
                assert_eq!(app.selected_version.as_deref(), Some("alt"));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn ranking_keeps_dated_reviews_aligned_with_their_scores(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Ranking;
            app.catalog = Some(
                crate::catalog::Catalog::parse(
                    br#"{"KEF Blade 2 Meta":{
                "brand":"KEF","default_measurement":"eac","measurements":{
                    "eac":{"origin":"ErinsAudioCorner","quality":"high"},
                    "vendor-v1-20220217":{"origin":"Vendors-KEF","quality":"high"},
                    "vendor-v2-20230503-long-port":{"origin":"Vendors-KEF","quality":"high"}
                }}}"#,
                )
                .unwrap(),
            );
            app.catalog_load = LoadState::Loaded;
            app
        });
        let mut ui = VisualTestContext::from_window(window.into(), cx);
        for width in [1193., 390., 768., 1100.] {
            ui.simulate_window_resize(window.into(), size(px(width), px(800.)));
            ui.run_until_parked();
            let name = ui.debug_bounds("rank-speaker-0").unwrap();
            assert!(name.left() >= px(0.) && name.right() <= px(width));
            if width < 1000. {
                assert!(ui.debug_bounds("ranking-review-0-2").is_none());
                assert!(ui.debug_bounds("ranking-versions-0").is_some());
                continue;
            }
            let review = ui.debug_bounds("ranking-review-0-2").unwrap();
            let first = ui.debug_bounds("ranking-metric-0-2-0").unwrap();
            let last = ui.debug_bounds("ranking-metric-0-2-5").unwrap();
            assert!(review.right() < first.left() && last.right() <= px(width));
            assert_eq!((review.top(), review.bottom()), (last.top(), last.bottom()));
        }
        click(&mut ui, "ranking-review-0-2");
        window
            .update(&mut ui, |app, _, _| {
                assert_eq!(
                    app.selected_version.as_deref(),
                    Some("vendor-v2-20230503-long-port")
                );
            })
            .unwrap();
    }

    #[gpui::test]
    async fn ranking_opens_the_exact_measurement_and_returns_to_the_same_search(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Ranking;
            let mut catalog: serde_json::Value =
                serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            let speaker = catalog["A Pair"].clone();
            for index in 1..=16 {
                catalog[format!("A Pair {index:02}")] = speaker.clone();
            }
            app.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "ranking-search");
        cx.simulate_input("A Pair");
        cx.run_until_parked();
        let first = cx.debug_bounds("ranking-versions-0").unwrap();
        // The ranking table paginates like the website, so row 6 is
        // on the first page without scrolling.
        let scrolled = cx.debug_bounds("ranking-versions-6").unwrap();
        assert!(scrolled.top() > first.top() && scrolled.bottom() < px(844.0));
        click(&mut cx, "ranking-versions-6");

        assert!(cx.debug_bounds("ranking-open-measurement-0").is_some());
        assert!(cx.debug_bounds("ranking-open-measurement-2").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(tree.contains("Vendor · Alt, default measurement"), "{tree}");
            assert!(tree.contains("Audio Science Review · ASR"), "{tree}");
            assert!(tree.contains("Preference score 9.0"), "{tree}");
            assert!(tree.contains("Score with EQ and sub 7.0"), "{tree}");
        }

        click(&mut cx, "ranking-open-measurement-1");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair 10"));
                assert_eq!(app.selected_version.as_deref(), Some("asr"));
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("ranking-open-measurement-1").is_some());
        click(&mut cx, "navigation-back");
        assert_eq!(cx.debug_bounds("ranking-versions-6"), Some(scrolled));
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.analysis.ranking.query, "A Pair")
            })
            .unwrap();
    }

    #[gpui::test]
    async fn curated_statistics_presets_set_the_query(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Statistics;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "statistics-preset-lfx");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.analysis.query.view, View::Custom);
                assert_eq!(app.analysis.query.kind, Kind::Histogram);
                assert_eq!(app.analysis.query.x, Metric::Lfx);
            })
            .unwrap();
        click(&mut cx, "statistics-preset-sub");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.analysis.query.view, View::Distribution);
                assert!(app.analysis.query.subwoofer);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn a_saved_statistics_query_restores_controls_and_samples(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let initial = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.analysis.query.view = View::Custom;
            app.analysis.query.kind = Kind::Histogram;
            app.analysis.query.x = Metric::Score;
            app.analysis.query.x_scale = Scale::Linear;
            app.analysis.query.group = Group::Brand;
            app.analysis.numbers[Field::Bins as usize] = "5".into();
            app.analysis.numbers[Field::BinStart as usize] = "0".into();
            app.analysis.numbers[Field::BinEnd as usize] = "10".into();
            app.analysis.stats_filter = Filter {
                shape: "bookshelves".into(),
                quality: "high".into(),
                ..Filter::default()
            };
            app.analysis.viewport.navigate(super::Navigation::zoom(2.0));
            app.analysis.saved.name = Some("Bookshelf score spread".into());
            app.save_view(SavedKind::Statistics, cx);
            app
        });
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.open_saved_category(super::super::navigation::SavedCategory::Views);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "saved-statistics-0");
        window
            .update(&mut cx, |app, _, _| {
                let restored = app.analysis.snapshot().unwrap();
                assert_eq!(app.page, Page::Statistics);
                assert_eq!(app.analysis.statistics_back, Page::Saved);
                let saved = &app.local_state.values().statistics_queries["Bookshelf score spread"];
                assert_eq!(restored.query, saved.query);
                assert_eq!(restored.filter, saved.filter);
                assert!(app.analysis.viewport.zoomed());
                assert_eq!(app.analysis.numbers[Field::BinEnd as usize], "10");
                assert_eq!(restored.query.bins.count, 5);
                assert_eq!(app.analysis.statistics_filter_count(), 2);
                let chart = app.analysis.chart.as_ref().unwrap().as_ref().unwrap();
                assert_eq!(chart.sample_count, 2);
            })
            .unwrap();
        assert!(cx.debug_bounds("analytics-brand-trigger").is_none());
        click(&mut cx, "statistics-query-options");
        click(&mut cx, "statistics-copy-link");
        let clipboard = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(clipboard.contains("view=custom"));
        window
            .update(&mut cx, |app, _, cx| {
                app.analysis
                    .restore(crate::links::statistics(&Default::default()));
                app.open_website_link(&clipboard, cx);
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Statistics);
                let restored = app.analysis.snapshot().unwrap();
                let saved = &app.local_state.values().statistics_queries["Bookshelf score spread"];
                assert_eq!(restored.query, saved.query);
                assert_eq!(restored.filter, saved.filter);
                assert!(!app.analysis.viewport.zoomed());
                assert_eq!(
                    app.analysis
                        .chart
                        .as_ref()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .sample_count,
                    2
                );
            })
            .unwrap();
        let _ = initial;
    }

    #[gpui::test]
    async fn custom_statistics_accepts_a_picker_option_and_can_dismiss_without_changes(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Statistics;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        pick(&mut cx, "statistics-chart-view-picker-trigger", 3);
        assert!(cx.debug_bounds("statistics-chart-kind-trigger").is_none());
        click(&mut cx, "statistics-query-options");
        click(&mut cx, "statistics-configure");
        pick(&mut cx, "statistics-chart-kind-trigger", 2);
        assert!(cx.debug_bounds("statistics-chart-kind-option-2").is_none());
        click(&mut cx, "statistics-group-trigger");
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        click(&mut cx, "statistics-chart-kind-trigger");
        cx.simulate_keystrokes("down escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("statistics-chart-kind-option-3").is_none());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.analysis.query.kind, Kind::Scatter);
                assert_eq!(app.analysis.query.group, Group::All);
                let draft = app.analysis.statistics_draft.as_ref().unwrap();
                assert_eq!(draft.query.kind, Kind::Box);
                assert_eq!(draft.query.group, Group::Shape);
            })
            .unwrap();
        click(&mut cx, "statistics-apply-chart");
        assert!(cx.debug_bounds("statistics-chart-kind-trigger").is_none());
        assert!(cx.debug_bounds("statistics-chart").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.analysis.query.kind, Kind::Box);
                assert_eq!(app.analysis.query.group, Group::Shape);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn an_expanded_distribution_fits_landscape_and_shows_bin_results(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Statistics;
            app.analysis.query.view = View::Distribution;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        let recreated = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        let mut restored_cx = VisualTestContext::from_window(recreated.into(), cx);
        restored_cx.simulate_window_resize(recreated.into(), size(px(780.0), px(360.0)));
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "statistics-with-subwoofer");
        click(&mut cx, "statistics-query-options");
        click(&mut cx, "statistics-copy-link");
        let link = cx.read_from_clipboard().unwrap().text().unwrap();
        assert_eq!(
            link.as_str(),
            "https://www.spinorama.org/statistics.html?view=distribution&subwoofer=true"
        );
        click(&mut cx, "statistics-speaker-alone");
        window
            .update(&mut cx, |app, _, cx| app.open_website_link(&link, cx))
            .unwrap();
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Statistics);
                assert_eq!(app.analysis.query.view, View::Distribution);
                assert!(app.analysis.query.subwoofer);
            })
            .unwrap();
        let inline = cx.debug_bounds("statistics-chart").unwrap();
        assert!(cx.debug_bounds("statistics-zoom-in").is_none());
        click(&mut cx, "statistics-full-screen");
        let portrait = cx.debug_bounds("statistics-chart").unwrap();
        assert!(portrait.size.height > inline.size.height);
        assert!(cx.debug_bounds("statistics-legend").unwrap().bottom() <= px(844.0));
        assert!(cx.debug_bounds("statistics-filters").is_none());
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        let landscape = cx.debug_bounds("statistics-chart").unwrap();
        assert!(landscape.size.width > portrait.size.width);
        assert!(landscape.bottom() <= px(360.0), "{landscape:?}");
        assert!(cx.debug_bounds("statistics-legend").unwrap().bottom() <= px(360.0));
        click(&mut cx, "statistics-zoom-in");
        click(&mut cx, "statistics-display");
        assert!(cx.debug_bounds("statistics-display-panel").is_some());
        assert!(cx.debug_bounds("statistics-line-width-trigger").is_none());
        assert!(cx.debug_bounds("statistics-smooth-trigger").is_none());
        assert!(cx.debug_bounds("opt-markers-toggle").is_none());
        click(&mut cx, "opt-grid-toggle");
        window
            .update(&mut cx, |app, _, _| {
                assert!(!app.statistics_display().grid);
                assert!(app.plot_defaults(PlotFamily::Summary).grid);
                assert!(app.analysis.viewport.zoomed());
            })
            .unwrap();
        click(&mut cx, "statistics-results-view");
        assert!(cx.debug_bounds("statistics-display-panel").is_none());
        assert!(cx.debug_bounds("statistics-display").is_none());
        assert!(cx.debug_bounds("statistics-aggregate-1").is_some());
        assert!(cx.debug_bounds("statistics-results-search").is_none());
        click(&mut cx, "context-help");
        assert!(cx.debug_bounds("help-topic-title").is_some());
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("statistics-aggregate-1").is_some());
        assert!(cx.debug_bounds("statistics-filters").is_none());

        let encoded = window
            .update(&mut cx, |app, _, _| {
                app.activity_session().unwrap().encode().unwrap()
            })
            .unwrap();
        let mut legacy: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        let legacy = &mut legacy["view"]["Statistics"];
        legacy.as_object_mut().unwrap().remove("display");
        let legacy: StatisticsSession = serde_json::from_value(legacy.take()).unwrap();
        assert_eq!(legacy.view.display, PlotOverrides::default());
        recreated
            .update(&mut restored_cx, |app, _, cx| {
                let session = super::super::session::ActivitySession::decode(&encoded).unwrap();
                app.restore_activity_session(session, cx);
                assert!(app.analysis.query.subwoofer);
                assert!(app.analysis.viewport.zoomed());
                assert!(!app.statistics_display().grid);
                assert!(app.plot_defaults(PlotFamily::Summary).grid);
            })
            .unwrap();
        restored_cx.run_until_parked();
        assert!(restored_cx.debug_bounds("statistics-aggregate-1").is_some());
        assert!(restored_cx.debug_bounds("statistics-filters").is_none());
        click(&mut restored_cx, "statistics-chart-view");
        assert_eq!(
            restored_cx.debug_bounds("statistics-chart"),
            Some(landscape)
        );
        click(&mut restored_cx, "statistics-display");
        click(&mut restored_cx, "save-family-display");
        assert!(
            restored_cx
                .debug_bounds("statistics-display-panel")
                .is_none()
        );
        recreated
            .update(&mut restored_cx, |app, _, _| {
                assert!(!app.plot_defaults(PlotFamily::Summary).grid);
                assert_eq!(app.analysis.display, PlotOverrides::default());
                assert!(app.analysis.viewport.zoomed());
            })
            .unwrap();
        click(&mut restored_cx, "statistics-reset-view");
        assert!(
            !recreated
                .update(&mut restored_cx, |app, _, _| app.analysis.viewport.zoomed())
                .unwrap()
        );

        click(&mut cx, "statistics-chart-view");
        assert_eq!(cx.debug_bounds("statistics-chart"), Some(landscape));
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("statistics-filters").is_some());
    }

    #[gpui::test]
    async fn grouped_plot_labels_follow_the_phone_viewport_without_a_legend(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(
                serde_json::from_str(include_str!("../../tests/fixtures/statistics.json")).unwrap(),
            );
            app.catalog_load = LoadState::Loaded;
            app.open_website_link(
                concat!(
                    "https://www.spinorama.org/statistics.html?view=custom&chartType=violin",
                    "&xAxis=score&yAxis=price&colorBy=brand&yScale=log",
                ),
                cx,
            );
            let defaults = app.plot_defaults(PlotFamily::Summary);
            app.analysis.display = PlotOverrides::between(
                defaults,
                crate::types::GraphDisplayOptions {
                    legend: false,
                    text_size: crate::types::PlotTextSize::Large,
                    ..defaults
                },
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "statistics-full-screen");
        let plot = cx.debug_bounds("statistics-chart").unwrap();
        let first = cx
            .debug_bounds("statistics-category-0")
            .expect("first brand label");
        let second = cx
            .debug_bounds("statistics-category-1")
            .expect("second brand label");
        assert!(cx.debug_bounds("statistics-legend").is_none());
        assert!(first.left() >= plot.left() && second.right() <= plot.right());
        assert!(first.right() <= second.left() && first.top() >= plot.bottom());
        click(&mut cx, "statistics-zoom-in");
        assert!(cx.debug_bounds("statistics-category-0").is_some());
        assert!(cx.debug_bounds("statistics-category-1").is_some());
        window
            .update(&mut cx, |app, _, cx| {
                app.analysis
                    .viewport
                    .navigate(super::Navigation::Pan { dx: 1.0, dy: 0.0 });
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("statistics-category-0").is_some());
        assert!(cx.debug_bounds("statistics-category-1").is_none());
    }

    #[gpui::test]
    async fn histogram_results_open_the_speakers_behind_the_selected_bin(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let catalog =
            || serde_json::from_str(include_str!("../../tests/fixtures/statistics.json")).unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(catalog());
            app.catalog_load = LoadState::Loaded;
            app.open_website_link(concat!(
                "https://www.spinorama.org/statistics.html?brand=Test&view=custom&chartType=histogram",
                "&xAxis=price&yAxis=score&numBins=2&binStart=0&binEnd=100",
            ), cx);
            app
        });
        let recreated = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(catalog());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(recreated.into(), size(px(390.0), px(844.0)));
        let mut restored_cx = VisualTestContext::from_window(recreated.into(), cx);
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "statistics-results-view");
        let first_bin = cx.debug_bounds("statistics-aggregate-0").unwrap();
        click(&mut cx, "statistics-aggregate-0");
        assert!(cx.debug_bounds("statistics-member-2").is_some());
        assert!(cx.debug_bounds("statistics-member-3").is_none());
        click(&mut cx, "statistics-member-search");
        cx.simulate_input("pair");
        cx.run_until_parked();
        let encoded = window
            .update(&mut cx, |app, _, _| {
                app.activity_session().unwrap().encode().unwrap()
            })
            .unwrap();
        recreated
            .update(&mut restored_cx, |app, _, cx| {
                let session = super::super::session::ActivitySession::decode(&encoded).unwrap();
                app.restore_activity_session(session, cx);
            })
            .unwrap();
        restored_cx.run_until_parked();
        assert!(restored_cx.debug_bounds("statistics-member-0").is_some());
        assert!(restored_cx.debug_bounds("statistics-member-1").is_none());
        click(&mut restored_cx, "statistics-member-0");
        recreated
            .update(&mut restored_cx, |app, _, _| {
                assert_eq!(app.selected_speaker.as_deref(), Some("Test Pair"));
            })
            .unwrap();
        click(&mut restored_cx, "open-root-menu");
        click(&mut restored_cx, "navigation-back");
        assert!(restored_cx.debug_bounds("statistics-member-0").is_some());
        recreated
            .update(&mut restored_cx, |app, _, cx| {
                let mut replacement: serde_json::Value =
                    serde_json::from_str(include_str!("../../tests/fixtures/statistics.json"))
                        .unwrap();
                for name in ["Test Pair", "Test Free", "Test Zero Score"] {
                    replacement.as_object_mut().unwrap().remove(name);
                }
                app.install_speaker_catalog(
                    serde_json::from_value(replacement).unwrap(),
                    false,
                    cx,
                );
                cx.notify();
            })
            .unwrap();
        restored_cx.run_until_parked();
        assert!(restored_cx.debug_bounds("statistics-member-0").is_none());
        assert!(restored_cx.debug_bounds("statistics-aggregate-0").is_some());
        window
            .update(&mut cx, |app, _, cx| {
                app.analysis.members.reset();
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "statistics-member-1");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_speaker.as_deref(), Some("Test Pair"));
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("statistics-member-2").is_some());
        click(&mut cx, "navigation-back");
        assert_eq!(cx.debug_bounds("statistics-aggregate-0"), Some(first_bin));
        click(&mut cx, "statistics-aggregate-1");
        assert!(cx.debug_bounds("statistics-member-1").is_none());
        click(&mut cx, "statistics-member-0");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.selected_speaker.as_deref(), Some("Test Hundred"));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn speaker_recreation_returns_to_the_same_scrolled_histogram_bin(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let mut data: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/statistics.json")).unwrap();
        let pair = data["Test Pair"].clone();
        for index in 1..=32 {
            data[format!("Test Pair {index:02}")] = pair.clone();
        }
        let phone_size = size(px(390.0), px(844.0));
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_value(data.clone()).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.open_website_link(concat!(
                "https://www.spinorama.org/statistics.html?brand=Test&view=custom&chartType=histogram",
                "&xAxis=price&numBins=2&binStart=0&binEnd=100",
            ), cx);
            app
        });
        let recreated = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog_load = LoadState::Loading;
            app
        });
        cx.simulate_window_resize(recreated.into(), phone_size);
        cx.simulate_window_resize(window.into(), phone_size);
        let mut restored_cx = VisualTestContext::from_window(recreated.into(), cx);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "statistics-full-screen");
        click(&mut cx, "statistics-zoom-in");
        click(&mut cx, "statistics-results-view");
        click(&mut cx, "statistics-aggregate-0");
        click(&mut cx, "statistics-member-search");
        cx.simulate_input("pair");
        cx.run_until_parked();
        let first = cx.debug_bounds("statistics-member-0").unwrap();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: first.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-480.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        let row = cx.debug_bounds("statistics-member-12").unwrap();
        assert!((first.top()..px(844.0)).contains(&row.center().y));
        click(&mut cx, "statistics-member-12");
        let (name, viewport, saved) = window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::GraphGallery);
                assert!(app.analysis.viewport.zoomed());
                assert!(app.analysis.members.offset_y() < 0.0);
                (
                    app.selected_speaker.clone().unwrap(),
                    app.analysis.viewport,
                    app.activity_session().unwrap().encode().unwrap(),
                )
            })
            .unwrap();

        recreated
            .update(&mut restored_cx, |app, _, cx| {
                let session = super::super::session::ActivitySession::decode(&saved).unwrap();
                app.restore_activity_session(session, cx);
                assert_eq!(app.page, Page::OpenLink);
                app.install_speaker_catalog(serde_json::from_value(data).unwrap(), true, cx);
                app.advance_website_link(cx);
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_speaker.as_deref(), Some(name.as_str()));
            })
            .unwrap();
        restored_cx.run_until_parked();
        click(&mut restored_cx, "open-root-menu");
        click(&mut restored_cx, "navigation-back");
        assert!(
            restored_cx
                .debug_bounds("statistics-member-search")
                .is_some()
        );
        assert_eq!(restored_cx.debug_bounds("statistics-member-12"), Some(row));
        recreated
            .update(&mut restored_cx, |app, _, _| {
                assert_eq!(app.analysis.members.query, "pair");
                assert!(app.analysis.statistics_expanded);
                assert_eq!(app.analysis.viewport, viewport);
            })
            .unwrap();
        click(&mut restored_cx, "navigation-back");
        assert!(restored_cx.debug_bounds("statistics-aggregate-0").is_some());
    }

    #[gpui::test]
    async fn a_bar_can_be_selected_below_its_tip(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Statistics;
            app.analysis.query.view = View::Custom;
            app.analysis.query.kind = Kind::Bar;
            app.analysis.query.x = Metric::Lfx;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "statistics-full-screen");
        let bounds = cx.debug_bounds("statistics-chart").unwrap();
        let (x, y) = window
            .update(&mut cx, |app, _, _| {
                let chart = app.analysis.chart.as_ref().unwrap().as_ref().unwrap();
                let sample = chart
                    .speaker_points()
                    .find(|sample| sample.name == "A Pair")
                    .unwrap();
                let x = (sample.xy.0 - chart.x.domain.0) / (chart.x.domain.1 - chart.x.domain.0);
                let y =
                    (chart.y.domain.1 - sample.xy.1 / 2.0) / (chart.y.domain.1 - chart.y.domain.0);
                (x as f32, y as f32)
            })
            .unwrap();
        click_at(
            &mut cx,
            point(
                bounds.origin.x + bounds.size.width * x,
                bounds.origin.y + bounds.size.height * y,
            ),
        );
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(
                    app.analysis
                        .picked
                        .first()
                        .map(|sample| sample.name.as_str()),
                    Some("A Pair")
                );
            })
            .unwrap();
    }

    #[gpui::test]
    async fn explore_opens_pareto_on_a_phone_and_a_point_selects_the_right_measurement(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.edit_plot_defaults(Some(crate::preferences::PlotFamily::Summary), |options| {
                options.text_size = crate::types::PlotTextSize::Large;
            });
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "open-explore");
        click(&mut cx, "explore-pareto");
        assert!(cx.debug_bounds("save-current").is_none());
        click(&mut cx, "statistics-query-options");
        click(&mut cx, "statistics-copy-link");
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("https://www.spinorama.org/statistics.html")
        );
        click(&mut cx, "statistics-filters");
        assert!(cx.debug_bounds("save-current").is_none());
        assert!(cx.debug_bounds("Minimum price").is_some());
        click(&mut cx, "statistics-filters");
        assert!(cx.debug_bounds("Minimum price").is_none());
        let chart_bounds = cx
            .debug_bounds("statistics-chart")
            .expect("statistics plot");
        assert!(chart_bounds.top() < px(220.0), "{chart_bounds:?}");
        assert!(chart_bounds.size.width >= px(280.0), "{chart_bounds:?}");
        assert!(
            (px(360.0)..=px(390.0)).contains(&chart_bounds.right()),
            "{chart_bounds:?}"
        );
        let (x, y) = window
            .update(&mut cx, |app, _, _| {
                let chart = app.analysis.chart.as_ref().unwrap().as_ref().unwrap();
                let (x, y) = chart.frontier[0].xy;
                (
                    ((x - chart.x.domain.0) / (chart.x.domain.1 - chart.x.domain.0)) as f32,
                    ((chart.y.domain.1 - y) / (chart.y.domain.1 - chart.y.domain.0)) as f32,
                )
            })
            .unwrap();
        click_at(
            &mut cx,
            point(
                chart_bounds.origin.x + chart_bounds.size.width * x,
                chart_bounds.origin.y + chart_bounds.size.height * y,
            ),
        );
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(
                    app.analysis
                        .picked
                        .first()
                        .map(|sample| sample.name.as_str()),
                    Some("B Single")
                );
            })
            .unwrap();
        click(&mut cx, "statistics-open-selected");
        let (page, version, public) = window
            .update(&mut cx, |app, _, _| {
                (app.page, app.selected_version.clone(), app.pictures_only())
            })
            .unwrap();
        assert_eq!(page, Page::GraphGallery);
        assert_eq!(version.as_deref(), Some("asr"));
        assert!(public);
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        click(&mut cx, "statistics-results-view");
        assert!(cx.debug_bounds("statistics-result-1").is_some());
        click(&mut cx, "statistics-results-search");
        cx.simulate_input("pair a");
        cx.run_until_parked();
        assert!(cx.debug_bounds("statistics-result-1").is_none());
        click(&mut cx, "statistics-result-0");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_version.as_deref(), Some("alt"));
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Statistics);
                assert_eq!(app.analysis.results.query, "pair a");
            })
            .unwrap();
        assert!(cx.debug_bounds("statistics-result-1").is_none());
        click(&mut cx, "statistics-chart-view");
        click(&mut cx, "statistics-full-screen");
        click(&mut cx, "statistics-results-view");
        click(&mut cx, "navigation-back");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.analysis.statistics_expanded)
            })
            .unwrap();
        assert!(cx.debug_bounds("statistics-chart").is_some());
        click(&mut cx, "navigation-back");
        click(&mut cx, "navigation-back");
        click(&mut cx, "explore-ranking");
        assert!(cx.debug_bounds("ranking-search").is_some());
    }

    #[gpui::test]
    async fn nearby_results_open_a_speaker_with_an_overlapping_pareto_point(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut catalog: serde_json::Value =
                serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            let tied = &mut catalog["C Tied"];
            tied["price"] = "100".into();
            tied["default_measurement"] = "vendor-qa".into();
            let mut measurement = tied["measurements"]["asr"].clone();
            measurement["origin"] = "Vendors-B".into();
            tied["measurements"]["vendor-qa"] = measurement;
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Statistics;
            app.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.analysis.open_pareto();
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(tree.contains("B Single. Price"), "{tree}");
            assert!(tree.contains("C Tied. Price"), "{tree}");
        }
        click(&mut cx, "statistics-full-screen");

        click(&mut cx, "statistics-results-view");
        click(&mut cx, "statistics-results-search");
        cx.simulate_input("pair a");
        cx.run_until_parked();
        click(&mut cx, "statistics-chart-view");

        let at = window
            .update(&mut cx, |app, _, _| {
                let chart = app.analysis.chart.as_ref().unwrap().as_ref().unwrap();
                let sample = chart
                    .speaker_points()
                    .find(|sample| sample.name == "B Single")
                    .unwrap();
                let other = chart
                    .speaker_points()
                    .find(|sample| sample.name == "C Tied")
                    .unwrap();
                assert_eq!(sample.xy, other.xy);
                (
                    (sample.xy.0 - chart.x.domain.0) / (chart.x.domain.1 - chart.x.domain.0),
                    (chart.y.domain.1 - sample.xy.1) / (chart.y.domain.1 - chart.y.domain.0),
                )
            })
            .unwrap();
        let field = cx.debug_bounds("statistics-chart").unwrap();
        let anchor = point(
            field.origin.x + field.size.width * at.0 as f32,
            field.origin.y + field.size.height * at.1 as f32,
        );
        cx.simulate_event(gpui::PinchEvent {
            position: anchor,
            delta: 1.0,
            phase: gpui::TouchPhase::Moved,
            ..Default::default()
        });
        cx.run_until_parked();
        let read_view = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.analysis.viewport)
                .unwrap()
        };
        let zoomed = read_view(&mut cx);
        assert!(zoomed.zoomed());

        let direction = if at.0 < 0.5 { -1.0 } else { 1.0 };
        let swipe = |cx: &mut VisualTestContext, dx| {
            cx.simulate_event(gpui::ScrollWheelEvent {
                position: anchor,
                delta: gpui::ScrollDelta::Pixels(point(px(dx), px(0.0))),
                touch_phase: gpui::TouchPhase::Moved,
                ..Default::default()
            });
            cx.run_until_parked();
        };
        swipe(&mut cx, direction * 24.0);
        assert_ne!(read_view(&mut cx), zoomed);
        assert!(cx.debug_bounds("statistics-selection").is_none());
        // Reverse the pan so the same point is under the pinch anchor.
        swipe(&mut cx, -direction * 24.0);
        let touch = |phase| gpui::PointerEvent {
            phase,
            device: gpui::PointerDevice::Touch,
            pointer_id: 1,
            timestamp_ns: 0,
            position: anchor,
            pressure: None,
            buttons: Vec::new(),
            modifiers: Modifiers::default(),
        };
        cx.simulate_event(touch(gpui::PointerPhase::Down));
        click_at(&mut cx, anchor);
        assert!(cx.debug_bounds("statistics-selection").is_none());
        cx.simulate_event(touch(gpui::PointerPhase::Up));
        click_at(&mut cx, anchor);
        assert!(cx.debug_bounds("statistics-nearby").is_some());
        let before_key = read_view(&mut cx);
        cx.simulate_keystrokes(if at.0 < 0.5 { "right" } else { "left" });
        assert_ne!(read_view(&mut cx), before_key);
        assert_eq!(cx.debug_bounds("statistics-chart"), Some(field));
        assert!(cx.debug_bounds("statistics-legend").unwrap().bottom() <= px(844.0));
        assert!(cx.debug_bounds("statistics-selection").unwrap().bottom() <= px(844.0));
        let panned = read_view(&mut cx);
        click(&mut cx, "statistics-display");
        pick(&mut cx, "statistics-line-width-trigger", 1);
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(
                    app.statistics_display().line_width,
                    crate::types::PlotLineWidth::Thick
                );
                assert_eq!(app.analysis.viewport, panned);
                assert!(
                    app.analysis
                        .picked
                        .iter()
                        .any(|point| point.name == "C Tied")
                );
            })
            .unwrap();
        click(&mut cx, "opt-reset");
        click(&mut cx, "statistics-display");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(
                    app.statistics_display(),
                    app.plot_defaults(PlotFamily::Summary)
                );
                assert_eq!(app.analysis.viewport, panned);
            })
            .unwrap();
        click(&mut cx, "statistics-nearby");
        assert!(cx.debug_bounds("statistics-result-1").is_some());
        assert!(cx.debug_bounds("statistics-result-2").is_none());
        click(&mut cx, "statistics-nearby-search");
        cx.simulate_input("tied");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, cx| {
                let mut replacement: serde_json::Value =
                    serde_json::from_str(crate::analytics::FIXTURE).unwrap();
                let tied = &mut replacement["C Tied"];
                tied["price"] = "105".into();
                tied["default_measurement"] = "vendor-qa".into();
                let mut measurement = tied["measurements"]["asr"].clone();
                measurement["origin"] = "Vendors-B".into();
                tied["measurements"]["vendor-qa"] = measurement;
                app.install_speaker_catalog(
                    serde_json::from_value(replacement).unwrap(),
                    false,
                    cx,
                );
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("statistics-nearby-search").is_some());
        assert!(cx.debug_bounds("statistics-result-1").is_none());
        click(&mut cx, "statistics-result-0");
        window
            .update(&mut cx, |app, window, _| {
                assert_eq!(app.page, Page::GraphGallery);
                assert_eq!(app.selected_speaker.as_deref(), Some("C Tied"));
                assert_eq!(app.selected_version.as_deref(), Some("vendor-qa"));
                if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
                    let tree = window
                        .debug_a11y_tree_json()
                        .expect("enabled accessibility tree");
                    assert!(tree.contains("C Tied"), "{tree}");
                    assert!(tree.contains("Vendor · QA"), "{tree}");
                }
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("statistics-all-speakers").is_some());
        click(&mut cx, "statistics-all-speakers");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.analysis.results.query, "pair a");
            })
            .unwrap();
        assert!(cx.debug_bounds("statistics-result-1").is_none());
        click(&mut cx, "statistics-chart-view");
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        assert!(read_view(&mut cx).zoomed());
        assert!(cx.debug_bounds("statistics-nearby").unwrap().bottom() <= px(360.0));
    }
}
