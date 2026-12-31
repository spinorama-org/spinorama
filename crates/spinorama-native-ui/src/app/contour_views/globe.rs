// Rust guideline compliant 2026-10-09

use super::{ContourAxes, ContourColors, ContourPoint, Projection, SpinoramaApp, sample};
use crate::api::ContourPlotData;
use crate::render::plot_text::paint_chart_text_at;
use crate::utils::format_frequency;
use d3rs::text::{GlyphTextConfig, HorizontalTextAnchor, VerticalTextAnchor};
use gpui::prelude::*;
use gpui::{Context, Div, PathBuilder, RenderImage, canvas, div, img, point, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::{Theme, ThemeExt};
use std::sync::Arc;

pub(super) fn pick(axes: ContourAxes, x: f64, y: f64, center_angle: f64) -> ContourPoint {
    let dx = x - 0.5;
    let dy = 0.5 - y;
    let radius = (2.0 * dx.hypot(dy)).min(1.0);
    let angle = if radius == 0.0 {
        center_angle
    } else {
        dy.atan2(dx).to_degrees()
    };
    let angle = if axes.angle.0 >= 0.0 && axes.angle.1 > 180.0 {
        angle.rem_euclid(360.0)
    } else if angle == -180.0 && axes.angle.0 > -180.0 && axes.angle.1 == 180.0 {
        180.0
    } else {
        angle
    };
    let (low, high) = axes.log_frequency;
    ContourPoint {
        frequency: (low + radius * (high - low)).exp(),
        angle,
    }
}

pub(super) fn raster(
    grid: &ContourPlotData,
    axes: ContourAxes,
    colors: ContourColors,
) -> image::RgbaImage {
    // Render at least two pixels per sample on the denser axis, up to a bounded texture size.
    let size = (2 * grid.freq_count.max(grid.angle_count)).clamp(512, 1536) as u32;
    let scale = colors.palette.color_scale();
    image::RgbaImage::from_fn(size, size, |x, y| {
        let x = (f64::from(x) + 0.5) / f64::from(size);
        let y = (f64::from(y) + 0.5) / f64::from(size);
        if (x - 0.5).hypot(y - 0.5) > 0.5 {
            return image::Rgba([0; 4]);
        }
        let at = pick(axes, x, y, 0.0);
        let Some((value, _)) = globe_sample(grid, axes, at) else {
            return image::Rgba([0; 4]);
        };
        let color = scale(colors.color_fraction(value));
        let byte = |channel: f32| (channel * 255.0).round() as u8;
        // GPUI consumes BGRA textures.
        image::Rgba([byte(color.b), byte(color.g), byte(color.r), 255])
    })
}

pub(super) fn globe_sample(
    grid: &ContourPlotData,
    axes: ContourAxes,
    at: ContourPoint,
) -> Option<(f64, bool)> {
    (axes.angle.0 <= at.angle && at.angle <= axes.angle.1)
        .then(|| sample(grid, at))
        .flatten()
}

fn globe_overlay_canvas(
    axes: ContourAxes,
    chosen: Option<ContourPoint>,
    show_grid: bool,
    label_size: f32,
    theme: &Theme,
) -> Div {
    let grid_color = theme.border;
    let text = GlyphTextConfig::horizontal(label_size, theme.text_primary);
    div().absolute().inset_0().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let center = bounds.center();
                let radius = f32::from(bounds.size.width) / 2.0;
                let (low, high) = axes.log_frequency;
                let radial = |frequency: f64| {
                    radius * ((frequency.ln() - low) / (high - low)).clamp(0.0, 1.0) as f32
                };
                let at = |distance: f32, angle: f32| {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    center + point(px(distance * cos), px(-distance * sin))
                };
                // Draw radial angle spokes every 30° around the globe; label all 12
                // angles on full/large globes and cardinal 90° angles on small cards.
                let all_angles: [f32; 12] = [
                    -150.0, -120.0, -90.0, -60.0, -30.0, 0.0, 30.0, 60.0, 90.0, 120.0, 150.0, 180.0,
                ];
                let show_all_labels = radius >= 95.0;
                for angle in all_angles {
                    let deg = angle as i32;
                    let cardinal = matches!(deg, -90 | 0 | 90 | 180);
                    if show_grid {
                        let stroke = if cardinal { 1.0 } else { 0.75 };
                        let mut line = PathBuilder::stroke(px(stroke));
                        line.move_to(center);
                        line.line_to(at(radius, angle));
                        if let Ok(path) = line.build() {
                            window.paint_path(path, grid_color);
                        }
                    }
                    if cardinal || show_all_labels {
                        let label = match deg {
                            -150 => "−150°",
                            -120 => "−120°",
                            -90 => "−90°",
                            -60 => "−60°",
                            -30 => "−30°",
                            0 => "0°",
                            30 => "30°",
                            60 => "60°",
                            90 => "90°",
                            120 => "120°",
                            150 => "150°",
                            _ => "±180°",
                        };
                        let margin = match deg {
                            180 => 1.55,
                            -150 | 150 | -120 | 120 => 1.45,
                            _ => 1.18,
                        };
                        let p = at(radius + label_size * margin, angle);
                        paint_chart_text_at(
                            window,
                            cx,
                            label,
                            p.x.into(),
                            p.y.into(),
                            &text,
                            HorizontalTextAnchor::Middle,
                            VerticalTextAnchor::Middle,
                        );
                    }
                }
                let mut last_radius = -label_size * 2.0;
                let frequencies = [100.0_f64, 1000.0, 10_000.0]
                    .into_iter()
                    .filter(|hz| low < hz.ln() && hz.ln() < high)
                    .chain(std::iter::once(high.exp()));
                for freq in frequencies {
                    let ring_radius = radial(freq);
                    if show_grid {
                        let mut ring = PathBuilder::stroke(px(1.0));
                        ring.move_to(at(ring_radius, 0.0));
                        for angle in (5..=360).step_by(5) {
                            ring.line_to(at(ring_radius, angle as f32));
                        }
                        if let Ok(path) = ring.build() {
                            window.paint_path(path, grid_color);
                        }
                    }
                    if ring_radius - last_radius >= label_size * 2.6 {
                        let p = at(ring_radius, 45.0);
                        let frequency = format_frequency(freq.round());
                        let label = frequency
                            .strip_suffix('k')
                            .map_or_else(|| format!("{frequency} Hz"), |khz| format!("{khz} kHz"));
                        paint_chart_text_at(
                            window,
                            cx,
                            &label,
                            p.x.into(),
                            p.y.into(),
                            &text,
                            HorizontalTextAnchor::Middle,
                            VerticalTextAnchor::Middle,
                        );
                        last_radius = ring_radius;
                    }
                }
                if let Some(chosen) = chosen {
                    let marker = at(radial(chosen.frequency), chosen.angle as f32);
                    for (size, color) in [(6.0, gpui::black()), (4.0, gpui::white())] {
                        let r = px(size);
                        let mut diamond = PathBuilder::fill();
                        diamond.move_to(point(marker.x, marker.y - r));
                        diamond.line_to(point(marker.x + r, marker.y));
                        diamond.line_to(point(marker.x, marker.y + r));
                        diamond.line_to(point(marker.x - r, marker.y));
                        diamond.close();
                        if let Ok(path) = diamond.build() {
                            window.paint_path(path, color);
                        }
                    }
                }
            },
        )
        .size_full(),
    )
}

