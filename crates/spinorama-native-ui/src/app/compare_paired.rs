//! Paired chart layout and rendering (2D contour, 3D surface, globe, frequency,
//! and polar) shared by Compare and Similar speakers views.

use super::SpinoramaApp;
use super::compare::COMPARE_LABEL_ROW;
use super::contour_views::{self, ContourColors};
use super::directivity_controls;
use crate::catalog::MeasurementRef;
use crate::comparison::{PairedPlot, Request};
use crate::render::{render_generic_freq_chart, render_generic_polar};
use crate::types::{
    GraphDisplayOptions, GraphRenderer, PairedArrangement, apply_display_options, graph_for_name,
};
use d3rs::gpu3d::{Surface3DElement, Surface3DState};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, RenderImage, Rgba, Role, ScrollDelta, ScrollWheelEvent,
    Stateful, div, px,
};
use gpui_ui_kit::theme::ThemeExt;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

pub(super) fn comparison_label(index: usize, measurement: &MeasurementRef) -> Stateful<Div> {
    let label = comparison_label_text(index, measurement);
    div()
        .id(("comparison-measurement-label", index))
        .role(Role::Paragraph)
        .aria_label(label.clone())
        .child(label)
}

pub(super) fn comparison_label_text(index: usize, measurement: &MeasurementRef) -> String {
    let side = ["A", "B"][index];
    format!("{side} · {} · {}", measurement.speaker, measurement.label())
}

pub(super) fn comparison_curve_label(name: &str, labels: crate::types::LegendLabels) -> String {
    for prefix in ["A · ", "B · "] {
        if let Some(name) = name.strip_prefix(prefix) {
            return format!("{prefix}{}", labels.format(name));
        }
    }
    labels.format(name).to_owned()
}

pub(super) fn comparison_swatch(color: Rgba, dashed: bool) -> Div {
    if dashed {
        div()
            .flex()
            .flex_none()
            .gap(px(2.0))
            .children((0..3).map(|_| div().w(px(4.0)).h(px(2.0)).bg(color)))
    } else {
        div().flex_none().w(px(16.0)).h(px(2.0)).bg(color)
    }
}

pub(super) const PAIR_GAP: f32 = 12.0;
// Leave room for the frequency axes, legend, and measurement label in each column.
const MIN_PAIR_COLUMN_WIDTH: f32 = 264.0;

pub(super) fn comparison_columns(
    width: f32,
    height: f32,
    expanded: bool,
    arrangement: PairedArrangement,
) -> (bool, f32) {
    let min_auto_width = if expanded { 600.0 } else { 680.0 };
    let wide = match arrangement {
        PairedArrangement::Auto => width > min_auto_width && width > height,
        PairedArrangement::Stacked => false,
        PairedArrangement::SideBySide => width >= 2.0 * MIN_PAIR_COLUMN_WIDTH + PAIR_GAP,
    };
    (
        wide,
        if wide {
            (width - PAIR_GAP) / 2.0
        } else {
            width
        },
    )
}

pub(super) enum PairLayout {
    Inline(f32),
    Preview(f32),
    Expanded(f32),
}

