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
            .map(|trace| (trace.name.clone(), label(&trace.name)));
        self.render_curve_list(curves, hidden, edit_hidden, cx)
    }

    fn render_curve_list(
        &self,
        curves: impl Iterator<Item = (String, String)>,
        hidden: &HashSet<String>,
        edit_hidden: fn(&mut Self) -> &mut HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let mut curves = curves.peekable();
        frequency_interaction::scrollable_plot_list(
            div()
                .id("plot-curve-list")
                .debug_selector(|| "plot-curve-list".into())
                .aria_label("Plot curves"),
            &self.curves_scroll,
        )
        .min_h_0()
        .flex()
        .flex_col()
        .when(curves.peek().is_none(), |el| {
            el.child("No curves available.")
        })
        .children(curves.enumerate().map(|(index, (name, label))| {
            let visible = !hidden.contains(&name);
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
            // A full row is a 44-point touch target on mobile.
            .min_h(px(44.0))
            .py_1()
            .px_2()
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .hover(|el| el.bg(theme.surface_hover))
            .child(div().min_w_0().flex_1().child(label))
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(if visible { "Shown" } else { "Hidden" }),
            )
        }))
    }

    fn speaker_has_curves(&self) -> bool {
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

    fn speaker_curve_list(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        match self.current_section {
            PlotSection::CEA2034 => Some(
                self.render_curve_list(
                    CEA2034_CURVES
                        .iter()
                        .filter(|&&name| self.cea2034_curves.contains_key(name))
                        .map(|&name| (name.to_owned(), name.to_owned())),
                    &self.hidden_cea2034_curves,
                    |app| &mut app.hidden_cea2034_curves,
                    cx,
                ),
            ),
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

    fn legend_toggle(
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

    fn render_legend(
        &self,
        colors: &HashMap<&'static str, D3Color>,
        sidebar: bool,
        ds: &DesignSystem,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let font_size = (12.0 * self.font_scale()).round();
        let row_height = (font_size * 1.25).ceil().max(18.0);
        let labels = self.speaker_display().legend_labels;

        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(px(ds.spacing.section_gap))
            .p(px(ds.spacing.card_padding))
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
