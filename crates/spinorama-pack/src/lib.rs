//! Encrypted measurement pack (`.spack`) for the Spinorama native app.
//!
//! A pack bundles every speaker measurement the app can display, at
//! display resolution only: frequency-response curves are resampled
//! onto a fixed log-frequency grid ([`GRID_POINTS`] points, 20 Hz to
//! 20 kHz) and SPL values are quantized to [`SPL_STEP_DB`]. Each
//! measurement is an independently encrypted chunk
//! (ChaCha20-Poly1305, AAD bound to `speaker/version/measurement`)
//! over a deflated custom binary trace encoding — no JSON, CSV, or
//! field names from the source data survive in the file.
//!
//! The 32-byte pack key is never embedded in the app or in the pack:
//! the server releases it to authenticated API-key holders (see
//! `GET /v1/pack/key` in `spinorama-api`); the demo pack's key is
//! released by `GET /demo/v1/pack/key` and only opens the 10 demo
//! speakers. The plaintext index contains only catalogue names
//! (speaker, version, measurement) that are already public.
//!
//! Thumb rule this format implements: a leaked pack file alone, or
//! the app binary alone, yields no measurement data.

// Rust guideline compliant 2026-02-21

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

/// File magic at offset 0.
pub const MAGIC: &[u8; 4] = b"SPK1";
/// Format version written by [`PackWriter`].
pub const FORMAT_VERSION: u16 = 1;
/// Header flag: pack contains only the demo speakers.
pub const FLAG_DEMO: u16 = 1;
const HEADER_LEN: u64 = 64;
const NONCE_LEN: usize = 12;

/// Points on the display log-frequency grid (20 Hz..20 kHz).
pub const GRID_POINTS: usize = 200;
/// Lowest grid frequency in Hz.
pub const GRID_FMIN: f64 = 20.0;
/// Highest grid frequency in Hz.
pub const GRID_FMAX: f64 = 20_000.0;
/// SPL quantization step in dB.
pub const SPL_STEP_DB: f64 = 0.05;
const NULL_I16: i16 = i16::MIN;

/// Peak per-key fingerprint amplitude in dB (matches the API).
pub const FINGERPRINT_AMPLITUDE_DB: f64 = 0.05;

/// The 32-byte pack key. Zeroized on drop; never logged.
#[derive(Clone, Zeroize)]
#[zeroize(drop)]
pub struct PackKey([u8; 32]);

impl PackKey {
    /// Parses a base64-encoded 32-byte key.
    ///
    /// # Errors
    ///
    /// Fails on invalid base64 or a decoded length other than 32.
    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .context("pack key is not valid base64")?;
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("pack key must decode to 32 bytes"))?;
        Ok(Self(key))
    }

    /// Encodes the key as base64 (for the generator/server env vars).
    #[must_use]
    pub fn to_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.0)
    }

    fn cipher(&self) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new(Key::from_slice(&self.0))
    }
}

impl std::fmt::Debug for PackKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PackKey(<redacted>)")
    }
}

fn aad(speaker: &str, version: &str, measurement: &str) -> Vec<u8> {
    format!("{speaker}\0{version}\0{measurement}").into_bytes()
}

/// One index entry: where a measurement's encrypted chunk lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackEntry {
    /// Speaker display name (catalogue key).
    pub speaker: String,
    /// Measurement version key (e.g. `asr`).
    pub version: String,
    /// Measurement name (e.g. `CEA2034`).
    pub measurement: String,
    /// Absolute byte offset of `nonce || ciphertext`.
    pub offset: u64,
    /// Byte length of `nonce || ciphertext`.
    pub len: u32,
}

fn put_str(out: &mut Vec<u8>, text: &str) {
    let bytes = text.as_bytes();
    out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(bytes);
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(count)
            .context("pack offset overflow")?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .context("truncated pack data")?;
        self.pos = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("2 bytes"),
        ))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }
    fn str(&mut self) -> Result<String> {
        let len = usize::try_from(self.u32()?).context("pack string length overflow")?;
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
}

fn encode_index(entries: &[PackEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in entries {
        put_str(&mut out, &entry.speaker);
        put_str(&mut out, &entry.version);
        put_str(&mut out, &entry.measurement);
        out.extend_from_slice(&entry.offset.to_le_bytes());
        out.extend_from_slice(&entry.len.to_le_bytes());
    }
    out
}

fn decode_index(bytes: &[u8], count: usize) -> Result<Vec<PackEntry>> {
    let mut cursor = Cursor::new(bytes);
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push(PackEntry {
            speaker: cursor.str()?,
            version: cursor.str()?,
            measurement: cursor.str()?,
            offset: cursor.u64()?,
            len: cursor.u32()?,
        });
    }
    Ok(entries)
}

/// Builds a pack file chunk by chunk. Chunks may be added in any
/// order; the index is sorted for deterministic output.
pub struct PackWriter {
    key: PackKey,
    demo: bool,
    chunks: Vec<(String, String, String, Vec<u8>)>,
}

