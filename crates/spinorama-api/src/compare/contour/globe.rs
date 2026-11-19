//! Polar directivity map with logarithmic frequency as radius.

use super::*;

pub(in crate::compare) fn render(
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
        .context("missing globe data")?;
    ensure!(trace["type"] == "contour", "invalid globe data");
    let frequencies = axis(trace, "x")?;
    let angles = axis(trace, "y")?;
    ensure!(frequencies[0] > 0.0, "invalid globe frequency");
    let logs: Vec<_> = frequencies.iter().map(|frequency| frequency.ln()).collect();
    let values = surface::matrix(trace, "z", angles.len(), frequencies.len())?;
    let (minimum, maximum) = (
        trace["zmin"].as_f64().unwrap_or(-30.0),
        trace["zmax"].as_f64().unwrap_or(3.0),
    );
    ensure!(
        minimum.is_finite() && maximum.is_finite() && maximum > minimum,
        "invalid globe color range"
    );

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
    let mut image = RgbImage::from_pixel(width, height, background);
    let left = 60.0 + f64::from(opts.margins[0]);
    let right =
        f64::from(width) - if opts.colorbar { 145.0 } else { 60.0 } - f64::from(opts.margins[1]);
    let top = 80.0 + f64::from(opts.margins[2]);
    let bottom = f64::from(height) - 65.0 - f64::from(opts.margins[3]);
    ensure!(
        right - left > 100.0 && bottom - top > 100.0,
        "margins leave no space for globe"
    );
    let radius = ((right - left) / 2.0).min((bottom - top) / 2.0) - 30.0;
    let center = ((left + right) / 2.0, (top + bottom) / 2.0);
    let log_min = 20_f64.ln();
    let log_span = 20_000_f64.ln() - log_min;
    for y in (center.1 - radius).max(0.0) as u32..(center.1 + radius).min(f64::from(height)) as u32
    {
        for x in
            (center.0 - radius).max(0.0) as u32..(center.0 + radius).min(f64::from(width)) as u32
        {
            let dx = f64::from(x) + 0.5 - center.0;
            let dy = f64::from(y) + 0.5 - center.1;
            let fraction = dx.hypot(dy) / radius;
            if fraction > 1.0 {
                continue;
            }
            let angle = (-dx)
                .atan2(dy)
                .to_degrees()
                .clamp(angles[0], angles[angles.len() - 1]);
            let log_frequency =
                (log_min + fraction * log_span).clamp(logs[0], logs[logs.len() - 1]);
            let (row, a) = position(&angles, angle).context("invalid globe angle")?;
            let (col, f) = position(&logs, log_frequency).context("invalid globe frequency")?;
            let low = values[row][col] * (1.0 - f) + values[row][col + 1] * f;
            let high = values[row + 1][col] * (1.0 - f) + values[row + 1][col + 1] * f;
            let spl = low * (1.0 - a) + high * a;
            if spl.is_finite() {
                image.put_pixel(
                    x,
                    y,
                    opts.contour_scale
                        .color((spl - minimum) / (maximum - minimum)),
                );
            }
        }
    }
    let font = load_font(opts.font_family);
    let font_px = ((width / 80).max(15) as f32 + f32::from(opts.font_delta)).max(8.0);
    if opts.grid {
        let grid = if opts.dark {
            Rgb([180, 180, 180])
        } else {
            Rgb([230, 230, 230])
        };
        for frequency in [100_f64, 1000.0, 10_000.0] {
            let r = radius * (frequency.ln() - log_min) / log_span;
            let points: Vec<_> = (0..=180)
                .map(|i| {
                    let a = f64::from(i) * std::f64::consts::TAU / 180.0;
                    (center.0 + r * a.sin(), center.1 + r * a.cos())
                })
                .collect();
            draw_polyline(&mut image, &points, grid, false, 1.0);
        }
        for angle in (0..360).step_by(30) {
            let a = f64::from(angle).to_radians();
            draw_segment(
                &mut image,
                center,
                (center.0 + radius * a.sin(), center.1 + radius * a.cos()),
                grid,
                1.0,
            );
        }
    }
    if let Some(font) = &font {
        let title = format!("{graph} for {name}");
        draw_text(
            &mut image,
            font,
            &title,
            fit_text(font, &title, font_px * 1.25, right - left),
            left,
            32.0,
            ink,
        );
        for angle in (-150..=180).step_by(30) {
            let a = f64::from(angle).to_radians();
            let label = format!("{angle}°");
            let x = center.0 - (radius + 22.0) * a.sin();
            let y = center.1 + (radius + 22.0) * a.cos();
            draw_text(
                &mut image,
                font,
                &label,
                font_px * 0.85,
                x - text_width(font, &label, font_px * 0.85) / 2.0,
                y + f64::from(font_px) / 3.0,
                ink,
            );
        }
        for (frequency, label) in [(100_f64, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
            let r = radius * (frequency.ln() - log_min) / log_span;
            draw_text(
                &mut image,
                font,
                label,
                font_px * 0.85,
                center.0 + 4.0,
                center.1 - r,
                ink,
            );
        }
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
            let bar_height = ((bottom - top) * f64::from(length) / 100.0).max(1.0) as u32;
            let bar_top = ((top + bottom - f64::from(bar_height)) / 2.0) as u32;
            let bar_x = (right + 30.0) as u32;
            for y in 0..bar_height {
                let color = opts
                    .contour_scale
                    .color(1.0 - f64::from(y) / f64::from(bar_height));
                for x in bar_x..(bar_x + thickness).min(width) {
                    image.put_pixel(x, bar_top + y, color);
                }
            }
            for (text, y) in [
                (format!("{maximum:.0} dB"), bar_top),
                (format!("{minimum:.0} dB"), bar_top + bar_height),
            ] {
                draw_text(
                    &mut image,
                    font,
                    &text,
                    font_px * 0.85,
                    f64::from(bar_x + thickness + 6),
                    f64::from(y),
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
    fn globe_renders_color_scale_and_theme_options() {
        let data = r#"{"data":[{"type":"contour","x":[100,1000,20000],"y":[-180,0,180],"z":[[-30,-20,-10],[0,0,0],[-30,-20,-10]],"zmin":-30,"zmax":3}]}"#;
        let options = RenderOptions::default();
        let draw = |options: &RenderOptions| {
            render(data, "Example", "SPL Horizontal Globe", 900, "ASR", options).unwrap()
        };
        let original = draw(&options);
        let dark = draw(&RenderOptions {
            dark: true,
            ..options
        });
        let viridis = draw(&RenderOptions {
            contour_scale: ColorScale::Viridis,
            colorbar: false,
            ..options
        });
        assert_ne!(original, dark);
        assert_ne!(original, viridis);
        assert!(
            render(
                "{}",
                "Example",
                "SPL Horizontal Globe",
                900,
                "ASR",
                &RenderOptions::default()
            )
            .is_err()
        );
    }
}
