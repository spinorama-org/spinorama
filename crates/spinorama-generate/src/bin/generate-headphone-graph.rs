//! `generate-headphone-graph`: headphone measurements to graph payloads.
//!
//! Rust replacement for the `--headphones` mode of Python
//! `scripts/generate_graphs.py` (`generate_headphone_graphs`), which is
//! invoked from `just update-website` as
//! `generate_graphs.py --headphones [--force]`.
//!
//! For every headphone in the catalogue it writes, mirroring Python:
//!
//! - `dist-private/headphones/<name>/<origin>/<version>/` — pristine
//!   Plotly JSON (`Frequency Response`, `Frequency Response Compensated`,
//!   `Target Deviation`) plus v2 trace bundles under `traces/`;
//! - `dist/headphones/<name>/<origin>/<version>/` — lossless public WebP
//!   (GPUI renderer + [`webp`]), unless `SPINORAMA_EMIT_PUBLIC_IMAGES=0`
//!   or `--no-public-images`;
//! - `<version>_eq_autoeq_score/` and `<version>_eq_autoeq_flat/`
//!   variants of both trees when `datas/headphone_eq/<name>/`
//!   `iir-autoeq-{score,flat}.txt` exists.
//!
//! The catalogue is read from `dist/json/headphone_metadata.json`
//! (written by `generate_headphone_meta.py`, which runs before graph
//! generation in `just update-website`); override with `--metadata-json`.
//! Never spawns Python.

// Rust guideline compliant 2026-10-09

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime};

use anyhow::{Context, Result, bail};
use mimalloc::MiMalloc;
use rayon::prelude::*;
use serde_json::Value;
use spinorama_generate::figures::{Axis, Figure, Trace};
use spinorama_generate::filters::biquad::{Peq, peq_response_db};
use spinorama_generate::generate_meta::{RewFilter, parse_rew_eq, preamp_gain};
use spinorama_generate::loaders::curves::parse_headphone_csv;
use spinorama_generate::meta::source_label;
use spinorama_generate::render::webp;
use spinorama_generate::render::{DEFAULT_RENDER_IMAGES_BIN, render_pngs, write_figure};

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

/// Lower edge of the normalisation band (Python `MEAN_MIN`).
const MEAN_MIN_HZ: f64 = 300.0;
/// Upper edge of the normalisation band (Python `MEAN_MAX`).
const MEAN_MAX_HZ: f64 = 3_000.0;
/// Sample rate of the headphone EQ files (Python passes 48000).
const EQ_SAMPLE_RATE_HZ: f64 = 48_000.0;
/// Frequency-response file names tried per version, in Python order.
const FR_CANDIDATES: [&str; 3] = ["frequency_response.csv", "freq_response.csv", "fr.csv"];
/// EQ variants: `(key, file stem, display name)`, in Python order.
const EQ_VARIANTS: [(&str, &str, &str); 2] = [
    ("autoeq_score", "iir-autoeq-score", "Harman Score EQ (IIR)"),
    ("autoeq_flat", "iir-autoeq-flat", "Flat Target EQ (IIR)"),
];

