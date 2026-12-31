//! `spinorama-api`: low-resource Rust API server for spinorama.org.
//!
//! Serves published measurement figures and attribution metadata.
//! Run `spinorama-api serve` with `SPINORAMA_API_FILES` for the data
//! root and `SPINORAMA_API_BIND` for the listener.

// Rust guideline compliant 2026-02-21

mod bot_detect;
mod compare;
mod validate;

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

fn utc_timestamp(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn log_line(message: std::fmt::Arguments<'_>) {
    eprintln!(
        "{} spinorama-api: {message}",
        utc_timestamp(SystemTime::now())
    );
}

const SOFTWARE_VERSION: &str = "v1.0";

/// Private API data root used when `SPINORAMA_API_FILES` is unset.
///
/// Measurement graphs, trace bundles, metadata and headphone CSVs
/// live outside every nginx document root; only this binary (and the
/// image renderers pointed at the same tree) reads them.
const DEFAULT_API_FILES: &str = "/home/spin/spinorama-data/api";

const KNOWN_MEASUREMENTS: &[&str] = &[
    "CEA2034",
    "CEA2034 Normalized",
    "Group Delay",
    "On Axis",
    "Estimated In-Room Response",
    "Estimated In-Room Response Normalized",
    "Horizontal Directivity",
    "Vertical Directivity",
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

const OVERVIEW_MEASUREMENTS: &[&str] = &["spider", "eq_compare"];

const FILTER_MEASUREMENTS: &[&str] = &[
    "filters_eq",
    "filters_auto_eq",
    "filters_eq_full",
    "filters_spin_noeq",
    "filters_spin_auto",
    "filters_on_noeq",
    "filters_on_auto",
    "filters_lw_noeq",
    "filters_lw_auto",
    "filters_pir_noeq",
    "filters_pir_auto",
    "filters_on_hist_fullrange",
    "filters_on_hist_midrange",
    "filters_lw_hist_fullrange",
    "filters_lw_hist_midrange",
    "filters_pir_hist_fullrange",
    "filters_pir_hist_midrange",
];

fn is_known_speaker_graph(name: &str) -> bool {
    KNOWN_MEASUREMENTS.contains(&name)
        || OVERVIEW_MEASUREMENTS.contains(&name)
        || FILTER_MEASUREMENTS.contains(&name)
}

#[allow(clippy::too_many_arguments)]
fn resolve_speaker_measurement_file(
    store: &Store,
    speaker_name: &str,
    origin: &str,
    upper_dir: &Path,
    dir_data: &Path,
    measurement_name: &str,
    format: &str,
    app: bool,
) -> Option<PathBuf> {
    let file_name = format!("{measurement_name}.{format}");
    if OVERVIEW_MEASUREMENTS.contains(&measurement_name) {
        if !app
            && !store.picture_target_is_public(PictureTarget::Overview {
                speaker: speaker_name,
            })
        {
            return None;
        }
        return safe_path(upper_dir, &[&file_name]);
    }
    if FILTER_MEASUREMENTS.contains(&measurement_name) {
        if !app
            && !store.picture_target_is_public(PictureTarget::Filters {
                speaker: speaker_name,
                origin,
            })
        {
            return None;
        }
        return safe_path(upper_dir, &[origin, "filters", &file_name]);
    }
    safe_path(dir_data, &[&file_name])
}

/// Filtered metadata store: speaker name -> serialized JSON record.
/// Records are kept as text so the resident set stays close to the
/// on-disk size instead of a fully materialized value tree.
struct Store {
    /// Public records: measurements with `public_api = false` removed.
    records: BTreeMap<String, String>,
    /// All records (enriched, unfiltered), for the authenticated
    /// native-app routes and for per-measurement access decisions.
    all_records: BTreeMap<String, String>,
    brands: Vec<String>,
    /// Brands across all records, for the authenticated routes.
    all_brands: Vec<String>,
    names: Vec<String>,
    origins: Vec<String>,
}

impl Store {
    fn empty() -> Self {
        Self {
            records: BTreeMap::new(),
            all_records: BTreeMap::new(),
            brands: Vec::new(),
            all_brands: Vec::new(),
            names: Vec::new(),
            origins: Vec::new(),
        }
    }

    fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let parsed: Value =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        let mut all = parsed;
        if let Some(records) = all.as_object_mut() {
            for record in records.values_mut() {
                if let Some(measurements) = record
                    .get_mut("measurements")
                    .and_then(Value::as_object_mut)
                {
                    for measurement in measurements.values_mut() {
                        enrich_measurement(measurement);
                    }
                }
            }
        }
        let mut all_records = BTreeMap::new();
        let mut all_brands: Vec<String> = Vec::new();
        if let Some(obj) = all.as_object() {
            for (name, record) in obj {
                if record.get("skip").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                if let Some(brand) = record.get("brand").and_then(Value::as_str)
                    && !all_brands.iter().any(|b| b == brand)
                {
                    all_brands.push(brand.to_owned());
                }
                all_records.insert(
                    name.clone(),
                    serde_json::to_string(record).unwrap_or_default(),
                );
            }
        }
        all_brands.sort();
        let filtered = filter_api_measurements(&all);
        let mut records = BTreeMap::new();
        let mut brand_set: Vec<String> = Vec::new();
        let mut origins: Vec<String> = Vec::new();
        if let Some(obj) = filtered.as_object() {
            for (name, record) in obj {
                if let Some(brand) = record.get("brand").and_then(Value::as_str)
                    && !brand_set.iter().any(|b| b == brand)
                {
                    brand_set.push(brand.to_owned());
                }
                if let Some(measurements) = record.get("measurements").and_then(Value::as_object) {
                    for measurement in measurements.values() {
                        if let Some(origin) = measurement.get("origin").and_then(Value::as_str)
                            && !origins.iter().any(|o| o == origin)
                        {
                            origins.push(origin.to_owned());
                        }
                    }
                }
                records.insert(
                    name.clone(),
                    serde_json::to_string(record).unwrap_or_default(),
                );
            }
        }
        brand_set.sort();
        let names: Vec<String> = records.keys().cloned().collect();
        Ok(Self {
            records,
            all_records,
            brands: brand_set,
            all_brands,
            names,
            origins,
        })
    }

    /// Whole catalogue as one JSON object; `app` selects the
    /// unfiltered records (restricted measurements included).
    fn catalog(&self, app: bool) -> Response {
        let records = if app {
            &self.all_records
        } else {
            &self.records
        };
        let mut json = String::from("{");
        for (name, record) in records {
            if json.len() > 1 {
                json.push(',');
            }
            json.push_str(&serde_json::Value::String(name.clone()).to_string());
            json.push(':');
            json.push_str(record);
        }
        json.push('}');
        Response::json_text(200, json)
    }

    fn parse_record(&self, name: &str) -> Option<Value> {
        self.records
            .get(name)
            .and_then(|text| serde_json::from_str(text).ok())
    }

    fn parse_record_all(&self, name: &str) -> Option<Value> {
        self.all_records
            .get(name)
            .and_then(|text| serde_json::from_str(text).ok())
    }

    fn raw_record_for(&self, name: &str, app: bool) -> Option<&String> {
        if app {
            self.all_records.get(name)
        } else {
            self.records.get(name)
        }
    }

    fn names_for(&self, app: bool) -> Vec<String> {
        if app {
            self.all_records.keys().cloned().collect()
        } else {
            self.names.clone()
        }
    }

    fn brands_for(&self, app: bool) -> &[String] {
        if app { &self.all_brands } else { &self.brands }
    }

    /// Full record by display name or by on-disk directory name
    /// (graph requests carry the sanitised directory name).
    fn find_record_all(&self, name: &str) -> Option<Value> {
        if let Some(record) = self.parse_record_all(name) {
            return Some(record);
        }
        let key = self
            .all_records
            .keys()
            .find(|key| graph_directory_name(key) == name)?;
        self.parse_record_all(key)
    }

    fn parse_record_for(&self, name: &str, app: bool) -> Option<Value> {
        if app {
            self.parse_record_all(name)
        } else {
            self.parse_record(name)
        }
    }

    /// Whether `target` may be served by the public API without authentication.
    /// The typed enum forces every caller to identify the exact access scope
    /// (`Overview`, `Filters`, or `Measurement` with `origin`), making it
    /// structurally impossible to omit `origin` or fall back to
    /// `default_measurement` for an unlisted version key.
    fn picture_target_is_public(&self, target: PictureTarget<'_>) -> bool {
        let speaker = target.speaker();
        let Some(record) = self.find_record_all(speaker) else {
            return false;
        };
        let Some(measurements) = record.get("measurements").and_then(Value::as_object) else {
            return false;
        };
        match target {
            PictureTarget::Overview { .. } => record
                .get("default_measurement")
                .and_then(Value::as_str)
                .and_then(|default| measurements.get(default))
                .is_some_and(can_distribute_measurement),
            PictureTarget::Filters { origin, .. } => {
                // Filter graphs live under `<speaker>/<origin>/filters/` and are shared
                // across that origin's measurements. Require at least one measurement for
                // the requested origin and fail closed if any measurement for that origin
                // is restricted.
                let requested_origin = vendor_stripped(origin);
                let mut matched = false;
                for measurement in measurements.values() {
                    let meas_origin = measurement
                        .get("origin")
                        .and_then(Value::as_str)
                        .map(vendor_stripped)
                        .unwrap_or("");
                    if meas_origin == requested_origin {
                        if !can_distribute_measurement(measurement) {
                            return false;
                        }
                        matched = true;
                    }
                }
                matched
            }
            PictureTarget::Measurement {
                origin, version, ..
            } => {
                let requested_origin = vendor_stripped(origin);
                let Some(measurement) = measurements.get(base_version(version)) else {
                    return false;
                };
                let meas_origin = measurement
                    .get("origin")
                    .and_then(Value::as_str)
                    .map(vendor_stripped)
                    .unwrap_or("");
                meas_origin == requested_origin && can_distribute_measurement(measurement)
            }
        }
    }
}

/// Typed access-control target for rendered picture requests.
///
/// Forces callers to distinguish speaker overviews, origin-level filter plots,
/// and versioned measurements at parse time so unknown versions never silently
/// fall back to `default_measurement`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PictureTarget<'a> {
    Overview {
        speaker: &'a str,
    },
    Filters {
        speaker: &'a str,
        origin: &'a str,
    },
    Measurement {
        speaker: &'a str,
        origin: &'a str,
        version: &'a str,
    },
}

