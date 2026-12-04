use super::SpinoramaApp;
use super::navigation::{Page, dismiss_text_input};
use super::text_input::with_software_keyboard;
use gpui::prelude::*;
use gpui::{Context, Div, Stateful, div};
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, Input};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct SavedViews {
    pub(super) open: bool,
    pub(super) name: Option<String>,
    notice: Option<String>,
    duplicate_name: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) enum SavedKind {
    Comparison,
    Statistics,
}

impl SavedKind {
    fn state(self, app: &SpinoramaApp) -> &SavedViews {
        match self {
            Self::Comparison => &app.compare.saved,
            Self::Statistics => &app.analysis.saved,
        }
    }

    fn state_mut(self, app: &mut SpinoramaApp) -> &mut SavedViews {
        match self {
            Self::Comparison => &mut app.compare.saved,
            Self::Statistics => &mut app.analysis.saved,
        }
    }

    fn item(self) -> &'static str {
        match self {
            Self::Comparison => "comparison",
            Self::Statistics => "query",
        }
    }

    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Comparison => ("saved-comparison", "comparisons"),
            Self::Statistics => ("saved-statistics", "queries"),
        }
    }

    fn entries(self, app: &SpinoramaApp) -> Vec<(String, String)> {
        let data = app.local_state.values();
        match self {
            Self::Comparison => data
                .comparisons
                .iter()
                .map(|(name, view)| {
                    let details = crate::links::website_url(&view.link)
                        .map(|url| {
                            let params = crate::links::params(&url);
                            ["speaker0", "speaker1", "measurement"]
                                .into_iter()
                                .filter_map(|key| params.get(key).map(String::as_str))
                                .collect::<Vec<_>>()
                                .join(" · ")
                        })
                        .unwrap_or_default();
                    (name.clone(), details)
                })
                .collect(),
            Self::Statistics => data
                .statistics_queries
                .iter()
                .map(|(name, view)| (name.clone(), query_summary(view)))
                .collect(),
        }
    }

    fn suggested_name(self, app: &SpinoramaApp) -> String {
        match self {
            Self::Comparison => app.compare.request().map_or_else(String::new, |request| {
                let [a, b] = request.measurements;
                format!("{} vs {}", a.speaker, b.speaker)
            }),
            Self::Statistics => app.analysis.snapshot().map_or_else(
                |_| "Statistics query".into(),
                |view| view.query.view.label().into(),
            ),
        }
    }
}

