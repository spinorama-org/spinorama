mod editor;

use super::SpinoramaApp;
use super::catalogs::CatalogFreshness;
use super::headphones::{HeadphoneList, HeadphoneSearch};
use super::navigation::{
    Page, SpeakerList, SpeakerListState, dismiss_text_input, product_result_row,
};
use super::text_input::{with_software_keyboard, with_software_keyboard_search};
use crate::analytics::Rank;
use crate::eq::{EqKind, EqLibrary, Preset};
use crate::headphones::Sort;
use crate::links;
use gpui::prelude::*;
use gpui::{
    App, ClipboardItem, Context, Div, FontWeight, Role, Stateful, Task, WeakEntity, Window, div,
    px, uniform_list,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonVariant, Input, SearchBar, Spinner, SpinnerSize};
use std::collections::HashMap;

enum LibraryLoad {
    Loading,
    Loaded {
        library: EqLibrary,
        freshness: CatalogFreshness,
    },
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileAction {
    Copy,
    Export,
}

impl FileAction {
    fn error_message(self) -> &'static str {
        match self {
            Self::Copy => "Could not copy the EQ file.",
            Self::Export => "Could not export the EQ file.",
        }
    }
}

impl Equalizer {
    pub(super) fn displays_restricted(
        &self,
        speaker_catalog: Option<&crate::catalog::Catalog>,
        headphone_catalog: Option<&crate::headphones::HeadphoneCatalog>,
    ) -> bool {
        let Some(product) = self.product.as_deref() else {
            return false;
        };
        match self.kind {
            EqKind::Speaker => speaker_catalog
                .and_then(|catalog| catalog.default_measurement(product))
                .is_some_and(|measurement| {
                    speaker_catalog.is_some_and(|catalog| {
                        catalog
                            .measurement_is_restricted(&measurement.speaker, &measurement.version)
                    })
                }),
            EqKind::Headphone => headphone_catalog.is_some_and(|catalog| {
                catalog.0.get(product).is_some_and(|headphone| {
                    catalog.measurement_is_restricted(product, &headphone.default_measurement)
                })
            }),
        }
    }
}

#[derive(Default)]
pub(super) struct Equalizer {
    pub(super) kind: EqKind,
    pub(super) back: Option<Page>,
    loads: HashMap<EqKind, LibraryLoad>,
    pub(super) speakers: SpeakerListState,
    pub(super) headphones: HeadphoneSearch,
    pub(super) product: Option<String>,
    preset: Option<String>,
    draft: Option<editor::Draft>,
    show_preview: bool,
    show_comparison: bool,
    pub(super) generating: bool,
    #[cfg(not(target_family = "wasm"))]
    pub(super) generation_setup: Option<super::autoeq_generate::GenerationSetup>,
    pub(super) generation_status: Option<String>,
    pub(super) generated: Vec<crate::preferences::GeneratedEq>,
    file_revision: u64,
    file_action: Option<FileAction>,
    file_status: Option<String>,
    export_open: bool,
    filter_table_open: bool,
}

impl Equalizer {
    pub(super) fn library(&self, kind: EqKind) -> Option<&EqLibrary> {
        match self.loads.get(&kind) {
            Some(LibraryLoad::Loaded { library, .. }) => Some(library),
            _ => None,
        }
    }

    fn library_loaded(&self, kind: EqKind) -> bool {
        self.library(kind).is_some()
    }

    pub(super) fn begin_catalog_refresh(&mut self) {
        for kind in [EqKind::Speaker, EqKind::Headphone] {
            if !self.library_loaded(kind) {
                self.loads.insert(kind, LibraryLoad::Loading);
            }
        }
    }

    pub(super) fn confirm_catalog_revision(&mut self) {
        for load in self.loads.values_mut() {
            if let LibraryLoad::Loaded { freshness, .. } = load {
                *freshness = CatalogFreshness::Current;
            }
        }
    }

    /// Re-applies locally generated presets on top of a freshly
    /// loaded published library.
    pub(super) fn merge_generated(&mut self, kind: EqKind) {
        let Some(LibraryLoad::Loaded { library, .. }) = self.loads.get_mut(&kind) else {
            return;
        };
        for entry in &self.generated {
            if entry.kind == kind.key() {
                library.insert_preset(&entry.product, &entry.key, entry.preset.clone());
            }
        }
    }

    pub(super) fn install_library(
        &mut self,
        kind: EqKind,
        result: Result<EqLibrary, String>,
        saved: bool,
        report_missing: bool,
    ) {
        let state = match result {
            Ok(library) => {
                if self.kind == kind
                    && self.back != Some(Page::Saved)
                    && let (Some(name), Some(key)) = (&self.product, &self.preset)
                    && library
                        .get(name)
                        .and_then(|product| product.preset(Some(key)))
                        .is_none()
                    && !self.generated.iter().any(|entry| {
                        entry.kind == kind.key() && &entry.product == name && &entry.key == key
                    })
                {
                    self.reset_preset(None);
                }
                LibraryLoad::Loaded {
                    library,
                    freshness: CatalogFreshness::from_cache(saved),
                }
            }
            Err(error) if report_missing => {
                if let Some(LibraryLoad::Loaded { freshness, .. }) = self.loads.get_mut(&kind) {
                    if !saved {
                        freshness.retain_after_failure();
                    }
                    return;
                }
                LibraryLoad::Error(error)
            }
            Err(_) => return,
        };
        self.loads.insert(kind, state);
        self.merge_generated(kind);
    }

    pub(super) fn has_preset(&self, kind: EqKind, product: &str, key: &str) -> Option<bool> {
        let Some(LibraryLoad::Loaded { library, .. }) = self.loads.get(&kind) else {
            return None;
        };
        Some(
            library
                .get(product)
                .and_then(|product| product.preset(Some(key)))
                .is_some(),
        )
    }

    pub(super) fn reset_preset(&mut self, preset: Option<String>) {
        self.draft = None;
        self.preset = preset;
        self.show_preview = false;
        self.file_revision = self.file_revision.wrapping_add(1);
        self.file_action = None;
        self.file_status = None;
        self.export_open = false;
        self.filter_table_open = false;
    }
}

impl SpinoramaApp {
    pub(super) fn store_generated_preset(
        &mut self,
        kind: EqKind,
        product: &str,
        key: &str,
        preset: Preset,
    ) -> Result<(), String> {
        self.store_generated_result(kind, product, key, preset, None)
    }