impl<'a> PictureTarget<'a> {
    fn speaker(self) -> &'a str {
        match self {
            Self::Overview { speaker }
            | Self::Filters { speaker, .. }
            | Self::Measurement { speaker, .. } => speaker,
        }
    }

    fn from_graph_query(query: &'a HashMap<String, String>) -> Option<Self> {
        let speaker = query.get("speaker")?.as_str();
        let origin = query.get("origin")?.as_str();
        let version = query.get("version")?.as_str();
        if query
            .get("kind")
            .is_some_and(|kind| kind == "speaker-overview")
        {
            return (vendor_stripped(origin) == "overview" && version == "overview")
                .then_some(Self::Overview { speaker });
        }
        if version == "filters" {
            Some(Self::Filters { speaker, origin })
        } else {
            Some(Self::Measurement {
                speaker,
                origin,
                version,
            })
        }
    }

    fn from_compare_side(query: &'a HashMap<String, String>, prefix: &str) -> Option<Self> {
        let speaker = query.get(&format!("{prefix}_speaker"))?.as_str();
        let origin = query.get(&format!("{prefix}_origin"))?.as_str();
        let version = query.get(&format!("{prefix}_version"))?.as_str();
        if version == "filters" {
            Some(Self::Filters { speaker, origin })
        } else {
            Some(Self::Measurement {
                speaker,
                origin,
                version,
            })
        }
    }
}

/// Strips EQ suffixes (`_eq`, `_eq_autoeq_score`, ...) from a version key.
fn base_version(version: &str) -> &str {
    match version.split_once("_eq") {
        Some((base, _)) if !base.is_empty() => base,
        _ => version,
    }
}

const DEFAULT_DATA_LICENSE: &str = "https://creativecommons.org/licenses/by-nc-sa/4.0/";

fn enrich_measurement(measurement: &mut Value) {
    let Some(fields) = measurement.as_object_mut() else {
        return;
    };
    let origin = fields
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let source = fields
        .get("review")
        .and_then(Value::as_str)
        .or_else(|| {
            fields
                .get("reviews")
                .and_then(|r| r.get(origin.to_lowercase()))
                .and_then(Value::as_str)
        })
        .map(str::to_owned);
    if let Some(source) = source {
        fields.entry("source_url").or_insert_with(|| source.into());
    }
    if !origin.is_empty() {
        let creator = if origin == "ASR" {
            "Audio Science Review"
        } else {
            &origin
        };
        fields.entry("attribution").or_insert_with(|| {
            format!("Measurement by {creator}; provided by Spinorama.org").into()
        });
    }
    if !origin.is_empty() && !fields.contains_key("license") {
        fields.insert("license".into(), DEFAULT_DATA_LICENSE.into());
    }
    if let Some(date) = fields.get("review_published").and_then(Value::as_str)
        && date.len() == 8
        && date.bytes().all(|b| b.is_ascii_digit())
    {
        let date = format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..]);
        fields.insert("created_at".into(), date.clone().into());
        fields.insert("updated_at".into(), date.into());
    }
}

fn license_header(response: &mut Response, measurement: &Value) {
    if let Some(license) = measurement.get("license").and_then(Value::as_str)
        && license.starts_with("https://")
        && license
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'<' | b'>' | b'"' | b'\\'))
    {
        response
            .extra_headers
            .push(("Link".into(), format!("<{license}>; rel=\"license\"")));
    }
}

fn measurement_response(name: &str, metadata: Value, mut payload: Value) -> Response {
    let Some(fields) = payload.as_object_mut() else {
        return Response::error("Invalid measurement data");
    };
    fields.insert("measurement".into(), name.into());
    fields.insert("metadata".into(), metadata);
    let mut response = Response::json(200, &payload);
    cache_measurement(&mut response);
    license_header(&mut response, &payload["metadata"]);
    response
}

fn cache_measurement(response: &mut Response) {
    response.extra_headers.push((
        "Cache-Control".into(),
        "public, max-age=86400, stale-while-revalidate=604800".into(),
    ));
}

fn etag_matches(request: &Request, etag: &str) -> bool {
    let Some(header) = request.headers.get("if-none-match") else {
        return false;
    };
    let clean = etag.trim_matches('"');
    header.split(',').any(|candidate| {
        let token = candidate.trim().trim_start_matches("W/");
        token == "*" || token == etag || token.trim_matches('"') == clean
    })
}

fn not_modified_response(etag: &str) -> Response {
    let mut response = Response {
        status: 304,
        content_type: String::new(),
        body: Vec::new(),
        extra_headers: vec![("ETag".into(), etag.to_owned())],
        allow_wildcard_cors: true,
    };
    cache_measurement(&mut response);
    response
}

const MAX_BATCH_MEASUREMENTS: usize = 32;

/// Whether the public API may distribute this measurement at all.
/// `public_api` comes from `meta.toml` (`public_api = false` on a
/// measurement); absent means public. Licence-restricted measurements
/// are invisible to anonymous callers — excluded from public records,
/// traces and pictures — and served only to bearer-token holders
/// (the `/v1/app` routes and authorized picture requests).
fn can_distribute_measurement(measurement: &Value) -> bool {
    measurement.get("public_api").and_then(Value::as_bool) != Some(false)
        && measurement
            .get("origin")
            .and_then(Value::as_str)
            .is_some_and(|origin| !origin.is_empty())
}

fn filter_api_measurements(metadata: &Value) -> Value {
    let mut out = Map::new();
    let Some(speakers) = metadata.as_object() else {
        return Value::Object(out);
    };
    for (name, record) in speakers {
        if record.get("skip").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(measurements) = record.get("measurements").and_then(Value::as_object) else {
            continue;
        };
        let kept: Map<String, Value> = measurements
            .iter()
            .filter(|(_, measurement)| can_distribute_measurement(measurement))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if kept.is_empty() {
            continue;
        }
        let mut public = record.clone();
        if let Some(obj) = public.as_object_mut() {
            let default_missing = obj
                .get("default_measurement")
                .and_then(Value::as_str)
                .is_none_or(|default| !kept.contains_key(default));
            obj.insert("measurements".to_owned(), Value::Object(kept));
            if default_missing {
                if let Some(first) = obj
                    .get("measurements")
                    .and_then(Value::as_object)
                    .and_then(|m| m.keys().next().cloned())
                {
                    obj.insert("default_measurement".to_owned(), Value::from(first));
                }
                for key in ["default_eq", "eqs", "nearest"] {
                    obj.remove(key);
                }
            }
        }
        out.insert(name.clone(), public);
    }
    // Similarity lists must not name products the public catalogue
    // hides; keep only neighbours that survived the filter above.
    let kept: std::collections::BTreeSet<String> = out.keys().cloned().collect();
    for record in out.values_mut() {
        if let Some(nearest) = record.get_mut("nearest").and_then(Value::as_array_mut) {
            nearest.retain(|pair| {
                pair.get(1)
                    .and_then(Value::as_str)
                    .is_some_and(|other| kept.contains(other))
            });
        }
    }
    Value::Object(out)
}

struct State {
    speakers: Store,
    headphones: Store,
    spin_files: PathBuf,
    headphone_graph_files: PathBuf,
    headphone_files: PathBuf,
    pictures_dir: PathBuf,
    origins: Vec<String>,
    /// On-the-fly comparison pictures (`/compare.webp`): disk cache,
    /// render lock, and per-minute render budget.
    compare: compare::CompareState,
    /// Bounded in-memory API scraper, fake-browser, and VPN-rotation detector.
    detector: bot_detect::Detector,
    /// SHA-256 of the native-app bearer token (`SPINORAMA_APP_TOKEN_SHA256`,
    /// hex). `None` disables the `/v1/app` routes entirely.
    app_token_sha256: Option<[u8; 32]>,
}

fn env_path(name: &str, default: impl Fn() -> PathBuf) -> PathBuf {
    std::env::var_os(name).map_or_else(default, PathBuf::from)
}

