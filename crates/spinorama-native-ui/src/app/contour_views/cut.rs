// Rust guideline compliant 2026-10-09

use super::{
    ContourAxes, ContourPoint, Projection, SpinoramaApp, frequency_bracket, sample_row,
    spl_fraction,
};
use crate::render::plot_text::paint_chart_text_at;
use d3rs::text::{GlyphTextConfig, HorizontalTextAnchor, VerticalTextAnchor};
use gpui::prelude::*;
use gpui::{Context, Div, Hsla, PathBuilder, canvas, div, point, px};
use gpui_ui_kit::theme::ThemeExt;

impl SpinoramaApp {
    pub(super) fn render_contour_cut(
        &self,
        axes: ContourAxes,
        chosen: ContourPoint,
        reading: Option<(f64, bool)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(grid) = self.active_contour_data() else {
            return div();
        };
        let bins = frequency_bracket(grid, chosen.frequency);
        let points: Vec<_> = grid
            .angles
            .iter()
            .enumerate()
            .map(|(row, &angle)| (angle, sample_row(grid, row, bins)))
            .collect();
        let display = self.speaker_display();
        let theme = cx.theme();
        let size = self
            .content_width
            .min((self.content_height - 96.0).max(160.0))
            .min(540.0);
        let center = size / 2.0;
        let radius = (center - 34.0 * display.text_size.scale()).max(35.0);
        let colors = display.contour_palette.color_scale();
        let stroke = 2.5 * display.line_width.scale();
        let label = GlyphTextConfig::horizontal(
            11.0 * display.text_size.scale(),
            Hsla::from(theme.text_primary),
        );
        let grid_color = Hsla::from(theme.border);
        let probe_color = Hsla::from(theme.text_primary);
        let left_angle = if axes.angle.0 >= 0.0 && axes.angle.1 > 180.0 {
            "270°"
        } else {
            "−90°"
        };
        let chart = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let ox = f32::from(bounds.origin.x) + center;
                let oy = f32::from(bounds.origin.y) + center;
                let at = |angle: f64, r: f32| {
                    let theta = angle.to_radians();
                    point(
                        px(ox + r * theta.sin() as f32),
                        px(oy - r * theta.cos() as f32),
                    )
                };
                let ring_radius = |spl| radius * spl_fraction(spl) as f32;
                let mut line = |start, end, width, color| {
                    let mut path = PathBuilder::stroke(px(width));
                    path.move_to(start);
                    path.line_to(end);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                };
                if display.grid {
                    for angle in (0..360).step_by(45).map(f64::from) {
                        line(at(0.0, 0.0), at(angle, radius), 1.0, grid_color);
                    }
                }
                line(at(0.0, 0.0), at(chosen.angle, radius), 1.3, probe_color);
                for samples in points.windows(2) {
                    let [(a, Some(spl_a)), (b, Some(spl_b))] = samples else {
                        continue;
                    };
                    let start = at(*a, ring_radius(*spl_a));
                    let end = at(*b, ring_radius(*spl_b));
                    line(start, end, stroke + 1.6, probe_color);
                    line(
                        start,
                        end,
                        stroke,
                        Hsla::from(colors(spl_fraction((spl_a + spl_b) / 2.0)).to_rgba()),
                    );
                }
                for (spl, title) in [
                    (-20.0, Some("−20")),
                    (-10.0, Some("−10")),
                    (0.0, Some("0 dB")),
                    (3.0, None),
                ] {
                    let r = ring_radius(spl);
                    let mut ring = PathBuilder::stroke(px(0.75));
                    ring.move_to(at(0.0, r));
                    for l in 1..=72 {
                        ring.line_to(at(f64::from(l) * 5.0, r));
                    }
                    if display.grid
                        && let Ok(path) = ring.build()
                    {
                        window.paint_path(path, grid_color);
                    }
                    if let Some(text) = title {
                        paint_chart_text_at(
                            window,
                            cx,
                            text,
                            ox + 4.0,
                            oy - r,
                            &label,
                            HorizontalTextAnchor::Start,
                            VerticalTextAnchor::Middle,
                        );
                    }
                }
                for (angle, text) in [
                    (0.0, "0°"),
                    (90.0, "90°"),
                    (180.0, "180°"),
                    (-90.0, left_angle),
                ] {
                    let pos = at(angle, radius + 16.0);
                    paint_chart_text_at(
                        window,
                        cx,
                        text,
                        f32::from(pos.x),
                        f32::from(pos.y),
                        &label,
                        HorizontalTextAnchor::Middle,
                        VerticalTextAnchor::Middle,
                    );
                }
                if let Some((spl, _)) = reading {
                    let pos = at(chosen.angle, ring_radius(spl));
                    let mut marker = PathBuilder::fill();
                    marker.move_to(point(pos.x, pos.y - px(6.0)));
                    marker.line_to(point(pos.x + px(6.0), pos.y));
                    marker.line_to(point(pos.x, pos.y + px(6.0)));
                    marker.line_to(point(pos.x - px(6.0), pos.y));
                    marker.close();
                    if let Ok(path) = marker.build() {
                        window.paint_path(path, probe_color);
                    }
                }
            },
        )
        .absolute()
        .inset_0();
        div().flex().justify_center().child(
            self.bind_contour_field(
                div()
                    .id("contour-polar-field")
                    .debug_selector(|| "contour-polar-field".into())
                    .relative()
                    .size(px(size))
                    .child(chart),
                axes,
                Projection::Polar,
                cx,
            ),
        )
    }
}
