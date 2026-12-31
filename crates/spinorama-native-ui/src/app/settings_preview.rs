// Rust guideline compliant 2026-10-09

use super::contour_views::ContourColors;
use super::stat_chart::{ChartDisplay, render_chart};
use super::{
    ColorbarColors, ColorbarLayout, contour_angle_axis_config, contour_angle_axis_width,
    render_contour_colorbar,
};
use crate::analytics::{Axis, Bin, Chart, Marks, Member, Scale, Series};
use crate::catalog::Metric;
use crate::preferences::PlotFamily;
use crate::render::plot_text::{render_axis, render_compact_axis};
use crate::render::{legend::LegendLayout, render_generic_polar};
use crate::types::trace::PhaseSamples;
use crate::types::{
    Annotation, AxisLayout, GenericTrace, GraphDisplayOptions, PlotData, PlotLayout, TraceFill,
    TraceKind, TraceMode, apply_display_options, graph_for_measurement,
};
use crate::utils::ChartTheme;
use d3rs::axis::AxisConfig;
use d3rs::color::D3Color;
use d3rs::scale::LinearScale;
use d3rs::shape::{ContourConfig, HeatmapData, render_heatmap};
use gpui::prelude::*;
use gpui::{App, Div, Role, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::{Theme, ThemeExt};
use std::{collections::HashSet, rc::Rc, sync::Arc};

pub(super) fn render(
    family: PlotFamily,
    options: GraphDisplayOptions,
    width: f32,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let gap = cx.design().spacing.control_gap;
    let (label, plot) = match family {
        PlotFamily::Contour => (
            "Example contour",
            contour_preview(options, width, gap, &theme),
        ),
        PlotFamily::Summary => (
            "Example score distribution",
            statistics_preview(options, width, &theme),
        ),
        PlotFamily::Polar => {
            let mut plot = PlotData::default();
            for (name, contrast, color) in [("1 kHz", 8.0, blue()), ("4 kHz", 23.0, orange())] {
                let mut trace = GenericTrace::new(TraceKind::ScatterPolar, name);
                trace.color = color;
                trace.theta = (0..360).step_by(5).map(f64::from).collect();
                trace.r = trace
                    .theta
                    .iter()
                    .map(|a| -contrast * (1.0 - a.to_radians().cos()) / 2.0)
                    .collect();
                plot.traces.push(trace);
            }
            plot.layout.polar_radial_range = Some((-30.0, 0.0));
            let plot = apply_display_options(&plot, &options);
            let layout = LegendLayout::for_names(
                width,
                gap,
                options,
                plot.traces
                    .iter()
                    .filter(|trace| trace.show_legend)
                    .map(|trace| trace.name.as_str()),
                cx,
            );
            let chart = render_generic_polar(
                &plot,
                &HashSet::new(),
                layout.plot_width.min(250.0),
                &theme,
                Some(&options),
            );
            let legend = preview_legend(
                &plot,
                GraphDisplayOptions {
                    legend_labels: layout.labels,
                    ..options
                },
                &theme,
            );
            (
                "Example polar response",
                layout.arrange(div().flex().flex_col().gap(px(gap)), chart, legend),
            )
        }
        _ => {
            let (label, measurement, plot) = frequency_sample(family);
            let definition =
                graph_for_measurement(measurement).expect("example uses an existing graph");
            let plot = apply_display_options(&plot, &options);
            let layout = LegendLayout::for_names(
                width,
                gap,
                options,
                plot.traces
                    .iter()
                    .filter(|trace| trace.show_legend)
                    .map(|trace| trace.name.as_str()),
                cx,
            );
            let hidden = HashSet::new();
            let chart = crate::render::generic::render_frequency_chart_spec(
                crate::render::generic::FrequencyChartSpec {
                    plot: &plot,
                    def: definition,
                    hidden: &hidden,
                    size: (layout.plot_width, 150.0),
                    theme: &theme,
                    options: &options,
                    style: crate::render::generic::ChartStyle::SettingsPreview,
                    cursor: None,
                    overlay: None,
                },
            );
            let legend = preview_legend(
                &plot,
                GraphDisplayOptions {
                    legend_labels: layout.labels,
                    ..options
                },
                &theme,
            );
            (
                label,
                layout.arrange(div().flex().flex_col().gap(px(gap)), chart, legend),
            )
        }
    };
    let label = format!("Example data · {label}");
    div().child(
        div()
            .id("settings-plot-preview")
            .debug_selector(|| "settings-plot-preview".into())
            .role(Role::Group)
            .aria_label(label.clone())
            .flex()
            .flex_col()
            .gap(px(gap))
            .max_w_full()
            .w(px(width))
            .overflow_hidden()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(label),
            )
            .child(plot),
    )
}

