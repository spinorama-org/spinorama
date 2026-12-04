use super::{LoadState, Page, PlotSection, SpinoramaApp};
use crate::api::{contour_plot_data, extract_cea2034_curves_original, parse_plot};
use crate::app::contour_views::ContourView;
use crate::app::frequency_interaction::FrequencyField;
use crate::app::published_picture::PublishedPicture;
use crate::catalog::Catalog;
use crate::comparison::{Comparison, Presentation, Request, image_url};
use crate::headphones::{GraphView, HeadphoneCatalog, HeadphoneGraph, HeadphoneGraphKind};
use crate::preferences::{Appearance, LocalState};
use crate::public_assets::{PlotImage, Published};
use crate::types::{GRAPH_CATALOG, PlotData};
use crate::ui_bench::{Evidence, Workload};
use crate::visual_matrix::{NativeCapture, Screen};
use gpui::{Bounds, Context, Image, Pixels};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::Instant;

const SPEAKER: &str = "KEF R3";
const CEA: &str = include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json");
const CONTOUR: &str = include_str!("../../tests/fixtures/kef-r3-asr-contour.json");

impl SpinoramaApp {
    pub(crate) fn benchmark_plot_bounds(&self, workload: Workload) -> Option<Bounds<Pixels>> {
        match workload {
            Workload::Speaker => self
                .frequency_inspection
                .bounds_for(FrequencyField::Primary)
                .get(),
            Workload::Compare => self
                .compare
                .inspection
                .bounds_for(FrequencyField::Primary)
                .get(),
            Workload::Contour => self.benchmark_contour_bounds(),
            _ => None,
        }
    }

    pub(crate) fn benchmark_browse(state: LocalState, cx: &mut Context<Self>) -> Self {
        let mut app = Self::with_local_state(state, cx);
        app.page = Page::Browse;
        app.load_catalog(cx);
        app
    }

    pub(crate) fn benchmark_request_speaker(
        &mut self,
        speaker: &str,
        version: &str,
        online: bool,
        cx: &mut Context<Self>,
    ) -> Result<Instant, String> {
        if speaker.trim().is_empty() || version.trim().is_empty() {
            return Err("Specify a speaker and measurement version.".into());
        }
        self.selected_speaker = Some(speaker.into());
        self.versions = vec![version.into()];
        self.selected_version = Some(version.into());
        self.versions_load_state = LoadState::Loaded;
        self.page = Page::Speaker;
        self.current_section = PlotSection::CEA2034;
        self.online_requests = online;
        let started = Instant::now();
        if online {
            self.load_speaker_data(cx);
        } else if (speaker, version) == (SPEAKER, "asr") {
            self.install_cea_fixture()?;
        } else {
            return Err(format!("The offline chart fixture uses {SPEAKER}, asr."));
        }
        Ok(started)
    }

    pub(crate) fn benchmark_speaker_ready(&self) -> Result<bool, String> {
        match &self.data_load_state {
            LoadState::Error(error) => Err(error.clone()),
            LoadState::Loaded => Ok(true),
            _ => Ok(false),
        }
    }

    pub(crate) fn benchmark_statistics(&mut self, catalog: Option<Catalog>) -> Result<(), String> {
        self.catalog = Some(match catalog {
            Some(catalog) => catalog,
            None => statistics_catalog()?,
        });
        self.catalog_load = LoadState::Loaded;
        self.page = Page::Statistics;
        self.analysis.install_benchmark_query();
        Ok(())
    }

    pub(crate) fn benchmark_evidence(&self, workload: Workload) -> Option<Evidence> {
        match (workload, self.page) {
            (Workload::Browse, Page::Browse) if self.catalog_freshness.is_saved() => {
                Some(Evidence::Browse {
                    speakers: self.catalog.as_ref()?.names().count(),
                })
            }
            (Workload::Speaker, Page::Speaker) if !self.cea2034_curves.is_empty() => {
                Some(Evidence::Speaker {
                    speaker: self.selected_speaker.clone()?,
                    version: self.selected_version.clone()?,
                    curves: self.cea2034_curves.len(),
                    source: if self.online_requests {
                        "http"
                    } else {
                        "fixture"
                    },
                    offline: !self.online_requests,
                })
            }
            (Workload::Compare, Page::Compare) if self.comparison_interactive() => {
                self.compare.request()?;
                Some(Evidence::Compare {
                    frequency_hz: self.active_frequency_cursor()?,
                })
            }
            (Workload::Contour, Page::Speaker) => {
                let grid = self.active_contour_data()?;
                let (frequency_hz, angle_deg) = self.benchmark_contour_position()?;
                Some(Evidence::Contour {
                    frequencies: grid.freq_count,
                    angles: grid.angle_count,
                    frequency_hz,
                    angle_deg,
                })
            }
            (Workload::Statistics, Page::Statistics) => {
                let (samples, series, trend) = self.analysis.benchmark_chart()?;
                Some(Evidence::Statistics {
                    samples,
                    series,
                    trend,
                })
            }
            _ => None,
        }
    }

