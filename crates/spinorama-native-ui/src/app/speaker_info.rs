use super::SpinoramaApp;
use crate::catalog::{MeasurementRef, Metric};
use crate::comparison::{GRAPHS, Request};
use crate::eq::EqKind;
use crate::preferences::Units;
use crate::speaker_search::category_label;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant};

pub(super) fn source_name(origin: &str) -> &str {
    match origin {
        "ASR" => "Audio Science Review",
        "ErinsAudioCorner" => "Erin's Audio Corner",
        other => other.strip_prefix("Vendors-").unwrap_or(other),
    }
}

pub(super) fn license_url(license: Option<&str>) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(license?).ok()?;
    (matches!(url.scheme(), "https" | "http") && url.host_str().is_some()).then_some(url)
}

pub(super) fn license_button(
    id: &'static str,
    url: reqwest::Url,
    cx: &mut Context<SpinoramaApp>,
) -> Stateful<Div> {
    let label = "Measurement license";
    SpinoramaApp::plot_control_action(
        id,
        Button::new(id, label).variant(ButtonVariant::Secondary),
        label,
        cx,
        move |_, _, cx| crate::links::open_website(url.as_str(), cx),
    )
}

pub(super) fn published_reviews<'a>(
    links: impl Iterator<Item = (&'a str, &'a str)>,
) -> impl Iterator<Item = (String, reqwest::Url)> {
    links.filter_map(|(reviewer, url)| {
        let url = reqwest::Url::parse(url).ok()?;
        matches!(url.scheme(), "http" | "https").then(|| {
            let title = if reviewer.is_empty() {
                "Read review".into()
            } else {
                format!("Read {} review", reviewer.to_uppercase())
            };
            (title, url)
        })
    })
}

impl SpinoramaApp {
    fn catalog_eq_pair(&self, name: &str, version: &str) -> Option<[MeasurementRef; 2]> {
        let catalog = self.catalog.as_ref()?;
        let base = version.strip_suffix("_eq").unwrap_or(version);
        let eq_version = format!("{base}_eq");
        let reference = catalog
            .measurements(name)
            .find(|measurement| measurement.version == base)?;
        let corrected = catalog.measurements(name).find(|measurement| {
            measurement.version == eq_version && measurement.origin == reference.origin
        })?;
        Some([reference, corrected])
    }

