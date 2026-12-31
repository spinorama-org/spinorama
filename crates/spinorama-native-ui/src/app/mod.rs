use super::types::Colormap;
use d3rs::color::D3Color;
use d3rs::gpu3d::{Surface3DConfig, SurfacePlotType};
use gpui::{Div, Rgba};
use gpui_ui_kit::theme::Theme;
use std::collections::HashSet;
use std::sync::Arc;

// Shared SPL color domain for contours, surfaces, and spheres.
const CONTOUR_SPL_RANGE: (f64, f64) = (-30.0, 3.0);

/// Comparable fingerprint of `Surface3DConfig` inputs used to skip calling
/// `Surface3DElement::set_config` (which clears `geometry_cache`) on unchanged
/// interactive camera orbit frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Surface3DConfigKey {
    pub(super) colormap: Colormap,
    pub(super) color_bands: u32,
    pub(super) wireframe: bool,
    pub(super) background_rgb_bits: [u32; 3],
    pub(super) opacity_bits: u32,
    pub(super) isolines: bool,
    pub(super) show_grid: bool,
    pub(super) axis_text_scale_bits: u32,
    pub(super) show_colorbar: bool,
    pub(super) billboard_labels: bool,
    pub(super) spherical: bool,
    pub(super) camera_bits: [u32; 3],
}

impl Surface3DConfigKey {
    /// Builds a `Surface3DConfig` matching every field captured in this key,
    /// guaranteeing the config and its cache key never drift apart.
    pub(super) fn build_config(self) -> Surface3DConfig {
        let mut config = Surface3DConfig::new()
            .colormap(self.colormap.surface_colormap())
            .color_bands(self.color_bands)
            .wireframe(self.wireframe)
            .background_color(
                f32::from_bits(self.background_rgb_bits[0]),
                f32::from_bits(self.background_rgb_bits[1]),
                f32::from_bits(self.background_rgb_bits[2]),
            )
            .opacity(f32::from_bits(self.opacity_bits))
            .isolines(self.isolines)
            .show_grid(self.show_grid)
            .axis_text_scale(f32::from_bits(self.axis_text_scale_bits))
            .show_colorbar(self.show_colorbar)
            .billboard_labels(self.billboard_labels)
            .plot_type(if self.spherical {
                SurfacePlotType::Spherical
            } else {
                SurfacePlotType::Cartesian
            });
        if !self.spherical {
            config = config.camera_position(
                f32::from_bits(self.camera_bits[0]),
                f32::from_bits(self.camera_bits[1]),
                f32::from_bits(self.camera_bits[2]),
            );
        }
        config
    }

    /// Standard non-interactive 3D Cartesian surface preview configuration
    /// shared by Gallery and Speaker Details cards.
    ///
    /// The SPL colorbar is rendered outside the WebGPU viewport by
    /// `render_surface_3d_with_colorbar` so it stays half as wide with minimal
    /// right margin on landscape views and moves below the graph on vertical
    /// phone layouts.
    pub(super) fn preview(options: crate::types::GraphDisplayOptions, bg: Rgba) -> Self {
        Self {
            colormap: options.contour_palette,
            color_bands: if options.contour_bands {
                contour_views::CONTOUR_BAND_COUNT
            } else {
                0
            },
            wireframe: false,
            background_rgb_bits: [bg.r.to_bits(), bg.g.to_bits(), bg.b.to_bits()],
            opacity_bits: 1.0_f32.to_bits(),
            isolines: false,
            show_grid: options.grid,
            axis_text_scale_bits: options.text_size.scale().to_bits(),
            show_colorbar: false,
            billboard_labels: false,
            spherical: false,
            camera_bits: [4.0_f32.to_bits(), 45.0_f32.to_bits(), 30.0_f32.to_bits()],
        }
    }
}