impl PackWriter {
    /// Creates a writer. `demo` marks the pack as demo-only.
    #[must_use]
    pub fn new(key: PackKey, demo: bool) -> Self {
        Self {
            key,
            demo,
            chunks: Vec::new(),
        }
    }

    /// Encodes (display grid) and queues one measurement plot.
    ///
    /// # Errors
    ///
    /// Fails when the plot has no trace array or malformed samples.
    pub fn add_plot(
        &mut self,
        speaker: &str,
        version: &str,
        measurement: &str,
        plot: &Value,
    ) -> Result<()> {
        let binary = encode_plot(plot)?;
        let mut compressor =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        compressor.write_all(&binary).context("deflating chunk")?;
        let compressed = compressor.finish().context("deflating chunk")?;
        let aad = aad(speaker, version, measurement);
        // Deterministic nonce: identical inputs reproduce identical
        // packs; a different chunk differs in the hashed plaintext.
        let mut hasher = Sha256::new();
        hasher.update(&aad);
        hasher.update(&compressed);
        let digest = hasher.finalize();
        let nonce = Nonce::from_slice(&digest[..NONCE_LEN]);
        let ciphertext = self
            .key
            .cipher()
            .encrypt(
                nonce,
                Payload {
                    msg: &compressed,
                    aad: &aad,
                },
            )
            .map_err(|_| anyhow::anyhow!("chunk encryption failed"))?;
        let mut stored = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        stored.extend_from_slice(nonce);
        stored.extend_from_slice(&ciphertext);
        self.chunks.push((
            speaker.to_owned(),
            version.to_owned(),
            measurement.to_owned(),
            stored,
        ));
        Ok(())
    }

    /// Number of queued measurements.
    #[must_use]
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    /// True when no measurements were queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Writes header, index, and chunks to `writer`.
    ///
    /// # Errors
    ///
    /// Propagates I/O errors.
    pub fn write_to(mut self, writer: &mut impl Write) -> Result<()> {
        self.chunks
            .sort_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)));
        let mut probe: Vec<PackEntry> = self
            .chunks
            .iter()
            .map(|(s, v, m, stored)| PackEntry {
                speaker: s.clone(),
                version: v.clone(),
                measurement: m.clone(),
                offset: 0,
                len: u32::try_from(stored.len()).unwrap_or(u32::MAX),
            })
            .collect();
        let index_len = encode_index(&probe).len();
        let mut offset = HEADER_LEN + u64::try_from(index_len).unwrap_or(u64::MAX);
        for (entry, (_, _, _, stored)) in probe.iter_mut().zip(&self.chunks) {
            entry.offset = offset;
            offset += u64::try_from(stored.len()).unwrap_or(u64::MAX);
        }
        let index = encode_index(&probe);
        let index_hash: [u8; 32] = Sha256::digest(&index).into();
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut header = Vec::with_capacity(usize::try_from(HEADER_LEN).unwrap_or(64));
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        header.extend_from_slice(&(if self.demo { FLAG_DEMO } else { 0u16 }).to_le_bytes());
        header.extend_from_slice(&u32::try_from(probe.len()).unwrap_or(u32::MAX).to_le_bytes());
        header.extend_from_slice(&u32::try_from(index.len()).unwrap_or(u32::MAX).to_le_bytes());
        header.extend_from_slice(&created.to_le_bytes());
        header.extend_from_slice(&index_hash);
        header.resize(usize::try_from(HEADER_LEN).unwrap_or(64), 0);
        writer.write_all(&header).context("writing pack header")?;
        writer.write_all(&index).context("writing pack index")?;
        for (_, _, _, stored) in &self.chunks {
            writer.write_all(stored).context("writing pack chunk")?;
        }
        writer.flush().context("flushing pack")?;
        Ok(())
    }
}

/// Reads a pack file: header and index are held in memory, chunks are
/// read and decrypted on demand.
pub struct PackReader {
    file: std::sync::Mutex<std::fs::File>,
    entries: BTreeMap<(String, String, String), PackEntry>,
    demo: bool,
}

