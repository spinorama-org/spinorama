use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

pub(crate) const SITE: &str = "https://www.spinorama.org/";

#[derive(Debug, Default, Deserialize)]
#[serde(transparent)]
pub(crate) struct Catalog(BTreeMap<String, Speaker>);

#[derive(Debug, Deserialize)]
struct Speaker {
    #[serde(default)]
    brand: String,
    model: Option<String>,
    #[serde(default)]
    shape: String,
    #[serde(default, rename = "type")]
    power: String,
    amount: Option<String>,
    price: Option<Number>,
    #[serde(default)]
    default_measurement: String,
    #[serde(default)]
    measurements: BTreeMap<String, Measurement>,
    #[serde(default)]
    nearest: Vec<(f64, String)>,
}

#[derive(Debug, Deserialize)]
struct Measurement {
    origin: String,
    #[serde(default)]
    quality: String,
    #[serde(default)]
    format: String,
    license: Option<String>,
    public_api: Option<bool>,
    review: Option<String>,
    review_published: Option<Number>,
    reviews: Option<BTreeMap<String, String>>,
    notes: Option<String>,
    extras: Option<Extras>,
    pref_rating: Option<Rating>,
    pref_rating_eq: Option<Rating>,
    scaled_pref_rating: Option<ScaledRating>,
    estimates: Option<Estimates>,
    computed_sensitivity: Option<Sensitivity>,
    sensitivity: Option<Sensitivity>,
    specifications: Option<Specifications>,
    plot_images: Option<PlotImages>,
}

