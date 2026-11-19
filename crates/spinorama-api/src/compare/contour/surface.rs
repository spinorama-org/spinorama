//! Rasterizes a frequency/angle/SPL surface from private contour data.

use super::*;

#[derive(Clone, Copy)]
struct Vertex {
    x: f64,
    y: f64,
    depth: f64,
    color_value: f64,
}

pub(super) fn matrix(
    trace: &Value,
    name: &str,
    rows: usize,
    columns: usize,
) -> Result<Vec<Vec<f64>>> {
    let data = trace[name]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("missing {name} matrix"))?;
    ensure!(
        data.len() == rows
            && data
                .iter()
                .all(|row| row.as_array().is_some_and(|row| row.len() == columns)),
        "invalid {name} matrix dimensions"
    );
    Ok(data
        .iter()
        .map(|row| {
            row.as_array()
                .expect("validated matrix row")
                .iter()
                .map(|value| value.as_f64().unwrap_or(f64::NAN))
                .collect()
        })
        .collect())
}

fn project(u: f64, v: f64, z: f64, bounds: (f64, f64, f64, f64)) -> Vertex {
    let (left, top, right, bottom) = bounds;
    let (u, v, z) = (u - 0.5, v - 0.5, z - 0.5);
    Vertex {
        x: (left + right) / 2.0 + (0.848 * u + 0.53 * v) * (right - left) * 0.68,
        y: (top + bottom) / 2.0 + (0.24 * u - 0.38 * v - 0.89 * z) * (bottom - top) * 0.70,
        depth: 0.44 * u - 0.72 * v + 0.53 * z,
        color_value: 0.0,
    }
}

fn triangle(
    img: &mut RgbImage,
    depth: &mut [f64],
    vertices: [Vertex; 3],
    scale: ColorScale,
    limits: (f64, f64),
) {
    if vertices.iter().any(|v| {
        !v.x.is_finite() || !v.y.is_finite() || !v.depth.is_finite() || !v.color_value.is_finite()
    }) {
        return;
    }
    let [a, b, c] = vertices;
    let denominator = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
    if denominator.abs() < 1e-8 {
        return;
    }
    let x0 = a.x.min(b.x).min(c.x).floor().max(0.0) as u32;
    let x1 = a.x.max(b.x).max(c.x).ceil().min(f64::from(img.width() - 1)) as u32;
    let y0 = a.y.min(b.y).min(c.y).floor().max(0.0) as u32;
    let y1 =
        a.y.max(b.y)
            .max(c.y)
            .ceil()
            .min(f64::from(img.height() - 1)) as u32;
    if x0 > x1 || y0 > y1 {
        return;
    }
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let wa = ((b.y - c.y) * (px - c.x) + (c.x - b.x) * (py - c.y)) / denominator;
            let wb = ((c.y - a.y) * (px - c.x) + (a.x - c.x) * (py - c.y)) / denominator;
            let wc = 1.0 - wa - wb;
            if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                continue;
            }
            let z = wa * a.depth + wb * b.depth + wc * c.depth;
            let index = (y as usize) * (img.width() as usize) + x as usize;
            if z > depth[index] {
                depth[index] = z;
                let value = wa * a.color_value + wb * b.color_value + wc * c.color_value;
                img.put_pixel(
                    x,
                    y,
                    scale.color((value - limits.0) / (limits.1 - limits.0)),
                );
            }
        }
    }
}

