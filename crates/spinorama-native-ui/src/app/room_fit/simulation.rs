use super::*;
use crate::app::drag_surface::{Phase, interactive};
use crate::app::response_preview::trace;
use crate::room_fit::bass::{BassResponse, GRID, Scene, frequencies};
use crate::types::GenericTrace;
use gpui::{Bounds, Pixels, Point};
use gpui::{PathBuilder, Task, canvas, point, rgb};
use gpui_ui_kit::Slider;
use std::rc::Rc;

pub(super) struct BassUi {
    source: [f64; 3],
    seat: [f64; 3],
    frequency: f64,
    show_response: bool,
    dragging: Option<(Marker, Option<u64>, Point<Pixels>)>,
    dual: bool,
    preview: Option<(Scene, Rc<BassResponse>)>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    solver: Option<(Scene, Result<Rc<BassResponse>, String>)>,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pending: Option<Scene>,
    speaker: Option<MeasurementRef>,
    curve: Result<GenericTrace, String>,
    load: Option<Task<()>>,
}

impl Default for BassUi {
    fn default() -> Self {
        Self {
            source: [0.2, 0.12, 0.1],
            seat: [0.5, 0.62, 0.45],
            frequency: 50.,
            show_response: false,
            dragging: None,
            dual: false,
            preview: None,
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            solver: None,
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            pending: None,
            speaker: None,
            curve: Err(String::new()),
            load: None,
        }
    }
}

fn color(db: f64) -> gpui::Rgba {
    let t = ((db + 18.) / 36.).clamp(0., 1.);
    let (start, end, t) = if t < 0.5 {
        ([39., 85., 173.], [222., 231., 232.], t * 2.)
    } else {
        ([222., 231., 232.], [202., 73., 36.], (t - 0.5) * 2.)
    };
    let [r, g, b] = std::array::from_fn(|i| (start[i] + (end[i] - start[i]) * t) as u32);
    rgb((r << 16) | (g << 8) | b)
}

#[derive(Clone, Copy)]
enum Marker {
    Sub,
    Mirror,
    Listener,
}

#[derive(Clone, Copy)]
struct Projection {
    origin: Point<Pixels>,
    scale: f64,
}

impl Projection {
    fn new(bounds: Bounds<Pixels>, [x, y, z]: [f64; 3]) -> Self {
        let w = f32::from(bounds.size.width) as f64;
        let h = f32::from(bounds.size.height) as f64;
        let extent_x = x + 0.62 * y;
        let extent_y = z + 0.4 * y;
        let scale = ((w - 20.) / extent_x)
            .min((h - 16.) / extent_y)
            .max(f64::EPSILON);
        Self {
            origin: point(
                bounds.left() + px(((w - extent_x * scale) * 0.5) as f32),
                bounds.top() + px(((h + extent_y * scale) * 0.5) as f32),
            ),
            scale,
        }
    }

    fn screen(self, [x, y, z]: [f64; 3]) -> Point<Pixels> {
        point(
            self.origin.x + px((self.scale * (x + 0.62 * y)) as f32),
            self.origin.y - px((self.scale * (z + 0.4 * y)) as f32),
        )
    }

    fn floor(self, point: Point<Pixels>, z: f64) -> [f64; 2] {
        let y = (f32::from(self.origin.y - point.y) as f64 / self.scale - z) / 0.4;
        [
            f32::from(point.x - self.origin.x) as f64 / self.scale - 0.62 * y,
            y,
        ]
    }
}