impl PackReader {
    /// Opens a pack and verifies magic, version, and index hash.
    ///
    /// # Errors
    ///
    /// Fails on I/O errors, a bad magic/version, or a corrupt index.
    pub fn open(path: &std::path::Path) -> Result<Self> {
        let mut file = std::fs::File::open(path)
            .with_context(|| format!("opening pack {}", path.display()))?;
        let mut header = vec![0u8; usize::try_from(HEADER_LEN).unwrap_or(64)];
        file.read_exact(&mut header)
            .context("reading pack header")?;
        let mut cursor = Cursor::new(&header);
        if cursor.take(4)? != MAGIC {
            bail!("not a spinorama pack (bad magic)");
        }
        let version = cursor.u16()?;
        if version != FORMAT_VERSION {
            bail!("unsupported pack format version {version}");
        }
        let flags = cursor.u16()?;
        let count = usize::try_from(cursor.u32()?).context("pack entry count overflow")?;
        let index_len = usize::try_from(cursor.u32()?).context("pack index length overflow")?;
        let _created = cursor.u64()?;
        let expected_hash: [u8; 32] = cursor
            .take(32)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("short pack header"))?;
        let mut index = vec![0u8; index_len];
        file.read_exact(&mut index).context("reading pack index")?;
        let actual_hash: [u8; 32] = Sha256::digest(&index).into();
        if actual_hash != expected_hash {
            bail!("pack index is corrupt (hash mismatch)");
        }
        let list = decode_index(&index, count)?;
        let entries = list
            .into_iter()
            .map(|e| {
                (
                    (e.speaker.clone(), e.version.clone(), e.measurement.clone()),
                    e,
                )
            })
            .collect();
        Ok(Self {
            file: std::sync::Mutex::new(file),
            entries,
            demo: flags & FLAG_DEMO != 0,
        })
    }

    /// True when the pack holds only the demo speakers.
    #[must_use]
    pub fn is_demo(&self) -> bool {
        self.demo
    }

    /// Number of measurements in the pack.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the pack contains no measurements.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Speaker names present in the pack, sorted.
    #[must_use]
    pub fn speakers(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .entries
            .keys()
            .map(|(speaker, _, _)| speaker.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        names.sort();
        names
    }

    /// True when the measurement is in the pack.
    #[must_use]
    pub fn contains(&self, speaker: &str, version: &str, measurement: &str) -> bool {
        self.entries.contains_key(&(
            speaker.to_owned(),
            version.to_owned(),
            measurement.to_owned(),
        ))
    }

    /// Decrypts and decodes one measurement into a Plotly-shaped
    /// value (`{"data": [...], "layout": {...}}`) at display
    /// resolution. Plaintext exists only in this returned value.
    ///
    /// # Errors
    ///
    /// Fails when the measurement is absent, the key is wrong, or
    /// the chunk is corrupt/tampered with.
    pub fn measurement(
        &self,
        key: &PackKey,
        speaker: &str,
        version: &str,
        measurement: &str,
    ) -> Result<Value> {
        let entry = self
            .entries
            .get(&(
                speaker.to_owned(),
                version.to_owned(),
                measurement.to_owned(),
            ))
            .with_context(|| format!("{speaker}/{version}/{measurement} is not in the pack"))?;
        let mut stored = vec![0u8; usize::try_from(entry.len).unwrap_or(0)];
        {
            let mut file = self
                .file
                .lock()
                .map_err(|_| anyhow::anyhow!("pack lock poisoned"))?;
            file.seek(SeekFrom::Start(entry.offset))
                .context("seeking pack chunk")?;
            file.read_exact(&mut stored).context("reading pack chunk")?;
        }
        if stored.len() < NONCE_LEN {
            bail!("pack chunk is truncated");
        }
        let (nonce, ciphertext) = stored.split_at(NONCE_LEN);
        let compressed = key
            .cipher()
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: &aad(speaker, version, measurement),
                },
            )
            .map_err(|_| anyhow::anyhow!("pack chunk decryption failed (wrong key or corrupt)"))?;
        let mut binary = Vec::new();
        flate2::read::ZlibDecoder::new(&compressed[..])
            .read_to_end(&mut binary)
            .context("inflating pack chunk")?;
        decode_plot(&binary)
    }
}

fn json_numbers(value: &Value) -> Option<Vec<f64>> {
    if let Some(array) = value.as_array() {
        let mut out = Vec::with_capacity(array.len());
        for item in array {
            if item.is_null() {
                out.push(f64::NAN);
            } else {
                out.push(item.as_f64()?);
            }
        }
        return Some(out);
    }
    let dtype = value.get("dtype")?.as_str()?;
    let encoded = value.get("bdata")?.as_str()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let size = match dtype {
        "f8" => 8,
        "f4" | "i4" | "u4" => 4,
        "i2" | "u2" => 2,
        "i1" | "u1" => 1,
        _ => return None,
    };
    if bytes.len() % size != 0 {
        return None;
    }
    Some(
        bytes
            .chunks_exact(size)
            .map(|chunk| match dtype {
                "f8" => f64::from_le_bytes(chunk.try_into().expect("8 bytes")),
                "f4" => f64::from(f32::from_le_bytes(chunk.try_into().expect("4 bytes"))),
                "i4" => f64::from(i32::from_le_bytes(chunk.try_into().expect("4 bytes"))),
                "u4" => f64::from(u32::from_le_bytes(chunk.try_into().expect("4 bytes"))),
                "i2" => f64::from(i16::from_le_bytes(chunk.try_into().expect("2 bytes"))),
                "u2" => f64::from(u16::from_le_bytes(chunk.try_into().expect("2 bytes"))),
                "i1" => f64::from(chunk[0] as i8),
                _ => f64::from(chunk[0]),
            })
            .collect(),
    )
}

