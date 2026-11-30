use super::SpinoramaApp;
use super::navigation::{Page, SpeakerList, dismiss_text_input};
use super::text_input::with_software_keyboard;
use crate::speaker_search::{
    QUALITIES, RANGE_FIELDS, SORTS, SpeakerSearch, category_label, reviewer_label,
};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant, Input};
use std::collections::BTreeSet;

impl SpinoramaApp {
    pub(super) fn clear_speaker_filters(&mut self, list: SpeakerList, cx: &mut Context<Self>) {
        let state = list.state_mut(self);
        state.search = SpeakerSearch {
            sort: state.search.sort,
            reverse: state.search.reverse,
            ..SpeakerSearch::default()
        };
        state.reset_scroll();
        self.close_analysis_select();
        cx.notify();
    }

    pub(super) fn render_speaker_filters(
        &mut self,
        list: SpeakerList,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let Some(catalog) = &self.catalog else {
            return div().child(self.render_navigation(cx));
        };
        let state = list.state(self);
        let search = &state.search;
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
        let filtered = search
            .search_scope(catalog, &state.query, includes)
            .map(|rows| rows.len());
        let range = state.range_index;
        let active_ranges = RANGE_FIELDS
            .iter()
            .zip(&search.ranges)
            .filter(|(_, values)| values.iter().any(|text| !text.trim().is_empty()))
            .map(|(metric, [min, max])| match (min.trim(), max.trim()) {
                ("", max) => format!("{} ≤ {max}", metric.label()),
                (min, "") => format!("{} ≥ {min}", metric.label()),
                (min, max) => format!("{} · {min}–{max}", metric.label()),
            })
            .collect::<Vec<_>>();
        let app = cx.entity().downgrade();
        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_end()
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
                                    let state = list.state_mut(app);
                                    state.search.sort = sort;
                                    state.reset_scroll();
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
                                let state = list.state_mut(app);
                                state.search.reverse = value;
                                state.reset_scroll();
                            },
                        ))
                    }),
            )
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
                        self.choose(id, label, selected, choices, cx, move |app, value, _cx| {
                            let state = list.state_mut(app);
                            let search = &mut state.search;
                            match index {
                                0 => search.brand = value,
                                1 => search.category = value,
                                2 => search.power = value,
                                _ => search.reviewer = value,
                            }
                            state.reset_scroll();
                        })
                    }),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tr(crate::strings::Text::MeasurementQuality)),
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
                            state.search.quality[index] = value;
                            state.reset_scroll();
                        },
                    )
                }),
            ))
            .child(
                self.choose(
                    "browse-range",
                    "Numeric filter",
                    range,
                    RANGE_FIELDS
                        .iter()
                        .enumerate()
                        .map(|(index, metric)| (index, metric.label().into()))
                        .collect(),
                    cx,
                    move |app, index, _cx| list.state_mut(app).range_index = index,
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(["Minimum", "Maximum"].into_iter().enumerate().map(
                        |(bound, label)| {
                            let app = app.clone();
                            div().flex_1().min_w_0().child(with_software_keyboard(
                                Input::new(("browse-range-bound", range * 2 + bound))
                                    .aria_label(format!("{label} {}", RANGE_FIELDS[range].label()))
                                    .placeholder(label)
                                    .value(search.ranges[range][bound].clone())
                                    .on_text_change(move |value, _, cx| {
                                        let _ = app.update(cx, |app, cx| {
                                            let state = list.state_mut(app);
                                            state.search.ranges[range][bound] = value.into();
                                            state.reset_scroll();
                                            cx.notify();
                                        });
                                    }),
                            ))
                        },
                    )),
            )
            .children(active_ranges.into_iter().map(|summary| {
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(summary)
            }));
        let label = filtered.map(|count| match count {
            1 => "Show 1 speaker".into(),
            count => format!("Show {count} speakers"),
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("speaker-filter-controls")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(design.spacing.card_padding))
                    .child(body),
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
        match result {
            Ok(label) => footer.child(Self::plot_control_action(
                show_id,
                Button::new(show_id, label.clone()),
                label,
                cx,
                move |app, window, cx| {
                    dismiss_text_input(window, cx);
                    app.close_analysis_select();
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