#[derive(Clone)]
struct Args {
    data_dir: PathBuf,
    metadata_json: Option<PathBuf>,
    targets_dir: Option<PathBuf>,
    eq_dir: Option<PathBuf>,
    speaker: Option<String>,
    jobs: usize,
    force: bool,
    emit_public_images: bool,
    webp_dir: Option<PathBuf>,
    font: Option<PathBuf>,
    render_images_bin: PathBuf,
    png_root: Option<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        data_dir: PathBuf::from("."),
        metadata_json: None,
        targets_dir: None,
        eq_dir: None,
        speaker: None,
        jobs: 0,
        force: false,
        emit_public_images: std::env::var("SPINORAMA_EMIT_PUBLIC_IMAGES").as_deref() != Ok("0"),
        webp_dir: None,
        font: None,
        render_images_bin: std::env::var_os("SPINORAMA_RENDER_IMAGES")
            .map_or_else(|| PathBuf::from(DEFAULT_RENDER_IMAGES_BIN), PathBuf::from),
        png_root: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let value = |it: &mut dyn Iterator<Item = String>| -> Result<String> {
            it.next().with_context(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            // Python `--headphones` selects this mode; accepted for CLI parity.
            "--headphones" => {}
            "--force" => args.force = true,
            "--data-dir" => args.data_dir = PathBuf::from(value(&mut it)?),
            "--speaker" => args.speaker = Some(value(&mut it)?),
            "--jobs" => {
                args.jobs = value(&mut it)?.parse().context("--jobs needs a count")?;
            }
            "--metadata-json" => args.metadata_json = Some(PathBuf::from(value(&mut it)?)),
            "--targets-dir" => args.targets_dir = Some(PathBuf::from(value(&mut it)?)),
            "--eq-dir" => args.eq_dir = Some(PathBuf::from(value(&mut it)?)),
            "--no-public-images" => args.emit_public_images = false,
            "--render-png" | "--render-webp" => args.emit_public_images = true,
            "--webp-dir" => args.webp_dir = Some(PathBuf::from(value(&mut it)?)),
            "--font" => args.font = Some(PathBuf::from(value(&mut it)?)),
            "--render-images-bin" => args.render_images_bin = PathBuf::from(value(&mut it)?),
            "--png-dir" => args.png_root = Some(PathBuf::from(value(&mut it)?)),
            "--help" | "-h" => {
                println!(
                    "usage: generate-headphone-graph [--headphones] [--force] \
                     [--data-dir DIR] [--speaker NAME] [--jobs N] [--metadata-json FILE] \
                     [--targets-dir DIR] [--eq-dir DIR] [--no-public-images] \
                     [--render-images-bin BIN] [--font FILE]"
                );
                std::process::exit(0);
            }
            other => bail!("unknown argument: {other} (try --help)"),
        }
    }
    Ok(args)
}

fn mean_in_band(freq: &[f64], spl: &[f64], min_hz: f64, max_hz: f64) -> f64 {
    let (mut sum, mut count) = (0.0, 0u64);
    for (f, v) in freq.iter().zip(spl) {
        if *f >= min_hz && *f <= max_hz {
            sum += v;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        #[expect(
            clippy::cast_precision_loss,
            reason = "point counts fit exactly in f64"
        )]
        let n = count as f64;
        sum / n
    }
}

/// Linear interpolation with end clamping, matching `numpy.interp`.
fn interp_clamp(freq: &[f64], src_freq: &[f64], src_values: &[f64]) -> Vec<f64> {
    if src_freq.is_empty() {
        return vec![0.0; freq.len()];
    }
    freq.iter()
        .map(|target| {
            if *target <= src_freq[0] {
                return src_values[0];
            }
            if *target >= src_freq[src_freq.len() - 1] {
                return src_values[src_values.len() - 1];
            }
            let upper = src_freq.partition_point(|f| *f < *target);
            let (x0, x1) = (src_freq[upper - 1], src_freq[upper]);
            if x1 == x0 {
                return src_values[upper];
            }
            let t = (target - x0) / (x1 - x0);
            src_values[upper - 1] + t * (src_values[upper] - src_values[upper - 1])
        })
        .collect()
}

fn load_csv_curve(path: &Path) -> Result<(Vec<f64>, Vec<f64>)> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse_headphone_csv(&text).with_context(|| format!("parsing {}", path.display()))
}

fn target_key_for_shape(shape: &str) -> &'static str {
    match shape {
        "in-ear" | "earbud" => "harman_inear_2019",
        _ => "harman_overear_2019",
    }
}

fn is_fresh(output: &Path, input: &Path, force: bool) -> bool {
    if force {
        return false;
    }
    let modified = |path: &Path| -> Option<SystemTime> {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    };
    match (modified(output), modified(input)) {
        (Some(out), Some(inp)) => out > inp,
        _ => false,
    }
}

struct PendingImage {
    private_dir: PathBuf,
    public_dir: PathBuf,
    source: String,
    /// Whether an image needs to be built from the current payload.
    needs_image: bool,
}

fn graph_current(
    public: &Path,
    private: &Path,
    name: &str,
    inputs: &[&Path],
    args: &Args,
    public_api: bool,
) -> bool {
    let figure = private.join(format!("{name}.json"));
    let traces = private.join("traces").join(format!("{name}.json"));
    let image = public.join(format!("{name}.webp"));
    inputs
        .iter()
        .all(|input| is_fresh(&figure, input, args.force) && is_fresh(&traces, input, args.force))
        && spinorama_generate::render::trace_bundle::is_current(&traces)
        && (!args.emit_public_images
            || !public_api
            || (is_fresh(&image, &figure, args.force) && webp::is_lossless(&image)))
}