#[derive(Debug, Deserialize)]
struct Extras {
    is_equed: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct PlotImages {
    reference: Vec<String>,
    eq: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ScaledRating {
    scaled_pref_score: Option<Number>,
    scaled_lfx_hz: Option<Number>,
    scaled_flatness: Option<Number>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Number {
    Numeric(f64),
    Text(String),
}

impl Number {
    pub(crate) fn value(&self) -> Option<f64> {
        let number = match self {
            Self::Numeric(number) => *number,
            Self::Text(text) => text.trim().parse().ok()?,
        };
        number.is_finite().then_some(number)
    }
}

pub(crate) fn measurement_reviews<'a>(
    review: Option<&'a str>,
    named: Option<&'a BTreeMap<String, String>>,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    let review = review
        .filter(|url| !named.is_some_and(|links| links.values().any(|named_url| named_url == url)));
    named
        .into_iter()
        .flat_map(|links| links.iter())
        .map(|(reviewer, url)| (reviewer.as_str(), url.as_str()))
        .chain(review.map(|url| ("", url)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct Rating {
    pub(crate) pref_score: Option<f64>,
    pub(crate) pref_score_wsub: Option<f64>,
    pub(crate) lfx_hz: Option<f64>,
    pub(crate) lfq: Option<f64>,
    pub(crate) nbd_on_axis: Option<f64>,
    pub(crate) nbd_listening_window: Option<f64>,
    pub(crate) nbd_sound_power: Option<f64>,
    pub(crate) nbd_pred_in_room: Option<f64>,
    pub(crate) sm_sound_power: Option<f64>,
    pub(crate) sm_pred_in_room: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Estimates {
    #[serde(rename = "ref_3dB")]
    pub(crate) f3: Option<f64>,
    #[serde(rename = "ref_6dB")]
    pub(crate) f6: Option<f64>,
    pub(crate) ref_band: Option<f64>,
    pub(crate) ref_level: Option<f64>,
    pub(crate) ref_from: Option<f64>,
    pub(crate) ref_to: Option<f64>,
    #[serde(alias = "dir_horizontal_p")]
    pub(crate) directivity_horizontal_pos: Option<f64>,
    #[serde(alias = "dir_horizontal_m")]
    pub(crate) directivity_horizontal_neg: Option<f64>,
    #[serde(alias = "dir_vertical_p")]
    pub(crate) directivity_vertical_pos: Option<f64>,
    #[serde(alias = "dir_vertical_m")]
    pub(crate) directivity_vertical_neg: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Sensitivity {
    computed: Option<f64>,
    sensitivity_1m: Option<Number>,
    distance: Option<f64>,
}

/// Sensitivity values as presented on the website Data & EQ tab:
/// declared (company) value and measured values with provenance.
#[derive(Clone, Copy, Default)]
pub(crate) struct SensitivityDetail {
    pub(crate) company: Option<f64>,
    pub(crate) measured_1m: Option<f64>,
    pub(crate) measured: Option<f64>,
    pub(crate) distance_m: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Specifications {
    dispersion: Option<Dispersion>,
    sensitivity: Option<Number>,
    impedance: Option<Number>,
    weight: Option<Number>,
    size: Option<Size>,
    #[serde(rename = "SPL")]
    spl: Option<Spl>,
}

#[derive(Debug, Deserialize)]
struct Dispersion {
    horizontal: Option<Number>,
    vertical: Option<Number>,
}

#[derive(Debug, Deserialize)]
struct Spl {
    peak: Option<Number>,
    max: Option<Number>,
    continuous: Option<Number>,
}

#[derive(Debug, Deserialize)]
struct Size {
    width: Option<Number>,
    height: Option<Number>,
    depth: Option<Number>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Metric {
    Price,
    #[default]
    Score,
    ScoreSub,
    ScoreEq,
    ScoreEqSub,
    Lfx,
    F3,
    F6,
    Flatness,
    Sensitivity,
    Impedance,
    Weight,
    Width,
    Height,
    Depth,
    PeakSpl,
    NbdOn,
    NbdRoom,
    SmoothRoom,
}

impl Metric {
    pub(crate) const CUSTOM: &[Self] = &[
        Self::Price,
        Self::Score,
        Self::ScoreSub,
        Self::ScoreEq,
        Self::ScoreEqSub,
        Self::Lfx,
        Self::Sensitivity,
        Self::Impedance,
        Self::F3,
        Self::F6,
        Self::Flatness,
        Self::NbdOn,
        Self::NbdRoom,
        Self::SmoothRoom,
        Self::Weight,
        Self::Width,
        Self::Height,
        Self::Depth,
    ];
    pub(crate) const SCORES: [Self; 4] =
        [Self::Score, Self::ScoreSub, Self::ScoreEq, Self::ScoreEqSub];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Price => "Price each (USD)",
            Self::Score => "Preference score",
            Self::ScoreSub => "Score with sub",
            Self::ScoreEq => "Score with EQ",
            Self::ScoreEqSub => "Score with EQ and sub",
            Self::Lfx => "LFX (Hz)",
            Self::F3 => "F3 (Hz)",
            Self::F6 => "F6 (Hz)",
            Self::Flatness => "Flatness (dB)",
            Self::Sensitivity => "Sensitivity (dB)",
            Self::Impedance => "Impedance (Ω)",
            Self::Weight => "Weight (kg)",
            Self::Width => "Width (mm)",
            Self::Height => "Height (mm)",
            Self::Depth => "Depth (mm)",
            Self::PeakSpl => "Peak SPL (dB)",
            Self::NbdOn => "On-axis narrow-band deviation",
            Self::NbdRoom => "In-room narrow-band deviation",
            Self::SmoothRoom => "In-room smoothness",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Summary<'a> {
    pub(crate) name: &'a str,
    pub(crate) brand: &'a str,
    pub(crate) shape: &'a str,
    pub(crate) power: &'a str,
    pub(crate) quality: &'a str,
    speaker: &'a Speaker,
    measurement: &'a Measurement,
}

impl Summary<'_> {
    /// Website ranking-table cells: review origins plus, per
    /// measurement version, -3dB / flatness / scores. The boolean
    /// marks the default measurement (bold on the website).
    pub(crate) fn ranking_cells(
        self,
        meaningful: bool,
    ) -> (Vec<MeasurementRef>, Vec<(bool, [String; 6])>) {
        let number = |value: Option<f64>| {
            value.map_or_else(|| "—".to_string(), |value| format!("{value:.1}"))
        };
        let score = |value: Option<f64>| {
            if meaningful {
                number(value)
            } else {
                "—".to_string()
            }
        };
        let mut reviews = Vec::new();
        let versions = self
            .speaker
            .measurements
            .iter()
            .map(|(version, measurement)| {
                reviews.push(MeasurementRef {
                    speaker: self.name.to_owned(),
                    origin: measurement.origin.clone(),
                    version: version.clone(),
                });
                let estimates = measurement.estimates.as_ref();
                let f3 = estimates.and_then(|estimates| estimates.f3);
                let flat = estimates.and_then(|estimates| estimates.ref_band);
                let rating = measurement.pref_rating.as_ref();
                let rating_eq = measurement.pref_rating_eq.as_ref();
                (
                    version == &self.speaker.default_measurement,
                    [
                        f3.map_or_else(|| "***".to_string(), |v| format!("{v:.0}Hz")),
                        flat.map_or_else(|| "***".to_string(), |v| format!("±{v:.1}dB")),
                        score(rating.and_then(|rating| rating.pref_score)),
                        score(rating.and_then(|rating| rating.pref_score_wsub)),
                        score(rating_eq.and_then(|rating| rating.pref_score)),
                        score(rating_eq.and_then(|rating| rating.pref_score_wsub)),
                    ],
                )
            })
            .collect();
        (reviews, versions)
    }

    pub(crate) fn measurement_count(self) -> usize {
        self.speaker.measurements.len()
    }

    pub(crate) fn has_quality(self, quality: &str) -> bool {
        self.speaker.measurements.values().any(|measurement| {
            let measured = measurement.quality.as_str();
            let measured = if measured.is_empty() || measured == "?" {
                "unknown"
            } else {
                measured
            };
            measured.eq_ignore_ascii_case(quality)
        })
    }

    pub(crate) fn value(self, metric: Metric) -> Option<f64> {
        let m = self.measurement;
        let rate = m.pref_rating.as_ref();
        let eq = m.pref_rating_eq.as_ref();
        let estimates = m.estimates.as_ref();
        let value = match metric {
            Metric::Price => {
                let price = self.speaker.price.as_ref()?.value()?;
                Some(
                    if matches!(self.speaker.amount.as_deref(), None | Some("" | "pair")) {
                        price / 2.0
                    } else {
                        price
                    },
                )
            }
            Metric::Score => rate?.pref_score,
            Metric::ScoreSub => rate?.pref_score_wsub,
            Metric::ScoreEq => eq?.pref_score,
            Metric::ScoreEqSub => eq?.pref_score_wsub,
            Metric::Lfx => rate?.lfx_hz,
            Metric::F3 => estimates?.f3,
            Metric::F6 => estimates?.f6,
            Metric::Flatness => estimates?.ref_band,
            Metric::Sensitivity => {
                m.computed_sensitivity
                    .as_ref()
                    .or(m.sensitivity.as_ref())?
                    .computed
            }
            Metric::Weight => self.specification_value(metric),
            Metric::Impedance
            | Metric::Width
            | Metric::Height
            | Metric::Depth
            | Metric::PeakSpl => self.specification_value(metric).map(f64::trunc),
            Metric::NbdOn => rate?.nbd_on_axis,
            Metric::NbdRoom => rate?.nbd_pred_in_room,
            Metric::SmoothRoom => rate?.sm_pred_in_room,
        }?;
        value.is_finite().then_some(value)
    }

    pub(crate) fn score_is_meaningful(self) -> bool {
        matches!(
            self.shape,
            "floorstanders" | "bookshelves" | "center" | "columns" | "liveportable" | "cinema"
        )
    }
}

impl<'a> Summary<'a> {
    pub(crate) fn listed_price(self) -> Option<(f64, Option<&'a str>)> {
        Some((
            self.speaker.price.as_ref()?.value()?,
            self.speaker.amount.as_deref(),
        ))
    }

    pub(crate) fn reviewers(self) -> impl Iterator<Item = Cow<'a, str>> {
        self.speaker
            .measurements
            .iter()
            .map(|(version, measurement)| {
                if measurement.origin.eq_ignore_ascii_case("Misc") && version.starts_with("misc-") {
                    Cow::Owned(reviewer_version(version))
                } else {
                    Cow::Borrowed(measurement.origin.as_str())
                }
            })
    }

    pub(crate) fn has_reviewer(self, reviewer: &str) -> bool {
        self.speaker
            .measurements
            .iter()
            .any(|(version, measurement)| {
                measurement.origin.eq_ignore_ascii_case(reviewer)
                    || reviewer_version(version).eq_ignore_ascii_case(reviewer)
            })
    }

    pub(crate) fn latest_review_date(self) -> f64 {
        self.speaker
            .measurements
            .values()
            .filter_map(|measurement| measurement.review_published.as_ref()?.value())
            .fold(19_700_101.0, f64::max)
    }

    pub(crate) fn review_date(self) -> Option<f64> {
        self.measurement.review_published.as_ref()?.value()
    }

    pub(crate) fn origin(self) -> &'a str {
        let origin = &self.measurement.origin;
        origin.strip_prefix("Vendors-").unwrap_or(origin)
    }

    pub(crate) fn format(self) -> &'a str {
        &self.measurement.format
    }

    pub(crate) fn license(self) -> Option<&'a str> {
        self.measurement.license.as_deref()
    }

    /// Licence-restricted (`public_api = false`): colour traces come
    /// from the authenticated app API and the window is excluded
    /// from screen capture while this measurement is displayed.
    pub(crate) fn is_restricted(self) -> bool {
        self.measurement.public_api == Some(false)
    }

    pub(crate) fn notes(self) -> Option<&'a str> {
        self.measurement
            .notes
            .as_deref()
            .filter(|notes| !notes.is_empty())
    }

    pub(crate) fn review_links(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        measurement_reviews(
            self.measurement.review.as_deref(),
            self.measurement.reviews.as_ref(),
        )
    }

    pub(crate) fn model(self) -> Option<&'a str> {
        self.speaker.model.as_deref()
    }

    pub(crate) fn spl_ratings(self) -> impl Iterator<Item = (&'static str, f64)> {
        self.measurement
            .specifications
            .as_ref()
            .and_then(|spec| spec.spl.as_ref())
            .into_iter()
            .flat_map(|spl| {
                [
                    ("Peak SPL", &spl.peak),
                    ("Max SPL", &spl.max),
                    ("Continuous SPL", &spl.continuous),
                ]
            })
            .filter_map(|(label, value)| Some((label, value.as_ref()?.value()?)))
    }

    pub(crate) fn card_icon_levels(self) -> [u8; 3] {
        let scaled = self.measurement.scaled_pref_rating.as_ref();
        [
            scaled.and_then(|value| value.scaled_pref_score.as_ref()),
            scaled.and_then(|value| value.scaled_lfx_hz.as_ref()),
            scaled.and_then(|value| value.scaled_flatness.as_ref()),
        ]
        .map(|value| {
            let value = value.and_then(Number::value).unwrap_or_default().trunc();
            [30.0, 60.0, 90.0]
                .into_iter()
                .filter(|limit| value > *limit)
                .count() as u8
        })
    }

    /// Card sensitivity as on the website (`get_sensitivity`):
    /// declared specification first, then computed sensitivity.
    pub(crate) fn card_sensitivity(self) -> Option<f64> {
        if let Some(value) = self
            .measurement
            .specifications
            .as_ref()
            .and_then(|specs| specs.sensitivity.as_ref())
            .and_then(Number::value)
            .filter(|value| *value != 0.0)
        {
            return Some(value);
        }
        self.sensitivity_at_one_meter()
            .or_else(|| self.value(Metric::Sensitivity))
            .filter(|value| *value != 0.0)
    }

    /// True when the measurement was already processed with an
    /// equalizer (`extras.is_equed` in the metadata).
    pub(crate) fn is_equed(self) -> bool {
        self.measurement
            .extras
            .as_ref()
            .and_then(|extras| extras.is_equed)
            .unwrap_or(false)
    }

    pub(crate) fn estimates(self) -> Option<&'a Estimates> {
        self.measurement.estimates.as_ref()
    }

    pub(crate) fn rating(self) -> Option<&'a Rating> {
        self.measurement.pref_rating.as_ref()
    }

