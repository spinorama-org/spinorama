//! Figure emission: Plotly JSON payloads, v2 trace bundles, PNG driving.

// Rust guideline compliant 2026-02-21

pub mod plotly_json;
pub mod trace_bundle;
pub mod webp;

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use sha2::Digest as _;

use crate::figures::{Figure, FigureKind};

/// Default location of the workspace batch renderer binary
/// (`spinorama-native-ui`'s `spinorama-render-images` target).
///
/// Running the renderer as a separate process isolates headless Metal/GPUI
/// window creation from the batch generator; override with
/// `--render-images-bin` or the `SPINORAMA_RENDER_IMAGES` env var.
pub const DEFAULT_RENDER_IMAGES_BIN: &str = "target/release/spinorama-render-images";

/// Writes one file when its content differs from what is on disk.
///
/// Returns whether the file was (re)written. Unchanged files keep
/// their mtime, so downstream freshness checks stay cheap.
fn write_if_changed(path: &Path, content: &str) -> Result<bool> {
    if let Ok(existing) = std::fs::read_to_string(path)
        && existing == content
    {
        return Ok(false);
    }
    std::fs::write(path, content).with_context(|| format!("writing {}", path.display()))?;
    Ok(true)
}

/// SHA-256 hex digest of a file, when it can be read.
fn file_digest(path: &Path) -> Option<String> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Some(format!("{:x}", hasher.finalize()))
}

/// Returns whether `spec` matches `path`'s renderer-version file
/// (`.renderer.version` next to the payloads).
#[must_use]
pub fn renderer_current(root: &Path, spec: &str) -> bool {
    std::fs::read_to_string(root.join(".renderer.version")).is_ok_and(|text| text.trim() == spec)
}

/// Records the renderer-version spec that produced `root`'s images.
///
/// # Errors
///
/// Returns an error when the stamp file cannot be written.
pub fn write_renderer_stamp(root: &Path, spec: &str) -> Result<()> {
    std::fs::write(root.join(".renderer.version"), format!("{spec}\n"))
        .with_context(|| format!("writing renderer stamp in {}", root.display()))
}

/// Computes the renderer-version spec for image freshness checks.
///
/// The renderer binary is identified by its content digest,
/// so rebuilding `spinorama-render-images` (colormaps, layout,
/// legends, new chart kinds) invalidates previously rendered images
/// even when every payload is unchanged. Explicitly chosen binaries
/// are hashed too, including builds in a shared Cargo target directory.
///
/// # Errors
///
/// Returns an error when the renderer binary cannot be read
/// to compute its digest.
pub fn renderer_spec(bin: &Path) -> Result<String> {
    let digest =
        file_digest(bin).with_context(|| format!("hashing renderer binary {}", bin.display()))?;
    Ok(format!("sha256:{digest}"))
}

/// Writes one figure as `<dir>/<name>.json` and, for scatter figures,
/// `<dir>/traces/<name>.json`.
///
/// Contour and radar figures have no v2 trace bundle, matching Python
/// `extract_trace_bundle`, which only encodes scatter traces.
///
/// Files whose serialized content is unchanged are left untouched;
/// the returned flag reports whether anything was written, so callers
/// can tell a code change (new payload bytes) from a true re-run and
/// only then pay for re-rendering.
///
/// # Errors
///
/// Returns an error when the directories cannot be created or a payload
/// cannot be encoded or written.
pub fn write_figure(dir: &Path, figure: &Figure) -> Result<(PathBuf, bool)> {
    write_figure_with_bundle(dir, figure, figure)
}

/// Rounds one float with domain-aware precision (`var-db`):
/// - frequency arrays (`x`, `x_values`): 0 decimals for `>= 1000`,
///   1 decimal for `>= 100`, 2 decimals below `100`
/// - level/surface arrays (`y`, `y_values`, `z`, `measured`, `corrected`): 2 decimals
/// - `delay_seconds` is kept at full precision (small seconds values)
/// - other floats: 2 decimals for `|v| >= 1`, 3 decimals below `1`
fn round_var_db_f64(value: f64, key: Option<&str>) -> serde_json::Number {
    if !value.is_finite() || value == 0.0 {
        return serde_json::Number::from(0);
    }
    if key == Some("delay_seconds") {
        return serde_json::Number::from_f64(value).unwrap_or_else(|| serde_json::Number::from(0));
    }
    let abs = value.abs();
    let decimals = match key {
        Some("x" | "x_values") => {
            if abs >= 1000.0 {
                0
            } else if abs >= 100.0 {
                1
            } else {
                2
            }
        }
        Some("y" | "y_values" | "z" | "measured" | "corrected") => 2,
        _ => {
            if abs >= 1.0 {
                2
            } else {
                3
            }
        }
    };
    let factor = 10_f64.powi(decimals);
    let rounded = (value * factor).round() / factor;
    if rounded == 0.0 {
        return serde_json::Number::from(0);
    }
    if rounded.fract() == 0.0 && rounded.abs() < (i64::MAX as f64) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "checked fract() == 0 and within i64 range"
        )]
        return serde_json::Number::from(rounded as i64);
    }
    serde_json::Number::from_f64(rounded).unwrap_or_else(|| serde_json::Number::from(0))
}

