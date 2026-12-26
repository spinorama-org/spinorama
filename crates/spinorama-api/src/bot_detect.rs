//! Bounded in-memory API scraper, fake-browser, and VPN-rotation detector.
//!
//! Combines passive transport/header mismatch checks, stateless PoW challenges
//! (`GET /v1/session` -> `POST /v1/session`) issuing HMAC-signed `spin_sid`
//! cookies, and behavioral catalog-traversal scoring across sessions, subnets,
//! and soft fingerprints. Designed for a 2 GB VPS (< 2 MB bounded resident RAM).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// WASM client capability bitflags attested during `POST /v1/session`.
/// Coarse capability booleans only — never persistent device identifiers.
pub const CAP_HARDWARE_WEBGPU: u8 = 1 << 0;
pub const CAP_SOFTWARE_WEBGPU: u8 = 1 << 1;
pub const CAP_COOP_SAB: u8 = 1 << 2;
pub const CAP_WEBDRIVER: u8 = 1 << 3;

const MAX_BUCKETS: usize = 4096;
const BUCKET_WINDOW: Duration = Duration::from_secs(2 * 3600);
const CHALLENGE_TTL_SECS: u64 = 120;
const SESSION_TTL_SECS: u64 = 86400;
const REPLAY_RING_SIZE: usize = 512;
const DEFAULT_CANARY_SPEAKER: &str = "Spinorama Calibration Canary";
const DEFAULT_BLOCK_SCORE: u16 = 100;
const DEFAULT_POW_BITS: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotMode {
    Enforce,
    Audit,
    Off,
}

impl BotMode {
    fn from_env() -> Self {
        match std::env::var("SPINORAMA_BOT_MODE")
            .unwrap_or_else(|_| "enforce".to_owned())
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "off" | "0" | "false" | "disabled" => Self::Off,
            "audit" | "log" | "shadow" => Self::Audit,
            _ => Self::Enforce,
        }
    }
}

/// Immutable speaker catalog index built once at startup for O(1) alphabetical
/// adjacency and long-tail / cold-speaker detection.
pub struct CatalogProfile {
    speaker_to_idx: HashMap<String, u16>,
    popular_indices: HashSet<u16>,
    speaker_bits_words: usize,
    pub canary_speaker: String,
    pub inject_canary: bool,
}

