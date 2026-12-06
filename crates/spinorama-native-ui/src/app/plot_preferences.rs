use super::{SpinoramaApp, navigation::Page};
use crate::catalog::MeasurementRef;
use crate::preferences::{GraphPin, PlotFamily, PlotOverrides, Preferences};
use crate::types::{
    Colormap, ContourScaleLength, ContourScaleThickness, GRAPH_CATALOG, GraphDisplayOptions,
    GraphPalette, GraphRenderer, LegendLabels, LegendPosition, PairedArrangement, PlotLineWidth,
    PlotSection, PlotTextSize, SmoothOption, SplRangeOption, graph_for_measurement,
};

fn alternate_graph_options(base: GraphDisplayOptions) -> GraphDisplayOptions {
    fn other<T: Copy + PartialEq>(current: T, a: T, b: T) -> T {
        if current == a { b } else { a }
    }
    GraphDisplayOptions {
        trend: !base.trend,
        zones: !base.zones,
        annotations: !base.annotations,
        grid: !base.grid,
        legend: !base.legend,
        legend_position: other(
            base.legend_position,
            LegendPosition::Auto,
            LegendPosition::Bottom,
        ),
        legend_labels: other(base.legend_labels, LegendLabels::Auto, LegendLabels::Full),
        paired_arrangement: other(
            base.paired_arrangement,
            PairedArrangement::Auto,
            PairedArrangement::Stacked,
        ),
        colorbar: !base.colorbar,
        contour_scale_length: other(
            base.contour_scale_length,
            ContourScaleLength::ALL[0],
            ContourScaleLength::ALL[1],
        ),
        contour_scale_thickness: other(
            base.contour_scale_thickness,
            ContourScaleThickness::ALL[0],
            ContourScaleThickness::ALL[1],
        ),
        phase: !base.phase,
        phase_wrap: !base.phase_wrap,
        phase_remove_delay: !base.phase_remove_delay,
        group_delay: !base.group_delay,
        markers: !base.markers,
        smooth: other(base.smooth, SmoothOption::None, SmoothOption::Oct6),
        spl_range: other(base.spl_range, SplRangeOption::Auto, SplRangeOption::Db40),
        palette: other(base.palette, GraphPalette::Default, GraphPalette::Klippel),
        text_size: other(base.text_size, PlotTextSize::Standard, PlotTextSize::Large),
        line_width: other(
            base.line_width,
            PlotLineWidth::Standard,
            PlotLineWidth::Thick,
        ),
        contour_palette: other(base.contour_palette, Colormap::Spinorama, Colormap::Viridis),
        contour_bands: !base.contour_bands,
    }
}
use gpui::prelude::*;
use gpui::{Context, Div, div};
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant};

#[derive(Clone, Copy, PartialEq)]
enum GraphAction {
    Compare,
    Export,
    Gallery,
    Pin,
    Inspect,
    ChartNotes,
}

impl SpinoramaApp {
    /// Graph title: `measurement - speaker - origin [- license]` (omitting unknown license).
    pub(super) fn speaker_graph_title(&self, measurement: &str) -> String {
        if let Some(override_title) = &self.title_override {
            return override_title.clone();
        }
        let speaker = self.selected_speaker.as_deref().unwrap_or("Unknown");
        let mut parts = vec![measurement.to_owned(), speaker.to_owned()];
        if let Some(catalog) = self.browse_catalog()
            && let Some(selected) = self.current_catalog_measurement(catalog)
        {
            let origin = selected
                .origin
                .strip_prefix("Vendors-")
                .unwrap_or(&selected.origin);
            if !origin.is_empty() {
                parts.push(origin.to_owned());
            }
            if let Some(details) =
                catalog.measurement_summary(&selected.speaker, Some(&selected.version))
                && let Some(license) = details.license()
            {
                let license = license.trim();
                if !license.is_empty() && !license.eq_ignore_ascii_case("unknown") {
                    parts.push(license.to_owned());
                }
            }
        }
        parts.join(" - ")
    }

    /// Active measurement `(source, license)` for plot footers and data exports.
    pub(super) fn current_attribution(&self) -> (Option<String>, String) {
        const DEFAULT_LICENSE: &str = "CC BY-NC-SA 4.0";
        if self.page == Page::HeadphoneDetail {
            return match self.headphones.active_attribution() {
                Some((origin, license)) => {
                    let license = license
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                        .unwrap_or(DEFAULT_LICENSE)
                        .to_owned();
                    (Some(origin), license)
                }
                None => (None, DEFAULT_LICENSE.to_owned()),
            };
        }
        if let Some(catalog) = self.browse_catalog()
            && let Some(selected) = self.current_catalog_measurement(catalog)
        {
            let origin = crate::catalog::origin_label(&selected.origin, &selected.version, false);
            let license = catalog
                .measurement_summary(&selected.speaker, Some(&selected.version))
                .and_then(|d| d.license())
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                .unwrap_or(DEFAULT_LICENSE);
            return (Some(origin.to_owned()), license.to_owned());
        }
        (None, DEFAULT_LICENSE.to_owned())
    }