    pub(super) fn render_measurement_info(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let Some(name) = self.selected_speaker.as_deref() else {
            return div().child("Select a speaker first.");
        };
        let Some(version) = self.selected_version.as_deref() else {
            return div().child("Select a measurement first.");
        };
        let Some(row) = self
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.measurement_summary(name, Some(version)))
        else {
            return div().child("Published details are unavailable for this measurement.");
        };
        let quality = match row.quality {
            "high" => "High",
            "medium" => "Medium",
            "low" => "Low",
            "" | "?" | "unknown" => "Unknown",
            other => other,
        };
        let subtitle = [category_label(row.shape), row.power]
            .into_iter()
            .filter(|value| !value.is_empty() && *value != "?")
            .collect::<Vec<_>>()
            .join(" · ");
        let format = match row.format() {
            "klippel" => "Klippel NFS",
            "webplotdigitizer" => "Digitized graph",
            "rewstextdump" => "REW text export",
            "gll_hv_txt" => "GLL measurements",
            "spl_hv_txt" => "Horizontal and vertical measurements",
            other => other,
        };
        let facts = [
            (
                "Measurement source",
                Some(source_name(row.origin()).to_owned()),
            ),
            ("Version", Some(version.to_owned())),
            ("Measurement quality", Some(quality.to_owned())),
            (
                "Data format",
                (!format.is_empty() && format != "?").then(|| format.to_owned()),
            ),
            ("Published", row.review_date().and_then(date_label)),
        ];
        let specs = [
            Metric::Price,
            Metric::Width,
            Metric::Height,
            Metric::Depth,
            Metric::Weight,
            Metric::Impedance,
            Metric::PeakSpl,
            Metric::Sensitivity,
            Metric::F3,
            Metric::F6,
        ];
        let ratings = Metric::SCORES
            .into_iter()
            .filter_map(|metric| {
                row.value(metric)
                    .map(|value| (metric.label(), format!("{value:.2}")))
            })
            .collect::<Vec<_>>();
        let spec_labels = specs
            .into_iter()
            .filter_map(|metric| {
                let value = if metric == Metric::Sensitivity {
                    row.sensitivity_at_one_meter().or_else(|| row.value(metric))
                } else {
                    row.specification_value(metric)
                        .or_else(|| row.value(metric))
                }?;
                let label =
                    if metric == Metric::Sensitivity && row.sensitivity_at_one_meter().is_some() {
                        "Sensitivity (dB at 1 m)"
                    } else {
                        metric.label()
                    };
                Some(display_specification(
                    metric,
                    label,
                    value,
                    self.local_state.values().units,
                ))
            })
            .collect::<Vec<_>>();
        let product = name.to_owned();
        let pair = row
            .value(Metric::ScoreEq)
            .and_then(|_| self.catalog_eq_pair(name, version));
        let reviews: Vec<_> = published_reviews(row.review_links()).collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("speaker-info-model")
                    .debug_selector(|| "speaker-info-model".into())
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(name.to_owned()),
            )
            .when(!subtitle.is_empty(), |el| {
                el.child(div().text_color(theme.text_secondary).child(subtitle))
            })
            .child(fact_section(
                "Measurement",
                facts
                    .into_iter()
                    .filter_map(|(label, value)| value.map(|value| (label, value))),
            ))
            .when_some(license_url(row.license()), |el, url| {
                el.child(
                    div()
                        .flex()
                        .child(license_button("speaker-measurement-license", url, cx)),
                )
            })
            .when_some(row.notes().map(str::to_owned), |el, note| {
                el.child(div().text_sm().text_color(theme.text_secondary).child(note))
            })
            .when(!spec_labels.is_empty(), |el| {
                el.child(fact_section("Specifications", spec_labels))
            })
            .when(!ratings.is_empty() && row.score_is_meaningful(), |el| {
                el.child(fact_section("Preference scores", ratings))
            })
            .when(!reviews.is_empty(), |el| {
                el.child(div().font_weight(FontWeight::SEMIBOLD).child("Reviews"))
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            reviews
                                .into_iter()
                                .enumerate()
                                .map(|(index, (label, url))| {
                                    Button::new(("speaker-review", index), label)
                                        .variant(ButtonVariant::Secondary)
                                        .on_click(move |_, cx| {
                                            crate::links::open_website(url.as_str(), cx)
                                        })
                                }),
                        ),
                    )
            })
            .child(div().font_weight(FontWeight::SEMIBOLD).child("EQ"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("speaker-info-eq", "Browse EQ presets").on_click_event(
                            cx.listener(move |app, _, _, cx| {
                                app.open_eq(EqKind::Speaker, Some(product.clone()), cx);
                            }),
                        ),
                    )
                    .when_some(pair, |el, measurements| {
                        let reference = measurements[0].clone();
                        let eq = measurements[1].clone();
                        let graph = self.picture_measurement();
                        let graph = if GRAPHS.contains(&graph) {
                            graph
                        } else {
                            "CEA2034"
                        };
                        let comparison = Request {
                            measurements,
                            graph,
                        };
                        el.child(
                            Button::new("speaker-info-reference", "Reference graphs")
                                .on_click_event(cx.listener(move |app, _, _, cx| {
                                    app.show_catalog_variant(reference.clone(), None, cx)
                                })),
                        )
                        .child(
                            Button::new("speaker-info-corrected", "EQed graphs").on_click_event(
                                cx.listener(move |app, _, _, cx| {
                                    app.show_catalog_variant(eq.clone(), None, cx)
                                }),
                            ),
                        )
                        .child(
                            div()
                                .id("speaker-info-compare-area")
                                .debug_selector(|| "speaker-info-compare".into())
                                .child(
                                    Button::new("speaker-info-compare", "Reference vs EQ")
                                        .on_click_event(cx.listener(move |app, _, _, cx| {
                                            app.open_measurement_comparison(comparison.clone(), cx)
                                        })),
                                ),
                        )
                    }),
            )
    }

    pub(super) fn render_speaker_info(&mut self, cx: &mut Context<Self>) -> Div {
        let design = cx.design();
        let details = self.render_measurement_info(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("speaker-info-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(design.spacing.card_padding))
                    .child(details),
            )
    }
}

fn display_specification(
    metric: Metric,
    label: &'static str,
    value: f64,
    units: Units,
) -> (&'static str, String) {
    if units == Units::Imperial {
        // Published dimensions and mass use millimeters and kilograms.
        const MILLIMETERS_PER_INCH: f64 = 25.4;
        const KILOGRAMS_PER_POUND: f64 = 0.453_592_37;
        match metric {
            Metric::Width => return ("Width (in)", format!("{:.1}", value / MILLIMETERS_PER_INCH)),
            Metric::Height => {
                return (
                    "Height (in)",
                    format!("{:.1}", value / MILLIMETERS_PER_INCH),
                );
            }
            Metric::Depth => return ("Depth (in)", format!("{:.1}", value / MILLIMETERS_PER_INCH)),
            Metric::Weight => {
                return ("Weight (lb)", format!("{:.1}", value / KILOGRAMS_PER_POUND));
            }
            _ => {}
        }
    }
    (label, format_value(value))
}

pub(super) fn format_value(value: f64) -> String {
    format!("{value:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

fn date_label(date: f64) -> Option<String> {
    let text = format!("{date:.0}");
    if text.len() != 8 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..]))
}

pub(super) fn fact_section(
    title: &'static str,
    facts: impl IntoIterator<Item = (&'static str, String)>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(
            div().flex().flex_wrap().gap_x_4().gap_y_2().children(
                facts
                    .into_iter()
                    .enumerate()
                    .map(|(index, (label, value))| {
                        div()
                            .id((title, index))
                            .role(Role::Group)
                            .aria_label(format!("{label}, {value}"))
                            .flex()
                            .flex_col()
                            .text_sm()
                            .child(label)
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
                    }),
            ),
        )
}
