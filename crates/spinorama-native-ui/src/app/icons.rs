//! Website SVG icons inlined into the binary from
//! `src/website/svg/` (Font Awesome Free, CC BY 4.0) and rendered
//! with GPUI's raw-data SVG support, tinted by text color.

use gpui::{Pixels, Styled, Svg, px, svg};

/// Icon files from the website sprite set, embedded at build time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WebsiteIcon {
    Search,
    Sliders,
    Sort,
    ChartLine,
    User,
    Shapes,
    Plug,
    Copyright,
    DollarSign,
    WeightScale,
    RulerVertical,
    RulerHorizontal,
    Ruler,
    Sensitivity,
    Spl,
    Circle,
    CircleDot,
    VolumeDanger(u8),
    VolumeInfo(u8),
    VolumeSuccess(u8),
}

impl WebsiteIcon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Search => include_bytes!("../../../../src/website/svg/search.svg"),
            Self::Sliders => include_bytes!("../../../../src/website/svg/sliders.svg"),
            Self::Sort => include_bytes!("../../../../src/website/svg/sort.svg"),
            Self::ChartLine => include_bytes!("../../../../src/website/svg/chart-line.svg"),
            Self::User => include_bytes!("../../../../src/website/svg/user.svg"),
            Self::Shapes => include_bytes!("../../../../src/website/svg/shapes.svg"),
            Self::Plug => include_bytes!("../../../../src/website/svg/plug.svg"),
            Self::Copyright => include_bytes!("../../../../src/website/svg/copyright.svg"),
            Self::DollarSign => include_bytes!("../../../../src/website/svg/dollar-sign.svg"),
            Self::WeightScale => include_bytes!("../../../../src/website/svg/weight-scale.svg"),
            Self::RulerVertical => {
                include_bytes!("../../../../src/website/svg/ruler-vertical.svg")
            }
            Self::RulerHorizontal => {
                include_bytes!("../../../../src/website/svg/ruler-horizontal.svg")
            }
            Self::Ruler => include_bytes!("../../../../src/website/svg/ruler.svg"),
            Self::Sensitivity => include_bytes!("../../../../src/website/svg/sensitivity.svg"),
            Self::Spl => include_bytes!("../../../../src/website/svg/spl.svg"),
            Self::Circle => include_bytes!("../../../../src/website/svg/circle.svg"),
            Self::CircleDot => include_bytes!("../../../../src/website/svg/circle-dot.svg"),
            Self::VolumeDanger(level) => match level {
                0 => include_bytes!("../../../../src/website/svg/volume-danger-0.svg"),
                1 => include_bytes!("../../../../src/website/svg/volume-danger-1.svg"),
                2 => include_bytes!("../../../../src/website/svg/volume-danger-2.svg"),
                3 => include_bytes!("../../../../src/website/svg/volume-danger-3.svg"),
                other => unreachable!("volume icon level {other}"),
            },
            Self::VolumeInfo(level) => match level {
                0 => include_bytes!("../../../../src/website/svg/volume-info-0.svg"),
                1 => include_bytes!("../../../../src/website/svg/volume-info-1.svg"),
                2 => include_bytes!("../../../../src/website/svg/volume-info-2.svg"),
                3 => include_bytes!("../../../../src/website/svg/volume-info-3.svg"),
                other => unreachable!("volume icon level {other}"),
            },
            Self::VolumeSuccess(level) => match level {
                0 => include_bytes!("../../../../src/website/svg/volume-success-0.svg"),
                1 => include_bytes!("../../../../src/website/svg/volume-success-1.svg"),
                2 => include_bytes!("../../../../src/website/svg/volume-success-2.svg"),
                3 => include_bytes!("../../../../src/website/svg/volume-success-3.svg"),
                other => unreachable!("volume icon level {other}"),
            },
        }
    }

    /// The icon as a square SVG element in the current text color.
    pub(super) fn element(self, size: Pixels) -> Svg {
        svg().data(self.bytes()).w(size).h(size)
    }
}

/// Icon shown next to a numeric range filter, matching the website
/// filter panel.
pub(super) fn metric_icon(metric: crate::catalog::Metric) -> WebsiteIcon {
    use crate::catalog::Metric;
    match metric {
        Metric::Price => WebsiteIcon::DollarSign,
        Metric::Weight => WebsiteIcon::WeightScale,
        Metric::Height => WebsiteIcon::RulerVertical,
        Metric::Width => WebsiteIcon::RulerHorizontal,
        Metric::Depth => WebsiteIcon::Ruler,
        Metric::Sensitivity => WebsiteIcon::Sensitivity,
        Metric::Impedance => WebsiteIcon::Plug,
        Metric::PeakSpl => WebsiteIcon::Spl,
        Metric::F3
        | Metric::F6
        | Metric::Lfx
        | Metric::Flatness
        | Metric::Score
        | Metric::ScoreSub
        | Metric::ScoreEq
        | Metric::ScoreEqSub
        | Metric::NbdOn
        | Metric::NbdRoom
        | Metric::SmoothRoom => WebsiteIcon::ChartLine,
    }
}