fn write_graph(
    figure: &Figure,
    public_dir: &Path,
    private_dir: &Path,
    public_api: bool,
    source: &str,
    pending: &mut Vec<PendingImage>,
) -> Result<()> {
    let (payload, changed) = write_figure(private_dir, figure)?;
    // Licence-restricted measurements get no public pictures at all.
    if !public_api {
        return Ok(());
    }
    std::fs::create_dir_all(public_dir)
        .with_context(|| format!("creating {}", public_dir.display()))?;
    let image = public_dir.join(format!("{}.webp", figure.name));
    pending.push(PendingImage {
        private_dir: private_dir.to_path_buf(),
        public_dir: public_dir.to_path_buf(),
        source: source.to_owned(),
        needs_image: changed || !is_fresh(&image, &payload, false) || !webp::is_lossless(&image),
    });
    Ok(())
}

fn emit_public_images(args: &Args, pending: &[PendingImage]) -> usize {
    if !args.emit_public_images || pending.is_empty() {
        return 0;
    }
    // One render pass per output directory (base and each EQ variant).
    let mut dirs: Vec<&PendingImage> = Vec::new();
    for item in pending {
        if !dirs.iter().any(|d| d.private_dir == item.private_dir) {
            dirs.push(item);
        }
    }
    // One render pass per directory; directories are independent.
    let written: usize = dirs
        .par_iter()
        .map(|item| {
            let item = *item;
            let png_root = args
                .png_root
                .clone()
                .unwrap_or_else(|| args.data_dir.join("dist-gpui/headphones"));
            let relative = item
                .private_dir
                .strip_prefix(args.data_dir.join("dist-private/headphones"))
                .unwrap_or(&item.private_dir);
            let png_dir = png_root.join(relative);
            let result = render_pngs(&args.render_images_bin, &item.private_dir, &png_dir)
                .and_then(|()| {
                    let watermark = webp::attribution_text(&item.source);

                    webp::convert_png_tree(
                        &png_dir,
                        &item.public_dir,
                        &watermark,
                        args.font.as_deref(),
                    )
                });
            match result {
                Ok(count) => count,
                // Python logs a failed image export and carries on.
                Err(error) => {
                    eprintln!(
                        "warning: public image export failed for {}: {error:#}",
                        item.private_dir.display()
                    );
                    0
                }
            }
        })
        .sum();
    written
}

