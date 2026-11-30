use serde::{Deserialize, Serialize};

/// Contour rendering mode
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContourRenderMode {
    #[default]
    Isoline,
    Surface,
    Heatmap,
}

impl ContourRenderMode {
    /// Every mode, in menu order.
    pub const ALL: [Self; 3] = [Self::Isoline, Self::Surface, Self::Heatmap];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Isoline => "Isoline",
            Self::Surface => "Surface",
            Self::Heatmap => "Heatmap",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::Isoline => Self::Surface,
            Self::Surface => Self::Heatmap,
            Self::Heatmap => Self::Isoline,
        }
    }
}

/// Colormap selection for contour plots
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Colormap {
    /// Python spinorama `CONTOUR_COLORSCALE` (blue to red, 11 stops).
    #[default]
    Spinorama,
    Viridis,
    Plasma,
    Magma,
    Inferno,
    Heat,
    Coolwarm,
}

impl Colormap {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Spinorama => "Spinorama",
            Self::Viridis => "Viridis",
            Self::Plasma => "Plasma",
            Self::Magma => "Magma",
            Self::Inferno => "Inferno",
            Self::Heat => "Heat",
            Self::Coolwarm => "Coolwarm",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::Spinorama => Self::Viridis,
            Self::Viridis => Self::Plasma,
            Self::Plasma => Self::Magma,
            Self::Magma => Self::Inferno,
            Self::Inferno => Self::Heat,
            Self::Heat => Self::Coolwarm,
            Self::Coolwarm => Self::Spinorama,
        }
    }

    pub(crate) fn surface_colormap(self) -> d3rs::gpu3d::Colormap {
        use d3rs::gpu3d::Colormap as SurfaceColormap;
        match self {
            Self::Spinorama => SurfaceColormap::Spinorama,
            Self::Viridis => SurfaceColormap::Viridis,
            Self::Plasma => SurfaceColormap::Plasma,
            Self::Magma => SurfaceColormap::Magma,
            Self::Inferno => SurfaceColormap::Inferno,
            Self::Heat => SurfaceColormap::Heat,
            Self::Coolwarm => SurfaceColormap::CoolWarm,
        }
    }

    pub fn color_scale(
        &self,
    ) -> impl Fn(f64) -> d3rs::color::D3Color + Send + Sync + Clone + 'static {
        let palette = self.surface_colormap();
        move |t: f64| {
            let (r, g, b) = palette.color_at(t as f32);
            d3rs::color::D3Color { r, g, b, a: 1.0 }
        }
    }
}

/// Chart identifiers for tracking brush interactions
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ChartId {
    FreqSpl,
    SplContour,
    DirectivityContour,
}

/// View sections
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlotSection {
    #[default]
    CEA2034,
    HorizontalSPL,
    VerticalSPL,
    Contour,
    PolarDirectivity,
    Surface3D,
    SurfaceSphere,
    PolarContour,
    /// Generic frequency chart for any catalog graph (see `graph.rs`).
    FrequencyChart,
    /// Generic polar chart (radar / spider) from scatterpolar traces.
    PolarChart,
    /// Grouped categorical bar chart (histograms, `filters_eq`).
    BarChart,
}

impl PlotSection {
    pub fn all() -> Vec<Self> {
        vec![
            Self::CEA2034,
            Self::HorizontalSPL,
            Self::VerticalSPL,
            Self::Contour,
            Self::PolarDirectivity,
            Self::Surface3D,
            Self::SurfaceSphere,
            Self::PolarContour,
            Self::FrequencyChart,
            Self::PolarChart,
            Self::BarChart,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::CEA2034 => "CEA2034 (Spinorama)",
            Self::HorizontalSPL => "Horizontal SPL",
            Self::VerticalSPL => "Vertical SPL",
            Self::Contour => "Contour Plot",
            Self::PolarDirectivity => "Polar Directivity",
            Self::Surface3D => "3D Surface",
            Self::SurfaceSphere => "Sphere Plot",
            Self::PolarContour => "Polar Contour",
            Self::FrequencyChart => "All Graphs (Frequency)",
            Self::PolarChart => "All Graphs (Polar)",
            Self::BarChart => "All Graphs (Bars)",
        }
    }
}

/// Directivity plane selection for polar plots
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DirectivityPlane {
    #[default]
    Horizontal,
    Vertical,
}

#[allow(dead_code)]
impl DirectivityPlane {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Horizontal => 0,
            Self::Vertical => 1,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

/// Loading state for async data
#[derive(Debug, Clone, PartialEq)]
pub enum LoadState {
    Idle,
    Loading,
    Loaded,
    Error(String),
}
