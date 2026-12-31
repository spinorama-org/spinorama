use super::{
    SpinoramaApp, frequency_interaction::FrequencyField, frequency_panel::MIN_FIELD_HEIGHT,
};
use crate::headphones::HeadphoneGraph;
use crate::preferences::PlotFamily;
use crate::render::{
    FrequencyCursor, frequency_domains, interactive_frequency_axis_height, legend::LegendLayout,
    render_frequency_chart,
};
use crate::types::{GraphDef, GraphDisplayOptions, GraphRenderer, PlotData, apply_display_options};
use gpui::prelude::*;
use gpui::{Context, Div, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize};

pub(super) const HEADPHONE_PLOT_HEADER_HEIGHT: f32 = 40.0;
const CONTROL_ROW_HEIGHT: f32 = 40.0;

impl SpinoramaApp {
    pub(super) fn headphone_display(&self) -> GraphDisplayOptions {
        self.headphones
            .display
            .apply(self.plot_defaults(PlotFamily::Headphone))
    }

    pub(super) fn render_interactive_headphone_plot(
        &self,
        plot: &PlotData,
        graph: &HeadphoneGraph,
        full: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let options = self.headphone_display();
        let mut plot = apply_display_options(plot, &options);
        crate::render::adapt_plot_colors(&mut plot, options.palette, &theme);
        let name = graph.view.graph_name(graph.deviation);
        let definition = GraphDef {
            measurement: name,
            label: name,
            renderer: GraphRenderer::FrequencyChart,
            y_title: if graph.deviation {
                "Deviation (dB)"
            } else {
                "SPL (dB)"
            },
            y_step: 0.0,
        };
        let domains = frequency_domains(&plot, &definition, &options);
        let inspection = &self.headphones.inspection;
        let hidden = &self.headphones.hidden_traces;
        let range = inspection.generic_frequency_range(domains);
        let frequency = self.active_frequency_cursor();
        let design = cx.design();
        let gap = design.spacing.control_gap;
        let traces = || {
            plot.traces
                .iter()
                .enumerate()
                .filter(|(_, trace)| trace.visible && trace.show_legend)
        };
        let position = options
            .visible_legend()
            .filter(|_| traces().next().is_some());
        let mut layout = LegendLayout::for_names(
            self.content_width,
            gap,
            options,
            traces().map(|(_, trace)| trace.name.as_str()),
            cx,
        );
        let initial_width = layout.plot_width;
        let legend_strip = full && position.is_some() && !layout.is_side();
        let full_body_height = self.content_height
            - design.spacing.card_padding * 2.0
            - HEADPHONE_PLOT_HEADER_HEIGHT
            - CONTROL_ROW_HEIGHT
            - gap * 2.0;
        let max_height = if full {
            let axis = interactive_frequency_axis_height(initial_width, options.text_size.scale());
            let legend = if legend_strip {
                CONTROL_ROW_HEIGHT + gap
            } else {
                0.0
            };
            (full_body_height - axis - legend).clamp(MIN_FIELD_HEIGHT, 560.0)
        } else {
            (self.content_height * 0.62).clamp(200.0, 560.0)
        };
        let min_h = if full { MIN_FIELD_HEIGHT } else { 200.0 };
        let aspect = super::frequency_panel::plot_aspect_for_viewport(
            self.content_width,
            self.content_height,
            false,
        );
        let (fitted_w, height) =
            spinorama_dsp::plot_style::fit_aspect_box(initial_width, max_height, aspect, min_h);
        let width = fitted_w.max(initial_width.min(220.0));
        layout.plot_width = width;

        let compact = full && super::use_phone_display(self.content_width);
        let zoom_button = |id, label, short| {
            if compact {
                Button::new(id, short).size(ButtonSize::Sm)
            } else {
                Button::new(id, label)
            }
        };
        let controls = div()
            .id("headphone-plot-controls")
            .debug_selector(|| "headphone-plot-controls".into())
            .flex()
            .items_center()
            .gap(px(if compact { gap * 0.5 } else { gap }))
            .when(full, |el| {
                el.h(px(CONTROL_ROW_HEIGHT))
                    .flex_shrink_0()
                    .overflow_x_scroll()
                    .whitespace_nowrap()
            })
            .when(!full, |el| el.flex_wrap())
            .children(self.frequency_inspect_actions(cx))
            .child(Self::plot_control(
                "headphone-zoom-in",
                zoom_button("headphone-zoom-in", "Zoom in", "+"),
                "Zoom in on frequencies",
                cx,
                |app| app.zoom_frequency(0.5, 2.0),
            ))
            .child(Self::plot_control(
                "headphone-zoom-out",
                zoom_button("headphone-zoom-out", "Zoom out", "−")
                    .disabled(range.is_none_or(|range| range == domains.x)),
                "Zoom out on frequencies",
                cx,
                |app| app.zoom_frequency(0.5, 0.5),
            ))
            .child(Self::plot_control(
                "headphone-reset-view",
                zoom_button("headphone-reset-view", "Reset view", "Reset"),
                "Reset headphone plot view",
                cx,
                Self::reset_active_frequency_view,
            ));
        let body = div().flex().flex_col().gap(px(gap)).child(controls);
        if self.frequency_values_open() {
            return body.when(full, |el| el.flex_1().min_h_0().gap_1()).child(
                self.render_generic_frequency_values(
                    &plot,
                    &definition,
                    hidden,
                    (!full).then_some(height),
                    options.text_size.scale(),
                    cx,
                ),
            );
        }

        let legend = position.map(|_| {
            let font_size = (12.0 * options.text_size.scale()).round();
            let row_height = (font_size * 1.25).ceil().max(24.0);
            let legend =
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(traces().map(|(index, trace)| {
                        let name = trace.name.clone();
                        let label = layout.labels.format(&trace.name).to_owned();
                        let visible = !hidden.contains(&name);
                        let color = trace.color.to_rgba();
                        let swatch = if trace.dash.is_some() {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .children((0..3).map(|_| div().w(px(4.0)).h(px(3.0)).bg(color)))
                                .into_any_element()
                        } else {
                            Self::legend_swatch(trace.marker_symbol, trace.color)
                        };

                        Self::legend_toggle(
                            ("headphone-trace", index),
                            &label,
                            visible,
                            cx,
                            move |app| {
                                let hidden = &mut app.headphones.hidden_traces;
                                if !hidden.insert(name.clone()) {
                                    hidden.remove(&name);
                                }
                            },
                        )
                        .debug_selector(move || format!("headphone-trace-{index}"))
                        .flex()
                        .items_center()
                        .h(px(row_height))
                        .px_1()
                        .gap_1()
                        .rounded(px(design.corners.sm))
                        .cursor_pointer()
                        .opacity(if visible { 1.0 } else { 0.35 })
                        .hover(|el| el.bg(theme.surface_hover))
                        .child(swatch)
                        .child(
                            div()
                                .text_size(px(font_size))
                                .text_color(theme.text_primary)
                                .child(label),
                        )
                    }));
            if legend_strip {
                div().child(
                    div()
                        .id("headphone-legend-strip")
                        .h(px(CONTROL_ROW_HEIGHT))
                        .w_full()
                        .overflow_x_scroll()
                        .child(legend.items_center().whitespace_nowrap()),
                )
            } else {
                super::frequency_panel::legend_scroll(
                    "headphone-legend-scroll",
                    legend.flex_wrap(),
                    layout.is_side(),
                    height,
                    options.text_size.scale(),
                    &design,
                )
            }
        });
        let cursor = range.map(|range| FrequencyCursor {
            frequency,
            range: Some(range),
            domains: Some(domains),
            bounds: inspection.bounds.clone(),
        });
        let chart = render_frequency_chart(
            &plot,
            &definition,
            hidden,
            (width, height),
            &theme,
            &options,
            cursor,
        );
        let chart = self.bind_frequency_chart(
            div()
                .id("headphone-frequency-chart")
                .debug_selector(|| "headphone-frequency-chart".into())
                .child(chart),
            FrequencyField::Primary,
            cx,
        );
        body.child(layout.arrange(
            div().flex().flex_col().gap(px(gap)),
            div().flex().justify_center().child(chart),
            legend,
        ))
        .when(!self.chart_only, |el| {
            el.child(self.plot_attribution_footer(cx))
        })
    }
}