impl CatalogProfile {
    pub fn from_records(records: &BTreeMap<String, String>) -> Self {
        let mut speaker_to_idx = HashMap::with_capacity(records.len() * 2);
        let mut dated: Vec<(u32, u16)> = Vec::with_capacity(records.len());
        let mut scored: Vec<(i32, u16)> = Vec::with_capacity(records.len());

        for (i, (name, raw)) in records.iter().enumerate() {
            let idx = u16::try_from(i).unwrap_or(u16::MAX - 1);
            speaker_to_idx.insert(name.clone(), idx);
            let sanitized = name.replace(['|', ':', '<', '>', '"', '\\', '/', '?', '*'], "_");
            speaker_to_idx.insert(sanitized, idx);

            if let Ok(val) = serde_json::from_str::<Value>(raw)
                && let Some(measurements) = val.get("measurements").and_then(Value::as_object)
            {
                let default_key = val.get("default_measurement").and_then(Value::as_str);
                let mut latest_date: u32 = 0;
                let mut best_score_milli: i32 = i32::MIN;
                for (m_key, meas) in measurements {
                    if let Some(pub_date) = meas
                        .get("review_published")
                        .and_then(Value::as_str)
                        .and_then(|s| (s.len() == 8).then(|| s.parse::<u32>().ok()).flatten())
                    {
                        latest_date = latest_date.max(pub_date);
                    }
                    if (Some(m_key.as_str()) == default_key || best_score_milli == i32::MIN)
                        && let Some(score) = meas
                            .get("pref_rating")
                            .and_then(|p| p.get("pref_score"))
                            .and_then(Value::as_f64)
                        && score.is_finite()
                    {
                        let milli = (score * 1000.0).round() as i32;
                        best_score_milli = best_score_milli.max(milli);
                    }
                }
                if latest_date > 0 {
                    dated.push((latest_date, idx));
                }
                if best_score_milli > i32::MIN {
                    scored.push((best_score_milli, idx));
                }
            }
        }

        dated.sort_unstable_by(|a, b| b.cmp(a));
        scored.sort_unstable_by(|a, b| b.cmp(a));
        let mut popular_indices = HashSet::with_capacity(200);
        for &(_, idx) in dated.iter().take(100) {
            popular_indices.insert(idx);
        }
        for &(_, idx) in scored.iter().take(100) {
            popular_indices.insert(idx);
        }

        let canary_speaker = std::env::var("SPINORAMA_CANARY_SPEAKER")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_CANARY_SPEAKER.to_owned());
        let inject_canary = std::env::var("SPINORAMA_INJECT_CANARY")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "yes"));

        let speaker_bits_words = records.len().div_ceil(64).max(1);
        Self {
            speaker_to_idx,
            popular_indices,
            speaker_bits_words,
            canary_speaker,
            inject_canary,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BucketKey {
    Session(u64),
    Subnet(u64),
    SoftFp(u64),
}

struct Bucket {
    window_started: Instant,
    last_seen: Instant,
    speaker_bits: Vec<u64>,
    unique_speakers: u16,
    cold_speakers: u16,
    headphone_bloom: u64,
    unique_headphones: u16,
    v1_requests: u32,
    repeat_speaker_reqs: u32,
    enum_requests: u16,
    ui_image_requests: u32,
    session_mints: u16,
    canary_hit: bool,
    subnets: [u64; 8],
    subnet_len: u8,
    last_speaker_idx: Option<u16>,
    last_subnet: u64,
    adjacent_steps: u16,
    cross_subnet_adjacent_steps: u16,
    curr_speaker_idx: Option<u16>,
    curr_speaker_plots: u8,
    exhaustive_speakers: u16,
    last_click_ms: u64,
    delta_count: u16,
    delta_mean_ms: f64,
    delta_m2_ms: f64,
    last_alert_score: u16,
}

impl Bucket {
    fn new(now: Instant, words: usize) -> Self {
        Self {
            window_started: now,
            last_seen: now,
            speaker_bits: vec![0u64; words],
            unique_speakers: 0,
            cold_speakers: 0,
            headphone_bloom: 0,
            unique_headphones: 0,
            v1_requests: 0,
            repeat_speaker_reqs: 0,
            enum_requests: 0,
            ui_image_requests: 0,
            session_mints: 0,
            canary_hit: false,
            subnets: [0; 8],
            subnet_len: 0,
            last_speaker_idx: None,
            last_subnet: 0,
            adjacent_steps: 0,
            cross_subnet_adjacent_steps: 0,
            curr_speaker_idx: None,
            curr_speaker_plots: 0,
            exhaustive_speakers: 0,
            last_click_ms: 0,
            delta_count: 0,
            delta_mean_ms: 0.0,
            delta_m2_ms: 0.0,
            last_alert_score: 0,
        }
    }

    fn reset_if_expired(&mut self, now: Instant, words: usize) {
        if now.saturating_duration_since(self.window_started) > BUCKET_WINDOW {
            *self = Self::new(now, words);
        }
        self.last_seen = now;
    }

    fn record_subnet(&mut self, subnet: u64) {
        let len = usize::from(self.subnet_len);
        if self.subnets[..len].contains(&subnet) {
            return;
        }
        if len < self.subnets.len() {
            self.subnets[len] = subnet;
            self.subnet_len += 1;
        }
    }

    fn record_speaker(&mut self, idx: u16, is_popular: bool, subnet: u64, is_plot: bool) {
        let word = usize::from(idx) / 64;
        let bit = 1u64 << (usize::from(idx) % 64);
        if let Some(slot) = self.speaker_bits.get_mut(word) {
            if (*slot & bit) == 0 {
                *slot |= bit;
                self.unique_speakers = self.unique_speakers.saturating_add(1);
                if !is_popular {
                    self.cold_speakers = self.cold_speakers.saturating_add(1);
                }
            } else if self.curr_speaker_idx != Some(idx) {
                self.repeat_speaker_reqs = self.repeat_speaker_reqs.saturating_add(1);
            }
        }

        if self.last_speaker_idx != Some(idx) {
            if let Some(prev_idx) = self.last_speaker_idx {
                let diff = idx.abs_diff(prev_idx);
                if (1..=4).contains(&diff) {
                    self.adjacent_steps = self.adjacent_steps.saturating_add(1);
                    if self.last_subnet != 0 && self.last_subnet != subnet {
                        self.cross_subnet_adjacent_steps =
                            self.cross_subnet_adjacent_steps.saturating_add(1);
                    }
                }
            }
            self.last_speaker_idx = Some(idx);
            self.last_subnet = subnet;
        }

        if is_plot {
            if self.curr_speaker_idx == Some(idx) {
                self.curr_speaker_plots = self.curr_speaker_plots.saturating_add(1);
                if self.curr_speaker_plots == 10 {
                    self.exhaustive_speakers = self.exhaustive_speakers.saturating_add(1);
                }
            } else {
                self.curr_speaker_idx = Some(idx);
                self.curr_speaker_plots = 1;
            }
        }
    }

    fn record_headphone(&mut self, name: &str) {
        let hash = hash64(b"hp", name.as_bytes());
        let bit1 = 1u64 << (hash & 63);
        let bit2 = 1u64 << ((hash >> 6) & 63);
        let mask = bit1 | bit2;
        if (self.headphone_bloom & mask) != mask {
            self.headphone_bloom |= mask;
            self.unique_headphones = self.unique_headphones.saturating_add(1);
        }
    }

    fn record_timing(&mut self, now_ms: u64) {
        if self.last_click_ms == 0 {
            self.last_click_ms = now_ms;
            return;
        }
        let delta = now_ms.saturating_sub(self.last_click_ms);
        // Group parallel HTTP/2 multiplex bursts (< 250 ms) as one user click.
        if delta < 250 {
            return;
        }
        self.last_click_ms = now_ms;
        if delta > 1_800_000 {
            return;
        }
        self.delta_count = self.delta_count.saturating_add(1);
        let x = delta as f64;
        let n = f64::from(self.delta_count);
        let d1 = x - self.delta_mean_ms;
        self.delta_mean_ms += d1 / n;
        let d2 = x - self.delta_mean_ms;
        self.delta_m2_ms += d1 * d2;
    }

    fn timing_cv(&self) -> Option<f64> {
        if self.delta_count < 8 || self.delta_mean_ms <= 1.0 {
            return None;
        }
        let variance = self.delta_m2_ms / f64::from(self.delta_count);
        Some(variance.sqrt() / self.delta_mean_ms)
    }

    fn total_items(&self) -> u16 {
        self.unique_speakers.saturating_add(self.unique_headphones)
    }
}

struct Inner {
    buckets: HashMap<BucketKey, Bucket>,
    redeemed_nonces: [u64; REPLAY_RING_SIZE],
    redeemed_cursor: usize,
}

pub struct Detector {
    pub mode: BotMode,
    pub block_score: u16,
    pub pow_bits: u8,
    secret: [u8; 32],
    nonce_seq: AtomicU64,
    pub catalog: CatalogProfile,
    inner: Mutex<Inner>,
}

#[derive(Clone, Debug)]
pub struct SessionClaims {
    pub sid: u64,
    pub initial_subnet: u64,
    pub capabilities: u8,
}

pub struct Decision {
    pub block: bool,
    pub retry_after_secs: u16,
    pub score: u16,
    pub cohort_tag: String,
    pub verdict: &'static str,
    pub alert_reasons: Option<Vec<String>>,
    pub unique_speakers: u16,
    pub distinct_subnets: u8,
}

const DISALLOWED_RENDER_AND_API_BOTS: &[&str] = &[
    "googlebot",
    "bingbot",
    "applebot",
    "baiduspider",
    "yandexbot",
    "duckduckbot",
    "gptbot",
    "chatgpt-user",
    "claudebot",
    "claude-user",
    "claude-searchbot",
    "ccbot",
    "amazonbot",
    "amzn-searchbot",
    "meta-externalagent",
    "bytespider",
    "petalbot",
    "semrushbot",
    "ahrefsbot",
    "mj12bot",
    "dotbot",
    "serankingbacklinksbot",
    "awariobot",
    "elevenlabscrawler",
    "exasearchbot",
    "shapbot",
    "keenablebot",
    "riverbot",
    "halobot",
    "wiimspeakerinventory",
    "lyraeq",
    "everse-mixer-pro",
    "roomfit snapshot",
];

#[derive(Clone, Copy)]
enum RouteKind<'a> {
    Pictures,
    DynamicRender,
    ApiDocs,
    V1Session,
    V1Validate,
    V1Canary,
    V1Enum,
    V1SpeakerMeta(&'a str),
    V1SpeakerPlot { speaker: &'a str, is_plot: bool },
    V1Headphone { name: &'a str, is_meta: bool },
    Other,
}

impl Detector {
    pub fn new(records: &BTreeMap<String, String>) -> Self {
        let mode = BotMode::from_env();
        let block_score = std::env::var("SPINORAMA_BOT_BLOCK_SCORE")
            .ok()
            .and_then(|v| v.trim().parse::<u16>().ok())
            .filter(|&v| v >= 20)
            .unwrap_or(DEFAULT_BLOCK_SCORE);
        let pow_bits = std::env::var("SPINORAMA_POW_BITS")
            .ok()
            .and_then(|v| v.trim().parse::<u8>().ok())
            .map(|b| b.min(22))
            .unwrap_or(DEFAULT_POW_BITS);
        Self {
            mode,
            block_score,
            pow_bits,
            secret: load_session_secret(),
            nonce_seq: AtomicU64::new(1),
            catalog: CatalogProfile::from_records(records),
            inner: Mutex::new(Inner {
                buckets: HashMap::with_capacity(256),
                redeemed_nonces: [0; REPLAY_RING_SIZE],
                redeemed_cursor: 0,
            }),
        }
    }

    /// Issues a stateless HMAC-signed PoW challenge for `GET /v1/session`.
    pub fn issue_challenge(&self, headers: &HashMap<String, String>) -> Value {
        let now_sec = unix_secs();
        let seq = self.nonce_seq.fetch_add(1, Ordering::Relaxed);
        let subnet = client_subnet_hash(&self.secret, headers);
        let fp = soft_fp_hash(&self.secret, headers, false, 0);
        let nonce_id = hash64(
            &self.secret,
            &[
                seq.to_le_bytes(),
                now_sec.to_le_bytes(),
                subnet.to_le_bytes(),
            ]
            .concat(),
        );

        let mut payload = [0u8; 50];
        payload[0] = 1; // schema v1
        payload[1] = self.pow_bits;
        payload[2..10].copy_from_slice(&nonce_id.to_le_bytes());
        payload[10..18].copy_from_slice(&now_sec.to_le_bytes());
        payload[18..26].copy_from_slice(&subnet.to_le_bytes());
        payload[26..34].copy_from_slice(&fp.to_le_bytes());
        let tag = hmac_sha256(&self.secret, &payload[..34]);
        payload[34..50].copy_from_slice(&tag[..16]);

        let challenge = URL_SAFE_NO_PAD.encode(payload);
        serde_json::json!({
            "challenge": challenge,
            "difficulty": self.pow_bits,
        })
    }

    /// Verifies PoW + challenge signature for `POST /v1/session` and mints `spin_sid`.
    pub fn redeem_challenge(
        &self,
        headers: &HashMap<String, String>,
        body: &[u8],
    ) -> Result<(String, String, Value), &'static str> {
        let parsed: Value = serde_json::from_slice(body).map_err(|_| "Invalid session JSON")?;
        let challenge = parsed
            .get("challenge")
            .and_then(Value::as_str)
            .ok_or("Missing challenge")?;
        let counter = parsed
            .get("counter")
            .and_then(Value::as_u64)
            .ok_or("Missing counter")?;
        let capabilities = parsed
            .get("capabilities")
            .and_then(Value::as_u64)
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(0);

        let raw = URL_SAFE_NO_PAD
            .decode(challenge.as_bytes())
            .map_err(|_| "Malformed challenge")?;
        if raw.len() != 50 || raw[0] != 1 {
            return Err("Unsupported challenge version");
        }
        let expected_tag = hmac_sha256(&self.secret, &raw[..34]);
        if !ct_eq(&raw[34..50], &expected_tag[..16]) {
            return Err("Invalid challenge signature");
        }
        let difficulty = raw[1];
        let nonce_id = u64::from_le_bytes(raw[2..10].try_into().expect("8B nonce"));
        let issued_sec = u64::from_le_bytes(raw[10..18].try_into().expect("8B ts"));
        let subnet = u64::from_le_bytes(raw[18..26].try_into().expect("8B subnet"));
        let challenge_fp = u64::from_le_bytes(raw[26..34].try_into().expect("8B fp"));
        if challenge_fp != soft_fp_hash(&self.secret, headers, false, 0) {
            return Err("Challenge client mismatch");
        }

        let now_sec = unix_secs();
        if now_sec.saturating_sub(issued_sec) > CHALLENGE_TTL_SECS {
            return Err("Challenge expired");
        }
        if !verify_pow(challenge, counter, capabilities, difficulty) {
            return Err("Invalid proof of work");
        }

        let current_subnet = client_subnet_hash(&self.secret, headers);
        let fp = soft_fp_hash(&self.secret, headers, true, capabilities);

        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.redeemed_nonces.contains(&nonce_id) {
                return Err("Challenge already redeemed");
            }
            let cursor = guard.redeemed_cursor;
            guard.redeemed_nonces[cursor] = nonce_id;
            guard.redeemed_cursor = (cursor + 1) % REPLAY_RING_SIZE;

            let now = Instant::now();
            let words = self.catalog.speaker_bits_words;
            ensure_capacity(&mut guard.buckets);
            let fp_bucket = guard
                .buckets
                .entry(BucketKey::SoftFp(fp))
                .or_insert_with(|| Bucket::new(now, words));
            fp_bucket.reset_if_expired(now, words);
            fp_bucket.session_mints = fp_bucket.session_mints.saturating_add(1);
            fp_bucket.record_subnet(current_subnet);
        }

        let sid = hash64(
            &self.secret,
            &[
                nonce_id.to_le_bytes(),
                now_sec.to_le_bytes(),
                counter.to_le_bytes(),
            ]
            .concat(),
        );
        let token = self.encode_session_token(sid, now_sec, subnet, capabilities);
        let is_https = headers
            .get("x-forwarded-proto")
            .is_some_and(|p| p.eq_ignore_ascii_case("https"))
            || headers.get("x-ssl-proto").is_some_and(|p| !p.is_empty());
        let secure_attr = if is_https { "; Secure" } else { "" };
        let cookie = format!(
            "spin_sid={token}; Path=/v1; HttpOnly; SameSite=Strict; Max-Age={SESSION_TTL_SECS}{secure_attr}"
        );
        let json = serde_json::json!({
            "ok": true,
            "session": token,
            "expires_in": SESSION_TTL_SECS,
        });
        Ok((token, cookie, json))
    }

    fn encode_session_token(
        &self,
        sid: u64,
        issued_sec: u64,
        initial_subnet: u64,
        capabilities: u8,
    ) -> String {
        let mut buf = [0u8; 42];
        buf[0] = 1;
        buf[1] = capabilities;
        buf[2..10].copy_from_slice(&sid.to_le_bytes());
        buf[10..18].copy_from_slice(&issued_sec.to_le_bytes());
        buf[18..26].copy_from_slice(&initial_subnet.to_le_bytes());
        let tag = hmac_sha256(&self.secret, &buf[..26]);
        buf[26..42].copy_from_slice(&tag[..16]);
        URL_SAFE_NO_PAD.encode(buf)
    }

    pub fn verify_session(&self, headers: &HashMap<String, String>) -> Option<SessionClaims> {
        let raw_token = extract_cookie(headers, "spin_sid")
            .or_else(|| headers.get("x-spin-session").map(String::as_str))?;
        let bytes = URL_SAFE_NO_PAD.decode(raw_token.trim().as_bytes()).ok()?;
        if bytes.len() != 42 || bytes[0] != 1 {
            return None;
        }
        let expected_tag = hmac_sha256(&self.secret, &bytes[..26]);
        if !ct_eq(&bytes[26..42], &expected_tag[..16]) {
            return None;
        }
        let capabilities = bytes[1];
        let sid = u64::from_le_bytes(bytes[2..10].try_into().ok()?);
        let issued_sec = u64::from_le_bytes(bytes[10..18].try_into().ok()?);
        let initial_subnet = u64::from_le_bytes(bytes[18..26].try_into().ok()?);
        if unix_secs().saturating_sub(issued_sec) > SESSION_TTL_SECS {
            return None;
        }
        Some(SessionClaims {
            sid,
            initial_subnet,
            capabilities,
        })
    }

    /// Evaluates an incoming HTTP request and updates bounded cohort state.
    pub fn evaluate(
        &self,
        segments: &[String],
        query: &HashMap<String, String>,
        headers: &HashMap<String, String>,
        app_authorized: bool,
    ) -> Decision {
        if self.mode == BotMode::Off || app_authorized {
            return Decision {
                block: false,
                retry_after_secs: 0,
                score: 0,
                cohort_tag: "auth:s0".to_owned(),
                verdict: "exempt",
                alert_reasons: None,
                unique_speakers: 0,
                distinct_subnets: 1,
            };
        }

        let session = self.verify_session(headers);
        let subnet = client_subnet_hash(&self.secret, headers);
        let capabilities = session.as_ref().map_or(0, |s| s.capabilities);
        let fp = soft_fp_hash(&self.secret, headers, session.is_some(), capabilities);
        let actor_short = session.as_ref().map_or(subnet, |s| s.sid) as u32;

        let route = self.classify_route(segments);
        if matches!(
            route,
            RouteKind::ApiDocs | RouteKind::V1Session | RouteKind::V1Validate | RouteKind::Other
        ) {
            return Decision {
                block: false,
                retry_after_secs: 0,
                score: 0,
                cohort_tag: format!("{actor_short:08x}:s0"),
                verdict: "ok",
                alert_reasons: None,
                unique_speakers: 0,
                distinct_subnets: 1,
            };
        }

        let now = Instant::now();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let words = self.catalog.speaker_bits_words;

        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        ensure_capacity(&mut guard.buckets);

        if matches!(route, RouteKind::Pictures) {
            for key in [
                Some(BucketKey::Subnet(subnet)),
                session.as_ref().map(|s| BucketKey::Session(s.sid)),
            ]
            .into_iter()
            .flatten()
            {
                let b = guard
                    .buckets
                    .entry(key)
                    .or_insert_with(|| Bucket::new(now, words));
                b.reset_if_expired(now, words);
                b.ui_image_requests = b.ui_image_requests.saturating_add(1);
            }
            return Decision {
                block: false,
                retry_after_secs: 0,
                score: 0,
                cohort_tag: format!("{actor_short:08x}:s0"),
                verdict: "ok",
                alert_reasons: None,
                unique_speakers: 0,
                distinct_subnets: 1,
            };
        }

        // Resolve speaker/headphone target(s) for /v1/ data routes and dynamic WebP renders.
        let mut speaker_targets: Vec<(u16, bool)> = Vec::with_capacity(2);
        let mut headphone_target: Option<&str> = None;
        let mut canary_query_hit = false;

        match route {
            RouteKind::V1SpeakerMeta(sp) => {
                if let Some(&idx) = self.catalog.speaker_to_idx.get(sp) {
                    speaker_targets.push((idx, false));
                }
            }
            RouteKind::V1SpeakerPlot { speaker, is_plot } => {
                if let Some(&idx) = self.catalog.speaker_to_idx.get(speaker) {
                    speaker_targets.push((idx, is_plot));
                }
            }
            RouteKind::V1Headphone { name, .. } => {
                headphone_target = Some(name);
            }
            RouteKind::DynamicRender => {
                let is_hp = query.get("kind").is_some_and(|k| k == "headphone");
                for param in ["speaker", "a_speaker", "b_speaker"] {
                    if let Some(name) = query.get(param).map(String::as_str) {
                        if name == self.catalog.canary_speaker {
                            canary_query_hit = true;
                        } else if is_hp {
                            headphone_target = Some(name);
                        } else if let Some(&idx) = self.catalog.speaker_to_idx.get(name) {
                            speaker_targets.push((idx, true));
                        }
                    }
                }
            }
            _ => {}
        }

        let mut keys = Vec::with_capacity(3);
        keys.push(BucketKey::Subnet(subnet));
        if let Some(s) = &session {
            keys.push(BucketKey::Session(s.sid));
        }
        keys.push(BucketKey::SoftFp(fp));

        for &key in &keys {
            let b = guard
                .buckets
                .entry(key)
                .or_insert_with(|| Bucket::new(now, words));
            b.reset_if_expired(now, words);
            b.v1_requests = b.v1_requests.saturating_add(1);
            b.record_subnet(subnet);
            b.record_timing(now_ms);
            if matches!(route, RouteKind::V1Canary) || canary_query_hit {
                b.canary_hit = true;
            }
            if matches!(
                route,
                RouteKind::V1Enum
                    | RouteKind::V1SpeakerMeta(_)
                    | RouteKind::V1Headphone { is_meta: true, .. }
            ) {
                b.enum_requests = b.enum_requests.saturating_add(1);
            }
            for &(idx, is_plot) in &speaker_targets {
                let is_pop = self.catalog.popular_indices.contains(&idx);
                b.record_speaker(idx, is_pop, subnet, is_plot);
            }
            if let Some(name) = headphone_target {
                b.record_headphone(name);
            }
        }

        let fake_reasons = fake_browser_checks(headers, &route, session.as_ref());

        // Compute combined actor + cross-IP cohort risk score.
        let mut reasons: Vec<String> = Vec::new();
        let mut score: u16 = 0;

        // 1. Passive & active fake-browser and disallowed-crawler signals.
        let has_disallowed_bot = fake_reasons
            .iter()
            .any(|(r, _)| *r == "disallowed_crawler_or_scraper_ua");
        if !fake_reasons.is_empty() {
            let mut fb: u16 = 0;
            for &(label, weight) in &fake_reasons {
                fb = fb.saturating_add(weight);
                reasons.push(label.to_owned());
            }
            // Disallowed bots on /v1/ or /graph-render/ block immediately (>= 120);
            // pure header mismatches cap at 85 so 1-4 casual direct views still work.
            let cap = if has_disallowed_bot { 150 } else { 85 };
            score = score.saturating_add(fb.min(cap));
            if matches!(
                route,
                RouteKind::V1Enum
                    | RouteKind::V1SpeakerMeta(_)
                    | RouteKind::V1Headphone { is_meta: true, .. }
            ) && fake_reasons
                .iter()
                .any(|(r, _)| *r == "browser_ua_on_non_ui_enum")
            {
                score = score.saturating_add(25);
            }
        }

        // Primary actor bucket: Session if present, else Subnet.
        let primary_key = session
            .as_ref()
            .map_or(BucketKey::Subnet(subnet), |s| BucketKey::Session(s.sid));
        let (actor_items, actor_speakers, actor_subnets) = {
            let actor = guard.buckets.get(&primary_key).expect("inserted above");
            if actor.canary_hit {
                score = score.saturating_add(150);
                reasons.push("canary_speaker_trap".to_owned());
            }
            let items = actor.total_items();
            if items >= 60 {
                score = score.saturating_add(80);
                reasons.push(format!("bulk_item_cardinality({items})"));
            } else if items >= 35 {
                score = score.saturating_add(55);
                reasons.push(format!("high_item_cardinality({items})"));
            } else if items >= 18 {
                score = score.saturating_add(25);
                reasons.push(format!("elevated_item_cardinality({items})"));
            } else if items >= 5 && !fake_reasons.is_empty() {
                score = score.saturating_add(30);
                reasons.push(format!("fake_browser_multi_item({items})"));
            }

            if let Some(s) = &session {
                let mut distinct_subs = actor.subnet_len;
                if s.initial_subnet != subnet && distinct_subs < 2 {
                    distinct_subs = 2;
                }
                if distinct_subs >= 3 && items >= 10 {
                    score = score.saturating_add(65);
                    reasons.push(format!("session_vpn_subnet_hopping({distinct_subs})"));
                }
            }

            if actor.exhaustive_speakers >= 6 {
                score = score.saturating_add(35);
                reasons.push(format!(
                    "exhaustive_plots_per_speaker({})",
                    actor.exhaustive_speakers
                ));
            }

            if actor.v1_requests >= 24
                && actor.ui_image_requests == 0
                && session.is_none()
                && items >= 12
            {
                score = score.saturating_add(25);
                reasons.push("orphan_v1_no_ui_assets".to_owned());
            }

            if actor.unique_speakers >= 20 && actor.repeat_speaker_reqs == 0 {
                score = score.saturating_add(20);
                reasons.push("zero_revisit_monotonic_sweep".to_owned());
            }

            if actor.adjacent_steps >= 6 {
                score = score.saturating_add(45);
                reasons.push(format!("sequential_catalog_walk({})", actor.adjacent_steps));
            }

            if actor.unique_speakers >= 16 && !self.catalog.popular_indices.is_empty() {
                let cold_ratio = f64::from(actor.cold_speakers) / f64::from(actor.unique_speakers);
                if cold_ratio >= 0.80 {
                    score = score.saturating_add(30);
                    reasons.push(format!(
                        "cold_long_tail_sweep({}/{})",
                        actor.cold_speakers, actor.unique_speakers
                    ));
                }
            }

            if let Some(cv) = actor.timing_cv()
                && cv < 0.60
                && items >= 12
            {
                score = score.saturating_add(25);
                reasons.push(format!("metronomic_pacing(cv={cv:.2})"));
            }

            (items, actor.unique_speakers, actor.subnet_len)
        };

        // Cross-IP SoftFp cohort correlation (catches VPN rotators wiping cookies!).
        let mut max_subnets = actor_subnets;
        let mut max_speakers = actor_speakers;
        if let Some(fp_bucket) = guard.buckets.get(&BucketKey::SoftFp(fp)) {
            max_subnets = max_subnets.max(fp_bucket.subnet_len);
            max_speakers = max_speakers.max(fp_bucket.unique_speakers);
            if fp_bucket.canary_hit && !reasons.iter().any(|r| r == "canary_speaker_trap") {
                score = score.saturating_add(150);
                reasons.push("cohort_canary_trap".to_owned());
            }
            if fp_bucket.cross_subnet_adjacent_steps >= 3
                || (fp_bucket.cross_subnet_adjacent_steps >= 2 && fp_bucket.adjacent_steps >= 6)
            {
                score = score.saturating_add(80);
                reasons.push(format!(
                    "cross_ip_sequential_catalog_walk({})",
                    fp_bucket.cross_subnet_adjacent_steps
                ));
            }
            // Unauthenticated or fake-browser fingerprint rotating across >= 3 subnets.
            // Static-website /graph-render/ users legitimately have no WASM session, so on
            // DynamicRender only apply cross-subnet grouping when fake-browser or missing-referer
            // anomalies are present.
            let claims_native = headers
                .get("user-agent")
                .is_some_and(|ua| ua.starts_with("SpinoramaNative/"));
            let suspicious_unauthed = if matches!(route, RouteKind::DynamicRender) {
                !fake_reasons.is_empty()
            } else {
                session.is_none() || !fake_reasons.is_empty()
            };
            if fp_bucket.subnet_len >= 3
                && !claims_native
                && suspicious_unauthed
                && fp_bucket.total_items() >= 8
            {
                score = score.saturating_add(55);
                reasons.push(format!(
                    "vpn_rotation_unauthenticated_fp({}_subnets,{}_items)",
                    fp_bucket.subnet_len,
                    fp_bucket.total_items()
                ));
            }
            // Cookie-wiping headless browser minting many fresh sessions across VPN subnets.
            if fp_bucket.session_mints >= 6
                && fp_bucket.subnet_len >= 4
                && fp_bucket.total_items() >= 12
            {
                score = score.saturating_add(55);
                reasons.push(format!(
                    "cookie_wipe_session_mint_flood({}_mints/{}_subnets)",
                    fp_bucket.session_mints, fp_bucket.subnet_len
                ));
            }
        }
        let _ = actor_items;

        let is_flagged = score >= self.block_score;
        let verdict = if is_flagged {
            if max_subnets >= 3 {
                "vpn_rotating_scraper"
            } else if !fake_reasons.is_empty() {
                "fake_browser_scraper"
            } else {
                "database_scraper"
            }
        } else if score >= 60 {
            "suspicious"
        } else {
            "normal"
        };

        let mut alert_reasons = None;
        if is_flagged
            && let Some(actor) = guard.buckets.get_mut(&primary_key)
            && (actor.last_alert_score == 0 || score >= actor.last_alert_score.saturating_add(40))
        {
            actor.last_alert_score = score;
            alert_reasons = Some(reasons);
        }

        let retry_after_secs = if score >= 160 {
            300
        } else if score >= 120 {
            120
        } else {
            60
        };

        Decision {
            block: is_flagged && self.mode == BotMode::Enforce,
            retry_after_secs,
            score,
            cohort_tag: format!("{actor_short:08x}:s{score}"),
            verdict,
            alert_reasons,
            unique_speakers: max_speakers,
            distinct_subnets: max_subnets,
        }
    }

    fn classify_route<'a>(&self, segments: &'a [String]) -> RouteKind<'a> {
        let segs: Vec<&str> = segments.iter().map(String::as_str).collect();
        match segs.as_slice() {
            ["docs"] | ["redoc"] | ["openapi.json"] => return RouteKind::ApiDocs,
            ["pictures", _] => return RouteKind::Pictures,
            ["graph.webp"]
            | ["graph-render", "graph.webp"]
            | ["compare.webp"]
            | ["compare-render", "compare.webp"]
            | ["compare-render", "paired-v1.zip"] => return RouteKind::DynamicRender,
            _ => {}
        }
        if segs.first().copied() != Some("v1") {
            return RouteKind::Other;
        }
        let eff = if segs.get(1).copied() == Some("app") {
            &segs[2..]
        } else {
            &segs[1..]
        };
        match eff {
            ["session"] => RouteKind::V1Session,
            ["validate"] => RouteKind::V1Validate,
            ["speakers"]
            | ["brands"]
            | ["headphones"]
            | ["catalog", _]
            | ["headphone", "brands"]
            | ["headphone", "shapes"] => RouteKind::V1Enum,
            ["speaker", name, ..] if *name == self.catalog.canary_speaker => RouteKind::V1Canary,
            ["speaker", name, "metadata"] => RouteKind::V1SpeakerMeta(name),
            ["speaker", name, "versions"] => RouteKind::V1SpeakerPlot {
                speaker: name,
                is_plot: false,
            },
            ["speaker", name, "version", _, "measurements"] => RouteKind::V1SpeakerPlot {
                speaker: name,
                is_plot: false,
            },
            ["speaker", name, "version", _, "measurements", _] => RouteKind::V1SpeakerPlot {
                speaker: name,
                is_plot: true,
            },
            ["headphone", name, "metadata"] => RouteKind::V1Headphone {
                name,
                is_meta: true,
            },
            ["headphone", name, "versions"]
            | ["headphone", name, "frequency_response"]
            | ["headphone", name, "version", _, "measurements", _] => RouteKind::V1Headphone {
                name,
                is_meta: false,
            },
            _ => RouteKind::Other,
        }
    }
}

