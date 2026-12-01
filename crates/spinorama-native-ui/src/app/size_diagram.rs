//! Speaker size diagram for Data & EQ: an isometric box next to a
//! 1.7 m human silhouette, mirroring the website drawing
//! (`speaker_desc.html`), geometry in millimetres.

use gpui::prelude::*;
use gpui::{Context, Div, PathBuilder, Stateful, canvas, div, point, px};
use gpui_ui_kit::theme::ThemeExt;

use super::spinorama_app::SpinoramaApp;
use crate::preferences::Units;

const HEIGHT: f32 = 280.0;
const PERSON_MM: f64 = 1700.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Diagram {
    pub(super) width: f32,
    pub(super) front: [(f32, f32); 4],
    pub(super) top: [(f32, f32); 4],
    pub(super) side: [(f32, f32); 4],
    pub(super) head_center: (f32, f32),
    pub(super) head_radius: f32,
    pub(super) person: [((f32, f32), (f32, f32)); 5],
    pub(super) height_label: (f32, f32),
    pub(super) width_label: (f32, f32),
    pub(super) depth_label: (f32, f32),
    pub(super) person_label: (f32, f32),
    pub(super) height_line: ((f32, f32), (f32, f32)),
    pub(super) width_line: ((f32, f32), (f32, f32)),
    pub(super) depth_line: ((f32, f32), (f32, f32)),
}

fn label_pad(height_label: &str) -> f32 {
    (height_label.len() as f32 * 6.0 + 14.0).max(20.0)
}

pub(super) fn diagram(width_mm: f64, height_mm: f64, depth_mm: f64, height_text: &str) -> Diagram {
    let scale = (f64::from(HEIGHT) - 60.0) / height_mm.max(PERSON_MM);
    let iso = 0.35;
    let dx = (depth_mm * scale * iso) as f32;
    let dy = (depth_mm * scale * iso * 0.5) as f32;
    let bx = label_pad(height_text);
    let bw = (width_mm * scale) as f32;
    let bh = (height_mm * scale) as f32;
    let by = HEIGHT - 30.0 - bh;
    let ph = (PERSON_MM * scale) as f32;
    let pcx = bx + bw + dx + 30.0 + 12.0;
    let arm_w = ph * 0.12;
    let width = (pcx + arm_w + 30.0).max(200.0);
    let pbot = HEIGHT - 30.0;
    let head_r = (ph * 0.04).max(3.0);
    let neck = pbot - ph + head_r * 2.0 + 2.0;
    let shoulder = neck + ph * 0.05;
    let hip = neck + ph * 0.42;
    let leg_w = ph * 0.06;
    Diagram {
        width,
        front: [(bx, by), (bx + bw, by), (bx + bw, by + bh), (bx, by + bh)],
        top: [
            (bx, by),
            (bx + dx, by - dy),
            (bx + bw + dx, by - dy),
            (bx + bw, by),
        ],
        side: [
            (bx + bw, by),
            (bx + bw + dx, by - dy),
            (bx + bw + dx, by + bh - dy),
            (bx + bw, by + bh),
        ],
        head_center: (pcx, pbot - ph + head_r + 1.0),
        head_radius: head_r,
        person: [
            ((pcx, neck), (pcx, hip)),
            ((pcx - arm_w, shoulder + ph * 0.15), (pcx, shoulder)),
            ((pcx + arm_w, shoulder + ph * 0.15), (pcx, shoulder)),
            ((pcx - leg_w, pbot), (pcx, hip)),
            ((pcx + leg_w, pbot), (pcx, hip)),
        ],
        height_label: (bx - 10.0, by + bh / 2.0),
        width_label: (bx + bw / 2.0, by + bh + 24.0),
        depth_label: ((2.0 * (bx + bw) + dx) / 2.0 + 8.0, by - dy / 2.0 - 1.0),
        person_label: (pcx, pbot + 14.0),
        height_line: ((bx - 8.0, by), (bx - 8.0, by + bh)),
        width_line: ((bx, by + bh + 12.0), (bx + bw, by + bh + 12.0)),
        depth_line: (
            (bx + bw + 2.0, by + 2.0),
            (bx + bw + dx + 2.0, by - dy + 2.0),
        ),
    }
}

fn dimension_label(value_mm: f64, units: Units) -> String {
    match units {
        Units::Metric => super::speaker_info::format_value(value_mm),
        Units::Imperial => format!("{:.1}", value_mm * 0.039_370_08),
    }
}

