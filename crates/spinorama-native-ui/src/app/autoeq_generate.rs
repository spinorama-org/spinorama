//! On-device parametric EQ for speaker, headphone, and room measurements.

use std::collections::HashMap;

use autoeq_workflow::iir::{Biquad, BiquadFilterType, Peq};
use autoeq_workflow::{
    Curve, LossType, OptimParams, OptimizationConfig, PeqModel, VisualizationGridConfig, iir,
    optimize_headphone_with_grid, perform_optimization, setup_objective_data, x2peq,
};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Window, div, px};
use gpui_ui_kit::{Button, ButtonVariant, Input};
use ndarray::Array1;
use sha2::{Digest, Sha256};

use super::spinorama_app::SpinoramaApp;
use super::text_input::with_software_keyboard;
use crate::eq::{EqKind, Filter, Preset};
use crate::headphones::headphone_target;
use crate::preferences::{EqGeneration, EqGenerationResponse};

const SAMPLE_RATE: f64 = 48_000.0;
const FIELDS: [(&str, &str); 8] = [
    ("autoeq-filter-count", "Peak filters"),
    ("autoeq-max-evaluations", "Evaluation budget"),
    ("autoeq-min-q", "Minimum Q"),
    ("autoeq-max-q", "Maximum Q"),
    ("autoeq-min-gain", "Minimum gain (dB)"),
    ("autoeq-max-gain", "Maximum gain (dB)"),
    ("autoeq-min-frequency", "Minimum frequency (Hz)"),
    ("autoeq-max-frequency", "Maximum frequency (Hz)"),
];
const ALGORITHMS: [(&str, &str); 2] = [
    ("autoeq:de", "Differential evolution"),
    ("autoeq:cmaes", "CMA-ES"),
];

fn objective_label(loss: LossType) -> &'static str {
    match loss {
        LossType::SpeakerScore => "Olive speaker preference",
        LossType::SpeakerFlat => "Flatten the listening window",
        LossType::SpeakerFlatAsymmetric => "Reduce peaks in the room response",
        LossType::HeadphoneScore => "Harman target preference",
        LossType::HeadphoneFlat => "Match the headphone target",
        _ => "Custom AutoEQ objective",
    }
}

fn algorithm_label(algo: &str) -> &str {
    ALGORITHMS
        .iter()
        .find(|(key, _)| *key == algo)
        .map_or(algo, |(_, label)| label)
}

struct GeneratedResult {
    preset: Preset,
    target: Option<String>,
    metric: String,
    before: f64,
    after: f64,
    response: EqGenerationResponse,
}

impl GeneratedResult {
    fn metrics(
        preset: Preset,
        target: Option<String>,
        metric: String,
        (before, after): (f64, f64),
        response: EqGenerationResponse,
    ) -> Result<Self, String> {
        if !before.is_finite() || !after.is_finite() {
            return Err("The measured response could not be scored.".into());
        }
        Ok(Self {
            preset,
            target,
            metric,
            before,
            after,
            response,
        })
    }
}

fn valid_response(frequencies: &[f64], spl: &[f64]) -> bool {
    frequencies.len() >= 2
        && frequencies.len() == spl.len()
        && frequencies.iter().all(|f| f.is_finite() && *f > 0.0)
        && frequencies.windows(2).all(|pair| pair[0] < pair[1])
        && spl.iter().all(|value| value.is_finite())
}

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