fn blue() -> D3Color {
    D3Color::rgb(55, 126, 184)
}

fn orange() -> D3Color {
    D3Color::rgb(230, 126, 34)
}

pub(super) fn preview_legend(
    plot: &PlotData,
    options: GraphDisplayOptions,
    theme: &Theme,
) -> Option<Div> {
    options.legend.then(|| {
        div().flex().flex_wrap().gap_2().children(
            plot.traces
                .iter()
                .filter(|t| t.show_legend)
                .enumerate()
                .map(|(index, trace)| {
                    div()
                        .id(("settings-preview-trace", index))
                        .role(Role::Group)
                        .aria_label(
                            crate::types::LegendLabels::Full
                                .format(&trace.name)
                                .to_owned(),
                        )
                        .when(trace.is_phase(), |el| {
                            el.debug_selector(|| "settings-preview-phase".into())
                        })
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().w(px(12.0)).h(px(3.0)).bg(trace.color.to_rgba()))
                        .child(
                            div()
                                .text_size(px(12.0 * options.text_size.scale()))
                                .text_color(theme.text_secondary)
                                .child(options.legend_labels.format(&trace.name).to_owned()),
                        )
                }),
        )
    })
}

fn frequency_sample(family: PlotFamily) -> (&'static str, &'static str, PlotData) {
    let (label, measurement) = match family {
        PlotFamily::Spinorama => ("Example Spinorama", "CEA2034"),
        PlotFamily::AngleSpl => ("Example off-axis response", "SPL Horizontal"),
        PlotFamily::Headphone => ("Example deviation from target", "Target Deviation"),
        _ => ("Example frequency response", "On Axis"),
    };
    let x: Vec<_> = (0..121)
        .map(|i| 20.0 * 1000.0_f64.powf(f64::from(i) / 120.0))
        .collect();
    let response = |frequency: f64| {
        let octave = (frequency / 1000.0).log2();
        1.6 * (octave * 1.9).sin() + 0.55 * (octave * 19.0).sin() - 0.28 * octave * octave
    };
    let line = |name: &str, color, rolloff: f64| {
        let mut trace = GenericTrace::new(TraceKind::Scatter, name);
        trace.color = color;
        trace.x.clone_from(&x);
        trace.y = x
            .iter()
            .map(|&f| response(f) - rolloff * (f / 500.0).log2().max(0.0))
            .collect();
        trace
    };
    let mut plot = PlotData {
        traces: vec![line(
            if family == PlotFamily::Headphone {
                "Deviation"
            } else {
                "On Axis"
            },
            blue(),
            0.0,
        )],
        layout: PlotLayout {
            x_axis: AxisLayout {
                log: true,
                range: Some((20.0_f64.log10(), 20_000.0_f64.log10())),
                ..Default::default()
            },
            y_axis: AxisLayout {
                title: if family == PlotFamily::Headphone {
                    "Deviation (dB)".into()
                } else {
                    "SPL (dB)".into()
                },
                range: Some((-25.0, 5.0)),
                ..Default::default()
            },
            ..Default::default()
        },
    };
    match family {
        PlotFamily::Spinorama => {
            plot.traces.push(line("Listening Window", orange(), 0.4));
            plot.traces
                .push(line("Sound Power", D3Color::rgb(38, 145, 100), 1.9));
            let mut di = line("Sound Power DI", D3Color::rgb(158, 88, 190), 0.0);
            di.y = x
                .iter()
                .map(|f| 2.0 + (f / 500.0).log2().max(0.0) * 2.0)
                .collect();
            di.secondary_axis = true;
            di.dash = Some("dash".into());
            plot.traces.push(di);
            plot.layout.y_axis2 = Some(AxisLayout {
                title: "DI (dB)".into(),
                range: Some((0.0, 20.0)),
                ..Default::default()
            });
        }
        PlotFamily::AngleSpl => {
            plot.traces.push(line("30°", orange(), 1.2));
            plot.traces
                .push(line("60°", D3Color::rgb(38, 145, 100), 3.2));
        }
        PlotFamily::Frequency => {
            // The propagation delay and phase crossing make both controls visible in the example.
            let delay_seconds = 0.000_25;
            let corrected: Vec<_> = x.iter().map(|f| -220.0 * f / (f + 2500.0)).collect();
            let measured: Vec<_> = x
                .iter()
                .zip(&corrected)
                .map(|(f, phase)| phase - 360.0 * delay_seconds * f)
                .collect();
            let mut phase = GenericTrace::new(TraceKind::Scatter, "Phase (deg)");
            phase.color = D3Color::rgb(158, 88, 190);
            phase.secondary_axis = true;
            phase.dash = Some("dash".into());
            phase.x.clone_from(&x);
            phase.y.clone_from(&measured);
            phase.phase = Some(Arc::new(PhaseSamples {
                frequency: x.clone(),
                measured,
                corrected,
                delay_seconds: Some(delay_seconds),
            }));
            plot.layout.y_axis2 = Some(AxisLayout {
                title: "Phase (deg)".into(),
                ..Default::default()
            });
            plot.traces.push(phase);
        }
        _ => {}
    }
    if matches!(family, PlotFamily::Spinorama | PlotFamily::Frequency) {
        let mut trend = GenericTrace::new(TraceKind::Scatter, "Trend");
        trend.x = vec![200.0, 8000.0];
        trend.y = vec![-0.4, -2.5];
        trend.color = orange();
        trend.dash = Some("dot".into());
        trend.show_legend = false;
        plot.traces.push(trend);
        let mut zone = GenericTrace::new(TraceKind::Scatter, "Recommended zone");
        zone.x = vec![400.0, 3500.0, 3500.0, 400.0];
        zone.y = vec![-3.0, -3.0, 3.0, 3.0];
        zone.mode = TraceMode::None;
        zone.fill = Some(TraceFill::ToSelf);
        zone.fill_color = Some(D3Color::rgba(55, 126, 184, 46));
        zone.show_legend = false;
        plot.traces.insert(0, zone);
    }
    if family != PlotFamily::AngleSpl {
        plot.layout.annotations.push(Annotation {
            text: "1 kHz".into(),
            x: 1000.0,
            y: response(1000.0),
            label: Some((1800.0, -11.0)),
            ..Default::default()
        });
    }
    (label, measurement, plot)
}

