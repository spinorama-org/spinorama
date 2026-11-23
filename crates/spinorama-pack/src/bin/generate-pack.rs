//! `generate-pack`: builds an encrypted `.spack` from a private
//! spin-files tree (`<speaker>/<origin>/<version>/<Measurement>.json`
//! Plotly figures, as served by spinorama-api).
//!
//! Usage:
//!   generate-pack keygen
//!   SPINORAMA_PACK_KEY_B64=... generate-pack build \
//!       --spin-files dist-private/speakers \
//!       --metadata dist/json/metadata.json \
//!       --output measurements.spack [--demo] [--limit N]
//!       [--speakers "KEF R3,Revel F206"]
//!
//! ErinsAudioCorner measurements never enter a pack, matching the
//! API policy. With `--demo`, only the speakers named in
//! `--speakers-file` (a JSON array, e.g. from `/demo/v1/speakers`)
//! and their ASR measurements are packed, and the header is flagged.

// Rust guideline compliant 2026-02-21

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use spinorama_pack::{PackKey, PackWriter};

const KNOWN_MEASUREMENTS: &[&str] = &[
    "CEA2034",
    "On Axis",
    "Estimated In-Room Response",
    "Early Reflections",
    "Horizontal Reflections",
    "Vertical Reflections",
    "SPL Horizontal",
    "SPL Horizontal Normalized",
    "SPL Vertical",
    "SPL Vertical Normalized",
    "SPL Horizontal Contour",
    "SPL Horizontal Contour Normalized",
    "SPL Vertical Contour",
    "SPL Vertical Contour Normalized",
    "SPL Horizontal Contour 3D",
    "SPL Horizontal Contour Normalized 3D",
    "SPL Vertical Contour 3D",
    "SPL Vertical Contour Normalized 3D",
    "SPL Horizontal Globe",
    "SPL Horizontal Globe Normalized",
    "SPL Vertical Globe",
    "SPL Vertical Globe Normalized",
    "SPL Horizontal Radar",
    "SPL Vertical Radar",
];

fn vendor_stripped(origin: &str) -> &str {
    origin.strip_prefix("Vendors-").unwrap_or(origin)
}

/// Unwraps the API file conventions down to the figure object.
fn normalize(mut value: Value) -> Result<Value> {
    for _ in 0..4 {
        if value.get("data").and_then(Value::as_array).is_some() {
            return Ok(value);
        }
        value = if let Some(text) = value.as_str() {
            serde_json::from_str(text).context("parsing nested figure text")?
        } else if let Some(first) = value.as_array().and_then(|a| a.first()) {
            first.clone()
        } else {
            bail!("no Plotly figure data");
        };
    }
    bail!("figure JSON nesting is too deep")
}

struct Args {
    spin_files: PathBuf,
    metadata: PathBuf,
    output: PathBuf,
    demo: bool,
    limit: Option<usize>,
    speakers: Option<Vec<String>>,
}

fn parse_args(args: &[String]) -> Result<Args> {
    let mut parsed = Args {
        spin_files: PathBuf::from("dist-private/speakers"),
        metadata: PathBuf::from("dist/json/metadata.json"),
        output: PathBuf::from("measurements.spack"),
        demo: false,
        limit: None,
        speakers: None,
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--demo" => parsed.demo = true,
            "--spin-files" => {
                parsed.spin_files = PathBuf::from(it.next().context("--spin-files needs a path")?);
            }
            "--metadata" => {
                parsed.metadata = PathBuf::from(it.next().context("--metadata needs a path")?);
            }
            "--output" => {
                parsed.output = PathBuf::from(it.next().context("--output needs a path")?);
            }
            "--limit" => {
                parsed.limit = Some(
                    it.next()
                        .context("--limit needs a count")?
                        .parse()
                        .context("--limit")?,
                );
            }
            "--speakers" => {
                let list = it
                    .next()
                    .context("--speakers needs a comma-separated list")?;
                parsed.speakers = Some(list.split(',').map(|s| s.trim().to_owned()).collect());
            }
            "--speakers-file" => {
                let path = it.next().context("--speakers-file needs a path")?;
                let value: Value = serde_json::from_str(
                    &std::fs::read_to_string(path).context("reading speakers file")?,
                )
                .context("parsing speakers file")?;
                parsed.speakers = Some(
                    value
                        .as_array()
                        .context("speakers file must be a JSON array")?
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect(),
                );
            }
            other => bail!("unknown argument: {other}"),
        }
    }
    Ok(parsed)
}

