//! Acoustic calculations and plot styling shared by the graph generator and renderers.

// Rust guideline compliant 2026-10-09

pub mod plot_style;

/// Default plot bounds in milliseconds, with room for bass delay and small negatives.
pub const GROUP_DELAY_RANGE_MS: [f64; 2] = [-5.0, 20.0];

/// Frequencies of the audibility curves, including the two extrapolated endpoints.
pub const GROUP_DELAY_AUDIBILITY_HZ: [f64; 7] =
    [20.0, 500.0, 1_000.0, 2_000.0, 3_000.0, 4_000.0, 20_000.0];

/// A group-delay audibility reference curve.
#[derive(Debug, Clone, Copy)]
pub struct GroupDelayAudibility {
    /// Legend label.
    pub label: &'static str,
    /// Color for color plots.
    pub rgb: [u8; 3],
    /// Gray level for monochrome plots.
    pub gray: u8,
    /// Delay in milliseconds at each reference frequency.
    pub ms: [f64; GROUP_DELAY_AUDIBILITY_HZ.len()],
}

/// Confidence bounds for detecting a positive group-delay peak with a pink impulse.
///
/// From Liski, Mäkivirta and Välimäki (2021), Table III,
/// DOI 10.1109/TASLP.2021.3087969. The extensions to 20 Hz and 20 kHz
/// hold the nearest tested value constant.
pub const GROUP_DELAY_AUDIBILITY: [GroupDelayAudibility; 2] = [
    GroupDelayAudibility {
        label: "GD audibility warning",
        rgb: [179, 107, 0],
        gray: 130,
        ms: [0.77, 0.77, 0.65, 0.27, 0.22, 0.25, 0.25],
    },
    GroupDelayAudibility {
        label: "GD audibility alarm",
        rgb: [197, 59, 68],
        gray: 75,
        ms: [1.47, 1.47, 0.99, 0.81, 0.42, 0.69, 0.69],
    },
];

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
