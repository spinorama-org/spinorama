use crate::preferences::Appearance;
use crate::types::PlotTextSize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct Viewport {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale_factor: u32,
}

pub(crate) const BROWSER_VIEWPORTS: [Viewport; 2] = [
    Viewport {
        id: "desktop",
        label: "Desktop release viewport",
        width: 1200,
        height: 900,
        scale_factor: 1,
    },
    Viewport {
        id: "narrow",
        label: "Narrow responsive viewport",
        width: 390,
        height: 844,
        scale_factor: 2,
    },
];

// GPUI's headless test window uses a fixed 2× device scale.
pub(crate) const NATIVE_CAPTURE_SCALE: u32 = 2;

const PHONE_LANDSCAPE: Viewport = Viewport {
    id: "landscape",
    label: "Short phone landscape viewport",
    width: 780,
    height: 360,
    scale_factor: NATIVE_CAPTURE_SCALE,
};

const REDESIGN_VIEWPORTS: [Viewport; 7] = [
    Viewport {
        id: "phone-small",
        label: "Small phone",
        width: 320,
        height: 568,
        scale_factor: NATIVE_CAPTURE_SCALE,
    },
    BROWSER_VIEWPORTS[1],
    PHONE_LANDSCAPE,
    Viewport {
        id: "tablet-portrait",
        label: "Tablet portrait",
        width: 768,
        height: 1024,
        scale_factor: NATIVE_CAPTURE_SCALE,
    },
    Viewport {
        id: "tablet-landscape",
        label: "Tablet landscape",
        width: 1024,
        height: 768,
        scale_factor: NATIVE_CAPTURE_SCALE,
    },
    Viewport {
        id: "desktop-wide",
        label: "Wide desktop",
        width: 1440,
        height: 900,
        scale_factor: NATIVE_CAPTURE_SCALE,
    },
    Viewport {
        id: "desktop-ultrawide",
        label: "Ultrawide desktop",
        width: 2560,
        height: 1440,
        scale_factor: NATIVE_CAPTURE_SCALE,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Screen {
    Browse,
    BrowseMenu,
    SpeakerFilters,
    Ranking,
    RankingMeasurements,
    HeadphoneBrowse,
    HeadphoneRanking,
    HeadphoneFilters,
    GraphSearch,
    SpeakerGraphs,
    SpeakerDetails,
    GraphGallery,
    MeasurementPicker,
    Curves,
    CompareSetup,
    CompareSpeakerPicker,
    Similar,
    Explore,
    StatisticsConfigure,
    EqLibrary,
    EqPreset,
    SavedMeasurements,
    LocalMeasurement,
    ImportPreview,
    RoomFit,
    SettingsIndex,
    SettingsCharts,
    Help,
    OpenLink,
    CommandSearch,

    SpeakerDetail,
    Compare,
    ComparePaired,
    CompareFull,
    ComparePairedFull,
    CompareDifference,
    CompareDifferenceValues,
    ComparePartialPair,
    Cea2034,
    Contour,
    ContourBands,
    ContourPolar,
    ContourSurface,
    Statistics,
    StatisticsExpanded,
    StatisticsBins,
    HeadphoneDetail,
    HeadphonePlot,
    HeadphonePicker,
    HeadphoneDisplay,
    HeadphoneValues,
    SavedPicture,
    MissingPicture,
}

impl Screen {
    fn slug(self) -> &'static str {
        match self {
            Self::Browse => "browse",
            Self::BrowseMenu => "browse-menu",
            Self::SpeakerFilters => "speaker-filters",
            Self::Ranking => "ranking",
            Self::RankingMeasurements => "ranking-measurements",
            Self::HeadphoneBrowse => "headphone-browse",
            Self::HeadphoneRanking => "headphone-ranking",
            Self::HeadphoneFilters => "headphone-filters",
            Self::GraphSearch => "graph-search",
            Self::SpeakerGraphs => "speaker-graphs",
            Self::SpeakerDetails => "speaker-details",
            Self::GraphGallery => "graph-gallery",
            Self::MeasurementPicker => "measurement-picker",
            Self::Curves => "curves",
            Self::CompareSetup => "compare-setup",
            Self::CompareSpeakerPicker => "compare-speaker-picker",
            Self::Similar => "similar",
            Self::Explore => "explore",
            Self::StatisticsConfigure => "statistics-configure",
            Self::EqLibrary => "eq-library",
            Self::EqPreset => "eq-preset",
            Self::SavedMeasurements => "saved-measurements",
            Self::LocalMeasurement => "local-measurement",
            Self::ImportPreview => "import-preview",
            Self::RoomFit => "room-fit",
            Self::SettingsIndex => "settings-index",
            Self::SettingsCharts => "settings-charts",
            Self::Help => "help",
            Self::OpenLink => "open-link",
            Self::CommandSearch => "command-search",

            Self::SpeakerDetail => "speaker-detail",
            Self::Compare => "compare",
            Self::ComparePaired => "compare-paired",
            Self::CompareFull => "compare-full",
            Self::ComparePairedFull => "compare-paired-full",
            Self::CompareDifference => "compare-difference",
            Self::CompareDifferenceValues => "compare-difference-values",
            Self::ComparePartialPair => "compare-partial-pair",
            Self::Cea2034 => "cea2034",
            Self::Contour => "contour",
            Self::ContourBands => "contour-bands",
            Self::ContourPolar => "contour-polar",
            Self::ContourSurface => "contour-surface",
            Self::Statistics => "statistics",
            Self::StatisticsExpanded => "statistics-expanded",
            Self::StatisticsBins => "statistics-bins",
            Self::HeadphoneDetail => "headphone-detail",
            Self::HeadphonePlot => "headphone-plot",
            Self::HeadphonePicker => "headphone-picker",
            Self::HeadphoneDisplay => "headphone-display",
            Self::HeadphoneValues => "headphone-values",
            Self::SavedPicture => "saved-picture",
            Self::MissingPicture => "missing-picture",
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct NativeCapture {
    pub(crate) id: String,
    pub(crate) screen: Screen,
    pub(crate) viewport: Viewport,
    pub(crate) appearance: Appearance,
    pub(crate) text_size: PlotTextSize,
}

pub(crate) fn native_captures() -> Vec<NativeCapture> {
    let mut captures = Vec::new();
    for screen in [
        Screen::Browse,
        Screen::BrowseMenu,
        Screen::SpeakerFilters,
        Screen::Ranking,
        Screen::RankingMeasurements,
        Screen::HeadphoneBrowse,
        Screen::HeadphoneRanking,
        Screen::HeadphoneFilters,
        Screen::GraphSearch,
        Screen::SpeakerGraphs,
        Screen::SpeakerDetails,
        Screen::GraphGallery,
        Screen::MeasurementPicker,
        Screen::Curves,
        Screen::CompareSetup,
        Screen::CompareSpeakerPicker,
        Screen::Similar,
        Screen::Explore,
        Screen::StatisticsConfigure,
        Screen::EqLibrary,
        Screen::EqPreset,
        Screen::SavedMeasurements,
        Screen::LocalMeasurement,
        Screen::ImportPreview,
        Screen::RoomFit,
        Screen::SettingsIndex,
        Screen::SettingsCharts,
        Screen::Help,
        Screen::OpenLink,
        Screen::CommandSearch,
        Screen::SpeakerDetail,
        Screen::Compare,
        Screen::ComparePaired,
        Screen::CompareFull,
        Screen::ComparePairedFull,
        Screen::CompareDifference,
        Screen::CompareDifferenceValues,
        Screen::ComparePartialPair,
        Screen::Cea2034,
        Screen::Contour,
        Screen::ContourBands,
        Screen::ContourPolar,
        Screen::ContourSurface,
        Screen::Statistics,
        Screen::StatisticsExpanded,
        Screen::StatisticsBins,
        Screen::HeadphoneDetail,
        Screen::HeadphonePlot,
        Screen::HeadphonePicker,
        Screen::HeadphoneDisplay,
        Screen::HeadphoneValues,
        Screen::SavedPicture,
        Screen::MissingPicture,
    ] {
        let mut viewports = BROWSER_VIEWPORTS.to_vec();
        if matches!(
            screen,
            Screen::Browse
                | Screen::Cea2034
                | Screen::HeadphoneDetail
                | Screen::Compare
                | Screen::Statistics
                | Screen::SpeakerFilters
                | Screen::Ranking
                | Screen::RankingMeasurements
                | Screen::HeadphoneBrowse
                | Screen::HeadphoneRanking
                | Screen::HeadphoneFilters
                | Screen::GraphSearch
                | Screen::SpeakerGraphs
                | Screen::SpeakerDetails
                | Screen::GraphGallery
                | Screen::MeasurementPicker
                | Screen::Curves
                | Screen::CompareSetup
                | Screen::CompareSpeakerPicker
                | Screen::BrowseMenu
                | Screen::Similar
                | Screen::Explore
                | Screen::StatisticsConfigure
                | Screen::EqLibrary
                | Screen::EqPreset
                | Screen::SavedMeasurements
                | Screen::LocalMeasurement
                | Screen::ImportPreview
                | Screen::RoomFit
                | Screen::SettingsIndex
                | Screen::SettingsCharts
                | Screen::Help
                | Screen::OpenLink
                | Screen::CommandSearch
        ) {
            for viewport in REDESIGN_VIEWPORTS {
                if !viewports.iter().any(|existing| existing.id == viewport.id) {
                    viewports.push(viewport);
                }
            }
        }
        if matches!(
            screen,
            Screen::Cea2034
                | Screen::CompareFull
                | Screen::ComparePairedFull
                | Screen::CompareDifference
                | Screen::CompareDifferenceValues
                | Screen::ComparePartialPair
                | Screen::Contour
                | Screen::ContourBands
                | Screen::ContourPolar
                | Screen::ContourSurface
                | Screen::StatisticsExpanded
                | Screen::HeadphonePlot
                | Screen::HeadphonePicker
                | Screen::HeadphoneDisplay
                | Screen::HeadphoneValues
        ) && !viewports
            .iter()
            .any(|existing| existing.id == PHONE_LANDSCAPE.id)
        {
            viewports.push(PHONE_LANDSCAPE);
        }
        for mut viewport in viewports {
            viewport.scale_factor = NATIVE_CAPTURE_SCALE;
            for (appearance, theme) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
                for (text_size, text) in [
                    (PlotTextSize::Standard, "standard"),
                    (PlotTextSize::Large, "large"),
                ] {
                    captures.push(NativeCapture {
                        id: format!("native-{}-{}-{theme}-{text}", screen.slug(), viewport.id),
                        screen,
                        viewport,
                        appearance,
                        text_size,
                    });
                }
            }
        }
    }
    captures
}