fn load_state() -> Result<State> {
    let api_files = env_path("SPINORAMA_API_FILES", || PathBuf::from(DEFAULT_API_FILES));
    let spin_files = env_path("SPINORAMA_SPINFILES", || api_files.join("speakers"));
    let metadata_path = api_files.join("assets/metadata.json");
    if !metadata_path.is_file() {
        bail!("Cannot find {}", metadata_path.display());
    }
    let speakers = Store::load(&metadata_path)?;
    let headphone_path = api_files.join("assets/headphone.json");
    let headphone_path = if headphone_path.is_file() {
        headphone_path
    } else {
        api_files.join("assets/headphone_metadata.json")
    };
    let headphones = if headphone_path.is_file() {
        Store::load(&headphone_path)?
    } else {
        log_line(format_args!(
            "cannot find {}, headphone endpoints disabled",
            headphone_path.display()
        ));
        Store::empty()
    };
    let mut origins: Vec<String> = Vec::new();
    if let Ok(origins_path) = std::env::var("SPINORAMA_ORIGINS_TOML")
        && let Ok(text) = std::fs::read_to_string(&origins_path)
        && let Ok(parsed) = text.parse::<toml::Table>()
        && let Some(table) = parsed.get("origins").and_then(toml::Value::as_table)
    {
        origins = table.keys().cloned().collect();
    }
    if origins.is_empty() {
        // Fall back to the origins collected while loading metadata.
        for store in [&speakers, &headphones] {
            for origin in &store.origins {
                if !origins.contains(origin) {
                    origins.push(origin.clone());
                }
            }
        }
    }
    let pictures_dir = env_path("SPINORAMA_PICTURES", || {
        let candidate = api_files.join("pictures");
        if candidate.is_dir() {
            return candidate;
        }
        if let Some(parent) = api_files.parent() {
            let sibling = parent.join("dist/pictures");
            if sibling.is_dir() {
                return sibling;
            }
        }
        PathBuf::from("dist/pictures")
    });
    let detector = bot_detect::Detector::new(&speakers.records);
    Ok(State {
        speakers,
        headphones,
        spin_files,
        headphone_graph_files: env_path("SPINORAMA_HEADPHONE_GRAPH_FILES", || {
            api_files.join("headphones-graphs")
        }),
        headphone_files: api_files.join("assets/headphones"),
        pictures_dir,
        origins,
        compare: compare::CompareState::with_optional_cache(compare_cache_dir_from_env()),
        detector,
        app_token_sha256: app_token_from_env()?,
    })
}

/// Reads `SPINORAMA_COMPARE_CACHE`. Setting it to an empty string or
/// `none`/`off`/`disabled` disables the unbounded on-disk cache so
/// nginx's bounded `proxy_cache` handles caching instead.
fn compare_cache_dir_from_env() -> Option<PathBuf> {
    match std::env::var_os("SPINORAMA_COMPARE_CACHE") {
        None => Some(PathBuf::from("dist/compare-cache")),
        Some(value) => {
            let text = value.to_string_lossy();
            let trimmed = text.trim();
            if trimmed.is_empty()
                || matches!(
                    trimmed.to_ascii_lowercase().as_str(),
                    "none" | "off" | "disabled"
                )
            {
                None
            } else {
                Some(PathBuf::from(value))
            }
        }
    }
}

/// Parses `SPINORAMA_APP_TOKEN_SHA256` (64 hex chars). Unset disables
/// the native-app routes; a malformed value is a startup error.
fn app_token_from_env() -> Result<Option<[u8; 32]>> {
    let Some(hex) = std::env::var_os("SPINORAMA_APP_TOKEN_SHA256") else {
        return Ok(None);
    };
    let hex = hex.to_string_lossy().into_owned();
    let hex = hex.trim();
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("SPINORAMA_APP_TOKEN_SHA256 must be 64 hex characters");
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex checked above");
    }
    Ok(Some(out))
}

/// Constant-time check of `Authorization: Bearer <token>` against the
/// configured token hash.
fn app_authorized(state: &State, request: &Request) -> bool {
    let Some(expected) = &state.app_token_sha256 else {
        return false;
    };
    let Some(presented) = request
        .headers
        .get("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
    else {
        return false;
    };
    let digest = Sha256::digest(presented.trim().as_bytes());
    digest
        .iter()
        .zip(expected.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

fn percent_decode(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        b'A'..=b'F' => Some(b - b'A' + 10),
                        _ => None,
                    }
                };
                if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push(hi * 16 + lo);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn safe_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('\0')
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains("..")
}

fn graph_directory_name(name: &str) -> String {
    name.replace(['|', ':', '<', '>', '"', '\\', '/', '?', '*'], "_")
}

/// Reads a JSON file from disk, transparently decompressing `<path>.gz`
/// when the plain `.json` file is absent.
pub(crate) fn read_json_or_gz(path: &Path) -> Option<Vec<u8>> {
    if path.is_file() {
        return std::fs::read(path).ok();
    }
    let mut gz_name = path.as_os_str().to_owned();
    gz_name.push(".gz");
    let gz_path = PathBuf::from(gz_name);
    if !gz_path.is_file() {
        return None;
    }
    let file = std::fs::File::open(gz_path).ok()?;
    let mut decoder = flate2::read::GzDecoder::new(file);
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut decoder, &mut out).ok()?;
    Some(out)
}

fn safe_path(base: &Path, parts: &[&str]) -> Option<PathBuf> {
    for part in parts {
        if !safe_segment(part) {
            return None;
        }
    }
    let mut candidate = base.to_path_buf();
    for part in parts {
        candidate.push(part);
    }
    // Parts are single segments without separators or dotdots, so the
    // join cannot escape the base.
    Some(candidate)
}

fn vendor_stripped(origin: &str) -> &str {
    origin.strip_prefix("Vendors-").unwrap_or(origin)
}

struct Request {
    method: String,
    /// Percent-decoded path segments (empty segments dropped).
    segments: Vec<String>,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct Response {
    status: u16,
    content_type: String,
    body: Vec<u8>,
    extra_headers: Vec<(String, String)>,
    allow_wildcard_cors: bool,
}

impl Response {
    fn json(status: u16, value: &Value) -> Self {
        Self {
            status,
            content_type: "application/json".to_owned(),
            body: serde_json::to_vec(value).unwrap_or_default(),
            extra_headers: Vec::new(),
            allow_wildcard_cors: true,
        }
    }

    fn json_text(status: u16, text: String) -> Self {
        Self {
            status,
            content_type: "application/json".to_owned(),
            body: text.into_bytes(),
            extra_headers: Vec::new(),
            allow_wildcard_cors: true,
        }
    }

    fn error(message: &str) -> Self {
        Self::json(200, &serde_json::json!({ "error": message }))
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

fn query_value<'a>(request: &'a Request, key: &str) -> Option<&'a str> {
    request.query.get(key).map(String::as_str)
}

fn speaker_measurements_list(
    state: &State,
    segments: &[String],
    request: &Request,
    app: bool,
) -> Response {
    let (speaker_name, speaker_version) = (&segments[2], &segments[4]);
    if !safe_segment(speaker_version) {
        return Response::error(&format!(
            "Invalid speaker_name {speaker_name} or speaker_version {speaker_version}!"
        ));
    }
    let Some(record) = state.speakers.parse_record_for(speaker_name, app) else {
        return Response::error(&format!("Speaker {speaker_name} is not in our database!"));
    };
    let Some(measurements) = record.get("measurements").and_then(Value::as_object) else {
        return Response::error("No measurements");
    };
    let base_version = speaker_version
        .strip_suffix("_eq")
        .unwrap_or(speaker_version);
    let Some(measurement) = measurements.get(base_version) else {
        let valid = measurements.keys().cloned().collect::<Vec<_>>().join(", ");
        return Response::error(&format!(
            "Version {speaker_version} is not known for speaker {speaker_name}! Valid keys are ({valid})."
        ));
    };
    let origin = vendor_stripped(
        measurement
            .get("origin")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    if !safe_segment(origin) {
        return Response::error(&format!("Invalid origin {origin}!"));
    }
    let directory = graph_directory_name(speaker_name);
    let Some(upper_dir) = safe_path(&state.spin_files, &[&directory]) else {
        return Response::error(&format!("Invalid path for speaker {speaker_name}!"));
    };
    let Some(dir_data) = safe_path(&upper_dir, &[origin, speaker_version]) else {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed measurements for origin {origin} and version {speaker_version}!"
        ));
    };
    if !upper_dir.exists() {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed measurements!"
        ));
    }
    if !dir_data.exists() {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed measurements for origin {origin} and version {speaker_version}!"
        ));
    }
    if let Some(names_csv) = query_value(request, "names") {
        let mut requested = Vec::new();
        for raw in names_csv.split(',') {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !is_known_speaker_graph(trimmed) || !safe_segment(trimmed) {
                return Response::error(&format!(
                    "Version {trimmed} is not known! Valid options are ({}).",
                    KNOWN_MEASUREMENTS.join(", ")
                ));
            }
            if !requested.contains(&trimmed) {
                requested.push(trimmed);
            }
            if requested.len() > MAX_BATCH_MEASUREMENTS {
                return Response::json(
                    400,
                    &serde_json::json!({ "error": "Too many measurements requested in batch" }),
                );
            }
        }
        let mut found = serde_json::Map::new();
        let mut missing = Vec::new();
        let mut digest = Sha256::new();
        for name in requested {
            let Some(measurement_file) = resolve_speaker_measurement_file(
                &state.speakers,
                speaker_name,
                origin,
                &upper_dir,
                &dir_data,
                name,
                "json",
                app,
            ) else {
                missing.push(Value::from(name));
                continue;
            };
            let Some(bytes) = read_json_or_gz(&measurement_file) else {
                missing.push(Value::from(name));
                continue;
            };
            let Ok(mut figure) = serde_json::from_slice::<Value>(&bytes) else {
                missing.push(Value::from(name));
                continue;
            };
            let data_version = format!("sha256:{:x}", Sha256::digest(&bytes));
            digest.update(name.as_bytes());
            digest.update(b":");
            digest.update(data_version.as_bytes());
            digest.update(b";");
            let mut response_metadata = measurement.clone();
            if let Some(fields) = response_metadata.as_object_mut() {
                fields.insert("data_version".into(), data_version.into());
            }
            if base_version != speaker_version {
                response_metadata["modifications"] = serde_json::json!(["Equalization"]);
            }
            if let Some(fields) = figure.as_object_mut() {
                fields.insert("measurement".into(), name.into());
                fields.insert("metadata".into(), response_metadata);
                found.insert(name.to_owned(), figure);
            } else {
                missing.push(Value::from(name));
            }
        }
        let etag = format!("\"sha256:{:x}\"", digest.finalize());
        if etag_matches(request, &etag) {
            return not_modified_response(&etag);
        }
        let mut response = Response::json(
            200,
            &serde_json::json!({
                "speaker": speaker_name,
                "version": speaker_version,
                "measurements": found,
                "missing": missing,
            }),
        );
        response.extra_headers.push(("ETag".into(), etag));
        cache_measurement(&mut response);
        license_header(&mut response, measurement);
        return response;
    }
    let mut stems: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir_data) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.contains('.') {
                let stem = name.split('.').next().unwrap_or("").to_owned();
                if !stems.contains(&stem) {
                    stems.push(stem);
                }
            }
        }
    }
    stems.sort();
    let mut response = Response::json(
        200,
        &Value::Array(stems.into_iter().map(Value::from).collect()),
    );
    cache_measurement(&mut response);
    license_header(&mut response, measurement);
    response
}

