use super::{SpinoramaApp, frequency_interaction, frequency_panel, navigation, text_input};
use crate::types::{LegendLabels, LoadState, PlotSection};
use crate::utils::{CEA2034_CURVES, cea2034_colors};
use d3rs::color::D3Color;
use gpui::prelude::*;
use gpui::*;
use gpui_design::DesignExt;
use gpui_ui_kit::Button;
use gpui_ui_kit::theme::ThemeExt;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

impl SpinoramaApp {
    pub(super) fn render_plot_curve_list(
        &self,
        plot: &crate::types::PlotData,
        label: impl Fn(&str) -> String,
        hidden: &HashSet<String>,
        edit_hidden: fn(&mut Self) -> &mut HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut listed = HashSet::new();
        let curves = plot
            .traces
            .iter()
            .filter(|trace| {
                trace.visible
                    && trace.show_legend
                    && !trace.name.is_empty()
                    && listed.insert(trace.name.as_str())
            })
            .map(|trace| (trace.name.clone(), label(&trace.name), trace.color));
        self.render_curve_list(curves, hidden, edit_hidden, cx)
    }

    pub(super) fn render_curve_list(
        &self,
        curves: impl Iterator<Item = (String, String, D3Color)>,
        hidden: &HashSet<String>,
        edit_hidden: fn(&mut Self) -> &mut HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let curves: Vec<_> = curves.collect();
        let names: HashSet<_> = curves.iter().map(|(name, _, _)| name.clone()).collect();
        let has_hidden = hidden.iter().any(|name| names.contains(name));
        let query = self.curves_query.to_lowercase();
        let app = cx.entity().downgrade();
        let mut prior_group = None;
        let mut matches = curves
            .into_iter()
            .enumerate()
            .filter(|(_, (name, label, _))| {
                let text = format!("{name} {label}").to_lowercase();
                query.split_whitespace().all(|term| text.contains(term))
            })
            .peekable();
        let list = frequency_interaction::scrollable_plot_list(
            div()
                .id("plot-curve-list")
                .debug_selector(|| "plot-curve-list".into())
                .aria_label("Plot curves"),
            &self.curves_scroll,
        )
        .min_h_0()
        .flex()
        .flex_col()
        .when(matches.peek().is_none(), |el| {
            el.child(if query.is_empty() {
                "No curves available.".into()
            } else {
                format!("No curves match ‘{}’.", self.curves_query.trim())
            })
        })
        .children(matches.map(|(index, (name, label, color))| {
            let group = if self.page == navigation::Page::Compare {
                name.chars()
                    .next()
                    .filter(|&side| matches!(side, 'A' | 'B') && name.contains(" · "))
            } else {
                None
            };
            let heading = group.filter(|_| group != prior_group);
            prior_group = group;
            let visible = !hidden.contains(&name);
            div()
                .flex()
                .flex_col()
                .flex_none()
                .when_some(heading, |el, side| {
                    el.child(
                        div()
                            .id(("curve-group", side as usize))
                            .role(Role::Heading)
                            .aria_level(2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Measurement {side}")),
                    )
                })
                .child(
                    Self::legend_toggle(("plot-curve", index), &label, visible, cx, move |app| {
                        let hidden = edit_hidden(app);
                        if !hidden.remove(&name) {
                            hidden.insert(name.clone());
                        }
                    })
                    .debug_selector(move || format!("plot-curve-{index}"))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_h(px(48.0))
                    .py_1()
                    .px_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .hover(|el| el.bg(theme.surface_hover))
                    .child(if group == Some('B') {
                        div()
                            .flex()
                            .gap_1()
                            .children(
                                (0..3).map(|_| div().w(px(4.0)).h(px(2.0)).bg(color.to_rgba())),
                            )
                            .into_any_element()
                    } else {
                        Self::legend_swatch(None, color)
                    })
                    .child(div().min_w_0().flex_1().child(label))
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child(if visible { "Shown" } else { "Hidden" }),
                    ),
                )
        }));
        div()
            .id("curve-controls")
            .flex()
            .flex_col()
            .gap_2()
            .min_h_0()
            .child(text_input::with_software_keyboard_search(
                gpui_ui_kit::SearchBar::new("filter-curves")
                    .aria_label("Search curves")
                    .placeholder("Search curves")
                    .value(self.curves_query.clone())
                    .on_change(move |value, _, cx| {
                        let _ = app.update(cx, |app, cx| {
                            app.curves_query = value.to_owned();
                            app.curves_scroll.set_offset(Point::default());
                            cx.notify();
                        });
                    }),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(Self::plot_control_action(
                        "show-all-curves",
                        Button::new("show-all-curves", "Show all").disabled(!has_hidden),
                        "Show all curves in this graph",
                        cx,
                        move |app, _, cx| {
                            edit_hidden(app).retain(|name| !names.contains(name));
                            cx.notify();
                        },
                    ))
                    .child(Self::plot_control_action(
                        "restore-default-curves",
                        Button::new("restore-default-curves", "Restore defaults")
                            .disabled(hidden.is_empty()),
                        "Restore default curve visibility",
                        cx,
                        move |app, _, cx| {
                            edit_hidden(app).clear();
                            cx.notify();
                        },
                    )),
            )
            .child(list)
    }

    pub(super) fn speaker_has_curves(&self) -> bool {
        self.supports_frequency_inspection()
            && match self.current_section {
                PlotSection::CEA2034 => {
                    self.data_load_state == LoadState::Loaded && !self.cea2034_curves.is_empty()
                }
                PlotSection::HorizontalSPL | PlotSection::VerticalSPL => {
                    self.directivity_data.is_some()
                }
                PlotSection::FrequencyChart => true,
                _ => false,
            }
    }

    pub(super) fn speaker_curve_list(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        match self.current_section {
            PlotSection::CEA2034 => {
                let colors = cea2034_colors();
                Some(
                    self.render_curve_list(
                        CEA2034_CURVES
                            .iter()
                            .filter(|&&name| self.cea2034_curves.contains_key(name))
                            .map(|&name| {
                                (
                                    name.to_owned(),
                                    name.to_owned(),
                                    colors
                                        .get(name)
                                        .copied()
                                        .unwrap_or(D3Color::rgb(90, 104, 120)),
                                )
                            }),
                        &self.hidden_cea2034_curves,
                        |app| &mut app.hidden_cea2034_curves,
                        cx,
                    ),
                )
            }
            PlotSection::HorizontalSPL => self.directivity_curve_list("horizontal", cx),
            PlotSection::VerticalSPL => self.directivity_curve_list("vertical", cx),
            PlotSection::FrequencyChart => {
                let plot = self.generic_plot.as_ref()?;
                let plot = crate::types::apply_display_options(plot, &self.speaker_display());
                Some(self.render_plot_curve_list(
                    &plot,
                    |name| LegendLabels::Full.format(name).to_owned(),
                    &self.hidden_generic_traces,
                    |app| &mut app.hidden_generic_traces,
                    cx,
                ))
            }
            _ => None,
        }
    }

    pub(super) fn legend_toggle(
        id: impl Into<ElementId>,
        label: &str,
        visible: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut Self) + 'static,
    ) -> Stateful<Div> {
        let activate = Rc::new(cx.listener(move |app, _: &(), _, cx| {
            toggle(app);
            cx.notify();
        }));
        let click = activate.clone();
        let accessible = activate.clone();
        let action = if visible { "Hide" } else { "Show" };
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(format!("{action} {label}"))
            .aria_toggled(visible.into())
            .tab_index(0)
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                accessible(&(), window, cx);
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    activate(&(), window, cx);
                    cx.stop_propagation();
                }
            })
    }

    pub(super) fn render_legend(
        &self,
        colors: &HashMap<&'static str, D3Color>,
        layout: &crate::render::legend::LegendLayout,
        cx: &mut Context<Self>,
    ) -> Div {
        let ds = cx.design();
        let theme = cx.theme();
        let sidebar = layout.is_side();
        let font_size = (12.0 * self.font_scale()).round();
        let (gap, padding, minimum) = frequency_panel::compact_legend_spacing(
            self.content_width,
            self.compact_frequency_plot(),
            &ds,
        );
        let row_height = (font_size * 1.25).ceil().max(minimum);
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
            .children(CEA2034_CURVES.iter().enumerate().map(|(index, &name)| {
                let is_hidden = self.hidden_cea2034_curves.contains(name);
                let color = colors
                    .get(name)
                    .copied()
                    .unwrap_or(D3Color::rgb(128, 128, 128));

                Self::legend_toggle(
                    ("cea-legend-trace", index),
                    name,
                    !is_hidden,
                    cx,
                    move |app| {
                        let hidden = &mut app.hidden_cea2034_curves;
                        if !hidden.remove(name) {
                            hidden.insert(name.to_owned());
                        }
                    },
                )
                .debug_selector(move || format!("cea-legend-{name}"))
                .flex()
                .when(sidebar, |el| el.w_full().min_h(px(row_height)))
                .when(!sidebar, |el| el.h(px(row_height)))
                .items_center()
                .gap(px(ds.spacing.control_gap))
                .rounded(px(ds.corners.sm))
                .cursor_pointer()
                .opacity(if is_hidden { 0.35 } else { 1.0 })
                .hover(|el| el.bg(theme.surface_hover))
                // Marker-aware swatch: with same-coloured curves
                // (black speaker graphs) the symbol is the only
                // legend key to the curve.
                .child(Self::legend_swatch(
                    self.cea_marker_symbols.get(name).copied(),
                    color,
                ))
                .child(
                    div()
                        .when(!sidebar, |el| el.h(px(row_height)))
                        .min_w_0()
                        .line_height(px(row_height))
                        .text_size(px(font_size))
                        .text_color(theme.text_primary)
                        .child(labels.format(name)),
                )
            }))
    }
}
