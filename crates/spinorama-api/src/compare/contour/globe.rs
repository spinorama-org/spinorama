//! Polar directivity map with logarithmic frequency as radius.

use super::*;

const FREQUENCY_TICKS_HZ: [f64; 11] = [
    200.0, 320.0, 510.0, 800.0, 1300.0, 2000.0, 3200.0, 5000.0, 8000.0, 13_000.0, 20_000.0,
];
const ANGLE_STEP_DEG: usize = 10;
const BAND_STEP_DB: f64 = 3.0;
const DEFAULT_BANDS: [[u8; 3]; 11] = [
    [21, 15, 145],
    [27, 47, 230],
    [40, 168, 232],
    [87, 212, 30],
    [164, 234, 13],
    [231, 244, 18],
    [255, 218, 12],
    [255, 162, 5],
    [250, 83, 7],
    [233, 25, 20],
    [161, 13, 26],
];

struct LevelScale {
    minimum: f64,
    maximum: f64,
    bands: Vec<Rgb<u8>>,
}

impl LevelScale {
    fn new(minimum: f64, maximum: f64, palette: ColorScale) -> Result<Self> {
        let count = ((maximum - minimum) / BAND_STEP_DB).ceil();
        ensure!(
            (1.0..=100.0).contains(&count) && minimum.is_finite() && maximum.is_finite(),
            "invalid globe color range"
        );
        let bands = (0..count as usize)
            .map(|i| {
                let fraction = i as f64 / (count - 1.0).max(1.0);
                if palette == ColorScale::Default {
                    Rgb(DEFAULT_BANDS
                        [(fraction * (DEFAULT_BANDS.len() - 1) as f64).round() as usize])
                } else {
                    palette.color(fraction)
                }
            })
            .collect();
        Ok(Self {
            minimum,
            maximum,
            bands,
        })
    }

    fn color(&self, spl: f64) -> Rgb<u8> {
        let index = ((spl - self.minimum) / BAND_STEP_DB).floor() as usize;
        self.bands[index.min(self.bands.len() - 1)]
    }
}

fn polar_point(center: (f64, f64), radius: f64, angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.to_radians().sin_cos();
    (center.0 + radius * cos, center.1 - radius * sin)
}