fn fake_browser_checks(
    headers: &HashMap<String, String>,
    route: &RouteKind<'_>,
    session: Option<&SessionClaims>,
) -> Vec<(&'static str, u16)> {
    let mut out = Vec::new();
    let ua = headers.get("user-agent").map_or("", String::as_str);
    if !ua.is_empty() {
        let ua_lower = ua.to_ascii_lowercase();
        if DISALLOWED_RENDER_AND_API_BOTS
            .iter()
            .any(|marker| ua_lower.contains(marker))
        {
            out.push(("disallowed_crawler_or_scraper_ua", 120));
            return out;
        }
    }
    let claims_browser = ua.contains("Mozilla/5.0") && !ua.starts_with("SpinoramaNative/");
    if !claims_browser {
        if let Some(claims) = session
            && (claims.capabilities & CAP_WEBDRIVER) != 0
        {
            out.push(("wasm_webdriver_flag", 35));
        }
        return out;
    }

    let referer = headers.get("referer").map_or("", String::as_str);
    if matches!(route, RouteKind::DynamicRender) && (referer.is_empty() || referer == "-") {
        out.push(("render_missing_referer", 35));
    }
    let from_swagger = referer.ends_with("/docs")
        || referer.contains("/docs?")
        || referer.ends_with("/redoc")
        || referer.contains("/redoc?");

    if matches!(
        route,
        RouteKind::V1Enum
            | RouteKind::V1SpeakerMeta(_)
            | RouteKind::V1Headphone { is_meta: true, .. }
    ) && !from_swagger
    {
        out.push(("browser_ua_on_non_ui_enum", 35));
    }

    let ssl_proto = headers.get("x-ssl-proto").map_or("", String::as_str);
    let http_proto = headers.get("x-http-proto").map_or("", String::as_str);
    let proxy_enriched = !ssl_proto.is_empty() || !http_proto.is_empty();

    if !ssl_proto.is_empty() && http_proto == "HTTP/1.1" {
        out.push(("browser_ua_over_http1_tls", 30));
    }

    let chrome_major = parse_version_after(ua, "Chrome/");
    let firefox_major = parse_version_after(ua, "Firefox/");

    if (chrome_major >= 84 || firefox_major >= 90) && !headers.contains_key("sec-fetch-mode") {
        out.push(("missing_sec_fetch_headers", 30));
    }
    if headers
        .get("sec-fetch-site")
        .is_some_and(|s| s.eq_ignore_ascii_case("none"))
        && !from_swagger
    {
        out.push(("direct_navigation_v1", 20));
    }

    if chrome_major >= 124 {
        if !headers.contains_key("sec-ch-ua") {
            out.push(("chrome_missing_sec_ch_ua", 25));
        }
        if let Some(enc) = headers.get("accept-encoding")
            && !enc.to_ascii_lowercase().contains("zstd")
        {
            out.push(("chrome124_missing_zstd", 25));
        }
    }

    if proxy_enriched
        && let Some(curves) = headers.get("x-ssl-curves")
        && !curves.is_empty()
        && curves != "-"
        && (chrome_major >= 100 || firefox_major >= 100)
        && !curves.contains("X25519")
        && !curves.contains("x25519")
    {
        out.push(("tls_curves_mismatch", 35));
    }

    let host = headers.get("host").map_or("", String::as_str);
    let on_measurements_host = host.starts_with("measurements.");
    if session.is_none()
        && !from_swagger
        && (on_measurements_host || proxy_enriched)
        && matches!(
            route,
            RouteKind::V1SpeakerPlot { .. } | RouteKind::V1Headphone { is_meta: false, .. }
        )
    {
        out.push(("missing_wasm_session", 25));
    }

    if let Some(claims) = session {
        if (claims.capabilities & CAP_WEBDRIVER) != 0 {
            out.push(("wasm_webdriver_flag", 35));
        }
        if (claims.capabilities & CAP_SOFTWARE_WEBGPU) != 0 {
            out.push(("wasm_software_webgpu", 25));
        } else if (claims.capabilities & CAP_HARDWARE_WEBGPU) == 0 {
            out.push(("wasm_missing_webgpu_attestation", 20));
        }
        if (claims.capabilities & CAP_COOP_SAB) == 0 {
            out.push(("wasm_missing_coop_sab", 15));
        }
    }

    out
}

