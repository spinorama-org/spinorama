//! Renders four polar directivity panels from private radar data.

use super::*;
use anyhow::ensure;

struct RadarTrace {
    name: String,
    angles: Vec<f64>,
    levels: Vec<f64>,
    panel: usize,
    color: Option<Rgb<u8>>,
}

fn parse(text: &str) -> Result<Vec<RadarTrace>> {
    let value: Value = serde_json::from_str(text)?;
    let data = value["data"].as_array().context("missing radar traces")?;
    ensure!(data.len() <= 100, "too many radar traces");
    data.iter()
        .map(|trace| {
            ensure!(trace["type"] == "scatterpolar", "invalid radar trace type");
            let values = |key: &str| -> Result<Vec<f64>> {
                Ok(trace[key]
                    .as_array()
                    .with_context(|| format!("missing {key} values"))?
                    .iter()
                    .map(|value| value.as_f64().unwrap_or(f64::NAN))
                    .collect())
            };
            let angles = values("theta")?;
            let levels = values("r")?;
            ensure!(
                angles.len() == levels.len() && angles.len() >= 2 && angles.len() <= 10_000,
                "invalid radar data lengths"
            );
            let panel = match trace["subplot"].as_str().unwrap_or("polar") {
                "polar" => 0,
                "polar2" => 1,
                "polar3" => 2,
                "polar4" => 3,
                _ => anyhow::bail!("invalid radar panel"),
            };
            let color = trace["marker"]["color"]
                .as_str()
                .and_then(|s| parse_font_color(Some(&s.to_owned())));
            Ok(RadarTrace {
                name: trace["name"].as_str().unwrap_or("").to_owned(),
                angles,
                levels,
                panel,
                color,
            })
        })
        .collect()
}

fn polar(center: (f64, f64), radius: f64, angle: f64) -> (f64, f64) {
    let radians = angle.to_radians();
    (
        center.0 + radius * radians.sin(),
        center.1 - radius * radians.cos(),
    )
}

