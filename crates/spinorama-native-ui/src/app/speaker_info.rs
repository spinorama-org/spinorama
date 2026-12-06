use super::SpinoramaApp;
use crate::catalog::{MeasurementRef, Metric};
use crate::comparison::{GRAPHS, Request};
use crate::eq::EqKind;
use crate::preferences::Units;
use crate::speaker_search::category_label;
use gpui::prelude::*;
use gpui::{
    Context, Div, FontWeight, HighlightStyle, ObjectFit, Role, Stateful, StyledText, div, img, px,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, MetadataEntry, MetadataList};

pub(super) use crate::catalog::source_name;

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
    pub(super) fn catalog_eq_pair(&self, name: &str, version: &str) -> Option<[MeasurementRef; 2]> {
        let pair = self.measurement_pair(name, version)?;
        self.browse_catalog()?
            .has_eq_graphs(&pair[0])
            .then_some(pair)
    }

    pub(super) fn speaker_gallery_pair(
        &self,
        name: &str,
        version: &str,
    ) -> Option<[MeasurementRef; 2]> {
        if self.online_requests && !self.picture_mode {
            self.measurement_pair(name, version)
        } else {
            self.catalog_eq_pair(name, version)
        }
    }

    fn measurement_pair(&self, name: &str, version: &str) -> Option<[MeasurementRef; 2]> {
        let catalog = self.browse_catalog()?;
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
            .browse_catalog()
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
        let price = row.listed_price().map(|(value, amount)| {
            let unit = match amount {
                Some("pair") => " per pair",
                Some("each" | "piece" | "single") => " each",
                _ => "",
            };
            format!("USD {}{unit}", format_value(value))
        });
        let subtitle = [
            Some(category_label(row.shape).to_owned()),
            Some(row.power.to_owned()),
            price,
        ]
        .into_iter()
        .flatten()
        .filter(|value| !value.is_empty() && value != "?")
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
            ("Version", Some(crate::catalog::version_label(version))),
            (
                "Orientation",
                if version.contains("horizontal") {
                    Some("Horizontal".into())
                } else if version.contains("vertical") {
                    Some("Vertical".into())
                } else {
                    None
                },
            ),
            ("Measurement quality", Some(quality.to_owned())),
            (
                "Data format",
                (!format.is_empty() && format != "?").then(|| format.to_owned()),
            ),
            ("Published", row.review_date().and_then(date_label)),
        ];
        let specs = [
            Metric::Width,
            Metric::Height,
            Metric::Depth,
            Metric::Weight,
            Metric::Impedance,
        ];
        let spec_labels = specs
            .into_iter()
            .filter_map(|metric| {
                let value = row.specification_value(metric)?;
                Some(display_specification(
                    metric,
                    metric.label(),
                    value,
                    self.local_state.values().units,
                ))
            })
            .chain(
                row.spl_ratings()
                    .map(|(label, value)| (label, format!("{value:.0} dB"))),
            )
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
            .browse_catalog()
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
        let reviews: Vec<_> = published_reviews(row.review_links()).collect();
        #[derive(Clone, PartialEq)]
        enum Jump {
            Compare,
            Similar,
            RoomFit,
            Catalog(Box<crate::speaker_search::SpeakerSearch>),
        }
        let jump = self.selected_published_plot().map(|measurement| {
            let facets = [
                ("Brand", row.brand),
                ("Shape", row.shape),
                ("Power type", row.power),
            ];
            let mut filters: Vec<_> = facets
                .into_iter()
                .enumerate()
                .filter(|(_, (_, value))| !value.is_empty() && *value != "?")
                .map(|(index, (label, value))| {
                    let mut search = crate::speaker_search::SpeakerSearch::default();
                    *[&mut search.brand, &mut search.category, &mut search.power][index] =
                        value.to_owned();
                    (Jump::Catalog(Box::new(search)), format!("{label}: {value}"))
                })
                .collect();
            for metric in [
                Metric::Price,
                Metric::Weight,
                Metric::Height,
                Metric::Width,
                Metric::Depth,
            ] {
                let Some(value) = row
                    .specification_value(metric)
                    .or_else(|| row.value(metric))
                    .filter(|value| *value > 0.0)
                else {
                    continue;
                };
                let index = crate::speaker_search::RANGE_FIELDS
                    .iter()
                    .position(|&field| field == metric)
                    .expect("comparable specification has a catalogue range filter");
                let mut search = crate::speaker_search::SpeakerSearch::default();
                search.ranges[index] = [(value * 0.8).to_string(), (value * 1.2).to_string()];
                filters.push((
                    Jump::Catalog(Box::new(search)),
                    format!("Similar {}", metric.label().to_ascii_lowercase()),
                ));
            }
            filters.extend([
                (Jump::Compare, "Compare this measurement".into()),
                (Jump::Similar, "Similar speakers".into()),
                (Jump::RoomFit, "Room fit".into()),
            ]);
            self.choice_picker(
                "speaker-jump",
                None,
                None,
                filters,
                cx,
                move |app, jump, _, cx| match jump {
                    Jump::Compare => app.compare_current_speaker(cx),
                    Jump::Similar => app.open_explore(super::navigation::Page::Similar, cx),
                    Jump::RoomFit => app.open_room_fit(cx),
                    Jump::Catalog(search) => {
                        app.browse.return_measurement = Some(measurement.clone());
                        app.browse.query.clear();
                        app.browse.search = *search;
                        app.browse.reset_scroll();
                        app.show_catalog_kind(
                            Some(super::navigation::ProductGallery::Speakers),
                            cx,
                        );
                    }
                },
            )
            .placeholder("Jump to")
            .aria_label("Jump to related speakers or actions")
            .size(gpui_ui_kit::SelectSize::Sm)
            .width(116.)
        });
        let panel_width = self.content_width.min(DETAILS_MAX_WIDTH);
        let wide_details = panel_width > 600.;
        let photo_width = if wide_details {
            (panel_width * 0.35).min(320.)
        } else {
            160.
        };
        let picture = self.speaker_picture_image(name).map(|image| {
            div()
                .id("speaker-picture")
                .debug_selector(|| "speaker-picture".into())
                .w(px(photo_width))
                .h(px(photo_width * 1.5))
                .flex_none()
                .rounded_md()
                .overflow_hidden()
                .bg(theme.surface)
                .when(!wide_details, |el| el.self_center())
                .flex()
                .justify_center()
                .child(img(image).size_full().object_fit(ObjectFit::Contain))
        });
        let source_name = crate::catalog::origin_label(row.origin(), version, false);
        let source = match reviews.first() {
            Some((_, url)) => {
                let url = url.clone();
                div().child(
                    Button::new("speaker-measurement-source", source_name.to_owned())
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .on_click(move |_, cx| crate::links::open_website(url.as_str(), cx)),
                )
            }
            None => div().child(source_name.to_owned()),
        };
        let credit = div()
            .w_full()
            .rounded_md()
            .bg(theme.surface_hover)
            .py_1()
            .px_2()
            .justify_center()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Measurement source"),
                    )
                    .child(source)
                    .children(super::icons::source_logo(row.origin())),
            )
            .child(if let Some(url) = license_url(row.license()) {
                div()
                    .flex()
                    .child(license_button("speaker-measurement-license", url, cx))
            } else if let Some(text) = row.license().filter(|value| !value.trim().is_empty()) {
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(text.to_owned())
            } else if let Some(measurement) = self.selected_published_plot() {
                // The published page can carry a per-measurement license absent from metadata.json.
                let url = crate::links::speaker_url(&measurement, None);
                div().child(
                    Button::new("speaker-published-license", "CC BY-NC-SA 4.0 (default)")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .on_click(move |_, cx| crate::links::open_website(&url, cx)),
                )
            } else {
                div().text_sm().child("Measurement license unspecified")
            });
        let body = div().flex().flex_col().gap_3().child(credit).when_some(
            default_measurement,
            |el, default| {
                el.child(
                    div()
                        .id("speaker-default-warning")
                        .debug_selector(|| "speaker-default-warning".into())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.text_secondary)
                                .child("You’re viewing another measurement for this speaker."),
                        )
                        .child(
                            div()
                                .id("speaker-show-default-area")
                                .debug_selector(|| "speaker-show-default".into())
                                .child(
                                    Button::new("speaker-show-default", "Default measurement")
                                        .size(ButtonSize::Sm)
                                        .variant(ButtonVariant::Secondary)
                                        .on_click_event(cx.listener(move |app, _, _, cx| {
                                            app.select_catalog_measurement(
                                                default.clone(),
                                                None,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
            },
        );
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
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
                    }),
            )
            .child(div().flex().flex_wrap().gap_2().children(jump).child(
                self.render_collection_buttons(
                    "speaker",
                    name.to_owned(),
                    row.value(Metric::Price),
                    cx,
                ),
            ));
        let description = div()
            .when(wide_details, |el| el.flex_1())
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(speaker_facts(
                "Measurement",
                facts
                    .into_iter()
                    .filter_map(|(label, value)| value.map(|value| (label, value))),
            ))
            .when(row.is_equed(), |el| {
                el.child(
                    div()
                        .id("speaker-equed-warning")
                        .debug_selector(|| "speaker-equed-warning".into())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("EQ applied"),
                )
            })
            .when(!sensitivity_facts.is_empty(), |el| {
                el.child(
                    div()
                        .id("speaker-sensitivity")
                        .debug_selector(|| "speaker-sensitivity".into())
                        .child(speaker_facts("Sensitivity", sensitivity_facts)),
                )
            })
            .when(!estimate_facts.is_empty(), |el| {
                el.child(
                    div()
                        .id("speaker-estimates")
                        .debug_selector(|| "speaker-estimates".into())
                        .child(speaker_facts("Estimates", estimate_facts)),
                )
            })
            .when(!directivity_facts.is_empty(), |el| {
                el.child(
                    div()
                        .id("speaker-directivity")
                        .debug_selector(|| "speaker-directivity".into())
                        .child(speaker_facts(
                            "Directivity (-6 dB, 1-10 kHz)",
                            directivity_facts,
                        )),
                )
            })
            .child(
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
            .when_some(row.notes(), |el, note| {
                el.child(div().text_sm().child(format!("Note: {note}")))
            });
        let body = body.child(
            detail_block(&theme).child(heading).child(
                div()
                    .flex()
                    .gap_4()
                    .when(!wide_details, |el| el.flex_col())
                    .child(description)
                    .children(picture),
            ),
        );

        let specs = (!spec_labels.is_empty() || dispersion.is_some()).then(|| {
            let mut all_specs = spec_labels;
            if let Some((horizontal, vertical)) = dispersion {
                all_specs.push((
                    "Dispersion",
                    format!("{horizontal:.0}° horizontal, {vertical:.0}° vertical"),
                ));
            }
            div()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .min_w(px(160.))
                        .flex_1()
                        .child(fact_section("Vendor specifications", all_specs)),
                )
                .when_some(size_mm, |el, (width, height, depth)| {
                    el.child(self.render_size_diagram(width, height, depth, cx))
                })
        });
        if let Some(measurement) = self.selected_published_plot() {
            self.speaker_detail_figures(body, specs, &measurement, cx)
        } else {
            body.children(specs.map(|specs| detail_block(&theme).child(specs)))
        }
    }

    fn speaker_detail_figures(
        &self,
        body: Div,
        specs: Option<Div>,
        measurement: &MeasurementRef,
        cx: &mut Context<Self>,
    ) -> Div {
        let catalog = self.browse_catalog();
        let published = catalog.and_then(|c| c.plot_images(measurement));
        let theme = cx.theme();
        let panel_width = self.content_width.min(DETAILS_MAX_WIDTH);
        let width = if panel_width >= 680. {
            (panel_width - 12.) / 2.
        } else {
            panel_width
        };
        let two_columns = specs.is_some() && panel_width >= 720.;
        let block_width = if two_columns {
            (panel_width - 12.) / 2.
        } else {
            panel_width
        };
        let directivity_width = block_width - DETAILS_BLOCK_INSET * 2.;
        let charts = ["Horizontal Directivity", "Vertical Directivity"]
            .into_iter()
            .filter(|name| published.is_none_or(|images| images.iter().any(|graph| graph == name)))
            .map(|graph| {
                super::speaker_figure::SpeakerFigure::new(
                    cx.entity().clone(),
                    measurement.clone(),
                    graph,
                    graph,
                    directivity_width,
                )
            })
            .collect::<Vec<_>>();
        let directivity = if !charts.is_empty() {
            Some(div().flex().flex_col().gap_2().children(charts))
        } else if self.online_requests
            && published.is_some_and(|images| images.iter().any(|name| name.ends_with(" Contour")))
        {
            Some(div().child(super::coverage::Coverage {
                app: cx.entity().clone(),
                measurement: measurement.clone(),
                width: directivity_width,
            }))
        } else {
            None
        };
        let body = body.when(specs.is_some() || directivity.is_some(), |body| {
            body.child(
                div()
                    .flex()
                    .gap_3()
                    .items_start()
                    .when(!two_columns, |el| el.flex_col())
                    .children(specs.map(|specs| {
                        detail_block(&theme)
                            .w(px(if directivity.is_some() {
                                block_width
                            } else {
                                panel_width
                            }))
                            .child(specs)
                    }))
                    .children(directivity.map(|plots| {
                        // Older catalogues omit the graph list. Optional figures disappear
                        // when unavailable, including the surrounding panel.
                        if published.is_none() {
                            return div().max_w_full().child(plots);
                        }
                        detail_block(&theme)
                            .w(px(block_width))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Directivity (−6 dB)"),
                            )
                            .child(plots)
                    })),
            )
        });
        let Some(product) = self
            .eq
            .library(EqKind::Speaker)
            .and_then(|library| library.get(&measurement.speaker))
        else {
            return body;
        };
        let presets: Vec<_> = product.presets().collect();
        if presets.is_empty() {
            return body;
        }
        let count = presets.len();
        let body =
            body.child(div().font_weight(FontWeight::SEMIBOLD).child("EQ presets"))
                .child(div().flex().flex_wrap().gap_2().children(
                    presets.into_iter().enumerate().map(|(index, (_, preset))| {
                        div()
                            .id(("speaker-eq-card", index))
                            .debug_selector(move || format!("speaker-eq-{index}"))
                            .w(px(width))
                            .max_w_full()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.muted)
                            .p_3()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(preset.display_name.clone()),
                            )
                            .child(format!("Preamp {:+.1} dB", preset.preamp_gain))
                            .child(self.render_eq_filter_table(preset, cx))
                            .children(preset.guidance().map(|text| div().text_sm().child(text)))
                            .when_some(preset.file_url(EqKind::Speaker), |el, url| {
                                el.child(
                                    div().child(
                                        Button::new(("speaker-eq-download", index), "Download")
                                            .size(ButtonSize::Sm)
                                            .on_click(move |_, cx| {
                                                crate::links::open_website(&url, cx)
                                            }),
                                    ),
                                )
                            })
                    }),
                ));
        let reference = catalog
            .and_then(|c| c.default_measurement(&measurement.speaker))
            .unwrap_or_else(|| measurement.clone());
        let graphs = [
            ("filters_auto_eq", "AutoEQ"),
            ("filters_eq_full", "Target vs EQ"),
            ("filters_on_hist_fullrange", "On Axis (full range)"),
            ("filters_lw_hist_fullrange", "Listening Window (full range)"),
            (
                "filters_pir_hist_fullrange",
                "Predicted In-Room Response (full range)",
            ),
            ("spider", "Improvements made by EQ"),
            ("eq_compare", "EQ comparison"),
        ];
        body.child(
            div().flex().flex_wrap().gap_2().children(
                graphs
                    .into_iter()
                    .filter(|(graph, _)| *graph != "eq_compare" || count > 1)
                    .map(|(graph, label)| {
                        super::speaker_figure::SpeakerFigure::new(
                            cx.entity().clone(),
                            reference.clone(),
                            graph,
                            label,
                            width,
                        )
                    }),
            ),
        )
    }

    pub(super) fn speaker_eq_comparison(&self, cx: &mut Context<Self>) -> Div {
        let pair = self
            .selected_speaker
            .as_deref()
            .zip(self.selected_version.as_deref())
            .and_then(|(name, version)| self.catalog_eq_pair(name, version));
        div().when_some(pair, |el, measurements| {
            let current = self.picture_measurement();
            let graph = if GRAPHS.contains(&current) {
                current
            } else {
                "CEA2034"
            };
            let request = Request {
                measurements,
                graph,
            };
            el.child(Self::plot_control_action(
                "speaker-info-compare",
                Button::new("speaker-info-compare-button", "Reference vs EQ"),
                "Compare the reference and EQ measurements",
                cx,
                move |app, window, cx| {
                    app.close_root_menu(window, cx);
                    app.open_measurement_comparison(request.clone(), cx);
                },
            ))
        })
    }

    /// Product picture for the Data & EQ header, once loaded.
    pub(super) fn speaker_picture_image(&self, name: &str) -> Option<std::sync::Arc<gpui::Image>> {
        self.speaker_picture
            .as_ref()
            .filter(|(current, _)| current == name)
            .and_then(|(_, image)| image.clone())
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
                    .child(
                        div()
                            .w_full()
                            .max_w(px(DETAILS_MAX_WIDTH))
                            .mx_auto()
                            .child(details),
                    ),
            )
    }
}