fn parse_version_after(ua: &str, marker: &str) -> u32 {
    let Some((_, tail)) = ua.split_once(marker) else {
        return 0;
    };
    let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<u32>().unwrap_or(0)
}

fn extract_cookie<'a>(headers: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    let cookie_header = headers.get("cookie")?;
    for part in cookie_header.split(';') {
        let (k, v) = part.trim().split_once('=')?;
        if k.trim() == name {
            return Some(v.trim());
        }
    }
    None
}

fn client_subnet_hash(secret: &[u8; 32], headers: &HashMap<String, String>) -> u64 {
    let raw_ip = headers
        .get("x-real-ip")
        .map(String::as_str)
        .or_else(|| {
            headers
                .get("x-forwarded-for")
                .and_then(|v| v.split(',').next())
                .map(str::trim)
        })
        .unwrap_or("127.0.0.1");
    let prefix = match raw_ip.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            let o = v4.octets();
            format!("v4:{}.{}.{}", o[0], o[1], o[2])
        }
        Ok(IpAddr::V6(v6)) => {
            let s = v6.segments();
            format!("v6:{:x}:{:x}:{:x}", s[0], s[1], s[2])
        }
        Err(_) => format!("raw:{raw_ip}"),
    };
    hash64(secret, prefix.as_bytes())
}