    /// Compact attribution footer rendered below interactive plots.
    pub(super) fn plot_attribution_footer(&self, cx: &gpui::App) -> Div {
        let (source, license) = self.current_attribution();
        let text = match source {
            Some(origin) if !origin.is_empty() => {
                format!("Data: spinorama.org · {origin} · {license}")
            }
            _ => format!("Data: spinorama.org · {license}"),
        };
        div()
            .w_full()
            .px_2()
            .py(gpui::px(2.0))
            .text_xs()
            .text_color(cx.theme().text_muted)
            .child(text)
    }

    /// Unified graph actions dropdown (Compare, Export, Gallery, Pin, Inspect, Chart notes)
    /// placed on the right side of the graph title row.
    pub(super) fn speaker_graph_actions_dropdown(
        &self,
        has_notes: bool,
        showing_notes: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let pin = self
            .speaker_graph_index()
            .map(|index| GraphPin::new(&GRAPH_CATALOG[index]));
        let pinned = pin
            .as_ref()
            .is_some_and(|name| self.local_state.values().pinned_graphs.contains(name));
        let mut actions = vec![(
            GraphAction::Compare,
            self.tr(crate::strings::Text::CompareThisMeasurement).into(),
        )];
        if self.has_curve_data() {
            actions.push((GraphAction::Export, "Export".into()));
        }
        if self.selected_published_plot().is_some() {
            actions.push((GraphAction::Gallery, "Graph gallery".into()));
        }
        if pin.is_some() {
            actions.push((
                GraphAction::Pin,
                if pinned { "Unpin graph" } else { "Pin graph" }.into(),
            ));
        }
        if !showing_notes && self.inspection_available() {
            let label = if self.active_frequency_cursor().is_some() {
                "Close inspection"
            } else {
                "Inspect"
            };
            actions.push((GraphAction::Inspect, label.into()));
        }
        if has_notes {
            let label = if showing_notes {
                "Show plot"
            } else {
                "Chart notes"
            };
            actions.push((GraphAction::ChartNotes, label.into()));
        }
        self.choice_picker(
            "speaker-graph-actions",
            None,
            None,
            actions,
            cx,
            move |app, action, _, cx| match action {
                GraphAction::Compare => app.compare_current_speaker(cx),
                GraphAction::Export => app.data_export_open = !app.data_export_open,
                GraphAction::Gallery => app.open_gallery(cx),
                GraphAction::Pin => {
                    if let Some(pin) = &pin {
                        app.change_graph_pins(
                            |p| toggle_pin(&mut p.pinned_graphs, pin.clone()),
                            cx,
                        );
                    }
                }
                GraphAction::Inspect => {
                    if app.active_frequency_cursor().is_some() {
                        app.active_inspection_mut().reset();
                    } else {
                        app.select_frequency(0.5);
                    }
                }
                GraphAction::ChartNotes => {
                    app.active_inspection_mut().set_notes_open(!showing_notes);
                }
            },
        )
        .placeholder("Actions")
        .aria_label("Graph actions")
        .width(120.)
        .size(gpui_ui_kit::SelectSize::Sm)
        .into_any_element()
    }

    pub(super) fn plot_defaults(&self, family: PlotFamily) -> GraphDisplayOptions {
        self.local_state
            .values()
            .plot_families
            .get(&family)
            .copied()
            .unwrap_or_default()
            .apply(self.graph_options)
    }

    pub(super) fn graph_defaults(&self, measurement: &str) -> GraphDisplayOptions {
        self.plot_defaults(Self::graph_plot_family(measurement))
    }

    pub(super) fn graph_plot_family(measurement: &str) -> PlotFamily {
        crate::types::graph_for_name(measurement)
            .map_or(PlotFamily::Frequency, PlotFamily::for_graph)
    }

    pub(super) fn speaker_plot_family(&self) -> PlotFamily {
        if self.is_generic_section() {
            return PlotFamily::for_graph(self.current_graph());
        }
        match self.current_section {
            PlotSection::CEA2034 => PlotFamily::Spinorama,
            PlotSection::HorizontalSPL | PlotSection::VerticalSPL => PlotFamily::AngleSpl,
            PlotSection::Contour
            | PlotSection::PolarContour
            | PlotSection::Surface3D
            | PlotSection::SurfaceSphere => PlotFamily::Contour,
            PlotSection::PolarDirectivity | PlotSection::PolarChart => PlotFamily::Polar,
            PlotSection::FrequencyChart => PlotFamily::Frequency,
            PlotSection::BarChart => PlotFamily::Summary,
        }
    }

