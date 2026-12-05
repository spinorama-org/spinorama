use crate::catalog::{Number, SITE, reviewer_version};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(transparent)]
pub(crate) struct HeadphoneCatalog(pub(crate) BTreeMap<String, Headphone>);

#[derive(Deserialize)]
pub(crate) struct Headphone {
    pub(crate) brand: String,
    model: Option<String>,
    pub(crate) shape: String,
    #[serde(default, rename = "type")]
    pub(crate) connectivity: String,
    pub(crate) connectivity_source: Option<String>,
    price: Option<Number>,
    pub(crate) score: Option<f64>,
    pub(crate) score_eq: Option<f64>,
    pub(crate) default_measurement: String,
    pub(crate) default_eq: Option<String>,
    pub(crate) measurements: BTreeMap<String, HeadphoneMeasurement>,
    #[serde(default)]
    skip: bool,
}

#[derive(Deserialize)]
pub(crate) struct HeadphoneMeasurement {
    pub(crate) origin: String,
    #[serde(default = "unknown_quality")]
    pub(crate) quality: String,
    pub(crate) license: Option<String>,
    pub(crate) public_api: Option<bool>,
    pub(crate) review: Option<String>,
    pub(crate) reviews: Option<BTreeMap<String, String>>,
    pub(crate) review_published: Option<Number>,
    pub(crate) notes: Option<String>,
    pub(crate) specifications: Option<HeadphoneSpecifications>,
    public_graphs: Option<BTreeMap<String, Vec<String>>>,
    pub(crate) recommendation: Option<String>,
    #[serde(rename = "sensitivity_mV_94dB")]
    pub(crate) sensitivity_mv: Option<Number>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct HeadphoneSpecifications {
    pub(crate) impedance: Option<Number>,
    pub(crate) sensitivity: Option<Number>,
    pub(crate) driver_size: Option<Number>,
    pub(crate) weight: Option<Number>,
    pub(crate) noise_cancelling: Option<bool>,
    pub(crate) bluetooth_codecs: Option<Vec<String>>,
}

fn unknown_quality() -> String {
    "unknown".into()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Sort {
    #[default]
    Recent,
    Brand,
    Price,
    Score,
    ScoreEq,
}

impl Sort {
    pub(crate) const ALL: [Self; 5] = [
        Self::Recent,
        Self::Brand,
        Self::Price,
        Self::Score,
        Self::ScoreEq,
    ];

    pub(crate) fn uses_relevance(self, query: &str) -> bool {
        self == Self::Recent && !query.is_empty()
    }

    pub(crate) fn parameter(self) -> &'static str {
        match self {
            Self::Recent => "date",
            Self::Brand => "brand",
            Self::Price => "price",
            Self::Score => "score",
            Self::ScoreEq => "scoreEQ",
        }
    }

    pub(crate) fn label(self, query: &str) -> &'static str {
        match self {
            Self::Recent if self.uses_relevance(query) => "Relevance",
            Self::Recent => "Review date",
            Self::Brand => "Brand and model",
            Self::Price => "Price",
            Self::Score => "Score",
            Self::ScoreEq => "Score with EQ",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Facet {
    Brand,
    Category,
    Connectivity,
    Reviewer,
}

impl Facet {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Brand => "Brand",
            Self::Category => "Category",
            Self::Connectivity => "Connectivity",
            Self::Reviewer => "Reviewer",
        }
    }

    pub(crate) fn parameter(self) -> &'static str {
        match self {
            Self::Brand => "brand",
            Self::Category => "shape",
            Self::Connectivity => "power",
            Self::Reviewer => "reviewer",
        }
    }

    pub(crate) fn display(self, value: &str) -> String {
        match (self, value) {
            (Self::Category, "over-ear") => "Over-ear".into(),
            (Self::Category, "on-ear") => "On-ear".into(),
            (Self::Category, "in-ear") => "In-ear (IEM)".into(),
            (Self::Category, "earbud") => "Earbud".into(),
            (Self::Connectivity, "wired") => "Wired".into(),
            (Self::Connectivity, "wireless") => "Wireless".into(),
            (Self::Connectivity, "hybrid") => "Hybrid".into(),
            (Self::Reviewer, _) => crate::speaker_search::reviewer_label(value),
            _ => value.into(),
        }
    }