    pub(crate) fn install_capture(
        &mut self,
        capture: &NativeCapture,
        saved_picture: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.local_state.update(|preferences| {
            preferences.appearance = Some(capture.appearance);
            if capture.screen == Screen::HeadphonePicker {
                preferences.pinned_headphone_graphs = vec![
                    HeadphoneGraphKind {
                        view: GraphView::HarmanEq,
                        deviation: true,
                    },
                    HeadphoneGraphKind {
                        view: GraphView::Reference,
                        deviation: false,
                    },
                ];
            }
            Ok(())
        })?;
        self.graph_options.text_size = capture.text_size;
        match capture.screen {
            Screen::Browse | Screen::BrowseMenu => {
                self.root_menu_open = capture.screen == Screen::BrowseMenu;
                self.catalog = Some(statistics_catalog()?);
                self.catalog_load = LoadState::Loaded;
                self.page = Page::Browse;
            }
            Screen::SpeakerFilters | Screen::Ranking => {
                self.catalog = Some(statistics_catalog()?);
                self.catalog_load = LoadState::Loaded;
                self.page = if capture.screen == Screen::Ranking {
                    Page::Ranking
                } else {
                    self.browse.filter_draft = Some(self.browse.search.clone());
                    Page::SpeakerFilters(crate::app::navigation::SpeakerList::Browse)
                };
            }
            Screen::RankingMeasurements => {
                self.catalog = Some(speaker_catalog()?);
                self.catalog_load = LoadState::Loaded;
                self.analysis.rank_measurements = Some(SPEAKER.into());
                self.page = Page::RankingMeasurements;
            }
            Screen::HeadphoneBrowse | Screen::HeadphoneRanking | Screen::HeadphoneFilters => {
                let (catalog, _, _) = headphone_fixture()?;
                self.headphones.catalog = Some(catalog);
                self.headphones.load = LoadState::Loaded;
                self.page = match capture.screen {
                    Screen::HeadphoneRanking => Page::HeadphoneRanking,
                    _ => Page::HeadphoneBrowse,
                };
                if capture.screen == Screen::HeadphoneFilters {
                    self.open_headphone_filters(crate::app::headphones::HeadphoneList::Browse);
                }
            }
            Screen::Explore => self.page = Page::Explore,
            Screen::CompareSetup | Screen::CompareSpeakerPicker => {
                self.catalog = Some(statistics_catalog()?);
                self.catalog_load = LoadState::Loaded;
                self.page = Page::Compare;
                if capture.screen == Screen::CompareSpeakerPicker {
                    self.compare
                        .toggle(crate::app::compare::Picker::Speaker(0), true);
                }
            }
            Screen::Similar => {
                self.catalog = Some(speaker_catalog()?);
                self.catalog_load = LoadState::Loaded;
                self.open_explore(Page::Similar, cx);
            }
            Screen::SavedMeasurements | Screen::LocalMeasurement | Screen::ImportPreview => {
                self.install_local_capture(capture.screen, cx)?;
            }
            Screen::RoomFit => self.open_room_fit(cx),
            Screen::SettingsIndex | Screen::SettingsCharts => {
                self.page = Page::Settings;
                if capture.screen == Screen::SettingsCharts {
                    self.settings.category = Some(crate::app::settings::SettingsCategory::Charts);
                }
            }
            Screen::Help => self.open_help(cx),
            Screen::OpenLink => self.open_website_link("Invalid measurement link", cx),
            Screen::CommandSearch => {
                self.page = Page::Browse;
                self.catalog = Some(speaker_catalog()?);
                self.catalog_load = LoadState::Loaded;
                self.install_palette_capture();
            }
            Screen::EqLibrary | Screen::EqPreset => {
                let mut presets = crate::eq::EqLibrary::default();
                let preset = serde_json::from_value(serde_json::json!({
                    "display_name":"AutomaticEQ (IIR)",
                    "filename":"./datas/eq/KEF R3/iir-autoeq.txt",
                    "preamp_gain":-2.8,
                    "peq":[{"type":3,"freq":540.0,"Q":1.1,"dbGain":0.7}]
                }))
                .map_err(|error| error.to_string())?;
                presets.insert_preset(SPEAKER, "autoeq", preset);
                self.eq
                    .install_library(crate::eq::EqKind::Speaker, Ok(presets), true, true);
                let product = (capture.screen == Screen::EqPreset).then(|| SPEAKER.into());
                self.open_eq(crate::eq::EqKind::Speaker, product, cx);
            }
            Screen::Statistics
            | Screen::StatisticsExpanded
            | Screen::StatisticsBins
            | Screen::StatisticsConfigure => {
                self.catalog = Some(statistics_catalog()?);
                self.catalog_load = LoadState::Loaded;
                self.page = Page::Statistics;
                self.analysis.install_capture(capture.screen);
            }
            Screen::HeadphoneDetail
            | Screen::HeadphonePlot
            | Screen::HeadphonePicker
            | Screen::HeadphoneDisplay
            | Screen::HeadphoneValues => {
                let (catalog, graph, plot) = headphone_fixture()?;
                self.headphones.reset_plot_view();
                if capture.screen == Screen::HeadphoneValues {
                    let frequency = plot
                        .traces
                        .first()
                        .and_then(|trace| trace.x.get(trace.x.len() / 2).copied())
                        .ok_or("The headphone fixture has no frequency samples.")?;
                    self.headphones.inspection.capture_values_at(frequency);
                }
                self.headphones.install_capture(catalog, graph, plot);
                self.display_open = capture.screen == Screen::HeadphoneDisplay;
                self.graph_dropdown_open = capture.screen == Screen::HeadphonePicker;
                self.page = Page::HeadphoneDetail;
                self.headphone_section = if capture.screen == Screen::HeadphoneDetail {
                    crate::app::product_workspace::Section::Summary
                } else {
                    crate::app::product_workspace::Section::Graphs
                };
            }
            screen => self.install_speaker_capture(screen, saved_picture, cx)?,
        }
        Ok(())
    }