fn room_view(
    scene: Scene,
    result: Rc<BassResponse>,
    edge: gpui::Rgba,
    cx: &Context<SpinoramaApp>,
) -> Stateful<Div> {
    let map = div()
        .id("bass-room-view")
        .debug_selector(|| "bass-room-view".into())
        .relative()
        .w_full()
        .h(px(240.))
        .flex_none()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let [x, y, z] = scene.dims;
                    let projection = Projection::new(bounds, scene.dims);
                    let project = |p| projection.screen(p);
                    let paint = |window: &mut gpui::Window,
                                 p: &[[f64; 3]],
                                 fill: bool,
                                 ink: gpui::Rgba| {
                        let mut path = if fill {
                            PathBuilder::fill()
                        } else {
                            PathBuilder::stroke(px(1.))
                        };
                        path.add_polygon(&p.iter().map(|p| project(*p)).collect::<Vec<_>>(), fill);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, ink);
                        }
                    };
                    for height in [0., z] {
                        paint(
                            window,
                            &[
                                [0., 0., height],
                                [x, 0., height],
                                [x, y, height],
                                [0., y, height],
                                [0., 0., height],
                            ],
                            false,
                            edge,
                        );
                    }
                    for xx in [0., x] {
                        for yy in [0., y] {
                            paint(window, &[[xx, yy, 0.], [xx, yy, z]], false, edge);
                        }
                    }
                    let level = scene.seat[2];
                    for j in 0..GRID {
                        for i in 0..GRID {
                            let cell = |a: usize, b: usize| {
                                [
                                    x * a as f64 / GRID as f64,
                                    y * b as f64 / GRID as f64,
                                    level,
                                ]
                            };
                            paint(
                                window,
                                &[
                                    cell(i, j),
                                    cell(i + 1, j),
                                    cell(i + 1, j + 1),
                                    cell(i, j + 1),
                                ],
                                true,
                                color(result.field[j * GRID + i]),
                            );
                        }
                    }
                    for (p, ink) in scene
                        .sources()
                        .into_iter()
                        .map(|p| (p, rgb(0x933aa1)))
                        .chain([(scene.seat, rgb(0x08754f))])
                    {
                        paint(window, &[[p[0], p[1], 0.], p], false, ink);
                        let center = project(p);
                        let mut dot = PathBuilder::fill();
                        dot.add_polygon(
                            &(0..12)
                                .map(|i| {
                                    let a = i as f32 * std::f32::consts::TAU / 12.;
                                    point(center.x + px(5. * a.cos()), center.y + px(5. * a.sin()))
                                })
                                .collect::<Vec<_>>(),
                            true,
                        );
                        if let Ok(path) = dot.build() {
                            window.paint_path(path, ink);
                        }
                    }
                },
            )
            .size_full(),
        );
    interactive(map, cx, move |app, phase, contact, area, position| {
        let ui = &mut app.room_fit_ui.bass;
        let projection = Projection::new(area, scene.dims);
        match phase {
            Phase::Start if ui.dragging.is_none() && area.contains(&position) => {
                let hit = scene
                    .sources()
                    .into_iter()
                    .zip([Marker::Sub, Marker::Mirror])
                    .chain([(scene.seat, Marker::Listener)])
                    .map(|(p, m)| {
                        let offset = projection.screen(p) - position;
                        (m, offset, f32::from(offset.x).hypot(f32::from(offset.y)))
                    })
                    .filter(|(_, _, distance)| *distance <= 24.)
                    .min_by(|a, b| a.2.total_cmp(&b.2));
                let Some((marker, offset, _)) = hit else {
                    return false;
                };
                ui.dragging = Some((marker, contact, offset));
            }
            Phase::Move | Phase::End => {
                let Some((marker, active, offset)) = ui.dragging else {
                    return false;
                };
                if active != contact {
                    return false;
                }
                if matches!(phase, Phase::End) {
                    ui.dragging = None;
                } else {
                    let p = if matches!(marker, Marker::Listener) {
                        &mut ui.seat
                    } else {
                        &mut ui.source
                    };
                    let [x, y] = projection.floor(position + offset, p[2] * scene.dims[2]);
                    let across = x / scene.dims[0];
                    p[0] = (if matches!(marker, Marker::Mirror) {
                        1. - across
                    } else {
                        across
                    })
                    .clamp(0.02, 0.98);
                    p[1] = (y / scene.dims[1]).clamp(0.02, 0.98);
                }
            }
            _ => return false,
        }
        true
    })
}

