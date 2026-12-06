//! Measurement curve export (CSV / JSON), generated locally from
//! the curves already loaded for the current plot — the native
//! counterpart of downloading measurement data from the website API.

// Rust guideline compliant 2026-02-21

/// One named curve to export.
pub(crate) struct CurveSeries {
    pub(crate) name: String,
    pub(crate) x: Vec<f64>,
    pub(crate) y: Vec<f64>,
}

/// Log-spaced frequency grid shared by CSV exports (20 Hz–20 kHz).
pub(crate) fn log_grid(points: usize) -> Vec<f64> {
    (0..points)
        .map(|i| 20.0 * 1000f64.powf(i as f64 / (points - 1) as f64))
        .collect()
}

/// Linear interpolation in log-x; `None` outside the sampled range.
pub(crate) fn sample_log(x: &[f64], y: &[f64], at: f64) -> Option<f64> {
    if x.len() < 2 || x.len() != y.len() || at < x[0] || at > x[x.len() - 1] {
        return None;
    }
    let upper = x.partition_point(|&value| value < at);
    if upper == 0 {
        return Some(y[0]);
    }
    if upper >= x.len() {
        return Some(y[y.len() - 1]);
    }
    let (x0, x1) = (x[upper - 1], x[upper]);
    let (y0, y1) = (y[upper - 1], y[upper]);
    if x0 <= 0.0 || x1 <= x0 {
        return Some(y0);
    }
    let t = (at.ln() - x0.ln()) / (x1.ln() - x0.ln());
    Some(y0 + t * (y1 - y0))
}

fn csv_header(name: &str) -> String {
    name.chars()
        .map(|ch| if ch == ',' || ch == '"' { ' ' } else { ch })
        .collect()
}

/// Provenance metadata embedded in exported data files.
pub(crate) struct ExportAttribution<'a> {
    pub(crate) source: Option<&'a str>,
    pub(crate) license: &'a str,
}

/// CSV with a shared log frequency grid and one column per curve;
/// cells outside a curve's range stay empty.
pub(crate) fn to_csv(series: &[CurveSeries]) -> String {
    let grid = log_grid(200);
    let mut out = String::from("frequency_hz");
    for curve in series {
        out.push(',');
        out.push_str(&csv_header(&curve.name));
    }
    out.push('\n');
    for at in grid {
        out.push_str(&format!("{at:.1}"));
        for curve in series {
            out.push(',');
            if let Some(value) = sample_log(&curve.x, &curve.y, at) {
                out.push_str(&format!("{value:.3}"));
            }
        }
        out.push('\n');
    }
    out
}

/// CSV prefixed with `#` attribution and license metadata comments.
pub(crate) fn to_csv_with_attribution(
    title: &str,
    series: &[CurveSeries],
    attribution: &ExportAttribution<'_>,
) -> String {
    let mut out = format!("# Title: {title}\n# Source: https://www.spinorama.org\n");
    if let Some(source) = attribution.source.filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("# Measured by: {}\n", source.trim()));
    }
    out.push_str(&format!("# License: {}\n", attribution.license));
    out.push_str(&to_csv(series));
    out
}

/// JSON with the raw samples, suitable for re-plotting elsewhere.
#[cfg(test)]
pub(crate) fn to_json(title: &str, series: &[CurveSeries]) -> String {
    to_json_with_attribution(
        title,
        series,
        &ExportAttribution {
            source: None,
            license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)",
        },
    )
}

/// JSON with explicit provenance and license metadata.
pub(crate) fn to_json_with_attribution(
    title: &str,
    series: &[CurveSeries],
    attribution: &ExportAttribution<'_>,
) -> String {
    let curves: Vec<_> = series
        .iter()
        .map(|curve| {
            serde_json::json!({
                "name": curve.name,
                "frequency_hz": curve.x,
                "values": curve.y,
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "title": title,
        "attribution": {
            "provider": "spinorama.org",
            "measured_by": attribution.source,
            "license": attribution.license,
        },
        "curves": curves,
    }))
    .expect("static JSON shape serializes")
}

/// Filesystem-safe export file stem from a display title.
pub(crate) fn file_stem(title: &str) -> String {
    let stem: String = title
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ' ') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let stem = stem.trim().trim_matches('_');
    if stem.is_empty() {
        "spinorama-data".into()
    } else {
        stem.chars().take(120).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series() -> Vec<CurveSeries> {
        vec![
            CurveSeries {
                name: "On Axis".into(),
                x: vec![20.0, 200.0, 2000.0, 20000.0],
                y: vec![80.0, 85.0, 90.0, 85.0],
            },
            CurveSeries {
                name: "Short, Curve".into(),
                x: vec![100.0, 1000.0],
                y: vec![70.0, 80.0],
            },
        ]
    }

    #[test]
    fn csv_resamples_onto_the_log_grid() {
        let csv = to_csv(&series());
        let mut lines = csv.lines();
        assert_eq!(lines.next().unwrap(), "frequency_hz,On Axis,Short  Curve");
        let rows: Vec<_> = lines.collect();
        assert_eq!(rows.len(), 200);
        // First row is 20 Hz: the short curve starts at 100 Hz.
        assert!(rows[0].starts_with("20.0,80.000,"), "{}", rows[0]);
        // Midpoint of 20..200 in log space is ~63 Hz, between samples.
        let mid: Vec<&str> = rows[66].split(',').collect();
        let interpolated: f64 = mid[1].parse().unwrap();
        assert!((80.0..85.0).contains(&interpolated), "{mid:?}");
    }

    #[test]
    fn json_keeps_raw_samples() {
        let json = to_json("KEF R3 CEA2034", &series());
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["title"], "KEF R3 CEA2034");
        assert_eq!(value["curves"][0]["frequency_hz"][1], 200.0);
        assert_eq!(value["curves"][1]["values"][0], 70.0);
    }

    #[test]
    fn file_stem_is_safe() {
        assert_eq!(file_stem("KEF R3 · CEA2034"), "KEF R3 _ CEA2034");
        assert_eq!(file_stem(""), "spinorama-data");
    }
}
