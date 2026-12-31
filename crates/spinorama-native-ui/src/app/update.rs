//! Application update state, Settings card, startup check, and SBOM-verified
//! download dialog powered by `simple-update`.

use super::SpinoramaApp;
use crate::preferences::UpdatePreferences;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FocusHandle, FontWeight, Role, Stateful, div, px, rems, rgba};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSet, ButtonSetOption, ButtonSetSize, ButtonSize, ButtonVariant};
use simple_update::{
    DEFAULT_MANIFEST_URL, TrustedKeySet, UpdateAvailability, UpdateCheckConfig, UpdateSource,
    check_for_update, download_and_verify, write_verified_package,
};
use std::path::PathBuf;

/// Canonical app ID used inside `https://www.spinorama.org/updates.json`.
pub(super) const APP_ID: &str = "spinorama";
/// Default GitHub repository used when `updates.json` is unreachable or source is set to GitHub.
pub(super) const DEFAULT_GITHUB_REPO: &str = "spinorama-org/spinorama";
/// Current running application version.
pub(super) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Built-in production Ed25519 verifying key ID for `updates.json` SBOM verification.
pub(super) const DEFAULT_UPDATE_PUBKEY_ID: &str = "spinorama-2026";
/// Built-in production Ed25519 verifying key (32-byte lowercase hex) for `spinorama-2026`.
pub(super) const DEFAULT_UPDATE_PUBKEY_HEX: &str =
    "afe48530725352d45203e7fd4da2e0178b58f7e3a68f2f991bd6a55edfb6ccc6";

/// Status of the background update checker and SBOM verifier.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum UpdateCheckStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Downloading(String),
    ReadyToInstall {
        version: String,
        package_path: String,
    },
    Error(String),
}

/// Persisted-friendly + transient UI state for `simple-update`.
#[derive(Debug, Clone)]
pub(super) struct AppUpdateState {
    pub(super) auto_check_updates: bool,
    pub(super) skipped_version: Option<String>,
    pub(super) manifest_url: String,
    pub(super) source: UpdateSource,
    pub(super) status: UpdateCheckStatus,
    pub(super) availability: Option<UpdateAvailability>,
    pub(super) popup_open: bool,
    pub(super) startup_check_done: bool,
    pub(super) dialog_focus: Option<FocusHandle>,
}

impl Default for AppUpdateState {
    fn default() -> Self {
        Self {
            auto_check_updates: true,
            skipped_version: None,
            manifest_url: DEFAULT_MANIFEST_URL.to_string(),
            source: UpdateSource::Manifest,
            status: UpdateCheckStatus::Idle,
            availability: None,
            popup_open: false,
            startup_check_done: false,
            dialog_focus: None,
        }
    }
}

impl AppUpdateState {
    /// Restore persisted update preferences from `Preferences.updates`.
    #[must_use]
    pub(super) fn from_preferences(prefs: &UpdatePreferences, focus: FocusHandle) -> Self {
        let manifest_url = if prefs.manifest_url.trim().is_empty() {
            DEFAULT_MANIFEST_URL.to_string()
        } else {
            prefs.manifest_url.clone()
        };
        Self {
            auto_check_updates: prefs.auto_check,
            skipped_version: prefs.skipped_version.clone(),
            manifest_url,
            source: Self::parse_source(&prefs.source),
            dialog_focus: Some(focus),
            ..Self::default()
        }
    }

    /// Build a [`simple_update::UpdateCheckConfig`] from the current preferences.
    #[must_use]
    pub(super) fn check_config(&self) -> UpdateCheckConfig {
        UpdateCheckConfig::new(APP_ID, CURRENT_VERSION)
            .with_manifest_url(self.manifest_url.clone())
            .with_github_repo(DEFAULT_GITHUB_REPO)
            .with_skipped_version(self.skipped_version.clone())
            .with_source(self.source)
    }

