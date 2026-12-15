//! Parse published links before resolving them against the local catalogs.

use crate::analytics::{BinOptions, Filter, Group, Kind, Query, Rank, Scale, View};
use crate::catalog::{Catalog, MeasurementRef, Metric, SITE};
use crate::eq::EqKind;
use crate::headphones::{GraphView, HeadphoneCatalog, HeadphoneGraph};
use crate::preferences::SavedStatistics;
use crate::speaker_search::{QUALITIES, RANGE_FIELDS, SpeakerSearch};
use crate::types::{GRAPH_CATALOG, GraphRenderer};
use gpui::{App, ClipboardItem};
use reqwest::Url;
use std::collections::BTreeMap;
use urlencoding::{decode, encode};

pub(crate) struct Link {
    pub(crate) url: Url,
    pub(crate) destination: Destination,
}

pub(crate) enum Destination {
    Browse,
    Speaker(ProductLink),
    Compare,
    Similar,
    Ranking,
    Statistics,
    Eq(EqKind),
    Headphones,
    HeadphoneRanking,
    Headphone(ProductLink),
    Settings,
    Help,
}

pub(crate) struct ProductLink {
    name: String,
    origin: String,
    version: String,
    graph: Option<String>,
}

pub(crate) type Params = BTreeMap<String, String>;

pub(crate) fn params(url: &Url) -> Params {
    url.query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

pub(crate) fn value<'a>(params: &'a Params, key: &str) -> &'a str {
    params.get(key).map_or("", String::as_str)
}

pub(crate) fn website_url(raw: &str) -> Result<Url, &'static str> {
    const INVALID_ADDRESS: &str = "Enter a Spinorama website link.";

    let mut url = Url::parse(raw.trim()).map_err(|_| INVALID_ADDRESS)?;
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err(INVALID_ADDRESS);
    }
    if url.scheme() == "spinorama" && url.host_str() == Some("open") {
        let suffix = &url.as_str()["spinorama://open".len()..];
        url = Url::parse(&format!("{}{suffix}", SITE.trim_end_matches('/')))
            .map_err(|_| INVALID_ADDRESS)?;
    }
    let allowed_host = matches!(
        url.host_str(),
        Some(
            "spinorama.org"
                | "www.spinorama.org"
                | "dev.spinorama.org"
                | "measurements.spinorama.org"
                | "measurements.dev.spinorama.org"
        )
    );
    #[cfg(target_family = "wasm")]
    let allowed_host = allowed_host
        || web_sys::window()
            .and_then(|window| window.location().hostname().ok())
            .is_some_and(|host| url.host_str() == Some(host.as_str()));
    if !matches!(url.scheme(), "http" | "https") || !allowed_host {
        return Err(INVALID_ADDRESS);
    }
    if url.scheme() == "http" {
        url.set_scheme("https").map_err(|()| INVALID_ADDRESS)?;
    }
    Ok(url)
}

#[cfg(target_family = "wasm")]
pub(crate) fn wasm_initial_open_url() -> Option<String> {
    let location = web_sys::window()?.location();
    let href = location.href().ok()?;
    let current = Url::parse(&href).ok()?;
    let open = current
        .query_pairs()
        .find_map(|(key, value)| (key == "open").then(|| value.into_owned()))?;
    let trimmed = open.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('/') {
        let origin = location.origin().ok()?;
        Some(format!("{}{trimmed}", origin.trim_end_matches('/')))
    } else {
        Some(trimmed.to_owned())
    }
}

