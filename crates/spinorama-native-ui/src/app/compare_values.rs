// Rust guideline compliant 2026-10-09

use super::SpinoramaApp;
use super::frequency_interaction::{FrequencyReading, scrollable_plot_list};
use crate::comparison::{ComparisonChart, DIFFERENCE_GRAPH, DifferenceChart};
use crate::render::{primary_frequency_title, secondary_frequency_title};
use crate::types::{GenericTrace, GraphDef, LegendLabels, TraceKind, TraceMode};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};
use gpui_ui_kit::theme::ThemeExt;
use std::collections::HashSet;

struct Row<'a> {
    name: &'a str,
    secondary: bool,
    sides: [Option<&'a GenericTrace>; 2],
}

fn rows<'a>(sides: [&'a [GenericTrace]; 2], hidden: &HashSet<String>) -> Vec<Row<'a>> {
    let mut rows: Vec<Row<'_>> = Vec::new();
    for (side, (traces, prefix)) in sides.into_iter().zip(["A · ", "B · "]).enumerate() {
        for trace in traces.iter().filter(|trace| {
            trace.visible
                && trace.kind == TraceKind::Scatter
                && trace.mode != TraceMode::None
                && trace.fill.is_none()
                && !trace.name.is_empty()
        }) {
            let name = trace.name.strip_prefix(prefix).unwrap_or(&trace.name);
            if let Some(row) = rows.iter_mut().find(|row| {
                row.name == name
                    && row.secondary == trace.secondary_axis
                    && row.sides[side].is_none()
            }) {
                row.sides[side] = Some(trace);
            } else {
                let mut sides = [None, None];
                sides[side] = Some(trace);
                rows.push(Row {
                    name,
                    secondary: trace.secondary_axis,
                    sides,
                });
            }
        }
    }
    rows.retain(|row| {
        row.sides
            .iter()
            .flatten()
            .any(|trace| !hidden.contains(&trace.name))
    });
    rows
}

fn reading(
    trace: Option<&GenericTrace>,
    hidden: &HashSet<String>,
    frequency: f64,
    log: bool,
    unit: &str,
) -> (String, &'static str) {
    let Some(trace) = trace else {
        return ("No curve".into(), "");
    };
    if hidden.contains(&trace.name) {
        return ("Hidden".into(), "");
    }
    match trace.sample_at(frequency, log) {
        Some((value, exact)) => (
            format!("{value:.2}{unit}"),
            if exact { "Sample" } else { "Interpolated" },
        ),
        None => ("No sample".into(), ""),
    }
}

impl SpinoramaApp {
    pub(super) fn render_difference_values(
        &self,
        chart: &ComparisonChart,
        difference: &DifferenceChart,
        frequency: f64,
        cx: &mut Context<Self>,
    ) -> Div {
        let readings = difference
            .plot
            .traces
            .iter()
            .enumerate()
            .filter(|(_, trace)| !self.compare.hidden.contains(&trace.name))
            .map(|(index, trace)| {
                FrequencyReading::measurement(
                    LegendLabels::Full.format(&trace.name),
                    DIFFERENCE_GRAPH.y_title,
                    difference.sample_at(chart, index, frequency),
                )
            });
        self.render_frequency_readings(
            frequency,
            readings,
            None,
            self.comparison_options().text_size.scale(),
            cx,
        )
    }

    pub(super) fn render_comparison_values(
        &self,
        chart: &ComparisonChart,
        def: &GraphDef,
        frequency: f64,
        full: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let plot = &chart.overlay;
        let log = plot.logarithmic_x();
        let primary = primary_frequency_title(plot, def);
        let secondary = secondary_frequency_title(plot);
        let hidden = &self.compare.hidden;
        let rows = rows(chart.traces_by_side(), hidden);
        let value_width = gpui::relative(0.29);
        let font = 13.0 * self.comparison_options().text_size.scale();
        let inline_height = (self.content_height * 0.50).clamp(160.0, 440.0);
        let heading = div()
            .flex()
            .flex_shrink_0()
            .gap_2()
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_1().min_w_0().child(format!("{frequency:.1} Hz")))
            .child(div().w(value_width).child("A"))
            .child(div().w(value_width).child("B"));
        div()
            .flex()
            .flex_col()
            .when(full, |el| el.flex_1().min_h_0())
            .gap_1()
            .text_size(px(font))
            .child(heading)
            .child(
                scrollable_plot_list(
                    div()
                        .id("compare-values-list")
                        .debug_selector(|| "plot-values-list".into())
                        .aria_label(format!("Comparison values at {frequency:.1} hertz")),
                    &self.compare.inspection.values_scroll,
                )
                .when(full, |el| el.flex_1().min_h_0())
                .when(!full, |el| el.h(px(inline_height)))
                .when(rows.is_empty(), |el| {
                    el.child(div().py_2().child("No visible measurement curves."))
                })
                .children(rows.into_iter().enumerate().map(|(index, row)| {
                    let title = if row.secondary { secondary } else { primary };
                    let (quantity, unit) = title
                        .strip_suffix(')')
                        .and_then(|title| title.rsplit_once(" ("))
                        .map_or((title, String::new()), |(quantity, unit)| {
                            (quantity, format!(" {unit}"))
                        });
                    let [a, b] = row
                        .sides
                        .map(|trace| reading(trace, hidden, frequency, log, &unit));
                    let name = LegendLabels::Full.format(row.name);
                    let label = format!("{name}, {quantity}, A {} {}, B {} {}", a.0, a.1, b.0, b.1);
                    div()
                        .id(("compare-value-row", index))
                        .debug_selector(move || format!("compare-value-row-{index}").into())
                        .role(Role::ListItem)
                        .aria_label(label)
                        .flex()
                        .gap_2()
                        .items_start()
                        .py_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(div().flex_1().min_w_0().child(name.to_owned()))
                        .children([a, b].map(|(value, method)| {
                            div()
                                .w(value_width)
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(value)
                                .when(!method.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_color(theme.text_secondary)
                                            .text_size(px(font * 0.85))
                                            .child(method),
                                    )
                                })
                        }))
                })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_pair_visible_curves_only_on_matching_axes() {
        let trace = |name: &str, secondary| GenericTrace {
            x: vec![100.0, 400.0],
            y: vec![-1.0, -3.0],
            mode: TraceMode::Lines,
            visible: true,
            secondary_axis: secondary,
            ..GenericTrace::new(TraceKind::Scatter, name)
        };
        let left = [
            trace("A · On Axis", false),
            trace("A · Directivity Index", true),
        ];
        let right = [
            trace("B · On Axis", false),
            trace("B · Directivity Index", false),
        ];
        let hidden = HashSet::from(["B · On Axis".into()]);
        let result = rows([&left, &right], &hidden);
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].name, "On Axis");
        assert!(result[0].sides.iter().all(Option::is_some));
        assert_eq!(
            reading(result[0].sides[0], &hidden, 100.0, true, " dB"),
            ("-1.00 dB".into(), "Sample")
        );
        assert_eq!(
            reading(result[0].sides[1], &hidden, 100.0, true, " dB"),
            ("Hidden".into(), "")
        );
        assert!(result[1].secondary && result[1].sides[1].is_none());
        assert!(!result[2].secondary && result[2].sides[0].is_none());
    }
}
