// One-line graph options bar under the header row, mirroring the
// website's `graph-options` form: toggle chips for the on/off
// options and compact dropdowns for the multi-choice ones, with
// the contents depending on the graph type on screen.

use crate::preferences::{PlotFamily, PlotOverrides};
use crate::types::trace::PhaseControls;
use crate::types::{
    ContourScaleLength, ContourScaleThickness, GraphDisplayOptions, GraphPalette, GraphRenderer,
    LegendLabels, LegendPosition, OptionMenu, OptionMenuKind, PairedArrangement, PlotLineWidth,
    PlotTextSize, SmoothOption, SplRangeOption, menus_for,
};
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, Checkbox, CheckboxSize, Select, SelectSize};

pub(super) fn use_phone_display(width: f32) -> bool {
    width < 500.0
}

pub(super) fn use_compact_phone_display(width: f32, height: f32) -> bool {
    width < 500.0 || height < 500.0
}

/// Standard frequency bands offered by the polar/sphere menus
/// (the in-view polar chips used the same list).
const STANDARD_FREQS: [f64; 9] = [
    100.0, 200.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 10000.0, 16000.0,
];
const STANDARD_FREQ_LABELS: [&str; 9] = ["100", "200", "500", "1k", "2k", "4k", "8k", "10k", "16k"];

const COLORMAPS: [Colormap; 7] = [
    Colormap::Spinorama,
    Colormap::Viridis,
    Colormap::Plasma,
    Colormap::Magma,
    Colormap::Inferno,
    Colormap::Heat,
    Colormap::Coolwarm,
];

// Keep the controls within reach when the plot fills a desktop window.
const DISPLAY_PANEL_WIDTH: f32 = 520.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DisplayTarget {
    Speaker,
    Compare,
    Headphone,
    Statistics,
}

impl DisplayTarget {
    fn panel(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Speaker => None,
            Self::Compare => Some(("compare", "Comparison plot display")),
            Self::Headphone => Some(("headphone", "Headphone plot display")),
            Self::Statistics => Some(("statistics", "Statistics plot display")),
        }
    }
}

impl SpinoramaApp {
    /// Graph family currently on screen, for per-type menus.
    pub(super) fn option_menu_kind_for_graph(graph: &str) -> OptionMenuKind {
        match crate::types::graph_for_name(graph).map(|def| def.renderer) {
            Some(GraphRenderer::PolarChart) => OptionMenuKind::GenericPolar,
            Some(GraphRenderer::BarChart) => OptionMenuKind::GenericBar,
            Some(GraphRenderer::Contour) => OptionMenuKind::Contour,
            Some(GraphRenderer::Surface3d) => OptionMenuKind::Surface,
            Some(GraphRenderer::Sphere) => OptionMenuKind::Globe,
            Some(GraphRenderer::Cea2034) => OptionMenuKind::Cea,
            _ => OptionMenuKind::GenericFreq,
        }
    }