pub(super) fn render(
    value: &Value,
    trace: &Value,
    name: &str,
    graph: &str,
    width: u32,
    source: &str,
    opts: &RenderOptions,
) -> Result<Vec<u8>> {
    let frequencies = axis(trace, "x")?;
    let angles = axis(trace, "y")?;
    ensure!(frequencies[0] > 0.0, "invalid surface frequency axis");
    let z = matrix(trace, "z", angles.len(), frequencies.len())?;
    let colors = if trace.get("surfacecolor").is_some_and(|v| !v.is_null()) {
        matrix(trace, "surfacecolor", angles.len(), frequencies.len())?
    } else {
        z.clone()
    };
    let (cmin, cmax) = (
        trace["cmin"].as_f64().unwrap_or(-30.0),
        trace["cmax"].as_f64().unwrap_or(3.0),
    );
    ensure!(
        cmin.is_finite() && cmax.is_finite() && cmax > cmin,
        "invalid surface color range"
    );
    let (zmin, zmax) =
        range_of(&value["layout"]["scene"]["zaxis"], "range").unwrap_or((-50.0, 0.0));
    ensure!(
        zmin.is_finite() && zmax.is_finite() && zmax > zmin,
        "invalid surface height range"
    );
    let height = width * 2 / 3;
    let background = if opts.dark {
        Rgb([20, 20, 20])
    } else {
        Rgb([255, 255, 255])
    };
    let axis_ink = if opts.dark {
        Rgb([210, 210, 210])
    } else {
        Rgb([70, 70, 70])
    };
    let ink = opts.font_color.unwrap_or(axis_ink);
    let mut image = RgbImage::from_pixel(width, height, background);
    let bounds = (
        80.0 + f64::from(opts.margins[0]),
        64.0 + f64::from(opts.margins[2]),
        f64::from(width) - if opts.colorbar { 125.0 } else { 35.0 } - f64::from(opts.margins[1]),
        f64::from(height) - 65.0 - f64::from(opts.margins[3]),
    );
    ensure!(
        bounds.2 > bounds.0 && bounds.3 > bounds.1,
        "margins leave no space for surface"
    );
    let point = |u, v, z| project(u, v, z, bounds);
    let line = |img: &mut RgbImage, a: Vertex, b: Vertex, color| {
        draw_segment(img, (a.x, a.y), (b.x, b.y), color, 1.0)
    };
    if opts.grid {
        let grid = if opts.dark {
            Rgb([70, 70, 70])
        } else {
            Rgb([210, 210, 210])
        };
        for tick in 0..=4 {
            let t = f64::from(tick) / 4.0;
            line(&mut image, point(t, 0.0, 0.0), point(t, 1.0, 0.0), grid);
            line(&mut image, point(0.0, t, 0.0), point(1.0, t, 0.0), grid);
        }
    }
    let log_min = 100_f64.log10();
    let log_span = 20_000_f64.log10() - log_min;
    let mut vertices = vec![vec![None; frequencies.len()]; angles.len()];
    for (row, angle) in angles.iter().enumerate() {
        for (column, frequency) in frequencies.iter().enumerate() {
            let level = z[row][column];
            let color_value = colors[row][column];
            if !level.is_finite()
                || !color_value.is_finite()
                || *frequency < 100.0
                || *frequency > 20_000.0
                || !(-180.0..=180.0).contains(angle)
            {
                continue;
            }
            let u = (frequency.log10() - log_min) / log_span;
            let v = (angle + 180.0) / 360.0;
            let height = ((level - zmin) / (zmax - zmin)).clamp(0.0, 1.0);
            let mut vertex = point(u, v, height);
            vertex.color_value = color_value;
            vertices[row][column] = Some(vertex);
        }
    }
    let mut depths = vec![f64::NEG_INFINITY; (width as usize) * (height as usize)];
    for row in 0..angles.len() - 1 {
        for column in 0..frequencies.len() - 1 {
            let [a, b, c, d] = [
                vertices[row][column],
                vertices[row][column + 1],
                vertices[row + 1][column],
                vertices[row + 1][column + 1],
            ];
            if let (Some(a), Some(b), Some(c)) = (a, b, c) {
                triangle(
                    &mut image,
                    &mut depths,
                    [a, b, c],
                    opts.contour_scale,
                    (cmin, cmax),
                );
            }
            if let (Some(b), Some(c), Some(d)) = (b, c, d) {
                triangle(
                    &mut image,
                    &mut depths,
                    [b, d, c],
                    opts.contour_scale,
                    (cmin, cmax),
                );
            }
        }
    }
    for (a, b) in [
        ((0.0, 0.0, 0.0), (1.0, 0.0, 0.0)),
        ((0.0, 0.0, 0.0), (0.0, 1.0, 0.0)),
        ((0.0, 0.0, 0.0), (0.0, 0.0, 1.0)),
    ] {
        line(
            &mut image,
            point(a.0, a.1, a.2),
            point(b.0, b.1, b.2),
            axis_ink,
        );
    }
    let font = load_font(opts.font_family);
    if let Some(font) = &font {
        let px = ((width / 80).max(15) as f32 + f32::from(opts.font_delta)).max(8.0);
        let title = format!("{graph} for {name}");
        draw_text(
            &mut image,
            font,
            &title,
            fit_text(font, &title, px * 1.25, bounds.2 - bounds.0),
            bounds.0,
            32.0,
            ink,
        );
        for frequency in [100.0_f64, 1000.0, 10000.0, 20000.0] {
            let p = point((frequency.log10() - log_min) / log_span, 0.0, 0.0);
            let text = if frequency >= 1000.0 {
                format!("{}k", frequency as u32 / 1000)
            } else {
                format!("{frequency:.0}")
            };
            draw_text(
                &mut image,
                font,
                &text,
                px,
                p.x + if frequency == 100.0 { 4.0 } else { -12.0 },
                p.y + 20.0,
                ink,
            );
        }
        for angle in [-180, -90, 0, 90, 180] {
            let p = point(0.0, (f64::from(angle) + 180.0) / 360.0, 0.0);
            draw_text(
                &mut image,
                font,
                &angle.to_string(),
                px,
                p.x - if angle == -180 { 48.0 } else { 22.0 },
                p.y + 20.0,
                ink,
            );
        }
        for level in [zmin, (zmin + zmax) / 2.0, zmax] {
            let p = point(0.0, 0.0, (level - zmin) / (zmax - zmin));
            draw_text(
                &mut image,
                font,
                &format!("{level:.0}"),
                px,
                p.x - 35.0,
                p.y,
                ink,
            );
        }
        draw_text(
            &mut image,
            font,
            "Frequency (Hz)",
            px,
            bounds.0 + (bounds.2 - bounds.0) * 0.78,
            bounds.3 + 44.0,
            ink,
        );
        draw_text(
            &mut image,
            font,
            "Angle (deg)",
            px,
            bounds.0,
            bounds.3 + 44.0,
            ink,
        );
        draw_text(
            &mut image,
            font,
            "SPL (dB)",
            px,
            bounds.0,
            bounds.1 + 12.0,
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
            let bar_height = ((bounds.3 - bounds.1) as u32 * length / 100).max(1);
            let top = ((bounds.1 + bounds.3) / 2.0) as u32 - bar_height / 2;
            let left = width - 85;
            draw_text(
                &mut image,
                font,
                "dB",
                px,
                f64::from(left),
                f64::from(top).max(f64::from(px) + 5.0) - 5.0,
                ink,
            );
            for y in top..top + bar_height {
                let color = opts
                    .contour_scale
                    .color(1.0 - f64::from(y - top) / f64::from(bar_height));
                for x in left..left + thickness {
                    image.put_pixel(x, y, color);
                }
            }
            for (text, y) in [
                (format!("{cmax:.0}"), top),
                (format!("{cmin:.0}"), top + bar_height),
            ] {
                draw_text(
                    &mut image,
                    font,
                    &text,
                    px,
                    f64::from(left + thickness + 5),
                    f64::from(y) + f64::from(px) / 3.0,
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
    fn nearer_triangles_cover_farther_triangles_regardless_of_order() {
        let mut image = RgbImage::from_pixel(12, 12, Rgb([255, 255, 255]));
        let mut depth = vec![f64::NEG_INFINITY; 144];
        let vertex = |x, y, z, color| Vertex {
            x,
            y,
            depth: z,
            color_value: color,
        };
        let shape = |z, color| {
            [
                vertex(1.0, 1.0, z, color),
                vertex(10.0, 1.0, z, color),
                vertex(1.0, 10.0, z, color),
            ]
        };
        triangle(
            &mut image,
            &mut depth,
            shape(0.8, 1.0),
            ColorScale::Viridis,
            (0.0, 1.0),
        );
        let nearest = *image.get_pixel(3, 3);
        triangle(
            &mut image,
            &mut depth,
            shape(0.2, 0.0),
            ColorScale::Viridis,
            (0.0, 1.0),
        );
        assert_eq!(*image.get_pixel(3, 3), nearest);
        assert_eq!(nearest, ColorScale::Viridis.color(1.0));
    }

    #[test]
    fn surface_settings_change_the_hardened_picture() {
        let text = r#"{"data":[{"type":"surface","x":[100,20000],"y":[-180,180],"z":[[-45,0],[-10,-30]],"surfacecolor":[[-30,3],[-10,-20]],"cmin":-30,"cmax":3}],"layout":{"scene":{"zaxis":{"range":[-50,0]}}}}"#;
        let light = RenderOptions::default();
        let alternative = RenderOptions::parse(
            &HashMap::from([
                ("dark".into(), "1".into()),
                ("contour_scale".into(), "viridis".into()),
                ("colorbar".into(), "0".into()),
            ]),
            false,
        );
        let render = |opts: &RenderOptions| {
            super::super::render(text, "Example", "3D", 900, "Lab", opts).unwrap()
        };
        assert_ne!(render(&light), render(&alternative));
        let malformed = text.replace("[-10,-30]", "[-10]");
        assert!(super::super::render(&malformed, "Example", "3D", 900, "Lab", &light).is_err());
    }
}
