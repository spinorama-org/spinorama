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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Screen {
    Browse,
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
        ) {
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
