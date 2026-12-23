//! Pure-Rust on-the-fly rasterizer for local offline plot caching.
//!
//! Generates pixel-only PNG snapshots from already-loaded in-memory
//! measurement curves or contour grids so unrestricted measurements can
//! be viewed offline without ever storing raw JSON or SVG numeric traces
//! on disk and without calling server-side picture render endpoints.

use crate::render::frequency_domains;
use crate::types::{GraphDef, GraphDisplayOptions, PlotData, TraceKind, TraceMode};
use image::{ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;

fn encode_png(image: &RgbaImage) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .ok()?;
    Some(bytes)
}

fn put_pixel(img: &mut RgbaImage, x: i32, y: i32, color: Rgba<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, color);
    }
}

fn draw_line(
    img: &mut RgbaImage,
    (x0, y0): (i32, i32),
    (x1, y1): (i32, i32),
    color: Rgba<u8>,
    thick: bool,
    dashed: bool,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    let mut step = 0_i32;
    loop {
        if !dashed || (step / 6) % 2 == 0 {
            put_pixel(img, x, y, color);
            if thick {
                put_pixel(img, x + 1, y, color);
                put_pixel(img, x, y + 1, color);
            }
        }
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
        step += 1;
    }
}

/// Renders an in-memory frequency/SPL plot into lossless PNG bytes (pixels only).
pub(crate) fn render_plot_raster(
    plot: &PlotData,
    def: &GraphDef,
    options: &GraphDisplayOptions,
    dark: bool,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    if width < 32 || height < 32 {
        return None;
    }
    let visible_scatter = plot
        .traces
        .iter()
        .any(|t| t.visible && t.kind == TraceKind::Scatter && !t.x.is_empty());
    if !visible_scatter {
        return None;
    }

    let bg = if dark {
        Rgba([19, 19, 24, 255])
    } else {
        Rgba([250, 248, 255, 255])
    };
    let field_bg = if dark {
        Rgba([14, 14, 19, 255])
    } else {
        Rgba([255, 255, 255, 255])
    };
    let grid_color = if dark {
        Rgba([54, 54, 64, 255])
    } else {
        Rgba([224, 224, 232, 255])
    };
    let border_color = if dark {
        Rgba([118, 118, 128, 255])
    } else {
        Rgba([150, 150, 162, 255])
    };

    let mut img = RgbaImage::from_pixel(width, height, bg);
    let pad_l = 24_i32;
    let pad_r = 16_i32;
    let pad_t = 16_i32;
    let pad_b = 20_i32;
    let plot_w = (width as i32 - pad_l - pad_r).max(1);
    let plot_h = (height as i32 - pad_t - pad_b).max(1);

    for y in pad_t..(pad_t + plot_h) {
        for x in pad_l..(pad_l + plot_w) {
            put_pixel(&mut img, x, y, field_bg);
        }
    }

    let domains = frequency_domains(plot, def, options);
    let x_to_px = |v: f64| -> Option<i32> {
        if !v.is_finite() {
            return None;
        }
        let t = if domains.log_x {
            if v <= 0.0 || domains.x.0 <= 0.0 || domains.x.1 <= domains.x.0 {
                return None;
            }
            (v.ln() - domains.x.0.ln()) / (domains.x.1.ln() - domains.x.0.ln())
        } else {
            (v - domains.x.0) / (domains.x.1 - domains.x.0)
        };
        Some(pad_l + (t * f64::from(plot_w)).round() as i32)
    };
    let y_to_px = |v: f64, domain: (f64, f64)| -> Option<i32> {
        if !v.is_finite() || domain.1 <= domain.0 {
            return None;
        }
        let t = (domain.1 - v) / (domain.1 - domain.0);
        Some(pad_t + (t * f64::from(plot_h)).round() as i32)
    };

    if options.grid {
        if domains.log_x {
            for freq in [
                20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0,
            ] {
                if freq >= domains.x.0
                    && freq <= domains.x.1
                    && let Some(x) = x_to_px(freq)
                {
                    draw_line(
                        &mut img,
                        (x, pad_t),
                        (x, pad_t + plot_h),
                        grid_color,
                        false,
                        false,
                    );
                }
            }
        }
        let step = 5.0;
        let first = (domains.y.0 / step).ceil() * step;
        let mut level = first;
        while level <= domains.y.1 + 1e-6 {
            if let Some(y) = y_to_px(level, domains.y) {
                draw_line(
                    &mut img,
                    (pad_l, y),
                    (pad_l + plot_w, y),
                    grid_color,
                    false,
                    false,
                );
            }
            level += step;
        }
    }

    for trace in &plot.traces {
        if !trace.visible
            || trace.kind != TraceKind::Scatter
            || trace.mode == TraceMode::None
            || trace.fill.is_some()
        {
            continue;
        }
        let domain = if trace.secondary_axis {
            domains.secondary.unwrap_or(domains.y)
        } else {
            domains.y
        };
        let rgba = trace.color.to_rgba();
        let color = Rgba([
            (rgba.r * 255.0).round() as u8,
            (rgba.g * 255.0).round() as u8,
            (rgba.b * 255.0).round() as u8,
            255,
        ]);
        let dashed = trace.dash.is_some();
        let thick = trace.stroke_width >= 1.5;
        let mut prev: Option<(i32, i32)> = None;
        for (&fx, &fy) in trace.x.iter().zip(&trace.y) {
            if !fx.is_finite() || !fy.is_finite() || fx < domains.x.0 || fx > domains.x.1 {
                prev = None;
                continue;
            }
            let Some(px_x) = x_to_px(fx) else {
                prev = None;
                continue;
            };
            let Some(px_y) = y_to_px(fy, domain) else {
                prev = None;
                continue;
            };
            let clamped = (
                px_x.clamp(pad_l, pad_l + plot_w),
                px_y.clamp(pad_t, pad_t + plot_h),
            );
            if let Some(start) = prev {
                draw_line(&mut img, start, clamped, color, thick, dashed);
            }
            prev = Some(clamped);
        }
    }

    // Crisp plot border
    let x_end = pad_l + plot_w;
    let y_end = pad_t + plot_h;
    draw_line(
        &mut img,
        (pad_l, pad_t),
        (x_end, pad_t),
        border_color,
        false,
        false,
    );
    draw_line(
        &mut img,
        (pad_l, y_end),
        (x_end, y_end),
        border_color,
        false,
        false,
    );
    draw_line(
        &mut img,
        (pad_l, pad_t),
        (pad_l, y_end),
        border_color,
        false,
        false,
    );
    draw_line(
        &mut img,
        (x_end, pad_t),
        (x_end, y_end),
        border_color,
        false,
        false,
    );

    encode_png(&img)
}

/// Encodes a GPUI BGRA raster (such as `contour_views::preview_raster`) into PNG bytes.
pub(crate) fn encode_bgra_png(bgra: &RgbaImage) -> Option<Vec<u8>> {
    let mut rgba = bgra.clone();
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    encode_png(&rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{GenericTrace, PlotLayout};

    #[test]
    fn renders_valid_png_without_json_payload() {
        let mut trace = GenericTrace::new(TraceKind::Scatter, "On Axis");
        trace.x = vec![20.0, 100.0, 1000.0, 10000.0, 20000.0];
        trace.y = vec![-10.0, 0.0, 1.0, -1.0, -4.0];
        let plot = PlotData {
            traces: vec![trace],
            layout: PlotLayout::default(),
        };
        let def = *crate::types::graph_for_measurement("On Axis").unwrap();
        let bytes = render_plot_raster(
            &plot,
            &def,
            &GraphDisplayOptions::default(),
            false,
            400,
            250,
        )
        .expect("raster bytes");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::load_from_memory(&bytes).expect("valid png");
        assert_eq!(decoded.width(), 400);
        assert_eq!(decoded.height(), 250);
    }
}
