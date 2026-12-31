#![allow(
    unused_imports,
    reason = "r2factor facade keeps shared imports for split render modules"
)]

use super::render::{
    legend::LegendLayout,
    plot_text::{render_axis, render_glyph_text},
    render_freq_spl_plot,
};
use super::types::{
    BrushOverlay, ChartId, Colormap, ContourRenderMode, DirectivityPlane, LinePoint, LoadState,
    PlotCurve, PlotSection, SecondaryAxisConfig,
};
use super::utils::{
    CEA2034_CURVES, ChartTheme, cea2034_colors, format_frequency, get_angle_range,
    interpolate_spl_at_frequency,
};
use crate::api::Runtime;
use crate::api::{
    ContourPlotData, extract_cea2034_curves_original, fetch_available_speakers, fetch_contour_data,
    fetch_directivity_data, fetch_measurement_plot_data,
};
use crate::api::{Curve, DirectivityData};
use d3rs::axis::AxisConfig;
use d3rs::brush::{BrushSelection, BrushState};
use d3rs::color::D3Color;
use d3rs::gpu3d::{
    Surface3DConfig, Surface3DElement, Surface3DState, SurfaceData as Surface3DData,
    SurfacePlotType,
};
use d3rs::grid::{GridConfig, render_grid};
use d3rs::scale::{LinearScale, LogScale};
use d3rs::shape::StrokeDashArray;
use d3rs::shape::{ContourConfig, HeatmapData, render_heatmap_selected as render_heatmap};
use d3rs::text::GlyphTextConfig;
use d3rs::zoom::ZoomState;
use gpui::prelude::*;
use gpui::{deferred, *};
use gpui_builder::{
    Axis, ContainerNode, LayoutNode, Sizing, SlotNode, SolvedNode, solve, types::LayoutPreferences,
};
use gpui_design::{DesignExt, DesignSystem};
use gpui_ui_kit::theme::{Theme, ThemeExt};
use gpui_ui_kit::{SelectOption, Spinner, SpinnerSize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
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

include!("render_cea2034.rs");
include!("render_directivity.rs");
include!("render_contour.rs");
include!("render_contour_2d.rs");
include!("render_contour_3d.rs");
include!("render_contour_old.rs");
include!("render_contour_polar.rs");
include!("render_legend.rs");
include!("render_options_bar.rs");
include!("render_polar.rs");
mod render_sphere;
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
pub(crate) mod replay;

mod analysis;
pub(crate) use analysis::StatisticsView;
#[cfg(not(target_family = "wasm"))]
mod autoeq_generate;
mod catalogs;
mod collection;
mod command_palette;
mod compare;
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
mod picture_viewer;
mod plot_preferences;
mod product_workspace;
mod published_picture;
mod response_preview;
mod room_fit;
mod saved_views;
mod session;
mod settings;
mod settings_preview;
mod similar;
mod size_diagram;
mod speaker_figure;
mod speaker_filters;
mod speaker_info;
mod spinorama_app;
mod stat_chart;
#[cfg(test)]
mod test_harness;
mod text_input;
mod viewport;

#[cfg(any(target_os = "android", target_os = "ios"))]
#[doc(inline)]
pub use session::ActivitySession;
pub use spinorama_app::*;
