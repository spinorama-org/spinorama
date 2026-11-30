//! Frequency trace bundles with the figure's original samples.

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::figures::{Axis, Figure, Visibility};

/// Version of trace bundles that carry a frequency array for each trace.
pub const VERSION: u8 = 3;

/// Encodes a scatter figure without resampling or quantization.
///
/// # Errors
///
/// Returns an error when the figure has no visible frequency traces or
/// when JSON serialization fails.
pub fn to_json_string(figure: &Figure) -> Result<String> {
    let mut traces = Vec::new();
    let (mut freq_min, mut freq_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut y_min, mut y_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for trace in &figure.traces {
        let xs = trace.x.as_ref().unwrap_or(&figure.freq);
        if trace.visibility != Visibility::Visible || xs.len() != trace.values.len() || xs.len() < 2
        {
            continue;
        }
        for (&frequency, &value) in xs.iter().zip(&trace.values) {
            if frequency.is_finite() && frequency > 0.0 && value.is_finite() {
                freq_min = freq_min.min(frequency);
                freq_max = freq_max.max(frequency);
                if trace.axis == Axis::Primary {
                    y_min = y_min.min(value);
                    y_max = y_max.max(value);
                }
            }
        }
        let polygon = trace.fill.as_ref().map(|_| {
            xs.iter()
                .zip(&trace.values)
                .map(|(x, y)| [*x, *y])
                .collect::<Vec<_>>()
        });
        let mut item = json!({
            "name": trace.name,
            "color": trace.color.as_deref().unwrap_or_default(),
            "dash": trace.dash.as_deref().unwrap_or("solid"),
            "axis": trace.axis.id(),
            "polygon": polygon,
            "opacity": trace.opacity.unwrap_or(1.0),
            "showlegend": trace.show_legend,
            "x_values": xs,
            "y_values": trace.values,
        });
        if let Some(phase) = &trace.phase_variants {
            item["phase"] = json!({
                "freq": xs,
                "measured": phase.measured,
                "corrected": phase.corrected,
                "delay_seconds": phase.delay_seconds,
            });
        }
        traces.push(item);
    }
    if freq_max <= freq_min {
        bail!("figure {} has no positive frequency range", figure.name);
    }

    let y_range = match figure.name.as_str() {
        "Group Delay" => figure.y_range.unwrap_or([-5.0, 5.0]),
        "filters_eq_full" => figure.y_range.unwrap_or([-45.0, 5.0]),
        _ => [-45.0, 5.0],
    };
    Ok(serde_json::to_string(&json!({
        "v": VERSION,
        "graph": figure.name,
        "title": figure.title,
        "freq_min": freq_min,
        "freq_max": freq_max,
        "y_min": y_min,
        "y_max": y_max,
        "y_range": y_range,
        "y2_range": figure.secondary_axis.as_ref().map_or([-10.0, 40.0], |axis| axis.range),
        "traces": traces,
        "annotation_requests": crate::figures::cea_overlays::requests(figure),
    }))?)
}

/// Checks whether a saved bundle uses per-trace frequencies.
pub fn is_current(path: &std::path::Path) -> bool {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value["v"].as_u64())
        == Some(u64::from(VERSION))
}