fn soft_fp_hash(
    secret: &[u8; 32],
    headers: &HashMap<String, String>,
    has_session: bool,
    capabilities: u8,
) -> u64 {
    let ua = headers.get("user-agent").map_or("", String::as_str);
    let ua_skel = normalize_ua_skeleton(ua);
    let proto = headers.get("x-http-proto").map_or("", String::as_str);
    let cipher = headers.get("x-ssl-cipher").map_or("", String::as_str);
    let curves = headers.get("x-ssl-curves").map_or("", String::as_str);
    let enc = headers.get("accept-encoding").map_or("", String::as_str);
    let lang = headers.get("accept-language").map_or("", String::as_str);
    let material = format!(
        "{ua_skel}|{proto}|{cipher}|{curves}|{enc}|{lang}|{}|{capabilities}",
        u8::from(has_session)
    );
    hash64(secret, material.as_bytes())
}

fn normalize_ua_skeleton(ua: &str) -> String {
    let mut out = String::with_capacity(ua.len().min(160));
    let mut in_digits = false;
    for ch in ua.chars().take(180) {
        if ch.is_ascii_digit() || (in_digits && ch == '.') {
            if !in_digits {
                out.push('X');
                in_digits = true;
            }
        } else {
            in_digits = false;
            out.push(ch);
        }
    }
    out
}