fn run(args: &Args) -> Result<usize> {
    let started = Instant::now();
    let hp_dir = args.data_dir.join("datas/headphones");
    if !hp_dir.is_dir() {
        println!("no headphone measurements directory, skipping");
        return Ok(0);
    }
    let metadata_path = args
        .metadata_json
        .clone()
        .unwrap_or_else(|| args.data_dir.join("dist/json/headphone_metadata.json"));
    let metadata_text = std::fs::read_to_string(&metadata_path)
        .with_context(|| format!("reading headphone metadata {}", metadata_path.display()))?;
    let catalogue: BTreeMap<String, Value> = serde_json::from_str(&metadata_text)
        .with_context(|| format!("parsing {}", metadata_path.display()))?;

    let targets_dir = args
        .targets_dir
        .clone()
        .unwrap_or_else(|| args.data_dir.join("datas/headphone_targets"));
    let eq_root = args
        .eq_dir
        .clone()
        .unwrap_or_else(|| args.data_dir.join("datas/headphone_eq"));
    let mut targets: BTreeMap<&str, (Vec<f64>, Vec<f64>)> = BTreeMap::new();
    for (key, file) in [
        ("harman_overear_2019", "harman_overear_2019.csv"),
        ("harman_inear_2019", "harman_inear_2019.csv"),
    ] {
        let path = targets_dir.join(file);
        if path.is_file() {
            targets.insert(key, load_csv_curve(&path)?);
        }
    }

    let dist_dir = args.data_dir.join("dist/headphones");
    let private_root = args.data_dir.join("dist-private/headphones");

    // Headphones are independent: each writes only its own directories.
    // num_threads(0) lets rayon pick one worker per CPU core.
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(args.jobs)
        .build()
        .map_err(|error| anyhow::anyhow!("building thread pool: {error}"))?;
    let items: Vec<(&String, &Value)> = catalogue.iter().collect();
    let results: Vec<Result<Option<Vec<PendingImage>>>> = pool.install(|| {
        items
            .par_iter()
            .map(|(hp_name, hp_info)| {
                process_headphone(
                    args,
                    &hp_dir,
                    &dist_dir,
                    &private_root,
                    &eq_root,
                    &targets,
                    hp_name,
                    hp_info,
                )
            })
            .collect()
    });
    let mut count = 0usize;
    let mut pending: Vec<PendingImage> = Vec::new();
    for result in results {
        if let Some(mut images) = result? {
            count += 1;
            pending.append(&mut images);
        }
    }

    // Freshness: render when any payload changed, when the renderer
    // binary changed (colormaps, layout), or when a variant's WebP
    // outputs are missing. The wait on renderer completion is
    // idempotent: already-rendered dirs are cheap no-ops.
    use spinorama_generate::render::{renderer_current, renderer_spec, write_renderer_stamp};
    let stamp_root = if let Some(root) = &args.png_root {
        root.clone()
    } else {
        pending.first().map_or_else(
            || private_root.to_path_buf(),
            |item| {
                item.public_dir
                    .ancestors()
                    .nth(2)
                    .unwrap_or(&item.public_dir)
                    .to_path_buf()
            },
        )
    };
    let spec = renderer_spec(&args.render_images_bin)
        .unwrap_or_else(|_| format!("bin:{}", args.render_images_bin.display()));
    let is_default_bin = args.render_images_bin
        == std::path::Path::new(spinorama_generate::render::DEFAULT_RENDER_IMAGES_BIN);
    let renderer_changed = is_default_bin && !renderer_current(&stamp_root, &spec);
    let pending: Vec<PendingImage> = if renderer_changed && !args.force {
        pending
    } else {
        pending
            .into_iter()
            .filter(|item| args.force || item.needs_image)
            .collect()
    };
    let images = pool.install(|| emit_public_images(args, &pending));
    let _ = write_renderer_stamp(&stamp_root, &spec);
    println!(
        "generated headphone graphs for {count} headphones ({images} public images) in {:?}",
        started.elapsed()
    );
    Ok(count)
}