/// Renders a speaker CEA2034 or Directivity SPL frequency plot directly from
/// `GenericTrace`s through the unified `render_frequency_chart_spec` pipeline.
#[allow(clippy::too_many_arguments)]
fn render_speaker_freq_plot(
    mut traces: Vec<crate::types::GenericTrace>,
    annotations: &[crate::types::Annotation],
    unmeasured: &[(f64, f64)],
    freq_domain: (f64, f64),
    spl_domain: (f64, f64),
    grid_tickvals: Option<&(Vec<f64>, Vec<f64>)>,
    secondary_axis: Option<crate::types::AxisLayout>,
    size: (f32, f32),
    theme: &Theme,
    display: crate::types::GraphDisplayOptions,
    fit_annotations: bool,
    compact_band_key: bool,
    cursor: Option<crate::render::FrequencyCursor>,
) -> Div {
    let mut all_traces = Vec::with_capacity(unmeasured.len() + traces.len());
    for &(low, high) in unmeasured {
        let mut band = crate::types::GenericTrace::new(crate::types::TraceKind::Scatter, "N/A");
        band.x = vec![low, high, high, low];
        band.y = vec![spl_domain.0, spl_domain.0, spl_domain.1, spl_domain.1];
        band.mode = crate::types::TraceMode::None;
        band.fill = Some(crate::types::TraceFill::ToSelf);
        band.color = D3Color::from_hex(0x90ee90);
        band.fill_color = Some(D3Color::from_hex(0x90ee90));
        band.opacity = 0.3;
        band.show_legend = false;
        all_traces.push(band);
    }
    all_traces.append(&mut traces);

    let (x_ticks, y_ticks) = grid_tickvals
        .map(|(x, y)| (x.clone(), y.clone()))
        .unwrap_or_default();
    let secondary_domain = secondary_axis.as_ref().and_then(|axis| axis.range);
    let plot = crate::types::PlotData {
        traces: all_traces,
        layout: crate::types::PlotLayout {
            title: None,
            x_axis: crate::types::AxisLayout {
                title: "Frequency (Hz)".into(),
                range: Some(freq_domain),
                log: true,
                tick_values: x_ticks,
                tick_text: Vec::new(),
            },
            y_axis: crate::types::AxisLayout {
                title: "SPL (dB)".into(),
                range: Some(spl_domain),
                log: false,
                tick_values: y_ticks,
                tick_text: Vec::new(),
            },
            y_axis2: secondary_axis,
            annotations: annotations.to_vec(),
            fit_annotations,
            polar_radial_range: None,
            hide_zero_line: false,
            subplots: Vec::new(),
        },
    };
    let def = crate::types::GraphDef {
        measurement: "CEA2034",
        label: "CEA2034",
        renderer: crate::types::GraphRenderer::FrequencyChart,
        y_title: "SPL (dB)",
        y_step: 5.0,
    };
    let options = crate::types::GraphDisplayOptions {
        grid: display.grid,
        text_size: display.text_size,
        spl_range: crate::types::SplRangeOption::Auto,
        ..crate::types::GraphDisplayOptions::default()
    };
    let domains = crate::render::generic::FrequencyDomains {
        log_x: true,
        x: freq_domain,
        y: spl_domain,
        secondary: secondary_domain,
    };
    let cursor = cursor.map(|mut c| {
        c.range = Some(freq_domain);
        c.domains = Some(domains);
        c
    });
    let hidden = HashSet::new();
    crate::render::generic::render_frequency_chart_spec(
        crate::render::generic::FrequencyChartSpec {
            plot: &plot,
            def: &def,
            hidden: &hidden,
            size,
            theme,
            options: &options,
            style: crate::render::generic::ChartStyle::Interactive { compact_band_key },
            cursor,
            overlay: None,
        },
    )
}

/// Fingerprint for memoized polar contour color-bin wedge geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PolarContourCacheKey {
    pub(super) data_revision: u64,
    pub(super) freq_min_bits: u64,
    pub(super) freq_max_bits: u64,
    pub(super) colormap: Colormap,
    pub(super) chart_only: bool,
    pub(super) outer_radius_bits: u32,
}

pub(super) type PolarQuadBatch = (Rgba, Vec<[f32; 8]>);

/// Memoized batched quad bins (centered at `(0, 0)`) and SPL bounds for
/// [`SpinoramaApp::render_polar_contour_plot`].
#[derive(Clone)]
pub(super) struct PolarContourCache {
    pub(super) key: PolarContourCacheKey,
    pub(super) spl_min: f64,
    pub(super) spl_max: f64,
    pub(super) bins: Arc<[PolarQuadBatch]>,
}

mod render_cea2034;
mod render_contour;
mod render_contour_2d;
mod render_contour_3d;
mod render_contour_polar;
mod render_directivity;
mod render_legend;
mod render_options_bar;
mod render_sphere;

#[cfg(test)]
use render_cea2034::{
    cea_derived_annotations, cea_derived_trends, cea_derived_zones, cea_overlay_traces,
};
use render_contour_2d::{
    ColorbarColors, ColorbarLayout, axis_bracket, contour_angle_axis_config,
    contour_angle_axis_width, interpolate_spl, render_contour_2d_preview, render_contour_colorbar,
    render_vertical_colorbar, sample_contour_cell, sample_contour_triangle, sample_spl_field,
    vertical_colorbar_column,
};
#[cfg(test)]
use render_contour_3d::surface_frame_points;
use render_contour_3d::{contour_surface_data, render_surface_3d_with_colorbar, watch_surface};
use render_directivity::directivity_line_style;
use render_options_bar::{COLORMAPS, use_compact_phone_display, use_phone_display};
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
pub(crate) mod replay;

mod analysis;
pub(crate) use analysis::StatisticsView;
#[cfg(not(target_family = "wasm"))]
mod autoeq_generate;
mod browse_catalog;
mod catalogs;
mod command_palette;
mod compare;
mod compare_paired;
mod compare_values;
pub(crate) mod contour_views;
mod coverage;
mod data_export;
mod directivity_controls;
mod drag_surface;
mod equalizer;
mod frequency_interaction;
mod frequency_panel;
mod gallery;
mod graph_eq;
mod headphone_plot;
mod headphone_target;
mod headphones;
mod history;
mod icons;
#[cfg(test)]
mod layout_invariants;
mod link_screen;
mod local_measurement;
mod measurement_picker;
mod navigation;
mod overlays;
mod plot_preferences;
mod product_workspace;
mod response_preview;
mod room_fit;
mod session;
mod settings;
mod settings_preview;
mod similar;
mod size_diagram;
mod speaker_figure;
mod speaker_filters;
mod speaker_generic;
mod speaker_info;
mod spinorama_app;
mod stat_chart;
#[cfg(test)]
mod test_harness;
mod text_input;
#[cfg(not(target_family = "wasm"))]
mod update;
mod viewport;

#[cfg(any(target_os = "android", target_os = "ios"))]
#[doc(inline)]
pub use session::ActivitySession;
pub use spinorama_app::*;