#[derive(Clone, Copy)]
pub(super) struct SurfaceOptions {
    pub(super) wireframe: bool,
    pub(super) isolines: bool,
    pub(super) show_grid: bool,
    pub(super) opacity: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paired_data_views(
    request: &Request,
    plots: &[Option<PairedPlot>; 2],
    width: f32,
    layout: PairLayout,
    options: GraphDisplayOptions,
    surface: SurfaceOptions,
    surface_state: Rc<RefCell<Surface3DState>>,
    surface_elements: &RefCell<[Option<(Surface3DElement, super::Surface3DConfigKey)>; 2]>,
    cx: &mut Context<SpinoramaApp>,
) -> Div {
    let expanded = matches!(layout, PairLayout::Expanded(_));
    let height = match layout {
        PairLayout::Inline(h) | PairLayout::Preview(h) | PairLayout::Expanded(h) => h,
    };
    let (wide, pane_width) =
        comparison_columns(width, height, expanded, options.paired_arrangement);
    let per_pane = if !wide {
        (height - PAIR_GAP) * 0.5
    } else {
        height
    };
    let plot_height = (per_pane - COMPARE_LABEL_ROW - 12.0).max(200.0);
    let def = graph_for_name(request.graph);
    let theme = cx.theme();
    let bg = theme.surface;

    div()
        .flex()
        .gap(px(PAIR_GAP))
        .when(!wide, |el| el.flex_col())
        .children(plots.iter().zip(&request.measurements).enumerate().map(
            |(index, (plot, measurement))| {
                let (side, id) = [("A", "compare-data-a"), ("B", "compare-data-b")][index];
                let identity =
                    format!("{side} · {} · {}", measurement.speaker, measurement.label());
                let header = div().flex().items_center().justify_between().gap_2().child(
                    div()
                        .min_w_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(expanded, |el| el.text_sm().truncate())
                        .child(identity.clone()),
                );

                let content: AnyElement = match (plot, def.map(|d| d.renderer)) {
                    (Some(PairedPlot::Contour(grid)), Some(GraphRenderer::Surface3d)) => {
                        let color_bands = if options.contour_bands {
                            contour_views::CONTOUR_BAND_COUNT
                        } else {
                            0
                        };
                        let text_scale = options.text_size.scale();
                        let config_key = super::Surface3DConfigKey {
                            colormap: options.contour_palette,
                            color_bands,
                            wireframe: surface.wireframe,
                            background_rgb_bits: [bg.r.to_bits(), bg.g.to_bits(), bg.b.to_bits()],
                            opacity_bits: surface.opacity.to_bits(),
                            isolines: surface.isolines,
                            show_grid: surface.show_grid,
                            axis_text_scale_bits: text_scale.to_bits(),
                            show_colorbar: false,
                            billboard_labels: false,
                            spherical: false,
                            camera_bits: [
                                4.0_f32.to_bits(),
                                45.0_f32.to_bits(),
                                30.0_f32.to_bits(),
                            ],
                        };
                        let mut elements = surface_elements.borrow_mut();
                        let element = if let Some((existing, prev_key)) = elements[index].as_mut() {
                            if *prev_key != config_key {
                                existing.set_config(config_key.build_config());
                                *prev_key = config_key;
                            }
                            existing.clone()
                        } else {
                            let data = super::contour_surface_data(grid, None);
                            let created = Surface3DElement::new(data, config_key.build_config())
                                .with_state(surface_state.clone());
                            elements[index] = Some((created.clone(), config_key));
                            created
                        };
                        let surface_aspect =
                            super::frequency_panel::surface_3d_aspect(pane_width, plot_height);
                        let (surface_w, surface_h) = spinorama_dsp::plot_style::fit_aspect_box(
                            pane_width,
                            plot_height,
                            surface_aspect,
                            160.0,
                        );
                        let scroll_state = surface_state.clone();
                        let pane = div()
                            .id(("compare-surface-3d", index))
                            .debug_selector(move || format!("compare-surface-3d-{index}"))
                            .relative()
                            .size_full()
                            .bg(bg)
                            .overflow_hidden()
                            .child(element);
                        let (pane, viewport_height) = directivity_controls::bind_orbit_surface(
                            pane,
                            surface_state.clone(),
                            None,
                            cx,
                        );
                        let orbit_pane = pane.on_scroll_wheel(cx.listener(
                            move |app, event: &ScrollWheelEvent, _, cx| {
                                if app.orbit_touches.is_active() {
                                    cx.stop_propagation();
                                    return;
                                }
                                let mut state = scroll_state.borrow_mut();
                                if event.modifiers.shift && !event.modifiers.control {
                                    let (dx, dy) =
                                        directivity_controls::wheel_pixel_delta(event.delta);
                                    directivity_controls::pan_orbit(
                                        &mut state,
                                        gpui::Point::default(),
                                        gpui::point(px(dx), px(dy)),
                                        viewport_height.get(),
                                    );
                                } else {
                                    let delta = match event.delta {
                                        ScrollDelta::Lines(lines) => lines.y * 0.5,
                                        ScrollDelta::Pixels(pixels) => f32::from(pixels.y) * 0.01,
                                    };
                                    state.controls.zoom(delta);
                                    state.update_camera();
                                }
                                cx.notify();
                            },
                        ));
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(super::render_surface_3d_with_colorbar(
                                orbit_pane,
                                (surface_w, surface_h),
                                !wide,
                                options,
                                &theme,
                            ))
                            .into_any_element()
                    }
                    (Some(PairedPlot::Contour(grid)), Some(GraphRenderer::Contour)) => {
                        render_paired_contour_2d(grid, pane_width, plot_height, options, &theme)
                            .into_any_element()
                    }
                    (Some(PairedPlot::Contour(grid)), Some(GraphRenderer::Sphere)) => {
                        render_paired_globe(grid, pane_width, plot_height, options, &theme)
                            .into_any_element()
                    }
                    (Some(PairedPlot::Frequency(plot)), _) => {
                        if let Some(def) = def {
                            let mut styled = apply_display_options(plot, &options);
                            crate::render::adapt_plot_colors(&mut styled, options.palette, &theme);
                            let hidden = HashSet::new();
                            let (freq_w, freq_h) = spinorama_dsp::plot_style::fit_aspect_box(
                                pane_width,
                                plot_height,
                                spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
                                120.0,
                            );
                            div()
                                .flex()
                                .justify_center()
                                .child(render_generic_freq_chart(
                                    &styled, def, &hidden, freq_w, freq_h, &theme, &options,
                                ))
                                .into_any_element()
                        } else {
                            div()
                                .text_sm()
                                .text_color(theme.text_secondary)
                                .child("No measurement data available for this graph.")
                                .into_any_element()
                        }
                    }
                    (Some(PairedPlot::Polar(plot)), _) => {
                        let mut styled = apply_display_options(plot, &options);
                        crate::render::adapt_plot_colors(&mut styled, options.palette, &theme);
                        let hidden = HashSet::new();
                        let size = pane_width.min(plot_height);
                        div()
                            .flex()
                            .justify_center()
                            .child(render_generic_polar(
                                &styled,
                                &hidden,
                                size,
                                &theme,
                                Some(&options),
                            ))
                            .into_any_element()
                    }
                    _ => div()
                        .id(("missing-comparison-data", index))
                        .role(Role::Group)
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child("No measurement data available for this graph.")
                        .into_any_element(),
                };

                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .role(Role::Group)
                    .aria_label(identity)
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(header)
                    .child(content)
            },
        ))
}

fn render_paired_contour_2d(
    grid: &crate::api::ContourPlotData,
    width: f32,
    height: f32,
    options: GraphDisplayOptions,
    theme: &gpui_ui_kit::theme::Theme,
) -> Div {
    let colors = ContourColors {
        palette: options.contour_palette,
        bands: options.contour_bands,
    };
    let Some(rgba) = contour_views::preview_raster(grid, colors, false) else {
        return div()
            .text_sm()
            .text_color(theme.text_secondary)
            .child("No contour data available for this measurement.");
    };
    let raster = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
    // Keep paired 2D contours proportional (~1.6:1 field) instead of stretching
    // vertically to fill tall panes. Account for axis + colorbar chrome so both
    // side-by-side and stacked panes stay readable.
    let axis_chrome_x = 58.0_f32;
    let axis_chrome_y = if options.colorbar { 84.0_f32 } else { 48.0_f32 };
    let max_field_w = (width - axis_chrome_x).max(80.0);
    let max_field_h = (height - axis_chrome_y).max(116.0);
    let (field_w, field_h) = spinorama_dsp::plot_style::fit_aspect_box(
        max_field_w,
        max_field_h,
        spinorama_dsp::plot_style::CONTOUR_FRAME_ASPECT,
        116.0,
    );
    let fitted_w = (field_w + axis_chrome_x).min(width);
    let fitted_h = (field_h + axis_chrome_y).min(height);
    div()
        .w_full()
        .flex()
        .justify_center()
        .child(
            div()
                .w(px(fitted_w))
                .h(px(fitted_h))
                .child(super::render_contour_2d_preview(
                    grid,
                    raster,
                    options,
                    (fitted_w, fitted_h),
                    theme,
                )),
        )
}

fn render_paired_globe(
    grid: &crate::api::ContourPlotData,
    width: f32,
    height: f32,
    options: GraphDisplayOptions,
    theme: &gpui_ui_kit::theme::Theme,
) -> Div {
    let colors = ContourColors {
        palette: options.contour_palette,
        bands: options.contour_bands,
    };
    let Some(axes) = contour_views::ContourAxes::from_grid(grid) else {
        return div()
            .text_sm()
            .text_color(theme.text_secondary)
            .child("No globe data available for this measurement.");
    };
    let Some(rgba) = contour_views::preview_raster(grid, colors, true) else {
        return div()
            .text_sm()
            .text_color(theme.text_secondary)
            .child("No globe data available for this measurement.");
    };
    let raster = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
    contour_views::globe::render_globe_preview(axes, raster, options, (width, height), theme)
}

#[cfg(test)]
mod tests {
    use super::{PAIR_GAP, comparison_columns};
    use crate::types::PairedArrangement;