pub(super) fn render(
    text: &str,
    name: &str,
    graph: &str,
    width: u32,
    source: &str,
    opts: &RenderOptions,
) -> Result<Vec<u8>> {
    let traces = parse(text)?;
    let stacked = width == 900;
    let height = if stacked { width * 4 } else { width * 6 / 5 };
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
    let (left, right) = (
        55.0 + f64::from(opts.margins[0]),
        f64::from(width) - 55.0 - f64::from(opts.margins[1]),
    );
    let (top, bottom) = (
        55.0 + f64::from(opts.margins[2]),
        f64::from(height) - 50.0 - f64::from(opts.margins[3]),
    );
    ensure!(
        right > left && bottom > top,
        "margins leave no space for radar plots"
    );
    let (cell_w, cell_h) = if stacked {
        (right - left, (bottom - top) / 4.0)
    } else {
        ((right - left) / 2.0, (bottom - top) / 2.0)
    };
    let side_legend = opts.legend
        && matches!(
            opts.legend_position,
            LegendPosition::Left | LegendPosition::Right
        );
    let radius = (cell_w * if side_legend { 0.29 } else { 0.39 })
        .min(cell_h * if stacked { 0.36 } else { 0.31 });
    let font = load_font(opts.font_family);
    let font_px = ((width / 80).max(15) as f32 + f32::from(opts.font_delta)).max(8.0);
    if let Some(font) = &font {
        let title = format!("{graph} for {name}");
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
    const HEADINGS: [&str; 4] = [
        "LOW (100–200 Hz)",
        "MIDHIGH (1600–3150 Hz)",
        "LOWMID (250–500 Hz)",
        "HIGH (4000–8000 Hz)",
    ];
    for (panel, heading) in HEADINGS.iter().enumerate() {
        let (column, row) = if stacked {
            (0, [0, 2, 1, 3][panel])
        } else {
            (panel % 2, panel / 2)
        };
        let center_fraction = match (side_legend, opts.legend_position) {
            (true, LegendPosition::Left) => 0.65,
            (true, LegendPosition::Right) => 0.35,
            _ => 0.5,
        };
        let center = (
            left + (column as f64 + center_fraction) * cell_w,
            top + (row as f64
                + if stacked {
                    0.48
                } else if opts.legend && opts.legend_position == LegendPosition::Top {
                    0.47
                } else {
                    0.40
                })
                * cell_h,
        );
        for ring in 1..=4 {
            if !opts.grid && ring != 4 {
                continue;
            }
            let r = radius * f64::from(ring) / 4.0;
            let points: Vec<_> = (0..=120)
                .map(|step| polar(center, r, f64::from(step) * 3.0))
                .collect();
            draw_polyline(
                &mut image,
                &points,
                if ring == 4 { axis } else { grid },
                false,
                1.0,
            );
        }
        if opts.grid {
            for angle in (0..360).step_by(30) {
                draw_segment(
                    &mut image,
                    center,
                    polar(center, radius, f64::from(angle)),
                    grid,
                    1.0,
                );
            }
        }
        if let Some(font) = &font {
            let size = fit_text(font, heading, font_px, cell_w - 20.0);
            draw_text(
                &mut image,
                font,
                heading,
                size,
                center.0 - text_width(font, heading, size) / 2.0,
                center.1 - radius - 32.0,
                ink,
            );
            for angle in [0, 90, 180, 270] {
                let point = polar(center, radius + 15.0, f64::from(angle));
                let label = if angle > 180 { angle - 360 } else { angle }.to_string();
                draw_text(
                    &mut image,
                    font,
                    &label,
                    font_px * 0.8,
                    point.0 - text_width(font, &label, font_px * 0.8) / 2.0,
                    point.1 + f64::from(font_px) * 0.3,
                    ink,
                );
            }
            if opts.grid {
                for (ring, level) in [(1, -30), (2, -20), (3, -10)] {
                    let y = center.1 - radius * f64::from(ring) / 4.0;
                    draw_text(
                        &mut image,
                        font,
                        &level.to_string(),
                        font_px * 0.7,
                        center.0 + 4.0,
                        y - 3.0,
                        ink,
                    );
                }
            }
        }
        for (index, trace) in traces
            .iter()
            .filter(|trace| trace.panel == panel)
            .enumerate()
        {
            let color = if opts.colorful {
                let chosen = opts
                    .palette
                    .colors()
                    .map(|colors| {
                        let i = if opts.palette == Palette::Klippel {
                            match trace.name.as_str() {
                                "100 Hz" | "2500 Hz" => 0,
                                "125 Hz" | "3150 Hz" => 1,
                                "160 Hz" | "4000 Hz" => 2,
                                "200 Hz" | "5000 Hz" => 3,
                                "250 Hz" | "6000 Hz" => 4,
                                "315 Hz" | "8000 Hz" => 5,
                                "400 Hz" => 6,
                                "500 Hz" => 7,
                                "1600 Hz" => 8,
                                "2000 Hz" => 9,
                                _ => index,
                            }
                        } else {
                            index
                        };
                        colors[i % colors.len()]
                    })
                    .or(trace.color)
                    .unwrap_or_else(|| curve_color(&trace.name));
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
            let points: Vec<_> = trace
                .angles
                .iter()
                .zip(&trace.levels)
                .map(|(&angle, &level)| {
                    if angle.is_finite() && level.is_finite() {
                        polar(
                            center,
                            radius * ((level + 40.0) / 40.0).clamp(0.0, 1.0),
                            angle,
                        )
                    } else {
                        (f64::NAN, f64::NAN)
                    }
                })
                .collect();
            draw_polyline(&mut image, &points, color, false, 1.5);
            if opts.markers {
                let marker = marker_for(&trace.name).unwrap_or(Marker::Circle);
                for point in points
                    .iter()
                    .step_by(6)
                    .filter(|point| point.0.is_finite() && point.1.is_finite())
                {
                    draw_marker(&mut image, point.0, point.1, 3.0, marker, color);
                }
            }
            if opts.legend
                && let Some(font) = &font
            {
                let cell_left = left + column as f64 * cell_w;
                let (x, y) = match opts.legend_position {
                    LegendPosition::Left => {
                        (cell_left + 5.0, center.1 - 30.0 + index as f64 * 20.0)
                    }
                    LegendPosition::Right => (
                        cell_left + cell_w * 0.70,
                        center.1 - 30.0 + index as f64 * 20.0,
                    ),
                    LegendPosition::Top => (
                        cell_left + 15.0 + (index % 2) as f64 * cell_w / 2.0,
                        center.1 - radius - 72.0 + (index / 2) as f64 * 20.0,
                    ),
                    LegendPosition::Default | LegendPosition::Bottom => (
                        cell_left + 15.0 + (index % 2) as f64 * cell_w / 2.0,
                        center.1 + radius + 30.0 + (index / 2) as f64 * 20.0,
                    ),
                };
                let x = x + opts.legend_offset[0] * cell_w;
                let y = y - opts.legend_offset[1] * cell_h;
                draw_segment(&mut image, (x, y), (x + 20.0, y), color, 2.0);
                if opts.markers {
                    draw_marker(
                        &mut image,
                        x + 10.0,
                        y,
                        3.0,
                        marker_for(&trace.name).unwrap_or(Marker::Circle),
                        color,
                    );
                }
                let label = opts.legend_label.format(&trace.name);
                draw_text(
                    &mut image,
                    font,
                    label,
                    fit_text(
                        font,
                        label,
                        font_px * 0.85,
                        cell_w * if side_legend { 0.30 } else { 0.5 } - 40.0,
                    ),
                    x + 25.0,
                    y + f64::from(font_px) * 0.3,
                    ink,
                );
            }
        }
    }
    attributed_webp(&image, &attribution_text(source), font.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radar_variants_change_appearance_and_reject_bad_data() {
        let input = r##"{"data":[{"type":"scatterpolar","name":"100 Hz","subplot":"polar","theta":[-180,-90,0,90,180],"r":[-30,-20,0,-20,-30],"marker":{"color":"#5c77a5"}}]}"##;
        let black = RenderOptions::default();
        let colored = RenderOptions {
            dark: true,
            colorful: true,
            ..black
        };
        let render = |options: &RenderOptions| {
            super::render(input, "Example", "Radar", 900, "Lab", options).unwrap()
        };
        assert_ne!(render(&black), render(&colored));
        for position in [
            LegendPosition::Top,
            LegendPosition::Left,
            LegendPosition::Right,
        ] {
            assert_ne!(
                render(&black),
                render(&RenderOptions {
                    legend_position: position,
                    ..black
                })
            );
        }
        assert_ne!(
            render(&black),
            render(&RenderOptions {
                legend_offset: [0.1, 0.1],
                ..black
            })
        );
        assert!(
            super::render(
                &input.replace("-30,-20,0,-20,-30", "0"),
                "Example",
                "Radar",
                900,
                "Lab",
                &black
            )
            .is_err()
        );
    }
}
