// Rust guideline compliant 2026-10-09

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Probe {
    pub(crate) frequency: f64,
    pub(crate) values_open: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct FrequencyViewport {
    pub(crate) original: (f64, f64),
    pub(crate) visible: (f64, f64),
    pub(crate) logarithmic: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct InspectionSession {
    pub(crate) probe: Option<Probe>,
    pub(crate) viewport: Option<FrequencyViewport>,
}