/// Generates every graph for one headphone.
///
/// Returns `None` when the headphone is skipped (filtered out, marked
/// skipped, incomplete catalogue entry, no measurement, or fresh).
#[expect(clippy::too_many_arguments, reason = "mirrors the run() context")]
fn process_headphone(
    args: &Args,
    hp_dir: &Path,
    dist_dir: &Path,
    private_root: &Path,
    eq_root: &Path,
    targets: &BTreeMap<&str, (Vec<f64>, Vec<f64>)>,
    hp_name: &str,
    hp_info: &Value,
) -> Result<Option<Vec<PendingImage>>> {
    if args
        .speaker
        .as_deref()
        .is_some_and(|wanted| wanted != hp_name)
        || hp_info.get("skip").and_then(Value::as_bool) == Some(true)
    {
        return Ok(None);
    }
    let (Some(brand), Some(model)) = (
        hp_info.get("brand").and_then(Value::as_str),
        hp_info.get("model").and_then(Value::as_str),
    ) else {
        return Ok(None);
    };
    let shape = hp_info
        .get("shape")
        .and_then(Value::as_str)
        .unwrap_or("over-ear");
    let default = hp_info
        .get("default_measurement")
        .and_then(Value::as_str)
        .unwrap_or("asr");
    let hp_m_dir = hp_dir.join(hp_name);
    if !hp_m_dir.is_dir() {
        return Ok(None);
    }
    let measurements = hp_info
        .get("measurements")
        .and_then(Value::as_object)
        .filter(|items| !items.is_empty());
    let versions = measurements
        .into_iter()
        .flatten()
        .map(|(version, entry)| {
            let origin = entry.get("origin").and_then(Value::as_str).unwrap_or("ASR");
            let public_api = entry.get("public_api").and_then(Value::as_bool) != Some(false);
            (version.as_str(), origin, public_api)
        })
        .chain(measurements.is_none().then_some((default, "ASR", true)));
    let title_prefix = format!("{brand} {model}");
    let target_key = target_key_for_shape(shape);
    let target_file = args
        .targets_dir
        .clone()
        .unwrap_or_else(|| args.data_dir.join("datas/headphone_targets"))
        .join(format!("{target_key}.csv"));
    let eq_dir = eq_root.join(hp_name);
    let mut pending: Vec<PendingImage> = Vec::new();
    for (version, origin, public_api) in versions {
        let measurement_dir = hp_m_dir.join(version);
        let Some(fr_file) = FR_CANDIDATES
            .iter()
            .map(|candidate| measurement_dir.join(candidate))
            .find(|path| path.is_file())
        else {
            continue;
        };
        let out_dir = dist_dir.join(hp_name).join(origin).join(version);
        let private_out = private_root.join(hp_name).join(origin).join(version);
        let use_eq = version == default;
        let eq_current = |key: &str, file: &Path| {
            let variant = format!("{version}_eq_{key}");
            let private = private_out.with_file_name(&variant);
            let public = out_dir.with_file_name(&variant);
            ["Frequency Response", "Target Deviation"]
                .into_iter()
                .all(|name| {
                    graph_current(
                        &public,
                        &private,
                        name,
                        &[&fr_file, &target_file, file],
                        args,
                        public_api,
                    )
                })
        };
        let target = targets.get(target_key);
        let reference_current = graph_current(
            &out_dir,
            &private_out,
            "Frequency Response",
            &[&fr_file],
            args,
            public_api,
        ) && (target.is_none()
            || ["Frequency Response Compensated", "Target Deviation"]
                .into_iter()
                .all(|name| {
                    graph_current(
                        &out_dir,
                        &private_out,
                        name,
                        &[&fr_file, &target_file],
                        args,
                        public_api,
                    )
                }));
        let presets_current = !use_eq
            || target.is_none()
            || EQ_VARIANTS.iter().all(|(key, stem, _)| {
                let file = eq_dir.join(format!("{stem}.txt"));
                !file.is_file() || eq_current(key, &file)
            });
        if reference_current && presets_current {
            continue;
        }
        let (freq, spl) = load_csv_curve(&fr_file)?;
        if freq.is_empty() {
            eprintln!("warning: empty frequency response for {hp_name} {version}");
            continue;
        }
        let source = source_label(origin, version);
        let fig_fr = Figure::scatter(
            "Frequency Response",
            format!("{title_prefix} - Frequency Response"),
            freq.clone(),
            vec![Trace::new("Frequency Response", spl.clone(), Axis::Primary).color("#1f77b4")],
        );
        write_graph(
            &fig_fr,
            &out_dir,
            &private_out,
            public_api,
            &source,
            &mut pending,
        )?;

        if let Some((t_freq, t_spl)) = target {
            let t_interp = interp_clamp(&freq, t_freq, t_spl);
            let mean_spl = mean_in_band(&freq, &spl, MEAN_MIN_HZ, MEAN_MAX_HZ);
            let mean_target = mean_in_band(&freq, &t_interp, MEAN_MIN_HZ, MEAN_MAX_HZ);
            let spl_norm: Vec<f64> = spl.iter().map(|v| v - mean_spl).collect();
            let target_norm: Vec<f64> = t_interp.iter().map(|v| v - mean_target).collect();
            let fig_comp = Figure::scatter(
                "Frequency Response Compensated",
                format!("{title_prefix} - vs Harman Target"),
                freq.clone(),
                vec![
                    Trace::new("Measurement", spl_norm.clone(), Axis::Primary).color("#1f77b4"),
                    Trace::new(
                        format!("Harman Target ({shape})"),
                        target_norm.clone(),
                        Axis::Primary,
                    )
                    .color("#ff7f0e")
                    .dash("dash"),
                ],
            );
            write_graph(
                &fig_comp,
                &out_dir,
                &private_out,
                public_api,
                &source,
                &mut pending,
            )?;

            let deviation_raw: Vec<f64> = spl_norm
                .iter()
                .zip(&target_norm)
                .map(|(a, b)| a - b)
                .collect();
            let mean_dev = mean_in_band(&freq, &deviation_raw, MEAN_MIN_HZ, MEAN_MAX_HZ);
            let deviation: Vec<f64> = deviation_raw.iter().map(|v| v - mean_dev).collect();
            let fig_dev = Figure::scatter(
                "Target Deviation",
                format!("{title_prefix} - Target Deviation"),
                freq.clone(),
                vec![
                    Trace::new("Deviation from Target", deviation.clone(), Axis::Primary)
                        .color("#d62728"),
                    Trace::with_x("Zero", vec![20.0, 20_000.0], vec![0.0, 0.0], Axis::Primary)
                        .color("#888888")
                        .dash("dot")
                        .no_legend(),
                ],
            );
            write_graph(
                &fig_dev,
                &out_dir,
                &private_out,
                public_api,
                &source,
                &mut pending,
            )?;

            // The catalog's model-level presets belong to its default measurement.
            if use_eq && eq_dir.is_dir() {
                for (eq_key, file_stem, display) in EQ_VARIANTS {
                    let eq_file = eq_dir.join(format!("{file_stem}.txt"));
                    if !eq_file.is_file() {
                        continue;
                    }
                    let filters: Vec<RewFilter> = parse_rew_eq(&eq_file, EQ_SAMPLE_RATE_HZ)
                        .into_iter()
                        .filter(|f| f.weight != 0.0)
                        .collect();
                    if filters.is_empty() {
                        continue;
                    }
                    let variant = format!("{version}_eq_{eq_key}");
                    let eq_out = out_dir.with_file_name(&variant);
                    let eq_private = private_out.with_file_name(&variant);
                    if eq_current(eq_key, &eq_file) {
                        continue;
                    }
                    let peq: Peq = filters.iter().map(RewFilter::to_biquad).collect();
                    let preamp = preamp_gain(&filters);
                    let response = peq_response_db(&freq, &peq);
                    let spl_eq: Vec<f64> = spl
                        .iter()
                        .zip(&response)
                        .map(|(s, r)| s + r + preamp)
                        .collect();
                    let mean_eq = mean_in_band(&freq, &spl_eq, MEAN_MIN_HZ, MEAN_MAX_HZ);
                    let spl_eq_norm: Vec<f64> = spl_eq.iter().map(|v| v - mean_eq).collect();

                    let fig_eq = Figure::scatter(
                        "Frequency Response",
                        format!("{title_prefix} - Frequency Response ({display})"),
                        freq.clone(),
                        vec![
                            Trace::new("Frequency Response", spl_norm.clone(), Axis::Primary)
                                .color("#1f77b4"),
                            Trace::new(
                                format!("Harman Target ({shape})"),
                                target_norm.clone(),
                                Axis::Primary,
                            )
                            .color("#ff7f0e")
                            .dash("dash"),
                            Trace::new("With EQ", spl_eq_norm.clone(), Axis::Primary)
                                .color("#2ca02c"),
                        ],
                    );
                    write_graph(
                        &fig_eq,
                        &eq_out,
                        &eq_private,
                        public_api,
                        &source,
                        &mut pending,
                    )?;
                    let dev_eq_raw: Vec<f64> = spl_eq_norm
                        .iter()
                        .zip(&target_norm)
                        .map(|(a, b)| a - b)
                        .collect();
                    let mean_dev_eq = mean_in_band(&freq, &dev_eq_raw, MEAN_MIN_HZ, MEAN_MAX_HZ);
                    let dev_eq: Vec<f64> = dev_eq_raw.iter().map(|v| v - mean_dev_eq).collect();
                    let fig_dev_eq = Figure::scatter(
                        "Target Deviation",
                        format!("{title_prefix} - Target Deviation ({display})"),
                        freq.clone(),
                        vec![
                            Trace::new("Deviation", deviation.clone(), Axis::Primary)
                                .color("#d62728"),
                            Trace::new("With EQ", dev_eq, Axis::Primary).color("#2ca02c"),
                            Trace::with_x(
                                "Zero",
                                vec![20.0, 20_000.0],
                                vec![0.0, 0.0],
                                Axis::Primary,
                            )
                            .color("#888888")
                            .dash("dot")
                            .no_legend(),
                        ],
                    );
                    write_graph(
                        &fig_dev_eq,
                        &eq_out,
                        &eq_private,
                        public_api,
                        &source,
                        &mut pending,
                    )?;
                    println!("generated EQ graphs for {hp_name} {eq_key}");
                }
            }
        }
        println!("generated graphs for {hp_name} {version}");
    }
    Ok((!pending.is_empty()).then_some(pending))
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error:#}");
            return ExitCode::FAILURE;
        }
    };
    match run(&args) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
