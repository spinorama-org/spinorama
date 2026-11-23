//! Combined EQ summary using the underlying response and histogram data.

use super::*;
use anyhow::ensure;

pub(super) const MEASUREMENT: &str = "filters_auto_eq";
const PANELS: [(&str, bool); 16] = [
    ("filters_eq", false),
    ("filters_eq_full", false),
    ("filters_spin_noeq", false),
    ("filters_spin_auto", false),
    ("filters_on_noeq", false),
    ("filters_on_auto", false),
    ("filters_on_hist_fullrange", true),
    ("filters_on_hist_midrange", true),
    ("filters_lw_noeq", false),
    ("filters_lw_auto", false),
    ("filters_lw_hist_fullrange", true),
    ("filters_lw_hist_midrange", true),
    ("filters_pir_noeq", false),
    ("filters_pir_auto", false),
    ("filters_pir_hist_fullrange", true),
    ("filters_pir_hist_midrange", true),
];

pub(super) fn load(directory: &Path) -> Result<Vec<Vec<u8>>> {
    PANELS
        .iter()
        .map(|(name, histogram)| {
            let path = if *histogram {
                directory.to_path_buf()
            } else {
                directory.join("traces")
            }
            .join(format!("{name}.json"));
            std::fs::read(&path).with_context(|| format!("reading {}", path.display()))
        })
        .collect()
}