    pub(crate) fn rating_eq(self) -> Option<&'a Rating> {
        self.measurement.pref_rating_eq.as_ref()
    }

    pub(crate) fn dispersion(self) -> Option<(f64, f64)> {
        let dispersion = self
            .measurement
            .specifications
            .as_ref()?
            .dispersion
            .as_ref()?;
        Some((
            dispersion.horizontal.as_ref().and_then(Number::value)?,
            dispersion.vertical.as_ref().and_then(Number::value)?,
        ))
    }

    pub(crate) fn sensitivity_detail(self) -> SensitivityDetail {
        let data = self
            .measurement
            .computed_sensitivity
            .as_ref()
            .or(self.measurement.sensitivity.as_ref());
        SensitivityDetail {
            company: self
                .measurement
                .specifications
                .as_ref()
                .and_then(|specs| specs.sensitivity.as_ref())
                .and_then(Number::value)
                .filter(|value| *value != 0.0),
            measured_1m: data
                .and_then(|data| data.sensitivity_1m.as_ref())
                .and_then(Number::value),
            measured: data.and_then(|data| data.computed),
            distance_m: data.and_then(|data| data.distance),
        }
    }

    pub(crate) fn sensitivity_at_one_meter(self) -> Option<f64> {
        self.measurement
            .computed_sensitivity
            .as_ref()
            .or(self.measurement.sensitivity.as_ref())?
            .sensitivity_1m
            .as_ref()?
            .value()
    }

    pub(crate) fn search_range_value(self, metric: Metric) -> Option<f64> {
        match metric {
            Metric::Sensitivity => self
                .sensitivity_at_one_meter()
                .or_else(|| self.value(metric)),
            Metric::Lfx | Metric::Weight => self.value(metric).map(f64::trunc),
            _ => self.value(metric),
        }
    }

    pub(crate) fn sorted_size_value(self, metric: Metric) -> Option<f64> {
        match self.specification(metric)? {
            Number::Numeric(value) if value.is_finite() => Some(*value),
            _ => None,
        }
    }

    pub(crate) fn specification_value(self, metric: Metric) -> Option<f64> {
        self.specification(metric)?.value()
    }

    fn specification(self, metric: Metric) -> Option<&'a Number> {
        let spec = self.measurement.specifications.as_ref()?;
        match metric {
            Metric::Weight => spec.weight.as_ref(),
            Metric::Width => spec.size.as_ref()?.width.as_ref(),
            Metric::Height => spec.size.as_ref()?.height.as_ref(),
            Metric::Depth => spec.size.as_ref()?.depth.as_ref(),
            Metric::Impedance => spec.impedance.as_ref(),
            Metric::PeakSpl => spec.spl.as_ref()?.peak.as_ref(),
            _ => None,
        }
    }
}

