//! On-device AutoEQ: optimize a PEQ preset locally with Rust
//! AutoEQ (`autoeq-workflow`), mirroring the generator defaults
//! (7 peaking filters, Q 0.25–3, ±3 dB, 48 kHz, seeded DE).
//!
//! Speakers optimize the Olive preference score over the loaded
//! CEA2034 curves; headphones optimize the Harman score against the
//! embedded 2019 targets selected by shape. Results become regular
//! published-library presets (persisted in preferences), so every
//! downstream feature — plot, comparison, export — reuses them.

use std::collections::HashMap;

use autoeq_workflow::iir::{Biquad, BiquadFilterType, Peq};
use autoeq_workflow::{
    Curve, LossType, OptimParams, OptimizationConfig, PeqModel, iir, optimize_headphone,
    perform_optimization, setup_objective_data, x2peq,
};
use gpui::{Context, Window};
use ndarray::Array1;

use super::spinorama_app::SpinoramaApp;
use crate::eq::{EqKind, Filter, Preset};

const SAMPLE_RATE: f64 = 48_000.0;
const NUM_FILTERS: usize = 7;

fn make_curve(freq: &[f64], spl: &[f64]) -> Curve {
    Curve {
        freq: Array1::from_vec(freq.to_vec()),
        spl: Array1::from_vec(spl.to_vec()),
        phase: None,
        ..Default::default()
    }
}

fn filter_type_code(kind: BiquadFilterType) -> u8 {
    match kind {
        BiquadFilterType::Lowpass => 0,
        BiquadFilterType::Highpass => 1,
        BiquadFilterType::Bandpass => 2,
        BiquadFilterType::Peak => 3,
        BiquadFilterType::Notch => 4,
        BiquadFilterType::Lowshelf => 5,
        BiquadFilterType::Highshelf => 6,
        _ => 3,
    }
}

fn peq_to_preset(peq: &Peq, display_name: &str) -> Preset {
    let freqs: Vec<f64> = (0..1000)
        .map(|i| 20.0 * 10f64.powf(3.0 * f64::from(i) / 999.0))
        .collect();
    let response = iir::peq_spl(&Array1::from_vec(freqs), peq);
    let overall = response
        .iter()
        .fold(0.0_f64, |acc, value| acc.max((*value).max(0.0)));
    let preamp = if peq.is_empty() {
        0.0
    } else {
        (-overall * 10.0).round() / 10.0
    };
    Preset {
        display_name: display_name.to_owned(),
        filename: String::new(),
        preamp_gain: preamp,
        peq: peq
            .iter()
            .map(|(_, biquad): &(f64, Biquad)| Filter {
                kind: filter_type_code(biquad.filter_type),
                freq: biquad.freq,
                q: biquad.q,
                gain: biquad.db_gain,
            })
            .collect(),
    }
}

/// Optimizes a speaker preset for preference score from CEA2034
/// curves as `(name, freq, spl)` triples.
pub(super) fn generate_speaker_preset(
    curves: Vec<(String, Vec<f64>, Vec<f64>)>,
    maxeval: usize,
) -> Result<Preset, String> {
    let mut spin: HashMap<String, (Vec<f64>, Vec<f64>)> = curves
        .into_iter()
        .map(|(name, freq, spl)| (name, (freq, spl)))
        .collect();
    // The score objective needs the full CEA2034 set; derive the
    // estimated in-room response when the payload omits it
    // (spinorama-generate cea2034::estimated_inroom_from).
    if !spin.contains_key("Estimated In-Room Response")
        && let (Some(lw), Some(er)) = (
            spin.get("Listening Window").cloned(),
            spin.get("Early Reflections").cloned(),
        )
        && let Some(sp) = spin.get("Sound Power").cloned()
    {
        let to_pressure = |spl: f64| 10f64.powf(spl / 10.0);
        let estimated: Vec<f64> = lw
            .1
            .iter()
            .zip(&er.1)
            .zip(&sp.1)
            .map(|((lw, er), sp)| {
                10.0 * (0.12 * to_pressure(*lw) + 0.44 * to_pressure(*er) + 0.44 * to_pressure(*sp))
                    .log10()
            })
            .collect();
        spin.insert("Estimated In-Room Response".into(), (lw.0, estimated));
    }
    let (freq, measured) = spin
        .get("Estimated In-Room Response")
        .or_else(|| spin.get("Listening Window"))
        .ok_or("CEA2034 curves are incomplete")?
        .clone();
    let mut config = OptimizationConfig::speaker_defaults();
    config.num_filters = NUM_FILTERS;
    config.loss = LossType::SpeakerScore;
    config.peq_model = PeqModel::Pk;
    config.min_q = 0.25;
    config.max_q = 3.0;
    config.min_db = -3.0;
    config.max_db = 3.0;
    config.min_freq = 20.0;
    config.max_freq = 20_000.0;
    config.sample_rate = SAMPLE_RATE;
    config.maxeval = maxeval;
    config.population = 100;
    config.seed = Some(42);
    config.algo = "autoeq:de".to_owned();
    let params = OptimParams::from(&config);

    let input = make_curve(&freq, &measured);
    let deviation = make_curve(&freq, &vec![0.0; freq.len()]);
    let spin_curves: HashMap<String, Curve> = spin
        .iter()
        .map(|(name, (f, s))| (name.clone(), make_curve(f, s)))
        .collect();
    let (objective, _) =
        setup_objective_data(&params, &input, &input, &deviation, &Some(spin_curves))
            .map_err(|error| format!("{error}"))?;
    let x = perform_optimization(&params, &objective).map_err(|error| format!("{error}"))?;
    let peq = x2peq(&x, SAMPLE_RATE, PeqModel::Pk);
    Ok(peq_to_preset(&peq, "Generated on this device"))
}