fn generate_speaker_preset(
    curves: Vec<(String, Vec<f64>, Vec<f64>)>,
    config: &OptimizationConfig,
) -> Result<GeneratedResult, String> {
    let mut spin: HashMap<String, (Vec<f64>, Vec<f64>)> = curves
        .into_iter()
        .map(|(name, freq, spl)| (name, (freq, spl)))
        .collect();
    if spin.values().any(|(freq, spl)| !valid_response(freq, spl)) {
        return Err("The CEA2034 measurement contains invalid response points.".into());
    }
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
        if lw.0 != er.0 || lw.0 != sp.0 {
            return Err("The CEA2034 curves use different frequency grids.".into());
        }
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
    let curve_name = if config.loss == LossType::SpeakerFlat {
        "Listening Window"
    } else {
        "Estimated In-Room Response"
    };
    let (freq, measured) = spin
        .get(curve_name)
        .ok_or("CEA2034 curves are incomplete.")?;
    if [
        "On Axis",
        "Listening Window",
        "Sound Power",
        "Estimated In-Room Response",
    ]
    .iter()
    .any(|name| {
        spin.get(*name)
            .is_none_or(|(f, s)| f != freq || s.len() != freq.len())
    }) {
        return Err(
            "Scoring requires a complete CEA2034 measurement on one frequency grid.".into(),
        );
    }
    let params = OptimParams::from(config);

    let input = make_curve(freq, measured);
    let (mut sum, mut count) = (0.0, 0);
    for (frequency, spl) in freq.iter().zip(measured) {
        if (config.min_freq..=config.max_freq).contains(frequency) {
            sum += spl;
            count += 1;
        }
    }
    if count < 2 {
        return Err("The measurement has too few points in the correction range.".into());
    }
    let target = make_curve(freq, &vec![sum / f64::from(count); freq.len()]);
    let deviation = Curve {
        freq: input.freq.clone(),
        spl: &target.spl - &input.spl,
        ..Default::default()
    };
    let spin_curves: HashMap<String, Curve> = spin
        .iter()
        .map(|(name, (f, s))| (name.clone(), make_curve(f, s)))
        .collect();
    let (objective, _) =
        setup_objective_data(&params, &input, &target, &deviation, &Some(spin_curves))
            .map_err(|error| error.to_string())?;
    let x = perform_optimization(&params, &objective).map_err(|error| error.to_string())?;
    let peq = x2peq(&x, SAMPLE_RATE, PeqModel::Pk);
    let score_data = objective
        .speaker_score_data
        .as_ref()
        .ok_or("CEA2034 scoring is unavailable.")?;
    let score = |response: &Array1<f64>| {
        autoeq_workflow::loss::speaker_score_loss(score_data, &input.freq, response)
    };
    let response = iir::peq_spl(&input.freq, &peq);
    let grid = autoeq_workflow::read::create_log_frequency_grid(
        240,
        freq[0].max(20.0),
        freq[freq.len() - 1].min(20_000.0),
    );
    let reference = autoeq_workflow::read::interpolate_log_space(&grid, &input);
    let corrected = &reference.spl + iir::peq_spl(&grid, &peq);
    GeneratedResult::metrics(
        peq_to_preset(&peq, "Generated on this device"),
        None,
        "Olive speaker preference score (higher is better)".into(),
        (score(&Array1::zeros(freq.len())), score(&response)),
        EqGenerationResponse {
            frequencies: grid.to_vec(),
            reference: reference.spl.to_vec(),
            corrected: corrected.to_vec(),
            target: None,
        },
    )
}

