use super::super::types::{ChartId, ContourRenderMode, DirectivityPlane, LoadState, PlotSection};
use super::analysis::Analysis;
use super::catalogs::CatalogFreshness;
use super::compare::Compare;
use super::contour_views::ContourInspection;
use super::directivity_controls::{OrbitFit, OrbitTouches};
use super::equalizer::Equalizer;
use super::frequency_interaction::FrequencyInspection;
use super::gallery::Gallery;
use super::headphones::Headphones;
use super::link_screen::Links;
use super::navigation::{Page, SpeakerListState};
use super::picture_viewer::PictureViewer;
use super::published_picture::PublishedPicture;
use super::settings::Settings;
use super::similar::Similar;
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
#[path = "visual_fixture.rs"]
mod visual_fixture;
use crate::api::Runtime;
use crate::api::{AngularPlot, Curve, DirectivityData};
use crate::api::{ContourPlotData, SpeakerPlots, extract_cea2034_curves_original, parse_plot};
use crate::catalog::{Catalog, MeasurementRef};
use crate::preferences::LocalState;
use crate::preferences::PlotOverrides;
use crate::published_catalog::CatalogManifest;
use crate::render::{
    frequency_band_key_height, interactive_frequency_axis_height, legend::LegendLayout,
    render_generic_bars, render_generic_freq_chart, render_generic_polar, render_generic_subplots,
};
use crate::types::{GRAPH_CATALOG, GraphDef, GraphRenderer, PlotData};
use d3rs::brush::{BrushSelection, BrushState};
use d3rs::color::D3Color;
use d3rs::gpu3d::{Surface3DState, SurfacePlotType};
use d3rs::scale::{LinearScale, LogScale};
use d3rs::zoom::ZoomState;
use gpui::prelude::*;
use gpui::{deferred, *};
use gpui_builder::{
    Axis, ContainerNode, LayoutNode, Sizing, SlotNode, solve, types::LayoutPreferences,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{SelectOption, Spinner, SpinnerSize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Chooses which content must render to finish a mobile startup measurement.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MobileStartupTarget {
    /// Speaker search with at least one result.
    Browse,
    /// An interactive CEA2034 chart opened by a timing link.
    Cea2034,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl MobileStartupTarget {
    /// Decodes the startup target passed by the platform host.
    pub fn from_host(code: i32) -> Option<Self> {
        match code {
            1 => Some(Self::Browse),
            2 => Some(Self::Cea2034),
            _ => None,
        }
    }
}

/// Identifies the content rendered for the mobile startup measurement.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Clone, Copy)]
pub enum MobileStartupFrame {
    /// Browse loaded current speaker results.
    Browse,
    /// Browse opened a saved speaker catalog.
    CachedBrowse,
    /// The chart used an API response.
    LiveCea2034,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl MobileStartupFrame {
    /// Gives both platform timelines the same content and source label.
    pub fn label(self) -> &'static std::ffi::CStr {
        match self {
            Self::Browse => c"browse-current",
            Self::CachedBrowse => c"browse-cached",
            Self::LiveCea2034 => c"cea2034-live",
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
struct MobileStartup {
    target: MobileStartupTarget,
    report: Box<dyn FnOnce(MobileStartupFrame)>,
}

/// Cache key for solved CEA annotations: SPL domain, DI domain,
/// hidden curves, and curve colours.
pub(super) type CeaAnnotationKey = (
    (f64, f64),
    (f64, f64),
    Vec<String>,
    Vec<d3rs::color::D3Color>,
);

/// Solved CEA slope-annotation placements, retained across repaints.
#[derive(Clone)]
pub(super) struct CeaAnnotationCache {
    pub(super) key: CeaAnnotationKey,
    pub(super) annotations: Vec<crate::types::Annotation>,
}

#[derive(Clone, Copy)]
enum SpeakerPlotKind {
    Cea2034,
    Directivity(DirectivityPlane),
    Contour,
}

impl SpeakerPlotKind {
    fn for_section(section: PlotSection, polar_plane: DirectivityPlane) -> Self {
        match section {
            PlotSection::HorizontalSPL | PlotSection::SurfaceSphere => {
                Self::Directivity(DirectivityPlane::Horizontal)
            }
            PlotSection::VerticalSPL => Self::Directivity(DirectivityPlane::Vertical),
            PlotSection::PolarDirectivity => Self::Directivity(polar_plane),
            PlotSection::Contour | PlotSection::Surface3D | PlotSection::PolarContour => {
                Self::Contour
            }
            _ => Self::Cea2034,
        }
    }

    async fn load(
        self,
        request: SpeakerPlots<'_>,
        cea_measurement: &str,
    ) -> Result<LoadedSpeakerPlot, String> {
        match self {
            Self::Cea2034 => {
                let plot = request.measurement(cea_measurement).await?;
                Ok(LoadedSpeakerPlot::Cea2034(
                    extract_cea2034_curves_original(&plot, cea_measurement)?,
                    Box::new(parse_plot(&plot)?),
                ))
            }
            Self::Directivity(plane) => request
                .directivity(plane)
                .await
                .map(|plot| LoadedSpeakerPlot::Directivity(plane, plot)),
            Self::Contour => request
                .contour("SPL Horizontal Contour")
                .await
                .map(LoadedSpeakerPlot::Contour),
        }
    }
}

enum LoadedSpeakerPlot {
    Cea2034(HashMap<String, Curve>, Box<PlotData>),
    Directivity(DirectivityPlane, AngularPlot),
    Contour(ContourPlotData),
}

/// Main application state
pub struct SpinoramaApp {
    pub runtime: Arc<Runtime>,
    // Speaker list
    pub speakers: Vec<String>,
    pub speakers_load_state: LoadState,
    // Version list for selected speaker
    pub versions: Vec<String>,
    pub versions_load_state: LoadState,
    // Selection state
    pub selected_speaker: Option<String>,
    pub selected_version: Option<String>,
    pub selected_measurement: String,
    // Data state
    pub cea2034_curves: HashMap<String, Curve>,
    /// Full parsed CEA2034 payload, retained for trend/zone/annotation overlays.
    pub cea_plot: Option<PlotData>,
    pub(super) cea_annotation_cache: Rc<RefCell<Option<CeaAnnotationCache>>>,
    pub directivity_data: Option<DirectivityData>,
    pub(super) directivity_unmeasured: [Vec<(f64, f64)>; 2],
    pub contour_data: Option<ContourPlotData>,
    pub(super) contour_data_revision: u64,
    pub(super) contour_inspection: ContourInspection,
    pub data_load_state: LoadState,
    directivity_load_state: [LoadState; 2],
    contour_load_state: LoadState,
    speaker_plot_tasks: Vec<Task<()>>,
    // UI state
    pub(super) page: Page,
    /// Last applied screen-capture protection state (restricted
    /// measurement on screen); see `crate::secure_window`.
    capture_protected: bool,
    pub(super) room_fit_ui: super::room_fit::RoomFitUi,
    pub(super) speaker_picture: Option<(String, Option<Arc<gpui::Image>>)>,
    pub(super) palette_open: bool,
    pub(super) root_menu_open: bool,
    pub(super) palette_return_focus: Option<gpui::FocusHandle>,
    pub(super) palette_query: String,
    pub(super) palette_selected: usize,
    pub(super) palette_entries: Vec<(String, String, &'static str)>,
    pub(super) palette_labels: Vec<String>,
    pub(super) palette_focus: gpui::FocusHandle,
    /// One-shot back target: a graph opened from the gallery returns there.
    pub(super) gallery_return: bool,
    pub(super) data_export_status: Option<String>,
    pub(super) data_export_open: bool,
    pub(super) saved_category: super::navigation::SavedCategory,
    pub(super) collection_ui: super::collection::CollectionUi,
    pub(super) local_measurement: super::local_measurement::LocalMeasurementUi,
    /// Shell language (miniapp i18n), persisted in preferences.
    pub(super) language: gpui_ui_kit::i18n::Language,
    pub(super) links: Links,
    safe_area: fn() -> Edges<Pixels>,
    pub(super) online_requests: bool,
    pub(super) browse: SpeakerListState,
    pub(super) gallery: Gallery,
    pub(super) compare: Compare,
    pub(super) history: super::history::NavigationHistory,
    pub(super) similar: Similar,
    pub(super) analysis: Analysis,
    pub(super) eq: Equalizer,
    pub(super) headphones: Headphones,
    pub(super) local_state: LocalState,
    pub(super) settings: Settings,
    pub(super) catalog: Option<Catalog>,
    pub(super) catalog_preview: Option<Catalog>,
    pub(super) catalog_load: LoadState,
    pub(super) catalog_source_count: Option<usize>,
    pub(super) catalog_source_open: bool,
    pub(super) catalog_checked_at: Option<std::time::SystemTime>,
    pub(super) catalog_freshness: CatalogFreshness,
    pub(super) catalog_refreshing: bool,
    pub(super) catalog_revision: Option<CatalogManifest>,
    pub(super) catalog_cache_checked: bool,
    pub(super) speaker_back: Page,
    published_measurement: Option<MeasurementRef>,
    pub(super) published_picture: PublishedPicture,
    pub(super) picture_viewer: Option<PictureViewer>,
    pub(super) expanded_eq_graph: Option<super::graph_eq::ExpandedGraph>,
    pub current_section: PlotSection,
    pub speaker_dropdown_open: bool,
    pub version_dropdown_open: bool,
    pub(super) measurement_query: Option<String>,
    pub(super) speaker_section: super::product_workspace::Section,
    pub(super) headphone_section: super::product_workspace::Section,
    pub(super) product_chart_expanded: bool,
    pub section_dropdown_open: bool,
    pub hidden_cea2034_curves: HashSet<String>,
    pub hidden_directivity_curves: HashSet<String>,
    // Contour render mode for each plot (SPL Horizontal Contour, Directivity Contour)
    pub contour_mode_spl: ContourRenderMode,
    pub contour_mode_directivity: ContourRenderMode,
    // Colormap selection for contour plots
    // Zoom state for frequency/SPL plots (CEA2034, horizontal/vertical SPL)
    pub freq_spl_zoom: ZoomState,
    pub freq_spl_brush: BrushState,
    // Zoom state for SPL contour plot
    pub spl_contour_zoom: ZoomState,
    #[allow(dead_code)]
    pub spl_contour_brush: BrushState,
    // Zoom state for directivity contour plot
    pub directivity_contour_zoom: ZoomState,
    #[allow(dead_code)]
    pub directivity_contour_brush: BrushState,
    pub(super) frequency_inspection: FrequencyInspection,

    // Polar directivity plot state
    pub polar_selected_frequencies: Vec<f64>,
    pub polar_plane: DirectivityPlane,

    // 3D surface plot state
    pub surface_rotation_azimuth: f32,
    pub surface_rotation_elevation: f32,
    pub surface_state: Rc<RefCell<Surface3DState>>,
    pub(super) sphere_state: Rc<RefCell<Surface3DState>>,
    pub(super) surface_fit: OrbitFit,
    pub(super) sphere_fit: OrbitFit,
    pub(super) directivity_focus: FocusHandle,
    pub(super) camera_controls_open: bool,
    pub(super) orbit_touches: OrbitTouches,
    pub(super) surface_element: Option<d3rs::gpu3d::Surface3DElement>,
    pub(super) sphere_element: Option<d3rs::gpu3d::Surface3DElement>,
    pub(super) surface_data_revision: u64,
    pub(super) sphere_data_revision: Option<(u64, u64, bool)>,
    pub(super) surface_config_key: Option<super::Surface3DConfigKey>,
    pub(super) sphere_config_key: Option<super::Surface3DConfigKey>,
    pub surface_wireframe: bool,
    pub surface_isolines: bool,
    pub surface_opacity: f32,
    #[allow(dead_code)]
    pub surface_plot_type: SurfacePlotType,
    pub surface_show_grid: bool,
    pub sphere_freq_idx: usize,

    // Polar contour plot state
    pub polar_contour_freq_range: (f64, f64),
    pub(super) polar_contour_cache: RefCell<Option<super::PolarContourCache>>,

    // Layout: available content dimensions (updated each render)
    pub content_width: f32,
    pub content_height: f32,
    pub(super) viewport: super::viewport::ViewportLayout,
    pub(super) desktop_menu_visible: bool,
    pub(super) desktop_rail_visible: bool,
    pub(super) desktop_rail_open: bool,

    // Static image generation (headless capture): render only the chart
    // content, optionally with external title, trace colors and DI domain
    // taken from the source Plotly payload.
    /// Display a published graph when the interactive measurement is unavailable.
    pub picture_mode: bool,
    speaker_revision: u64,
    // Generic graph (all spinorama.org plots) state
    pub generic_plot: Option<PlotData>,
    pub(super) generic_contour: Option<ContourPlotData>,
    pub generic_load_state: LoadState,
    pub(super) generic_load_task: Option<Task<()>>,
    pub selected_graph_index: usize,
    pub(super) subplot_choice: usize,
    pub(super) subplot_expanded: bool,
    pub graph_dropdown_open: bool,
    pub(super) graph_search: Option<String>,
    pub(super) speaker_saved_images: Option<(MeasurementRef, Vec<usize>)>,
    speaker_saved_images_check: Option<Task<()>>,
    pub hidden_generic_traces: HashSet<String>,
    show_delay_below: bool,
    /// Defaults shared across chart families.
    pub graph_options: crate::types::GraphDisplayOptions,
    pub(super) view_display: PlotOverrides,
    pub options_menu_open: Option<crate::types::OptionMenu>,
    /// Keyboard highlight of the one open toolkit Select menu.
    pub(super) menu_highlight: Option<usize>,
    pub(super) display_open: bool,
    pub(super) display_curves_open: bool,
    pub(super) curves_focus: FocusHandle,
    pub(super) curves_scroll: ScrollHandle,
    pub(super) curves_query: String,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    mobile_startup: Option<MobileStartup>,

    pub chart_only: bool,
    pub title_override: Option<String>,
    pub trace_colors: HashMap<String, D3Color>,
    /// Per-curve marker shapes for the CEA2034 view (scan style).
    pub cea_marker_symbols: HashMap<String, d3rs::shape::SymbolType>,
    /// Per-curve marker sizes for the CEA2034 view (scan style).
    pub cea_marker_sizes: HashMap<String, f32>,
    /// Dense grid tick values (x hertz, y dB) for the CEA2034 view.
    pub cea_grid_tickvals: Option<(Vec<f64>, Vec<f64>)>,
    pub di_domain: (f64, f64),
    pub contour_plane_label: &'static str,
}

impl SpinoramaApp {
    pub(super) fn solve_shell_layout(
        &self,
        width: f32,
        height: f32,
        header_height: f32,
        options_height: f32,
    ) -> (f32, f32, f32, f32, f32, f32) {
        let content_min = if self.page == Page::Speaker && !self.chart_only {
            0.0
        } else {
            300.0
        };
        let root_children: &[LayoutNode<'_>] = &[
            SlotNode::new("header", Sizing::Fixed(header_height)).into_node(),
            SlotNode::new("options", Sizing::Fixed(options_height)).into_node(),
            SlotNode::new("content", Sizing::flex(content_min)).into_node(),
        ];
        let root = ContainerNode::new("root", Axis::Vertical, Sizing::flex(0.0), root_children)
            .into_node();
        let prefs = LayoutPreferences::new(&[], &[]);
        let solved = solve(&root, width, height, &prefs);
        let header = solved.find("header").unwrap_or(&solved);
        let options = solved.find("options").unwrap_or(&solved);
        let content = solved.find("content").unwrap_or(&solved);
        (
            header.width,
            header.height,
            options.width,
            options.height,
            content.width,
            content.height,
        )
    }

    /// Scale factor for font sizes relative to 800px reference width.
    /// Floored at 0.85 so phone legends and readings stay legible (10-11 px+).
    pub(super) fn font_scale(&self) -> f32 {
        super::viewport::ViewportLayout::readable_font_scale(
            self.content_width,
            self.speaker_display().text_size.scale(),
        )
    }

    pub(super) fn freq_spl_text_scale(&self, chart_width: f32) -> f32 {
        let scale = self.speaker_display().text_size.scale();
        if self.chart_only {
            return scale;
        }
        // Keep the 800 px reference label size legible on handsets.
        scale / (chart_width / 800.0).clamp(0.7, 1.0)
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::new_with_preferences_directory(None, cx)
    }

    /// Starts the viewer with the host's application settings directory.
    pub fn new_with_preferences_directory(
        directory: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut app = Self::with_local_state(LocalState::open(directory), cx);
        let offline = std::env::var_os("SPINORAMA_OFFLINE").is_some();
        app.page = Page::Browse;
        #[cfg(not(target_family = "wasm"))]
        app.listen_for_website_urls(cx);
        app.online_requests = !offline;
        app.load_catalog(cx);
        #[cfg(target_family = "wasm")]
        if let Some(url) = crate::links::wasm_initial_open_url() {
            app.open_website_link(&url, cx);
        }
        #[cfg(target_os = "macos")]
        app.restore_macos_plot_options(cx);
        app
    }

    #[cfg(target_os = "macos")]
    fn restore_macos_plot_options(&self, cx: &mut Context<Self>) {
        let needs_options = self.local_state.values().graph_options.is_none();
        let background = cx.background_executor().clone();
        cx.spawn(async move |app, cx| {
            if needs_options
                && let Some(options) = background
                    .spawn(async { crate::types::graph_options::load_stored_graph_options() })
                    .await
            {
                let _ = app.update(cx, |this, cx| {
                    this.update_plot_preferences(|preferences| {
                        preferences.graph_options.get_or_insert(options);
                        Ok(())
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The catalog graph currently selected in the generic sections.
    pub fn current_graph(&self) -> &'static GraphDef {
        &GRAPH_CATALOG[self.selected_graph_index.min(GRAPH_CATALOG.len() - 1)]
    }

    /// Measurement name whose public PNG is shown in picture mode.
    pub fn picture_measurement(&self) -> &'static str {
        if self.is_generic_section() {
            self.current_graph().picture_measurement()
        } else {
            match self.current_section {
                PlotSection::CEA2034 => "CEA2034",
                PlotSection::HorizontalSPL => "SPL Horizontal",
                PlotSection::VerticalSPL => "SPL Vertical",
                PlotSection::Contour | PlotSection::Surface3D | PlotSection::PolarContour => {
                    "SPL Horizontal Contour"
                }
                PlotSection::PolarDirectivity => "SPL Horizontal Radar",
                PlotSection::SurfaceSphere => "SPL Horizontal Globe",
                _ => "CEA2034",
            }
        }
    }

    pub fn is_generic_section(&self) -> bool {
        matches!(
            self.current_section,
            PlotSection::FrequencyChart | PlotSection::PolarChart | PlotSection::BarChart
        )
    }

    pub(super) fn selected_published_plot(&self) -> Option<MeasurementRef> {
        self.selected_version.as_ref()?;
        self.browse_catalog()
            .and_then(|catalog| self.current_catalog_measurement(catalog))
    }

    pub(super) fn has_public_figure_source(&self, reference: &MeasurementRef) -> bool {
        self.browse_catalog()
            .is_some_and(|catalog| catalog.has_public_figure_source(reference))
    }

    /// Creates a viewer without starting network requests.
    pub fn new_offline(cx: &mut Context<Self>) -> Self {
        Self::with_local_state(LocalState::temporary(), cx)
    }

    pub(super) fn with_local_state(local_state: LocalState, cx: &mut Context<Self>) -> Self {
        let runtime = Arc::new(Runtime::new());

        let saved_options = local_state.values().graph_options;
        #[cfg(target_os = "macos")]
        let graph_options = saved_options.unwrap_or_default();
        #[cfg(not(target_os = "macos"))]
        let graph_options = saved_options.unwrap_or_else(crate::types::load_graph_options);

        Self {
            runtime,
            speakers: Vec::new(),
            speakers_load_state: LoadState::Idle,
            versions: Vec::new(),
            versions_load_state: LoadState::Idle,
            selected_speaker: None,
            selected_version: None,
            selected_measurement: "CEA2034".to_string(),
            cea2034_curves: HashMap::new(),
            cea_plot: None,
            cea_annotation_cache: Rc::new(RefCell::new(None)),
            directivity_data: None,
            directivity_unmeasured: Default::default(),
            contour_data: None,
            contour_data_revision: 0,
            contour_inspection: ContourInspection::default(),
            data_load_state: LoadState::Idle,
            directivity_load_state: [LoadState::Idle, LoadState::Idle],
            contour_load_state: LoadState::Idle,
            speaker_plot_tasks: Vec::new(),
            page: Page::Speaker,
            capture_protected: false,
            room_fit_ui: super::room_fit::RoomFitUi::default(),
            speaker_picture: None,
            palette_open: false,
            root_menu_open: false,
            palette_return_focus: None,
            palette_query: String::new(),
            palette_selected: 0,
            palette_entries: Vec::new(),
            palette_labels: Vec::new(),
            palette_focus: cx.focus_handle(),
            gallery_return: false,
            data_export_status: None,
            data_export_open: false,
            saved_category: Default::default(),
            collection_ui: Default::default(),
            local_measurement: Default::default(),
            language: local_state
                .values()
                .language
                .as_deref()
                .and_then(gpui_miniapp::language_from_code)
                .unwrap_or_default(),
            links: Links::default(),
            safe_area: Edges::default,
            online_requests: false,
            browse: SpeakerListState {
                grid: true,
                kind: Some(super::navigation::ProductGallery::Speakers),
                ..Default::default()
            },
            gallery: Gallery::default(),
            compare: Compare::new(cx),
            history: super::history::NavigationHistory::default(),
            similar: Similar::default(),
            analysis: Analysis::default(),
            eq: {
                let mut eq = Equalizer::default();
                eq.generated = local_state.values().generated_eq.clone();
                #[cfg(not(target_family = "wasm"))]
                {
                    eq.generation_status = Self::interrupted_eq_job(&local_state);
                }
                eq
            },
            headphones: Headphones::new(cx),
            local_state,
            settings: Settings::default(),
            catalog: None,
            catalog_preview: None,
            catalog_load: LoadState::Idle,
            catalog_source_count: None,
            catalog_source_open: false,
            catalog_checked_at: None,
            catalog_freshness: CatalogFreshness::Current,
            catalog_refreshing: false,
            catalog_revision: None,
            catalog_cache_checked: false,
            speaker_back: Page::Browse,
            published_measurement: None,
            published_picture: PublishedPicture::default(),
            picture_viewer: None,
            expanded_eq_graph: None,
            current_section: crate::spinorama_section::initial_section(),
            speaker_dropdown_open: false,
            version_dropdown_open: false,
            measurement_query: None,
            speaker_section: Default::default(),
            headphone_section: Default::default(),
            product_chart_expanded: false,
            section_dropdown_open: false,
            hidden_cea2034_curves: HashSet::new(),
            hidden_directivity_curves: HashSet::new(),
            contour_mode_spl: ContourRenderMode::default(),
            contour_mode_directivity: ContourRenderMode::default(),
            // Zoom for freq/SPL plots: X=20Hz-20kHz (log), Y=-40 to 10 dB (linear)
            freq_spl_zoom: ZoomState::new(20.0, 20000.0, -40.0, 10.0).with_log_x(true),
            freq_spl_brush: BrushState::new(),
            // Zoom for SPL contour: X=100Hz-20kHz (log), Y=-180 to 180 deg (linear)
            spl_contour_zoom: ZoomState::new(100.0, 20000.0, -180.0, 180.0).with_log_x(true),
            spl_contour_brush: BrushState::new(),
            // Zoom for directivity contour: same ranges
            directivity_contour_zoom: ZoomState::new(100.0, 20000.0, -180.0, 180.0)
                .with_log_x(true),
            directivity_contour_brush: BrushState::new(),
            frequency_inspection: FrequencyInspection::new(cx),

            // Polar directivity plot state - default frequencies at octaves
            polar_selected_frequencies: vec![100.0, 1000.0, 10000.0],
            polar_plane: DirectivityPlane::default(),

            // 3D surface plot state
            surface_rotation_azimuth: 45.0,
            surface_rotation_elevation: 30.0,
            surface_state: Rc::new(RefCell::new(Surface3DState::new(3.5, 45.0, 30.0))),
            sphere_state: Rc::new(RefCell::new(Surface3DState::new(3.5, 45.0, 30.0))),
            surface_fit: OrbitFit::default(),
            sphere_fit: OrbitFit::default(),
            directivity_focus: cx.focus_handle(),
            camera_controls_open: false,
            orbit_touches: OrbitTouches::default(),
            surface_element: None,
            sphere_element: None,
            surface_data_revision: u64::MAX,
            sphere_data_revision: None,
            surface_config_key: None,
            sphere_config_key: None,
            surface_wireframe: false,
            surface_isolines: false,
            surface_opacity: 1.0,
            surface_show_grid: true,

            // Polar contour frequency range (20Hz - 20kHz)
            surface_plot_type: SurfacePlotType::Cartesian,
            sphere_freq_idx: 0,
            polar_contour_freq_range: (20.0, 20000.0),
            polar_contour_cache: RefCell::new(None),
            content_width: 800.0,
            desktop_menu_visible: false,
            desktop_rail_visible: false,
            desktop_rail_open: false,
            content_height: 600.0,
            viewport: super::viewport::ViewportLayout::default(),
            picture_mode: false,
            speaker_revision: 0,
            generic_plot: None,
            generic_contour: None,
            generic_load_state: LoadState::Idle,
            generic_load_task: None,
            selected_graph_index: 0,
            subplot_choice: 0,
            subplot_expanded: false,
            graph_dropdown_open: false,
            graph_search: None,
            speaker_saved_images: None,
            speaker_saved_images_check: None,
            hidden_generic_traces: HashSet::new(),
            show_delay_below: false,
            graph_options,
            view_display: PlotOverrides::default(),
            options_menu_open: None,
            menu_highlight: None,
            display_open: false,
            display_curves_open: false,
            curves_focus: cx.focus_handle(),
            curves_scroll: ScrollHandle::new(),
            curves_query: String::new(),
            #[cfg(any(target_os = "android", target_os = "ios"))]
            mobile_startup: None,
            chart_only: false,
            title_override: None,
            trace_colors: HashMap::new(),
            cea_marker_symbols: HashMap::new(),
            cea_marker_sizes: HashMap::new(),
            cea_grid_tickvals: None,
            di_domain: (-5.0, 45.0),
            contour_plane_label: "Horizontal",
        }
    }

    /// Uses the native host's safe area when placing controls and plots.
    #[must_use]
    pub fn with_safe_area(mut self, safe_area: fn() -> Edges<Pixels>) -> Self {
        self.safe_area = safe_area;
        self
    }

    /// Replaces the contour data and invalidates cached contour geometry.
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub fn set_contour_data(&mut self, data: ContourPlotData) {
        self.contour_data = Some(data);
        self.contour_data_revision = self.contour_data_revision.wrapping_add(1);
    }

    /// Loads the website product picture for the Data & EQ section.
    pub(super) fn ensure_speaker_picture(&mut self, name: &str, cx: &mut Context<Self>) {
        use super::navigation::speaker_picture_url;
        if self
            .speaker_picture
            .as_ref()
            .is_some_and(|(current, _)| current == name)
        {
            return;
        }
        let name = name.to_owned();
        self.speaker_picture = Some((name.clone(), None));
        let assets = self.public_assets();
        let url = speaker_picture_url(&name);
        let task = self.data_task(
            async move { assets.picture(url).await.map(|picture| picture.value) },
            cx,
        );
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let picture = task.await.ok();
            let _ = app.update(cx, |app, cx| {
                if app
                    .speaker_picture
                    .as_ref()
                    .is_some_and(|(current, _)| *current == name)
                {
                    app.speaker_picture = Some((name.clone(), picture));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn select_speaker(&mut self, speaker: String, cx: &mut Context<Self>) {
        if self.selected_speaker.as_deref() != Some(speaker.as_str()) {
            self.record_history();
        }
        let published = self
            .browse_catalog()
            .and_then(|catalog| catalog.default_measurement(&speaker));
        self.selected_speaker = Some(speaker);
        self.speaker_dropdown_open = false;
        self.reset_measurements();
        if let Some(measurement) = published {
            self.select_catalog_measurement(measurement, None, cx);
        } else if self.online_requests {
            self.load_versions(cx);
        }
        cx.notify();
    }

    pub(super) fn open_catalog_speaker(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(measurement) = self
            .browse_catalog()
            .and_then(|catalog| catalog.default_measurement(name))
        else {
            return;
        };
        if !matches!(
            self.page,
            Page::Speaker | Page::SpeakerInfo | Page::GraphGallery
        ) {
            self.speaker_back = self.page;
        }
        self.show_catalog_variant(measurement, None, cx);
    }

    pub(super) fn show_catalog_variant(
        &mut self,
        measurement: MeasurementRef,
        graph: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.page = if graph.is_none() && !self.chart_only {
            Page::GraphGallery
        } else {
            Page::Speaker
        };
        self.gallery_return = false;
        self.speaker_section = if measurement.version.ends_with("_eq") {
            super::product_workspace::Section::Eq
        } else {
            super::product_workspace::Section::Graphs
        };
        self.product_chart_expanded = false;
        self.reset_measurements();
        self.select_catalog_measurement(measurement, graph, cx);
        cx.notify();
    }

    pub(super) fn select_catalog_measurement(
        &mut self,
        measurement: MeasurementRef,
        graph: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let measurement = if self.speaker_section == super::product_workspace::Section::Eq
            && matches!(self.page, Page::GraphGallery | Page::Speaker)
            && !measurement.version.ends_with("_eq")
        {
            self.speaker_gallery_pair(&measurement.speaker, &measurement.version)
                .map_or(measurement, |[_, corrected]| corrected)
        } else {
            measurement
        };
        if matches!(self.page, Page::GraphGallery | Page::Speaker)
            && self.speaker_section.is_single_graph()
        {
            if measurement.version.ends_with("_eq") {
                self.speaker_section = super::product_workspace::Section::Eq;
            } else if self.speaker_section == super::product_workspace::Section::Eq {
                self.page = Page::GraphGallery;
            }
        }
        if let Some(index) = graph {
            self.select_speaker_graph(index);
        }
        if self.online_requests {
            self.install_catalog_selection(&measurement);
            if self.page != Page::GraphGallery {
                self.load_speaker_data(cx);
            }
        } else {
            self.show_published_measurement(measurement);
            if graph.is_none() {
                self.prefer_published_speaker_graph(cx);
            }
        }
    }

    fn install_catalog_selection(&mut self, measurement: &MeasurementRef) {
        self.selected_speaker = Some(measurement.speaker.clone());
        self.versions = self
            .browse_catalog()
            .into_iter()
            .flat_map(|catalog| catalog.measurements(&measurement.speaker))
            .map(|m| m.version)
            .collect();
        self.selected_version = Some(measurement.version.clone());
        self.versions_load_state = LoadState::Loaded;
    }

    fn show_published_measurement(&mut self, measurement: MeasurementRef) {
        self.install_catalog_selection(&measurement);
        self.published_measurement = Some(measurement);
    }

    pub(super) fn pictures_only(&self) -> bool {
        self.picture_mode || self.published_measurement.is_some() || self.public_plot_fallback()
    }

    fn public_plot_fallback(&self) -> bool {
        // Never fall back to raster pictures when online: all online plots render from API JSON.
        if self.online_requests {
            return false;
        }
        let failed = if self.is_generic_section() {
            matches!(self.generic_load_state, LoadState::Error(_))
        } else {
            matches!(
                self.base_plot_load_state(),
                LoadState::Loaded | LoadState::Error(_)
            ) && !self.base_plot_ready()
        };
        failed
            && self.selected_published_plot().is_some_and(|measurement| {
                let restricted = self.browse_catalog().is_some_and(|catalog| {
                    catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
                });
                !restricted
                    && self
                        .public_assets()
                        .has_saved_picture(&crate::comparison::image_url(
                            &measurement,
                            self.picture_measurement(),
                        ))
            })
    }

    fn base_plot_load_state(&self) -> &LoadState {
        if self.chart_only {
            return &self.data_load_state;
        }
        if self.current_section == PlotSection::SurfaceSphere {
            return self.sphere_directivity_load_state();
        }
        match SpeakerPlotKind::for_section(self.current_section, self.polar_plane) {
            SpeakerPlotKind::Cea2034 => &self.data_load_state,
            SpeakerPlotKind::Directivity(plane) => &self.directivity_load_state[plane.index()],
            SpeakerPlotKind::Contour => &self.contour_load_state,
        }
    }

    pub(super) fn sphere_directivity_load_state(&self) -> &LoadState {
        let [horizontal, vertical] = &self.directivity_load_state;
        match (horizontal, vertical) {
            (error @ LoadState::Error(_), _) | (_, error @ LoadState::Error(_)) => error,
            (loading @ LoadState::Loading, _) | (_, loading @ LoadState::Loading) => loading,
            (idle @ LoadState::Idle, _) | (_, idle @ LoadState::Idle) => idle,
            (loaded @ LoadState::Loaded, LoadState::Loaded) => loaded,
        }
    }

    fn base_plot_ready(&self) -> bool {
        if self.current_section == PlotSection::SurfaceSphere {
            return self
                .directivity_data
                .as_ref()
                .is_some_and(|data| !data.horizontal.is_empty() && !data.vertical.is_empty());
        }
        match SpeakerPlotKind::for_section(self.current_section, self.polar_plane) {
            SpeakerPlotKind::Cea2034 => self.data_load_state == LoadState::Loaded,
            SpeakerPlotKind::Directivity(plane) => {
                self.directivity_data
                    .as_ref()
                    .is_some_and(|data| match plane {
                        DirectivityPlane::Horizontal => !data.horizontal.is_empty(),
                        DirectivityPlane::Vertical => !data.vertical.is_empty(),
                    })
            }
            SpeakerPlotKind::Contour => self.contour_data.is_some(),
        }
    }

    fn reset_measurements(&mut self) {
        self.data_export_open = false;
        self.data_export_status = None;
        self.speaker_revision = self.speaker_revision.wrapping_add(1);
        self.speaker_plot_tasks.clear();
        self.generic_load_task = None;
        self.speaker_saved_images_check = None;
        self.speaker_saved_images = None;
        self.view_display = PlotOverrides::default();
        self.contour_inspection = ContourInspection::default();
        self.surface_fit = OrbitFit::default();
        self.sphere_fit = OrbitFit::default();
        self.camera_controls_open = false;
        self.published_measurement = None;
        self.cea2034_curves.clear();
        self.cea_plot = None;
        self.cea_annotation_cache.borrow_mut().take();
        self.directivity_data = None;
        self.directivity_unmeasured = Default::default();
        self.contour_data = None;
        self.surface_element = None;
        self.surface_data_revision = u64::MAX;
        self.surface_config_key = None;
        self.sphere_element = None;
        self.sphere_data_revision = None;
        self.sphere_config_key = None;
        self.polar_contour_cache.borrow_mut().take();
        self.generic_plot = None;
        self.generic_contour = None;
        self.hidden_cea2034_curves.clear();
        self.hidden_directivity_curves.clear();
        self.hidden_generic_traces.clear();
        self.data_load_state = LoadState::Idle;
        self.directivity_load_state = [LoadState::Idle, LoadState::Idle];
        self.contour_load_state = LoadState::Idle;
        self.generic_load_state = LoadState::Idle;
        self.reset_plot_view();
    }

    pub(super) fn active_contour_data(&self) -> Option<&ContourPlotData> {
        if self.is_generic_section() && !self.chart_only {
            self.generic_contour.as_ref()
        } else {
            self.contour_data.as_ref()
        }
    }

    /// Loads the selected catalog graph for the generic sections.
    pub fn load_generic_data(&mut self, cx: &mut Context<Self>) {
        self.generic_load_task = None;
        let Some(speaker) = self.selected_speaker.clone() else {
            return;
        };
        let Some(version) = self.selected_version.clone() else {
            return;
        };
        if !self.online_requests || self.picture_mode || self.published_measurement.is_some() {
            self.generic_load_state = LoadState::Loaded;
            cx.notify();
            return;
        }
        let def = self.current_graph();
        let measurement = def.measurement;
        self.generic_plot = None;
        self.generic_contour = None;
        self.generic_load_state = LoadState::Loading;
        let online = self.online_requests;

        let speaker_revision = self.speaker_revision;
        let public_source = self
            .selected_published_plot()
            .filter(|m| self.has_public_figure_source(m));
        enum Loaded {
            Plot(Box<PlotData>),
            Contour(ContourPlotData),
        }
        let task = self.data_task(
            {
                let speaker = speaker.clone();
                let version = version.clone();
                async move {
                    let request = SpeakerPlots {
                        speaker: &speaker,
                        version: &version,
                        public_source: public_source.as_ref(),
                        online,
                    };
                    match def.renderer {
                        GraphRenderer::Contour
                        | GraphRenderer::Surface3d
                        | GraphRenderer::Sphere => {
                            let loaded = request.contour(measurement).await?;
                            Ok(Loaded::Contour(loaded))
                        }
                        _ => {
                            let mut loaded = parse_plot(&request.measurement(measurement).await?)?;
                            if measurement == "Group Delay" {
                                loaded.fill_group_delay_references();
                            }
                            Ok(Loaded::Plot(Box::new(loaded)))
                        }
                    }
                }
            },
            cx,
        );
        self.generic_load_task = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.speaker_revision != speaker_revision
                    || app.selected_speaker.as_ref() != Some(&speaker)
                    || app.selected_version.as_ref() != Some(&version)
                    || !app.is_generic_section()
                    || app.current_graph() != def
                {
                    return;
                }
                let data = match result {
                    Ok(loaded) => loaded,
                    Err(e) => {
                        app.generic_load_state = LoadState::Error(e);
                        cx.notify();
                        return;
                    }
                };
                match data {
                    Loaded::Plot(plot) => {
                        app.cache_speaker_plot_raster(&plot, *def, def.picture_measurement(), cx);
                        app.generic_plot = Some(*plot);
                    }
                    Loaded::Contour(data) => {
                        app.cache_speaker_contour_raster(
                            &data,
                            def.picture_measurement(),
                            def.renderer == GraphRenderer::Sphere,
                            cx,
                        );
                        app.generic_contour = Some(data);
                        app.contour_data_revision = app.contour_data_revision.wrapping_add(1);
                    }
                }
                app.generic_load_state = LoadState::Loaded;
                if app.contour_view() == Some(super::contour_views::ContourView::Radiation) {
                    app.load_sphere_directivity(cx);
                }
                cx.notify();
            });
        }));
    }

    fn load_versions(&mut self, cx: &mut Context<Self>) {
        let Some(speaker) = self.selected_speaker.clone() else {
            return;
        };

        self.versions_load_state = LoadState::Loading;
        self.versions.clear();
        self.selected_version = None;

        let speaker_revision = self.speaker_revision;

        let task = self.data_task(
            {
                let speaker = speaker.clone();
                async move { crate::api::fetch_versions(&speaker).await }
            },
            cx,
        );
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = task.await;

            match result {
                Ok(versions) => {
                    let _ = this.update(cx, |app, cx| {
                        if app.speaker_revision != speaker_revision
                            || app.selected_speaker.as_ref() != Some(&speaker)
                        {
                            return;
                        }
                        app.versions = versions;
                        app.versions_load_state = LoadState::Loaded;
                        if let Some(version) = app.versions.first().cloned() {
                            app.selected_version = Some(version);
                            app.load_speaker_data(cx);
                        }
                        cx.notify();
                    });
                }
                Err(e) => {
                    let _ = this.update(cx, |app, cx| {
                        if app.speaker_revision != speaker_revision
                            || app.selected_speaker.as_ref() != Some(&speaker)
                        {
                            return;
                        }
                        app.versions_load_state = LoadState::Error(e);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub(super) fn load_speaker_data(&mut self, cx: &mut Context<Self>) {
        if self.is_generic_section() {
            self.load_generic_data(cx);
            return;
        }
        if self.current_section == PlotSection::SurfaceSphere {
            self.load_sphere_directivity(cx);
            return;
        }
        self.load_base_speaker_plot(
            SpeakerPlotKind::for_section(self.current_section, self.polar_plane),
            cx,
        );
    }

    pub(super) fn load_sphere_directivity(&mut self, cx: &mut Context<Self>) {
        for plane in [DirectivityPlane::Horizontal, DirectivityPlane::Vertical] {
            self.load_base_speaker_plot(SpeakerPlotKind::Directivity(plane), cx);
        }
    }

    fn load_base_speaker_plot(&mut self, kind: SpeakerPlotKind, cx: &mut Context<Self>) {
        let (Some(speaker), Some(version)) =
            (self.selected_speaker.clone(), self.selected_version.clone())
        else {
            return;
        };
        if !self.online_requests || self.picture_mode || self.published_measurement.is_some() {
            *self.speaker_plot_state_mut(kind) = LoadState::Loaded;
            cx.notify();
            return;
        }
        if *self.speaker_plot_state_mut(kind) != LoadState::Idle {
            return;
        }
        *self.speaker_plot_state_mut(kind) = LoadState::Loading;

        let speaker_revision = self.speaker_revision;
        let public_source = self
            .selected_published_plot()
            .filter(|m| self.has_public_figure_source(m));
        let measurement = self.selected_measurement.clone();
        let task = self.data_task(
            {
                let speaker = speaker.clone();
                let version = version.clone();
                async move {
                    let request = SpeakerPlots {
                        speaker: &speaker,
                        version: &version,
                        public_source: public_source.as_ref(),
                        online: true,
                    };
                    kind.load(request, &measurement).await
                }
            },
            cx,
        );
        self.speaker_plot_tasks
            .push(cx.spawn(async move |this: WeakEntity<Self>, cx| {
                let result = task.await;
                let _ = this.update(cx, |app, cx| {
                    if app.speaker_revision != speaker_revision
                        || app.selected_speaker.as_ref() != Some(&speaker)
                        || app.selected_version.as_ref() != Some(&version)
                    {
                        return;
                    }
                    app.finish_speaker_plot(kind, result, cx);
                });
            }));
        cx.notify();
    }

    fn speaker_plot_state_mut(&mut self, kind: SpeakerPlotKind) -> &mut LoadState {
        match kind {
            SpeakerPlotKind::Cea2034 => &mut self.data_load_state,
            SpeakerPlotKind::Directivity(plane) => &mut self.directivity_load_state[plane.index()],
            SpeakerPlotKind::Contour => &mut self.contour_load_state,
        }
    }

    fn finish_speaker_plot(
        &mut self,
        kind: SpeakerPlotKind,
        result: Result<LoadedSpeakerPlot, String>,
        cx: &mut Context<Self>,
    ) {
        let state = match result {
            Ok(plot) => {
                match plot {
                    LoadedSpeakerPlot::Cea2034(curves, plot) => {
                        self.cea2034_curves = curves;
                        self.cache_speaker_plot_raster(
                            &plot,
                            *crate::types::graph_for_measurement("CEA2034")
                                .unwrap_or(&GRAPH_CATALOG[0]),
                            "CEA2034",
                            cx,
                        );
                        self.cea_plot = Some(*plot);
                        self.cea_annotation_cache.borrow_mut().take();
                    }
                    LoadedSpeakerPlot::Directivity(plane, plot) => {
                        let data = self
                            .directivity_data
                            .get_or_insert_with(DirectivityData::default);
                        match plane {
                            DirectivityPlane::Horizontal => data.horizontal = plot.curves,
                            DirectivityPlane::Vertical => data.vertical = plot.curves,
                        }
                        self.directivity_unmeasured[plane.index()] = plot.unmeasured;
                        self.sphere_data_revision = None;
                    }
                    LoadedSpeakerPlot::Contour(data) => {
                        self.cache_speaker_contour_raster(
                            &data,
                            self.picture_measurement(),
                            false,
                            cx,
                        );
                        self.contour_data = Some(data);
                        self.contour_data_revision = self.contour_data_revision.wrapping_add(1);
                    }
                }
                LoadState::Loaded
            }
            Err(error) => match kind {
                SpeakerPlotKind::Cea2034 | SpeakerPlotKind::Directivity(_) => {
                    LoadState::Error(error)
                }
                SpeakerPlotKind::Contour => LoadState::Loaded,
            },
        };
        *self.speaker_plot_state_mut(kind) = state;
        cx.notify();
    }

    pub fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let speaker_options: Vec<SelectOption> = if self.speaker_dropdown_open {
            self.browse_matches("")
                .into_iter()
                .map(|s| SelectOption::new(s.clone(), s))
                .collect()
        } else {
            Vec::new()
        };

        let version_options: Vec<SelectOption> = self
            .versions
            .iter()
            .map(|v| SelectOption::new(v.clone(), v.clone()))
            .collect();

        let section_options: Vec<SelectOption> = PlotSection::all()
            .iter()
            .map(|s| SelectOption::new(s.label(), s.label()))
            .collect();

        let current_speaker = self.selected_speaker.clone();
        let current_version = self.selected_version.clone();
        let current_section = self.current_section.label();
        let speaker_dropdown_open = self.speaker_dropdown_open;
        let version_dropdown_open = self.version_dropdown_open;
        let section_dropdown_open = self.section_dropdown_open;
        let is_loading_speakers = self.speakers_load_state == LoadState::Loading;
        let is_loading_versions = self.versions_load_state == LoadState::Loading;
        let is_loading_data = *self.base_plot_load_state() == LoadState::Loading;
        let has_speaker = self.selected_speaker.is_some();

        let theme = cx.theme();
        let ds = cx.design();
        let narrow = self.content_width < 500.0;

        div()
            .w_full()
            .min_h(px(60.0))
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .px(px(ds.spacing.card_padding))
            .py(px(ds.spacing.control_padding_y))
            .gap(px(ds.spacing.section_gap))
            .when(narrow, |el| el.flex_col().items_start().gap(px(8.0)))
            // Speaker select
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .child(
                        div()
                            .text_size(px(ds.typography.small_size))
                            .text_color(theme.text_secondary)
                            .child("Speaker:"),
                    )
                    .child(if is_loading_speakers {
                        div()
                            .id("speaker-loading")
                            .flex()
                            .items_center()
                            .gap(px(ds.spacing.control_gap))
                            .child(Spinner::new().size(SpinnerSize::Sm))
                            .child(
                                div()
                                    .text_size(px(ds.typography.small_size))
                                    .text_color(theme.text_muted)
                                    .child("Loading..."),
                            )
                    } else {
                        self.render_speaker_dropdown(
                            speaker_options,
                            current_speaker,
                            speaker_dropdown_open,
                            cx,
                        )
                    }),
            )
            // Version select (only show if speaker is selected)
            .when(has_speaker, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(ds.spacing.control_gap))
                        .child(
                            div()
                                .text_size(px(ds.typography.small_size))
                                .text_color(theme.text_secondary)
                                .child("Version:"),
                        )
                        .child(if is_loading_versions {
                            div()
                                .id("version-loading")
                                .flex()
                                .items_center()
                                .gap(px(ds.spacing.control_gap))
                                .child(Spinner::new().size(SpinnerSize::Sm))
                                .child(
                                    div()
                                        .text_size(px(ds.typography.small_size))
                                        .text_color(theme.text_muted)
                                        .child("Loading..."),
                                )
                        } else {
                            self.render_version_dropdown(
                                version_options,
                                current_version,
                                version_dropdown_open,
                                cx,
                            )
                        }),
                )
            })
            // Plot type select
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .child(
                        div()
                            .text_size(px(ds.typography.small_size))
                            .text_color(theme.text_secondary)
                            .child("Plot:"),
                    )
                    .child(self.render_section_dropdown(
                        section_options,
                        current_section,
                        section_dropdown_open,
                        cx,
                    )),
            )
            // Loading indicator
            .when(is_loading_data, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(ds.spacing.control_gap))
                        .ml_auto()
                        .child(Spinner::new().size(SpinnerSize::Sm))
                        .child(
                            div()
                                .text_size(px(ds.typography.small_size))
                                .text_color(theme.text_muted)
                                .child("Loading data..."),
                        ),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_speaker_dropdown(
        &mut self,
        options: Vec<SelectOption>,
        current: Option<String>,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entity = cx.entity().downgrade();
        let toggle = entity.clone();
        let highlight = entity.clone();
        let current_index = current
            .as_ref()
            .and_then(|value| options.iter().position(|option| &option.value == value));
        let mut select = gpui_ui_kit::Select::new("speaker-select")
            .aria_label("Speaker")
            .placeholder("Select speaker...")
            .options(options)
            .is_open(is_open)
            .highlighted_index(self.menu_highlight.or(current_index))
            .width(220.0)
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = toggle.update(cx, |app, cx| {
                    app.speaker_dropdown_open = open;
                    if open {
                        app.menu_highlight = current_index;
                        app.version_dropdown_open = false;
                        app.section_dropdown_open = false;
                        app.options_menu_open = None;
                    }
                    cx.notify();
                });
            })
            .on_change(move |value, _, cx| {
                let value = value.to_string();
                let _ = entity.update(cx, |app, cx| {
                    app.speaker_dropdown_open = false;
                    app.select_speaker(value, cx);
                });
            });
        if let Some(current) = current {
            select = select.selected(current);
        }
        div().id("speaker-dropdown-container").child(select)
    }

    pub(super) fn render_version_dropdown(
        &mut self,
        options: Vec<SelectOption>,
        current: Option<String>,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entity = cx.entity().downgrade();
        let toggle = entity.clone();
        let highlight = entity.clone();
        let current_index = current
            .as_ref()
            .and_then(|value| options.iter().position(|option| &option.value == value));
        let mut select = gpui_ui_kit::Select::new("version-select")
            .aria_label("Version")
            .placeholder("Select version...")
            .options(options)
            .is_open(is_open)
            .highlighted_index(self.menu_highlight.or(current_index))
            .width(140.0)
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = toggle.update(cx, |app, cx| {
                    app.version_dropdown_open = open;
                    if open {
                        app.menu_highlight = current_index;
                        app.speaker_dropdown_open = false;
                        app.section_dropdown_open = false;
                        app.options_menu_open = None;
                    }
                    cx.notify();
                });
            })
            .on_change(move |value, _, cx| {
                let value = value.to_string();
                let _ = entity.update(cx, |app, cx| {
                    app.select_explicit_version(&value, cx);
                });
            });
        if let Some(current) = current {
            select = select.selected(current);
        }
        div().id("version-dropdown-container").child(select)
    }

    pub(super) fn select_explicit_version(&mut self, version: &str, cx: &mut Context<Self>) {
        if self.speaker_section.is_single_graph() && !version.ends_with("_eq") {
            self.speaker_section = super::product_workspace::Section::Graphs;
        }
        self.select_measurement_version(version, cx);
    }

    pub(super) fn select_measurement_version(&mut self, version: &str, cx: &mut Context<Self>) {
        if self.selected_version.as_deref() != Some(version) {
            self.record_history();
        }
        self.version_dropdown_open = false;
        let measurement = self.selected_speaker.as_deref().and_then(|speaker| {
            self.browse_catalog()?
                .measurements(speaker)
                .find(|measurement| measurement.version == version)
        });
        self.reset_measurements();
        if let Some(measurement) = measurement {
            self.select_catalog_measurement(measurement, None, cx);
        } else {
            self.selected_version = Some(version.to_owned());
            self.load_speaker_data(cx);
        }
        cx.notify();
    }

    pub(super) fn render_section_dropdown(
        &mut self,
        options: Vec<SelectOption>,
        current: &'static str,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entity = cx.entity().downgrade();
        let toggle = entity.clone();
        let highlight = entity.clone();
        let current_index = options
            .iter()
            .position(|option| option.value.as_ref() == current);
        let select = gpui_ui_kit::Select::new("section-select")
            .aria_label("Plot")
            .options(options)
            .selected(current)
            .is_open(is_open)
            .highlighted_index(self.menu_highlight.or(current_index))
            .width(190.0)
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = toggle.update(cx, |app, cx| {
                    app.section_dropdown_open = open;
                    if open {
                        app.menu_highlight = current_index;
                        app.speaker_dropdown_open = false;
                        app.version_dropdown_open = false;
                        app.options_menu_open = None;
                    }
                    cx.notify();
                });
            })
            .on_change(move |value, _, cx| {
                let section = PlotSection::all()
                    .into_iter()
                    .find(|section| section.label() == value.as_ref())
                    .unwrap_or_default();
                let _ = entity.update(cx, |app, cx| {
                    if app.current_section != section {
                        app.generic_load_task = None;
                        app.reset_speaker_graph_view();
                    }
                    app.current_section = section;
                    app.section_dropdown_open = false;
                    app.load_speaker_data(cx);
                    cx.notify();
                });
            });
        div().id("section-dropdown-container").child(select)
    }

    /// Returns true for sections where the content should fill the viewport
    /// (no scroll, surface element expands to fit).
    pub(super) fn is_fill_section(&self) -> bool {
        if self.pictures_only() && !self.chart_only {
            return false;
        }
        if self.is_generic_section() {
            return self.contour_view() == Some(super::contour_views::ContourView::Radiation);
        }
        *self.base_plot_load_state() == LoadState::Loaded
            && matches!(
                self.current_section,
                PlotSection::Surface3D | PlotSection::SurfaceSphere
            )
    }

    pub fn render_content(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.selected_speaker.is_none()
            && let LoadState::Error(ref error) = self.speakers_load_state
        {
            return self.render_error(error, cx).into_any_element();
        }
        if let LoadState::Error(ref error) = self.versions_load_state {
            return self.render_error(error, cx).into_any_element();
        }
        let plot_state = if self.is_generic_section() {
            &self.generic_load_state
        } else {
            self.base_plot_load_state()
        };
        let content: Div = if self.pictures_only() && !self.chart_only {
            self.render_picture(cx)
        } else if self.online_requests
            && !self.chart_only
            && let LoadState::Error(error) = plot_state
        {
            self.render_error(error, cx).flex_col().gap_2().child(
                gpui_ui_kit::Button::new("retry-speaker-plot", "Retry").on_click_event(
                    cx.listener(|app, _, _, cx| {
                        for state in [&mut app.data_load_state, &mut app.contour_load_state]
                            .into_iter()
                            .chain(app.directivity_load_state.iter_mut())
                        {
                            if matches!(state, LoadState::Error(_)) {
                                *state = LoadState::Idle;
                            }
                        }
                        app.load_speaker_data(cx);
                    }),
                ),
            )
        } else if self.contour_view().is_some() {
            self.render_contour_views(cx)
        } else if self.is_generic_section() && !self.chart_only {
            self.render_generic(cx)
        } else {
            let state = if self.base_plot_ready() {
                &LoadState::Loaded
            } else {
                self.base_plot_load_state()
            };
            match state {
                LoadState::Idle => self.render_welcome(cx),
                LoadState::Loading => self.render_loading(cx),
                LoadState::Error(e) => self.render_error(e, cx),
                LoadState::Loaded => match self.current_section {
                    PlotSection::CEA2034 => self.render_cea2034_plot(cx),
                    PlotSection::HorizontalSPL => self.render_directivity_plot("horizontal", cx),
                    PlotSection::VerticalSPL => self.render_directivity_plot("vertical", cx),
                    PlotSection::Contour => self.render_contour_plot(cx),
                    PlotSection::PolarDirectivity => self.render_polar_directivity_plot(cx),
                    PlotSection::Surface3D => self.render_surface_3d_plot(true, cx),
                    PlotSection::SurfaceSphere => self.render_sphere_plot(cx),
                    PlotSection::PolarContour => self.render_polar_contour_plot(cx),
                    PlotSection::FrequencyChart
                    | PlotSection::PolarChart
                    | PlotSection::BarChart => self.render_generic(cx),
                },
            }
        };

        let theme = cx.theme();
        let ds = cx.design();
        if self.is_native_speaker_detail()
            && let Some(name) = self.selected_speaker.clone()
        {
            self.ensure_speaker_picture(&name, cx);
        }
        let fill = self.is_fill_section();
        let values_open = self.frequency_values_open() || self.contour_values_open();

        let side_margin = self.viewport.side_margin;
        let mut container = div()
            .id("content-scroll")
            .flex_1()
            .bg(theme.background)
            .py(px(ds.spacing.card_padding))
            .px(px(side_margin));

        if values_open || fill {
            container = container.flex().flex_col().min_h_0().overflow_hidden();
        } else {
            container = container.overflow_y_scroll();
        }

        // In short windows and contour workspaces the plot owns the
        // viewport (the old full-plot behaviour); the header and
        // speaker actions return when there is room for them.
        let compact_chrome = self.content_height < 360.0
            || self.contour_view().is_some()
            || self.product_chart_expanded;
        let workspace_visible = !compact_chrome && self.is_native_speaker_detail() && !values_open;
        container
            .when(
                !self.chart_only && !compact_chrome && !self.is_native_speaker_detail(),
                |el| el.child(self.render_header(cx)),
            )
            .when(workspace_visible, |el| {
                el.child(self.render_speaker_graphs(cx))
            })
            .child(content)
            // Close dropdowns when clicking on content area
            .on_click(cx.listener(|this, _, _window, cx| {
                if this.speaker_dropdown_open
                    || this.version_dropdown_open
                    || this.section_dropdown_open
                    || this.options_menu_open.is_some()
                    || this.display_open
                {
                    this.speaker_dropdown_open = false;
                    this.version_dropdown_open = false;
                    this.section_dropdown_open = false;
                    this.close_display_panel();
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    /// Picture mode: the public PNG result, with no data access.
    pub fn render_picture(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let title = format!(
            "{} — {}",
            self.picture_measurement(),
            self.selected_speaker
                .as_deref()
                .unwrap_or("Select a speaker")
        );
        let published = self.published_measurement.clone().or_else(|| {
            self.selected_version.as_ref()?;
            self.catalog
                .as_ref()
                .and_then(|catalog| self.current_catalog_measurement(catalog))
        });
        let zoom_title = published.as_ref().map_or_else(
            || title.clone(),
            |measurement| format!("{title} · {}", measurement.label()),
        );
        let image = match published {
            Some(measurement) => {
                let restricted = self.browse_catalog().is_some_and(|catalog| {
                    catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
                });
                if restricted {
                    div().text_color(theme.text_secondary).child(
                        "Licence-restricted measurements cannot be cached or viewed offline.",
                    )
                } else {
                    let graph = self.picture_measurement();
                    let url = crate::comparison::image_url(&measurement, graph);
                    // Read locally generated offline cache only; never fetch static graph pictures online.
                    self.ensure_picture_rendition(&url, false, None, cx);
                    self.render_public_picture(
                        &url,
                        (self.page == Page::Speaker).then_some(&zoom_title),
                        cx,
                    )
                }
            }
            None => div()
                .text_color(theme.text_secondary)
                .child("This graph has no locally cached offline image."),
        };
        let picture_help = "Published graph image";
        div()
            .flex()
            .flex_col()
            .gap(px(ds.spacing.section_gap))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .child(
                        div()
                            .id("picture-title")
                            .debug_selector(|| "picture-title".into())
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(title.clone())
                            .text_size(px(ds.typography.base_size))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child(title),
                    ),
            )
            .child(
                div()
                    .id("speaker-picture-help")
                    .role(Role::Group)
                    .aria_label(picture_help)
                    .text_size(px(ds.typography.small_size * s))
                    .text_color(theme.text_secondary)
                    .child(picture_help),
            )
            .child(image)
    }

    /// Generic graph view for every catalog entry.
    pub fn render_generic(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        let s = self.font_scale();
        let def = self.current_graph();
        let toolbar_picker = self.has_full_plot_picker();
        if self.compact_contour_plot() {
            return div()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.control_gap))
                .when(!toolbar_picker, |el| {
                    el.child(self.render_graph_dropdown(cx))
                })
                .child(self.render_contour_plot(cx));
        }
        let compact = self.compact_generic_frequency_plot();
        let title = format!(
            "{} — {}",
            def.label,
            self.selected_speaker.as_deref().unwrap_or("Unknown")
        );
        let options = self.speaker_display();
        let can_show_delay_below = !self.chart_only
            && !compact
            && self.content_width >= 720.0
            && !options.group_delay
            && self.generic_plot.as_ref().is_some_and(|plot| {
                crate::types::trace::PhaseControls::for_plots([plot]).group_delay
            });
        let has_notes = self.supports_frequency_inspection()
            && self.generic_plot.as_ref().is_some_and(|plot| {
                !(options.group_delay
                    && crate::types::trace::PhaseControls::for_plots([plot]).group_delay)
                    && super::frequency_interaction::has_chart_notes(&plot.layout.annotations)
            });
        let showing_notes = has_notes && self.chart_notes_open();
        let actions = if self.page == Page::Speaker && !self.chart_only {
            let active_inspect = (!showing_notes && self.active_frequency_cursor().is_some())
                .then(|| self.frequency_inspect_actions(cx))
                .flatten();
            Some(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(active_inspect)
                    .child(self.speaker_graph_actions_dropdown(has_notes, showing_notes, cx))
                    .when(can_show_delay_below, |el| {
                        el.child(Self::plot_toggle(
                            "delay-below-spl",
                            "Delay below SPL",
                            self.show_delay_below,
                            cx,
                            |app, checked, _| app.show_delay_below = checked,
                        ))
                    }),
            )
        } else {
            let inspect = (!showing_notes)
                .then(|| self.frequency_inspect_actions(cx))
                .flatten();
            let notes = has_notes
                .then(|| Self::chart_notes_button("generic-notes-toggle", showing_notes, cx));
            (inspect.is_some() || notes.is_some() || can_show_delay_below).then(|| {
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(inspect)
                    .children(notes)
                    .when(can_show_delay_below, |el| {
                        el.child(Self::plot_toggle(
                            "delay-below-spl",
                            "Delay below SPL",
                            self.show_delay_below,
                            cx,
                            |app, checked, _| app.show_delay_below = checked,
                        ))
                    })
            })
        };
        let (title_line1, title_line2) = if self.page == Page::Speaker && !self.chart_only {
            self.speaker_graph_title_lines(def.label)
        } else {
            (title, None)
        };
        let show_title = !(super::use_phone_display(self.content_width) && toolbar_picker);
        let header = if compact {
            div()
                .flex()
                .items_center()
                .gap(px(ds.spacing.control_gap))
                .when(!toolbar_picker, |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.render_graph_dropdown(cx)),
                    )
                })
                .children(actions)
        } else if show_title {
            div()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.control_gap))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(ds.typography.large_size * s))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .truncate()
                                        .child(title_line1),
                                )
                                .when_some(title_line2.filter(|t| !t.is_empty()), |el, meta| {
                                    el.child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.text_secondary)
                                            .truncate()
                                            .child(meta),
                                    )
                                }),
                        )
                        .children(actions),
                )
                .when(!toolbar_picker && !self.is_native_speaker_detail(), |el| {
                    el.child(self.render_graph_dropdown(cx))
                })
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(ds.spacing.control_gap))
                .children(actions)
                .when(!toolbar_picker && !self.is_native_speaker_detail(), |el| {
                    el.child(self.render_graph_dropdown(cx))
                })
        };
        let body: Div = match self.generic_load_state {
            LoadState::Idle => self.render_welcome(cx),
            LoadState::Loading => self.render_loading(cx),
            LoadState::Error(ref e) => self.render_error(e, cx),
            LoadState::Loaded => {
                // Display options transform a copy; the stored
                // payload stays pristine for option changes back.
                let plot_view = self.generic_plot.as_ref().map(|plot| {
                    let mut plot = crate::types::apply_display_options(plot, &options);
                    crate::render::adapt_plot_colors(&mut plot, options.palette, &theme);
                    if def.measurement.contains("_hist_") {
                        plot.layout.x_axis.title = "Deviation (dB)".into();
                        plot.layout.y_axis.title = "Count".into();
                    }
                    plot
                });
                let legend_plot = plot_view.as_ref().filter(|plot| {
                    options.legend
                        && plot.traces.iter().any(|trace| {
                            trace.visible && trace.show_legend && !trace.name.is_empty()
                        })
                });
                let gap = if compact {
                    ds.spacing.control_gap
                } else {
                    ds.spacing.section_gap
                };
                let mut layout = LegendLayout::for_names(
                    self.content_width,
                    gap,
                    options,
                    legend_plot
                        .into_iter()
                        .flat_map(|plot| &plot.traces)
                        .filter(|trace| trace.visible && trace.show_legend)
                        .map(|trace| trace.name.as_str()),
                    cx,
                );
                let initial_w = layout.plot_width;
                let max_h_budget = if legend_plot.is_none() || layout.is_side() {
                    let axis_est =
                        interactive_frequency_axis_height(initial_w, options.text_size.scale());
                    (self.content_height - 56.0 - axis_est).max(self.content_height * 0.62)
                } else {
                    self.content_height * 0.62
                };
                let legend_row =
                    (compact && legend_plot.is_some() && !layout.is_side()).then(|| {
                        (12.0 * s * 1.25).ceil().max(18.0) + ds.spacing.control_padding_y * 2.0
                    });
                let (max_h, min_h) = if compact {
                    let header_height = super::frequency_panel::graph_picker_height(&ds);
                    let text_scale = options.text_size.scale();
                    let axis_height = interactive_frequency_axis_height(initial_w, text_scale);
                    let legend_height = legend_row.map_or(0.0, |height| height + gap);
                    let domain = self.visible_frequency_range();
                    let has_band = plot_view
                        .iter()
                        .flat_map(|plot| &plot.traces)
                        .filter(|trace| {
                            trace.visible && !self.hidden_generic_traces.contains(&trace.name)
                        })
                        .filter_map(crate::types::GenericTrace::unmeasured_band)
                        .any(|(low, high)| {
                            domain.is_none_or(|domain| low < domain.1 && high > domain.0)
                        });
                    let band_key = if has_band {
                        frequency_band_key_height(text_scale)
                    } else {
                        0.0
                    };
                    let available = self.content_height
                        - header_height
                        - gap
                        - axis_height
                        - legend_height
                        - band_key;
                    let min_h = super::frequency_panel::MIN_FIELD_HEIGHT - 24.0;
                    (max_h_budget.min(available).max(min_h), min_h)
                } else {
                    let min_h = super::frequency_panel::MIN_FIELD_HEIGHT;
                    (max_h_budget.max(min_h), min_h)
                };
                let (fitted_w, h) = spinorama_dsp::plot_style::fit_aspect_box(
                    initial_w,
                    max_h,
                    spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
                    min_h,
                );
                let w = fitted_w.max(initial_w.min(220.0));
                layout.plot_width = w;
                let legend = legend_plot.map(|plot| {
                    let legend = self.render_generic_legend(plot, &layout, cx);
                    if let Some(row) = legend_row {
                        div().child(
                            div()
                                .id("generic-frequency-legend-strip")
                                .w_full()
                                .h(px(row))
                                .overflow_x_scroll()
                                .child(
                                    legend
                                        .h(px(row))
                                        .py_0()
                                        .flex_nowrap()
                                        .justify_start()
                                        .whitespace_nowrap(),
                                ),
                        )
                    } else {
                        super::frequency_panel::legend_scroll(
                            "generic-frequency-legend-scroll",
                            legend,
                            layout.is_side(),
                            h,
                            s,
                            &ds,
                        )
                    }
                });
                let subplot_view = plot_view
                    .as_ref()
                    .filter(|plot| !plot.layout.subplots.is_empty())
                    .map(|plot| {
                        let sheet_h = if self.chart_only {
                            (w * 1.64).min(self.content_height * 0.94)
                        } else {
                            h
                        };
                        let cell_names: Vec<_> = plot
                            .layout
                            .subplots
                            .iter()
                            .enumerate()
                            .map(|(index, cell)| {
                                (
                                    index,
                                    cell.title
                                        .clone()
                                        .unwrap_or_else(|| format!("Panel {}", index + 1)),
                                )
                            })
                            .collect();
                        let selected = self.subplot_choice.min(cell_names.len() - 1);
                        let expanding = self.subplot_expanded && !self.chart_only;
                        let chart = if expanding {
                            crate::render::generic::render_generic_subplot(
                                plot,
                                selected,
                                def,
                                &self.hidden_generic_traces,
                                (w, sheet_h.max(180.0)),
                                &theme,
                                &options,
                            )
                        } else {
                            render_generic_subplots(
                                plot,
                                def,
                                &self.hidden_generic_traces,
                                w,
                                sheet_h,
                                &theme,
                                &options,
                            )
                        };
                        let tools = (!self.chart_only
                            && (super::use_phone_display(self.content_width) || expanding))
                            .then(|| {
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        self.choose(
                                            "subplot-picker",
                                            None,
                                            selected,
                                            cell_names,
                                            cx,
                                            |app, index, _| app.subplot_choice = index,
                                        )
                                        .aria_label("Panel"),
                                    )
                                    .child(Self::plot_control(
                                        "expand-subplot",
                                        gpui_ui_kit::Button::new(
                                            "expand-subplot",
                                            if expanding {
                                                "Show overview"
                                            } else {
                                                "Expand panel"
                                            },
                                        ),
                                        if expanding {
                                            "Show all chart panels"
                                        } else {
                                            "Expand selected chart panel"
                                        },
                                        cx,
                                        |app| app.subplot_expanded = !app.subplot_expanded,
                                    ))
                            });
                        (chart, plot.layout.title.clone(), tools, expanding)
                    });
                if let Some((chart, plot_title, tools, expanding)) = subplot_view {
                    let sheet = layout.arrange(
                        div().flex().flex_col().gap(px(gap)),
                        chart,
                        (!expanding).then_some(legend).flatten(),
                    );
                    if self.chart_only {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(ds.spacing.section_gap * 1.5))
                            .child(
                                div()
                                    .text_size(px(ds.typography.large_size * s))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child(
                                        self.title_override
                                            .clone()
                                            .unwrap_or_else(|| plot_title.unwrap_or_default()),
                                    ),
                            )
                            .child(sheet)
                    } else {
                        div().flex().flex_col().gap_2().children(tools).child(sheet)
                    }
                } else {
                    match def.renderer {
                        GraphRenderer::Contour => self.render_contour_plot(cx),
                        GraphRenderer::Surface3d => self.render_surface_3d_plot(true, cx),
                        GraphRenderer::Sphere => match self.contour_axes() {
                            Some(axes) => self.render_measured_globe_fallback(axes, cx),
                            None => self.render_error("No measured globe is available.", cx),
                        },
                        GraphRenderer::PolarChart => match plot_view {
                            Some(ref plot) => {
                                let size = if self.chart_only {
                                    w.min(h * 1.05)
                                } else {
                                    w.min(h * 1.4).min(620.0)
                                };
                                let plot_title = plot.layout.title.clone();
                                let chart = layout.arrange(
                                    div().flex().flex_col().items_center().gap(px(gap)),
                                    render_generic_polar(
                                        plot,
                                        &self.hidden_generic_traces,
                                        size,
                                        &theme,
                                        Some(&options),
                                    ),
                                    legend,
                                );
                                if self.chart_only {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(ds.spacing.section_gap * 1.5))
                                        .child(
                                            div()
                                                .text_size(px(ds.typography.large_size * s))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child(self.title_override.clone().unwrap_or_else(
                                                    || plot_title.unwrap_or_default(),
                                                )),
                                        )
                                        .child(chart)
                                } else {
                                    chart
                                }
                            }
                            None => self.render_welcome(cx),
                        },
                        GraphRenderer::BarChart => match plot_view {
                            Some(ref plot) => layout.arrange(
                                div().flex().flex_col().gap(px(gap)),
                                render_generic_bars(
                                    plot,
                                    &self.hidden_generic_traces,
                                    w,
                                    if def.measurement.contains("_hist_") {
                                        (w / 2.4).clamp(100.0, 260.0)
                                    } else {
                                        h
                                    },
                                    &theme,
                                    options.grid,
                                ),
                                legend,
                            ),
                            None => self.render_welcome(cx),
                        },
                        _ => match plot_view {
                            Some(ref plot) if self.supports_frequency_inspection() => {
                                if showing_notes {
                                    let raw_notes = self
                                        .generic_plot
                                        .as_ref()
                                        .map_or(&plot.layout.annotations[..], |raw| {
                                            &raw.layout.annotations[..]
                                        });
                                    Self::render_chart_notes(
                                        "generic-notes-list",
                                        super::frequency_interaction::chart_notes(
                                            raw_notes,
                                            [
                                                crate::render::primary_frequency_title(plot, def),
                                                crate::render::secondary_frequency_title(plot),
                                            ],
                                            None,
                                        ),
                                        h + interactive_frequency_axis_height(
                                            w,
                                            options.text_size.scale(),
                                        ),
                                        options.text_size.scale(),
                                        cx,
                                    )
                                } else if self.frequency_values_open() {
                                    self.render_generic_frequency_values(
                                        plot,
                                        def,
                                        &self.hidden_generic_traces,
                                        None,
                                        self.font_scale(),
                                        cx,
                                    )
                                } else {
                                    let chart = div().flex().justify_center().child(
                                        self.render_inspectable_frequency_chart(
                                            plot,
                                            def,
                                            (w, h),
                                            &options,
                                            cx,
                                        ),
                                    );
                                    layout.arrange(
                                        div().flex().flex_col().gap(px(gap)),
                                        chart,
                                        legend,
                                    )
                                }
                            }
                            Some(ref plot) => {
                                let chart = layout.arrange(
                                    div().flex().flex_col().gap(px(gap)),
                                    div()
                                        .flex()
                                        .justify_center()
                                        .child(render_generic_freq_chart(
                                            plot,
                                            def,
                                            &self.hidden_generic_traces,
                                            w,
                                            h,
                                            &theme,
                                            &options,
                                        )),
                                    legend,
                                );
                                if self.chart_only {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(ds.spacing.section_gap * 1.5))
                                        .child(
                                            div()
                                                .text_size(px(ds.typography.large_size * s))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child(self.title_override.clone().unwrap_or_else(
                                                    || {
                                                        plot.layout
                                                            .title
                                                            .clone()
                                                            .unwrap_or_default()
                                                    },
                                                )),
                                        )
                                        .child(chart)
                                } else {
                                    chart
                                }
                            }
                            None => self.render_welcome(cx),
                        },
                    }
                }
            }
        };
        if self.chart_only {
            return body;
        }
        let delay = (can_show_delay_below
            && self.show_delay_below
            && !showing_notes
            && !self.frequency_values_open())
        .then(|| self.render_delay_below(&options, cx))
        .flatten();
        div()
            .flex()
            .flex_col()
            .gap(px(if compact {
                ds.spacing.control_gap
            } else {
                ds.spacing.section_gap * 1.5
            }))
            .when(self.frequency_values_open(), |el| el.flex_1().min_h_0())
            .child(header.flex_shrink_0())
            .child(body)
            .children(delay)
    }

    fn render_delay_below(
        &self,
        options: &crate::types::GraphDisplayOptions,
        cx: &App,
    ) -> Option<Div> {
        const DEF: GraphDef = GraphDef {
            measurement: "Group Delay",
            label: "Group delay",
            renderer: GraphRenderer::FrequencyChart,
            y_title: crate::types::trace::GROUP_DELAY_TITLE,
            y_step: 0.0,
        };
        let mut plot = self
            .generic_plot
            .as_ref()?
            .group_delay_plot(options.phase_remove_delay)?;
        let range = self
            .visible_frequency_range()
            .unwrap_or_else(|| plot.frequency_x_domain());
        plot.layout.x_axis.range = Some(if plot.logarithmic_x() {
            (range.0.log10(), range.1.log10())
        } else {
            range
        });
        let (low, high) = plot
            .traces
            .iter()
            .filter(|trace| trace.group_delay_reference().is_none())
            .flat_map(|trace| trace.x.iter().zip(&trace.y))
            .filter(|(frequency, level)| {
                range.0 <= **frequency && **frequency <= range.1 && level.is_finite()
            })
            .fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(low, high), (_, &level)| (low.min(level), high.max(level)),
            );
        if !low.is_finite() {
            return None;
        }
        let theme = cx.theme();
        crate::render::adapt_plot_colors(&mut plot, options.palette, &theme);
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(format!("Group delay · {low:.2} to {high:.2} ms")),
                )
                .child(render_generic_freq_chart(
                    &plot,
                    &DEF,
                    &HashSet::new(),
                    self.content_width,
                    148.0,
                    &theme,
                    options,
                )),
        )
    }

    /// Legend swatch: a plain line, or a line with the trace marker
    /// shape at its centre when the trace uses markers.
    pub(crate) fn legend_swatch(
        symbol: Option<d3rs::shape::SymbolType>,
        color: D3Color,
    ) -> AnyElement {
        let Some(symbol) = symbol else {
            return div()
                .w(px(16.0))
                .h(px(3.0))
                .bg(color.to_rgba())
                .into_any_element();
        };
        let marker_scale = crate::utils::markers::scale(symbol);
        if symbol == d3rs::shape::SymbolType::Circle {
            let diameter = 9.0 * marker_scale as f32;
            return div()
                .flex()
                .items_center()
                .child(div().w(px(16.0)).h(px(3.0)).bg(color.to_rgba()))
                .child(
                    div()
                        .absolute()
                        .w(px(diameter))
                        .h(px(diameter))
                        .rounded(px(diameter / 2.0))
                        .bg(color.to_rgba()),
                )
                .relative()
                .into_any_element();
        }
        let fill = color.to_rgba();
        gpui::canvas(
            move |_b, _w, _c| {},
            move |bounds, (), window, _cx| {
                let ox: f32 = bounds.origin.x.into();
                let oy: f32 = bounds.origin.y.into();
                let cy = oy + 7.0;
                let mut line = gpui::PathBuilder::stroke(px(3.0));
                line.move_to(gpui::point(px(ox), px(cy)));
                line.line_to(gpui::point(px(ox + 28.0), px(cy)));
                if let Ok(path) = line.build() {
                    window.paint_path(path, fill);
                }
                let marker = d3rs::shape::Symbol::new(symbol, 81.0 * marker_scale.powi(2));
                let mut builder = gpui::PathBuilder::fill();
                let mut any = false;
                for cmd in marker
                    .generate_at(f64::from(ox + 14.0), f64::from(cy))
                    .commands()
                {
                    match *cmd {
                        d3rs::shape::PathCommand::MoveTo { x, y } => {
                            builder.move_to(gpui::point(px(x as f32), px(y as f32)));
                            any = true;
                        }
                        d3rs::shape::PathCommand::LineTo { x, y } => {
                            builder.line_to(gpui::point(px(x as f32), px(y as f32)));
                        }
                        d3rs::shape::PathCommand::ClosePath => builder.close(),
                        _ => {}
                    }
                }
                if any && let Ok(path) = builder.build() {
                    window.paint_path(path, fill);
                }
            },
        )
        .w(px(28.0))
        .h(px(14.0))
        .into_any_element()
    }

    fn render_generic_legend(
        &self,
        plot: &crate::types::PlotData,
        layout: &LegendLayout,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        // Same look and feel as the CEA2034 legend (render_legend):
        // entries centred on a muted rounded band.
        let font_size = (12.0 * self.font_scale()).round();
        let (gap, padding, minimum) = super::frequency_panel::compact_legend_spacing(
            self.content_width,
            self.compact_generic_frequency_plot(),
            &ds,
        );
        let row_height = (font_size * 1.25).ceil().max(minimum);
        let sidebar = layout.is_side();
        let labels = layout.labels;
        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(px(gap))
            .p(px(padding))
            .bg(theme.muted)
            .rounded(px(ds.corners.md))
            .children(plot.traces.iter().enumerate().filter_map(|(i, trace)| {
                if !trace.visible || !trace.show_legend || trace.name.is_empty() {
                    return None;
                }
                let hidden = self.hidden_generic_traces.contains(&trace.name);
                let key = trace.name.clone();
                let name = crate::types::LegendLabels::Full.format(&trace.name);
                let color = trace.fill_color.unwrap_or(trace.color);
                let label = if self.current_graph().measurement == "filters_eq"
                    && layout.plot_width < 680.0
                {
                    compact_filter_label(labels.format(&trace.name))
                } else {
                    labels.format(&trace.name).to_owned()
                };
                Some(
                    Self::legend_toggle(("generic-legend", i), name, !hidden, cx, move |app| {
                        let hidden = &mut app.hidden_generic_traces;
                        if !hidden.remove(&key) {
                            hidden.insert(key.clone());
                        }
                    })
                    .flex()
                    .when(sidebar, |el| el.w_full().min_h(px(row_height)))
                    .when(!sidebar, |el| el.h(px(row_height)))
                    .items_center()
                    .gap(px(ds.spacing.control_gap))
                    .rounded(px(ds.corners.sm))
                    .cursor_pointer()
                    .when(hidden, |el| el.opacity(0.35))
                    .hover(|el| el.bg(theme.surface_hover))
                    .child(Self::legend_swatch(
                        trace.marker_symbol.filter(|_| {
                            matches!(
                                trace.mode,
                                crate::types::TraceMode::Markers
                                    | crate::types::TraceMode::LinesMarkers
                            )
                        }),
                        color,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .when(!sidebar, |el| el.h(px(row_height)))
                            .line_height(px(row_height))
                            .text_size(px(font_size))
                            .text_color(theme.text_primary)
                            .child(label),
                    ),
                )
            }))
    }

    /// Renders the graph choices for the current speaker.
    pub fn render_graph_dropdown(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let native = self.is_native_speaker_detail() || self.has_full_plot_picker();
        let (current, order) = if native {
            (self.speaker_graph_index(), self.speaker_graph_choices())
        } else {
            (
                Some(self.selected_graph_index),
                (0..GRAPH_CATALOG.len()).collect(),
            )
        };
        let saved_images = self
            .speaker_saved_images
            .as_ref()
            .filter(|(measurement, _)| {
                native
                    && self.graph_dropdown_open
                    && self.selected_published_plot().as_ref() == Some(measurement)
            });
        let current_position = current.and_then(|index| order.iter().position(|&i| i == index));
        let options = order
            .into_iter()
            .map(|index| {
                let name = GRAPH_CATALOG[index].label;
                let label = if saved_images.is_some_and(|(_, saved)| saved.contains(&index)) {
                    SharedString::from(format!("Saved image · {name}"))
                } else {
                    SharedString::from(name)
                };
                SelectOption::new(index.to_string(), label)
            })
            .collect();
        let app = cx.entity().downgrade();
        let toggle = app.clone();
        let highlight = app.clone();
        let picker = gpui_ui_kit::Select::new("speaker-graph-picker")
            .aria_label("Graph")
            .size(gpui_ui_kit::SelectSize::Sm)
            .options(options)
            .selected(current.map(|index| index.to_string()).unwrap_or_default())
            .is_open(self.graph_dropdown_open)
            .highlighted_index(self.menu_highlight.or(current_position))
            .on_highlight(move |index, _, cx| {
                let _ = highlight.update(cx, |app, _| app.menu_highlight = index);
            })
            .on_toggle(move |open, _, cx| {
                let _ = toggle.update(cx, |app, cx| {
                    app.graph_dropdown_open = open;
                    if open {
                        app.close_display_panel();
                    }
                    if native && open {
                        app.check_saved_speaker_images(cx);
                    }
                    cx.notify();
                });
            })
            .on_change(move |value, _, cx| {
                let Ok(index) = value.parse::<usize>() else {
                    return;
                };
                let _ = app.update(cx, |app, cx| {
                    if native {
                        app.show_speaker_graph(index, cx);
                    } else {
                        if app.selected_graph_index != index {
                            app.record_history();
                        }
                        app.selected_graph_index = index;
                        app.view_display = PlotOverrides::default();
                        app.hidden_generic_traces.clear();
                        app.load_generic_data(cx);
                        cx.notify();
                    }
                });
            });
        let show_search_button =
            native && !(self.content_width < 380.0 && self.contour_view().is_some());
        div()
            .id("graph-dropdown-container")
            .debug_selector(|| "speaker-graph-select".into())
            .max_w(px(352.0))
            .flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w_0().child(picker))
            .when(show_search_button, |el| {
                el.child(self.graph_search_button(cx))
            })
    }

    pub(super) fn check_saved_speaker_images(&mut self, cx: &mut Context<Self>) {
        self.speaker_saved_images = None;
        self.speaker_saved_images_check = None;
        let Some(measurement) = self.selected_published_plot() else {
            return;
        };
        if self.local_state.public_asset_directory().is_none() {
            return;
        }
        let scan = self.scan_saved_speaker_images(&measurement, self.speaker_graph_choices(), cx);
        self.speaker_saved_images_check = Some(cx.spawn(async move |app, cx| {
            let saved = scan.await;
            let _ = app.update(cx, |app, cx| {
                if (app.graph_dropdown_open || app.graph_search.is_some())
                    && app.selected_published_plot().as_ref() == Some(&measurement)
                {
                    app.speaker_saved_images = Some((measurement, saved));
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn render_welcome(&self, cx: &mut Context<Self>) -> Div {
        div()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .p_3()
            .child(
                gpui_ui_kit::EmptyState::new("Select a speaker")
                    .description(
                        "Choose a speaker above to view its frequency response measurements.",
                    )
                    .build_with_theme(&cx.theme())
                    .text_center(),
            )
    }

    /// Convert pixel selection to domain coordinates and apply zoom
    #[allow(dead_code)]
    pub(super) fn apply_zoom_from_selection(
        &mut self,
        chart_id: ChartId,
        sel: BrushSelection,
        chart_width: f32,
        chart_height: f32,
    ) {
        let (zoom_state, is_log_x) = match chart_id {
            ChartId::FreqSpl => (&mut self.freq_spl_zoom, true),
            ChartId::SplContour => (&mut self.spl_contour_zoom, true),
            ChartId::DirectivityContour => (&mut self.directivity_contour_zoom, true),
        };

        // Get current domain for scale inversion
        let x_domain = zoom_state.x_domain();
        let y_domain = zoom_state.y_domain();

        // Y-axis uses inverted range: pixel 0 = top = domain max, pixel height = bottom = domain min
        // This matches screen coordinates where Y increases downward but domain values increase upward
        let y_scale = LinearScale::new()
            .domain(y_domain.0, y_domain.1)
            .range(f64::from(chart_height), 0.0);

        // Convert pixel coordinates to domain
        // The brush module now does direct inversion without Y-swap
        let (x0, x1, y0, y1) = if is_log_x {
            let x_scale = LogScale::new()
                .domain(x_domain.0, x_domain.1)
                .range(0.0, f64::from(chart_width));
            let domain_sel = sel.to_domain(&x_scale, &y_scale);
            (domain_sel.x0, domain_sel.x1, domain_sel.y0, domain_sel.y1)
        } else {
            let x_scale = LinearScale::new()
                .domain(x_domain.0, x_domain.1)
                .range(0.0, f64::from(chart_width));
            let domain_sel = sel.to_domain(&x_scale, &y_scale);
            (domain_sel.x0, domain_sel.x1, domain_sel.y0, domain_sel.y1)
        };

        // Ensure x0 < x1 and y0 < y1 for zoom_to
        let (x_min, x_max) = if x0 < x1 { (x0, x1) } else { (x1, x0) };
        let (y_min, y_max) = if y0 < y1 { (y0, y1) } else { (y1, y0) };

        // Apply zoom
        zoom_state.zoom_to(x_min, x_max, y_min, y_max);
    }

    pub(super) fn render_loading(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let ds = cx.design();
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .h_full()
            .gap(px(ds.spacing.section_gap))
            .child(Spinner::new().size(SpinnerSize::Xl))
            .child(
                div()
                    .text_size(px(ds.typography.base_size))
                    .text_color(theme.text_secondary)
                    .child("Loading speaker data..."),
            )
    }

    pub(super) fn render_error(&self, error: &str, cx: &mut Context<Self>) -> Div {
        div()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(cx.design().spacing.card_padding))
            .child(
                gpui_ui_kit::Alert::new("speaker-data-error", error.to_owned())
                    .title("Couldn’t load speaker data")
                    .variant(gpui_ui_kit::AlertVariant::Error),
            )
    }
}

fn compact_filter_label(label: &str) -> String {
    let Some((filter, frequency)) = label.split_once(':') else {
        return label.to_owned();
    };
    let Some(index) = filter.find(|character: char| character.is_ascii_digit()) else {
        return label.to_owned();
    };
    let (kind, index) = filter.split_at(index);
    let frequency = frequency.trim().replace(' ', "");
    if !index
        .trim()
        .chars()
        .all(|character| character.is_ascii_digit())
        || !frequency.ends_with("Hz")
        || !matches!(
            kind.trim(),
            "PK" | "LS" | "HS" | "LP" | "HP" | "NO" | "BP" | "AP"
        )
    {
        return label.to_owned();
    }
    format!("{} {} · {frequency}", kind.trim(), index.trim())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl SpinoramaApp {
    /// Reports the first rendered frame matching the host's startup target.
    pub fn with_mobile_startup(
        mut self,
        target: MobileStartupTarget,
        report: impl FnOnce(MobileStartupFrame) + 'static,
    ) -> Self {
        self.mobile_startup = Some(MobileStartup {
            target,
            report: Box::new(report),
        });
        self
    }

    pub(super) fn report_browse_startup_frame(&mut self, window: &Window, results: usize) {
        if results == 0 {
            return;
        }
        let frame = if self.catalog_freshness.is_saved() {
            MobileStartupFrame::CachedBrowse
        } else {
            MobileStartupFrame::Browse
        };
        self.report_mobile_startup_frame(window, MobileStartupTarget::Browse, frame);
    }

    fn report_cea_startup_frame(&mut self, window: &Window) {
        if self.mobile_startup.is_none()
            || self.page != Page::Speaker
            || self.current_section != PlotSection::CEA2034
            || self.chart_only
            || self.pictures_only()
            || self.data_load_state != LoadState::Loaded
            || self.cea2034_curves.is_empty()
            || self.frequency_values_open()
            || self.chart_notes_open()
        {
            return;
        }
        self.report_mobile_startup_frame(
            window,
            MobileStartupTarget::Cea2034,
            MobileStartupFrame::LiveCea2034,
        );
    }

    fn report_mobile_startup_frame(
        &mut self,
        window: &Window,
        target: MobileStartupTarget,
        frame: MobileStartupFrame,
    ) {
        if let Some(startup) = self
            .mobile_startup
            .take_if(|startup| startup.target == target)
        {
            window.on_next_frame(move |_, _| (startup.report)(frame));
        }
    }
}

impl SpinoramaApp {
    /// Generates and stores a pixel-only PNG raster in the local offline cache for
    /// unrestricted measurements. Never writes JSON data or any restricted measurement.
    pub(super) fn cache_speaker_plot_raster(
        &self,
        plot: &PlotData,
        def: GraphDef,
        graph_name: &'static str,
        cx: &Context<Self>,
    ) {
        #[cfg(target_family = "wasm")]
        {
            let _ = (plot, def, graph_name, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            if !self.online_requests || self.chart_only || self.displays_restricted_measurement() {
                return;
            }
            let Some(measurement) = self.selected_published_plot() else {
                return;
            };
            if self.browse_catalog().is_some_and(|catalog| {
                catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
            }) {
                return;
            }
            let assets = self.public_assets();
            let key_url = crate::comparison::image_url(&measurement, graph_name);
            let plot = plot.clone();
            let options = self.speaker_display();
            let dark = cx.theme().variant.is_dark();
            cx.background_executor()
                .spawn(async move {
                    if let Some(bytes) = crate::render::raster_cache::render_plot_raster(
                        &plot, &def, &options, dark, 900, 560,
                    ) {
                        let _ = assets.save_generated_picture(&key_url, &bytes, false);
                    }
                })
                .detach();
        }
    }

    pub(super) fn cache_speaker_contour_raster(
        &self,
        grid: &ContourPlotData,
        graph_name: &'static str,
        globe: bool,
        cx: &Context<Self>,
    ) {
        #[cfg(target_family = "wasm")]
        {
            let _ = (grid, graph_name, globe, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            if !self.online_requests || self.chart_only || self.displays_restricted_measurement() {
                return;
            }
            let Some(measurement) = self.selected_published_plot() else {
                return;
            };
            if self.browse_catalog().is_some_and(|catalog| {
                catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
            }) {
                return;
            }
            let assets = self.public_assets();
            let key_url = crate::comparison::image_url(&measurement, graph_name);
            let grid = grid.clone();
            let display = self.speaker_display();
            let colors = super::contour_views::ContourColors {
                palette: display.contour_palette,
                bands: display.contour_bands,
            };
            cx.background_executor()
                .spawn(async move {
                    if let Some(bgra) = super::contour_views::preview_raster(&grid, colors, globe)
                        && let Some(bytes) = crate::render::raster_cache::encode_bgra_png(&bgra)
                    {
                        let _ = assets.save_generated_picture(&key_url, &bytes, false);
                    }
                })
                .detach();
        }
    }

    /// Whether a licence-restricted (`public_api = false`)
    /// measurement is on screen right now.
    pub(super) fn displays_restricted_measurement(&self) -> bool {
        match self.page {
            Page::HeadphoneDetail => self.headphones.displayed_is_restricted(),
            Page::EqPreset => self
                .eq
                .displays_restricted(self.browse_catalog(), self.headphones.catalog.as_ref()),
            Page::LocalMeasurement => self.local_reference_is_restricted(),
            Page::Compare => self
                .browse_catalog()
                .is_some_and(|catalog| self.compare.displays_restricted(catalog)),
            Page::Similar => self
                .browse_catalog()
                .is_some_and(|catalog| self.similar.displays_restricted(catalog)),
            Page::RoomFit => self.browse_catalog().is_some_and(|catalog| {
                self.room_fit_selected_measurement()
                    .is_some_and(|measurement| {
                        catalog
                            .measurement_is_restricted(&measurement.speaker, &measurement.version)
                    })
            }),
            Page::Speaker | Page::SpeakerInfo | Page::GraphGallery => {
                let Some(catalog) = self.browse_catalog() else {
                    return false;
                };
                if let Some(measurement) = &self.published_measurement
                    && catalog.measurement_is_restricted(&measurement.speaker, &measurement.version)
                {
                    return true;
                }
                self.current_catalog_measurement(catalog)
                    .is_some_and(|measurement| {
                        catalog
                            .measurement_is_restricted(&measurement.speaker, &measurement.version)
                    })
            }
            _ => false,
        }
    }
}

impl SpinoramaApp {
    /// Shell string in the current language.
    pub(super) fn tr(&self, text: crate::strings::Text) -> &'static str {
        text.get(self.language)
    }

    /// Adopts language changes from the miniapp menu (I18nState
    /// global) and persists them; ensures the global exists on
    /// mobile hosts that do not run through MiniApp.
    fn sync_language(&mut self, cx: &mut Context<Self>) {
        match cx.try_global::<gpui_ui_kit::i18n::I18nState>() {
            Some(state) if state.language != self.language => {
                self.language = state.language;
                let code = state.language.code().to_owned();
                let _ = self.local_state.update(|preferences| {
                    preferences.language = Some(code);
                    Ok(())
                });
            }
            Some(_) => {}
            None => {
                let mut state = gpui_ui_kit::i18n::I18nState::new();
                state.set_language(self.language);
                cx.set_global(state);
            }
        }
    }

    /// Applies a language chosen in Settings.
    pub(super) fn set_language(
        &mut self,
        language: gpui_ui_kit::i18n::Language,
        cx: &mut Context<Self>,
    ) {
        let code = language.code().to_owned();
        self.settings.notice = Some(
            match self.local_state.update(|preferences| {
                preferences.language = Some(code);
                Ok(())
            }) {
                Ok(()) => {
                    self.language = language;
                    if cx.try_global::<gpui_ui_kit::i18n::I18nState>().is_some() {
                        cx.global_mut::<gpui_ui_kit::i18n::I18nState>()
                            .set_language(language);
                    }
                    "Language saved.".into()
                }
                Err(error) => format!("Could not change the language. {error}"),
            },
        );
        cx.notify();
    }
}

impl Render for SpinoramaApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let capture_protected = self.displays_restricted_measurement();
        if capture_protected != self.capture_protected {
            self.capture_protected = capture_protected;
            crate::secure_window::set_capture_protected(window, capture_protected);
        }
        #[cfg(target_family = "wasm")]
        crate::web_touch::ensure_installed(window.window_handle(), cx);
        #[cfg(target_family = "wasm")]
        self.ensure_browser_history_installed(cx);
        #[cfg(target_family = "wasm")]
        if let Some(root) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.document_element())
        {
            let generic = self.is_generic_section();
            let load = if generic {
                &self.generic_load_state
            } else {
                self.base_plot_load_state()
            };
            let state = match load {
                LoadState::Loaded if generic || self.base_plot_ready() => "loaded",
                LoadState::Loaded => "unavailable",
                LoadState::Error(_) => "error",
                _ => "loading",
            };
            let _ = root.set_attribute("data-spinorama-state", state);
        }
        self.apply_appearance(window, cx);
        self.sync_language(cx);
        let ds = cx.design();
        let viewport = window.viewport_size();
        let visible = window.fully_visible_bounds();
        let native = (self.safe_area)();
        let insets = Edges {
            top: native.top.max(visible.origin.y),
            left: native.left.max(visible.origin.x),
            bottom: native.bottom.max(viewport.height - visible.bottom()),
            right: native.right.max(viewport.width - visible.right()),
        };
        let win_w: f32 = (viewport.width - insets.left - insets.right).into();
        let win_h: f32 = (viewport.height - insets.top - insets.bottom).into();
        let viewer = self
            .picture_viewer
            .as_ref()
            .map(|viewer| viewer.render(cx).into_any_element())
            .or_else(|| {
                self.expanded_eq_graph
                    .as_ref()
                    .map(|graph| graph.render(win_w, win_h, cx).into_any_element())
            });
        if let Some(viewer) = viewer {
            let theme = cx.theme();
            return div()
                .size_full()
                .bg(theme.background)
                .text_color(theme.text_primary)
                .pt(insets.top)
                .pb(insets.bottom)
                .pl(insets.left)
                .pr(insets.right)
                .child(viewer)
                .into_any_element();
        }
        if self.graph_search.is_some() {
            self.desktop_menu_visible = false;
            self.desktop_rail_visible = false;
            let picker = self.render_graph_search(cx);
            return self
                .render_window_frame(picker, insets, cx)
                .into_any_element();
        }
        if self.measurement_query.is_some() {
            self.desktop_menu_visible = false;
            self.desktop_rail_visible = false;
            let picker = self.render_measurement_picker(cx);
            return self
                .render_window_frame(picker, insets, cx)
                .into_any_element();
        }
        if let Some(curves) = self.render_compact_curve_screen(win_w, win_h, window, cx) {
            self.desktop_menu_visible = false;
            self.desktop_rail_visible = false;
            return self
                .render_window_frame(curves, insets, cx)
                .into_any_element();
        }
        self.viewport = super::viewport::ViewportLayout::compute(
            win_w,
            win_h,
            ds.spacing.card_padding,
            self.chart_only,
        );
        let chrome_allowed = !self.chart_only
            && !(self.product_chart_expanded
                && matches!(self.page, Page::Speaker | Page::HeadphoneDetail))
            && (win_h >= 480.0
                || !matches!(
                    self.page,
                    Page::Speaker | Page::HeadphoneDetail | Page::Compare | Page::Statistics
                ))
            && !(self.page == Page::Statistics && self.analysis.statistics_expanded)
            && !(self.page == Page::Compare && self.compare.expanded);
        self.desktop_menu_visible =
            chrome_allowed && win_w >= super::navigation::DESKTOP_NAV_MIN_WIDTH;
        self.desktop_rail_visible =
            chrome_allowed && win_w >= super::navigation::DESKTOP_RAIL_MIN_WIDTH;
        let win_w = (win_w - self.desktop_rail_width()).max(200.0);
        let win_h = win_h - self.global_navigation_height();
        if !self.chart_only
            && self.page == Page::Speaker
            && self.speaker_section == super::product_workspace::Section::GraphEq
        {
            self.content_width = (win_w - ds.spacing.card_padding * 2.0).max(200.0);
            self.content_height =
                (win_h - super::navigation::TOOLBAR_HEIGHT - self.breadcrumb_height()).max(0.0);
            let content = self.render_speaker_workspace(cx);
            return self
                .render_window_frame(content, insets, cx)
                .into_any_element();
        }
        if matches!(
            self.page,
            Page::Browse
                | Page::SpeakerFilters(_)
                | Page::SpeakerInfo
                | Page::GraphGallery
                | Page::Compare
                | Page::Similar
                | Page::Explore
                | Page::Saved
                | Page::Ranking
                | Page::RankingMeasurements
                | Page::Statistics
                | Page::EqLibrary
                | Page::EqPreset
                | Page::HeadphoneBrowse
                | Page::HeadphoneRanking
                | Page::HeadphoneFilters(_)
                | Page::HeadphoneDetail
                | Page::LocalMeasurement
                | Page::RoomFit
                | Page::Settings
                | Page::Help
                | Page::OpenLink
        ) && !self.chart_only
        {
            self.content_width = (win_w - ds.spacing.card_padding * 2.0).max(200.0);
            let navigation_h = super::navigation::TOOLBAR_HEIGHT + self.breadcrumb_height();
            self.content_height = (win_h - navigation_h).max(200.0);
            let content = match self.page {
                Page::Browse => self.render_browse(window, cx),
                Page::SpeakerFilters(list) => self.render_speaker_filters(list, cx),
                Page::SpeakerInfo => self.render_speaker_info(cx),
                Page::GraphGallery => self.render_gallery(cx),
                Page::LocalMeasurement => self.render_local_measurement(cx),
                Page::RoomFit => self.render_room_fit(cx),
                Page::Explore => self.render_explore_menu(cx),
                Page::Saved => self.render_saved(cx),
                Page::Settings => self.render_settings(cx),
                Page::Help => self.render_help(cx),
                Page::OpenLink => self.render_link_status(cx),
                Page::EqLibrary | Page::EqPreset => self.render_eq(cx),
                Page::HeadphoneBrowse
                | Page::HeadphoneRanking
                | Page::HeadphoneFilters(_)
                | Page::HeadphoneDetail => self.render_headphones(cx),
                _ => self.render_explore(cx),
            };
            return self
                .render_window_frame(content, insets, cx)
                .into_any_element();
        }

        self.content_width = (win_w - ds.spacing.card_padding * 2.0).max(200.0);
        let navigation_h = if self.chart_only {
            0.0
        } else {
            super::navigation::TOOLBAR_HEIGHT + self.breadcrumb_height()
        };
        // The speaker/version/plot header scrolls with the content
        // (render_content), so the fixed shell slot is navigation only.
        let header_h = navigation_h;
        let padding = ds.spacing.card_padding * 2.0;
        let plot_picker = self.has_full_plot_picker();
        let phone_display = super::use_compact_phone_display(win_w - padding, win_h);
        let display_panel = phone_display
            || (plot_picker
                && win_h - header_h - super::navigation::TOOLBAR_HEIGHT - padding
                    < super::frequency_panel::COMPACT_HEIGHT);
        let options_h = if self.chart_only || (self.pictures_only() && !plot_picker) {
            0.0_f32
        } else if phone_display {
            super::navigation::TOOLBAR_HEIGHT
        } else if plot_picker {
            38.0 + ds.spacing.control_padding_y + 1.0
        } else {
            38.0_f32
        };
        let (header_w, header_h, options_w, options_h, content_w, content_h) =
            self.solve_shell_layout(win_w, win_h, header_h, options_h);
        let side_margin = super::viewport::ViewportLayout::side_margin_for(
            content_w,
            ds.spacing.card_padding,
            self.chart_only,
        );
        self.viewport.side_margin = side_margin;
        self.content_width = (content_w - side_margin * 2.0).max(200.0);
        self.content_height = (content_h - padding).max(0.0);

        let body = div()
            .id("main-container")
            .when(
                self.contour_view()
                    .is_some_and(|view| view != super::contour_views::ContourView::Globe),
                |el| self.bind_contour_pointers(el, cx),
            )
            .when(self.supports_frequency_inspection(), |el| {
                self.bind_frequency_inputs(el, cx)
            })
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .when(!self.chart_only, |el| {
                el.child(
                    div()
                        .id("layout-header-slot")
                        .w(px(header_w))
                        .h(px(header_h))
                        .flex()
                        .flex_col()
                        .when(navigation_h > 0.0, |el| {
                            el.child(self.render_navigation(cx))
                        }),
                )
            })
            .when(options_h > 0.0, |el| {
                el.child(
                    div()
                        .id("layout-options-slot")
                        .debug_selector(|| "layout-options-slot".into())
                        .w(px(options_w))
                        .h(px(options_h))
                        .flex()
                        .flex_col()
                        .child(self.render_options_bar(display_panel, cx)),
                )
            })
            .child(
                div()
                    .id("layout-content-slot")
                    .w(px(content_w))
                    .h(px(content_h))
                    .flex()
                    .flex_col()
                    .child(self.render_content(cx)),
            );
        #[cfg(any(target_os = "android", target_os = "ios"))]
        self.report_cea_startup_frame(window);
        self.render_window_frame(body, insets, cx)
            .into_any_element()
    }
}

#[cfg(test)]
mod frequency_layout_tests {
    use super::{
        GRAPH_CATALOG, GraphRenderer, LoadState, Page, PlotSection, SpinoramaApp,
        extract_cea2034_curves_original, parse_plot,
    };
    use crate::types::{LegendPosition, PlotTextSize};
    use gpui::{Edges, Modifiers, TestAppContext, VisualTestContext, px, size};

    #[gpui::test]
    async fn linked_globe_has_room_for_the_scene_and_scale(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx).with_safe_area(|| Edges {
                bottom: px(24.0),
                ..Edges::default()
            });
            app.page = Page::Speaker;
            app.current_section = PlotSection::FrequencyChart;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.selected_graph_index = GRAPH_CATALOG
                .iter()
                .position(|graph| graph.measurement == "SPL Horizontal Globe")
                .unwrap();
            app.generic_load_state = LoadState::Loaded;
            app.generic_contour = Some(crate::api::ContourPlotData {
                freq: vec![100.0, 10_000.0],
                angles: vec![-90.0, 0.0, 90.0],
                spl: vec![-12.0, -15.0, -7.0, -3.0, -18.0, -24.0],
                freq_count: 2,
                angle_count: 3,
            });
            app.directivity_load_state = [LoadState::Loaded, LoadState::Loaded];
            app.directivity_data = Some(crate::api::DirectivityData {
                horizontal: vec![crate::api::DirectivityCurve {
                    angle: 0.0,
                    freq: vec![100.0, 10_000.0].into(),
                    spl: vec![-9.0, -3.0].into(),
                }],
                vertical: vec![crate::api::DirectivityCurve {
                    angle: 0.0,
                    freq: vec![400.0, 6_000.0].into(),
                    spl: vec![-6.0, -2.0].into(),
                }],
            });
            app.directivity_unmeasured[1] = vec![(4_000.0, 20_000.0)];
            app
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        cx.run_until_parked();
        let measured = cx.debug_bounds("measured-globe-field").unwrap();
        assert!(measured.size.width > px(200.0));
        assert!(cx.debug_bounds("sphere-3d-view").is_none());
        window
            .update(&mut cx, |app, window, cx| {
                window.focus(&app.directivity_focus, cx)
            })
            .unwrap();
        cx.simulate_keystrokes("right up");
        cx.run_until_parked();
        let view = cx
            .debug_bounds("directivity-view-trigger")
            .unwrap()
            .center();
        cx.simulate_click(view, Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        let selected_frequency = window
            .update(&mut cx, |app, _, _| {
                app.globe_inspection_frequency().unwrap()
            })
            .unwrap();
        assert!((selected_frequency - 1000.0 * 2.0_f64.powf(1.0 / 6.0)).abs() < 1e-6);
        if let Some(fallback) = cx.debug_bounds("open-3d-fallback") {
            assert!(cx.debug_bounds("3d-unavailable").is_some());
            cx.simulate_click(fallback.center(), Modifiers::default());
            cx.run_until_parked();
            assert!(cx.debug_bounds("measured-globe-field").is_some());
            window
                .update(&mut cx, |app, _, _| {
                    app.change_contour_view(super::super::contour_views::ContourView::Radiation);
                    assert_eq!(app.globe_inspection_frequency(), Some(selected_frequency));
                })
                .unwrap();
            return;
        }
        let standard = cx.debug_bounds("globe-frequency-reading").unwrap();
        window
            .update(&mut cx, |app, _, cx| {
                let mut display = app.speaker_display();
                display.text_size = PlotTextSize::Large;
                app.set_view_display(display);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let large = cx.debug_bounds("globe-frequency-reading").unwrap();
        assert!(large.size.height > standard.size.height);
        let camera = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| {
                    let state = app.sphere_state.borrow();
                    (
                        state.controls.azimuth,
                        state.controls.elevation,
                        state.controls.distance,
                    )
                })
                .unwrap()
        };
        let original = camera(&mut cx);
        window
            .update(&mut cx, |app, window, cx| {
                window.focus(&app.directivity_focus, cx)
            })
            .unwrap();
        cx.simulate_keystrokes("right up =");
        cx.run_until_parked();
        let changed = camera(&mut cx);
        assert!(changed.0 < original.0 && changed.1 > original.1);
        assert!((changed.2 * 1.25 - original.2).abs() < 1e-4);
        cx.simulate_keystrokes("pageup");
        cx.run_until_parked();
        assert!((camera(&mut cx).2 * 1.25 - changed.2).abs() < 1e-4);
        cx.simulate_keystrokes("pagedown");
        cx.run_until_parked();
        assert!((camera(&mut cx).2 - changed.2).abs() < 1e-4);
        cx.simulate_keystrokes("home");
        cx.run_until_parked();
        assert_eq!(camera(&mut cx), original);
        for (width, height) in [(320.0, 640.0), (844.0, 390.0)] {
            cx.simulate_window_resize(window.into(), size(px(width), px(height)));
            cx.run_until_parked();
            let scene = cx.debug_bounds("sphere-3d-view").unwrap();
            let scale = cx.debug_bounds("sphere-colorbar").unwrap();
            assert!(scene.size.height >= px(120.0), "{scene:?}");
            assert!(scene.bottom() <= scale.top(), "{scene:?}, {scale:?}");
            assert!(scale.bottom() <= px(height - 24.0), "{scale:?}");
        }
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        cx.run_until_parked();
        let toggle = cx.debug_bounds("camera-controls").unwrap().center();
        cx.simulate_click(toggle, Modifiers::default());
        cx.run_until_parked();
        let first_step = cx.debug_bounds("camera-left").unwrap();
        let reset = cx.debug_bounds("reset-camera-view").unwrap();
        assert!(
            first_step.top() >= reset.bottom(),
            "{first_step:?}, {reset:?}"
        );
        for control in [
            "camera-left",
            "camera-right",
            "camera-up",
            "camera-down",
            "camera-zoom-out",
            "camera-zoom-in",
        ] {
            let bounds = cx.debug_bounds(control).unwrap();
            assert!(
                bounds.top() == first_step.top()
                    && bounds.left() >= px(0.0)
                    && bounds.right() <= px(320.0),
                "{control}: {bounds:?}"
            );
        }
        let fitted = camera(&mut cx);
        let zoom = cx.debug_bounds("camera-zoom-in").unwrap().center();
        cx.simulate_click(zoom, Modifiers::default());
        cx.run_until_parked();
        assert!((camera(&mut cx).2 * 1.25 - fitted.2).abs() < 1e-4);
        let reset = cx.debug_bounds("reset-camera-view").unwrap().center();
        cx.simulate_click(reset, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(camera(&mut cx), fitted);

        let read_frequency = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.globe_inspection_frequency().unwrap())
                .unwrap()
        };
        let raise = cx.debug_bounds("globe-frequency-up").unwrap().center();
        cx.simulate_click(raise, Modifiers::default());
        cx.run_until_parked();
        assert!((read_frequency(&mut cx) - 1000.0 * 2.0_f64.powf(2.0 / 6.0)).abs() < 1e-6);
        assert_eq!(camera(&mut cx), fitted);

        window
            .update(&mut cx, |app, _, cx| {
                assert!(app.set_globe_inspection_frequency(4001.0));
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(read_frequency(&mut cx), 4001.0);
        assert!(cx.debug_bounds("globe-estimate-unavailable").is_some());
        assert!(cx.debug_bounds("sphere-3d-view").is_none());
        let lower = cx.debug_bounds("globe-frequency-down").unwrap().center();
        cx.simulate_click(lower, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(read_frequency(&mut cx), 4000.0);
        assert!(cx.debug_bounds("globe-estimate-unavailable").is_none());
        assert!(cx.debug_bounds("sphere-3d-view").is_some());
        window
            .update(&mut cx, |app, _, cx| {
                let empty =
                    d3rs::gpu3d::SurfaceData::from_grid(vec![0.0], vec![0.0], vec![vec![0.0]]);
                app.sphere_element.as_mut().unwrap().set_data(empty);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("3d-unavailable").is_some());
        assert!(cx.debug_bounds("sphere-3d-view").is_none());
        let measured = cx.debug_bounds("open-3d-fallback").unwrap().center();
        cx.simulate_click(measured, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("measured-globe-field").is_some());
        if let Some(picker) = cx.debug_bounds("directivity-view-trigger") {
            cx.simulate_click(picker.center(), Modifiers::default());
            cx.run_until_parked();
            cx.simulate_keystrokes("down enter");
        } else {
            let estimate = cx.debug_bounds("globe-show-estimate").unwrap().center();
            cx.simulate_click(estimate, Modifiers::default());
        }
        cx.run_until_parked();
        assert_eq!(read_frequency(&mut cx), 4000.0);
        let retry = cx.debug_bounds("retry-3d").unwrap().center();
        cx.simulate_click(retry, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sphere-3d-view").is_some());

        window
            .update(&mut cx, |app, _, cx| {
                app.directivity_data.as_mut().unwrap().vertical[0].freq =
                    vec![12_000.0, 16_000.0].into();
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("globe-estimate-unavailable").is_some());
        assert!(cx.debug_bounds("sphere-3d-view").is_none());
        let raise = cx.debug_bounds("globe-frequency-up").unwrap().center();
        cx.simulate_click(raise, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(read_frequency(&mut cx), 4000.0);
    }

    #[gpui::test]
    async fn cea_landscape_fits_axes_with_large_text(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx).with_safe_area(|| Edges {
                bottom: px(24.0),
                ..Edges::default()
            });
            let mut payload: serde_json::Value =
                serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-cea2034.json"))
                    .unwrap();
            payload["data"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "name":"N/A", "mode":"none", "fill":"toself",
                    "x":[20,125,125,20], "y":[-45,-45,5,5]
                }));
            app.page = Page::Speaker;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.catalog = Some(
                crate::catalog::Catalog::parse(
                    br#"{
                "KEF R3":{"brand":"KEF","default_measurement":"asr","measurements":{
                    "asr":{"origin":"ASR","plot_images":{"reference":["CEA2034"],"eq":[]}}
                }}
            }"#,
                )
                .unwrap(),
            );
            app.data_load_state = LoadState::Loaded;

            app.cea2034_curves = extract_cea2034_curves_original(&payload, "CEA2034").unwrap();
            app.cea_plot = Some(parse_plot(&payload).unwrap());
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        window
            .update(&mut cx, |app, _, cx| {
                let mut display = app.speaker_display();
                display.text_size = PlotTextSize::Large;
                app.set_view_display(display);
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        let menu = |cx: &mut VisualTestContext| {
            let at = cx.debug_bounds("open-root-menu").unwrap().center();
            cx.simulate_click(at, Modifiers::default());
            cx.run_until_parked();
        };
        menu(&mut cx);
        let reset = cx.debug_bounds("reset-plot-view").unwrap();
        assert!(
            reset.right() <= px(390.0),
            "reset extends beyond the phone: {reset:?}"
        );
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        cx.run_until_parked();
        for id in [
            "navigation-back",
            "copy-speaker-link",
            "context-help",
            "zoom-frequency",
            "reset-plot-view",
            "phone-display",
            "speaker-graph-actions-trigger",
        ] {
            let action = cx.debug_bounds(id).expect(id);
            assert!(
                action.left() >= px(0.0) && action.right() <= px(320.0),
                "{id}: {action:?}"
            );
        }
        let range = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.visible_frequency_range().unwrap())
                .unwrap()
        };
        let whole = range(&mut cx);
        let zoom = cx.debug_bounds("zoom-frequency").unwrap().center();
        cx.simulate_click(zoom, Modifiers::default());
        cx.run_until_parked();
        let zoomed = range(&mut cx);
        assert!(zoomed.0 > whole.0 && zoomed.1 < whole.1);
        menu(&mut cx);
        let reset = cx.debug_bounds("reset-plot-view").unwrap().center();
        cx.simulate_click(reset, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(range(&mut cx), whole);
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        let data = cx.debug_bounds("frequency-cursor-area").unwrap();
        assert!(data.size.width >= px(250.0), "{data:?}");
        let shade = cx.debug_bounds("frequency-unmeasured-0").unwrap();
        assert_eq!(shade.origin, data.origin);
        assert_eq!(shade.size.height, data.size.height);
        let fraction = (125.0_f64 / 20.0).ln() / 1000.0_f64.ln();
        assert!(((shade.size.width / data.size.width) - fraction as f32).abs() < 0.01);
        let mut at = data.center();
        at.x = data.left() + data.size.width * 0.7;
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                let (low, high) = app.visible_frequency_range().unwrap();
                let selected = app.active_frequency_cursor().unwrap();
                let fraction = (selected / low).ln() / (high / low).ln();
                assert!((fraction - 0.7).abs() < 0.01, "{fraction}");
            })
            .unwrap();

        cx.simulate_window_resize(window.into(), size(px(915.0), px(393.0)));
        for position in LegendPosition::ALL {
            window
                .update(&mut cx, |app, _, cx| {
                    let mut display = app.speaker_display();
                    display.legend_position = position;
                    app.set_view_display(display);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
            let chart = cx.debug_bounds("freq-spl-chart").unwrap();
            let legend = cx.debug_bounds("cea-legend-On Axis").unwrap();
            assert!(chart.bottom() <= px(369.0), "{position:?}: {chart:?}");
            assert!(legend.bottom() <= px(369.0), "{position:?}: {legend:?}");
        }

        cx.simulate_window_resize(window.into(), size(px(620.0), px(320.0)));
        cx.run_until_parked();
        let show_values = cx.debug_bounds("plot-values-toggle").unwrap().center();
        cx.simulate_click(show_values, Modifiers::default());
        cx.run_until_parked();
        let values = cx.debug_bounds("plot-values-list").unwrap();
        let step = cx.debug_bounds("speaker-lower-frequency").unwrap();
        assert!(step.bottom() <= values.top(), "{step:?}, {values:?}");
        assert!(
            values.size.height > px(0.0) && values.bottom() <= px(296.0),
            "{values:?}"
        );
    }

    #[gpui::test]
    async fn contour_landscape_fits_the_axis_and_color_scale(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx).with_safe_area(|| Edges {
                bottom: px(24.0),
                ..Edges::default()
            });
            let payload =
                serde_json::from_str(include_str!("../../tests/fixtures/kef-r3-asr-contour.json"))
                    .unwrap();
            app.page = Page::Speaker;
            app.current_section = PlotSection::FrequencyChart;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.selected_graph_index = GRAPH_CATALOG
                .iter()
                .position(|graph| {
                    graph.renderer == GraphRenderer::Contour
                        && graph.measurement == "SPL Horizontal Contour"
                })
                .unwrap();
            app.generic_load_state = LoadState::Loaded;
            let mut contour = crate::api::contour_plot_data(&payload).unwrap();
            // Keep the real grid dimensions while bypassing raster work in the test backend.
            contour.spl.fill(f64::NAN);
            app.generic_contour = Some(contour);

            let mut display = app.speaker_display();
            display.text_size = PlotTextSize::Large;
            app.set_view_display(display);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(915.0), px(393.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let colorbar = cx.debug_bounds("contour-colorbar").unwrap();
        assert!(colorbar.bottom() <= px(369.0), "{colorbar:?}");
    }
}

#[cfg(test)]
mod display_tests {
    use super::SpinoramaApp;
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    #[gpui::test]
    async fn speaker_details_show_the_selected_measurement_without_duplicate_eq_tables(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            let mut catalog: serde_json::Value =
                serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            catalog["A Pair"]["shape"] = "panel".into();
            catalog["A Pair"]["measurements"]["alt"]["extras"] =
                serde_json::json!({"is_equed": true});
            catalog["A Pair"]["measurements"]["alt"]["computed_sensitivity"] =
                serde_json::json!({"computed": 80.4, "sensitivity_1m": 86.0, "distance": 2.0});
            catalog["A Pair"]["measurements"]["alt"]["specifications"] =
                serde_json::json!({"sensitivity": 88.7, "dispersion": {"horizontal": 90, "vertical": 60}, "size": {"width": 480, "height": 810, "depth": 420}});
            catalog["A Pair"]["measurements"]["alt"]["estimates"] = serde_json::json!({
                "ref_3dB": 54.0, "ref_6dB": 48.0, "ref_band": 1.9,
                "ref_level": 84.0, "ref_from": 300.0, "ref_to": 3000.0,
                "directivity_horizontal_pos": 60.0, "directivity_horizontal_neg": -60.0,
                "directivity_vertical_pos": 40.0, "directivity_vertical_neg": -30.0
            });
            catalog["A Pair"]["measurements"]["alt"]["pref_rating"] = serde_json::json!({
                "pref_score": 4.0, "pref_score_wsub": 6.0, "lfx_hz": 53,
                "nbd_on_axis": 0.31, "nbd_listening_window": 0.29,
                "nbd_sound_power": 0.33, "nbd_pred_in_room": 0.3,
                "sm_sound_power": 0.8, "sm_pred_in_room": 0.85, "lfq": 0.9
            });
            app.catalog = Some(serde_json::from_value(catalog).unwrap());
            app.catalog_load = crate::types::LoadState::Loaded;
            let library = serde_json::from_value(serde_json::json!({
                "A Pair": {"default_eq": "autoeq", "eqs": {"autoeq": {
                    "display_name": "AutomaticEQ (IIR)",
                    "filename": "./datas/eq/A Pair/iir-autoeq.txt",
                    "preamp_gain": -2.5,
                    "peq": [{"type": 3, "freq": 1000.0, "Q": 1.0, "dbGain": -2.0}]
                }}}
            }))
            .unwrap();
            app.eq.install_library(crate::eq::EqKind::Speaker, Ok(library), true, true);
            app.open_catalog_speaker("A Pair", cx);
            app
        });
        cx.simulate_window_resize(
            window.into(),
            gpui::size(gpui::px(1200.0), gpui::px(1400.0)),
        );
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, super::super::navigation::Page::GraphGallery)
            })
            .unwrap();
        assert!(cx.debug_bounds("speaker-info-model").is_none());
        assert!(cx.debug_bounds("product-summary").is_none());
        let at = cx.debug_bounds("open-speaker-info").unwrap().center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("speaker-info-model").is_some());
        assert!(cx.debug_bounds("speaker-sensitivity").is_some());
        assert!(cx.debug_bounds("speaker-estimates").is_some());
        assert!(cx.debug_bounds("speaker-directivity").is_some());
        assert!(cx.debug_bounds("speaker-scores").is_some());
        assert!(cx.debug_bounds("speaker-eq-0").is_some());
        assert!(cx.debug_bounds("speaker-size-diagram").is_some());
        // Warnings: already-EQed measurement and odd-shape score note;
        // the default-measurement banner appears only off-default.
        assert!(cx.debug_bounds("speaker-equed-warning").is_some());
        assert!(cx.debug_bounds("speaker-score-shape-note").is_some());
        assert!(cx.debug_bounds("speaker-default-warning").is_none());
        let click = |cx: &mut VisualTestContext, id: &'static str| {
            let at = cx.debug_bounds(id).expect(id).center();
            cx.simulate_click(at, gpui::Modifiers::default());
            cx.run_until_parked();
        };
        click(&mut cx, "open-root-menu");
        click(&mut cx, "search-measurements");
        cx.run_until_parked();
        click(&mut cx, "measurement-search");
        cx.simulate_input("ASR");
        cx.run_until_parked();
        assert!(cx.debug_bounds("speaker-version-alt").is_none());
        click(&mut cx, "speaker-version-asr");
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(app.page, super::super::navigation::Page::SpeakerInfo);
                assert_eq!(app.selected_version.as_deref(), Some("asr"));
            })
            .unwrap();
        assert!(cx.debug_bounds("speaker-default-warning").is_some());
        let at = cx.debug_bounds("speaker-show-default").unwrap().center();
        cx.simulate_mouse_down(at, gpui::MouseButton::Left, gpui::Modifiers::default());
        cx.simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("speaker-default-warning").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .expect("enabled accessibility tree");
            assert!(tree.contains("Company, 88.7 dB"), "{tree}");
            assert!(
                tree.contains("Dispersion, 90° horizontal, 60° vertical"),
                "{tree}"
            );
            assert!(
                tree.contains(
                    "Tonality (Preference) Score is 4 and would be 6 with a perfect subwoofer."
                ),
                "{tree}"
            );
            assert!(
                tree.contains("NBD: ON 0.31, LW 0.29, SP 0.33, PIR 0.3"),
                "{tree}"
            );
        }
    }

    #[gpui::test]
    async fn options_bar_toggles_and_dropdowns_change_display_options(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_window, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.graph_options = crate::types::GraphDisplayOptions::default();
            app
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("graph-options-bar").is_some(),
            "bar is laid out"
        );
        assert!(
            cx.debug_bounds("opt-smooth-trigger").is_some(),
            "CEA2034 menus include Smooth"
        );
        for selector in [
            "opt-trend-toggle",
            "opt-zones-toggle",
            "opt-annotations-toggle",
        ] {
            assert!(
                cx.debug_bounds(selector).is_some(),
                "CEA2034 menus include {selector}"
            );
        }
        let bar_y = cx.debug_bounds("opt-grid-toggle").expect("grid").center().y;
        let display_btn = cx.debug_bounds("phone-display").expect("display button");
        for selector in [
            "opt-trend-toggle",
            "opt-zones-toggle",
            "opt-annotations-toggle",
            "opt-smooth-trigger",
            "phone-display",
            "opt-reset",
        ] {
            let bounds = cx.debug_bounds(selector).expect("menu laid out");
            assert!(
                (bounds.center().y - bar_y).abs() <= gpui::px(1.0),
                "{selector} stays on the bar's single line"
            );
            if selector != "phone-display" && selector != "opt-reset" {
                assert!(
                    bounds.right() <= display_btn.left(),
                    "{selector} fits before the Display button without clipping"
                );
            }
        }
        click(&mut cx, "phone-display");
        assert!(
            cx.debug_bounds("opt-palette-trigger").is_some(),
            "secondary options live inside the desktop Display popover"
        );
        click(&mut cx, "phone-display");
        click(&mut cx, "opt-grid-toggle");
        let (grid, smooth) = window
            .update(&mut cx, |app, _w, _cx| {
                (app.speaker_display().grid, app.speaker_display().smooth)
            })
            .expect("read app");
        assert!(!grid, "Grid toggle turns the grid off");
        click(&mut cx, "opt-grid-toggle");
        let grid = window
            .update(&mut cx, |app, _w, _cx| app.speaker_display().grid)
            .expect("read app");
        assert!(grid, "Grid toggle turns the grid back on");
        click(&mut cx, "opt-trend-toggle");
        click(&mut cx, "opt-zones-toggle");
        click(&mut cx, "opt-annotations-toggle");
        let (trend, zones, annotations) = window
            .update(&mut cx, |app, _w, _cx| {
                (
                    app.speaker_display().trend,
                    app.speaker_display().zones,
                    app.speaker_display().annotations,
                )
            })
            .expect("read app");
        assert!(!trend, "Trend toggle turns trend lines off");
        assert!(!zones, "Zones toggle turns recommended zones off");
        assert!(annotations, "Notes toggle turns annotations on");
        assert_eq!(smooth, crate::types::SmoothOption::None);
        pick(&mut cx, "opt-smooth-trigger", 2); // 1/12 oct
        let smooth = window
            .update(&mut cx, |app, _w, _cx| app.speaker_display().smooth)
            .expect("read app");
        assert_eq!(smooth, crate::types::SmoothOption::Oct12);
        click(&mut cx, "opt-reset");
        let options = window
            .update(&mut cx, |app, _w, _cx| app.speaker_display())
            .expect("read app");
        assert_eq!(options, crate::types::GraphDisplayOptions::default());
    }

    #[test]
    fn cea_overlay_curves_keep_payload_helpers_and_follow_toggles() {
        use crate::types::{
            GenericTrace, GraphDisplayOptions, PlotData, TraceFill, TraceKind,
            apply_display_options,
        };
        use std::collections::HashSet;

        fn helper(name: &str, secondary: bool) -> GenericTrace {
            let mut trace = GenericTrace::new(TraceKind::Scatter, name);
            trace.x = vec![100.0, 12_000.0];
            trace.y = vec![0.0, -10.0];
            trace.secondary_axis = secondary;
            trace
        }
        let mut slope = helper("Listening Window slope", false);
        slope.dash = Some("dash".into());
        let mut zone = helper("recommended LW zone", false);
        zone.x = vec![100.0, 12_000.0, 12_000.0, 100.0, 100.0];
        zone.y = vec![-1.0, -11.0, -9.0, 1.0, -1.0];
        zone.fill = Some(TraceFill::ToSelf);
        zone.opacity = 0.25;
        let mut di_slope = helper("Sound Power DI slope", true);
        di_slope.dash = Some("dash".into());
        let mut di_zone = helper("recommended SPDI zone", true);
        di_zone.x.clone_from(&zone.x);
        di_zone.y.clone_from(&zone.y);
        di_zone.fill = Some(TraceFill::ToSelf);
        di_zone.opacity = 0.25;
        let plot = PlotData {
            traces: vec![helper("On Axis", false), slope, zone, di_slope, di_zone],
            ..Default::default()
        };
        let colors = crate::utils::cea2034_colors();
        let hidden = HashSet::new();
        let curves = crate::app::cea_overlay_curves(&plot, &colors, &hidden);
        let names: Vec<&str> = curves.iter().map(|curve| curve.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "recommended LW zone",
                "recommended SPDI zone",
                "Listening Window slope",
                "Sound Power DI slope"
            ]
        );
        assert!(curves[0].fill.is_some() && curves[0].stroke_width == 0.0);
        assert!(curves[1].use_secondary_axis, "SPDI zone stays on DI axis");
        assert!(curves[2].dash_array.is_some(), "slope keeps payload dash");
        assert_eq!(
            curves[2].color, colors["Listening Window"],
            "slope takes its parent curve colour"
        );

        let hidden_lw: HashSet<String> = ["Listening Window".to_string()].into_iter().collect();
        let curves = crate::app::cea_overlay_curves(&plot, &colors, &hidden_lw);
        assert_eq!(curves.len(), 2, "hidden parent hides its slope and zone");

        let off = apply_display_options(
            &plot,
            &GraphDisplayOptions {
                trend: false,
                zones: false,
                annotations: false,
                ..Default::default()
            },
        );
        assert!(
            crate::app::cea_overlay_curves(&off, &colors, &hidden).is_empty(),
            "Trend/Zones toggles remove every overlay curve"
        );
    }

    #[test]
    fn cea_derived_helpers_work_without_payload_overlays() {
        use std::collections::{HashMap, HashSet};

        let freq: Vec<f64> = (0..100)
            .map(|i| 20.0 * (1000f64).powf(f64::from(i) / 99.0))
            .collect();
        let curves: HashMap<String, crate::api::Curve> = [
            "On Axis",
            "Listening Window",
            "Early Reflections",
            "Sound Power",
            "Early Reflections DI",
            "Sound Power DI",
        ]
        .into_iter()
        .enumerate()
        .map(|(offset, name)| {
            let spl = freq
                .iter()
                .map(|f| 5.0 - f64::from(offset as u32) - 1.5 * (f / 100.0).log10())
                .collect::<Vec<_>>();
            (
                name.to_string(),
                crate::api::Curve {
                    freq: freq.clone().into(),
                    spl: spl.into(),
                },
            )
        })
        .collect();
        let colors = crate::utils::cea2034_colors();
        let hidden = HashSet::new();
        let trends = crate::app::cea_derived_trends(&curves, &colors, &hidden);
        assert_eq!(trends.len(), 5, "every curve except On Axis gets a slope");
        assert!(trends.iter().all(|curve| curve.dash_array.is_some()));
        assert_eq!(
            trends
                .iter()
                .filter(|curve| curve.use_secondary_axis)
                .count(),
            2,
            "DI slopes stay on the secondary axis"
        );
        let zones = crate::app::cea_derived_zones(&curves, &colors, &hidden);
        assert_eq!(zones.len(), 4);
        assert!(zones.iter().all(|curve| curve.fill.is_some()));
        let notes = crate::app::cea_derived_annotations(
            &curves,
            &colors,
            &hidden,
            (-40.0, 10.0),
            (-5.0, 45.0),
        );
        assert_eq!(notes.len(), 6);
        assert!(notes.iter().all(|note| note.text.contains("db/oct sm")));
    }

    #[gpui::test]
    async fn contour_bar_has_no_render_mode_menu(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_window, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.current_section = crate::types::PlotSection::Contour;
            app
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("opt-render-trigger").is_none(),
            "contours always render as a raster: no Render menu"
        );
        pick(&mut cx, "opt-colorscale-trigger", 1); // Viridis
        let colormap = window
            .update(&mut cx, |app, _w, _cx| {
                app.speaker_display().contour_palette
            })
            .expect("read app");
        assert_eq!(colormap, crate::types::Colormap::Viridis);
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} laid out"));
        let center = bounds.center();
        cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }
    /// Opens a toolkit Select and picks an option by keyboard,
    /// stepping from the current selection (negative = up).
    fn pick(cx: &mut VisualTestContext, trigger: &'static str, steps: i32) {
        click(cx, trigger);
        let key = if steps < 0 { "up" } else { "down" };
        for _ in 0..steps.unsigned_abs() {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn linked_speaker_graphs_start_only_the_selected_data_load(cx: &mut TestAppContext) {
        use super::{
            AngularPlot, Catalog, DirectivityPlane, GRAPH_CATALOG, LoadState, LoadedSpeakerPlot,
            Page, SpeakerPlotKind,
        };

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            let mut catalog: serde_json::Value =
                serde_json::from_str(crate::catalog::FIXTURE).unwrap();
            catalog["Other One"]["measurements"]["asr"]["origin"] = "ErinsAudioCorner".into();
            app.catalog = Some(serde_json::from_value::<Catalog>(catalog).unwrap());
            app
        });
        window
            .update(cx, |app, _, cx| {
                app.online_requests = true;
                app.open_website_link(
                    "spinorama://open/speakers/Other%20One/ErinsAudioCorner/asr/On%20Axis.html",
                    cx,
                );
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.generic_load_state, LoadState::Loading);
                assert_eq!(app.data_load_state, LoadState::Idle);
                assert_eq!(
                    app.directivity_load_state,
                    [LoadState::Idle, LoadState::Idle]
                );
                assert_eq!(app.contour_load_state, LoadState::Idle);

                let horizontal = GRAPH_CATALOG
                    .iter()
                    .position(|graph| graph.measurement == "SPL Horizontal")
                    .unwrap();
                app.show_speaker_graph(horizontal, cx);
                assert_eq!(
                    app.directivity_load_state,
                    [LoadState::Loading, LoadState::Idle]
                );
                let globe = GRAPH_CATALOG
                    .iter()
                    .position(|graph| graph.measurement == "SPL Horizontal Globe")
                    .unwrap();
                app.show_speaker_graph(globe, cx);
                assert_eq!(app.generic_load_state, LoadState::Loading);
                assert_eq!(
                    app.directivity_load_state,
                    [LoadState::Loading, LoadState::Idle]
                );
                assert_eq!(app.speaker_plot_tasks.len(), 1);
                app.show_speaker_graph(0, cx);
                assert_eq!(app.data_load_state, LoadState::Loading);
                app.show_speaker_graph(horizontal, cx);
                assert_eq!(app.speaker_plot_tasks.len(), 2);
                assert_eq!(app.contour_load_state, LoadState::Idle);

                app.finish_speaker_plot(
                    SpeakerPlotKind::Directivity(DirectivityPlane::Horizontal),
                    Ok(LoadedSpeakerPlot::Directivity(
                        DirectivityPlane::Horizontal,
                        AngularPlot {
                            curves: vec![crate::api::DirectivityCurve {
                                angle: 0.0,
                                freq: vec![20.0, 20_000.0].into(),
                                spl: vec![80.0, 80.0].into(),
                            }],
                            unmeasured: Vec::new(),
                        },
                    )),
                    cx,
                );
                assert!(app.base_plot_ready());
                assert!(!app.pictures_only());
                app.show_speaker_graph(globe, cx);
                app.generic_load_task = None;
                app.generic_contour = Some(crate::api::ContourPlotData {
                    freq: vec![100.0, 10_000.0],
                    angles: vec![-90.0, 90.0],
                    spl: vec![-12.0, -15.0, -18.0, -24.0],
                    freq_count: 2,
                    angle_count: 2,
                });
                app.generic_load_state = LoadState::Loaded;
                app.load_sphere_directivity(cx);
                assert_eq!(app.speaker_plot_tasks.len(), 3);
                assert_eq!(
                    app.directivity_load_state,
                    [LoadState::Loaded, LoadState::Loading]
                );
                app.finish_speaker_plot(
                    SpeakerPlotKind::Directivity(DirectivityPlane::Vertical),
                    Err("Vertical SPL unavailable".into()),
                    cx,
                );
                assert!(!app.pictures_only());
                assert_eq!(app.generic_load_state, LoadState::Loaded);
                app.reset_measurements();
                app.online_requests = false;
            })
            .unwrap();
    }

    #[gpui::test]
    async fn unavailable_interactive_graph_keeps_the_exact_public_selection(
        cx: &mut TestAppContext,
    ) {
        use super::{Catalog, GRAPH_CATALOG, Page};

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            let catalog: Catalog = serde_json::from_str(crate::analytics::FIXTURE).unwrap();
            let selected = catalog
                .measurements("A Pair")
                .find(|measurement| measurement.version == "alt_eq")
                .unwrap();
            app.catalog = Some(catalog);
            app.show_catalog_variant(selected, None, cx);
            let on_axis = GRAPH_CATALOG
                .iter()
                .position(|graph| graph.measurement == "On Axis")
                .unwrap();
            app.show_speaker_graph(on_axis, cx);
            app.page = Page::Speaker;
            app
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.pictures_only());
                assert_eq!(app.page, Page::Speaker);
                assert_eq!(app.selected_published_plot().unwrap().version, "alt_eq");
                assert_eq!(app.picture_measurement(), "On Axis");
                assert!(app.generic_plot.is_none());
            })
            .unwrap();
        assert!(cx.debug_bounds("picture-title").is_some());
    }

    #[gpui::test]
    async fn restricted_measurement_protects_similar_and_eq_pages_and_blocks_online_fallback(
        cx: &mut TestAppContext,
    ) {
        use super::{Catalog, Page};
        use crate::eq::EqKind;
        use crate::types::LoadState;

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let fixture = r#"{
            "Restricted One": {
                "brand": "Restricted",
                "model": "One",
                "type": "active",
                "default_measurement": "v1",
                "measurements": {
                    "v1": {
                        "origin": "ErinsAudioCorner",
                        "public_api": false
                    }
                }
            },
            "Open Two": {
                "brand": "Open",
                "model": "Two",
                "type": "passive",
                "default_measurement": "v1",
                "measurements": {
                    "v1": {
                        "origin": "ASR",
                        "public_api": true
                    }
                }
            }
        }"#;
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str::<Catalog>(fixture).unwrap());
            app
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        window
            .update(&mut cx, |app, _, _| {
                // Online mode never falls back to published plot pictures.
                app.online_requests = true;
                app.selected_speaker = Some("Open Two".into());
                app.selected_version = Some("v1".into());
                app.generic_load_state = LoadState::Error("API unavailable".into());
                assert!(!app.public_plot_fallback());

                // Restricted speaker triggers capture protection across Speaker, Similar, and EqPreset.
                app.selected_speaker = Some("Restricted One".into());
                app.selected_version = Some("v1".into());
                app.page = Page::Speaker;
                assert!(app.displays_restricted_measurement());

                app.page = Page::Similar;
                app.similar.select_reference("Restricted One".into());
                assert!(app.displays_restricted_measurement());
                app.similar.select_reference("Open Two".into());
                assert!(!app.displays_restricted_measurement());

                app.page = Page::EqPreset;
                app.eq.kind = EqKind::Speaker;
                app.eq.product = Some("Restricted One".into());
                assert!(app.displays_restricted_measurement());
                app.eq.product = Some("Open Two".into());
                assert!(!app.displays_restricted_measurement());

                app.online_requests = false;
            })
            .unwrap();
    }
}