    pub(super) fn speaker_display(&self) -> GraphDisplayOptions {
        if self.chart_only {
            return self.graph_options;
        }
        self.view_display
            .apply(self.plot_defaults(self.speaker_plot_family()))
    }

    pub(super) fn set_view_display(&mut self, options: GraphDisplayOptions) {
        self.view_display =
            PlotOverrides::between(self.plot_defaults(self.speaker_plot_family()), options);
    }

    pub(super) fn update_plot_preferences(
        &mut self,
        update: impl FnOnce(&mut Preferences) -> Result<(), String>,
    ) {
        self.apply_plot_preferences(false, update);
    }

    pub(super) fn reset_plot_preferences(
        &mut self,
        update: impl FnOnce(&mut Preferences) -> Result<(), String>,
    ) {
        self.apply_plot_preferences(true, update);
    }

    fn apply_plot_preferences(
        &mut self,
        recover_corrupt: bool,
        update: impl FnOnce(&mut Preferences) -> Result<(), String>,
    ) {
        let similar_graph = self.similar.graph;
        let speaker_family = self.speaker_plot_family();
        let speaker_defaults_before = self.plot_defaults(speaker_family);
        let compare_defaults_before = self.comparison_defaults(self.compare.graph);
        let headphone_defaults_before = self.plot_defaults(PlotFamily::Headphone);
        let summary_defaults_before = self.plot_defaults(PlotFamily::Summary);
        let compare_before = self.comparison_options().without_paired_arrangement();
        let similar_before = self
            .graph_defaults(similar_graph)
            .without_paired_arrangement();
        self.settings.notice = if recover_corrupt {
            self.local_state.update_or_recover_corrupt(update).err()
        } else {
            self.local_state.update(update).err()
        };
        if self.settings.notice.is_none() {
            if let Some(options) = self.local_state.values().graph_options {
                self.graph_options = options;
            }
            // Clear any per-view overrides on fields whose default just changed
            // so customizing a graph in Settings always takes visible effect.
            self.view_display.clear_matching(PlotOverrides::between(
                speaker_defaults_before,
                self.plot_defaults(speaker_family),
            ));
            let compare_changed = PlotOverrides::between(
                compare_defaults_before,
                self.comparison_defaults(self.compare.graph),
            );
            self.compare.display.clear_matching(compare_changed);
            for side in &mut self.compare.side_display {
                side.clear_matching(compare_changed);
            }
            self.compare.invalidate_prepared();
            self.contour_geometry_cache.borrow_mut().take();
            self.headphones.display.clear_matching(PlotOverrides::between(
                headphone_defaults_before,
                self.plot_defaults(PlotFamily::Headphone),
            ));
            self.analysis.display.clear_matching(PlotOverrides::between(
                summary_defaults_before,
                self.plot_defaults(PlotFamily::Summary),
            ));
            self.cea_annotation_cache.borrow_mut().take();
            self.gallery.invalidate_display();
            if compare_before != self.comparison_options().without_paired_arrangement() {
                self.invalidate_comparison_display();
            }
            if similar_before
                != self
                    .graph_defaults(similar_graph)
                    .without_paired_arrangement()
            {
                self.similar.invalidate_default_display();
            }
        }
    }

    pub(super) fn edit_plot_defaults(
        &mut self,
        family: Option<PlotFamily>,
        mut edit: impl FnMut(&mut GraphDisplayOptions),
    ) {
        let fallback = self.graph_options;
        self.update_plot_preferences(move |preferences| {
            let base = preferences.graph_options.unwrap_or(fallback);
            if let Some(family) = family {
                let mut options = preferences
                    .plot_families
                    .get(&family)
                    .copied()
                    .unwrap_or_default()
                    .apply(base);
                edit(&mut options);
                let overrides = PlotOverrides::between(base, options);
                if overrides.is_empty() {
                    preferences.plot_families.remove(&family);
                } else {
                    preferences.plot_families.insert(family, overrides);
                }
            } else {
                let mut options = base;
                edit(&mut options);
                // Probe with inverted values so even assigning the same value as `base`
                // (e.g. setting Grid=true under "All charts" when a family overrode Grid=false)
                // still clears conflicting per-family overrides for that field.
                let probe_before = alternate_graph_options(base);
                let mut probe_after = probe_before;
                edit(&mut probe_after);
                let changed = PlotOverrides::between(base, options)
                    .union(PlotOverrides::between(probe_before, probe_after));
                preferences.graph_options = Some(options);
                if !changed.is_empty() {
                    preferences.plot_families.retain(|_, overrides| {
                        overrides.clear_matching(changed);
                        !overrides.is_empty()
                    });
                }
            }
            Ok(())
        });
    }

