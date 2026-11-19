//! EQ deviation histograms rendered from private bar-graph data.

use super::*;
use anyhow::ensure;

pub(super) fn render(
    text: &str,
    name: &str,
    graph: &str,
    width: u32,
    source: &str,
    opts: &RenderOptions,
) -> Result<Vec<u8>> {
    let value: Value = serde_json::from_str(text)?;
    let series = value["data"]
        .as_array()
        .context("missing histogram series")?;
    ensure!(
        !series.is_empty() && series.len() <= 8,
        "invalid histogram series count"
    );
    let labels = series[0]["x"]
        .as_array()
        .context("missing histogram labels")?;
    ensure!(
        !labels.is_empty() && labels.len() <= 100 && labels.iter().all(Value::is_string),
        "invalid histogram labels"
    );
    let mut counts = Vec::with_capacity(series.len());
    let mut max_count = 0.0_f64;
    for trace in series {
        ensure!(
            trace["type"] == "bar" && trace["x"] == series[0]["x"],
            "invalid histogram categories"
        );
        let values = trace["y"].as_array().context("missing histogram counts")?;
        ensure!(
            values.len() == labels.len(),
            "invalid histogram count length"
        );
        let values: Vec<_> = values
            .iter()
            .map(|value| value.as_f64().unwrap_or(f64::NAN))
            .collect();
        ensure!(
            values
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0),
            "invalid histogram counts"
        );
        max_count = values.iter().copied().fold(max_count, f64::max);
        counts.push(values);
    }
    let height = width * 2 / 3;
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
        Rgb([75, 75, 75])
    } else {
        Rgb([210, 210, 210])
    };
    let mut image = RgbImage::from_pixel(width, height, background);
    let side = opts.legend
        && matches!(
            opts.legend_position,
            LegendPosition::Left | LegendPosition::Right
        );
    let left = 90.0
        + f64::from(opts.margins[0])
        + if side && opts.legend_position == LegendPosition::Left {
            155.0
        } else {
            0.0
        };
    let right = f64::from(width)
        - 45.0
        - f64::from(opts.margins[1])
        - if side && opts.legend_position == LegendPosition::Right {
            155.0
        } else {
            0.0
        };
    let top = 85.0
        + f64::from(opts.margins[2])
        + if opts.legend && opts.legend_position == LegendPosition::Top {
            40.0
        } else {
            0.0
        };
    let bottom = f64::from(height)
        - if opts.legend && !side && opts.legend_position != LegendPosition::Top {
            135.0
        } else {
            95.0
        }
        - f64::from(opts.margins[3]);
    ensure!(
        right - left > 100.0 && bottom - top > 100.0,
        "margins leave no space for histogram"
    );
    let maximum = (max_count * 1.1).max(1.0);
    let font = load_font(opts.font_family);
    let font_px = ((width / 80).max(15) as f32 + f32::from(opts.font_delta)).max(8.0);
    let title = value["layout"]["title"]["text"]
        .as_str()
        .unwrap_or("EQ deviation histogram");
    if let Some(font) = &font {
        let title = format!("{title} — {name}");
        draw_text(
            &mut image,
            font,
            &title,
            fit_text(font, &title, font_px * 1.25, right - left),
            left,
            34.0,
            ink,
        );
    }
    for tick in 0..=5 {
        let fraction = f64::from(tick) / 5.0;
        let y = bottom - (bottom - top) * fraction;
        if opts.grid {
            draw_segment(&mut image, (left, y), (right, y), grid, 1.0);
        }
        if let Some(font) = &font {
            let label = format!("{:.0}", maximum * fraction);
            draw_text(
                &mut image,
                font,
                &label,
                font_px,
                left - 8.0 - text_width(font, &label, font_px),
                y + f64::from(font_px) / 3.0,
                ink,
            );
        }
    }
    let group_width = (right - left) / labels.len() as f64;
    let bar_width = group_width * 0.75 / series.len() as f64;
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
    let color_for = |index: usize| {
        if !opts.colorful {
            if opts.dark {
                Rgb([225, 225, 225])
            } else {
                Rgb([35, 35, 35])
            }
        } else if opts.dark {
            Rgb(colors[index % colors.len()]
                .0
                .map(|v| (u16::from(v) + (255 - u16::from(v)) * 2 / 5) as u8))
        } else {
            colors[index % colors.len()]
        }
    };
    for (index, values) in counts.iter().enumerate() {
        let color = color_for(index);
        for (column, count) in values.iter().enumerate() {
            let x0 = left + group_width * (column as f64 + 0.125) + bar_width * index as f64;
            let x1 = x0 + bar_width * 0.9;
            let y0 = bottom - (bottom - top) * count / maximum;
            for y in y0.ceil().max(top) as u32..bottom as u32 {
                for x in x0.ceil().max(left) as u32..x1.floor().min(right) as u32 {
                    if opts.colorful || index % 2 == 0 || (x + y) % 12 < 6 {
                        image.put_pixel(x, y, color);
                    }
                }
            }
        }
    }
    draw_segment(&mut image, (left, bottom), (right, bottom), ink, 1.5);
    draw_segment(&mut image, (left, top), (left, bottom), ink, 1.5);
    if let Some(font) = &font {
        for (i, label) in labels.iter().enumerate() {
            let label = label.as_str().unwrap_or_default();
            let size = fit_text(font, label, font_px, group_width - 4.0);
            let x = left + group_width * (i as f64 + 0.5) - text_width(font, label, size) / 2.0;
            draw_text(&mut image, font, label, size, x, bottom + 24.0, ink);
        }
        draw_axis_title(
            &mut image,
            font,
            "Count",
            font_px,
            22.0,
            (top + bottom) / 2.0,
            (false, ink, background),
        );
        let xlabel = "Absolute deviation (dB)";
        draw_text(
            &mut image,
            font,
            xlabel,
            font_px,
            (left + right - text_width(font, xlabel, font_px)) / 2.0,
            bottom + 52.0,
            ink,
        );
        if opts.legend {
            let start = (left + right) / 2.0 - series.len() as f64 * 80.0;
            for (index, trace) in series.iter().enumerate() {
                let (x, y) = match opts.legend_position {
                    LegendPosition::Top => (start + index as f64 * 160.0, top - 28.0),
                    LegendPosition::Left => (left - 145.0, top + 25.0 + index as f64 * 26.0),
                    LegendPosition::Right => (right + 20.0, top + 25.0 + index as f64 * 26.0),
                    LegendPosition::Default | LegendPosition::Bottom => {
                        (start + index as f64 * 160.0, bottom + 82.0)
                    }
                };
                let x = x + opts.legend_offset[0] * (right - left);
                let y = y - opts.legend_offset[1] * (bottom - top);
                draw_segment(&mut image, (x, y), (x + 20.0, y), color_for(index), 4.0);
                if !opts.colorful && index % 2 == 1 {
                    draw_marker(&mut image, x + 10.0, y, 4.0, Marker::Cross, background);
                }
                draw_text(
                    &mut image,
                    font,
                    opts.legend_label
                        .format(trace["name"].as_str().unwrap_or_default()),
                    font_px,
                    x + 26.0,
                    y + f64::from(font_px) / 3.0,
                    ink,
                );
            }
        }
    }
    harden(
        &image,
        &format!("graph/{graph}/{name}"),
        &watermark_text(source),
        font.as_ref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_options_change_images_and_invalid_counts_fail() {
        let data = r#"{"data":[{"type":"bar","name":"noEQ","x":["0-1","1-2"],"y":[1,3]},{"type":"bar","name":"autoEQ","x":["0-1","1-2"],"y":[2,1]}]}"#;
        let opts = RenderOptions::default();
        let image = render(
            data,
            "Example",
            "filters_on_hist_fullrange",
            900,
            "Lab",
            &opts,
        )
        .unwrap();
        let dark = render(
            data,
            "Example",
            "filters_on_hist_fullrange",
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
                    data,
                    "Example",
                    "filters_on_hist_fullrange",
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
                data,
                "Example",
                "filters_on_hist_fullrange",
                900,
                "Lab",
                &RenderOptions {
                    legend_offset: [0.1, 0.1],
                    ..opts
                }
            )
            .unwrap()
        );
        assert!(
            render(
                &data.replace("[2,1]", "[-2,1]"),
                "Example",
                "hist",
                900,
                "Lab",
                &opts
            )
            .is_err()
        );
    }
}