pub(crate) fn reviewer_version(version: &str) -> String {
    ["misc-", "-sealed", "-ported", "-vertical", "-horizontal"]
        .into_iter()
        .fold(version.to_ascii_lowercase(), |name, modifier| {
            name.replacen(modifier, "", 1)
        })
}

pub(crate) fn source_name(origin: &str) -> &str {
    let origin = origin.strip_prefix("Vendors-").unwrap_or(origin);
    match origin.to_ascii_lowercase().as_str() {
        "asr" => "Audio Science Review",
        "erinsaudiocorner" => "Erin's Audio Corner",
        "napilopez" => "Napilopez",
        "speakerdata2034" => "SpeakerData2034",
        "archimago" => "Archimago",
        "audioxpress" => "AudioXPress",
        "audioholics" => "Audioholics",
        "soundstageultra" => "SoundStage! Ultra",
        "sr" => "Sound & Recording",
        "pp" => "Production Partner",
        "nuyes" => "Nuyes",
        _ => origin,
    }
}

pub(crate) fn origin_label<'a>(origin: &'a str, version: &'a str, compact: bool) -> &'a str {
    if origin.eq_ignore_ascii_case("misc") {
        return version.strip_prefix("misc-").unwrap_or(version);
    }
    let name = source_name(origin);
    if !compact {
        return name;
    }
    match name {
        "Audio Science Review" => "ASR",
        "Erin's Audio Corner" => "EAC",
        "SpeakerData2034" => "SPD",
        "SoundStage! Ultra" => "SSU",
        "Sound & Recording" => "S&R",
        "Production Partner" => "PP",
        _ => name,
    }
}

