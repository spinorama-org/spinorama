// Rust guideline compliant 2026-10-09

use gpui::{Context, Div, FontWeight, Role, Window, div, prelude::*, px};
use gpui_ui_kit::{Button, ButtonVariant, SearchBar, Select, SelectSize, theme::ThemeExt};

use super::{
    SpinoramaApp,
    navigation::{Page, dismiss_text_input},
    text_input::with_software_keyboard_search,
};

pub(super) struct Version {
    pub(super) key: String,
    pub(super) title: String,
    pub(super) details: String,
    pub(super) default: bool,
    pub(super) selected: bool,
    pub(super) origin: Option<String>,
}

#[derive(Clone, PartialEq)]
enum MeasurementChoice {
    Version(String),
    Search,
}

impl SpinoramaApp {
    fn speaker_versions(&self) -> Vec<Version> {
        let speaker = self.selected_speaker.as_deref().unwrap_or_default();
        let Some(catalog) = self
            .browse_catalog()
            .filter(|catalog| catalog.default_measurement(speaker).is_some())
        else {
            return self
                .versions
                .iter()
                .map(|key| Version {
                    key: key.clone(),
                    title: key.clone(),
                    details: String::new(),
                    default: false,
                    selected: self.selected_version.as_ref() == Some(key),
                    origin: None,
                })
                .collect();
        };
        let default = catalog.default_measurement(speaker);
        catalog
            .measurements(speaker)
            .filter(|measurement| {
                !measurement.version.ends_with("_eq")
                    || self.selected_version.as_ref() == Some(&measurement.version)
                    || catalog.has_eq_graphs(measurement)
            })
            .map(|measurement| {
                let summary = catalog.measurement_summary(speaker, Some(&measurement.version));
                let mut title = measurement.label();
                let mut details = Vec::new();
                if let Some(summary) = summary {
                    details.push(format!("Measurement quality {}", summary.quality));
                    if summary.is_equed() && !measurement.version.ends_with("_eq") {
                        title.push_str(" · EQ applied");
                    }
                    if catalog
                        .plot_images(&measurement)
                        .is_some_and(|images| images.is_empty())
                    {
                        details.push("No public plots".into());
                    }
                    if let Some(date) = summary
                        .review_date()
                        .and_then(super::speaker_info::date_label)
                    {
                        details.push(date);
                    }
                }
                Version {
                    title,
                    details: details.join(" · "),
                    default: default.as_ref() == Some(&measurement),
                    selected: self.selected_version.as_ref() == Some(&measurement.version),
                    key: measurement.version,
                    origin: Some(measurement.origin),
                }
            })
            .collect()
    }

    fn product_versions(&self, headphones: bool) -> Vec<Version> {
        let mut versions = if headphones {
            self.headphone_versions()
        } else {
            self.speaker_versions()
        };
        versions.sort_by_key(|version| !version.default);
        versions
    }

    pub(super) fn product_measurement_picker(
        &self,
        headphones: bool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Select {
        let versions = self.product_versions(headphones);
        let selected = versions
            .iter()
            .find(|version| version.selected)
            .map(|version| MeasurementChoice::Version(version.key.clone()));
        let empty = versions.is_empty();
        let compact = !headphones && self.content_width < Self::STACK_MEASUREMENT;
        let mut choices: Vec<_> = versions
            .into_iter()
            .map(|version| {
                let title = if let Some(origin) = version.origin.as_ref().filter(|_| compact) {
                    let source = crate::catalog::origin_label(origin, &version.key, true);
                    let label = crate::catalog::version_label(&version.key);
                    if source.eq_ignore_ascii_case(&label) || origin.eq_ignore_ascii_case("misc") {
                        label
                    } else {
                        format!("{source} · {label}")
                    }
                } else {
                    version.title
                };
                (MeasurementChoice::Version(version.key), title)
            })
            .collect();
        choices.push((MeasurementChoice::Search, "Search measurements…".into()));
        self.choice_picker(
            "product-measurement",
            None,
            selected,
            choices,
            cx,
            move |app, choice, window, cx| match choice {
                MeasurementChoice::Version(version) => {
                    if headphones {
                        app.switch_headphone_version(&version, cx);
                    } else if app.selected_version.as_ref() != Some(&version) {
                        app.select_explicit_version(&version, cx);
                    }
                }
                MeasurementChoice::Search => app.open_measurement_search(window, cx),
            },
        )
        .focus_handle(Button::focus_handle_for("product-measurement", cx))
        .aria_label("Measurement")
        .placeholder(
            if headphones {
                "Measurement"
            } else {
                self.selected_version.as_deref().unwrap_or("Measurement")
            }
            .to_owned(),
        )
        .size(SelectSize::Sm)
        .width(width)
        .disabled(empty)
    }

    pub(super) fn open_measurement_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        dismiss_text_input(window, cx);
        self.close_transient_overlays();
        self.measurement_query = Some(String::new());
        window.focus(
            &Button::focus_handle_for("measurement-picker-back-button", cx),
            cx,
        );
        cx.notify();
    }