    pub(crate) fn install_capture_picture_source(&mut self) -> Result<(), String> {
        // The image fallback uses the same chart-only renderer as published plots.
        self.chart_only = true;
        self.local_state.update(|preferences| {
            preferences.appearance = Some(Appearance::Light);
            Ok(())
        })?;
        self.selected_speaker = Some(SPEAKER.into());
        self.install_cea_fixture()?;
        Ok(())
    }

    fn install_speaker_capture(
        &mut self,
        screen: Screen,
        saved_picture: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let catalog = if screen == Screen::GraphGallery {
            serde_json::from_value(json!({(SPEAKER): {"default_measurement":"asr","measurements":{"asr":{"origin":"ASR","plot_images":{"reference":["CEA2034","SPL Horizontal Contour"],"eq":[]}}}}})).map_err(|error| error.to_string())?
        } else {
            speaker_catalog()?
        };
        let measurement = catalog
            .default_measurement(SPEAKER)
            .ok_or("The speaker fixture has no default measurement.")?;
        self.catalog = Some(catalog);
        self.catalog_load = LoadState::Loaded;
        self.speakers_load_state = LoadState::Loaded;
        self.install_catalog_selection(&measurement);
        self.page = Page::Speaker;
        self.current_section = PlotSection::CEA2034;
        match screen {
            Screen::SpeakerDetail
            | Screen::SpeakerDetails
            | Screen::SpeakerGraphs
            | Screen::Cea2034
            | Screen::GraphGallery
            | Screen::MeasurementPicker
            | Screen::GraphSearch
            | Screen::Curves => {
                self.speaker_section = crate::app::product_workspace::Section::Graphs;
                self.install_cea_fixture()?;
                match screen {
                    Screen::SpeakerDetail | Screen::SpeakerDetails => self.page = Page::SpeakerInfo,
                    Screen::GraphGallery => {
                        self.page = Page::GraphGallery;
                        self.install_gallery_capture(
                            &[
                                ("CEA2034", decode(CEA)?),
                                ("SPL Horizontal Contour", decode(CONTOUR)?),
                            ],
                            cx,
                        )?;
                    }
                    Screen::MeasurementPicker => self.measurement_query = Some(String::new()),
                    Screen::GraphSearch => self.graph_search = Some("On Axis".into()),
                    Screen::Curves => {
                        self.display_open = true;
                        self.display_curves_open = true;
                    }
                    _ => {}
                }
            }
            Screen::Contour
            | Screen::ContourBands
            | Screen::ContourPolar
            | Screen::ContourSurface => {
                self.current_section = PlotSection::FrequencyChart;
                self.selected_graph_index = GRAPH_CATALOG
                    .iter()
                    .position(|graph| graph.measurement == "SPL Horizontal Contour")
                    .ok_or("The graph catalog has no horizontal contour.")?;
                self.generic_contour = Some(contour_plot_data(&decode(CONTOUR)?)?);
                self.contour_data_revision += 1;
                self.generic_load_state = LoadState::Loaded;
                if screen == Screen::ContourBands {
                    let mut display = self.speaker_display();
                    display.contour_bands = true;
                    self.set_view_display(display);
                }
                let view = match screen {
                    Screen::ContourPolar => ContourView::Polar,
                    Screen::ContourSurface => ContourView::Surface,
                    _ => ContourView::Map,
                };
                self.change_contour_view(view);
            }
            Screen::Compare
            | Screen::ComparePaired
            | Screen::CompareFull
            | Screen::ComparePairedFull
            | Screen::CompareDifference
            | Screen::CompareDifferenceValues
            | Screen::ComparePartialPair => {
                let variant = self
                    .catalog
                    .as_ref()
                    .and_then(|catalog| {
                        catalog
                            .measurements(SPEAKER)
                            .find(|item| item.version == "fixture_eq")
                    })
                    .ok_or("The comparison fixture has no alternate measurement.")?;
                let partial_pair = screen == Screen::ComparePartialPair;
                let result = if partial_pair {
                    Comparison::Pair(crate::comparison::PairedPictures::Independent([
                        Some(Published {
                            value: saved_picture
                                .ok_or("The comparison fixture has no saved picture.")?,
                            saved: true,
                        }),
                        None,
                    ]))
                } else {
                    Comparison::Curves(comparison_curves()?)
                };
                self.compare.install_capture(
                    Request {
                        measurements: [measurement, variant],
                        graph: if partial_pair { "CEA2034" } else { "On Axis" },
                    },
                    result,
                    if matches!(
                        screen,
                        Screen::ComparePaired
                            | Screen::ComparePairedFull
                            | Screen::ComparePartialPair
                    ) {
                        Presentation::Paired
                    } else {
                        Presentation::Overlay
                    },
                );
                self.page = Page::Compare;
                self.set_comparison_expanded(matches!(
                    screen,
                    Screen::CompareFull
                        | Screen::ComparePairedFull
                        | Screen::CompareDifference
                        | Screen::CompareDifferenceValues
                        | Screen::ComparePartialPair
                ));
                self.compare.difference_open = matches!(
                    screen,
                    Screen::CompareDifference | Screen::CompareDifferenceValues
                );
                if screen == Screen::CompareDifferenceValues {
                    self.compare.inspection.capture_values_at(1000.0);
                }
            }
            Screen::SavedPicture | Screen::MissingPicture => {
                let url = image_url(&measurement, self.picture_measurement());
                let result: Result<PlotImage, String> = if screen == Screen::SavedPicture {
                    Ok(Published {
                        value: saved_picture
                            .ok_or("The saved picture fixture was not generated.")?,
                        saved: true,
                    })
                } else {
                    Err("Open it while connected to save a copy on this device.".into())
                };
                self.picture_mode = true;
                self.show_published_measurement(measurement);
                self.published_picture = PublishedPicture::capture(url, result);
            }
            _ => unreachable!("non-speaker screens are installed separately"),
        }
        Ok(())
    }

