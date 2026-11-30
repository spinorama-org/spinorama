use super::SpinoramaApp;
use super::navigation::dismiss_text_input;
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

    fn names(self, app: &SpinoramaApp) -> Vec<String> {
        let data = app.local_state.values();
        match self {
            Self::Comparison => data.comparisons.keys().cloned().collect(),
            Self::Statistics => data.statistics_queries.keys().cloned().collect(),
        }
    }
}

fn insert_named<T>(items: &mut BTreeMap<String, T>, name: &str, value: T) -> Result<(), String> {
    use std::collections::btree_map::Entry;
    match items.entry(name.to_owned()) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err("That name is already in use.".into()),
    }
}

impl SpinoramaApp {
    fn store_current_view(&mut self, kind: SavedKind, name: &str) -> Result<(), String> {
        if name.is_empty() {
            return Err(format!("Enter a name for this {}.", kind.item()));
        }
        match kind {
            SavedKind::Comparison => {
                let saved = self
                    .comparison_snapshot(Some(self.comparison_view()))
                    .ok_or("Choose both measurements first.")?;
                self.local_state
                    .update(|data| insert_named(&mut data.comparisons, name, saved))
            }
            SavedKind::Statistics => {
                let saved = self.analysis.snapshot()?;
                self.local_state
                    .update(|data| insert_named(&mut data.statistics_queries, name, saved))
            }
        }
    }

    pub(super) fn save_view(&mut self, kind: SavedKind, cx: &mut Context<Self>) {
        let Some(name) = kind.state(self).name.as_deref() else {
            return;
        };
        let name = name.trim().to_owned();
        let result = self.store_current_view(kind, &name);
        let state = kind.state_mut(self);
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
        div().id(id).flex().flex_col().gap_2().child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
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
                                    let state = kind.state_mut(app);
                                    state.name = Some(String::new());
                                    state.notice = None;
                                }
                            },
                        ))
                        .child(
                            Self::plot_control_action(
                                "show-saved",
                                Button::new("show-saved", list_label.clone()).expanded(state.open),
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
                .when_some(state.name.clone(), |el, name| {
                    let label = format!("Name for this {item}");
                    el.child(
                        div()
                            .id("saved-view-name")
                            .debug_selector(|| "saved-view-name".into())
                            .child(with_software_keyboard(
                                Input::new("saved-name")
                                    .aria_label(label.clone())
                                    .placeholder(label)
                                    .value(name)
                                    .on_text_change(move |value, _, cx| {
                                        let _ = app.update(cx, |app, cx| {
                                            kind.state_mut(app).name = Some(value.into());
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
                    )
                })
                .when(state.open, |el| {
                    let names = kind.names(self);
                    el.when(
                        names.is_empty() && self.local_state.load_error.is_none(),
                        |el| el.child(format!("No saved {plural} yet.")),
                    )
                    .when_some(self.local_state.load_error.as_ref(), |el, error| {
                        el.child(
                            div()
                                .text_color(theme.text_secondary)
                                .child(format!("Could not load preferences. {error}")),
                        )
                    })
                    .children(names.into_iter().enumerate().map(|(index, name)| {
                        let open = name.clone();
                        let remove = name.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Self::plot_control_action(
                                    format!("{id}-{index}"),
                                    Button::new(("open-saved", index), name.clone())
                                        .full_width(true),
                                    name.clone(),
                                    cx,
                                    move |app, _, cx| app.open_saved_view(kind, &open, cx),
                                )
                                .flex_1()
                                .min_w_0(),
                            )
                            .child(
                                Button::new(("remove-saved", index), "Remove")
                                    .aria_label(format!("Remove {item} {name}"))
                                    .on_click_event(cx.listener(move |app, _, _, cx| {
                                        app.remove_saved_view(kind, &remove, cx)
                                    })),
                            )
                    }))
                })
                .when_some(state.notice.clone(), |el, notice| {
                    el.child(div().text_color(theme.text_secondary).child(notice))
                }),
        )
    }
}
