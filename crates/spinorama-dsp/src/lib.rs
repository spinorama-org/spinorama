//! Acoustic calculations shared by the graph generator and renderer.

// Rust guideline compliant 2026-10-09

/// Default plot bounds in milliseconds, with room for bass delay and small negatives.
pub const GROUP_DELAY_RANGE_MS: [f64; 2] = [-5.0, 20.0];

/// Estimates smoothed group delay in milliseconds at each measured frequency.
///
/// Phase must already be unwrapped in degrees, with one value per positive,
/// strictly increasing frequency in Hz. The slope over a one-third-octave
/// window reduces phase noise while preserving a constant delay exactly.
/// Windows stop at gaps and measurement endpoints.
#[must_use]
pub fn group_delay_ms(freq_hz: &[f64], phase_deg: &[f64]) -> Vec<f64> {
    let mut delay = vec![f64::NAN; freq_hz.len()];
    if freq_hz.len() != phase_deg.len()
        || !freq_hz.iter().all(|f| f.is_finite() && *f > 0.0)
        || !freq_hz.windows(2).all(|pair| pair[0] < pair[1])
    {
        return delay;
    }

    let half_window_ratio = 2.0_f64.powf(1.0 / 6.0);
    let mut offset = 0;
    for phase in phase_deg.chunk_by(|a, b| a.is_finite() == b.is_finite()) {
        let end = offset + phase.len();
        if phase.len() >= 2 && phase[0].is_finite() {
            let freq = &freq_hz[offset..end];
            for (&f, value) in freq.iter().zip(&mut delay[offset..end]) {
                let lo = (f / half_window_ratio).max(freq[0]);
                let hi = (f * half_window_ratio).min(freq[freq.len() - 1]);
                let phase_delta = interpolate(freq, phase, hi) - interpolate(freq, phase, lo);
                // -d(phase)/d(frequency), converted from degrees/Hz to ms.
                *value = -1000.0 * phase_delta / (360.0 * (hi - lo));
            }
        }
        offset = end;
    }
    delay
}

fn interpolate(freq: &[f64], phase: &[f64], target: f64) -> f64 {
    let hi = freq.partition_point(|&f| f < target);
    if hi == 0 {
        return phase[0];
    }
    let lo = hi - 1;
    let fraction = (target - freq[lo]) / (freq[hi] - freq[lo]);
    phase[lo] + fraction * (phase[hi] - phase[lo])
}
