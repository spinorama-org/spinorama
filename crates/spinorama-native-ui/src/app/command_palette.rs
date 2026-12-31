//! Ctrl/Cmd+K command palette over the toolkit `CommandPalette`:
//! jump to any page or product by typing, like the website's
//! global search but for the whole app.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, SharedString, Window, div};
use gpui_ui_kit::{Button, CommandItem, CommandPalette, SearchBar, theme::ThemeExt};

use super::navigation::{Page, dismiss_text_input};
use super::spinorama_app::SpinoramaApp;
use super::text_input::with_software_keyboard_search;
use crate::eq::EqKind;
use crate::strings::Text;

impl SpinoramaApp {
    pub(super) fn uses_mobile_palette(&self) -> bool {
        super::use_phone_display(self.content_width)
            || (cfg!(target_family = "wasm")
                && self.viewport.win_w < super::navigation::DESKTOP_NAV_MIN_WIDTH)
            || (cfg!(any(target_os = "ios", target_os = "android")) && self.content_width < 900.0)
    }

    pub(super) fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_command_palette(window, cx);
            return;
        }
        self.close_transient_overlays();
        self.palette_open = true;
        self.palette_return_focus = window.focused(cx);
        dismiss_text_input(window, cx);
        self.palette_query.clear();
        self.palette_selected = 0;
        self.build_palette_entries();
        window.focus(&self.palette_focus, cx);
        cx.notify();
    }

    pub(super) fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = false;
        dismiss_text_input(window, cx);
        if let Some(handle) = self.palette_return_focus.take() {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn install_palette_capture(&mut self) {
        self.palette_open = true;
        self.palette_query = "KEF".into();
        self.build_palette_entries();
        self.palette_selected = self.palette_first_match();
    }

    fn build_palette_entries(&mut self) {
        let mut entries: Vec<(String, String, &'static str)> = vec![
            ("page:browse".into(), self.tr(Text::Browse).into(), "Pages"),
            (
                "page:compare".into(),
                self.tr(Text::Compare).into(),
                "Pages",
            ),
            (
                "page:similar".into(),
                self.tr(Text::SimilarSpeakers).into(),
                "Pages",
            ),
            (
                "page:ranking".into(),
                self.tr(Text::SpeakerRanking).into(),
                "Pages",
            ),
            (
                "page:statistics".into(),
                self.tr(Text::Statistics).into(),
                "Pages",
            ),
            (
                "page:speaker-eq".into(),
                self.tr(Text::SpeakerEq).into(),
                "Pages",
            ),
            (
                "page:headphones".into(),
                self.tr(Text::HeadphoneCatalog).into(),
                "Pages",
            ),
            (
                "page:headphone-ranking".into(),
                self.tr(Text::HeadphoneRanking).into(),
                "Pages",
            ),
            (
                "page:headphone-eq".into(),
                self.tr(Text::HeadphoneEq).into(),
                "Pages",
            ),
            (
                "page:local-measurement".into(),
                "Local measurements".into(),
                "Pages",
            ),
            (
                "page:room-fit".into(),
                self.tr(Text::RoomFit).into(),
                "Pages",
            ),
            (
                "page:settings".into(),
                self.tr(Text::Settings).into(),
                "Pages",
            ),
            (
                "page:explore".into(),
                self.tr(Text::Explore).into(),
                "Pages",
            ),
            (
                "action:import".into(),
                "Import measurement…".into(),
                "Actions",
            ),
        ];
        if let Some(catalog) = &self.catalog {
            entries.extend(
                catalog
                    .names()
                    .map(|name| (format!("speaker:{name}"), name.to_owned(), "Products")),
            );
        }
        if let Some(catalog) = &self.headphones.catalog {
            entries.extend(
                catalog
                    .0
                    .keys()
                    .map(|name| (format!("headphone:{name}"), name.clone(), "Products")),
            );
        }
        entries.sort_by_key(|(_, _, category)| match *category {
            "Pages" => 0,
            "Actions" => 1,
            _ => 2,
        });
        self.palette_labels = entries
            .iter()
            .map(|(_, label, _)| label.to_lowercase())
            .collect();
        self.palette_entries = entries;
    }

    /// First item index matching the current query (toolkit filter).
    fn palette_first_match(&self) -> usize {
        let query = self.palette_query.to_lowercase();
        self.palette_labels
            .iter()
            .position(|label| query.is_empty() || label.contains(&query))
            .unwrap_or(0)
    }

    pub(super) fn palette_type(&mut self, text: &str) {
        self.palette_query.push_str(text);
        self.palette_selected = self.palette_first_match();
    }

    pub(super) fn palette_backspace(&mut self) {
        self.palette_query.pop();
        self.palette_selected = self.palette_first_match();
    }

    fn run_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = false;
        self.palette_return_focus = None;
        dismiss_text_input(window, cx);
        if let Some(name) = id.strip_prefix("speaker:") {
            self.open_catalog_speaker(name, cx);
        } else if let Some(name) = id.strip_prefix("headphone:") {
            self.open_headphone(name.to_owned(), cx);
        } else {
            match id {
                "page:browse" => {
                    self.record_history();
                    self.page = Page::Browse;
                }
                "page:compare" => self.open_explore(Page::Compare, cx),
                "page:similar" => self.open_explore(Page::Similar, cx),
                "page:ranking" => self.open_explore(Page::Ranking, cx),
                "page:statistics" => self.open_explore(Page::Statistics, cx),
                "page:speaker-eq" => {
                    self.open_eq(EqKind::Speaker, self.selected_speaker.clone(), cx)
                }
                "page:headphones" => self.open_headphones(Page::HeadphoneBrowse, cx),
                "page:headphone-ranking" => self.open_headphones(Page::HeadphoneRanking, cx),
                "page:headphone-eq" => {
                    let product = self.headphones.selected_name();
                    self.open_eq(EqKind::Headphone, product, cx);
                }
                "page:settings" => {
                    self.record_history();
                    self.page = Page::Settings;
                }
                "page:local-measurement" => self.open_local_measurements_list(),
                "page:room-fit" => self.open_room_fit(cx),
                "page:explore" => {
                    self.record_history();
                    self.page = Page::Explore;
                }
                "action:import" => self.import_measurement(cx),
                _ => {}
            }
        }
        cx.notify();
    }

    pub(super) fn render_command_palette(&mut self, cx: &mut Context<Self>) -> CommandPalette {
        let entity = cx.entity().downgrade();
        let highlight = entity.clone();
        let dismiss = entity.clone();
        CommandPalette::new(
            "command-palette",
            self.palette_entries
                .iter()
                .map(|(id, label, category)| {
                    CommandItem::new(id.clone(), label.clone()).category(*category)
                })
                .collect(),
        )
        .placeholder("Search products, pages, and actions")
        .query(self.palette_query.clone())
        .selected_index(self.palette_selected)
        .focus_handle(self.palette_focus.clone())
        .max_visible(12)
        .on_highlight_change(move |index, _, cx| {
            let _ = highlight.update(cx, |app, _| app.palette_selected = index);
        })
        .on_select(move |id: SharedString, window, cx| {
            let _ = entity.update(cx, |app, cx| app.run_command(&id, window, cx));
        })
        .on_dismiss(move |window, cx| {
            let _ = dismiss.update(cx, |app, cx| app.close_command_palette(window, cx));
        })
    }

    pub(super) fn render_mobile_palette(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let app = cx.entity().downgrade();
        let submit = app.clone();
        let query = self.palette_query.to_lowercase();
        let matching = |label: &str| query.split_whitespace().all(|word| label.contains(word));
        let has_matches = self.palette_labels.iter().any(|label| matching(label));
        let input = SearchBar::new("app-search")
            .aria_label("Search app")
            .placeholder("Products, pages, and actions")
            .value(self.palette_query.clone())
            .on_change(move |query, _, cx| {
                let _ = app.update(cx, |app, cx| {
                    app.palette_query = query.to_owned();
                    cx.notify();
                });
            })
            .on_submit(move |query, window, cx| {
                let query = query.to_lowercase();
                let _ =
                    submit.update(cx, |app, cx| {
                        if let Some(index) = app.palette_labels.iter().position(|label| {
                            query.split_whitespace().all(|word| label.contains(word))
                        }) {
                            let id = app.palette_entries[index].0.clone();
                            app.run_command(&id, window, cx);
                        }
                    });
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().font_weight(FontWeight::BOLD).child("Search app"))
                    .child(Button::new("app-search-done", "Done").on_click_event(
                        cx.listener(|app, _, window, cx| app.close_command_palette(window, cx)),
                    )),
            )
            .child(
                div()
                    .id("app-search-input")
                    .debug_selector(|| "app-search-input".into())
                    .child(with_software_keyboard_search(input)),
            )
            .child(
                div()
                    .id("app-search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when(!has_matches, |el| {
                        el.child(format!("No matches for ‘{}’.", self.palette_query.trim()))
                            .child(
                                Button::new("app-search-clear", "Clear search").on_click_event(
                                    cx.listener(|app, _, _, cx| {
                                        app.palette_query.clear();
                                        cx.notify();
                                    }),
                                ),
                            )
                    })
                    .children(["Pages", "Actions", "Products"].into_iter().filter_map(
                        |category| {
                            let rows: Vec<_> = self
                                .palette_entries
                                .iter()
                                .zip(&self.palette_labels)
                                .filter(|((_, _, group), label)| {
                                    *group == category && matching(label)
                                })
                                .take(24)
                                .map(|((id, label, _), _)| {
                                    let id = id.clone();
                                    Self::plot_control_action(
                                        format!("app-search-result-{id}"),
                                        Button::new(id.clone(), label.clone()).full_width(true),
                                        label.clone(),
                                        cx,
                                        move |app, window, cx| app.run_command(&id, window, cx),
                                    )
                                })
                                .collect();
                            (!rows.is_empty()).then(|| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(category)
                                            .role(Role::Heading)
                                            .aria_level(2)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.text_secondary)
                                            .child(category),
                                    )
                                    .children(rows)
                            })
                        },
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::super::spinorama_app::SpinoramaApp;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    async fn phone_opens_app_search_from_the_root_menu(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = super::Page::Browse;
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut phone = VisualTestContext::from_window(window.into(), cx);
        phone.run_until_parked();
        for id in ["open-root-menu", "search-app", "app-search-input"] {
            let center = phone.debug_bounds(id).expect(id).center();
            phone.simulate_click(center, Modifiers::default());
            phone.run_until_parked();
        }
        phone.simulate_input("A Pair");
        phone.run_until_parked();
        assert!(
            phone
                .debug_bounds("app-search-result-speaker:A Pair")
                .is_some()
        );
        phone.simulate_keystrokes("enter");
        phone.run_until_parked();
        window
            .update(&mut phone, |app, _, _| {
                assert!(!app.palette_open);
                assert_eq!(app.selected_speaker.as_deref(), Some("A Pair"));
            })
            .unwrap();
    }

    #[gpui::test]
    async fn palette_finds_and_opens_a_speaker(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = crate::types::LoadState::Loaded;
            app.page = super::super::navigation::Page::Explore;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let at = cx
            .debug_bounds("command-palette-open")
            .expect("palette button")
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let open = window
            .update(&mut cx, |app, _, _| app.palette_open)
            .unwrap();
        assert!(open, "palette open");
        cx.simulate_keystrokes("p a i r");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let (open, selected) = window
            .update(&mut cx, |app, _, _| {
                (app.palette_open, app.selected_speaker.clone())
            })
            .unwrap();
        assert!(!open, "palette closed after select");
        assert_eq!(selected.as_deref(), Some("A Pair"));
    }
}