fn level_curve(curve: &GenericTrace, gains: &[f64]) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mut freq = Vec::new();
    let mut measured = Vec::new();
    let mut predicted = Vec::new();
    for (f, gain) in frequencies().into_iter().zip(gains) {
        let Some(spl) =
            crate::data_export::sample_log(&curve.x, &curve.y, f).filter(|v| v.is_finite())
        else {
            continue;
        };
        freq.push(f);
        measured.push(spl);
        predicted.push(spl + gain);
    }
    (freq, measured, predicted)
}

impl BassUi {
    pub(super) fn place_listener(&mut self, room: RoomInput) {
        let dims = [room.width_m, room.length_m, room.height_m];
        let delta: [f64; 3] = std::array::from_fn(|i| (self.seat[i] - self.source[i]) * dims[i]);
        let length = delta.iter().map(|x| x * x).sum::<f64>().sqrt();
        if length > 0. {
            self.seat = std::array::from_fn(|i| {
                (self.source[i] + delta[i] * room.distance_m / (length * dims[i])).clamp(0.02, 0.98)
            });
        }
    }
    pub(super) fn distance(&self, room: RoomInput) -> f64 {
        [room.width_m, room.length_m, room.height_m]
            .iter()
            .enumerate()
            .map(|(i, dim)| ((self.source[i] - self.seat[i]) * dim).powi(2))
            .sum::<f64>()
            .sqrt()
    }
}
impl SpinoramaApp {
    fn load_room_speaker(&mut self, cx: &mut Context<Self>) {
        let reference = self.room_fit_ui.speaker.clone();
        if self.room_fit_ui.bass.speaker == reference {
            return;
        }
        self.room_fit_ui.bass.speaker = reference.clone();
        self.room_fit_ui.bass.load = None;
        self.room_fit_ui.bass.curve = Err("Loading speaker response…".into());
        if let Some(m) = reference {
            let task = self.load_reference_curves(m.clone(), cx);
            self.room_fit_ui.bass.load = Some(cx.spawn(async move |app, cx| {
                let curve = task.await.and_then(|curves| {
                    curves
                        .into_iter()
                        .find(|t| t.name == "On Axis")
                        .ok_or_else(|| "On-axis measurement unavailable".to_owned())
                });
                let _ = app.update(cx, |app, cx| {
                    if app.room_fit_ui.bass.speaker.as_ref() == Some(&m) {
                        app.room_fit_ui.bass.curve = curve;
                        cx.notify();
                    }
                });
            }));
        }
    }

    pub(super) fn format_room_length(&self, metres: f64) -> String {
        if self.local_state.values().units == crate::preferences::Units::Imperial {
            format!("{:.1} ft", metres * 3.280_84)
        } else {
            format!("{metres:.2} m")
        }
    }