fn is_freq_axis(x: &[f64]) -> bool {
    x.len() >= 32
        && x.first().is_some_and(|f| (10.0..=1_000.0).contains(f))
        && x.last().is_some_and(|f| (1_000.0..=40_000.0).contains(f))
        && x.iter().all(|f| f.is_finite() && *f > 0.0)
        && x.windows(2).all(|w| w[0] < w[1])
}

fn grid_bounds(x: &[f64]) -> (f64, f64) {
    (
        x.first().copied().unwrap_or(GRID_FMIN).max(GRID_FMIN),
        x.last().copied().unwrap_or(GRID_FMAX).min(GRID_FMAX),
    )
}

fn grid_freqs(fmin: f64, fmax: f64, count: usize) -> Vec<f64> {
    if count < 2 || fmin <= 0.0 || fmax <= fmin {
        return vec![fmin, fmax];
    }
    let (lo, hi) = (fmin.ln(), fmax.ln());
    (0..count)
        .map(|i| {
            let t = i as f64 / (count - 1) as f64;
            (lo + t * (hi - lo)).exp()
        })
        .collect()
}

/// Resamples `y` (sampled at `x`, log-frequency interpolation) onto
/// the display grid and quantizes to [`SPL_STEP_DB`].
fn resample_quantized(x: &[f64], y: &[f64], fmin: f64, fmax: f64) -> Vec<i16> {
    let grid = grid_freqs(fmin, fmax, GRID_POINTS);
    let mut out = Vec::with_capacity(grid.len());
    let mut seg = 0usize;
    for freq in grid {
        while seg + 1 < x.len() && x[seg + 1] < freq {
            seg += 1;
        }
        let value = if freq <= x[0] {
            y[0]
        } else if seg + 1 >= x.len() {
            y[y.len() - 1]
        } else {
            let (x0, x1, y0, y1) = (x[seg], x[seg + 1], y[seg], y[seg + 1]);
            if !y0.is_finite() || !y1.is_finite() {
                f64::NAN
            } else {
                let t = (freq.ln() - x0.ln()) / (x1.ln() - x0.ln());
                y0 + t * (y1 - y0)
            }
        };
        out.push(quantize(value));
    }
    out
}

fn quantize(value: f64) -> i16 {
    if !value.is_finite() {
        return NULL_I16;
    }
    let scaled = (value / SPL_STEP_DB).round();
    if scaled >= f64::from(i16::MAX) {
        i16::MAX
    } else if scaled <= f64::from(NULL_I16) {
        NULL_I16 + 1
    } else {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "clamped to i16 range above"
        )]
        {
            scaled as i16
        }
    }
}

fn dequantize(raw: i16) -> Option<f64> {
    if raw == NULL_I16 {
        None
    } else {
        Some(f64::from(raw) * SPL_STEP_DB)
    }
}

const ARR_NONE: u8 = 0;
const ARR_GRID_I16: u8 = 1;
const ARR_F32: u8 = 2;
const ARR_STRINGS: u8 = 3;
const ARR_GRID2D_I16: u8 = 4;
const ARR_FREQ_DESC: u8 = 5;

fn put_f32_vec(out: &mut Vec<u8>, values: &[f64]) {
    out.push(ARR_F32);
    out.extend_from_slice(
        &u32::try_from(values.len())
            .unwrap_or(u32::MAX)
            .to_le_bytes(),
    );
    for value in values {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "display-resolution f32 storage"
        )]
        out.extend_from_slice(&(*value as f32).to_le_bytes());
    }
}

fn put_grid_i16(out: &mut Vec<u8>, fmin: f64, fmax: f64, values: &[i16]) {
    out.push(ARR_GRID_I16);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "display-resolution f32 storage"
    )]
    out.extend_from_slice(&(fmin as f32).to_le_bytes());
    #[expect(
        clippy::cast_possible_truncation,
        reason = "display-resolution f32 storage"
    )]
    out.extend_from_slice(&(fmax as f32).to_le_bytes());
    out.extend_from_slice(
        &u32::try_from(values.len())
            .unwrap_or(u32::MAX)
            .to_le_bytes(),
    );
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