/// Render a full measured globe preview (circular heatmap, radial angle spokes,
/// frequency rings, perimeter labels, and optional SPL colorbar) for gallery/details cards.
pub(in crate::app) fn render_globe_preview(
    axes: ContourAxes,
    image: Arc<RenderImage>,
    display: crate::types::GraphDisplayOptions,
    (width, height): (f32, f32),
    theme: &Theme,
) -> Div {
    let card_scale = (width / 460.0).clamp(0.78, 1.0);
    let label_size = (11.0 * display.text_size.scale() * card_scale)
        .round()
        .max(8.0);
    let gap = 4.0_f32;
    let colors = ContourColors {
        palette: display.contour_palette,
        bands: display.contour_bands,
    };
    let colorbar_layout = super::super::ColorbarLayout::new(
        display,
        width.max(40.0),
        (width * 0.72).max(80.0),
        (label_size * 0.92).round().max(8.0),
        (11.0 * card_scale).round().max(8.0),
        Some(gap),
    );
    let colorbar_height = if display.colorbar {
        gap + colorbar_layout.height()
    } else {
        0.0
    };
    let size = width.min((height - colorbar_height).max(48.0));
    let gutter = label_size * 2.4;
    let diameter = (size - 2.0 * gutter).max(32.0);
    let grid = globe_overlay_canvas(axes, None, display.grid, label_size, theme);
    div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(gap))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(diameter + 2.0 * gutter))
                .child(
                    div()
                        .relative()
                        .size(px(diameter))
                        .child(img(image).size_full())
                        .child(grid),
                ),
        )
        .when(display.colorbar, |el| {
            el.child(super::super::render_contour_colorbar(
                colorbar_layout,
                true,
                super::super::ColorbarColors::Contour(colors),
                theme,
            ))
        })
}

