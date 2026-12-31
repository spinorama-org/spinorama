//! Room-fit wizard: room dimensions and listening distance in,
//! modal analysis and speaker fit verdicts out. Speaker data comes
//! from the catalogue (bass extension and sensitivity).

mod simulation;

use gpui::prelude::*;
use gpui::{Context, Div, Stateful, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{
    Button, ButtonSize, ButtonVariant, Input, SearchBar, StepIndicator, StepIndicatorSize,
    StepItem, StepItemStatus,
};

use super::navigation::{Page, dismiss_text_input};
use super::spinorama_app::SpinoramaApp;
use super::text_input::{with_software_keyboard_numeric, with_software_keyboard_search};
use crate::catalog::{MeasurementRef, Metric};
use crate::room_fit::{RoomInput, SpeakerFit, analyze};

const FURNISHINGS: [(&str, f64); 3] = [
    ("Live (bare walls)", 0.6),
    ("Typical living room", 0.4),
    ("Dead (treated)", 0.25),
];

pub(super) struct RoomFitUi {
    pub(super) step: usize,
    pub(super) length: String,
    pub(super) width: String,
    pub(super) height: String,
    pub(super) distance: String,
    pub(super) furnishing: usize,
    bass: simulation::BassUi,
    back: Page,
    speaker_query: String,
    speaker: Option<MeasurementRef>,
}

impl Default for RoomFitUi {
    fn default() -> Self {
        Self {
            step: 0,
            length: "5.0".into(),
            width: "4.0".into(),
            height: "2.5".into(),
            distance: "3.0".into(),
            furnishing: 1,
            bass: Default::default(),
            back: Page::Explore,
            speaker_query: String::new(),
            speaker: None,
        }
    }
}

fn parse(value: &str) -> Option<f64> {
    value
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

impl SpinoramaApp {
    fn room_input(&self) -> Option<RoomInput> {
        Some(RoomInput {
            length_m: parse(&self.room_fit_ui.length)?,
            width_m: parse(&self.room_fit_ui.width)?,
            height_m: parse(&self.room_fit_ui.height)?,
            distance_m: parse(&self.room_fit_ui.distance)?,
            rt60_s: FURNISHINGS[self.room_fit_ui.furnishing.min(2)].1,
        })
    }

    pub(super) fn room_fit_origin(&self) -> Page {
        self.room_fit_ui.back
    }

    pub(super) fn room_fit_selected_measurement(&self) -> Option<&MeasurementRef> {
        self.room_fit_ui.speaker.as_ref()
    }

    pub(super) fn open_room_fit(&mut self, cx: &mut Context<Self>) {
        self.room_fit_ui.back = self.page;
        if matches!(
            self.page,
            Page::Speaker | Page::SpeakerInfo | Page::GraphGallery
        ) {
            self.room_fit_ui.speaker = self.browse_catalog().and_then(|catalog| {
                let speaker = self.selected_speaker.as_deref()?;
                match self.selected_version.as_deref() {
                    Some(version) => catalog
                        .measurements(speaker)
                        .find(|m| m.version == version.strip_suffix("_eq").unwrap_or(version)),
                    None => catalog.default_measurement(speaker),
                }
            });
            self.room_fit_ui.speaker_query.clear();
        }
        self.page = Page::RoomFit;
        cx.notify();
    }

    fn room_fit_speaker(&self) -> Option<(String, SpeakerFit)> {
        let measurement = self.room_fit_ui.speaker.as_ref()?;
        let summary = self.browse_catalog().and_then(|catalog| {
            catalog.measurement_summary(&measurement.speaker, Some(&measurement.version))
        });
        Some((
            format!("{} · {}", measurement.speaker, measurement.label()),
            summary.map_or_else(SpeakerFit::default, |summary| SpeakerFit {
                f3_hz: summary
                    .value(Metric::F3)
                    .or_else(|| summary.value(Metric::Lfx)),
                sensitivity_db: summary.sensitivity_at_one_meter(),
                max_spl_db: summary.value(Metric::PeakSpl),
            }),
        ))
    }

    fn choose_room_fit_speaker(&self, cx: &mut Context<Self>) -> Div {
        let input = cx.entity().downgrade();
        let selected = self.room_fit_ui.speaker.as_ref();
        let query = &self.room_fit_ui.speaker_query;
        let options = self
            .catalog
            .as_ref()
            .map(|catalog| {
                if query.trim().is_empty() {
                    Vec::new()
                } else {
                    self.browse_matches(query)
                        .into_iter()
                        .take(8)
                        .filter_map(|name| catalog.default_measurement(&name))
                        .collect()
                }
            })
            .unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(selected.map_or_else(
                || "Room only".into(),
                |measurement| format!("{} · {}", measurement.speaker, measurement.label()),
            ))
            .child(Self::plot_control_action(
                "room-fit-no-speaker",
                Button::new("room-fit-no-speaker-button", "Room only"),
                "Run without a speaker",
                cx,
                |app, window, cx| {
                    app.room_fit_ui.speaker = None;
                    app.room_fit_ui.speaker_query.clear();
                    dismiss_text_input(window, cx);
                },
            ))
            .child(with_software_keyboard_search(
                SearchBar::new("room-fit-speaker-search")
                    .aria_label("Find a speaker")
                    .placeholder("Find a speaker by brand or model")
                    .value(query.clone())
                    .on_change(move |value, _, cx| {
                        let _ = input.update(cx, |app, cx| {
                            app.room_fit_ui.speaker_query = value.to_owned();
                            cx.notify();
                        });
                    }),
            ))
            .when(!query.trim().is_empty() && options.is_empty(), |el| {
                el.child("No matching speakers.")
            })
            .children(options.into_iter().enumerate().map(|(index, measurement)| {
                let label = format!("{} · {}", measurement.speaker, measurement.label());
                let id = format!("room-fit-speaker-{index}");
                Self::plot_control_action(
                    id.clone(),
                    Button::new(format!("{id}-button"), label.clone()),
                    label,
                    cx,
                    move |app, window, cx| {
                        app.room_fit_ui.speaker = Some(measurement.clone());
                        app.room_fit_ui.speaker_query.clear();
                        dismiss_text_input(window, cx);
                    },
                )
            }))
    }

    fn room_fit_input(
        &mut self,
        id: &'static str,
        label: &'static str,
        value: String,
        cx: &mut Context<Self>,
        apply: fn(&mut RoomFitUi, String),
    ) -> Stateful<Div> {
        let app = cx.entity().downgrade();
        let input = Input::new(id).aria_label(label).label(label);
        let input = if id != "room-fit-distance"
            && !parse(&value).is_some_and(|v| (0.5..=30.).contains(&v))
        {
            input.error("Enter a dimension from 0.5 to 30 m.")
        } else if parse(&value).is_none() {
            input.error("Enter a positive number.")
        } else {
            input
        };
        div()
            .id(format!("{id}-area"))
            .debug_selector(move || id.into())
            .flex_1()
            .min_w(px(130.0))
            .max_w(px(204.0))
            .child(with_software_keyboard_numeric(
                input.value(value).on_text_change(move |text, _, cx| {
                    let _ = app.update(cx, |app, cx| {
                        apply(&mut app.room_fit_ui, text.to_owned());
                        cx.notify();
                    });
                }),
            ))
    }

    pub(super) fn render_room_fit(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let step = self.room_fit_ui.step;
        let app = cx.entity().downgrade();
        let step_items = ["Room", "Seat & speaker", "Results"]
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                let status = if index < step {
                    StepItemStatus::Completed
                } else if index == step {
                    StepItemStatus::Active
                } else {
                    StepItemStatus::NotVisited
                };
                StepItem::new(label).status(status)
            })
            .collect();
        let mut inner = div()
            .w_full()
            .max_w(px(720.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                StepIndicator::new("room-fit-steps", step_items)
                    .size(StepIndicatorSize::Sm)
                    .on_click(move |target, _, cx| {
                        let _ = app.update(cx, |app, cx| {
                            if target < app.room_fit_ui.step {
                                app.room_fit_ui.step = target;
                                cx.notify();
                            }
                        });
                    }),
            );
        inner = match step {
            0 => inner
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(self.room_fit_input(
                            "room-fit-length",
                            "Length (m)",
                            self.room_fit_ui.length.clone(),
                            cx,
                            |ui, v| ui.length = v,
                        ))
                        .child(self.room_fit_input(
                            "room-fit-width",
                            "Width (m)",
                            self.room_fit_ui.width.clone(),
                            cx,
                            |ui, v| ui.width = v,
                        ))
                        .child(self.room_fit_input(
                            "room-fit-height",
                            "Height (m)",
                            self.room_fit_ui.height.clone(),
                            cx,
                            |ui, v| ui.height = v,
                        )),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child("Furnishing"),
                )
                .child(if super::use_phone_display(self.content_width) {
                    self.choose(
                        "room-fit-furnishing",
                        None,
                        self.room_fit_ui.furnishing.min(2),
                        [
                            (0usize, FURNISHINGS[0].0.into()),
                            (1usize, FURNISHINGS[1].0.into()),
                            (2usize, FURNISHINGS[2].0.into()),
                        ]
                        .into(),
                        cx,
                        |app, index, _| app.room_fit_ui.furnishing = index,
                    )
                    .aria_label("Room furnishing")
                    .into_any_element()
                } else {
                    self.section_switcher(
                        "room-fit-furnishing",
                        "Room furnishing",
                        [
                            (0usize, "room-fit-furnishing-0", FURNISHINGS[0].0),
                            (1usize, "room-fit-furnishing-1", FURNISHINGS[1].0),
                            (2usize, "room-fit-furnishing-2", FURNISHINGS[2].0),
                        ],
                        self.room_fit_ui.furnishing.min(2),
                        cx,
                        |app, index, _, _| app.room_fit_ui.furnishing = index,
                    )
                    .into_any_element()
                }),
            1 => inner
                .child(self.room_fit_input(
                    "room-fit-distance",
                    "Listening distance (m)",
                    self.room_fit_ui.distance.clone(),
                    cx,
                    |ui, v| ui.distance = v,
                ))
                .child(self.choose_room_fit_speaker(cx)),
            _ => self.room_fit_results(inner, cx),
        };
        let can_advance = match step {
            0 => [
                &self.room_fit_ui.length,
                &self.room_fit_ui.width,
                &self.room_fit_ui.height,
            ]
            .into_iter()
            .all(|value| parse(value).is_some_and(|v| (0.5..=30.).contains(&v))),
            1 => parse(&self.room_fit_ui.distance).is_some(),
            _ => false,
        };
        let next_label = if step == 0 { "Next" } else { "Show results" };
        let nav = div()
            .flex()
            .gap_2()
            .when(step > 0, |el| {
                el.child(Self::plot_control(
                    "room-fit-back",
                    Button::new("room-fit-back-btn", "Back").size(ButtonSize::Sm),
                    "Back",
                    cx,
                    |app| app.room_fit_ui.step = app.room_fit_ui.step.saturating_sub(1),
                ))
            })
            .when(step < 2, |el| {
                el.child(Self::plot_control(
                    "room-fit-next",
                    Button::new("room-fit-next-btn", next_label).disabled(!can_advance),
                    next_label,
                    cx,
                    move |app| {
                        if can_advance {
                            if app.room_fit_ui.step == 1
                                && let Some(room) = app.room_input()
                            {
                                app.room_fit_ui.bass.place_listener(room);
                            }
                            app.room_fit_ui.step = (app.room_fit_ui.step + 1).min(2);
                        }
                    },
                ))
            })
            .when(step == 2, |el| {
                el.child(Self::plot_control(
                    "room-fit-restart",
                    Button::new("room-fit-restart-btn", "Edit room").size(ButtonSize::Sm),
                    "Edit room dimensions",
                    cx,
                    |app| app.room_fit_ui.step = 0,
                ))
            });
        let (inner, footer_nav) = if step < 2 {
            (inner.child(div().pt_2().child(nav)), None)
        } else {
            (inner, Some(nav))
        };
        let body = div()
            .id("room-fit-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .p(px(cx.design().spacing.card_padding))
            .child(inner);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(body)
            .when_some(footer_nav, |el, nav| {
                el.child(
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .p(px(cx.design().spacing.card_padding))
                        .child(div().w_full().max_w(px(720.0)).child(nav)),
                )
            })
    }

    fn room_fit_results(&mut self, body: Div, cx: &mut Context<Self>) -> Div {
        let Some(room) = self.room_input() else {
            return body.child("Enter positive room dimensions and distance first.");
        };
        let (speaker_name, speaker) = self
            .room_fit_speaker()
            .unwrap_or_else(|| ("Room only".into(), SpeakerFit::default()));
        if [room.width_m, room.length_m, room.height_m]
            .iter()
            .any(|v| !(0.5..=30.).contains(v))
        {
            return body
                .child("Use room dimensions between 0.5 and 30 metres for the bass simulation.");
        }
        let distance_m = self.room_fit_ui.bass.distance(room);
        let analysis = analyze(RoomInput { distance_m, ..room }, speaker);
        let simulation = self.render_bass_simulation(room, cx);
        body.child(
            div()
                .id("room-fit-results")
                .debug_selector(|| "room-fit-results".into())
                .flex()
                .flex_col()
                .gap_2()
                .child(format!(
                    "{speaker_name} in a {:.0} m³ room · Schroeder frequency {:.0} Hz",
                    analysis.volume_m3, analysis.schroeder_hz
                ))
                .child(simulation)
                .children(
                    analysis
                        .verdicts
                        .iter()
                        .map(|verdict| div().child(verdict.clone())),
                )
                .child(format!(
                    "First source to listener: {} · estimates based on room and furnishing.",
                    self.format_room_length(distance_m)
                ))
                .child("Room modes (axial, tangential & oblique up to 250 Hz)")
                .children(analysis.detailed_modes.iter().take(24).map(
                    |(frequency, kind, indices)| {
                        div()
                            .text_sm()
                            .child(format!("{frequency:.0} Hz · {} {indices}", kind.label()))
                    },
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::navigation::Page;
    use super::super::spinorama_app::SpinoramaApp;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn wizard_walks_to_results(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = crate::types::LoadState::Loaded;
            app.page = Page::RoomFit;
            app.selected_speaker = Some("A Pair".into());
            app.selected_version = Some("alt".into());
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("room-fit-length").is_some());
        click(&mut cx, "room-fit-next");
        assert!(cx.debug_bounds("room-fit-distance").is_some());
        click(&mut cx, "room-fit-next");
        assert!(cx.debug_bounds("room-fit-results").is_some());
        click(&mut cx, "room-fit-back");
        assert!(cx.debug_bounds("room-fit-distance").is_some());
    }
}