fn contour_preview(options: GraphDisplayOptions, width: f32, gap: f32, theme: &Theme) -> Div {
    let colors = ContourColors {
        palette: options.contour_palette,
        bands: options.contour_bands,
    };
    let axis_theme = ChartTheme::from_theme(theme);
    let text_scale = options.text_size.scale();
    let font = 11.0 * text_scale;
    let elevation = contour_angle_axis_config(
        font,
        12.0 * text_scale,
        vec![-180.0, -90.0, 0.0, 90.0, 180.0],
    );
    let gutter = contour_angle_axis_width(&elevation);
    let width = (width - gutter).max(1.0);
    let height = 128.0;
    // Uniform log frequencies and angles keep the example small enough to redraw as settings change.
    let low = 20.0_f64.ln();
    let high = 20_000.0_f64.ln();
    let frequencies: Vec<_> = (0..=48)
        .map(|i| low + (high - low) * f64::from(i) / 48.0)
        .collect();
    let angles: Vec<_> = (-180..=180).step_by(10).map(f64::from).collect();
    let values: Vec<_> = angles
        .iter()
        .flat_map(|&a| {
            frequencies.iter().map(move |&f| {
                let octave = (f - low) / (high - low);
                let falloff = (1.0 - a.to_radians().cos()) / 2.0;
                colors.color_fraction(2.0 - (9.0 + 26.0 * octave) * falloff + (octave * 17.0).sin())
            })
        })
        .collect();
    let x = LinearScale::new()
        .domain(low, high)
        .range(0.0, f64::from(width));
    let y = LinearScale::new()
        .domain(-180.0, 180.0)
        .range(0.0, f64::from(height));
    let field_y = y.range(f64::from(height), 0.0);
    let heatmap = render_heatmap(
        HeatmapData::new(frequencies, angles, values),
        &x,
        &field_y,
        &ContourConfig::new()
            .stroke_width(0.0)
            .fill_opacity(1.0)
            .value_range(0.0, 1.0)
            .color_scale(colors.palette.color_scale()),
    )
    .height(px(height));
    let frequency = AxisConfig::bottom()
        .with_tick_values([20.0_f64, 100.0, 1000.0, 10_000.0].map(f64::ln).to_vec())
        .with_formatter(|v| {
            let f = v.exp();
            if f >= 999.0 {
                format!("{:.0}k", f / 1000.0)
            } else {
                format!("{f:.0}")
            }
        })
        .with_label_font_size(font)
        .with_title_font_size(12.0 * text_scale)
        .with_title("Frequency (Hz)");
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_start()
                .child(render_compact_axis(
                    &y,
                    &elevation,
                    height,
                    gutter,
                    &axis_theme,
                ))
                .child(
                    div()
                        .id("settings-contour-field")
                        .debug_selector(|| "settings-contour-field".into())
                        .w(px(width))
                        .h(px(height))
                        .relative()
                        .overflow_hidden()
                        .child(heatmap),
                ),
        )
        .child(
            div()
                .flex()
                .child(div().w(px(gutter)).flex_none())
                .child(render_axis(&x, &frequency, width, &axis_theme)),
        )
        .when(options.colorbar, |el| {
            el.child(
                div().flex().flex_col().gap(px(gap)).child(
                    div()
                        .id("settings-contour-scale")
                        .debug_selector(|| "settings-contour-scale".into())
                        .role(Role::Group)
                        .aria_label("SPL color scale")
                        .child(render_contour_colorbar(
                            ColorbarLayout::new(options, width, width, font, 12.0, None),
                            true,
                            ColorbarColors::Contour(colors),
                            theme,
                        )),
                ),
            )
        })
}