    fn install_cea_fixture(&mut self) -> Result<(), String> {
        let plot = decode(CEA)?;
        self.current_section = PlotSection::CEA2034;
        self.cea2034_curves = extract_cea2034_curves_original(&plot, "CEA2034")?;
        self.cea_plot = Some(parse_plot(&plot)?);
        self.data_load_state = LoadState::Loaded;
        Ok(())
    }
}

fn decode(input: &str) -> Result<Value, String> {
    serde_json::from_str(input).map_err(|error| error.to_string())
}

fn comparison_curves() -> Result<Box<[PlotData; 2]>, String> {
    let mut original = parse_plot(&decode(CEA)?)?;
    original.traces.retain(|trace| trace.name == "On Axis");
    original.layout.y_axis2 = None;
    let mut alternative = original.clone();
    let trace = alternative
        .traces
        .first_mut()
        .ok_or("The CEA2034 fixture has no On Axis trace.")?;
    // A synthetic EQ variant makes the two strokes visibly distinct.
    for (x, y) in trace.x.iter().zip(&mut trace.y) {
        *y += 3.0 * (-(x / 1600.0).ln().powi(2)).exp() - 2.0;
    }
    Ok(Box::new([original, alternative]))
}

fn speaker_catalog() -> Result<Catalog, String> {
    serde_json::from_value(json!({
        (SPEAKER): {
            "brand": "KEF",
            "shape": "bookshelves",
            "type": "passive",
            "default_measurement": "asr",
            "measurements": {
                "asr": {"origin": "ASR", "quality": "high", "format": "klippel"},
                "fixture_eq": {
                    "origin": "ASR",
                    "notes": "Synthetic EQ for visual captures",
                    "plot_images": {"reference": [], "eq": []}
                }
            }
        }
    }))
    .map_err(|error| error.to_string())
}