fn ensure_capacity(buckets: &mut HashMap<BucketKey, Bucket>) {
    if buckets.len() < MAX_BUCKETS {
        return;
    }
    // Evict expired buckets first; if still full, evict the oldest 12.5% by `last_seen`.
    let now = Instant::now();
    buckets.retain(|_, b| now.saturating_duration_since(b.window_started) <= BUCKET_WINDOW);
    if buckets.len() < MAX_BUCKETS {
        return;
    }
    let mut ages: Vec<(Instant, BucketKey)> =
        buckets.iter().map(|(&k, b)| (b.last_seen, k)).collect();
    let drop_count = MAX_BUCKETS / 8;
    ages.select_nth_unstable_by_key(drop_count, |(seen, _)| *seen);
    for &(_, key) in &ages[..drop_count] {
        buckets.remove(&key);
    }
}

pub fn verify_pow(challenge: &str, counter: u64, capabilities: u8, difficulty: u8) -> bool {
    if difficulty == 0 {
        return true;
    }
    let msg = format!("{challenge}:{counter}:{capabilities}");
    let digest = Sha256::digest(msg.as_bytes());
    leading_zero_bits(&digest) >= u32::from(difficulty)
}

#[cfg(test)]
pub fn solve_pow_for_test(challenge: &str, capabilities: u8, difficulty: u8) -> u64 {
    for counter in 0..u64::MAX {
        if verify_pow(challenge, counter, capabilities, difficulty) {
            return counter;
        }
    }
    0
}

