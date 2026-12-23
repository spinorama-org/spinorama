use crate::api::{ContourPlotData, contour_plot_data, parse_plot};
use crate::catalog::{Catalog, MeasurementRef, SITE};
use crate::public_assets::{PlotImage, PublicAssets};
use crate::render::frequency_domains;
use crate::types::graph_options::{is_trend_trace, is_zone_trace};
use crate::types::{
    Annotation, AxisLayout, Colormap, GenericTrace, GraphDef, GraphDisplayOptions, GraphPalette,
    GraphRenderer, LegendLabels, PlotData, PlotLayout, PlotTextSize, SplRangeOption, TraceKind,
    TraceMode, apply_display_options, graph_for_name,
};
use d3rs::color::D3Color;
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;

// Matches the Compare and Similar graph pickers on the website.
pub(crate) const GRAPHS: &[&str] = &[
    "CEA2034",
    "CEA2034 Normalized",
    "On Axis",
    "Estimated In-Room Response",
    "Estimated In-Room Response Normalized",
    "Early Reflections",
    "Horizontal Reflections",
    "Vertical Reflections",
    "Horizontal Directivity",
    "Vertical Directivity",
    "SPL Horizontal",
    "SPL Horizontal Normalized",
    "SPL Vertical",
    "SPL Vertical Normalized",
    "SPL Horizontal Contour",
    "SPL Horizontal Contour Normalized",
    "SPL Vertical Contour",
    "SPL Vertical Contour Normalized",
    "SPL Horizontal Contour 3D",
    "SPL Horizontal Contour Normalized 3D",
    "SPL Vertical Contour 3D",
    "SPL Vertical Contour Normalized 3D",
    "SPL Horizontal Globe",
    "SPL Horizontal Globe Normalized",
    "SPL Vertical Globe",
    "SPL Vertical Globe Normalized",
    "SPL Horizontal Radar",
    "SPL Vertical Radar",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GraphGroup {
    Response,
    Directivity,
    ContourPolar,
}

impl GraphGroup {
    pub(crate) const ALL: [Self; 3] = [Self::Response, Self::Directivity, Self::ContourPolar];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Response => "Response",
            Self::Directivity => "Directivity",
            Self::ContourPolar => "Contour & Polar",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GraphEntry {
    pub(crate) group: GraphGroup,
    pub(crate) label: &'static str,
    pub(crate) short_label: &'static str,
    pub(crate) base: &'static str,
    pub(crate) normalized: Option<&'static str>,
}

impl GraphEntry {
    pub(crate) fn matches(self, graph: &str) -> bool {
        self.base == graph || self.normalized == Some(graph)
    }

    pub(crate) fn resolve(self, normalized: bool) -> &'static str {
        if normalized {
            self.normalized.unwrap_or(self.base)
        } else {
            self.base
        }
    }
}

pub(crate) const GRAPH_ENTRIES: &[GraphEntry] = &[
    GraphEntry {
        group: GraphGroup::Response,
        label: "CEA2034",
        short_label: "CEA2034",
        base: "CEA2034",
        normalized: Some("CEA2034 Normalized"),
    },
    GraphEntry {
        group: GraphGroup::Response,
        label: "On Axis",
        short_label: "On Axis",
        base: "On Axis",
        normalized: None,
    },
    GraphEntry {
        group: GraphGroup::Response,
        label: "Est. In-Room",
        short_label: "EIR",
        base: "Estimated In-Room Response",
        normalized: Some("Estimated In-Room Response Normalized"),
    },
    GraphEntry {
        group: GraphGroup::Response,
        label: "Early Reflections",
        short_label: "Early Refl.",
        base: "Early Reflections",
        normalized: None,
    },
    GraphEntry {
        group: GraphGroup::Response,
        label: "Horiz. Reflections",
        short_label: "H. Refl.",
        base: "Horizontal Reflections",
        normalized: None,
    },
    GraphEntry {
        group: GraphGroup::Response,
        label: "Vert. Reflections",
        short_label: "V. Refl.",
        base: "Vertical Reflections",
        normalized: None,
    },
    GraphEntry {
        group: GraphGroup::Directivity,
        label: "Horiz. Directivity",
        short_label: "H. Dir.",
        base: "Horizontal Directivity",
        normalized: None,
    },
    GraphEntry {
        group: GraphGroup::Directivity,
        label: "Vert. Directivity",
        short_label: "V. Dir.",
        base: "Vertical Directivity",
        normalized: None,
    },
    GraphEntry {
        group: GraphGroup::Directivity,
        label: "SPL Horizontal",
        short_label: "SPL H",
        base: "SPL Horizontal",
        normalized: Some("SPL Horizontal Normalized"),
    },
    GraphEntry {
        group: GraphGroup::Directivity,
        label: "SPL Vertical",
        short_label: "SPL V",
        base: "SPL Vertical",
        normalized: Some("SPL Vertical Normalized"),
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Horiz. Contour",
        short_label: "H. Contour",
        base: "SPL Horizontal Contour",
        normalized: Some("SPL Horizontal Contour Normalized"),
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Vert. Contour",
        short_label: "V. Contour",
        base: "SPL Vertical Contour",
        normalized: Some("SPL Vertical Contour Normalized"),
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Horiz. Contour 3D",
        short_label: "H. 3D",
        base: "SPL Horizontal Contour 3D",
        normalized: Some("SPL Horizontal Contour Normalized 3D"),
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Vert. Contour 3D",
        short_label: "V. 3D",
        base: "SPL Vertical Contour 3D",
        normalized: Some("SPL Vertical Contour Normalized 3D"),
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Horiz. Globe",
        short_label: "H. Globe",
        base: "SPL Horizontal Globe",
        normalized: Some("SPL Horizontal Globe Normalized"),
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Vert. Globe",
        short_label: "V. Globe",
        base: "SPL Vertical Globe",
        normalized: Some("SPL Vertical Globe Normalized"),
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Horiz. Radar",
        short_label: "H. Radar",
        base: "SPL Horizontal Radar",
        normalized: None,
    },
    GraphEntry {
        group: GraphGroup::ContourPolar,
        label: "Vert. Radar",
        short_label: "V. Radar",
        base: "SPL Vertical Radar",
        normalized: None,
    },
];

pub(crate) fn graph_entry(name: &str) -> Option<&'static GraphEntry> {
    GRAPH_ENTRIES.iter().find(|entry| entry.matches(name))
}

pub(crate) fn is_normalized(name: &str) -> bool {
    graph_entry(name).is_some_and(|entry| entry.normalized == Some(name))
}