    #[test]
    fn auto_arrangement_stacks_in_portrait_and_square_panes() {
        // Portrait iPad / tall desktop with left Compare sidebar: wide enough for
        // two columns by width alone (> 680 px), but taller than wide -> A over B.
        for (w, h, expanded) in [
            (740.0, 1200.0, false),
            (684.0, 1218.0, false),
            (760.0, 952.0, false),
            (760.0, 760.0, false),
            (688.0, 900.0, true),
            (374.0, 680.0, false),
        ] {
            let (wide, pane_w) = comparison_columns(w, h, expanded, PairedArrangement::Auto);
            assert!(
                !wide,
                "expected stacked layout for pane {w}x{h} (expanded={expanded})"
            );
            assert_eq!(pane_w, w);
        }
    }

    #[test]
    fn auto_arrangement_places_side_by_side_in_landscape_panes() {
        for (w, h, expanded) in [
            (860.0, 752.0, false),
            (1100.0, 752.0, false),
            (684.0, 620.0, false),
            (748.0, 260.0, false),
            (648.0, 280.0, true),
        ] {
            let (wide, pane_w) = comparison_columns(w, h, expanded, PairedArrangement::Auto);
            assert!(
                wide,
                "expected side-by-side layout for pane {w}x{h} (expanded={expanded})"
            );
            assert_eq!(pane_w, (w - PAIR_GAP) / 2.0);
        }
    }

    #[test]
    fn explicit_arrangement_overrides_auto_shape_rule() {
        assert!(!comparison_columns(1100.0, 752.0, false, PairedArrangement::Stacked).0);
        assert!(comparison_columns(740.0, 1200.0, false, PairedArrangement::SideBySide).0);
        assert!(!comparison_columns(390.0, 844.0, false, PairedArrangement::SideBySide).0);
    }
}
