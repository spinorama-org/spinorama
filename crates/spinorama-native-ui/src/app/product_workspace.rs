// Rust guideline compliant 2026-10-09

use gpui::{Context, Div, FontWeight, Role, div, prelude::*, px};
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, theme::ThemeExt};

use super::{SpinoramaApp, navigation::Page};
use crate::eq::EqKind;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub(super) enum Section {
    Summary,
    #[default]
    Graphs,
    Eq,
    Details,
    GraphEq,
}

impl Section {
    pub(super) fn is_single_graph(self) -> bool {
        matches!(self, Self::Graphs | Self::Eq)
    }
}

impl SpinoramaApp {
    pub(super) fn product_sections(
        &self,
        headphones: bool,
        selected: Section,
        picker_width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Div {
        let details = self.tr(crate::strings::Text::Details);
        let has_eq_pair = headphones
            || selected == Section::GraphEq
            || self.selected_published_plot().is_some_and(|measurement| {
                self.speaker_gallery_pair(&measurement.speaker, &measurement.version)
                    .is_some()
            });
        let mut sections = vec![
            if headphones {
                (Section::Summary, "product-summary", "Summary")
            } else {
                (Section::Details, "open-speaker-info", details)
            },
            (Section::Graphs, "product-graphs", "Graphs"),
            (Section::Eq, "product-eq", "EQ"),
        ];
        if headphones {
            sections.push((Section::Details, "open-speaker-info", details));
        } else if has_eq_pair {
            sections.push((Section::GraphEq, "product-graph-eq", "Graph vs EQ"));
        }
        let sections = sections.into_iter();
        if let Some(width) = picker_width {
            return div().child(
                self.choose(
                    "product-section",
                    None,
                    selected,
                    sections
                        .map(|(section, _, label)| (section, label.into()))
                        .collect(),
                    cx,
                    move |app, section, cx| app.select_product_section(headphones, section, cx),
                )
                .aria_label("Product section")
                .size(gpui_ui_kit::SelectSize::Sm)
                .width(width),
            );
        }
        div().flex().child(self.section_switcher(
            "product-sections",
            "Product section",
            sections,
            selected,
            cx,
            move |app, section, _, cx| app.select_product_section(headphones, section, cx),
        ))
    }

    pub(super) fn select_product_section(
        &mut self,
        headphones: bool,
        section: Section,
        cx: &mut Context<Self>,
    ) {
        self.close_comparison_picker();
        self.close_analysis_select();
        self.close_display_panel();
        self.graph_dropdown_open = false;
        self.product_chart_expanded = false;
        self.gallery_return = false;
        self.record_history();
        self.subplot_expanded = false;
        self.close_contour_values();
        self.data_export_open = false;
        if headphones {
            self.headphone_section = section;
        } else {
            self.speaker_section = if matches!(section, Section::Details | Section::Summary) {
                Section::Graphs
            } else {
                section
            };
            self.page = match section {
                Section::Graphs | Section::Eq => Page::GraphGallery,
                Section::Details | Section::Summary => Page::SpeakerInfo,
                Section::GraphEq => Page::Speaker,
            };
            if let Some(current) = self.selected_published_plot()
                && let Some([reference, corrected]) =
                    self.speaker_gallery_pair(&current.speaker, &current.version)
            {
                let target = if section == Section::Eq {
                    corrected
                } else {
                    reference
                };
                if target != current {
                    self.select_measurement_version(&target.version, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn product_expand_button(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let label = if self.product_chart_expanded {
            "Collapse"
        } else {
            "Expand"
        };
        Self::plot_control_action(
            "expand-product-chart",
            Button::new("expand-product-chart-button", label)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm),
            format!("{label} chart"),
            cx,
            |app, window, cx| {
                app.close_display_panel();
                if app.root_menu_open {
                    app.close_root_menu(window, cx);
                }
                app.product_chart_expanded = !app.product_chart_expanded;
                cx.notify();
            },
        )
    }

    pub(super) fn render_speaker_workspace(&mut self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(self.graph_eq_gallery(cx))
    }

    pub(super) fn graph_search_button(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        Self::icon_control_action(
            "open-graph-search",
            gpui_ui_kit::IconButton::with_child(
                "open-graph-search-button",
                super::icons::WebsiteIcon::Search
                    .element(px(16.0))
                    .text_color(cx.theme().text_secondary),
            )
            .variant(gpui_ui_kit::IconButtonVariant::Outline)
            .size(gpui_ui_kit::IconButtonSize::Md),
            "Search graphs",
            cx,
            |app, window, cx| {
                super::navigation::dismiss_text_input(window, cx);
                app.graph_dropdown_open = false;
                app.close_display_panel();
                app.graph_search = Some(String::new());
                if app.page == Page::Speaker {
                    app.check_saved_speaker_images(cx);
                }
                cx.notify();
            },
        )
    }

    pub(super) fn close_graph_search(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.graph_search = None;
        super::navigation::dismiss_text_input(window, cx);
        window.focus(
            &Button::focus_handle_for("open-graph-search-button", cx),
            cx,
        );
        cx.notify();
    }

    pub(super) fn render_graph_search(&self, cx: &mut Context<Self>) -> Div {
        use crate::headphones::HeadphoneGraphKind;
        enum Target {
            Speaker(usize),
            Headphone(HeadphoneGraphKind),
        }
        let theme = cx.theme();
        let entity = cx.entity().downgrade();
        let query = self.graph_search.clone().unwrap_or_default();
        let (measurement, choices) = if self.page == Page::HeadphoneDetail {
            let choices: Vec<_> = self
                .headphone_graph_search_choices()
                .into_iter()
                .map(|kind| {
                    (
                        kind.label(),
                        Target::Headphone(kind),
                        self.headphone_graph_is_saved(kind),
                    )
                })
                .collect();
            let label = self
                .headphone_graph()
                .map(|graph| format!("{} · {}", graph.name, graph.version));
            (label, choices)
        } else {
            let measurement = self.selected_published_plot();
            let saved = self
                .speaker_saved_images
                .as_ref()
                .filter(|(source, _)| Some(source) == measurement.as_ref());
            let choices = self
                .speaker_graph_choices()
                .into_iter()
                .map(|index| {
                    (
                        crate::types::GRAPH_CATALOG[index].label.into(),
                        Target::Speaker(index),
                        saved.is_some_and(|(_, stored)| stored.contains(&index)),
                    )
                })
                .collect::<Vec<_>>();
            let label = measurement
                .map(|measurement| format!("{} · {}", measurement.speaker, measurement.label()));
            (label, choices)
        };
        let query_lower = query.to_lowercase();
        let results: Vec<_> = choices
            .into_iter()
            .filter(|(label, _, _)| {
                let label = label.to_lowercase();
                query_lower
                    .split_whitespace()
                    .all(|term| label.contains(term))
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Self::plot_control_action(
                        "graph-search-back",
                        Button::new("graph-search-back", "Back"),
                        "Back to the graph",
                        cx,
                        |app, window, cx| app.close_graph_search(window, cx),
                    ))
                    .child(div().font_weight(FontWeight::BOLD).child("Search graphs")),
            )
            .children(measurement.map(|label| {
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(label)
            }))
            .child(
                div()
                    .id("graph-search-input")
                    .debug_selector(|| "graph-search-input".into())
                    .child(super::text_input::with_software_keyboard_search(
                        gpui_ui_kit::SearchBar::new("graph-search")
                            .aria_label("Find a graph")
                            .placeholder("Find a graph")
                            .value(query)
                            .on_change(move |text, _, cx| {
                                let _ = entity.update(cx, |app, cx| {
                                    app.graph_search = Some(text.to_owned());
                                    cx.notify();
                                });
                            }),
                    )),
            )
            .child(
                div()
                    .id("graph-search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(results.is_empty(), |el| {
                        el.child(
                            gpui_ui_kit::EmptyState::new("No matching graphs")
                                .description("Try another graph name."),
                        )
                    })
                    .children(results.into_iter().enumerate().map(
                        |(index, (label, target, saved))| {
                            let label = if saved {
                                format!("{label} · Saved image")
                            } else {
                                label
                            };
                            Self::plot_control_action(
                                format!("graph-search-result-{index}"),
                                Button::new(("graph-search-result", index), label.clone())
                                    .full_width(true),
                                label,
                                cx,
                                move |app, window, cx| {
                                    app.close_graph_search(window, cx);
                                    match target {
                                        Target::Speaker(index) => app.show_speaker_graph(index, cx),
                                        Target::Headphone(kind) => {
                                            app.select_headphone_graph(kind, cx)
                                        }
                                    }
                                },
                            )
                        },
                    )),
            )
    }

    pub(super) fn product_eq_actions(
        &self,
        kind: EqKind,
        product: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        #[cfg(not(target_family = "wasm"))]
        let can_generate = self.can_generate_product_eq();
        #[cfg(target_family = "wasm")]
        let can_generate = false;
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(Self::plot_control_action(
                "product-presets",
                Button::new("product-presets-button", "Browse EQ presets")
                    .variant(ButtonVariant::Secondary),
                "Browse EQ presets",
                cx,
                move |app, window, cx| {
                    if app.root_menu_open {
                        app.close_root_menu(window, cx);
                    }
                    app.open_eq(kind, product.clone(), cx);
                },
            ))
            .when(can_generate, |el| {
                #[cfg(not(target_family = "wasm"))]
                let el = el.child(Self::plot_control_action(
                    "generate-product-eq",
                    Button::new(
                        "generate-product-eq-button",
                        if self.eq.generating {
                            "Running AutoEQ…"
                        } else {
                            "Run AutoEQ"
                        },
                    )
                    .disabled(self.eq.generating),
                    "Run AutoEQ",
                    cx,
                    |app, window, cx| app.show_product_generation_setup(window, cx),
                ));
                el
            })
            .when(kind == EqKind::Speaker, |el| {
                el.children(self.create_eq_button(cx))
            })
            .when(!can_generate && !cfg!(target_family = "wasm"), |el| {
                let requirement = match kind {
                    EqKind::Speaker => "Select a measurement and connect to load its CEA2034 data.",
                    EqKind::Headphone => {
                        "Open an interactive reference frequency response to generate EQ."
                    }
                };
                el.child(div().text_sm().child(requirement))
            })
            .children(self.eq_job_status())
            .children({
                #[cfg(not(target_family = "wasm"))]
                {
                    self.render_generation_setup(cx)
                }
                #[cfg(target_family = "wasm")]
                {
                    None::<Div>
                }
            })
    }
}