fn frequency_label(hz: f64) -> String {
    if hz < 1000.0 {
        format!("{hz:.0}")
    } else {
        let khz = format!("{:.1}", hz / 1000.0);
        format!("{}k", khz.trim_end_matches(".0"))
    }
}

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
    let levels = LevelScale::new(
        trace["zmin"].as_f64().unwrap_or(-30.0),
        trace["zmax"].as_f64().unwrap_or(3.0),
        opts.contour_scale,
    )?;

    let first = frequencies[0];
    let last = frequencies[frequencies.len() - 1];
    let display_min = first.max(FREQUENCY_TICKS_HZ[0]);
    let display_max = last.min(FREQUENCY_TICKS_HZ[FREQUENCY_TICKS_HZ.len() - 1]);
    let (min_hz, max_hz) = if display_min < display_max {
        (display_min, display_max)
    } else {
        (first, last)
    };
    let log_min = min_hz.ln();
    let log_max = max_hz.ln();
    let log_span = log_max - log_min;
    ensure!(log_span > 0.0, "invalid globe frequency span");

    let height = width * 9 / 16;
    let unit = f64::from(width) / 1400.0;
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
    let font = load_font(opts.font_family);
    let font_px = (18.0 * unit as f32 + f32::from(opts.font_delta)).max(8.0);
    let label_px = font_px * 0.85;

    let padding = 28.0 * unit;
    let angle_padding = 30.0 * unit + f64::from(label_px);
    let left = padding + f64::from(opts.margins[0]);
    let right = f64::from(width) - padding - f64::from(opts.margins[1]);
    let top = 66.0 * unit + f64::from(opts.margins[2]);
    let bottom = f64::from(height) - 33.0 * unit - f64::from(opts.margins[3]);
    let plot_left = left + if opts.legend { 161.0 * unit } else { 0.0 };
    let bar_thickness = if opts.colorbar_thickness == 0 {
        (17.0 * unit).round() as u32
    } else {
        u32::from(opts.colorbar_thickness)
    };
    let bar_width = font.as_ref().map_or(120.0 * unit, |font| {
        text_width(font, "Relative SPL (dB)", label_px)
    });
    let plot_right = if opts.colorbar {
        right - bar_width - (26.0 * unit + f64::from(bar_thickness))
    } else {
        right
    };
    let radius = ((plot_right - plot_left) / 2.0 - angle_padding).min((bottom - top) / 2.0);
    ensure!(radius > 10.0, "margins leave no space for globe");
    let center = ((plot_left + plot_right) / 2.0, (top + bottom) / 2.0);

    let mut image = RgbImage::from_pixel(width, height, background);
    for y in (center.1 - radius).floor() as u32..(center.1 + radius).ceil() as u32 {
        for x in (center.0 - radius).floor() as u32..(center.0 + radius).ceil() as u32 {
            let dx = f64::from(x) + 0.5 - center.0;
            let dy = center.1 - (f64::from(y) + 0.5);
            let fraction = dx.hypot(dy) / radius;
            if fraction > 1.0 {
                continue;
            }
            let angle = dy.atan2(dx).to_degrees();
            let Some((row, a)) = position(&angles, angle) else {
                continue;
            };
            let log_frequency = (log_min + fraction * log_span).min(log_max);
            let (col, f) = position(&logs, log_frequency).context("invalid globe frequency")?;
            let low = values[row][col] * (1.0 - f) + values[row][col + 1] * f;
            let high = values[row + 1][col] * (1.0 - f) + values[row + 1][col + 1] * f;
            let spl = low * (1.0 - a) + high * a;
            if spl.is_finite() {
                image.put_pixel(x, y, levels.color(spl));
            }
        }
    }

    let angles = (-170..=180).step_by(ANGLE_STEP_DEG);
    let rings: Vec<_> = FREQUENCY_TICKS_HZ
        .into_iter()
        .filter(|hz| *hz > min_hz && *hz < max_hz)
        .chain(std::iter::once(max_hz))
        .map(|hz| (hz, radius * (hz.ln() - log_min) / log_span))
        .collect();
    if opts.grid {
        let grid = Rgb([140, 146, 155]);
        for &(_, r) in &rings {
            let points: Vec<_> = (0..=360)
                .step_by(2)
                .map(|degrees| polar_point(center, r, f64::from(degrees)))
                .collect();
            draw_polyline(&mut image, &points, grid, false, 1.0);
        }
        for angle in angles.clone() {
            let end = polar_point(center, radius, f64::from(angle));
            draw_segment(&mut image, center, end, grid, 1.0);
        }
    }

    if let Some(font) = &font {
        let title = format!("{graph} for {name}");
        let title_px = fit_text(font, &title, font_px * 1.25, right - left);
        draw_centered(
            &mut image,
            font,
            &title,
            title_px,
            (center.0, top - 38.0 * unit),
            ink,
        );

        for angle in angles {
            let label = if angle == 180 {
                "±180°".to_owned()
            } else {
                format!("{angle}°")
            };
            let point = polar_point(center, radius + 19.0 * unit, f64::from(angle));
            // Shift labels near the horizontal axis clear of the disk.
            let x = point.0 + (point.0 - center.0) / (radius + 19.0 * unit) * 9.0 * unit;
            draw_centered(&mut image, font, &label, label_px, (x, point.1), ink);
        }

        let right_edge = center.0 + radius;
        let last_label = frequency_label(max_hz);
        let last_x = right_edge - text_width(font, &last_label, label_px) - 4.0 * unit;
        let mut previous_right = f64::NEG_INFINITY;
        for (hz, r) in std::iter::once((min_hz, 0.0)).chain(rings.iter().copied()) {
            let label = frequency_label(hz);
            let label_width = text_width(font, &label, label_px);
            let x = center.0 + r - label_width - 4.0 * unit;
            if hz != max_hz
                && (x < previous_right + 3.0 * unit || x + label_width + 3.0 * unit > last_x)
            {
                continue;
            }
            let baseline = center.1 - 6.0 * unit;
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                draw_text(
                    &mut image,
                    font,
                    &label,
                    label_px,
                    x + dx,
                    baseline + dy,
                    Rgb([255; 3]),
                );
            }
            draw_text(&mut image, font, &label, label_px, x, baseline, TEXT);
            previous_right = x + label_width;
        }

        if opts.legend {
            draw_orientation_key(
                &mut image,
                font,
                (left + 79.0 * unit, top + 92.0 * unit),
                unit,
                label_px,
                ink,
                graph.starts_with("SPL Vertical "),
            );
        }
        if opts.colorbar {
            let length = if opts.colorbar_length == 0 {
                96
            } else {
                opts.colorbar_length
            };
            let bar_height = (2.0 * radius * f64::from(length) / 100.0).max(1.0) as u32;
            let bar_top = (center.1 - f64::from(bar_height) / 2.0) as u32;
            let bar_x = (plot_right + 32.0 * unit) as u32;
            let span = levels.maximum - levels.minimum;
            for y in 0..bar_height {
                let spl = levels.maximum - span * (f64::from(y) + 0.5) / f64::from(bar_height);
                for x in bar_x..bar_x + bar_thickness {
                    image.put_pixel(x, bar_top + y, levels.color(spl));
                }
            }
            let caption = if graph.ends_with("Normalized") {
                "Off-axis (dB)"
            } else {
                "Relative SPL (dB)"
            };
            draw_text(
                &mut image,
                font,
                caption,
                label_px,
                f64::from(bar_x),
                f64::from(bar_top) - 12.0 * unit,
                ink,
            );
            let mut previous_y = f64::NEG_INFINITY;
            let ticks = std::iter::once(levels.maximum).chain(
                (0..levels.bands.len())
                    .rev()
                    .map(|i| levels.minimum + i as f64 * BAND_STEP_DB),
            );
            for spl in ticks {
                let y = f64::from(bar_top) + (levels.maximum - spl) / span * f64::from(bar_height);
                if y - previous_y < f64::from(label_px) + 2.0 {
                    continue;
                }
                let label = format!("{spl:.0}");
                draw_text(
                    &mut image,
                    font,
                    &label,
                    label_px,
                    f64::from(bar_x + bar_thickness) + 7.0 * unit,
                    centered_baseline(font, &label, label_px, y),
                    ink,
                );
                previous_y = y;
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

fn draw_centered(
    image: &mut RgbImage,
    font: &Font,
    label: &str,
    px: f32,
    center: (f64, f64),
    ink: Rgb<u8>,
) {
    draw_text(
        image,
        font,
        label,
        px,
        center.0 - text_width(font, label, px) / 2.0,
        centered_baseline(font, label, px, center.1),
        ink,
    );
}

fn draw_orientation_key(
    image: &mut RgbImage,
    font: &Font,
    center: (f64, f64),
    unit: f64,
    px: f32,
    ink: Rgb<u8>,
    vertical: bool,
) {
    draw_centered(
        image,
        font,
        "Speaker orientation",
        px,
        (center.0, center.1 - 84.0 * unit),
        ink,
    );
    for (angle, offset, name, degrees) in [
        (0.0, 55.0, "Front", "0°"),
        (90.0, 52.0, if vertical { "Top" } else { "" }, "+90°"),
        (180.0, 55.0, "Back", "±180°"),
        (-90.0, 52.0, if vertical { "Bottom" } else { "" }, "−90°"),
    ] {
        let end = polar_point(center, 30.0 * unit, angle);
        draw_segment(image, center, end, ink, 2.5 * unit);
        for direction in [angle + 150.0, angle - 150.0] {
            draw_segment(
                image,
                end,
                polar_point(end, 8.0 * unit, direction),
                ink,
                2.5 * unit,
            );
        }
        let (x, y) = polar_point(center, offset * unit, angle);
        if !name.is_empty() {
            draw_centered(image, font, name, px, (x, y - 6.5 * unit), ink);
        }
        draw_centered(image, font, degrees, px * 0.85, (x, y + 8.0 * unit), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globe_places_front_at_right_and_positive_angles_above() {
        let data = r#"{"data":[{"type":"contour","x":[200,20000],"y":[-180,-90,0,90,180],"z":[[-30,-30],[-30,-30],[3,3],[-12,-12],[-30,-30]]}]}"#;
        let options = RenderOptions {
            grid: false,
            legend: false,
            colorbar: false,
            ..RenderOptions::default()
        };
        let bytes = render(data, "Example", "SPL Vertical Globe", 900, "ASR", &options).unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let [front_r, front_g, front_b] = image.get_pixel(550, 263).0;
        let [top_r, top_g, top_b] = image.get_pixel(450, 163).0;
        let [bottom_r, bottom_g, bottom_b] = image.get_pixel(450, 363).0;
        assert!(front_r > 120 && front_g < 60 && front_b < 60);
        assert!(top_r > 170 && top_g > 120 && top_b < 60);
        assert!(bottom_b > 110 && bottom_r < 60 && bottom_g < 60);
    }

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