fn read_array(cursor: &mut Cursor<'_>) -> Result<Value> {
    match cursor.u8()? {
        ARR_NONE => Ok(Value::Null),
        ARR_GRID_I16 => {
            let _fmin = cursor.f32()?;
            let _fmax = cursor.f32()?;
            let count = usize::try_from(cursor.u32()?).context("array length overflow")?;
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                let raw = i16::from_le_bytes(cursor.take(2)?.try_into().expect("2 bytes"));
                values.push(dequantize(raw).map_or(Value::Null, |v| {
                    serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number)
                }));
            }
            Ok(Value::Array(values))
        }
        ARR_F32 => {
            let count = usize::try_from(cursor.u32()?).context("array length overflow")?;
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                let value = cursor.f32()?;
                values.push(
                    serde_json::Number::from_f64(f64::from(value))
                        .map_or(Value::Null, Value::Number),
                );
            }
            Ok(Value::Array(values))
        }
        ARR_STRINGS => {
            let count = usize::try_from(cursor.u32()?).context("array length overflow")?;
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                values.push(Value::from(cursor.str()?));
            }
            Ok(Value::Array(values))
        }
        ARR_GRID2D_I16 => {
            let rows = usize::try_from(cursor.u32()?).context("grid rows overflow")?;
            let cols = usize::try_from(cursor.u32()?).context("grid cols overflow")?;
            let mut out = Vec::with_capacity(rows);
            for _ in 0..rows {
                let mut row = Vec::with_capacity(cols);
                for _ in 0..cols {
                    let raw = i16::from_le_bytes(cursor.take(2)?.try_into().expect("2 bytes"));
                    row.push(dequantize(raw).map_or(Value::Null, |v| {
                        serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number)
                    }));
                }
                out.push(Value::Array(row));
            }
            Ok(Value::Array(out))
        }
        ARR_FREQ_DESC => {
            let fmin = f64::from(cursor.f32()?);
            let fmax = f64::from(cursor.f32()?);
            let count = usize::try_from(cursor.u32()?).context("array length overflow")?;
            Ok(Value::Array(
                grid_freqs(fmin, fmax, count)
                    .into_iter()
                    .map(|f| serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number))
                    .collect(),
            ))
        }
        other => bail!("unknown pack array kind {other}"),
    }
}

fn layout_range(layout: &Value, axis: &str) -> Option<(f64, f64)> {
    let range = layout.get(axis)?.get("range")?.as_array()?;
    Some((range.first()?.as_f64()?, range.get(1)?.as_f64()?))
}

fn put_range(out: &mut Vec<u8>, range: Option<(f64, f64)>) {
    match range {
        Some((lo, hi)) => {
            out.push(1);
            #[expect(clippy::cast_possible_truncation, reason = "axis ranges fit f32")]
            out.extend_from_slice(&(lo as f32).to_le_bytes());
            #[expect(clippy::cast_possible_truncation, reason = "axis ranges fit f32")]
            out.extend_from_slice(&(hi as f32).to_le_bytes());
        }
        None => out.push(0),
    }
}

fn read_range(cursor: &mut Cursor<'_>) -> Result<Option<(f64, f64)>> {
    if cursor.u8()? == 0 {
        return Ok(None);
    }
    Ok(Some((f64::from(cursor.f32()?), f64::from(cursor.f32()?))))
}