pub(crate) fn with_normalized(name: &'static str, normalized: bool) -> &'static str {
    graph_entry(name).map_or(name, |entry| entry.resolve(normalized))
}

pub(crate) fn comparison_graph(name: &str) -> Result<&'static str, &'static str> {
    if name.is_empty() {
        return Ok(GRAPHS[0]);
    }
    GRAPHS
        .iter()
        .copied()
        .find(|&graph| graph == name)
        .ok_or("The link’s graph is unavailable in the comparison picker.")
}

pub(crate) struct LinkSelection {
    pub(crate) measurements: [Option<MeasurementRef>; 2],
    pub(crate) graph: &'static str,
    pub(crate) presentation: Presentation,
}

pub(crate) fn link_selection(
    url: &reqwest::Url,
    catalog: &Catalog,
) -> Result<LinkSelection, &'static str> {
    let params = crate::links::params(url);
    let get = |key| crate::links::value(&params, key);
    let side = |speaker, origin, version| {
        let name = get(speaker);
        let origin = get(origin);
        let version = get(version);
        if name.is_empty() && origin.is_empty() && version.is_empty() {
            return Ok(None);
        }
        let measurement = if origin.is_empty() && version.is_empty() {
            catalog.default_measurement(name)
        } else {
            catalog.measurements(name).find(|entry| {
                (origin.is_empty()
                    || entry.origin.eq_ignore_ascii_case(origin)
                    || entry.image_origin().eq_ignore_ascii_case(origin))
                    && (version.is_empty() || entry.version == version)
            })
        };
        measurement
            .map(Some)
            .ok_or("One of the link’s measurements is missing from the catalog.")
    };
    Ok(LinkSelection {
        measurements: [
            side("speaker0", "origin0", "version0")?,
            side("speaker1", "origin1", "version1")?,
        ],
        graph: comparison_graph(get("measurement"))?,
        presentation: match url.query_pairs().find(|(key, _)| key == "layout") {
            Some((_, value)) if value == "paired" => Presentation::Paired,
            _ => Presentation::Overlay,
        },
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Request {
    pub(crate) measurements: [MeasurementRef; 2],
    pub(crate) graph: &'static str,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PictureOptions {
    pub(crate) display: GraphDisplayOptions,
    pub(crate) dark: bool,
    pub(crate) wide: bool,
    pub(crate) fit_cell: bool,
    pub(crate) static_images: [Option<bool>; 2],
    pub(crate) public_figures: [bool; 2],
    pub(crate) restricted: [bool; 2],
    pub(crate) presentation: Presentation,
}

impl PictureOptions {
    fn widths(self) -> [&'static str; 2] {
        if self.wide {
            ["1400", "900"]
        } else {
            ["900", "1400"]
        }
    }

    fn legacy_overlay(self) -> Self {
        let mut legacy = self;
        legacy.dark = false;
        legacy.display.palette = GraphPalette::Default;
        legacy.display.text_size = PlotTextSize::Standard;
        legacy.display.legend_labels = LegendLabels::Published;
        legacy
    }
}

pub(crate) enum PairedPlot {
    Contour(ContourPlotData),
    Polar(Box<PlotData>),
    Frequency(Box<PlotData>),
}

pub(crate) enum Comparison {
    Curves(Box<[PlotData; 2]>),
    PairedData(Box<[Option<PairedPlot>; 2]>),
    Overlay(PlotImage),
    Pair(PairedPictures),
}

pub(crate) enum PairedPictures {
    SharedAxes([PlotImage; 2]),
    Independent([Option<PlotImage>; 2]),
}

impl PairedPictures {
    pub(crate) fn images(&self) -> [Option<&PlotImage>; 2] {
        match self {
            Self::SharedAxes(images) => images.each_ref().map(Some),
            Self::Independent(images) => images.each_ref().map(Option::as_ref),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub(crate) enum Presentation {
    #[default]
    Overlay,
    Paired,
}

pub(crate) fn supports_overlay(graph: &str) -> bool {
    matches!(
        graph,
        "CEA2034"
            | "CEA2034 Normalized"
            | "Group Delay"
            | "On Axis"
            | "Estimated In-Room Response"
            | "Estimated In-Room Response Normalized"
            | "Early Reflections"
            | "Horizontal Reflections"
            | "Vertical Reflections"
            | "SPL Horizontal"
            | "SPL Horizontal Normalized"
            | "SPL Vertical"
            | "SPL Vertical Normalized"
            | "Horizontal Directivity"
            | "Vertical Directivity"
    )
}

pub(crate) fn supports_shared_axes(graph: &str) -> bool {
    supports_overlay(graph)
        || matches!(
            graph,
            "SPL Horizontal Contour"
                | "SPL Horizontal Contour Normalized"
                | "SPL Vertical Contour"
                | "SPL Vertical Contour Normalized"
        )
}

fn asset_speaker(speaker: &str) -> String {
    // Match sanitizeFilename in src/website/misc.js.
    ['|', ':', '<', '>', '"', '\\', '/', '?', '*']
        .into_iter()
        .fold(speaker.to_owned(), |name, ch| name.replacen(ch, "_", 1))
}

fn query(path: &str, fields: &[(&str, &str)]) -> String {
    use urlencoding::encode;
    let fields = fields
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{SITE}{path}?{fields}")
}

pub(crate) fn similar_website_link(reference: &str, graph: &str) -> String {
    query(
        "similar.html",
        &[("speaker0", reference), ("measurement", graph)],
    )
}

impl Request {
    pub(crate) fn website_link(&self, presentation: Presentation) -> String {
        let [a, b] = &self.measurements;
        let mut link = query(
            "compare.html",
            &[
                ("speaker0", &a.speaker),
                ("origin0", &a.origin),
                ("version0", &a.version),
                ("speaker1", &b.speaker),
                ("origin1", &b.origin),
                ("version1", &b.version),
                ("measurement", self.graph),
            ],
        );
        if presentation == Presentation::Paired {
            link.push_str("&layout=paired");
        }
        link
    }

    pub(crate) fn from_website_link(
        link: &str,
        catalog: &Catalog,
    ) -> Result<(Self, Presentation), String> {
        let url =
            crate::links::website_url(link).map_err(|_| "Copy a Spinorama Compare link first.")?;
        if url.path() != "/compare.html" {
            return Err("Copy a Spinorama Compare link first.".into());
        }
        let LinkSelection {
            measurements,
            graph,
            presentation,
        } = link_selection(&url, catalog)?;
        let [Some(a), Some(b)] = measurements else {
            return Err("One of the link’s measurements is missing from the catalog.".into());
        };
        Ok((
            Self {
                measurements: [a, b],
                graph,
            },
            presentation,
        ))
    }

    pub(crate) fn static_images(&self, catalog: Option<&Catalog>) -> [Option<bool>; 2] {
        self.measurements.each_ref().map(|measurement| {
            catalog?
                .plot_images(measurement)
                .map(|images| images.iter().any(|name| name == self.graph))
        })
    }

    fn comparison_image_url(&self, path: &str, width: &str, style: PictureOptions) -> String {
        let [a, b] = &self.measurements;
        picture_url(
            path,
            &[
                ("a_speaker", &asset_speaker(&a.speaker)),
                ("a_origin", a.image_origin()),
                ("a_version", &a.version),
                ("b_speaker", &asset_speaker(&b.speaker)),
                ("b_origin", b.image_origin()),
                ("b_version", &b.version),
            ],
            self.graph,
            width,
            style,
        )
    }

    pub(crate) async fn load_overlay(
        &self,
        assets: &PublicAssets,
        pictures: PictureOptions,
    ) -> Option<PlotImage> {
        let image_url =
            |width, style| self.comparison_image_url("compare-render/compare.webp", width, style);
        let [width, other_width] = pictures.widths();
        let url = image_url(width, pictures);
        if let Ok(image) = assets.picture(url.clone()).await {
            return Some(image);
        }
        let saved = assets.offline();
        if let Ok(image) = saved.picture(image_url(other_width, pictures)).await {
            return Some(image);
        }
        // The cache key was previously independent of theme, palette and text size.
        let legacy = pictures.legacy_overlay();
        if image_url(width, legacy) != url {
            for width in [width, other_width] {
                if let Ok(image) = saved.picture(image_url(width, legacy)).await {
                    return Some(image);
                }
            }
        }
        if !pictures.display.trend && !pictures.display.zones && !pictures.display.annotations {
            let legacy = PictureOptions {
                display: GraphDisplayOptions {
                    trend: true,
                    zones: true,
                    annotations: true,
                    ..legacy.display
                },
                ..legacy
            };
            for width in [width, other_width] {
                if let Ok(image) = saved.picture(image_url(width, legacy)).await {
                    return Some(image);
                }
            }
        }
        None
    }

    pub(crate) async fn load_shared_axes(
        &self,
        assets: &PublicAssets,
        pictures: PictureOptions,
    ) -> Option<[PlotImage; 2]> {
        let url =
            |width| self.comparison_image_url("compare-render/paired-v1.zip", width, pictures);
        let [width, other_width] = pictures.widths();
        if let Ok(pair) = assets.picture_pair(url(width)).await {
            return Some(pair);
        }
        assets.offline().picture_pair(url(other_width)).await.ok()
    }

    pub(crate) async fn load(
        &self,
        assets: &PublicAssets,
        pictures: PictureOptions,
    ) -> Result<Comparison, String> {
        let [a, b] = &self.measurements;
        if assets.online {
            if supports_overlay(self.graph) {
                let left = load_plot(a, self.graph, pictures.public_figures[0]);
                let right = load_plot(b, self.graph, pictures.public_figures[1]);
                #[cfg(not(target_family = "wasm"))]
                let (left, right) = tokio::join!(left, right);
                #[cfg(target_family = "wasm")]
                let (left, right) = (left.await, right.await);
                cache_comparison_plots(
                    assets,
                    [a, b],
                    self.graph,
                    [left.as_ref().ok(), right.as_ref().ok()],
                    pictures,
                );
                return match (left, right) {
                    (Ok(left), Ok(right)) if compatible(&left, &right, self.graph) => {
                        Ok(Comparison::Curves(Box::new([left, right])))
                    }
                    (left, right) if left.is_ok() || right.is_ok() => {
                        Ok(Comparison::PairedData(Box::new([
                            left.ok().map(|plot| PairedPlot::Frequency(Box::new(plot))),
                            right.ok().map(|plot| PairedPlot::Frequency(Box::new(plot))),
                        ])))
                    }
                    _ => Err(
                        "This graph is unavailable from the API for both measurements. Try another graph or version."
                            .into(),
                    ),
                };
            }
            if let Some(def) = graph_for_name(self.graph) {
                match def.renderer {
                    GraphRenderer::Contour | GraphRenderer::Surface3d | GraphRenderer::Sphere => {
                        let left = load_contour(a, def.measurement, pictures.public_figures[0]);
                        let right = load_contour(b, def.measurement, pictures.public_figures[1]);
                        #[cfg(not(target_family = "wasm"))]
                        let (left, right) = tokio::join!(left, right);
                        #[cfg(target_family = "wasm")]
                        let (left, right) = (left.await, right.await);
                        let colors = crate::app::contour_views::ContourColors {
                            palette: pictures.display.contour_palette,
                            bands: pictures.display.contour_bands,
                        };
                        let globe = def.renderer == GraphRenderer::Sphere;
                        for (measurement, contour, restricted) in [
                            (a, left.as_ref().ok(), pictures.restricted[0]),
                            (b, right.as_ref().ok(), pictures.restricted[1]),
                        ] {
                            if restricted {
                                continue;
                            }
                            if let Some(grid) = contour
                                && let Some(rgba) =
                                    crate::app::contour_views::preview_raster(grid, colors, globe)
                                && let Some(bytes) =
                                    crate::render::raster_cache::encode_bgra_png(&rgba)
                            {
                                let _ = assets.save_generated_picture(
                                    &image_url(measurement, self.graph),
                                    &bytes,
                                    false,
                                );
                            }
                        }
                        if left.is_ok() || right.is_ok() {
                            return Ok(Comparison::PairedData(Box::new([
                                left.ok().map(PairedPlot::Contour),
                                right.ok().map(PairedPlot::Contour),
                            ])));
                        }
                    }
                    GraphRenderer::PolarChart => {
                        let left = load_plot(a, def.measurement, pictures.public_figures[0]);
                        let right = load_plot(b, def.measurement, pictures.public_figures[1]);
                        #[cfg(not(target_family = "wasm"))]
                        let (left, right) = tokio::join!(left, right);
                        #[cfg(target_family = "wasm")]
                        let (left, right) = (left.await, right.await);
                        let left = left.ok().filter(|plot| !plot.traces.is_empty());
                        let right = right.ok().filter(|plot| !plot.traces.is_empty());
                        cache_comparison_plots(
                            assets,
                            [a, b],
                            self.graph,
                            [left.as_ref(), right.as_ref()],
                            pictures,
                        );
                        if left.is_some() || right.is_some() {
                            return Ok(Comparison::PairedData(Box::new([
                                left.map(|plot| PairedPlot::Polar(Box::new(plot))),
                                right.map(|plot| PairedPlot::Polar(Box::new(plot))),
                            ])));
                        }
                    }
                    _ => {
                        let left = load_plot(a, def.measurement, pictures.public_figures[0]);
                        let right = load_plot(b, def.measurement, pictures.public_figures[1]);
                        #[cfg(not(target_family = "wasm"))]
                        let (left, right) = tokio::join!(left, right);
                        #[cfg(target_family = "wasm")]
                        let (left, right) = (left.await, right.await);
                        let left = left.ok().filter(|plot| !plot.traces.is_empty());
                        let right = right.ok().filter(|plot| !plot.traces.is_empty());
                        cache_comparison_plots(
                            assets,
                            [a, b],
                            self.graph,
                            [left.as_ref(), right.as_ref()],
                            pictures,
                        );
                        if left.is_some() || right.is_some() {
                            return Ok(Comparison::PairedData(Box::new([
                                left.map(|plot| PairedPlot::Frequency(Box::new(plot))),
                                right.map(|plot| PairedPlot::Frequency(Box::new(plot))),
                            ])));
                        }
                    }
                }
            }
            return Err(
                "This graph is unavailable from the API for both measurements. Try another graph or version."
                    .into(),
            );
        }

        // Offline mode: read locally cached raster images for unrestricted measurements only.
        if pictures.restricted.iter().any(|&r| r) {
            return Err("Licence-restricted measurements require an online connection.".into());
        }
        let offline = assets.offline();
        if supports_overlay(self.graph)
            && pictures.presentation == Presentation::Overlay
            && let Some(image) = self.load_overlay(&offline, pictures).await
        {
            return Ok(Comparison::Overlay(image));
        }
        if supports_shared_axes(self.graph)
            && let Some(images) = self.load_shared_axes(&offline, pictures).await
        {
            return Ok(Comparison::Pair(PairedPictures::SharedAxes(images)));
        }
        let left =
            match offline.read_cached_picture(&image_url(a, self.graph), pictures.restricted[0]) {
                Some(img) => Ok(img),
                None => {
                    load_picture(&offline, a, self.graph, pictures, pictures.static_images[0]).await
                }
            };
        let right =
            match offline.read_cached_picture(&image_url(b, self.graph), pictures.restricted[1]) {
                Some(img) => Ok(img),
                None => {
                    load_picture(&offline, b, self.graph, pictures, pictures.static_images[1]).await
                }
            };
        if left.is_err() && right.is_err() {
            Err(match pictures.presentation {
                Presentation::Paired => "Connect to load the individual plot images.",
                Presentation::Overlay => "Connect to load this comparison.",
            }
            .into())
        } else {
            Ok(Comparison::Pair(PairedPictures::Independent([
                left.ok(),
                right.ok(),
            ])))
        }
    }
}

fn cache_comparison_plots(
    assets: &PublicAssets,
    measurements: [&MeasurementRef; 2],
    graph: &str,
    plots: [Option<&PlotData>; 2],
    pictures: PictureOptions,
) {
    let Some(def) = graph_for_name(graph) else {
        return;
    };
    for index in 0..2 {
        if pictures.restricted[index] {
            continue;
        }
        if let Some(plot) = plots[index]
            && let Some(bytes) = crate::render::raster_cache::render_plot_raster(
                plot,
                def,
                &pictures.display,
                pictures.dark,
                900,
                560,
            )
        {
            let _ = assets.save_generated_picture(
                &image_url(measurements[index], graph),
                &bytes,
                false,
            );
        }
    }
}

fn contour_options(graph: &str, options: GraphDisplayOptions) -> Option<(&'static str, bool)> {
    if !(graph.contains("Contour") || graph.contains("Globe")) {
        return None;
    }
    let scale = match options.contour_palette {
        Colormap::Viridis => "viridis",
        Colormap::Plasma => "plasma",
        Colormap::Heat => "hot",
        _ => "default",
    };
    Some((scale, options.colorbar))
}

fn picture_url(
    path: &str,
    descriptor: &[(&str, &str)],
    graph: &str,
    width: &str,
    style: PictureOptions,
) -> String {
    let options = style.display;
    let smooth = options.smooth.octaves().to_string();
    let span = options.spl_range.span_db().unwrap_or_default().to_string();
    let mut fields = descriptor.to_vec();
    fields.extend([
        ("measurement", graph),
        ("w", width),
        ("trend", bit(options.trend)),
        ("zones", bit(options.zones)),
        ("annotations", bit(options.annotations)),
        ("grid", bit(options.grid)),
        ("legend", bit(options.legend)),
        ("phase", bit(options.phase)),
        ("markers", bit(options.markers)),
        ("smooth", &smooth),
        ("splrange", &span),
    ]);
    if let Some(position) = options.visible_legend()
        && !matches!(
            position,
            crate::types::LegendPosition::Auto | crate::types::LegendPosition::Bottom
        )
    {
        fields.push(("legend_position", position.query_value()));
    }
    if options.legend
        && !matches!(
            options.legend_labels,
            LegendLabels::Auto | LegendLabels::Published
        )
    {
        fields.push(("legend_label", options.legend_labels.query_value()));
    }
    if style.dark {
        fields.push(("dark", "1"));
    }
    let palette = options.palette.label().to_ascii_lowercase();
    if options.palette == GraphPalette::Monochrome {
        fields.extend([("colorful", "0"), ("palette", "monochrome")]);
    } else {
        fields.push(("colorful", "1"));
        if options.palette != GraphPalette::Default {
            fields.push(("palette", &palette));
        }
    }
    if options.text_size == PlotTextSize::Large {
        fields.push(("fontdelta", "4"));
    }
    if let Some((scale, colorbar)) = contour_options(graph, options) {
        fields.extend([("contour_scale", scale), ("colorbar", bit(colorbar))]);
    }
    if graph == "On Axis" && options.phase {
        if !options.phase_wrap {
            fields.push(("phase_wrap", "0"));
        }
        if !options.phase_remove_delay {
            fields.push(("phase_remove_delay", "0"));
        }
    }
    query(path, &fields)
}

pub(crate) async fn load_picture(
    assets: &PublicAssets,
    measurement: &MeasurementRef,
    graph: &str,
    style: PictureOptions,
    published: Option<bool>,
) -> Result<PlotImage, String> {
    let saved = assets.offline();
    let options = GraphDisplayOptions {
        line_width: Default::default(),
        contour_bands: false,
        ..style.display
    };
    if style.fit_cell
        || style.dark
        || options != GraphDisplayOptions::default()
        || graph.ends_with(" 3D")
        || published == Some(false)
    {
        let [width, other_width] = style.widths();
        if let Ok(image) = assets
            .picture(single_url(measurement, graph, width, style))
            .await
        {
            return Ok(image);
        }
        if let Ok(image) = saved
            .picture(single_url(measurement, graph, other_width, style))
            .await
        {
            return Ok(image);
        }
    }
    let static_url = image_url(measurement, graph);
    if published == Some(false) {
        saved.picture(static_url).await
    } else {
        assets.picture(static_url).await
    }
}

pub(crate) fn single_url(
    measurement: &MeasurementRef,
    graph: &str,
    width: &str,
    style: PictureOptions,
) -> String {
    picture_url(
        "graph-render/graph.webp",
        &[
            ("speaker", &asset_speaker(&measurement.speaker)),
            ("origin", measurement.image_origin()),
            ("version", &measurement.version),
        ],
        graph,
        width,
        style,
    )
}

fn bit(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

pub(crate) fn image_url(measurement: &MeasurementRef, graph: &str) -> String {
    figure_url(measurement, graph, "webp")
}

pub(crate) fn figure_url(measurement: &MeasurementRef, graph: &str, extension: &str) -> String {
    use urlencoding::encode;
    format!(
        "{SITE}speakers/{}/{}/{}/{}.{extension}",
        encode(&asset_speaker(&measurement.speaker)),
        encode(measurement.image_origin()),
        encode(&measurement.version),
        encode(graph)
    )
}

async fn load_plot(
    measurement: &MeasurementRef,
    graph: &str,
    public: bool,
) -> Result<PlotData, String> {
    let payload = crate::api::SpeakerPlots {
        speaker: &measurement.speaker,
        version: &measurement.version,
        online: true,
        public_source: public.then_some(measurement),
    }
    .measurement(graph)
    .await?;
    parse_plot(&payload)
}

async fn load_contour(
    measurement: &MeasurementRef,
    graph: &str,
    public: bool,
) -> Result<ContourPlotData, String> {
    let payload = crate::api::SpeakerPlots {
        speaker: &measurement.speaker,
        version: &measurement.version,
        online: true,
        public_source: public.then_some(measurement),
    }
    .measurement(graph)
    .await?;
    contour_plot_data(&payload)
}

fn compatible(left: &PlotData, right: &PlotData, graph: &str) -> bool {
    let Some(def) = crate::types::graph_for_measurement(graph) else {
        return false;
    };
    let log_x = left.logarithmic_x();
    let has_data = |plot: &PlotData| {
        plot.traces.iter().any(|trace| {
            trace.kind == TraceKind::Scatter
                && trace.visible
                && trace.mode != TraceMode::None
                && trace.fill.is_none()
                && trace
                    .x
                    .iter()
                    .zip(&trace.y)
                    .any(|(&x, &y)| x.is_finite() && (!log_x || x > 0.0) && y.is_finite())
        })
    };
    let secondary_title = |plot: &PlotData| match &plot.layout.y_axis2 {
        Some(axis) => Some(axis_quantity(&axis.title, "DI (dB)")),
        None if is_cea(graph) && has_secondary_curves(plot) => Some("di (db)".to_owned()),
        _ => None,
    };
    let y_default = if def.y_title.is_empty() {
        "SPL (dB)"
    } else {
        def.y_title
    };
    log_x == right.logarithmic_x()
        && left.layout.subplots.is_empty()
        && right.layout.subplots.is_empty()
        && axis_quantity(&left.layout.x_axis.title, "Frequency (Hz)")
            == axis_quantity(&right.layout.x_axis.title, "Frequency (Hz)")
        && axis_quantity(&left.layout.y_axis.title, y_default)
            == axis_quantity(&right.layout.y_axis.title, y_default)
        && secondary_title(left)
            .zip(secondary_title(right))
            .is_none_or(|(a, b)| a == b)
        && [left, right].iter().all(|plot| {
            plot.layout.y_axis2.is_some() || is_cea(graph) || !has_secondary_curves(plot)
        })
        && has_data(left)
        && has_data(right)
}

fn axis_quantity(title: &str, default: &str) -> String {
    let title = title.trim();
    let label = if title.is_empty() { default } else { title }.to_lowercase();
    match label.as_str() {
        "frequency" => "frequency (hz)".into(),
        "spl" | "spl (db spl)" | "sound pressure level (db)" => "spl (db)".into(),
        "di" | "directivity index" | "directivity index (db)" => "di (db)".into(),
        "phase" | "phase (°)" | "phase (degrees)" => "phase (deg)".into(),
        "angle" | "angle (deg)" | "angle (degrees)" | "deg" | "degrees" => "angle (°)".into(),
        _ => label,
    }
}

fn is_cea(graph: &str) -> bool {
    matches!(graph, "CEA2034" | "CEA2034 Normalized")
}

fn has_secondary_curves(plot: &PlotData) -> bool {
    plot.traces
        .iter()
        .any(|trace| trace.visible && trace.secondary_axis)
}

pub(crate) fn side_color(palette: GraphPalette, index: usize) -> D3Color {
    palette.color(index).unwrap_or_else(|| {
        if index == 0 {
            D3Color::rgb(66, 125, 200)
        } else {
            D3Color::rgb(206, 116, 39)
        }
    })
}

pub(crate) struct ComparisonChart {
    pub(crate) overlay: PlotData,
    first_side_traces: usize,
    first_side_annotations: usize,
    pair: OnceCell<[PlotData; 2]>,
    difference_palette: Option<GraphPalette>,
    difference: OnceCell<Option<DifferenceChart>>,
}

pub(crate) const DIFFERENCE_GRAPH: GraphDef = GraphDef {
    measurement: "Difference",
    label: "Difference",
    renderer: GraphRenderer::FrequencyChart,
    y_title: "B − A (dB)",
    y_step: 0.0,
};

pub(crate) struct DifferenceChart {
    pub(crate) plot: PlotData,
    sources: Vec<[usize; 2]>,
}

pub(crate) fn align_frequency_axes(
    a: &mut PlotData,
    b: &mut PlotData,
    def: &GraphDef,
    options: &GraphDisplayOptions,
) {
    if is_cea(def.measurement) {
        for plot in [&mut *a, &mut *b] {
            if plot.layout.y_axis2.is_none() && has_secondary_curves(plot) {
                plot.layout.y_axis2 = Some(AxisLayout {
                    title: "DI (dB)".into(),
                    ..AxisLayout::default()
                });
            }
        }
    }
    let auto_range = GraphDisplayOptions {
        spl_range: SplRangeOption::Auto,
        ..*options
    };
    let left = frequency_domains(a, def, &auto_range);
    let right = frequency_domains(b, def, &auto_range);
    let (low, high) = covering_range(left.x, right.x);
    a.layout.x_axis.log = left.log_x;
    a.layout.x_axis.range = Some(if left.log_x {
        (low.log10(), high.log10())
    } else {
        (low, high)
    });
    a.layout.y_axis.range = Some(covering_range(left.y, right.y));
    if a.layout.y_axis.title.is_empty() {
        a.layout.y_axis.title = b.layout.y_axis.title.clone();
    }
    if a.layout.y_axis2.is_none() {
        a.layout.y_axis2.clone_from(&b.layout.y_axis2);
    }
    if let Some(secondary) = a.layout.y_axis2.as_mut() {
        secondary.range = match (left.secondary, right.secondary) {
            (Some(left), Some(right)) => Some(covering_range(left, right)),
            (left, right) => left.or(right),
        };
    }
    b.layout.x_axis.clone_from(&a.layout.x_axis);
    b.layout.y_axis.clone_from(&a.layout.y_axis);
    b.layout.y_axis2.clone_from(&a.layout.y_axis2);
}

impl ComparisonChart {
    pub(crate) fn new(
        plots: &[PlotData; 2],
        def: &GraphDef,
        options: &GraphDisplayOptions,
    ) -> Self {
        Self::with_layers(plots, def, [*options; 2])
    }

    pub(crate) fn with_layers(
        plots: &[PlotData; 2],
        def: &GraphDef,
        layers: [GraphDisplayOptions; 2],
    ) -> Self {
        let phase = crate::types::trace::PhaseControls::for_plots(plots);
        let layers = layers.map(|options| GraphDisplayOptions {
            phase_wrap: !phase.wrap || options.phase_wrap,
            phase_remove_delay: !phase.remove_delay || options.phase_remove_delay,
            group_delay: phase.group_delay && options.group_delay,
            ..options
        });
        let options = &layers[0];
        let difference_palette =
            (!options.group_delay && difference_axes(plots, def)).then_some(options.palette);
        let [a, b] = plots;
        let [mut a, mut b] = [
            apply_display_options(a, &layers[0]),
            apply_display_options(b, &layers[1]),
        ];
        align_frequency_axes(&mut a, &mut b, def, options);
        for (index, (plot, label, dash)) in [(&mut a, "A", "solid"), (&mut b, "B", "dash")]
            .into_iter()
            .enumerate()
        {
            let color = side_color(options.palette, index);
            for trace in &mut plot.traces {
                trace.name = format!("{label} · {}", trace.name);
                if trace.fill.is_none() {
                    trace.color = color;
                    trace.dash = Some(dash.into());
                }
            }
        }
        let first_side_traces = a.traces.len();
        let first_side_annotations = a.layout.annotations.len();
        a.layout.annotations.extend(b.layout.annotations);
        a.layout.fit_annotations = true;
        a.traces.extend(b.traces);
        Self {
            overlay: a,
            first_side_traces,
            first_side_annotations,
            pair: OnceCell::new(),
            difference_palette,
            difference: OnceCell::new(),
        }
    }

    pub(crate) fn pair(&self) -> &[PlotData; 2] {
        self.pair.get_or_init(|| {
            let mut a = self.overlay.clone();
            let right_traces = a.traces.split_off(self.first_side_traces);
            let right_annotations = a.layout.annotations.split_off(self.first_side_annotations);
            let mut right_layout = a.layout.clone();
            right_layout.annotations = right_annotations;
            [
                a,
                PlotData {
                    traces: right_traces,
                    layout: right_layout,
                },
            ]
        })
    }

    pub(crate) fn traces_by_side(&self) -> [&[GenericTrace]; 2] {
        let (left, right) = self.overlay.traces.split_at(self.first_side_traces);
        [left, right]
    }

    pub(crate) fn annotations_by_side(&self) -> [&[Annotation]; 2] {
        let (left, right) = self
            .overlay
            .layout
            .annotations
            .split_at(self.first_side_annotations);
        [left, right]
    }

    pub(crate) fn difference(&self) -> Option<&DifferenceChart> {
        let palette = self.difference_palette?;
        self.difference
            .get_or_init(|| {
                DifferenceChart::new(self.traces_by_side(), self.overlay.logarithmic_x(), palette)
            })
            .as_ref()
    }
}

fn difference_axes(plots: &[PlotData; 2], def: &GraphDef) -> bool {
    // Compare loads the same published graph for both measurements. Its ID
    // fixes the normalization, including the dedicated Normalized graphs.
    supports_overlay(def.measurement)
        && (def.y_title.is_empty() || def.y_title == "SPL (dB)")
        && plots[0].logarithmic_x() == plots[1].logarithmic_x()
        && plots.iter().all(|plot| {
            plot.layout.subplots.is_empty()
                && !plot.layout.y_axis.log
                && axis_quantity(&plot.layout.x_axis.title, "Frequency (Hz)") == "frequency (hz)"
                && axis_quantity(&plot.layout.y_axis.title, "SPL (dB)") == "spl (db)"
        })
}

fn spl_trace_name<'a>(trace: &'a GenericTrace, prefix: &str) -> Option<&'a str> {
    let name = trace.name.strip_prefix(prefix)?.trim();
    let lower = name.to_lowercase();
    (trace.visible
        && trace.kind == TraceKind::Scatter
        && matches!(trace.mode, TraceMode::Lines | TraceMode::LinesMarkers)
        && !trace.secondary_axis
        && !trace.is_phase()
        && trace.fill.is_none()
        && !name.is_empty()
        && !is_trend_trace(&lower)
        && !is_zone_trace(&lower)
        && trace.x.len() == trace.y.len()
        && trace.x.len() >= 2
        && trace.x.iter().all(|x| x.is_finite() && *x > 0.0)
        && trace.x.windows(2).all(|pair| pair[0] < pair[1]))
    .then_some(name)
}

fn subtract_samples(
    a: &GenericTrace,
    b: &GenericTrace,
    f: f64,
    logarithmic: bool,
) -> Option<(f64, bool)> {
    let (left, left_exact) = a.sample_at(f, logarithmic)?;
    let (right, right_exact) = b.sample_at(f, logarithmic)?;
    let delta = right - left;
    delta
        .is_finite()
        .then_some((delta, left_exact && right_exact))
}

fn difference_samples(
    a: &GenericTrace,
    b: &GenericTrace,
    logarithmic: bool,
    valid: (f64, f64),
) -> Option<(Vec<f64>, Vec<f64>)> {
    let low = a.x.first()?.max(*b.x.first()?).max(valid.0);
    let high = a.x.last()?.min(*b.x.last()?).min(valid.1);
    if low >= high {
        return None;
    }
    // The merged knots preserve changes in slope and explicit gaps on either
    // input grid. Sampling uses the same frequency interpolation as the cursor.
    let mut x: Vec<_> =
        a.x.iter()
            .chain(&b.x)
            .copied()
            .filter(|f| (low..=high).contains(f))
            .chain([low, high])
            .collect();
    x.sort_unstable_by(f64::total_cmp);
    x.dedup();
    let mut y: Vec<_> = x
        .iter()
        .map(|&f| subtract_samples(a, b, f, logarithmic).map_or(f64::NAN, |(delta, _)| delta))
        .collect();
    if !y
        .windows(2)
        .any(|pair| pair[0].is_finite() && pair[1].is_finite())
    {
        return None;
    }
    let first = y.iter().position(|sample| sample.is_finite())?;
    let last = y.iter().rposition(|sample| sample.is_finite())?;
    x.truncate(last + 1);
    y.truncate(last + 1);
    x.drain(..first);
    y.drain(..first);
    Some((x, y))
}

impl DifferenceChart {
    fn new(sides: [&[GenericTrace]; 2], logarithmic: bool, palette: GraphPalette) -> Option<Self> {
        let [left, right] = sides;
        let (start, end) = crate::types::trace::PUBLISHED_FREQUENCY_WINDOW;
        let valid = sides
            .into_iter()
            .flatten()
            .filter_map(GenericTrace::unmeasured_band)
            .fold(
                (f64::NEG_INFINITY, f64::INFINITY),
                |(mut low, mut high), (from, to)| {
                    if from == start {
                        low = low.max(to);
                    }
                    if to == end {
                        high = high.min(from);
                    }
                    (low, high)
                },
            );
        let candidates = |side: usize, prefix: &str| {
            sides[side]
                .iter()
                .enumerate()
                .filter_map(|(index, trace)| {
                    spl_trace_name(trace, prefix).map(|name| (name, index))
                })
                .collect::<Vec<_>>()
        };
        let a = candidates(0, "A · ");
        let b = candidates(1, "B · ");
        let mut traces = Vec::new();
        let mut sources = Vec::new();
        for (name, i) in &a {
            let same_name = |candidate: &&(&str, usize)| name.eq_ignore_ascii_case(candidate.0);
            if a.iter().filter(same_name).count() != 1 {
                continue;
            }
            let mut matches = b.iter().filter(same_name);
            let (Some(&(_, j)), None) = (matches.next(), matches.next()) else {
                continue;
            };
            let original = &left[*i];
            let Some((x, y)) = difference_samples(original, &right[j], logarithmic, valid) else {
                continue;
            };
            let mut trace = GenericTrace::new(TraceKind::Scatter, *name);
            trace.x = x;
            trace.y = y;
            trace.mode = original.mode;
            trace.stroke_width = original.stroke_width;
            trace.color = palette
                .color(traces.len())
                .or_else(|| GraphPalette::Klippel.color(traces.len()))
                .unwrap_or(original.color);
            traces.push(trace);
            sources.push([*i, j]);
        }
        let mut plot = PlotData {
            traces,
            layout: PlotLayout::default(),
        };
        let (low, high) = plot.extent(false, false)?;
        plot.layout.x_axis.log = logarithmic;
        plot.layout.x_axis.range = Some(if logarithmic {
            (low.log10(), high.log10())
        } else {
            (low, high)
        });
        let max_delta = plot
            .traces
            .iter()
            .flat_map(|trace| &trace.y)
            .filter(|sample| sample.is_finite())
            .fold(1.0_f64, |max, sample| max.max(sample.abs()))
            .ceil();
        plot.layout.y_axis.range = Some((-max_delta, max_delta));
        Some(Self { plot, sources })
    }

    pub(crate) fn sample_at(
        &self,
        comparison: &ComparisonChart,
        index: usize,
        frequency: f64,
    ) -> Option<(f64, bool)> {
        let trace = self.plot.traces.get(index)?;
        if !(*trace.x.first()?..=*trace.x.last()?).contains(&frequency) {
            return None;
        }
        let [a, b] = *self.sources.get(index)?;
        let [left, right] = comparison.traces_by_side();
        subtract_samples(&left[a], &right[b], frequency, self.plot.logarithmic_x())
    }
}

fn covering_range(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0.min(b.0), a.1.max(b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_link_round_trips_the_website_identities() {
        let catalog: Catalog = serde_json::from_str(crate::catalog::FIXTURE).unwrap();
        let a = catalog
            .measurements("A & B / One")
            .find(|m| m.version == "v2_eq")
            .unwrap();
        let b = catalog.default_measurement("Other Two").unwrap();
        let request = Request {
            measurements: [a, b],
            graph: "On Axis",
        };
        let link = request.website_link(Presentation::Overlay);
        assert!(link.contains(
            "speaker0=A%20%26%20B%20%2F%20One&origin0=Vendors-A%20%26%20B&version0=v2_eq"
        ));
        assert_eq!(
            Request::from_website_link(&link, &catalog).unwrap(),
            (request.clone(), Presentation::Overlay)
        );
        let paired_link = request.website_link(Presentation::Paired);
        assert_eq!(paired_link, format!("{link}&layout=paired"));
        assert_eq!(
            Request::from_website_link(&paired_link, &catalog).unwrap(),
            (request.clone(), Presentation::Paired)
        );
        assert_eq!(
            Request::from_website_link(&format!("{link}&layout=unknown"), &catalog).unwrap(),
            (request.clone(), Presentation::Overlay)
        );
        assert!(Request::from_website_link(&link.replace("v2_eq", "unknown"), &catalog).is_err());
        assert!(
            Request::from_website_link(
                &link.replace("www.spinorama.org/", "example.org/"),
                &catalog
            )
            .is_err()
        );
        let url = image_url(&request.measurements[0], request.graph);
        assert!(
            url.ends_with("/A%20%26%20B%20_%20One/A%20%26%20B/v2_eq/On%20Axis.webp"),
            "{url}"
        );
        let overlay = request.comparison_image_url(
            "compare-render/compare.webp",
            "900",
            PictureOptions {
                display: GraphDisplayOptions {
                    phase_wrap: false,
                    phase_remove_delay: false,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        assert!(overlay.contains("&colorful=1"));
        assert!(overlay.ends_with("&phase_wrap=0&phase_remove_delay=0"));
        let monochrome = request.comparison_image_url(
            "compare-render/compare.webp",
            "900",
            PictureOptions {
                display: GraphDisplayOptions {
                    palette: GraphPalette::Monochrome,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        assert!(monochrome.contains("&colorful=0&palette=monochrome"));
        let styled = request.comparison_image_url(
            "compare-render/compare.webp",
            "900",
            PictureOptions {
                display: GraphDisplayOptions {
                    palette: GraphPalette::Klippel,
                    text_size: PlotTextSize::Large,
                    legend_labels: LegendLabels::Short,
                    ..Default::default()
                },
                dark: true,
                ..Default::default()
            },
        );
        assert!(styled.contains("&palette=klippel"));
        assert!(styled.contains("&colorful=1"));
        assert!(styled.contains("&dark=1"));
        assert!(styled.contains("&fontdelta=4"));
        assert!(styled.contains("&legend_label=short"));
    }

    #[test]
    fn comparison_reopens_a_rendered_side_and_an_unlisted_saved_picture() {
        use sha2::{Digest, Sha256};

        let catalog: Catalog = serde_json::from_str(crate::catalog::FIXTURE).unwrap();
        let request = Request {
            measurements: [
                catalog
                    .measurements("A & B / One")
                    .find(|m| m.version == "v2_eq")
                    .unwrap(),
                catalog.default_measurement("Other Two").unwrap(),
            ],
            graph: "SPL Horizontal Contour",
        };
        let style = PictureOptions {
            dark: true,
            display: GraphDisplayOptions {
                contour_palette: Colormap::Viridis,
                colorbar: false,
                ..Default::default()
            },
            static_images: [Some(true), Some(false)],
            ..Default::default()
        };
        let rendered = single_url(&request.measurements[0], request.graph, "1400", style);
        assert!(rendered.starts_with(
            "https://www.spinorama.org/graph-render/graph.webp?speaker=A%20%26%20B%20_%20One&origin=A%20%26%20B&version=v2_eq"
        ));
        assert!(rendered.contains("&contour_scale=viridis&colorbar=0"));
        let directory = tempfile::tempdir().unwrap();
        let save = |url: &str, color| {
            let path = directory
                .path()
                .join(format!("{:x}.asset", Sha256::digest(url)));
            image::RgbaImage::from_pixel(2, 2, image::Rgba(color))
                .save_with_format(path, image::ImageFormat::Png)
                .unwrap();
        };
        save(&rendered, [30, 30, 30, 255]);
        let assets = PublicAssets::new(Some(directory.path().into()), false);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        assert!(matches!(
            runtime.block_on(request.load(&assets, style)).unwrap(),
            Comparison::Pair(PairedPictures::Independent([Some(image), None])) if image.saved
        ));
        save(
            &image_url(&request.measurements[1], request.graph),
            [200, 200, 200, 255],
        );
        assert!(matches!(
            runtime.block_on(request.load(&assets, style)).unwrap(),
            Comparison::Pair(PairedPictures::Independent([Some(left), Some(right)])) if left.saved && right.saved
        ));
        let overlay = Request {
            graph: "On Axis",
            ..request
        };
        save(
            &overlay.comparison_image_url(
                "compare-render/compare.webp",
                "900",
                PictureOptions::default(),
            ),
            [200, 200, 200, 255],
        );
        assert!(matches!(
            runtime.block_on(overlay.load(&assets, style)).unwrap(),
            Comparison::Overlay(image) if image.saved
        ));
    }

    #[test]
    fn a_saved_pair_keeps_shared_axes_when_reopened_at_another_width() {
        use sha2::{Digest, Sha256};
        use std::io::{Cursor, Write};

        let catalog = Catalog::parse(crate::catalog::FIXTURE.as_bytes()).unwrap();
        let request = Request {
            measurements: [
                catalog.default_measurement("A & B / One").unwrap(),
                catalog.default_measurement("Other Two").unwrap(),
            ],
            graph: "On Axis",
        };
        let options = PictureOptions {
            presentation: Presentation::Paired,
            wide: true,
            dark: true,
            ..Default::default()
        };
        let directory = tempfile::tempdir().unwrap();
        let url = request.comparison_image_url("compare-render/paired-v1.zip", "900", options);
        let cache = directory
            .path()
            .join(format!("{:x}.asset", Sha256::digest(&url)));
        let archive = |b_height| {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for (name, height, color) in [
                ("a.webp", 600, [0, 0, 0, 255]),
                ("b.webp", b_height, [255, 255, 255, 255]),
            ] {
                let panel = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                    900,
                    height,
                    image::Rgba(color),
                ));
                let mut bytes = Cursor::new(Vec::new());
                panel
                    .write_to(&mut bytes, image::ImageFormat::WebP)
                    .unwrap();
                zip.start_file(
                    name,
                    zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Stored),
                )
                .unwrap();
                zip.write_all(&bytes.into_inner()).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let assets = PublicAssets::new(Some(directory.path().into()), false);

        std::fs::write(&cache, archive(610)).unwrap();
        assert!(runtime.block_on(request.load(&assets, options)).is_err());
        std::fs::write(&cache, archive(600)).unwrap();
        assert!(matches!(
            runtime.block_on(request.load(&assets, options)).unwrap(),
            Comparison::Pair(PairedPictures::SharedAxes([a, b])) if a.saved && b.saved
        ));
    }

    #[test]
    fn comparison_uses_one_phase_mode_for_both_curves() {
        let mut payload = serde_json::json!({"data": [
            {"name": "On Axis", "x": [100, 200, 300, 400, 500], "y": [75, 80, 78, 76, 77]},
            {"name": "Phase (deg)", "x": [100, 200, 300, 400, 500], "y": [-100, -100, null, -100, -100],
             "yaxis": "y2", "meta": {"spinorama_phase": {
                 "freq": [100, 200, 300, 400, 500], "measured": [-172, -244, null, -388, -460],
                 "corrected": [-100, -100, null, -100, -100], "delay_seconds": 0.002
             }}}
        ], "layout": {"yaxis2": {"range": [-180, 360]}}});
        let modern = parse_plot(&payload).unwrap();
        payload["data"][1]["meta"] = serde_json::Value::Null;
        let legacy = parse_plot(&payload).unwrap();
        let graph = crate::types::graph_for_measurement("On Axis").unwrap();
        let options = GraphDisplayOptions {
            phase_wrap: false,
            phase_remove_delay: false,
            ..Default::default()
        };
        let phases = |chart: &ComparisonChart| {
            chart
                .overlay
                .traces
                .iter()
                .filter(|trace| trace.secondary_axis)
                .map(|trace| trace.sample_at(200.0, true).unwrap())
                .collect::<Vec<_>>()
        };
        let full = ComparisonChart::new(&[modern.clone(), modern.clone()], graph, &options);
        assert_eq!(phases(&full), [(-244.0, true), (-244.0, true)]);
        let delay_options = GraphDisplayOptions {
            group_delay: true,
            ..options
        };
        let mixed = ComparisonChart::new(&[modern.clone(), legacy], graph, &delay_options);
        assert_eq!(phases(&mixed), [(-100.0, true), (-100.0, true)]);

        let mut second_payload = payload;
        second_payload["data"][1]["meta"]["spinorama_phase"] = serde_json::json!({
            "freq": [100, 200, 300, 400, 500], "measured": [-208, -316, null, -532, -640],
            "corrected": [-100, -100, null, -100, -100], "delay_seconds": 0.003
        });
        let second = parse_plot(&second_payload).unwrap();
        let readings = |chart: &ComparisonChart| {
            chart.traces_by_side().map(|side| {
                assert_eq!(side.len(), 1);
                assert!(side[0].name.ends_with("Group Delay (ms)"));
                assert!(side[0].sample_at(300.0, true).is_none());
                assert!(side[0].sample_at(350.0, true).is_none());
                side[0].sample_at(200.0, true).unwrap().0
            })
        };
        let plots = [modern, second];
        let measured = ComparisonChart::new(&plots, graph, &delay_options);
        let [left, right] = readings(&measured);
        assert!((left - 2.0).abs() < 1e-12);
        assert!((right - 3.0).abs() < 1e-12);
        assert_eq!(measured.overlay.layout.y_axis.title, "Group Delay (ms)");
        assert!(measured.difference().is_none());
        let corrected = ComparisonChart::new(
            &plots,
            graph,
            &GraphDisplayOptions {
                phase_remove_delay: true,
                ..delay_options
            },
        );
        assert!(readings(&corrected).iter().all(|value| value.abs() < 1e-12));
    }

    #[test]
    fn comparison_graphs_cover_the_website_picker_and_overlay_set() {
        fn names(body: &str) -> impl Iterator<Item = &str> {
            body.lines().filter_map(|line| {
                line.trim()
                    .strip_prefix('\'')?
                    .split_once('\'')
                    .map(|(name, _)| name)
            })
        }
        let labels = include_str!("../../../src/website/plot-labels.js");
        let picker = labels
            .split_once("export const knownMeasurements = [")
            .unwrap()
            .1
            .split_once("];")
            .unwrap()
            .0;
        assert_eq!(names(picker).collect::<Vec<_>>(), GRAPHS);
        let download = include_str!("../../../src/website/download.js");
        let overlay_set = download
            .split_once("const COMPARE_OVERLAY_MEASUREMENTS = new Set([")
            .unwrap()
            .1
            .split_once("]);")
            .unwrap()
            .0;
        let supported = names(overlay_set).collect::<Vec<_>>();
        for graph in GRAPHS {
            assert_eq!(
                supports_overlay(graph),
                supported.contains(graph),
                "{graph}"
            );
            if supports_overlay(graph) {
                assert!(
                    crate::types::graph_for_measurement(graph).is_some(),
                    "{graph}"
                );
            }
        }
    }

    #[test]
    fn native_overlay_keeps_both_sides_on_shared_axes_without_renormalizing() {
        let plot = serde_json::from_str(include_str!("../tests/fixtures/kef-r3-asr-cea2034.json"))
            .unwrap();
        let mut a = parse_plot(&plot).unwrap();
        let mut b = a.clone();
        a.layout.y_axis.range = Some((-40.0, 20.0));
        a.layout.annotations.push(crate::types::Annotation {
            text: "An A annotation".into(),
            ..Default::default()
        });
        b.layout.y_axis.range = Some((-80.0, 40.0));
        b.layout.annotations.push(crate::types::Annotation {
            text: "A B annotation".into(),
            ..Default::default()
        });
        b.traces[0].y[0] -= 5.0;
        assert!(compatible(&a, &b, "CEA2034"));
        let count = a.traces.len();
        let samples = [a.traces[0].y[0], b.traces[0].y[0]];
        assert!(a.layout.y_axis2.is_none());
        let def = crate::types::graph_for_measurement("CEA2034").unwrap();
        let chart = ComparisonChart::new(&[a, b], def, &GraphDisplayOptions::default());
        let output = &chart.overlay;
        assert_eq!(output.traces.len(), count * 2);
        assert_eq!(output.traces[0].y[0], samples[0]);
        assert_eq!(output.traces[count].y[0], samples[1]);
        assert!(output.traces[0].name.starts_with("A · "));
        assert_eq!(output.traces[count].dash.as_deref(), Some("dash"));
        let [a, b] = chart.pair();
        assert_eq!(a.traces.len(), count);
        assert_eq!(b.traces.len(), count);
        assert_eq!(a.layout.y_axis.range, b.layout.y_axis.range);
        assert_eq!(b.layout.y_axis.range, Some((-80.0, 40.0)));
        assert_eq!(a.layout.y_axis2.as_ref().unwrap().title, "DI (dB)");
        assert_eq!(a.layout.y_axis2, b.layout.y_axis2);
        assert_eq!(a.layout.annotations[0].text, "An A annotation");
        assert_eq!(b.layout.annotations[0].text, "A B annotation");
        assert_eq!(a.traces[0].y[0], samples[0]);
        assert_eq!(b.traces[0].y[0], samples[1]);
    }

    #[test]
    fn difference_uses_b_minus_a_without_extrapolation_or_bridging_gaps() {
        let response = |x: Vec<f64>, y: Vec<f64>| GenericTrace {
            x,
            y,
            ..GenericTrace::new(TraceKind::Scatter, "On Axis")
        };
        let a = response(
            vec![100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0],
            vec![10.0, 20.0, 30.0, f64::NAN, 50.0, 60.0],
        );
        let b = response(
            vec![150.0, 200.0, 300.0, 500.0, 1000.0, 2000.0],
            vec![15.0, 22.0, 26.0, 31.0, 40.0, 55.0],
        );
        let mut phase = a.clone();
        phase.name = "Phase (deg)".into();
        phase.secondary_axis = true;
        let mut trend = a.clone();
        trend.name = "Trend".into();
        let mut plots = [
            PlotData {
                traces: vec![a, phase.clone(), trend.clone()],
                ..PlotData::default()
            },
            PlotData {
                traces: vec![b, phase, trend],
                ..PlotData::default()
            },
        ];
        let def = crate::types::graph_for_measurement("On Axis").unwrap();
        let opts = GraphDisplayOptions::default();
        let chart = ComparisonChart::new(&plots, def, &opts);
        let difference = chart.difference().unwrap();
        let [series] = difference.plot.traces.as_slice() else {
            panic!("only the matched SPL response belongs in Difference");
        };
        assert_eq!(series.name, "On Axis");
        assert_eq!(series.x.first(), Some(&150.0));
        assert_eq!(series.x.last(), Some(&2000.0));
        let at_500 = series.x.iter().position(|&x| x == 500.0).unwrap();
        assert!(series.y[at_500].is_nan());
        assert_eq!(difference.sample_at(&chart, 0, 200.0), Some((2.0, true)));
        let (at_300, exact) = difference.sample_at(&chart, 0, 300.0).unwrap();
        assert!((at_300 - (6.0 - 10.0 * 1.5_f64.log2())).abs() < 1e-10);
        assert!(!exact);
        for frequency in [100.0, 500.0, 850.0, 3000.0] {
            assert_eq!(difference.sample_at(&chart, 0, frequency), None);
        }

        let mut ambiguous = plots[1].clone();
        ambiguous.traces.push(ambiguous.traces[0].clone());
        let comparison = ComparisonChart::new(&[plots[0].clone(), ambiguous], def, &opts);
        assert!(comparison.difference().is_none());

        plots[1].layout.y_axis.title = "Normalized SPL (dB)".into();
        assert!(
            ComparisonChart::new(&plots, def, &opts)
                .difference()
                .is_none()
        );
        plots[1].layout.y_axis.title.clear();
        plots[1].traces[0].x.iter_mut().for_each(|x| *x += 4000.0);
        assert!(
            ComparisonChart::new(&plots, def, &opts)
                .difference()
                .is_none()
        );
    }

    #[test]
    fn difference_stays_inside_both_published_frequency_bands() {
        let band = |from, to| {
            serde_json::json!({
                "name":"N/A", "mode":"none", "fill":"toself",
                "x": [from,to,to,from], "y": [-45,-45,5,5]
            })
        };
        let plot = |values, unavailable| {
            parse_plot(&serde_json::json!({"data": [
                {"name":"On Axis", "x":[50,200,1000,5000], "y":values},
                unavailable
            ]}))
            .unwrap()
        };
        let a = plot([-8, -7, -5, -2], band(20.0, 125.0));
        let b = plot([-5, -4, -2, 1], band(3500.0, 20000.0));
        let def = crate::types::graph_for_measurement("On Axis").unwrap();
        let options = GraphDisplayOptions::default();
        let chart = ComparisonChart::new(&[a, b.clone()], def, &options);
        let difference = chart.difference().unwrap();
        assert_eq!(difference.plot.traces[0].x, [125.0, 200.0, 1000.0, 3500.0]);
        for edge in [125.0, 3500.0] {
            let (delta, exact) = difference.sample_at(&chart, 0, edge).unwrap();
            assert!((delta - 3.0).abs() < 1e-10);
            assert!(!exact);
        }
        assert_eq!(difference.sample_at(&chart, 0, 100.0), None);
        assert_eq!(difference.sample_at(&chart, 0, 4000.0), None);

        let disjoint = plot([-8, -7, -5, -2], band(20.0, 4000.0));
        assert!(
            ComparisonChart::new(&[disjoint, b], def, &options)
                .difference()
                .is_none()
        );
    }

    #[test]
    fn mixed_hertz_and_plotly_ranges_share_a_single_frequency_axis() {
        let raw = serde_json::from_str(include_str!("../tests/fixtures/kef-r3-asr-cea2034.json"))
            .unwrap();
        let mut a = parse_plot(&raw).unwrap();
        let mut b = a.clone();
        a.layout.x_axis = AxisLayout {
            log: true,
            range: Some((20.0_f64.log10(), 18_000.0_f64.log10())),
            ..AxisLayout::default()
        };
        b.layout.x_axis.range = Some((30.0, 24_000.0));
        b.layout.x_axis.title = "Frequency (Hz)".into();
        b.layout.y_axis.title = "SPL (dB)".into();
        assert!(compatible(&a, &b, "CEA2034"));

        let def = crate::types::graph_for_measurement("CEA2034").unwrap();
        let options = GraphDisplayOptions::default();
        let chart = ComparisonChart::new(&[a.clone(), b.clone()], def, &options);
        let axes = frequency_domains(&chart.overlay, def, &options);
        assert!((axes.x.0 - 20.0).abs() < 1e-8);
        assert!((axes.x.1 - 24_000.0).abs() < 1e-8);
        for plot in chart.pair() {
            assert_eq!(plot.layout.x_axis.range, chart.overlay.layout.x_axis.range);
        }
        b.layout.y_axis.title = "Group Delay (ms)".into();
        assert!(!compatible(&a, &b, "CEA2034"));
    }

    #[test]
    fn offline_comparison_refuses_licence_restricted_measurements() {
        use sha2::{Digest, Sha256};

        let catalog: Catalog = serde_json::from_str(crate::catalog::FIXTURE).unwrap();
        let request = Request {
            measurements: [
                catalog.default_measurement("A & B / One").unwrap(),
                catalog.default_measurement("Other Two").unwrap(),
            ],
            graph: "CEA2034",
        };
        let dir = tempfile::tempdir().unwrap();
        let url = image_url(&request.measurements[0], request.graph);
        let path = dir.path().join(format!("{:x}.asset", Sha256::digest(&url)));
        image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]))
            .save_with_format(path, image::ImageFormat::Png)
            .unwrap();

        let assets = PublicAssets::new(Some(dir.path().into()), false);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let restricted = PictureOptions {
            restricted: [true, false],
            ..Default::default()
        };
        assert!(runtime.block_on(request.load(&assets, restricted)).is_err());

        let unrestricted = PictureOptions {
            restricted: [false, false],
            ..Default::default()
        };
        assert!(matches!(
            runtime.block_on(request.load(&assets, unrestricted)).unwrap(),
            Comparison::Pair(PairedPictures::Independent([Some(left), None])) if left.saved
        ));
    }
}
