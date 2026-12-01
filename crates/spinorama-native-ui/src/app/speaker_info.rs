use super::SpinoramaApp;
use crate::catalog::{MeasurementRef, Metric};
use crate::comparison::{GRAPHS, Request};
use crate::eq::EqKind;
use crate::preferences::Units;
use crate::speaker_search::category_label;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, ObjectFit, Role, Stateful, div, img, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Alert, AlertVariant, Button, ButtonVariant};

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
            "" | "?" | "unknown" if row.format() == "klippel" => "High",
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
        ];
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
        // Sensitivity with provenance, estimates and directivity,
        // mirroring the website Data & EQ tab.
        let sensitivity = row.sensitivity_detail();
        let mut sensitivity_facts: Vec<(&'static str, String)> = Vec::new();
        if let Some(company) = sensitivity.company {
            sensitivity_facts.push(("Company", format!("{company:.1} dB")));
        }
        if let Some(measured) = sensitivity.measured_1m {
            sensitivity_facts.push((
                "Measured at 1 m (300 Hz–3 kHz, 2.83 V)",
                format!("{measured:.1} dB"),
            ));
            if let (Some(raw), Some(distance)) = (sensitivity.measured, sensitivity.distance_m)
                && (distance - 1.0).abs() > f64::EPSILON
            {
                sensitivity_facts.push((
                    "Measured at measurement distance",
                    format!("{raw:.1} dB at {distance} m"),
                ));
            }
        } else if let Some(measured) = sensitivity.measured {
            sensitivity_facts.push((
                "Measured (300 Hz–3 kHz, 2.83 V)",
                format!("{measured:.1} dB"),
            ));
        }
        let estimates = row.estimates();
        let mut estimate_facts: Vec<(&'static str, String)> = Vec::new();
        if let Some(estimates) = estimates {
            if let Some(f3) = estimates.f3 {
                estimate_facts.push(("-3 dB point", format!("{f3:.0} Hz")));
            }
            if let Some(f6) = estimates.f6 {
                estimate_facts.push(("-6 dB point", format!("{f6:.0} Hz")));
            }
            if let (Some(level), Some(from), Some(to)) =
                (estimates.ref_level, estimates.ref_from, estimates.ref_to)
            {
                estimate_facts.push((
                    "Reference level",
                    format!("{level:.1} dB over {from:.0}–{to:.0} Hz"),
                ));
            }
            if let Some(band) = estimates.ref_band {
                estimate_facts.push(("Frequency deviation", format!("{band:.1} dB")));
            }
        }
        let mut directivity_facts: Vec<(&'static str, String)> = Vec::new();
        if let Some(estimates) = estimates {
            if let (Some(neg), Some(pos)) = (
                estimates.directivity_horizontal_neg,
                estimates.directivity_horizontal_pos,
            ) {
                directivity_facts.push(("Horizontal", format!("({neg:.0}°, {pos:.0}°)")));
            }
            if let (Some(neg), Some(pos)) = (
                estimates.directivity_vertical_neg,
                estimates.directivity_vertical_pos,
            ) {
                directivity_facts.push(("Vertical", format!("({neg:.0}°, {pos:.0}°)")));
            }
        }
        let dispersion = row.dispersion();
        let default_measurement = self
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.default_measurement(name))
            .filter(|default| default.version != version);
        let shape_note = matches!(
            row.shape,
            "inwall" | "surround" | "omnidirectional" | "cbt" | "panel" | "toursound"
        )
        .then(|| {
            format!(
                "Note: The tonality (Preference) score does not make sense for {} speakers. Don't give too much credit to the value.",
                row.shape
            )
        });
        let size_mm = match (
            row.specification_value(Metric::Width),
            row.specification_value(Metric::Height),
            row.specification_value(Metric::Depth),
        ) {
            (Some(width), Some(height), Some(depth)) => Some((width, height, depth)),
            _ => None,
        };
        let score_lines = score_narrative(row.rating(), row.rating_eq());
        // Inline EQ cards mirroring the website Data & EQ tab, when
        // the EQ library is loaded for this speaker.
        let inline_presets: Vec<(String, crate::eq::Preset)> = self
            .eq
            .library(crate::eq::EqKind::Speaker)
            .and_then(|library| library.get(name))
            .map(|product| {
                let mut presets: Vec<(String, crate::eq::Preset)> = product
                    .presets()
                    .map(|(key, preset)| (key.to_owned(), preset.clone()))
                    .collect();
                if let Some(default) = product.default_preset()
                    && let Some(position) = presets.iter().position(|(key, _)| key == default)
                {
                    let first = presets.remove(position);
                    presets.insert(0, first);
                }
                presets
            })
            .unwrap_or_default();
        let product = name.to_owned();
        let pair = row
            .value(Metric::ScoreEq)
            .and_then(|_| self.catalog_eq_pair(name, version));
        let reviews: Vec<_> = published_reviews(row.review_links()).collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(default_measurement, |el, default| {
                el.child(
                    div()
                        .id("speaker-default-warning")
                        .debug_selector(|| "speaker-default-warning".into())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            Alert::new(
                                "speaker-default-warning-alert",
                                "We have multiple measurements for this speaker. See the default one (which is higher quality if we have one measurement better than the others).",
                            )
                            .title("Warning")
                            .variant(AlertVariant::Warning),
                        )
                        .child(
                            div()
                                .id("speaker-show-default-area")
                                .debug_selector(|| "speaker-show-default".into())
                                .child(
                                Button::new(
                                    "speaker-show-default",
                                    "See the default measurement",
                                )
                                .variant(ButtonVariant::Secondary)
                                .on_click_event(cx.listener(move |app, _, _, cx| {
                                    app.select_catalog_measurement(default.clone(), None, cx);
                                })),
                            ),
                        ),
                )
            })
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
            .when_some(self.speaker_picture_image(name), |el, image| {
                el.child(
                    div()
                        .id("speaker-picture")
                        .debug_selector(|| "speaker-picture".into())
                        .w_full()
                        .h(px(260.0))
                        .flex()
                        .justify_center()
                        .child(img(image).h_full().object_fit(ObjectFit::Contain)),
                )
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
            .when(row.is_equed(), |el| {
                el.child(
                    div()
                        .id("speaker-equed-warning")
                        .debug_selector(|| "speaker-equed-warning".into())
                        .child(
                            Alert::new(
                                "speaker-equed-warning-alert",
                                "Warning: this measurement was already processed with an equalizer.",
                            )
                            .variant(AlertVariant::Warning),
                        ),
                )
            })
            .when(!spec_labels.is_empty() || dispersion.is_some(), |el| {
                let mut all_specs = spec_labels;
                if let Some((horizontal, vertical)) = dispersion {
                    all_specs.push((
                        "Dispersion",
                        format!("{horizontal:.0}° horizontal, {vertical:.0}° vertical"),
                    ));
                }
                el.child(fact_section("Specifications", all_specs))
            })
            .when_some(size_mm, |el, (width, height, depth)| {
                el.child(self.render_size_diagram(width, height, depth, cx))
            })
            .when(!sensitivity_facts.is_empty(), |el| {
                el.child(
                    div()
                        .id("speaker-sensitivity")
                        .debug_selector(|| "speaker-sensitivity".into())
                        .child(fact_section("Sensitivity", sensitivity_facts)),
                )
            })
            .when(!estimate_facts.is_empty(), |el| {
                el.child(
                    div()
                        .id("speaker-estimates")
                        .debug_selector(|| "speaker-estimates".into())
                        .child(fact_section("Estimates", estimate_facts)),
                )
            })
            .when(!directivity_facts.is_empty(), |el| {
                el.child(
                    div()
                        .id("speaker-directivity")
                        .debug_selector(|| "speaker-directivity".into())
                        .child(fact_section(
                            "Directivity (-6 dB, 1-10 kHz)",
                            directivity_facts,
                        )),
                )
            })
            .when(
                row.rating().is_some() || row.rating_eq().is_some() || row.estimates().is_some(),
                |el| {
                el.child(
                    div()
                        .id("speaker-scores")
                        .debug_selector(|| "speaker-scores".into())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Preference scores"),
                        )
                        .when_some(shape_note.clone(), |el, note| {
                            el.child(
                                div()
                                    .id("speaker-score-shape-note")
                                    .debug_selector(|| "speaker-score-shape-note".into())
                                    .text_sm()
                                    .text_color(theme.text_secondary)
                                    .child(note),
                            )
                        })
                        .children(score_lines.into_iter().enumerate().map(
                            |(index, (line, detail))| {
                                let accessible = match &detail {
                                    Some(detail) => format!("{line} {detail}"),
                                    None => line.clone(),
                                };
                                div()
                                    .id(("speaker-score-line", index))
                                    .role(Role::Group)
                                    .aria_label(accessible)
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_sm().child(line))
                                    .when_some(detail, |el, detail| {
                                        el.child(
                                            div()
                                                .text_sm()
                                                .text_color(theme.text_secondary)
                                                .child(detail),
                                        )
                                    })
                            },
                        )),
                )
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
            .children(
                inline_presets
                    .into_iter()
                    .enumerate()
                    .map(|(index, (key, preset))| {
                        let product = name.to_owned();
                        div()
                            .id(("speaker-eq-card", index))
                            .debug_selector(move || format!("speaker-eq-{index}"))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_3()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .rounded(px(cx.design().corners.lg))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(preset.display_name.clone()),
                            )
                            .when_some(preset.guidance(), |el, guidance| {
                                el.child(
                                    div()
                                        .text_sm()
                                        .text_color(theme.text_secondary)
                                        .child(guidance),
                                )
                            })
                            .child(
                                div().text_sm().child(format!(
                                    "Set preamp gain to: {:.1} dB",
                                    preset.preamp_gain
                                )),
                            )
                            .child(self.render_eq_filter_table(&preset, cx))
                            .child(Self::plot_control_action(
                                format!("speaker-eq-open-{index}"),
                                Button::new(
                                    format!("speaker-eq-open-{index}"),
                                    "Open in EQ library",
                                )
                                .variant(ButtonVariant::Secondary),
                                "Open in EQ library",
                                cx,
                                move |app, _window, cx| {
                                    app.open_eq_preset(
                                        crate::eq::EqKind::Speaker,
                                        product.clone(),
                                        key.clone(),
                                        cx,
                                    );
                                },
                            ))
                    }),
            )
    }

    /// Product picture for the Data & EQ header, once loaded.
    fn speaker_picture_image(&self, name: &str) -> Option<std::sync::Arc<gpui::Image>> {
        match self.speaker_picture.as_ref() {
            Some((current, super::navigation::ProductPicture::Ready(image))) if current == name => {
                Some(image.clone())
            }
            _ => None,
        }
    }

    pub(super) fn render_speaker_info(&mut self, cx: &mut Context<Self>) -> Div {
        let design = cx.design();
        if let Some(name) = self.selected_speaker.clone() {
            self.ensure_speaker_picture(&name, cx);
        }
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

/// Website-style preference-score sentences with component details
/// (NBD/SM/LFQ/LFX), for the reference and EQ ratings.
fn score_narrative(
    rating: Option<&crate::catalog::Rating>,
    rating_eq: Option<&crate::catalog::Rating>,
) -> Vec<(String, Option<String>)> {
    fn details(rating: &crate::catalog::Rating) -> Option<String> {
        let mut groups = Vec::new();
        let nbd: Vec<String> = [
            ("ON", rating.nbd_on_axis),
            ("LW", rating.nbd_listening_window),
            ("SP", rating.nbd_sound_power),
            ("PIR", rating.nbd_pred_in_room),
        ]
        .into_iter()
        .filter_map(|(label, value)| value.map(|value| format!("{label} {value}")))
        .collect();
        if !nbd.is_empty() {
            groups.push(format!("NBD: {}", nbd.join(", ")));
        }
        let sm: Vec<String> = [
            ("SP", rating.sm_sound_power),
            ("PIR", rating.sm_pred_in_room),
        ]
        .into_iter()
        .filter_map(|(label, value)| value.map(|value| format!("{label} {value}")))
        .collect();
        if !sm.is_empty() {
            groups.push(format!("SM: {}", sm.join(", ")));
        }
        if let Some(lfq) = rating.lfq {
            groups.push(format!("LFQ {lfq}"));
        }
        if let Some(lfx) = rating.lfx_hz {
            groups.push(format!("LFX {lfx} Hz"));
        }
        (!groups.is_empty()).then(|| format!("Details: {}", groups.join("; ")))
    }
    let mut lines = Vec::new();
    match rating {
        Some(rating) => lines.push((
            match (rating.pref_score, rating.pref_score_wsub) {
                (Some(score), Some(wsub)) => {
                    format!(
                        "Tonality (Preference) Score is {score} and would be {wsub} with a perfect subwoofer."
                    )
                }
                (Some(score), None) => format!("Tonality (Preference) Score is {score}."),
                _ => "Tonality (Preference) Score is *** (measurement is truncated at low frequencies).".into(),
            },
            details(rating),
        )),
        None => lines.push((
            "Tonality (Preference) Score is *** (measurement is truncated at low frequencies).".into(),
            None,
        )),
    }
    match rating_eq {
        Some(rating) => lines.push((
            match (rating.pref_score, rating.pref_score_wsub) {
                (Some(score), Some(wsub)) => {
                    format!(
                        "Tonality (Preference) Score is {score} with an EQ and would be {wsub} with a perfect subwoofer and the same EQ."
                    )
                }
                (Some(score), None) => {
                    format!("Tonality (Preference) Score is {score} with an EQ.")
                }
                _ => "Tonality (Preference) Score with EQ is *** (measurement is truncated at low frequencies).".into(),
            },
            details(rating),
        )),
        None => lines.push((
            "Tonality (Preference) Score with EQ is *** (measurement is truncated at low frequencies).".into(),
            None,
        )),
    }
    lines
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