fn speaker_measurement_data(
    state: &State,
    segments: &[String],
    request: &Request,
    app: bool,
) -> Response {
    let (speaker_name, speaker_version) = (&segments[2], &segments[4]);
    let mut measurement_name = segments[6].clone();
    let measurement_format = query_value(request, "format")
        .or_else(|| query_value(request, "measurement_format"))
        .unwrap_or("json")
        .to_owned();
    if !safe_segment(speaker_version) || !safe_segment(&measurement_name) {
        return Response::error(&format!(
            "Invalid speaker_name {speaker_name}, speaker_version {speaker_version} or measurement_name {measurement_name}!"
        ));
    }
    let Some(record) = state.speakers.parse_record_for(speaker_name, app) else {
        return Response::error(&format!("Speaker {speaker_name} is not in our database!"));
    };
    let Some(measurements) = record.get("measurements").and_then(Value::as_object) else {
        return Response::error("No measurements");
    };
    let base_version = speaker_version
        .strip_suffix("_eq")
        .unwrap_or(speaker_version);
    let Some(measurement) = measurements.get(base_version) else {
        let valid = measurements.keys().cloned().collect::<Vec<_>>().join(", ");
        return Response::error(&format!(
            "Version {speaker_version} is not known for speaker {speaker_name}! Valid keys are ({valid})."
        ));
    };
    let origin = vendor_stripped(
        measurement
            .get("origin")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    if !safe_segment(origin) {
        return Response::error(&format!("Invalid origin {origin}!"));
    }
    let directory = graph_directory_name(speaker_name);
    let Some(upper_dir) = safe_path(&state.spin_files, &[&directory]) else {
        return Response::error(&format!("Invalid path for speaker {speaker_name}!"));
    };
    let Some(dir_data) = safe_path(&upper_dir, &[origin, speaker_version]) else {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed measurements for origin {origin} and version {speaker_version}!"
        ));
    };
    if !upper_dir.exists() {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed measurements!"
        ));
    }
    if !dir_data.exists() {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed measurements for origin {origin} and version {speaker_version}!"
        ));
    }
    if let Some(stripped) = measurement_name.strip_suffix("_unmelted") {
        measurement_name = stripped.to_owned();
    }
    if !is_known_speaker_graph(measurement_name.as_str()) {
        return Response::error(&format!(
            "Version {measurement_name} is not known! Valid options are ({}).",
            KNOWN_MEASUREMENTS.join(", ")
        ));
    }
    if measurement_format != "json" {
        return Response::error(&format!(
            "Version {measurement_format} is not known! Only valid options is None or json."
        ));
    }
    let Some(measurement_file) = resolve_speaker_measurement_file(
        &state.speakers,
        speaker_name,
        origin,
        &upper_dir,
        &dir_data,
        &measurement_name,
        &measurement_format,
        app,
    ) else {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed {measurement_name} in format {measurement_format} for origin {origin} and version {speaker_version}!"
        ));
    };
    let Some(bytes) = read_json_or_gz(&measurement_file) else {
        return Response::error(&format!(
            "Speaker {speaker_name} does not have precomputed {measurement_name} in format {measurement_format} for origin {origin} and version {speaker_version}!"
        ));
    };
    let data_version = format!("sha256:{:x}", Sha256::digest(&bytes));
    let etag = format!("\"{data_version}\"");
    if etag_matches(request, &etag) {
        return not_modified_response(&etag);
    }
    let Ok(figure) = serde_json::from_slice(&bytes) else {
        return Response::error("Invalid measurement JSON");
    };
    let mut response_metadata = measurement.clone();
    if let Some(fields) = response_metadata.as_object_mut() {
        fields.insert("data_version".into(), data_version.into());
    }
    if base_version != speaker_version {
        response_metadata["modifications"] = serde_json::json!(["Equalization"]);
    }
    let mut response = measurement_response(&measurement_name, response_metadata, figure);
    response.extra_headers.push(("ETag".into(), etag));
    response
}

fn headphone_frequency_response(
    state: &State,
    segments: &[String],
    request: &Request,
    app: bool,
) -> Response {
    let headphone_name = &segments[2];
    let Some(record) = state.headphones.parse_record_for(headphone_name, app) else {
        return Response::error(&format!(
            "Headphone {headphone_name} is not in our database!"
        ));
    };
    if !safe_segment(headphone_name) {
        return Response::error(&format!("Invalid headphone_name {headphone_name}!"));
    }
    let measurements = record
        .get("measurements")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let meas_key = query_value(request, "version")
        .map(ToOwned::to_owned)
        .or_else(|| {
            record
                .get("default_measurement")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .unwrap_or_default();
    if meas_key.is_empty() || !measurements.contains_key(&meas_key) {
        let valid: Vec<&String> = measurements.keys().collect();
        return Response::error(&format!(
            "Unknown version '{meas_key}' for {headphone_name}. Valid: {valid:?}"
        ));
    }
    if !safe_segment(&meas_key) {
        return Response::error(&format!("Invalid version {meas_key}!"));
    }
    let Some(csv_path) = safe_path(
        &state.headphone_files,
        &[headphone_name, &meas_key, "frequency_response.csv"],
    ) else {
        return Response::error(&format!("Invalid path for {headphone_name} ({meas_key})"));
    };
    if !csv_path.exists() {
        return Response::error(&format!(
            "No frequency response data for {headphone_name} ({meas_key})"
        ));
    }
    let Ok(text) = std::fs::read_to_string(&csv_path) else {
        return Response::error("fetching frequency response failed");
    };
    let measurement = &measurements[&meas_key];
    match query_value(request, "format") {
        None | Some("json") => {
            return measurement_response(
                "Frequency Response",
                measurement.clone(),
                serde_json::json!({ "format": "csv", "data": text }),
            );
        }
        Some("csv") => {}
        Some(_) => {
            return Response::json(
                400,
                &serde_json::json!({ "detail": "Unknown frequency response format" }),
            );
        }
    }
    let mut response = Response {
        status: 200,
        content_type: "text/csv; charset=utf-8".to_owned(),
        body: text.into_bytes(),
        extra_headers: Vec::new(),
        allow_wildcard_cors: true,
    };
    cache_measurement(&mut response);
    license_header(&mut response, measurement);
    response
}

fn headphone_measurement_data(
    state: &State,
    name: &str,
    version: &str,
    graph: &str,
    request: &Request,
    app: bool,
) -> Response {
    if request.method != "GET" {
        return Response::json(405, &serde_json::json!({ "detail": "Method Not Allowed" }));
    }
    let graph_version = match query_value(request, "eq") {
        None => version.to_owned(),
        Some(eq @ ("autoeq_flat" | "autoeq_score")) => format!("{version}_eq_{eq}"),
        Some(_) => {
            return Response::json(
                400,
                &serde_json::json!({ "detail": "Unknown headphone EQ variant" }),
            );
        }
    };
    if !safe_segment(version) || !compare::HEADPHONE_MEASUREMENTS.contains(&graph) {
        return Response::json(
            400,
            &serde_json::json!({ "detail": "Unknown headphone graph" }),
        );
    }
    let not_found = || {
        Response::json(
            404,
            &serde_json::json!({ "detail": "Headphone measurement unavailable" }),
        )
    };
    let Some(record) = state.headphones.parse_record_for(name, app) else {
        return not_found();
    };
    let Some(measurement) = record
        .get("measurements")
        .and_then(|measurements| measurements.get(version))
    else {
        return not_found();
    };
    let Some(origin) = measurement.get("origin").and_then(Value::as_str) else {
        return not_found();
    };
    let filename = format!("{graph}.json");
    let directory = graph_directory_name(name);
    let Some(figure) = safe_path(
        &state.headphone_graph_files,
        &[&directory, origin, &graph_version, &filename],
    )
    .and_then(|path| std::fs::read(path).ok())
    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    .or_else(|| {
        let path = safe_path(
            &state.headphone_graph_files,
            &[&directory, origin, &graph_version, "traces", &filename],
        )?;
        compare::headphone_figure(&path).ok()
    }) else {
        return not_found();
    };
    let mut metadata = measurement.clone();
    if let Some(eq) = query_value(request, "eq") {
        metadata["modifications"] = serde_json::json!([eq]);
    }
    measurement_response(graph, metadata, figure)
}

/// Whether every measurement a picture request draws from is public.
/// Restricted (`public_api = false`) measurements are served only to
/// requests presenting the app bearer token.
fn graph_request_is_public(
    state: &State,
    query: &std::collections::HashMap<String, String>,
) -> bool {
    let Some(target) = PictureTarget::from_graph_query(query) else {
        return false;
    };
    let store = if query.get("kind").is_some_and(|kind| kind == "headphone") {
        &state.headphones
    } else {
        &state.speakers
    };
    store.picture_target_is_public(target)
}

fn compare_request_is_public(
    state: &State,
    query: &std::collections::HashMap<String, String>,
) -> bool {
    ["a", "b"].iter().all(|prefix| {
        PictureTarget::from_compare_side(query, prefix)
            .is_some_and(|target| state.speakers.picture_target_is_public(target))
    })
}

fn serve_picture(pictures_dir: &Path, filename: &str) -> Response {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains('\0')
        || filename == "."
        || filename == ".."
        || filename.contains("..")
    {
        return Response::json(
            400,
            &serde_json::json!({ "detail": "Invalid picture name" }),
        );
    }
    let content_type_for = |name: &str| -> Option<&'static str> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".webp") {
            Some("image/webp")
        } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            Some("image/jpeg")
        } else if lower.ends_with(".png") {
            Some("image/png")
        } else {
            None
        }
    };
    let Some(primary_type) = content_type_for(filename) else {
        return Response::json(404, &serde_json::json!({ "detail": "Not Found" }));
    };
    let mut candidates = vec![(pictures_dir.join(filename), primary_type)];
    if let Some(stem) = filename.strip_suffix(".webp") {
        candidates.push((pictures_dir.join(format!("{stem}.jpg")), "image/jpeg"));
        candidates.push((pictures_dir.join(format!("{stem}.png")), "image/png"));
    }
    for (path, content_type) in candidates {
        if let Ok(bytes) = std::fs::read(&path) {
            return Response {
                status: 200,
                content_type: content_type.to_owned(),
                body: bytes,
                extra_headers: vec![(
                    "Cache-Control".to_owned(),
                    "public, max-age=86400".to_owned(),
                )],
                allow_wildcard_cors: true,
            };
        }
    }
    Response::json(404, &serde_json::json!({ "detail": "Not Found" }))
}

