#![allow(
    unused_imports,
    reason = "facade re-exports for batch and generic consumers"
)]
pub mod config;
pub mod enums;
pub mod graph;
pub mod graph_options;
pub(crate) mod inspection;
pub mod plot_curve;
pub mod trace;

pub use config::{BrushOverlay, SecondaryAxisConfig};
pub use d3rs::shape::LinePoint;
pub use enums::{ChartId, Colormap, ContourRenderMode, DirectivityPlane, LoadState, PlotSection};
pub use graph::{GRAPH_CATALOG, GraphDef, GraphRenderer, graph_for_measurement, graph_for_name};
#[allow(
    unused_imports,
    reason = "facade re-exports for the options bar and renderer transforms"
)]
pub use graph_options::{
    ContourScaleLength, ContourScaleThickness, GraphDisplayOptions, GraphPalette, LegendLabels,
    LegendPosition, OptionMenu, OptionMenuKind, PairedArrangement, PlotLineWidth, PlotTextSize,
    SmoothOption, SplRangeOption, apply_display_options, load_graph_options, menus_for,
    save_graph_options, smooth_octaves_xy,
};
pub use plot_curve::PlotCurve;
pub use trace::{
    Annotation, AxisLayout, GenericTrace, PlotData, PlotLayout, SubplotCell, TraceFill, TraceKind,
    TraceMode, parse_plotly_color,
};