    pub(super) fn store_generated_result(
        &mut self,
        kind: EqKind,
        product: &str,
        key: &str,
        preset: Preset,
        generation: Option<crate::preferences::EqGeneration>,
    ) -> Result<(), String> {
        let entry = crate::preferences::GeneratedEq {
            kind: kind.key().to_owned(),
            product: product.to_owned(),
            key: key.to_owned(),
            preset,
            generation,
        };
        self.local_state
            .update(|preferences| {
                preferences.generated_eq.retain(|existing| {
                    !(existing.kind == entry.kind
                        && existing.product == entry.product
                        && existing.key == entry.key)
                });
                preferences.generated_eq.push(entry.clone());
                Ok(())
            })
            .map_err(|error| format!("Could not save the generated preset. {error}"))?;
        self.eq.generated.retain(|existing| {
            !(existing.kind == entry.kind
                && existing.product == entry.product
                && existing.key == entry.key)
        });
        self.eq.generated.push(entry);
        self.eq.merge_generated(kind);
        Ok(())
    }

    pub(super) fn open_eq(
        &mut self,
        kind: EqKind,
        product: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.record_history();
        self.close_analysis_select();
        self.eq.kind = kind;
        self.eq.back = Some(self.page);
        self.eq.product = product;
        self.eq.reset_preset(None);
        self.page = if self.eq.product.is_some() {
            Page::EqPreset
        } else {
            Page::EqLibrary
        };
        self.load_eq(kind, cx);
        cx.notify();
    }

    pub(super) fn open_eq_link(
        &mut self,
        kind: EqKind,
        params: &links::Params,
        cx: &mut Context<Self>,
    ) {
        match kind {
            EqKind::Speaker => self.eq.speakers.restore(params),
            EqKind::Headphone => self.eq.headphones = HeadphoneSearch::from_params(params),
        }
        self.open_eq(kind, None, cx);
    }

    pub(super) fn eq_job_status(&self) -> Option<Stateful<Div>> {
        self.eq.generation_status.clone().map(|status| {
            div()
                .id("eq-generation-status")
                .role(Role::Status)
                .flex()
                .items_center()
                .gap_2()
                .when(self.eq.generating, |el| {
                    el.child(Spinner::new().size(SpinnerSize::Sm))
                })
                .child(status)
        })
    }