/// Room EQ from an in-room measurement: cut-only peaking filters
/// below the transition region against the curve's own tilt line,
/// so tonality is preserved while modal peaks are tamed.
pub(super) fn generate_room_eq_preset(
    freq: Vec<f64>,
    spl: Vec<f64>,
    maxeval: usize,
) -> Result<Preset, String> {
    if freq.len() != spl.len() || freq.len() < 16 {
        return Err("The measurement has too few points for room EQ.".into());
    }
    // Tilt line: least-squares fit of level vs log frequency over
    // 100 Hz-1 kHz, with the slope clamped to a natural room tilt.
    let fit: Vec<(f64, f64)> = freq
        .iter()
        .zip(&spl)
        .filter(|(f, _)| (100.0..=1000.0).contains(*f))
        .map(|(f, s)| ((f / 100.0).log10(), *s))
        .collect();
    if fit.len() < 4 {
        return Err("The measurement does not cover 100 Hz-1 kHz.".into());
    }
    let n = fit.len() as f64;
    let (sx, sy) = fit
        .iter()
        .fold((0.0, 0.0), |(x, y), (fx, sy)| (x + fx, y + sy));
    let (mx, my) = (sx / n, sy / n);
    let slope = (fit.iter().map(|(x, y)| (x - mx) * (y - my)).sum::<f64>()
        / fit.iter().map(|(x, _)| (x - mx).powi(2)).sum::<f64>())
    .clamp(-4.0, 0.0);
    let target: Vec<f64> = freq
        .iter()
        .map(|f| my + slope * ((f / 100.0).log10() - mx))
        .collect();

    let mut config = OptimizationConfig::speaker_defaults();
    config.num_filters = 8;
    config.loss = LossType::SpeakerFlat;
    config.peq_model = PeqModel::Pk;
    config.min_q = 0.5;
    config.max_q = 8.0;
    config.min_db = -12.0;
    config.max_db = 0.0;
    config.min_freq = 20.0;
    config.max_freq = 500.0;
    config.sample_rate = SAMPLE_RATE;
    config.maxeval = maxeval;
    config.population = 80;
    config.seed = Some(42);
    config.algo = "autoeq:de".to_owned();
    let params = OptimParams::from(&config);
    let input = make_curve(&freq, &spl);
    let target_curve = make_curve(&freq, &target);
    let deviation_spl: Vec<f64> = target.iter().zip(&spl).map(|(t, m)| t - m).collect();
    let deviation = make_curve(&freq, &deviation_spl);
    let (objective, _) = setup_objective_data(&params, &input, &target_curve, &deviation, &None)
        .map_err(|error| format!("{error}"))?;
    let x = perform_optimization(&params, &objective).map_err(|error| format!("{error}"))?;
    let peq = x2peq(&x, SAMPLE_RATE, PeqModel::Pk);
    Ok(peq_to_preset(&peq, "Room EQ (generated)"))
}

