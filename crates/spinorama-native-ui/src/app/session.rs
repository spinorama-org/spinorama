use super::SpinoramaApp;
#[cfg(any(target_os = "android", target_os = "ios", test))]
use super::analysis::StatisticsSession;
use super::contour_views::ContourSession;
use super::directivity_controls::OrbitSnapshot;
#[cfg(any(target_os = "android", target_os = "ios", test))]
use super::headphones::HeadphoneList;
use super::headphones::HeadphoneSearch;
use super::navigation::{Page, ProductGallery, SpeakerList};
use super::product_workspace::Section;
use crate::links::{self, Destination, Link};
use crate::preferences::{ComparisonView, PlotOverrides, SavedComparison};
use crate::types::inspection::InspectionSession;
use gpui::{Context, point, px};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct ComparisonSession {
    pub(super) saved: SavedComparison,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) display: Option<PlotOverrides>,
    #[serde(flatten)]
    pub(super) view: ComparisonView,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) enum LinkSession {
    Compare(Box<ComparisonSession>),
    Similar(SimilarSession),
    Measurement(Box<MeasurementSession>),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct SimilarSession {
    link: String,
    pub(super) neighbor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct MeasurementSession {
    link: String,
    pub(super) expanded: bool,
    #[serde(default)]
    gallery: bool,
    #[serde(default)]
    pub(super) section: Section,
    pub(super) inspection: InspectionSession,
    pub(super) display: PlotOverrides,
    #[serde(default)]
    speaker: Option<SpeakerPlotView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog_back: Option<CatalogReturn>,
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    statistics_back: Option<Box<StatisticsSession>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct CatalogReturn {
    link: String,
    scroll_y: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ranked_speaker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog_kind: Option<ProductGallery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog_grid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    headphone_filters: Option<String>,
}

impl CatalogReturn {
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    fn capture(app: &SpinoramaApp, page: Page) -> Option<Self> {
        let from_catalog = page == Page::Browse
            || (page == Page::RankingMeasurements
                && app.analysis.ranking_measurements_back == Page::Browse);
        let (link, scroll) = match page {
            Page::Browse | Page::Ranking | Page::RankingMeasurements => {
                let (path, list) = if from_catalog {
                    ("index.html", SpeakerList::Browse)
                } else {
                    ("scores.html", SpeakerList::Ranking)
                };
                let state = list.state(app);
                (
                    links::speaker_search_url(path, &state.search, &state.query)?,
                    &state.scroll,
                )
            }
            Page::HeadphoneBrowse => {
                let state = &app.headphones.browse;
                (state.share_url(HeadphoneList::Browse)?, &state.scroll)
            }
            Page::HeadphoneRanking => {
                let state = &app.headphones.ranking;
                (state.share_url(HeadphoneList::Ranking)?, &state.scroll)
            }
            _ => return None,
        };
        Some(Self {
            link,
            scroll_y: scroll.0.borrow().base_handle.offset().y.into(),
            ranked_speaker: if page == Page::RankingMeasurements {
                app.analysis.rank_measurements.clone()
            } else {
                None
            },
            catalog_kind: if from_catalog { app.browse.kind } else { None },
            catalog_grid: from_catalog.then_some(app.browse.grid),
            headphone_filters: if from_catalog {
                app.headphones.browse.share_url(HeadphoneList::Browse)
            } else {
                None
            },
        })
    }

    fn restore(&self, app: &mut SpinoramaApp, cx: &mut Context<SpinoramaApp>) -> Option<Page> {
        let link = Link::parse(links::website_url(&self.link).ok()?).ok()?;
        let params = links::params(&link.url);
        let (page, scroll) = match link.destination {
            Destination::Browse | Destination::Ranking => {
                app.load_catalog(cx);
                let list = if matches!(link.destination, Destination::Browse) {
                    SpeakerList::Browse
                } else {
                    SpeakerList::Ranking
                };
                if matches!(link.destination, Destination::Browse) {
                    app.browse.kind = self.catalog_kind;
                    if let Some(grid) = self.catalog_grid {
                        app.browse.grid = grid;
                    }
                    if let Some(url) = &self.headphone_filters
                        && let Ok(url) = links::website_url(url)
                    {
                        app.headphones.browse = HeadphoneSearch::from_params(&links::params(&url));
                    }
                }
                let state = list.state_mut(app);
                state.restore(&params);
                (list.page(), &state.scroll)
            }
            Destination::Headphones => {
                app.open_headphones_link(Page::HeadphoneBrowse, &params, cx);
                (Page::Browse, &app.browse.scroll)
            }
            Destination::HeadphoneRanking => {
                app.load_headphones(cx);
                let state = &mut app.headphones.ranking;
                *state = HeadphoneSearch::from_params(&params);
                (Page::HeadphoneRanking, &state.scroll)
            }
            _ => return None,
        };
        {
            let mut scroll = scroll.0.borrow_mut();
            scroll.deferred_scroll_to_item = None;
            let y = if self.scroll_y.is_finite() {
                self.scroll_y.min(0.0)
            } else {
                0.0
            };
            scroll.base_handle.set_offset(point(px(0.0), px(y)));
        }
        if matches!(page, Page::Ranking | Page::Browse)
            && let Some(speaker) = &self.ranked_speaker
        {
            app.analysis.ranking_measurements_back = page;
            app.analysis.rank_measurements = Some(speaker.clone());
            return Some(Page::RankingMeasurements);
        }
        Some(page)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
struct SpeakerPlotView {
    spl_zoom: Option<PlotViewport>,
    contour: Option<ContourSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directivity: Option<DirectivityView>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
struct DirectivityView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    surface: Option<OrbitSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    globe: Option<OrbitSnapshot>,
    wireframe: bool,
    isolines: bool,
    grid: bool,
    opacity: f32,
}

impl DirectivityView {
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    fn capture(app: &SpinoramaApp) -> Option<Self> {
        let surface = app.surface_fit.snapshot(&app.surface_state.borrow());
        let globe = app.sphere_fit.snapshot(&app.sphere_state.borrow());
        (surface.is_some() || globe.is_some()).then_some(Self {
            surface,
            globe,
            wireframe: app.surface_wireframe,
            isolines: app.surface_isolines,
            grid: app.surface_show_grid,
            opacity: app.surface_opacity,
        })
    }

    fn restore(self, app: &mut SpinoramaApp) {
        if let Some(surface) = self.surface {
            app.surface_fit
                .restore(&mut app.surface_state.borrow_mut(), surface);
        }
        if let Some(globe) = self.globe {
            app.sphere_fit
                .restore(&mut app.sphere_state.borrow_mut(), globe);
        }
        app.surface_wireframe = self.wireframe;
        app.surface_isolines = self.isolines;
        app.surface_show_grid = self.grid;
        if self.opacity.is_finite() {
            app.surface_opacity = self.opacity.clamp(0.1, 1.0);
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
struct PlotViewport {
    frequency: (f64, f64),
    level: (f64, f64),
}

impl MeasurementSession {
    pub(super) fn restore_back(
        &self,
        app: &mut SpinoramaApp,
        default: Page,
        cx: &mut Context<SpinoramaApp>,
    ) -> Page {
        self.catalog_back
            .as_ref()
            .and_then(|back| back.restore(app, cx))
            .unwrap_or(default)
    }

    pub(super) fn restore_speaker(&self, app: &mut SpinoramaApp, cx: &mut Context<SpinoramaApp>) {
        #[cfg(any(target_os = "android", target_os = "ios", test))]
        if let Some(statistics) = self.statistics_back.as_deref() {
            app.analysis.restore_session(statistics.clone());
            app.speaker_back = Page::Statistics;
        }
        app.speaker_section = if matches!(self.section, Section::Details | Section::Summary) {
            app.page = Page::SpeakerInfo;
            Section::Graphs
        } else {
            self.section
        };
        if self.gallery
            || (self.section == Section::Eq
                && app
                    .selected_version
                    .as_ref()
                    .is_some_and(|v| !v.ends_with("_eq")))
        {
            app.select_product_section(false, self.section, cx);
        }
        app.product_chart_expanded = self.expanded && self.section.is_single_graph();
        app.view_display = self.display;
        app.frequency_inspection.restore(self.inspection);
        if let Some(speaker) = self.speaker {
            if let Some(zoom) = speaker.spl_zoom {
                let (low, high) = zoom.frequency;
                let (bottom, top) = zoom.level;
                if 0.0 < low
                    && low < high
                    && high.is_finite()
                    && bottom.is_finite()
                    && bottom < top
                    && top.is_finite()
                {
                    app.freq_spl_zoom.set_viewport(low, high, bottom, top);
                }
            }
            if let Some(contour) = speaker.contour {
                app.contour_inspection.restore(contour);
            }
            if let Some(directivity) = speaker.directivity {
                directivity.restore(app);
            }
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
pub(crate) mod activity {
    use super::super::analysis::StatisticsSession;
    use super::super::link_screen::Status;
    use super::super::{SpinoramaApp, navigation::Page};
    use super::{
        CatalogReturn, ComparisonSession, DirectivityView, LinkSession, MeasurementSession,
        PlotViewport, SimilarSession, SpeakerPlotView,
    };
    use crate::comparison::similar_website_link;
    use crate::links::{self, Destination, Link};
    use gpui::Context;
    use serde::{Deserialize, Serialize};

    // An activity Bundle is shared with the rest of the Android task state.
    const MAX_BYTES: usize = 32 * 1024;

    /// A restorable mobile view with measurement IDs and controls.
    #[derive(Clone, Debug, Deserialize, Serialize)]
    pub struct ActivitySession(Versioned);

    #[derive(Clone, Debug, Deserialize, Serialize)]
    #[serde(tag = "version", content = "view")]
    enum Versioned {
        #[serde(rename = "1")]
        V1(View),
    }

    #[derive(Clone, Debug, Deserialize, Serialize)]
    enum View {
        Compare(Box<ComparisonSession>),
        Similar(SimilarSession),
        Statistics(Box<StatisticsSession>),
        Measurement(Box<MeasurementSession>),
    }

    impl ActivitySession {
        /// Encodes this view for the mobile host's saved state.
        pub fn encode(&self) -> Option<String> {
            let encoded = serde_json::to_string(self).ok()?;
            if encoded.len() <= MAX_BYTES {
                return Some(encoded);
            }
            let Versioned::V1(view) = &self.0;
            let view = match view {
                View::Measurement(measurement) => {
                    // Keep the open graph if the previous page does not fit in the session.
                    let mut measurement = measurement.clone();
                    if measurement.catalog_back.is_none() && measurement.statistics_back.is_none() {
                        return None;
                    }
                    measurement.catalog_back = None;
                    measurement.statistics_back = None;
                    View::Measurement(measurement)
                }
                View::Statistics(statistics) => {
                    // Keep the chart if the nearby speaker names exceed the session limit.
                    let mut statistics = statistics.clone();
                    statistics.clear_inspection();
                    View::Statistics(statistics)
                }
                _ => return None,
            };
            let encoded = serde_json::to_string(&Self(Versioned::V1(view))).ok()?;
            (encoded.len() <= MAX_BYTES).then_some(encoded)
        }

        /// Reads a supported view from the mobile host's saved state.
        pub fn decode(encoded: &str) -> Option<Self> {
            if encoded.len() > MAX_BYTES {
                return None;
            }
            let session: Self = serde_json::from_str(encoded).ok()?;
            let Versioned::V1(view) = &session.0;
            let destination = |raw| Link::parse(links::website_url(raw).ok()?).ok();
            match view {
                View::Compare(compare) => {
                    if !matches!(
                        destination(&compare.saved.link)?.destination,
                        Destination::Compare
                    ) {
                        return None;
                    }
                }
                View::Similar(similar) => {
                    if !matches!(
                        destination(&similar.link)?.destination,
                        Destination::Similar
                    ) {
                        return None;
                    }
                }
                View::Measurement(measurement) => {
                    if !matches!(
                        destination(&measurement.link)?.destination,
                        Destination::Speaker(_) | Destination::Headphone(_)
                    ) {
                        return None;
                    }
                }
                View::Statistics(_) => {}
            }
            Some(session)
        }
    }

    impl SpinoramaApp {
        /// Captures the current chart view without copying measurement data.
        pub fn activity_session(&self) -> Option<ActivitySession> {
            let view = match self.page {
                Page::Compare => View::Compare(Box::new(ComparisonSession {
                    saved: self.comparison_snapshot(None)?,
                    display: Some(self.compare.display),
                    view: self.comparison_view(),
                })),
                Page::Similar => View::Similar(SimilarSession {
                    link: similar_website_link(
                        self.similar.reference.as_deref().unwrap_or_default(),
                        self.similar.graph,
                    ),
                    neighbor: self
                        .similar
                        .preview_request()
                        .map(|request| request.measurements[1].speaker.clone()),
                }),
                Page::Statistics => View::Statistics(Box::new(self.analysis.session()?)),
                Page::Speaker | Page::SpeakerInfo | Page::GraphGallery => {
                    View::Measurement(Box::new(MeasurementSession {
                        link: links::speaker_url(
                            &self.selected_published_plot()?,
                            Some(self.speaker_graph_index()?),
                        ),
                        gallery: self.page == Page::GraphGallery,
                        expanded: self.product_chart_expanded,
                        section: if self.page == Page::SpeakerInfo {
                            super::Section::Details
                        } else {
                            self.speaker_section
                        },
                        inspection: self.frequency_inspection.session(),
                        display: self.view_display,
                        speaker: Some(SpeakerPlotView {
                            spl_zoom: self.freq_spl_zoom.is_zoomed().then(|| PlotViewport {
                                frequency: self.freq_spl_zoom.x_domain(),
                                level: self.freq_spl_zoom.y_domain(),
                            }),
                            contour: self.contour_inspection.session(),
                            directivity: DirectivityView::capture(self),
                        }),
                        catalog_back: CatalogReturn::capture(self, self.speaker_back),
                        statistics_back: if self.speaker_back == Page::Statistics {
                            self.analysis.session().map(Box::new)
                        } else {
                            None
                        },
                    }))
                }
                Page::HeadphoneDetail => View::Measurement(Box::new(MeasurementSession {
                    link: self.headphone_graph()?.url("html"),
                    gallery: false,
                    expanded: self.product_chart_expanded,
                    section: self.headphone_section,
                    inspection: self.headphones.inspection.session(),
                    display: self.headphones.display,
                    speaker: None,
                    catalog_back: CatalogReturn::capture(self, self.headphones.back),
                    statistics_back: None,
                })),
                Page::OpenLink => match self.links.status.as_ref()? {
                    Status::Pending { session, .. } => match session.clone()? {
                        LinkSession::Compare(compare) => View::Compare(compare),
                        LinkSession::Similar(similar) => View::Similar(similar),
                        LinkSession::Measurement(measurement) => View::Measurement(measurement),
                    },
                    Status::Failed { .. } => return None,
                },
                _ => return None,
            };
            Some(ActivitySession(Versioned::V1(view)))
        }

        pub(crate) fn restore_activity_session(
            &mut self,
            ActivitySession(Versioned::V1(view)): ActivitySession,
            cx: &mut Context<Self>,
        ) {
            match view {
                View::Compare(compare) => {
                    let link = compare.saved.link.clone();
                    self.open_link(&link, Some(LinkSession::Compare(compare)), cx);
                }
                View::Similar(similar) => {
                    let link = similar.link.clone();
                    self.open_link(&link, Some(LinkSession::Similar(similar)), cx);
                }
                View::Statistics(statistics) => {
                    self.analysis.restore_session(*statistics);
                    self.open_explore(Page::Statistics, cx);
                }
                View::Measurement(measurement) => {
                    let link = measurement.link.clone();
                    self.open_link(&link, Some(LinkSession::Measurement(measurement)), cx);
                }
            }
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
pub use activity::ActivitySession;

#[cfg(test)]
mod tests {
    use super::ActivitySession;
    use crate::app::{SpinoramaApp, navigation::Page};
    use crate::types::LoadState;
    use gpui::TestAppContext;

    #[gpui::test]
    async fn recreated_3d_plots_keep_orientation_framing_and_display(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        use crate::app::contour_views::ContourView;
        let catalog = r#"{"Test Speaker":{"brand":"Test","model":"Speaker","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"}}}}"#;
        let mut reopen = |graph, view| {
            let link =
                format!("https://www.spinorama.org/speakers/Test%20Speaker/ASR/asr/{graph}.html");
            let before = cx.add_window(|_, cx| {
                let mut app = SpinoramaApp::new_offline(cx);
                app.catalog = Some(serde_json::from_str(catalog).unwrap());
                app.catalog_load = LoadState::Loaded;
                app.open_website_link(&link, cx);
                app.change_contour_view(view);
                let (fit, orbit) = if view == ContourView::Surface {
                    (&app.surface_fit, &app.surface_state)
                } else {
                    (&app.sphere_fit, &app.sphere_state)
                };
                {
                    let mut orbit = orbit.borrow_mut();
                    fit.fit(&mut orbit, 4.0);
                    orbit.controls.rotate(26.0, 18.0);
                    orbit.controls.distance = 3.0;
                    orbit.update_camera();
                }
                app.surface_wireframe = true;
                app.surface_isolines = true;
                app.surface_show_grid = false;
                app.surface_opacity = 0.7;
                app
            });
            let (session, azimuth, elevation) = before
                .update(cx, |app, _, _| {
                    let orbit = if view == ContourView::Surface {
                        app.surface_state.borrow()
                    } else {
                        app.sphere_state.borrow()
                    };
                    (
                        app.activity_session().unwrap().encode().unwrap(),
                        orbit.controls.azimuth,
                        orbit.controls.elevation,
                    )
                })
                .unwrap();
            cx.add_window(|_, cx| {
                let mut app = SpinoramaApp::new_offline(cx);
                app.catalog = Some(serde_json::from_str(catalog).unwrap());
                app.catalog_load = LoadState::Loaded;
                app.restore_activity_session(ActivitySession::decode(&session).unwrap(), cx);
                assert_eq!(app.page, Page::Speaker);
                let (fit, orbit) = if view == ContourView::Surface {
                    (&app.surface_fit, &app.surface_state)
                } else {
                    (&app.sphere_fit, &app.sphere_state)
                };
                {
                    let mut orbit = orbit.borrow_mut();
                    assert_eq!(orbit.controls.azimuth, azimuth);
                    assert_eq!(orbit.controls.elevation, elevation);
                    assert_eq!(orbit.controls.distance, 3.0);
                    fit.fit(&mut orbit, 6.0);
                    assert_eq!(orbit.controls.distance, 4.5);
                }
                assert!(app.surface_wireframe);
                assert!(app.surface_isolines);
                assert!(!app.surface_show_grid);
                assert_eq!(app.surface_opacity, 0.7);
                app
            });
        };
        reopen("SPL%20Horizontal%20Contour%203D", ContourView::Surface);
        reopen(
            "SPL%20Vertical%20Globe%20Normalized",
            ContourView::Radiation,
        );
    }

    #[gpui::test]
    async fn android_recreation_reopens_the_selected_speaker_and_viewport(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let catalog = r#"{"Test Speaker":{"brand":"Test","model":"Speaker","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"},"review #2_eq":{"origin":"Vendors-Lab #2"}}}}"#;
        let link = "https://www.spinorama.org/speakers/Test%20Speaker/Lab%20%232/review%20%232_eq/CEA2034.html";
        let before = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            app.open_website_link(
                "https://www.spinorama.org/scores.html?search=Test&reviewer=ASR&sort=score",
                cx,
            );
            app.analysis.rank_measurements = Some("Test Speaker".into());
            app.page = Page::RankingMeasurements;
            app.open_website_link(link, cx);
            app.product_chart_expanded = true;
            app.freq_spl_zoom.set_viewport(100.0, 4000.0, -25.0, 5.0);
            app.frequency_inspection.set_cursor(710.0);
            app
        });
        let saved = before
            .update(cx, |app, _, _| {
                app.activity_session().and_then(|session| session.encode())
            })
            .unwrap()
            .expect("the active speaker plot is saved");
        let restored = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog_load = LoadState::Loading;
            app.restore_activity_session(ActivitySession::decode(&saved).unwrap(), cx);
            app
        });
        restored
            .update(cx, |app, _, cx| {
                assert_eq!(app.page, Page::OpenLink);
                assert!(app.activity_session().is_some());
                app.catalog = Some(serde_json::from_str(catalog).unwrap());
                app.catalog_load = LoadState::Loaded;
                app.advance_website_link(cx);
                assert_eq!(app.page, Page::Speaker);
                assert!(app.product_chart_expanded);
                assert_eq!(app.selected_version.as_deref(), Some("review #2_eq"));
                assert_eq!(app.speaker_back, Page::RankingMeasurements);
                assert_eq!(
                    app.analysis.rank_measurements.as_deref(),
                    Some("Test Speaker")
                );
                assert_eq!(app.analysis.ranking.query, "Test");
                assert_eq!(app.analysis.ranking.search.reviewer, "ASR");
                assert_eq!(app.visible_frequency_range(), Some((100.0, 4000.0)));
                assert_eq!(app.freq_spl_zoom.y_domain(), (-25.0, 5.0));
                assert_eq!(app.activity_session().unwrap().encode().unwrap(), saved);
            })
            .unwrap();
    }

    #[gpui::test]
    async fn android_recreation_reopens_the_inline_headphone_graph(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let catalog = r#"{"Test HP":{"brand":"Test","model":"HP","shape":"over-ear","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"},"usb #1":{"origin":"Vendors-Lab #2","public_graphs":{"reference":["Target Deviation"]}}}}}"#;
        let before = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.headphones.catalog = Some(serde_json::from_str(catalog).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.open_website_link(
                "https://www.spinorama.org/headphones/Test%20HP/Vendors-Lab%20%232/index_usb%20%231.html",
                cx,
            );
            app
        });
        let saved = before
            .update(cx, |app, _, _| {
                app.activity_session().unwrap().encode().unwrap()
            })
            .unwrap();
        let restored = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.headphones.catalog = Some(serde_json::from_str(catalog).unwrap());
            app.headphones.load = LoadState::Loaded;
            app.restore_activity_session(ActivitySession::decode(&saved).unwrap(), cx);
            app
        });
        restored
            .update(cx, |app, _, _| {
                assert_eq!(app.page, Page::HeadphoneDetail);
                let graph = app.headphone_graph().unwrap();
                assert_eq!(graph.version, "usb #1");
                assert!(graph.deviation);
            })
            .unwrap();
    }
}