pub(super) fn icon_size() -> Pixels {
    px(16.0)
}

/// Tint for the website volume-danger icons (Bulma danger).
pub(super) fn danger_color() -> gpui::Hsla {
    gpui::hsla(348.0 / 360.0, 1.0, 0.61, 1.0)
}

/// Tint for the website volume-info icons (Bulma info).
pub(super) fn info_color() -> gpui::Hsla {
    gpui::hsla(204.0 / 360.0, 0.86, 0.53, 1.0)
}

/// Tint for the website volume-success icons (Bulma success).
pub(super) fn success_color() -> gpui::Hsla {
    gpui::hsla(141.0 / 360.0, 0.71, 0.48, 1.0)
}

/// Website 0-100 bucket for a preference score
/// (`spinorama-generate::scaled_pref_score`).
pub(super) fn scaled_pref_score(pref_score: f64) -> f64 {
    for (threshold, scaled) in [
        (7.0, 100.0),
        (6.5, 90.0),
        (6.0, 80.0),
        (5.5, 70.0),
        (5.0, 60.0),
        (4.5, 50.0),
        (4.0, 40.0),
        (3.0, 30.0),
        (2.0, 20.0),
        (1.0, 10.0),
    ] {
        if pref_score > threshold {
            return scaled;
        }
    }
    0.0
}

/// Website 0-100 bucket for an LFX frequency.
pub(super) fn scaled_lfx_hz(lfx_hz: f64) -> f64 {
    for (threshold, scaled) in [
        (25.0, 100.0),
        (30.0, 90.0),
        (35.0, 80.0),
        (40.0, 70.0),
        (50.0, 60.0),
        (60.0, 50.0),
        (70.0, 40.0),
        (80.0, 30.0),
        (100.0, 10.0),
    ] {
        if lfx_hz < threshold {
            return scaled;
        }
    }
    0.0
}

/// Website 0-100 bucket for a reference-band flatness.
pub(super) fn scaled_flatness(flatness: f64) -> f64 {
    for (threshold, scaled) in [
        (2.0, 100.0),
        (2.25, 90.0),
        (2.5, 80.0),
        (3.0, 70.0),
        (4.0, 50.0),
        (5.0, 30.0),
        (6.0, 10.0),
    ] {
        if flatness < threshold {
            return scaled;
        }
    }
    0.0
}

/// Volume icon level 0-3 for a 0-100 scaled value (website
/// `icon_value`); unknown values are level 0.
pub(super) fn volume_level(scaled: Option<f64>) -> u8 {
    match scaled {
        Some(value) if value > 90.0 => 3,
        Some(value) if value > 60.0 => 2,
        Some(value) if value > 30.0 => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::WebsiteIcon;

    #[test]
    fn embedded_icons_are_svg_documents() {
        for icon in [
            WebsiteIcon::Search,
            WebsiteIcon::Sliders,
            WebsiteIcon::Sort,
            WebsiteIcon::ChartLine,
            WebsiteIcon::User,
            WebsiteIcon::Shapes,
            WebsiteIcon::Plug,
            WebsiteIcon::Copyright,
            WebsiteIcon::DollarSign,
            WebsiteIcon::WeightScale,
            WebsiteIcon::RulerVertical,
            WebsiteIcon::RulerHorizontal,
            WebsiteIcon::Ruler,
            WebsiteIcon::Sensitivity,
            WebsiteIcon::Spl,
            WebsiteIcon::Circle,
            WebsiteIcon::CircleDot,
            WebsiteIcon::VolumeDanger(0),
            WebsiteIcon::VolumeDanger(3),
            WebsiteIcon::VolumeInfo(1),
            WebsiteIcon::VolumeSuccess(2),
        ] {
            let bytes = icon.bytes();
            assert!(
                bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml"),
                "icon is not an SVG document"
            );
            assert!(
                bytes.windows(4).any(|window| window == b"<svg"),
                "icon has no svg root"
            );
            assert!(bytes.len() > 100);
        }
    }
}