/// Room EQ from an in-room measurement: cut-only peaking filters
/// below the transition region against the curve's own tilt line,
/// so tonality is preserved while modal peaks are tamed.
fn generate_room_eq_preset(
    freq: Vec<f64>,
    spl: Vec<f64>,
    config: &OptimizationConfig,
) -> Result<GeneratedResult, String> {
    if freq.len() < 16 || !valid_response(&freq, &spl) {
        return Err(
            "Room EQ requires a measurement with at least 16 valid response points.".into(),
        );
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

    let params = OptimParams::from(config);
    let low = config.min_freq.max(freq[0]);
    let high = config.max_freq.min(freq[freq.len() - 1]);
    if low >= high || freq.iter().filter(|f| (low..=high).contains(*f)).count() < 4 {
        return Err("The room measurement has too few points in the correction range.".into());
    }
    let input = make_curve(&freq, &spl);
    let target_curve = make_curve(&freq, &target);
    let deviation_spl: Vec<f64> = target.iter().zip(&spl).map(|(t, m)| t - m).collect();
    let deviation = make_curve(&freq, &deviation_spl);
    let (objective, _) = setup_objective_data(&params, &input, &target_curve, &deviation, &None)
        .map_err(|error| format!("{error}"))?;
    let x = perform_optimization(&params, &objective).map_err(|error| format!("{error}"))?;
    let peq = x2peq(&x, SAMPLE_RATE, PeqModel::Pk);
    let grid = autoeq_workflow::read::create_log_frequency_grid(200, low, high);
    let measured = autoeq_workflow::read::interpolate_log_space(&grid, &input);
    let target = autoeq_workflow::read::interpolate_log_space(&grid, &target_curve);
    let error = &measured.spl - &target.spl;
    let rms = |error: &Array1<f64>| (error.dot(error) / error.len() as f64).sqrt();
    let correction = iir::peq_spl(&grid, &peq);
    let corrected = &measured.spl + &correction;
    GeneratedResult::metrics(
        peq_to_preset(&peq, "Room EQ (generated)"),
        Some("Tilt fitted to the measurement from 100 Hz to 1 kHz".into()),
        format!("RMS target error ({low:.0}–{high:.0} Hz, dB; lower is better)"),
        (rms(&error), rms(&(error + correction))),
        EqGenerationResponse {
            frequencies: grid.to_vec(),
            reference: measured.spl.to_vec(),
            corrected: corrected.to_vec(),
            target: Some(target.spl.to_vec()),
        },
    )
}

fn generate_headphone_preset(
    freq: Vec<f64>,
    spl: Vec<f64>,
    shape: &str,
    config: &OptimizationConfig,
) -> Result<GeneratedResult, String> {
    if !valid_response(&freq, &spl) {
        return Err("The headphone measurement contains invalid response points.".into());
    }
    let (target_label, target_csv) = headphone_target(shape);
    let target = parse_target_csv(target_csv)?;
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let curve_path = directory.path().join("headphone-curve.csv");
    let mut text = String::from("frequency,spl\n");
    for (f, s) in freq.iter().zip(&spl) {
        text.push_str(&format!("{f},{s}\n"));
    }
    std::fs::write(&curve_path, text).map_err(|error| error.to_string())?;

    let params = OptimParams::from(config);
    let grid = VisualizationGridConfig {
        points: 200,
        min_freq: Some(20.0),
        max_freq: Some(20_000.0),
    };
    let result = optimize_headphone_with_grid::<
        fn(&autoeq_workflow::ProgressUpdate) -> autoeq_workflow::de::CallbackAction,
    >(&curve_path, &target, &params, &grid, None, None)
    .map_err(|error| error.to_string())?;
    let peq: Peq = result.biquads.iter().map(|b| (1.0, b.clone())).collect();
    let curves = result.curves;
    let data = autoeq_workflow::loss::HeadphoneLossData::new(config.smooth, config.smooth_n);
    let measured = make_curve(&freq, &spl);
    let corrected = Curve {
        freq: measured.freq.clone(),
        spl: &measured.spl + iir::peq_spl(&measured.freq, &peq),
        ..Default::default()
    };
    let score =
        |response| autoeq_workflow::loss::headphone_loss_with_target(&data, response, &target);
    GeneratedResult::metrics(
        peq_to_preset(&peq, "Generated on this device"),
        Some(target_label.into()),
        "Harman target preference score (higher is better)".into(),
        (score(&measured), score(&corrected)),
        EqGenerationResponse {
            frequencies: curves.frequencies,
            reference: curves.input_curve,
            corrected: curves.corrected_curve,
            target: Some(curves.target_curve),
        },
    )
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

#[derive(Clone, PartialEq)]
enum GenerationInput {
    Speaker(crate::catalog::MeasurementRef),
    Headphone(crate::headphones::HeadphoneGraph),
    Room(crate::preferences::ImportedMeasurement),
}

impl GenerationInput {
    fn version_label(&self) -> String {
        match self {
            Self::Speaker(source) if source.origin.is_empty() => source.version.clone(),
            Self::Speaker(source) => format!("{} · {}", source.origin, source.version),
            Self::Headphone(graph) => format!("{} · {}", graph.origin, graph.version),
            Self::Room(_) => "Local measurement".into(),
        }
    }

    fn label(&self) -> String {
        format!("{} · {}", self.product(), self.version_label())
    }

    fn product(&self) -> &str {
        match self {
            Self::Speaker(source) => &source.speaker,
            Self::Headphone(graph) => &graph.name,
            Self::Room(entry) => &entry.name,
        }
    }

    fn preset_key(&self) -> String {
        let mut digest = Sha256::new();
        let (prefix, parts) = match self {
            Self::Speaker(source) => ("generated", vec![source.origin.as_str(), &source.version]),
            Self::Headphone(graph) => ("generated", vec![graph.origin.as_str(), &graph.version]),
            Self::Room(entry) => {
                for (freq, spl) in &entry.points {
                    digest.update(freq.to_bits().to_le_bytes());
                    digest.update(spl.to_bits().to_le_bytes());
                }
                ("room-eq", vec![])
            }
        };
        for part in parts {
            digest.update((part.len() as u64).to_le_bytes());
            digest.update(part.as_bytes());
        }
        format!("{prefix}-{:x}", digest.finalize())
    }

    fn objectives(&self) -> &[LossType] {
        match self {
            Self::Speaker(_) => &[LossType::SpeakerScore, LossType::SpeakerFlat],
            Self::Headphone(_) => &[LossType::HeadphoneScore, LossType::HeadphoneFlat],
            Self::Room(_) => &[LossType::SpeakerFlat, LossType::SpeakerFlatAsymmetric],
        }
    }

    fn defaults(&self) -> OptimizationConfig {
        let mut config = OptimizationConfig::speaker_defaults();
        config.loss = self.objectives()[0];
        config.num_filters = 7;
        config.maxeval = 10_000;
        config.population = 100;
        config.seed = Some(42);
        config.sample_rate = SAMPLE_RATE;
        config.peq_model = PeqModel::Pk;
        match self {
            Self::Speaker(_) => {
                config.min_q = 0.25;
                config.max_q = 3.0;
                config.min_db = -3.0;
                config.max_db = 3.0;
            }
            Self::Headphone(_) => {
                config.population = 300;
                config.maxeval = 50_000;
                config.max_freq = 6_000.0;
                config.algo = "autoeq:cmaes".to_owned();
            }
            Self::Room(_) => {
                config.num_filters = 8;
                config.maxeval = 8_000;
                config.population = 80;
                config.max_q = 8.0;
                config.max_db = 0.0;
                config.max_freq = 500.0;
            }
        }
        config
    }

    fn objective_label(&self, objective: LossType) -> &'static str {
        if matches!(self, Self::Room(_)) && objective == LossType::SpeakerFlat {
            "Match the measured room tilt"
        } else {
            objective_label(objective)
        }
    }
}

#[derive(Clone)]
pub(super) struct GenerationSetup {
    source: GenerationInput,
    objective: LossType,
    algorithm: String,
    values: [String; FIELDS.len()],
}

impl GenerationSetup {
    fn new(source: GenerationInput) -> Self {
        let config = source.defaults();
        Self {
            source,
            objective: config.loss,
            algorithm: config.algo,
            values: [
                config.num_filters.to_string(),
                config.maxeval.to_string(),
                config.min_q.to_string(),
                config.max_q.to_string(),
                config.min_db.to_string(),
                config.max_db.to_string(),
                config.min_freq.to_string(),
                config.max_freq.to_string(),
            ],
        }
    }

    fn config(&self) -> Result<OptimizationConfig, String> {
        let mut config = self.source.defaults();
        let [
            filters,
            budget,
            min_q,
            max_q,
            min_gain,
            max_gain,
            min_freq,
            max_freq,
        ] = &self.values;
        let number = |value: &str, label: &str| {
            value
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("Enter a finite value for {label}."))
        };
        config.num_filters = filters
            .trim()
            .parse()
            .ok()
            .filter(|n| (1..=20).contains(n))
            .ok_or("Enter a whole number of filters from 1 to 20.")?;
        config.maxeval = budget
            .trim()
            .parse()
            .ok()
            .filter(|n| (300..=100_000).contains(n))
            .ok_or("Enter an evaluation budget from 300 to 100,000.")?;
        // DE needs enough of its budget left over after initializing the population.
        config.population = config.population.min(config.maxeval / 3);
        config.min_q = number(min_q, "minimum Q")?;
        config.max_q = number(max_q, "maximum Q")?;
        if !(0.1..=30.0).contains(&config.min_q)
            || config.min_q >= config.max_q
            || config.max_q > 30.0
        {
            return Err("Set an increasing Q range between 0.1 and 30.".into());
        }
        config.min_db = number(min_gain, "minimum gain")?;
        config.max_db = number(max_gain, "maximum gain")?;
        let room = matches!(self.source, GenerationInput::Room(_));
        let max_gain = if room { 0.0 } else { 24.0 };
        if !(-24.0..0.0).contains(&config.min_db)
            || config.min_db >= config.max_db
            || config.max_db > max_gain
        {
            return Err(format!(
                "Set an increasing gain range with a negative minimum and values between −24 and {max_gain} dB."
            ));
        }
        config.min_freq = number(min_freq, "minimum frequency")?;
        config.max_freq = number(max_freq, "maximum frequency")?;
        let max_freq = if room { 1000.0 } else { 20_000.0 };
        if config.min_freq < 20.0
            || config.min_freq >= config.max_freq
            || config.max_freq > max_freq
        {
            return Err(format!(
                "Set an increasing frequency range between 20 and {max_freq:.0} Hz."
            ));
        }
        config.loss = self.objective;
        config.algo.clone_from(&self.algorithm);
        Ok(config)
    }
}

