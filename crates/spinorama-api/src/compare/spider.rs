//! EQ improvement scores, shown on a categorical polar chart.
use super::*;
use anyhow::ensure;

pub(super) fn render(text: &str, name: &str, width: u32, opts: &RenderOptions) -> Result<Vec<u8>> {
    let value: Value = serde_json::from_str(text)?;
    let traces = value["data"].as_array().context("missing spider scores")?;
    ensure!(
        !traces.is_empty() && traces.len() <= 20,
        "invalid spider traces"
    );
    let categories = traces[0]["theta"]
        .as_array()
        .context("missing spider categories")?;
    ensure!(
        (3..=20).contains(&categories.len()),
        "invalid spider categories"
    );
    for trace in traces {
        ensure!(
            trace["theta"].as_array() == Some(categories),
            "incompatible spider categories"
        );
        ensure!(
            trace["r"]
                .as_array()
                .is_some_and(|r| r.len() == categories.len()),
            "invalid spider scores"
        );
    }
    let height = width * 4 / 5;
    let background = if opts.dark {
        Rgb([20, 20, 20])
    } else {
        Rgb([255, 255, 255])
    };
    let axis = if opts.dark {
        Rgb([185, 185, 185])
    } else {
        Rgb([80, 80, 80])
    };
    let grid = if opts.dark {
        Rgb([90, 90, 90])
    } else {
        Rgb([200, 200, 200])
    };
    let ink = opts.font_color.unwrap_or(axis);
    let mut image = RgbImage::from_pixel(width, height, background);
    let left = 65.0 + f64::from(opts.margins[0]);
    let right = f64::from(width) - 65.0 - f64::from(opts.margins[1]);
    let top = 70.0 + f64::from(opts.margins[2]);
    let bottom = f64::from(height) - 70.0 - f64::from(opts.margins[3]);
    ensure!(
        right > left && bottom > top,
        "margins leave no space for spider chart"
    );
    let side = opts.legend
        && matches!(
            opts.legend_position,
            LegendPosition::Left | LegendPosition::Right
        );
    let center = (
        left + (right - left)
            * if side && opts.legend_position == LegendPosition::Left {
                0.62
            } else if side {
                0.38
            } else {
                0.5
            },
        (top + bottom) / 2.0,
    );
    let radius = ((right - left) * if side { 0.26 } else { 0.34 }).min((bottom - top) * 0.38);
    ensure!(radius > 20.0, "margins leave no space for spider chart");
    let point = |index: usize, scale: f64| {
        let angle = std::f64::consts::TAU * index as f64 / categories.len() as f64;
        (
            center.0 + radius * scale * angle.sin(),
            center.1 - radius * scale * angle.cos(),
        )
    };
    let font = load_font(opts.font_family);
    let font_px = ((width / 80).max(15) as f32 + f32::from(opts.font_delta)).max(8.0);
    if let Some(font) = &font {
        let title = format!("Improvements made by EQ for {name}");
        draw_text(
            &mut image,
            font,
            &title,
            fit_text(font, &title, font_px * 1.25, right - left),
            left,
            30.0,
            ink,
        );
    }
    for ring in 1..=5 {
        if !opts.grid && ring != 5 {
            continue;
        }
        let points: Vec<_> = (0..=categories.len())
            .map(|i| point(i % categories.len(), f64::from(ring) / 5.0))
            .collect();
        draw_polyline(
            &mut image,
            &points,
            if ring == 5 { axis } else { grid },
            false,
            1.0,
        );
        if opts.grid
            && ring < 5
            && let Some(font) = &font
        {
            let label = format!("{:.1}", f64::from(ring) / 5.0);
            let at = point(0, f64::from(ring) / 5.0);
            draw_text(
                &mut image,
                font,
                &label,
                font_px * 0.7,
                at.0 + 5.0,
                at.1 - 3.0,
                ink,
            );
        }
    }
    for (index, category) in categories.iter().enumerate() {
        if opts.grid {
            draw_segment(&mut image, center, point(index, 1.0), grid, 1.0);
        }
        if let (Some(font), Some(label)) = (&font, category.as_str()) {
            let at = point(index, 1.15);
            let size = fit_text(font, label, font_px, radius * 0.6);
            draw_text(
                &mut image,
                font,
                label,
                size,
                at.0 - text_width(font, label, size) / 2.0,
                at.1 + f64::from(size) * 0.3,
                ink,
            );
        }
    }
    let markers = [
        Marker::Circle,
        Marker::Square,
        Marker::Diamond,
        Marker::TriangleUp,
        Marker::Cross,
    ];
    for (index, trace) in traces.iter().enumerate() {
        let label = trace["name"].as_str().unwrap_or("Score");
        let color = if opts.colorful {
            let chosen = opts
                .palette
                .colors()
                .map_or(SPEAKER_COLORS[index % SPEAKER_COLORS.len()], |colors| {
                    colors[index % colors.len()]
                });
            if opts.dark {
                Rgb(chosen
                    .0
                    .map(|v| (u16::from(v) + (255 - u16::from(v)) * 2 / 5) as u8))
            } else {
                chosen
            }
        } else if opts.dark {
            Rgb([235, 235, 235])
        } else {
            SINGLE_COLOR
        };
        let scores = trace["r"].as_array().expect("validated scores");
        let points: Vec<_> = scores
            .iter()
            .enumerate()
            .map(|(i, v)| point(i, v.as_f64().unwrap_or(0.0).clamp(0.0, 1.0)))
            .collect();
        if opts.colorful {
            annotations::fill_zone(&mut image, &points, color, 0.12);
        }
        let mut outline = points.clone();
        outline.push(points[0]);
        draw_polyline(&mut image, &outline, color, false, 2.0);
        if opts.markers {
            for p in &points {
                draw_marker(
                    &mut image,
                    p.0,
                    p.1,
                    4.0,
                    markers[index % markers.len()],
                    color,
                );
            }
        }
        if opts.legend
            && let Some(font) = &font
        {
            let (x, y) = match opts.legend_position {
                LegendPosition::Left => (left, top + 30.0 + index as f64 * 24.0),
                LegendPosition::Right => (right - 140.0, top + 30.0 + index as f64 * 24.0),
                LegendPosition::Top => (left + index as f64 * 170.0, top + 10.0),
                LegendPosition::Default | LegendPosition::Bottom => {
                    (left + index as f64 * 170.0, bottom + 40.0)
                }
            };
            let x = x + opts.legend_offset[0] * (right - left);
            let y = y - opts.legend_offset[1] * (bottom - top);
            draw_segment(&mut image, (x, y), (x + 20.0, y), color, 2.0);
            if opts.markers {
                draw_marker(
                    &mut image,
                    x + 10.0,
                    y,
                    4.0,
                    markers[index % markers.len()],
                    color,
                );
            }
            let label = opts.legend_label.format(label);
            draw_text(
                &mut image,
                font,
                label,
                fit_text(font, label, font_px * 0.85, 140.0),
                x + 25.0,
                y + 5.0,
                ink,
            );
        }
    }
    harden(
        &image,
        &format!("graph/spider/{name}"),
        WATERMARK_TEXT,
        font.as_ref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spider_uses_score_categories_and_preferences() {
        let input = r#"{"data":[{"name":"Reference","theta":["Score","LFX","NBD"],"r":[0.8,0.7,0.9]},{"name":"EQ","theta":["Score","LFX","NBD"],"r":[0.9,0.8,0.95]}]}"#;
        let black = RenderOptions::default();
        let color = RenderOptions {
            dark: true,
            colorful: true,
            ..black
        };
        assert_ne!(
            render(input, "Example", 900, &black).unwrap(),
            render(input, "Example", 900, &color).unwrap()
        );
        assert!(
            render(
                &input.replace("[0.9,0.8,0.95]", "[0.9]"),
                "Example",
                900,
                &black
            )
            .is_err()
        );
    }
}