fn route(state: &State, request: &Request) -> Response {
    // Native-app routes (`/v1/app/...`) mirror `/v1/...` over the
    // unfiltered records, including `public_api = false` measurements.
    // They exist only when a token is configured and require it.
    let app =
        request.segments.len() >= 2 && request.segments[0] == "v1" && request.segments[1] == "app";
    if app {
        if state.app_token_sha256.is_none() {
            return Response::json(404, &serde_json::json!({ "detail": "Not Found" }));
        }
        if !app_authorized(state, request) {
            let mut response =
                Response::json(401, &serde_json::json!({ "detail": "Unauthorized" }));
            response
                .extra_headers
                .push(("WWW-Authenticate".into(), "Bearer".into()));
            return response;
        }
    }
    let effective: Vec<String> = if app {
        std::iter::once("v1".to_owned())
            .chain(request.segments[2..].iter().cloned())
            .collect()
    } else {
        request.segments.clone()
    };
    let segments: Vec<&str> = effective.iter().map(String::as_str).collect();
    // Public documentation, as with FastAPI.
    match segments.as_slice() {
        ["docs"] => return docs_response("swagger"),
        ["redoc"] => return docs_response("redoc"),
        ["openapi.json"] => {
            return Response::json_text(200, openapi_spec());
        }
        _ => {}
    }
    // Public comparison picture, rendered from the pristine bundles
    // and encoded as lossless WebP. Query:
    // `measurement`, `a_speaker/a_origin/a_version`,
    // `b_speaker/b_origin/b_version`, `w` (900 or 1400). The website
    // requests `/compare-render/compare.webp` (nginx snippet location),
    // the API's public route is `/compare.webp`; accept both so the
    // www host can proxy the original URI straight to this socket,
    // replacing the Python compare service on port 8765.
    // Single-speaker dynamic graph picture with display options
    // (`trend`, `zones`, `annotations`, `grid`, `legend`, `smooth`, `splrange`):
    // `/graph-render/graph.webp?measurement&speaker&origin&version&w`.
    let is_graph = segments.as_slice() == ["graph.webp"]
        || segments.as_slice() == ["graph-render", "graph.webp"];
    let is_pair = segments.as_slice() == ["compare-render", "paired-v1.zip"];
    if segments.as_slice() == ["compare.webp"]
        || segments.as_slice() == ["compare-render", "compare.webp"]
        || is_pair
        || is_graph
    {
        // Restricted measurements do not exist for anonymous callers:
        // refuse the picture before any cache lookup or render. A
        // valid app bearer token unlocks the normal colour render.
        let public = if is_graph {
            graph_request_is_public(state, &request.query)
        } else {
            compare_request_is_public(state, &request.query)
        };
        if !public && !app_authorized(state, request) {
            let mut response = Response::json(404, &serde_json::json!({ "detail": "Not Found" }));
            response
                .extra_headers
                .push(("Cache-Control".to_owned(), "no-store".to_owned()));
            return response;
        }
        let result = if is_graph {
            let root = if request
                .query
                .get("kind")
                .is_some_and(|kind| kind == "headphone")
            {
                &state.headphone_graph_files
            } else {
                &state.spin_files
            };
            compare::serve_graph(root, &state.compare, &request.query)
        } else {
            let layout = if is_pair {
                compare::ComparisonLayout::Paired
            } else {
                compare::ComparisonLayout::Overlay
            };
            compare::serve(&state.spin_files, &state.compare, &request.query, layout)
        };
        return match result {
            Ok(picture) => Response {
                status: 200,
                content_type: if is_pair {
                    "application/zip"
                } else {
                    "image/webp"
                }
                .to_owned(),
                body: picture.body,
                extra_headers: vec![
                    (
                        "Cache-Control".to_owned(),
                        if !public {
                            "private, no-store"
                        } else if is_pair {
                            "public, max-age=86400"
                        } else {
                            "public, max-age=31536000, immutable"
                        }
                        .to_owned(),
                    ),
                    (
                        "X-Compare-Cache".to_owned(),
                        if picture.cache_hit { "hit" } else { "miss" }.to_owned(),
                    ),
                ],
                allow_wildcard_cors: public,
            },
            Err(failure) => {
                let mut response = Response {
                    status: failure.status,
                    content_type: "text/plain; charset=utf-8".to_owned(),
                    body: format!("{}\n", failure.message).into_bytes(),
                    extra_headers: Vec::new(),
                    allow_wildcard_cors: public,
                };
                if let Some(retry) = failure.retry_after {
                    response
                        .extra_headers
                        .push(("Retry-After".to_owned(), retry.to_string()));
                }
                response
            }
        };
    }
    if segments.as_slice() == ["v1", "session"] {
        return match request.method.as_str() {
            "GET" => {
                let challenge = state.detector.issue_challenge(&request.headers);
                let mut response = Response::json(200, &challenge);
                response
                    .extra_headers
                    .push(("Cache-Control".to_owned(), "private, no-store".to_owned()));
                response
            }
            "POST" => match state
                .detector
                .redeem_challenge(&request.headers, &request.body)
            {
                Ok((_, set_cookie, payload)) => {
                    let mut response = Response::json(200, &payload);
                    response.allow_wildcard_cors = false;
                    response
                        .extra_headers
                        .push(("Cache-Control".to_owned(), "private, no-store".to_owned()));
                    response
                        .extra_headers
                        .push(("Set-Cookie".to_owned(), set_cookie));
                    response
                }
                Err(message) => {
                    let mut response =
                        Response::json(400, &serde_json::json!({ "detail": message }));
                    response
                        .extra_headers
                        .push(("Cache-Control".to_owned(), "private, no-store".to_owned()));
                    response
                }
            },
            _ => Response::json(405, &serde_json::json!({ "detail": "Method Not Allowed" })),
        };
    }
    if request.method != "GET" && segments.as_slice() != ["v1", "validate"] {
        return Response::json(405, &serde_json::json!({ "detail": "Method Not Allowed" }));
    }
    match segments.as_slice() {
        ["pictures", filename] => serve_picture(&state.pictures_dir, filename),
        ["v1", "catalog", "speakers"] => state.speakers.catalog(app),
        ["v1", "catalog", "headphones"] => state.headphones.catalog(app),
        ["v1", "brands"] => Response::json(200, &serde_json::json!(state.speakers.brands_for(app))),
        ["v1", "speakers"] => {
            let mut names = state.speakers.names_for(app);
            if !app
                && state.detector.catalog.inject_canary
                && !names.contains(&state.detector.catalog.canary_speaker)
            {
                names.push(state.detector.catalog.canary_speaker.clone());
                names.sort();
            }
            Response::json(200, &serde_json::json!(names))
        }
        ["v1", "speaker", name, "metadata"] => match state.speakers.raw_record_for(name, app) {
            Some(raw) => Response::json_text(200, raw.clone()),
            None => Response::error("Speaker not found"),
        },
        ["v1", "speaker", name, "versions"] => {
            let Some(record) = state.speakers.parse_record_for(name, app) else {
                return Response::error(&format!("Speaker {name} is not in our database!"));
            };
            let versions: Vec<Value> = record
                .get("measurements")
                .and_then(Value::as_object)
                .map(|m| m.keys().cloned().map(Value::from).collect())
                .unwrap_or_default();
            Response::json(200, &Value::Array(versions))
        }
        ["v1", "speaker", _, "version", _, "measurements"] => {
            speaker_measurements_list(state, &effective, request, app)
        }
        ["v1", "speaker", _, "version", _, "measurements", _] => {
            speaker_measurement_data(state, &effective, request, app)
        }
        ["v1", "headphones"] => {
            let brand = query_value(request, "brand").map(str::to_lowercase);
            let shape = query_value(request, "shape").map(str::to_lowercase);
            let recommendation = query_value(request, "recommendation").map(str::to_lowercase);
            let mut names = Vec::new();
            for name in state.headphones.names_for(app) {
                let Some(record) = state.headphones.parse_record_for(&name, app) else {
                    continue;
                };
                if let Some(want) = &brand
                    && record
                        .get("brand")
                        .and_then(Value::as_str)
                        .is_none_or(|b| b.to_lowercase() != *want)
                {
                    continue;
                }
                if let Some(want) = &shape
                    && record
                        .get("shape")
                        .and_then(Value::as_str)
                        .is_none_or(|s| s.to_lowercase() != *want)
                {
                    continue;
                }
                if let Some(want) = &recommendation {
                    let matches = record
                        .get("measurements")
                        .and_then(Value::as_object)
                        .is_some_and(|measurements| {
                            measurements.values().any(|m| {
                                m.get("recommendation")
                                    .and_then(Value::as_str)
                                    .is_some_and(|r| r.to_lowercase() == *want)
                            })
                        });
                    if !matches {
                        continue;
                    }
                }
                names.push(Value::from(name.clone()));
            }
            Response::json(200, &Value::Array(names))
        }
        ["v1", "headphone", "brands"] => Response::json(
            200,
            &Value::Array(
                state
                    .headphones
                    .brands_for(app)
                    .iter()
                    .cloned()
                    .map(Value::from)
                    .collect(),
            ),
        ),
        ["v1", "headphone", "shapes"] => {
            let mut shapes: Vec<String> = Vec::new();
            for name in state.headphones.names_for(app) {
                if let Some(shape) = state.headphones.parse_record_for(&name, app).and_then(|r| {
                    r.get("shape")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                }) && !shapes.contains(&shape)
                {
                    shapes.push(shape);
                }
            }
            shapes.sort();
            Response::json(
                200,
                &Value::Array(shapes.into_iter().map(Value::from).collect()),
            )
        }
        ["v1", "headphone", name, "metadata"] => match state.headphones.raw_record_for(name, app) {
            Some(raw) => Response::json_text(200, raw.clone()),
            None => Response::error("Headphone not found"),
        },
        ["v1", "headphone", name, "versions"] => {
            let Some(record) = state.headphones.parse_record_for(name, app) else {
                return Response::error(&format!("Headphone {name} is not in our database!"));
            };
            let versions: Vec<Value> = record
                .get("measurements")
                .and_then(Value::as_object)
                .map(|m| m.keys().cloned().map(Value::from).collect())
                .unwrap_or_default();
            Response::json(200, &Value::Array(versions))
        }
        ["v1", "headphone", _, "frequency_response"] => {
            headphone_frequency_response(state, &effective, request, app)
        }
        [
            "v1",
            "headphone",
            name,
            "version",
            version,
            "measurements",
            graph,
        ] => headphone_measurement_data(state, name, version, graph, request, app),
        ["v1", "validate"] => {
            if request.method != "POST" {
                return Response::json(405, &serde_json::json!({ "detail": "Method Not Allowed" }));
            }
            let parsed: std::result::Result<Value, _> = serde_json::from_slice(&request.body);
            match parsed {
                Ok(data) => {
                    let brand = data
                        .get("brand")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown");
                    let model = data
                        .get("model")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown");
                    let speaker_name = format!("{brand} {model}");
                    let (valid, messages) =
                        validate::validate_speaker_data(&speaker_name, &data, &state.origins);
                    Response::json(
                        200,
                        &serde_json::json!({
                            "valid": valid,
                            "messages": messages,
                            "speaker_name": speaker_name,
                        }),
                    )
                }
                Err(_) => Response::json(
                    200,
                    &serde_json::json!({
                        "valid": false,
                        "messages": ["ERROR: Invalid JSON format"],
                        "speaker_name": "Unknown",
                    }),
                ),
            }
        }
        _ => Response::json(404, &serde_json::json!({ "detail": "Not Found" })),
    }
}

