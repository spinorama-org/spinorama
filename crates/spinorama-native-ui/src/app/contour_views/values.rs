// Rust guideline compliant 2026-10-09

use super::{ContourAxes, ContourPoint, SpinoramaApp, axis_bracket, inspect_sample};
use crate::api::ContourPlotData;
use crate::app::frequency_interaction::{accessible_plot_list, scroll_plot_page};
use crate::types::GraphRenderer;
use gpui::prelude::*;
use gpui::{
    AccessibleAction, Context, Div, FontWeight, KeyDownEvent, Role, ScrollStrategy, Stateful,
    UniformListScrollHandle, div, px, uniform_list,
};
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, theme::ThemeExt};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) enum ContourValuesAxis {
    Angle,
    Frequency,
}

impl ContourValuesAxis {
    fn coordinates(self, grid: &ContourPlotData, axes: ContourAxes) -> &[f64] {
        match self {
            Self::Angle => &grid.angles,
            Self::Frequency => {
                let frequencies = &grid.freq;
                let (low, high) = axes.frequency;
                let (start, end) = if frequencies.first() < frequencies.last() {
                    (
                        frequencies.partition_point(|&f| f < low),
                        frequencies.partition_point(|&f| f <= high),
                    )
                } else {
                    (
                        frequencies.partition_point(|&f| f > high),
                        frequencies.partition_point(|&f| f >= low),
                    )
                };
                &frequencies[start..end]
            }
        }
    }

    fn coordinate(self, point: ContourPoint) -> f64 {
        match self {
            Self::Angle => point.angle,
            Self::Frequency => point.frequency,
        }
    }

    fn point(self, point: ContourPoint, coordinate: f64) -> ContourPoint {
        match self {
            Self::Angle => ContourPoint {
                angle: coordinate,
                ..point
            },
            Self::Frequency => ContourPoint {
                frequency: coordinate,
                ..point
            },
        }
    }
}

pub(super) struct ContourValues {
    pub(super) axis: ContourValuesAxis,
    scroll: Option<UniformListScrollHandle>,
}

impl ContourValues {
    pub(super) fn new(axis: ContourValuesAxis) -> Self {
        Self { axis, scroll: None }
    }
}

fn reading_parts(reading: Option<(f64, bool)>, relative: bool) -> (String, Option<&'static str>) {
    match reading {
        Some((spl, exact)) => (
            format!(
                "{spl:.2} {}",
                if relative { "dB re on-axis" } else { "dB SPL" }
            ),
            Some(if exact { "Sample" } else { "Interpolated" }),
        ),
        None => ("No sample".to_owned(), None),
    }
}

pub(super) fn render_reading(
    point: ContourPoint,
    reading: Option<(f64, bool)>,
    relative: bool,
) -> Stateful<Div> {
    let (level, source) = reading_parts(reading, relative);
    let value = match source {
        Some(source) => format!("{level} · {source}"),
        None => level,
    };
    div()
        .id("contour-reading")
        .debug_selector(|| "contour-reading".into())
        .role(Role::Group)
        .aria_label(format!(
            "{:.1} hertz, {:.1} degrees, {value}",
            point.frequency, point.angle
        ))
        .child(format!(
            "{:.1} Hz · {:.1}° · {value}",
            point.frequency, point.angle
        ))
}

impl SpinoramaApp {
    pub(in crate::app) fn contour_values_open(&self) -> bool {
        self.contour_inspection.values.is_some() && self.contour_view().is_some()
    }

    pub(in crate::app) fn close_contour_values(&mut self) {
        self.contour_inspection.values = None;
    }

    pub(super) fn open_contour_values(&mut self, axis: ContourValuesAxis) {
        if self
            .contour_inspection
            .values
            .as_ref()
            .map(|view| view.axis)
            != Some(axis)
        {
            self.contour_inspection.values = Some(ContourValues::new(axis));
            self.contour_inspection.field.set(None);
            self.contour_inspection.touch = None;
            self.orbit_touches = Default::default();
        }
    }

