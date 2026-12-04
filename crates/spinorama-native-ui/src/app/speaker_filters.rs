use super::SpinoramaApp;
use super::icons::{WebsiteIcon, icon_size, metric_icon};
use super::navigation::{BrowsePanel, Page, SpeakerList, dismiss_text_input};
use super::text_input::with_software_keyboard;
use crate::speaker_search::{
    QUALITIES, RANGE_FIELDS, SORTS, SpeakerSearch, category_label, reviewer_label,
};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant, Input};
use std::collections::BTreeSet;

impl SpinoramaApp {
    pub(super) fn clear_speaker_filters(&mut self, list: SpeakerList, cx: &mut Context<Self>) {
        let state = list.state_mut(self);
        let search = state.edit_filters();
        *search = SpeakerSearch {
            sort: search.sort,
            reverse: search.reverse,
            ..SpeakerSearch::default()
        };
        self.close_analysis_select();
        cx.notify();
    }

    /// Filter controls shared by the Browse pop-down panel and the
    /// full filters page: every facet and every numeric range, like
    /// the website filter menu. `include_sort` adds the sort row on
    /// top (filters page); Browse has a dedicated sort panel.
    pub(super) fn speaker_filter_body(
        &mut self,
        list: SpeakerList,
        cx: &mut Context<Self>,
        include_sort: bool,
    ) -> Div {
        let theme = cx.theme();
        let Some(catalog) = (if list == SpeakerList::Browse {
            self.browse_catalog()
        } else {
            self.catalog.as_ref()
        }) else {
            return div();
        };
        let state = list.state(self);
        let search = state.filter_search();
        let library = if list == SpeakerList::Equalizer {
            self.eq.library(crate::eq::EqKind::Speaker)
        } else {
            None
        };
        let includes = |name: &str| library.is_none_or(|library| library.includes(name));
        let mut facets: [BTreeSet<String>; 4] = Default::default();
        for row in catalog.summaries().filter(|row| includes(row.name)) {
            for (facet, value) in facets.iter_mut().zip([row.brand, row.shape, row.power]) {
                if !value.is_empty() && value != "?" {
                    facet.insert(value.to_owned());
                }
            }
            facets[3].extend(
                row.reviewers()
                    .filter(|value| !value.is_empty() && value != "?")
                    .map(|value| value.into_owned()),
            );
        }
        let app = cx.entity().downgrade();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(include_sort, |el| {
                el.child(self.speaker_sort_controls(list, cx))
            })
            .children(
                facets
                    .into_iter()
                    .zip([
                        ("browse-brand", "Brand", &search.brand),
                        ("browse-category", "Category", &search.category),
                        ("browse-power", "Power", &search.power),
                        ("browse-reviewer", "Reviewer", &search.reviewer),
                    ])
                    .enumerate()
                    .map(|(index, (mut facet, (id, label, selected)))| {
                        let selected = facet
                            .iter()
                            .find(|value| value.eq_ignore_ascii_case(selected))
                            .unwrap_or(selected)
                            .clone();
                        if !selected.is_empty() {
                            facet.insert(selected.clone());
                        }
                        let choices = std::iter::once((String::new(), "Any".into()))
                            .chain(facet.into_iter().map(|value| {
                                let label = match index {
                                    1 => category_label(&value).to_owned(),
                                    3 => reviewer_label(&value),
                                    _ => value.clone(),
                                };
                                (value, label)
                            }))
                            .collect();
                        self.form_select(
                            id,
                            label,
                            selected,
                            choices,
                            cx,
                            move |app, value, _cx| {
                                let state = list.state_mut(app);
                                let search = state.edit_filters();
                                match index {
                                    0 => search.brand = value,
                                    1 => search.category = value,
                                    2 => search.power = value,
                                    _ => search.reviewer = value,
                                }
                            },
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_color(theme.text_secondary)
                    .child(WebsiteIcon::ChartLine.element(icon_size()))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(self.tr(crate::strings::Text::MeasurementQuality)),
                    ),
            )
            .child(div().flex().flex_wrap().gap_2().children(
                QUALITIES.into_iter().enumerate().map(|(index, label)| {
                    Self::plot_toggle(
                        format!("browse-quality-{index}"),
                        label,
                        search.quality[index],
                        cx,
                        move |app, value, _cx| {
                            let state = list.state_mut(app);
                            state.edit_filters().quality[index] = value;
                        },
                    )
                }),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .children(RANGE_FIELDS.iter().enumerate().map(|(field, metric)| {
                        let app = app.clone();
                        div()
                            .id(format!("browse-range-{field}-area"))
                            .debug_selector(move || format!("browse-range-{field}"))
                            .flex_1()
                            .min_w(px(170.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_color(theme.text_secondary)
                                    .child(metric_icon(*metric).element(icon_size()))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_primary)
                                            .child(metric.label()),
                                    ),
                            )
                            .child(
                                div().flex().gap_2().children(
                                    ["Min", "Max"]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(bound, label)| {
                                            let app = app.clone();
                                            div().flex_1().min_w_0().child(with_software_keyboard(
                                                Input::new((
                                                    "browse-range-bound",
                                                    field * 2 + bound,
                                                ))
                                                .aria_label(format!(
                                                    "{} {}",
                                                    ["Minimum", "Maximum"][bound],
                                                    metric.label()
                                                ))
                                                .placeholder(label)
                                                .value(search.ranges[field][bound].clone())
                                                .on_text_change(move |value, _, cx| {
                                                    let _ = app.update(cx, |app, cx| {
                                                        let state = list.state_mut(app);
                                                        state.edit_filters().ranges[field][bound] =
                                                            value.into();
                                                        cx.notify();
                                                    });
                                                }),
                                            ))
                                        }),
                                ),
                            )
                    })),
            )
    }

    /// Sort select + reverse toggle, shared by the Browse sort
    /// panel and the filters page.
    pub(super) fn speaker_sort_controls(&self, list: SpeakerList, cx: &mut Context<Self>) -> Div {
        let state = list.state(self);
        let search = state.filter_search();
        div()
            .flex()
            .items_end()
            .max_w(px(620.0))
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    self.choose(
                        "browse-sort",
                        "Sort by",
                        search.sort,
                        SORTS
                            .iter()
                            .map(|&sort| (sort, sort.label(&state.query).into()))
                            .collect(),
                        cx,
                        move |app, sort, _cx| {
                            if matches!(app.page, Page::SpeakerFilters(_)) {
                                list.state_mut(app).edit_filters().sort = sort;
                            } else {
                                let state = list.state_mut(app);
                                state.search.sort = sort;
                                state.reset_scroll();
                            }
                        },
                    ),
                ),
            )
            .when(!search.sort.uses_relevance(&state.query), |row| {
                row.child(Self::plot_toggle(
                    "browse-reverse",
                    "Reverse order",
                    search.reverse,
                    cx,
                    move |app, value, _cx| {
                        if matches!(app.page, Page::SpeakerFilters(_)) {
                            list.state_mut(app).edit_filters().reverse = value;
                        } else {
                            let state = list.state_mut(app);
                            state.search.reverse = value;
                            state.reset_scroll();
                        }
                    },
                ))
            })
    }

    /// Website-style Browse menu card: all filters, or the sort
    /// controls, with a footer that applies (closes) the panel.
    pub(super) fn list_panel_card(
        &mut self,
        list: SpeakerList,
        panel: BrowsePanel,
        max_height: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let design = cx.design();
        let title = match panel {
            BrowsePanel::Filters => "Filter by:",
            BrowsePanel::Sort => "Sort by:",
        };
        let label = self.speaker_filter_count(list);
        let mut card = div()
            .id(match panel {
                BrowsePanel::Filters => "browse-filter-panel",
                BrowsePanel::Sort => "browse-sort-panel",
            })
            .debug_selector(move || {
                match panel {
                    BrowsePanel::Filters => "browse-filter-panel",
                    BrowsePanel::Sort => "browse-sort-panel",
                }
                .into()
            })
            .w_full()
            .flex()
            .flex_col()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .rounded(px(design.corners.lg))
            // Keep clicks inside the card from reaching the
            // pop-down backdrop behind it.
            .on_mouse_down(gpui::MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .on_mouse_up(gpui::MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .px(px(design.spacing.card_padding))
                    .pt(px(design.spacing.card_padding))
                    .pb_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );
        if let Some(max_height) = max_height {
            card = card.max_h(px(max_height));
        }
        let body = match panel {
            BrowsePanel::Filters => self.speaker_filter_body(list, cx, false),
            BrowsePanel::Sort
                if list == SpeakerList::Browse
                    && self.browse.kind == Some(super::navigation::ProductGallery::Headphones) =>
            {
                self.headphone_sort_controls(cx)
            }
            BrowsePanel::Sort => self.speaker_sort_controls(list, cx),
        };
        card.child(
            div()
                .id("browse-panel-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(design.spacing.card_padding))
                .child(body),
        )
        .child(if panel == BrowsePanel::Filters {
            Self::filter_footer(
                ["speaker-clear-filters", "browse-show-results"],
                label,
                list.page(),
                cx,
                move |app, cx| app.clear_speaker_filters(list, cx),
            )
        } else {
            div().p_2().child(Self::plot_control_action(
                "browse-done-sort",
                Button::new("browse-done-sort-button", "Done"),
                "Done",
                cx,
                move |app, window, cx| {
                    dismiss_text_input(window, cx);
                    app.close_analysis_select();
                    list.state_mut(app).panel = None;
                },
            ))
        })
    }

    fn speaker_filter_count(&self, list: SpeakerList) -> Result<String, String> {
        let catalog = self
            .catalog
            .as_ref()
            .ok_or("Speaker catalog is unavailable.")?;
        let state = list.state(self);
        let library = if list == SpeakerList::Equalizer {
            self.eq.library(crate::eq::EqKind::Speaker)
        } else {
            None
        };
        let includes = |name: &str| library.is_none_or(|library| library.includes(name));
        state
            .filter_search()
            .search_scope(catalog, &state.query, includes)
            .map(|rows| match rows.len() {
                1 => "Show 1 speaker".into(),
                count => format!("Show {count} speakers"),
            })
    }

    pub(super) fn render_speaker_filters(
        &mut self,
        list: SpeakerList,
        cx: &mut Context<Self>,
    ) -> Div {
        let design = cx.design();
        let label = self.speaker_filter_count(list);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("speaker-filter-controls")
                    .debug_selector(|| "speaker-filter-controls".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(design.spacing.card_padding))
                    .child(self.speaker_filter_body(list, cx, list == SpeakerList::Equalizer)),
            )
            .child(Self::filter_footer(
                ["speaker-clear-filters", "browse-show-results"],
                label,
                list.page(),
                cx,
                move |app, cx| app.clear_speaker_filters(list, cx),
            ))
    }

    pub(super) fn filter_footer(
        [clear_id, show_id]: [&'static str; 2],
        result: Result<String, String>,
        destination: Page,
        cx: &mut Context<Self>,
        clear: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Div {
        let theme = cx.theme();
        let footer = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .p(px(cx.design().spacing.card_padding))
            .bg(theme.surface)
            .child(Self::plot_control_action(
                clear_id,
                Button::new(clear_id, "Clear filters"),
                "Clear filters",
                cx,
                move |app, _, cx| clear(app, cx),
            ));
        let footer = footer.child(Self::plot_control_action(
            "cancel-filters",
            Button::new("cancel-filters-button", "Cancel"),
            "Cancel",
            cx,
            |app, window, cx| {
                if app.list_panel_open() {
                    app.discard_filter_drafts();
                    app.close_analysis_select();
                    dismiss_text_input(window, cx);
                } else {
                    app.navigate_back(window, cx);
                }
            },
        ));
        match result {
            Ok(label) => footer.child(Self::plot_control_action(
                show_id,
                Button::new(show_id, label.clone()),
                label,
                cx,
                move |app, window, cx| {
                    dismiss_text_input(window, cx);
                    app.close_analysis_select();
                    match app.page {
                        Page::Browse => {
                            app.browse.apply_filters();
                            app.browse.panel = None;
                        }
                        Page::Ranking => {
                            app.analysis.ranking.apply_filters();
                            app.analysis.ranking.panel = None;
                        }
                        Page::SpeakerFilters(list) => list.state_mut(app).apply_filters(),
                        Page::HeadphoneFilters(_) => app.apply_headphone_filters(),
                        _ => {}
                    }
                    app.page = destination;
                },
            )),
            Err(error) => footer.child(
                div()
                    .id(show_id)
                    .role(Role::Group)
                    .aria_label(error.clone())
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(error),
            ),
        }
    }
}
