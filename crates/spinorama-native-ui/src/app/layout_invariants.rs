//! Shared cross-viewport geometric layout invariants for GPUI regression tests.

use super::SpinoramaApp;
use super::test_harness::TestAppBuilder;
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext, WindowHandle, px, size};

/// Canonical six-viewport matrix spanning small phones, portrait/landscape phones,
/// portrait/landscape tablets, and desktop.
pub(crate) const VIEWPORT_MATRIX: [(&str, f32, f32); 6] = [
    ("phone_small", 320.0, 568.0),
    ("phone_portrait", 390.0, 844.0),
    ("phone_landscape", 780.0, 360.0),
    ("tablet_portrait", 768.0, 1024.0),
    ("tablet_landscape", 1024.0, 768.0),
    ("desktop", 1440.0, 900.0),
];

/// Geometric invariants asserted after settling a viewport resize.
pub(crate) struct InvariantCheck<'a> {
    pub label: &'a str,
    pub viewport: (f32, f32),
    /// Selectors expected to remain inside `[0, win_w] x [0, win_h]`.
    pub inside_viewport: &'a [&'static str],
    /// Groups of sibling selectors on a single horizontal row that must not overlap.
    pub horizontal_rows: &'a [&'a [&'static str]],
    /// Touch controls expected to meet `min_touch_height`.
    pub touch_controls: &'a [&'static str],
    pub min_touch_height: f32,
    /// Optional active chart plot area selector expected to have non-degenerate size.
    pub plot_selector: Option<&'static str>,
    pub min_plot_size: (f32, f32),
}

impl<'a> InvariantCheck<'a> {
    pub(crate) fn for_viewport(label: &'a str, viewport: (f32, f32)) -> Self {
        Self {
            label,
            viewport,
            inside_viewport: &[],
            horizontal_rows: &[],
            touch_controls: &[],
            min_touch_height: 32.0,
            plot_selector: None,
            min_plot_size: (160.0, 96.0),
        }
    }
}

pub(crate) fn assert_bounds_within_viewport(
    label: &str,
    selector: &str,
    bounds: Bounds<Pixels>,
    (win_w, win_h): (f32, f32),
) -> Result<(), String> {
    const TOLERANCE: f32 = 1.0;
    let left = f32::from(bounds.left());
    let right = f32::from(bounds.right());
    let top = f32::from(bounds.top());
    let bottom = f32::from(bounds.bottom());
    if left < -TOLERANCE
        || top < -TOLERANCE
        || right > win_w + TOLERANCE
        || bottom > win_h + TOLERANCE
    {
        return Err(format!(
            "{label}: `{selector}` escapes viewport {win_w}x{win_h}: \
             left={left:.1}, top={top:.1}, right={right:.1}, bottom={bottom:.1}"
        ));
    }
    Ok(())
}