impl SpinoramaApp {
    pub(in crate::app) fn render_measured_globe_fallback(
        &self,
        axes: ContourAxes,
        cx: &mut Context<Self>,
    ) -> Div {
        let display = self.speaker_display();
        self.render_measured_globe(
            axes,
            self.contour_point(axes),
            self.content_width.min(self.content_height * 0.7).min(640.0),
            ContourColors {
                palette: display.contour_palette,
                bands: display.contour_bands,
            },
            cx,
        )
    }

    pub(super) fn render_measured_globe(
        &self,
        axes: ContourAxes,
        chosen: ContourPoint,
        size: f32,
        colors: ContourColors,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let display = self.speaker_display();
        let label_size = 11.0 * display.text_size.scale();
        let gutter = label_size * 2.8;
        let diameter = (size - 2.0 * gutter).max(32.0);
        let image = self.cached_contour_texture(Projection::Globe, colors, |grid| {
            Some(raster(grid, axes, colors))
        });
        let grid = globe_overlay_canvas(axes, Some(chosen), display.grid, label_size, &theme);

        let gap = cx.design().spacing.control_gap;
        div().flex().justify_center().py(px(gap)).child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(diameter + 2.0 * gutter))
                .child(
                    self.bind_contour_field(
                        div()
                            .id("measured-globe-field")
                            .debug_selector(|| "measured-globe-field".into())
                            .relative()
                            .size(px(diameter))
                            .when_some(image, |el, image| el.child(img(image).size_full()))
                            .child(grid),
                        axes,
                        Projection::Globe,
                        cx,
                    ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globe_reads_measured_angles_without_extending_the_plane() {
        let grid = ContourPlotData {
            freq: vec![100.0, 1000.0, 10_000.0],
            angles: vec![-90.0, 0.0, 90.0],
            spl: vec![-40.0, -42.375, -44.0, -4.0, 0.0, -6.0, -7.0, 6.125, 4.0],
            freq_count: 3,
            angle_count: 3,
        };
        let axes = ContourAxes::from_grid(&grid).unwrap();
        let upper = pick(axes, 0.5, 0.25, 0.0);
        assert_eq!(upper.angle, 90.0);
        assert!((upper.frequency - 1000.0).abs() < 1e-9);
        assert!((globe_sample(&grid, axes, upper).unwrap().0 - 6.125).abs() < 1e-9);
        let lower = pick(axes, 0.5, 0.75, 0.0);
        assert!((globe_sample(&grid, axes, lower).unwrap().0 + 42.375).abs() < 1e-9);
        let unmeasured = pick(axes, 0.25, 0.5, 0.0);
        assert!(globe_sample(&grid, axes, unmeasured).is_none());
    }

    #[test]
    fn globe_bands_quantizes_colors_to_3db_steps() {
        let grid = ContourPlotData {
            freq: vec![100.0, 1000.0, 10_000.0],
            angles: vec![-180.0, -90.0, 0.0, 90.0, 180.0],
            spl: vec![
                -28.0, -24.0, -20.0, -15.0, -10.0, -5.0, 0.0, 2.0, -3.0, -12.0, -18.0, -22.0,
                -28.0, -24.0, -20.0,
            ],
            freq_count: 3,
            angle_count: 5,
        };
        let axes = ContourAxes::from_grid(&grid).unwrap();
        let palette = |img: &image::RgbaImage| -> usize {
            img.pixels()
                .filter(|p| p[3] == 255)
                .collect::<std::collections::HashSet<_>>()
                .len()
        };
        let smooth = raster(
            &grid,
            axes,
            ContourColors {
                palette: crate::types::Colormap::Spinorama,
                bands: false,
            },
        );
        let banded = raster(
            &grid,
            axes,
            ContourColors {
                palette: crate::types::Colormap::Spinorama,
                bands: true,
            },
        );
        assert!(palette(&smooth) > super::super::CONTOUR_BAND_COUNT as usize);
        assert!((2..=super::super::CONTOUR_BAND_COUNT as usize).contains(&palette(&banded)));
    }
}