fn docs_response(kind: &str) -> Response {
    let html = if kind == "redoc" {
        "<!DOCTYPE html><html><head><title>Spinorama API</title></head><body>\
         <redoc spec-url=\"/openapi.json\"></redoc>\
         <script src=\"https://cdn.jsdelivr.net/npm/redoc@2/bundles/redoc.standalone.js\"></script>\
         </body></html>"
    } else {
        "<!DOCTYPE html><html><head><title>Spinorama API</title>\
         <link rel=\"stylesheet\" href=\"https://cdn.jsdelivr.net/npm/swagger-ui-dist@5/swagger-ui.css\">\
         </head><body><div id=\"ui\"></div>\
         <script src=\"https://cdn.jsdelivr.net/npm/swagger-ui-dist@5/swagger-ui-bundle.js\"></script>\
         <script>window.onload=()=>{SwaggerUIBundle({url:'/openapi.json',dom_id:'#ui',persistAuthorization:false})};</script>\
         </body></html>"
    };
    Response {
        status: 200,
        content_type: "text/html; charset=utf-8".to_owned(),
        body: html.as_bytes().to_vec(),
        extra_headers: Vec::new(),
        allow_wildcard_cors: true,
    }
}

fn openapi_spec() -> String {
    let description = "The API serves published measurements without an account. \
        Licence-restricted measurements (`public_api = false` in the source metadata, \
        which currently covers Erin's Audio Corner data) are invisible to anonymous \
        callers: they appear in no catalogue, listing, trace download or graph \
        picture. Holders of the app bearer token can reach them through the \
        `/v1/app` routes and authorized picture requests.\n\n\
        ## Measurement data and licensing\n\n\
        Measurement-specific terms take precedence. ASR measurements are marked CC BY-NC-SA 4.0; \
        other measurements may have different or unknown terms. Commercial use is not permitted \
        under CC BY-NC-SA 4.0. Speaker and headphone figure responses include the graph name in \
        `measurement` and the measurement record in `metadata`, alongside the figure `data` and \
        `layout` fields. The headphone frequency-response export supports `?format=json` to return \
        the same metadata envelope with the CSV text in `data`. Responses include an HTTP Link \
        header with `rel=license` when the license URL is known. Metadata includes attribution, \
        source_url, license, and review publication dates when known. `data_version` is a SHA-256 \
        digest of the stored speaker figure. `/v1` identifies the API version.";
    let operation = |tag: &str, summary: &str| {
        serde_json::json!({
            "tags": [tag],
            "summary": summary,
            "responses": { "200": { "description": "OK" } }
        })
    };
    let spec = serde_json::json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Spinorama API",
            "description": description,
            "version": SOFTWARE_VERSION,
            "license": {
                "name": "Measurement data: CC BY-NC-SA 4.0 where indicated; source-specific terms apply",
                "url": "https://creativecommons.org/licenses/by-nc-sa/4.0/"
            }
        },
        "tags": [
            { "name": "speaker", "description": "Speaker measurements and metadata" },
            { "name": "headphone", "description": "Headphone measurements and metadata" },
            { "name": "validation", "description": "Data validation endpoints" },
            { "name": "rendering", "description": "On-the-fly graph and comparison image endpoints" }
        ],
        "paths": {
            "/v1/brands": { "get": operation("speaker", "List brands") },
            "/v1/speakers": { "get": operation("speaker", "List speakers") },
            "/v1/catalog/speakers": { "get": operation("speaker", "Public speaker metadata indexed by speaker name") },
            "/v1/speaker/{speaker_name}/metadata": { "get": operation("speaker", "Speaker metadata") },
            "/v1/speaker/{speaker_name}/versions": { "get": operation("speaker", "Speaker versions") },
            "/v1/speaker/{speaker_name}/version/{speaker_version}/measurements": { "get": operation("speaker", "Measurement names, or pass ?names=CEA2034,On%20Axis (max 32) to fetch multiple measurement figures in one request") },
            "/v1/speaker/{speaker_name}/version/{speaker_version}/measurements/{measurement_name}": { "get": operation("speaker", "Measurement data") },

            "/v1/headphones": { "get": operation("headphone", "List headphones") },
            "/v1/catalog/headphones": { "get": operation("headphone", "Public headphone metadata indexed by headphone name") },
            "/v1/headphone/brands": { "get": operation("headphone", "Headphone brands") },
            "/v1/headphone/shapes": { "get": operation("headphone", "Headphone shapes") },
            "/v1/headphone/{headphone_name}/metadata": { "get": operation("headphone", "Headphone metadata") },
            "/v1/headphone/{headphone_name}/versions": { "get": operation("headphone", "Headphone versions") },
            "/v1/headphone/{headphone_name}/frequency_response": { "get": operation("headphone", "Headphone frequency response with metadata and CSV text. Use format=csv for CSV.") },
            "/v1/headphone/{headphone_name}/version/{version}/measurements/{graph}": { "get": operation("headphone", "Headphone figure including target and EQ curves (JSON). Optional eq query parameter: autoeq_flat or autoeq_score.") },

            "/v1/validate": { "post": operation("validation", "Validate speaker metadata") },
            "/graph.webp": { "get": { "tags": ["rendering"], "summary": "Single-speaker graph picture rendered on the fly with display options; query: measurement, speaker/origin/version, w (900|1400), trend, zones, annotations, grid, legend (0/1), smooth (octaves 0..1), splrange (dB). Cached by content hash.", "responses": { "200": { "description": "image/webp" }, "400": { "description": "Invalid parameters" }, "404": { "description": "Graph data not available" }, "503": { "description": "Render budget exhausted (Retry-After)" } } } },
            "/compare.webp": { "get": { "tags": ["rendering"], "summary": "Two-speaker overlay picture (one colour per speaker, A solid / B dashed, one marker shape per measurement), rendered from private bundles and cached by content hash; query: measurement, a_speaker/a_origin/a_version, b_speaker/b_origin/b_version, w (900|1400).", "responses": { "200": { "description": "image/webp" }, "400": { "description": "Invalid parameters" }, "404": { "description": "Comparison data not available" }, "503": { "description": "Render budget exhausted (Retry-After)" } } } },
            "/compare-render/paired-v1.zip": { "get": { "tags": ["rendering"], "summary": "Two lossless WebP images with source captions with shared axes and identical dimensions. Takes the overlay query parameters.", "responses": { "200": { "description": "ZIP containing a.webp and b.webp in comparison order" }, "400": { "description": "Invalid parameters" }, "404": { "description": "Comparison data not available" }, "503": { "description": "Render budget exhausted (Retry-After)" } } } }
        }
    });
    serde_json::to_string(&spec).unwrap_or_default()
}

