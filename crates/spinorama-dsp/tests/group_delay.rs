use spinorama_dsp::group_delay_ms;

#[test]
fn octave_smoothing_rejects_phase_ripple_without_changing_the_delay() {
    let freq: Vec<_> = (-16..=16)
        .map(|i| 100.0 * 2.0_f64.powf(f64::from(i) / 48.0))
        .collect();
    let phase: Vec<_> = freq
        .iter()
        .zip(-16..=16)
        .map(|(f, i)| {
            let ripple = (f64::from(i) * std::f64::consts::FRAC_PI_4).sin();
            -360.0 * f * 0.030 + 8.0 * ripple
        })
        .collect();

    let delay = group_delay_ms(&freq, &phase);
    assert!((delay[16] - 30.0).abs() < 1e-9);
}
