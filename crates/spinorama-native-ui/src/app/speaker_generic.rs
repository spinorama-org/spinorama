//! Generic catalog graph rendering, graph picker dropdown, legend swatches,
//! and speaker empty/loading/error states.

use super::SpinoramaApp;
use super::navigation::Page;
use crate::preferences::PlotOverrides;
use crate::render::{
    frequency_band_key_height, interactive_frequency_axis_height, legend::LegendLayout,
    render_generic_bars, render_generic_freq_chart, render_generic_polar, render_generic_subplots,
};
use crate::types::{GRAPH_CATALOG, GraphDef, GraphRenderer, LoadState};
use d3rs::color::D3Color;
use gpui::prelude::*;
use gpui::*;
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{SelectOption, Spinner, SpinnerSize};
use std::collections::HashSet;

impl SpinoramaApp {
    /// Generic graph view for every catalog entry.
    pub fn render_generic(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let def = self.current_graph();
        let toolbar_picker = self.has_full_plot_picker();
        if self.compact_contour_plot() {
            return div()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.control_gap))
                .when(!toolbar_picker, |el| {
                    el.child(self.render_graph_dropdown(cx))
                })
                .child(self.render_contour_plot(cx));
        }
        let compact = self.compact_generic_frequency_plot();
        let title = format!(
            "{} — {}",
            def.label,
            self.selected_speaker.as_deref().unwrap_or("Unknown")
        );
        let options = self.speaker_display();
        let can_show_delay_below = !self.chart_only
            && !compact
            && self.content_width >= 720.0
            && !options.group_delay
            && self.generic_plot.as_ref().is_some_and(|plot| {
                crate::types::trace::PhaseControls::for_plots([plot]).group_delay
            });
        let has_notes = self.supports_frequency_inspection()
            && self.generic_plot.as_ref().is_some_and(|plot| {
                !(options.group_delay
                    && crate::types::trace::PhaseControls::for_plots([plot]).group_delay)
                    && super::frequency_interaction::has_chart_notes(&plot.layout.annotations)
            });
        let showing_notes = has_notes && self.chart_notes_open();
        let actions = if self.page == Page::Speaker && !self.chart_only {
            let active_inspect = (!showing_notes && self.active_frequency_cursor().is_some())
                .then(|| self.frequency_inspect_actions(cx))
                .flatten();
            Some(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(active_inspect)
                    .child(self.speaker_graph_actions_dropdown(has_notes, showing_notes, cx))
                    .when(can_show_delay_below, |el| {
                        el.child(Self::plot_toggle(
                            "delay-below-spl",
                            "Delay below SPL",
                            self.show_delay_below,
                            cx,
                            |app, checked, _| app.show_delay_below = checked,
                        ))
                    }),
            )
        } else {
            let inspect = (!showing_notes)
                .then(|| self.frequency_inspect_actions(cx))
                .flatten();
            let notes = has_notes
                .then(|| Self::chart_notes_button("generic-notes-toggle", showing_notes, cx));
            (inspect.is_some() || notes.is_some() || can_show_delay_below).then(|| {
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(inspect)
                    .children(notes)
                    .when(can_show_delay_below, |el| {
                        el.child(Self::plot_toggle(
                            "delay-below-spl",
                            "Delay below SPL",
                            self.show_delay_below,
                            cx,
                            |app, checked, _| app.show_delay_below = checked,
                        ))
                    })
            })
        };
        let (title_line1, title_line2) = if self.page == Page::Speaker && !self.chart_only {
            self.speaker_graph_title_lines(def.label)
        } else {
            (title, None)
        };
        let show_title = !(super::use_phone_display(self.content_width) && toolbar_picker);
        let header = if compact {
            div()
                .flex()
                .items_center()
                .gap(px(ds.spacing.control_gap))
                .when(!toolbar_picker, |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.render_graph_dropdown(cx)),
                    )
                })
                .children(actions)
        } else if show_title {
            div()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.control_gap))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(ds.typography.large_size * s))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .truncate()
                                        .child(title_line1),
                                )
                                .when_some(title_line2.filter(|t| !t.is_empty()), |el, meta| {
                                    el.child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.text_secondary)
                                            .truncate()
                                            .child(meta),
                                    )
                                }),
                        )
                        .children(actions),
                )
                .when(!toolbar_picker && !self.is_native_speaker_detail(), |el| {
                    el.child(self.render_graph_dropdown(cx))
                })
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.control_gap))
                .children(actions)
                .when(!toolbar_picker && !self.is_native_speaker_detail(), |el| {
                    el.child(self.render_graph_dropdown(cx))
                })
        };
        let body: Div = match self.generic_load_state {
            LoadState::Idle => self.render_welcome(cx),
            LoadState::Loading => self.render_loading(cx),
            LoadState::Error(ref e) => self.render_error(e, cx),
            LoadState::Loaded => {
                // Display options transform a copy; the stored
                // payload stays pristine for option changes back.
                let plot_view = self.generic_plot.as_ref().map(|plot| {
                    let mut plot = crate::types::apply_display_options(plot, &options);
                    crate::render::adapt_plot_colors(&mut plot, options.palette, &theme);
                    if def.measurement.contains("_hist_") {
                        plot.layout.x_axis.title = "Deviation (dB)".into();
                        plot.layout.y_axis.title = "Count".into();
                    }
                    plot
                });
                let legend_plot = plot_view.as_ref().filter(|plot| {
                    options.legend
                        && plot.traces.iter().any(|trace| {
                            trace.visible && trace.show_legend && !trace.name.is_empty()
                        })
                });
                let gap = if compact {
                    ds.spacing.control_gap
                } else {
                    ds.spacing.section_gap
                };
                let mut layout = LegendLayout::for_names(
                    self.content_width,
                    gap,
                    options,
                    legend_plot
                        .into_iter()
                        .flat_map(|plot| &plot.traces)
                        .filter(|trace| trace.visible && trace.show_legend)
                        .map(|trace| trace.name.as_str()),
                    cx,
                );
                let initial_w = layout.plot_width;
                let max_h_budget = if legend_plot.is_none() || layout.is_side() {
                    let axis_est =
                        interactive_frequency_axis_height(initial_w, options.text_size.scale());
                    let chrome_est = if show_title {
                        (ds.typography.large_size * s * 1.35 + 24.0 + gap * 2.0).max(88.0)
                    } else {
                        56.0
                    };
                    (self.content_height - chrome_est - axis_est).max(self.content_height * 0.56)
                } else {
                    self.content_height * 0.62
                };
                let legend_row =
                    (compact && legend_plot.is_some() && !layout.is_side()).then(|| {
                        (12.0 * s * 1.25).ceil().max(18.0) + ds.spacing.control_padding_y * 2.0
                    });
                let (max_h, min_h) = if compact {
                    let header_height = super::frequency_panel::graph_picker_height(&ds);
                    let text_scale = options.text_size.scale();
                    let axis_height = interactive_frequency_axis_height(initial_w, text_scale);
                    let legend_height = legend_row.map_or(0.0, |height| height + gap);
                    let domain = self.visible_frequency_range();
                    let has_band = plot_view
                        .iter()
                        .flat_map(|plot| &plot.traces)
                        .filter(|trace| {
                            trace.visible && !self.hidden_generic_traces.contains(&trace.name)
                        })
                        .filter_map(crate::types::GenericTrace::unmeasured_band)
                        .any(|(low, high)| {
                            domain.is_none_or(|domain| low < domain.1 && high > domain.0)
                        });
                    let band_key = if has_band {
                        frequency_band_key_height(text_scale)
                    } else {
                        0.0
                    };
                    let available = self.content_height
                        - header_height
                        - gap
                        - axis_height
                        - legend_height
                        - band_key;
                    let min_h = super::frequency_panel::MIN_FIELD_HEIGHT - 24.0;
                    (max_h_budget.min(available).max(min_h), min_h)
                } else {
                    let min_h = super::frequency_panel::MIN_FIELD_HEIGHT;
                    (max_h_budget.max(min_h), min_h)
                };
                let aspect = super::frequency_panel::plot_aspect_for_viewport(
                    self.content_width,
                    self.content_height,
                    self.chart_only,
                );
                let (fitted_w, h) =
                    spinorama_dsp::plot_style::fit_aspect_box(initial_w, max_h, aspect, min_h);
                let w = fitted_w.max(initial_w.min(220.0));
                layout.plot_width = w;
                let legend = legend_plot.map(|plot| {
                    let legend = self.render_generic_legend(plot, &layout, cx);
                    if let Some(row) = legend_row {
                        div().child(
                            div()
                                .id("generic-frequency-legend-strip")
                                .w_full()
                                .h(px(row))
                                .overflow_x_scroll()
                                .child(
                                    legend
                                        .h(px(row))
                                        .py_0()
                                        .flex_nowrap()
                                        .justify_start()
                                        .whitespace_nowrap(),
                                ),
                        )
                    } else {
                        super::frequency_panel::legend_scroll(
                            "generic-frequency-legend-scroll",
                            legend,
                            layout.is_side(),
                            h,
                            s,
                            &ds,
                        )
                    }
                });
                let subplot_view = plot_view
                    .as_ref()
                    .filter(|plot| !plot.layout.subplots.is_empty())
                    .map(|plot| {
                        let sheet_h = if self.chart_only {
                            (w * 1.64).min(self.content_height * 0.94)
                        } else {
                            h
                        };
                        let cell_names: Vec<_> = plot
                            .layout
                            .subplots
                            .iter()
                            .enumerate()
                            .map(|(index, cell)| {
                                (
                                    index,
                                    cell.title
                                        .clone()
                                        .unwrap_or_else(|| format!("Panel {}", index + 1)),
                                )
                            })
                            .collect();
                        let selected = self.subplot_choice.min(cell_names.len() - 1);
                        let expanding = self.subplot_expanded && !self.chart_only;
                        let chart = if expanding {
                            crate::render::generic::render_generic_subplot(
                                plot,
                                selected,
                                def,
                                &self.hidden_generic_traces,
                                (w, sheet_h.max(180.0)),
                                &theme,
                                &options,
                            )
                        } else {
                            render_generic_subplots(
                                plot,
                                def,
                                &self.hidden_generic_traces,
                                w,
                                sheet_h,
                                &theme,
                                &options,
                            )
                        };
                        let tools = (!self.chart_only
                            && (super::use_phone_display(self.content_width) || expanding))
                            .then(|| {
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        self.choose(
                                            "subplot-picker",
                                            None,
                                            selected,
                                            cell_names,
                                            cx,
                                            |app, index, _| app.subplot_choice = index,
                                        )
                                        .aria_label("Panel"),
                                    )
                                    .child(Self::plot_control(
                                        "expand-subplot",
                                        gpui_ui_kit::Button::new(
                                            "expand-subplot",
                                            if expanding {
                                                "Show overview"
                                            } else {
                                                "Expand panel"
                                            },
                                        ),
                                        if expanding {
                                            "Show all chart panels"
                                        } else {
                                            "Expand selected chart panel"
                                        },
                                        cx,
                                        |app| app.subplot_expanded = !app.subplot_expanded,
                                    ))
                            });
                        (chart, plot.layout.title.clone(), tools, expanding)
                    });
                if let Some((chart, plot_title, tools, expanding)) = subplot_view {
                    let sheet = layout.arrange(
                        div().flex().flex_col().gap(px(gap)),
                        chart,
                        (!expanding).then_some(legend).flatten(),
                    );
                    if self.chart_only {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(ds.spacing.section_gap * 1.5))
                            .child(
                                div()
                                    .text_size(px(ds.typography.large_size * s))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child(
                                        self.title_override
                                            .clone()
                                            .unwrap_or_else(|| plot_title.unwrap_or_default()),
                                    ),
                            )
                            .child(sheet)
                    } else {
                        div().flex().flex_col().gap_2().children(tools).child(sheet)
                    }
                } else {
                    match def.renderer {
                        GraphRenderer::Contour => self.render_contour_plot(cx),
                        GraphRenderer::Surface3d => self.render_surface_3d_plot(cx),
                        GraphRenderer::Sphere => match self.contour_axes() {
                            Some(axes) => self.render_measured_globe_fallback(axes, cx),
                            None => self.render_error("No measured globe is available.", cx),
                        },
                        GraphRenderer::PolarChart => match plot_view {
                            Some(ref plot) => {
                                let size = if self.chart_only {
                                    w.min(h * 1.05)
                                } else {
                                    w.min(h * 1.4).min(620.0)
                                };
                                let plot_title = plot.layout.title.clone();
                                let chart = layout.arrange(
                                    div().flex().flex_col().items_center().gap(px(gap)),
                                    render_generic_polar(
                                        plot,
                                        &self.hidden_generic_traces,
                                        size,
                                        &theme,
                                        Some(&options),
                                    ),
                                    legend,
                                );
                                if self.chart_only {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(ds.spacing.section_gap * 1.5))
                                        .child(
                                            div()
                                                .text_size(px(ds.typography.large_size * s))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child(self.title_override.clone().unwrap_or_else(
                                                    || plot_title.unwrap_or_default(),
                                                )),
                                        )
                                        .child(chart)
                                } else {
                                    chart
                                }
                            }
                            None => self.render_welcome(cx),
                        },
                        GraphRenderer::BarChart => match plot_view {
                            Some(ref plot) => layout.arrange(
                                div().flex().flex_col().gap(px(gap)),
                                render_generic_bars(
                                    plot,
                                    &self.hidden_generic_traces,
                                    w,
                                    if def.measurement.contains("_hist_") {
                                        (w / 2.4).clamp(100.0, 260.0)
                                    } else {
                                        h
                                    },
                                    &theme,
                                    options.grid,
                                ),
                                legend,
                            ),
                            None => self.render_welcome(cx),
                        },
                        _ => match plot_view {
                            Some(ref plot) if self.supports_frequency_inspection() => {
                                if showing_notes {
                                    let raw_notes = self
                                        .generic_plot
                                        .as_ref()
                                        .map_or(&plot.layout.annotations[..], |raw| {
                                            &raw.layout.annotations[..]
                                        });
                                    Self::render_chart_notes(
                                        "generic-notes-list",
                                        super::frequency_interaction::chart_notes(
                                            raw_notes,
                                            [
                                                crate::render::primary_frequency_title(plot, def),
                                                crate::render::secondary_frequency_title(plot),
                                            ],
                                            None,
                                        ),
                                        h + interactive_frequency_axis_height(
                                            w,
                                            options.text_size.scale(),
                                        ),
                                        options.text_size.scale(),
                                        cx,
                                    )
                                } else if self.frequency_values_open() {
                                    self.render_generic_frequency_values(
                                        plot,
                                        def,
                                        &self.hidden_generic_traces,
                                        None,
                                        self.font_scale(),
                                        cx,
                                    )
                                } else {
                                    let chart = div().flex().justify_center().child(
                                        self.render_inspectable_frequency_chart(
                                            plot,
                                            def,
                                            (w, h),
                                            &options,
                                            cx,
                                        ),
                                    );
                                    layout.arrange(
                                        div().flex().flex_col().gap(px(gap)),
                                        chart,
                                        legend,
                                    )
                                }
                            }
                            Some(ref plot) => {
                                let chart = layout.arrange(
                                    div().flex().flex_col().gap(px(gap)),
                                    div()
                                        .flex()
                                        .justify_center()
                                        .child(render_generic_freq_chart(
                                            plot,
                                            def,
                                            &self.hidden_generic_traces,
                                            w,
                                            h,
                                            &theme,
                                            &options,
                                        )),
                                    legend,
                                );
                                if self.chart_only {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(ds.spacing.section_gap * 1.5))
                                        .child(
                                            div()
                                                .text_size(px(ds.typography.large_size * s))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child(self.title_override.clone().unwrap_or_else(
                                                    || {
                                                        plot.layout
                                                            .title
                                                            .clone()
                                                            .unwrap_or_default()
                                                    },
                                                )),
                                        )
                                        .child(chart)
                                } else {
                                    chart
                                }
                            }
                            None => self.render_welcome(cx),
                        },
                    }
                }
            }
        };
        if self.chart_only {
            return body;
        }
        let delay = (can_show_delay_below
            && self.show_delay_below
            && !showing_notes
            && !self.frequency_values_open())
        .then(|| self.render_delay_below(&options, cx))
        .flatten();
        div()
            .flex()
            .flex_col()
            .gap(px(if compact {
                ds.spacing.control_gap
            } else {
                ds.spacing.section_gap * 1.5
            }))
            .when(self.frequency_values_open(), |el| el.flex_1().min_h_0())
            .child(header.flex_shrink_0())
            .child(body)
            .children(delay)
    }

    fn render_delay_below(
        &self,
        options: &crate::types::GraphDisplayOptions,
        cx: &App,
    ) -> Option<Div> {
        const DEF: GraphDef = GraphDef {
            measurement: "Group Delay",
            label: "Group delay",
            renderer: GraphRenderer::FrequencyChart,
            y_title: crate::types::trace::GROUP_DELAY_TITLE,
            y_step: 0.0,
        };
        let mut plot = self
            .generic_plot
            .as_ref()?
            .group_delay_plot(options.phase_remove_delay)?;
        let range = self
            .visible_frequency_range()
            .unwrap_or_else(|| plot.frequency_x_domain());
        plot.layout.x_axis.range = Some(if plot.logarithmic_x() {
            (range.0.log10(), range.1.log10())
        } else {
            range
        });
        let (low, high) = plot
            .traces
            .iter()
            .filter(|trace| trace.group_delay_reference().is_none())
            .flat_map(|trace| trace.x.iter().zip(&trace.y))
            .filter(|(frequency, level)| {
                range.0 <= **frequency && **frequency <= range.1 && level.is_finite()
            })
            .fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(low, high), (_, &level)| (low.min(level), high.max(level)),
            );
        if !low.is_finite() {
            return None;
        }
        let theme = cx.theme();
        crate::render::adapt_plot_colors(&mut plot, options.palette, &theme);
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(format!("Group delay · {low:.2} to {high:.2} ms")),
                )
                .child(render_generic_freq_chart(
                    &plot,
                    &DEF,
                    &HashSet::new(),
                    self.content_width,
                    148.0,
                    &theme,
                    options,
                )),
        )
    }

    /// Legend swatch: a plain line, or a line with the trace marker
    /// shape at its centre when the trace uses markers.
    pub(crate) fn legend_swatch(
        symbol: Option<d3rs::shape::SymbolType>,
        color: D3Color,
    ) -> AnyElement {
        let Some(symbol) = symbol else {
            return div()
                .w(px(16.0))
                .h(px(3.0))
                .bg(color.to_rgba())
                .into_any_element();
        };
        let marker_scale = crate::utils::markers::scale(symbol);
        if symbol == d3rs::shape::SymbolType::Circle {
            let diameter = 9.0 * marker_scale as f32;
            return div()
                .flex()
                .items_center()
                .child(div().w(px(16.0)).h(px(3.0)).bg(color.to_rgba()))
                .child(
                    div()
                        .absolute()
                        .w(px(diameter))
                        .h(px(diameter))
                        .rounded(px(diameter / 2.0))
                        .bg(color.to_rgba()),
                )
                .relative()
                .into_any_element();
        }
        let fill = color.to_rgba();
        gpui::canvas(
            move |_b, _w, _c| {},
            move |bounds, (), window, _cx| {
                let ox: f32 = bounds.origin.x.into();
                let oy: f32 = bounds.origin.y.into();
                let cy = oy + 7.0;
                let mut line = gpui::PathBuilder::stroke(px(3.0));
                line.move_to(gpui::point(px(ox), px(cy)));
                line.line_to(gpui::point(px(ox + 28.0), px(cy)));
                if let Ok(path) = line.build() {
                    window.paint_path(path, fill);
                }
                let marker = d3rs::shape::Symbol::new(symbol, 81.0 * marker_scale.powi(2));
                let mut builder = gpui::PathBuilder::fill();
                let mut any = false;
                for cmd in marker
                    .generate_at(f64::from(ox + 14.0), f64::from(cy))
                    .commands()
                {
                    match *cmd {
                        d3rs::shape::PathCommand::MoveTo { x, y } => {
                            builder.move_to(gpui::point(px(x as f32), px(y as f32)));
                            any = true;
                        }
                        d3rs::shape::PathCommand::LineTo { x, y } => {
                            builder.line_to(gpui::point(px(x as f32), px(y as f32)));
                        }
                        d3rs::shape::PathCommand::ClosePath => builder.close(),
                        _ => {}
                    }
                }
                if any && let Ok(path) = builder.build() {
                    window.paint_path(path, fill);
                }
            },
        )
        .w(px(28.0))
        .h(px(14.0))
        .into_any_element()
    }

    fn render_generic_legend(
        &self,
        plot: &crate::types::PlotData,
        layout: &LegendLayout,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        // Same look and feel as the CEA2034 legend (render_legend):
        // entries centred on a muted rounded band.
        let font_size = (12.0 * self.font_scale()).round();
        let (gap, padding, minimum) = super::frequency_panel::compact_legend_spacing(
            self.content_width,
            self.compact_generic_frequency_plot(),
            &ds,
        );
        let row_height = (font_size * 1.25).ceil().max(minimum);
        let sidebar = layout.is_side();
        let labels = layout.labels;
        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(px(gap))
            .p(px(padding))
            .bg(theme.muted)
            .rounded(px(ds.corners.md))
            .children(plot.traces.iter().enumerate().filter_map(|(i, trace)| {
                if !trace.visible || !trace.show_legend || trace.name.is_empty() {
                    return None;
                }
                let hidden = self.hidden_generic_traces.contains(&trace.name);
                let key = trace.name.clone();
                let name = crate::types::LegendLabels::Full.format(&trace.name);
                let color = trace.fill_color.unwrap_or(trace.color);
                let label = if self.current_graph().measurement == "filters_eq"
                    && layout.plot_width < 680.0
                {
                    compact_filter_label(labels.format(&trace.name))
                } else {
                    labels.format(&trace.name).to_owned()
                };
                Some(
                    Self::legend_toggle(("generic-legend", i), name, !hidden, cx, move |app| {
                        let hidden = &mut app.hidden_generic_traces;
                        if !hidden.remove(&key) {
                            hidden.insert(key.clone());
                        }
                    })
                    .flex()
                    .when(sidebar, |el| el.w_full().min_h(px(row_height)))
                    .when(!sidebar, |el| el.h(px(row_height)))
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .rounded(px(ds.corners.sm))
                    .cursor_pointer()
                    .when(hidden, |el| el.opacity(0.35))
                    .hover(|el| el.bg(theme.surface_hover))
                    .child(Self::legend_swatch(
                        trace.marker_symbol.filter(|_| {
                            matches!(
                                trace.mode,
                                crate::types::TraceMode::Markers
                                    | crate::types::TraceMode::LinesMarkers
                            )
                        }),
                        color,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .when(!sidebar, |el| el.h(px(row_height)))
                            .line_height(px(row_height))
                            .text_size(px(font_size))
                            .text_color(theme.text_primary)
                            .child(label),
                    ),
                )
            }))
    }

    /// Renders the graph choices for the current speaker.
    pub fn render_graph_dropdown(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let native = self.is_native_speaker_detail() || self.has_full_plot_picker();
        let (current, order) = if native {
            (self.speaker_graph_index(), self.speaker_graph_choices())
        } else {
            let mut order = self.ordered_speaker_graphs();
            if self.selected_graph_index < GRAPH_CATALOG.len()
                && !order.contains(&self.selected_graph_index)
            {
                order.insert(0, self.selected_graph_index);
            }
            (Some(self.selected_graph_index), order)
        };
        let current_position = current.and_then(|index| order.iter().position(|&i| i == index));
        let options = order
            .into_iter()
            .map(|index| {
                let name = GRAPH_CATALOG[index].label;
                SelectOption::new(index.to_string(), SharedString::from(name))
            })
            .collect();
        let app = cx.entity().downgrade();
        let toggle = app.clone();
        let highlight = app.clone();
        let mut picker = gpui_ui_kit::Select::new("speaker-graph-picker")
            .aria_label("Graph")
            .size(gpui_ui_kit::SelectSize::Sm)
            .options(options)
            .selected(current.map(|index| index.to_string()).unwrap_or_default())
            .is_open(self.graph_dropdown_open)
            .highlighted_index(self.menu_highlight.or(current_position))
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = toggle.update(cx, |app, cx| {
                    app.set_graph_dropdown_open(open);
                    cx.notify();
                });
            })
            .on_change(move |value, _, cx| {
                let Ok(index) = value.parse::<usize>() else {
                    return;
                };
                let _ = app.update(cx, |app, cx| {
                    if native {
                        app.show_speaker_graph(index, cx);
                    } else {
                        if app.selected_graph_index != index {
                            app.record_history();
                        }
                        app.selected_graph_index = index;
                        app.view_display = PlotOverrides::default();
                        app.hidden_generic_traces.clear();
                        app.load_generic_data(cx);
                        cx.notify();
                    }
                });
            });
        // Size the Select explicitly on narrow phones so its trigger never
        // overflows onto the adjacent directivity mode selector or gear icon.
        let fixed_phone_width = if self.content_width < 500.0 {
            let reserved = if self.contour_view().is_some() {
                if self.current_graph().renderer == GraphRenderer::Sphere {
                    148.0
                } else {
                    132.0
                }
            } else {
                56.0
            };
            let picker_w = (self.content_width - reserved).clamp(112.0, 320.0);
            picker = picker.width(picker_w);
            Some(picker_w)
        } else {
            None
        };
        let picker_slot = if let Some(picker_w) = fixed_phone_width {
            div().flex_none().w(px(picker_w)).child(picker)
        } else {
            div().flex_1().min_w_0().child(picker)
        };
        div()
            .id("graph-dropdown-container")
            .debug_selector(|| "speaker-graph-select".into())
            .min_w_0()
            .max_w(px(352.0))
            .flex()
            .items_center()
            .gap_1()
            .child(picker_slot)
    }

    pub(super) fn render_welcome(&self, cx: &mut Context<Self>) -> Div {
        div()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .p_3()
            .child(
                gpui_ui_kit::EmptyState::new("Select a speaker")
                    .description(
                        "Choose a speaker above to view its frequency response measurements.",
                    )
                    .build_with_theme(&cx.theme())
                    .text_center(),
            )
    }

    pub(super) fn render_loading(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .h_full()
            .gap(px(ds.spacing.section_gap))
            .child(Spinner::new().size(SpinnerSize::Xl))
            .child(
                div()
                    .text_size(px(ds.typography.base_size))
                    .text_color(theme.text_secondary)
                    .child("Loading speaker data..."),
            )
    }

    pub(super) fn render_error(&self, error: &str, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(cx.design().spacing.card_padding))
            .child(
                div()
                    .w_full()
                    .max_w(px(560.0))
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        gpui_ui_kit::Alert::new("speaker-data-error", error.to_owned())
                            .title("Couldn’t load speaker data")
                            .variant(gpui_ui_kit::AlertVariant::Error),
                    ),
            )
    }
}

fn compact_filter_label(label: &str) -> String {
    let Some((filter, frequency)) = label.split_once(':') else {
        return label.to_owned();
    };
    let Some(index) = filter.find(|character: char| character.is_ascii_digit()) else {
        return label.to_owned();
    };
    let (kind, index) = filter.split_at(index);
    let frequency = frequency.trim().replace(' ', "");
    if !index
        .trim()
        .chars()
        .all(|character| character.is_ascii_digit())
        || !frequency.ends_with("Hz")
        || !matches!(
            kind.trim(),
            "PK" | "LS" | "HS" | "LP" | "HP" | "NO" | "BP" | "AP"
        )
    {
        return label.to_owned();
    }
    format!("{} {} · {frequency}", kind.trim(), index.trim())
}
