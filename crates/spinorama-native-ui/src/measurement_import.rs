//! Parsing and summarizing user measurement files (REW-style
//! text exports and plain CSV), computed locally and offline.

// Rust guideline compliant 2026-02-21

/// Parses `freq SPL [phase]` rows separated by spaces, tabs,
/// commas, or semicolons. Comment (`*`, `#`, `;`) and header lines
/// are skipped, as REW writes them.
pub(crate) fn parse_curve_text(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut points = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(['*', '#', ';']) {
            continue;
        }
        let delimiter = [',', ';']
            .into_iter()
            .find(|delimiter| line.contains(*delimiter));
        let mut fields = line
            .split(|character: char| {
                delimiter.map_or(character.is_whitespace(), |value| character == value)
            })
            .filter(|field| delimiter.is_some() || !field.is_empty())
            .map(|field| field.trim().trim_matches('"'));
        let Some(frequency) = fields.next().and_then(|field| field.parse::<f64>().ok()) else {
            continue;
        };
        if !frequency.is_finite() || frequency <= 0.0 {
            return Err(format!(
                "Line {} needs a positive, finite frequency in Hz.",
                index + 1
            ));
        }
        let level = fields
            .next()
            .and_then(|field| field.parse::<f64>().ok())
            .filter(|level| level.is_finite())
            .ok_or_else(|| format!("Line {} needs a numeric sound level in dB SPL.", index + 1))?;
        points.push((frequency, level));
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|next, kept| next.0 == kept.0);
    if points.len() < 8 {
        return Err("Expected at least eight distinct frequency and sound level pairs in a TXT or CSV file.".into());
    }
    Ok(points)
}

/// Resamples onto `points` log-spaced frequencies between the
/// curve's own bounds (for compact persistence).
pub(crate) fn downsample(points: &[(f64, f64)], count: usize) -> Vec<(f64, f64)> {
    if points.len() <= count || count < 2 {
        return points.to_vec();
    }
    let (first, last) = (points[0].0, points[points.len() - 1].0);
    (0..count)
        .filter_map(|i| {
            let at = match i {
                0 => first,
                i if i == count - 1 => last,
                _ => {
                    let position = i as f64 / (count - 1) as f64;
                    (first.ln() + position * (last.ln() - first.ln()))
                        .exp()
                        .clamp(first, last)
                }
            };
            sample_log(points, at).map(|spl| (at, spl))
        })
        .collect()
}

pub(crate) fn sample_log(points: &[(f64, f64)], at: f64) -> Option<f64> {
    if points.len() < 2 || at < points[0].0 || at > points[points.len() - 1].0 {
        return None;
    }
    let upper = points.partition_point(|point| point.0 < at);
    if upper == 0 {
        return Some(points[0].1);
    }
    if upper >= points.len() {
        return Some(points[points.len() - 1].1);
    }
    let ((x0, y0), (x1, y1)) = (points[upper - 1], points[upper]);
    let t = (at.ln() - x0.ln()) / (x1.ln() - x0.ln());
    Some(y0 + t * (y1 - y0))
}

/// Headline numbers for an imported curve.
pub(crate) struct CurveStats {
    pub(crate) mean_level: f64,
    pub(crate) low_3db: Option<f64>,
    pub(crate) high_3db: Option<f64>,
    /// Peak-to-peak deviation in the 100 Hz–10 kHz band.
    pub(crate) band_deviation: f64,
}

/// Computes mean level, -3 dB points (relative to the 200 Hz–2 kHz
/// average), and midband deviation.
pub(crate) fn stats(points: &[(f64, f64)]) -> CurveStats {
    let reference: Vec<f64> = points
        .iter()
        .filter(|(f, _)| (200.0..=2000.0).contains(f))
        .map(|(_, spl)| *spl)
        .collect();
    let mean_level = if reference.is_empty() {
        points.iter().map(|(_, spl)| *spl).sum::<f64>() / points.len().max(1) as f64
    } else {
        reference.iter().sum::<f64>() / reference.len() as f64
    };
    let threshold = mean_level - 3.0;
    let low_3db = points
        .windows(2)
        .find(|pair| pair[0].1 < threshold && pair[1].1 >= threshold)
        .map(|pair| pair[1].0);
    let high_3db = points
        .windows(2)
        .rev()
        .find(|pair| pair[1].1 < threshold && pair[0].1 >= threshold)
        .map(|pair| pair[0].0);
    let band: Vec<f64> = points
        .iter()
        .filter(|(f, _)| (100.0..=10_000.0).contains(f))
        .map(|(_, spl)| *spl)
        .collect();
    let band_deviation = if band.is_empty() {
        0.0
    } else {
        band.iter().cloned().fold(f64::MIN, f64::max)
            - band.iter().cloned().fold(f64::MAX, f64::min)
    };
    CurveStats {
        mean_level,
        low_3db,
        high_3db,
        band_deviation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rew_and_csv_exports() {
        let rew = "* Measurement data\n20.0 80.1 10.0\n25.0 82.0 -5.0\n31.5 84.0 0.0\n40 85 0\n50 86 0\n63 87 0\n80 88 0\n100 89 0\n";
        let points = parse_curve_text(rew).unwrap();
        assert_eq!(points.len(), 8);
        assert_eq!(points[0], (20.0, 80.1));
        let csv = "frequency,spl\n20,80\n40,84\n80,88\n160,90\n320,90\n640,89\n1280,88\n2560,87\n";
        assert_eq!(parse_curve_text(csv).unwrap().len(), 8);
        assert!(parse_curve_text("no numbers here").is_err());
        assert!(
            parse_curve_text("20,broken")
                .unwrap_err()
                .contains("Line 1")
        );
        assert!(
            parse_curve_text("inf,80")
                .unwrap_err()
                .contains("positive, finite frequency")
        );
    }

    #[test]
    fn stats_find_band_edges() {
        let points: Vec<(f64, f64)> = (0..=120)
            .map(|i| {
                let f = 20.0 * 1000f64.powf(f64::from(i) / 120.0);
                let spl = 90.0 - (400.0 / f).min(30.0) - (f / 2000.0).min(30.0);
                (f, spl)
            })
            .collect();
        let stats = stats(&points);
        assert!(
            (85.0..95.0).contains(&stats.mean_level),
            "{}",
            stats.mean_level
        );
        assert!(stats.low_3db.is_some());
        assert!(stats.high_3db.is_some());
        assert!(stats.band_deviation > 1.0);
        assert_eq!(downsample(&points, 24).len(), 24);
    }
}