fn query_summary(view: &crate::preferences::SavedStatistics) -> String {
    use crate::analytics::View;
    use crate::catalog::Metric;
    let query = &view.query;
    let axes = match query.view {
        View::Value => format!("{} × {}", Metric::Price.label(), Metric::Score.label()),
        View::Distribution => format!("{} distribution", Metric::Score.label()),
        View::Components => format!("{} × {}", query.component.label(), Metric::Score.label()),
        View::Custom => format!("{} × {}", query.x.label(), query.y.label()),
    };
    let filter = &view.filter;
    let groups = [&filter.brand, &filter.shape, &filter.power, &filter.quality]
        .into_iter()
        .filter(|value| !value.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>();
    let mut details = vec![axes];
    if !groups.is_empty() {
        details.push(groups.join(", "));
    }
    for (metric, (minimum, maximum)) in [
        (Metric::Price, query.price_range),
        (Metric::Score, query.score_range),
    ] {
        match (minimum, maximum) {
            (Some(minimum), Some(maximum)) => {
                details.push(format!("{} {minimum}–{maximum}", metric.label()))
            }
            (Some(minimum), None) => details.push(format!("{} ≥ {minimum}", metric.label())),
            (None, Some(maximum)) => details.push(format!("{} ≤ {maximum}", metric.label())),
            _ => {}
        }
    }
    details.join(" · ")
}

const DUPLICATE_NAME: &str =
    "That name is already in use. Change the name or replace the saved view.";

fn insert_named<T>(
    items: &mut BTreeMap<String, T>,
    name: &str,
    value: T,
    replacing: bool,
) -> Result<(), String> {
    if !replacing && items.contains_key(name) {
        return Err(DUPLICATE_NAME.into());
    }
    items.insert(name.into(), value);
    Ok(())
}

impl SpinoramaApp {
    fn store_current_view(
        &mut self,
        kind: SavedKind,
        name: &str,
        replacing: bool,
    ) -> Result<(), String> {
        if name.is_empty() {
            return Err(format!("Enter a name for this {}.", kind.item()));
        }
        match kind {
            SavedKind::Comparison => {
                let saved = self
                    .comparison_snapshot(Some(self.comparison_view()))
                    .ok_or("Choose both measurements first.")?;
                self.local_state
                    .update(|data| insert_named(&mut data.comparisons, name, saved, replacing))
            }
            SavedKind::Statistics => {
                let saved = self.analysis.snapshot_view()?;
                self.local_state.update(|data| {
                    insert_named(&mut data.statistics_queries, name, saved, replacing)
                })
            }
        }
    }

    pub(super) fn save_view(&mut self, kind: SavedKind, cx: &mut Context<Self>) {
        self.confirm_save_view(kind, false, cx);
    }

    fn confirm_save_view(&mut self, kind: SavedKind, replace: bool, cx: &mut Context<Self>) {
        let Some(name) = kind.state(self).name.as_deref() else {
            return;
        };
        let name = name.trim().to_owned();
        let replace = replace && kind.state(self).duplicate_name.as_ref() == Some(&name);
        let result = self.store_current_view(kind, &name, replace);
        let state = kind.state_mut(self);
        state.duplicate_name = (result
            .as_ref()
            .err()
            .is_some_and(|error| error == DUPLICATE_NAME))
        .then(|| name.clone());
        state.notice = Some(match result {
            Ok(()) => {
                state.name = None;
                state.open = true;
                format!("Saved {name}.")
            }
            Err(error) => error,
        });
        cx.notify();
    }

    fn load_saved_view(
        &mut self,
        kind: SavedKind,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let not_found = "This saved view has been removed.";
        match kind {
            SavedKind::Comparison => {
                let saved = self
                    .local_state
                    .values()
                    .comparisons
                    .get(name)
                    .cloned()
                    .ok_or(not_found)?;
                self.reopen_comparison(&saved, cx)
            }
            SavedKind::Statistics => {
                let saved = self
                    .local_state
                    .values()
                    .statistics_queries
                    .get(name)
                    .cloned()
                    .ok_or(not_found)?;
                self.analysis.restore(saved);
                self.open_explore(Page::Statistics, cx);
                self.close_display_panel();
                Ok(())
            }
        }
    }

    fn open_saved_view(&mut self, kind: SavedKind, name: &str, cx: &mut Context<Self>) {
        let result = self.load_saved_view(kind, name, cx);
        let state = kind.state_mut(self);
        if result.is_ok() {
            state.open = false;
            state.name = None;
        }
        state.notice = result.err();
        cx.notify();
    }

    fn remove_saved_view(&mut self, kind: SavedKind, name: &str, cx: &mut Context<Self>) {
        let result = self.local_state.update(|data| {
            match kind {
                SavedKind::Comparison => {
                    data.comparisons.remove(name);
                }
                SavedKind::Statistics => {
                    data.statistics_queries.remove(name);
                }
            }
            Ok(())
        });
        kind.state_mut(self).notice = result.err();
        cx.notify();
    }

    pub(super) fn render_saved_views(
        &self,
        kind: SavedKind,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let state = kind.state(self);
        let (id, plural) = kind.labels();
        let item = kind.item();
        let save_label = format!("Save current {item}");
        let list_label = if state.open {
            format!("Hide saved {plural}")
        } else {
            format!("Saved {plural}")
        };
        let can_save = match kind {
            SavedKind::Comparison => self.compare.request().is_some(),
            SavedKind::Statistics => true,
        };
        let app = cx.entity().downgrade();
        let submit = app.clone();
        let in_saved = self.page == Page::Saved;
        div().id(id).flex().flex_col().gap_2().child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .when(in_saved, |el| {
                    el.child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(match kind {
                                SavedKind::Comparison => "Comparisons",
                                SavedKind::Statistics => "Statistics queries",
                            }),
                    )
                })
                .when(!in_saved, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(Self::plot_control_action(
                                "save-current",
                                Button::new("save-current", save_label.clone()).disabled(!can_save),
                                save_label,
                                cx,
                                move |app, _, _| {
                                    if can_save {
                                        let name = kind.suggested_name(app);
                                        let state = kind.state_mut(app);
                                        state.name = Some(name);
                                        state.notice = None;
                                        state.duplicate_name = None;
                                    }
                                },
                            ))
                            .child(
                                Self::plot_control_action(
                                    "show-saved",
                                    Button::new("show-saved", list_label.clone())
                                        .expanded(state.open),
                                    list_label,
                                    cx,
                                    move |app, _, _| {
                                        let state = kind.state_mut(app);
                                        state.open = !state.open;
                                    },
                                )
                                .aria_expanded(state.open),
                            ),
                    )
                })
                .when_some(state.name.clone().filter(|_| !in_saved), |el, name| {
                    let label = format!("Name for this {item}");
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("saved-view-name")
                                    .flex_1()
                                    .min_w(gpui::px(self.content_width.min(220.0)))
                                    .max_w(gpui::px(440.0))
                                    .debug_selector(|| "saved-view-name".into())
                                    .child(with_software_keyboard(
                                        Input::new("saved-name")
                                            .select_all_on_ctrl(true)
                                            .aria_label(label.clone())
                                            .placeholder(label)
                                            .value(name)
                                            .on_text_change(move |value, _, cx| {
                                                let _ = app.update(cx, |app, cx| {
                                                    let state = kind.state_mut(app);
                                                    state.name = Some(value.into());
                                                    if state.duplicate_name.take().is_some() {
                                                        state.notice = None;
                                                    }
                                                    cx.notify();
                                                });
                                            })
                                            .on_submit(move |value, window, cx| {
                                                let _ = submit.update(cx, |app, cx| {
                                                    kind.state_mut(app).name = Some(value.into());
                                                    app.save_view(kind, cx);
                                                    if kind.state(app).name.is_none() {
                                                        dismiss_text_input(window, cx);
                                                    }
                                                });
                                            }),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(Self::plot_control_action(
                                        "confirm-save",
                                        Button::new("confirm-save", "Save"),
                                        "Save",
                                        cx,
                                        move |app, window, cx| {
                                            app.save_view(kind, cx);
                                            if kind.state(app).name.is_none() {
                                                dismiss_text_input(window, cx);
                                            }
                                        },
                                    ))
                                    .when(state.duplicate_name.is_some(), |el| {
                                        el.child(Self::plot_control_action(
                                            "replace-saved-view",
                                            Button::new("replace-saved-view", "Replace saved view"),
                                            "Replace saved view",
                                            cx,
                                            move |app, window, cx| {
                                                app.confirm_save_view(kind, true, cx);
                                                if kind.state(app).name.is_none() {
                                                    dismiss_text_input(window, cx);
                                                }
                                            },
                                        ))
                                    })
                                    .child(Self::plot_control_action(
                                        "cancel-save",
                                        Button::new("cancel-save", "Cancel"),
                                        "Cancel",
                                        cx,
                                        move |app, window, cx| {
                                            dismiss_text_input(window, cx);
                                            let state = kind.state_mut(app);
                                            state.name = None;
                                            state.notice = None;
                                        },
                                    )),
                            ),
                    )
                })
                .when(in_saved || state.open, |el| {
                    let entries = kind.entries(self);
                    el.when(
                        entries.is_empty() && self.local_state.load_error.is_none(),
                        |el| el.child(format!("No saved {plural} yet.")),
                    )
                    .when_some(self.local_state.load_error.as_ref(), |el, error| {
                        el.child(
                            div()
                                .text_color(theme.text_secondary)
                                .child(format!("Could not load preferences. {error}")),
                        )
                    })
                    .children(
                        entries
                            .into_iter()
                            .enumerate()
                            .map(|(index, (name, details))| {
                                let open = name.clone();
                                let remove = name.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .min_w_0()
                                            .flex_1()
                                            .child(
                                                Self::plot_control_action(
                                                    format!("{id}-{index}"),
                                                    Button::new(
                                                        ("open-saved", index),
                                                        name.clone(),
                                                    )
                                                    .full_width(true),
                                                    name.clone(),
                                                    cx,
                                                    move |app, _, cx| {
                                                        app.open_saved_view(kind, &open, cx)
                                                    },
                                                )
                                                .flex_1()
                                                .min_w_0(),
                                            )
                                            .when(!details.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(theme.text_secondary)
                                                        .child(details),
                                                )
                                            }),
                                    )
                                    .child(
                                        Button::new(("remove-saved", index), "Remove")
                                            .aria_label(format!("Remove {item} {name}"))
                                            .on_click_event(cx.listener(move |app, _, _, cx| {
                                                app.remove_saved_view(kind, &remove, cx)
                                            })),
                                    )
                            }),
                    )
                })
                .when_some(state.notice.clone(), |el, notice| {
                    el.child(div().text_color(theme.text_secondary).child(notice))
                }),
        )
    }
}
