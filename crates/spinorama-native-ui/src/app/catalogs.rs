use super::SpinoramaApp;
use crate::eq::EqKind;
use crate::published_catalog::CatalogBatch;
use crate::types::LoadState;
use gpui::prelude::*;
use gpui::{Context, Div, Role, Stateful, WeakEntity, div};
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, Spinner, SpinnerSize};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum CatalogFreshness {
    #[default]
    Current,
    Saved,
    SavedAfterFailure,
    Previous,
}

impl CatalogFreshness {
    pub(super) fn from_cache(saved: bool) -> Self {
        if saved { Self::Saved } else { Self::Current }
    }

    pub(super) fn retain_after_failure(&mut self) {
        *self = if self.is_saved() {
            Self::SavedAfterFailure
        } else {
            Self::Previous
        };
    }

    pub(super) fn is_saved(self) -> bool {
        matches!(self, Self::Saved | Self::SavedAfterFailure)
    }
}

impl SpinoramaApp {
    pub(super) fn browse_catalog(&self) -> Option<&crate::catalog::Catalog> {
        self.catalog.as_ref().or(self.catalog_preview.as_ref())
    }

    fn load_catalog_preview(&self, cx: &mut Context<Self>) {
        if self.browse_catalog().is_some() {
            return;
        }
        let task = self.data_task(crate::published_catalog::fetch_catalog_preview(), cx);
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            if let Ok(catalog) = task.await {
                let _ = app.update(cx, |app, cx| {
                    if app.catalog.is_none() {
                        app.catalog_source_count = Some(catalog.names().count());
                        app.catalog_preview = Some(catalog);
                        app.browse.invalidate_rows();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn load_catalog(&mut self, cx: &mut Context<Self>) {
        if self.catalog.is_none() {
            self.refresh_catalog(cx);
        }
    }

    pub(super) fn refresh_catalog(&mut self, cx: &mut Context<Self>) {
        if self.catalog_refreshing || (!self.online_requests && self.catalog_cache_checked) {
            return;
        }
        self.catalog_refreshing = true;
        if self.catalog.is_none() {
            self.catalog_load = LoadState::Loading;
        }
        if self.headphones.catalog.is_none() {
            self.headphones.load = LoadState::Loading;
        }
        self.eq.begin_catalog_refresh();

        let directory = self.local_state.catalog_directory();
        let cached = (!self.catalog_cache_checked).then(|| {
            let directory = directory.clone();
            cx.background_executor().spawn(async move {
                let checked_at = directory.as_ref().and_then(|d| {
                    std::fs::metadata(d.join("speaker-refresh"))
                        .ok()?
                        .modified()
                        .ok()
                });
                (CatalogBatch::cached(directory.as_deref()), checked_at)
            })
        });
        self.catalog_cache_checked = true;
        let mut current = self.catalog_revision.clone();
        let runtime = self.runtime.clone();
        let online = self.online_requests;
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            if let Some(cached) = cached {
                let (data, checked_at) = cached.await;
                current = data.revision.clone();
                let _ = app.update(cx, |app, cx| {
                    app.catalog_checked_at = checked_at;
                    app.catalog_refreshing = online;
                    app.install_catalog_batch(data, true, !online, cx);
                    if online {
                        app.load_catalog_preview(cx);
                    }
                    app.advance_website_link(cx);
                    cx.notify();
                });
            } else if online {
                let _ = app.update(cx, |app, cx| app.load_catalog_preview(cx));
            }
            if !online {
                return;
            }
            let result = runtime
                .spawn(async move {
                    let result =
                        CatalogBatch::refresh(directory.as_deref(), current.as_ref()).await;
                    if let Some(dir) = directory
                        && crate::api::dev_site().is_some()
                        && result.as_ref().is_ok_and(|data| {
                            data.as_ref().is_none_or(|batch| batch.speakers.is_ok())
                        })
                    {
                        let _ = std::fs::write(dir.join("speaker-refresh"), []);
                    }
                    result
                })
                .await
                .and_then(|result| result);
            let _ = app.update(cx, |app, cx| {
                app.finish_catalog_refresh(result, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_catalog_refresh(
        &mut self,
        result: Result<Option<CatalogBatch>, String>,
        cx: &mut Context<Self>,
    ) {
        self.catalog_refreshing = false;
        #[cfg(not(target_family = "wasm"))]
        if crate::api::dev_site().is_some()
            && result
                .as_ref()
                .is_ok_and(|data| data.as_ref().is_none_or(|batch| batch.speakers.is_ok()))
        {
            self.catalog_checked_at = Some(std::time::SystemTime::now());
        }
        match result {
            Ok(Some(data)) => self.install_catalog_batch(data, false, true, cx),
            Ok(None) => {
                self.catalog_freshness = CatalogFreshness::Current;
                self.headphones.freshness = CatalogFreshness::Current;
                self.eq.confirm_catalog_revision();
            }
            Err(error) => self.install_catalog_batch(CatalogBatch::failed(error), false, true, cx),
        }
        self.advance_website_link(cx);
        cx.notify();
    }

    fn install_catalog_batch(
        &mut self,
        data: CatalogBatch,
        saved: bool,
        report_missing: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(revision) = data.revision {
            self.catalog_revision = Some(revision);
        }
        self.eq
            .install_library(EqKind::Speaker, data.speaker_eq, saved, report_missing);
        self.eq
            .install_library(EqKind::Headphone, data.headphone_eq, saved, report_missing);
        self.install_headphone_catalog(data.headphones, saved, report_missing, cx);
        match data.speakers {
            Ok(catalog) => {
                self.catalog_preview = None;
                self.install_speaker_catalog(catalog, saved, cx);
            }
            Err(error) if report_missing && self.catalog.is_none() => {
                self.catalog_load = LoadState::Error(error);
            }
            Err(_) if report_missing && !saved => self.catalog_freshness.retain_after_failure(),
            Err(_) => {}
        }
    }

    pub(super) fn catalog_refresh_button(
        id: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        Self::plot_control_action(
            id,
            Button::new(id, label)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary),
            label,
            cx,
            |app, _, cx| {
                app.retry_product_pictures(cx);
                app.refresh_catalog(cx);
            },
        )
    }

    pub(super) fn catalog_source(&self, cx: &mut Context<Self>) -> Option<Div> {
        let site = reqwest::Url::parse(crate::api::dev_site()?).ok()?;
        let host = site.host_str()?;
        let label = if host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        {
            "Local"
        } else {
            host
        };
        let caption = match self.catalog_source_count {
            Some(1) => format!("{label} · 1 speaker"),
            Some(count) => format!("{label} · {count} speakers"),
            None => label.to_owned(),
        };
        let open = self.catalog_source_open;
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    Self::plot_control_action(
                        "catalog-source",
                        Button::new("catalog-source-button", caption)
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Secondary)
                            .expanded(open),
                        "Catalogue source",
                        cx,
                        |app, _, _| app.catalog_source_open = !app.catalog_source_open,
                    )
                    .aria_expanded(open),
                )
                .when(open, |el| {
                    let state = match (
                        self.online_requests,
                        self.catalog_refreshing,
                        self.catalog_freshness,
                    ) {
                        (false, _, _) => "Offline",
                        (_, true, _) => "Refreshing",
                        (
                            _,
                            _,
                            CatalogFreshness::SavedAfterFailure | CatalogFreshness::Previous,
                        ) => "Refresh failed",
                        _ if matches!(self.catalog_load, LoadState::Error(_)) => {
                            "Could not load catalogue"
                        }
                        _ if self.catalog.is_none() => "Waiting for catalogue",
                        (_, _, CatalogFreshness::Saved) => "Cached",
                        _ => "Online",
                    };
                    let checked = self
                        .catalog_checked_at
                        .and_then(|t| t.elapsed().ok())
                        .map(|age| match age.as_secs() {
                            0..60 => "just now".into(),
                            s @ 60..3600 => format!("{} min ago", s / 60),
                            s @ 3600..86400 => format!("{} h ago", s / 3600),
                            s => format!("{} days ago", s / 86400),
                        })
                        .unwrap_or_else(|| "unknown".into());
                    let cached = if self.catalog_freshness.is_saved() {
                        " · saved copy"
                    } else {
                        ""
                    };
                    el.child(
                        div()
                            .debug_selector(|| "catalog-source-details".into())
                            .child(format!(
                                "{} · {state}{cached} · Last successful refresh {checked}",
                                crate::api::api_base().unwrap_or_default()
                            )),
                    )
                }),
        )
    }

    pub(super) fn catalog_notice(
        &self,
        freshness: CatalogFreshness,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let status = match (self.catalog_refreshing, freshness) {
            (true, _) => format!("Refreshing {name}…"),
            (false, CatalogFreshness::Saved) => format!("Saved {name}"),
            (false, CatalogFreshness::SavedAfterFailure) => {
                format!("Refresh failed. Showing saved {name}.")
            }
            (false, CatalogFreshness::Previous) => {
                format!("Refresh failed. Showing the last loaded {name}.")
            }
            (false, CatalogFreshness::Current) => return None,
        };
        Some(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .when(self.catalog_refreshing, |row| {
                    row.child(Spinner::new().size(SpinnerSize::Sm))
                })
                .child(
                    div()
                        .id("catalog-refresh-status")
                        .debug_selector(|| "catalog-refresh-status".into())
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .text_sm()
                        .text_color(cx.theme().text_secondary)
                        .child(status),
                )
                .when(self.online_requests && !self.catalog_refreshing, |row| {
                    row.child(Self::catalog_refresh_button(
                        "refresh-catalog",
                        "Refresh",
                        cx,
                    ))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{CatalogFreshness, SpinoramaApp};
    use crate::app::navigation::Page;
    use crate::catalog::Catalog;
    use gpui::{TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    async fn refresh_keeps_the_filtered_ranking_available(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            let catalog = Catalog::parse(crate::analytics::FIXTURE.as_bytes()).unwrap();
            app.install_speaker_catalog(catalog, true, cx);
            app.open_link(
                "https://www.spinorama.org/scores.html?search=A+Pair",
                None,
                cx,
            );
            app.online_requests = true;
            app
        });
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        assert!(cx.debug_bounds("catalog-refresh-status").is_some());
        assert!(cx.debug_bounds("refresh-catalog").is_some());
        assert!(cx.debug_bounds("ranking-versions-0").is_some());
        assert!(cx.debug_bounds("ranking-versions-1").is_none());

        window
            .update(&mut cx, |app, _, cx| {
                app.catalog_refreshing = true;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("catalog-refresh-status").is_some());
        assert!(cx.debug_bounds("refresh-catalog").is_none());
        assert!(cx.debug_bounds("ranking-versions-0").is_some());

        for (result, expected) in [
            (
                Err("Network unavailable".into()),
                CatalogFreshness::SavedAfterFailure,
            ),
            (Ok(None), CatalogFreshness::Current),
            (
                Err("Network unavailable".into()),
                CatalogFreshness::Previous,
            ),
        ] {
            window
                .update(&mut cx, |app, _, cx| {
                    app.finish_catalog_refresh(result, cx);
                    assert_eq!(app.page, Page::Ranking);
                    assert_eq!(app.catalog_freshness, expected);
                })
                .unwrap();
            cx.run_until_parked();
            assert_eq!(
                cx.debug_bounds("refresh-catalog").is_some(),
                expected != CatalogFreshness::Current
            );
            assert!(cx.debug_bounds("ranking-versions-0").is_some());
            assert!(cx.debug_bounds("ranking-versions-1").is_none());
        }
    }
}