pub(crate) fn version_label(version: &str) -> String {
    let version = version.strip_prefix("misc-").unwrap_or(version);
    let (reference, eq) = version
        .strip_suffix("_eq")
        .map_or((version, false), |reference| (reference, true));
    let label = reference
        .replace("no-grille", "Grille off")
        .replace("grille-on", "Grille on")
        .replace("short-port", "Short port")
        .replace("long-port", "Long port")
        .replace("pattern-", "")
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| match part {
            "bassreflex" => "Bass reflex".to_owned(),
            "fullrange" => "Full range".to_owned(),
            "lowcut" => "Low cut".to_owned(),
            "klippel" => "Klippel".to_owned(),
            "gll" => "GLL".to_owned(),
            "asr" => "ASR".to_owned(),
            "eac" => "EAC".to_owned(),
            "qa" => "QA".to_owned(),
            _ if part.contains('x')
                && part.split('x').all(|angle| angle.parse::<u16>().is_ok()) =>
            {
                part.split('x')
                    .map(|angle| format!("{angle}°"))
                    .collect::<Vec<_>>()
                    .join(" × ")
            }
            _ => {
                let mut characters = part.chars();
                let mut name = String::new();
                if let Some(first) = characters.next() {
                    name.extend(first.to_uppercase());
                    name.push_str(characters.as_str());
                }
                name
            }
        })
        .collect::<Vec<_>>()
        .join(" · ");
    if eq {
        format!("{label} · With EQ")
    } else {
        label
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MeasurementRef {
    pub(crate) speaker: String,
    pub(crate) origin: String,
    pub(crate) version: String,
}

impl MeasurementRef {
    pub(crate) fn image_origin(&self) -> &str {
        self.origin.strip_prefix("Vendors-").unwrap_or(&self.origin)
    }

    pub(crate) fn label(&self) -> String {
        let origin = origin_label(&self.origin, &self.version, false);
        if self.origin.eq_ignore_ascii_case("misc") {
            return version_label(&self.version);
        }
        format!("{origin} · {}", version_label(&self.version))
    }
}

/// Normalizes a measurement license string or URL into a compact header tag.
/// Returns `None` when the license is absent or `"unknown"`.
pub(crate) fn short_license_tag(raw: Option<&str>, origin: &str) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("unknown") {
        return None;
    }
    if let Some((_, rest)) = raw.split_once("creativecommons.org/licenses/") {
        let parts: Vec<&str> = rest
            .split('/')
            .filter(|segment| !segment.is_empty())
            .take(2)
            .collect();
        if !parts.is_empty() {
            return Some(format!("CC-{}", parts.join("-").to_ascii_uppercase()));
        }
        return Some("CC".into());
    }
    if raw.starts_with("http://") || raw.starts_with("https://") {
        if raw.ends_with("measurement-license.txt") && origin.eq_ignore_ascii_case("ASR") {
            return Some("CC-BY-NC-SA-4.0".into());
        }
        return Some("license".into());
    }
    let normalized = raw.split_whitespace().collect::<Vec<_>>().join("-");
    (!normalized.is_empty()).then_some(normalized)
}

/// Formats a compact two-line measurement title:
/// - Line 1: `<graph_label> <speaker_name>`
/// - Line 2: `<version> @<owner> [@<license>] [<date>]`
pub(crate) fn format_measurement_title(
    graph_label: &str,
    measurement: &MeasurementRef,
    catalog: Option<&Catalog>,
) -> (String, String) {
    let line1 = if measurement.speaker.is_empty() {
        graph_label.to_owned()
    } else {
        format!("{graph_label} {}", measurement.speaker)
    };
    let mut parts = Vec::with_capacity(4);
    if !measurement.version.is_empty() {
        parts.push(measurement.version.clone());
    }
    let owner = if measurement.origin.eq_ignore_ascii_case("misc") {
        measurement
            .version
            .strip_prefix("misc-")
            .unwrap_or(&measurement.version)
    } else {
        measurement.image_origin()
    };
    if !owner.is_empty() {
        parts.push(format!("@{owner}"));
    }
    if let Some(summary) = catalog
        .and_then(|c| c.measurement_summary(&measurement.speaker, Some(&measurement.version)))
    {
        if let Some(license) = short_license_tag(summary.license(), &measurement.origin) {
            parts.push(format!("@{license}"));
        }
        if let Some(date) = summary.review_date()
            && date >= 19_000_101.0
        {
            parts.push(format!("{date:.0}"));
        }
    }
    (line1, parts.join(" "))
}