    pub(super) fn speaker_graph_index(&self) -> Option<usize> {
        if self.is_generic_section() {
            return GRAPH_CATALOG
                .get(self.selected_graph_index)
                .map(|_| self.selected_graph_index);
        }
        let renderer = match self.current_section {
            PlotSection::CEA2034 => GraphRenderer::Cea2034,
            PlotSection::HorizontalSPL | PlotSection::VerticalSPL => GraphRenderer::Directivity,
            PlotSection::Contour => GraphRenderer::Contour,
            PlotSection::Surface3D => GraphRenderer::Surface3d,
            PlotSection::SurfaceSphere => GraphRenderer::Sphere,
            _ => return None,
        };
        let measurement = self.picture_measurement();
        GRAPH_CATALOG
            .iter()
            .position(|graph| graph.measurement == measurement && graph.renderer == renderer)
    }

    pub(super) fn show_speaker_graph(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected_graph_index != index || self.page != super::navigation::Page::Speaker {
            self.record_history();
        }
        if self.select_speaker_graph(index) {
            self.load_speaker_data(cx);
        }
        cx.notify();
    }

    pub(super) fn select_speaker_graph(&mut self, index: usize) -> bool {
        self.graph_dropdown_open = false;
        let graph = &GRAPH_CATALOG[index];
        if self.reuse_contour_graph(graph) || self.speaker_graph_index() == Some(index) {
            return false;
        }
        self.generic_load_task = None;
        self.selected_graph_index = index;
        self.current_section = match graph.measurement {
            "CEA2034" => PlotSection::CEA2034,
            "SPL Horizontal" => PlotSection::HorizontalSPL,
            "SPL Vertical" => PlotSection::VerticalSPL,
            _ => PlotSection::FrequencyChart,
        };
        self.reset_speaker_graph_view();
        true
    }

    pub(super) fn reset_speaker_graph_view(&mut self) {
        self.subplot_choice = 0;
        self.subplot_expanded = false;
        self.view_display = PlotOverrides::default();
        self.graph_dropdown_open = false;
        self.contour_inspection = Default::default();
        self.surface_fit = Default::default();
        self.sphere_fit = Default::default();
        self.camera_controls_open = false;
        self.orbit_touches = Default::default();
        self.close_display_panel();
        self.reset_plot_controls();
        self.reset_plot_view();
        self.hidden_generic_traces.clear();
        self.contour_geometry_cache.borrow_mut().take();
        self.surface_data_revision = u64::MAX;
    }

    pub(super) fn is_native_speaker_detail(&self) -> bool {
        !self.chart_only
            && !cfg!(target_family = "wasm")
            && self.page == Page::Speaker
            && self.selected_version.is_some()
    }

    pub(super) fn has_full_plot_picker(&self) -> bool {
        self.page == Page::Speaker
            && !self.chart_only
            && !cfg!(target_family = "wasm")
            && self.selected_version.is_some()
    }

    pub(super) fn ordered_speaker_graphs(&self) -> Vec<usize> {
        let mut order: Vec<_> = self
            .local_state
            .values()
            .pinned_graphs
            .iter()
            .filter_map(GraphPin::index)
            .collect();
        for (index, graph) in GRAPH_CATALOG.iter().enumerate() {
            if PlotFamily::for_graph(graph) != PlotFamily::Headphone && !order.contains(&index) {
                order.push(index);
            }
        }
        order
    }

    pub(super) fn speaker_image_graphs(&self, measurement: &MeasurementRef) -> Vec<usize> {
        let images = self
            .browse_catalog()
            .and_then(|catalog| catalog.plot_images(measurement));
        let mut order = self.ordered_speaker_graphs();
        if let Some(images) = images {
            order.retain(|&index| {
                images
                    .iter()
                    .any(|name| name == GRAPH_CATALOG[index].picture_measurement())
            });
        }
        order
    }

    pub(super) fn speaker_graph_choices(&self) -> Vec<usize> {
        let Some(measurement) = self
            .selected_published_plot()
            .filter(|_| self.pictures_only())
        else {
            return self.ordered_speaker_graphs();
        };
        let mut order = self.speaker_image_graphs(&measurement);
        if let Some(current) = self.speaker_graph_index()
            && !order.contains(&current)
        {
            order.insert(0, current);
        }
        order
    }

    pub(super) fn prefer_published_speaker_graph(&mut self, cx: &mut Context<Self>) {
        if let Some(measurement) = self
            .selected_published_plot()
            .filter(|_| self.pictures_only())
        {
            let order = self.speaker_image_graphs(&measurement);
            if let Some(&first) = order.first()
                && self
                    .speaker_graph_index()
                    .is_none_or(|current| !order.contains(&current))
            {
                self.show_speaker_graph(first, cx);
            }
        }
    }