fn round_var_db_value(value: serde_json::Value, key: Option<&str>) -> serde_json::Value {
    match value {
        serde_json::Value::Number(num) => {
            if num.is_i64() || num.is_u64() {
                serde_json::Value::Number(num)
            } else if let Some(f) = num.as_f64() {
                serde_json::Value::Number(round_var_db_f64(f, key))
            } else {
                serde_json::Value::Number(num)
            }
        }
        serde_json::Value::Array(items) => serde_json::Value::Array(
            items
                .into_iter()
                .map(|item| round_var_db_value(item, key))
                .collect(),
        ),
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    let rounded = round_var_db_value(v, Some(&k));
                    (k, rounded)
                })
                .collect(),
        ),
        other => other,
    }
}

/// Applies domain-aware `var-db` float rounding to a serialized JSON payload.
pub(crate) fn compact_json(raw: &str) -> Result<String> {
    let parsed: serde_json::Value = serde_json::from_str(raw)?;
    Ok(serde_json::to_string(&round_var_db_value(parsed, None))?)
}

/// Writes the Plotly JSON from `figure` and the trace bundle from
/// `bundle_figure`.
///
/// Display styling (black curves with markers) applies to the JSON
/// the GPUI renderer rasterises; trace bundles are the pristine
/// numeric comparison contract and keep the unstyled traces, so the
/// comparison renderer stays free to colour by speaker.
///
/// # Errors
///
/// Returns an error when the directories cannot be created or a payload
/// cannot be encoded or written.
pub fn write_figure_with_bundle(
    dir: &Path,
    figure: &Figure,
    bundle_figure: &Figure,
) -> Result<(PathBuf, bool)> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let json_path = dir.join(format!("{}.json", figure.name));
    let mut changed = write_if_changed(
        &json_path,
        &compact_json(&plotly_json::to_json_string(figure)?)?,
    )?;
    if bundle_figure.kind == FigureKind::Scatter {
        std::fs::create_dir_all(dir.join("traces"))
            .with_context(|| format!("creating {}", dir.display()))?;
        let bundle_path = dir
            .join("traces")
            .join(format!("{}.json", bundle_figure.name));
        changed |= write_if_changed(
            &bundle_path,
            &compact_json(&trace_bundle::to_json_string(bundle_figure)?)?,
        )?;
    }
    Ok((json_path, changed))
}

/// Renders every Plotly JSON under `private_root` to PNGs under `out_root`.
///
/// Drives the workspace `spinorama-render-images` binary (`spinorama-native-ui`) —
/// the only subprocess this crate spawns, and never a Python process.
///
/// # Errors
///
/// Returns an error when the binary is missing or exits non-zero.
pub fn render_pngs(bin: &Path, private_root: &Path, out_root: &Path) -> Result<()> {
    if !bin.is_file() {
        bail!("render-images binary not found: {}", bin.display());
    }
    let status = Command::new(bin)
        .arg(private_root)
        .arg(out_root)
        .status()
        .with_context(|| format!("spawning {}", bin.display()))?;
    if !status.success() {
        bail!("{} exited with {status}", bin.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figures::{Figure, Trace};

    fn figure(trace_name: &str) -> Figure {
        Figure::scatter(
            "On Axis",
            "title".to_owned(),
            vec![100.0, 1_000.0],
            vec![Trace::new(
                trace_name,
                vec![1.0, 2.0],
                crate::figures::Axis::Primary,
            )],
        )
    }

    #[test]
    fn write_figure_reports_changes_by_content() {
        let dir = std::env::temp_dir().join(format!("write-figure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (_, first) = write_figure(&dir, &figure("On Axis")).expect("first write");
        assert!(first, "missing file must count as changed");
        let (_, second) = write_figure(&dir, &figure("On Axis")).expect("identical rewrite");
        assert!(!second, "identical content must not count as changed");
        let (_, third) = write_figure(&dir, &figure("Listening Window")).expect("changed write");
        assert!(third, "different content must count as changed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compact_json_applies_var_db_rounding() {
        let raw = r#"{"x":[20.5078125,250.1234,1234.5678],"y":[82.34567,-0.0001],"delay_seconds":0.0004219}"#;
        let out = compact_json(raw).expect("compact json");
        assert_eq!(
            out,
            r#"{"delay_seconds":0.0004219,"x":[20.51,250.1,1235],"y":[82.35,0]}"#
        );
    }
}
