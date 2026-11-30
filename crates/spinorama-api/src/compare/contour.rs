//! Private contour data rendered as lossless public images.

use super::*;
use anyhow::{bail, ensure};

mod globe;
mod surface;

pub(super) use globe::render as render_globe;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum ColorScale {
    #[default]
    Default,
    Viridis,
    Plasma,
    Cool,
    Hot,
    /// Greyscale, forced for licence-restricted measurements.
    Gray,
}

impl ColorScale {
    pub(super) fn parse(value: Option<&String>) -> Self {
        match value.map(String::as_str) {
            Some("viridis") => Self::Viridis,
            Some("plasma") => Self::Plasma,
            Some("cool") => Self::Cool,
            Some("hot") => Self::Hot,
            Some("gray" | "grey") => Self::Gray,
            _ => Self::Default,
        }
    }

    fn color(self, value: f64) -> Rgb<u8> {
        let stops: &[[u8; 3]] = match self {
            Self::Default => &[
                [24, 0, 165],
                [0, 74, 255],
                [0, 152, 255],
                [74, 255, 161],
                [161, 255, 74],
                [255, 255, 0],
                [234, 159, 0],
                [255, 74, 0],
                [253, 14, 13],
            ],
            Self::Viridis => &[
                [68, 1, 84],
                [71, 44, 122],
                [59, 81, 139],
                [44, 113, 142],
                [33, 144, 141],
                [39, 173, 129],
                [92, 200, 99],
                [170, 220, 50],
                [253, 231, 37],
            ],
            Self::Plasma => &[
                [13, 8, 135],
                [75, 3, 161],
                [125, 3, 168],
                [168, 34, 150],
                [203, 70, 121],
                [229, 107, 93],
                [248, 148, 65],
                [253, 195, 40],
                [240, 249, 33],
            ],
            Self::Cool => &[
                [0, 255, 255],
                [64, 191, 255],
                [128, 128, 255],
                [191, 64, 255],
                [255, 0, 255],
            ],
            Self::Hot => &[
                [0, 0, 0],
                [140, 0, 0],
                [255, 40, 0],
                [255, 165, 0],
                [255, 255, 0],
                [255, 255, 255],
            ],
            Self::Gray => &[[0, 0, 0], [255, 255, 255]],
        };
        let position = value.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
        let index = (position.floor() as usize).min(stops.len() - 2);
        let fraction = position - index as f64;
        Rgb(std::array::from_fn(|channel| {
            (f64::from(stops[index][channel]) * (1.0 - fraction)
                + f64::from(stops[index + 1][channel]) * fraction)
                .round() as u8
        }))
    }
}

fn axis(value: &Value, key: &str) -> Result<Vec<f64>> {
    let values: Vec<f64> = serde_json::from_value(value[key].clone())?;
    ensure!(
        values.len() >= 2 && values.len() <= 10_000,
        "invalid {key} axis length"
    );
    ensure!(
        values.iter().all(|v| v.is_finite()) && values.windows(2).all(|v| v[0] < v[1]),
        "invalid {key} axis"
    );
    Ok(values)
}

fn position(axis: &[f64], value: f64) -> Option<(usize, f64)> {
    if value < axis[0] || value > axis[axis.len() - 1] {
        return None;
    }
    let upper = axis
        .partition_point(|v| *v < value)
        .clamp(1, axis.len() - 1);
    let lower = upper - 1;
    Some((lower, (value - axis[lower]) / (axis[upper] - axis[lower])))
}