    pub(super) fn render_speaker_graphs(&mut self, cx: &mut Context<Self>) -> Div {
        let current = self.speaker_graph_index();
        let available = self.speaker_graph_choices();
        let quick_links: Vec<_> = self
            .local_state
            .values()
            .pinned_graphs
            .iter()
            .filter_map(GraphPin::index)
            .filter(|index| available.contains(index))
            .map(|index| {
                let label = GRAPH_CATALOG[index].label;
                let selected = current == Some(index);
                Self::plot_control_action(
                    format!("pinned-graph-{label}"),
                    Button::new(("pinned-graph", index), label)
                        .variant(ButtonVariant::Secondary)
                        .selected(selected),
                    label,
                    cx,
                    move |app, _, cx| app.show_speaker_graph(index, cx),
                )
                .aria_selected(selected)
            })
            .collect();
        let show_export = self.has_curve_data() && self.data_export_open;
        let show_picker = !self.has_full_plot_picker();
        let show_fallback_actions = self.pictures_only();
        let has_content = !quick_links.is_empty()
            || show_export
            || show_picker
            || show_fallback_actions
            || self.settings.notice.is_some();
        if !has_content {
            return div();
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pb_2()
            .when(!quick_links.is_empty(), |el| {
                el.child(div().flex().flex_wrap().gap_2().children(quick_links))
            })
            .when(show_export || show_picker || show_fallback_actions, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .when(show_fallback_actions, |el| {
                            el.child(self.speaker_graph_actions_dropdown(false, false, cx))
                        })
                        .when(show_export, |el| el.child(self.data_export_controls(cx)))
                        .when(show_picker, |el| el.child(self.render_graph_dropdown(cx))),
                )
            })
            .when_some(self.settings.notice.clone(), |el, notice| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().text_secondary)
                        .child(notice),
                )
            })
    }

    pub(super) fn change_graph_pins(
        &mut self,
        update: impl FnOnce(&mut Preferences),
        cx: &mut Context<Self>,
    ) {
        self.settings.notice = self
            .local_state
            .update(|preferences| {
                update(preferences);
                Ok(())
            })
            .err();
        cx.notify();
    }
}

