//! Single-pass responsive layout geometry computed once per frame from window metrics.

use crate::render::generic::{SMALL_GRAPH_WIDTH, VERY_SMALL_GRAPH_WIDTH, small_graph_side_margin};

/// Canonical viewport width classes replacing scattered ad-hoc breakpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum WidthClass {
    /// `< 360 px` (small phones, narrow split panes).
    VerySmall,
    /// `360..600 px` (standard portrait phones).
    Compact,
    /// `600..1024 px` (tablets, large landscape phones).
    Medium,
    /// `>= 1024 px` (desktop, landscape tablets).
    Expanded,
}

impl WidthClass {
    pub(crate) fn from_width(win_w: f32) -> Self {
        if win_w < VERY_SMALL_GRAPH_WIDTH {
            Self::VerySmall
        } else if win_w < super::navigation::DESKTOP_NAV_MIN_WIDTH {
            Self::Compact
        } else if win_w < super::navigation::DESKTOP_RAIL_MIN_WIDTH {
            Self::Medium
        } else {
            Self::Expanded
        }
    }
}

/// Immutable per-frame responsive metrics derived strictly from window inputs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ViewportLayout {
    pub(crate) win_w: f32,
    pub(crate) win_h: f32,
    pub(crate) width_class: WidthClass,
    /// True on short landscape phones where vertical space is tight (`win_h < 480 && win_w > win_h`).
    pub(crate) short_landscape: bool,
    /// Horizontal margin applied consistently to both `content_width` and `#content-scroll`.
    pub(crate) side_margin: f32,
}

impl Default for ViewportLayout {
    fn default() -> Self {
        Self::compute(1200.0, 900.0, 16.0, false)
    }
}

impl ViewportLayout {
    pub(crate) fn compute(win_w: f32, win_h: f32, card_padding: f32, chart_only: bool) -> Self {
        let width_class = WidthClass::from_width(win_w);
        let short_landscape = win_h < 480.0 && win_w > win_h;
        let side_margin = Self::side_margin_for(win_w, card_padding, chart_only);
        Self {
            win_w,
            win_h,
            width_class,
            short_landscape,
            side_margin,
        }
    }

    /// Computes the horizontal margin for `#content-scroll` from the container width so
    /// `content_width` and container padding always agree (no overflow at 364..375 px or
    /// mismatch at 550..582 px).
    pub(crate) fn side_margin_for(available_w: f32, card_padding: f32, chart_only: bool) -> f32 {
        if !chart_only && available_w < SMALL_GRAPH_WIDTH {
            small_graph_side_margin(available_w)
        } else {
            card_padding
        }
    }

    /// Readable UI font scale relative to 800 px reference width, floored at 0.85 so phone
    /// legends and readings never collapse to 7-8 px.
    pub(crate) fn readable_font_scale(content_width: f32, text_scale: f32) -> f32 {
        (content_width / 800.0).clamp(0.85, 1.2) * text_scale
    }

    /// Whether `Page::HeadphoneDetail` uses the rich context header.
    /// Derived purely from `win_h` (never stale `content_height`) to prevent frame-to-frame
    /// header oscillation on landscape phones (`win_h` in `[392, 432)`).
    pub(crate) fn headphone_context_header_allowed(self) -> bool {
        !self.short_landscape && self.win_h >= 432.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::generic::{SMALL_GRAPH_SIDE_MARGIN, VERY_SMALL_GRAPH_SIDE_MARGIN};

    #[test]
    fn width_classes_partition_all_viewports() {
        assert_eq!(WidthClass::from_width(320.0), WidthClass::VerySmall);
        assert_eq!(WidthClass::from_width(359.0), WidthClass::VerySmall);
        assert_eq!(WidthClass::from_width(360.0), WidthClass::Compact);
        assert_eq!(WidthClass::from_width(390.0), WidthClass::Compact);
        assert_eq!(WidthClass::from_width(599.0), WidthClass::Compact);
        assert_eq!(WidthClass::from_width(600.0), WidthClass::Medium);
        assert_eq!(WidthClass::from_width(1023.0), WidthClass::Medium);
        assert_eq!(WidthClass::from_width(1024.0), WidthClass::Expanded);
    }

    #[test]
    fn side_margin_matches_inner_content_width_on_every_boundary() {
        // Previously 364..375 px subtracted 2 px in render() but applied 8 px padding in render_content().
        for w in [
            320.0, 360.0, 364.0, 375.0, 390.0, 549.0, 550.0, 560.0, 582.0, 1200.0,
        ] {
            let margin = ViewportLayout::side_margin_for(w, 16.0, false);
            let inner = (w - margin * 2.0).max(200.0);
            assert!(inner + margin * 2.0 <= w + 0.01 || w < 200.0);
            if w <= 375.0 {
                assert_eq!(margin, VERY_SMALL_GRAPH_SIDE_MARGIN);
            } else if w < SMALL_GRAPH_WIDTH {
                assert_eq!(margin, SMALL_GRAPH_SIDE_MARGIN);
            } else {
                assert_eq!(margin, 16.0);
            }
        }
    }

    #[test]
    fn readable_font_scale_never_drops_below_legible_floor() {
        assert!((ViewportLayout::readable_font_scale(320.0, 1.0) - 0.85).abs() < 1e-6);
        assert!((ViewportLayout::readable_font_scale(390.0, 1.0) - 0.85).abs() < 1e-6);
        assert!((ViewportLayout::readable_font_scale(800.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((ViewportLayout::readable_font_scale(1600.0, 1.0) - 1.2).abs() < 1e-6);
    }

    #[test]
    fn headphone_context_header_is_independent_of_previous_frame_height() {
        // Portrait phone allows context header; landscape phone (844x400) deterministically disables it.
        assert!(
            ViewportLayout::compute(390.0, 844.0, 16.0, false).headphone_context_header_allowed()
        );
        assert!(
            !ViewportLayout::compute(844.0, 400.0, 16.0, false).headphone_context_header_allowed()
        );
        assert!(
            !ViewportLayout::compute(780.0, 360.0, 16.0, false).headphone_context_header_allowed()
        );
    }
}