pub(super) fn render(
    text: &str,
    name: &str,
    graph: &str,
    width: u32,
    source: &str,
    opts: &RenderOptions,
) -> Result<Vec<u8>> {
    let value: Value = serde_json::from_str(text)?;
    let trace = value["data"]
        .as_array()
        .and_then(|v| v.first())
        .ok_or_else(|| anyhow::anyhow!("missing contour data"))?;
    if trace["type"] == "surface" {
        return surface::render(&value, trace, name, graph, width, source, opts);
    }
    ensure!(trace["type"] == "contour", "not a 2D contour");
    let frequencies = axis(trace, "x")?;
    let angles = axis(trace, "y")?;
    ensure!(frequencies[0] > 0.0, "invalid contour frequency");
    let rows = trace["z"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("missing contour values"))?;
    ensure!(
        rows.len() == angles.len()
            && rows
                .iter()
                .all(|r| r.as_array().is_some_and(|r| r.len() == frequencies.len())),
        "invalid contour matrix dimensions"
    );
    let values: Vec<Vec<f64>> = rows
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap_or(f64::NAN))
                .collect()
        })
        .collect();
    let z_min = trace["zmin"].as_f64().unwrap_or(-30.0);
    let z_max = trace["zmax"].as_f64().unwrap_or(3.0);
    if !z_min.is_finite() || !z_max.is_finite() || z_max <= z_min {
        bail!("invalid contour scale range");
    }

    let height = width * 2 / 3;
    let background = if opts.dark {
        Rgb([20, 20, 20])
    } else {
        Rgb([255, 255, 255])
    };
    let axis_ink = if opts.dark {
        Rgb([225, 225, 225])
    } else {
        TEXT
    };
    let ink = opts.font_color.unwrap_or(axis_ink);
    let mut image = RgbImage::from_pixel(width, height, background);
    let x0 = 76 + u32::from(opts.margins[0]);
    let x1 = width - (if opts.colorbar { 120 } else { 25 }) - u32::from(opts.margins[1]);
    let y0 = 64 + u32::from(opts.margins[2]);
    let y1 = height - 72 - u32::from(opts.margins[3]);
    ensure!(x1 > x0 && y1 > y0, "margins leave no space for contour");
    let log_min = 100_f64.log10();
    let log_span = 20_000_f64.log10() - log_min;
    let columns: Vec<_> = (x0..x1)
        .map(|x| {
            position(
                &frequencies,
                10_f64.powf(log_min + f64::from(x - x0) / f64::from(x1 - x0) * log_span),
            )
        })
        .collect();
    for y in y0..y1 {
        let angle = 180.0 - f64::from(y - y0) / f64::from(y1 - y0) * 360.0;
        let Some((row, dy)) = position(&angles, angle) else {
            continue;
        };
        for (x, column) in (x0..x1).zip(&columns) {
            let Some((col, dx)) = column else { continue };
            let a = values[row][*col] * (1.0 - dx) + values[row][*col + 1] * dx;
            let b = values[row + 1][*col] * (1.0 - dx) + values[row + 1][*col + 1] * dx;
            let value = a * (1.0 - dy) + b * dy;
            if value.is_finite() {
                image.put_pixel(
                    x,
                    y,
                    opts.contour_scale.color((value - z_min) / (z_max - z_min)),
                );
            }
        }
    }
    let font = load_font(opts.font_family);
    let font_px = ((width / 80).max(15) as f32 + f32::from(opts.font_delta)).max(8.0);
    if let Some(font) = &font {
        let title = format!("{graph} for {name}");
        draw_text(
            &mut image,
            font,
            &title,
            fit_text(font, &title, font_px * 1.25, f64::from(x1 - x0)),
            f64::from(x0),
            32.0,
            ink,
        );
        for frequency in [
            100.0_f64, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0,
        ] {
            let x = f64::from(x0) + (frequency.log10() - log_min) / log_span * f64::from(x1 - x0);
            if opts.grid {
                draw_segment(
                    &mut image,
                    (x, f64::from(y0)),
                    (x, f64::from(y1)),
                    axis_ink,
                    0.5,
                );
            }
            let label = if frequency >= 1000.0 {
                format!("{}k", frequency as u32 / 1000)
            } else {
                format!("{frequency:.0}")
            };
            draw_text(
                &mut image,
                font,
                &label,
                font_px,
                x - 10.0,
                f64::from(y1) + 22.0,
                ink,
            );
        }
        for angle in [-180, -90, 0, 90, 180] {
            let y = f64::from(y0) + (180.0 - f64::from(angle)) / 360.0 * f64::from(y1 - y0);
            if opts.grid {
                draw_segment(
                    &mut image,
                    (f64::from(x0), y),
                    (f64::from(x1), y),
                    axis_ink,
                    0.5,
                );
            }
            let label = angle.to_string();
            draw_text(
                &mut image,
                font,
                &label,
                font_px,
                f64::from(x0) - 8.0 - text_width(font, &label, font_px),
                y + f64::from(font_px) / 3.0,
                ink,
            );
        }
        draw_axis_title(
            &mut image,
            font,
            "Angle (deg)",
            font_px,
            14.0,
            f64::from(y0 + y1) / 2.0,
            (false, ink, background),
        );
        draw_text(
            &mut image,
            font,
            "Frequency (Hz)",
            font_px,
            f64::from(x0 + x1) / 2.0 - 45.0,
            f64::from(y1) + 48.0,
            ink,
        );
        if opts.colorbar {
            let thickness = if opts.colorbar_thickness == 0 {
                15
            } else {
                u32::from(opts.colorbar_thickness)
            };
            let length = if opts.colorbar_length == 0 {
                50
            } else {
                u32::from(opts.colorbar_length)
            };
            let bar_height = (y1 - y0) * length / 100;
            let top = y0 + (y1 - y0 - bar_height) / 2;
            for y in top..top + bar_height {
                let color = opts
                    .contour_scale
                    .color(1.0 - f64::from(y - top) / f64::from(bar_height));
                for x in x1 + 22..x1 + 22 + thickness {
                    image.put_pixel(x, y, color);
                }
            }
            for (text, y) in [
                (format!("{z_max:.0}"), top),
                (format!("{z_min:.0}"), top + bar_height),
            ] {
                draw_text(
                    &mut image,
                    font,
                    &text,
                    font_px,
                    f64::from(x1 + 28 + thickness),
                    f64::from(y) + f64::from(font_px) / 3.0,
                    ink,
                );
            }
            draw_text(
                &mut image,
                font,
                "dB",
                font_px,
                f64::from(x1 + 22),
                f64::from(top).max(f64::from(font_px) + 5.0) - 5.0,
                ink,
            );
        }
    }
    attributed_webp(&image, &attribution_text(source), font.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contour_settings_change_images() {
        let input = r#"{"data":[{"type":"contour","x":[100,20000],"y":[-180,180],"z":[[-30,0],[0,-30]],"zmin":-30,"zmax":3}]}"#;
        let default = RenderOptions::default();
        let alternate = RenderOptions::parse(
            &HashMap::from([
                ("contour_scale".into(), "viridis".into()),
                ("colorbar".into(), "0".into()),
            ]),
            false,
        );
        let picture = |options: &RenderOptions| {
            render(input, "Example", "Contour", 900, "Lab", options).unwrap()
        };
        assert_ne!(picture(&default), picture(&alternate));
        assert_ne!(default.cache_key(), alternate.cache_key());
    }

    #[test]
    fn malformed_contour_matrix_is_rejected() {
        let input = r#"{"data":[{"type":"contour","x":[100,20000],"y":[-180,180],"z":[[0]]}]}"#;
        assert!(
            render(
                input,
                "Example",
                "Contour",
                900,
                "Lab",
                &RenderOptions::default()
            )
            .is_err()
        );
    }
}