/// Encodes a Plotly-shaped measurement into the pack's binary trace
/// form at display resolution. Layout annotations, subplot domains,
/// and styling beyond trace colour/mode/fill are dropped by design.
///
/// # Errors
///
/// Fails when `plot` has no `data` trace array.
pub fn encode_plot(plot: &Value) -> Result<Vec<u8>> {
    let traces = plot
        .get("data")
        .and_then(Value::as_array)
        .context("plot has no data trace array")?;
    let layout = plot.get("layout").cloned().unwrap_or(Value::Null);
    let mut out = Vec::new();
    out.push(1u8); // chunk encoding version
    put_str(
        &mut out,
        layout
            .pointer("/title/text")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    put_str(
        &mut out,
        layout
            .pointer("/xaxis/title/text")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    put_str(
        &mut out,
        layout
            .pointer("/yaxis/title/text")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    put_range(&mut out, layout_range(&layout, "xaxis"));
    put_range(&mut out, layout_range(&layout, "yaxis"));
    put_range(&mut out, layout_range(&layout, "yaxis2"));
    out.push(u8::from(
        layout.pointer("/xaxis/type").and_then(Value::as_str) == Some("log"),
    ));
    put_range(
        &mut out,
        layout
            .pointer("/polar/radialaxis/range")
            .and_then(Value::as_array)
            .and_then(|r| Some((r.first()?.as_f64()?, r.get(1)?.as_f64()?))),
    );
    out.extend_from_slice(
        &u16::try_from(traces.len())
            .unwrap_or(u16::MAX)
            .to_le_bytes(),
    );
    for trace in traces {
        encode_trace(&mut out, trace);
    }
    Ok(out)
}

fn encode_trace(out: &mut Vec<u8>, trace: &Value) {
    let text = |key: &str| {
        trace
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    put_str(out, &text("name"));
    put_str(
        out,
        trace
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("scatter"),
    );
    put_str(
        out,
        trace
            .pointer("/line/color")
            .or_else(|| trace.pointer("/marker/color"))
            .or_else(|| trace.get("fillcolor"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    put_str(out, &text("mode"));
    put_str(out, &text("fill"));
    put_str(out, &text("yaxis"));
    let x = trace.get("x").and_then(json_numbers);
    let y = trace.get("y").and_then(json_numbers);
    let theta_strings: Option<Vec<String>> = trace
        .get("theta")
        .and_then(Value::as_array)
        .filter(|a| a.iter().all(|v| v.is_string()))
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        });
    let theta = if theta_strings.is_some() {
        None
    } else {
        trace.get("theta").and_then(json_numbers)
    };
    let r = trace.get("r").and_then(json_numbers);
    let z_rows: Option<Vec<Vec<f64>>> = trace.get("z").and_then(|z| {
        z.as_array()
            .and_then(|rows| rows.iter().map(json_numbers).collect::<Option<Vec<_>>>())
            .or_else(|| json_numbers(z).map(|flat| vec![flat]))
    });
    let freq_xy = match (&x, &y) {
        (Some(xv), Some(yv)) => xv.len() == yv.len() && is_freq_axis(xv),
        _ => false,
    };
    let freq_z = match (&x, &z_rows) {
        (Some(xv), Some(rows)) => is_freq_axis(xv) && rows.iter().all(|row| row.len() == xv.len()),
        _ => false,
    };
    let mut mask = 0u8;
    if x.is_some() {
        mask |= 1;
    }
    if y.is_some() {
        mask |= 2;
    }
    if z_rows.is_some() {
        mask |= 4;
    }
    if theta.is_some() || theta_strings.is_some() {
        mask |= 8;
    }
    if r.is_some() {
        mask |= 16;
    }
    out.push(mask);
    if let Some(xv) = &x {
        if freq_xy || freq_z {
            let (fmin, fmax) = grid_bounds(xv);
            out.push(ARR_FREQ_DESC);
            #[expect(clippy::cast_possible_truncation, reason = "grid bounds fit f32")]
            out.extend_from_slice(&(fmin as f32).to_le_bytes());
            #[expect(clippy::cast_possible_truncation, reason = "grid bounds fit f32")]
            out.extend_from_slice(&(fmax as f32).to_le_bytes());
            out.extend_from_slice(&u32::try_from(GRID_POINTS).unwrap_or(0).to_le_bytes());
        } else {
            put_f32_vec(out, xv);
        }
    }
    if let (Some(xv), Some(yv)) = (&x, &y) {
        if freq_xy {
            let (fmin, fmax) = grid_bounds(xv);
            put_grid_i16(out, fmin, fmax, &resample_quantized(xv, yv, fmin, fmax));
        } else {
            put_f32_vec(out, yv);
        }
    }
    if let Some(rows) = &z_rows {
        let quantized: Vec<Vec<i16>> = if freq_z {
            let xv = x.as_ref().expect("freq_z implies x");
            let (fmin, fmax) = grid_bounds(xv);
            rows.iter()
                .map(|row| resample_quantized(xv, row, fmin, fmax))
                .collect()
        } else {
            rows.iter()
                .map(|row| row.iter().map(|v| quantize(*v)).collect())
                .collect()
        };
        let cols = quantized.first().map_or(0, Vec::len);
        out.push(ARR_GRID2D_I16);
        out.extend_from_slice(
            &u32::try_from(quantized.len())
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        out.extend_from_slice(&u32::try_from(cols).unwrap_or(u32::MAX).to_le_bytes());
        for row in &quantized {
            for value in row.iter().take(cols) {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    if let Some(strings) = &theta_strings {
        out.push(ARR_STRINGS);
        out.extend_from_slice(
            &u32::try_from(strings.len())
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        for text in strings {
            put_str(out, text);
        }
    } else if let Some(values) = &theta {
        put_f32_vec(out, values);
    }
    if let Some(values) = &r {
        put_f32_vec(out, values);
    }
}

/// Decodes the binary trace form back into a Plotly-shaped value.
///
/// # Errors
///
/// Fails on truncated or unknown encodings.
pub fn decode_plot(bytes: &[u8]) -> Result<Value> {
    let mut cursor = Cursor::new(bytes);
    let version = cursor.u8()?;
    if version != 1 {
        bail!("unknown chunk encoding version {version}");
    }
    let title = cursor.str()?;
    let x_title = cursor.str()?;
    let y_title = cursor.str()?;
    let x_range = read_range(&mut cursor)?;
    let y_range = read_range(&mut cursor)?;
    let y2_range = read_range(&mut cursor)?;
    let x_log = cursor.u8()? != 0;
    let polar_range = read_range(&mut cursor)?;
    let axis = |title: &str, range: Option<(f64, f64)>, log: bool| -> Value {
        let mut axis = Map::new();
        if !title.is_empty() {
            axis.insert("title".into(), serde_json::json!({ "text": title }));
        }
        if let Some((lo, hi)) = range {
            axis.insert("range".into(), serde_json::json!([lo, hi]));
        }
        if log {
            axis.insert("type".into(), Value::from("log"));
        }
        Value::Object(axis)
    };
    let mut layout = Map::new();
    if !title.is_empty() {
        layout.insert("title".into(), serde_json::json!({ "text": title }));
    }
    layout.insert("xaxis".into(), axis(&x_title, x_range, x_log));
    layout.insert("yaxis".into(), axis(&y_title, y_range, false));
    if let Some(range) = y2_range {
        layout.insert("yaxis2".into(), axis("", Some(range), false));
    }
    if let Some((lo, hi)) = polar_range {
        layout.insert(
            "polar".into(),
            serde_json::json!({ "radialaxis": { "range": [lo, hi] } }),
        );
    }
    let count = usize::from(cursor.u16()?);
    let mut traces = Vec::with_capacity(count);
    for _ in 0..count {
        traces.push(decode_trace(&mut cursor)?);
    }
    Ok(serde_json::json!({ "data": traces, "layout": layout }))
}

fn decode_trace(cursor: &mut Cursor<'_>) -> Result<Value> {
    let name = cursor.str()?;
    let kind = cursor.str()?;
    let color = cursor.str()?;
    let mode = cursor.str()?;
    let fill = cursor.str()?;
    let yaxis = cursor.str()?;
    let mask = cursor.u8()?;
    let mut trace = Map::new();
    trace.insert("name".into(), Value::from(name));
    trace.insert("type".into(), Value::from(kind));
    if !color.is_empty() {
        trace.insert("line".into(), serde_json::json!({ "color": color }));
    }
    if !mode.is_empty() {
        trace.insert("mode".into(), Value::from(mode));
    }
    if !fill.is_empty() {
        trace.insert("fill".into(), Value::from(fill));
    }
    if !yaxis.is_empty() {
        trace.insert("yaxis".into(), Value::from(yaxis));
    }
    for (bit, key) in [(1u8, "x"), (2, "y"), (4, "z"), (8, "theta"), (16, "r")] {
        if mask & bit != 0 {
            let value = read_array(cursor)?;
            if !value.is_null() {
                trace.insert(key.into(), value);
            }
        }
    }
    Ok(Value::Object(trace))
}

/// Applies the per-key fingerprint to a decoded plot in place: a
/// deterministic ±[`FINGERPRINT_AMPLITUDE_DB`] dB perturbation of
/// every numeric `y`/`z`/`r` sample, seeded by `seed_material`
/// (the caller's API key id + resource). A dataset extracted from
/// one account's app carries that account's pattern. Demo data
/// (`seed_material == "demo"`) stays pristine, matching the API.
pub fn fingerprint_value(plot: &mut Value, seed_material: &str) {
    if seed_material == "demo" || seed_material.is_empty() {
        return;
    }
    fn perturb(values: &mut [Value], seed: &[u8; 32], salt: u32) {
        for (index, value) in values.iter_mut().enumerate() {
            match value {
                Value::Number(number) => {
                    if let Some(sample) = number.as_f64() {
                        let mut hasher = Sha256::new();
                        hasher.update(seed);
                        hasher.update(salt.to_le_bytes());
                        hasher.update(u64::try_from(index).unwrap_or(0).to_le_bytes());
                        let digest = hasher.finalize();
                        let unit =
                            f64::from(u32::from_le_bytes(digest[..4].try_into().expect("4 bytes")))
                                / f64::from(u32::MAX);
                        let delta = (unit * 2.0 - 1.0) * FINGERPRINT_AMPLITUDE_DB;
                        if let Some(shifted) = serde_json::Number::from_f64(sample + delta) {
                            *number = shifted;
                        }
                    }
                }
                Value::Array(row) => perturb(row, seed, salt.wrapping_add(1)),
                _ => {}
            }
        }
    }
    let seed: [u8; 32] = Sha256::digest(seed_material.as_bytes()).into();
    if let Some(traces) = plot.get_mut("data").and_then(Value::as_array_mut) {
        for (trace_index, trace) in traces.iter_mut().enumerate() {
            for key in ["y", "z", "r"] {
                if let Some(values) = trace.get_mut(key).and_then(Value::as_array_mut) {
                    let salt = u32::try_from(trace_index).unwrap_or(0) * 16;
                    perturb(values, &seed, salt);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_key() -> PackKey {
        PackKey::from_base64("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=").expect("key")
    }

    fn cea_plot() -> Value {
        let freq: Vec<f64> = (0..512)
            .map(|i| 20.0 * (1000f64).powf(i as f64 / 511.0))
            .collect();
        let on_axis: Vec<f64> = freq
            .iter()
            .map(|f| 85.0 - 3.0 * (f / 1000.0).log10())
            .collect();
        json!({
            "data": [
                {"name": "On Axis", "type": "scatter", "x": freq, "y": on_axis,
                 "line": {"color": "#1f77b4"}},
                {"name": "Reference Angle", "type": "scatter", "x": [100.0, 1000.0], "y": [80.0, null]}
            ],
            "layout": {
                "title": {"text": "CEA2034"},
                "xaxis": {"type": "log", "title": {"text": "Frequency (Hz)"}},
                "yaxis": {"title": {"text": "SPL (dB)"}, "range": [40.0, 110.0]}
            }
        })
    }

    #[test]
    fn plot_roundtrip_is_display_resolution() {
        let decoded = decode_plot(&encode_plot(&cea_plot()).expect("encode")).expect("decode");
        let traces = decoded["data"].as_array().expect("traces");
        assert_eq!(traces.len(), 2);
        let x = traces[0]["x"].as_array().expect("x");
        let y = traces[0]["y"].as_array().expect("y");
        assert_eq!(
            x.len(),
            GRID_POINTS,
            "curves are resampled to the display grid"
        );
        assert_eq!(y.len(), GRID_POINTS);
        assert!((x[0].as_f64().unwrap() - 20.0).abs() < 0.5);
        assert!((x[GRID_POINTS - 1].as_f64().unwrap() - 20_000.0).abs() < 5.0);
        let mid = y[GRID_POINTS / 2].as_f64().unwrap();
        assert!((mid - 85.0).abs() < 0.6, "mid {mid}");
        for value in y {
            let v = value.as_f64().unwrap();
            assert!((v / SPL_STEP_DB - (v / SPL_STEP_DB).round()).abs() < 1e-9);
        }
        assert_eq!(traces[0]["line"]["color"], "#1f77b4");
        assert!(traces[1]["y"][1].is_null(), "null samples survive as gaps");
        assert_eq!(decoded["layout"]["xaxis"]["type"], "log");
    }

    #[test]
    fn contour_roundtrip_keeps_grid_shape() {
        let freq: Vec<f64> = (0..256)
            .map(|i| 20.0 * (1000f64).powf(i as f64 / 255.0))
            .collect();
        let rows: Vec<Vec<f64>> = (0..5)
            .map(|a| freq.iter().map(|_| 80.0 - a as f64).collect())
            .collect();
        let plot = json!({"data": [{"type": "contour", "x": freq,
            "y": [-20.0, -10.0, 0.0, 10.0, 20.0], "z": rows}], "layout": {}});
        let decoded = decode_plot(&encode_plot(&plot).expect("encode")).expect("decode");
        let trace = &decoded["data"][0];
        assert_eq!(trace["x"].as_array().unwrap().len(), GRID_POINTS);
        let z = trace["z"].as_array().unwrap();
        assert_eq!(z.len(), 5);
        assert_eq!(z[2].as_array().unwrap().len(), GRID_POINTS);
        assert!((z[3][10].as_f64().unwrap() - 77.0).abs() < SPL_STEP_DB);
    }

    #[test]
    fn pack_roundtrip_wrong_key_and_tamper_fail() {
        let dir = std::env::temp_dir().join(format!("spack-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("test.spack");
        let mut writer = PackWriter::new(test_key(), false);
        writer
            .add_plot("Test Speaker", "asr", "CEA2034", &cea_plot())
            .expect("add");
        let mut bytes = Vec::new();
        writer.write_to(&mut bytes).expect("write");
        std::fs::write(&path, &bytes).expect("save");
        let reader = PackReader::open(&path).expect("open");
        assert_eq!(reader.speakers(), vec!["Test Speaker"]);
        let value = reader
            .measurement(&test_key(), "Test Speaker", "asr", "CEA2034")
            .expect("decrypt");
        assert_eq!(value["data"].as_array().unwrap().len(), 2);
        let wrong =
            PackKey::from_base64("ERERERERERERERERERERERERERERERERERERERERERE=").expect("key");
        assert!(
            reader
                .measurement(&wrong, "Test Speaker", "asr", "CEA2034")
                .is_err()
        );
        assert!(
            reader
                .measurement(&test_key(), "Other", "asr", "CEA2034")
                .is_err()
        );
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x55;
        std::fs::write(&path, &tampered).expect("save tampered");
        let reader = PackReader::open(&path).expect("open tampered");
        assert!(
            reader
                .measurement(&test_key(), "Test Speaker", "asr", "CEA2034")
                .is_err()
        );
        let mut bad_index = bytes;
        bad_index[70] ^= 0x55;
        std::fs::write(&path, &bad_index).expect("save bad index");
        assert!(
            PackReader::open(&path).is_err(),
            "index hash must catch edits"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pack_bytes_contain_no_plaintext_curves() {
        let mut writer = PackWriter::new(test_key(), true);
        writer
            .add_plot("Demo Speaker", "asr", "CEA2034", &cea_plot())
            .expect("add");
        let mut bytes = Vec::new();
        writer.write_to(&mut bytes).expect("write");
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("\"data\""), "no JSON survives in a pack");
        assert!(
            !text.contains("On Axis"),
            "trace names are inside encrypted chunks"
        );
        assert!(
            text.contains("Demo Speaker"),
            "index names are public catalogue data"
        );
    }

    #[test]
    fn fingerprint_is_bounded_deterministic_and_demo_pristine() {
        let original = cea_plot();
        let mut first = original.clone();
        fingerprint_value(&mut first, "key-123|Speaker/asr/CEA2034");
        let mut second = original.clone();
        fingerprint_value(&mut second, "key-123|Speaker/asr/CEA2034");
        assert_eq!(first, second);
        let mut demo = original.clone();
        fingerprint_value(&mut demo, "demo");
        assert_eq!(demo, original);
        let before = original["data"][0]["y"][100].as_f64().unwrap();
        let after = first["data"][0]["y"][100].as_f64().unwrap();
        assert!((after - before).abs() <= FINGERPRINT_AMPLITUDE_DB + 1e-12);
        assert_ne!(before, after);
    }
}