impl Link {
    pub(crate) fn parse(url: Url) -> Result<Self, &'static str> {
        let destination = match url.path().trim_end_matches('/') {
            "" | "/index.html" => Destination::Browse,
            "/compare.html" => Destination::Compare,
            "/similar.html" => Destination::Similar,
            "/scores.html" => Destination::Ranking,
            "/statistics.html" => Destination::Statistics,
            "/eqs.html" => Destination::Eq(EqKind::Speaker),
            "/headphone_eqs.html" => Destination::Eq(EqKind::Headphone),
            "/headphones.html" => Destination::Headphones,
            "/headphone_scores.html" => Destination::HeadphoneRanking,
            "/customization.html" => Destination::Settings,
            "/docs" | "/docs/index.html" => Destination::Help,
            _ => {
                let path = url
                    .path()
                    .trim_matches('/')
                    .split('/')
                    .map(|part| decode(part).map(|part| part.into_owned()))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "This link contains an invalid address.")?;
                let unreachable = "This page is available on the Spinorama website.";
                let (filename, parent) = path.split_last().ok_or(unreachable)?;
                let stem = filename.strip_suffix(".html").ok_or(unreachable)?;
                let (model, origin, version, graph) = match (stem.strip_prefix("index_"), parent) {
                    (Some(version), [model @ .., origin]) => (model, origin, version, None),
                    (None, [model @ .., origin, version]) => {
                        (model, origin, version.as_str(), Some(stem.to_owned()))
                    }
                    _ => return Err(unreachable),
                };
                let product = |name| ProductLink {
                    name,
                    origin: origin.clone(),
                    version: version.to_owned(),
                    graph,
                };
                match model {
                    [kind, name] if kind == "speakers" => {
                        Destination::Speaker(product(name.clone()))
                    }
                    [kind, names @ ..] if kind == "headphones" && !names.is_empty() => {
                        Destination::Headphone(product(names.join("/")))
                    }
                    _ => return Err(unreachable),
                }
            }
        };
        Ok(Self { url, destination })
    }
}

fn measurement_origin(actual: &str, published: &str) -> bool {
    actual.eq_ignore_ascii_case(published)
        || actual
            .strip_prefix("Vendors-")
            .is_some_and(|origin| origin.eq_ignore_ascii_case(published))
}

fn speaker_slug(name: &str) -> String {
    name.replace(['|', '<', '>', ':', '"', '/', '\\', '?', '*'], "_")
}

impl ProductLink {
    pub(crate) fn description(&self) -> String {
        [
            Some(self.name.as_str()),
            Some(&self.origin),
            Some(&self.version),
            self.graph.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }

    pub(crate) fn speaker(
        &self,
        catalog: &Catalog,
    ) -> Result<(MeasurementRef, Option<usize>), &'static str> {
        let mut names = catalog
            .names()
            .filter(|name| *name == self.name || speaker_slug(name) == self.name);
        let name = names
            .next()
            .filter(|_| names.next().is_none())
            .ok_or("This speaker is missing from the catalog.")?;
        let measurement = catalog
            .measurements(name)
            .find(|entry| {
                entry.version == self.version && measurement_origin(&entry.origin, &self.origin)
            })
            .ok_or("This speaker measurement is missing from the catalog.")?;
        let index = self
            .graph
            .as_deref()
            .map(|name| {
                GRAPH_CATALOG
                    .iter()
                    .position(|graph| name == graph.label)
                    .or_else(|| {
                        GRAPH_CATALOG
                            .iter()
                            .position(|graph| name == graph.measurement)
                    })
                    .ok_or("This graph is available on the Spinorama website.")
            })
            .transpose()?;
        Ok((measurement, index))
    }

    pub(crate) fn headphone(
        &self,
        catalog: &HeadphoneCatalog,
    ) -> Result<(HeadphoneGraph, bool), &'static str> {
        let record = catalog
            .0
            .get(&self.name)
            .ok_or("This headphone is missing from the catalog.")?;
        let view = GraphView::ALL.into_iter().find_map(|view| {
            let key = view.eq_key()?;
            self.version
                .strip_suffix(&format!("_eq_{key}"))
                .map(|version| (version, view))
        });
        let (version, view) = view.unwrap_or((&self.version, GraphView::Reference));
        let measurement = record
            .measurements
            .get(version)
            .filter(|entry| measurement_origin(&entry.origin, &self.origin))
            .ok_or("This headphone measurement is missing from the catalog.")?;
        let deviation = self.graph.as_deref() == Some("Target Deviation");
        if let Some(graph) = &self.graph
            && graph != view.graph_name(deviation)
        {
            return Err("This headphone graph is available on the Spinorama website.");
        }
        Ok((
            HeadphoneGraph {
                name: self.name.clone(),
                origin: measurement.origin.clone(),
                version: version.to_owned(),
                view,
                deviation,
            },
            self.graph.is_some(),
        ))
    }
}