pub(crate) fn assert_row_non_overlapping(
    label: &str,
    items: &[(&str, Bounds<Pixels>)],
) -> Result<(), String> {
    const TOLERANCE: f32 = 1.0;
    for i in 0..items.len() {
        for j in (i + 1)..items.len() {
            let (name_a, a) = items[i];
            let (name_b, b) = items[j];
            let vertical_overlap = f32::from(a.top()) < f32::from(b.bottom()) - TOLERANCE
                && f32::from(b.top()) < f32::from(a.bottom()) - TOLERANCE;
            let horizontal_overlap = f32::from(a.left()) < f32::from(b.right()) - TOLERANCE
                && f32::from(b.left()) < f32::from(a.right()) - TOLERANCE;
            if vertical_overlap && horizontal_overlap {
                return Err(format!(
                    "{label}: siblings `{name_a}` ({a:?}) and `{name_b}` ({b:?}) overlap"
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn assert_layout_invariants(
    window: WindowHandle<SpinoramaApp>,
    cx: &mut VisualTestContext,
    check: &InvariantCheck<'_>,
) {
    let (win_w, win_h) = check.viewport;
    cx.simulate_window_resize(window.into(), size(px(win_w), px(win_h)));
    cx.run_until_parked();

    // Capture frame 1 bounds, trigger a second render pass, and verify 1-frame stability
    // (catches frame-to-frame header/layout oscillation bugs).
    let mut all_selectors: Vec<&'static str> = Vec::new();
    for &sel in check.inside_viewport {
        if !all_selectors.contains(&sel) {
            all_selectors.push(sel);
        }
    }
    for row in check.horizontal_rows {
        for &sel in *row {
            if !all_selectors.contains(&sel) {
                all_selectors.push(sel);
            }
        }
    }
    for &sel in check.touch_controls {
        if !all_selectors.contains(&sel) {
            all_selectors.push(sel);
        }
    }
    if let Some(plot) = check.plot_selector
        && !all_selectors.contains(&plot)
    {
        all_selectors.push(plot);
    }

    let frame1: Vec<(&'static str, Option<Bounds<Pixels>>)> = all_selectors
        .iter()
        .map(|&sel| (sel, cx.debug_bounds(sel)))
        .collect();

    let _ = window.update(cx, |_, _, cx| cx.notify());
    cx.run_until_parked();

    for &(sel, b1) in &frame1 {
        let b2 = cx.debug_bounds(sel);
        assert_eq!(
            b1, b2,
            "{}: `{sel}` oscillated across frames at {win_w}x{win_h}",
            check.label
        );
    }

    for &sel in check.inside_viewport {
        if let Some(bounds) = cx.debug_bounds(sel) {
            assert_bounds_within_viewport(check.label, sel, bounds, check.viewport)
                .unwrap_or_else(|err| panic!("{err}"));
        }
    }

    for row in check.horizontal_rows {
        let present: Vec<(&str, Bounds<Pixels>)> = row
            .iter()
            .filter_map(|&sel| cx.debug_bounds(sel).map(|b| (sel, b)))
            .collect();
        assert_row_non_overlapping(check.label, &present).unwrap_or_else(|err| panic!("{err}"));
    }

    for &sel in check.touch_controls {
        if let Some(bounds) = cx.debug_bounds(sel) {
            let h = f32::from(bounds.size.height);
            assert!(
                h + 0.5 >= check.min_touch_height,
                "{}: touch control `{sel}` height {h:.1}px < {:.1}px at {win_w}x{win_h}",
                check.label,
                check.min_touch_height
            );
        }
    }

    if let Some(plot) = check.plot_selector {
        let bounds = cx
            .debug_bounds(plot)
            .unwrap_or_else(|| panic!("{}: missing plot `{plot}` at {win_w}x{win_h}", check.label));
        assert_bounds_within_viewport(check.label, plot, bounds, check.viewport)
            .unwrap_or_else(|err| panic!("{err}"));
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        assert!(
            w >= check.min_plot_size.0 && h >= check.min_plot_size.1,
            "{}: plot `{plot}` degenerate ({w:.1}x{h:.1}px, min {}x{}) at {win_w}x{win_h}",
            check.label,
            check.min_plot_size.0,
            check.min_plot_size.1
        );
    }
}

#[test]
fn invariant_helpers_catch_overflow_and_overlap() {
    let outside = Bounds {
        origin: gpui::point(px(300.0), px(10.0)),
        size: size(px(32.0), px(40.0)),
    };
    assert!(assert_bounds_within_viewport("t", "btn", outside, (320.0, 568.0)).is_err());

    let inside = Bounds {
        origin: gpui::point(px(10.0), px(10.0)),
        size: size(px(100.0), px(40.0)),
    };
    assert!(assert_bounds_within_viewport("t", "btn", inside, (320.0, 568.0)).is_ok());

    let overlapping = Bounds {
        origin: gpui::point(px(90.0), px(12.0)),
        size: size(px(60.0), px(40.0)),
    };
    assert!(assert_row_non_overlapping("t", &[("a", inside), ("b", overlapping)]).is_err());

    let adjacent = Bounds {
        origin: gpui::point(px(110.0), px(10.0)),
        size: size(px(60.0), px(40.0)),
    };
    assert!(assert_row_non_overlapping("t", &[("a", inside), ("b", adjacent)]).is_ok());
}

#[gpui::test]
async fn speaker_cea2034_respects_layout_invariants_across_viewport_matrix(
    cx: &mut TestAppContext,
) {
    let (window, mut cx) = TestAppBuilder::new().speaker_cea2034(cx);
    for &(name, w, h) in &VIEWPORT_MATRIX {
        let mut check = InvariantCheck::for_viewport(name, (w, h));
        check.inside_viewport = &[
            "graph-options-bar",
            "phone-display",
            "opt-reset",
            "frequency-cursor-area",
        ];
        check.horizontal_rows = &[&["graph-picker-trigger", "phone-display", "opt-reset"]];
        check.plot_selector = Some("frequency-cursor-area");
        // Compact landscape (780x360) has tighter vertical budget for the field.
        check.min_plot_size = (160.0, if h < 400.0 { 80.0 } else { 96.0 });
        assert_layout_invariants(window, &mut cx, &check);
    }
}

#[gpui::test]
async fn speaker_cea2034_dark_large_text_respects_layout_invariants(cx: &mut TestAppContext) {
    let (window, mut cx) = TestAppBuilder::new()
        .dark()
        .large_text()
        .speaker_cea2034(cx);
    for &(name, w, h) in &[
        ("phone_portrait_dark_large", 390.0, 844.0),
        ("tablet_landscape_dark_large", 1024.0, 768.0),
        ("desktop_dark_large", 1440.0, 900.0),
    ] {
        let mut check = InvariantCheck::for_viewport(name, (w, h));
        check.inside_viewport = &[
            "graph-options-bar",
            "phone-display",
            "frequency-cursor-area",
        ];
        check.plot_selector = Some("frequency-cursor-area");
        assert_layout_invariants(window, &mut cx, &check);
    }
}

#[gpui::test]
async fn browse_shell_is_stable_across_viewport_matrix(cx: &mut TestAppContext) {
    let (window, mut cx) = TestAppBuilder::new().browse(cx);
    for &(name, w, h) in &VIEWPORT_MATRIX {
        let mut check = InvariantCheck::for_viewport(name, (w, h));
        check.inside_viewport = &[
            "browse-header",
            "browse-search",
            "browse-filters",
            "browse-sort-menu",
            "browse-grid",
            "browse-list",
            "command-palette-open",
        ];
        check.horizontal_rows = &[&[
            "open-root-menu",
            "browse-search",
            "browse-filters",
            "browse-sort-menu",
            "browse-grid",
            "browse-list",
            "command-palette-open",
        ]];
        assert_layout_invariants(window, &mut cx, &check);
        assert!(
            cx.debug_bounds("catalog-source").is_none(),
            "{name}: catalog-source should not occupy the Browse top row"
        );
        // Every visible icon button in the Browse top row must share identical dimensions.
        let icon_buttons: Vec<_> = [
            "open-root-menu",
            "browse-filters",
            "browse-sort-menu",
            "browse-grid",
            "browse-list",
        ]
        .into_iter()
        .filter_map(|sel| cx.debug_bounds(sel).map(|b| (sel, b)))
        .collect();
        if let Some((first_name, first)) = icon_buttons.first() {
            for (sel, bounds) in &icon_buttons[1..] {
                assert!(
                    (f32::from(bounds.size.width) - f32::from(first.size.width)).abs() <= 1.0
                        && (f32::from(bounds.size.height) - f32::from(first.size.height)).abs()
                            <= 1.0,
                    "{name}: {sel} ({:?}) must match {first_name} ({:?})",
                    bounds.size,
                    first.size
                );
            }
        }
    }
}

#[gpui::test]
async fn speaker_contour_is_stable_across_viewport_matrix(cx: &mut TestAppContext) {
    let (window, mut cx) = TestAppBuilder::new().speaker_contour(cx);
    for &(name, w, h) in &VIEWPORT_MATRIX {
        let mut check = InvariantCheck::for_viewport(name, (w, h));
        check.inside_viewport = &["graph-options-bar", "phone-display", "contour-map-field"];
        check.horizontal_rows = &[&["graph-picker-trigger", "phone-display", "opt-reset"]];
        assert_layout_invariants(window, &mut cx, &check);
    }
}

#[gpui::test]
async fn iphone_mini_width_375_has_no_horizontal_overflow(cx: &mut TestAppContext) {
    let (window, mut cx) = TestAppBuilder::new().speaker_cea2034(cx);
    for width in [364.0_f32, 375.0, 560.0] {
        let mut check = InvariantCheck::for_viewport("boundary", (width, 812.0));
        check.inside_viewport = &[
            "graph-options-bar",
            "phone-display",
            "frequency-cursor-area",
        ];
        check.plot_selector = Some("frequency-cursor-area");
        assert_layout_invariants(window, &mut cx, &check);
    }
}