    pub(super) fn close_measurement_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.measurement_query = None;
        dismiss_text_input(window, cx);
        window.focus(&Button::focus_handle_for("product-measurement", cx), cx);
        cx.notify();
    }

    pub(super) fn render_measurement_picker(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let headphones = self.page == Page::HeadphoneDetail;
        let mut versions = self.product_versions(headphones);
        let query = self.measurement_query.clone().unwrap_or_default();
        let terms = query.to_lowercase();
        versions.retain(|version| {
            let text = format!(
                "{} {} {}",
                version.title,
                version.details,
                if version.default { "default" } else { "" }
            )
            .to_lowercase();
            terms.split_whitespace().all(|term| text.contains(term))
        });
        let input = cx.entity().downgrade();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Self::plot_control_action(
                        "measurement-picker-back",
                        Button::new("measurement-picker-back-button", "Back"),
                        "Back",
                        cx,
                        Self::close_measurement_picker,
                    ))
                    .child(
                        div()
                            .id("measurement-picker-title")
                            .role(Role::Heading)
                            .aria_level(1)
                            .font_weight(FontWeight::BOLD)
                            .child("Choose measurement"),
                    ),
            )
            .child(with_software_keyboard_search(
                SearchBar::new("measurement-search")
                    .aria_label("Search measurements")
                    .placeholder("Search source or version")
                    .value(query)
                    .on_change(move |value, _, cx| {
                        let _ = input.update(cx, |app, cx| {
                            if let Some(query) = &mut app.measurement_query {
                                *query = value.to_owned();
                                cx.notify();
                            }
                        });
                    }),
            ))
            .child(
                div()
                    .id("measurement-choices")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(versions.is_empty(), |el| {
                        el.child(
                            gpui_ui_kit::EmptyState::new("No matching measurements")
                                .description("Try another source or version."),
                        )
                    })
                    .children(versions.into_iter().map(|version| {
                        let id = if headphones {
                            format!("hp-version-{}", version.key)
                        } else {
                            format!("speaker-version-{}", version.key)
                        };
                        let label = if version.default {
                            format!("{} · Default", version.title)
                        } else {
                            version.title
                        };
                        let spoken = format!("{label}. {}", version.details);
                        let mut button = Button::new(format!("{id}-button"), label)
                            .full_width(true)
                            .variant(ButtonVariant::Ghost)
                            .selected(version.selected);
                        if let Some(logo) = version
                            .origin
                            .as_deref()
                            .and_then(super::icons::source_logo)
                        {
                            button = button.custom_icon_left(logo);
                        }
                        div()
                            .border_b_1()
                            .border_color(theme.border)
                            .py_1()
                            .child(
                                Self::plot_control_action(
                                    id.clone(),
                                    button,
                                    spoken,
                                    cx,
                                    move |app, window, cx| {
                                        app.close_measurement_picker(window, cx);
                                        if version.selected {
                                            return;
                                        }
                                        if headphones {
                                            app.switch_headphone_version(&version.key, cx);
                                        } else {
                                            app.select_explicit_version(&version.key, cx);
                                        }
                                    },
                                )
                                .min_h(px(48.0))
                                .aria_selected(version.selected),
                            )
                            .when(!version.details.is_empty(), |el| {
                                el.child(
                                    div()
                                        .px_2()
                                        .pb_2()
                                        .text_sm()
                                        .text_color(theme.text_secondary)
                                        .child(version.details),
                                )
                            })
                    })),
            )
    }
}