    /// Return trusted Ed25519 public keys used to verify SBOM signatures before install.
    ///
    /// Always embeds the production `spinorama-2026` Ed25519 public key and also
    /// loads optional compile-time rotation/override keys from
    /// `SPINORAMA_UPDATE_PUBKEY_ID` / `SPINORAMA_UPDATE_PUBKEY_HEX` (falling back
    /// to `SOTF_UPDATE_PUBKEY_ID` / `SOTF_UPDATE_PUBKEY_HEX`). Packages signed by
    /// any untrusted key are rejected fail-closed by `verify_sbom_and_package`.
    #[must_use]
    pub(super) fn trusted_keys() -> TrustedKeySet {
        let mut keys = TrustedKeySet::new();
        let _ = keys.add_hex_key(DEFAULT_UPDATE_PUBKEY_ID, DEFAULT_UPDATE_PUBKEY_HEX);
        if let (Some(id), Some(hex_key)) = (
            option_env!("SPINORAMA_UPDATE_PUBKEY_ID"),
            option_env!("SPINORAMA_UPDATE_PUBKEY_HEX"),
        ) {
            let _ = keys.add_hex_key(id, hex_key);
        } else if let (Some(id), Some(hex_key)) = (
            option_env!("SOTF_UPDATE_PUBKEY_ID"),
            option_env!("SOTF_UPDATE_PUBKEY_HEX"),
        ) {
            let _ = keys.add_hex_key(id, hex_key);
        }
        keys
    }

    /// Parse a saved source preference string (`"github"` vs `"manifest"`).
    #[must_use]
    pub(super) fn parse_source(raw: &str) -> UpdateSource {
        if raw.eq_ignore_ascii_case("github") {
            UpdateSource::Github
        } else {
            UpdateSource::Manifest
        }
    }

    /// Serialize the source preference string for `UpdatePreferences`.
    #[must_use]
    pub(super) const fn source_key(source: UpdateSource) -> &'static str {
        match source {
            UpdateSource::Manifest => "manifest",
            UpdateSource::Github => "github",
        }
    }

    /// Whether the currently discovered update has a downloadable platform package
    /// that this OS is permitted to stage locally (disabled on iOS App Store builds).
    #[must_use]
    pub(super) fn can_download_package(&self) -> bool {
        !cfg!(target_os = "ios")
            && self
                .availability
                .as_ref()
                .is_some_and(|avail| avail.update_available && avail.package.is_some())
    }

    /// Human-readable status summary for Settings -> About and the update dialog.
    #[must_use]
    pub(super) fn status_summary(&self) -> String {
        match &self.status {
            UpdateCheckStatus::Idle => format!("Current version: v{CURRENT_VERSION}"),
            UpdateCheckStatus::Checking => "Checking for updates…".to_string(),
            UpdateCheckStatus::UpToDate => format!("Up to date (v{CURRENT_VERSION})"),
            UpdateCheckStatus::Available(ver) => format!("New version available: v{ver}"),
            UpdateCheckStatus::Downloading(ver) => {
                format!("Downloading and verifying SBOM for v{ver}…")
            }
            UpdateCheckStatus::ReadyToInstall {
                version,
                package_path,
            } => format!("Verified v{version} staged at {package_path}"),
            UpdateCheckStatus::Error(err) => format!("Update check/verification failed: {err}"),
        }
    }
}

/// Perform a blocking update check (intended to run on a background executor).
pub(super) fn perform_update_check(
    config: &UpdateCheckConfig,
) -> Result<UpdateAvailability, String> {
    check_for_update(config).map_err(|e| e.to_string())
}

/// Download the package and SBOM, enforce full SHA-256 + Ed25519 signature +
/// SBOM digest binding verification, and stage the verified files on disk.
pub(super) fn perform_verified_download(
    availability: &UpdateAvailability,
    trusted_keys: &TrustedKeySet,
) -> Result<(PathBuf, PathBuf), String> {
    let artifact =
        download_and_verify(availability, trusted_keys, 60).map_err(|e| e.to_string())?;
    let filename = availability
        .package
        .as_ref()
        .and_then(|p| p.url.rsplit('/').next())
        .filter(|s| !s.is_empty())
        .unwrap_or("spinorama-update.bin");
    let stage_dir = std::env::temp_dir().join("spinorama-updates");
    write_verified_package(&artifact, &stage_dir, filename).map_err(|e| e.to_string())
}

