// One-line graph options bar under the header row, mirroring the
// website's `graph-options` form: toggle chips for the on/off
// options and compact dropdowns for the multi-choice ones, with
// the contents depending on the graph type on screen.

use crate::types::{
    GraphDisplayOptions, GraphPalette, GraphRenderer, OptionMenu, OptionMenuKind, SmoothOption,
    SplRangeOption, load_graph_options, menus_for, save_graph_options,
};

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

impl SpinoramaApp {
    /// Graph family currently on screen, for per-type menus.
    pub(super) fn option_menu_kind(&self) -> OptionMenuKind {
        if self.is_generic_section() {
            return match self.current_graph().renderer {
                GraphRenderer::PolarChart => OptionMenuKind::GenericPolar,
                GraphRenderer::BarChart => OptionMenuKind::GenericBar,
                GraphRenderer::Contour => OptionMenuKind::Contour,
                GraphRenderer::Surface3d => OptionMenuKind::Surface,
                GraphRenderer::Sphere => OptionMenuKind::Sphere,
                GraphRenderer::Cea2034
                | GraphRenderer::Directivity
                | GraphRenderer::FrequencyChart
                | GraphRenderer::Subplot => OptionMenuKind::GenericFreq,
            };
        }
        match self.current_section {
            PlotSection::CEA2034 => OptionMenuKind::Cea,
            PlotSection::HorizontalSPL | PlotSection::VerticalSPL => {
                OptionMenuKind::DirectivitySpl
            }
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

    pub(super) fn has_phase_trace(&self) -> bool {
        self.generic_plot.as_ref().is_some_and(|plot| {
            plot.traces
                .iter()
                .any(|trace| trace.name.eq_ignore_ascii_case("Phase (deg)"))
        })
    }

    fn option_choices(&self, menu: OptionMenu) -> Vec<&'static str> {
        match menu {
            OptionMenu::Trend
            | OptionMenu::Zones
            | OptionMenu::Annotations
            | OptionMenu::Grid
            | OptionMenu::Legend
            | OptionMenu::Phase
            | OptionMenu::Markers
            | OptionMenu::Colorbar
            | OptionMenu::Wireframe
            | OptionMenu::Isolines
            | OptionMenu::SurfaceGrid => vec!["On", "Off"],
            OptionMenu::RenderMode => ContourRenderMode::ALL
                .iter()
                .map(ContourRenderMode::label)
                .collect(),
            OptionMenu::Plane => vec!["Horizontal", "Vertical"],
            OptionMenu::Frequencies | OptionMenu::Frequency => {
                STANDARD_FREQ_LABELS.to_vec()
            }
            OptionMenu::Opacity => vec!["10%", "20%", "30%", "40%", "50%", "60%", "70%", "80%", "90%", "100%"],
            OptionMenu::Smooth => SmoothOption::ALL.iter().map(SmoothOption::label).collect(),
            OptionMenu::SplRange => {
                SplRangeOption::ALL.iter().map(SplRangeOption::label).collect()
            }
            OptionMenu::Palette => GraphPalette::ALL.iter().map(GraphPalette::label).collect(),
            OptionMenu::Colorscale => COLORMAPS.iter().map(Colormap::label).collect(),
        }
    }

    fn option_current_index(&self, menu: OptionMenu) -> usize {
        let options = &self.graph_options;
        let on = |flag: bool| usize::from(!flag);
        match menu {
            OptionMenu::Trend => on(options.trend),
            OptionMenu::Zones => on(options.zones),
            OptionMenu::Annotations => on(options.annotations),
            OptionMenu::Grid => on(options.grid),
            OptionMenu::Legend => on(options.legend),
            OptionMenu::Phase => on(options.phase),
            OptionMenu::Markers => on(options.markers),
            OptionMenu::Colorbar => on(options.colorbar),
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
            OptionMenu::Colorscale => COLORMAPS
                .iter()
                .position(|choice| *choice == self.contour_colormap)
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
        let directivity = self.directivity_data.as_ref()?;
        let curve = directivity.horizontal.first()?;
        let freqs = curve.freq.as_slice()?;
        freqs.get(self.sphere_freq_idx.min(freqs.len().saturating_sub(1))).copied()
    }

    fn option_current_label(&self, menu: OptionMenu) -> String {
        match menu {
            OptionMenu::Frequencies => format!("{}", self.polar_selected_frequencies.len()),
            OptionMenu::Frequency => self
                .sphere_current_freq()
                .map(format_frequency)
                .unwrap_or_else(|| "-".to_string()),
            _ => self.option_choices(menu)[self.option_current_index(menu)].to_string(),
        }
    }

    fn option_item_selected(&self, menu: OptionMenu, index: usize) -> bool {
        if menu == OptionMenu::Frequencies {
            return STANDARD_FREQS
                .get(index)
                .is_some_and(|freq| self.polar_selected_frequencies.contains(freq));
        }
        index == self.option_current_index(menu)
    }

    pub(super) fn apply_option_choice(
        &mut self,
        menu: OptionMenu,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let flag = index == 0;
        match menu {
            OptionMenu::Trend => self.graph_options.trend = flag,
            OptionMenu::Zones => self.graph_options.zones = flag,
            OptionMenu::Annotations => self.graph_options.annotations = flag,
            OptionMenu::Grid => self.graph_options.grid = flag,
            OptionMenu::Legend => self.graph_options.legend = flag,
            OptionMenu::Phase => self.graph_options.phase = flag,
            OptionMenu::Markers => self.graph_options.markers = flag,
            OptionMenu::Colorbar => self.graph_options.colorbar = flag,
            OptionMenu::Smooth => {
                self.graph_options.smooth = *SmoothOption::ALL
                    .get(index)
                    .expect("smooth index from rendered choices");
            }
            OptionMenu::SplRange => {
                self.graph_options.spl_range = *SplRangeOption::ALL
                    .get(index)
                    .expect("spl range index from rendered choices");
            }
            OptionMenu::Palette => {
                self.graph_options.palette = *GraphPalette::ALL
                    .get(index)
                    .expect("palette index from rendered choices");
            }
            OptionMenu::Colorscale => {
                self.contour_colormap = *COLORMAPS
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
                if let Some(freqs) = self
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
        save_graph_options(&self.graph_options);
        cx.notify();
    }

    pub(super) fn reset_graph_options(&mut self, cx: &mut Context<Self>) {
        self.graph_options = GraphDisplayOptions::default();
        self.contour_mode_spl = ContourRenderMode::default();
        self.contour_mode_directivity = ContourRenderMode::default();
        self.contour_colormap = Colormap::default();
        self.polar_plane = DirectivityPlane::default();
        self.polar_selected_frequencies = vec![100.0, 1000.0, 10000.0];
        self.surface_wireframe = false;
        self.surface_isolines = false;
        self.surface_show_grid = true;
        self.surface_opacity = 1.0;
        self.sphere_freq_idx = 0;
        save_graph_options(&self.graph_options);
        cx.notify();
    }

    fn display_options_modified(&self) -> bool {
        self.graph_options != GraphDisplayOptions::default()
            || self.contour_mode_spl != ContourRenderMode::default()
            || self.contour_mode_directivity != ContourRenderMode::default()
            || self.contour_colormap != Colormap::default()
            || self.polar_plane != DirectivityPlane::default()
            || self.polar_selected_frequencies != [100.0, 1000.0, 10000.0]
            || self.surface_wireframe
            || self.surface_isolines
            || !self.surface_show_grid
            || self.surface_opacity != 1.0
            || self.sphere_freq_idx != 0
    }

    /// Restores persisted options (called once at construction).
    pub(super) fn initial_graph_options() -> GraphDisplayOptions {
        load_graph_options()
    }

    fn render_option_toggle(&mut self, menu: OptionMenu, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let ds = cx.design();
        let entity = cx.entity().clone();
        let active = self.option_current_index(menu) == 0;
        let id = menu.id();

        div()
            .id(ElementId::Name(format!("opt-{id}-toggle").into()))
            .debug_selector(move || format!("opt-{id}-toggle"))
            .flex_none()
            .px(px(ds.spacing.control_padding_x))
            .py(px(ds.spacing.control_padding_y * 0.5))
            .border_1()
            .rounded(px(ds.corners.md))
            .cursor_pointer()
            .text_size(px(ds.typography.small_size))
            .hover(|s| s.border_color(theme.accent))
            .when(active, |el| {
                el.bg(theme.accent)
                    .border_color(theme.accent)
                    .text_color(theme.text_on_accent)
            })
            .when(!active, |el| {
                el.bg(theme.surface)
                    .border_color(theme.border)
                    .text_color(theme.text_secondary)
            })
            .child(menu.label())
            .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
                entity.update(cx, |this, cx| {
                    this.options_menu_open = None;
                    this.apply_option_choice(menu, usize::from(active), cx);
                });
            })
    }

    fn render_option_dropdown(&mut self, menu: OptionMenu, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let ds = cx.design();
        let entity = cx.entity().clone();
        let entity_for_toggle = cx.entity().clone();
        let open = self.options_menu_open == Some(menu);
        let choices = self.option_choices(menu);
        let current = self.option_current_label(menu);
        let selected: Vec<bool> = choices
            .iter()
            .enumerate()
            .map(|(i, _)| self.option_item_selected(menu, i))
            .collect();
        let id = menu.id();

        div()
            .relative()
            .flex_none()
            .id(ElementId::Name(format!("opt-{id}-container").into()))
            .child(
                div()
                    .id(ElementId::Name(format!("opt-{id}-select").into()))
                    .debug_selector(move || format!("opt-{id}-select"))
                    .flex()
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .px(px(ds.spacing.control_padding_x))
                    .py(px(ds.spacing.control_padding_y * 0.5))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(ds.corners.md))
                    .cursor_pointer()
                    .text_size(px(ds.typography.small_size))
                    .hover(|s| s.border_color(theme.accent))
                    .child(
                        div()
                            .text_color(theme.text_secondary)
                            .child(format!("{}:", menu.label())),
                    )
                    .child(div().text_color(theme.text_primary).child(current))
                    .child(div().text_color(theme.text_secondary).child("▼"))
                    .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
                        entity_for_toggle.update(cx, |this, cx| {
                            this.options_menu_open =
                                if this.options_menu_open == Some(menu) {
                                    None
                                } else {
                                    Some(menu)
                                };
                            this.speaker_dropdown_open = false;
                            this.version_dropdown_open = false;
                            this.section_dropdown_open = false;
                            this.graph_dropdown_open = false;
                            cx.notify();
                        });
                    }),
            )
            .when(open, |el| {
                el.child(
                    deferred(
                        div()
                            .id(ElementId::Name(format!("opt-{id}-dropdown").into()))
                            .absolute()
                            .top_full()
                            .left_0()
                            .mt(px(ds.spacing.grid_unit))
                            .min_w(px(120.0))
                            .max_h(px(320.0))
                            .overflow_y_scroll()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .rounded(px(ds.corners.md))
                            .shadow_lg()
                            .py(px(ds.spacing.control_padding_y * 0.5))
                            .children(choices.into_iter().enumerate().map(|(i, label)| {
                                let is_selected = selected[i];
                                let entity = entity.clone();
                                div()
                                    .id(ElementId::NamedInteger(
                                        format!("opt-{id}-item").into(),
                                        i as u64,
                                    ))
                                    .debug_selector(move || format!("opt-{id}-item-{i}"))
                                    .px(px(ds.spacing.control_padding_x))
                                    .py(px(5.0))
                                    .cursor_pointer()
                                    .text_size(px(ds.typography.small_size))
                                    .when(is_selected, |el| {
                                        el.bg(theme.accent).text_color(theme.text_on_accent)
                                    })
                                    .when(!is_selected, |el| {
                                        el.text_color(theme.text_secondary)
                                            .hover(|s| s.bg(theme.surface_hover))
                                    })
                                    .child(label)
                                    .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
                                        entity.update(cx, |this, cx| {
                                            // Multi-toggle menus stay open.
                                            if menu != OptionMenu::Frequencies {
                                                this.options_menu_open = None;
                                            }
                                            this.apply_option_choice(menu, i, cx);
                                        });
                                    })
                            })),
                    )
                    .with_priority(2),
                )
            })
    }

    /// The one-line menu row between the header and the graph.
    /// Horizontally scrollable so it never wraps to a second line.
    pub fn render_options_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let ds = cx.design();
        let mut menus = menus_for(self.option_menu_kind(), self.has_phase_trace());
        if self.directivity_data.is_none() {
            menus.retain(|menu| *menu != OptionMenu::Frequency);
        }
        let modified = self.display_options_modified();

        div()
            .id("graph-options-bar")
            .debug_selector(|| "graph-options-bar".to_string())
            .w_full()
            .flex()
            .items_center()
            .flex_nowrap()
            .overflow_x_scroll()
            .gap(px(ds.spacing.control_gap))
            .px(px(ds.spacing.card_padding))
            .py(px(ds.spacing.control_padding_y * 0.5))
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_none()
                    .text_size(px(ds.typography.small_size))
                    .text_color(theme.text_secondary)
                    .child("Display:"),
            )
            .children(menus.into_iter().map(|menu| {
                if menu.is_toggle() {
                    self.render_option_toggle(menu, cx)
                } else {
                    self.render_option_dropdown(menu, cx)
                }
            }))
            .child(
                div()
                    .id("opt-reset")
                    .debug_selector(|| "opt-reset".to_string())
                    .flex_none()
                    .px(px(ds.spacing.control_padding_x))
                    .py(px(ds.spacing.control_padding_y * 0.5))
                    .rounded(px(ds.corners.md))
                    .border_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .text_size(px(ds.typography.small_size))
                    .text_color(if modified {
                        theme.text_primary
                    } else {
                        theme.text_muted
                    })
                    .hover(|s| s.border_color(theme.accent))
                    .child("Reset")
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.options_menu_open = None;
                        this.reset_graph_options(cx);
                    })),
            )
    }
}