fn statistics_catalog() -> Result<Catalog, String> {
    // Populate multiple price decades and enough points to exercise overplotting.
    let models: Map<String, Value> = (0..512)
        .map(|i| {
            let price_position = f64::from(i % 79) / 78.0;
            let price = 60.0 * 10_f64.powf(2.8 * price_position);
            let score = 2.0 + 4.0 * price_position + f64::from((i * 37) % 101) / 30.0;
            (
                format!("Fixture speaker {:03}", i + 1),
                json!({
                    "brand": "Fixture",
                    "shape": "bookshelves",
                    "type": "passive",
                    "amount": "each",
                    "price": price,
                    "default_measurement": "reference",
                    "measurements": {
                        "reference": {
                            "origin": "Fixture",
                            "quality": "high",
                            "pref_rating": {"pref_score": score},
                            "pref_rating_eq": {"pref_score": score + 0.4}
                        }
                    }
                }),
            )
        })
        .collect();
    serde_json::from_value(Value::Object(models)).map_err(|error| error.to_string())
}

fn headphone_fixture() -> Result<(HeadphoneCatalog, HeadphoneGraph, PlotData), String> {
    const NAME: &str = "Fixture Headphones";
    let catalog = serde_json::from_value(json!({
        (NAME): {
            "brand": "Fixture",
            "shape": "over-ear",
            "type": "wired",
            "price": 249.0,
            "score": 72.4,
            "score_eq": 91.1,
            "default_measurement": "current",
            "default_eq": "autoeq_score",
            "measurements": {
                "previous": {"origin": "Fixture Lab A", "quality": "medium"},
                "current": {
                    "origin": "Fixture Lab B",
                    "quality": "high",
                    "public_graphs": {
                        "reference": ["Frequency Response Compensated", "Target Deviation"],
                        "autoeq_flat": ["Frequency Response", "Target Deviation"],
                        "autoeq_score": ["Frequency Response", "Target Deviation"]
                    }
                }
            }
        }
    }))
    .map_err(|error| error.to_string())?;
    let graph = HeadphoneGraph {
        name: NAME.into(),
        origin: "Fixture Lab B".into(),
        version: "current".into(),
        view: GraphView::HarmanEq,
        deviation: false,
    };
    // Simulate a target and response on a log-frequency grid.
    let log_samples: Vec<_> = (0..=128).map(|i| f64::from(i) / 128.0).collect();
    let frequency: Vec<_> = log_samples
        .iter()
        .map(|t| 20.0 * 10_f64.powf(3.0 * t))
        .collect();
    let target = |t: f64| 83.0 + 7.0 * (-((t - 0.7) / 0.09).powi(2)).exp() - 16.0 * t.powi(9);
    let expected: Vec<_> = log_samples.iter().map(|&t| target(t)).collect();
    let measured: Vec<_> = log_samples
        .iter()
        .map(|&t| target(t) + (45.0 * t).sin() * (0.5 + 5.0 * t.powi(3)))
        .collect();
    let plot = parse_plot(&json!({
        "data": [
            {"name":"Harman target", "x":frequency, "y":expected, "line":{"color":"#8c8c8c","dash":"dash"}},
            {"name":"EQ response", "x":frequency, "y":measured, "line":{"color":"#287ccd"}}
        ],
        "layout": {
            "xaxis":{"type":"log", "title":{"text":"Frequency (Hz)"}},
            "yaxis":{"title":{"text":"SPL (dB)"}}
        }
    }))?;
    Ok((catalog, graph, plot))
}