/// Optimizes a headphone preset for the Harman score against the
/// embedded 2019 target for the headphone shape.
pub(super) fn generate_headphone_preset(
    freq: Vec<f64>,
    spl: Vec<f64>,
    shape: &str,
    maxeval: Option<usize>,
) -> Result<Preset, String> {
    let target_csv = if matches!(shape, "in-ear" | "earbud") {
        include_str!("../../../../datas/headphone_targets/harman_inear_2019.csv")
    } else {
        include_str!("../../../../datas/headphone_targets/harman_overear_2019.csv")
    };
    let target = parse_target_csv(target_csv)?;
    let directory = std::env::temp_dir().join("spinorama-autoeq");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let curve_path = directory.join("headphone-curve.csv");
    let mut text = String::from("frequency,spl\n");
    for (f, s) in freq.iter().zip(&spl) {
        text.push_str(&format!("{f},{s}\n"));
    }
    std::fs::write(&curve_path, text).map_err(|error| error.to_string())?;

    let mut config = OptimizationConfig::headphone_defaults();
    config.num_filters = NUM_FILTERS;
    config.loss = LossType::HeadphoneScore;
    config.peq_model = PeqModel::Pk;
    config.min_freq = 20.0;
    config.max_freq = 6_000.0;
    config.algo = "autoeq:cmaes".to_owned();
    config.seed = Some(42);
    if let Some(maxeval) = maxeval {
        config.maxeval = maxeval;
    }
    let params = OptimParams::from(&config);
    let result = optimize_headphone::<
        fn(&autoeq_workflow::ProgressUpdate) -> autoeq_workflow::de::CallbackAction,
    >(&curve_path, &target, &params, None, None)
    .map_err(|error| format!("{error}"))?;
    let peq: Peq = result.biquads.iter().map(|b| (1.0, b.clone())).collect();
    Ok(peq_to_preset(&peq, "Generated on this device"))
}

fn parse_target_csv(text: &str) -> Result<Curve, String> {
    let (mut freq, mut spl) = (Vec::new(), Vec::new());
    for line in text.lines().skip(1) {
        let mut fields = line.split(',');
        let (Some(f), Some(s)) = (fields.next(), fields.next()) else {
            continue;
        };
        if let (Ok(f), Ok(s)) = (f.trim().parse::<f64>(), s.trim().parse::<f64>()) {
            freq.push(f);
            spl.push(s);
        }
    }
    if freq.len() < 2 {
        return Err("embedded Harman target is empty".into());
    }
    Ok(make_curve(&freq, &spl))
}

