//! Wishlist and Owned products stored on this device.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant};

use super::navigation::product_result_row;
use super::spinorama_app::SpinoramaApp;
use crate::catalog::Metric;
use crate::preferences::CollectionEntry;

#[derive(Default)]
pub(super) struct CollectionUi {
    filter: Option<bool>,
    picker: Option<(&'static str, String)>,
    removed: Option<CollectionEntry>,
    status: Option<String>,
}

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

    fn save_collection_product(&mut self, product: CollectionEntry, cx: &mut Context<Self>) {
        let prior_removal = self
            .collection_ui
            .removed
            .as_ref()
            .is_some_and(|entry| entry.kind == product.kind && entry.name == product.name);
        let result = self.local_state.update(|preferences| {
            if let Some(entry) = preferences
                .collection
                .iter_mut()
                .find(|entry| entry.kind == product.kind && entry.name == product.name)
            {
                entry.owned = product.owned;
            } else {
                preferences.collection.push(product);
            }
            Ok(())
        });
        if result.is_ok() {
            self.collection_ui.picker = None;
            if prior_removal {
                self.collection_ui.removed = None;
            }
        }
        self.collection_ui.status = result.err();
        cx.notify();
    }

    fn remove_collection_product(&mut self, kind: &str, name: &str, cx: &mut Context<Self>) {
        let mut removed = None;
        let result = self.local_state.update(|preferences| {
            if let Some(index) = preferences
                .collection
                .iter()
                .position(|entry| entry.kind == kind && entry.name == name)
            {
                removed = Some(preferences.collection.remove(index));
            }
            Ok(())
        });
        if result.is_ok() {
            self.collection_ui.picker = None;
            self.collection_ui.removed = removed;
        }
        self.collection_ui.status = result.err();
        cx.notify();
    }

    fn restore_collection_product(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.collection_ui.removed.clone() else {
            return;
        };
        let result = self.local_state.update(|preferences| {
            if !preferences
                .collection
                .iter()
                .any(|product| product.kind == entry.kind && product.name == entry.name)
            {
                preferences.collection.push(entry);
            }
            Ok(())
        });
        if result.is_ok() {
            self.collection_ui.removed = None;
        }
        self.collection_ui.status = result.err();
        cx.notify();
    }