    pub(super) fn render_contour_values(
        &mut self,
        axes: ContourAxes,
        axis: ContourValuesAxis,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(grid) = self.active_contour_data() else {
            return div();
        };
        let theme = cx.theme();
        let chosen = self.contour_point(axes);
        let globe = self.current_graph().renderer == GraphRenderer::Sphere;
        let relative = globe && self.current_graph().measurement.ends_with(" Normalized");
        let font_scale = self.speaker_display().text_size.scale();
        let reading = inspect_sample(grid, axes, chosen, globe);
        let coordinates = axis.coordinates(grid, axes);
        let count = coordinates.len();
        let (index, fraction) = axis_bracket(coordinates, axis.coordinate(chosen));
        let Some(values) = &mut self.contour_inspection.values else {
            return div();
        };
        let scroll = values.scroll.get_or_insert_with(|| {
            let scroll = UniformListScrollHandle::new();
            if count > 0 {
                scroll.scroll_to_item_strict(
                    index + usize::from(fraction > 0.5),
                    ScrollStrategy::Center,
                );
            }
            scroll
        });
        let page_scroll = scroll.0.borrow().base_handle.clone();
        let app = cx.entity().downgrade();
        // Keep a touch-sized row with room for two lines at the active text size.
        let row_height = (42.0 * font_scale).max(48.0);
        let list_label = match axis {
            ContourValuesAxis::Angle => format!("Angles at {} hertz", chosen.frequency),
            ContourValuesAxis::Frequency => format!("Frequencies at {} degrees", chosen.angle),
        };
        let list = uniform_list("contour-values-rows", count, move |range, _, cx| {
            let Some(view) = app.upgrade() else {
                return Vec::new();
            };
            let Some(grid) = view.read(cx).active_contour_data() else {
                return Vec::new();
            };
            let theme = cx.theme();
            let coordinates = axis.coordinates(grid, axes);
            range
                .filter_map(|index| {
                    let coordinate = *coordinates.get(index)?;
                    let at = axis.point(chosen, coordinate);
                    let selected = at == chosen;
                    let reading = inspect_sample(grid, axes, at, globe);
                    let (level, source) = reading_parts(reading, relative);
                    let (id, name, spoken) = match axis {
                        ContourValuesAxis::Angle => (
                            "contour-values-angle",
                            format!("{coordinate}°"),
                            format!("{coordinate} degrees"),
                        ),
                        ContourValuesAxis::Frequency => (
                            "contour-values-frequency",
                            format!("{coordinate} Hz"),
                            format!("{coordinate} hertz"),
                        ),
                    };
                    let label = match source {
                        Some(source) => format!("{spoken}, {level} · {source}"),
                        None => format!("{spoken}, {level}"),
                    };
                    let app = app.clone();
                    let activate = move |cx: &mut gpui::App| {
                        let _ = app.update(cx, |app, cx| {
                            if app.contour_values_open()
                                && app.contour_inspection.values.as_ref().map(|view| view.axis)
                                    == Some(axis)
                            {
                                app.contour_inspection.point = Some(at);
                                cx.notify();
                            }
                        });
                    };
                    let click = activate.clone();
                    let accessible = activate.clone();
                    Some(
                        div()
                            .id((id, index))
                            .debug_selector(move || format!("{id}-{index}"))
                            .role(Role::Button)
                            .aria_label(label)
                            .aria_selected(selected)
                            .aria_row_index(index)
                            .tab_index(0)
                            .on_click(move |_, _, cx| click(cx))
                            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| accessible(cx))
                            .on_key_down(move |event, _, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    activate(cx);
                                    cx.stop_propagation();
                                }
                            })
                            .w_full()
                            .h(px(row_height))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_2()
                            .border_b_1()
                            .border_color(theme.border)
                            .cursor_pointer()
                            .hover(|el| el.bg(theme.surface))
                            .when(selected, |el| {
                                el.bg(theme.surface).font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(div().min_w_0().flex_1().truncate().child(name))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_none()
                                    .items_end()
                                    .child(level)
                                    .children(source.map(|source| {
                                        div()
                                            .text_size(px(12.0 * font_scale))
                                            .text_color(theme.text_secondary)
                                            .child(source)
                                    })),
                            ),
                    )
                })
                .collect()
        })
        .track_scroll(scroll)
        .w_full()
        .flex_1()
        .min_h_0();

        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(Self::plot_control(
                "contour-values-show-plot",
                Button::new("contour-values-show-plot", "Show plot")
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Secondary),
                "Show plot",
                cx,
                |app| app.close_contour_values(),
            ))
            .children(
                [
                    (ContourValuesAxis::Angle, "contour-values-angles", "Angles"),
                    (
                        ContourValuesAxis::Frequency,
                        "contour-values-frequencies",
                        "Frequencies",
                    ),
                ]
                .map(|(mode, id, label)| {
                    Self::plot_control(
                        id,
                        Button::new(id, label)
                            .size(ButtonSize::Xs)
                            .variant(ButtonVariant::Secondary)
                            .selected(axis == mode),
                        label,
                        cx,
                        move |app| app.open_contour_values(mode),
                    )
                    .aria_selected(axis == mode)
                }),
            );

        div()
            .on_key_down(cx.listener(|app, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    app.close_contour_values();
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .text_size(px(14.0 * font_scale))
            .text_color(theme.text_primary)
            .child(controls.flex_none())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .children(globe.then(|| {
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Measured globe")
                    }))
                    .child(
                        render_reading(chosen, reading, relative)
                            .min_w_0()
                            .max_w_full(),
                    ),
            )
            .when(count == 0, |el| {
                el.child("There are no measured frequencies in the displayed range.")
            })
            .when(count > 0, |el| {
                el.child(
                    accessible_plot_list(
                        div()
                            .id("contour-values-list")
                            .debug_selector(|| "contour-values-list".into())
                            .aria_label(list_label)
                            .aria_row_count(count)
                            .tab_index(0)
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .child(list),
                        &page_scroll,
                    )
                    .on_key_down(move |event, window, cx| {
                        match event.keystroke.key.as_str() {
                            "pageup" => scroll_plot_page(&page_scroll, false, window),
                            "pagedown" => scroll_plot_page(&page_scroll, true, window),
                            _ => return,
                        }
                        cx.stop_propagation();
                    }),
                )
            })
    }
}