fn statistics_preview(options: GraphDisplayOptions, width: f32, theme: &Theme) -> Div {
    let series = [
        ("Bookshelf", [1, 3, 5, 4, 1, 0]),
        ("Floorstanding", [0, 1, 2, 4, 5, 2]),
    ];
    let chart = Chart {
        x: Axis {
            label: "Preference score",
            scale: Scale::Linear,
            domain: (2.0, 8.0),
        },
        y: Axis {
            label: "Speakers",
            scale: Scale::Linear,
            domain: (0.0, 6.0),
        },
        sample_count: series.iter().flat_map(|(_, counts)| counts).sum(),
        series: series
            .into_iter()
            .map(|(label, counts)| Series {
                label: label.into(),
                marks: Marks::Bins {
                    metric: Metric::Score,
                    bins: (2..8)
                        .zip(counts)
                        .map(|(lower, count)| Bin {
                            lower: f64::from(lower),
                            upper: f64::from(lower + 1),
                            members: (0..count)
                                .map(|_| Member {
                                    name: String::new(),
                                    value: f64::from(lower) + 0.5,
                                })
                                .collect(),
                        })
                        .collect(),
                },
            })
            .collect(),
        frontier: Vec::new(),
    };
    render_chart(
        Rc::new(chart),
        ChartDisplay {
            width,
            full_height: None,
            theme,
            options,
            viewport: Default::default(),
            active_contact: Default::default(),
            selected: None,
        },
        |_, _| {},
        |_, _| false,
    )
}