// The website uses a centered desktop container and 16 px padding inside its Details blocks.
const DETAILS_MAX_WIDTH: f32 = 1152.;
const DETAILS_BLOCK_INSET: f32 = 17.; // Padding plus the 1 px outline.

fn detail_block(theme: &gpui_ui_kit::theme::Theme) -> Div {
    div()
        .min_w_0()
        .max_w_full()
        .flex()
        .flex_col()
        .gap_3()
        .p(px(DETAILS_BLOCK_INSET - 1.))
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .bg(if theme.variant.is_dark() {
            theme.surface_hover
        } else {
            theme.muted
        })
}

fn speaker_facts(
    title: &'static str,
    facts: impl IntoIterator<Item = (&'static str, String)>,
) -> Stateful<Div> {
    div()
        .id((gpui::ElementId::from(title), "facts"))
        .role(Role::Group)
        .aria_label(title)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .id((gpui::ElementId::from(title), "heading"))
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .children(facts.into_iter().map(|(label, value)| {
            let prefix = format!("•  {label}: ");
            let range = prefix.len()..prefix.len() + value.len();
            div()
                .id((gpui::ElementId::from(title), label))
                .role(Role::Group)
                .aria_label(format!("{label}, {value}"))
                .pl_2()
                .child(
                    StyledText::new(format!("{prefix}{value}")).with_highlights([(
                        range,
                        HighlightStyle {
                            font_weight: Some(FontWeight::SEMIBOLD),
                            ..Default::default()
                        },
                    )]),
                )
        }))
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

pub(super) fn date_label(date: f64) -> Option<String> {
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
) -> Stateful<Div> {
    let entries: Vec<_> = facts
        .into_iter()
        .map(|(label, value)| MetadataEntry::new(label, value))
        .collect();
    let description = entries
        .iter()
        .map(|entry| format!("{}, {}", entry.label, entry.value))
        .collect::<Vec<_>>()
        .join(". ");
    div()
        .id((gpui::ElementId::from(title), "facts"))
        .role(Role::Group)
        .aria_label(title)
        .aria_description(description)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .id((gpui::ElementId::from(title), "heading"))
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            MetadataList::new((gpui::ElementId::from(title), "metadata"))
                .aria_label(title)
                .entries(entries),
        )
}
