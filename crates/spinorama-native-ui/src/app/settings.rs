use super::SpinoramaApp;
use super::text_input::{with_software_keyboard, with_software_keyboard_search};
use crate::preferences::{Appearance, GalleryColumns, PlotFamily, PlotPreset, Preferences, Units};
use crate::types::{
    ContourScaleLength, ContourScaleThickness, GRAPH_CATALOG, GraphDisplayOptions, GraphPalette,
    LegendLabels, LegendPosition, PairedArrangement, PlotLineWidth, PlotTextSize, SmoothOption,
    SplRangeOption,
};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Subscription, Window, WindowAppearance, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::{Theme, ThemeExt, ThemeState, ThemeVariant};
use gpui_ui_kit::{
    Button, ButtonSet, ButtonSetOption, ButtonSetSize, ButtonVariant, Input, SearchBar,
};

pub(super) const SETTINGS_INDEX_WIDTH: f32 = 184.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsCategory {
    Appearance,
    Charts,
    Pinned,
    UnitsLanguage,
    Storage,
    About,
}

impl SettingsCategory {
    const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Charts,
        Self::Pinned,
        Self::UnitsLanguage,
        Self::Storage,
        Self::About,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Charts => "Charts",
            Self::Pinned => "Pinned graphs",
            Self::UnitsLanguage => "Units and language",
            Self::Storage => "Storage",
            Self::About => "About",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Appearance => "settings-appearance",
            Self::Charts => "settings-charts",
            Self::Pinned => "settings-pins",
            Self::UnitsLanguage => "settings-units-language",
            Self::Storage => "settings-storage",
            Self::About => "settings-about",
        }
    }
}

#[derive(Default)]
pub(super) struct Settings {
    pub(super) category: Option<SettingsCategory>,
    confirm_reset: bool,
    preset_name: String,
    pub(super) notice: Option<String>,
    family: Option<PlotFamily>,
    preview_family: Option<PlotFamily>,
    appearance_observer: Option<Subscription>,
    pack_progress: Option<(usize, usize)>,
    pack_status: Option<String>,
    pack_failures: Vec<(String, String)>,
    brand_query: String,
    #[cfg(not(target_family = "wasm"))]
    api_token_draft: String,
}

struct PinDragPreview(String);

impl gpui::Render for PinDragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .child(self.0.clone())
    }
}

/// Derive the standard GPUI palettes from the same CSS declarations as the website.
fn website_theme(variant: ThemeVariant) -> Theme {
    let css = include_str!("../../../../src/website/spinorama.css");
    let selector = if variant.is_dark() {
        "[data-theme=\"dark\"] {"
    } else {
        ":root {"
    };
    let declarations = css
        .split_once(selector)
        .and_then(|(_, block)| block.split_once('}'))
        .expect("website stylesheet must define the light and dark token blocks")
        .0;
    let color = |token: &str| {
        declarations
            .lines()
            .filter_map(|line| line.trim().split_once(':'))
            .find(|(name, _)| name.strip_prefix("--md3-") == Some(token))
            .and_then(|(_, value)| value.trim().trim_end_matches(';').strip_prefix('#'))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(gpui::rgb)
            .unwrap_or_else(|| panic!("missing website color token {token}"))
    };
    Theme {
        background: color("surface"),
        surface: color("surface-container-lowest"),
        muted: color("surface-container-low"),
        surface_hover: color("surface-container"),
        text_primary: color("on-surface"),
        text_secondary: color("on-surface-variant"),
        text_muted: color("secondary"),
        accent: color("primary"),
        accent_hover: color("on-primary-container"),
        accent_muted: color("primary-container"),
        text_on_accent: color("on-primary"),
        icon_on_accent: color("on-primary"),
        badge_primary_bg: color("primary-container"),
        badge_primary_text: color("on-primary-container"),
        border: color("outline-variant"),
        border_hover: color("outline"),
        error: color("error"),
        ..Theme::for_variant(variant)
    }
}

fn install_theme(variant: ThemeVariant, system: bool, cx: &mut gpui::App) {
    use std::sync::{Arc, LazyLock};
    static LIGHT: LazyLock<Arc<Theme>> =
        LazyLock::new(|| Arc::new(website_theme(ThemeVariant::Light)));
    static DARK: LazyLock<Arc<Theme>> =
        LazyLock::new(|| Arc::new(website_theme(ThemeVariant::Dark)));

    let palette = match variant {
        ThemeVariant::Light => Some(&*LIGHT),
        ThemeVariant::Dark => Some(&*DARK),
        _ => None,
    };
    if cx.try_global::<ThemeState>().is_some_and(|current| {
        current.follow_system == system
            && current.theme.variant == variant
            && palette.is_none_or(|palette| Arc::ptr_eq(palette, &current.theme))
    }) {
        return;
    }
    cx.set_global(ThemeState {
        theme: palette
            .cloned()
            .unwrap_or_else(|| Arc::new(Theme::for_variant(variant))),
        follow_system: system,
    });
}

impl SpinoramaApp {
    pub(super) fn apply_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An explicit toolkit theme (Settings > Theme, persisted by
        // name) overrides the light/dark appearance choice.
        if let Some(variant) = self
            .local_state
            .values()
            .theme
            .as_deref()
            .and_then(gpui_miniapp::theme_from_name)
        {
            install_theme(variant, false, cx);
            return;
        }
        let appearance = self
            .local_state
            .values()
            .appearance
            .unwrap_or(Appearance::Light);
        let system = appearance == Appearance::System;
        if system && self.settings.appearance_observer.is_none() {
            let app = cx.entity().downgrade();
            self.settings.appearance_observer =
                Some(window.observe_window_appearance(move |_, cx| {
                    let _ = app.update(cx, |app, cx| {
                        if app.local_state.values().appearance == Some(Appearance::System) {
                            cx.notify();
                        }
                    });
                }));
        }
        let dark = match appearance {
            Appearance::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            Appearance::Light => false,
            Appearance::Dark => true,
        };
        let variant = if dark {
            ThemeVariant::Dark
        } else {
            ThemeVariant::Light
        };
        install_theme(variant, system, cx);
    }

    fn settings_display(&self) -> GraphDisplayOptions {
        self.settings
            .family
            .map_or(self.graph_options, |family| self.plot_defaults(family))
    }

    fn edit_settings_display(&mut self, edit: impl FnMut(&mut GraphDisplayOptions)) {
        self.edit_plot_defaults(self.settings.family, edit);
    }

    fn save_plot_preset(&mut self) {
        let name = self.settings.preset_name.trim().to_owned();
        let fallback = self.graph_options;
        let result = self.local_state.update(|preferences| {
            if name.is_empty() {
                return Err("Enter a name for the plot preset.".into());
            }
            if preferences.plot_presets.contains_key(&name) {
                return Err("That preset name is already in use.".into());
            }
            preferences.plot_presets.insert(
                name.clone(),
                PlotPreset::Complete {
                    graph_options: preferences.graph_options.unwrap_or(fallback),
                    plot_families: preferences.plot_families.clone(),
                },
            );
            Ok(())
        });
        self.settings.notice = Some(match result {
            Ok(()) => {
                self.settings.preset_name.clear();
                format!("Saved {name}.")
            }
            Err(error) => error,
        });
    }

    /// Speakers in followed brands not seen at the last pack sync.
    fn new_followed_speakers(&self) -> Vec<String> {
        let values = self.local_state.values();
        if values.followed_brands.is_empty() {
            return Vec::new();
        }
        let seen: std::collections::HashSet<&str> =
            values.seen_speakers.iter().map(String::as_str).collect();
        self.catalog
            .iter()
            .flat_map(|catalog| catalog.summaries())
            .filter(|summary| {
                values.followed_brands.iter().any(|b| b == summary.brand)
                    && !seen.contains(summary.name)
            })
            .map(|summary| summary.name.to_owned())
            .collect()
    }