    pub(crate) fn values(self, headphone: &Headphone) -> impl Iterator<Item = Cow<'_, str>> {
        let product = match self {
            Self::Brand => Some(headphone.brand.as_str()),
            Self::Category => Some(headphone.shape.as_str()),
            Self::Connectivity => Some(headphone.connectivity.as_str()),
            _ => None,
        };
        product
            .into_iter()
            .map(Cow::Borrowed)
            .chain(
                headphone
                    .measurements
                    .iter()
                    .filter(move |_| self == Self::Reviewer)
                    .map(|(version, measurement)| {
                        if measurement.origin.eq_ignore_ascii_case("Misc")
                            && version.starts_with("misc-")
                        {
                            Cow::Owned(reviewer_version(version))
                        } else {
                            Cow::Borrowed(measurement.origin.as_str())
                        }
                    }),
            )
            .filter(|value| !value.is_empty())
    }

    pub(crate) fn matches(self, headphone: &Headphone, value: &str) -> bool {
        value.is_empty()
            || match self {
                Self::Category => headphone.shape == value,
                Self::Connectivity => headphone.connectivity == value,
                Self::Brand => headphone.brand.eq_ignore_ascii_case(value),
                Self::Reviewer => headphone.measurements.iter().any(|(version, measurement)| {
                    measurement.origin.eq_ignore_ascii_case(value)
                        || reviewer_version(version).eq_ignore_ascii_case(value)
                }),
            }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GraphView {
    #[default]
    Reference,
    TargetEq,
    HarmanEq,
}

impl GraphView {
    pub(crate) const ALL: [Self; 3] = [Self::Reference, Self::TargetEq, Self::HarmanEq];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Reference => "Reference",
            Self::TargetEq => "EQ for target",
            Self::HarmanEq => "EQ for Harman",
        }
    }

    pub(crate) fn eq_key(self) -> Option<&'static str> {
        match self {
            Self::Reference => None,
            Self::TargetEq => Some("autoeq_flat"),
            Self::HarmanEq => Some("autoeq_score"),
        }
    }

    pub(crate) fn graph_name(self, deviation: bool) -> &'static str {
        if deviation {
            "Target Deviation"
        } else if self == Self::Reference {
            "Frequency Response Compensated"
        } else {
            "Frequency Response"
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct HeadphoneGraphKind {
    pub(crate) view: GraphView,
    pub(crate) deviation: bool,
}

impl HeadphoneGraphKind {
    pub(crate) fn label(self) -> String {
        let quantity = if self.deviation {
            "Target deviation"
        } else {
            "Frequency response"
        };
        format!("{} · {quantity}", self.view.label())
    }
}

impl HeadphoneMeasurement {
    pub(crate) fn has_public_graphs(&self) -> Option<bool> {
        Some(
            self.public_graphs
                .as_ref()?
                .values()
                .any(|graphs| !graphs.is_empty()),
        )
    }

    pub(crate) fn public_graph(&self, view: GraphView, deviation: bool) -> Option<bool> {
        let view_key = view.eq_key().unwrap_or("reference");
        let name = view.graph_name(deviation);
        Some(
            self.public_graphs
                .as_ref()?
                .get(view_key)
                .is_some_and(|graphs| graphs.iter().any(|graph| graph == name)),
        )
    }

    pub(crate) fn preferred_public_graph(
        &self,
        view: GraphView,
        deviation: bool,
    ) -> Option<(GraphView, bool)> {
        [(view, deviation), (view, !deviation)]
            .into_iter()
            .chain(
                GraphView::ALL
                    .into_iter()
                    .flat_map(|view| [(view, false), (view, true)]),
            )
            .find(|&(view, deviation)| self.public_graph(view, deviation) == Some(true))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HeadphoneGraph {
    pub(crate) name: String,
    pub(crate) origin: String,
    pub(crate) version: String,
    pub(crate) view: GraphView,
    pub(crate) deviation: bool,
}

impl HeadphoneGraph {
    pub(crate) fn kind(&self) -> HeadphoneGraphKind {
        HeadphoneGraphKind {
            view: self.view,
            deviation: self.deviation,
        }
    }

    pub(crate) fn url(&self, extension: &str) -> String {
        use urlencoding::encode;
        let version = self.view.eq_key().map_or_else(
            || self.version.clone(),
            |key| format!("{}_eq_{key}", self.version),
        );
        format!(
            "{SITE}headphones/{}/{}/{}/{}.{extension}",
            encode(&self.name),
            encode(&self.origin),
            encode(&version),
            encode(self.view.graph_name(self.deviation)),
        )
    }
}

impl HeadphoneCatalog {
    pub(crate) fn allows_public_figure(&self, graph: &HeadphoneGraph) -> bool {
        self.0
            .get(&graph.name)
            .and_then(|headphone| headphone.measurements.get(&graph.version))
            .is_some_and(|measurement| {
                measurement.origin == graph.origin
                    && measurement.public_api != Some(false)
                    && measurement.public_graph(graph.view, graph.deviation) != Some(false)
            })
    }

    /// Licence-restricted (`public_api = false`) measurement lookup;
    /// unknown products/versions are not restricted.
    pub(crate) fn measurement_is_restricted(&self, name: &str, version: &str) -> bool {
        let base = version.split("_eq").next().unwrap_or(version);
        self.0
            .get(name)
            .and_then(|headphone| headphone.measurements.get(base))
            .is_some_and(|measurement| measurement.public_api == Some(false))
    }

    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let catalog: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if !catalog
            .entries()
            .any(|(_, headphone)| !headphone.measurements.is_empty())
        {
            return Err("The headphone catalog has no measurements.".into());
        }
        Ok(catalog)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&str, &Headphone)> {
        self.0
            .iter()
            .filter_map(|(name, headphone)| (!headphone.skip).then_some((name.as_str(), headphone)))
    }

    pub(crate) fn search_fields(&self) -> impl Iterator<Item = (&str, [&str; 4])> {
        self.entries().map(|(name, headphone)| {
            let model = headphone
                .model
                .as_deref()
                .unwrap_or_else(|| crate::catalog_search::model_from_name(name, &headphone.brand));
            (
                name,
                [
                    headphone.brand.as_str(),
                    model,
                    &headphone.connectivity,
                    &headphone.shape,
                ],
            )
        })
    }
}

pub(crate) fn headphone_target(shape: &str) -> (&'static str, &'static str) {
    if matches!(shape, "in-ear" | "earbud") {
        (
            "Harman in-ear 2019",
            include_str!("../assets/targets/Harman in-ear 2019.csv"),
        )
    } else {
        (
            "Harman over-ear 2018",
            include_str!("../assets/targets/Harman over-ear 2018.csv"),
        )
    }
}

impl Headphone {
    pub(crate) fn has_quality(&self, quality: &str) -> bool {
        self.measurements.values().any(|measurement| {
            let value = &measurement.quality;
            if value.is_empty() || value == "?" {
                quality == "Unknown"
            } else {
                value.eq_ignore_ascii_case(quality)
            }
        })
    }

    pub(crate) fn price(&self) -> Option<f64> {
        self.price.as_ref()?.value()
    }

    pub(crate) fn sort_value(&self, sort: Sort) -> f64 {
        match sort {
            Sort::Recent => self
                .measurements
                .values()
                .filter_map(|measurement| measurement.review_published.as_ref()?.value())
                .fold(19700101.0, f64::max),
            Sort::Brand => 0.0,
            Sort::Price => self.price().unwrap_or(-1.0),
            Sort::Score => self.score.unwrap_or(-10.0),
            Sort::ScoreEq => self.score_eq.unwrap_or(-10.0),
        }
    }

    pub(crate) fn target(&self) -> &'static str {
        headphone_target(&self.shape).0
    }
}