impl SpinoramaApp {
    /// Isometric size diagram (box + human scale) under the
    /// vendor specifications, as on the website.
    pub(super) fn render_size_diagram(
        &self,
        width_mm: f64,
        height_mm: f64,
        depth_mm: f64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let units = self.local_state.values().units;
        let height_text = dimension_label(height_mm, units);
        let width_text = dimension_label(width_mm, units);
        let depth_text = dimension_label(depth_mm, units);
        let (unit_text, person_text) = match units {
            Units::Metric => ("mm", "1.7 m"),
            Units::Imperial => ("in", "5'7\""),
        };
        let geo = diagram(width_mm, height_mm, depth_mm, &height_text);
        let front_fill = theme.surface_hover;
        let side_fill = theme.surface;
        let stroke = theme.text_secondary;
        let label = |text: String, (x, y): (f32, f32), align_right: bool| {
            div()
                .absolute()
                .left(px(if align_right { x - 60.0 } else { x - 30.0 }))
                .top(px(y - 6.0))
                .w(px(60.0))
                .text_size(px(9.0))
                .text_color(theme.text_primary)
                .when(align_right, |el| el.text_right())
                .when(!align_right, |el| el.text_center())
                .child(text)
        };
        div()
            .id("speaker-size-diagram")
            .debug_selector(|| "speaker-size-diagram".into())
            .relative()
            .w(px(geo.width))
            .h(px(HEIGHT))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let origin = bounds.origin;
                        let mut poly = |points: [(f32, f32); 4], fill: gpui::Rgba| {
                            let mut builder = PathBuilder::fill();
                            builder.add_polygon(
                                &points.map(|(x, y)| point(origin.x + px(x), origin.y + px(y))),
                                true,
                            );
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, fill);
                            }
                            let mut outline = PathBuilder::stroke(px(1.0));
                            outline.add_polygon(
                                &points.map(|(x, y)| point(origin.x + px(x), origin.y + px(y))),
                                true,
                            );
                            if let Ok(path) = outline.build() {
                                window.paint_path(path, stroke);
                            }
                        };
                        poly(geo.top, side_fill);
                        poly(geo.side, side_fill);
                        poly(geo.front, front_fill);
                        let mut line = |a: (f32, f32), b: (f32, f32), width: f32| {
                            let mut builder = PathBuilder::stroke(px(width));
                            builder.move_to(point(origin.x + px(a.0), origin.y + px(a.1)));
                            builder.line_to(point(origin.x + px(b.0), origin.y + px(b.1)));
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, stroke);
                            }
                        };
                        line(geo.height_line.0, geo.height_line.1, 0.5);
                        line(geo.width_line.0, geo.width_line.1, 0.5);
                        line(geo.depth_line.0, geo.depth_line.1, 0.5);
                        for (index, (a, b)) in geo.person.into_iter().enumerate() {
                            line(a, b, if index == 0 { 2.0 } else { 1.5 });
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(geo.head_center.0 - geo.head_radius))
                    .top(px(geo.head_center.1 - geo.head_radius))
                    .w(px(geo.head_radius * 2.0))
                    .h(px(geo.head_radius * 2.0))
                    .rounded_full()
                    .bg(theme.text_secondary),
            )
            .child(label(height_text, geo.height_label, true))
            .child(label(width_text, geo.width_label, false))
            .child(label(depth_text, geo.depth_label, false))
            .child(label(person_text.into(), geo.person_label, false))
            .child(label(
                unit_text.into(),
                (
                    geo.front[0].0 + (geo.front[1].0 - geo.front[0].0) / 2.0,
                    HEIGHT - 4.0,
                ),
                false,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::diagram;

    #[test]
    fn genelec_8380a_proportions_match_the_website_math() {
        // 480 x 810 x 420 mm; person is 1700 mm and 220 px tall.
        let geo = diagram(480.0, 810.0, 420.0, "810");
        let box_h = geo.front[2].1 - geo.front[0].1;
        assert!((box_h - 810.0 * (220.0 / 1700.0)).abs() < 0.2, "{box_h}");
        let person_h = 250.0 - (geo.head_center.1 - geo.head_radius);
        assert!((person_h - 220.0).abs() < 1.5, "{person_h}");
        assert!(geo.width >= 200.0);
        assert!(geo.front[0].0 >= 20.0, "height label pad");
    }

    #[test]
    fn tall_speaker_scales_to_the_speaker_not_the_person() {
        let geo = diagram(400.0, 2000.0, 400.0, "2000");
        let box_h = geo.front[2].1 - geo.front[0].1;
        assert!((box_h - 220.0).abs() < 0.2, "{box_h}");
    }
}