impl Catalog {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let catalog: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if catalog.names().next().is_none() {
            return Err("The speaker catalog has no measurements.".into());
        }
        Ok(catalog)
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .filter(|(_, record)| !record.measurements.is_empty())
            .map(|(name, _)| name.as_str())
    }

    pub(crate) fn search_fields(&self) -> impl Iterator<Item = (&str, [&str; 4])> {
        self.0.iter().map(|(name, speaker)| {
            let model = speaker
                .model
                .as_deref()
                .unwrap_or_else(|| crate::catalog_search::model_from_name(name, &speaker.brand));
            (
                name.as_str(),
                [
                    speaker.brand.as_str(),
                    model,
                    &speaker.power,
                    &speaker.shape,
                ],
            )
        })
    }

    pub(crate) fn summaries(&self) -> impl Iterator<Item = Summary<'_>> {
        self.0.iter().filter_map(|(name, speaker)| {
            let measurement = speaker.measurements.get(&speaker.default_measurement)?;
            Some(Summary {
                name,
                brand: &speaker.brand,
                shape: &speaker.shape,
                power: &speaker.power,
                quality: &measurement.quality,
                speaker,
                measurement,
            })
        })
    }

    pub(crate) fn measurement_summary(
        &self,
        name: &str,
        version: Option<&str>,
    ) -> Option<Summary<'_>> {
        let (name, speaker) = self.0.get_key_value(name)?;
        let version = version.unwrap_or(&speaker.default_measurement);
        let measurement = speaker.measurements.get(version).or_else(|| {
            version
                .strip_suffix("_eq")
                .and_then(|base| speaker.measurements.get(base))
        })?;
        Some(Summary {
            name,
            brand: &speaker.brand,
            shape: &speaker.shape,
            power: &speaker.power,
            quality: &measurement.quality,
            speaker,
            measurement,
        })
    }

    pub(crate) fn has_public_figure_source(&self, reference: &MeasurementRef) -> bool {
        self.measurement_summary(&reference.speaker, Some(&reference.version))
            .is_some_and(|summary| {
                summary.measurement.origin == reference.origin && !summary.is_restricted()
            })
    }

    pub(crate) fn measurement_is_restricted(&self, name: &str, version: &str) -> bool {
        self.measurement_summary(name, Some(version))
            .is_some_and(Summary::is_restricted)
    }

    pub(crate) fn default_measurement(&self, name: &str) -> Option<MeasurementRef> {
        let speaker = self.0.get(name)?;
        let (version, measurement) = speaker
            .measurements
            .get_key_value(&speaker.default_measurement)
            .or_else(|| speaker.measurements.first_key_value())?;
        Some(MeasurementRef {
            speaker: name.into(),
            origin: measurement.origin.clone(),
            version: version.clone(),
        })
    }

    pub(crate) fn published_measurements(
        &self,
        name: &str,
    ) -> impl Iterator<Item = MeasurementRef> + '_ {
        self.0
            .get_key_value(name)
            .into_iter()
            .flat_map(|(name, speaker)| {
                speaker
                    .measurements
                    .iter()
                    .map(move |(version, measurement)| MeasurementRef {
                        speaker: name.clone(),
                        origin: measurement.origin.clone(),
                        version: version.clone(),
                    })
            })
    }

    pub(crate) fn measurements(&self, name: &str) -> impl Iterator<Item = MeasurementRef> + '_ {
        self.published_measurements(name).flat_map(|source| {
            // Graph availability is resolved separately for the EQ variant.
            let eq = MeasurementRef {
                version: format!("{}_eq", source.version),
                ..source.clone()
            };
            [source, eq]
        })
    }

    pub(crate) fn plot_images(&self, selected: &MeasurementRef) -> Option<&[String]> {
        let measurements = &self.0.get(&selected.speaker)?.measurements;
        let (measurement, eq) = match measurements.get(&selected.version) {
            Some(measurement) => (measurement, false),
            None => (
                measurements.get(selected.version.strip_suffix("_eq")?)?,
                true,
            ),
        };
        if measurement.origin != selected.origin {
            return None;
        }
        let images = measurement.plot_images.as_ref()?;
        Some(if eq { &images.eq } else { &images.reference })
    }

    pub(crate) fn has_eq_graphs(&self, selected: &MeasurementRef) -> bool {
        let base = selected
            .version
            .strip_suffix("_eq")
            .unwrap_or(&selected.version);
        self.0
            .get(&selected.speaker)
            .and_then(|speaker| speaker.measurements.get(base))
            .is_some_and(|measurement| {
                measurement.origin == selected.origin
                    && measurement
                        .plot_images
                        .as_ref()
                        .map_or(measurement.pref_rating_eq.is_some(), |images| {
                            !images.eq.is_empty()
                        })
            })
    }

    pub(crate) fn neighbors(&self, name: &str) -> impl Iterator<Item = (f64, &str)> {
        self.0
            .get(name)
            .into_iter()
            .flat_map(|record| record.nearest.iter())
            .filter(|(_, neighbor)| {
                self.0
                    .get(neighbor)
                    .is_some_and(|record| !record.measurements.is_empty())
            })
            .map(|(distance, neighbor)| (*distance, neighbor.as_str()))
    }
}

#[cfg(test)]
pub(crate) const FIXTURE: &str = r#"{
  "A & B / One": {
    "default_measurement": "v2",
    "measurements": {"v1": {"origin": "ASR", "pref_rating_eq": {}}, "v2": {"origin": "Vendors-A & B", "pref_rating_eq": {}}},
    "nearest": [[0.14, "Other Two"], [0.22, "Other One"], [0.35, "Removed"]]
  },
  "Other One": {"default_measurement": "asr", "measurements": {"asr": {"origin": "ASR"}}},
  "Other Two": {"default_measurement": "asr", "measurements": {"asr": {"origin": "ASR"}}}
}"#;