    /// Single-row dynamic graph options bar below the top menu, adapted to `kind`.
    pub(super) fn render_graph_options_row(
        &self,
        kind: OptionMenuKind,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let ds = cx.design();
        let mut menus = menus_for(kind, false);
        if matches!(
            kind,
            OptionMenuKind::Contour | OptionMenuKind::Surface | OptionMenuKind::Globe
        ) && !menus.contains(&OptionMenu::ContourBands)
        {
            menus.insert(1.min(menus.len()), OptionMenu::ContourBands);
        }
        menus.retain(|menu| *menu != OptionMenu::Frequency);
        menus.push(OptionMenu::TextSize);
        let controls = menus
            .into_iter()
            .map(|menu| {
                if menu.is_toggle() {
                    self.render_option_toggle(menu, cx)
                } else {
                    self.render_option_dropdown(menu, cx)
                }
            })
            .collect::<Vec<_>>();
        let save = self.save_display_button(cx);
        let reset = self.reset_display_button(ButtonSize::Sm, cx);
        div()
            .id("graph-options-bar")
            .debug_selector(|| "graph-options-bar".to_string())
            .relative()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(ds.spacing.control_gap))
            .px(px(ds.spacing.card_padding))
            .py(px(ds.spacing.control_padding_y * 0.5))
            .bg(theme.muted)
            .rounded(px(8.))
            .children(controls)
            .child(div().flex_1())
            .children(save)
            .child(reset)
    }

    /// Graph family currently on screen, for per-type menus.
    pub(super) fn option_menu_kind(&self) -> OptionMenuKind {
        if let Some(view) = self.contour_view() {
            return match view {
                contour_views::ContourView::Map => OptionMenuKind::Contour,
                contour_views::ContourView::Polar => OptionMenuKind::ContourCut,
                contour_views::ContourView::Surface => OptionMenuKind::Surface,
                contour_views::ContourView::Globe => OptionMenuKind::Globe,
                contour_views::ContourView::Radiation => OptionMenuKind::Sphere,
            };
        }
        if self.is_generic_section() {
            return match self.current_graph().renderer {
                GraphRenderer::PolarChart => OptionMenuKind::GenericPolar,
                GraphRenderer::BarChart => OptionMenuKind::GenericBar,
                GraphRenderer::Contour => OptionMenuKind::Contour,
                GraphRenderer::Surface3d => OptionMenuKind::Surface,
                GraphRenderer::Sphere => OptionMenuKind::Globe,
                GraphRenderer::Cea2034
                | GraphRenderer::Directivity
                | GraphRenderer::FrequencyChart
                | GraphRenderer::Subplot => OptionMenuKind::GenericFreq,
            };
        }
        match self.current_section {
            PlotSection::CEA2034 => OptionMenuKind::Cea,
            PlotSection::HorizontalSPL | PlotSection::VerticalSPL => OptionMenuKind::DirectivitySpl,
            PlotSection::Contour => OptionMenuKind::Contour,
            PlotSection::PolarContour => OptionMenuKind::PolarContour,
            PlotSection::Surface3D => OptionMenuKind::Surface,
            PlotSection::SurfaceSphere => OptionMenuKind::Sphere,
            PlotSection::PolarDirectivity => OptionMenuKind::PolarDirectivity,
            PlotSection::FrequencyChart => OptionMenuKind::GenericFreq,
            PlotSection::PolarChart => OptionMenuKind::GenericPolar,
            PlotSection::BarChart => OptionMenuKind::GenericBar,
        }
    }

    fn option_choices(&self, menu: OptionMenu) -> Vec<&'static str> {
        match menu {
            OptionMenu::Trend
            | OptionMenu::Zones
            | OptionMenu::Annotations
            | OptionMenu::Grid
            | OptionMenu::Phase
            | OptionMenu::PhaseWrap
            | OptionMenu::PhaseDelay
            | OptionMenu::GroupDelay
            | OptionMenu::Markers
            | OptionMenu::Colorbar
            | OptionMenu::ContourBands
            | OptionMenu::Wireframe
            | OptionMenu::Isolines
            | OptionMenu::SurfaceGrid => vec!["On", "Off"],
            OptionMenu::Legend => LegendPosition::ALL
                .map(LegendPosition::label)
                .into_iter()
                .chain(["Off"])
                .collect(),
            OptionMenu::LegendLabels => LegendLabels::ALL.map(LegendLabels::label).to_vec(),
            OptionMenu::ContourScaleLength => ContourScaleLength::ALL
                .map(ContourScaleLength::label)
                .to_vec(),
            OptionMenu::ContourScaleThickness => ContourScaleThickness::ALL
                .map(ContourScaleThickness::label)
                .to_vec(),
            OptionMenu::PairedArrangement => PairedArrangement::ALL
                .map(PairedArrangement::label)
                .to_vec(),
            OptionMenu::RenderMode => ContourRenderMode::ALL
                .iter()
                .map(ContourRenderMode::label)
                .collect(),
            OptionMenu::Plane => vec!["Horizontal", "Vertical"],
            OptionMenu::Frequencies | OptionMenu::Frequency => STANDARD_FREQ_LABELS.to_vec(),
            OptionMenu::Opacity => vec![
                "10%", "20%", "30%", "40%", "50%", "60%", "70%", "80%", "90%", "100%",
            ],
            OptionMenu::Smooth => SmoothOption::ALL.iter().map(SmoothOption::label).collect(),
            OptionMenu::SplRange => SplRangeOption::ALL
                .iter()
                .map(SplRangeOption::label)
                .collect(),
            OptionMenu::Palette => GraphPalette::ALL.iter().map(GraphPalette::label).collect(),
            OptionMenu::TextSize => vec!["Standard", "Large"],
            OptionMenu::LineWidth => PlotLineWidth::ALL
                .into_iter()
                .map(PlotLineWidth::label)
                .collect(),
            OptionMenu::Colorscale => COLORMAPS.iter().map(Colormap::label).collect(),
        }
    }

    fn option_current_index(&self, menu: OptionMenu) -> usize {
        let options = self.editable_display();
        let on = |flag: bool| usize::from(!flag);
        match menu {
            OptionMenu::Trend => on(options.trend),
            OptionMenu::Zones => on(options.zones),
            OptionMenu::Annotations => on(options.annotations),
            OptionMenu::Grid => on(options.grid),
            OptionMenu::Legend => options
                .visible_legend()
                .and_then(|position| {
                    LegendPosition::ALL
                        .iter()
                        .position(|known| *known == position)
                })
                .unwrap_or(LegendPosition::ALL.len()),
            OptionMenu::LegendLabels => LegendLabels::ALL
                .iter()
                .position(|choice| *choice == options.legend_labels)
                .expect("legend labels are one of ALL"),
            OptionMenu::PairedArrangement => PairedArrangement::ALL
                .iter()
                .position(|choice| *choice == options.paired_arrangement)
                .expect("paired arrangement is one of ALL"),
            OptionMenu::Phase => on(options.phase),
            OptionMenu::PhaseWrap => on(options.phase_wrap),
            OptionMenu::PhaseDelay => on(options.phase_remove_delay),
            OptionMenu::GroupDelay => on(options.group_delay),
            OptionMenu::Markers => on(options.markers),
            OptionMenu::Colorbar => on(options.colorbar),
            OptionMenu::ContourScaleLength => ContourScaleLength::ALL
                .iter()
                .position(|&choice| choice == options.contour_scale_length)
                .unwrap_or(0),
            OptionMenu::ContourScaleThickness => ContourScaleThickness::ALL
                .iter()
                .position(|&choice| choice == options.contour_scale_thickness)
                .unwrap_or(0),
            OptionMenu::ContourBands => on(options.contour_bands),
            OptionMenu::Smooth => SmoothOption::ALL
                .iter()
                .position(|choice| *choice == options.smooth)
                .expect("smooth choice is one of ALL"),
            OptionMenu::SplRange => SplRangeOption::ALL
                .iter()
                .position(|choice| *choice == options.spl_range)
                .expect("spl range choice is one of ALL"),
            OptionMenu::Palette => GraphPalette::ALL
                .iter()
                .position(|choice| *choice == options.palette)
                .expect("palette choice is one of ALL"),
            OptionMenu::TextSize => usize::from(options.text_size == PlotTextSize::Large),
            OptionMenu::LineWidth => PlotLineWidth::ALL
                .iter()
                .position(|choice| *choice == options.line_width)
                .expect("line width is one of ALL"),
            OptionMenu::Colorscale => COLORMAPS
                .iter()
                .position(|choice| *choice == options.contour_palette)
                .expect("colormap is one of COLORMAPS"),
            OptionMenu::RenderMode => ContourRenderMode::ALL
                .iter()
                .position(|choice| *choice == self.contour_mode_spl)
                .expect("render mode is one of ALL"),
            OptionMenu::Plane => usize::from(self.polar_plane == DirectivityPlane::Vertical),
            OptionMenu::Frequencies => 0,
            OptionMenu::Wireframe => on(self.surface_wireframe),
            OptionMenu::Isolines => on(self.surface_isolines),
            OptionMenu::SurfaceGrid => on(self.surface_show_grid),
            OptionMenu::Opacity => {
                let step = (self.surface_opacity * 10.0).round() as i32;
                usize::try_from((step - 1).clamp(0, 9)).expect("opacity step in 0..=9")
            }
            OptionMenu::Frequency => self
                .sphere_current_freq()
                .map(|current| {
                    STANDARD_FREQS
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| {
                            (a.ln() - current.ln())
                                .abs()
                                .total_cmp(&(b.ln() - current.ln()).abs())
                        })
                        .map_or(0, |(i, _)| i)
                })
                .unwrap_or(0),
        }
    }

    fn sphere_current_freq(&self) -> Option<f64> {
        if let Some(frequency) = self.globe_inspection_frequency() {
            return Some(frequency);
        }
        let directivity = self.directivity_data.as_ref()?;
        let curve = directivity.horizontal.first()?;
        let freqs = curve.freq.as_slice()?;
        freqs
            .get(self.sphere_freq_idx.min(freqs.len().saturating_sub(1)))
            .copied()
    }

    pub(super) fn apply_option_choice(
        &mut self,
        menu: OptionMenu,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let flag = index == 0;
        let mut options = self.editable_display();
        match menu {
            OptionMenu::Trend => options.trend = flag,
            OptionMenu::Zones => options.zones = flag,
            OptionMenu::Annotations => {
                options.annotations = flag;
                if !flag {
                    self.frequency_inspection.set_notes_open(false);
                }
            }
            OptionMenu::Grid => options.grid = flag,
            OptionMenu::Legend => {
                let position = LegendPosition::ALL.get(index);
                options.legend = position.is_some();
                if let Some(&position) = position {
                    options.legend_position = position;
                }
            }
            OptionMenu::Phase => options.phase = flag,
            OptionMenu::PhaseWrap => options.phase_wrap = flag,
            OptionMenu::PhaseDelay => options.phase_remove_delay = flag,
            OptionMenu::GroupDelay => {
                options.group_delay = flag;
                if self.display_target() == DisplayTarget::Speaker {
                    self.frequency_inspection.set_notes_open(false);
                }
            }
            OptionMenu::Markers => options.markers = flag,
            OptionMenu::LegendLabels => options.legend_labels = LegendLabels::ALL[index],
            OptionMenu::PairedArrangement => {
                options.paired_arrangement = PairedArrangement::ALL[index];
            }
            OptionMenu::Colorbar => options.colorbar = flag,
            OptionMenu::ContourScaleLength => {
                options.contour_scale_length = ContourScaleLength::ALL[index]
            }
            OptionMenu::ContourScaleThickness => {
                options.contour_scale_thickness = ContourScaleThickness::ALL[index]
            }
            OptionMenu::ContourBands => options.contour_bands = flag,
            OptionMenu::Smooth => {
                options.smooth = *SmoothOption::ALL
                    .get(index)
                    .expect("smooth index from rendered choices");
            }
            OptionMenu::SplRange => {
                options.spl_range = *SplRangeOption::ALL
                    .get(index)
                    .expect("spl range index from rendered choices");
            }
            OptionMenu::Palette => {
                options.palette = *GraphPalette::ALL
                    .get(index)
                    .expect("palette index from rendered choices");
            }
            OptionMenu::TextSize => {
                options.text_size = if index == 0 {
                    PlotTextSize::Standard
                } else {
                    PlotTextSize::Large
                };
            }
            OptionMenu::LineWidth => {
                options.line_width = PlotLineWidth::ALL[index];
            }
            OptionMenu::Colorscale => {
                options.contour_palette = *COLORMAPS
                    .get(index)
                    .expect("colormap index from rendered choices");
            }
            OptionMenu::RenderMode => {
                let mode = *ContourRenderMode::ALL
                    .get(index)
                    .expect("render mode index from rendered choices");
                self.contour_mode_spl = mode;
                self.contour_mode_directivity = mode;
            }
            OptionMenu::Plane => {
                self.polar_plane = if index == 1 {
                    DirectivityPlane::Vertical
                } else {
                    DirectivityPlane::Horizontal
                };
                self.load_speaker_data(cx);
            }
            OptionMenu::Frequencies => {
                let freq = *STANDARD_FREQS
                    .get(index)
                    .expect("frequency index from rendered choices");
                if self.polar_selected_frequencies.contains(&freq) {
                    self.polar_selected_frequencies.retain(|f| *f != freq);
                } else if self.polar_selected_frequencies.len() < 5 {
                    self.polar_selected_frequencies.push(freq);
                    self.polar_selected_frequencies
                        .sort_by(|a, b| a.total_cmp(b));
                }
            }
            OptionMenu::Wireframe => self.surface_wireframe = flag,
            OptionMenu::Isolines => self.surface_isolines = flag,
            OptionMenu::SurfaceGrid => self.surface_show_grid = flag,
            OptionMenu::Opacity => {
                self.surface_opacity = (index as f32 + 1.0) / 10.0;
            }
            OptionMenu::Frequency => {
                let target = *STANDARD_FREQS
                    .get(index)
                    .expect("frequency index from rendered choices");
                if !self.set_globe_inspection_frequency(target)
                    && let Some(freqs) = self
                        .directivity_data
                        .as_ref()
                        .and_then(|d| d.horizontal.first())
                        .and_then(|curve| curve.freq.as_slice())
                {
                    self.sphere_freq_idx = freqs
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| {
                            (a.ln() - target.ln())
                                .abs()
                                .total_cmp(&(b.ln() - target.ln()).abs())
                        })
                        .map_or(0, |(i, _)| i);
                }
            }
        }
        let target = self.display_target();
        if target == DisplayTarget::Speaker {
            self.set_view_display(options);
        } else {
            let (family, _) = self.display_preferences(target);
            let defaults = if target == DisplayTarget::Compare {
                self.comparison_defaults(self.compare.graph)
            } else {
                self.plot_defaults(family)
            };
            let overrides = PlotOverrides::between(defaults, options);
            self.set_display_overrides(target, overrides, cx);
        }
        cx.notify();
    }

    fn display_target(&self) -> DisplayTarget {
        match self.page {
            navigation::Page::Compare if self.comparison_display_available() => {
                DisplayTarget::Compare
            }
            navigation::Page::Statistics if self.analysis.display_chart().is_some() => {
                DisplayTarget::Statistics
            }
            _ if self.headphone_frequency_active() => DisplayTarget::Headphone,
            _ => DisplayTarget::Speaker,
        }
    }

    fn editable_display(&self) -> GraphDisplayOptions {
        match self.display_target() {
            DisplayTarget::Compare => self.comparison_options(),
            DisplayTarget::Headphone => self.headphone_display(),
            DisplayTarget::Statistics => self.statistics_display(),
            DisplayTarget::Speaker => self.speaker_display(),
        }
    }

    fn display_preferences(&self, target: DisplayTarget) -> (PlotFamily, PlotOverrides) {
        match target {
            DisplayTarget::Compare => (
                Self::graph_plot_family(self.compare.graph),
                self.compare.display,
            ),
            DisplayTarget::Headphone => (PlotFamily::Headphone, self.headphones.display),
            DisplayTarget::Statistics => (PlotFamily::Summary, self.analysis.display),
            DisplayTarget::Speaker => (self.speaker_plot_family(), self.view_display),
        }
    }

    fn set_display_overrides(
        &mut self,
        target: DisplayTarget,
        overrides: PlotOverrides,
        cx: &mut Context<Self>,
    ) {
        match target {
            DisplayTarget::Compare => self.set_comparison_display(overrides, cx),
            DisplayTarget::Headphone => self.headphones.display = overrides,
            DisplayTarget::Statistics => self.analysis.display = overrides,
            DisplayTarget::Speaker => self.view_display = overrides,
        }
    }

    pub(super) fn reset_graph_options(&mut self, cx: &mut Context<Self>) {
        let target = self.display_target();
        self.set_display_overrides(target, PlotOverrides::default(), cx);
        if target == DisplayTarget::Compare {
            self.compare.side_display = Default::default();
        }
        if target == DisplayTarget::Speaker {
            self.reset_plot_controls();
            if self.current_section == PlotSection::PolarDirectivity {
                self.load_speaker_data(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn reset_plot_controls(&mut self) {
        self.contour_mode_spl = ContourRenderMode::default();
        self.contour_mode_directivity = ContourRenderMode::default();
        self.polar_plane = DirectivityPlane::default();
        self.polar_selected_frequencies = vec![100.0, 1000.0, 10000.0];
        self.surface_wireframe = false;
        self.surface_isolines = false;
        self.surface_show_grid = true;
        self.surface_opacity = 1.0;
        self.sphere_freq_idx = 0;
    }

    fn display_options_modified(&self) -> bool {
        let target = self.display_target();
        let (_, overrides) = self.display_preferences(target);
        overrides != PlotOverrides::default()
            || (target == DisplayTarget::Compare
                && self.compare.side_display != [PlotOverrides::default(); 2])
            || (target == DisplayTarget::Speaker
                && (self.contour_mode_spl != ContourRenderMode::default()
                    || self.contour_mode_directivity != ContourRenderMode::default()
                    || self.polar_plane != DirectivityPlane::default()
                    || self.polar_selected_frequencies != [100.0, 1000.0, 10000.0]
                    || self.surface_wireframe
                    || self.surface_isolines
                    || !self.surface_show_grid
                    || self.surface_opacity != 1.0
                    || self.sphere_freq_idx != 0))
    }

    fn save_display_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (family, view) = self.display_preferences(self.display_target());
        (view != PlotOverrides::default()).then(|| {
            Self::plot_control_action(
                "save-family-display",
                Button::new("save-family-display", "Save as family default"),
                format!("Save defaults for {}", family.label()),
                cx,
                |app, _, cx| {
                    let target = app.display_target();
                    let (family, view) = app.display_preferences(target);
                    if target == DisplayTarget::Compare {
                        app.save_comparison_display(family, view);
                    } else {
                        app.edit_plot_defaults(Some(family), |options| {
                            *options = view.apply(*options)
                        });
                    }
                    if app.settings.notice.is_none() {
                        app.set_display_overrides(target, PlotOverrides::default(), cx);
                        app.close_display_panel();
                    }
                },
            )
        })
    }

    fn reset_display_button(&self, size: ButtonSize, cx: &mut Context<Self>) -> Stateful<Div> {
        Self::plot_control_action(
            "opt-reset",
            Button::new("reset-display", "Reset")
                .size(size)
                .variant(ButtonVariant::Secondary)
                .disabled(!self.display_options_modified()),
            "Reset display",
            cx,
            |app, _, cx| {
                if app.display_options_modified() {
                    app.options_menu_open = None;
                    app.reset_graph_options(cx);
                }
            },
        )
        .flex_none()
    }

    fn display_gear_button(
        &self,
        open: bool,
        aria_label: &'static str,
        size: gpui_ui_kit::IconButtonSize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let icon_color = if open {
            gpui::white().into()
        } else {
            cx.theme().text_secondary
        };
        let icon_px = if matches!(size, gpui_ui_kit::IconButtonSize::Md) {
            16.0
        } else {
            14.0
        };
        Self::icon_control_action(
            "phone-display",
            gpui_ui_kit::IconButton::with_child(
                "phone-display-button",
                crate::app::icons::WebsiteIcon::Settings
                    .element(px(icon_px))
                    .text_color(icon_color),
            )
            .variant(if open {
                gpui_ui_kit::IconButtonVariant::Filled
            } else {
                gpui_ui_kit::IconButtonVariant::Outline
            })
            .size(size),
            aria_label,
            cx,
            |app, _, _| app.toggle_display_panel(),
        )
        .flex_none()
        .aria_expanded(open)
    }

    fn render_option_toggle(&self, menu: OptionMenu, cx: &mut Context<Self>) -> Stateful<Div> {
        let entity = cx.entity().clone();
        let target = self.display_target();
        let active = self.option_current_index(menu) == 0;
        let id = menu.id();

        // Toolkit checkbox, mirroring the website's graph-options
        // form (was a hand-rolled toggle chip div). The outer wrapper
        // keeps the historical `opt-*-toggle` id for tests/layout.
        div()
            .id(ElementId::Name(format!("opt-{id}-toggle").into()))
            .debug_selector(move || format!("opt-{id}-toggle"))
            .flex_none()
            .child(
                Checkbox::new(format!("opt-{id}-checkbox"))
                    .checked(active)
                    .label(menu.label())
                    .size(CheckboxSize::Sm)
                    .aria_label(format!(
                        "{}, {}",
                        menu.label(),
                        if active { "on" } else { "off" }
                    ))
                    .on_change(move |checked, _, cx| {
                        entity.update(cx, |app, cx| {
                            if app.display_target() == target {
                                app.options_menu_open = None;
                                app.apply_option_choice(menu, usize::from(!checked), cx);
                            }
                        });
                    }),
            )
    }

    /// Polar frequencies are a small multi-select; toolkit
    /// checkboxes replace the old multi-select dropdown.
    fn render_frequency_checkboxes(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = div().flex_none().text_sm().child("Frequencies:");
        div()
            .id(ElementId::Name("opt-frequencies-container".into()))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(label)
            .children(STANDARD_FREQS.iter().enumerate().map(|(index, &freq)| {
                let checked = self.polar_selected_frequencies.contains(&freq);
                Self::plot_toggle(
                    format!("opt-frequencies-{index}"),
                    format_frequency(freq),
                    checked,
                    cx,
                    move |app, _value, cx| {
                        app.apply_option_choice(OptionMenu::Frequencies, index, cx);
                    },
                )
            }))
    }

    fn render_option_dropdown(
        &self,
        menu: OptionMenu,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if menu == OptionMenu::Frequencies {
            return self.render_frequency_checkboxes(cx);
        }
        let entity = cx.entity().downgrade();
        let change = entity.clone();
        let highlight = entity.clone();
        let page = self.page;
        let choices = self.option_choices(menu);
        let count = choices.len();
        let label = match menu {
            OptionMenu::Smooth => "Smoothing",
            OptionMenu::SplRange => "dB range",
            OptionMenu::Colorscale => "Color scale",
            OptionMenu::Frequency => "Frequency",
            _ => menu.label(),
        };
        let short_label = match menu {
            OptionMenu::LegendLabels => "Labels",
            OptionMenu::ContourScaleLength => "Length",
            OptionMenu::ContourScaleThickness => "Width",
            _ => menu.label(),
        };
        let current = self.option_current_index(menu);
        let mut select = Select::new(format!("opt-{}", menu.id()))
            .aria_label(label)
            .options(
                choices
                    .into_iter()
                    .enumerate()
                    .map(|(index, label)| {
                        let label = match menu {
                            OptionMenu::Frequency => format_frequency(STANDARD_FREQS[index]),
                            _ => label.to_owned(),
                        };
                        SelectOption::new(index.to_string(), label)
                    })
                    .collect(),
            )
            .selected(current.to_string())
            .is_open(self.options_menu_open == Some(menu))
            .highlighted_index(self.menu_highlight.or(Some(current)))
            .size(SelectSize::Sm)
            .width(84.0)
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = entity.update(cx, |app, cx| {
                    if app.page != page || (!open && app.options_menu_open != Some(menu)) {
                        return;
                    }
                    app.options_menu_open = open.then_some(menu);
                    if open {
                        app.menu_highlight = Some(app.option_current_index(menu));
                        app.speaker_dropdown_open = false;
                        app.version_dropdown_open = false;
                        app.section_dropdown_open = false;
                        app.graph_dropdown_open = false;
                    }
                    cx.notify();
                });
            })
            .on_change(move |value, _, cx| {
                let Ok(index) = value.parse::<usize>() else {
                    return;
                };
                if index < count {
                    let _ = change.update(cx, |app, cx| {
                        if app.page == page && app.options_menu_open == Some(menu) {
                            app.apply_option_choice(menu, index, cx);
                        }
                    });
                }
            });
        if menu == OptionMenu::Frequency {
            select = select.placeholder(
                self.sphere_current_freq()
                    .map(format_frequency)
                    .unwrap_or_else(|| "—".into()),
            );
        }
        div()
            .id(ElementId::Name(
                format!("opt-{}-container", menu.id()).into(),
            ))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("{short_label}:")),
            )
            .child(select)
    }

    pub(super) fn close_display_panel(&mut self) {
        self.display_open = false;
        self.display_curves_open = false;
        self.curves_query.clear();
        self.curves_scroll.set_offset(Point::default());
        self.options_menu_open = None;
    }

    fn toggle_display_panel(&mut self) {
        if self.display_open {
            self.close_display_panel();
        } else {
            self.display_open = true;
            self.display_curves_open = false;
            self.curves_scroll.set_offset(Point::default());
            self.options_menu_open = None;
            self.settings.notice = None;
        }
        self.graph_dropdown_open = false;
    }

    fn close_display_on_escape(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Android's input queue also maps Back to Escape. Its Back callback
        // dismisses the panel once.
        if !cfg!(target_os = "android") && event.keystroke.key == "escape" {
            self.close_display_panel();
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn display_panel_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (prefix, label) = self.display_target().panel()?;
        let id = format!("{prefix}-display");
        let button = Button::new(id.clone(), "Display")
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Secondary)
            .selected(self.display_open);
        Some(
            Self::plot_control_action(id, button, label, cx, |app, _, _| {
                app.toggle_display_panel()
            })
            .aria_expanded(self.display_open),
        )
    }

    pub(super) fn render_compact_curve_screen(
        &self,
        width: f32,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.display_open || !self.display_curves_open || self.chart_only {
            return None;
        }
        let padding = cx.design().spacing.card_padding;
        let compact = use_phone_display(width - padding * 2.0)
            || height - navigation::TOOLBAR_HEIGHT < frequency_panel::COMPACT_HEIGHT;
        if !compact {
            return None;
        }
        let curves = match self.display_target() {
            DisplayTarget::Compare => self.comparison_curve_list(cx),
            DisplayTarget::Headphone => self.headphone_curve_list(cx),
            DisplayTarget::Speaker if self.speaker_has_curves() => self.speaker_curve_list(cx),
            _ => None,
        }?;
        if !self.curves_focus.contains_focused(window, cx) {
            window.focus(&self.curves_focus, cx);
        }
        Some(
            div()
                .id("plot-curves-screen")
                .debug_selector(|| "plot-curves-screen".into())
                .role(Role::Dialog)
                .aria_label("Curve visibility")
                .track_focus(&self.curves_focus)
                .focusable()
                .on_key_down(cx.listener(Self::close_display_on_escape))
                .size_full()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_2()
                .p(px(padding))
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .child(self.display_curves_button(cx))
                        .child(
                            div()
                                .id("plot-curves-heading")
                                .role(Role::Heading)
                                .aria_label("Curves")
                                .aria_level(1)
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::BOLD)
                                .child("Curves"),
                        )
                        .child(
                            Self::plot_control(
                                "close-plot-curves",
                                Button::new("close-plot-curves", "Done"),
                                "Close plot curves",
                                cx,
                                Self::close_display_panel,
                            )
                            .flex_none(),
                        ),
                )
                .child(curves.flex_1()),
        )
    }

    pub(super) fn render_display_panel(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.display_open {
            return None;
        }
        let target = self.display_target();
        let (prefix, _) = target.panel()?;
        let paired_pictures =
            target == DisplayTarget::Compare && self.comparison_has_paired_pictures();
        let has_curves =
            matches!(target, DisplayTarget::Compare | DisplayTarget::Headphone) && !paired_pictures;
        let curves_open = has_curves && self.display_curves_open;
        let curves = if curves_open {
            match target {
                DisplayTarget::Compare => self.comparison_curve_list(cx),
                DisplayTarget::Headphone => self.headphone_curve_list(cx),
                _ => None,
            }
        } else {
            None
        };
        let theme = cx.theme();
        let design = cx.design();
        let padding = design.spacing.card_padding;
        let width = self.content_width.min(DISPLAY_PANEL_WIDTH);
        // Narrow phones use a single column so selects stay readable; short wide windows use 3.
        let columns = if width < 400.0 {
            1
        } else if self.content_height < 360.0 && width >= 480.0 {
            3
        } else {
            2
        };
        let statistics = target == DisplayTarget::Statistics;
        let phase = if target == DisplayTarget::Compare {
            self.comparison_phase_controls()
        } else {
            PhaseControls::default()
        };
        let options = self.editable_display();
        let group_delay = phase.group_delay && options.group_delay;
        let phase_menus = [
            (OptionMenu::GroupDelay, phase.group_delay),
            (OptionMenu::Phase, phase.show && !group_delay),
            (
                OptionMenu::PhaseWrap,
                phase.wrap && options.phase && !group_delay,
            ),
            (
                OptionMenu::PhaseDelay,
                phase.remove_delay && (options.phase || group_delay),
            ),
        ];
        let has_strokes = !statistics
            || self.analysis.display_chart().is_some_and(|chart| {
                chart.series.iter().any(|series| {
                    matches!(
                        series.marks,
                        crate::analytics::Marks::Line(_) | crate::analytics::Marks::Box { .. }
                    )
                })
            });
        let menus = [
            OptionMenu::Legend,
            OptionMenu::LegendLabels,
            OptionMenu::PairedArrangement,
            OptionMenu::TextSize,
            OptionMenu::LineWidth,
            OptionMenu::Palette,
            OptionMenu::Smooth,
            OptionMenu::SplRange,
        ]
        .into_iter()
        .filter(|&menu| !paired_pictures || menu == OptionMenu::PairedArrangement)
        .filter(|&menu| match menu {
            OptionMenu::LegendLabels => {
                target == DisplayTarget::Compare
                    && options.legend
                    && !group_delay
                    && self.comparison_has_legend_aliases()
            }
            OptionMenu::PairedArrangement => {
                target == DisplayTarget::Compare
                    && (paired_pictures || self.compare.uses_paired_charts())
            }
            OptionMenu::LineWidth => has_strokes,
            OptionMenu::Smooth => !statistics,
            OptionMenu::SplRange => {
                !statistics
                    && (target != DisplayTarget::Compare
                        || (!self.compare.difference_open && !group_delay))
            }
            _ => true,
        })
        .collect::<Vec<_>>();
        let id = format!("{prefix}-display-panel");
        let controls = div()
            .id(format!("{prefix}-display-controls"))
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .when(!paired_pictures, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .gap_2()
                        .child(self.render_option_toggle(OptionMenu::Grid, cx))
                        .when(!statistics, |el| {
                            el.child(self.render_option_toggle(OptionMenu::Markers, cx))
                        }),
                )
            })
            .when(phase.show, |el| {
                el.child(
                    div().flex().flex_shrink_0().flex_wrap().gap_2().children(
                        phase_menus
                            .into_iter()
                            .filter(|&(_, visible)| visible)
                            .map(|(menu, _)| self.render_option_toggle(menu, cx)),
                    ),
                )
            })
            .children(menus.chunks(columns).map(|row| {
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap_2()
                    .children(row.iter().map(|&menu| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.display_panel_option(target, prefix, menu, cx))
                    }))
            }))
            .children(
                (target == DisplayTarget::Compare)
                    .then(|| self.comparison_layers(cx))
                    .flatten(),
            );
        let close_btn = Self::plot_control(
            "display-panel-close",
            Button::new("display-panel-close", "Done")
                .size(ButtonSize::Md)
                .variant(ButtonVariant::Secondary),
            "Close display options",
            cx,
            |app| app.close_display_panel(),
        );
        let panel = div()
            .id(id.clone())
            .debug_selector(move || id.clone())
            .absolute()
            .top(px(0.0))
            .right(px(self.viewport.side_margin.min(padding)))
            .w(px(width))
            .max_h(px((self.content_height - padding).max(0.0)))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .shadow_lg()
            .on_key_down(cx.listener(Self::close_display_on_escape))
            .when(has_curves, |el| el.child(self.display_curves_button(cx)))
            .children(curves)
            .when(!curves_open, |el| {
                el.child(controls).child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .flex_wrap()
                        .gap_2()
                        .child(self.reset_display_button(ButtonSize::Md, cx))
                        .children(self.save_display_button(cx))
                        .child(div().flex_1().min_w_0())
                        .child(close_btn),
                )
            })
            .children(self.settings.notice.as_ref().map(|error| {
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(error.clone())
            }));
        // Anchor backdrop strictly below the header so tapping the header's
        // Display button toggles cleanly without a double-toggle race.
        let backdrop = div()
            .id(format!("{prefix}-display-backdrop"))
            .absolute()
            .top(px(navigation::TOOLBAR_HEIGHT + self.breadcrumb_height()))
            .left_0()
            .right_0()
            .bottom_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    app.close_display_panel();
                    cx.notify();
                }),
            )
            .child(panel);
        Some(backdrop)
    }

    fn display_curves_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (text, label) = if self.display_curves_open {
            ("Display options", "Back to display options")
        } else {
            ("Curves", "Show plot curves")
        };
        Self::plot_control(
            "display-curves",
            Button::new("display-curves", text).variant(ButtonVariant::Secondary),
            label,
            cx,
            |app| {
                app.display_curves_open = !app.display_curves_open;
                app.curves_scroll.set_offset(Point::default());
                app.options_menu_open = None;
            },
        )
        .flex_shrink_0()
        .aria_expanded(self.display_curves_open)
    }

    fn speaker_curves_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.display_open && self.display_curves_open;
        Self::plot_control(
            "speaker-curves",
            Button::new("speaker-curves", "Curves")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary)
                .selected(open),
            if open {
                "Close plot curves"
            } else {
                "Show plot curves"
            },
            cx,
            |app| {
                if app.display_open && app.display_curves_open {
                    app.close_display_panel();
                } else {
                    app.display_open = true;
                    app.display_curves_open = true;
                    app.curves_scroll.set_offset(Point::default());
                    app.options_menu_open = None;
                    app.graph_dropdown_open = false;
                }
            },
        )
        .flex_none()
        .aria_expanded(open)
    }

    fn speaker_display_popup(&self, content: Div, compact: bool, cx: &Context<Self>) -> Deferred {
        let theme = cx.theme();
        let ds = cx.design();
        let padding = px(ds.spacing.card_padding);
        let compact_margin = px(self.viewport.side_margin);
        let popup = div()
            .id("phone-display-panel")
            .debug_selector(|| "speaker-display-panel".into())
            .occlude()
            .absolute()
            .top_full()
            .when(compact, |el| {
                el.left(compact_margin).w(px(self.content_width))
            })
            .when(!compact, |el| {
                el.right(padding)
                    .w(px(self.content_width.min(DISPLAY_PANEL_WIDTH)))
            })
            .max_h(px(self.content_height))
            .p_2()
            .flex()
            .flex_col()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .rounded(px(ds.corners.md))
            .shadow_lg()
            .child(content);
        deferred(popup).with_priority(1)
    }

    fn display_panel_option(
        &self,
        target: DisplayTarget,
        prefix: &'static str,
        menu: OptionMenu,
        cx: &Context<Self>,
    ) -> Select {
        let entity = cx.entity().downgrade();
        let change = entity.clone();
        let highlight = entity.clone();
        let page = self.page;
        let choices = self.option_choices(menu);
        let count = choices.len();
        let label = match menu {
            OptionMenu::Smooth => "Smoothing",
            OptionMenu::SplRange => "dB range",
            OptionMenu::LineWidth if target == DisplayTarget::Statistics => "Line width",
            _ => menu.label(),
        };
        let current = self.option_current_index(menu);
        Select::new(format!("{prefix}-{}", menu.id()))
            .label(label)
            .options(
                choices
                    .into_iter()
                    .enumerate()
                    .map(|(index, label)| SelectOption::new(index.to_string(), label))
                    .collect(),
            )
            .selected(current.to_string())
            .is_open(self.options_menu_open == Some(menu))
            .highlighted_index(self.menu_highlight.or(Some(current)))
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = entity.update(cx, |app, cx| {
                    if app.page == page
                        && app.display_open
                        && app.display_target() == target
                        && (open || app.options_menu_open == Some(menu))
                    {
                        app.options_menu_open = open.then_some(menu);
                        if open {
                            app.menu_highlight = Some(app.option_current_index(menu));
                        }
                        cx.notify();
                    }
                });
            })
            .on_change(move |value, _, cx| {
                let Ok(index) = value.parse::<usize>() else {
                    return;
                };
                if index < count {
                    let _ = change.update(cx, |app, cx| {
                        if app.page == page && app.display_open && app.display_target() == target {
                            app.apply_option_choice(menu, index, cx);
                        }
                    });
                }
            })
    }

    /// Renders the full-screen graph picker and available display controls.
    pub fn render_options_bar(
        &mut self,
        display_panel: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_curves = self.speaker_has_curves();
        let panel_available = if self.display_curves_open {
            has_curves
        } else {
            true
        };
        if self.display_open && !panel_available {
            self.close_display_panel();
        }
        let curves_open = self.display_open && self.display_curves_open;
        let theme = cx.theme();
        let ds = cx.design();
        let picker = self.has_full_plot_picker().then(|| {
            div()
                .min_w_0()
                .when(display_panel, |el| {
                    el.flex_1().min_w(px(72.0)).max_w(px(320.0))
                })
                .when(!display_panel, |el| {
                    el.flex_none()
                        .w(px((self.content_width * 0.20).clamp(160.0, 220.0)))
                })
                .child(self.render_graph_dropdown(cx))
        });
        let bar_px =
            if self.viewport.width_class <= viewport::WidthClass::Compact || display_panel {
            self.viewport.side_margin.max(6.0)
        } else {
            ds.spacing.card_padding
        };
        let bar = div()
            .id("graph-options-bar")
            .debug_selector(|| "graph-options-bar".to_string())
            .relative()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .gap(px(ds.spacing.control_gap))
            .px(px(bar_px))
            .py(px(ds.spacing.control_padding_y * 0.5))
            .bg(theme.muted)
            .rounded(px(8.))
            .when(self.display_open, |el| {
                el.on_key_down(cx.listener(Self::close_display_on_escape))
            });
        if self.pictures_only() {
            return bar.children(picker);
        }

        let kind = self.option_menu_kind();
        let phase = PhaseControls::for_plots(self.generic_plot.iter());
        let options = self.speaker_display();
        let group_delay_available = kind == OptionMenuKind::GenericFreq && phase.group_delay;
        let group_delay = group_delay_available && options.group_delay;
        let mut menus = menus_for(kind, phase.show && !group_delay);
        if options.legend
            && !group_delay
            && (kind == OptionMenuKind::Cea
                || self.generic_plot.as_ref().is_some_and(|plot| {
                    plot.traces.iter().any(|trace| {
                        trace.visible && trace.show_legend && LegendLabels::has_alias(&trace.name)
                    })
                }))
            && let Some(legend) = menus.iter().position(|&menu| menu == OptionMenu::Legend)
        {
            menus.insert(legend + 1, OptionMenu::LegendLabels);
        }
        if matches!(
            self.contour_view(),
            Some(
                contour_views::ContourView::Map
                    | contour_views::ContourView::Surface
                    | contour_views::ContourView::Radiation
            )
        ) {
            menus.insert(2, OptionMenu::ContourBands);
        }
        if kind == OptionMenuKind::GenericFreq {
            if group_delay_available {
                menus.insert(0, OptionMenu::GroupDelay);
            }
            if group_delay {
                menus.retain(|menu| {
                    !matches!(
                        menu,
                        OptionMenu::Trend
                            | OptionMenu::Zones
                            | OptionMenu::Annotations
                            | OptionMenu::SplRange
                    )
                });
            }
            if !group_delay && options.phase && phase.wrap {
                menus.push(OptionMenu::PhaseWrap);
            }
            if (group_delay || options.phase) && phase.remove_delay {
                menus.push(OptionMenu::PhaseDelay);
            }
        }
        if self.directivity_data.is_none() {
            menus.retain(|menu| *menu != OptionMenu::Frequency);
        }
        if options.colorbar
            && (matches!(
                kind,
                OptionMenuKind::Contour | OptionMenuKind::Globe | OptionMenuKind::Sphere
            ) || (kind == OptionMenuKind::Surface && self.contour_view().is_some()))
        {
            menus.extend([
                OptionMenu::ContourScaleLength,
                OptionMenu::ContourScaleThickness,
            ]);
        }
        menus.push(OptionMenu::TextSize);
        let is_primary_inline = |menu: OptionMenu| {
            matches!(
                menu,
                OptionMenu::Trend
                    | OptionMenu::Zones
                    | OptionMenu::Annotations
                    | OptionMenu::Grid
                    | OptionMenu::Smooth
                    | OptionMenu::SplRange
                    | OptionMenu::GroupDelay
                    | OptionMenu::Phase
                    | OptionMenu::Colorbar
                    | OptionMenu::ContourBands
                    | OptionMenu::Colorscale
            )
        };
        let render_menu = |menu: OptionMenu, cx: &mut Context<Self>| {
            if menu.is_toggle() {
                self.render_option_toggle(menu, cx)
            } else {
                self.render_option_dropdown(menu, cx)
            }
        };
        let directivity_controls = self
            .has_full_plot_picker()
            .then(|| self.render_directivity_toolbar_controls(cx))
            .flatten();
        let has_directivity_controls = directivity_controls.is_some();
        let inline_threshold = if has_directivity_controls {
            1160.0
        } else {
            920.0
        };
        let fits_inline = !display_panel && self.content_width >= inline_threshold;
        let globe = self.current_graph().renderer == GraphRenderer::Sphere;
        let values_button = (self.has_full_plot_picker() && has_directivity_controls).then(|| {
            Self::plot_control(
                "contour-values-toggle",
                Button::new(
                    "contour-values-toggle",
                    if globe { "Measured values" } else { "Values" },
                )
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary),
                if globe {
                    "Show measured values"
                } else {
                    "Show values"
                },
                cx,
                |app| {
                    app.close_display_panel();
                    app.open_contour_values_angle();
                },
            )
            .flex_none()
            .aria_expanded(false)
        });
        let save = self.save_display_button(cx);
        let control_btn_size = if display_panel {
            ButtonSize::Md
        } else {
            ButtonSize::Sm
        };
        let gear_size = if display_panel {
            gpui_ui_kit::IconButtonSize::Md
        } else {
            gpui_ui_kit::IconButtonSize::Sm
        };
        let reset = self.reset_display_button(control_btn_size, cx);
        if display_panel || !fits_inline {
            let controls = menus
                .into_iter()
                .map(|menu| render_menu(menu, cx))
                .collect::<Vec<_>>();
            let (toolbar_reset, panel_reset) = if display_panel && picker.is_some() {
                (None, Some(reset))
            } else {
                (Some(reset), None)
            };
            return bar
                .children(picker)
                .children(directivity_controls)
                .child(div().flex_1().min_w_0())
                .child(self.display_gear_button(
                    self.display_open,
                    "Display options",
                    gear_size,
                    cx,
                ))
                .children(toolbar_reset)
                .when(self.display_open, |el| {
                    let content = div()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .gap_2()
                        .when(has_curves, |el| el.child(self.display_curves_button(cx)))
                        .when(curves_open, |el| el.children(self.speaker_curve_list(cx)))
                        .when(!curves_open, |el| {
                            el.child(
                                div()
                                    .id("speaker-display-controls")
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(controls)
                                    .children(values_button)
                                    .children(panel_reset)
                                    .children(save),
                            )
                        });
                    el.child(self.speaker_display_popup(content, display_panel, cx))
                });
        }
        let (inline_menus, popover_menus): (Vec<_>, Vec<_>) =
            menus.into_iter().partition(|&menu| is_primary_inline(menu));
        let inline_controls = inline_menus
            .into_iter()
            .map(|menu| render_menu(menu, cx))
            .collect::<Vec<_>>();
        let popover_controls = popover_menus
            .into_iter()
            .map(|menu| render_menu(menu, cx))
            .collect::<Vec<_>>();
        let has_popover_options =
            !popover_controls.is_empty() || save.is_some() || values_button.is_some();
        let display_popup_open = self.display_open && !curves_open && has_popover_options;
        bar.children(picker)
            .children(directivity_controls)
            .child(
                div()
                    .id("graph-display-controls")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .overflow_x_scroll()
                    .children(inline_controls),
            )
            .when(has_popover_options, |el| {
                el.child(self.display_gear_button(
                    display_popup_open,
                    "More display options",
                    gear_size,
                    cx,
                ))
            })
            .when(has_curves, |el| el.child(self.speaker_curves_button(cx)))
            .child(reset)
            .when(curves_open, |el| {
                let content = div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .children(self.speaker_curve_list(cx));
                el.child(self.speaker_display_popup(content, false, cx))
            })
            .when(display_popup_open, |el| {
                let content = div().flex().flex_col().min_h_0().child(
                    div()
                        .id("speaker-display-controls")
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(popover_controls)
                        .children(values_button)
                        .children(save),
                );
                el.child(self.speaker_display_popup(content, false, cx))
            })
    }
}