    pub(super) fn render_bass_simulation(
        &mut self,
        room: RoomInput,
        cx: &mut Context<Self>,
    ) -> Div {
        self.load_room_speaker(cx);
        let container_width = self.content_width.min(720.0);
        let slider_width = if container_width < 360.0 {
            (container_width - 24.0).clamp(160.0, 260.0)
        } else {
            ((container_width - 60.0) / 2.0).clamp(105.0, 248.0)
        };
        let ui = &mut self.room_fit_ui.bass;
        let dims = [room.width_m, room.length_m, room.height_m];
        let metres = |p: [f64; 3]| std::array::from_fn(|i| p[i] * dims[i]);
        let scene = Scene {
            dims,
            source: metres(ui.source),
            seat: metres(ui.seat),
            hz: ui.frequency,
            dual: ui.dual,
            rt60: room.rt60_s,
        };
        let preview = match &ui.preview {
            Some((old, response)) if *old == scene => response.clone(),
            _ => {
                let value = Rc::new(scene.preview());
                ui.preview = Some((scene, value.clone()));
                value
            }
        };
        let engine = "Fourth-order image sources (24×24 grid)";
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        let (result, engine, solver) = {
            let mut engine = engine;
            let mut result = preview;
            let mut solver = div();
            if let Some((key, done)) = &ui.solver {
                if *key == scene {
                    match done {
                        Ok(r) => {
                            result = r.clone();
                            engine = "Sonium fast-hybrid";
                        }
                        Err(e) => solver = solver.child(format!("Sonium unavailable · {e}. Set SPINORAMA_SONIUM_PYTHON to a Python environment with sonium-py installed.")),
                    }
                } else if done.is_ok() {
                    solver = solver.child("Geometry changed — click Run Sonium to refresh.");
                }
            }
            let running = ui.pending.is_some();
            solver = solver.debug_selector(|| "run-sonium".into()).child(
                Button::new(
                    "room-sonium",
                    if running { "Solving…" } else { "Run Sonium" },
                )
                .disabled(running)
                .on_click_event(cx.listener(move |app, _, _, cx| {
                    if app.room_fit_ui.bass.pending.is_some() {
                        return;
                    }
                    app.room_fit_ui.bass.pending = Some(scene);
                    let python = std::env::var_os("SPINORAMA_SONIUM_PYTHON")
                        .or_else(|| {
                            let venv = std::path::Path::new(".venv/bin/python");
                            venv.exists().then(|| venv.as_os_str().to_os_string())
                        })
                        .unwrap_or_else(|| {
                            if cfg!(target_os = "windows") {
                                "python".into()
                            } else {
                                "python3".into()
                            }
                        });
                    let task = cx
                        .background_executor()
                        .spawn(async move { scene.sonium(python) });
                    cx.spawn(async move |app, cx| {
                        let answer = task.await;
                        let _ = app.update(cx, |app, cx| {
                            app.room_fit_ui.bass.pending = None;
                            app.room_fit_ui.bass.solver = Some((scene, answer.map(Rc::new)));
                            cx.notify();
                        });
                    })
                    .detach();
                    cx.notify();
                })),
            );
            (result, engine, solver)
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let (result, solver) = (preview, div());
        let imperial = self.local_state.values().units == crate::preferences::Units::Imperial;
        let fmt_pos = |m: f64| {
            if imperial {
                format!("{:.1} ft", m * 3.280_84)
            } else {
                format!("{m:.2} m")
            }
        };
        let mut controls = div().flex().flex_wrap().gap_3();
        for (is_seat, position, title) in
            [(false, ui.source, "Subwoofer"), (true, ui.seat, "Listener")]
        {
            let mut group = div().min_w(px(140.)).max_w(px(270.)).flex_1().child(title);
            for (i, label) in ["Across", "Depth", "Height"].into_iter().enumerate() {
                group = group
                    .child(
                        div()
                            .text_xs()
                            .child(format!("{label}  {}", fmt_pos(position[i] * dims[i]))),
                    )
                    .child(
                        Slider::new(format!("bass-{title}-{i}"))
                            .aria_label(format!("{title} {label}"))
                            .width(slider_width)
                            .range(0.02, 0.98)
                            .step(0.01)
                            .value(position[i] as f32)
                            .on_change_ref(cx.listener(move |app, value: &f32, _, cx| {
                                let ui = &mut app.room_fit_ui.bass;
                                if is_seat {
                                    ui.seat[i] = *value as f64
                                } else {
                                    ui.source[i] = *value as f64
                                }
                                cx.notify();
                            })),
                    );
            }
            controls = controls.child(group);
        }
        let mut plot = vec![trace(
            "Seat response",
            frequencies(),
            result.seat_db.clone(),
            (45, 130, 180),
        )];
        let mut axis = "Gain re 1 m free field (dB)";
        let mut info = String::new();
        if let Some(speaker) = &ui.speaker {
            match &ui.curve {
                Ok(curve) => {
                    let (x, m, p) = level_curve(curve, &result.seat_db);
                    if x.len() >= 2 {
                        plot = vec![
                            trace("Measured on axis", x.clone(), m, (45, 130, 180)),
                            trace("Predicted at seat", x, p, (215, 117, 46)),
                        ];
                        axis = "Relative SPL (dB)";
                    } else {
                        info = "No measured bass samples between 20 and 200 Hz.".into();
                    }
                }
                Err(error) => info = format!("{} · {error}", speaker.speaker),
            }
        }
        let width = self.content_width.min(720.0);
        let narrow = width < 640.0;
        let pane_width = if narrow { width } else { (width - 8.0) / 2.0 };
        let show_response = ui.show_response;
        let measured = plot.len() == 2;
        let map = div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .flex_1()
            .child(format!(
                "Ear-height slice · {:.0} Hz · {} above floor",
                scene.hz,
                fmt_pos(scene.seat[2])
            ))
            .child(room_view(scene, result, cx.theme().text_secondary, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children([(-18., "−18 dB"), (0., "0 dB"), (18., "+18 dB")].map(
                        |(value, label)| {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().w(px(14.)).h(px(10.)).bg(color(value)))
                                .child(label)
                        },
                    ))
                    .child(div().text_color(rgb(0x933aa1)).child("● Subwoofer"))
                    .child(div().text_color(rgb(0x08754f)).child("● Listener")),
            )
            .child(
                Slider::new("bass-frequency")
                    .aria_label("Map frequency (Hz)")
                    .width(pane_width.min(510.))
                    .range(20., 200.)
                    .logarithmic(true)
                    .step(1.)
                    .value(scene.hz as f32)
                    .on_change_ref(cx.listener(|app, hz: &f32, _, cx| {
                        app.room_fit_ui.bass.frequency = *hz as f64;
                        cx.notify();
                    })),
            );
        let response = div()
            .debug_selector(|| "bass-response-plot".into())
            .min_w_0()
            .flex_1()
            .child("Seat response")
            .when(!info.is_empty(), |el| el.child(info))
            .child(self.response_preview(plot, axis, pane_width, None, cx));
        div()
            .when(measured, |view| {
                view.debug_selector(|| "room-speaker-response".into())
            })
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_lg().child("Subwoofer placement"))
            .when(narrow, |el| {
                el.child(div().flex().child(self.section_switcher(
                    "bass-view",
                    "Room simulation view",
                    [
                        (false, "bass-view-Map", "Map"),
                        (true, "bass-view-Response", "Response"),
                    ],
                    show_response,
                    cx,
                    |app, response, _, _| app.room_fit_ui.bass.show_response = response,
                )))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(!narrow || !show_response, |el| el.child(map))
                    .when(!narrow || show_response, |el| el.child(response)),
            )
            .child(controls)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("bass-dual", "Mirrored second sub")
                            .variant(if scene.dual {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Secondary
                            })
                            .selected(scene.dual)
                            .on_click_event(cx.listener(|app, _, _, cx| {
                                app.room_fit_ui.bass.dual = !app.room_fit_ui.bass.dual;
                                cx.notify();
                            })),
                    )
                    .child(solver),
            )
            .child(
                div()
                    .when(engine == "Sonium fast-hybrid", |el| {
                        el.debug_selector(|| "sonium-complete".into())
                    })
                    .child(format!(
                        "{engine} · omni sources, equal drive · gain relative to one source at 1 m"
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicted_response_keeps_narrow_room_nulls_between_measured_bins() {
        let speaker = trace("On Axis", vec![30., 150.], vec![-2., -2.], (0, 0, 0));
        let mut gains = vec![0.; frequencies().len()];
        gains[40] = -19.;
        let (freq, measured, predicted) = level_curve(&speaker, &gains);
        assert!(freq.iter().all(|f| (30.0..=150.).contains(f)));
        let null = freq.iter().position(|f| *f == frequencies()[40]).unwrap();
        assert_eq!((measured[null], predicted[null]), (-2., -21.));
    }
}
