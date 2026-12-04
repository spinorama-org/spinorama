use crate::analytics::{Rank, sort_rows_by, sort_speaker_rows};
use crate::catalog::{Catalog, Metric, Summary};

pub(crate) const QUALITIES: [&str; 4] = ["High", "Medium", "Low", "Unknown"];

pub(crate) fn category_label(category: &str) -> &str {
    match category {
        "bookshelves" => "Bookshelf",
        "floorstanders" => "Floorstanding",
        "center" => "Center",
        "surround" => "Surround",
        "omnidirectional" => "Omnidirectional",
        "outdoor" => "Outdoor",
        "columns" => "Column",
        "cbt" => "CBT",
        "panel" => "Panel",
        "inwall" => "In-wall",
        "soundbar" => "Soundbar",
        "cinema" => "Cinema",
        "liveportable" => "Live portable",
        "toursound" => "Tour sound",
        other => other,
    }
}

pub(crate) fn reviewer_label(reviewer: &str) -> String {
    match reviewer.to_ascii_lowercase().as_str() {
        "asr" => "ASR".into(),
        "erinsaudiocorner" | "eac" => "Erin's Audio Corner".into(),
        "princeton" => "Princeton 3D3A".into(),
        "sr" => "Sound & Recording".into(),
        "pp" => "Production Partner".into(),
        "audioxpress" => "Audio Xpress".into(),
        "avnirvana" => "AV Nirvana".into(),
        "sausalitoaudio" => "Sausalito Audio".into(),
        "soundstageultra" => "Sound Stage Ultra".into(),
        "tomvg" => "TomVG".into(),
        _ => reviewer.strip_prefix("Vendors-").unwrap_or(reviewer).into(),
    }
}

pub(crate) const RANGE_FIELDS: [Metric; 12] = [
    Metric::Price,
    Metric::Weight,
    Metric::Height,
    Metric::Width,
    Metric::Depth,
    Metric::F3,
    Metric::F6,
    Metric::Sensitivity,
    Metric::Impedance,
    Metric::Lfx,
    Metric::PeakSpl,
    Metric::Flatness,
];

pub(crate) const SORTS: &[Rank] = &[
    Rank::Recent,
    Rank::Name,
    Rank::Metric(Metric::Score),
    Rank::Metric(Metric::ScoreSub),
    Rank::Metric(Metric::ScoreEq),
    Rank::Metric(Metric::ScoreEqSub),
    Rank::Metric(Metric::Price),
    Rank::Metric(Metric::F3),
    Rank::Metric(Metric::F6),
    Rank::Metric(Metric::Flatness),
    Rank::Metric(Metric::Sensitivity),
    Rank::Metric(Metric::Weight),
    Rank::Metric(Metric::Width),
    Rank::Metric(Metric::Height),
    Rank::Metric(Metric::Depth),
];

#[derive(Clone, PartialEq)]
pub(crate) struct SpeakerSearch {
    pub(crate) brand: String,
    pub(crate) category: String,
    pub(crate) power: String,
    pub(crate) reviewer: String,
    pub(crate) quality: [bool; QUALITIES.len()],
    pub(crate) ranges: [[String; 2]; RANGE_FIELDS.len()],
    pub(crate) sort: Rank,
    pub(crate) reverse: bool,
}

impl Default for SpeakerSearch {
    fn default() -> Self {
        Self {
            brand: String::new(),
            category: String::new(),
            power: String::new(),
            reviewer: String::new(),
            quality: [false; QUALITIES.len()],
            ranges: Default::default(),
            sort: Rank::Recent,
            reverse: false,
        }
    }
}

type Bounds = (Option<f64>, Option<f64>);

impl SpeakerSearch {
    pub(crate) fn active_filters(&self) -> usize {
        [&self.brand, &self.category, &self.power, &self.reviewer]
            .into_iter()
            .filter(|value| !value.is_empty())
            .count()
            + usize::from(self.quality.iter().any(|&value| value))
            + self
                .ranges
                .iter()
                .filter(|r| r.iter().any(|value| !value.trim().is_empty()))
                .count()
    }