    fn collection_notice(&self, product: Option<(&str, &str)>, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let removed = self.collection_ui.removed.as_ref().filter(|entry| {
            product.is_none_or(|(kind, name)| entry.kind == kind && entry.name == name)
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when_some(self.collection_ui.status.clone(), |el, status| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(status),
                )
            })
            .when_some(removed, |el, entry| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(format!("Removed {}", entry.name))
                        .child(Self::plot_control_action(
                            "collection-undo",
                            Button::new("collection-undo-button", "Undo"),
                            "Undo removal",
                            cx,
                            |app, _, cx| app.restore_collection_product(cx),
                        )),
                )
            })
    }

    pub(super) fn render_collection_buttons(
        &self,
        kind: &'static str,
        name: String,
        price: Option<f64>,
        cx: &mut Context<Self>,
    ) -> Div {
        let saved = self.collection_state(kind, &name);
        let label = match saved {
            Some(true) => "Owned",
            Some(false) => "Wishlist",
            None => "Save product",
        };
        let open = self
            .collection_ui
            .picker
            .as_ref()
            .is_some_and(|(category, product)| *category == kind && product == &name);
        let product = name.clone();
        let notice = self.collection_notice(Some((kind, &name)), cx);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::plot_control_action(
                "collection-save",
                Button::new("collection-save-button", label).selected(saved.is_some()),
                "Choose a collection",
                cx,
                move |app, _, cx| {
                    app.collection_ui.status = None;
                    app.collection_ui.picker = (!open).then(|| (kind, product.clone()));
                    cx.notify();
                },
            ))
            .when(open, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(
                            [
                                ("collection-wishlist", "Wishlist", false),
                                ("collection-own", "Owned", true),
                            ]
                            .map(|(id, label, owned)| {
                                let entry = CollectionEntry {
                                    kind: kind.into(),
                                    name: name.clone(),
                                    owned,
                                    price_at_add: price,
                                };
                                Self::plot_control_action(
                                    id,
                                    Button::new(id, label).selected(saved == Some(owned)),
                                    label,
                                    cx,
                                    move |app, _, cx| {
                                        app.save_collection_product(entry.clone(), cx)
                                    },
                                )
                            }),
                        )
                        .when(saved.is_some(), |el| {
                            el.child(
                                Button::new("collection-remove", "Remove")
                                    .variant(ButtonVariant::Destructive)
                                    .on_click_event(cx.listener(move |app, _, _, cx| {
                                        app.remove_collection_product(kind, &name, cx);
                                    })),
                            )
                        }),
                )
            })
            .child(notice)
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

    /// Saved section: collected products with price movement.
    pub(super) fn render_collection_section(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let entries = self.local_state.values().collection.clone();
        let filter = self.collection_ui.filter;
        let mut section = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        ("collection-all", "All", None),
                        ("collection-wanted", "Wishlist", Some(false)),
                        ("collection-owned", "Owned", Some(true)),
                    ]
                    .map(|(id, label, value)| {
                        Self::plot_control(
                            id,
                            Button::new(id, label).selected(filter == value),
                            label,
                            cx,
                            move |app| app.collection_ui.filter = value,
                        )
                    }),
                ),
            )
            .child(self.collection_notice(None, cx));
        if !entries
            .iter()
            .any(|entry| filter.is_none_or(|owned| entry.owned == owned))
        {
            return section
                .child("Save a product to your Wishlist or mark it as Owned from its summary.")
                .child(
                    Button::new("collection-browse", "Browse products").on_click_event(
                        cx.listener(|app, _, _, cx| {
                            app.page = super::navigation::Page::Browse;
                            cx.notify();
                        }),
                    ),
                );
        }
        for (index, entry) in entries
            .into_iter()
            .enumerate()
            .filter(|(_, entry)| filter.is_none_or(|owned| entry.owned == owned))
        {
            let current = self.collection_price(&entry);
            let price = |value: Option<f64>| {
                value.map_or_else(|| "Unavailable".into(), |value| format!("USD {value:.0}"))
            };
            let pricing = format!(
                "Catalog price when added {} · Latest catalog price {}",
                price(entry.price_at_add),
                price(current)
            );
            let kind = entry.kind.clone();
            let name = entry.name.clone();
            let collection = if entry.owned { "Owned" } else { "Wishlist" };
            let app = cx.entity().downgrade();
            section = section.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(product_result_row(
                        "collection-entry",
                        index,
                        entry.name.clone(),
                        collection.into(),
                        cx,
                        move |_, cx| {
                            let _ = app.update(cx, |app, cx| {
                                if kind == "speaker" {
                                    app.open_catalog_speaker(&name, cx);
                                } else {
                                    app.open_headphone(name.clone(), cx);
                                }
                            });
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .text_color(theme.text_secondary)
                                    .child(pricing),
                            )
                            .child(
                                Button::new(("collection-remove-saved", index), "Remove")
                                    .aria_label(format!("Remove {}", entry.name))
                                    .on_click_event(cx.listener(move |app, _, _, cx| {
                                        app.remove_collection_product(&entry.kind, &entry.name, cx);
                                    })),
                            ),
                    ),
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
    async fn owning_a_speaker_persists_and_lists_in_saved(cx: &mut TestAppContext) {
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
        let details = cx.debug_bounds("open-speaker-info").unwrap().center();
        cx.simulate_click(details, Modifiers::default());
        cx.run_until_parked();
        let save = cx.debug_bounds("collection-save").unwrap().center();
        cx.simulate_click(save, Modifiers::default());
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
                app.page = Page::Saved;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("collection-entry-0").is_some());
    }
}
