use crate::analytics::{Filter, Query};
use crate::comparison::Presentation;
use crate::headphones::HeadphoneGraphKind;
#[cfg(test)]
use crate::published_catalog::CatalogFile;
use crate::types::inspection::InspectionSession;
use crate::types::{
    Colormap, ContourScaleLength, ContourScaleThickness, GRAPH_CATALOG, GraphDef,
    GraphDisplayOptions, GraphPalette, GraphRenderer, LegendLabels, LegendPosition,
    PairedArrangement, PlotLineWidth, PlotTextSize, SmoothOption, SplRangeOption,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const VERSION: u32 = 3;

#[cfg(target_family = "wasm")]
const STORAGE_KEY: &str = "spinorama-native-preferences";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SavedComparison {
    pub(crate) link: String,
    pub(crate) options: GraphDisplayOptions,
    #[serde(default)]
    pub(crate) presentation: Presentation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) view: Option<ComparisonView>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct ComparisonView {
    pub(crate) expanded: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) difference_open: bool,
    pub(crate) inspection: InspectionSession,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) hidden: BTreeSet<String>,
    #[serde(default)]
    pub(crate) side_display: [PlotOverrides; 2],
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct SavedStatistics {
    pub(crate) query: Query,
    pub(crate) filter: Filter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) view: Option<crate::app::StatisticsView>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Appearance {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Units {
    #[default]
    Metric,
    Imperial,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(crate) enum PlotFamily {
    Spinorama,
    Frequency,
    AngleSpl,
    Contour,
    Polar,
    Summary,
    Headphone,
}

impl PlotFamily {
    pub(crate) const ALL: [Self; 7] = [
        Self::Spinorama,
        Self::Frequency,
        Self::AngleSpl,
        Self::Contour,
        Self::Polar,
        Self::Summary,
        Self::Headphone,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Spinorama => "Spinorama (CEA2034)",
            Self::Frequency => "Frequency charts",
            Self::AngleSpl => "Off-axis SPL",
            Self::Contour => "Contours, surfaces and globes",
            Self::Polar => "Polar and radar",
            Self::Summary => "Statistics and bar charts",
            Self::Headphone => "Headphone response",
        }
    }

    pub(crate) fn for_graph(graph: &GraphDef) -> Self {
        match graph.renderer {
            GraphRenderer::Cea2034 => Self::Spinorama,
            GraphRenderer::Directivity => Self::AngleSpl,
            GraphRenderer::Contour | GraphRenderer::Surface3d | GraphRenderer::Sphere => {
                Self::Contour
            }
            GraphRenderer::PolarChart => Self::Polar,
            GraphRenderer::BarChart => Self::Summary,
            GraphRenderer::FrequencyChart | GraphRenderer::Subplot => match graph.measurement {
                "CEA2034 Normalized" => Self::Spinorama,
                "Frequency Response" | "Frequency Response Compensated" | "Target Deviation" => {
                    Self::Headphone
                }
                _ => Self::Frequency,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) struct PlotOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trend: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zones: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    annotations: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legend: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legend_position: Option<LegendPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legend_labels: Option<LegendLabels>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paired_arrangement: Option<PairedArrangement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colorbar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contour_scale_length: Option<ContourScaleLength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contour_scale_thickness: Option<ContourScaleThickness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phase: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phase_wrap: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phase_remove_delay: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group_delay: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    markers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    smooth: Option<SmoothOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spl_range: Option<SplRangeOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    palette: Option<GraphPalette>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_size: Option<PlotTextSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line_width: Option<PlotLineWidth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contour_palette: Option<Colormap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contour_bands: Option<bool>,
}

impl PlotOverrides {
    pub(crate) fn keep_explicit_layers(mut self, before: Self, edit: Self) -> Self {
        self.trend = edit.trend.or(before.trend);
        self.zones = edit.zones.or(before.zones);
        self.annotations = edit.annotations.or(before.annotations);
        self
    }

    pub(crate) fn between(base: GraphDisplayOptions, view: GraphDisplayOptions) -> Self {
        Self {
            trend: (view.trend != base.trend).then_some(view.trend),
            zones: (view.zones != base.zones).then_some(view.zones),
            annotations: (view.annotations != base.annotations).then_some(view.annotations),
            grid: (view.grid != base.grid).then_some(view.grid),
            legend: (view.legend != base.legend).then_some(view.legend),
            legend_position: (view.legend_position != base.legend_position)
                .then_some(view.legend_position),
            legend_labels: (view.legend_labels != base.legend_labels).then_some(view.legend_labels),
            paired_arrangement: (view.paired_arrangement != base.paired_arrangement)
                .then_some(view.paired_arrangement),
            colorbar: (view.colorbar != base.colorbar).then_some(view.colorbar),
            contour_scale_length: (view.contour_scale_length != base.contour_scale_length)
                .then_some(view.contour_scale_length),
            contour_scale_thickness: (view.contour_scale_thickness != base.contour_scale_thickness)
                .then_some(view.contour_scale_thickness),
            phase: (view.phase != base.phase).then_some(view.phase),
            phase_wrap: (view.phase_wrap != base.phase_wrap).then_some(view.phase_wrap),
            phase_remove_delay: (view.phase_remove_delay != base.phase_remove_delay)
                .then_some(view.phase_remove_delay),
            group_delay: (view.group_delay != base.group_delay).then_some(view.group_delay),
            markers: (view.markers != base.markers).then_some(view.markers),
            smooth: (view.smooth != base.smooth).then_some(view.smooth),
            spl_range: (view.spl_range != base.spl_range).then_some(view.spl_range),
            palette: (view.palette != base.palette).then_some(view.palette),
            text_size: (view.text_size != base.text_size).then_some(view.text_size),
            line_width: (view.line_width != base.line_width).then_some(view.line_width),
            contour_palette: (view.contour_palette != base.contour_palette)
                .then_some(view.contour_palette),
            contour_bands: (view.contour_bands != base.contour_bands).then_some(view.contour_bands),
        }
    }

    pub(crate) fn is_empty(self) -> bool {
        self == Self::default()
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            trend: self.trend.or(other.trend),
            zones: self.zones.or(other.zones),
            annotations: self.annotations.or(other.annotations),
            grid: self.grid.or(other.grid),
            legend: self.legend.or(other.legend),
            legend_position: self.legend_position.or(other.legend_position),
            legend_labels: self.legend_labels.or(other.legend_labels),
            paired_arrangement: self.paired_arrangement.or(other.paired_arrangement),
            colorbar: self.colorbar.or(other.colorbar),
            contour_scale_length: self.contour_scale_length.or(other.contour_scale_length),
            contour_scale_thickness: self
                .contour_scale_thickness
                .or(other.contour_scale_thickness),
            phase: self.phase.or(other.phase),
            phase_wrap: self.phase_wrap.or(other.phase_wrap),
            phase_remove_delay: self.phase_remove_delay.or(other.phase_remove_delay),
            group_delay: self.group_delay.or(other.group_delay),
            markers: self.markers.or(other.markers),
            smooth: self.smooth.or(other.smooth),
            spl_range: self.spl_range.or(other.spl_range),
            palette: self.palette.or(other.palette),
            text_size: self.text_size.or(other.text_size),
            line_width: self.line_width.or(other.line_width),
            contour_palette: self.contour_palette.or(other.contour_palette),
            contour_bands: self.contour_bands.or(other.contour_bands),
        }
    }

    pub(crate) fn clear_matching(&mut self, changed: Self) {
        if changed.trend.is_some() {
            self.trend = None;
        }
        if changed.zones.is_some() {
            self.zones = None;
        }
        if changed.annotations.is_some() {
            self.annotations = None;
        }
        if changed.grid.is_some() {
            self.grid = None;
        }
        if changed.legend.is_some() {
            self.legend = None;
        }
        if changed.legend_position.is_some() {
            self.legend_position = None;
        }
        if changed.legend_labels.is_some() {
            self.legend_labels = None;
        }
        if changed.paired_arrangement.is_some() {
            self.paired_arrangement = None;
        }
        if changed.colorbar.is_some() {
            self.colorbar = None;
        }
        if changed.contour_scale_length.is_some() {
            self.contour_scale_length = None;
        }
        if changed.contour_scale_thickness.is_some() {
            self.contour_scale_thickness = None;
        }
        if changed.phase.is_some() {
            self.phase = None;
        }
        if changed.phase_wrap.is_some() {
            self.phase_wrap = None;
        }
        if changed.phase_remove_delay.is_some() {
            self.phase_remove_delay = None;
        }
        if changed.group_delay.is_some() {
            self.group_delay = None;
        }
        if changed.markers.is_some() {
            self.markers = None;
        }
        if changed.smooth.is_some() {
            self.smooth = None;
        }
        if changed.spl_range.is_some() {
            self.spl_range = None;
        }
        if changed.palette.is_some() {
            self.palette = None;
        }
        if changed.text_size.is_some() {
            self.text_size = None;
        }
        if changed.line_width.is_some() {
            self.line_width = None;
        }
        if changed.contour_palette.is_some() {
            self.contour_palette = None;
        }
        if changed.contour_bands.is_some() {
            self.contour_bands = None;
        }
    }

    pub(crate) fn apply(self, base: GraphDisplayOptions) -> GraphDisplayOptions {
        GraphDisplayOptions {
            trend: self.trend.unwrap_or(base.trend),
            zones: self.zones.unwrap_or(base.zones),
            annotations: self.annotations.unwrap_or(base.annotations),
            grid: self.grid.unwrap_or(base.grid),
            legend: self.legend.unwrap_or(base.legend),
            legend_position: self.legend_position.unwrap_or(base.legend_position),
            legend_labels: self.legend_labels.unwrap_or(base.legend_labels),
            paired_arrangement: self.paired_arrangement.unwrap_or(base.paired_arrangement),
            colorbar: self.colorbar.unwrap_or(base.colorbar),
            contour_scale_length: self
                .contour_scale_length
                .unwrap_or(base.contour_scale_length),
            contour_scale_thickness: self
                .contour_scale_thickness
                .unwrap_or(base.contour_scale_thickness),
            phase: self.phase.unwrap_or(base.phase),
            phase_wrap: self.phase_wrap.unwrap_or(base.phase_wrap),
            phase_remove_delay: self.phase_remove_delay.unwrap_or(base.phase_remove_delay),
            group_delay: self.group_delay.unwrap_or(base.group_delay),
            markers: self.markers.unwrap_or(base.markers),
            smooth: self.smooth.unwrap_or(base.smooth),
            spl_range: self.spl_range.unwrap_or(base.spl_range),
            palette: self.palette.unwrap_or(base.palette),
            text_size: self.text_size.unwrap_or(base.text_size),
            line_width: self.line_width.unwrap_or(base.line_width),
            contour_palette: self.contour_palette.unwrap_or(base.contour_palette),
            contour_bands: self.contour_bands.unwrap_or(base.contour_bands),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct GraphPin {
    measurement: String,
    renderer: GraphRenderer,
}

impl GraphPin {
    pub(crate) fn new(graph: &GraphDef) -> Self {
        Self {
            measurement: graph.measurement.to_owned(),
            renderer: graph.renderer,
        }
    }

    pub(crate) fn index(&self) -> Option<usize> {
        GRAPH_CATALOG.iter().position(|graph| {
            self.measurement == graph.measurement && self.renderer == graph.renderer
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GalleryColumns {
    #[default]
    One,
    Two,
    Four,
}

impl GalleryColumns {
    pub(crate) const ALL: [Self; 3] = [Self::One, Self::Two, Self::Four];

    pub(crate) fn count(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum PlotPreset {
    Complete {
        graph_options: GraphDisplayOptions,
        plot_families: BTreeMap<PlotFamily, PlotOverrides>,
    },
    // Earlier versions saved only the shared defaults for a named preset.
    Shared(GraphDisplayOptions),
}

impl PlotPreset {
    pub(crate) fn matches(
        &self,
        options: GraphDisplayOptions,
        families: &BTreeMap<PlotFamily, PlotOverrides>,
    ) -> bool {
        match self {
            Self::Complete {
                graph_options,
                plot_families,
            } => *graph_options == options && plot_families == families,
            Self::Shared(graph_options) => *graph_options == options,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Preferences {
    version: u32,
    #[serde(default)]
    pub(crate) comparisons: BTreeMap<String, SavedComparison>,
    #[serde(default)]
    pub(crate) statistics_queries: BTreeMap<String, SavedStatistics>,
    #[serde(default)]
    pub(crate) graph_options: Option<GraphDisplayOptions>,
    #[serde(default)]
    pub(crate) appearance: Option<Appearance>,
    #[serde(default)]
    pub(crate) plot_presets: BTreeMap<String, PlotPreset>,
    #[serde(default)]
    pub(crate) plot_families: BTreeMap<PlotFamily, PlotOverrides>,
    #[serde(default)]
    pub(crate) pinned_graphs: Vec<GraphPin>,
    #[serde(default)]
    pub(crate) pinned_headphone_graphs: Vec<HeadphoneGraphKind>,
    #[serde(default)]
    pub(crate) gallery_columns: GalleryColumns,
    #[serde(default)]
    pub(crate) units: Units,
    /// Toolkit theme variant name; `None` follows `appearance`.
    #[serde(default)]
    pub(crate) theme: Option<String>,
    /// ISO language code for the shell strings.
    #[serde(default)]
    pub(crate) language: Option<String>,
    /// EQ presets generated on this device.
    #[serde(default)]
    pub(crate) generated_eq: Vec<GeneratedEq>,
    #[serde(default)]
    pub(crate) saved_eq: Vec<SavedEq>,
    /// Frequency-response curves imported from user files.
    #[serde(default)]
    pub(crate) imported_measurements: Vec<ImportedMeasurement>,
    /// Brands included in the offline pack.
    #[serde(default)]
    pub(crate) followed_brands: Vec<String>,
    /// Speaker names present at the last pack sync (delta baseline).
    #[serde(default)]
    pub(crate) seen_speakers: Vec<String>,
    /// Owned / wishlisted products with the price when added.
    #[serde(default)]
    pub(crate) collection: Vec<CollectionEntry>,
    /// Native software update check preferences (`simple-update`).
    #[serde(default)]
    pub(crate) updates: UpdatePreferences,
}

fn default_true() -> bool {
    true
}

fn default_update_manifest_url() -> String {
    "https://www.spinorama.org/updates.json".to_string()
}

fn default_update_source() -> String {
    "manifest".to_string()
}

/// Persisted user preferences for `simple-update`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct UpdatePreferences {
    #[serde(default = "default_true")]
    pub(crate) auto_check: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) skipped_version: Option<String>,
    #[serde(default = "default_update_manifest_url")]
    pub(crate) manifest_url: String,
    #[serde(default = "default_update_source")]
    pub(crate) source: String,
}

impl Default for UpdatePreferences {
    fn default() -> Self {
        Self {
            auto_check: true,
            skipped_version: None,
            manifest_url: default_update_manifest_url(),
            source: default_update_source(),
        }
    }
}

/// One imported user measurement, downsampled for storage.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct ImportedMeasurement {
    pub(crate) name: String,
    pub(crate) points: Vec<(f64, f64)>,
}

/// One collected product (owned or wishlisted).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct CollectionEntry {
    pub(crate) kind: String,
    pub(crate) name: String,
    pub(crate) owned: bool,
    pub(crate) price_at_add: Option<f64>,
}

/// One locally generated EQ preset, merged into the library at load.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct GeneratedEq {
    pub(crate) kind: String,
    pub(crate) product: String,
    pub(crate) key: String,
    pub(crate) preset: crate::eq::Preset,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) generation: Option<EqGeneration>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct EqGeneration {
    pub(crate) source: String,
    pub(crate) objective: String,
    pub(crate) target: Option<String>,
    pub(crate) algorithm: String,
    pub(crate) metric: String,
    pub(crate) before: f64,
    pub(crate) after: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) response: Option<EqGenerationResponse>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct EqGenerationResponse {
    pub(crate) frequencies: Vec<f64>,
    pub(crate) reference: Vec<f64>,
    pub(crate) corrected: Vec<f64>,
    pub(crate) target: Option<Vec<f64>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct SavedEq {
    pub(crate) kind: crate::eq::EqKind,
    pub(crate) product: String,
    pub(crate) key: String,
    pub(crate) label: String,
}

impl Preferences {
    pub(crate) fn apply_plot_preset(&mut self, name: &str) -> Result<(), String> {
        let preset = self
            .plot_presets
            .get(name)
            .ok_or_else(|| format!("The plot preset {name} is no longer available."))?;
        match preset {
            PlotPreset::Complete {
                graph_options,
                plot_families,
            } => {
                self.graph_options = Some(*graph_options);
                self.plot_families.clone_from(plot_families);
            }
            PlotPreset::Shared(options) => self.graph_options = Some(*options),
        }
        Ok(())
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: VERSION,
            comparisons: BTreeMap::new(),
            statistics_queries: BTreeMap::new(),
            graph_options: None,
            appearance: None,
            plot_presets: BTreeMap::new(),
            plot_families: BTreeMap::new(),
            pinned_graphs: Vec::new(),
            pinned_headphone_graphs: Vec::new(),
            gallery_columns: GalleryColumns::default(),
            units: Units::Metric,
            theme: None,
            language: None,
            generated_eq: Vec::new(),
            saved_eq: Vec::new(),
            imported_measurements: Vec::new(),
            followed_brands: Vec::new(),
            seen_speakers: Vec::new(),
            collection: Vec::new(),
            updates: UpdatePreferences::default(),
        }
    }
}

enum Storage {
    #[cfg(not(target_family = "wasm"))]
    File(std::path::PathBuf),
    #[cfg(not(target_family = "wasm"))]
    Unavailable,
    #[cfg(target_family = "wasm")]
    Browser,
    Temporary,
}

pub(crate) struct LocalState {
    storage: Storage,
    preferences: Preferences,
    pub(crate) load_error: Option<String>,
}

impl LocalState {
    pub(crate) fn temporary() -> Self {
        Self::read(Storage::Temporary)
    }

    pub(crate) fn open(directory: Option<&Path>) -> Self {
        #[cfg(not(target_family = "wasm"))]
        let storage = directory
            .map(Path::to_path_buf)
            .or_else(app_directory)
            .map_or(Storage::Unavailable, |path| {
                Storage::File(path.join("preferences.json"))
            });
        #[cfg(target_family = "wasm")]
        let storage = {
            let _ = directory;
            Storage::Browser
        };
        Self::read(storage)
    }

    fn read(storage: Storage) -> Self {
        let (preferences, load_error) = match storage.read() {
            Ok(data) => (data.unwrap_or_default(), None),
            Err(error) => (Preferences::default(), Some(error)),
        };
        Self {
            storage,
            preferences,
            load_error,
        }
    }

    pub(crate) fn values(&self) -> &Preferences {
        &self.preferences
    }

    pub(crate) fn catalog_directory(&self) -> Option<std::path::PathBuf> {
        #[cfg(not(target_family = "wasm"))]
        if let Storage::File(path) = &self.storage {
            let directory = path.parent()?;
            if let Some(site) = crate::api::dev_site() {
                use sha2::{Digest, Sha256};
                let base = crate::api::api_base().ok()?;
                // Keep existing /v1 caches. Other API paths can host distinct catalogues on the same site.
                let scope = if base.strip_prefix(site) == Some("v1") {
                    site
                } else {
                    base
                };
                let key = format!("{:x}", Sha256::digest(scope));
                return Some(directory.join("dev-catalogs").join(key));
            }
            return Some(directory.to_path_buf());
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn catalog_cache_path(&self, file: CatalogFile) -> Option<std::path::PathBuf> {
        Some(self.catalog_directory()?.join(file.cache_name()))
    }

    pub(crate) fn public_asset_directory(&self) -> Option<std::path::PathBuf> {
        #[cfg(not(target_family = "wasm"))]
        if let Storage::File(path) = &self.storage {
            return Some(path.with_file_name("public-assets-v1"));
        }
        None
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn eq_job_path(&self) -> Option<std::path::PathBuf> {
        match &self.storage {
            Storage::File(path) => Some(path.with_file_name("eq-generation-v1")),
            _ => None,
        }
    }

    pub(crate) fn update(
        &mut self,
        update: impl FnOnce(&mut Preferences) -> Result<(), String>,
    ) -> Result<(), String> {
        // Reload under the lock so multiple app windows or processes can add entries.
        #[cfg(not(target_family = "wasm"))]
        let _lock = self.storage.lock()?;
        let mut next = self
            .storage
            .read()?
            .unwrap_or_else(|| self.preferences.clone());
        update(&mut next)?;
        self.storage.write(&next)?;
        self.preferences = next;
        self.load_error = None;
        Ok(())
    }

    /// Update preferences, allowing recovery when the file on disk is corrupt JSON
    /// (by backing it up to `.corrupt.bak` before writing) while still refusing to
    /// overwrite a valid preferences file from a newer app version.
    pub(crate) fn update_or_recover_corrupt(
        &mut self,
        update: impl FnOnce(&mut Preferences) -> Result<(), String>,
    ) -> Result<(), String> {
        #[cfg(not(target_family = "wasm"))]
        let _lock = self.storage.lock()?;
        let mut next = match self.storage.read() {
            Ok(Some(existing)) => existing,
            Ok(None) => self.preferences.clone(),
            Err(error) if error.starts_with("This app cannot read preferences version ") => {
                return Err(error);
            }
            Err(_) => {
                #[cfg(not(target_family = "wasm"))]
                if let Storage::File(path) = &self.storage {
                    let backup = path.with_extension("corrupt.bak");
                    let _ = std::fs::copy(path, backup);
                }
                self.preferences.clone()
            }
        };
        update(&mut next)?;
        self.storage.write(&next)?;
        self.preferences = next;
        self.load_error = None;
        Ok(())
    }
}

impl Storage {
    fn read(&self) -> Result<Option<Preferences>, String> {
        let content = match self {
            #[cfg(not(target_family = "wasm"))]
            Self::File(path) => match std::fs::read_to_string(path) {
                Ok(text) => Some(text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.to_string()),
            },
            #[cfg(not(target_family = "wasm"))]
            Self::Unavailable => return Err("The app settings directory is unavailable.".into()),
            #[cfg(target_family = "wasm")]
            Self::Browser => browser_storage()?
                .get_item(STORAGE_KEY)
                .map_err(browser_error)?,
            Self::Temporary => None,
        };
        content
            .map(|text| {
                let mut data: Preferences =
                    serde_json::from_str(&text).map_err(|error| error.to_string())?;
                if !(1..=VERSION).contains(&data.version) {
                    return Err(format!(
                        "This app cannot read preferences version {}.",
                        data.version
                    ));
                }
                data.version = VERSION;
                Ok(data)
            })
            .transpose()
    }

    fn write(&self, preferences: &Preferences) -> Result<(), String> {
        let content = serde_json::to_string(preferences).map_err(|error| error.to_string())?;
        match self {
            #[cfg(not(target_family = "wasm"))]
            Self::File(path) => {
                replace_file(path, content.as_bytes()).map_err(|error| error.to_string())
            }
            #[cfg(not(target_family = "wasm"))]
            Self::Unavailable => Err("The app settings directory is unavailable.".into()),
            #[cfg(target_family = "wasm")]
            Self::Browser => browser_storage()?
                .set_item(STORAGE_KEY, &content)
                .map_err(browser_error),
            Self::Temporary => Ok(()),
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn lock(&self) -> Result<Option<std::fs::File>, String> {
        let Self::File(path) = self else {
            return Ok(None);
        };
        let parent = path.parent().ok_or("Missing settings directory.")?;
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))
            .map_err(|error| error.to_string())?;
        // A failed lock leaves existing preferences intact.
        lock.try_lock().map_err(|error| error.to_string())?;
        Ok(Some(lock))
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn replace_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Missing app data directory"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(contents)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
fn app_directory() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if cfg!(target_os = "android") {
        // The activity supplies the private app-data directory.
        None
    } else if cfg!(target_os = "windows") {
        absolute("LOCALAPPDATA").map(|path| path.join("Spinorama"))
    } else if cfg!(target_vendor = "apple") {
        absolute("HOME").map(|path| path.join("Library/Application Support/Spinorama"))
    } else {
        absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|path| path.join(".config")))
            .map(|path| path.join("spinorama"))
    }
}

#[cfg(target_family = "wasm")]
fn browser_storage() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .ok_or("The browser window is unavailable.")?
        .local_storage()
        .map_err(browser_error)?
        .ok_or_else(|| "The browser has disabled local storage.".into())
}

#[cfg(target_family = "wasm")]
fn browser_error(error: wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "The browser could not access local storage.".into())
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn independent_writers_preserve_saved_views_and_prefs_across_restarts() {
        let directory = tempfile::tempdir().unwrap();
        let mut compare = LocalState::open(Some(directory.path()));
        let mut settings = LocalState::open(Some(directory.path()));
        let graph_options = GraphDisplayOptions {
            text_size: PlotTextSize::Large,
            legend_position: LegendPosition::Right,
            ..GraphDisplayOptions::default()
        };
        let saved = SavedComparison {
            link: "https://www.spinorama.org/compare.html?speaker0=KEF%20R3&version0=asr_eq".into(),
            options: graph_options,
            presentation: Presentation::Paired,
            view: None,
        };
        let preset = PlotPreset::Complete {
            graph_options,
            plot_families: BTreeMap::from([(
                PlotFamily::Contour,
                PlotOverrides {
                    contour_bands: Some(true),
                    ..PlotOverrides::default()
                },
            )]),
        };
        compare
            .update(|preferences| {
                preferences
                    .comparisons
                    .insert("Desktop system".into(), saved.clone());
                Ok(())
            })
            .unwrap();
        settings
            .update(|preferences| {
                preferences.appearance = Some(Appearance::Light);
                preferences.graph_options = Some(graph_options);
                preferences
                    .plot_presets
                    .insert("Readable".into(), preset.clone());
                Ok(())
            })
            .unwrap();
        let reopened = LocalState::open(Some(directory.path()));
        assert_eq!(reopened.values().comparisons["Desktop system"], saved);
        assert_eq!(reopened.values().appearance, Some(Appearance::Light));
        assert_eq!(reopened.values().plot_presets["Readable"], preset);
        assert_eq!(reopened.values().graph_options, Some(graph_options));
    }

    #[test]
    fn an_older_app_preserves_newer_preferences() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("preferences.json");
        let contents = format!(r#"{{"version":{},"new_field":true}}"#, VERSION + 1);
        std::fs::write(&path, &contents).unwrap();
        let mut store = LocalState::open(Some(directory.path()));
        assert!(store.load_error.is_some());
        assert!(
            store
                .update(|preferences| {
                    preferences.appearance = Some(Appearance::Dark);
                    Ok(())
                })
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
    }

    #[test]
    fn version_one_presets_keep_their_settings_and_gain_new_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("preferences.json");
        std::fs::write(
            &path,
            r#"{
            "version": 1,
            "appearance": "Light",
            "graph_options": {
                "trend": true, "zones": true, "annotations": true, "grid": false,
                "legend": true, "colorbar": true, "phase": true, "markers": false,
                "smooth": "Oct6", "spl_range": "Auto", "palette": "Default",
                "text_size": "Large"
            }
        }"#,
        )
        .unwrap();
        let mut app = LocalState::open(Some(directory.path()));
        let options = app.values().graph_options.unwrap();
        assert!(!options.grid);
        assert!(options.phase_wrap && options.phase_remove_delay);
        assert_eq!(options.smooth, SmoothOption::Oct6);
        assert_eq!(options.text_size, PlotTextSize::Large);
        assert_eq!(options.line_width, PlotLineWidth::Standard);
        assert!(app.values().plot_families.is_empty());
        app.update(|preferences| {
            preferences.units = Units::Imperial;
            Ok(())
        })
        .unwrap();
        let data: Preferences =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(data.version, VERSION);
        assert_eq!(data.graph_options, Some(options));
        assert_eq!(data.units, Units::Imperial);
    }

    #[test]
    fn version_two_named_presets_still_apply_shared_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("preferences.json");
        let saved = GraphDisplayOptions {
            text_size: PlotTextSize::Large,
            ..GraphDisplayOptions::default()
        };
        let mut old = serde_json::json!({
            "version": 2,
            "plot_families": { "Contour": { "contour_bands": true } },
            "plot_presets": { "Readable": saved },
        });
        old["plot_presets"]["Readable"]
            .as_object_mut()
            .unwrap()
            .remove("paired_arrangement");
        std::fs::write(&path, old.to_string()).unwrap();
        let mut state = LocalState::open(Some(directory.path()));
        state
            .update(|preferences| preferences.apply_plot_preset("Readable"))
            .unwrap();

        let reopened = LocalState::open(Some(directory.path()));
        let prefs = reopened.values();
        assert_eq!(prefs.version, VERSION);
        assert_eq!(prefs.graph_options, Some(saved));
        assert!(
            prefs.plot_families[&PlotFamily::Contour]
                .apply(saved)
                .contour_bands
        );
    }
}