pub(crate) fn speaker_url(measurement: &MeasurementRef, graph: Option<usize>) -> String {
    let name = speaker_slug(&measurement.speaker);
    let model = encode(&name);
    let origin = encode(measurement.image_origin());
    let version = encode(&measurement.version);
    let path = graph
        .and_then(|index| GRAPH_CATALOG.get(index))
        .map_or_else(
            || format!("index_{version}.html"),
            |graph| {
                let name = if graph.renderer == GraphRenderer::Surface3d {
                    graph.label
                } else {
                    graph.measurement
                };
                format!("{version}/{}.html", encode(name))
            },
        );
    format!("{SITE}speakers/{model}/{origin}/{path}")
}

const SPEAKER_SORTS: &[(Rank, &str)] = &[
    (Rank::Recent, "date"),
    (Rank::Name, "brand"),
    (Rank::Metric(Metric::Score), "score"),
    (Rank::Metric(Metric::ScoreSub), "scoreWSUB"),
    (Rank::Metric(Metric::ScoreEq), "scoreEQ"),
    (Rank::Metric(Metric::ScoreEqSub), "scoreEQWSUB"),
    (Rank::Metric(Metric::Price), "price"),
    (Rank::Metric(Metric::F3), "f3"),
    (Rank::Metric(Metric::F6), "f6"),
    (Rank::Metric(Metric::Flatness), "flatness"),
    (Rank::Metric(Metric::Sensitivity), "sensitivity"),
    (Rank::Metric(Metric::Weight), "weight"),
    (Rank::Metric(Metric::Width), "width"),
    (Rank::Metric(Metric::Height), "height"),
    (Rank::Metric(Metric::Depth), "depth"),
];

pub(crate) fn filter(params: &Params) -> Filter {
    Filter {
        brand: value(params, "brand").to_owned(),
        shape: value(params, "shape").to_owned(),
        power: value(params, "power").to_owned(),
        quality: value(params, "quality").to_lowercase(),
    }
}

fn speaker_range_parameter(metric: Metric, suffix: &str) -> String {
    let field = match metric {
        Metric::Price => "price",
        Metric::Weight => "weight",
        Metric::Height => "height",
        Metric::Width => "width",
        Metric::Depth => "depth",
        Metric::F3 => "f3",
        Metric::F6 => "f6",
        Metric::Sensitivity => "sensitivity",
        Metric::Impedance => "impedance",
        Metric::Lfx => "lfx",
        Metric::PeakSpl => "spl",
        Metric::Flatness => "bandwidth",
        _ => unreachable!("all speaker range fields have website parameters"),
    };
    format!("{field}{suffix}")
}

pub(crate) fn speaker_search(params: &Params) -> SpeakerSearch {
    let filter = filter(params);
    let quality = QUALITIES.map(|quality| {
        filter
            .quality
            .split(',')
            .any(|choice| choice.trim().eq_ignore_ascii_case(quality))
    });
    let ranges = RANGE_FIELDS.map(|metric| {
        ["Min", "Max"]
            .map(|bound| value(params, &speaker_range_parameter(metric, bound)).to_owned())
    });
    SpeakerSearch {
        brand: filter.brand,
        category: filter.shape,
        power: filter.power,
        reviewer: value(params, "reviewer").to_owned(),
        quality,
        ranges,
        sort: SPEAKER_SORTS
            .iter()
            .find(|(_, key)| *key == value(params, "sort"))
            .map_or(Rank::Recent, |&(rank, _)| rank),
        reverse: value(params, "reverse") == "true",
    }
}

pub(crate) fn speaker_search_url(
    path: &str,
    filters: &SpeakerSearch,
    search: &str,
) -> Option<String> {
    let &(_, sort) = SPEAKER_SORTS
        .iter()
        .find(|(rank, _)| *rank == filters.sort)?;
    let mut url = Url::parse(SITE).ok()?.join(path).ok()?;
    {
        let mut params = url.query_pairs_mut();
        params.append_pair("sort", sort);
        if filters.reverse {
            params.append_pair("reverse", "true");
        }
        let quality = QUALITIES
            .into_iter()
            .zip(filters.quality)
            .filter_map(|(name, enabled)| enabled.then_some(name))
            .collect::<Vec<_>>()
            .join(",")
            .to_ascii_lowercase();
        for (key, value) in [
            ("search", search),
            ("brand", filters.brand.as_str()),
            ("shape", filters.category.as_str()),
            ("power", filters.power.as_str()),
            ("reviewer", filters.reviewer.as_str()),
            ("quality", &quality),
        ] {
            if !value.is_empty() {
                params.append_pair(key, value);
            }
        }
        for (metric, bounds) in RANGE_FIELDS.into_iter().zip(&filters.ranges) {
            for (suffix, value) in ["Min", "Max"].into_iter().zip(bounds) {
                let value = value.trim();
                if !value.is_empty() {
                    params.append_pair(&speaker_range_parameter(metric, suffix), value);
                }
            }
        }
    }
    Some(url.into())
}