impl SpinoramaApp {
    /// Generates an EQ preset on-device for the current speaker or
    /// headphone measurement and opens it in the EQ library.
    pub(super) fn generate_eq_on_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.eq.generating {
            return;
        }
        let (kind, product, task) = if self.page == super::navigation::Page::HeadphoneDetail {
            let Some(graph) = self.headphone_graph() else {
                return;
            };
            let crate::app::headphones::Plot::Interactive(plot) = &self.headphones.plot else {
                return;
            };
            let Some(trace) = plot.traces.first() else {
                return;
            };
            let (freq, spl) = (trace.x.clone(), trace.y.clone());
            let product = graph.name.clone();
            let shape = self
                .headphones
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.0.get(&product))
                .map(|headphone| headphone.shape.clone())
                .unwrap_or_else(|| "over-ear".into());
            let task = cx
                .background_executor()
                .spawn(async move { generate_headphone_preset(freq, spl, &shape, None) });
            (EqKind::Headphone, product, task)
        } else {
            if self.cea2034_curves.is_empty() || self.pictures_only() {
                return;
            }
            let curves: Vec<_> = self
                .cea2034_curves
                .iter()
                .map(|(name, curve)| (name.clone(), curve.freq.to_vec(), curve.spl.to_vec()))
                .collect();
            let product = self.selected_speaker.clone().unwrap_or_default();
            let task = cx
                .background_executor()
                .spawn(async move { generate_speaker_preset(curves, 10_000) });
            (EqKind::Speaker, product, task)
        };
        self.eq.generating = true;
        self.eq.generation_status = Some("Generating EQ on this device…".into());
        cx.notify();
        cx.spawn_in(window, async move |app, cx| {
            let result = task.await;
            let _ = app.update(cx, |app, cx| {
                app.eq.generating = false;
                match result {
                    Ok(preset) => {
                        app.store_generated_preset(kind, product.clone(), preset, cx);
                        app.open_eq(kind, Some(product), cx);
                    }
                    Err(error) => {
                        app.eq.generation_status = Some(format!("EQ generation failed. {error}"));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Persists a generated preset and merges it into the loaded
    /// library under the `generated` key.
    /// Generates a room EQ preset from an imported measurement and
    /// opens it in the EQ library.
    pub(super) fn generate_room_eq(
        &mut self,
        entry: &crate::preferences::ImportedMeasurement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.eq.generating {
            return;
        }
        let product = entry.name.clone();
        let freq: Vec<f64> = entry.points.iter().map(|point| point.0).collect();
        let spl: Vec<f64> = entry.points.iter().map(|point| point.1).collect();
        self.eq.generating = true;
        self.eq.generation_status = Some("Generating room EQ on this device…".into());
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { generate_room_eq_preset(freq, spl, 8_000) });
        cx.spawn_in(window, async move |app, cx| {
            let result = task.await;
            let _ = app.update(cx, |app, cx| {
                app.eq.generating = false;
                match result {
                    Ok(preset) => {
                        app.store_generated_preset_keyed(
                            EqKind::Speaker,
                            product.clone(),
                            "room-eq",
                            preset,
                            cx,
                        );
                        app.open_eq(EqKind::Speaker, Some(product), cx);
                    }
                    Err(error) => {
                        app.eq.generation_status =
                            Some(format!("Room EQ generation failed. {error}"));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn store_generated_preset(
        &mut self,
        kind: EqKind,
        product: String,
        preset: Preset,
        cx: &mut Context<Self>,
    ) {
        self.store_generated_preset_keyed(kind, product, "generated", preset, cx);
    }

    fn store_generated_preset_keyed(
        &mut self,
        kind: EqKind,
        product: String,
        key: &str,
        preset: Preset,
        cx: &mut Context<Self>,
    ) {
        let entry = crate::preferences::GeneratedEq {
            kind: kind.key().to_owned(),
            product: product.clone(),
            key: key.to_owned(),
            preset: preset.clone(),
        };
        let _ = self.local_state.update(|preferences| {
            preferences.generated_eq.retain(|existing| {
                !(existing.kind == entry.kind
                    && existing.product == entry.product
                    && existing.key == entry.key)
            });
            preferences.generated_eq.push(entry.clone());
            Ok(())
        });
        self.eq.generated.retain(|existing| {
            !(existing.kind == entry.kind
                && existing.product == entry.product
                && existing.key == entry.key)
        });
        self.eq.generated.push(entry);
        self.eq.merge_generated(kind);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spin_with_bump() -> Vec<(String, Vec<f64>, Vec<f64>)> {
        let freq: Vec<f64> = (0..=120)
            .map(|i| 20.0 * 1000f64.powf(f64::from(i) / 120.0))
            .collect();
        let bump = |f: f64| 90.0 + 5.0 * (-((f.ln() - 1000f64.ln()).powi(2)) / 0.08).exp();
        [
            "On Axis",
            "Listening Window",
            "Early Reflections",
            "Sound Power",
        ]
        .iter()
        .map(|name| {
            (
                name.to_string(),
                freq.clone(),
                freq.iter().map(|&f| bump(f)).collect(),
            )
        })
        .collect()
    }

    #[test]
    fn generated_speaker_preset_flattens_the_bump() {
        let preset = generate_speaker_preset(spin_with_bump(), 300).expect("optimization runs");
        assert!(!preset.peq.is_empty());
        assert!(preset.preamp_gain <= 0.0);
        let freq: Vec<f64> = (0..=120)
            .map(|i| 20.0 * 1000f64.powf(f64::from(i) / 120.0))
            .collect();
        let response = preset.response_db(&freq, SAMPLE_RATE);
        let at_bump = response[60];
        assert!(at_bump < -1.0, "expected a cut near 1 kHz, got {at_bump}");
    }

    #[test]
    fn room_eq_cuts_only_below_transition() {
        let freq: Vec<f64> = (0..=120)
            .map(|i| 20.0 * 1000f64.powf(f64::from(i) / 120.0))
            .collect();
        // Flat with a +9 dB modal peak at 60 Hz.
        let spl: Vec<f64> = freq
            .iter()
            .map(|f| 85.0 + 9.0 * (-((f.ln() - 60f64.ln()).powi(2)) / 0.02).exp())
            .collect();
        let preset = generate_room_eq_preset(freq.clone(), spl, 300).expect("room eq runs");
        assert!(!preset.peq.is_empty());
        assert!(
            preset.peq.iter().all(|filter| filter.gain <= 0.01),
            "room EQ must only cut: {:?}",
            preset.peq.iter().map(|f| f.gain).collect::<Vec<_>>()
        );
        assert!(
            preset.peq.iter().all(|filter| filter.freq <= 500.0),
            "room EQ stays below the transition region"
        );
        let corrected = preset.response_db(&[60.0], 48_000.0)[0];
        assert!(corrected < -1.5, "peak should be cut, response {corrected}");
    }

    #[test]
    fn generated_headphone_preset_has_filters() {
        let freq: Vec<f64> = (0..=96)
            .map(|i| 20.0 * 1000f64.powf(f64::from(i) / 96.0))
            .collect();
        let spl: Vec<f64> = freq
            .iter()
            .map(|&f| 90.0 + (f / 1000.0).log10() * 4.0)
            .collect();
        let preset = generate_headphone_preset(freq, spl, "over-ear", Some(200))
            .expect("headphone optimization runs");
        assert!(!preset.peq.is_empty());
    }
}