#[cfg(test)]
mod tests {
    use super::{Catalog, FIXTURE};

    #[test]
    fn restricted_measurements_come_from_public_api_flag() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        assert!(!catalog.measurement_is_restricted("Other One", "asr"));

        let mut value: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
        value["Other One"]["measurements"]["asr"]["public_api"] = false.into();
        let catalog: Catalog = serde_json::from_value(value).unwrap();
        assert!(catalog.measurement_is_restricted("Other One", "asr"));
        // EQ variants inherit the base measurement's flag.
        assert!(catalog.measurement_is_restricted("Other One", "asr_eq"));
        assert!(!catalog.measurement_is_restricted("Other Two", "asr"));
        assert!(!catalog.measurement_is_restricted("Missing", "asr"));
    }
    use crate::comparison::{Comparison, Request};
    use crate::eq::EqKind;
    use crate::headphones::{GraphView, HeadphoneCatalog, HeadphoneGraph};
    use crate::preferences::LocalState;
    use crate::public_assets::PublicAssets;
    use crate::published_catalog::{CatalogBatch, CatalogFile};

    #[test]
    fn headphone_json_fallback_respects_measurement_publication() {
        let graph = HeadphoneGraph {
            name: "1More P50".into(),
            origin: "ASR".into(),
            version: "asr".into(),
            view: GraphView::Reference,
            deviation: false,
        };
        for (measurement, allowed) in [
            (serde_json::json!({"origin": "ASR"}), true),
            (serde_json::json!({"origin": "Other"}), false),
            (
                serde_json::json!({"origin": "ASR", "public_api": false}),
                false,
            ),
            (
                serde_json::json!({"origin": "ASR", "public_graphs": {"reference": []}}),
                false,
            ),
            (
                serde_json::json!({"origin": "ASR", "public_graphs": {"reference": ["Frequency Response Compensated"]}}),
                true,
            ),
        ] {
            let catalog: HeadphoneCatalog = serde_json::from_value(serde_json::json!({
                "1More P50": {
                    "brand": "1More",
                    "shape": "in-ear",
                    "default_measurement": "asr",
                    "measurements": {"asr": measurement}
                }
            }))
            .unwrap();
            assert_eq!(catalog.allows_public_figure(&graph), allowed);
        }
    }

    #[test]
    #[ignore = "Downloads published Spinorama catalogs and assets"]
    fn published_catalogs_and_assets_reopen_without_a_connection() {
        let directory = tempfile::tempdir().unwrap();
        let local = LocalState::open(Some(directory.path()));
        let online = PublicAssets::new(local.public_asset_directory(), true);
        let offline = PublicAssets::new(local.public_asset_directory(), false);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let catalogs = CatalogBatch::refresh(Some(directory.path()), None)
                .await
                .expect("download public catalogs")
                .unwrap();
            let saved = CatalogBatch::cached(Some(directory.path()));
            let speaker_catalog = catalogs.speakers.unwrap();
            let reference = speaker_catalog.default_measurement("KEF R3").unwrap();
            let neighbor = speaker_catalog.default_measurement("KEF R3 Meta").unwrap();
            assert_eq!(
                saved
                    .speakers
                    .unwrap()
                    .default_measurement("KEF R3")
                    .as_ref(),
                Some(&reference)
            );

            let catalog = catalogs.headphones.unwrap();
            let name = "1More P50";
            let (_, headphone) = catalog.entries().find(|(key, _)| *key == name).unwrap();
            let version = headphone.default_measurement.clone();
            let graph = HeadphoneGraph {
                name: name.into(),
                origin: headphone.measurements[&version].origin.clone(),
                version,
                view: GraphView::Reference,
                deviation: false,
            };
            assert!(
                saved
                    .headphones
                    .unwrap()
                    .entries()
                    .any(|(key, _)| key == name)
            );
            let plot =
                crate::api::fetch_headphone_plot(&graph, catalog.allows_public_figure(&graph))
                    .await
                    .expect("download the published headphone reference graph");
            let measured = plot.traces.first().unwrap();
            assert_eq!(measured.name, "Measurement");
            assert!(!measured.x.is_empty());
            assert_eq!(measured.x.len(), measured.y.len());

            for (kind, name, library, cached_library) in [
                (
                    EqKind::Speaker,
                    "KEF R3",
                    catalogs.speaker_eq.unwrap(),
                    saved.speaker_eq.unwrap(),
                ),
                (
                    EqKind::Headphone,
                    name,
                    catalogs.headphone_eq.unwrap(),
                    saved.headphone_eq.unwrap(),
                ),
            ] {
                let (_, preset) = library.get(name).unwrap().preset(None).unwrap();
                let url = preset.file_url(kind).unwrap();
                let original = online.preset(url.clone()).await.unwrap();
                let (_, preset) = cached_library.get(name).unwrap().preset(None).unwrap();
                assert_eq!(preset.file_url(kind).as_ref(), Some(&url));
                let copy = offline.preset(url).await.unwrap();
                assert!(copy.saved);
                assert_eq!(copy.value, original.value);
            }

            let options = crate::comparison::PictureOptions {
                // Compare resolves Auto to Bottom and starts with optional overlays off.
                display: crate::types::GraphDisplayOptions {
                    trend: false,
                    zones: false,
                    annotations: false,
                    legend_position: crate::types::LegendPosition::Bottom,
                    ..Default::default()
                },
                ..Default::default()
            };
            // The public headphone page serves reference curves as JSON and its product
            // photo as WebP. The speaker renderer serves the declared CEA2034 graph as WebP.
            for url in [
                crate::comparison::single_url(&reference, "CEA2034", "900", options),
                format!("{}pictures/{}.webp", super::SITE, urlencoding::encode(name)),
            ] {
                assert!(offline.picture(url.clone()).await.is_err());
                assert!(!online.picture(url.clone()).await.unwrap().saved);
                assert!(offline.picture(url).await.unwrap().saved);
            }
            assert!(
                offline
                    .picture(crate::comparison::image_url(&reference, "On Axis"))
                    .await
                    .is_err()
            );

            let comparison = Request {
                measurements: [reference, neighbor],
                graph: "SPL Horizontal Contour",
            };
            let options = crate::comparison::PictureOptions {
                static_images: comparison.static_images(Some(&speaker_catalog)),
                ..options
            };
            assert!(comparison.load(&offline, options).await.is_err());
            let Comparison::PairedData(fresh) = comparison.load(&online, options).await.unwrap()
            else {
                panic!("expected live contour data from API");
            };
            assert!(fresh.iter().all(|side| side.is_some()));
            let Comparison::Pair(images) = comparison.load(&offline, options).await.unwrap() else {
                panic!("expected locally cached contour pictures");
            };
            assert!(
                images
                    .images()
                    .iter()
                    .all(|image| image.is_some_and(|image| image.saved))
            );
        });
    }

    #[test]
    fn cached_catalog_validates_the_generated_snapshot_when_supplied() {
        let Ok(path) = std::env::var("SPINORAMA_SPEAKER_CATALOG_FIXTURE") else {
            return;
        };
        let data = std::fs::read(path).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let cache = directory.path().join("speaker-catalog-v1.json");
        crate::preferences::replace_file(&cache, &data).unwrap();
        let catalog =
            CatalogFile::read(Some(&cache), Catalog::parse).expect("valid generated catalog");
        assert!(catalog.names().count() > 1_000);
        let measurement = catalog.default_measurement("KEF R3").unwrap();
        assert_eq!(measurement.version, "asr");
        assert_eq!(measurement.origin, "ASR");
        crate::preferences::replace_file(&cache, b"{}").unwrap();
        assert!(CatalogFile::read(Some(&cache), Catalog::parse).is_none());
    }

    #[test]
    fn selection_preserves_origins_and_published_neighbor_order() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        let selected = catalog.default_measurement("A & B / One").unwrap();
        assert_eq!(selected.version, "v2");
        assert_eq!(selected.origin, "Vendors-A & B");
        assert_eq!(selected.image_origin(), "A & B");
        assert_eq!(
            catalog.neighbors("A & B / One").collect::<Vec<_>>(),
            [(0.14, "Other Two"), (0.22, "Other One")],
        );
        assert!(
            catalog
                .measurements("A & B / One")
                .any(|m| m.version == "v2_eq" && m.origin == selected.origin)
        );
    }

    #[test]
    fn measurement_title_lines_formats_owner_license_and_date() {
        use super::{format_measurement_title, short_license_tag};

        let catalog = Catalog::parse(
            br#"{
                "KEF R3": {
                    "brand": "KEF",
                    "default_measurement": "asr",
                    "measurements": {
                        "asr": {
                            "origin": "ASR",
                            "license": "https://www.spinorama.org/speakers/KEF%20R3/ASR/asr/measurement-license.txt",
                            "review_published": "20241115"
                        }
                    }
                },
                "SunAudio Purified 5": {
                    "brand": "SunAudio",
                    "default_measurement": "vendor-v2-20261122",
                    "measurements": {
                        "vendor-v2-20261122": {
                            "origin": "Vendors-SunAudio",
                            "review_published": "20261122"
                        }
                    }
                }
            }"#,
        )
        .unwrap();
        let kef = catalog.default_measurement("KEF R3").unwrap();
        assert_eq!(
            format_measurement_title("CEA2034 (Spinorama)", &kef, Some(&catalog)),
            (
                "CEA2034 (Spinorama) KEF R3".into(),
                "asr @ASR @CC-BY-NC-SA-4.0 20241115".into(),
            )
        );
        let sun = catalog.default_measurement("SunAudio Purified 5").unwrap();
        assert_eq!(
            format_measurement_title("CEA2034 (Spinorama)", &sun, Some(&catalog)),
            (
                "CEA2034 (Spinorama) SunAudio Purified 5".into(),
                "vendor-v2-20261122 @SunAudio 20261122".into(),
            )
        );
        assert_eq!(
            short_license_tag(
                Some("https://creativecommons.org/licenses/by-nc-sa/4.0/"),
                "Other"
            ),
            Some("CC-BY-NC-SA-4.0".into())
        );
        assert_eq!(short_license_tag(Some("unknown"), "ASR"), None);
        assert_eq!(short_license_tag(None, "ASR"), None);
    }
}