// Bounds cover a validation document and normal proxy headers on the small VPS.
const MAX_HEADERS: usize = 32 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 32;
const REQUEST_DEADLINE: Duration = Duration::from_secs(5);

fn header_line(reader: &mut BufReader<impl Read>, remaining: &mut usize) -> Result<String> {
    let mut line = String::new();
    reader.take((*remaining + 1) as u64).read_line(&mut line)?;
    if line.len() > *remaining {
        bail!("request headers too large");
    }
    *remaining -= line.len();
    Ok(line)
}

fn read_request(reader: &mut BufReader<impl Read>) -> Result<Option<Request>> {
    let mut remaining = MAX_HEADERS;
    let request_line = header_line(reader, &mut remaining)?;
    if request_line.is_empty() {
        return Ok(None);
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let target = parts.next().unwrap_or("/").to_owned();
    if method.is_empty() {
        return Ok(None);
    }
    let mut headers = HashMap::new();
    loop {
        let line = header_line(reader, &mut remaining)?;
        if line == "\r\n" || line == "\n" {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            bail!("incomplete or malformed headers");
        };
        if headers
            .insert(name.trim().to_lowercase(), value.trim().to_owned())
            .is_some()
        {
            bail!("duplicate header");
        }
    }
    if headers.contains_key("transfer-encoding") {
        bail!("transfer encoding is not supported");
    }
    let content_length: usize = headers
        .get("content-length")
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(0);
    if content_length > MAX_BODY {
        bail!("request body too large");
    }
    let mut body = vec![0u8; content_length];
    if !body.is_empty() {
        reader.read_exact(&mut body)?;
    }
    let (path, query_string) = match target.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (target, String::new()),
    };
    let segments: Vec<String> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| percent_decode(segment, false))
        .collect();
    let mut query = HashMap::new();
    for pair in query_string.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        query.insert(percent_decode(key, true), percent_decode(value, true));
    }
    Ok(Some(Request {
        method,
        segments,
        query,
        headers,
        body,
    }))
}

fn write_response(writer: &mut impl Write, response: &Response) -> Result<()> {
    let mut head = if response.status == 304 {
        format!(
            "HTTP/1.1 {} {}\r\nConnection: close\r\n",
            response.status,
            reason(response.status)
        )
    } else {
        format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            response.status,
            reason(response.status),
            response.content_type,
            response.body.len()
        )
    };
    if response.allow_wildcard_cors {
        head.push_str(
            "Access-Control-Allow-Origin: *\r\nAccess-Control-Expose-Headers: Link, ETag\r\n",
        );
    }
    if !response
        .extra_headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("Cache-Control"))
    {
        head.push_str("Cache-Control: no-store\r\n");
    }
    for (name, value) in &response.extra_headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    writer.write_all(head.as_bytes())?;
    writer.write_all(&response.body)?;
    writer.flush()?;
    Ok(())
}

fn handle_stream<S: Read + Write + TryCloneStream>(state: &State, stream: S) {
    let started = Instant::now();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let local_id = format!("{:08x}{:024x}", std::process::id(), timestamp.as_nanos());
    let mut writer = match stream.try_clone_stream() {
        Ok(clone) => std::io::BufWriter::new(clone),
        Err(_) => return,
    };
    let _ = stream.set_write_timeout(Some(REQUEST_DEADLINE));
    let mut reader = BufReader::new(DeadlineReader {
        stream,
        deadline: Instant::now() + REQUEST_DEADLINE,
    });
    match read_request(&mut reader) {
        Ok(Some(request)) => {
            let request_id = request
                .headers
                .get("x-request-id")
                .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                .cloned()
                .unwrap_or(local_id);
            let authorized = app_authorized(state, &request);
            let bot_decision = state.detector.evaluate(
                &request.segments,
                &request.query,
                &request.headers,
                authorized,
            );
            if let Some(reasons) = &bot_decision.alert_reasons {
                eprintln!(
                    "{}",
                    serde_json::json!({
                        "event": "http.scraper.detected",
                        "timestamp_unix_ms": timestamp.as_millis(),
                        "timestamp_utc": utc_timestamp(UNIX_EPOCH + timestamp),
                        "request_id": request_id,
                        "cohort": bot_decision.cohort_tag,
                        "verdict": bot_decision.verdict,
                        "bot_score": bot_decision.score,
                        "blocked": bot_decision.block,
                        "unique_speakers": bot_decision.unique_speakers,
                        "distinct_subnets": bot_decision.distinct_subnets,
                        "reasons": reasons,
                        "resource": request.segments.join("/").chars().take(512).collect::<String>(),
                    })
                );
            }
            let mut response = if bot_decision.block {
                let mut throttled = Response::json(
                    429,
                    &serde_json::json!({
                        "detail": "Bulk automated scraping detected. For bulk or commercial access, see LICENSE-DATA or contact pierre@spinorama.org."
                    }),
                );
                throttled
                    .extra_headers
                    .push(("Cache-Control".to_owned(), "no-store".to_owned()));
                throttled.extra_headers.push((
                    "Retry-After".to_owned(),
                    bot_decision.retry_after_secs.to_string(),
                ));
                throttled
            } else {
                route(state, &request)
            };
            // Authenticated app payloads must never land in shared caches
            // or advertise wildcard CORS.
            if request.segments.len() >= 2
                && request.segments[0] == "v1"
                && request.segments[1] == "app"
            {
                response.allow_wildcard_cors = false;
                response
                    .extra_headers
                    .retain(|(name, _)| !name.eq_ignore_ascii_case("Cache-Control"));
                response
                    .extra_headers
                    .push(("Cache-Control".to_owned(), "private, no-store".to_owned()));
            }
            response
                .extra_headers
                .push(("X-Request-ID".to_owned(), request_id.clone()));
            response
                .extra_headers
                .push(("X-Spin-Cohort".to_owned(), bot_decision.cohort_tag.clone()));
            let written = write_response(&mut writer, &response).is_ok();
            let cache = response
                .extra_headers
                .iter()
                .find(|(name, _)| name == "X-Compare-Cache")
                .map(|(_, value)| value.as_str());
            let render_outcome = if cache.is_some() {
                cache
            } else if response.status == 503 {
                match response.body.as_slice() {
                    b"renderer busy\n" => Some("busy"),
                    b"render budget exhausted\n" => Some("budget_exhausted"),
                    _ => None,
                }
            } else {
                None
            };
            eprintln!(
                "{}",
                serde_json::json!({
                    "event": "http.request.completed", "timestamp_unix_ms": timestamp.as_millis(),
                    "timestamp_utc": utc_timestamp(UNIX_EPOCH + timestamp),
                    "request_id": request_id, "method": request.method,
                    "resource": request.segments.join("/").chars().take(512).collect::<String>(),
                    "status": response.status, "duration_ms": started.elapsed().as_millis(),
                    "render_outcome": render_outcome, "response_written": written,
                    "cohort": bot_decision.cohort_tag, "bot_score": bot_decision.score,
                })
            );
        }
        Ok(None) => {}
        Err(error) => {
            let _ = error;
            eprintln!(
                "{}",
                serde_json::json!({
                    "event": "http.request.rejected", "status": 400,
                    "timestamp_unix_ms": timestamp.as_millis(), "timestamp_utc": utc_timestamp(UNIX_EPOCH + timestamp), "request_id": local_id,
                    "duration_ms": started.elapsed().as_millis(), "resource": null,
                    "render_outcome": null,
                })
            );
            let _ = write_response(
                &mut writer,
                &Response::json(400, &serde_json::json!({ "detail": "Bad Request" })),
            );
        }
    }
}

struct DeadlineReader<S> {
    stream: S,
    deadline: Instant,
}

impl<S: Read + TryCloneStream> Read for DeadlineReader<S> {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, "request deadline"))?;
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(bytes)
    }
}

struct Connection(Arc<AtomicUsize>);

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn spawn_connection<S: Read + Write + TryCloneStream + Send + 'static>(
    state: &Arc<State>,
    active: &Arc<AtomicUsize>,
    stream: S,
) {
    if active
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
            (count < MAX_CONNECTIONS).then_some(count + 1)
        })
        .is_err()
    {
        return; // Closing here avoids spawning a worker for an over-budget connection.
    }
    let permit = Connection(Arc::clone(active));
    let state = Arc::clone(state);
    let _ = std::thread::Builder::new().spawn(move || {
        let _permit = permit;
        handle_stream(&state, stream);
    });
}

/// Helper so `handle_stream` can split a stream into reader/writer.
trait TryCloneStream: Sized {
    fn try_clone_stream(&self) -> std::io::Result<Self>;
    fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()>;
    fn set_write_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()>;
}

impl TryCloneStream for std::net::TcpStream {
    fn try_clone_stream(&self) -> std::io::Result<Self> {
        self.try_clone()
    }
    fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        Self::set_read_timeout(self, timeout)
    }
    fn set_write_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        Self::set_write_timeout(self, timeout)
    }
}

#[cfg(unix)]
impl TryCloneStream for std::os::unix::net::UnixStream {
    fn try_clone_stream(&self) -> std::io::Result<Self> {
        self.try_clone()
    }
    fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        Self::set_read_timeout(self, timeout)
    }
    fn set_write_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        Self::set_write_timeout(self, timeout)
    }
}

