//! Low-frequency rectangular-room preview, relative to one monopole at one metre.
use super::SPEED_OF_SOUND;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

pub(crate) const GRID: usize = 24;
pub(crate) const SAMPLES: usize = 81;
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
const SONIUM_TIMEOUT_SECS: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Scene {
    pub dims: [f64; 3],
    pub source: [f64; 3],
    pub seat: [f64; 3],
    pub rt60: f64,
    pub hz: f64,
    pub dual: bool,
}

#[derive(Clone, Deserialize)]
pub(crate) struct BassResponse {
    pub field: Vec<f64>,
    pub seat_db: Vec<f64>,
}

pub(crate) fn frequencies() -> Vec<f64> {
    (0..SAMPLES)
        .map(|i| 20. * 10_f64.powf(i as f64 / (SAMPLES - 1) as f64))
        .collect()
}

impl Scene {
    pub fn absorption(&self) -> f64 {
        let [x, y, z] = self.dims;
        let area = 2. * (x * y + x * z + y * z);
        1. - (-24. * 10_f64.ln() * x * y * z / (SPEED_OF_SOUND * self.rt60 * area)).exp()
    }

    pub fn sources(&self) -> Vec<[f64; 3]> {
        let mut sources = vec![self.source];
        if self.dual {
            sources.push([
                self.dims[0] - self.source[0],
                self.source[1],
                self.source[2],
            ]);
        }
        sources
    }

    pub fn preview(&self) -> BassResponse {
        let reflection = (1. - self.absorption()).sqrt();
        let mut images = Vec::new();
        for source in self.sources() {
            for i in -4_i32..=4 {
                for j in -4_i32..=4 {
                    for k in -4_i32..=4 {
                        let order = i.abs() + j.abs() + k.abs();
                        if order > 4 {
                            continue;
                        }
                        let n = [i, j, k];
                        let xyz = std::array::from_fn::<_, 3, _>(|a| {
                            n[a] as f64 * self.dims[a]
                                + if n[a] % 2 == 0 {
                                    source[a]
                                } else {
                                    self.dims[a] - source[a]
                                }
                        });
                        images.push((xyz, reflection.powi(order)));
                    }
                }
            }
        }
        let pressure = |p: [f64; 3], f: f64| {
            let (mut real, mut imag) = (0., 0.);
            for (xyz, weight) in &images {
                let r =
                    ((xyz[0] - p[0]).powi(2) + (xyz[1] - p[1]).powi(2) + (xyz[2] - p[2]).powi(2))
                        .sqrt()
                        .max(0.1);
                let (s, c) = (TAU * f * r / SPEED_OF_SOUND).sin_cos();
                real += weight * c / r;
                imag += weight * s / r;
            }
            20. * real.hypot(imag).max(1e-9).log10()
        };
        let field = (0..GRID * GRID)
            .map(|i| {
                let x = (i % GRID) as f64 + 0.5;
                let y = (i / GRID) as f64 + 0.5;
                pressure(
                    [
                        x * self.dims[0] / GRID as f64,
                        y * self.dims[1] / GRID as f64,
                        self.seat[2],
                    ],
                    self.hz,
                )
            })
            .collect();
        BassResponse {
            field,
            seat_db: frequencies()
                .into_iter()
                .map(|f| pressure(self.seat, f))
                .collect(),
        }
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub fn sonium(&self, python: std::ffi::OsString) -> Result<BassResponse, String> {
        use std::io::Read;
        use std::process::Stdio;
        use std::time::{Duration, Instant};

        let request = serde_json::json!({
            "scene": self,
            "sources": self.sources(),
            "absorption": self.absorption(),
            "grid": GRID,
            "samples": SAMPLES
        });
        let mut child = std::process::Command::new(&python)
            .arg("-I")
            .arg("-c")
            .arg(include_str!("sonium_response.py"))
            .arg(request.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start Sonium ({:?}): {e}", python))?;

        let deadline = Instant::now() + Duration::from_secs(SONIUM_TIMEOUT_SECS);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "Sonium solver timed out after {SONIUM_TIMEOUT_SECS} s"
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(format!("Failed waiting for Sonium: {e}")),
            }
        };

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        if let Some(mut out) = child.stdout.take() {
            let _ = out.read_to_end(&mut stdout);
        }
        if let Some(mut err) = child.stderr.take() {
            let _ = err.read_to_end(&mut stderr);
        }
        if !status.success() {
            return Err(String::from_utf8_lossy(&stderr)
                .lines()
                .last()
                .unwrap_or("Sonium solver failed")
                .to_string());
        }
        let output: BassResponse = serde_json::from_slice(&stdout)
            .map_err(|e| format!("Invalid Sonium response: {e}"))?;
        if output.field.len() != GRID * GRID
            || output.seat_db.len() != SAMPLES
            || !output
                .field
                .iter()
                .chain(&output.seat_db)
                .all(|x| x.is_finite())
        {
            return Err("Incomplete Sonium pressure field".into());
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> Scene {
        Scene {
            dims: [4., 5., 2.5],
            source: [0.8, 0.4, 0.3],
            seat: [1.7, 3.65, 1.2],
            rt60: 0.4,
            hz: 50.,
            dual: false,
        }
    }
    #[test]
    fn swapping_source_and_seat_preserves_the_monopole_transfer() {
        let scene = scene();
        let a = scene.preview();
        let b = Scene {
            source: scene.seat,
            seat: scene.source,
            ..scene
        }
        .preview();
        assert!(
            a.seat_db
                .iter()
                .zip(b.seat_db)
                .all(|(x, y)| (x - y).abs() < 1e-9)
        );
        let moved = Scene {
            seat: [0.3, 3.65, 1.2],
            ..scene
        }
        .preview();
        assert!(
            a.seat_db
                .iter()
                .zip(moved.seat_db)
                .any(|(x, y)| (x - y).abs() > 3.)
        );
    }
    #[test]
    fn mirrored_equal_drive_subs_sum_coherently_on_the_centreline() {
        let scene = Scene {
            seat: [2., 3.65, 1.2],
            ..scene()
        };
        let a = scene.preview();
        let b = Scene {
            dual: true,
            ..scene
        }
        .preview();
        assert!(
            a.seat_db
                .iter()
                .zip(&b.seat_db)
                .all(|(x, y)| (y - x - 20. * 2_f64.log10()).abs() < 1e-9)
        );
        assert!(b.field.as_chunks::<GRID>().0.iter().all(|row| {
            row.iter()
                .zip(row.iter().rev())
                .all(|(a, b)| (a - b).abs() < 1e-9)
        }));
    }
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    #[test]
    #[ignore = "requires the Sonium Python solver"]
    fn sonium_returns_a_coherent_pair_and_a_frequency_dependent_field() {
        let python =
            std::env::var_os("SPINORAMA_SONIUM_PYTHON").expect("Set SPINORAMA_SONIUM_PYTHON");
        let scene = Scene {
            seat: [2., 3.65, 1.2],
            ..scene()
        };
        let a = scene.sonium(python.clone()).unwrap();
        let b = Scene {
            dual: true,
            ..scene
        }
        .sonium(python)
        .unwrap();
        assert!(
            a.seat_db
                .iter()
                .zip(b.seat_db)
                .all(|(x, y)| (y - x - 20. * 2_f64.log10()).abs() < 1e-6)
        );
        assert!(a.field.iter().any(|v| (v - a.field[0]).abs() > 3.));
    }
}