    pub(super) fn render_saved_presets(&self, cx: &mut Context<Self>) -> Div {
        let values = self.local_state.values();
        let saved = values
            .saved_eq
            .iter()
            .cloned()
            .map(|preset| (preset, false));
        let generated = values.generated_eq.iter().filter_map(|entry| {
            let kind = match entry.kind.as_str() {
                "speaker" => EqKind::Speaker,
                "headphone" => EqKind::Headphone,
                _ => return None,
            };
            Some((
                crate::preferences::SavedEq {
                    kind,
                    product: entry.product.clone(),
                    key: entry.key.clone(),
                    label: entry.preset.display_name.clone(),
                },
                true,
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.eq_job_status())
            .when(
                values.saved_eq.is_empty() && values.generated_eq.is_empty(),
                |el| {
                    el.child("Save a preset from the EQ library or generate EQ from a measurement.")
                        .child(
                            Button::new("saved-open-eq-library", "Open EQ library").on_click_event(
                                cx.listener(|app, _, _, cx| app.open_eq(EqKind::Speaker, None, cx)),
                            ),
                        )
                },
            )
            .children(
                generated
                    .chain(saved)
                    .enumerate()
                    .map(|(index, (preset, local))| {
                        let source = if local {
                            "On this device"
                        } else {
                            "Catalogue reference"
                        };
                        let label = format!("{} · {} · {source}", preset.product, preset.label);
                        Button::new(("saved-preset", index), label).on_click_event(cx.listener(
                            move |app, _, _, cx| {
                                app.open_eq(preset.kind, Some(preset.product.clone()), cx);
                                app.eq.reset_preset(Some(preset.key.clone()));
                                cx.notify();
                            },
                        ))
                    }),
            )
    }

    fn toggle_saved_eq(&mut self, reference: crate::preferences::SavedEq, cx: &mut Context<Self>) {
        let result = self.local_state.update(|preferences| {
            let saved = &mut preferences.saved_eq;
            if let Some(index) = saved.iter().position(|item| {
                item.kind == reference.kind
                    && item.product == reference.product
                    && item.key == reference.key
            }) {
                saved.remove(index);
            } else {
                saved.push(reference);
            }
            Ok(())
        });
        self.eq.file_status = result.err();
        cx.notify();
    }

    pub(super) fn load_eq(&mut self, kind: EqKind, cx: &mut Context<Self>) {
        if !self.eq.library_loaded(kind) {
            self.refresh_catalog(cx);
        }
    }

    fn use_generated_eq_file(
        &mut self,
        preset: &Preset,
        action: FileAction,
        cx: &mut Context<Self>,
    ) {
        if self.eq.file_action.is_some() {
            return;
        }
        let contents = match preset.equalizer_apo() {
            Ok(contents) => contents,
            Err(error) => {
                self.eq.file_status = Some(error);
                cx.notify();
                return;
            }
        };
        if action == FileAction::Copy {
            cx.write_to_clipboard(ClipboardItem::new_string(contents));
            self.eq.file_status = Some("Generated EQ file copied.".into());
            cx.notify();
            return;
        }
        self.eq.file_revision = self.eq.file_revision.wrapping_add(1);
        let revision = self.eq.file_revision;
        self.eq.file_action = Some(action);
        self.eq.file_status = None;
        let export = crate::eq_export::export_text(
            cx,
            "spinorama-generated-eq.txt".into(),
            contents,
            "Generated EQ file saved.",
        );
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let result = export.await;
            let _ = app.update(cx, |app, cx| {
                if app.eq.file_revision == revision {
                    app.eq.file_action = None;
                    app.eq.file_status = match result {
                        Ok(message) => message.map(str::to_owned),
                        Err(error) => Some(format!("{} {error}", action.error_message())),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn use_eq_file(&mut self, url: String, action: FileAction, cx: &mut Context<Self>) {
        if self.eq.file_action.is_some() {
            return;
        }
        self.eq.file_revision = self.eq.file_revision.wrapping_add(1);
        let revision = self.eq.file_revision;
        self.eq.file_action = Some(action);
        self.eq.file_status = None;
        let assets = self.public_assets();
        let download_url = url.clone();
        let task = self.data_task(async move { assets.preset(download_url).await }, cx);
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let result = match task.await {
                Ok(file) => {
                    let Ok(Some(use_file)) = app.update(cx, |app, cx| {
                        if app.eq.file_revision != revision {
                            return None;
                        }
                        if app.page != Page::EqPreset {
                            app.eq.file_action = None;
                            return None;
                        }
                        Some(match action {
                            FileAction::Copy => {
                                cx.write_to_clipboard(ClipboardItem::new_string(file.value));
                                Task::ready(Ok(Some(if file.saved {
                                    "Saved EQ file copied."
                                } else {
                                    "EQ file copied."
                                })))
                            }
                            FileAction::Export => crate::eq_export::start(cx, &url, file.value),
                        })
                    }) else {
                        return;
                    };
                    use_file.await
                }
                Err(error) => Err(error),
            };
            let _ = app.update(cx, |app, cx| {
                if app.eq.file_revision != revision {
                    return;
                }
                app.eq.file_action = None;
                if app.page != Page::EqPreset {
                    return;
                }
                app.eq.file_status = match result {
                    Ok(message) => message.map(str::to_owned),
                    Err(error) => Some(format!("{} {error}", action.error_message())),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_eq(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let load = self.eq.loads.get(&self.eq.kind);
        let freshness = match load {
            Some(LibraryLoad::Loaded { freshness, .. }) => Some(*freshness),
            _ => None,
        };
        let mut local_presets = EqLibrary::default();
        let local_selection = self.page == Page::EqPreset
            && self.eq.generated.iter().any(|entry| {
                entry.kind == self.eq.kind.key()
                    && self.eq.product.as_ref() == Some(&entry.product)
                    && self.eq.preset.as_ref().is_none_or(|key| key == &entry.key)
            });
        if local_selection && !self.eq.library_loaded(self.eq.kind) {
            for entry in self
                .eq
                .generated
                .iter()
                .filter(|entry| entry.kind == self.eq.kind.key())
            {
                local_presets.insert_preset(&entry.product, &entry.key, entry.preset.clone());
            }
        }
        let body = if self.page == Page::EqPreset
            && let Some(draft) = &self.eq.draft
        {
            self.render_eq_editor(draft, cx)
        } else {
            match load {
                Some(LibraryLoad::Loaded { library, .. }) => match self.page {
                    Page::EqPreset => self.render_eq_preset(library, cx),
                    _ => self.render_eq_library(library, cx),
                },
                _ if local_selection => self.render_eq_preset(&local_presets, cx),
                Some(LibraryLoad::Error(error)) => div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(self.tr(crate::strings::Text::CouldNotLoadEqCatalog))
                    .child(div().text_color(theme.text_secondary).child(error.clone()))
                    .when(self.online_requests, |el| {
                        el.child(Self::catalog_refresh_button("eq-retry", "Retry", cx))
                    }),
                _ => div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Spinner::new().size(SpinnerSize::Sm))
                    .child(self.tr(crate::strings::Text::LoadingPublishedPresets)),
            }
        };
        let library_picker = (self.page == Page::EqLibrary).then(|| {
            div().flex().flex_wrap().gap_2().children(
                [
                    (EqKind::Speaker, "eq-library-speakers", "Speakers"),
                    (EqKind::Headphone, "eq-library-headphones", "Headphones"),
                ]
                .map(|(kind, id, label)| {
                    let active = self.eq.kind == kind;
                    Self::plot_control_action(
                        id,
                        Button::new(id, label).selected(active).variant(if active {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        }),
                        label,
                        cx,
                        move |app, window, cx| {
                            if app.eq.kind != kind {
                                super::navigation::dismiss_text_input(window, cx);
                                app.close_analysis_select();
                                app.eq.kind = kind;
                                app.eq.reset_preset(None);
                                app.load_eq(kind, cx);
                                cx.notify();
                            }
                        },
                    )
                }),
            )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("eq-body")
                    .flex_1()
                    .min_h_0()
                    .when(self.page == Page::EqPreset, |el| el.overflow_y_scroll())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p(px(design.spacing.card_padding))
                    .children(library_picker)
                    .children(self.eq_job_status())
                    .when_some(freshness, |el, freshness| {
                        el.children(self.catalog_notice(freshness, "EQ presets", cx))
                    })
                    .child(body),
            )
    }

    fn eq_names<'a>(&'a self, library: &'a EqLibrary) -> Result<Vec<&'a str>, String> {
        let missing_catalog = || "The catalog is needed to apply these filters or sort.".to_owned();
        match self.eq.kind {
            EqKind::Speaker => {
                let state = &self.eq.speakers;
                if let Some(catalog) = &self.catalog {
                    return state
                        .search
                        .search_scope(catalog, &state.query, |name| library.includes(name))
                        .map(|rows| rows.into_iter().map(|row| row.name).collect());
                }
                if state.search.active_filters() > 0 || matches!(state.search.sort, Rank::Metric(_))
                {
                    return Err(missing_catalog());
                }
                Ok(library.search_names(
                    &state.query,
                    state.search.sort.uses_relevance(&state.query),
                    state.search.reverse,
                ))
            }
            EqKind::Headphone => {
                let search = &self.eq.headphones;
                if let Some(catalog) = &self.headphones.catalog {
                    return search
                        .rows_scope(catalog, |name| library.includes(name))
                        .map(|rows| rows.into_iter().map(|(name, _)| name).collect())
                        .map_err(str::to_owned);
                }
                if search.active_filters() > 0
                    || !matches!(search.filters.sort, Sort::Brand | Sort::Recent)
                {
                    return Err(missing_catalog());
                }
                Ok(library.search_names(
                    &search.words,
                    search.filters.sort.uses_relevance(&search.words),
                    search.filters.reverse,
                ))
            }
        }
    }

    fn render_eq_library(&self, library: &EqLibrary, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let app = cx.entity().downgrade();
        let search = app.clone();
        let kind = self.eq.kind;
        let (query, scroll, active_filters, filter_page, have_catalog, url) = match kind {
            EqKind::Speaker => {
                let state = &self.eq.speakers;
                (
                    &state.query,
                    state.scroll.clone(),
                    state.search.active_filters(),
                    Page::SpeakerFilters(SpeakerList::Equalizer),
                    self.catalog.is_some(),
                    links::speaker_search_url(kind.path(), &state.search, &state.query),
                )
            }
            EqKind::Headphone => {
                let state = &self.eq.headphones;
                (
                    &state.words,
                    state.scroll.clone(),
                    state.active_filters(),
                    Page::HeadphoneFilters(HeadphoneList::Equalizer),
                    self.headphones.catalog.is_some(),
                    state.share_url(HeadphoneList::Equalizer),
                )
            }
        };
        let results = self.eq_names(library);
        let reset = !have_catalog && results.is_err();
        let url = url.filter(|_| results.is_ok());
        let status = match &results {
            Ok(names) if names.is_empty() => "No products with EQ match your search.".to_owned(),
            Ok(names) => format!("{} with EQ presets", names.len()),
            Err(error) => error.clone(),
        };
        let products: Vec<_> = results
            .unwrap_or_default()
            .into_iter()
            .filter_map(|name| {
                let product = library.get(name)?;
                let (key, default) = product.preset(None)?;
                let count = product.presets().count();
                let source = if self.eq.generated.iter().any(|entry| {
                    entry.kind == kind.key() && entry.product == name && entry.key == key
                }) {
                    "On this device"
                } else {
                    "Published"
                };
                let presets = if count == 1 { "preset" } else { "presets" };
                let details = format!("{} · {count} {presets} · {source}", default.display_name);
                Some((name.to_owned(), details))
            })
            .collect();
        let count = products.len();
        let filters = if active_filters == 0 {
            "Filters and sort".into()
        } else {
            format!("Filters ({active_filters})")
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(with_software_keyboard_search(
                SearchBar::new("eq-search")
                    .value(query.clone())
                    .aria_label(self.tr(crate::strings::Text::SearchEqPresets))
                    .placeholder("Search by brand or model")
                    .on_change(move |value, _, cx| {
                        let _ = search.update(cx, |app, cx| {
                            match kind {
                                EqKind::Speaker => {
                                    app.eq.speakers.query = value.into();
                                    app.eq.speakers.reset_scroll();
                                }
                                EqKind::Headphone => {
                                    app.eq.headphones.words = value.into();
                                    app.eq.headphones.reset_scroll();
                                }
                            }
                            cx.notify();
                        });
                    }),
            ))
            .when(have_catalog, |el| {
                el.child(div().flex().child(Self::plot_control_action(
                    "eq-filters",
                    Button::new("eq-filters", filters.clone()),
                    filters,
                    cx,
                    move |app, window, cx| {
                        dismiss_text_input(window, cx);
                        app.close_analysis_select();
                        if let Page::HeadphoneFilters(list) = filter_page {
                            app.open_headphone_filters(list);
                        } else {
                            app.page = filter_page;
                        }
                    },
                )))
            })
            .when(reset, |el| {
                el.child(div().flex().child(Self::plot_control_action(
                    "eq-reset-list",
                    Button::new(
                        "eq-reset-list",
                        self.tr(crate::strings::Text::ResetFiltersAndSort),
                    ),
                    "Reset filters and sort",
                    cx,
                    move |app, _, _| match kind {
                        EqKind::Speaker => {
                            app.eq.speakers.search = Default::default();
                            app.eq.speakers.range_index = 0;
                            app.eq.speakers.reset_scroll();
                        }
                        EqKind::Headphone => {
                            app.eq.headphones.reset_filters_and_sort();
                        }
                    },
                )))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("eq-result-count")
                            .role(Role::Group)
                            .aria_label(status.clone())
                            .flex_1()
                            .text_color(theme.text_secondary)
                            .child(status),
                    )
                    .when_some(url, |el, url| {
                        el.child(self.website_link_button(
                            "eq-copy-library-link",
                            url,
                            |action| {
                                Button::new("eq-copy-library-link", action.label())
                                    .variant(ButtonVariant::Secondary)
                            },
                            cx,
                        ))
                    }),
            )
            .when(count > 0, |el| {
                el.child(
                    uniform_list("eq-products", count, move |range, _, cx| {
                        range
                            .map(|index| {
                                let (name, details) = products[index].clone();
                                let product = name.clone();
                                let app = app.clone();
                                let open = move |window: &mut Window, cx: &mut App| {
                                    dismiss_text_input(window, cx);
                                    let _ = app.update(cx, |app, cx| {
                                        app.eq.product = Some(product.clone());
                                        app.eq.back = Some(Page::EqLibrary);
                                        app.eq.reset_preset(None);
                                        app.page = Page::EqPreset;
                                        cx.notify();
                                    });
                                };
                                product_result_row("eq-product", index, name, details, cx, open)
                            })
                            .collect::<Vec<_>>()
                    })
                    .track_scroll(&scroll)
                    .flex_1()
                    .min_h_0(),
                )
            })
    }

    fn render_eq_preset(&self, library: &EqLibrary, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let Some(name) = &self.eq.product else {
            return div();
        };
        let body = div().flex().flex_col().gap_3().child(
            div()
                .id("eq-product-title")
                .role(Role::Heading)
                .aria_label(name.clone())
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(name.clone()),
        );
        let Some(product) = library.get(name) else {
            return body.child(self.tr(crate::strings::Text::NoPublishedEqPresets));
        };
        let Some((key, preset)) = product.preset(self.eq.preset.as_deref()) else {
            return body.child(self.tr(crate::strings::Text::NoPublishedEqPresets));
        };
        let body = if self.eq.kind == EqKind::Speaker {
            let product = name.clone();
            let original = preset.clone();
            body.child(
                Button::new("tune-preset", "Tune a copy").on_click_event(cx.listener(
                    move |app, _, _, cx| {
                        app.start_eq_editor(product.clone(), Some(original.clone()), cx);
                    },
                )),
            )
        } else {
            body
        };
        let preview = self.eq.kind == EqKind::Speaker && key == "autoeq";
        let local_preset = self.eq.generated.iter().find(|entry| {
            entry.kind == self.eq.kind.key() && entry.product == *name && entry.key == key
        });
        let generated = local_preset.is_some();
        let generation = local_preset.and_then(|entry| entry.generation.as_ref());
        let preamp = format!("Preamp {:+.2} dB", preset.preamp_gain);
        let app = cx.entity().downgrade();
        let count = product.presets().count();
        let labels_width: f32 = product
            .presets()
            .map(|(_, preset)| {
                crate::render::legend::label_width(
                    &preset.display_name,
                    14.0,
                    FontWeight::MEDIUM,
                    cx,
                ) + 32.0
            })
            .sum();
        let inline = count <= 3 && labels_width <= self.content_width;
        let description = match preset.display_name.as_str() {
            "AutomaticEQ (IIR)" if self.eq.kind == EqKind::Speaker => {
                Some("Optimizes the preference score for far-field listening.")
            }
            "AutomaticEQ LW (IIR)" => {
                Some("Flattens the listening window for near-field listening.")
            }
            "Graphic EQ 15 bands" => Some("Use with a 15-band graphic equalizer."),
            "Graphic EQ 31 bands" => Some("Use with a 31-band graphic equalizer."),
            "flipflop@ASR (IIR)" => Some("Designed by Audio Science Review contributor flipflop."),
            "maiky76@ASR LW (IIR)" => Some(
                "Designed by maiky76 to flatten the listening window for near-field listening.",
            ),
            "maiky76@ASR (IIR)" => Some(
                "Designed by maiky76 to optimize the preference score for far-field listening.",
            ),
            _ => None,
        };
        body.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .when(count == 1, |el| {
                    el.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(preset.display_name.clone()),
                    )
                })
                .when(count > 1 && !inline, |el| {
                    el.child(
                        self.choose(
                            "eq-preset-choice",
                            None,
                            key.to_owned(),
                            product
                                .presets()
                                .map(|(id, preset)| (id.to_owned(), preset.display_name.clone()))
                                .collect(),
                            cx,
                            |app, selected, _| app.eq.reset_preset(Some(selected)),
                        )
                        .aria_label("EQ preset")
                        .width(self.content_width.min(360.0)),
                    )
                })
                .when(count > 1 && inline, |el| {
                    el.child(
                        gpui_ui_kit::ButtonSet::new("eq-preset-set")
                            .size(gpui_ui_kit::ButtonSetSize::Sm)
                            .options(
                                product
                                    .presets()
                                    .map(|(id, preset)| {
                                        gpui_ui_kit::ButtonSetOption::new(
                                            id.to_owned(),
                                            preset.display_name.clone(),
                                        )
                                    })
                                    .collect(),
                            )
                            .selected(key.to_owned())
                            .option_wrapper(|index, button| {
                                button
                                    .debug_selector(move || format!("eq-preset-{index}"))
                                    .into_any_element()
                            })
                            .on_change(move |id, _, cx| {
                                let _ = app.update(cx, |app, cx| {
                                    app.eq.reset_preset(Some(id.to_string()));
                                    cx.notify();
                                });
                            }),
                    )
                }),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.text_secondary)
                .child(if generated {
                    "Generated on this device"
                } else {
                    "Published preset"
                })
                .children(description.map(|description| div().child(description)))
                .when_some(generation, |el, result| {
                    el.child(div().child(result.source.clone()))
                        .children(
                            result
                                .target
                                .as_ref()
                                .map(|target| div().child(target.clone())),
                        )
                        .child(div().child(format!("{} · {}", result.objective, result.algorithm)))
                        .child(
                            div()
                                .id("eq-generation-score")
                                .debug_selector(|| "eq-generation-score".into())
                                .child(format!(
                                    "{} · Before {:.2} · After {:.2}",
                                    result.metric, result.before, result.after
                                )),
                        )
                }),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("eq-all-products", "All products").on_click_event(cx.listener(
                        |app, _, _, cx| {
                            app.page = Page::EqLibrary;
                            app.eq.product = None;
                            app.eq.reset_preset(None);
                            cx.notify();
                        },
                    )),
                )
                .when(generated || preset.file_url(self.eq.kind).is_some(), |el| {
                    el.child(Self::plot_control_action(
                        "eq-export-panel",
                        Button::new(
                            "eq-export-panel",
                            if self.eq.export_open {
                                "Hide export options"
                            } else {
                                "Export EQ"
                            },
                        )
                        .variant(ButtonVariant::Primary)
                        .expanded(self.eq.export_open),
                        "Export equalizer preset",
                        cx,
                        |app, _, cx| {
                            app.eq.export_open = !app.eq.export_open;
                            cx.notify();
                        },
                    ))
                }),
        )
        .when(self.eq.export_open, |el| {
            el.child(
                div()
                    .text_sm()
                    .child(format!("{name} · {} · {preamp}", preset.display_name)),
            )
        })
        .when_some(
            preset
                .file_url(self.eq.kind)
                .filter(|_| self.eq.export_open),
            |el, url| {
                let reference = crate::preferences::SavedEq {
                    kind: self.eq.kind,
                    product: name.clone(),
                    key: key.to_owned(),
                    label: preset.display_name.clone(),
                };
                let saved = self.local_state.values().saved_eq.iter().any(|item| {
                    item.kind == reference.kind
                        && item.product == reference.product
                        && item.key == reference.key
                });
                let link = url.clone();
                let file = url.clone();
                let export = url.clone();
                let busy = self.eq.file_action.is_some();
                let copy_label = if self.eq.file_action == Some(FileAction::Copy) {
                    "Copying…"
                } else {
                    "Copy EQ file"
                };
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new(
                                "save-eq-reference",
                                if saved {
                                    "Remove from Saved"
                                } else {
                                    "Save preset"
                                },
                            )
                            .variant(ButtonVariant::Secondary)
                            .selected(saved)
                            .on_click_event(cx.listener(
                                move |app, _, _, cx| app.toggle_saved_eq(reference.clone(), cx),
                            )),
                        )
                        .child(Self::plot_control_action(
                            "eq-open-file",
                            Button::new("eq-open-file", self.tr(crate::strings::Text::OpenEqFile))
                                .variant(ButtonVariant::Secondary),
                            "Open EQ file",
                            cx,
                            move |_, _, cx| {
                                crate::links::open_website(&url, cx);
                            },
                        ))
                        .child(Self::plot_control_action(
                            "eq-copy-file",
                            Button::new("eq-copy-file", copy_label)
                                .variant(ButtonVariant::Secondary)
                                .disabled(busy),
                            copy_label,
                            cx,
                            move |app, _, cx| app.use_eq_file(file.clone(), FileAction::Copy, cx),
                        ))
                        .when(crate::eq_export::available(cx), |el| {
                            let label = if self.eq.file_action == Some(FileAction::Export) {
                                "Exporting…"
                            } else {
                                "Export EQ file"
                            };
                            el.child(Self::plot_control_action(
                                "eq-export-file",
                                Button::new("eq-export-file", label)
                                    .variant(ButtonVariant::Secondary)
                                    .disabled(busy),
                                label,
                                cx,
                                move |app, _, cx| {
                                    app.use_eq_file(export.clone(), FileAction::Export, cx)
                                },
                            ))
                        })
                        .child(Self::plot_control_action(
                            "eq-copy-link",
                            Button::new(
                                "eq-copy-link",
                                self.tr(crate::strings::Text::CopyFileLink),
                            )
                            .variant(ButtonVariant::Secondary),
                            "Copy file link",
                            cx,
                            move |app, _, cx| {
                                if app.eq.file_action == Some(FileAction::Copy) {
                                    app.eq.file_revision = app.eq.file_revision.wrapping_add(1);
                                    app.eq.file_action = None;
                                }
                                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                                app.eq.file_status = Some("File link copied.".into());
                            },
                        )),
                )
            },
        )
        .when(generated && self.eq.export_open, |el| {
            let for_clipboard = preset.clone();
            let for_export = preset.clone();
            let busy = self.eq.file_action.is_some();
            el.child(div().text_sm().child("Equalizer APO text preset"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("copy-generated-eq", "Copy EQ file")
                                .variant(ButtonVariant::Secondary)
                                .disabled(busy)
                                .on_click_event(cx.listener(move |app, _, _, cx| {
                                    app.use_generated_eq_file(&for_clipboard, FileAction::Copy, cx);
                                })),
                        )
                        .when(crate::eq_export::available(cx), |el| {
                            el.child(
                                Button::new(
                                    "export-generated-eq",
                                    if busy {
                                        "Exporting…"
                                    } else {
                                        "Export EQ file"
                                    },
                                )
                                .variant(ButtonVariant::Secondary)
                                .disabled(busy)
                                .on_click_event(cx.listener(move |app, _, _, cx| {
                                    app.use_generated_eq_file(&for_export, FileAction::Export, cx);
                                })),
                            )
                        }),
                )
        })
        .when_some(self.eq.file_status.clone(), |el, status| {
            el.child(div().text_color(theme.text_secondary).child(status))
        })
        .when_some(preset.guidance(), |el, guidance| {
            el.child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(guidance),
            )
        })
        .when(super::use_phone_display(self.content_width), |el| {
            el.child(
                Button::new(
                    "eq-filter-layout",
                    if self.eq.filter_table_open {
                        "Compact filters"
                    } else {
                        "Filter table"
                    },
                )
                .variant(ButtonVariant::Secondary)
                .on_click_event(cx.listener(|app, _, _, cx| {
                    app.eq.filter_table_open = !app.eq.filter_table_open;
                    cx.notify();
                })),
            )
        })
        .child(
            div()
                .id("eq-preamp")
                .role(Role::Group)
                .aria_label(preamp.clone())
                .text_color(theme.text_primary)
                .font_weight(FontWeight::SEMIBOLD)
                .child(preamp),
        )
        .child(self.render_eq_filter_table(preset, cx))
        .when(product.presets().count() > 1, |el| {
            el.child(
                div()
                    .id("eq-compare-toggle-area")
                    .debug_selector(|| "eq-compare-toggle".into())
                    .child(
                        Button::new(
                            "eq-compare-toggle-button",
                            if self.eq.show_comparison {
                                "Hide preset comparison"
                            } else {
                                "Compare presets"
                            },
                        )
                        .on_click_event(cx.listener(|app, _, _, cx| {
                            app.eq.show_comparison = !app.eq.show_comparison;
                            cx.notify();
                        })),
                    ),
            )
            .when(self.eq.show_comparison, |el| {
                el.child(self.render_eq_comparison(product, cx))
            })
        })
        .when_some(
            generation.and_then(|result| result.response.as_ref()),
            |el, response| {
                el.child(
                    Button::new(
                        "eq-toggle-generated-preview",
                        if self.eq.show_preview {
                            "Hide reference vs EQ"
                        } else {
                            "Show reference vs EQ"
                        },
                    )
                    .expanded(self.eq.show_preview)
                    .on_click_event(cx.listener(|app, _, _, cx| {
                        app.eq.show_preview = !app.eq.show_preview;
                        cx.notify();
                    })),
                )
                .when(self.eq.show_preview, |el| {
                    el.child(self.render_generated_response(response, cx))
                })
            },
        )
        .when(preview, |el| {
            let measurement_pair = self
                .browse_catalog()
                .and_then(|catalog| catalog.default_measurement(name))
                .and_then(|orig| self.speaker_gallery_pair(&orig.speaker, &orig.version));
            let preview_width = (self.content_width - 24.0).clamp(240.0, 760.0);
            el.child(
                Button::new(
                    "eq-toggle-preview",
                    if self.eq.show_preview {
                        "Hide reference vs EQ"
                    } else {
                        "Show reference vs EQ"
                    },
                )
                .on_click_event(cx.listener(move |app, _, _, cx| {
                    app.eq.show_preview = !app.eq.show_preview;
                    cx.notify();
                })),
            )
            .when(self.eq.show_preview, |el| {
                if let Some([orig, eq]) = measurement_pair {
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .child(super::speaker_figure::SpeakerFigure::new(
                                cx.entity(),
                                orig,
                                "CEA2034",
                                "Original",
                                (preview_width * 0.48).max(260.0),
                            ))
                            .child(super::speaker_figure::SpeakerFigure::new(
                                cx.entity(),
                                eq,
                                "CEA2034",
                                "With EQ",
                                (preview_width * 0.48).max(260.0),
                            )),
                    )
                } else {
                    el.child(
                        div()
                            .text_sm()
                            .text_color(theme.text_secondary)
                            .child("Reference vs EQ data is unavailable from the API."),
                    )
                }
            })
            .child(self.eq_diagnostics(name, cx))
        })
    }

    fn render_generated_response(
        &self,
        response: &crate::preferences::EqGenerationResponse,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        use crate::types::{
            AxisLayout, GenericTrace, GraphDef, GraphRenderer, PlotData, PlotLayout, TraceKind,
        };
        let mut traces = Vec::new();
        for (label, samples, color) in [
            ("Reference", Some(&response.reference), (31, 119, 180)),
            ("With EQ", Some(&response.corrected), (255, 127, 14)),
            ("Target", response.target.as_ref(), (44, 160, 44)),
        ] {
            if let Some(samples) = samples {
                let mut trace = GenericTrace::new(TraceKind::Scatter, label);
                trace.x = response.frequencies.clone();
                trace.y = samples.clone();
                trace.color = d3rs::color::D3Color::rgb(color.0, color.1, color.2);
                traces.push(trace);
            }
        }
        let plot = PlotData {
            traces,
            layout: PlotLayout {
                x_axis: AxisLayout {
                    title: "Frequency (Hz)".into(),
                    log: true,
                    ..Default::default()
                },
                y_axis: AxisLayout {
                    title: "Level (dB)".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        };
        let graph = GraphDef {
            measurement: "eq_generated_response",
            label: "Reference vs EQ",
            renderer: GraphRenderer::FrequencyChart,
            y_title: "Level (dB)",
            y_step: 0.0,
        };
        let options = self.plot_defaults(crate::preferences::PlotFamily::Frequency);
        let (chart_w, chart_h) = spinorama_dsp::plot_style::fit_aspect_box(
            self.content_width,
            340.0,
            spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
            160.0,
        );
        div()
            .id("eq-generated-response")
            .debug_selector(|| "eq-generated-response".into())
            .flex()
            .justify_center()
            .child(crate::render::generic::render_generic_freq_chart(
                &plot,
                &graph,
                &std::collections::HashSet::new(),
                chart_w,
                chart_h,
                &cx.theme(),
                &options,
            ))
    }

    fn eq_diagnostics(&self, name: &str, cx: &mut Context<Self>) -> Div {
        let Some(catalog) = &self.catalog else {
            return div();
        };
        let Some(measurement) = catalog.default_measurement(name) else {
            return div();
        };
        let images = catalog.plot_images(&measurement).unwrap_or_default();
        let graphs: Vec<_> = crate::types::GRAPH_CATALOG
            .iter()
            .enumerate()
            .filter(|(_, graph)| {
                (graph.measurement.starts_with("filters_") || graph.measurement == "spider")
                    && images.iter().any(|image| image == graph.measurement)
            })
            .collect();
        let pair = self.catalog_eq_pair(name, &measurement.version).is_some();
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .when(pair, |el| {
                let measurement = measurement.clone();
                el.child(Self::plot_control_action(
                    "eq-open-graph-pairs",
                    Button::new("eq-open-graph-pairs", "Graph vs EQ")
                        .variant(ButtonVariant::Secondary),
                    "Compare original and EQ measurement graphs",
                    cx,
                    move |app, _, cx| {
                        app.speaker_back = Page::EqPreset;
                        app.show_catalog_variant(measurement.clone(), None, cx);
                        app.select_product_section(
                            false,
                            super::product_workspace::Section::GraphEq,
                            cx,
                        );
                    },
                ))
            })
            .when(!graphs.is_empty(), |el| {
                el.child(
                    self.choice_picker(
                        "eq-diagnostic-graph",
                        None,
                        None,
                        graphs
                            .iter()
                            .map(|(index, graph)| (*index, graph.label.to_owned()))
                            .collect(),
                        cx,
                        move |app, index, _, cx| {
                            app.speaker_back = Page::EqPreset;
                            app.show_catalog_variant(measurement.clone(), Some(index), cx);
                        },
                    )
                    .placeholder("EQ diagnostic graphs")
                    .aria_label("EQ diagnostic graphs")
                    .width(self.content_width.min(300.0)),
                )
            })
    }

    /// Overlays every published preset's locally computed magnitude
    /// response (preamp + RBJ biquads at 48 kHz), like the website's
    /// EQ comparison modal but computed on-device.
    fn render_eq_comparison(
        &self,
        product: &crate::eq::ProductPresets,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        use crate::types::{
            AxisLayout, GenericTrace, GraphDef, GraphRenderer, PlotData, PlotLayout, TraceKind,
        };
        const COLORS: [(u8, u8, u8); 6] = [
            (31, 119, 180),
            (255, 127, 14),
            (44, 160, 44),
            (214, 39, 40),
            (148, 103, 189),
            (140, 86, 75),
        ];
        let freqs: Vec<f64> = (0..=120)
            .map(|i| 20.0 * (1000f64).powf(f64::from(i) / 120.0))
            .collect();
        let traces = product
            .presets()
            .enumerate()
            .map(|(index, (_, preset))| {
                let (r, g, b) = COLORS[index % COLORS.len()];
                let mut trace = GenericTrace::new(TraceKind::Scatter, preset.display_name.clone());
                trace.x = freqs.clone();
                trace.y = preset.response_db(&freqs, 48_000.0);
                trace.color = d3rs::color::D3Color::rgb(r, g, b);
                trace
            })
            .collect();
        let plot = PlotData {
            traces,
            layout: PlotLayout {
                title: Some("Preset comparison".into()),
                x_axis: AxisLayout {
                    title: "Frequency (Hz)".into(),
                    range: Some((20.0, 20_000.0)),
                    log: true,
                    ..Default::default()
                },
                y_axis: AxisLayout {
                    title: "Gain (dB)".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        };
        let def = GraphDef {
            measurement: "eq_compare",
            label: "Preset comparison",
            renderer: GraphRenderer::FrequencyChart,
            y_title: "Gain (dB)",
            y_step: 0.0,
        };
        let theme = cx.theme();
        let options = self.plot_defaults(crate::preferences::PlotFamily::Frequency);
        let (chart_w, chart_h) = spinorama_dsp::plot_style::fit_aspect_box(
            self.content_width,
            340.0,
            spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
            160.0,
        );
        let chart = crate::render::generic::render_generic_freq_chart(
            &plot,
            &def,
            &std::collections::HashSet::new(),
            chart_w,
            chart_h,
            &theme,
            &options,
        );
        div()
            .id("eq-comparison-chart")
            .debug_selector(|| "eq-comparison-chart".into())
            .flex()
            .justify_center()
            .child(chart)
    }

    pub(super) fn render_eq_filter_table(&self, preset: &Preset, cx: &App) -> Div {
        let theme = cx.theme();
        let compact = super::use_phone_display(self.content_width) && !self.eq.filter_table_open;
        let row = |cols: [String; 4]| {
            div()
                .flex()
                .gap_2()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .children(
                    cols.into_iter()
                        .map(|text| div().flex_1().min_w_0().child(text)),
                )
        };
        div()
            .flex()
            .flex_col()
            .text_sm()
            .when(!compact, |el| {
                el.child(
                    row(["Filter", "Hz", "Gain (dB)", "Q"].map(str::to_owned))
                        .font_weight(FontWeight::SEMIBOLD),
                )
            })
            .children(preset.peq.iter().enumerate().map(|(index, filter)| {
                let kind = filter.label();
                let frequency = format!("{:.2}", filter.freq);
                let frequency = frequency.trim_end_matches('0').trim_end_matches('.');
                let gain = format!("{:+.2}", filter.gain);
                let q = format!("{:.2}", filter.q);
                let label = format!("{kind}, {frequency} Hz, gain {gain} dB, Q {q}");
                let filter_row = if compact {
                    div()
                        .flex()
                        .flex_col()
                        .py_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{kind} · {frequency} Hz")),
                        )
                        .child(
                            div()
                                .text_color(theme.text_secondary)
                                .child(format!("{gain} dB · Q {q}")),
                        )
                } else {
                    row([kind.into(), frequency.into(), gain, q])
                };
                filter_row
                    .id(("eq-filter-row", index))
                    .role(Role::Group)
                    .aria_label(label)
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::published_catalog::CatalogFile;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};
    use sha2::{Digest, Sha256};

    #[gpui::test]
    async fn generated_preset_exports_offline_without_a_published_library(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let mut local = crate::preferences::LocalState::open(Some(directory.path()));
        let preset: Preset = serde_json::from_str(
            r#"{"display_name":"Office EQ","filename":"","preamp_gain":-3.2,"peq":[{"type":3,"freq":90.5,"Q":1.2,"dbGain":-2.1}]}"#,
        ).unwrap();
        local
            .update(|values| {
                values.generated_eq.push(crate::preferences::GeneratedEq {
                    kind: "speaker".into(),
                    product: "Office".into(),
                    key: "room-eq".into(),
                    preset: preset.clone(),
                    generation: None,
                });
                Ok(())
            })
            .unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.open_saved_category(super::super::navigation::SavedCategory::Eq);
            app
        });
        window
            .update(cx, |app, _, cx| {
                app.open_eq(EqKind::Speaker, Some("Office".into()), cx);
                app.eq.reset_preset(Some("room-eq".into()));
                assert!(app.eq.library(EqKind::Speaker).is_none());
                app.use_generated_eq_file(&preset, FileAction::Export, cx);
            })
            .unwrap();
        assert!(cx.did_prompt_for_new_path());
        let destination = directory.path().join("office.txt");
        cx.simulate_new_path_selection(|_| Some(destination.clone()));
        cx.run_until_parked();
        assert_eq!(
            std::fs::read_to_string(destination).unwrap(),
            "Preamp: -3.20 dB\n\nFilter 1: ON PK Fc 90.50 Hz Gain -2.10 dB Q 1.200\n",
        );
    }

    #[gpui::test]
    async fn eq_preset_comparison_overlays_every_preset_response(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            let preset = |gain: f64| {
                serde_json::json!({
                    "display_name": format!("Preset {gain}"),
                    "filename": "./datas/eq/test/iir-autoeq.txt",
                    "preamp_gain": -1.0,
                    "peq": [{"type": 3, "freq": 1000.0, "Q": 1.0, "dbGain": gain}]
                })
            };
            let library = serde_json::from_value(serde_json::json!({
                "A Pair": {"eqs": {"autoeq": preset(3.0), "flat": preset(-3.0)}}
            }))
            .unwrap();
            app.eq
                .install_library(EqKind::Speaker, Ok(library), true, true);
            app.open_eq(EqKind::Speaker, Some("A Pair".into()), cx);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(800.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("eq-comparison-chart").is_none());
        let at = cx
            .debug_bounds("eq-compare-toggle")
            .expect("toggle")
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("eq-comparison-chart").is_some());
    }

    #[gpui::test]
    async fn a_speaker_eq_link_filters_the_published_presets(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            let preset = serde_json::json!({
                "display_name": "Published EQ",
                "filename": "./datas/eq/test/iir-autoeq.txt",
                "preamp_gain": -2.8,
                "peq": []
            });
            let library = serde_json::from_value(serde_json::json!({
                "A Pair": {"eqs":{"autoeq": preset}},
                "D Better": {"eqs":{"autoeq": preset}}
            }))
            .unwrap();
            app.eq
                .install_library(EqKind::Speaker, Ok(library), true, true);
            app.open_link(
                "https://www.spinorama.org/eqs.html?priceMax=100&sort=price&reviewer=ASR",
                None,
                cx,
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("eq-product-0").is_some());
        assert!(cx.debug_bounds("eq-product-1").is_none());
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        click(&mut cx, "eq-copy-library-link");
        let copied = cx.read_from_clipboard().unwrap().text().unwrap();
        let url = reqwest::Url::parse(&copied).unwrap();
        assert_eq!(url.path(), "/eqs.html");
        let params = links::params(&url);
        assert_eq!(params["priceMax"], "100");
        assert_eq!(params["reviewer"], "ASR");
        assert_eq!(params["sort"], "price");
        click(&mut cx, "eq-filters");
        assert!(cx.debug_bounds("browse-range-0").is_some());
        click(&mut cx, "speaker-clear-filters");
        click(&mut cx, "browse-show-results");
        assert!(cx.debug_bounds("eq-product-1").is_some());
        assert!(cx.debug_bounds("eq-product-2").is_none());
    }

    #[gpui::test]
    async fn eq_queries_match_published_website_catalogs_when_supplied(cx: &mut TestAppContext) {
        let Ok(path) = std::env::var("SPINORAMA_EQ_SEARCH_FIXTURE") else {
            return;
        };
        let cases: Vec<(String, Vec<String>)> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let bytes = |variable| std::fs::read(std::env::var(variable).unwrap()).unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(
                crate::catalog::Catalog::parse(&bytes("SPINORAMA_SPEAKER_CATALOG_FIXTURE"))
                    .unwrap(),
            );
            app.headphones.catalog = Some(
                crate::headphones::HeadphoneCatalog::parse(&bytes(
                    "SPINORAMA_HEADPHONE_CATALOG_FIXTURE",
                ))
                .unwrap(),
            );
            for (kind, variable) in [
                (EqKind::Speaker, "SPINORAMA_SPEAKER_EQ_FIXTURE"),
                (EqKind::Headphone, "SPINORAMA_HEADPHONE_EQ_FIXTURE"),
            ] {
                app.eq
                    .install_library(kind, EqLibrary::parse(&bytes(variable)), true, true);
            }
            app
        });
        for (address, expected) in cases {
            let url = links::website_url(&address).unwrap();
            let link = links::Link::parse(url).unwrap();
            let links::Destination::Eq(kind) = link.destination else {
                panic!("expected EQ URL: {address}");
            };
            let params = links::params(&link.url);
            window
                .update(cx, |app, _, cx| {
                    app.open_eq_link(kind, &params, cx);
                    let library = app.eq.library(kind).unwrap();
                    let actual = app.eq_names(library).unwrap();
                    assert_eq!(actual, expected, "{address}");
                })
                .unwrap();
        }
    }

    #[gpui::test]
    async fn a_phone_can_choose_and_export_a_saved_preset(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let library = r#"{
            "KEF R3":{"eqs":{
                "autoeq":{"display_name":"AutomaticEQ (IIR)","filename":"./datas/eq/KEF R3/iir-autoeq.txt","preamp_gain":-2.8,"peq":[]},
                "flipflop":{"display_name":"flipflop@ASR (IIR)","filename":"./datas/eq/KEF R3/iir-flipflop.txt","preamp_gain":-1.9,"peq":[{"type":3,"freq":540.0,"Q":1.1,"dbGain":0.7}]}
            }}
        }"#;
        let directory = tempfile::tempdir().unwrap();
        let local = crate::preferences::LocalState::open(Some(directory.path()));
        std::fs::write(
            local.catalog_cache_path(CatalogFile::SpeakerEq).unwrap(),
            library,
        )
        .unwrap();
        let file_url = "https://raw.githubusercontent.com/spinorama-org/spinorama/develop/datas/eq/KEF%20R3/iir-flipflop.txt";
        let asset_directory = local.public_asset_directory().unwrap();
        std::fs::create_dir_all(&asset_directory).unwrap();
        let asset = asset_directory.join(format!("{:x}.asset", Sha256::digest(file_url)));
        let published = b"Preamp: -1.9 dB\r\nFilter 1: ON PK Fc 540 Hz Gain 0.7 dB Q 1.1\r\n";
        std::fs::write(asset, published).unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.page = Page::Browse;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        click(&mut cx, "open-explore");
        click(&mut cx, "explore-speaker-eq");
        click(&mut cx, "eq-product-0");
        click(&mut cx, "eq-preset-1");
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(tree.contains("Preamp -1.90 dB"), "{tree}");
            assert!(
                tree.contains("Peaking, 540 Hz, gain +0.70 dB, Q 1.10"),
                "{tree}"
            );
        }
        click(&mut cx, "eq-export-panel");
        click(&mut cx, "eq-copy-link");
        let text = window
            .update(&mut cx, |app, _, cx| {
                assert!(matches!(
                    app.eq.loads.get(&EqKind::Speaker),
                    Some(LibraryLoad::Loaded {
                        freshness: CatalogFreshness::Saved,
                        ..
                    })
                ));
                assert_eq!(app.eq.preset.as_deref(), Some("flipflop"));
                cx.read_from_clipboard().and_then(|item| item.text())
            })
            .unwrap()
            .unwrap();
        assert!(text.ends_with("/datas/eq/KEF%20R3/iir-flipflop.txt"));
        click(&mut cx, "eq-export-file");
        assert!(cx.did_prompt_for_new_path());
        let export = directory.path().join("export.txt");
        cx.simulate_new_path_selection(|_| Some(export.clone()));
        cx.run_until_parked();
        assert_eq!(std::fs::read(export).unwrap(), published);
        click(&mut cx, "eq-export-file");
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_new_path());
        click(&mut cx, "navigation-back");
        assert!(cx.debug_bounds("eq-product-0").is_some());
    }
}