    pub(super) fn render_downloads(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let theme = cx.theme();
        let values = self.local_state.values();
        let followed = &values.followed_brands;
        let new_count = self.new_followed_speakers().len();
        let brand_query = self.settings.brand_query.clone();
        let query = brand_query.trim().to_lowercase();
        let entity = cx.entity().downgrade();
        let brands: Vec<String> = {
            let mut brands: Vec<String> = self
                .catalog
                .iter()
                .flat_map(|catalog| catalog.summaries().map(|s| s.brand.to_owned()))
                .collect();
            brands.sort();
            brands.dedup();
            brands.retain(|brand| query.is_empty() || brand.to_lowercase().contains(&query));
            brands.sort_by_key(|brand| !followed.contains(brand));
            brands
        };
        div()
            .id("settings-offline-packs")
            .debug_selector(|| "settings-offline-packs".into())
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(px(cx.design().typography.large_size))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child(self.tr(crate::strings::Text::OfflinePacks)),
            )
            .child(div().text_sm().text_color(theme.text_secondary).child(
                "This downloads product photos for followed brands. Catalogs and opened published graph images use separate caches.",
            ))
            .child(with_software_keyboard_search(
                SearchBar::new("download-brand-search")
                    .aria_label("Search brands")
                    .placeholder("Search brands to follow")
                    .value(brand_query)
                    .on_change(move |query, _, cx| {
                        let _ = entity.update(cx, |app, cx| {
                            app.settings.brand_query = query.to_owned();
                            cx.notify();
                        });
                    }),
            ))
            .when(brands.is_empty(), |el| {
                el.child(if self.catalog.is_some() {
                    "No matching brands."
                } else {
                    "Load the speaker catalog to find brands."
                })
            })
            .when(!brands.is_empty(), |el| {
                el.child(div().flex().flex_wrap().gap_2().children(
                    brands.into_iter().enumerate().map(|(index, brand)| {
                        let checked = followed.contains(&brand);
                        let toggle_brand = brand.clone();
                        Self::plot_toggle(
                            format!("follow-brand-{index}"),
                            brand,
                            checked,
                            cx,
                            move |app, value, _cx| {
                                if let Err(error) = app.local_state.update(|preferences| {
                                    if value {
                                        if !preferences.followed_brands.contains(&toggle_brand) {
                                            preferences.followed_brands.push(toggle_brand.clone());
                                        }
                                    } else {
                                        preferences.followed_brands.retain(|b| b != &toggle_brand);
                                    }
                                    Ok(())
                                }) {
                                    app.settings.notice = Some(error);
                                }
                            },
                        )
                    }),
                ))
            })
            .when(new_count > 0, |el| {
                el.child(
                    div()
                        .id("pack-new-count")
                        .debug_selector(|| "pack-new-count".into())
                        .text_sm()
                        .child(format!("{new_count} new measurements in followed brands")),
                )
            })
            .child(
                div()
                    .id("settings-download-pack-area")
                    .debug_selector(|| "settings-download-pack".into())
                    .child(
                        Button::new(
                            "settings-download-pack-button",
                            if self.settings.pack_progress.is_some() {
                                "Downloading…"
                            } else {
                                self.tr(crate::strings::Text::DownloadProductPhotos)
                            },
                        )
                        .disabled(self.settings.pack_progress.is_some())
                        .on_click_event(cx.listener(
                            |app, _, window, cx| {
                                app.download_product_photos(window, cx);
                            },
                        )),
                    ),
            )
            .when_some(self.settings.pack_progress.filter(|(_, total)| *total > 0), |el, (processed, total)| {
                el.child(gpui_ui_kit::Progress::new(processed as f32)
                    .max(total as f32).aria_label("Product photos processed"))
            })
            .when_some(self.settings.pack_status.clone(), |el, status| {
                el.child(
                    div()
                        .id("pack-status")
                        .debug_selector(|| "pack-status".into())
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(status),
                )
            })
            .children(self.settings.pack_failures.iter().map(|(name, error)| {
                div().text_sm().text_color(theme.text_secondary).child(format!("{name} · {error}"))
            }))
    }

    /// Warms the picture cache for every speaker of followed
    /// brands. Already-cached pictures are served from disk, so
    /// re-running only fetches what changed (delta sync).
    fn download_product_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.pack_progress.is_some() {
            return;
        }
        let followed = self.local_state.values().followed_brands.clone();
        if followed.is_empty() {
            self.settings.pack_status = Some("Follow a brand first.".into());
            cx.notify();
            return;
        }
        let names: Vec<String> = self
            .catalog
            .iter()
            .flat_map(|catalog| catalog.summaries())
            .filter(|summary| followed.iter().any(|brand| brand == summary.brand))
            .map(|summary| summary.name.to_owned())
            .collect();
        let online = self.online_requests;
        self.settings.pack_progress = Some((0, names.len()));
        self.settings.pack_failures.clear();
        self.settings.pack_status =
            Some(format!("Downloading photos for {} speakers…", names.len()));
        cx.notify();
        cx.spawn_in(window, async move |app, cx| {
            let total = names.len();
            let (mut downloaded, mut cached) = (0usize, 0usize);
            let mut failures = Vec::new();
            let mut fetched_names: Vec<String> = Vec::new();
            for (index, name) in names.into_iter().enumerate() {
                let url = super::navigation::speaker_picture_url(&name);
                let Ok(work) = app.update(cx, |app, cx| {
                    let assets = app.public_assets();
                    app.data_task(async move {
                        if assets.has_saved_picture(&url) {
                            return Ok(true);
                        }
                        if !online {
                            return Err("Connect to download this photo.".into());
                        }
                        assets.picture(url.clone()).await?;
                        if !assets.has_saved_picture(&url) {
                            return Err("The photo was received but could not be cached.".into());
                        }
                        Ok(false)
                    }, cx)
                }) else {
                    return;
                };
                match work.await {
                    Ok(already_cached) => {
                        if already_cached {
                            cached += 1;
                        } else {
                            downloaded += 1;
                        }
                        fetched_names.push(name);
                    }
                    Err(error) => failures.push((name, error)),
                }
                if (index + 1) % 10 == 0 || index + 1 == total {
                    let status =
                        format!("Downloading photo {} of {total}…", index + 1);
                    let _ = app.update(cx, |app, cx| {
                        app.settings.pack_progress = Some((index + 1, total));
                        app.settings.pack_status = Some(status);
                        cx.notify();
                    });
                }
            }
            let _ = app.update(cx, |app, cx| {
                app.settings.pack_progress = None;
                let result = app.local_state.update(|preferences| {
                    for name in &fetched_names {
                        if !preferences.seen_speakers.contains(name) {
                            preferences.seen_speakers.push(name.clone());
                        }
                    }
                    Ok(())
                });
                let mut status = format!(
                    "Product photos · {downloaded} cached this run · {cached} already cached · {} {}",
                    failures.len(),
                    if online { "failed" } else { "need a connection" },
                );
                if let Err(error) = result {
                    status.push_str(&format!(". Could not save the download history. {error}"));
                }
                app.settings.pack_status = Some(status);
                app.settings.pack_failures = failures;
                cx.notify();
            });
        })
        .detach();
    }

    fn settings_heading(label: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .id(label)
            .role(Role::Heading)
            .aria_label(label)
            .aria_level(2)
            .font_weight(FontWeight::BOLD)
            .child(label)
            .text_color(theme.text_primary)
    }

    pub(super) fn render_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let design = cx.design();
        let theme = cx.theme();
        let phone = super::use_phone_display(self.content_width);
        let category = self
            .settings
            .category
            .or((!phone).then_some(SettingsCategory::Appearance));
        let categories = div()
            .flex()
            .flex_col()
            .gap_2()
            .children(SettingsCategory::ALL.map(|item| {
                let selected = category == Some(item);
                Self::plot_control_action(
                    item.id(),
                    Button::new(item.id(), item.label())
                        .selected(selected)
                        .full_width(true)
                        .align_left(true)
                        .variant(if selected {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Ghost
                        }),
                    item.label(),
                    cx,
                    move |app, window, cx| {
                        super::navigation::dismiss_text_input(window, cx);
                        app.settings.category = Some(item);
                        app.settings.confirm_reset = false;
                        app.settings.notice = None;
                        cx.notify();
                    },
                )
            }));
        let section = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_col()
                .gap(px(design.spacing.section_gap))
        };
        let body = match category {
            None => section("settings-index").child(categories),
            Some(category) => {
                let panel = match category {
                    SettingsCategory::Appearance => self.render_appearance_settings(cx),
                    SettingsCategory::UnitsLanguage => self.render_units_language_settings(cx),
                    SettingsCategory::Storage => self.render_storage_settings(cx),
                    SettingsCategory::Pinned => self.render_pinned_category(cx),
                    SettingsCategory::Charts => self.render_charts_settings(cx),
                    SettingsCategory::About => self.render_about_settings(cx),
                }
                .when_some(
                    self.settings
                        .notice
                        .as_ref()
                        .or(self.local_state.load_error.as_ref()),
                    |el, status| {
                        el.child(div().text_color(theme.text_secondary).child(status.clone()))
                    },
                );
                let content = div()
                    .id("settings-category-body")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .when(!phone, |el| {
                                el.child(Self::settings_heading(category.label(), cx))
                            })
                            .child(panel),
                    );
                if phone {
                    section("settings-detail").size_full().child(content)
                } else {
                    section("settings-split")
                        .size_full()
                        .max_w(px(960.0))
                        .mx_auto()
                        .flex_row()
                        .child(
                            div()
                                .id("settings-index-desktop")
                                .w(px(SETTINGS_INDEX_WIDTH))
                                .flex_none()
                                .overflow_y_scroll()
                                .child(categories),
                        )
                        .child(content)
                }
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_navigation(cx))
            .child(
                div()
                    .id("settings-body")
                    .flex_1()
                    .min_h_0()
                    .when(category.is_none(), |el| el.overflow_y_scroll())
                    .p(px(design.spacing.card_padding))
                    .child(body),
            )
    }

    fn render_appearance_settings(&self, cx: &mut Context<Self>) -> Div {
        let appearance = self.local_state.values().appearance;
        div()
            .flex()
            .flex_col()
            .gap(px(cx.design().spacing.section_gap))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        // Segmented control (toolkit ButtonSet) instead of
                        // three toggle buttons; option wrappers keep the
                        // per-theme debug ids used by tests.
                        {
                            const THEMES: [(Appearance, &str); 3] = [
                                (Appearance::System, "System"),
                                (Appearance::Light, "Light"),
                                (Appearance::Dark, "Dark"),
                            ];
                            let selected = appearance
                                .or(Some(Appearance::Light))
                                .and_then(|current| {
                                    THEMES
                                        .iter()
                                        .find(|(choice, _)| *choice == current)
                                        .map(|(_, name)| *name)
                                })
                                .unwrap_or_default();
                            let entity = cx.entity().clone();
                            div().flex().items_center().child(
                                ButtonSet::new("settings-theme")
                                    .options(
                                        THEMES
                                            .iter()
                                            .map(|(_, name)| ButtonSetOption::new(*name, *name))
                                            .collect(),
                                    )
                                    .selected(selected)
                                    .size(ButtonSetSize::Sm)
                                    .option_wrapper(|index, segment| {
                                        let name = THEMES[index].1;
                                        div()
                                            .id(format!("settings-theme-{name}"))
                                            .debug_selector(move || {
                                                format!("settings-theme-{name}")
                                            })
                                            .flex_none()
                                            .child(segment)
                                            .into_any_element()
                                    })
                                    .on_change(move |value, _, cx| {
                                        let Some((choice, _)) =
                                            THEMES.iter().find(|(_, name)| name == &value.as_ref())
                                        else {
                                            return;
                                        };
                                        let choice = *choice;
                                        entity.update(cx, |app, cx| {
                                            app.settings.notice = app
                                                .local_state
                                                .update(|preferences| {
                                                    preferences.appearance = Some(choice);
                                                    Ok(())
                                                })
                                                .err();
                                            cx.notify();
                                        });
                                    }),
                            )
                        },
                    )
                    .child(
                        self.form_select(
                            "settings-theme-variant",
                            self.tr(crate::strings::Text::Theme),
                            self.local_state
                                .values()
                                .theme
                                .clone()
                                .unwrap_or_else(|| "auto".into()),
                            std::iter::once((
                                "auto".to_string(),
                                self.tr(crate::strings::Text::AutoFromAppearance)
                                    .to_string(),
                            ))
                            .chain(ThemeVariant::all().iter().map(|variant| {
                                (variant.name().to_string(), variant.name().to_string())
                            }))
                            .collect(),
                            cx,
                            |app, theme, _cx| {
                                app.settings.notice = app
                                    .local_state
                                    .update(|preferences| {
                                        preferences.theme = (theme != "auto").then_some(theme);
                                        Ok(())
                                    })
                                    .err();
                            },
                        ),
                    ),
            )
            .when(self.local_state.values().theme.is_some(), |el| {
                el.child("The selected theme overrides the System, Light, and Dark choice.")
            })
    }

    fn render_units_language_settings(&self, cx: &mut Context<Self>) -> Div {
        let units_label = self.tr(crate::strings::Text::SpecificationUnits);
        let language_label = self.tr(crate::strings::Text::Language);
        let units = self.form_select(
            "settings-units",
            units_label,
            self.local_state.values().units,
            vec![
                (Units::Metric, "Metric".into()),
                (Units::Imperial, "Imperial".into()),
            ],
            cx,
            |app, units, _| {
                app.update_plot_preferences(|preferences| {
                    preferences.units = units;
                    Ok(())
                })
            },
        );
        let language = self.form_select(
            "settings-language",
            language_label,
            self.language,
            gpui_ui_kit::i18n::Language::all()
                .iter()
                .map(|language| (*language, language.native_name().to_owned()))
                .collect(),
            cx,
            |app, language, cx| app.set_language(language, cx),
        );
        div().flex().flex_col().gap_2().child(units).child(language)
    }

    fn render_storage_settings(&self, cx: &mut Context<Self>) -> Div {
        let content = div()
            .flex()
            .flex_col()
            .gap(px(cx.design().spacing.section_gap))
            .child(div().child(Self::plot_control(
                "settings-downloads",
                Button::new("settings-downloads", "Downloads"),
                "Downloads",
                cx,
                |app| app.open_saved_category(super::navigation::SavedCategory::Downloads),
            )));
        #[cfg(not(target_family = "wasm"))]
        let content = content.child(self.render_api_access_settings(cx));
        content.child(self.render_reset_app_settings(cx))
    }

    #[cfg(not(target_family = "wasm"))]
    fn save_api_token_from_settings(&mut self, cx: &mut Context<Self>) {
        let draft = self.settings.api_token_draft.clone();
        match crate::api::save_app_token(&draft) {
            Ok(()) => {
                self.settings.api_token_draft.clear();
                self.gallery.invalidate_for_auth_change(cx);
                self.settings.notice =
                    Some("API key saved to the OS keyring. Open graphs will retry.".into());
            }
            Err(error) => {
                self.settings.notice = Some(error);
            }
        }
        cx.notify();
    }

    #[cfg(not(target_family = "wasm"))]
    fn clear_api_token_from_settings(&mut self, cx: &mut Context<Self>) {
        match crate::api::clear_app_token() {
            Ok(()) => {
                self.settings.api_token_draft.clear();
                self.gallery.invalidate_for_auth_change(cx);
                self.settings.notice = Some("Saved API key removed from the OS keyring.".into());
            }
            Err(error) => {
                self.settings.notice = Some(error);
            }
        }
        cx.notify();
    }

    #[cfg(not(target_family = "wasm"))]
    fn render_api_access_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let source = crate::api::app_token_source();
        let status = match source {
            crate::api::TokenSource::Env => {
                "Credential source: SPINORAMA_APP_TOKEN environment variable"
            }
            crate::api::TokenSource::Keyring => "Credential source: Saved in OS keyring",
            crate::api::TokenSource::None => "Credential source: Not configured",
        };
        let endpoint = crate::api::api_base().unwrap_or(crate::api::API_BASE_URL);
        let editor = cx.entity().clone();
        let submit = cx.entity().clone();
        let narrow = self.form_width(cx) < 460.0;
        div()
            .id("settings-api-access")
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .child(Self::settings_heading("API access", cx))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(format!("Endpoint: {endpoint}")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.text_secondary)
                    .child(status),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child("Stored only in your OS keyring (never written to JSON preferences)."),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .max_w(px(520.0))
                    .when(narrow, |row| row.flex_col())
                    .when(!narrow, |row| row.items_center())
                    .child(
                        div().flex_1().min_w_0().child(with_software_keyboard(
                            Input::new("settings-api-token")
                                .aria_label("API key or app token")
                                .placeholder("Paste API key or app token")
                                .value(self.settings.api_token_draft.clone())
                                .on_text_change(move |value, _, cx| {
                                    editor.update(cx, |app, cx| {
                                        app.settings.api_token_draft = value.into();
                                        cx.notify();
                                    });
                                })
                                .on_submit(move |value, _, cx| {
                                    submit.update(cx, |app, cx| {
                                        app.settings.api_token_draft = value.into();
                                        app.save_api_token_from_settings(cx);
                                    });
                                }),
                        )),
                    )
                    .child(Self::plot_control_action(
                        "settings-save-api-token",
                        Button::new("settings-save-api-token", "Save key").full_width(narrow),
                        "Save key",
                        cx,
                        |app, _, cx| app.save_api_token_from_settings(cx),
                    ))
                    .when(source == crate::api::TokenSource::Keyring, |row| {
                        row.child(Self::plot_control_action(
                            "settings-clear-api-token",
                            Button::new("settings-clear-api-token", "Clear key")
                                .variant(ButtonVariant::Secondary)
                                .full_width(narrow),
                            "Clear key",
                            cx,
                            |app, _, cx| app.clear_api_token_from_settings(cx),
                        ))
                    }),
            )
    }

    fn render_pinned_category(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(cx.design().spacing.section_gap))
            .when(
                self.local_state.values().pinned_graphs.is_empty()
                    && self.local_state.values().pinned_headphone_graphs.is_empty(),
                |el| el.child("Pin a graph from a speaker or headphone workspace to find it here."),
            )
            .when(!self.local_state.values().pinned_graphs.is_empty(), |el| {
                let pins = self
                    .local_state
                    .values()
                    .pinned_graphs
                    .iter()
                    .filter_map(|pin| {
                        let index = pin.index()?;
                        Some((pin.clone(), GRAPH_CATALOG[index].label.to_owned()))
                    })
                    .collect();
                el.child(Self::render_pinned_settings(
                    "Pinned speaker graphs",
                    pins,
                    |preferences| &mut preferences.pinned_graphs,
                    cx,
                ))
            })
            .when(
                !self.local_state.values().pinned_headphone_graphs.is_empty(),
                |el| {
                    let pins = self
                        .local_state
                        .values()
                        .pinned_headphone_graphs
                        .iter()
                        .map(|&kind| (kind, kind.label()))
                        .collect();
                    el.child(Self::render_pinned_settings(
                        "Pinned headphone graphs",
                        pins,
                        |preferences| &mut preferences.pinned_headphone_graphs,
                        cx,
                    ))
                },
            )
    }

    fn render_charts_settings(&self, cx: &mut Context<Self>) -> Div {
        let options = self.graph_options;
        let editor = cx.entity().downgrade();
        let submit = editor.clone();
        let standard = GraphDisplayOptions::default();
        let builtins = [
            ("Default", standard),
            (
                "Large text",
                GraphDisplayOptions {
                    text_size: PlotTextSize::Large,
                    ..standard
                },
            ),
            (
                "Technical",
                GraphDisplayOptions {
                    markers: true,
                    palette: GraphPalette::Klippel,
                    ..standard
                },
            ),
        ];
        let overridden_families: Vec<PlotFamily> = self
            .local_state
            .values()
            .plot_families
            .keys()
            .copied()
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(!cfg!(target_family = "wasm"), |el| {
                el.child(
                    self.form_select(
                        "settings-gallery-columns",
                        self.tr(crate::strings::Text::GraphsPerRow),
                        self.local_state.values().gallery_columns,
                        GalleryColumns::ALL
                            .map(|columns| (columns, columns.count().to_string()))
                            .into(),
                        cx,
                        |app, columns, _cx| {
                            app.settings.notice = app
                                .local_state
                                .update(|preferences| {
                                    preferences.gallery_columns = columns;
                                    Ok(())
                                })
                                .err();
                        },
                    ),
                )
            })
            .child(
                self.form_select(
                    "settings-plot-scope",
                    "Plot defaults for",
                    self.settings.family,
                    std::iter::once((None, "All charts".into()))
                        .chain(PlotFamily::ALL.map(|family| {
                            let label = if overridden_families.contains(&family) {
                                format!("{} (customized)", family.label())
                            } else {
                                family.label().into()
                            };
                            (Some(family), label)
                        }))
                        .collect(),
                    cx,
                    |app, family, _cx| {
                        app.settings.family = family;
                        app.settings.notice = None;
                    },
                ),
            )
            .when(
                self.settings.family.is_none() && !overridden_families.is_empty(),
                |el| {
                    let names = overridden_families
                        .iter()
                        .map(|f| f.label())
                        .collect::<Vec<_>>()
                        .join(", ");
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .text_color(cx.theme().text_secondary)
                            .child(format!("Per-family overrides active for: {names}. Editing a setting below updates all charts for that option."))
                            .child(Self::plot_control_action(
                                "settings-clear-family-overrides",
                                Button::new("settings-clear-family-overrides", "Clear overrides")
                                    .size(gpui_ui_kit::ButtonSize::Sm)
                                    .variant(ButtonVariant::Secondary),
                                "Clear per-family overrides",
                                cx,
                                |app, _, _| {
                                    app.update_plot_preferences(|preferences| {
                                        preferences.plot_families.clear();
                                        Ok(())
                                    });
                                    if app.settings.notice.is_none() {
                                        app.settings.notice =
                                            Some("Cleared per-family chart overrides.".into());
                                    }
                                },
                            )),
                    )
                },
            )
            .when(self.settings.family.is_none(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .max_w(px(440.0))
                        .child(Self::settings_heading(
                            self.tr(crate::strings::Text::PlotPresets),
                            cx,
                        ))
                        .child(
                            div().flex().flex_wrap().gap_2().children(
                                builtins
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (name, preset))| {
                                        let selected =
                                            options == preset && overridden_families.is_empty();
                                        Self::plot_control_action(
                                            format!("settings-preset-{index}"),
                                            Button::new(name, name)
                                                .variant(ButtonVariant::Secondary)
                                                .selected(selected),
                                            name,
                                            cx,
                                            move |app, _, _| {
                                                app.update_plot_preferences(|preferences| {
                                                    preferences.graph_options = Some(preset);
                                                    preferences.plot_families.clear();
                                                    Ok(())
                                                });
                                            },
                                        )
                                        .aria_selected(selected)
                                        .when(
                                            selected && cfg!(target_os = "android"),
                                            |control| {
                                                control.aria_description(
                                                    "Matches current plot defaults",
                                                )
                                            },
                                        )
                                    }),
                            ),
                        )
                        .children(
                            self.local_state
                                .values()
                                .plot_presets
                                .iter()
                                .enumerate()
                                .map(|(index, (name, preset))| {
                                    let name_to_apply = name.clone();
                                    let name_to_remove = name.clone();
                                    let selected = preset
                                        .matches(options, &self.local_state.values().plot_families);
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Self::plot_control_action(
                                                    format!("settings-user-preset-{index}"),
                                                    Button::new(
                                                        ("settings-user-preset", index),
                                                        name.clone(),
                                                    )
                                                    .selected(selected)
                                                    .full_width(true),
                                                    name.clone(),
                                                    cx,
                                                    move |app, _, _| {
                                                        app.update_plot_preferences(
                                                            |preferences| {
                                                                preferences.apply_plot_preset(
                                                                    &name_to_apply,
                                                                )
                                                            },
                                                        );
                                                    },
                                                )
                                                .aria_selected(selected)
                                                .when(
                                                    selected && cfg!(target_os = "android"),
                                                    |control| {
                                                        control.aria_description(
                                                            "Matches current plot defaults",
                                                        )
                                                    },
                                                ),
                                            ),
                                        )
                                        .child(Self::plot_control_action(
                                            format!("settings-remove-preset-{index}"),
                                            Button::new(
                                                ("settings-remove-preset", index),
                                                "Remove",
                                            ),
                                            format!("Remove plot preset {name}"),
                                            cx,
                                            move |app, _, _| {
                                                app.settings.notice = app
                                                    .local_state
                                                    .update(|preferences| {
                                                        preferences
                                                            .plot_presets
                                                            .remove(&name_to_remove);
                                                        Ok(())
                                                    })
                                                    .err();
                                            },
                                        ))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .max_w(px(440.0))
                                .when(self.form_width(cx) < 460.0, |row| row.flex_col())
                                .when(self.form_width(cx) >= 460.0, |row| row.items_center())
                                .child(
                                    div().flex_1().min_w_0().child(with_software_keyboard(
                                        Input::new("settings-preset-name")
                                            .aria_label("Plot preset name")
                                            .placeholder("Plot preset name")
                                            .value(self.settings.preset_name.clone())
                                            .on_text_change(move |value, _, cx| {
                                                let _ = editor.update(cx, |app, cx| {
                                                    app.settings.preset_name = value.into();
                                                    cx.notify();
                                                });
                                            })
                                            .on_submit(move |value, _, cx| {
                                                let _ = submit.update(cx, |app, cx| {
                                                    app.settings.preset_name = value.into();
                                                    app.save_plot_preset();
                                                    cx.notify();
                                                });
                                            }),
                                    )),
                                )
                                .child(Self::plot_control_action(
                                    "settings-save-preset",
                                    Button::new(
                                        "settings-save-preset",
                                        self.tr(crate::strings::Text::SavePlotPreset),
                                    )
                                    .full_width(self.form_width(cx) < 460.0),
                                    "Save plot preset",
                                    cx,
                                    |app, _, _| app.save_plot_preset(),
                                )),
                        ),
                )
            })
            .child(self.render_plot_settings(cx))
            .child(
                div().flex().child(Self::plot_control_action(
                    "settings-reset-charts",
                    Button::new(
                        "settings-reset-charts",
                        if self.settings.family.is_some() {
                            "Reset this family"
                        } else {
                            "Reset chart defaults"
                        },
                    )
                    .variant(ButtonVariant::Secondary),
                    if self.settings.family.is_some() {
                        "Reset this family"
                    } else {
                        "Reset chart defaults"
                    },
                    cx,
                    |app, _, _| {
                        let scope = app.settings.family;
                        app.update_plot_preferences(|preferences| {
                            if let Some(family) = scope {
                                preferences.plot_families.remove(&family);
                            } else {
                                preferences.graph_options = Some(GraphDisplayOptions::default());
                                preferences.plot_families.clear();
                            }
                            Ok(())
                        });
                        if app.settings.notice.is_none() {
                            app.settings.notice = Some(if scope.is_some() {
                                "Chart family reset to the shared defaults.".into()
                            } else {
                                "Chart defaults reset.".into()
                            });
                        }
                    },
                )),
            )
    }

    fn render_about_settings(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(cx.design().spacing.section_gap))
            .child(Self::settings_heading("Spinorama", cx))
            .child(format!("Version {}", env!("CARGO_PKG_VERSION")))
            .child(Self::plot_control_action(
                "settings-help",
                Button::new("settings-help", "Help"),
                "Help",
                cx,
                |app, _, cx| app.open_help(cx),
            ))
            .children(
                [
                    ("Website", "https://www.spinorama.org/"),
                    ("Source code", "https://github.com/spinorama-org/spinorama"),
                    (
                        "Licences",
                        "https://github.com/spinorama-org/spinorama/blob/develop/LICENSE",
                    ),
                    (
                        "Report an issue",
                        "https://github.com/spinorama-org/spinorama/issues",
                    ),
                ]
                .map(|(label, url)| {
                    Button::new(label, format!("{label} ↗"))
                        .aria_label(format!("{label} (external)"))
                        .on_click(move |_, cx| crate::links::open_website(url, cx))
                }),
            )
    }

    fn render_reset_app_settings(&self, cx: &mut Context<Self>) -> Div {
        let row = div().flex().flex_col().gap_2();
        if !self.settings.confirm_reset {
            return row.child(
                Button::new("settings-open-reset", "Reset app settings").on_click_event(
                    cx.listener(|app, _, _, cx| {
                        app.settings.confirm_reset = true;
                        cx.notify();
                    }),
                ),
            );
        }
        row.child("Restore default appearance, chart settings, gallery layout, units and language. Remove pinned graphs. Saved products, views, presets, measurements and downloads are kept.")
            .child(div().flex().flex_wrap().gap_2()
                .child(Button::new("settings-confirm-reset", "Reset app settings")
                    .variant(ButtonVariant::Destructive)
                    .on_click_event(cx.listener(|app, _, _, cx| {
                        app.reset_plot_preferences(|preferences| {
                            preferences.appearance = Some(Appearance::Light);
                            preferences.theme = None;
                            preferences.language = None;
                            preferences.graph_options = Some(GraphDisplayOptions::default());
                            preferences.plot_families.clear();
                            preferences.pinned_graphs.clear();
                            preferences.pinned_headphone_graphs.clear();
                            preferences.units = Units::Metric;
                            preferences.gallery_columns = GalleryColumns::default();
                            Ok(())
                        });
                        if app.settings.notice.is_none() {
                            app.settings.confirm_reset = false;
                            app.language = Default::default();
                            if cx.try_global::<gpui_ui_kit::i18n::I18nState>().is_some() {
                                cx.global_mut::<gpui_ui_kit::i18n::I18nState>().set_language(app.language);
                            }
                            app.settings.family = None;
                            app.settings.preview_family = None;
                            app.reset_speaker_graph_view();
                            app.settings.notice = Some("App settings reset.".into());
                        }
                        cx.notify();
                    })))
                .child(Button::new("settings-cancel-reset", "Cancel")
                    .on_click_event(cx.listener(|app, _, _, cx| {
                        app.settings.confirm_reset = false;
                        cx.notify();
                    }))))
    }

    fn render_plot_settings(&self, cx: &mut Context<Self>) -> Div {
        let family = self.settings.family;
        let width = self.form_width(cx);
        let beside = width >= 740.0;
        let preview_width = if beside { width - 456.0 } else { width };
        let preview = family
            .or(self.settings.preview_family)
            .unwrap_or(PlotFamily::Spinorama);
        let options = self.settings_display();
        let frequency = matches!(
            family,
            None | Some(
                PlotFamily::Spinorama
                    | PlotFamily::Frequency
                    | PlotFamily::AngleSpl
                    | PlotFamily::Headphone
            )
        );
        let contour = matches!(family, None | Some(PlotFamily::Contour));
        let curve = frequency || family == Some(PlotFamily::Polar);
        let palette = !matches!(family, Some(PlotFamily::Contour | PlotFamily::AngleSpl));
        type Toggle = (&'static str, bool, bool, fn(&mut GraphDisplayOptions));
        let phase_controls: [Toggle; 4] = [
            ("On Axis group delay", options.group_delay, true, |o| {
                o.group_delay = !o.group_delay
            }),
            ("Phase", options.phase, !options.group_delay, |o| {
                o.phase = !o.phase
            }),
            (
                "Wrap phase",
                options.phase_wrap,
                options.phase && !options.group_delay,
                |o| o.phase_wrap = !o.phase_wrap,
            ),
            (
                "Remove estimated delay",
                options.phase_remove_delay,
                options.phase || options.group_delay,
                |o| o.phase_remove_delay = !o.phase_remove_delay,
            ),
        ];
        let toggles: [Toggle; 8] = [
            (
                "Grid",
                options.grid,
                family != Some(PlotFamily::Contour),
                |o| o.grid = !o.grid,
            ),
            (
                "Legend",
                options.legend,
                family != Some(PlotFamily::Contour),
                |o| o.legend = !o.legend,
            ),
            (
                "Markers",
                options.markers,
                frequency && family != Some(PlotFamily::AngleSpl),
                |o| o.markers = !o.markers,
            ),
            (
                "Annotations",
                options.annotations,
                frequency && family != Some(PlotFamily::AngleSpl),
                |o| o.annotations = !o.annotations,
            ),
            (
                "Trend",
                options.trend,
                matches!(
                    family,
                    None | Some(PlotFamily::Spinorama | PlotFamily::Frequency)
                ),
                |o| o.trend = !o.trend,
            ),
            (
                "Zones",
                options.zones,
                matches!(
                    family,
                    None | Some(PlotFamily::Spinorama | PlotFamily::Frequency)
                ),
                |o| o.zones = !o.zones,
            ),
            ("Color scale legend", options.colorbar, contour, |o| {
                o.colorbar = !o.colorbar
            }),
            ("3 dB contour bands", options.contour_bands, contour, |o| {
                o.contour_bands = !o.contour_bands
            }),
        ];
        let controls = |toggles: &[Toggle], cx: &mut Context<Self>| {
            div().flex().flex_wrap().gap_2().children(
                toggles
                    .iter()
                    .copied()
                    .filter(|(_, _, supported, _)| *supported)
                    .map(|(label, selected, _, edit)| {
                        Self::plot_toggle(label, label, selected, cx, move |app, value, _cx| {
                            app.edit_settings_display(|options| {
                                if selected != value {
                                    edit(options);
                                }
                            });
                        })
                    }),
            )
        };
        let preview_panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().surface)
            .when(beside, |panel| panel.flex_1())
            .when(family.is_none(), |el| {
                el.child(
                    self.form_select(
                        "settings-preview-graph",
                        "Previewing",
                        preview,
                        PlotFamily::ALL
                            .map(|family| (family, family.label().into()))
                            .to_vec(),
                        cx,
                        |app, family, _cx| app.settings.preview_family = Some(family),
                    ),
                )
            })
            .child(super::settings_preview::render(
                preview,
                options,
                (preview_width - 18.0).clamp(160.0, 720.0),
                cx,
            ));
        let fields = div()
            .flex()
            .flex_col()
            .gap_2()
            .when(beside, |panel| panel.w(px(440.0)).flex_none())
            .when(matches!(family, None | Some(PlotFamily::Frequency)), |el| {
                el.child(controls(&phase_controls, cx))
            })
            .child(self.form_select(
                "settings-text",
                "Chart text size",
                options.text_size,
                vec![
                    (PlotTextSize::Standard, "Standard".into()),
                    (PlotTextSize::Large, "Large".into()),
                ],
                cx,
                |app, text_size, _cx| {
                    app.edit_settings_display(|options| options.text_size = text_size)
                },
            ))
            .when(
                !matches!(family, Some(PlotFamily::Summary | PlotFamily::Headphone)),
                |el| {
                    el.child(
                        self.form_select(
                            "settings-paired-arrangement",
                            "Paired plots",
                            options.paired_arrangement,
                            PairedArrangement::ALL
                                .map(|arrangement| (arrangement, arrangement.label().into()))
                                .to_vec(),
                            cx,
                            |app, arrangement, _cx| {
                                app.edit_settings_display(|options| {
                                    options.paired_arrangement = arrangement
                                });
                            },
                        ),
                    )
                },
            )
            .when(family != Some(PlotFamily::Contour), |el| {
                el.child(
                    self.form_select(
                        "settings-legend-position",
                        "Legend position",
                        options.legend_position,
                        LegendPosition::ALL
                            .map(|position| (position, position.label().into()))
                            .to_vec(),
                        cx,
                        |app, position, _cx| {
                            app.edit_settings_display(|options| options.legend_position = position);
                        },
                    ),
                )
            })
            .when(
                matches!(
                    family,
                    None | Some(PlotFamily::Spinorama | PlotFamily::Frequency | PlotFamily::Polar)
                ),
                |el| {
                    el.child(
                        self.form_select(
                            "settings-legend-labels",
                            "Legend labels",
                            options.legend_labels,
                            LegendLabels::ALL
                                .map(|labels| (labels, labels.label().into()))
                                .to_vec(),
                            cx,
                            |app, labels, _cx| {
                                app.edit_settings_display(|options| options.legend_labels = labels)
                            },
                        ),
                    )
                },
            )
            .when(curve, |el| {
                el.child(
                    self.form_select(
                        "settings-line-width",
                        "Curve line width",
                        options.line_width,
                        PlotLineWidth::ALL
                            .map(|width| (width, width.label().into()))
                            .to_vec(),
                        cx,
                        |app, line_width, _cx| {
                            app.edit_settings_display(|options| options.line_width = line_width)
                        },
                    ),
                )
            })
            .when(palette, |el| {
                let theme = cx.theme();
                let defaults = crate::utils::cea2034_colors();
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            self.form_select(
                                "settings-palette",
                                "Curve palette",
                                options.palette,
                                GraphPalette::ALL
                                    .map(|value| (value, value.label().into()))
                                    .to_vec(),
                                cx,
                                |app, palette, _cx| {
                                    app.edit_settings_display(|options| options.palette = palette)
                                },
                            ),
                        )
                        .child(
                            div().flex().gap_1().children(
                                [
                                    "On Axis",
                                    "Listening Window",
                                    "Early Reflections",
                                    "Sound Power",
                                ]
                                .into_iter()
                                .enumerate()
                                .filter_map(|(index, name)| {
                                    let color = options
                                        .palette
                                        .color(index)
                                        .or_else(|| defaults.get(name).copied())?;
                                    Some(
                                        div().size(px(12.0)).rounded_sm().bg(
                                            crate::render::curve_color(
                                                color,
                                                options.palette,
                                                &theme,
                                            )
                                            .to_rgba(),
                                        ),
                                    )
                                }),
                            ),
                        ),
                )
            })
            .when(contour, |el| {
                let scale = options.contour_palette.color_scale();
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            self.form_select(
                                "settings-contour-palette",
                                "Contour color scale",
                                options.contour_palette,
                                super::COLORMAPS
                                    .map(|value| (value, value.label().into()))
                                    .to_vec(),
                                cx,
                                |app, palette, _cx| {
                                    app.edit_settings_display(|options| {
                                        options.contour_palette = palette
                                    })
                                },
                            ),
                        )
                        .child(
                            div()
                                .w(px(64.0))
                                .h(px(10.0))
                                .flex()
                                .rounded_sm()
                                .overflow_hidden()
                                .children((0..=15).map(|index| {
                                    div().flex_1().bg(scale(f64::from(index) / 15.0).to_rgba())
                                })),
                        ),
                )
            })
            .when(contour && options.colorbar, |el| {
                el.child(
                    self.form_select(
                        "settings-scale-length",
                        "Scale length",
                        options.contour_scale_length,
                        ContourScaleLength::ALL
                            .map(|value| (value, value.label().into()))
                            .to_vec(),
                        cx,
                        |app, value, _cx| {
                            app.edit_settings_display(|options| {
                                options.contour_scale_length = value
                            })
                        },
                    ),
                )
                .child(
                    self.form_select(
                        "settings-scale-thickness",
                        "Scale thickness",
                        options.contour_scale_thickness,
                        ContourScaleThickness::ALL
                            .map(|value| (value, value.label().into()))
                            .to_vec(),
                        cx,
                        |app, value, _cx| {
                            app.edit_settings_display(|options| {
                                options.contour_scale_thickness = value
                            })
                        },
                    ),
                )
            })
            .when(frequency, |el| {
                el.child(
                    self.form_select(
                        "settings-smoothing",
                        "Smoothing",
                        options.smooth,
                        SmoothOption::ALL
                            .map(|value| (value, value.label().into()))
                            .to_vec(),
                        cx,
                        |app, smooth, _cx| {
                            app.edit_settings_display(|options| options.smooth = smooth)
                        },
                    ),
                )
                .child(
                    self.form_select(
                        "settings-range",
                        "SPL range",
                        options.spl_range,
                        SplRangeOption::ALL
                            .map(|value| (value, value.label().into()))
                            .to_vec(),
                        cx,
                        |app, spl_range, _cx| {
                            app.edit_settings_display(|options| options.spl_range = spl_range)
                        },
                    ),
                )
            })
            .child(controls(&toggles, cx))
            .when_some(family, |el, family| {
                el.child(
                    Button::new(
                        "settings-reset-family",
                        self.tr(crate::strings::Text::UseAllPlotDefaults),
                    )
                    .disabled(
                        !self
                            .local_state
                            .values()
                            .plot_families
                            .contains_key(&family),
                    )
                    .on_click_event(cx.listener(move |app, _, _, cx| {
                        app.update_plot_preferences(|preferences| {
                            preferences.plot_families.remove(&family);
                            Ok(())
                        });
                        cx.notify();
                    })),
                )
            });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child(self.tr(crate::strings::Text::PlotDisplay)),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .when(!beside, |row| row.flex_col())
                    .child(preview_panel)
                    .child(fields),
            )
    }

    fn render_pinned_settings<T: Clone + PartialEq + 'static>(
        title: &'static str,
        pins: Vec<(T, String)>,
        list: fn(&mut Preferences) -> &mut Vec<T>,
        cx: &mut Context<Self>,
    ) -> Div {
        if pins.is_empty() {
            return div();
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id(title)
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(title)
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .children(pins.iter().enumerate().map(|(position, (pin, label))| {
                let neighbors = [("Move up", -1), ("Move down", 1)];
                let moves: Vec<_> = neighbors
                    .into_iter()
                    .filter_map(|(action, direction)| {
                        let target = position.checked_add_signed(direction)?;
                        let neighbor = pins.get(target)?.0.clone();
                        let pin = pin.clone();
                        let id = format!("pin-{action}-{label}");
                        Some(Self::plot_control_action(
                            id.clone(),
                            Button::new(id, action),
                            format!("{action} {label}"),
                            cx,
                            move |app, _, cx| {
                                app.change_graph_pins(
                                    |preferences| {
                                        let pins = list(preferences);
                                        if let Some(from) =
                                            pins.iter().position(|item| item == &pin)
                                            && let Some(to) =
                                                pins.iter().position(|item| item == &neighbor)
                                            && (to as isize - from as isize).signum() == direction
                                        {
                                            pins.swap(from, to);
                                        }
                                    },
                                    cx,
                                );
                            },
                        ))
                    })
                    .collect();
                let pin = pin.clone();
                let destination = pin.clone();
                let name = label.clone();
                let id = format!("pin-remove-{label}");
                div()
                    .id((title, position))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .on_drop(cx.listener(move |app, origin: &T, _, cx| {
                        app.change_graph_pins(
                            |preferences| {
                                let pins = list(preferences);
                                if let Some(from) = pins.iter().position(|item| item == origin)
                                    && let Some(to) =
                                        pins.iter().position(|item| item == &destination)
                                    && from != to
                                {
                                    let moved = pins.remove(from);
                                    pins.insert(to, moved);
                                }
                            },
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .id(("drag-pin", position))
                            .cursor(gpui::CursorStyle::OpenHand)
                            .p_2()
                            .text_color(cx.theme().text_secondary)
                            .child("⠿")
                            .on_drag(pin.clone(), move |_, _, _, cx| {
                                cx.new(|_| PinDragPreview(name.clone()))
                            }),
                    )
                    .child(div().flex_1().min_w(px(110.0)).child(label.clone()))
                    .children(moves)
                    .child(Self::plot_control_action(
                        id.clone(),
                        Button::new(id, "Unpin"),
                        format!("Unpin {label}"),
                        cx,
                        move |app, _, cx| {
                            app.change_graph_pins(
                                |preferences| list(preferences).retain(|known| known != &pin),
                                cx,
                            );
                        },
                    ))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::navigation::Page;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, size};

    #[gpui::test]
    async fn fresh_preferences_default_to_light_theme(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Browse;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(800.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        window
            .update(&mut cx, |_, _, cx| {
                assert_eq!(cx.theme().variant, ThemeVariant::Light);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn phone_settings_apply_and_persist_theme_and_plot_text(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Browse;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        for selector in [
            "open-root-menu",
            "open-settings",
            "settings-appearance",
            "settings-theme-Light",
            "navigation-back",
            "settings-charts",
            "settings-preset-1",
        ] {
            let position = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        }
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            for label in [
                "Navigate path: Charts",
                "Large text",
                "Save plot preset",
                "Reset chart defaults",
            ] {
                assert!(tree.contains(&format!("\"{label}\"")), "{label}: {tree}");
            }
        }
        window
            .update(&mut cx, |app, _, cx| {
                assert_eq!(app.page, Page::Settings);
                assert_eq!(cx.theme().variant, ThemeVariant::Light);
                assert_eq!(app.graph_options.text_size, PlotTextSize::Large);
            })
            .unwrap();
        let restored = LocalState::open(Some(directory.path()));
        assert_eq!(restored.values().appearance, Some(Appearance::Light));
        assert_eq!(
            restored.values().graph_options.unwrap().text_size,
            PlotTextSize::Large
        );
    }

    #[gpui::test]
    async fn theme_variant_and_language_apply_and_persist(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Settings;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let position = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        let pick = |cx: &mut VisualTestContext, trigger: &'static str, downs: usize| {
            click(cx, trigger);
            for _ in 0..downs {
                cx.simulate_keystrokes("down");
                cx.run_until_parked();
            }
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
        };
        click(&mut cx, "settings-appearance");
        // Theme choices: Auto, then ThemeVariant::all (Dark, Light, Midnight).
        pick(&mut cx, "settings-theme-variant-trigger", 3);
        window
            .update(&mut cx, |_, _, cx| {
                assert_eq!(cx.theme().variant, ThemeVariant::Midnight);
            })
            .unwrap();
        click(&mut cx, "navigation-back");
        click(&mut cx, "settings-units-language");
        pick(&mut cx, "settings-language-trigger", 1);
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.language, gpui_ui_kit::i18n::Language::French);
                assert_eq!(app.tr(crate::strings::Text::Speakers), "Enceintes");
            })
            .unwrap();
        let restored = LocalState::open(Some(directory.path()));
        assert_eq!(restored.values().theme.as_deref(), Some("Midnight"));
        assert_eq!(restored.values().language.as_deref(), Some("fr"));
    }

    #[gpui::test]
    async fn downloads_follow_brands_and_reports_new_speakers(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.open_saved_category(super::super::navigation::SavedCategory::Downloads);
            app.catalog = Some(serde_json::from_str(crate::analytics::FIXTURE).unwrap());
            app.catalog_load = crate::types::LoadState::Loaded;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(900.0), px(1000.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-offline-packs").is_some());
        // Follow brand "A" (fixture speakers are "A Pair" etc.).
        let at = cx
            .debug_bounds("follow-brand-0")
            .expect("brand toggle")
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("pack-new-count").is_some());
        assert!(cx.debug_bounds("settings-download-pack").is_some());
        let restored = LocalState::open(Some(directory.path()));
        assert!(!restored.values().followed_brands.is_empty());
    }

    #[gpui::test]
    async fn named_plot_preset_restores_family_defaults_after_restart(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let click = |cx: &mut VisualTestContext, selector: &'static str| {
            let position = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Settings;
            app.settings.category = Some(SettingsCategory::Charts);
            app.edit_plot_defaults(None, |options| options.text_size = PlotTextSize::Large);
            app.edit_plot_defaults(Some(PlotFamily::Frequency), |options| {
                options.phase_wrap = false;
                options.paired_arrangement = PairedArrangement::Stacked;
            });
            app.edit_plot_defaults(Some(PlotFamily::Contour), |options| {
                options.contour_bands = true;
            });
            app.settings.preset_name = "Review charts".into();
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut phone = VisualTestContext::from_window(window.into(), cx);
        phone.run_until_parked();
        click(&mut phone, "settings-save-preset");
        click(&mut phone, "settings-preset-0");
        window
            .update(&mut phone, |app, _, _| {
                app.edit_plot_defaults(Some(PlotFamily::Frequency), |options| {
                    options.phase_wrap = true;
                    options.paired_arrangement = PairedArrangement::SideBySide;
                });
                app.edit_plot_defaults(Some(PlotFamily::Contour), |options| {
                    options.contour_bands = false;
                });
                app.edit_plot_defaults(Some(PlotFamily::Headphone), |options| options.grid = false);
            })
            .unwrap();

        let restored = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Settings;
            app
        });
        cx.simulate_window_resize(restored.into(), size(px(390.0), px(844.0)));
        let mut phone = VisualTestContext::from_window(restored.into(), cx);
        phone.run_until_parked();
        click(&mut phone, "settings-charts");
        click(&mut phone, "settings-user-preset-0");
        restored
            .update(&mut phone, |app, _, _| {
                assert_eq!(app.graph_options.text_size, PlotTextSize::Large);
                assert!(!app.plot_defaults(PlotFamily::Frequency).phase_wrap);
                assert_eq!(
                    app.plot_defaults(PlotFamily::Frequency).paired_arrangement,
                    PairedArrangement::Stacked
                );
                assert!(app.plot_defaults(PlotFamily::Contour).contour_bands);
                assert!(app.plot_defaults(PlotFamily::Headphone).grid);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn phone_frequency_settings_persist_phase_defaults(cx: &mut TestAppContext) {
        cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Settings;
            app.settings.category = Some(SettingsCategory::Charts);
            app.settings.family = Some(PlotFamily::Frequency);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-preview-phase").is_some());
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: gpui::point(px(195.0), px(422.0)),
            delta: gpui::ScrollDelta::Lines(gpui::Point::new(0.0, -12.0)),
            ..Default::default()
        });
        cx.run_until_parked();
        for selector in ["Wrap phase", "Remove estimated delay", "Phase"] {
            let position = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        }
        assert!(cx.debug_bounds("settings-preview-phase").is_none());
        assert!(cx.debug_bounds("Wrap phase").is_none());
        let restored = LocalState::open(Some(directory.path()));
        let base = restored.values().graph_options.unwrap_or_default();
        let family = restored.values().plot_families[&PlotFamily::Frequency].apply(base);
        assert!(base.phase && base.phase_wrap && base.phase_remove_delay);
        assert!(!family.phase && !family.phase_wrap && !family.phase_remove_delay);
    }

    #[gpui::test]
    async fn plot_family_previews_fit_the_phone_and_follow_family_defaults(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Settings;
            app.settings.category = Some(SettingsCategory::Charts);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        for family in PlotFamily::ALL {
            window
                .update(&mut cx, |app, _, cx| {
                    app.settings.family = Some(family);
                    app.edit_settings_display(|options| options.text_size = PlotTextSize::Large);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
            let bounds = cx
                .debug_bounds("settings-plot-preview")
                .unwrap_or_else(|| panic!("{}", family.label()));
            assert!(bounds.right() <= px(390.0), "{} {bounds:?}", family.label());
            assert_eq!(
                cx.debug_bounds("settings-paired-arrangement-trigger")
                    .is_some(),
                !matches!(family, PlotFamily::Summary | PlotFamily::Headphone),
            );
            match family {
                PlotFamily::Contour => assert!(cx.debug_bounds("settings-contour-field").is_some()),
                PlotFamily::Summary => assert!(cx.debug_bounds("statistics-chart").is_some()),
                _ => {}
            }
        }
        window
            .update(&mut cx, |app, _, cx| {
                app.settings.family = Some(PlotFamily::Contour);
                app.edit_settings_display(|options| options.colorbar = true);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-contour-scale").is_some());
        let initial_scale = cx.debug_bounds("contour-colorbar-gradient").unwrap();
        window
            .update(&mut cx, |app, _, cx| {
                app.edit_settings_display(|options| {
                    options.contour_scale_length = ContourScaleLength::Percent40;
                    options.contour_scale_thickness = ContourScaleThickness::Px32;
                });
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let scale = cx.debug_bounds("contour-colorbar-gradient").unwrap();
        assert!(
            (f32::from(scale.size.width) - f32::from(initial_scale.size.width) * 0.4).abs() < 1.0
        );
        assert_eq!(scale.size.height, px(32.0));
        if let Some(tree) = window
            .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
            .unwrap()
        {
            assert!(tree.contains("Color scale legend, on"), "{tree}");
        }
        window
            .update(&mut cx, |app, _, cx| {
                app.edit_settings_display(|options| options.colorbar = false);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-contour-scale").is_none());
        assert!(cx.debug_bounds("settings-contour-field").is_some());
        let preview = cx.debug_bounds("settings-plot-preview").unwrap();
        let text_size = cx.debug_bounds("settings-text-trigger").unwrap();
        assert!(preview.bottom() <= text_size.top());
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        cx.run_until_parked();
        let preview = cx.debug_bounds("settings-plot-preview").unwrap();
        let text_size = cx.debug_bounds("settings-text-trigger").unwrap();
        let scope = cx.debug_bounds("settings-plot-scope-trigger").unwrap();
        let columns = cx.debug_bounds("settings-gallery-columns-trigger").unwrap();
        assert!(preview.right() < text_size.left());
        assert_eq!(scope.left(), columns.left());
        assert!(text_size.right() <= px(1200.0));
        if let Some(tree) = window
            .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
            .unwrap()
        {
            assert!(tree.contains("Color scale legend, off"), "{tree}");
        }
    }
}