fn serve(state: Arc<State>) -> Result<()> {
    let active = Arc::new(AtomicUsize::new(0));
    let bind =
        std::env::var("SPINORAMA_API_BIND").unwrap_or_else(|_| "tcp:127.0.0.1:8000".to_owned());
    if let Some(socket_path) = bind.strip_prefix("unix:") {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = Path::new(socket_path);
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            let listener = std::os::unix::net::UnixListener::bind(path)
                .with_context(|| format!("binding unix:{}", path.display()))?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o660))?;
            log_line(format_args!("listening on unix:{}", path.display()));
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        spawn_connection(&state, &active, stream);
                    }
                    Err(error) => log_line(format_args!("accept failed: {error}")),
                }
            }
            return Ok(());
        }
        #[cfg(not(unix))]
        bail!("unix sockets are not supported on this platform");
    }
    let address = bind.strip_prefix("tcp:").unwrap_or(&bind);
    let listener = TcpListener::bind(address).with_context(|| format!("binding tcp:{address}"))?;
    if !listener.local_addr()?.ip().is_loopback() {
        bail!("TCP backend must use a loopback address");
    }
    log_line(format_args!("listening on tcp:{address}"));
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                spawn_connection(&state, &active, stream);
            }
            Err(error) => log_line(format_args!("accept failed: {error}")),
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("graph-variants") {
        let run = || -> Result<()> {
            let speaker = args.get(1).context("usage: spinorama-api graph-variants SPEAKER [--version VERSION] [--graph NAME] [--output DIR] [--spin-files DIR]")?;
            let mut output = PathBuf::from("output/graph-variants");
            let mut spin_files = PathBuf::from("dist-private/speakers");
            let (mut version, mut graph) = (None, None);
            let mut it = args.iter().skip(2);
            while let Some(flag) = it.next() {
                let value = it.next().with_context(|| format!("{flag} needs a value"))?;
                match flag.as_str() {
                    "--version" => version = Some(value.as_str()),
                    "--graph" => graph = Some(value.as_str()),
                    "--output" => output = PathBuf::from(value),
                    "--spin-files" => spin_files = PathBuf::from(value),
                    _ => bail!("unknown option: {flag}"),
                }
            }
            let count =
                compare::export_graph_variants(&spin_files, &output, speaker, version, graph)?;
            println!("Generated {count} pictures in {}", output.display());
            Ok(())
        };
        return match run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error:#}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            println!("Usage: spinorama-api [serve | graph-variants SPEAKER [OPTIONS]]");
            return std::process::ExitCode::SUCCESS;
        }
        None | Some("serve") => {}
        Some(command) => {
            eprintln!("Unknown command: {command}");
            return std::process::ExitCode::FAILURE;
        }
    }
    let run = || -> Result<()> {
        let state = Arc::new(load_state()?);
        log_line(format_args!(
            "{} speakers, {} headphones",
            state.speakers.names.len(),
            state.headphones.names.len(),
        ));
        serve(state)
    };
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            log_line(format_args!("{error:#}"));
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_api_files_stay_outside_nginx_roots() {
        assert_eq!(DEFAULT_API_FILES, "/home/spin/spinorama-data/api");
        assert!(
            !Path::new(DEFAULT_API_FILES).starts_with("/var/www"),
            "private measurement data must not live in a web root"
        );
    }

    #[test]
    fn serve_picture_serves_webp_falls_back_to_jpg_and_rejects_traversal() {
        let dir = std::env::temp_dir().join(format!(
            "spinorama-api-pictures-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Genelec 8380A.webp"), b"RIFFwebp").unwrap();
        std::fs::write(dir.join("Moondrop MM3A.jpg"), b"\xff\xd8jpg").unwrap();

        let webp = serve_picture(&dir, "Genelec 8380A.webp");
        assert_eq!(webp.status, 200);
        assert_eq!(webp.content_type, "image/webp");
        assert_eq!(webp.body, b"RIFFwebp");

        let jpg_fallback = serve_picture(&dir, "Moondrop MM3A.webp");
        assert_eq!(jpg_fallback.status, 200);
        assert_eq!(jpg_fallback.content_type, "image/jpeg");
        assert_eq!(jpg_fallback.body, b"\xff\xd8jpg");

        assert_eq!(serve_picture(&dir, "../secret.webp").status, 400);
        assert_eq!(serve_picture(&dir, "missing.webp").status, 404);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picture_target_access_control_enforces_origin_and_fails_closed() {
        let dir = std::env::temp_dir().join(format!(
            "spinorama-api-picture-target-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta = dir.join("metadata.json");
        std::fs::write(
            &meta,
            r#"{
                "Mixed Speaker": {
                    "brand": "Mixed",
                    "default_measurement": "asr",
                    "measurements": {
                        "asr": { "origin": "ASR" },
                        "eac": { "origin": "ErinsAudioCorner", "public_api": false }
                    }
                },
                "Restricted Only": {
                    "brand": "Restricted",
                    "default_measurement": "eac",
                    "measurements": {
                        "eac": { "origin": "ErinsAudioCorner", "public_api": false }
                    }
                }
            }"#,
        )
        .unwrap();
        let store = Store::load(&meta).unwrap();

        // Public ASR measurement and filters allowed.
        assert!(store.picture_target_is_public(PictureTarget::Measurement {
            speaker: "Mixed Speaker",
            origin: "ASR",
            version: "asr",
        }));
        assert!(store.picture_target_is_public(PictureTarget::Filters {
            speaker: "Mixed Speaker",
            origin: "ASR",
        }));
        // Restricted origin filters must be rejected even when default_measurement is public.
        assert!(!store.picture_target_is_public(PictureTarget::Filters {
            speaker: "Mixed Speaker",
            origin: "ErinsAudioCorner",
        }));
        // Mismatched origin or unknown version fails closed.
        assert!(!store.picture_target_is_public(PictureTarget::Measurement {
            speaker: "Mixed Speaker",
            origin: "ErinsAudioCorner",
            version: "asr",
        }));
        assert!(!store.picture_target_is_public(PictureTarget::Measurement {
            speaker: "Mixed Speaker",
            origin: "ErinsAudioCorner",
            version: "unlisted",
        }));
        // Overview allowed only when default measurement is public.
        assert!(store.picture_target_is_public(PictureTarget::Overview {
            speaker: "Mixed Speaker",
        }));
        assert!(!store.picture_target_is_public(PictureTarget::Overview {
            speaker: "Restricted Only",
        }));
        // Overview query must explicitly supply origin=overview&version=overview.
        let bad_overview: HashMap<String, String> = [
            ("kind", "speaker-overview"),
            ("speaker", "Mixed Speaker"),
            ("origin", "ErinsAudioCorner"),
            ("version", "filters"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        assert!(PictureTarget::from_graph_query(&bad_overview).is_none());

        // Overview and filter JSON files resolve to `<speaker>/` and `<speaker>/<origin>/filters/`
        // with the same public/restricted access policy.
        let upper = dir.join("Mixed Speaker");
        let dir_asr = upper.join("ASR").join("asr");
        let dir_eac = upper.join("ErinsAudioCorner").join("eac");
        assert_eq!(
            resolve_speaker_measurement_file(
                &store,
                "Mixed Speaker",
                "ASR",
                &upper,
                &dir_asr,
                "spider",
                "json",
                false,
            ),
            Some(upper.join("spider.json"))
        );
        assert_eq!(
            resolve_speaker_measurement_file(
                &store,
                "Mixed Speaker",
                "ASR",
                &upper,
                &dir_asr,
                "filters_auto_eq",
                "json",
                false,
            ),
            Some(
                upper
                    .join("ASR")
                    .join("filters")
                    .join("filters_auto_eq.json")
            )
        );
        assert_eq!(
            resolve_speaker_measurement_file(
                &store,
                "Mixed Speaker",
                "ErinsAudioCorner",
                &upper,
                &dir_eac,
                "filters_auto_eq",
                "json",
                false,
            ),
            None
        );
        assert_eq!(
            resolve_speaker_measurement_file(
                &store,
                "Mixed Speaker",
                "ErinsAudioCorner",
                &upper,
                &dir_eac,
                "filters_auto_eq",
                "json",
                true,
            ),
            Some(
                upper
                    .join("ErinsAudioCorner")
                    .join("filters")
                    .join("filters_auto_eq.json")
            )
        );
        let restricted_upper = dir.join("Restricted Only");
        let restricted_eac = restricted_upper.join("ErinsAudioCorner").join("eac");
        assert_eq!(
            resolve_speaker_measurement_file(
                &store,
                "Restricted Only",
                "ErinsAudioCorner",
                &restricted_upper,
                &restricted_eac,
                "spider",
                "json",
                false,
            ),
            None
        );
        assert_eq!(
            resolve_speaker_measurement_file(
                &store,
                "Restricted Only",
                "ErinsAudioCorner",
                &restricted_upper,
                &restricted_eac,
                "spider",
                "json",
                true,
            ),
            Some(restricted_upper.join("spider.json"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn openapi_operations_match_declared_tags() {
        let spec: Value = serde_json::from_str(&openapi_spec()).expect("valid OpenAPI JSON");
        let declared: std::collections::HashSet<&str> = spec["tags"]
            .as_array()
            .expect("tags array")
            .iter()
            .filter_map(|tag| tag["name"].as_str())
            .collect();
        let paths = spec["paths"].as_object().expect("paths object");
        assert!(!paths.is_empty());
        for (path, methods) in paths {
            for (method, op) in methods.as_object().expect("methods object") {
                let tags = op["tags"]
                    .as_array()
                    .unwrap_or_else(|| panic!("{method} {path} missing tags"));
                assert!(!tags.is_empty(), "{method} {path} has empty tags");
                for tag in tags {
                    let name = tag.as_str().expect("tag string");
                    assert!(
                        declared.contains(name),
                        "{method} {path} uses undeclared tag {name}"
                    );
                }
            }
        }
    }
}
