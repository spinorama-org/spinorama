use super::SpinoramaApp;
use super::text_input::with_software_keyboard;
use crate::preferences::{Appearance, GalleryColumns, PlotFamily, PlotPreset, Preferences, Units};
use crate::types::{
    ContourScaleLength, ContourScaleThickness, GRAPH_CATALOG, GraphDisplayOptions, GraphPalette,
    LegendLabels, LegendPosition, PairedArrangement, PlotLineWidth, PlotTextSize, SmoothOption,
    SplRangeOption,
};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Subscription, Window, WindowAppearance, div, px};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::{ThemeExt, ThemeState, ThemeVariant};
use gpui_ui_kit::{Button, ButtonSet, ButtonSetOption, ButtonSetSize, ButtonVariant, Input};

#[derive(Default)]
pub(super) struct Settings {
    preset_name: String,
    pub(super) notice: Option<String>,
    family: Option<PlotFamily>,
    preview_family: Option<PlotFamily>,
    appearance_observer: Option<Subscription>,
    pack_downloading: bool,
    pack_status: Option<String>,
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
            if cx
                .try_global::<ThemeState>()
                .is_none_or(|current| current.theme.variant != variant || current.follow_system)
            {
                let mut theme = ThemeState::with_variant(variant);
                theme.set_follow_system(false);
                cx.set_global(theme);
            }
            return;
        }
        let Some(appearance) = self.local_state.values().appearance else {
            return;
        };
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
        if let Some(current) = cx.try_global::<ThemeState>() {
            if current.theme.variant == variant && current.follow_system == system {
                return;
            }
        }
        let mut theme = ThemeState::with_variant(variant);
        theme.set_follow_system(system);
        cx.set_global(theme);
    }

    fn settings_display(&self) -> GraphDisplayOptions {
        self.settings
            .family
            .map_or(self.graph_options, |family| self.plot_defaults(family))
    }

    fn edit_settings_display(&mut self, edit: impl FnOnce(&mut GraphDisplayOptions)) {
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

    fn render_offline_packs(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let theme = cx.theme();
        let values = self.local_state.values();
        let followed = &values.followed_brands;
        let new_count = self.new_followed_speakers().len();
        let brands: Vec<String> = {
            let mut brands: Vec<String> = self
                .catalog
                .iter()
                .flat_map(|catalog| catalog.summaries().map(|s| s.brand.to_owned()))
                .collect();
            brands.sort();
            brands.dedup();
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
                                let _ = app.local_state.update(|preferences| {
                                    if value {
                                        if !preferences.followed_brands.contains(&toggle_brand) {
                                            preferences.followed_brands.push(toggle_brand.clone());
                                        }
                                    } else {
                                        preferences.followed_brands.retain(|b| b != &toggle_brand);
                                    }
                                    Ok(())
                                });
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
                            if self.settings.pack_downloading {
                                "Downloading…"
                            } else {
                                self.tr(crate::strings::Text::DownloadOfflinePack)
                            },
                        )
                        .on_click_event(cx.listener(
                            |app, _, window, cx| {
                                app.download_offline_pack(window, cx);
                            },
                        )),
                    ),
            )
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
    }

    /// Warms the picture cache for every speaker of followed
    /// brands. Already-cached pictures are served from disk, so
    /// re-running only fetches what changed (delta sync).
    fn download_offline_pack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.pack_downloading {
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
        let assets = self.public_assets();
        self.settings.pack_downloading = true;
        self.settings.pack_status = Some(format!("Downloading {} speakers…", names.len()));
        cx.notify();
        cx.spawn_in(window, async move |app, cx| {
            let total = names.len();
            let (mut downloaded, mut cached, mut failed) = (0usize, 0usize, 0usize);
            let mut fetched_names: Vec<String> = Vec::new();
            for (index, name) in names.into_iter().enumerate() {
                let url = super::navigation::speaker_picture_url(&name);
                match assets.picture(url).await {
                    Ok(picture) => {
                        if picture.saved {
                            cached += 1;
                        } else {
                            downloaded += 1;
                        }
                        fetched_names.push(name);
                    }
                    Err(_) => failed += 1,
                }
                if (index + 1) % 10 == 0 || index + 1 == total {
                    let status =
                        format!("Downloading {} of {total} speakers…", index + 1);
                    let _ = app.update(cx, |app, cx| {
                        app.settings.pack_status = Some(status);
                        cx.notify();
                    });
                }
            }
            let _ = app.update(cx, |app, cx| {
                app.settings.pack_downloading = false;
                let _ = app.local_state.update(|preferences| {
                    for name in &fetched_names {
                        if !preferences.seen_speakers.contains(name) {
                            preferences.seen_speakers.push(name.clone());
                        }
                    }
                    Ok(())
                });
                app.settings.pack_status = Some(format!(
                    "Pack up to date: {downloaded} downloaded, {cached} already offline, {failed} failed."
                ));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let design = cx.design();
        let theme = cx.theme();
        let options = self.graph_options;
        let appearance = self.local_state.values().appearance;
        let editor = cx.entity().downgrade();
        let submit = editor.clone();
        let title = |label: &'static str| {
            div()
                .id(label)
                .role(Role::Heading)
                .aria_label(label)
                .aria_level(2)
                .font_weight(FontWeight::BOLD)
                .child(label)
                .text_color(theme.text_primary)
        };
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
        let body = div()
            .flex()
            .flex_col()
            .gap(px(design.spacing.section_gap))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(title(self.tr(crate::strings::Text::Appearance)))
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
                                .and_then(|current| {
                                    THEMES
                                        .iter()
                                        .find(|(choice, _)| *choice == current)
                                        .map(|(_, name)| *name)
                                })
                                .unwrap_or_default();
                            let entity = cx.entity().clone();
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
                                        .debug_selector(move || format!("settings-theme-{name}"))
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
                                })
                        },
                    )
                    .child(
                        self.choose(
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
                    )
                    .child(
                        self.choose(
                            "settings-language",
                            self.tr(crate::strings::Text::Language),
                            self.language,
                            gpui_ui_kit::i18n::Language::all()
                                .iter()
                                .map(|language| (*language, language.native_name().to_string()))
                                .collect(),
                            cx,
                            |app, language, cx| app.set_language(language, cx),
                        ),
                    ),
            )
            .child(self.render_offline_packs(cx))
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
            .when(!cfg!(target_family = "wasm"), |el| {
                el.child(
                    self.choose(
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
                self.choose(
                    "settings-plot-scope",
                    "Plot defaults for",
                    self.settings.family,
                    std::iter::once((None, "All plots".into()))
                        .chain(PlotFamily::ALL.map(|family| (Some(family), family.label().into())))
                        .collect(),
                    cx,
                    |app, family, _cx| {
                        app.settings.family = family;
                        app.settings.notice = None;
                    },
                ),
            )
            .when(self.settings.family.is_none(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(title(self.tr(crate::strings::Text::PlotPresets)))
                        .child(
                            div().flex().flex_wrap().gap_2().children(
                                builtins
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (name, preset))| {
                                        let selected = options == preset;
                                        Self::plot_control_action(
                                            format!("settings-preset-{index}"),
                                            Button::new(name, name)
                                                .variant(ButtonVariant::Secondary)
                                                .selected(selected),
                                            name,
                                            cx,
                                            move |app, _, _| {
                                                app.edit_plot_defaults(None, |options| {
                                                    *options = preset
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
                        .child(with_software_keyboard(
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
                        ))
                        .child(Self::plot_control_action(
                            "settings-save-preset",
                            Button::new(
                                "settings-save-preset",
                                self.tr(crate::strings::Text::SavePlotPreset),
                            )
                            .full_width(true),
                            "Save plot preset",
                            cx,
                            |app, _, _| app.save_plot_preset(),
                        )),
                )
            })
            .child(self.render_plot_settings(cx))
            .child(self.choose(
                "settings-units",
                self.tr(crate::strings::Text::SpecificationUnits),
                self.local_state.values().units,
                vec![
                    (Units::Metric, "Metric".into()),
                    (Units::Imperial, "Imperial".into()),
                ],
                cx,
                |app, units, _cx| {
                    app.update_plot_preferences(|preferences| {
                        preferences.units = units;
                        Ok(())
                    });
                },
            ))
            .when_some(
                self.settings
                    .notice
                    .as_ref()
                    .or(self.local_state.load_error.as_ref()),
                |el, status| el.child(div().text_color(theme.text_secondary).child(status.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Self::plot_control_action(
                        "settings-help",
                        Button::new("settings-help", self.tr(crate::strings::Text::HelpAndLinks)),
                        "Help and links",
                        cx,
                        |app, _, cx| app.open_help(cx),
                    ))
                    .child(Self::plot_control_action(
                        "settings-reset",
                        Button::new(
                            "settings-reset",
                            self.tr(crate::strings::Text::ResetAppearanceAndPlots),
                        ),
                        "Reset appearance and plots",
                        cx,
                        |app, _, _| {
                            let defaults = GraphDisplayOptions::default();
                            app.update_plot_preferences(|preferences| {
                                preferences.appearance = Some(Appearance::System);
                                preferences.graph_options = Some(defaults);
                                preferences.plot_families.clear();
                                preferences.pinned_graphs.clear();
                                preferences.pinned_headphone_graphs.clear();
                                preferences.units = Units::Metric;
                                preferences.gallery_columns = GalleryColumns::default();
                                Ok(())
                            });
                            if app.settings.notice.is_none() {
                                app.settings.family = None;
                                app.reset_speaker_graph_view();
                            }
                        },
                    )),
            );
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
                    .overflow_y_scroll()
                    .p(px(design.spacing.card_padding))
                    .child(body),
            )
    }

    fn render_plot_settings(&self, cx: &mut Context<Self>) -> Div {
        let family = self.settings.family;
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
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child(self.tr(crate::strings::Text::PlotDisplay)),
            )
            .when(family.is_none(), |el| {
                el.child(
                    self.choose(
                        "settings-preview-graph",
                        "Preview graph",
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
                self.content_width.min(720.0),
                cx,
            ))
            .when(preview == PlotFamily::Frequency, |el| {
                el.child(controls(&phase_controls, cx))
            })
            .child(self.choose(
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
                        self.choose(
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
                    self.choose(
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
                        self.choose(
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
                    self.choose(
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
                el.child(
                    self.choose(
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
            })
            .when(contour, |el| {
                el.child(
                    self.choose(
                        "settings-contour-palette",
                        "Contour color scale",
                        options.contour_palette,
                        super::COLORMAPS
                            .map(|value| (value, value.label().into()))
                            .to_vec(),
                        cx,
                        |app, palette, _cx| {
                            app.edit_settings_display(|options| options.contour_palette = palette)
                        },
                    ),
                )
            })
            .when(contour && options.colorbar, |el| {
                el.child(
                    self.choose(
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
                    self.choose(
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
                    self.choose(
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
                    self.choose(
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
            })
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
                let id = format!("pin-remove-{label}");
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(120.0)).child(label.clone()))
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
        for selector in ["open-settings", "settings-theme-Light", "settings-preset-1"] {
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
                "Appearance",
                "System",
                "Light",
                "Dark",
                "Large text",
                "Save plot preset",
                "Help and links",
                "Reset appearance and plots",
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
        // Theme choices: Auto, then ThemeVariant::all (Dark, Light, Midnight).
        pick(&mut cx, "settings-theme-variant-trigger", 3);
        window
            .update(&mut cx, |_, _, cx| {
                assert_eq!(cx.theme().variant, ThemeVariant::Midnight);
            })
            .unwrap();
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
    async fn offline_pack_follows_brands_and_reports_new_speakers(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app =
                SpinoramaApp::with_local_state(LocalState::open(Some(directory.path())), cx);
            app.page = Page::Settings;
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
                .expect(family.label());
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
        if let Some(tree) = window
            .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
            .unwrap()
        {
            assert!(tree.contains("Color scale legend, off"), "{tree}");
        }
    }
}
