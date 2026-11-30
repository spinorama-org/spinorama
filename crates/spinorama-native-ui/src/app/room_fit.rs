//! Room-fit wizard: room dimensions and listening distance in,
//! modal analysis and speaker fit verdicts out. Speaker data comes
//! from the catalogue (bass extension and sensitivity).

use gpui::prelude::*;
use gpui::{Context, Div, Stateful, div, px};
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, Input};

use super::spinorama_app::SpinoramaApp;
use super::text_input::with_software_keyboard;
use crate::catalog::Metric;
use crate::room_fit::{RoomInput, SpeakerFit, analyze};

const FURNISHINGS: [(&str, f64); 3] = [
    ("Live (bare walls)", 0.6),
    ("Typical living room", 0.4),
    ("Dead (treated)", 0.25),
];

#[derive(Clone)]
pub(super) struct RoomFitUi {
    pub(super) step: usize,
    pub(super) length: String,
    pub(super) width: String,
    pub(super) height: String,
    pub(super) distance: String,
    pub(super) furnishing: usize,
    pub(super) speaker_query: String,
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
            speaker_query: String::new(),
        }
    }
}

fn parse(value: &str) -> Option<f64> {
    value
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| *v > 0.0)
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

    /// Speaker named by the query (first catalogue contains-match),
    /// falling back to the currently selected speaker.
    fn room_fit_speaker(&self) -> Option<(String, SpeakerFit)> {
        let catalog = self.catalog.as_ref()?;
        let query = self.room_fit_ui.speaker_query.trim().to_lowercase();
        let name = if query.is_empty() {
            self.selected_speaker.clone()?
        } else {
            catalog
                .names()
                .find(|name| name.to_lowercase().contains(&query))?
                .to_owned()
        };
        let version = if Some(&name) == self.selected_speaker.as_ref() {
            self.selected_version.clone()
        } else {
            catalog
                .default_measurement(&name)
                .map(|measurement| measurement.version.to_owned())
        };
        let summary = catalog.measurement_summary(&name, version.as_deref())?;
        Some((
            name,
            SpeakerFit {
                f3_hz: summary
                    .value(Metric::F3)
                    .or_else(|| summary.value(Metric::Lfx)),
                sensitivity_db: summary.sensitivity_at_one_meter(),
            },
        ))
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
        div()
            .id(format!("{id}-area"))
            .debug_selector(move || id.into())
            .flex_1()
            .min_w(px(130.0))
            .child(with_software_keyboard(
                Input::new(id)
                    .aria_label(label)
                    .label(label)
                    .value(value)
                    .on_text_change(move |text, _, cx| {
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
        let mut body = div()
            .id("room-fit-body")
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(format!(
                        "Step {} of 3: {}",
                        step + 1,
                        ["Room", "Seat and speaker", "Results"][step.min(2)]
                    )),
            );
        body = match step {
            0 => body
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
                .child(div().child("Furnishing"))
                .children(FURNISHINGS.iter().enumerate().map(|(index, (label, _))| {
                    let selected = self.room_fit_ui.furnishing == index;
                    let id = [
                        "room-fit-furnishing-0",
                        "room-fit-furnishing-1",
                        "room-fit-furnishing-2",
                    ][index];
                    Self::plot_control(
                        id,
                        Button::new(format!("{id}-btn"), *label)
                            .size(ButtonSize::Sm)
                            .variant(if selected {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Secondary
                            }),
                        label.to_owned(),
                        cx,
                        move |app| app.room_fit_ui.furnishing = index,
                    )
                })),
            1 => body
                .child(self.room_fit_input(
                    "room-fit-distance",
                    "Listening distance (m)",
                    self.room_fit_ui.distance.clone(),
                    cx,
                    |ui, v| ui.distance = v,
                ))
                .child(self.room_fit_input(
                    "room-fit-speaker",
                    "Speaker (blank = current)",
                    self.room_fit_ui.speaker_query.clone(),
                    cx,
                    |ui, v| ui.speaker_query = v,
                )),
            _ => self.room_fit_results(body),
        };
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
                    Button::new("room-fit-next-btn", "Next").size(ButtonSize::Sm),
                    "Next",
                    cx,
                    |app| app.room_fit_ui.step = (app.room_fit_ui.step + 1).min(2),
                ))
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(body)
            .child(div().p_4().child(nav))
    }

    fn room_fit_results(&mut self, body: Stateful<Div>) -> Stateful<Div> {
        let Some(room) = self.room_input() else {
            return body.child("Enter positive room dimensions and distance first.");
        };
        let (speaker_name, speaker) = self
            .room_fit_speaker()
            .unwrap_or_else(|| ("(no speaker)".into(), SpeakerFit::default()));
        let analysis = analyze(room, speaker);
        let modes = analysis
            .modes
            .iter()
            .take(24)
            .map(|(f, dim)| format!("{f:.0} Hz {dim}"))
            .collect::<Vec<_>>()
            .join(" · ");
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
                .children(
                    analysis
                        .verdicts
                        .iter()
                        .map(|verdict| div().child(verdict.clone())),
                )
                .child(div().text_sm().child(format!("Axial modes: {modes}"))),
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