pub(super) fn render(
    text: &str,
    inputs: &[Vec<u8>],
    name: &str,
    width: u32,
    source: &str,
    opts: &RenderOptions,
) -> Result<Vec<u8>> {
    ensure!(inputs.len() == PANELS.len(), "incomplete EQ summary");
    let layout: Value = serde_json::from_str(text)?;
    let titles = layout["layout"]["annotations"]
        .as_array()
        .context("missing summary labels")?;
    ensure!(titles.len() >= PANELS.len(), "incomplete summary labels");
    let height = width * 17 / 10;
    let background = if opts.dark {
        Rgb([20, 20, 20])
    } else {
        Rgb([255, 255, 255])
    };
    let ink = opts.font_color.unwrap_or(if opts.dark {
        Rgb([225, 225, 225])
    } else {
        TEXT
    });
    let grid = if opts.dark {
        Rgb([70, 70, 70])
    } else {
        Rgb([210, 210, 210])
    };
    let mut image = RgbImage::from_pixel(width, height, background);
    let font = load_font(opts.font_family);
    let font_px = ((width / 100).max(12) as f32 + f32::from(opts.font_delta)).max(7.0);
    let left = 35.0 + f64::from(opts.margins[0]);
    let right = f64::from(width) - 30.0 - f64::from(opts.margins[1]);
    let top = 55.0 + f64::from(opts.margins[2]);
    let bottom = f64::from(height) - 30.0 - f64::from(opts.margins[3]);
    ensure!(
        right - left > 300.0 && bottom - top > 900.0,
        "margins leave no space for EQ summary"
    );
    if let Some(font) = &font {
        let title = format!("{name} (autoEQ)");
        draw_text(
            &mut image,
            font,
            &title,
            fit_text(font, &title, font_px * 1.4, right - left),
            left,
            30.0,
            ink,
        );
    }
    let cell_w = (right - left) / 2.0;
    // Match the original eight-row EQ report: spin plots are tallest and
    // histogram rows are compact.
    let row_weights = [0.15, 0.20, 0.15, 0.066, 0.15, 0.066, 0.15, 0.066];
    let weight_sum: f64 = row_weights.iter().sum();
    let colors = opts.palette.colors().unwrap_or(vec![
        Rgb([31, 119, 180]),
        Rgb([214, 39, 40]),
        Rgb([44, 140, 64]),
        Rgb([148, 75, 175]),
        Rgb([210, 110, 20]),
        Rgb([20, 140, 150]),
        Rgb([140, 80, 45]),
        Rgb([190, 55, 120]),
    ]);
    let color = |index: usize| {
        if !opts.colorful {
            if opts.dark {
                Rgb([235, 235, 235])
            } else {
                SINGLE_COLOR
            }
        } else if opts.dark {
            Rgb(colors[index % colors.len()]
                .0
                .map(|v| (u16::from(v) + (255 - u16::from(v)) * 2 / 5) as u8))
        } else {
            colors[index % colors.len()]
        }
    };
    for (index, ((_, is_histogram), bytes)) in PANELS.iter().zip(inputs).enumerate() {
        let column = index % 2;
        let row = index / 2;
        let side_legend = opts.legend
            && matches!(
                opts.legend_position,
                LegendPosition::Left | LegendPosition::Right
            );
        let side_width = if side_legend { cell_w * 0.23 } else { 0.0 };
        let x0 = left
            + column as f64 * cell_w
            + 40.0
            + if opts.legend_position == LegendPosition::Left {
                side_width
            } else {
                0.0
            };
        let x1 = left + (column + 1) as f64 * cell_w
            - 20.0
            - if opts.legend_position == LegendPosition::Right {
                side_width
            } else {
                0.0
            };
        let row_start = top + (bottom - top) * row_weights[..row].iter().sum::<f64>() / weight_sum;
        let row_end = row_start + (bottom - top) * row_weights[row] / weight_sum;
        let row_height = row_end - row_start;
        let top_padding = if *is_histogram {
            row_height * 0.18
        } else {
            30.0
        };
        let bottom_padding = if *is_histogram {
            row_height * 0.22
        } else {
            35.0
        };
        let legend_padding = if *is_histogram {
            row_height * 0.15
        } else {
            40.0
        };
        let y0 = row_start
            + top_padding
            + if opts.legend && opts.legend_position == LegendPosition::Top {
                legend_padding
            } else {
                0.0
            };
        let y1 = row_end - bottom_padding;
        let mut legend = Vec::new();
        if let Some(font) = &font {
            let title = titles[index]["text"].as_str().unwrap_or("");
            draw_text(
                &mut image,
                font,
                title,
                fit_text(font, title, font_px, cell_w - 30.0),
                x0,
                y0 - if opts.legend && opts.legend_position == LegendPosition::Top {
                    legend_padding + 18.0
                } else {
                    12.0
                },
                ink,
            );
        }
        if opts.grid && *is_histogram {
            for tick in 0..=4 {
                let t = f64::from(tick) / 4.0;
                draw_segment(
                    &mut image,
                    (x0, y0 + t * (y1 - y0)),
                    (x1, y0 + t * (y1 - y0)),
                    grid,
                    0.7,
                );
            }
        }
        if let Some(font) = &font {
            draw_axis_title(
                &mut image,
                font,
                if *is_histogram { "Count" } else { "SPL (dB)" },
                font_px * 0.7,
                x0 - 31.0,
                (y0 + y1) / 2.0,
                (false, ink, background),
            );
        }
        if *is_histogram {
            let value: Value = serde_json::from_slice(bytes)?;
            let traces = value["data"].as_array().context("missing histogram")?;
            ensure!(
                !traces.is_empty() && traces.len() <= 8,
                "invalid histogram series"
            );
            let labels = traces[0]["x"]
                .as_array()
                .context("missing histogram labels")?;
            ensure!(
                !labels.is_empty() && labels.len() <= 100,
                "invalid histogram labels"
            );
            let mut values = Vec::new();
            let mut max_count = 0.0_f64;
            for (series_index, trace) in traces.iter().enumerate() {
                legend.push((
                    trace["name"].as_str().unwrap_or("").to_owned(),
                    series_index,
                    false,
                ));
                let counts = trace["y"].as_array().context("missing histogram counts")?;
                ensure!(
                    trace["type"] == "bar"
                        && trace["x"] == traces[0]["x"]
                        && counts.len() == labels.len(),
                    "invalid histogram data"
                );
                let row: Vec<_> = counts
                    .iter()
                    .map(|v| v.as_f64().unwrap_or(f64::NAN))
                    .collect();
                ensure!(
                    row.iter().all(|v| v.is_finite() && *v >= 0.0),
                    "invalid histogram counts"
                );
                max_count = row.iter().copied().fold(max_count, f64::max);
                values.push(row);
            }
            let maximum = (max_count * 1.1).max(1.0);
            if let Some(font) = &font {
                for (label, y) in [("0".to_owned(), y1), (format!("{maximum:.0}"), y0)] {
                    draw_text(
                        &mut image,
                        font,
                        &label,
                        font_px * 0.8,
                        x0 - 5.0 - text_width(font, &label, font_px * 0.8),
                        y + 4.0,
                        ink,
                    );
                }
            }
            let group = (x1 - x0) / labels.len() as f64;
            let bar = group * 0.8 / values.len() as f64;
            for (i, counts) in values.iter().enumerate() {
                for (j, count) in counts.iter().enumerate() {
                    let start = x0 + group * (j as f64 + 0.1) + i as f64 * bar;
                    let bar_top = y1 - (y1 - y0) * count / maximum;
                    for y in bar_top as u32..y1 as u32 {
                        for x in start as u32..(start + bar * 0.88) as u32 {
                            if opts.colorful || i % 2 == 0 || (x + y) % 10 < 5 {
                                image.put_pixel(x, y, color(i));
                            }
                        }
                    }
                }
            }
            if let Some(font) = &font {
                for (i, label) in labels.iter().enumerate() {
                    let label = label.as_str().unwrap_or("");
                    let size = fit_text(font, label, font_px * 0.8, group - 2.0);
                    draw_text(
                        &mut image,
                        font,
                        label,
                        size,
                        x0 + (i as f64 + 0.5) * group - text_width(font, label, size) / 2.0,
                        y1 + 14.0,
                        ink,
                    );
                }
            }
        } else {
            let bundle = parse_bundle(std::str::from_utf8(bytes)?)?;
            let freq = bundle.freqs();
            ensure!(!freq.is_empty(), "invalid response bundle");
            let mut range = axis_range(&[&bundle], "y").unwrap_or((-45.0, 5.0));
            if index < 2 {
                range = eq_response_range(&[&bundle]);
            } else if matches!(index, 4 | 5 | 8 | 9 | 12 | 13) {
                let other = parse_bundle(std::str::from_utf8(&inputs[index ^ 1])?)?;
                let (min, max) = [&bundle, &other]
                    .into_iter()
                    .flat_map(|item| &item.traces)
                    .filter(|trace| trace.axis == "y" && trace.polygon.is_empty())
                    .flat_map(|trace| &trace.values)
                    .copied()
                    .filter(|value| value.is_finite())
                    .fold((-10.0_f64, 5.0_f64), |(min, max), value| {
                        (min.min(value), max.max(value))
                    });
                range = (
                    ((min / 5.0).floor() * 5.0).max(-15.0),
                    ((max / 5.0).ceil() * 5.0).min(20.0),
                );
            }
            if index >= 2
                && let Some(span) = opts.spl_range_db
            {
                range.0 = range.1 - span;
            }
            let ticks = nice_ticks(range.0, range.1);
            let tick_stride = if ticks.len() > 6 { 2 } else { 1 };
            for tick in ticks.into_iter().step_by(tick_stride) {
                let y = y1 - (tick - range.0) / (range.1 - range.0) * (y1 - y0);
                if opts.grid {
                    draw_segment(&mut image, (x0, y), (x1, y), grid, 0.7);
                }
                if let Some(font) = &font {
                    let label = fmt_tick(tick);
                    draw_text(
                        &mut image,
                        font,
                        &label,
                        font_px * 0.8,
                        x0 - 5.0 - text_width(font, &label, font_px * 0.8),
                        y + 4.0,
                        ink,
                    );
                }
            }
            let y2 = (-5.0, 45.0);
            if let Some(font) = &font
                && bundle
                    .visible_traces(opts, false)
                    .iter()
                    .any(|trace| trace.axis == "y2")
            {
                let (min, max) = di_display_range(&[&bundle], y2);
                let mut tick = min;
                while tick <= max {
                    let label = fmt_tick(tick);
                    let y = y1 - (tick - y2.0) / (y2.1 - y2.0) * (y1 - y0);
                    draw_text(
                        &mut image,
                        font,
                        &label,
                        font_px * 0.7,
                        x1 + 3.0,
                        y + 4.0,
                        ink,
                    );
                    tick += 5.0;
                }
                if column == 1 {
                    let center = y1 - ((min + max) / 2.0 - y2.0) / (y2.1 - y2.0) * (y1 - y0);
                    draw_axis_title(
                        &mut image,
                        font,
                        "DI (dB)",
                        font_px * 0.7,
                        x1 + 25.0,
                        center,
                        (true, ink, background),
                    );
                }
            }
            let map_x = |frequency: f64| {
                x0 + (frequency.ln() - bundle.freq_min.ln())
                    / (bundle.freq_max.ln() - bundle.freq_min.ln())
                    * (x1 - x0)
            };
            let map_y = |value: f64, limits: (f64, f64)| {
                y1 - (value - limits.0) / (limits.1 - limits.0) * (y1 - y0)
            };
            for (trace_index, trace) in bundle.visible_traces(opts, false).iter().enumerate() {
                if trace.show_legend {
                    legend.push((trace.name.clone(), trace_index, !trace.polygon.is_empty()));
                }
                let limits = if trace.axis == "y2" { y2 } else { range };
                if !trace.polygon.is_empty() {
                    let polygon: Vec<_> = trace
                        .polygon
                        .iter()
                        .filter(|p| p[0].is_finite() && p[0] > 0.0 && p[1].is_finite())
                        .map(|p| (map_x(p[0]).clamp(x0, x1), map_y(p[1], limits).clamp(y0, y1)))
                        .collect();
                    let shade = Rgb([150, 150, 150]);
                    annotations::fill_zone(&mut image, &polygon, shade, trace.opacity.min(0.25));
                    continue;
                }
                let values = smooth_octaves(
                    &trace.values,
                    bundle.points,
                    bundle.freq_min,
                    bundle.freq_max,
                    opts.smooth_oct,
                );
                let points: Vec<_> = freq
                    .iter()
                    .zip(values)
                    .map(|(f, v)| {
                        if v.is_finite() {
                            (map_x(*f), map_y(v, limits))
                        } else {
                            (f64::NAN, f64::NAN)
                        }
                    })
                    .collect();
                let clipped = clip_vertical(&points, y0, y1);
                draw_polyline(&mut image, &clipped, color(trace_index), trace.dashed, 1.1);
                if opts.markers
                    && let Some(marker) = marker_for(&trace.name)
                {
                    for point in points
                        .iter()
                        .step_by(80)
                        .filter(|p| p.0.is_finite() && p.1 >= y0 && p.1 <= y1)
                    {
                        draw_marker(
                            &mut image,
                            point.0,
                            point.1,
                            2.0,
                            marker,
                            color(trace_index),
                        );
                    }
                }
            }
            if let Some(font) = &font {
                for (frequency, label) in [
                    (50.0, "50"),
                    (100.0, "100"),
                    (200.0, "200"),
                    (500.0, "500"),
                    (1000.0, "1k"),
                    (2000.0, "2k"),
                    (5000.0, "5k"),
                    (10000.0, "10k"),
                ] {
                    if frequency >= bundle.freq_min && frequency <= bundle.freq_max {
                        if opts.grid {
                            let x = map_x(frequency);
                            draw_segment(&mut image, (x, y0), (x, y1), grid, 0.7);
                        }
                        draw_text(
                            &mut image,
                            font,
                            label,
                            font_px * 0.8,
                            map_x(frequency) - 10.0,
                            y1 + 14.0,
                            ink,
                        );
                    }
                }
            }
        }
        if opts.legend
            && let Some(font) = &font
            && !legend.is_empty()
        {
            let slot = if side_legend {
                side_width - 40.0
            } else {
                (x1 - x0) / legend.len() as f64
            };
            for (i, (label, color_index, is_band)) in legend.iter().enumerate() {
                let (x, y) = match opts.legend_position {
                    LegendPosition::Top => (x0 + i as f64 * slot, y0 - 26.0),
                    LegendPosition::Left => (x0 - side_width, y0 + 10.0 + i as f64 * 13.0),
                    LegendPosition::Right => (x1 + 25.0, y0 + 10.0 + i as f64 * 13.0),
                    LegendPosition::Default | LegendPosition::Bottom => {
                        (x0 + i as f64 * slot, y1 + 29.0)
                    }
                };
                let x = x + opts.legend_offset[0] * (x1 - x0);
                let y = y - opts.legend_offset[1] * (y1 - y0);
                draw_segment(
                    &mut image,
                    (x, y - 3.0),
                    (x + 8.0, y - 3.0),
                    if *is_band {
                        Rgb([150, 150, 150])
                    } else {
                        color(*color_index)
                    },
                    1.5,
                );
                if opts.markers && !is_band {
                    let marker = if *is_histogram && *color_index % 2 == 1 {
                        Marker::Cross
                    } else {
                        marker_for(label).unwrap_or(Marker::Circle)
                    };
                    draw_marker(
                        &mut image,
                        x + 4.0,
                        y - 3.0,
                        1.8,
                        marker,
                        color(*color_index),
                    );
                }
                let label = opts.legend_label.format(label);
                let size = fit_text(font, label, font_px * 0.65, (slot - 12.0).max(1.0));
                draw_text(&mut image, font, label, size, x + 11.0, y, ink);
            }
        }
        draw_segment(&mut image, (x0, y0), (x0, y1), ink, 1.0);
        draw_segment(&mut image, (x0, y1), (x1, y1), ink, 1.0);
    }
    harden(
        &image,
        &format!("graph/{MEASUREMENT}/{name}"),
        &watermark_text(source),
        font.as_ref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn summary_requires_every_panel_and_renders_appearance_changes() {
        let labels: Vec<_> = (0..16)
            .map(|i| json!({"text": format!("Panel {i}")}))
            .collect();
        let layout = json!({"layout": {"annotations": labels}}).to_string();
        let scatter = json!({"points": 3, "freq_min": 20.0, "freq_max": 20000.0, "y_range": [-45.0, 5.0], "traces": [{"name": "On Axis", "y_values": [-10.0, -5.0, 0.0]}]}).to_string();
        let bars = json!({"data": [{"type": "bar", "name": "noEQ", "x": ["0-1", "1-2"], "y": [1, 3]}, {"type": "bar", "name": "autoEQ", "x": ["0-1", "1-2"], "y": [2, 1]}]}).to_string();
        let inputs: Vec<_> = PANELS
            .iter()
            .map(|(_, hist)| {
                if *hist {
                    bars.as_bytes().to_vec()
                } else {
                    scatter.as_bytes().to_vec()
                }
            })
            .collect();
        let opts = RenderOptions::default();
        let image = render(&layout, &inputs, "Example", 900, "Lab", &opts).unwrap();
        let dark = render(
            &layout,
            &inputs,
            "Example",
            900,
            "Lab",
            &RenderOptions {
                dark: true,
                colorful: true,
                ..opts
            },
        )
        .unwrap();
        assert_ne!(image, dark);
        for position in [
            LegendPosition::Top,
            LegendPosition::Left,
            LegendPosition::Right,
        ] {
            assert_ne!(
                image,
                render(
                    &layout,
                    &inputs,
                    "Example",
                    900,
                    "Lab",
                    &RenderOptions {
                        legend_position: position,
                        ..opts
                    }
                )
                .unwrap()
            );
        }
        assert_ne!(
            image,
            render(
                &layout,
                &inputs,
                "Example",
                900,
                "Lab",
                &RenderOptions {
                    legend_label: LegendLabel::Short,
                    legend_offset: [0.1, 0.1],
                    ..opts
                }
            )
            .unwrap()
        );
        assert!(render(&layout, &inputs[..15], "Example", 900, "Lab", &opts).is_err());
    }

    #[test]
    fn changing_panel_data_invalidates_the_summary_cache() {
        let root = std::env::temp_dir().join(format!("summary-graph-test-{}", std::process::id()));
        let directory = root.join("files/Example/Lab/filters");
        std::fs::create_dir_all(directory.join("traces")).unwrap();
        let labels: Vec<_> = (0..16)
            .map(|i| json!({"text": format!("Panel {i}")}))
            .collect();
        std::fs::write(
            directory.join("filters_auto_eq.json"),
            json!({"layout": {"annotations": labels}}).to_string(),
        )
        .unwrap();
        let scatter = json!({"points": 3, "freq_min": 20.0, "freq_max": 20000.0, "y_range": [-45.0, 5.0], "traces": [{"name": "On Axis", "y_values": [-10.0, -5.0, 0.0]}]}).to_string();
        let bars =
            json!({"data": [{"type": "bar", "name": "noEQ", "x": ["0-1", "1-2"], "y": [1, 3]}]})
                .to_string();
        for (name, hist) in PANELS {
            let parent = if hist {
                directory.clone()
            } else {
                directory.join("traces")
            };
            std::fs::write(
                parent.join(format!("{name}.json")),
                if hist { &bars } else { &scatter },
            )
            .unwrap();
        }
        let state = CompareState::new(root.join("cache"));
        let query: HashMap<String, String> = [
            ("speaker", "Example"),
            ("origin", "Lab"),
            ("version", "filters"),
            ("measurement", MEASUREMENT),
            ("w", "900"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
        let first = serve_graph(&root.join("files"), &state, &query).expect("first summary");
        assert!(
            serve_graph(&root.join("files"), &state, &query)
                .expect("cached summary")
                .cache_hit
        );
        std::fs::write(
            directory.join("filters_on_hist_fullrange.json"),
            bars.replace("[1,3]", "[2,3]"),
        )
        .unwrap();
        let changed = serve_graph(&root.join("files"), &state, &query).expect("updated summary");
        assert!(!changed.cache_hit);
        assert_ne!(first.body, changed.body);
        std::fs::remove_dir_all(root).unwrap();
    }
}