impl SpinoramaApp {
    pub(super) fn interrupted_eq_job(local: &crate::preferences::LocalState) -> Option<String> {
        use std::io::Read;

        let mut job = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(local.eq_job_path()?)
            .ok()?;
        job.try_lock().ok()?;
        let mut source = String::new();
        job.read_to_string(&mut source).ok()?;
        (!source.is_empty()).then(|| format!("EQ generation for {source} was interrupted before a preset was saved. Generate it again from the measurement."))
    }

    fn record_eq_job(&self, source: &str) -> Result<Option<std::fs::File>, String> {
        use std::io::Write;

        let Some(path) = self.local_state.eq_job_path() else {
            return Ok(None);
        };
        let write_error = |error: std::io::Error| format!("Could not record the EQ job. {error}");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(write_error)?;
        }
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(write_error)?;
        file.try_lock().map_err(|error| {
            format!("A generation job is active or its status file is unavailable. {error}")
        })?;
        file.set_len(0).map_err(write_error)?;
        file.write_all(source.as_bytes()).map_err(write_error)?;
        file.sync_data().map_err(write_error)?;
        Ok(Some(file))
    }

    fn finish_eq_job(&mut self, journal: Option<std::fs::File>) {
        if let Some(file) = journal
            && let Err(error) = file.set_len(0).and_then(|()| file.sync_data())
        {
            let status = self.eq.generation_status.get_or_insert_with(String::new);
            status.push_str(&format!(
                " Could not clear the generation status file. {error}"
            ));
        }
    }

    fn current_generation_input(&self) -> Option<GenerationInput> {
        use super::navigation::Page;
        match self.page {
            Page::LocalMeasurement => self
                .local_measurement_entry()
                .cloned()
                .map(GenerationInput::Room),
            Page::HeadphoneDetail if self.can_generate_product_eq() => {
                self.headphone_graph().map(GenerationInput::Headphone)
            }
            Page::Speaker | Page::GraphGallery if self.can_generate_product_eq() => {
                let version = self.selected_version.as_deref()?;
                let version = version.strip_suffix("_eq").unwrap_or(version);
                let speaker = self.selected_speaker.clone()?;
                let origin = self
                    .browse_catalog()
                    .and_then(|catalog| {
                        catalog
                            .measurements(&speaker)
                            .find(|m| m.version == version)
                    })
                    .map(|m| m.origin)
                    .or_else(|| self.selected_published_plot().map(|m| m.origin))
                    .unwrap_or_default();
                Some(GenerationInput::Speaker(crate::catalog::MeasurementRef {
                    speaker,
                    origin,
                    version: version.to_owned(),
                }))
            }
            _ => None,
        }
    }

    fn generation_headphone_shape(&self, product: &str) -> &str {
        self.headphones
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.0.get(product))
            .map_or("over-ear", |headphone| headphone.shape.as_str())
    }

    pub(super) fn show_generation_setup(&mut self, cx: &mut Context<Self>) {
        if !self.eq.generating {
            self.eq.generation_setup = self.current_generation_input().map(GenerationSetup::new);
            cx.notify();
        }
    }

    pub(super) fn show_product_generation_setup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.root_menu_open {
            self.close_root_menu(window, cx);
            if self.page == super::navigation::Page::Speaker {
                self.select_product_section(false, super::product_workspace::Section::Eq, cx);
            }
        }
        self.show_generation_setup(cx);
    }

    pub(super) fn generation_setup_open(&self) -> bool {
        self.eq
            .generation_setup
            .as_ref()
            .is_some_and(|setup| self.current_generation_input().as_ref() == Some(&setup.source))
    }

    pub(super) fn render_generation_setup(&self, cx: &mut Context<Self>) -> Option<Div> {
        let setup = self.eq.generation_setup.as_ref()?;
        let source = &setup.source;
        if self.current_generation_input().as_ref() != Some(source) {
            return None;
        }
        let target = match source {
            GenerationInput::Speaker(_) => "CEA2034 measurement",
            GenerationInput::Headphone(graph) => {
                headphone_target(self.generation_headphone_shape(&graph.name)).0
            }
            GenerationInput::Room(_) => "Cut-only correction relative to the measured room tilt",
        };
        let width = self.content_width - 32.0;
        let input_width = width.clamp(120.0, 144.0);
        let choice_width = width.clamp(120.0, 280.0);
        let error = setup.config().err();
        let app = cx.entity().downgrade();
        Some(
            div()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(source.label()),
                )
                .child(target)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            self.choose(
                                "autoeq-objective",
                                "Objective",
                                setup.objective,
                                source
                                    .objectives()
                                    .iter()
                                    .map(|&loss| (loss, source.objective_label(loss).to_owned()))
                                    .collect(),
                                cx,
                                |app, value, _| {
                                    if let Some(setup) = &mut app.eq.generation_setup {
                                        setup.objective = value;
                                    }
                                },
                            )
                            .width(choice_width),
                        )
                        .child(
                            self.choose(
                                "autoeq-algorithm",
                                "Optimizer",
                                setup.algorithm.clone(),
                                ALGORITHMS
                                    .iter()
                                    .map(|(key, label)| (key.to_string(), label.to_string()))
                                    .collect(),
                                cx,
                                |app, value, _| {
                                    if let Some(setup) = &mut app.eq.generation_setup {
                                        setup.algorithm = value;
                                    }
                                },
                            )
                            .width(choice_width.min(240.0)),
                        ),
                )
                .child(
                    div().flex().flex_wrap().gap_2().children(
                        FIELDS
                            .iter()
                            .copied()
                            .enumerate()
                            .map(|(index, (id, label))| {
                                let app = app.clone();
                                div()
                                    .w(px(input_width))
                                    .debug_selector(move || id.into())
                                    .child(with_software_keyboard(
                                        Input::new(id)
                                            .label(label)
                                            .aria_label(label)
                                            .value(setup.values[index].clone())
                                            .on_text_change(move |text, _, cx| {
                                                let _ = app.update(cx, |app, cx| {
                                                    if let Some(setup) =
                                                        &mut app.eq.generation_setup
                                                    {
                                                        setup.values[index] = text.into();
                                                        cx.notify();
                                                    }
                                                });
                                            }),
                                    ))
                            }),
                    ),
                )
                .when_some(error.clone(), |el, error| {
                    el.child(div().text_sm().child(error))
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(Self::plot_control_action(
                            "confirm-generate-eq",
                            Button::new("confirm-generate-eq", "Generate")
                                .variant(ButtonVariant::Primary)
                                .disabled(error.is_some() || self.eq.generating),
                            "Generate EQ for this measurement",
                            cx,
                            |app, window, cx| app.generate_eq_on_device(window, cx),
                        ))
                        .child(Button::new("cancel-generate-eq", "Cancel").on_click_event(
                            cx.listener(|app, _, window, cx| {
                                super::navigation::dismiss_text_input(window, cx);
                                app.eq.generation_setup = None;
                                cx.notify();
                            }),
                        )),
                ),
        )
    }

    pub(super) fn can_generate_product_eq(&self) -> bool {
        if self.page == super::navigation::Page::HeadphoneDetail {
            self.headphone_graph().is_some_and(|graph| {
                graph.view == crate::headphones::GraphView::Reference && !graph.deviation
            }) && matches!(&self.headphones.plot, super::headphones::Plot::Interactive(plot)
                if plot.traces.first().is_some_and(|trace| !trace.x.is_empty()))
        } else {
            self.selected_speaker.is_some()
                && self.selected_version.is_some()
                && (self.online_requests || self.loaded_autoeq_reference())
        }
    }

    fn loaded_autoeq_reference(&self) -> bool {
        self.selected_version
            .as_deref()
            .is_some_and(|version| !version.ends_with("_eq"))
            && !self.cea2034_curves.is_empty()
    }

    fn generate_eq_on_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = self.eq.generation_setup.as_ref() else {
            return;
        };
        if self.eq.generating || self.current_generation_input().as_ref() != Some(&setup.source) {
            return;
        }
        let Ok(config) = setup.config() else {
            return;
        };
        let setup = setup.clone();
        let source = setup.source.clone();
        let label = source.label();
        let objective = source.objective_label(config.loss).to_owned();
        let algorithm = algorithm_label(&config.algo).to_owned();
        let journal = match self.record_eq_job(&label) {
            Ok(journal) => journal,
            Err(error) => {
                self.eq.generation_status = Some(error);
                cx.notify();
                return;
            }
        };
        let executor = cx.background_executor().clone();
        let (kind, task) = match &source {
            GenerationInput::Headphone(graph) => {
                let crate::app::headphones::Plot::Interactive(plot) = &self.headphones.plot else {
                    return;
                };
                let Some(trace) = plot.traces.first() else {
                    return;
                };
                let (freq, spl) = (trace.x.clone(), trace.y.clone());
                let shape = self.generation_headphone_shape(&graph.name).to_owned();
                let task = executor
                    .spawn(async move { generate_headphone_preset(freq, spl, &shape, &config) });
                (EqKind::Headphone, task)
            }
            GenerationInput::Speaker(reference) => {
                let input = if self.loaded_autoeq_reference() {
                    gpui::Task::ready(Ok(self.cea2034_curves.clone()))
                } else {
                    let reference = reference.clone();
                    let public = self.has_public_figure_source(&reference);
                    let online = self.online_requests;
                    self.data_task(
                        async move {
                            let source = crate::api::SpeakerPlots {
                                speaker: &reference.speaker,
                                version: &reference.version,
                                public_source: public.then_some(&reference),
                                online,
                            };
                            let plot = source.measurement("CEA2034").await?;
                            crate::api::extract_cea2034_curves_original(&plot, "CEA2034")
                        },
                        cx,
                    )
                };
                let task = executor.spawn(async move {
                    let curves = input
                        .await?
                        .into_iter()
                        .map(|(name, curve)| (name, curve.freq.to_vec(), curve.spl.to_vec()))
                        .collect();
                    generate_speaker_preset(curves, &config)
                });
                (EqKind::Speaker, task)
            }
            GenerationInput::Room(entry) => {
                let (freq, spl) = entry.points.iter().copied().unzip();
                let task =
                    executor.spawn(async move { generate_room_eq_preset(freq, spl, &config) });
                (EqKind::Speaker, task)
            }
        };
        let key = source.preset_key();
        let page = self.page;
        let speaker_section = self.speaker_section;
        let headphone_section = self.headphone_section;
        super::navigation::dismiss_text_input(window, cx);
        if self.root_menu_open {
            self.close_root_menu(window, cx);
        }
        self.eq.generation_setup = None;
        self.eq.generating = true;
        self.eq.generation_status = Some(format!("Generating EQ for {label}…"));
        cx.notify();
        cx.spawn_in(window, async move |app, cx| {
            let result = task.await;
            let _ = app.update(cx, |app, cx| {
                app.eq.generating = false;
                let result = result.and_then(|mut result| {
                    result.preset.display_name = format!(
                        "{} · {}",
                        result.preset.display_name,
                        source.version_label()
                    );
                    let restricted = match &source {
                        GenerationInput::Speaker(reference) => {
                            app.browse_catalog().is_some_and(|catalog| {
                                catalog.measurement_is_restricted(
                                    &reference.speaker,
                                    &reference.version,
                                )
                            })
                        }
                        GenerationInput::Headphone(graph) => {
                            app.headphones.catalog.as_ref().is_some_and(|catalog| {
                                catalog.measurement_is_restricted(&graph.name, &graph.version)
                            })
                        }
                        GenerationInput::Room(_) => false,
                    };
                    let generation = EqGeneration {
                        source: label.clone(),
                        objective,
                        target: result.target,
                        algorithm,
                        metric: result.metric,
                        before: result.before,
                        after: result.after,
                        // Never persist measurement curve samples for licence-restricted data.
                        response: (!restricted).then_some(result.response),
                    };
                    app.store_generated_result(
                        kind,
                        source.product(),
                        &key,
                        result.preset,
                        Some(generation),
                    )
                });
                match result {
                    Ok(()) => {
                        app.eq.generation_status = Some(format!("Saved generated EQ for {label}."));
                        let same_section = match source {
                            GenerationInput::Speaker(_) => app.speaker_section == speaker_section,
                            GenerationInput::Headphone(_) => {
                                app.headphone_section == headphone_section
                            }
                            GenerationInput::Room(_) => true,
                        };
                        if app.page == page
                            && same_section
                            && app.current_generation_input().as_ref() == Some(&source)
                        {
                            app.open_eq(kind, Some(source.product().to_owned()), cx);
                            app.eq.reset_preset(Some(key));
                        }
                    }
                    Err(error) => {
                        if app.current_generation_input().as_ref() == Some(&source) {
                            app.eq.generation_setup = Some(setup);
                        }
                        app.eq.generation_status =
                            Some(format!("EQ generation failed for {label}. {error}"));
                    }
                }
                app.finish_eq_job(journal);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    async fn a_running_eq_job_is_reported_as_interrupted_only_after_its_lock_is_released(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let open = || crate::preferences::LocalState::open(Some(directory.path()));
        let window = cx.add_window(|_, cx| SpinoramaApp::with_local_state(open(), cx));
        window
            .update(cx, |app, _, _| {
                let job = app.record_eq_job("Office sweep").unwrap();
                assert!(SpinoramaApp::interrupted_eq_job(&open()).is_none());
                assert!(app.record_eq_job("Second curve").is_err());
                drop(job);
                assert!(
                    SpinoramaApp::interrupted_eq_job(&open())
                        .unwrap()
                        .contains("Office sweep")
                );
                let retry = app.record_eq_job("Office sweep").unwrap();
                app.finish_eq_job(retry);
                assert!(SpinoramaApp::interrupted_eq_job(&open()).is_none());
            })
            .unwrap();
    }

    fn speaker_source(origin: &str, version: &str) -> GenerationInput {
        GenerationInput::Speaker(crate::catalog::MeasurementRef {
            speaker: "Test speaker".into(),
            origin: origin.into(),
            version: version.into(),
        })
    }

    #[test]
    fn generated_keys_identify_the_measurement_and_preserve_legacy_keys() {
        let source = speaker_source("ASR", "v1");
        assert_eq!(
            source.preset_key(),
            speaker_source("ASR", "v1").preset_key()
        );
        assert_ne!(
            source.preset_key(),
            speaker_source("ASR", "v2").preset_key()
        );
        assert_ne!(
            source.preset_key(),
            speaker_source("ErinsAudioCorner", "v1").preset_key()
        );
        assert_ne!(source.preset_key(), "generated");

        let room = |spl| {
            GenerationInput::Room(crate::preferences::ImportedMeasurement {
                name: "Office".into(),
                points: vec![(45.0, spl)],
            })
        };
        assert_ne!(room(88.0).preset_key(), room(90.0).preset_key());
        assert_ne!(room(88.0).preset_key(), "room-eq");
    }

    #[gpui::test]
    async fn generated_scores_and_presets_survive_reopening_preferences(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let open = || crate::preferences::LocalState::open(Some(directory.path()));
        let window = cx.add_window(|_, cx| SpinoramaApp::with_local_state(open(), cx));
        let before = 4.5;
        let after = 5.2;
        window
            .update(cx, |app, _, _| {
                for version in ["v1", "v2"] {
                    let source = speaker_source("ASR", version);
                    let result = EqGeneration {
                        source: source.label(),
                        objective: "Olive speaker preference".into(),
                        target: None,
                        algorithm: "Differential evolution".into(),
                        metric: "Olive speaker preference score".into(),
                        before,
                        after,
                        response: None,
                    };
                    app.store_generated_result(
                        EqKind::Speaker,
                        source.product(),
                        &source.preset_key(),
                        peq_to_preset(&Vec::new(), version),
                        Some(result),
                    )
                    .unwrap();
                }
                app.store_generated_preset(
                    EqKind::Speaker,
                    "Test speaker",
                    "generated",
                    peq_to_preset(&Vec::new(), "Legacy"),
                )
                .unwrap();
            })
            .unwrap();
        let persisted = open().values().generated_eq.clone();
        assert_eq!(persisted.len(), 3);
        for version in ["v1", "v2"] {
            let source = speaker_source("ASR", version);
            let generation = persisted
                .iter()
                .find(|entry| entry.key == source.preset_key())
                .and_then(|entry| entry.generation.as_ref())
                .unwrap();
            assert_eq!(generation.source, source.label());
            assert_eq!((generation.before, generation.after), (before, after));
        }
        let legacy = persisted
            .iter()
            .find(|entry| entry.key == "generated")
            .unwrap();
        assert!(legacy.generation.is_none());
        let json = serde_json::to_value(legacy).unwrap();
        assert!(json.get("generation").is_none());
        assert!(
            serde_json::from_value::<crate::preferences::GeneratedEq>(json)
                .unwrap()
                .generation
                .is_none()
        );
    }

    #[test]
    fn generation_checks_bounds_before_launch() {
        let mut setup = GenerationSetup::new(speaker_source("ASR", "v1"));
        setup.values[1] = "100".into();
        assert!(setup.config().unwrap_err().contains("evaluation budget"));
        setup.values[1] = "300".into();
        setup.values[2] = "NaN".into();
        assert!(setup.config().unwrap_err().contains("minimum Q"));
        setup.values[2] = "0.25".into();
        setup.values[6] = "8000".into();
        setup.values[7] = "6000".into();
        assert!(setup.config().unwrap_err().contains("frequency range"));
    }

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

    #[gpui::test]
    async fn launching_autoeq_from_the_speaker_menu_closes_the_menu(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton, VisualTestContext, size};

        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = super::super::navigation::Page::Speaker;
            app.selected_speaker = Some("Test speaker".into());
            app.selected_version = Some("v1".into());
            app.cea2034_curves = spin_with_bump()
                .into_iter()
                .map(|(name, freq, spl)| {
                    (
                        name,
                        crate::api::Curve {
                            freq: Array1::from_vec(freq),
                            spl: Array1::from_vec(spl),
                        },
                    )
                })
                .collect();
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(1200.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };

        click(&mut cx, "open-root-menu");
        click(&mut cx, "generate-product-eq");
        assert!(cx.debug_bounds("autoeq-filter-count").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert!(!app.root_menu_open);
                assert_eq!(app.page, super::super::navigation::Page::GraphGallery);
            })
            .unwrap();
        click(&mut cx, "confirm-generate-eq");

        window
            .update(&mut cx, |app, _, _| {
                assert!(!app.root_menu_open);
                assert!(!app.eq.generating);
                assert_eq!(
                    app.page,
                    super::super::navigation::Page::EqPreset,
                    "{:?}",
                    app.eq.generation_status
                );
                assert_eq!(app.eq.generated.len(), 1);
            })
            .unwrap();
        assert!(cx.debug_bounds("eq-generation-score").is_some());
    }

    #[test]
    fn generated_speaker_preset_flattens_the_bump() {
        let config = speaker_source("ASR", "v1").defaults();
        let result = generate_speaker_preset(spin_with_bump(), &config).expect("optimization runs");
        assert!(result.after > result.before);
        let preset = result.preset;
        assert_eq!(preset.peq.len(), config.num_filters);
        assert!(preset.preamp_gain <= 0.0);
        let at_bump = preset.response_db(&[1000.0], SAMPLE_RATE)[0];
        assert!(at_bump < -1.0, "expected a cut near 1 kHz, got {at_bump}");

        // The CLI reports the same raw CEA2034 preference score, after
        // applying the preset response to every measured curve.
        let (.., freq, measured) = spin_with_bump().pop().unwrap();
        let response = preset.response_db(&freq, SAMPLE_RATE);
        let freq = Array1::from_vec(freq);
        let intervals = autoeq_workflow::cea2034::octave_intervals(2, &freq);
        let measured = Array1::from_vec(measured);
        let corrected = &measured + &Array1::from_vec(response) - preset.preamp_gain;
        let cli_score =
            |spl| autoeq_workflow::cea2034::score(&freq, &intervals, spl, spl, spl, spl).pref_score;
        assert!((result.before - cli_score(&measured)).abs() < 1e-9);
        assert!((result.after - cli_score(&corrected)).abs() < 1e-9);
    }

    #[test]
    fn alternative_speaker_objective_honors_filter_bounds() {
        let mut setup = GenerationSetup::new(speaker_source("ASR", "v1"));
        setup.objective = LossType::SpeakerFlat;
        setup.algorithm = "autoeq:cmaes".into();
        setup.values = ["2", "1200", "1", "2", "-4", "0", "500", "2000"].map(str::to_owned);
        let result = generate_speaker_preset(spin_with_bump(), &setup.config().unwrap()).unwrap();
        assert_eq!(result.preset.peq.len(), 2);
        assert!(result.preset.peq.iter().all(|filter| {
            (499.99..=2000.01).contains(&filter.freq)
                && (1.0..=2.0).contains(&filter.q)
                && (-4.0..=0.0).contains(&filter.gain)
        }));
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
        let room = GenerationInput::Room(crate::preferences::ImportedMeasurement {
            name: "Office".into(),
            points: freq.iter().copied().zip(spl.iter().copied()).collect(),
        });
        let mut setup = GenerationSetup::new(room);
        setup.values[0] = "3".into();
        setup.values[1] = "650".into();
        let config = setup.config().unwrap();
        let result = generate_room_eq_preset(freq, spl, &config).expect("room eq runs");
        assert!(result.after < result.before);
        let preset = result.preset;
        assert_eq!(preset.peq.len(), 3);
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
        let source = GenerationInput::Headphone(crate::headphones::HeadphoneGraph {
            name: "Test headphones".into(),
            origin: "Test rig".into(),
            version: "v1".into(),
            view: crate::headphones::GraphView::Reference,
            deviation: false,
        });
        let mut setup = GenerationSetup::new(source);
        setup.values[0] = "3".into();
        setup.values[1] = "600".into();
        let result = generate_headphone_preset(freq, spl, "over-ear", &setup.config().unwrap())
            .expect("headphone optimization runs");
        assert_eq!(result.preset.peq.len(), 3);
        assert_eq!(result.target.as_deref(), Some("Harman over-ear 2018"));
        assert!(result.before.is_finite() && result.after.is_finite());
    }
}