fn build(args: &Args) -> Result<()> {
    let env_name = if args.demo {
        "SPINORAMA_DEMO_PACK_KEY_B64"
    } else {
        "SPINORAMA_PACK_KEY_B64"
    };
    let key = PackKey::from_base64(
        &std::env::var(env_name).with_context(|| format!("{env_name} is not set"))?,
    )?;
    let metadata: Value = serde_json::from_str(
        &std::fs::read_to_string(&args.metadata)
            .with_context(|| format!("reading {}", args.metadata.display()))?,
    )
    .context("parsing metadata")?;
    let catalogue = metadata.as_object().context("metadata is not an object")?;
    let mut names: Vec<&String> = catalogue.keys().collect();
    names.sort();
    if let Some(wanted) = &args.speakers {
        names.retain(|name| wanted.iter().any(|w| w == *name));
    }
    let mut writer = PackWriter::new(key, args.demo);
    let (mut packed, mut skipped, mut failed) = (0usize, 0usize, 0usize);
    for name in names {
        if args.limit.is_some_and(|limit| packed >= limit) {
            break;
        }
        let Some(measurements) = catalogue[name]
            .get("measurements")
            .and_then(Value::as_object)
        else {
            continue;
        };
        for (version, measurement) in measurements {
            let origin = measurement
                .get("origin")
                .and_then(Value::as_str)
                .unwrap_or("");
            if origin.to_lowercase() == "erinsaudiocorner" {
                continue;
            }
            let origin = vendor_stripped(origin);
            if args.demo && origin != "ASR" {
                continue;
            }
            for known in KNOWN_MEASUREMENTS {
                let path: PathBuf = [
                    &args.spin_files,
                    Path::new(name),
                    Path::new(origin),
                    Path::new(version),
                ]
                .iter()
                .collect::<PathBuf>()
                .join(format!("{known}.json"));
                if !path.is_file() {
                    skipped += 1;
                    continue;
                }
                let parsed = std::fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))
                    .and_then(|text| serde_json::from_str::<Value>(&text).context("parsing figure"))
                    .and_then(normalize);
                match parsed {
                    Ok(plot) => match writer.add_plot(name, version, known, &plot) {
                        Ok(()) => packed += 1,
                        Err(error) => {
                            failed += 1;
                            eprintln!("skip {}: {error:#}", path.display());
                        }
                    },
                    Err(error) => {
                        failed += 1;
                        eprintln!("skip {}: {error:#}", path.display());
                    }
                }
            }
        }
    }
    if writer.is_empty() {
        bail!("no measurements packed; check --spin-files and --metadata");
    }
    if let Some(parent) = args.output.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).context("creating output directory")?;
    }
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(&args.output)
            .with_context(|| format!("creating {}", args.output.display()))?,
    );
    writer.write_to(&mut file)?;
    let size = std::fs::metadata(&args.output).map_or(0, |m| m.len());
    println!(
        "packed {packed} measurements ({skipped} absent, {failed} failed) into {} ({size} bytes)",
        args.output.display()
    );
    Ok(())
}

fn keygen() -> Result<()> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut buf = [0u8; 32];
        std::fs::File::open("/dev/urandom")
            .context("opening /dev/urandom")?
            .read_exact(&mut buf)
            .context("reading /dev/urandom")?;
        let key = PackKey::from_base64(&base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            buf,
        ))?;
        println!("{}", key.to_base64());
        eprintln!("store this as SPINORAMA_PACK_KEY_B64 (server + pack build), never in the app");
        Ok(())
    }
    #[cfg(not(unix))]
    {
        bail!("keygen needs a unix build host (/dev/urandom)")
    }
}

/// Lists pack contents; with a key in the environment, also
/// decrypts up to `--probe N` measurements as a sanity check.
fn inspect(args: &[String]) -> Result<()> {
    let path = args.first().context("inspect needs a pack file path")?;
    let probe: usize = args
        .windows(2)
        .find(|w| w[0] == "--probe")
        .map(|w| w[1].parse().context("--probe"))
        .transpose()?
        .unwrap_or(0);
    let reader = spinorama_pack::PackReader::open(Path::new(path))?;
    println!(
        "{}: {} measurements, {} speakers, demo={}",
        path,
        reader.len(),
        reader.speakers().len(),
        reader.is_demo()
    );
    for speaker in reader.speakers() {
        println!("  {speaker}");
    }
    if probe > 0 {
        let env_name = if reader.is_demo() {
            "SPINORAMA_DEMO_PACK_KEY_B64"
        } else {
            "SPINORAMA_PACK_KEY_B64"
        };
        let key = PackKey::from_base64(
            &std::env::var(env_name).with_context(|| format!("{env_name} is not set"))?,
        )?;
        for speaker in reader.speakers().into_iter().take(probe) {
            if reader.contains(&speaker, "asr", "CEA2034") {
                let plot = reader.measurement(&key, &speaker, "asr", "CEA2034")?;
                let traces = plot["data"].as_array().map_or(0, Vec::len);
                let points = plot["data"][0]["y"].as_array().map_or(0, Vec::len);
                println!("probe {speaker}/asr/CEA2034: {traces} traces, {points} points");
            }
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = match args.first().map(String::as_str) {
        Some("keygen") => keygen(),
        Some("build") => parse_args(&args[1..]).and_then(|parsed| build(&parsed)),
        Some("inspect") => inspect(&args[1..]),
        _ => Err(anyhow::anyhow!(
            "usage: generate-pack keygen | build --spin-files DIR --metadata FILE --output FILE [--demo] [--limit N] [--speakers A,B|--speakers-file FILE] | inspect FILE [--probe N]"
        )),
    };
    match run {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