const STATISTICS_VIEWS: &[(View, &str)] = &[
    (View::Value, "value"),
    (View::Distribution, "distribution"),
    (View::Components, "components"),
    (View::Custom, "custom"),
];
const STATISTICS_COMPONENTS: &[(Metric, &str)] = &[
    (Metric::Lfx, "lfx"),
    (Metric::NbdOn, "nbdOn"),
    (Metric::NbdRoom, "nbdRoom"),
    (Metric::SmoothRoom, "smoothRoom"),
];
const STATISTICS_CHARTS: &[(Kind, &str)] = &[
    (Kind::Scatter, "scatter"),
    (Kind::Histogram, "histogram"),
    (Kind::Box, "box"),
    (Kind::Violin, "violin"),
    (Kind::Bar, "bar"),
];
const STATISTICS_AXES: &[(Metric, &str)] = &[
    (Metric::Price, "price"),
    (Metric::Score, "score"),
    (Metric::ScoreSub, "scoreWsub"),
    (Metric::ScoreEq, "scoreEQ"),
    (Metric::ScoreEqSub, "scoreEQWsub"),
    (Metric::Lfx, "lfx"),
    (Metric::Sensitivity, "sensitivity"),
    (Metric::Impedance, "impedance"),
    (Metric::F3, "f3"),
    (Metric::F6, "f6"),
    (Metric::Flatness, "flatness"),
    (Metric::NbdOn, "nbdOn"),
    (Metric::NbdRoom, "nbdRoom"),
    (Metric::SmoothRoom, "smoothRoom"),
    (Metric::Weight, "weight"),
    (Metric::Width, "width"),
    (Metric::Height, "height"),
    (Metric::Depth, "depth"),
];
const STATISTICS_GROUPS: &[(Group, &str)] = &[
    (Group::All, "none"),
    (Group::Brand, "brand"),
    (Group::Shape, "shape"),
    (Group::Power, "type"),
    (Group::Quality, "quality"),
];

fn statistics_choice<T: Copy>(key: &str, choices: &[(T, &str)]) -> Option<T> {
    choices
        .iter()
        .find_map(|&(choice, name)| (name == key).then_some(choice))
}