fn leading_zero_bits(bytes: &[u8]) -> u32 {
    let mut total = 0u32;
    for &b in bytes {
        if b == 0 {
            total += 8;
        } else {
            total += b.leading_zeros();
            break;
        }
    }
    total
}

fn hmac_sha256(key: &[u8; 32], message: &[u8]) -> [u8; 32] {
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..32 {
        ipad[i] ^= key[i];
        opad[i] ^= key[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hash64(key: &[u8], data: &[u8]) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(key);
    hasher.update([0xff]);
    hasher.update(data);
    let digest = hasher.finalize();
    u64::from_le_bytes(digest[..8].try_into().expect("8B prefix"))
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn load_session_secret() -> [u8; 32] {
    if let Ok(secret) = std::env::var("SPINORAMA_SESSION_SECRET") {
        let trimmed = secret.trim();
        if !trimmed.is_empty() {
            return Sha256::digest(trimmed.as_bytes()).into();
        }
    }
    let mut buf = [0u8; 32];
    #[cfg(unix)]
    if let Ok(mut urandom) = std::fs::File::open("/dev/urandom") {
        use std::io::Read as _;
        if urandom.read_exact(&mut buf).is_ok() {
            return buf;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update((&raw const buf as usize).to_le_bytes());
    buf.copy_from_slice(&hasher.finalize());
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_records(count: usize) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        for idx in 0..count {
            let name = format!("Brand{idx:03} Speaker{idx:03}");
            let pub_date = if idx < 5 { "20261201" } else { "20190101" };
            let record = serde_json::json!({
                "brand": format!("Brand{idx:03}"),
                "model": format!("Speaker{idx:03}"),
                "default_measurement": "asr",
                "measurements": {
                    "asr": {
                        "origin": "ASR",
                        "review_published": pub_date,
                        "pref_rating": { "pref_score": if idx < 5 { 8.0 } else { 3.5 } }
                    }
                }
            });
            map.insert(name, record.to_string());
        }
        map
    }

    fn browser_headers(ip: &str, cookie: Option<&str>, fake: bool) -> HashMap<String, String> {
        let mut h = HashMap::new();
        h.insert("host".into(), "measurements.spinorama.org".into());
        h.insert("x-real-ip".into(), ip.into());
        h.insert(
            "user-agent".into(),
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36".into(),
        );
        if fake {
            h.insert("x-http-proto".into(), "HTTP/1.1".into());
            h.insert("x-ssl-proto".into(), "TLSv1.3".into());
            h.insert("x-ssl-curves".into(), "P-256:P-384".into());
            h.insert("accept-encoding".into(), "gzip, deflate".into());
        } else {
            h.insert("x-http-proto".into(), "HTTP/2.0".into());
            h.insert("x-ssl-proto".into(), "TLSv1.3".into());
            h.insert("x-ssl-curves".into(), "X25519MLKEM768:X25519:P-256".into());
            h.insert("sec-fetch-site".into(), "same-origin".into());
            h.insert("sec-fetch-mode".into(), "cors".into());
            h.insert("sec-ch-ua".into(), "\"Chromium\";v=\"131\"".into());
            h.insert("accept-encoding".into(), "gzip, deflate, br, zstd".into());
            h.insert(
                "referer".into(),
                "https://measurements.spinorama.org/app/".into(),
            );
        }
        if let Some(c) = cookie {
            h.insert("cookie".into(), format!("spin_sid={c}"));
        }
        h
    }

    #[test]
    fn session_pow_roundtrip_and_replay_rejection() {
        let mut detector = Detector::new(&sample_records(10));
        detector.pow_bits = 8; // fast in unit tests
        let headers = browser_headers("198.51.100.10", None, false);
        let challenge_json = detector.issue_challenge(&headers);
        let challenge = challenge_json["challenge"].as_str().unwrap();
        let caps = CAP_HARDWARE_WEBGPU | CAP_COOP_SAB;
        let counter = solve_pow_for_test(challenge, caps, 8);
        let body = serde_json::to_vec(&serde_json::json!({
            "challenge": challenge,
            "counter": counter,
            "capabilities": caps,
        }))
        .unwrap();

        let (token, set_cookie, _) = detector.redeem_challenge(&headers, &body).unwrap();
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("Secure"));
        assert!(
            detector.redeem_challenge(&headers, &body).is_err(),
            "replay of the same PoW challenge must fail"
        );

        let authed = browser_headers("198.51.100.10", Some(&token), false);
        let claims = detector.verify_session(&authed).expect("valid session");
        assert_eq!(claims.capabilities, caps);
    }

    #[test]
    fn normal_wasm_user_browsing_several_speakers_passes() {
        let mut detector = Detector::new(&sample_records(150));
        detector.mode = BotMode::Enforce;
        detector.pow_bits = 6;

        let init_headers = browser_headers("185.159.157.20", None, false);
        let ch = detector.issue_challenge(&init_headers);
        let c_str = ch["challenge"].as_str().unwrap();
        let caps = CAP_HARDWARE_WEBGPU | CAP_COOP_SAB;
        let counter = solve_pow_for_test(c_str, caps, 6);
        let body = serde_json::to_vec(&serde_json::json!({
            "challenge": c_str,
            "counter": counter,
            "capabilities": caps,
        }))
        .unwrap();
        let (token, _, _) = detector.redeem_challenge(&init_headers, &body).unwrap();
        let headers = browser_headers("185.159.157.20", Some(&token), false);

        for idx in [0, 2, 1, 4, 3, 25, 42] {
            let segs = vec![
                "v1".into(),
                "speaker".into(),
                format!("Brand{idx:03} Speaker{idx:03}"),
                "version".into(),
                "asr".into(),
                "measurements".into(),
                "CEA2034".into(),
            ];
            let decision = detector.evaluate(&segs, &HashMap::new(), &headers, false);
            assert!(
                !decision.block,
                "normal user blocked at speaker {idx}: score={}",
                decision.score
            );
            assert!(decision.score < 60);
        }
    }

    #[test]
    fn fake_browser_rotating_vpn_subnets_is_detected_and_blocked() {
        let mut detector = Detector::new(&sample_records(150));
        detector.mode = BotMode::Enforce;
        let ips = [
            "185.159.156.10",
            "193.32.126.22",
            "146.70.99.77",
            "212.102.35.8",
        ];

        let mut blocked_at = None;
        for idx in 10..30 {
            let ip = ips[(idx - 10) / 3 % ips.len()];
            let headers = browser_headers(ip, None, true);
            let segs = vec![
                "v1".into(),
                "speaker".into(),
                format!("Brand{idx:03} Speaker{idx:03}"),
                "version".into(),
                "asr".into(),
                "measurements".into(),
                "CEA2034".into(),
            ];
            let decision = detector.evaluate(&segs, &HashMap::new(), &headers, false);
            if decision.block {
                blocked_at = Some((idx, decision.verdict, decision.score));
                break;
            }
        }
        let (idx, verdict, score) = blocked_at.expect("VPN fake-browser bot must be blocked");
        assert!(idx <= 20, "expected early block, got idx={idx}");
        assert!(score >= 100);
        assert!(matches!(
            verdict,
            "vpn_rotating_scraper" | "fake_browser_scraper"
        ));
    }

    #[test]
    fn canary_speaker_immediately_blocks_cohort() {
        let mut detector = Detector::new(&sample_records(20));
        detector.mode = BotMode::Enforce;
        let headers = browser_headers("203.0.113.55", None, false);
        let segs = vec![
            "v1".into(),
            "speaker".into(),
            DEFAULT_CANARY_SPEAKER.into(),
            "version".into(),
            "asr".into(),
            "measurements".into(),
            "CEA2034".into(),
        ];
        let decision = detector.evaluate(&segs, &HashMap::new(), &headers, false);
        assert!(decision.block);
        assert!(decision.score >= 150);
    }

    #[test]
    fn disallowed_crawlers_and_no_referer_render_fleets_are_blocked_while_static_browsers_pass() {
        let mut detector = Detector::new(&sample_records(120));
        detector.mode = BotMode::Enforce;
        let render_segs = vec!["graph-render".into(), "graph.webp".into()];

        // 1. Commercial / search crawler hitting Disallow'ed /graph-render/ blocks immediately.
        for bot_ua in [
            "WiiMSpeakerInventory",
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
            "Mozilla/5.0 (compatible; ElevenlabsCrawler/1.0)",
        ] {
            let mut h = HashMap::new();
            h.insert("x-real-ip".into(), "38.84.166.48".into());
            h.insert("user-agent".into(), bot_ua.into());
            let mut q = HashMap::new();
            q.insert("speaker".into(), "Brand001 Speaker001".into());
            let d = detector.evaluate(&render_segs, &q, &h, false);
            assert!(d.block, "bot {bot_ua} must be blocked on /graph-render/");
            assert!(d.score >= 120);
        }

        // 2. Real static-website browser (no WASM spin_sid cookie, valid Referer + H2 + Sec-Fetch)
        // browsing 10 speakers via /graph-render/ passes cleanly.
        let mut static_browser = browser_headers("198.51.100.88", None, false);
        static_browser.insert(
            "referer".into(),
            "https://measurements.spinorama.org/speakers/Brand000%20Speaker000/ASR/index_asr.html?static=1".into(),
        );
        for idx in [0, 2, 1, 4, 3, 15, 28, 44, 60, 75] {
            let mut q = HashMap::new();
            q.insert("speaker".into(), format!("Brand{idx:03} Speaker{idx:03}"));
            let d = detector.evaluate(&render_segs, &q, &static_browser, false);
            assert!(
                !d.block,
                "static browser blocked at speaker {idx}: score={}",
                d.score
            );
        }

        // 3. Multi-subnet fake-browser no-Referer /graph-render/ scraper fleet gets blocked.
        let proxy_ips = [
            "100.1.220.54",
            "104.165.180.151",
            "108.171.50.18",
            "146.70.99.77",
        ];
        let mut blocked = false;
        for idx in 10..26 {
            let ip = proxy_ips[(idx - 10) / 3 % proxy_ips.len()];
            let h = browser_headers(ip, None, true); // no Referer, HTTP/1.1, no zstd, no Sec-Fetch
            let mut q = HashMap::new();
            q.insert("speaker".into(), format!("Brand{idx:03} Speaker{idx:03}"));
            if detector.evaluate(&render_segs, &q, &h, false).block {
                blocked = true;
                break;
            }
        }
        assert!(
            blocked,
            "multi-subnet no-Referer /graph-render/ scraper must be blocked"
        );
    }
}
