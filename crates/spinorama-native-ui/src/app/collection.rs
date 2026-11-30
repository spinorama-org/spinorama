//! Owned / wishlist collection with price watch, persisted in
//! preferences. Entries render toggle buttons on product pages
//! and a section on the Explore page with price changes since the
//! product was added.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant};

use super::spinorama_app::SpinoramaApp;
use crate::catalog::Metric;

impl SpinoramaApp {
    /// `Some(owned)` when the product is in the collection.
    pub(super) fn collection_state(&self, kind: &str, name: &str) -> Option<bool> {
        self.local_state
            .values()
            .collection
            .iter()
            .find(|entry| entry.kind == kind && entry.name == name)
            .map(|entry| entry.owned)
    }

    fn toggle_collection(
        &mut self,
        kind: &'static str,
        name: String,
        owned: bool,
        price: Option<f64>,
        cx: &mut Context<Self>,
    ) {
        let _ = self.local_state.update(|preferences| {
            let existing = preferences
                .collection
                .iter()
                .position(|entry| entry.kind == kind && entry.name == name);
            match existing {
                Some(index) if preferences.collection[index].owned == owned => {
                    preferences.collection.remove(index);
                }
                Some(index) => preferences.collection[index].owned = owned,
                None => preferences
                    .collection
                    .push(crate::preferences::CollectionEntry {
                        kind: kind.to_owned(),
                        name,
                        owned,
                        price_at_add: price,
                    }),
            }
            Ok(())
        });
        cx.notify();
    }

    /// Own / Wishlist toggle pair for a product page.
    pub(super) fn render_collection_buttons(
        &self,
        kind: &'static str,
        name: String,
        price: Option<f64>,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = self.collection_state(kind, &name);
        let toggle =
            |id: &'static str, label: &'static str, owned: bool, cx: &mut Context<Self>| {
                let name = name.clone();
                div()
                    .id(gpui::ElementId::Name(format!("{id}-area").into()))
                    .debug_selector(move || id.into())
                    .child(
                        Button::new(format!("{id}-button"), label)
                            .variant(ButtonVariant::Secondary)
                            .selected(state == Some(owned))
                            .on_click_event(cx.listener(move |app, _, _, cx| {
                                app.toggle_collection(kind, name.clone(), owned, price, cx);
                            })),
                    )
            };
        div()
            .flex()
            .gap_2()
            .child(toggle("collection-own", "Own it", true, cx))
            .child(toggle("collection-wishlist", "Wishlist", false, cx))
    }

    fn collection_price(&self, entry: &crate::preferences::CollectionEntry) -> Option<f64> {
        match entry.kind.as_str() {
            "speaker" => self
                .catalog
                .as_ref()
                .and_then(|catalog| {
                    catalog
                        .summaries()
                        .find(|summary| summary.name == entry.name)
                })
                .and_then(|summary| summary.value(Metric::Price)),
            _ => self
                .headphones
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.0.get(&entry.name))
                .and_then(|headphone| headphone.price()),
        }
    }

    /// Explore section: collected products with price movement.
    pub(super) fn render_collection_section(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let entries = self.local_state.values().collection.clone();
        let mut section = div().flex().flex_col().gap_2().child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_secondary)
                .child(self.tr(crate::strings::Text::MyCollection)),
        );
        if entries.is_empty() {
            return section.child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child("Mark products as owned or wishlisted on their pages."),
            );
        }
        for (index, entry) in entries.into_iter().enumerate() {
            let current = self.collection_price(&entry);
            let delta = match (entry.price_at_add, current) {
                (Some(was), Some(now)) if was > 0.0 && (now - was).abs() > 0.5 => {
                    format!(" · ${was:.0} → ${now:.0}")
                }
                (None, Some(now)) => format!(" · ${now:.0}"),
                (Some(was), _) => format!(" · added at ${was:.0}"),
                _ => String::new(),
            };
            let kind = entry.kind.clone();
            let name = entry.name.clone();
            let label = format!(
                "{} · {}{}",
                entry.name,
                if entry.owned { "Owned" } else { "Wishlist" },
                delta
            );
            section = section.child(
                div()
                    .id(gpui::ElementId::NamedInteger(
                        "collection-entry".into(),
                        index as u64,
                    ))
                    .debug_selector(move || format!("collection-entry-{index}"))
                    .role(gpui::Role::Button)
                    .aria_label(format!("Open {}", entry.name))
                    .tab_index(0)
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .hover(|el| el.bg(theme.surface_hover))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if kind == "speaker" {
                            app.open_catalog_speaker(&name, cx);
                        } else {
                            app.open_headphone(name.clone(), cx);
                        }
                    }))
                    .child(label),
            );
        }
        section
    }
}

#[cfg(test)]
mod tests {
    use super::super::navigation::Page;
    use super::super::spinorama_app::SpinoramaApp;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    async fn owning_a_speaker_persists_and_lists_in_explore(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = crate::types::LoadState::Loaded;
            app.open_catalog_speaker("A Pair", cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let at = cx
            .debug_bounds("collection-own")
            .expect("own toggle")
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let restored = LocalState::open(Some(directory.path()));
        let entries = &restored.values().collection;
        assert_eq!(entries.len(), 1);
        assert!(entries[0].owned && entries[0].name == "A Pair");
        assert_eq!(entries[0].price_at_add, Some(100.0));
        window
            .update(&mut cx, |app, _, cx| {
                app.page = Page::Explore;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("collection-entry-0").is_some());
    }
}
