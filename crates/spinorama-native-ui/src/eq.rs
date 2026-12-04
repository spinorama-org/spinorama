use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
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

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Speaker => "speaker",
            Self::Headphone => "headphone",
        }
    }

    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Speaker => "eqs.html",
            Self::Headphone => "headphone_eqs.html",
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(transparent)]
pub(crate) struct EqLibrary(BTreeMap<String, ProductPresets>);

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct ProductPresets {
    #[serde(default)]
    brand: String,
    model: Option<String>,
    #[serde(default)]
    default_eq: String,
    eqs: Option<BTreeMap<String, Preset>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Preset {
    pub(crate) display_name: String,
    pub(crate) filename: String,
    pub(crate) preamp_gain: f64,
    pub(crate) peq: Vec<Filter>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Filter {
    #[serde(rename = "type")]
    pub(crate) kind: u8,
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

impl EqLibrary {
    /// Inserts (or replaces) one locally generated preset.
    pub(crate) fn insert_preset(&mut self, product: &str, key: &str, preset: Preset) {
        self.0
            .entry(product.to_owned())
            .or_default()
            .eqs
            .get_or_insert_with(Default::default)
            .insert(key.to_owned(), preset);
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
    pub(crate) fn equalizer_apo(&self) -> Result<String, String> {
        let mut text = format!("Preamp: {:+.2} dB\n\n", self.preamp_gain);
        for (index, filter) in self.peq.iter().enumerate() {
            let prefix = match filter.kind {
                0 => "LPQ",
                1 => "HPQ",
                2 => "BP",
                3 => "PK",
                4 => "NO",
                5 => "LS",
                6 => "HS",
                kind => return Err(format!("Unsupported Equalizer APO filter type {kind}.")),
            };
            let gain = match filter.kind {
                3 | 5 | 6 => format!(" Gain {:+.2} dB", filter.gain),
                _ => String::new(),
            };
            let _ = writeln!(
                text,
                "Filter {}: ON {prefix} Fc {:.2} Hz{gain} Q {:.3}",
                index + 1,
                filter.freq,
                filter.q
            );
        }
        Ok(text)
    }

    /// Usage guidance shown by the website next to known preset
    /// families (Data & EQ tab).
    pub(crate) fn guidance(&self) -> Option<&'static str> {
        Some(match self.display_name.as_str() {
            "AutomaticEQ (IIR)" => {
                "This EQ optimises the Harman score and is a good start for far-field listening, like in your living room."
            }
            "AutomaticEQ LW (IIR)" => {
                "This EQ optimises for a flat listening window and is a good start for near-field listening, like on your desk."
            }
            "Graphic EQ 15 bands" => "This EQ is designed for a 15-band graphic EQ.",
            "Graphic EQ 31 bands" => "This EQ is designed for a 31-band graphic EQ.",
            "flipflop@ASR (IIR)" => "This EQ is designed by ASR member flipflop.",
            "maiky76@ASR LW (IIR)" => {
                "This EQ is designed by ASR member maiky76. It optimises for a flat listening window and is a good start for near-field listening, like on your desk."
            }
            "maiky76@ASR (IIR)" => {
                "This EQ is designed by ASR member maiky76. It optimises the Harman score and is a good start for far-field listening, like in your living room."
            }
            _ => return None,
        })
    }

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

/// RBJ biquad coefficients (a0-normalised) at one frequency,
/// returning the magnitude response in dB for one filter.
fn biquad_magnitude_db(
    kind: u8,
    freq: f64,
    gain_db: f64,
    q: f64,
    sample_rate: f64,
    at: f64,
) -> f64 {
    use std::f64::consts::PI;
    let a = 10f64.powf(gain_db / 40.0);
    let w0 = 2.0 * PI * freq / sample_rate;
    let (sin, cos) = w0.sin_cos();
    let alpha = sin / (2.0 * q.max(0.01));
    let (b0, b1, b2, a0, a1, a2) = match kind {
        // Low-pass
        0 => (
            (1.0 - cos) / 2.0,
            1.0 - cos,
            (1.0 - cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        ),
        // High-pass
        1 => (
            (1.0 + cos) / 2.0,
            -(1.0 + cos),
            (1.0 + cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        ),
        // Band-pass (constant skirt gain)
        2 => (
            sin / 2.0,
            0.0,
            -sin / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        ),
        // Peaking
        3 => (
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        ),
        // Notch
        4 => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        // Low shelf
        5 => {
            let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha),
                (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha,
            )
        }
        // High shelf
        6 => {
            let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha),
                (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha,
            )
        }
        _ => return 0.0,
    };
    let w = 2.0 * PI * at / sample_rate;
    let (sin_w, cos_w) = w.sin_cos();
    let (sin_2w, cos_2w) = (2.0 * w).sin_cos();
    let num_re = b0 + b1 * cos_w + b2 * cos_2w;
    let num_im = -b1 * sin_w - b2 * sin_2w;
    let den_re = a0 + a1 * cos_w + a2 * cos_2w;
    let den_im = -a1 * sin_w - a2 * sin_2w;
    let magnitude_sq = (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im);
    10.0 * magnitude_sq.max(1e-12).log10()
}

impl Preset {
    /// Total magnitude response in dB at each frequency (preamp plus
    /// every biquad), computed locally from the published PEQ list.
    pub(crate) fn response_db(&self, frequencies: &[f64], sample_rate: f64) -> Vec<f64> {
        frequencies
            .iter()
            .map(|&at| {
                self.preamp_gain
                    + self
                        .peq
                        .iter()
                        .map(|filter| {
                            biquad_magnitude_db(
                                filter.kind,
                                filter.freq,
                                filter.gain,
                                filter.q,
                                sample_rate,
                                at,
                            )
                        })
                        .sum::<f64>()
            })
            .collect()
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
    #[test]
    fn preset_response_matches_rbj_biquads() {
        let preset: Preset = serde_json::from_value(serde_json::json!({
            "display_name": "Test",
            "filename": "test.txt",
            "preamp_gain": -3.0,
            "peq": [
                {"type": 3, "freq": 1000.0, "Q": 1.0, "dbGain": 6.0},
                {"type": 5, "freq": 100.0, "Q": 0.7, "dbGain": 4.0}
            ]
        }))
        .unwrap();
        let at_peak = preset.response_db(&[1000.0], 48_000.0)[0];
        // Preamp + full peaking gain at the centre frequency.
        assert!((at_peak - 3.0).abs() < 0.05, "{at_peak}");
        // Low shelf reaches its gain well below its corner.
        let low = preset.response_db(&[20.0], 48_000.0)[0];
        assert!((low - 1.0).abs() < 0.3, "{low}");
        // Far above the peak and shelf only the preamp remains.
        let high = preset.response_db(&[20_000.0], 48_000.0)[0];
        assert!((high + 3.0).abs() < 0.1, "{high}");
        let empty = Preset {
            display_name: String::new(),
            filename: String::new(),
            preamp_gain: -1.5,
            peq: Vec::new(),
        };
        assert_eq!(empty.response_db(&[20.0, 1000.0], 48_000.0), [-1.5, -1.5]);
    }

    use super::*;

    #[test]
    fn changing_shelf_q_changes_the_shoulders_and_preserves_the_midpoint() {
        for kind in [5, 6] {
            let response = |q, at| biquad_magnitude_db(kind, 100., 8., q, 48_000., at);
            assert!((response(0.5, 70.) - response(1.4, 70.)).abs() > 1.);
            for q in [0.5, 1.4] {
                assert!((response(q, 100.) - 4.).abs() < 1e-8);
            }
        }
    }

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