impl SpinoramaApp {
    /// Run a silent startup update check once if online and enabled in preferences.
    pub(super) fn maybe_check_updates_on_startup(&mut self, cx: &mut Context<Self>) {
        if self.online_requests && self.update.auto_check_updates && !self.update.startup_check_done
        {
            self.trigger_update_check(true, cx);
        }
    }

    /// Spawn a background update check using `simple-update`.
    /// When `open_popup_if_available` is true (startup), opens the modal dialog only
    /// if a newer stable release exists and was not explicitly skipped.
    pub(super) fn trigger_update_check(
        &mut self,
        open_popup_if_available: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            self.update.status,
            UpdateCheckStatus::Checking | UpdateCheckStatus::Downloading(_)
        ) {
            return;
        }
        self.update.startup_check_done = true;
        self.update.status = UpdateCheckStatus::Checking;
        let cfg = self.update.check_config();
        let background = cx.background_executor().clone();
        cx.notify();

        cx.spawn(async move |app, cx| {
            let result = background
                .spawn(async move { perform_update_check(&cfg) })
                .await;
            let _ = app.update(cx, |this, cx| {
                this.apply_update_check_result(result, open_popup_if_available, cx);
            });
        })
        .detach();
    }

    fn apply_update_check_result(
        &mut self,
        result: Result<UpdateAvailability, String>,
        open_popup_if_available: bool,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(avail) if avail.update_available => {
                let ver = avail.latest_version.clone();
                let should_popup = open_popup_if_available && !avail.skipped;
                self.update.status = UpdateCheckStatus::Available(ver);
                self.update.availability = Some(avail);
                if should_popup {
                    self.close_transient_overlays();
                    self.update.popup_open = true;
                }
            }
            Ok(_) => {
                self.update.status = UpdateCheckStatus::UpToDate;
                self.update.availability = None;
            }
            Err(err) => {
                // On silent startup checks, record the error for Settings -> About
                // without popping a modal.
                self.update.status = UpdateCheckStatus::Error(err);
            }
        }
        cx.notify();
    }

    /// Download the available package and SBOM, failing closed if SHA-256,
    /// Ed25519 signature, or SBOM digest binding fails.
    pub(super) fn trigger_update_download(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update.status, UpdateCheckStatus::Downloading(_)) {
            return;
        }
        let Some(avail) = self.update.availability.clone() else {
            self.update.status =
                UpdateCheckStatus::Error("No downloadable update metadata available.".into());
            cx.notify();
            return;
        };
        let ver = avail.latest_version.clone();
        self.update.status = UpdateCheckStatus::Downloading(ver.clone());
        let keys = AppUpdateState::trusted_keys();
        let background = cx.background_executor().clone();
        cx.notify();

        cx.spawn(async move |app, cx| {
            let result = background
                .spawn(async move { perform_verified_download(&avail, &keys) })
                .await;
            let _ = app.update(cx, |this, cx| {
                match result {
                    Ok((pkg_path, _sbom_path)) => {
                        let path_str = pkg_path.display().to_string();
                        this.update.status = UpdateCheckStatus::ReadyToInstall {
                            version: ver,
                            package_path: path_str,
                        };
                    }
                    Err(err) => {
                        this.update.status = UpdateCheckStatus::Error(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn skip_current_update(&mut self, cx: &mut Context<Self>) {
        let version = self
            .update
            .availability
            .as_ref()
            .map(|avail| avail.latest_version.clone());
        if let Some(version) = version {
            self.update.skipped_version = Some(version.clone());
            self.settings.notice = self
                .local_state
                .update(|preferences| {
                    preferences.updates.skipped_version = Some(version);
                    Ok(())
                })
                .err();
        }
        self.update.popup_open = false;
        cx.notify();
    }

    pub(super) fn set_auto_check_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.update.auto_check_updates = enabled;
        self.settings.notice = self
            .local_state
            .update(|preferences| {
                preferences.updates.auto_check = enabled;
                Ok(())
            })
            .err();
        cx.notify();
    }

    pub(super) fn set_update_source(&mut self, source: UpdateSource, cx: &mut Context<Self>) {
        self.update.source = source;
        let key = AppUpdateState::source_key(source).to_string();
        self.settings.notice = self
            .local_state
            .update(|preferences| {
                preferences.updates.source = key;
                Ok(())
            })
            .err();
        cx.notify();
    }

    /// Render the Software Updates card inside `Settings -> About`.
    pub(super) fn render_update_settings_card(
        &self,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = cx.theme();
        let ds = cx.design();
        let u = &self.update;
        let checking = matches!(u.status, UpdateCheckStatus::Checking);
        let downloading = matches!(u.status, UpdateCheckStatus::Downloading(_));
        let can_download = u.can_download_package();
        let release_url = u
            .availability
            .as_ref()
            .filter(|a| a.update_available)
            .and_then(|a| a.release_notes_url.clone());
        let source_key = AppUpdateState::source_key(u.source);
        let auto_key = if u.auto_check_updates { "on" } else { "off" };
        let app_auto = cx.entity().clone();
        let app_source = cx.entity().clone();

        div()
            .id("settings-software-updates")
            .debug_selector(|| "settings-software-updates".into())
            .flex()
            .flex_col()
            .gap(px(ds.spacing.control_gap))
            .p(px(ds.spacing.card_padding))
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child("Software updates"),
            )
            .child(
                div()
                    .id("settings-update-status")
                    .debug_selector(|| "settings-update-status".into())
                    .text_sm()
                    .text_color(match &u.status {
                        UpdateCheckStatus::Error(_) => theme.error,
                        UpdateCheckStatus::ReadyToInstall { .. } => theme.accent,
                        _ => theme.text_secondary,
                    })
                    .child(u.status_summary()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(format!("Feed: {}", u.manifest_url)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .child(Self::plot_control_action(
                        "settings-check-updates",
                        Button::new(
                            "settings-check-updates",
                            if checking {
                                "Checking…"
                            } else {
                                "Check for updates"
                            },
                        )
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Sm)
                        .disabled(checking || downloading),
                        "Check for updates",
                        cx,
                        |app, _, cx| app.trigger_update_check(false, cx),
                    ))
                    .when(can_download, |row| {
                        row.child(Self::plot_control_action(
                            "settings-install-update",
                            Button::new(
                                "settings-install-update",
                                if downloading {
                                    "Verifying…"
                                } else {
                                    "Update now"
                                },
                            )
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm)
                            .disabled(downloading),
                            "Download and verify update",
                            cx,
                            |app, _, cx| app.trigger_update_download(cx),
                        ))
                    })
                    .when_some(release_url, |row, url| {
                        row.child(
                            Button::new("settings-view-release", "View release ↗")
                                .variant(ButtonVariant::Secondary)
                                .size(ButtonSize::Sm)
                                .aria_label("View release notes (external)")
                                .on_click(move |_, cx| crate::links::open_website(&url, cx)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(ds.spacing.section_gap))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(ds.spacing.control_gap))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.text_secondary)
                                    .child("Check at startup"),
                            )
                            .child(
                                ButtonSet::new("settings-auto-check-updates")
                                    .options(vec![
                                        ButtonSetOption::new("on", "On"),
                                        ButtonSetOption::new("off", "Off"),
                                    ])
                                    .selected(auto_key)
                                    .size(ButtonSetSize::Xs)
                                    .on_change(move |value, _, cx| {
                                        let enabled = value.as_ref() == "on";
                                        app_auto.update(cx, |app, cx| {
                                            app.set_auto_check_updates(enabled, cx);
                                        });
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(ds.spacing.control_gap))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.text_secondary)
                                    .child("Source"),
                            )
                            .child(
                                ButtonSet::new("settings-update-source")
                                    .options(vec![
                                        ButtonSetOption::new("manifest", "updates.json"),
                                        ButtonSetOption::new("github", "GitHub"),
                                    ])
                                    .selected(source_key)
                                    .size(ButtonSetSize::Xs)
                                    .on_change(move |value, _, cx| {
                                        let source = AppUpdateState::parse_source(value.as_ref());
                                        app_source.update(cx, |app, cx| {
                                            app.set_update_source(source, cx);
                                        });
                                    }),
                            ),
                    ),
            )
    }

    /// Render the startup update popup modal when a newer stable release is found.
    pub(super) fn render_update_dialog(
        &self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let ds = cx.design();
        let u = &self.update;
        let Some(avail) = u.availability.clone() else {
            return div().into_any_element();
        };
        if let Some(focus) = u.dialog_focus.as_ref()
            && !focus.contains_focused(window, cx)
        {
            window.focus(focus, cx);
        }
        let is_busy = matches!(u.status, UpdateCheckStatus::Downloading(_));
        let can_download = u.can_download_package();
        let status_line = u.status_summary();
        let error_msg = match &u.status {
            UpdateCheckStatus::Error(err) => Some(err.clone()),
            _ => None,
        };
        let ready_path = match &u.status {
            UpdateCheckStatus::ReadyToInstall { package_path, .. } => Some(package_path.clone()),
            _ => None,
        };
        let release_url = avail.release_notes_url.clone();

        div()
            .id("update-dialog-backdrop")
            .debug_selector(|| "update-dialog-backdrop".into())
            .role(Role::Dialog)
            .aria_label(format!("Update available: v{}", avail.latest_version))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(ds.spacing.card_padding))
            .bg(rgba(0x0000_0066))
            .child(
                div()
                    .id("update-dialog-card")
                    .debug_selector(|| "update-dialog-card".into())
                    .when_some(u.dialog_focus.as_ref(), |el, focus| el.track_focus(focus))
                    .w(rems(30.0))
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .gap(px(ds.spacing.section_gap))
                    .p(px(ds.spacing.card_padding))
                    .rounded_lg()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child(format!("Update available: v{}", avail.latest_version)),
                    )
                    .child(div().text_sm().text_color(theme.text_secondary).child(
                        format!(
                            "You are running v{CURRENT_VERSION}. A new stable release is available. Downloaded packages are verified against their signed SBOM before installation."
                        ),
                    ))
                    .when_some(avail.notes.clone(), |el, notes| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .max_h(px(120.0))
                                .overflow_hidden()
                                .child(notes),
                        )
                    })
                    .child(div().text_xs().text_color(theme.text_muted).child(status_line))
                    .when_some(error_msg, |el, err| {
                        el.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme.muted)
                                .border_1()
                                .border_color(theme.error)
                                .text_xs()
                                .text_color(theme.error)
                                .child(format!("Rejected: {err}")),
                        )
                    })
                    .when_some(ready_path, |el, path| {
                        el.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme.muted)
                                .border_1()
                                .border_color(theme.accent)
                                .text_xs()
                                .text_color(theme.accent)
                                .child(format!("SBOM verified. Staged at {path}")),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(ds.spacing.control_gap))
                            .child(Self::plot_control_action(
                                "update-dialog-later",
                                Button::new("update-dialog-later", "Later")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Sm),
                                "Dismiss update dialog",
                                cx,
                                |app, _, cx| {
                                    app.update.popup_open = false;
                                    cx.notify();
                                },
                            ))
                            .child(Self::plot_control_action(
                                "update-dialog-skip",
                                Button::new("update-dialog-skip", "Skip this version")
                                    .variant(ButtonVariant::Secondary)
                                    .size(ButtonSize::Sm),
                                "Skip this update version",
                                cx,
                                |app, _, cx| app.skip_current_update(cx),
                            ))
                            .when_some(
                                release_url.filter(|_| !can_download),
                                |row, url| {
                                    row.child(
                                        Button::new("update-dialog-open-release", "View release ↗")
                                            .variant(ButtonVariant::Primary)
                                            .size(ButtonSize::Sm)
                                            .on_click(move |_, cx| {
                                                crate::links::open_website(&url, cx)
                                            }),
                                    )
                                },
                            )
                            .when(can_download, |row| {
                                row.child(Self::plot_control_action(
                                    "update-dialog-update",
                                    Button::new(
                                        "update-dialog-update",
                                        if is_busy { "Verifying…" } else { "Update now" },
                                    )
                                    .variant(ButtonVariant::Primary)
                                    .size(ButtonSize::Sm)
                                    .disabled(is_busy),
                                    "Download and verify update",
                                    cx,
                                    |app, _, cx| app.trigger_update_download(cx),
                                ))
                            }),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::navigation::Page;
    use crate::app::settings::SettingsCategory;
    use crate::preferences::LocalState;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
    use simple_update::{
        PlatformPackage, SbomFormat, SbomInfo, compute_sha256_hex, generate_signing_keypair,
        sign_sbom_bytes, verify_sbom_and_package,
    };

    fn sample_availability(version: &str, with_package: bool) -> UpdateAvailability {
        UpdateAvailability {
            app_id: APP_ID.to_string(),
            current_version: CURRENT_VERSION.to_string(),
            latest_version: version.to_string(),
            update_available: true,
            skipped: false,
            source_used: UpdateSource::Manifest,
            release_notes_url: Some(format!(
                "https://github.com/spinorama-org/spinorama/releases/tag/v{version}"
            )),
            notes: Some("Release highlights".to_string()),
            platform: simple_update::current_platform_key().to_string(),
            package: with_package.then(|| PlatformPackage {
                url: format!("https://example.invalid/Spinorama-{version}.dmg"),
                sha256: "0".repeat(64),
                size_bytes: Some(128),
                sbom: SbomInfo {
                    format: SbomFormat::CycloneDxJson,
                    url: Some(format!(
                        "https://example.invalid/Spinorama-{version}.cdx.json"
                    )),
                    inline: None,
                    sha256: "0".repeat(64),
                    signature: String::new(),
                    public_key_id: "spinorama-2026".to_string(),
                },
            }),
        }
    }

    #[test]
    fn update_config_uses_spinorama_app_id_and_github_fallback() {
        let state = AppUpdateState::default();
        let cfg = state.check_config();
        assert_eq!(cfg.app_id, "spinorama");
        assert_eq!(cfg.current_version, CURRENT_VERSION);
        assert_eq!(cfg.manifest_url, DEFAULT_MANIFEST_URL);
        assert_eq!(cfg.github_repo.as_deref(), Some("spinorama-org/spinorama"));
        assert_eq!(cfg.source, UpdateSource::Manifest);
    }

    #[test]
    fn trusted_keys_embed_production_spinorama_2026_key_and_parse_checked_in_manifest() {
        let keys = AppUpdateState::trusted_keys();
        assert!(
            keys.get(DEFAULT_UPDATE_PUBKEY_ID).is_some(),
            "production verifying key {DEFAULT_UPDATE_PUBKEY_ID} must be embedded by default"
        );

        let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../conf/updates.json");
        let raw = std::fs::read_to_string(&manifest_path)
            .expect("conf/updates.json must exist in repository");
        let manifest = simple_update::UpdateManifest::from_json_str(&raw)
            .expect("conf/updates.json must parse as valid simple-update schema v1");

        let cfg = UpdateCheckConfig::new(APP_ID, "0.2.4");
        let avail = simple_update::check_manifest_for_update(&manifest, &cfg)
            .expect("spinorama check against conf/updates.json");
        assert!(avail.update_available);
        assert_eq!(avail.latest_version, CURRENT_VERSION);

        for (app_id, entry) in &manifest.apps {
            for (platform, pkg) in &entry.platforms {
                let inline = pkg
                    .sbom
                    .inline
                    .as_deref()
                    .expect("inline SBOM payload must be present");
                assert_eq!(
                    compute_sha256_hex(inline.as_bytes()),
                    pkg.sbom.sha256,
                    "{app_id}/{platform} SBOM SHA-256 mismatch"
                );
                let parsed: serde_json::Value =
                    serde_json::from_str(inline).expect("inline SBOM must be valid JSON");
                assert!(
                    simple_update::sbom_references_digest(pkg.sbom.format, &parsed, &pkg.sha256),
                    "{app_id}/{platform} SBOM must bind package SHA-256"
                );
                assert!(
                    keys.get(&pkg.sbom.public_key_id).is_some(),
                    "{app_id}/{platform} uses untrusted key {}",
                    pkg.sbom.public_key_id
                );
            }
        }
    }

    #[test]
    fn sbom_verification_fails_closed_without_trusted_key_and_passes_with_signed_sbom() {
        let pkg_bytes = b"fake-spinorama-binary";
        let pkg_sha = compute_sha256_hex(pkg_bytes);
        let sbom_json = serde_json::json!({
            "bomFormat": "CycloneDX",
            "specVersion": "1.5",
            "components": [{
                "type": "application",
                "name": "spinorama",
                "hashes": [{"alg": "SHA-256", "content": pkg_sha}]
            }]
        })
        .to_string();
        let sbom_bytes = sbom_json.as_bytes();
        let sbom_sha = compute_sha256_hex(sbom_bytes);
        let (priv_hex, pub_hex) = generate_signing_keypair();
        let sig_b64 = sign_sbom_bytes(sbom_bytes, &priv_hex).expect("sign sbom");

        let pkg = PlatformPackage {
            url: "https://example.invalid/spinorama.dmg".into(),
            sha256: pkg_sha,
            size_bytes: Some(pkg_bytes.len() as u64),
            sbom: SbomInfo {
                format: SbomFormat::CycloneDxJson,
                url: None,
                inline: Some(sbom_json.clone()),
                sha256: sbom_sha,
                signature: sig_b64,
                public_key_id: "spinorama-2026".into(),
            },
        };

        // Fail closed when no trusted key is configured (default dev build).
        let empty = TrustedKeySet::new();
        assert!(verify_sbom_and_package(&pkg, pkg_bytes, sbom_bytes, &empty).is_err());

        // Succeeds when the matching Ed25519 public key is trusted.
        let mut trusted = TrustedKeySet::new();
        trusted
            .add_hex_key("spinorama-2026", &pub_hex)
            .expect("valid pubkey");
        let verified = verify_sbom_and_package(&pkg, pkg_bytes, sbom_bytes, &trusted)
            .expect("signed SBOM + digest verified");
        assert_eq!(verified.package_bytes, pkg_bytes);
    }

    #[gpui::test]
    async fn settings_about_shows_update_card_and_dialog_supports_skip_and_escape(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let temp = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(temp.path()));
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(local, cx);
            app.page = Page::Settings;
            app.settings.category = Some(SettingsCategory::About);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(1200.0), px(900.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        // Software updates card renders inside Settings -> About.
        assert!(cx.debug_bounds("settings-software-updates").is_some());
        assert!(cx.debug_bounds("settings-update-status").is_some());

        // Simulate a startup check discovering a newer stable version -> opens modal.
        window
            .update(&mut cx, |app, _, cx| {
                app.apply_update_check_result(Ok(sample_availability("9.9.9", true)), true, cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("update-dialog-card").is_some());

        // Escape dismisses the update dialog.
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("update-dialog-card").is_none());

        // Re-open and click "Skip this version" -> persists skipped_version.
        window
            .update(&mut cx, |app, _, cx| {
                app.update.popup_open = true;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let skip = cx
            .debug_bounds("update-dialog-skip")
            .expect("skip button")
            .center();
        cx.simulate_click(skip, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("update-dialog-card").is_none());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.update.skipped_version.as_deref(), Some("9.9.9"));
                assert_eq!(
                    app.local_state.values().updates.skipped_version.as_deref(),
                    Some("9.9.9")
                );
            })
            .unwrap();
    }
}