pub(super) fn toggle_pin<T: PartialEq>(pins: &mut Vec<T>, pin: T) {
    if pins.contains(&pin) {
        pins.retain(|old| old != &pin);
    } else {
        pins.push(pin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::LocalState;
    use crate::types::{LegendPosition, LoadState, PlotLineWidth, SmoothOption};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
    use gpui_ui_kit::theme::ThemeState;

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"))
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn phone_graph_search_keeps_the_exact_measurement(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.current_section = PlotSection::CEA2034;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut phone = VisualTestContext::from_window(window.into(), cx);
        phone.run_until_parked();
        click(&mut phone, "open-graph-search");
        click(&mut phone, "graph-search-input");
        phone.simulate_input("Group Delay");
        phone.run_until_parked();
        click(&mut phone, "graph-search-result-0");
        window
            .update(&mut phone, |app, _, _| {
                assert!(app.graph_search.is_none());
                assert_eq!(app.selected_version.as_deref(), Some("asr"));
                assert_eq!(app.picture_measurement(), "Group Delay");
            })
            .unwrap();
    }

    #[gpui::test]
    async fn legend_placement_follows_the_view_width_and_saved_family(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            let payload =
                serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                    .unwrap();
            app.page = Page::Speaker;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.data_load_state = LoadState::Loaded;
            app.cea2034_curves =
                crate::api::extract_cea2034_curves_original(&payload, "CEA2034").unwrap();
            app.cea_plot = Some(crate::api::parse_plot(&payload).unwrap());
            let mut display = app.speaker_display();
            display.legend_labels = crate::types::LegendLabels::Published;
            display.legend_position = LegendPosition::Bottom;
            app.set_view_display(display);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        let bounds = |cx: &mut VisualTestContext| {
            (
                cx.debug_bounds("freq-spl-chart").unwrap(),
                cx.debug_bounds("cea-legend-On Axis").unwrap(),
            )
        };
        let (plot, legend) = bounds(&mut cx);
        assert!(plot.bottom() <= legend.top());
        click(&mut cx, "phone-display");
        click(&mut cx, "opt-legend-labels-trigger");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert!(bounds(&mut cx).1.size.width < legend.size.width);
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Hide On Axis"), "{tree}");
        }
        click(&mut cx, "opt-legend-trigger");
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        click(&mut cx, "save-family-display");

        click(&mut cx, "cea-legend-On Axis");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.hidden_cea2034_curves.contains("On Axis"))
            })
            .unwrap();
        click(&mut cx, "cea-legend-On Axis");

        let (phone_plot, legend) = bounds(&mut cx);
        assert!(legend.bottom() <= phone_plot.top());
        assert_eq!(plot.size.width, phone_plot.size.width);

        cx.simulate_window_resize(window.into(), size(px(1284.0), px(850.0)));
        cx.run_until_parked();
        let (wide_plot, legend) = bounds(&mut cx);
        assert!(legend.right() <= wide_plot.left());
        assert!(wide_plot.size.width > phone_plot.size.width);

        {
            // The Legend select sits beyond the scrollable option
            // bar's right edge; scroll it into view like a user.
            let bar = cx.debug_bounds("opt-grid-toggle").unwrap();
            cx.simulate_event(gpui::ScrollWheelEvent {
                position: bar.center(),
                delta: gpui::ScrollDelta::Pixels(point(px(-400.0), px(0.0))),
                ..Default::default()
            });
            cx.run_until_parked();
            click(&mut cx, "opt-legend-trigger");
            cx.simulate_keystrokes("down down down enter");
            cx.run_until_parked();
        }
        assert!(cx.debug_bounds("cea-legend-On Axis").is_none());
        assert!(cx.debug_bounds("freq-spl-chart").unwrap().size.width > wide_plot.size.width);
        click(&mut cx, "speaker-curves");
        click(&mut cx, "plot-curve-0");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.hidden_cea2034_curves.contains("On Axis"));
                assert!(!app.hidden_cea2034_curves.contains("Listening Window"));
            })
            .unwrap();
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        cx.run_until_parked();
        let panel = cx.debug_bounds("plot-curves-screen").unwrap();
        assert!(
            panel.right() <= px(320.0) && panel.bottom() <= px(640.0),
            "{panel:?}"
        );
        let row = cx.debug_bounds("plot-curve-0").unwrap();
        assert!(row.size.height >= px(44.0));
        assert!(cx.debug_bounds("freq-spl-chart").is_none());
        if let Some(tree) = window
            .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
            .unwrap()
        {
            assert!(tree.contains("Show On Axis"), "{tree}");
            assert!(!tree.contains("Inspect frequency"), "{tree}");
        }
        click(&mut cx, "plot-curve-0");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.hidden_cea2034_curves.is_empty())
            })
            .unwrap();
        click(&mut cx, "display-curves");
        assert!(cx.debug_bounds("opt-legend-trigger").is_some());
        cx.simulate_window_resize(window.into(), size(px(1100.0), px(850.0)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("speaker-display-panel").is_none());
        click(&mut cx, "opt-reset");
        let (plot, legend) = bounds(&mut cx);
        assert!(legend.right() <= plot.left());

        let saved = LocalState::open(Some(directory.path()));
        let defaults = saved.values().plot_families[&PlotFamily::Spinorama]
            .apply(GraphDisplayOptions::default());
        assert_eq!(defaults.legend_position, LegendPosition::Left,);
        assert_eq!(defaults.legend_labels, crate::types::LegendLabels::Short);
    }

    #[gpui::test]
    async fn speaker_directivity_lists_angles_for_the_active_plane(cx: &mut TestAppContext) {
        use crate::api::{Curve, DirectivityCurve, DirectivityData};

        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.current_section = PlotSection::HorizontalSPL;
            let frequencies = ndarray::arr1(&[20.0, 1_000.0, 20_000.0]);
            let levels = ndarray::arr1(&[67.0, 70.0, 68.0]);
            let curve = |angle| DirectivityCurve {
                angle,
                freq: frequencies.clone(),
                spl: levels.clone(),
            };
            app.directivity_data = Some(DirectivityData {
                horizontal: (-18..=18)
                    .filter(|&step| step != 0)
                    .map(|step| curve(f64::from(step * 5)))
                    .collect(),
                vertical: vec![curve(15.0)],
            });
            app.cea2034_curves.insert(
                "On Axis".into(),
                Curve {
                    freq: frequencies,
                    spl: levels,
                },
            );
            app.set_view_display(GraphDisplayOptions {
                legend: false,
                ..app.speaker_display()
            });
            app
        });
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "phone-display");
        click(&mut cx, "display-curves");
        let panel = cx.debug_bounds("plot-curves-screen").unwrap();
        let list = cx.debug_bounds("plot-curve-list").unwrap();
        assert!(list.bottom() <= panel.bottom() && panel.bottom() <= px(360.0));
        click(&mut cx, "plot-curve-0");
        click(&mut cx, "plot-curve-2");
        let first = cx.debug_bounds("plot-curve-0").unwrap();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: list.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-164.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-curve-0").unwrap().top() < first.top());
        window
            .update(&mut cx, |app, _, cx| {
                assert!(app.hidden_directivity_curves.contains("horizontal:0.000"));
                assert!(app.hidden_directivity_curves.contains("horizontal:-5.000"));
                assert!(!app.hidden_directivity_curves.contains("horizontal:5.000"));
                app.current_section = PlotSection::VerticalSPL;
                app.reset_speaker_graph_view();
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("plot-curve-list").is_none());
        click(&mut cx, "phone-display");
        click(&mut cx, "display-curves");
        click(&mut cx, "plot-curve-0");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.hidden_directivity_curves.contains("vertical:0.000"));
                assert!(!app.hidden_directivity_curves.contains("vertical:15.000"));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn phone_display_changes_are_local_until_saved_to_the_family(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Speaker;
            app.selected_speaker = Some("A Pair".into());
            app.selected_version = Some("reference".into());
            app.data_load_state = LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        assert!(cx.debug_bounds("opt-grid-toggle").is_none());
        assert!(cx.debug_bounds("opt-reset").is_none());
        assert!(cx.debug_bounds("speaker-graph-picker-trigger").is_some());
        click(&mut cx, "phone-display");
        click(&mut cx, "opt-grid-toggle");
        window
            .update(&mut cx, |app, _, _| {
                assert!(!app.speaker_display().grid);
                assert!(app.plot_defaults(PlotFamily::Spinorama).grid);
                assert!(app.plot_defaults(PlotFamily::Frequency).grid);
            })
            .unwrap();
        click(&mut cx, "opt-reset");
        window
            .update(&mut cx, |app, _, _| assert!(app.speaker_display().grid))
            .unwrap();
        click(&mut cx, "opt-grid-toggle");
        click(&mut cx, "opt-smooth-trigger");
        cx.simulate_keystrokes("down down down enter");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.speaker_display().smooth, SmoothOption::Oct6);
            })
            .unwrap();
        click(&mut cx, "save-family-display");
        let saved = LocalState::open(Some(directory.path()));
        assert!(
            !saved.values().plot_families[&PlotFamily::Spinorama]
                .apply(GraphDisplayOptions::default())
                .grid
        );

        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        let picker = cx.debug_bounds("speaker-graph-picker-trigger").unwrap();
        let display = cx.debug_bounds("phone-display").unwrap();
        assert!(picker.right() <= display.left());
        assert!(cx.debug_bounds("opt-grid-toggle").is_none());
        click(&mut cx, "phone-display");
        assert!(cx.debug_bounds("opt-reset").is_some());

        let relaunched = cx.add_window(|_, cx| {
            SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx)
        });
        relaunched
            .update(&mut cx, |app, _, _| {
                app.edit_plot_defaults(None, |options| options.line_width = PlotLineWidth::Thick);
                assert!(!app.speaker_display().grid);
                assert_eq!(app.speaker_display().line_width, PlotLineWidth::Thick);
                assert_eq!(app.speaker_display().smooth, SmoothOption::Oct6);
                let other = app.plot_defaults(PlotFamily::Frequency);
                assert!(other.grid);
                assert_eq!(other.line_width, PlotLineWidth::Thick);
                assert_eq!(other.smooth, SmoothOption::None);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn polar_frequency_checkboxes_toggle_frequencies(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.current_section = PlotSection::PolarDirectivity;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app
        });
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        click(&mut cx, "phone-display");
        // 200 Hz checkbox (index 1) joins the default selection.
        click(&mut cx, "opt-frequencies-1");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(
                    app.polar_selected_frequencies,
                    [100.0, 200.0, 1000.0, 10000.0]
                );
            })
            .unwrap();
        // Toggling it again removes it; checkboxes stay visible.
        click(&mut cx, "opt-frequencies-1");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.polar_selected_frequencies, [100.0, 1000.0, 10000.0]);
            })
            .unwrap();
        assert!(cx.debug_bounds("opt-frequencies-1").is_some());
    }

    #[gpui::test]
    async fn speaker_graph_picker_and_display_fit_the_mobile_toolbar(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::new());
        for design in [
            gpui_design::DesignSystem::apple_hig(),
            gpui_design::DesignSystem::material3(),
        ] {
            let language = design.language;
            cx.set_global(gpui_design::DesignSystemState::with_system(design));
            let window = cx.add_window(|_, cx| {
                let mut app = SpinoramaApp::new_offline(cx);
                app.page = Page::Speaker;
                app.selected_speaker = Some("KEF R3".into());
                app.selected_version = Some("asr".into());
                app.data_load_state = LoadState::Loaded;
                app
            });
            let mut view = VisualTestContext::from_window(window.into(), cx);
            for (width, height) in [(320.0, 640.0), (390.0, 844.0), (780.0, 360.0)] {
                view.simulate_window_resize(window.into(), size(px(width), px(height)));
                view.run_until_parked();
                let slot = view.debug_bounds("layout-options-slot").unwrap();
                let picker = view.debug_bounds("speaker-graph-picker-trigger").unwrap();
                let display = view.debug_bounds("phone-display").unwrap();
                assert!(picker.right() <= display.left(), "{picker:?}, {display:?}");
                for control in [picker, display] {
                    assert!(
                        control.left() >= slot.left()
                            && control.right() <= slot.right()
                            && control.top() >= slot.top()
                            && control.bottom() <= slot.bottom(),
                        "{language:?} at {width} × {height}: {control:?} extends beyond {slot:?}"
                    );
                }
                click(&mut view, "phone-display");
                assert!(view.debug_bounds("opt-grid-toggle").is_some());
                click(&mut view, "phone-display");
                assert!(view.debug_bounds("opt-grid-toggle").is_none());
            }
        }
    }

    #[gpui::test]
    async fn full_screen_picker_switches_graphs_and_keeps_the_gallery_return(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.open_catalog_speaker("A Pair", cx);
            app.open_gallery(cx);
            app.open_full_plot();
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        let initial = window
            .update(&mut cx, |app, _, _| {
                assert!(app.pictures_only());
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.current_section, PlotSection::CEA2034);
                app.selected_published_plot().unwrap()
            })
            .unwrap();
        let picker = "speaker-graph-picker-trigger";
        click(&mut cx, picker);
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("speaker-graph-picker-option-2").is_none());
        click(&mut cx, "open-root-menu");
        click(&mut cx, "copy-speaker-link");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.selected_published_plot(), Some(initial.clone()));
                assert_eq!(app.current_section, PlotSection::FrequencyChart);
                assert_eq!(app.picture_measurement(), "On Axis");
                assert_eq!(
                    app.links.copied.as_deref(),
                    Some(crate::links::speaker_url(&initial, app.speaker_graph_index()).as_str()),
                );
            })
            .unwrap();

        click(&mut cx, picker);
        cx.simulate_keystrokes("up up enter");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.selected_published_plot(), Some(initial.clone()));
                assert_eq!(app.current_section, PlotSection::CEA2034);
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "navigation-back");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, Page::GraphGallery)
            })
            .unwrap();
    }

    #[gpui::test]
    async fn phone_keyless_graph_picker_pins_reorder_and_reopen_the_exact_graph(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let speaker = |cx: &mut Context<SpinoramaApp>| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.open_catalog_speaker("A Pair", cx);
            app
        };
        let window = cx.add_window(|_, cx| speaker(cx));
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let axis = GRAPH_CATALOG
            .iter()
            .position(|graph| graph.measurement == "On Axis")
            .unwrap();
        click(&mut cx, "gallery-graph-0");
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        click(&mut cx, "speaker-graph-select");
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.picture_measurement(), "On Axis");
                assert!(app.pictures_only());
                assert_eq!(app.ordered_speaker_graphs()[..2], [0, axis]);
                app.page = Page::Settings;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        click(&mut cx, "settings-pins");
        click(&mut cx, "pin-Move up-On Axis");

        let reopened = cx.add_window(|_, cx| speaker(cx));
        cx.simulate_window_resize(reopened.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(reopened.into(), &cx);
        click(&mut cx, "gallery-graph-0");
        let axis_pin = "pinned-graph-On Axis";
        assert!(
            cx.debug_bounds(axis_pin).unwrap().origin.x
                < cx.debug_bounds("pinned-graph-CEA2034 (Spinorama)")
                    .unwrap()
                    .origin
                    .x
        );
        click(&mut cx, axis_pin);
        reopened
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.ordered_speaker_graphs()[..2], [axis, 0]);
                assert_eq!(app.picture_measurement(), "On Axis");
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair"));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn editing_all_charts_clears_conflicting_family_and_view_overrides(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Speaker;
            app.selected_speaker = Some("A Pair".into());
            app.selected_version = Some("reference".into());
            app
        });
        window
            .update(cx, |app, _, _| {
                // Simulate a saved family override (e.g. from "Save as default") plus a local view override.
                app.edit_plot_defaults(Some(PlotFamily::Spinorama), |o| {
                    o.grid = false;
                    o.smooth = SmoothOption::Oct6;
                });
                let mut local = app.speaker_display();
                local.palette = crate::types::GraphPalette::Klippel;
                app.set_view_display(local);

                // Editing "All charts" for grid & palette must override both the family override
                // and active view override for those fields, while keeping untouched family overrides.
                app.edit_plot_defaults(None, |o| {
                    o.grid = true;
                    o.palette = crate::types::GraphPalette::Vibrant;
                });
                assert!(app.plot_defaults(PlotFamily::Spinorama).grid);
                assert!(app.speaker_display().grid);
                assert_eq!(
                    app.speaker_display().palette,
                    crate::types::GraphPalette::Vibrant
                );
                assert_eq!(
                    app.gallery_graph_options("CEA2034").palette,
                    crate::types::GraphPalette::Vibrant
                );
                assert_eq!(
                    app.plot_defaults(PlotFamily::Spinorama).smooth,
                    SmoothOption::Oct6
                );
            })
            .unwrap();
    }
}
