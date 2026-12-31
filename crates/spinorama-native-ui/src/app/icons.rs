//! Website SVG icons inlined into the binary from
//! `src/website/svg/` (Font Awesome Free, CC BY 4.0) and rendered
//! with GPUI's raw-data SVG support, tinted by text color.

use std::sync::{Arc, LazyLock};

use gpui::{
    Image, ImageFormat, IntoElement, ObjectFit, Pixels, Styled, StyledImage, Svg, img, px, svg,
};

pub(super) fn source_logo(origin: &str) -> Option<impl IntoElement> {
    const LOGOS: &[(&str, &[u8])] = &[
        (
            "Audio Science Review",
            include_bytes!("../../../../datas/icons/icon-asr-32x32.webp"),
        ),
        (
            "Erin's Audio Corner",
            include_bytes!("../../../../datas/icons/icon-eac-32x32.webp"),
        ),
        (
            "Genelec",
            include_bytes!("../../../../datas/icons/icon-genelec-32x32.webp"),
        ),
        (
            "KEF",
            include_bytes!("../../../../datas/icons/icon-kef-32x32.webp"),
        ),
        (
            "Neumann",
            include_bytes!("../../../../datas/icons/icon-neumann-32x32.webp"),
        ),
        (
            "JBL",
            include_bytes!("../../../../datas/icons/icon-jbl-32x32.webp"),
        ),
        (
            "Danley",
            include_bytes!("../../../../datas/icons/icon-danley-32x32.webp"),
        ),
        (
            "Perlisten",
            include_bytes!("../../../../datas/icons/icon-perlisten-32x32.webp"),
        ),
        (
            "Ascend Acoustics",
            include_bytes!("../../../../datas/icons/icon-ascendacoustics-32x32.webp"),
        ),
        (
            "Sigberg Audio",
            include_bytes!("../../../../datas/icons/icon-sigbergaudio-32x32.webp"),
        ),
    ];
    static IMAGES: LazyLock<Vec<Arc<Image>>> = LazyLock::new(|| {
        LOGOS
            .iter()
            .map(|(_, bytes)| Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.to_vec())))
            .collect()
    });
    let origin = crate::catalog::source_name(origin);
    let index = LOGOS
        .iter()
        .position(|(name, _)| name.eq_ignore_ascii_case(origin))?;
    Some(
        img(IMAGES[index].clone())
            .size(px(16.0))
            .flex_none()
            .object_fit(ObjectFit::Contain),
    )
}

/// Icon files from the website sprite set, embedded at build time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WebsiteIcon {
    Menu,
    Help,
    Settings,
    Compare,
    Similar,
    Table,
    Statistics,
    Home,
    Speaker,
    Headphones,
    Search,
    Sliders,
    Sort,
    Grid,
    List,
    ChartLine,
    Shapes,
    Plug,
    DollarSign,
    WeightScale,
    RulerVertical,
    RulerHorizontal,
    Ruler,
    Sensitivity,
    Spl,
    Circle,
    CircleDot,
    ThemeLight,
    ThemeDark,
    Github,
    Bug,
    VolumeDanger(u8),
    VolumeInfo(u8),
    VolumeSuccess(u8),
}

impl WebsiteIcon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Menu => include_bytes!("../../../../src/website/svg/bars.svg"),
            Self::Help => include_bytes!("../../../../src/website/svg/circle-question.svg"),
            Self::Settings => include_bytes!("../../../../src/website/svg/gear.svg"),
            Self::Compare => include_bytes!("../../../../src/website/svg/scale-unbalanced.svg"),
            Self::Similar => include_bytes!("../../../../src/website/svg/scale-balanced.svg"),
            Self::Table => include_bytes!("../../../../src/website/svg/table.svg"),
            Self::Statistics => include_bytes!("../../../../src/website/svg/chart-column.svg"),
            Self::Speaker => include_bytes!("../../../../src/website/svg/speaker.svg"),
            Self::Headphones => include_bytes!("../../../../src/website/svg/headphones.svg"),
            Self::Home => include_bytes!("../../../../src/website/svg/house.svg"),
            Self::Search => include_bytes!("../../../../src/website/svg/search.svg"),
            Self::Sliders => include_bytes!("../../../../src/website/svg/sliders.svg"),
            Self::Sort => include_bytes!("../../../../src/website/svg/sort.svg"),
            Self::Grid => include_bytes!("../../../../src/website/svg/grid.svg"),
            Self::List => include_bytes!("../../../../src/website/svg/list.svg"),
            Self::ChartLine => include_bytes!("../../../../src/website/svg/chart-line.svg"),
            Self::Shapes => include_bytes!("../../../../src/website/svg/shapes.svg"),
            Self::Plug => include_bytes!("../../../../src/website/svg/plug.svg"),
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
            Self::ThemeLight => include_bytes!("../../../../src/website/svg/theme-light.svg"),
            Self::ThemeDark => include_bytes!("../../../../src/website/svg/theme-dark.svg"),
            Self::Github => include_bytes!("../../../../src/website/svg/github.svg"),
            Self::Bug => include_bytes!("../../../../src/website/svg/bug.svg"),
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

#[cfg(test)]
mod tests {
    use super::WebsiteIcon;

    #[test]
    fn embedded_icons_are_svg_documents() {
        for icon in [
            WebsiteIcon::Search,
            WebsiteIcon::Sliders,
            WebsiteIcon::Sort,
            WebsiteIcon::Grid,
            WebsiteIcon::List,
            WebsiteIcon::ChartLine,
            WebsiteIcon::Shapes,
            WebsiteIcon::Plug,
            WebsiteIcon::DollarSign,
            WebsiteIcon::WeightScale,
            WebsiteIcon::RulerVertical,
            WebsiteIcon::RulerHorizontal,
            WebsiteIcon::Ruler,
            WebsiteIcon::Sensitivity,
            WebsiteIcon::Spl,
            WebsiteIcon::Circle,
            WebsiteIcon::CircleDot,
            WebsiteIcon::ThemeLight,
            WebsiteIcon::ThemeDark,
            WebsiteIcon::Github,
            WebsiteIcon::Bug,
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