    fn bounds(&self) -> Result<Vec<(Metric, Bounds)>, String> {
        let mut bounds = Vec::new();
        for (metric, [min, max]) in RANGE_FIELDS.into_iter().zip(&self.ranges) {
            let parse = |text: &str| {
                let text = text.trim();
                if text.is_empty() {
                    return Ok(None);
                }
                let value = text
                    .parse::<f64>()
                    .map_err(|_| format!("Enter a number for {}.", metric.label()))?;
                if !value.is_finite() {
                    return Err(format!("Enter a finite number for {}.", metric.label()));
                }
                let value = if matches!(
                    metric,
                    Metric::Weight
                        | Metric::Width
                        | Metric::Height
                        | Metric::Depth
                        | Metric::Impedance
                        | Metric::Lfx
                        | Metric::PeakSpl
                ) {
                    value.trunc()
                } else {
                    value
                };
                Ok(Some(value))
            };
            let min = parse(min)?;
            let max = parse(max)?;
            if min.zip(max).is_some_and(|(min, max)| min > max) {
                return Err(format!(
                    "The minimum exceeds the maximum for {}.",
                    metric.label()
                ));
            }
            if min.is_some() || max.is_some() {
                bounds.push((metric, (min, max)));
            }
        }
        Ok(bounds)
    }

