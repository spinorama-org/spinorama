use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) enum EqKind {
    #[default]
    Speaker,
    Headphone,
}

impl EqKind {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Speaker => "Speaker EQ",
            Self::Headphone => "Headphone EQ",
        }
    }

    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Speaker => "eqs.html",
            Self::Headphone => "headphone_eqs.html",
        }
    }
}

#[derive(Deserialize)]
#[serde(transparent)]
pub(crate) struct EqLibrary(BTreeMap<String, ProductPresets>);

#[derive(Deserialize)]
pub(crate) struct ProductPresets {
    #[serde(default)]
    brand: String,
    model: Option<String>,
    #[serde(default)]
    default_eq: String,
    eqs: Option<BTreeMap<String, Preset>>,
}

#[derive(Deserialize)]
pub(crate) struct Preset {
    pub(crate) display_name: String,
    filename: String,
    pub(crate) preamp_gain: f64,
    pub(crate) peq: Vec<Filter>,
}

#[derive(Deserialize)]
pub(crate) struct Filter {
    #[serde(rename = "type")]
    kind: u8,
    pub(crate) freq: f64,
    #[serde(rename = "dbGain")]
    pub(crate) gain: f64,
    #[serde(rename = "Q")]
    pub(crate) q: f64,
}

impl EqLibrary {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let library: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if library.names().next().is_none() {
            return Err("The EQ library has no published presets.".into());
        }
        Ok(library)
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .filter_map(|(name, product)| product.presets().next().map(|_| name.as_str()))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&ProductPresets> {
        self.0.get(name)
    }

    pub(crate) fn includes(&self, name: &str) -> bool {
        self.get(name)
            .is_some_and(|product| product.presets().next().is_some())
    }

    pub(crate) fn search_names(&self, query: &str, relevance: bool, reverse: bool) -> Vec<&str> {
        use crate::catalog_search::{model_from_name, scores, website_id};
        let fields = self.names().map(|name| {
            let product = &self.0[name];
            let model = product
                .model
                .as_deref()
                .unwrap_or_else(|| model_from_name(name, &product.brand));
            (name, [product.brand.as_str(), model, "", ""])
        });
        let hits = scores(fields, query);
        let mut names: Vec<_> = self
            .names()
            .filter(|name| hits.as_ref().is_none_or(|hits| hits.contains_key(name)))
            .collect();
        names.sort_by(|a, b| {
            let score = |name| {
                if relevance {
                    hits.as_ref().map_or(0.0, |hits| hits[name])
                } else {
                    0.0
                }
            };
            score(a)
                .total_cmp(&score(b))
                .then_with(|| website_id(a).cmp(&website_id(b)))
        });
        if reverse && !relevance {
            names.reverse();
        }
        names
    }
}

impl ProductPresets {
    pub(crate) fn presets(&self) -> impl Iterator<Item = (&str, &Preset)> {
        self.eqs
            .iter()
            .flat_map(|presets| presets.iter())
            .map(|(key, preset)| (key.as_str(), preset))
    }

    pub(crate) fn default_preset(&self) -> Option<&str> {
        let presets = self.eqs.as_ref()?;
        [&self.default_eq[..], "autoeq"]
            .into_iter()
            .find(|key| presets.contains_key(*key))
            .or_else(|| presets.first_key_value().map(|(key, _)| key.as_str()))
    }

    pub(crate) fn preset(&self, selected: Option<&str>) -> Option<(&str, &Preset)> {
        self.eqs
            .as_ref()?
            .get_key_value(selected.or_else(|| self.default_preset())?)
            .map(|(key, value)| (key.as_str(), value))
    }
}

impl Preset {
    pub(crate) fn file_url(&self, kind: EqKind) -> Option<String> {
        let filename = self.filename.strip_prefix("./").unwrap_or(&self.filename);
        let dir = match kind {
            EqKind::Speaker => "datas/eq/",
            EqKind::Headphone => "datas/headphone_eq/",
        };
        let relative = filename.strip_prefix(dir)?;
        if relative
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
        {
            return None;
        }
        let path = filename
            .split('/')
            .map(urlencoding::encode)
            .collect::<Vec<_>>()
            .join("/");
        Some(format!(
            "https://raw.githubusercontent.com/spinorama-org/spinorama/develop/{path}"
        ))
    }
}

impl Filter {
    pub(crate) fn label(&self) -> &'static str {
        match self.kind {
            0 => "Low-pass",
            1 => "High-pass",
            2 => "Band-pass",
            3 => "Peaking",
            4 => "Notch",
            5 => "Low shelf",
            6 => "High shelf",
            _ => "Unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headphone_defaults_and_original_file_urls_follow_published_metadata() {
        let library: EqLibrary = serde_json::from_str(r#"{
            "7HZ Crinacle Zero: 2":{"default_eq":"autoeq_score","eqs":{
                "autoeq_flat":{"display_name":"Flat Target EQ (IIR)","filename":"./datas/headphone_eq/7HZ Crinacle Zero: 2/iir-autoeq-flat.txt","preamp_gain":-4.5,"peq":[]},
                "autoeq_score":{"display_name":"Harman Score EQ (IIR)","filename":"./datas/headphone_eq/7HZ Crinacle Zero: 2/iir-autoeq-score.txt","preamp_gain":-5.1,"peq":[{"type":3,"freq":21.0,"Q":1.2,"dbGain":-1.79}]}
            }},
            "Skipped":{"eqs":null},
            "Empty":{"eqs":{}}
        }"#).unwrap();
        assert_eq!(
            library.names().collect::<Vec<_>>(),
            ["7HZ Crinacle Zero: 2"]
        );
        let product = library.get("7HZ Crinacle Zero: 2").unwrap();
        let (key, preset) = product.preset(None).unwrap();
        assert_eq!(key, "autoeq_score");
        assert_eq!(preset.preamp_gain, -5.1);
        assert_eq!(preset.peq[0].label(), "Peaking");
        assert!(
            preset
                .file_url(EqKind::Headphone)
                .unwrap()
                .ends_with("/datas/headphone_eq/7HZ%20Crinacle%20Zero%3A%202/iir-autoeq-score.txt")
        );
        assert!(preset.file_url(EqKind::Speaker).is_none());
    }

    #[test]
    fn generated_eq_libraries_parse_when_supplied() {
        for (variable, kind) in [
            ("SPINORAMA_SPEAKER_EQ_FIXTURE", EqKind::Speaker),
            ("SPINORAMA_HEADPHONE_EQ_FIXTURE", EqKind::Headphone),
        ] {
            let Ok(path) = std::env::var(variable) else {
                continue;
            };
            let json = std::fs::read_to_string(path).unwrap();
            let library: EqLibrary = serde_json::from_str(&json).unwrap();
            let names: Vec<_> = library.names().collect();
            assert!(!names.is_empty());
            for name in &names {
                let product = library.get(name).unwrap();
                assert!(product.default_preset().is_some());
                for (_, preset) in product.presets() {
                    let url = preset.file_url(kind).unwrap();
                    let (_, path) = url.split_once("/develop/").unwrap();
                    let path = urlencoding::decode(path).unwrap();
                    assert!(
                        std::path::Path::new("../..").join(&*path).is_file(),
                        "{path}"
                    );
                }
            }
            println!("{} products in {}", names.len(), kind.title());
        }
    }
}