fn statistics_key<T: PartialEq>(choice: T, choices: &[(T, &'static str)]) -> Option<&'static str> {
    choices
        .iter()
        .find_map(|(candidate, key)| (*candidate == choice).then_some(*key))
}

pub(crate) fn statistics(params: &Params) -> SavedStatistics {
    let number = |key| {
        value(params, key)
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
    };
    let view = statistics_choice(value(params, "view"), STATISTICS_VIEWS).unwrap_or_default();
    let query = match view {
        View::Value => Query {
            price_range: (number("priceMin"), number("priceMax")),
            score_range: (number("scoreMin"), number("scoreMax")),
            ..Query::default()
        },
        View::Distribution => Query {
            view,
            subwoofer: value(params, "subwoofer") == "true",
            ..Query::default()
        },
        View::Components => Query {
            view,
            component: statistics_choice(value(params, "component"), STATISTICS_COMPONENTS)
                .unwrap_or(Metric::Lfx),
            ..Query::default()
        },
        View::Custom => {
            let scale = |key| match value(params, key) {
                "log" => Scale::Log,
                _ => Scale::Linear,
            };
            Query {
                view,
                kind: statistics_choice(value(params, "chartType"), STATISTICS_CHARTS)
                    .unwrap_or_default(),
                x: statistics_choice(value(params, "xAxis"), STATISTICS_AXES).unwrap_or_default(),
                y: statistics_choice(value(params, "yAxis"), STATISTICS_AXES).unwrap_or_default(),
                x_scale: scale("xScale"),
                y_scale: scale("yScale"),
                group: statistics_choice(value(params, "colorBy"), STATISTICS_GROUPS)
                    .unwrap_or_default(),
                bins: BinOptions {
                    count: value(params, "numBins")
                        .parse()
                        .unwrap_or(BinOptions::default().count),
                    width: number("binSize"),
                    start: number("binStart"),
                    end: number("binEnd"),
                },
                trend: value(params, "showTrendLine") == "true",
                pareto: value(params, "showParetoCurve") == "true",
                ..Query::default()
            }
        }
    };
    SavedStatistics {
        query,
        filter: filter(params),
        view: None,
    }
}

pub(crate) fn statistics_url(saved: &SavedStatistics) -> Option<String> {
    let query = saved.query;
    if query.view == View::Value
        && (query.price_range.1 == Some(0.0) || query.score_range.1 == Some(0.0))
    {
        return None;
    }
    let filter = &saved.filter;
    let quality = filter
        .quality
        .split(',')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(",")
        .to_lowercase();
    let mut url = Url::parse(SITE).ok()?.join("statistics.html").ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in [
            ("brand", filter.brand.as_str()),
            ("shape", filter.shape.as_str()),
            ("power", filter.power.as_str()),
            ("quality", quality.as_str()),
        ] {
            if !value.is_empty() {
                pairs.append_pair(key, value);
            }
        }
        if query.view != View::Value {
            pairs.append_pair("view", statistics_key(query.view, STATISTICS_VIEWS)?);
        }
        let numbers: &[_] = match query.view {
            View::Value => &[
                ("priceMin", query.price_range.0),
                ("priceMax", query.price_range.1),
                ("scoreMin", query.score_range.0),
                ("scoreMax", query.score_range.1),
            ],
            View::Distribution => {
                pairs.append_pair("subwoofer", if query.subwoofer { "true" } else { "false" });
                &[]
            }
            View::Components => {
                pairs.append_pair(
                    "component",
                    statistics_key(query.component, STATISTICS_COMPONENTS)?,
                );
                &[]
            }
            View::Custom => {
                for (key, value) in [
                    ("chartType", statistics_key(query.kind, STATISTICS_CHARTS)?),
                    ("xAxis", statistics_key(query.x, STATISTICS_AXES)?),
                    ("yAxis", statistics_key(query.y, STATISTICS_AXES)?),
                    ("colorBy", statistics_key(query.group, STATISTICS_GROUPS)?),
                ] {
                    pairs.append_pair(key, value);
                }
                for (key, value) in [("xScale", query.x_scale), ("yScale", query.y_scale)] {
                    if value == Scale::Log {
                        pairs.append_pair(key, "log");
                    }
                }
                for (key, enabled) in [
                    ("showTrendLine", query.trend),
                    ("showParetoCurve", query.pareto),
                ] {
                    if enabled {
                        pairs.append_pair(key, "true");
                    }
                }
                if query.kind == Kind::Histogram || query.bins.count != BinOptions::default().count
                {
                    pairs.append_pair("numBins", &query.bins.count.to_string());
                }
                &[
                    ("binSize", query.bins.width),
                    ("binStart", query.bins.start),
                    ("binEnd", query.bins.end),
                ]
            }
        };
        for &(key, value) in numbers {
            if let Some(value) = value {
                pairs.append_pair(key, &value.to_string());
            }
        }
    }
    if url.query() == Some("") {
        url.set_query(None);
    }
    Some(url.into())
}

#[cfg(target_os = "android")]
struct Browser(fn(&str));

#[cfg(target_os = "android")]
impl gpui::Global for Browser {}

/// Installs the Android activity's browser launcher.
#[cfg(target_os = "android")]
pub fn set_website_browser(cx: &mut gpui::App, launch: fn(&str)) {
    cx.set_global(Browser(launch));
}

pub(crate) fn open_website(url: &str, cx: &gpui::App) {
    #[cfg(target_os = "android")]
    if let Some(browser) = cx.try_global::<Browser>() {
        (browser.0)(url);
        return;
    }
    cx.open_url(url);
}

type ShareLink = dyn Fn(&str) -> bool;

struct LinkSharer(Box<ShareLink>);

impl gpui::Global for LinkSharer {}

/// Registers a host action that returns true when it accepts a link to share.
#[cfg(any(test, target_os = "android", target_os = "ios"))]
pub fn set_link_sharer(cx: &mut App, launch: impl Fn(&str) -> bool + 'static) {
    cx.set_global(LinkSharer(Box::new(launch)));
}

#[derive(Clone, Copy)]
pub(crate) enum LinkAction {
    Share,
    Copy,
    Copied,
}

impl LinkAction {
    pub(crate) fn for_link(cx: &App, copied: bool) -> Self {
        if copied {
            Self::Copied
        } else if cx.try_global::<LinkSharer>().is_some() {
            Self::Share
        } else {
            Self::Copy
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Share => "Share link",
            Self::Copy => "Copy link",
            Self::Copied => "Link copied",
        }
    }

    pub(crate) fn compact_label(self) -> &'static str {
        match self {
            Self::Share => "Share",
            Self::Copy => "Copy",
            Self::Copied => "Copied",
        }
    }
}

/// Shares a website link. Returns true if the link was copied instead.
pub(crate) fn share_or_copy_website_link(url: &str, cx: &mut App) -> bool {
    if cx
        .try_global::<LinkSharer>()
        .is_some_and(|sharer| (sharer.0)(url))
    {
        return false;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(url.to_owned()));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn share_uses_the_exact_url_and_copies_if_the_host_declines(cx: &mut gpui::TestAppContext) {
        use std::{cell::RefCell, rc::Rc};

        let url = "https://www.spinorama.org/compare.html?speaker0=A%20%26%20B&version0=v2_eq&layout=paired";
        let received = Rc::new(RefCell::new(None));
        let shared = received.clone();
        cx.update(|app| {
            app.write_to_clipboard(ClipboardItem::new_string("previous contents".into()));
            set_link_sharer(app, move |url| {
                *shared.borrow_mut() = Some(url.to_owned());
                true
            });
            assert_eq!(LinkAction::for_link(app, false).label(), "Share link");
            assert!(!share_or_copy_website_link(url, app));
            assert_eq!(received.borrow().as_deref(), Some(url));
            assert_eq!(
                app.read_from_clipboard().unwrap().text().as_deref(),
                Some("previous contents")
            );

            set_link_sharer(app, |_| false);
            assert!(share_or_copy_website_link(url, app));
            assert_eq!(
                app.read_from_clipboard().unwrap().text().as_deref(),
                Some(url)
            );
        });
    }

    #[test]
    fn speaker_link_keeps_vendor_eq_version_and_the_3d_graph() {
        let fixture: Catalog = serde_json::from_str(crate::catalog::FIXTURE).unwrap();
        let speaker = fixture
            .measurements("A & B / One")
            .find(|measurement| measurement.version == "v2_eq")
            .unwrap();
        let index = GRAPH_CATALOG
            .iter()
            .position(|graph| graph.label == "SPL Horizontal Contour Normalized 3D")
            .unwrap();
        let website = speaker_url(&speaker, Some(index));
        let scheme = website.replacen(SITE, "spinorama://open/", 1);
        let link = Link::parse(website_url(&scheme).unwrap()).unwrap();
        assert_eq!(link.url.as_str(), website);
        let Destination::Speaker(product) = link.destination else {
            panic!("expected a speaker");
        };
        assert_eq!(product.speaker(&fixture), Ok((speaker, Some(index))));
    }

    #[test]
    fn headphone_link_keeps_the_harman_target_and_deviation_graph() {
        let catalog: HeadphoneCatalog = serde_json::from_str(
            r#"{"1More P50":{"brand":"1More","shape":"inear","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"}}}}"#,
        )
        .unwrap();
        let url = website_url("https://www.spinorama.org/headphones/1More%20P50/ASR/asr_eq_autoeq_score/Target%20Deviation.html").unwrap();
        let link = Link::parse(url).unwrap();
        let Destination::Headphone(product) = link.destination else {
            panic!("expected a headphone");
        };
        let (graph, full) = product.headphone(&catalog).unwrap();
        assert!(full);
        assert_eq!(graph.view, GraphView::HarmanEq);
        assert!(graph.deviation);
        assert_eq!(graph.version, "asr");
        assert_eq!(graph.url("html"), link.url.as_str());
    }

    #[test]
    fn headphone_links_open_models_with_a_slash_in_the_name() {
        let name = "KZ Castor (Harman Target/Silver)";
        let catalog: HeadphoneCatalog = serde_json::from_value(serde_json::json!({
            (name): {
                "brand": "KZ",
                "shape": "inear",
                "default_measurement": "asr",
                "measurements": {"asr": {"origin": "ASR"}}
            }
        }))
        .unwrap();
        for address in ["https://www.spinorama.org/", "spinorama://open/"] {
            for model in [
                "KZ%20Castor%20(Harman%20Target/Silver)",
                "KZ%20Castor%20(Harman%20Target%2FSilver)",
            ] {
                for (leaf, full, view) in [
                    ("index_asr.html", false, GraphView::Reference),
                    (
                        "asr_eq_autoeq_score/Target%20Deviation.html",
                        true,
                        GraphView::HarmanEq,
                    ),
                ] {
                    let url = format!("{address}headphones/{model}/ASR/{leaf}");
                    let link = Link::parse(website_url(&url).unwrap()).expect(&url);
                    let Destination::Headphone(product) = link.destination else {
                        panic!("expected a headphone for {url}");
                    };
                    let (graph, expanded) = product.headphone(&catalog).expect(&url);
                    assert_eq!(graph.name, name);
                    assert_eq!(graph.version, "asr");
                    assert_eq!(graph.view, view);
                    assert_eq!(graph.deviation, full);
                    assert_eq!(expanded, full);
                    assert!(graph.url("html").contains("Target%2FSilver"));
                }
            }
        }
    }

    #[test]
    fn value_chart_link_keeps_the_cohort_and_numeric_bounds() {
        let mut saved = SavedStatistics {
            query: Query {
                price_range: (Some(0.0), Some(1500.0)),
                score_range: (Some(4.5), Some(8.0)),
                ..Query::default()
            },
            filter: Filter {
                brand: "A & B".into(),
                shape: "bookshelves".into(),
                power: "passive".into(),
                quality: "high,medium".into(),
            },
            view: None,
        };
        let url = statistics_url(&saved).unwrap();
        let link = Link::parse(website_url(&url).unwrap()).unwrap();
        assert!(matches!(link.destination, Destination::Statistics));
        assert_eq!(statistics(&params(&link.url)), saved);
        saved.query.score_range.1 = Some(0.0);
        assert!(statistics_url(&saved).is_none());
    }

    #[test]
    fn custom_histogram_link_keeps_the_chart_type_cohort_and_bin_edges() {
        let input = "https://www.spinorama.org/statistics.html?brand=Tie&shape=bookshelves&power=passive&quality=high&view=custom&chartType=histogram&xAxis=price&yAxis=score&colorBy=type&numBins=3&binSize=50&binStart=0&binEnd=150";
        let saved = statistics(&params(&website_url(input).unwrap()));
        assert_eq!(saved.query.view, View::Custom);
        assert_eq!(saved.query.kind, crate::analytics::Kind::Histogram);
        assert_eq!(saved.query.x, Metric::Price);
        assert_eq!(saved.query.group, crate::analytics::Group::Power);
        assert_eq!(saved.query.bins.count, 3);
        assert_eq!(saved.query.bins.width, Some(50.0));
        assert_eq!(saved.query.bins.start, Some(0.0));
        assert_eq!(saved.query.bins.end, Some(150.0));
        assert_eq!(saved.filter.quality, "high");
        assert_eq!(statistics_url(&saved).as_deref(), Some(input));
    }

    #[test]
    fn website_custom_chart_link_keeps_both_log_axes_and_curve_options() {
        let input = "https://www.spinorama.org/statistics.html?brand=A+%26+B&view=custom&chartType=bar&xAxis=price&yAxis=scoreWsub&colorBy=quality&xScale=log&yScale=log&showTrendLine=true&showParetoCurve=true";
        let restored = statistics(&params(&website_url(input).unwrap()));
        assert_eq!(
            restored.query,
            Query {
                view: View::Custom,
                kind: Kind::Bar,
                x: Metric::Price,
                y: Metric::ScoreSub,
                x_scale: Scale::Log,
                y_scale: Scale::Log,
                group: Group::Quality,
                trend: true,
                pareto: true,
                ..Query::default()
            }
        );
        assert_eq!(restored.filter.brand, "A & B");
        assert_eq!(statistics_url(&restored).as_deref(), Some(input));
    }

    #[test]
    fn fixed_statistics_links_preserve_the_selected_chart_and_filters() {
        for (detail, query) in [
            (
                "distribution&subwoofer=false",
                Query {
                    view: View::Distribution,
                    ..Query::default()
                },
            ),
            (
                "distribution&subwoofer=true",
                Query {
                    view: View::Distribution,
                    subwoofer: true,
                    ..Query::default()
                },
            ),
            (
                "components&component=lfx",
                Query {
                    view: View::Components,
                    component: Metric::Lfx,
                    ..Query::default()
                },
            ),
            (
                "components&component=nbdOn",
                Query {
                    view: View::Components,
                    component: Metric::NbdOn,
                    ..Query::default()
                },
            ),
            (
                "components&component=nbdRoom",
                Query {
                    view: View::Components,
                    component: Metric::NbdRoom,
                    ..Query::default()
                },
            ),
            (
                "components&component=smoothRoom",
                Query {
                    view: View::Components,
                    component: Metric::SmoothRoom,
                    ..Query::default()
                },
            ),
        ] {
            let url = format!(
                "https://www.spinorama.org/statistics.html?brand=Tie&quality=high&view={detail}"
            );
            let saved = statistics(&params(&website_url(&url).unwrap()));
            assert_eq!(saved.query, query);
            assert_eq!(saved.filter.brand, "Tie");
            assert_eq!(saved.filter.quality, "high");
            assert_eq!(statistics_url(&saved).as_deref(), Some(url.as_str()));
        }
    }

    #[test]
    fn unrelated_addresses_cannot_be_opened_from_recovery() {
        for input in [
            "https://spinorama.org.example/index.html",
            "http://spinorama.org.example/index.html",
            "spinorama://external/index.html",
            "https://www.spinorama.org:9000/index.html",
            "http://www.spinorama.org:9000/index.html",
            "https://name@www.spinorama.org/index.html",
            "http://name:password@www.spinorama.org/index.html",
            "file:///index.html",
        ] {
            assert!(website_url(input).is_err(), "{input}");
        }
    }

    #[test]
    #[ignore = "requires a generated website with measurement catalogs"]
    fn generated_website_links_resolve_in_the_native_app() -> Result<(), Box<dyn std::error::Error>>
    {
        use std::fs::{File, read_dir};
        use std::io::{self, BufReader};
        use std::path::Path;

        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist");
        let speakers: Catalog =
            serde_json::from_reader(BufReader::new(File::open(dist.join("json/metadata.json"))?))?;
        let headphones: HeadphoneCatalog = serde_json::from_reader(BufReader::new(File::open(
            dist.join("json/headphone_metadata.json"),
        )?))?;
        let mut directories = vec![dist.clone(), dist.join("speakers"), dist.join("headphones")];
        let (mut pages, mut speaker_pages, mut headphone_pages) = (0, 0, 0);

        while let Some(directory) = directories.pop() {
            // Retry an interrupted read as a unit so no directory entries are skipped.
            let entries = loop {
                match read_dir(&directory)
                    .and_then(|entries| entries.collect::<io::Result<Vec<_>>>())
                {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    result => break result,
                }
            }
            .map_err(|error| format!("Listing {}: {error}", directory.display()))?;
            for entry in entries {
                let path = entry.path();
                if directory != dist
                    && entry
                        .file_type()
                        .map_err(|error| format!("Reading entry {}: {error}", path.display()))?
                        .is_dir()
                {
                    directories.push(path);
                    continue;
                }
                if path.extension().and_then(|ext| ext.to_str()) != Some("html") {
                    continue;
                }
                let mut url = Url::parse(SITE)?;
                url.path_segments_mut().unwrap().pop_if_empty().extend(
                    path.strip_prefix(&dist)?
                        .iter()
                        .map(|part| part.to_str().unwrap()),
                );
                let link = Link::parse(website_url(url.as_str())?)
                    .map_err(|message| format!("{url}: {message}"))?;
                match link.destination {
                    Destination::Speaker(product) => {
                        product
                            .speaker(&speakers)
                            .map_err(|message| format!("{url}: {message}"))?;
                        speaker_pages += 1;
                    }
                    Destination::Headphone(product) => {
                        product
                            .headphone(&headphones)
                            .map_err(|message| format!("{url}: {message}"))?;
                        headphone_pages += 1;
                    }
                    _ => pages += 1,
                }
            }
        }
        assert!(pages > 0 && speaker_pages > 0 && headphone_pages > 0);
        eprintln!(
            "Resolved {pages} site, {speaker_pages} speaker, and {headphone_pages} headphone pages"
        );
        Ok(())
    }
}