    pub(crate) fn search<'a>(
        &self,
        catalog: &'a Catalog,
        text: &str,
    ) -> Result<Vec<Summary<'a>>, String> {
        self.search_scope(catalog, text, |_| true)
    }

    pub(crate) fn search_scope<'a>(
        &self,
        catalog: &'a Catalog,
        text: &str,
        includes: impl Fn(&str) -> bool,
    ) -> Result<Vec<Summary<'a>>, String> {
        let bounds = self.bounds()?;
        let records = catalog.search_fields().filter(|(name, _)| includes(name));
        let matches = crate::catalog_search::scores(records, text);
        let use_quality = self.quality.iter().any(|&value| value);
        let mut rows: Vec<_> = catalog
            .summaries()
            .filter(|&row| {
                includes(row.name)
                    && [
                        (&self.brand, row.brand),
                        (&self.category, row.shape),
                        (&self.power, row.power),
                    ]
                    .iter()
                    .all(|(wanted, value)| wanted.is_empty() || wanted.eq_ignore_ascii_case(value))
                    && (self.reviewer.is_empty() || row.has_reviewer(&self.reviewer))
                    && (!use_quality
                        || QUALITIES
                            .iter()
                            .zip(self.quality)
                            .any(|(quality, selected)| selected && row.has_quality(quality)))
                    && bounds.iter().all(|&(metric, (min, max))| {
                        row.search_range_value(metric).is_some_and(|value| {
                            min.is_none_or(|min| value >= min) && max.is_none_or(|max| value <= max)
                        })
                    })
                    && matches
                        .as_ref()
                        .is_none_or(|scores| scores.contains_key(row.name))
            })
            .collect();
        if let (Rank::Recent, Some(scores)) = (self.sort, matches) {
            sort_rows_by(&mut rows, |row| scores[row.name]);
        } else {
            sort_speaker_rows(&mut rows, self.sort, self.reverse);
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_queries_use_website_matches_and_ordering() {
        let mut fixture = serde_json::Map::new();
        for (brand, model, shape, power, date, score) in [
            ("KEF", "R3", "bookshelves", "passive", 20190101, 5),
            ("KEF", "R3 Meta", "bookshelves", "passive", 20250101, 6),
            ("other", "XR3", "bookshelves", "passive", 20260101, 7),
            ("Genelec", "8030C", "bookshelves", "active", 20200101, 4),
            ("Genelec", "8341A", "bookshelves", "active", 20240101, 8),
            ("JBL", "306P Mark ii", "bookshelves", "active", 20250101, 5),
            ("KEF", "Reference 4C Meta", "center", "passive", 20250101, 6),
        ] {
            fixture.insert(
                format!("{brand} {model}"),
                serde_json::json!({
                    "brand": brand, "model": model, "shape": shape, "type": power,
                    "default_measurement": "asr", "measurements": { "asr": {
                        "origin": "ASR", "review_published": date, "pref_rating": {"pref_score": score}
                    }}
                }),
            );
        }
        let catalog = serde_json::from_value(serde_json::Value::Object(fixture)).unwrap();
        let cases: &[(&str, Rank, &[&str])] = &[
            ("R3", Rank::Recent, &["KEF R3", "KEF R3 Meta"]),
            (
                "R3",
                Rank::Metric(Metric::Score),
                &["KEF R3 Meta", "KEF R3"],
            ),
            ("kef-r3", Rank::Recent, &["KEF R3", "KEF R3 Meta"]),
            ("4C Meta", Rank::Recent, &["KEF Reference 4C Meta"]),
            (
                "Genelc",
                Rank::Recent,
                &["Genelec 8030C", "Genelec 8341A", "KEF Reference 4C Meta"],
            ),
            (
                "active",
                Rank::Recent,
                &["Genelec 8030C", "Genelec 8341A", "JBL 306P Mark ii"],
            ),
            ("jbl 306", Rank::Recent, &["JBL 306P Mark ii"]),
        ];
        for &(query, sort, expected) in cases {
            let search = SpeakerSearch {
                sort,
                ..SpeakerSearch::default()
            };
            let actual: Vec<_> = search
                .search(&catalog, query)
                .unwrap()
                .iter()
                .map(|row| row.name)
                .collect();
            assert_eq!(actual, expected, "{query:?} {sort:?}");
        }
    }

    #[test]
    fn text_queries_match_public_catalog_fixture_when_supplied() {
        let Ok(path) = std::env::var("SPINORAMA_SPEAKER_TEXT_FIXTURE") else {
            return;
        };
        let cases: Vec<(String, Vec<String>)> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let catalog: Catalog = serde_json::from_slice(
            &std::fs::read(std::env::var("SPINORAMA_SPEAKER_CATALOG_FIXTURE").unwrap()).unwrap(),
        )
        .unwrap();
        let mut failures = Vec::new();
        for (url, expected) in cases {
            let url = reqwest::Url::parse(&url).unwrap();
            let params = crate::links::params(&url);
            let actual: Vec<_> = crate::links::speaker_search(&params)
                .search(&catalog, crate::links::value(&params, "search"))
                .unwrap()
                .into_iter()
                .map(|row| row.name)
                .collect();
            if actual != expected {
                let first = actual
                    .iter()
                    .zip(&expected)
                    .position(|(a, b)| a != b)
                    .unwrap_or(actual.len().min(expected.len()));
                failures.push(format!(
                    "{url} at {first}: native {:?} of {}, website {:?} of {}",
                    actual.get(first),
                    actual.len(),
                    expected.get(first),
                    expected.len()
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn browse_matches_website_sort_and_filter_fixtures_when_supplied() {
        let Ok(path) = std::env::var("SPINORAMA_BROWSE_ORDER_FIXTURE") else {
            return;
        };
        let expected: Vec<Vec<String>> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let catalog: Catalog = serde_json::from_slice(
            &std::fs::read(std::env::var("SPINORAMA_SPEAKER_CATALOG_FIXTURE").unwrap()).unwrap(),
        )
        .unwrap();
        let mut cases: Vec<_> = SORTS
            .iter()
            .copied()
            .filter(|&sort| sort != Rank::Name)
            .map(|sort| SpeakerSearch {
                sort,
                ..SpeakerSearch::default()
            })
            .collect();
        cases.push(SpeakerSearch {
            reverse: true,
            ..SpeakerSearch::default()
        });
        let bound = |search: &mut SpeakerSearch, metric, min: &str, max: &str| {
            let i = RANGE_FIELDS
                .iter()
                .position(|&field| field == metric)
                .unwrap();
            search.ranges[i] = [min.into(), max.into()];
        };
        let mut asr = SpeakerSearch {
            reviewer: "ASR".into(),
            quality: [true, false, false, false],
            category: "bookshelves".into(),
            sort: Rank::Metric(Metric::Score),
            ..SpeakerSearch::default()
        };
        bound(&mut asr, Metric::Price, "100", "900");
        bound(&mut asr, Metric::F6, "", "65");
        cases.push(asr);
        let mut active = SpeakerSearch {
            power: "active".into(),
            reverse: true,
            sort: Rank::Metric(Metric::Price),
            ..SpeakerSearch::default()
        };
        bound(&mut active, Metric::Impedance, "4", "");
        bound(&mut active, Metric::Height, "", "550");
        bound(&mut active, Metric::PeakSpl, "95", "");
        cases.push(active);
        assert_eq!(cases.len(), expected.len());
        for (index, (query, expected)) in cases.into_iter().zip(expected).enumerate() {
            let rows: Vec<_> = query
                .search(&catalog, "")
                .unwrap()
                .into_iter()
                .map(|row| row.name)
                .collect();
            if rows != expected {
                let first = rows
                    .iter()
                    .zip(&expected)
                    .position(|(a, b)| a != b)
                    .unwrap_or(rows.len().min(expected.len()));
                panic!(
                    "case {index}, {:?}: first mismatch at {first}, app {:?}, website {:?}, totals {} and {}",
                    query.sort,
                    rows.get(first),
                    expected.get(first),
                    rows.len(),
                    expected.len()
                );
            }
        }
    }
}
