//! Ctrl/Cmd+K command palette over the toolkit `CommandPalette`:
//! jump to any page or product by typing, like the website's
//! global search but for the whole app.

use gpui::{Context, SharedString, Window};
use gpui_ui_kit::{CommandItem, CommandPalette};

use super::navigation::Page;
use super::spinorama_app::SpinoramaApp;
use crate::eq::EqKind;
use crate::strings::Text;

impl SpinoramaApp {
    pub(super) fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = !self.palette_open;
        if self.palette_open {
            self.palette_query.clear();
            self.palette_selected = 0;
            self.build_palette_entries();
            window.focus(&self.palette_focus, cx);
        }
        cx.notify();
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
                    .map(|name| (format!("speaker:{name}"), name.to_owned(), "Speakers")),
            );
        }
        if let Some(catalog) = &self.headphones.catalog {
            entries.extend(
                catalog
                    .0
                    .keys()
                    .map(|name| (format!("headphone:{name}"), name.clone(), "Headphones")),
            );
        }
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
        if let Some(name) = id.strip_prefix("speaker:") {
            self.open_catalog_speaker(name, cx);
        } else if let Some(name) = id.strip_prefix("headphone:") {
            self.open_headphone(name.to_owned(), cx);
        } else {
            match id {
                "page:browse" => self.page = Page::Browse,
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
                "page:settings" => self.page = Page::Settings,
                "page:explore" => self.page = Page::Explore,
                "action:import" => self.import_measurement(cx),
                _ => {}
            }
        }
        let _ = window;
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
        .placeholder(self.tr(Text::SearchSpeakers))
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
        .on_dismiss(move |_window, cx| {
            let _ = dismiss.update(cx, |app, cx| {
                app.palette_open = false;
                cx.notify();
            });
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::spinorama_app::SpinoramaApp;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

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
