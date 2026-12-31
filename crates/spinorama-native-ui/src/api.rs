//! Browser-safe adapters for the Spinorama measurement API.

use crate::types::DirectivityPlane;
use base64::Engine as _;
use ndarray::Array1;
use serde_json::Value;
#[cfg(any(test, target_family = "wasm"))]
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone)]
pub struct Curve {
    pub freq: Array1<f64>,
    pub spl: Array1<f64>,
}

#[derive(Debug, Clone)]
pub struct DirectivityCurve {
    pub angle: f64,
    pub freq: Array1<f64>,
    pub spl: Array1<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct DirectivityData {
    pub horizontal: Vec<DirectivityCurve>,
    pub vertical: Vec<DirectivityCurve>,
}

pub(crate) struct AngularPlot {
    pub(crate) curves: Vec<DirectivityCurve>,
    pub(crate) unmeasured: Vec<(f64, f64)>,
}

#[derive(Debug, Clone)]
pub struct ContourPlotData {
    pub freq: Vec<f64>,
    pub angles: Vec<f64>,
    pub spl: Vec<f64>,
    pub freq_count: usize,
    pub angle_count: usize,
}

/// Run requests on Tokio natively and on the browser executor on wasm.
pub struct Runtime {
    #[cfg(not(target_family = "wasm"))]
    inner: tokio::runtime::Runtime,
}

impl Runtime {
    pub fn new() -> Self {
        Self {
            #[cfg(not(target_family = "wasm"))]
            inner: tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("HTTP runtime initialization failed"),
        }
    }

    /// Runs work on Tokio until it finishes or the caller drops the request.
    #[cfg(not(target_family = "wasm"))]
    pub async fn spawn<F>(&self, future: F) -> Result<F::Output, String>
    where
        F: std::future::Future + Send + 'static,
        F::Output: Send + 'static,
    {
        struct AbortOnDrop(tokio::task::AbortHandle);

        impl Drop for AbortOnDrop {
            fn drop(&mut self) {
                self.0.abort();
            }
        }

        let task = self.inner.spawn(future);
        let _abort = AbortOnDrop(task.abort_handle());
        task.await.map_err(|e| e.to_string())
    }

    #[cfg(target_family = "wasm")]
    pub async fn spawn<F: std::future::Future>(&self, future: F) -> Result<F::Output, String> {
        Ok(future.await)
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

async fn get(url: &str) -> Result<Value, String> {
    get_inner(url, None).await.map_err(ApiError::into_message)
}

/// Source of the active API key or app bearer token.
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenSource {
    Env,
    Keyring,
    None,
}

#[cfg(not(target_family = "wasm"))]
const TOKEN_KEYRING_SERVICE: &str = "spinorama";
#[cfg(not(target_family = "wasm"))]
const TOKEN_KEYRING_ACCOUNT: &str = "app-token";

#[cfg(not(target_family = "wasm"))]
fn env_app_token() -> Option<String> {
    std::env::var("SPINORAMA_APP_TOKEN")
        .ok()
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty())
}

#[cfg(not(target_family = "wasm"))]
fn load_initial_token() -> (TokenSource, Option<String>) {
    if let Some(token) = env_app_token() {
        return (TokenSource::Env, Some(token));
    }
    if let Some(token) = keyring::Entry::new(TOKEN_KEYRING_SERVICE, TOKEN_KEYRING_ACCOUNT)
        .and_then(|entry| entry.get_password())
        .ok()
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty())
    {
        return (TokenSource::Keyring, Some(token));
    }
    (TokenSource::None, None)
}

#[cfg(not(target_family = "wasm"))]
fn token_store() -> &'static std::sync::RwLock<(TokenSource, Option<String>)> {
    static TOKEN: std::sync::OnceLock<std::sync::RwLock<(TokenSource, Option<String>)>> =
        std::sync::OnceLock::new();
    TOKEN.get_or_init(|| std::sync::RwLock::new(load_initial_token()))
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn app_token_source() -> TokenSource {
    token_store()
        .read()
        .map(|guard| guard.0)
        .unwrap_or(TokenSource::None)
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn save_app_token(token: &str) -> Result<(), String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("Enter a non-empty API key or app token.".into());
    }
    let entry = keyring::Entry::new(TOKEN_KEYRING_SERVICE, TOKEN_KEYRING_ACCOUNT)
        .map_err(|error| format!("Could not access OS keyring: {error}"))?;
    entry
        .set_password(trimmed)
        .map_err(|error| format!("Could not save API key to OS keyring: {error}"))?;
    if let Ok(mut guard) = token_store().write() {
        *guard = (TokenSource::Keyring, Some(trimmed.to_owned()));
    }
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn clear_app_token() -> Result<(), String> {
    let entry = keyring::Entry::new(TOKEN_KEYRING_SERVICE, TOKEN_KEYRING_ACCOUNT)
        .map_err(|error| format!("Could not access OS keyring: {error}"))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(format!("Could not clear API key from OS keyring: {error}")),
    }
    let fallback = match env_app_token() {
        Some(token) => (TokenSource::Env, Some(token)),
        None => (TokenSource::None, None),
    };
    if let Ok(mut guard) = token_store().write() {
        *guard = fallback;
    }
    Ok(())
}

/// Bearer token for authenticated API calls (`/v1` when an API key is required,
/// and `/v1/app` for licence-restricted `public_api = false` measurements).
/// Provisioned via `SPINORAMA_APP_TOKEN` or the OS keyring entry `spinorama/app-token`.
fn app_token() -> Option<String> {
    #[cfg(target_family = "wasm")]
    {
        None
    }
    #[cfg(not(target_family = "wasm"))]
    {
        token_store().read().ok().and_then(|guard| guard.1.clone())
    }
}

/// GET `path` on the public API; when that fails and a token is provisioned,
/// retry `/v1/{path}` with Bearer auth on HTTP 401 and also retry `/v1/app/{path}`
/// for licence-restricted (`public_api = false`) measurements.
async fn get_path(path: &str) -> Result<Value, String> {
    get_path_response(path)
        .await
        .map_err(ApiError::into_message)
}

#[derive(Debug)]
enum ApiError {
    Http(reqwest::Error),
    Message(String),
}

impl ApiError {
    fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Http(error) if error.status() == Some(reqwest::StatusCode::UNAUTHORIZED))
    }

    fn into_message(self) -> String {
        match self {
            Self::Http(error) => match error.status() {
                Some(status) => format!(
                    "HTTP {} {}",
                    status.as_u16(),
                    status.canonical_reason().unwrap_or("")
                )
                .trim()
                .to_owned(),
                None => error.to_string(),
            },
            Self::Message(message) => message,
        }
    }
}

impl From<reqwest::Error> for ApiError {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error)
    }
}

static WEB_CAPABILITIES: AtomicU8 = AtomicU8::new(1);

/// Records coarse anonymous WebGPU/COOP capability flags from the WASM host page.
pub fn set_web_capabilities(capabilities: u8) {
    WEB_CAPABILITIES.store(capabilities, Ordering::Relaxed);
}

/// Solves the stateless `/v1/session` SHA-256 micro-Proof-of-Work challenge.
/// Caps difficulty at 20 bits so a misconfigured server cannot stall the UI thread.
#[cfg(any(test, target_family = "wasm"))]
pub(crate) fn solve_session_pow(challenge: &str, capabilities: u8, difficulty: u8) -> Option<u64> {
    if difficulty == 0 {
        return Some(0);
    }
    if difficulty > 20 {
        return None;
    }
    let max_iters = 1u64 << (u32::from(difficulty) + 4);
    for counter in 0..max_iters {
        let digest = Sha256::digest(format!("{challenge}:{counter}:{capabilities}").as_bytes());
        let mut zeros = 0u32;
        for &byte in &digest {
            if byte == 0 {
                zeros += 8;
            } else {
                zeros += byte.leading_zeros();
                break;
            }
        }
        if zeros >= u32::from(difficulty) {
            return Some(counter);
        }
    }
    None
}

#[cfg(target_family = "wasm")]
mod wasm_session {
    use super::{WEB_CAPABILITIES, api_url, solve_session_pow};
    use serde_json::Value;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Mutex, OnceLock};
    use std::task::{Context, Poll, Waker};

    enum Gate {
        Idle,
        InFlight(Vec<Waker>),
        Ready,
    }

    fn gate() -> &'static Mutex<Gate> {
        static GATE: OnceLock<Mutex<Gate>> = OnceLock::new();
        GATE.get_or_init(|| Mutex::new(Gate::Idle))
    }

    struct WaitReady;

    impl Future for WaitReady {
        type Output = ();

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            let mut guard = gate().lock().unwrap_or_else(|e| e.into_inner());
            match &mut *guard {
                Gate::Ready | Gate::Idle => Poll::Ready(()),
                Gate::InFlight(wakers) => {
                    if !wakers.iter().any(|w| w.will_wake(cx.waker())) {
                        wakers.push(cx.waker().clone());
                    }
                    Poll::Pending
                }
            }
        }
    }

    /// Lazily establishes the `HttpOnly` `spin_sid` cookie before the first `/v1/`
    /// data call on WASM, coalescing concurrent callers into one handshake.
    pub(super) async fn ensure() {
        let should_run = {
            let mut guard = gate().lock().unwrap_or_else(|e| e.into_inner());
            match &*guard {
                Gate::Ready => return,
                Gate::InFlight(_) => false,
                Gate::Idle => {
                    *guard = Gate::InFlight(Vec::new());
                    true
                }
            }
        };
        if !should_run {
            WaitReady.await;
            return;
        }

        let _ = handshake().await;

        let wakers = {
            let mut guard = gate().lock().unwrap_or_else(|e| e.into_inner());
            let prev = std::mem::replace(&mut *guard, Gate::Ready);
            match prev {
                Gate::InFlight(wakers) => wakers,
                _ => Vec::new(),
            }
        };
        for waker in wakers {
            waker.wake();
        }
    }

    async fn handshake() -> Option<()> {
        let session_url = api_url("session").ok()?;
        let resp = crate::public_http::get(&session_url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        let challenge = body.get("challenge")?.as_str()?;
        let difficulty = u8::try_from(body.get("difficulty")?.as_u64()?).ok()?;
        let capabilities = WEB_CAPABILITIES.load(std::sync::atomic::Ordering::Relaxed);
        let counter = solve_session_pow(challenge, capabilities, difficulty)?;
        let payload = serde_json::json!({
            "challenge": challenge,
            "counter": counter,
            "capabilities": capabilities,
        });
        let _ = crate::public_http::post_json(&session_url, &payload)
            .send()
            .await
            .ok()?;
        Some(())
    }
}

async fn get_path_response(path: &str) -> Result<Value, ApiError> {
    #[cfg(target_family = "wasm")]
    if path != "session" {
        wasm_session::ensure().await;
    }
    let url = api_url(path).map_err(|error| ApiError::Message(error.into()))?;
    match get_inner(&url, None).await {
        Ok(value) => Ok(value),
        Err(public_error) => match app_token() {
            Some(token) => {
                if public_error.is_unauthorized()
                    && let Ok(value) = get_inner(&url, Some(&token)).await
                {
                    return Ok(value);
                }
                let app_url = api_url(&format!("app/{path}"))
                    .map_err(|error| ApiError::Message(error.into()))?;
                get_inner(&app_url, Some(&token))
                    .await
                    .map_err(|_| public_error)
            }
            None => Err(public_error),
        },
    }
}

const MAX_CACHE_ENTRIES: usize = 512;
const MAX_CONCURRENT_REQUESTS: usize = 4;
const MAX_BATCH_NAMES: usize = 32;
#[cfg(not(target_family = "wasm"))]
const MAX_DISK_CACHE_FILES: usize = 256;
#[cfg(not(target_family = "wasm"))]
const MAX_RETRIES: usize = 3;

fn is_cacheable_url(url: &str) -> bool {
    !url.ends_with("/session") && !url.contains("/session?")
}

fn response_cache_key(url: &str, authenticated: bool) -> String {
    if authenticated {
        format!("auth\0{url}")
    } else {
        format!("pub\0{url}")
    }
}

struct LruResponseCache {
    next_tick: u64,
    entries: std::collections::HashMap<String, (u64, Value)>,
}

impl LruResponseCache {
    fn new() -> Self {
        Self {
            next_tick: 0,
            entries: std::collections::HashMap::new(),
        }
    }

    fn get(&mut self, key: &str) -> Option<Value> {
        let tick = self.next_tick;
        self.next_tick = self.next_tick.wrapping_add(1);
        let entry = self.entries.get_mut(key)?;
        entry.0 = tick;
        Some(entry.1.clone())
    }

    fn insert(&mut self, key: String, value: Value) {
        let tick = self.next_tick;
        self.next_tick = self.next_tick.wrapping_add(1);
        if self.entries.len() >= MAX_CACHE_ENTRIES
            && !self.entries.contains_key(&key)
            && let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (stamp, _))| *stamp)
                .map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest);
        }
        self.entries.insert(key, (tick, value));
    }
}

fn response_cache() -> &'static std::sync::Mutex<LruResponseCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<LruResponseCache>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(LruResponseCache::new()))
}

fn cache_get(key: &str) -> Option<Value> {
    response_cache().lock().ok()?.get(key)
}

fn cache_insert(key: String, value: Value) {
    if let Ok(mut cache) = response_cache().lock() {
        cache.insert(key, value);
    }
}

struct InFlightSlot {
    result: Option<Result<Value, String>>,
    wakers: Vec<std::task::Waker>,
}

type InFlightMap =
    std::collections::HashMap<String, std::sync::Arc<std::sync::Mutex<InFlightSlot>>>;

fn in_flight_map() -> &'static std::sync::Mutex<InFlightMap> {
    static MAP: std::sync::OnceLock<std::sync::Mutex<InFlightMap>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

struct InFlightGuard {
    key: String,
    slot: std::sync::Arc<std::sync::Mutex<InFlightSlot>>,
    finished: bool,
}

impl InFlightGuard {
    fn finish(mut self, result: Result<Value, String>) {
        self.finished = true;
        if let Ok(mut map) = in_flight_map().lock() {
            map.remove(&self.key);
        }
        if let Ok(mut slot) = self.slot.lock() {
            slot.result = Some(result);
            for waker in slot.wakers.drain(..) {
                waker.wake();
            }
        }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        if let Ok(mut map) = in_flight_map().lock() {
            map.remove(&self.key);
        }
        if let Ok(mut slot) = self.slot.lock() {
            if slot.result.is_none() {
                slot.result = Some(Err("Request cancelled".to_owned()));
            }
            for waker in slot.wakers.drain(..) {
                waker.wake();
            }
        }
    }
}

struct WaitInFlight(std::sync::Arc<std::sync::Mutex<InFlightSlot>>);

impl std::future::Future for WaitInFlight {
    type Output = Result<Value, String>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(result) = slot.result.clone() {
            std::task::Poll::Ready(result)
        } else {
            if !slot.wakers.iter().any(|w| w.will_wake(cx.waker())) {
                slot.wakers.push(cx.waker().clone());
            }
            std::task::Poll::Pending
        }
    }
}

struct SemaphoreState {
    in_use: usize,
    waiters: std::collections::VecDeque<std::task::Waker>,
}

fn concurrency_semaphore() -> &'static std::sync::Mutex<SemaphoreState> {
    static SEM: std::sync::OnceLock<std::sync::Mutex<SemaphoreState>> = std::sync::OnceLock::new();
    SEM.get_or_init(|| {
        std::sync::Mutex::new(SemaphoreState {
            in_use: 0,
            waiters: std::collections::VecDeque::new(),
        })
    })
}

struct ConcurrencyPermit;

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        let waker = {
            let mut state = concurrency_semaphore()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            state.in_use = state.in_use.saturating_sub(1);
            state.waiters.pop_front()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

struct AcquirePermit;

impl std::future::Future for AcquirePermit {
    type Output = ConcurrencyPermit;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let mut state = concurrency_semaphore()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if state.in_use < MAX_CONCURRENT_REQUESTS {
            state.in_use += 1;
            std::task::Poll::Ready(ConcurrencyPermit)
        } else {
            if !state.waiters.iter().any(|w| w.will_wake(cx.waker())) {
                state.waiters.push_back(cx.waker().clone());
            }
            std::task::Poll::Pending
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn disk_cache_dir() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))?;
    Some(base.join("spinorama").join("http-cache"))
}

#[cfg(not(target_family = "wasm"))]
fn disk_cache_path(key: &str) -> Option<std::path::PathBuf> {
    use sha2::Digest as _;
    let dir = disk_cache_dir()?;
    let digest = format!("{:x}.json", sha2::Sha256::digest(key.as_bytes()));
    Some(dir.join(digest))
}

#[cfg(not(target_family = "wasm"))]
#[derive(serde::Serialize, serde::Deserialize)]
struct DiskCacheEntry {
    etag: Option<String>,
    value: Value,
}

#[cfg(not(target_family = "wasm"))]
fn read_disk_cache(key: &str) -> Option<DiskCacheEntry> {
    let path = disk_cache_path(key)?;
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(not(target_family = "wasm"))]
fn write_disk_cache(key: &str, etag: Option<String>, value: &Value) {
    let Some(path) = disk_cache_path(key) else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let entry = DiskCacheEntry {
        etag,
        value: value.clone(),
    };
    let Ok(bytes) = serde_json::to_vec(&entry) else {
        return;
    };
    let _ = std::fs::write(&path, bytes);
    if let Ok(entries) = std::fs::read_dir(parent) {
        let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let m = e.metadata().ok()?.modified().ok()?;
                Some((m, p))
            })
            .collect();
        if files.len() > MAX_DISK_CACHE_FILES {
            files.sort_by_key(|(m, _)| *m);
            let remove = files.len() - MAX_DISK_CACHE_FILES;
            for (_, p) in files.into_iter().take(remove) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn retry_delay(response: &reqwest::Response, attempt: usize) -> std::time::Duration {
    if let Some(secs) = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        return std::time::Duration::from_secs(secs.clamp(1, 10));
    }
    std::time::Duration::from_millis(500 * (1u64 << attempt.min(3)))
}

async fn fetch_network(
    url: &str,
    token: Option<&str>,
    cache_key: Option<&str>,
) -> Result<Value, ApiError> {
    #[cfg(target_family = "wasm")]
    let _ = cache_key;
    let _permit = AcquirePermit.await;
    #[cfg(not(target_family = "wasm"))]
    let disk_entry = if token.is_none() {
        cache_key.and_then(read_disk_cache)
    } else {
        None
    };
    #[cfg(not(target_family = "wasm"))]
    let cached_etag = disk_entry.as_ref().and_then(|e| e.etag.clone());

    #[cfg(not(target_family = "wasm"))]
    let mut attempt = 0usize;
    let response = loop {
        let mut request = crate::public_http::get(url);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            if let Some(etag) = &cached_etag {
                request = request.header(reqwest::header::IF_NONE_MATCH, etag);
            }
            request = request.timeout(std::time::Duration::from_secs(15));
        }
        let resp = request.send().await?;
        #[cfg(not(target_family = "wasm"))]
        if matches!(
            resp.status(),
            reqwest::StatusCode::TOO_MANY_REQUESTS | reqwest::StatusCode::SERVICE_UNAVAILABLE
        ) && attempt < MAX_RETRIES
        {
            let wait = retry_delay(&resp, attempt);
            attempt += 1;
            tokio::time::sleep(wait).await;
            continue;
        }
        break resp;
    };

    #[cfg(not(target_family = "wasm"))]
    if response.status() == reqwest::StatusCode::NOT_MODIFIED
        && let Some(entry) = disk_entry
    {
        return Ok(entry.value);
    }

    #[cfg(not(target_family = "wasm"))]
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let value: Value = response.error_for_status()?.json().await?;
    // Legacy speaker endpoints can return HTTP 200 with an error instead of data.
    match value.get("error").and_then(Value::as_str) {
        Some(error) => Err(ApiError::Message(error.to_owned())),
        None => {
            #[cfg(not(target_family = "wasm"))]
            if token.is_none()
                && let Some(key) = cache_key
            {
                write_disk_cache(key, etag, &value);
            }
            Ok(value)
        }
    }
}

async fn get_inner(url: &str, token: Option<&str>) -> Result<Value, ApiError> {
    if !is_cacheable_url(url) {
        return fetch_network(url, token, None).await;
    }
    let key = response_cache_key(url, token.is_some());
    if let Some(cached) = cache_get(&key) {
        return Ok(cached);
    }
    let (guard, wait_slot) = {
        let mut map = in_flight_map().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(&key) {
            (None, Some(std::sync::Arc::clone(existing)))
        } else {
            let slot = std::sync::Arc::new(std::sync::Mutex::new(InFlightSlot {
                result: None,
                wakers: Vec::new(),
            }));
            map.insert(key.clone(), std::sync::Arc::clone(&slot));
            (
                Some(InFlightGuard {
                    key: key.clone(),
                    slot,
                    finished: false,
                }),
                None,
            )
        }
    };
    if let Some(slot) = wait_slot {
        return WaitInFlight(slot).await.map_err(ApiError::Message);
    }
    let guard = guard.expect("leader has guard");
    match fetch_network(url, token, Some(&key)).await {
        Ok(value) => {
            cache_insert(key, value.clone());
            guard.finish(Ok(value.clone()));
            Ok(value)
        }
        Err(error) => {
            let message = match &error {
                ApiError::Http(err) => err.to_string(),
                ApiError::Message(msg) => msg.clone(),
            };
            guard.finish(Err(message));
            Err(error)
        }
    }
}

pub const API_BASE_URL: &str = "https://measurements.spinorama.org/v1";
pub const ENV_API_BASE_URL: &str = "SPINORAMA_API_BASE";

#[cfg(not(target_family = "wasm"))]
struct DevEndpoints {
    api: reqwest::Url,
    site: String,
}

#[cfg(not(target_family = "wasm"))]
static DEV_ENDPOINTS: std::sync::OnceLock<Result<Option<DevEndpoints>, &'static str>> =
    std::sync::OnceLock::new();

#[cfg(not(target_family = "wasm"))]
impl DevEndpoints {
    fn parse(value: &str) -> Result<Self, &'static str> {
        const INVALID: &str =
            "expected an HTTP(S) API base URL without credentials, query or fragment";
        let api = reqwest::Url::parse(value.trim()).map_err(|_| INVALID)?;
        if !matches!(api.scheme(), "http" | "https")
            || api.query().is_some()
            || api.fragment().is_some()
            || !api.username().is_empty()
            || api.password().is_some()
        {
            return Err(INVALID);
        }
        let site = format!("{}/", api.origin().ascii_serialization());
        Ok(Self { api, site })
    }

    fn configured() -> Result<Option<&'static Self>, &'static str> {
        DEV_ENDPOINTS
            .get_or_init(|| {
                std::env::var(ENV_API_BASE_URL)
                    .ok()
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| {
                        !value.is_empty() && value.trim_end_matches('/') != API_BASE_URL
                    })
                    .map(Self::parse)
                    .transpose()
            })
            .as_ref()
            .map(Option::as_ref)
            .map_err(|error| *error)
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn set_dev_api_base(value: &str) -> Result<(), &'static str> {
    DEV_ENDPOINTS
        .set(Ok(Some(DevEndpoints::parse(value)?)))
        .map_err(|_| "specified more than once")
}

#[cfg(target_family = "wasm")]
fn web_origin() -> Option<&'static str> {
    static ORIGIN: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ORIGIN
        .get_or_init(|| {
            let origin = web_sys::window()?.location().origin().ok()?;
            let trimmed = origin.trim_end_matches('/');
            (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
                .then(|| trimmed.to_owned())
        })
        .as_deref()
}

pub(crate) fn dev_site() -> Option<&'static str> {
    #[cfg(not(target_family = "wasm"))]
    return DevEndpoints::configured()
        .ok()
        .flatten()
        .map(|e| e.site.as_str());
    #[cfg(target_family = "wasm")]
    {
        let origin = web_origin()?;
        static WEB_SITE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        Some(WEB_SITE.get_or_init(|| format!("{origin}/")).as_str())
    }
}

pub(crate) fn api_base() -> Result<&'static str, &'static str> {
    #[cfg(not(target_family = "wasm"))]
    if let Some(endpoints) = DevEndpoints::configured()? {
        return Ok(endpoints.api.as_str().trim_end_matches('/'));
    }
    #[cfg(target_family = "wasm")]
    if let Some(origin) = web_origin() {
        static WEB_API_BASE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        return Ok(WEB_API_BASE.get_or_init(|| format!("{origin}/v1")).as_str());
    }
    Ok(API_BASE_URL)
}

fn api_url(path: &str) -> Result<String, &'static str> {
    Ok(format!("{}/{path}", api_base()?))
}

pub async fn fetch_versions(speaker: &str) -> Result<Vec<String>, String> {
    let value = get_path(&format!(
        "speaker/{}/versions",
        urlencoding::encode(speaker)
    ))
    .await?;
    serde_json::from_value(value).map_err(|e| e.to_string())
}

pub async fn fetch_available_speakers() -> Result<Vec<String>, String> {
    let value = get_path("speakers").await?;
    serde_json::from_value(value).map_err(|e| e.to_string())
}

fn normalize(mut value: Value) -> Result<Value, String> {
    for _ in 0..4 {
        if value.get("data").and_then(Value::as_array).is_some() {
            return Ok(value);
        }
        value = if let Some(text) = value.as_str() {
            serde_json::from_str(text).map_err(|e| e.to_string())?
        } else if let Some(first) = value.as_array().and_then(|a| a.first()) {
            first.clone()
        } else {
            return Err(format!("No Plotly measurement data: {value}"));
        };
    }
    Err("Measurement JSON nesting is too deep".into())
}

pub async fn fetch_measurement_plot_data(
    speaker: &str,
    version: &str,
    measurement: &str,
) -> Result<Value, String> {
    let path = format!(
        "speaker/{}/version/{}/measurements/{}",
        urlencoding::encode(speaker),
        urlencoding::encode(version),
        urlencoding::encode(measurement)
    );
    normalize(get_path(&path).await?)
}

#[derive(Clone, Copy)]
pub(crate) struct SpeakerPlots<'a> {
    pub(crate) speaker: &'a str,
    pub(crate) version: &'a str,
    pub(crate) public_source: Option<&'a crate::catalog::MeasurementRef>,
    pub(crate) online: bool,
}

impl SpeakerPlots<'_> {
    /// Warms the in-memory and disk cache for multiple measurements using
    /// the batched `?names=` API endpoint so gallery pages make 1 request
    /// per chunk instead of one per graph.
    pub(crate) async fn prefetch_batch(self, names: &[String]) {
        if !self.online || names.is_empty() {
            return;
        }
        let missing: Vec<&str> = names
            .iter()
            .filter_map(|name| {
                let path = format!(
                    "speaker/{}/version/{}/measurements/{}",
                    urlencoding::encode(self.speaker),
                    urlencoding::encode(self.version),
                    urlencoding::encode(name)
                );
                let url = api_url(&path).ok()?;
                let pub_key = response_cache_key(&url, false);
                if cache_get(&pub_key).is_some() {
                    return None;
                }
                if let Ok(app_url) = api_url(&format!("app/{path}"))
                    && cache_get(&response_cache_key(&app_url, true)).is_some()
                {
                    return None;
                }
                Some(name.as_str())
            })
            .collect();
        for chunk in missing.chunks(MAX_BATCH_NAMES) {
            let encoded = chunk
                .iter()
                .map(|name| urlencoding::encode(name))
                .collect::<Vec<_>>()
                .join(",");
            let path = format!(
                "speaker/{}/version/{}/measurements?names={encoded}",
                urlencoding::encode(self.speaker),
                urlencoding::encode(self.version)
            );
            let Ok(public_url) = api_url(&path) else {
                continue;
            };
            let (payload, is_app) = match get_inner(&public_url, None).await {
                Ok(value) => (value, false),
                Err(_) => match app_token() {
                    Some(token) => {
                        let Ok(app_url) = api_url(&format!("app/{path}")) else {
                            continue;
                        };
                        let Ok(value) = get_inner(&app_url, Some(&token)).await else {
                            continue;
                        };
                        (value, true)
                    }
                    None => continue,
                },
            };
            let Some(map) = payload.get("measurements").and_then(Value::as_object) else {
                continue;
            };
            for (name, figure) in map {
                let item_path = format!(
                    "speaker/{}/version/{}/measurements/{}",
                    urlencoding::encode(self.speaker),
                    urlencoding::encode(self.version),
                    urlencoding::encode(name)
                );
                let target_path = if is_app {
                    format!("app/{item_path}")
                } else {
                    item_path
                };
                if let Ok(url) = api_url(&target_path) {
                    let key = response_cache_key(&url, is_app);
                    cache_insert(key.clone(), figure.clone());
                    #[cfg(not(target_family = "wasm"))]
                    if !is_app {
                        let etag = figure
                            .get("metadata")
                            .and_then(|m| m.get("data_version"))
                            .and_then(Value::as_str)
                            .map(|v| format!("\"{v}\""));
                        write_disk_cache(&key, etag, figure);
                    }
                }
            }
        }
    }

    pub(crate) async fn names(self) -> Result<Vec<String>, String> {
        let path = format!(
            "speaker/{}/version/{}/measurements",
            urlencoding::encode(self.speaker),
            urlencoding::encode(self.version)
        );
        let inventory = get_path(&path).await.and_then(|value| {
            serde_json::from_value::<Vec<String>>(value).map_err(|error| error.to_string())
        });
        if inventory.as_ref().is_ok_and(|names| !names.is_empty()) {
            return inventory;
        }
        let Some(reference) = self.public_source else {
            return inventory;
        };
        // The published speaker page lists its reference and corrected plots separately.
        let mut base = reference.clone();
        if let Some(version) = reference.version.strip_suffix("_eq") {
            base.version = version.to_owned();
        }
        let url = crate::links::speaker_url(&base, None);
        let url = crate::public_assets::dev_asset_url(&url).unwrap_or(url);
        let bytes = crate::public_http::download(url, 15).await?;
        let html = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
        Ok(published_graph_names(html, &reference.version))
    }

    pub(crate) async fn measurement(self, measurement: &str) -> Result<Value, String> {
        if !self.online {
            return Err("Connect to load interactive measurements.".into());
        }
        match self.figure(measurement).await {
            Ok(value) => Ok(value),
            Err(error) if measurement == "Early Reflections" => {
                // Digitized spinoramas can publish only the aggregate reflection response.
                let spin = self.figure("CEA2034").await.map_err(|_| error.clone())?;
                early_reflections_from_spin(spin).ok_or(error)
            }
            Err(error) => Err(error),
        }
    }

    async fn figure(self, graph: &str) -> Result<Value, String> {
        match fetch_measurement_plot_data(self.speaker, self.version, graph).await {
            Ok(value) => Ok(value),
            Err(api_error) => {
                let source = self.public_source.ok_or_else(|| api_error.clone())?;
                let url = crate::comparison::figure_url(source, graph, "json");
                let url = crate::public_assets::dev_asset_url(&url).unwrap_or(url);
                match get(&url).await {
                    Ok(value) => normalize(value),
                    Err(_) => Err(api_error),
                }
            }
        }
    }

    pub(crate) async fn contour(self, measurement: &str) -> Result<ContourPlotData, String> {
        contour_plot_data(&self.measurement(measurement).await?)
    }

    pub(crate) async fn directivity(self, plane: DirectivityPlane) -> Result<AngularPlot, String> {
        let measurement = match plane {
            DirectivityPlane::Horizontal => "SPL Horizontal",
            DirectivityPlane::Vertical => "SPL Vertical",
        };
        directivity(&self.measurement(measurement).await?)
    }
}

fn published_graph_names(html: &str, version: &str) -> Vec<String> {
    let mut names = Vec::new();
    for link in html.split("href=\"").skip(1) {
        let Some((href, _)) = link.split_once('"') else {
            continue;
        };
        let Some((dir, file)) = href.split_once('/') else {
            continue;
        };
        if urlencoding::decode(dir).is_ok_and(|dir| dir == version)
            && let Some(stem) = file.strip_suffix(".html")
            && let Ok(name) = urlencoding::decode(stem)
            && !name.contains('/')
            && !names.iter().any(|entry| entry == &name)
        {
            names.push(name.into_owned());
        }
    }
    names
}

fn early_reflections_from_spin(mut spin: Value) -> Option<Value> {
    let trace = spin
        .get_mut("data")?
        .as_array_mut()?
        .iter_mut()
        .find(|trace| {
            trace["name"] == "Early Reflections" && !trace["x"].is_null() && !trace["y"].is_null()
        })?;
    let mut trace = trace.take();
    trace["name"] = "Total Early Reflection".into();
    trace["yaxis"] = "y".into();
    Some(serde_json::json!({
        "data": [trace],
        "layout": {
            "title": {"text": "Early Reflections"},
            "xaxis": spin["layout"]["xaxis"].take(),
            "yaxis": spin["layout"]["yaxis"].take(),
        }
    }))
}

pub(crate) async fn fetch_headphone_plot(
    graph: &crate::headphones::HeadphoneGraph,
    public_figure: bool,
) -> Result<crate::types::PlotData, String> {
    use urlencoding::encode;
    let measurement = graph.view.graph_name(graph.deviation);
    let mut path = format!(
        "headphone/{}/version/{}/measurements/{}",
        encode(&graph.name),
        encode(&graph.version),
        encode(measurement),
    );
    if let Some(eq) = graph.view.eq_key() {
        path.push_str(&format!("?eq={eq}"));
    }
    let payload = match get_path_response(&path).await {
        Ok(value) => value,
        Err(ApiError::Http(error))
            if public_figure && error.status() == Some(reqwest::StatusCode::NOT_FOUND) =>
        {
            let url = graph.url("json");
            let url = crate::public_assets::dev_asset_url(&url).unwrap_or(url);
            get(&url).await?
        }
        Err(error) => return Err(error.into_message()),
    };
    let payload = normalize(payload)?;
    let plot = parse_plot(&payload)?;
    if plot.traces.iter().all(|trace| trace.x.is_empty()) {
        return Err("This headphone figure contains no curves.".into());
    }
    Ok(plot)
}

fn numbers(value: &Value) -> Result<Vec<f64>, String> {
    let values = decode_numbers(value)?;
    if values.iter().any(|v| !v.is_finite()) {
        return Err("Non-finite measurement sample".into());
    }
    Ok(values)
}

fn decode_numbers(value: &Value) -> Result<Vec<f64>, String> {
    let values = if let Some(array) = value.as_array() {
        array
            .iter()
            .map(|v| {
                v.as_f64()
                    .ok_or_else(|| "Non-numeric measurement sample".to_string())
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        let dtype = value["dtype"].as_str().ok_or("Missing typed-array dtype")?;
        let encoded = value["bdata"].as_str().ok_or("Missing typed-array bytes")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|e| e.to_string())?;
        let size = match dtype {
            "f8" => 8,
            "f4" | "i4" | "u4" => 4,
            "i2" | "u2" => 2,
            "i1" | "u1" => 1,
            _ => return Err(format!("Unsupported dtype: {dtype}")),
        };
        if bytes.len() % size != 0 {
            return Err("Truncated typed-array sample".into());
        }
        bytes
            .chunks_exact(size)
            .map(|chunk| match dtype {
                "f8" => f64::from_le_bytes(chunk.try_into().expect("eight-byte chunk")),
                "f4" => f64::from(f32::from_le_bytes(
                    chunk.try_into().expect("four-byte chunk"),
                )),
                "i4" => f64::from(i32::from_le_bytes(
                    chunk.try_into().expect("four-byte chunk"),
                )),
                "u4" => f64::from(u32::from_le_bytes(
                    chunk.try_into().expect("four-byte chunk"),
                )),
                "i2" => f64::from(i16::from_le_bytes(
                    chunk.try_into().expect("two-byte chunk"),
                )),
                "u2" => f64::from(u16::from_le_bytes(
                    chunk.try_into().expect("two-byte chunk"),
                )),
                "i1" => f64::from(chunk[0] as i8),
                "u1" => f64::from(chunk[0]),
                _ => unreachable!("validated dtype"),
            })
            .collect()
    };
    Ok(values)
}

// Plotly scatter nulls are line breaks, not malformed measurement data.
fn line_numbers(value: &Value) -> Result<Vec<f64>, String> {
    if let Some(array) = value.as_array() {
        array
            .iter()
            .map(|sample| {
                if sample.is_null() {
                    Ok(f64::NAN)
                } else {
                    sample
                        .as_f64()
                        .ok_or_else(|| "Non-numeric line sample".to_owned())
                }
            })
            .collect()
    } else {
        let values = decode_numbers(value)?;
        if values.iter().any(|v| v.is_infinite()) {
            return Err("Infinite measurement sample".into());
        }
        Ok(values)
    }
}

/// Maps a Plotly `marker.symbol` name to a d3rs symbol type.
pub fn plotly_symbol(name: &str) -> Option<d3rs::shape::SymbolType> {
    match name {
        "square" => Some(d3rs::shape::SymbolType::Square),
        "diamond" => Some(d3rs::shape::SymbolType::Diamond),
        "cross" => Some(d3rs::shape::SymbolType::Cross),
        "x" => Some(d3rs::shape::SymbolType::Wye),
        "triangle-up" => Some(d3rs::shape::SymbolType::Triangle),
        "triangle-down" => Some(d3rs::shape::SymbolType::TriangleDown),
        "triangle-left" => Some(d3rs::shape::SymbolType::TriangleLeft),
        "triangle-right" => Some(d3rs::shape::SymbolType::TriangleRight),
        "star" => Some(d3rs::shape::SymbolType::Star),
        "circle" => Some(d3rs::shape::SymbolType::Circle),
        _ => None,
    }
}

fn curve(
    trace: &Value,
    decode_spl: fn(&Value) -> Result<Vec<f64>, String>,
) -> Result<Curve, String> {
    let freq = numbers(&trace["x"])?;
    let spl = decode_spl(&trace["y"])?;
    if freq.len() < 2
        || freq.len() != spl.len()
        || freq.iter().any(|f| *f <= 0.0)
        || freq.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("Invalid frequency response grid".into());
    }
    Ok(Curve {
        freq: freq.into(),
        spl: spl.into(),
    })
}

pub fn extract_cea2034_curves_original(
    plot: &Value,
    _measurement: &str,
) -> Result<HashMap<String, Curve>, String> {
    let traces = plot["data"]
        .as_array()
        .ok_or("Missing measurement traces")?;
    let mut curves = HashMap::new();
    for name in [
        "On Axis",
        "Listening Window",
        "Early Reflections",
        "Sound Power",
        "Early Reflections DI",
        "Sound Power DI",
    ] {
        let trace = traces
            .iter()
            .find(|t| t["name"].as_str() == Some(name))
            .ok_or_else(|| format!("Missing {name} curve"))?;
        curves.insert(name.to_string(), curve(trace, line_numbers)?);
    }
    if !curves
        .values()
        .any(|curve| curve.spl.iter().any(|sample| sample.is_finite()))
    {
        return Err("No CEA2034 samples available".into());
    }
    let lw = &curves["Listening Window"];
    let er = &curves["Early Reflections"];
    let sp = &curves["Sound Power"];
    if lw.freq != er.freq || lw.freq != sp.freq {
        return Err("CEA2034 frequency grids differ".into());
    }
    // Same energy-weighted PIR computation as the full native viewer.
    let pir = lw
        .spl
        .iter()
        .zip(&er.spl)
        .zip(&sp.spl)
        .map(|((&l, &e), &s)| {
            10.0 * (0.12 * 10f64.powf(l / 10.0)
                + 0.44 * 10f64.powf(e / 10.0)
                + 0.44 * 10f64.powf(s / 10.0))
            .log10()
        })
        .collect::<Vec<_>>();
    curves.insert(
        "Estimated In-Room Response".into(),
        Curve {
            freq: lw.freq.clone(),
            spl: pir.into(),
        },
    );
    Ok(curves)
}

fn directivity(plot: &Value) -> Result<AngularPlot, String> {
    let traces = plot["data"]
        .as_array()
        .ok_or("Missing directivity traces")?;
    let mut curves = Vec::new();
    let mut unmeasured = Vec::new();
    for trace in traces {
        if trace["name"] == "N/A"
            && trace["mode"] == "none"
            && trace["fill"] == "toself"
            && trace["visible"] != false
            && trace["visible"] != "legendonly"
            && let (Ok(x), Ok(y)) = (line_numbers(&trace["x"]), line_numbers(&trace["y"]))
            && let Some(band) = crate::types::trace::unmeasured_rectangle(&x, &y)
        {
            unmeasured.push(band);
        }
        let name = trace["name"]
            .as_str()
            .unwrap_or("")
            .replace('\u{2212}', "-")
            .replace('°', " ");
        let angle = if name.trim().eq_ignore_ascii_case("ON") {
            Some(0.0)
        } else {
            name.split(|c: char| c.is_whitespace() || "(),:".contains(c))
                .find_map(|s| s.parse::<f64>().ok())
        };
        if let Some(angle) = angle {
            let response = curve(trace, numbers)?;
            curves.push(DirectivityCurve {
                angle,
                freq: response.freq,
                spl: response.spl,
            });
        }
    }
    curves.sort_by(|a, b| a.angle.total_cmp(&b.angle));
    if curves.is_empty() {
        return Err("No angular measurements available".into());
    }
    Ok(AngularPlot { curves, unmeasured })
}

pub async fn fetch_directivity_data(
    speaker: &str,
    version: &str,
) -> Result<DirectivityData, String> {
    let request = SpeakerPlots {
        speaker,
        version,
        public_source: None,
        online: true,
    };
    Ok(DirectivityData {
        horizontal: request
            .directivity(DirectivityPlane::Horizontal)
            .await?
            .curves,
        vertical: request
            .directivity(DirectivityPlane::Vertical)
            .await?
            .curves,
    })
}

/// Parses an angular SPL grid from a measurement figure.
pub(crate) fn contour_plot_data(plot: &Value) -> Result<ContourPlotData, String> {
    let trace = plot["data"]
        .as_array()
        .and_then(|a| a.iter().find(|t| t.get("z").is_some()))
        .ok_or("No contour measurement")?;
    let freq = numbers(&trace["x"])?;
    let angles = numbers(&trace["y"])?;
    let is_monotonic = |axis: &[f64]| {
        axis.windows(2).all(|pair| pair[0] < pair[1])
            || axis.windows(2).all(|pair| pair[0] > pair[1])
    };
    if freq.len() < 2
        || angles.len() < 2
        || freq.iter().any(|&f| f <= 0.0)
        || !is_monotonic(&freq)
        || !is_monotonic(&angles)
    {
        return Err("Contour axes must be ordered and frequencies must be positive".into());
    }
    let spl = if let Some(rows) = trace["z"].as_array()
        && rows
            .first()
            .is_some_and(|row| row.is_array() || row.is_object())
    {
        rows.iter()
            .map(|row| {
                let row = line_numbers(row)?;
                if row.len() != freq.len() {
                    return Err("Contour row width does not match its frequency axis".into());
                }
                Ok::<_, String>(row)
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect()
    } else {
        line_numbers(&trace["z"])?
    };
    let expected_len = freq
        .len()
        .checked_mul(angles.len())
        .ok_or("Contour grid dimensions overflow")?;
    if spl.len() != expected_len {
        return Err("Contour grid dimensions do not match".into());
    }
    Ok(ContourPlotData {
        freq_count: freq.len(),
        angle_count: angles.len(),
        freq,
        angles,
        spl,
    })
}

pub async fn fetch_contour_data(
    speaker: &str,
    version: &str,
    plane: &str,
) -> Result<ContourPlotData, String> {
    let measurement = if plane == "horizontal" {
        "SPL Horizontal Contour"
    } else {
        "SPL Vertical Contour"
    };
    fetch_contour_measurement(speaker, version, measurement).await
}

/// Fetches a named contour measurement (incl. Normalized variants).
pub async fn fetch_contour_measurement(
    speaker: &str,
    version: &str,
    measurement: &str,
) -> Result<ContourPlotData, String> {
    SpeakerPlots {
        speaker,
        version,
        public_source: None,
        online: true,
    }
    .contour(measurement)
    .await
}

fn string_values(value: &Value) -> Vec<String> {
    value.as_array().map_or_default(|items| {
        items
            .iter()
            .map(|v| {
                v.as_str().map_or_else(
                    || v.as_f64().map_or_default(|n| n.to_string()),
                    str::to_string,
                )
            })
            .collect()
    })
}

fn axis_layout(value: &Value) -> crate::types::AxisLayout {
    let title = value
        .pointer("/title/text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let range = value
        .get("range")
        .and_then(Value::as_array)
        .and_then(|r| Some((r.first()?.as_f64()?, r.get(1)?.as_f64()?)));
    let log = value.get("type").and_then(Value::as_str) == Some("log");
    let tick_values = value
        .get("tickvals")
        .and_then(Value::as_array)
        .map_or_default(|items| items.iter().filter_map(Value::as_f64).collect());
    let tick_text = value.get("ticktext").map_or_default(string_values);
    crate::types::AxisLayout {
        title,
        range,
        log,
        tick_values,
        tick_text,
    }
}

fn trace_color(trace: &Value) -> (crate::types::GenericTrace, f32) {
    let mut out = crate::types::GenericTrace::new(crate::types::TraceKind::Scatter, "");
    let mut opacity = trace.get("opacity").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    // Line/marker colour and fill colour are independent in Plotly: a
    // band trace carries both (`line.color` for its outline,
    // `fillcolor` for the zone), so parse them separately instead of
    // stopping at the first colour found.
    for pointer in ["/line/color", "/marker/color"] {
        if let Some(text) = trace.pointer(pointer).and_then(Value::as_str)
            && let Some((color, alpha)) = crate::types::parse_plotly_color(text)
        {
            out.color = color;
            if alpha < 1.0 {
                opacity = alpha;
            }
            break;
        }
    }
    if let Some(text) = trace.pointer("/fillcolor").and_then(Value::as_str)
        && let Some((color, alpha)) = crate::types::parse_plotly_color(text)
    {
        out.fill_color = Some(color);
        if alpha < 1.0 {
            opacity = alpha;
        }
    }
    (out, opacity)
}

/// Parses any Plotly payload into the generic trace model.
///
/// Handles `scatter`, `scatterpolar` (numeric and categorical), `bar`,
/// `contour`/`heatmap`, and `surface` traces, plus layout axes, a
/// secondary y axis, polar radial range, and annotations. All traces are
/// kept in payload order, including fills and slope/zone traces that the
/// specialised CEA2034 extractor drops.
///
/// # Errors
///
/// Returns an error when the payload has no trace array or a trace
/// contains malformed numeric data.
pub fn parse_plot(plot: &Value) -> Result<crate::types::PlotData, String> {
    let plot = normalize(plot.clone())?;
    let traces = plot["data"]
        .as_array()
        .ok_or("Missing measurement traces")?;
    let mut out = crate::types::PlotData::default();
    let layout = plot.get("layout").cloned().unwrap_or(Value::Null);
    out.layout.title = layout
        .pointer("/title/text")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(x) = layout.get("xaxis") {
        out.layout.x_axis = axis_layout(x);
    }
    if let Some(y) = layout.get("yaxis") {
        out.layout.y_axis = axis_layout(y);
    }
    if let Some(y2) = layout.get("yaxis2") {
        out.layout.y_axis2 = Some(axis_layout(y2));
    }
    out.layout.hide_zero_line = layout
        .get("hide_zero_line")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    out.layout.polar_radial_range = layout
        .pointer("/polar/radialaxis/range")
        .and_then(Value::as_array)
        .and_then(|r| Some((r.first()?.as_f64()?, r.get(1)?.as_f64()?)));
    // Subplot cells: Plotly writes one xaxis/yaxis pair per cell
    // (xaxis, xaxis2, ...) with paper domains. Cells only exist when
    // more than one x axis is declared.
    let axis_domain = |axis: &Value| -> (f64, f64) {
        axis.get("domain")
            .and_then(Value::as_array)
            .and_then(|d| Some((d.first()?.as_f64()?, d.get(1)?.as_f64()?)))
            .unwrap_or((0.0, 1.0))
    };
    let mut axis_index = 1usize;
    loop {
        let suffix = if axis_index == 1 {
            String::new()
        } else {
            axis_index.to_string()
        };
        let Some(x_axis) = layout.get(format!("xaxis{suffix}")) else {
            break;
        };
        let y_axis = layout
            .get(format!("yaxis{suffix}"))
            .cloned()
            .unwrap_or(Value::Null);
        out.layout.subplots.push(crate::types::SubplotCell {
            x_domain: axis_domain(x_axis),
            y_domain: axis_domain(&y_axis),
            title: None,
            x_axis: axis_layout(x_axis),
            y_axis: axis_layout(&y_axis),
        });
        axis_index += 1;
    }
    if out.layout.subplots.len() <= 1 {
        out.layout.subplots.clear();
    }

    let mut paper_annotations: Vec<(String, f64, f64)> = Vec::new();
    if let Some(items) = layout.get("annotations").and_then(Value::as_array) {
        for item in items {
            if item.get("visible").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let text = item
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .replace("<br>", " ")
                .replace("<br/>", " ");
            let xref = item.get("xref").and_then(Value::as_str).unwrap_or("");
            let yref = item.get("yref").and_then(Value::as_str).unwrap_or("");
            let (x, y) = (
                item.get("x").and_then(Value::as_f64).unwrap_or(0.0),
                item.get("y").and_then(Value::as_f64).unwrap_or(0.0),
            );
            if xref == "paper" && !out.layout.subplots.is_empty() {
                paper_annotations.push((text, x, y));
            } else {
                let axis_x = |v: f64| {
                    if out.layout.x_axis.log && xref == "x" {
                        10f64.powf(v)
                    } else {
                        v
                    }
                };
                let label = item
                    .get("ax")
                    .and_then(Value::as_f64)
                    .zip(item.get("ay").and_then(Value::as_f64))
                    .filter(|_| item.get("axref").and_then(Value::as_str) == Some("x"))
                    .map(|(x, y)| (axis_x(x), y));
                let color = item
                    .pointer("/font/color")
                    .and_then(Value::as_str)
                    .and_then(crate::types::parse_plotly_color)
                    .map(|c| c.0);
                out.layout.annotations.push(crate::types::Annotation {
                    text,
                    x: axis_x(x),
                    y,
                    label,
                    color,
                    secondary_axis: yref == "y2",
                    figure_relative: [xref, yref]
                        .into_iter()
                        .any(|reference| reference == "paper" || reference.ends_with(" domain")),
                });
            }
        }
    }
    // Subplot titles are paper annotations sitting just above a cell.
    for (text, x, y) in paper_annotations {
        let mut best: Option<(usize, f64)> = None;
        for (index, cell) in out.layout.subplots.iter().enumerate() {
            let center_x = cell.x_domain.0.midpoint(cell.x_domain.1);
            if y < cell.y_domain.1 - 0.02 {
                continue;
            }
            let distance = (center_x - x).abs() + (y - cell.y_domain.1).abs();
            if best.is_none_or(|(_, d)| distance < d) {
                best = Some((index, distance));
            }
        }
        match best {
            Some((index, _)) => out.layout.subplots[index].title = Some(text),
            None => out.layout.annotations.push(crate::types::Annotation {
                text,
                x,
                y,
                figure_relative: true,
                ..Default::default()
            }),
        }
    }
    const PALETTE: [u32; 10] = [
        0x1f77b4, 0xff7f0e, 0x2ca02c, 0xd62728, 0x9467bd, 0x8c564b, 0xe377c2, 0x7f7f7f, 0xbcbd22,
        0x17becf,
    ];
    for (index, trace) in traces.iter().enumerate() {
        let type_name = trace
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("scatter");
        let (mut generic, opacity) = trace_color(trace);
        generic.opacity = opacity;
        generic.name = trace
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        generic.visible = trace
            .get("visible")
            .is_none_or(|v| v.as_bool().unwrap_or(v.as_str() != Some("legendonly")));
        generic.secondary_axis = trace
            .get("yaxis")
            .and_then(Value::as_str)
            .is_some_and(|a| a == "y2");
        if !out.layout.subplots.is_empty() {
            generic.subplot = trace
                .get("xaxis")
                .and_then(Value::as_str)
                .and_then(|axis| axis.strip_prefix('x'))
                .and_then(|digits| {
                    if digits.is_empty() {
                        Some(1usize)
                    } else {
                        digits.parse().ok()
                    }
                })
                .unwrap_or(1)
                .saturating_sub(1)
                .min(out.layout.subplots.len() - 1);
        }
        generic.show_legend = trace
            .get("showlegend")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        generic.stroke_width = trace
            .pointer("/line/width")
            .and_then(Value::as_f64)
            .unwrap_or(2.0) as f32;
        generic.dash = trace
            .pointer("/line/dash")
            .and_then(Value::as_str)
            .map(str::to_string);
        generic.marker_size = trace
            .pointer("/marker/size")
            .and_then(Value::as_f64)
            .unwrap_or(5.0) as f32;
        generic.mode = match trace.get("mode").and_then(Value::as_str) {
            Some("markers") => crate::types::TraceMode::Markers,
            Some("lines+markers") => crate::types::TraceMode::LinesMarkers,
            Some("none") => crate::types::TraceMode::None,
            _ => crate::types::TraceMode::Lines,
        };
        generic.fill = match trace.get("fill").and_then(Value::as_str) {
            Some("tozeroy") => Some(crate::types::TraceFill::ToZeroY),
            Some("tonexty") => Some(crate::types::TraceFill::ToNextY),
            Some("toself") => Some(crate::types::TraceFill::ToSelf),
            _ => None,
        };
        generic.marker_symbol = trace
            .pointer("/marker/symbol")
            .and_then(Value::as_str)
            .and_then(plotly_symbol);
        if trace.pointer("/line/color").is_none() && trace.pointer("/marker/color").is_none() {
            generic.color = d3rs_color_from_hex(PALETTE[index % PALETTE.len()]);
        }
        match type_name {
            "bar" => {
                generic.kind = crate::types::TraceKind::Bar;
                generic.categories = string_values(&trace["x"]);
                generic.y = numbers(&trace["y"]).unwrap_or_default();
                if generic.categories.is_empty() {
                    // Horizontal bars: categories on y, values on x.
                    generic.categories = string_values(&trace["y"]);
                    generic.y = numbers(&trace["x"]).unwrap_or_default();
                }
            }
            "scatterpolar" => {
                let theta_strings = string_values(&trace["theta"]);
                let numeric_theta = numbers(&trace["theta"]).unwrap_or_default();
                generic.r = numbers(&trace["r"]).unwrap_or_default();
                if numeric_theta.len() == generic.r.len() && !generic.r.is_empty() {
                    generic.kind = crate::types::TraceKind::ScatterPolar;
                    generic.theta = numeric_theta;
                } else {
                    generic.kind = crate::types::TraceKind::ScatterPolarCategorical;
                    generic.categories = theta_strings;
                }
            }
            "contour" | "heatmap" => {
                generic.kind = crate::types::TraceKind::Contour;
                generic.x = numbers(&trace["x"]).unwrap_or_default();
                generic.y = numbers(&trace["y"]).unwrap_or_default();
                if let Ok(parsed) = contour_plot_data(&plot) {
                    generic.z = parsed.spl;
                }
            }
            "surface" => {
                generic.kind = crate::types::TraceKind::Surface;
                generic.x = numbers(&trace["x"]).unwrap_or_default();
                generic.y = numbers(&trace["y"]).unwrap_or_default();
            }
            _ => {
                generic.kind = crate::types::TraceKind::Scatter;
                generic.x = line_numbers(&trace["x"]).unwrap_or_default();
                generic.y = line_numbers(&trace["y"]).unwrap_or_default();
                if generic.secondary_axis && generic.is_phase() {
                    generic.phase = trace
                        .pointer("/meta/spinorama_phase")
                        .and_then(parse_phase_samples)
                        .map(Arc::new);
                }
            }
        }
        out.traces.push(generic);
    }
    if out
        .traces
        .iter()
        .any(|trace| trace.secondary_axis && trace.is_phase())
    {
        let axis = out.layout.y_axis2.get_or_insert_default();
        if axis.title.is_empty() {
            axis.title = "Phase (deg)".into();
        }
    }
    Ok(out)
}

fn parse_phase_samples(value: &Value) -> Option<crate::types::trace::PhaseSamples> {
    let frequency = numbers(value.get("freq")?).ok()?;
    let measured = line_numbers(value.get("measured")?).ok()?;
    let corrected = line_numbers(value.get("corrected")?).ok()?;
    if frequency.len() != measured.len()
        || frequency.len() != corrected.len()
        || frequency.first().is_none_or(|first| *first <= 0.0)
        || !frequency.windows(2).all(|pair| pair[0] < pair[1])
        || measured
            .iter()
            .filter(|sample| sample.is_finite())
            .nth(1)
            .is_none()
        || corrected
            .iter()
            .filter(|sample| sample.is_finite())
            .nth(1)
            .is_none()
    {
        return None;
    }
    Some(crate::types::trace::PhaseSamples {
        frequency,
        measured,
        corrected,
        delay_seconds: value.get("delay_seconds").and_then(Value::as_f64),
    })
}

fn d3rs_color_from_hex(hex: u32) -> d3rs::color::D3Color {
    d3rs::color::D3Color::from_hex(hex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_gallery_inventory_keeps_the_selected_version() {
        let html = r#"<a href="eac/CEA2034.html"><a href="eac/Early%20Reflections.html">
                      <a href="eac_eq/CEA2034.html"><a href="eac/license.txt">
                      <a href="../index_eac.html">"#;
        assert_eq!(
            published_graph_names(html, "eac"),
            ["CEA2034", "Early Reflections"]
        );
        assert_eq!(published_graph_names(html, "eac_eq"), ["CEA2034"]);
        assert!(published_graph_names(html, "asr").is_empty());
    }

    #[test]
    fn reflections_keep_only_the_measured_sum_and_primary_axes() {
        let spin = json!({
            "layout": {"xaxis": {"type": "log"}, "yaxis": {"title": {"text": "SPL (dB)"}},
                       "yaxis2": {}, "annotations": [{}]},
            "data": [
                {"name":"Early Reflections DI", "x":[100, 200], "y":[0, 2]},
                {"name":"Early Reflections slope", "x":[100, 200], "y":[0, -1]},
                {"name":"Early Reflections", "x":[100, 200], "y":[-3.5, -1.75]}
            ]
        });
        let plot = parse_plot(&early_reflections_from_spin(spin).unwrap()).unwrap();
        assert_eq!(plot.traces.len(), 1);
        assert_eq!(plot.traces[0].x, [100.0, 200.0]);
        assert_eq!(plot.traces[0].y, [-3.5, -1.75]);
        assert_eq!(plot.traces[0].name, "Total Early Reflection");
        assert!(!plot.traces[0].secondary_axis);
        assert!(plot.layout.y_axis2.is_none());
        assert!(plot.logarithmic_x());
        assert!(
            early_reflections_from_spin(json!({"data":[{"name":"Early Reflections DI"}]}))
                .is_none()
        );
    }

    #[test]
    #[ignore = "reads a public measurement from spinorama.org"]
    fn cambridge_eac_reflections_load_as_measurement_data() {
        let reference = crate::catalog::MeasurementRef {
            speaker: "Cambridge Audio LR S".into(),
            origin: "ErinsAudioCorner".into(),
            version: "eac".into(),
        };
        let source = SpeakerPlots {
            speaker: &reference.speaker,
            version: &reference.version,
            online: true,
            public_source: Some(&reference),
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let names = runtime.block_on(source.names()).unwrap();
        assert!(names.iter().any(|name| name == "CEA2034"), "{names:?}");
        let value = runtime
            .block_on(source.measurement("Early Reflections"))
            .unwrap();
        let plot = parse_plot(&value).unwrap();
        let total = plot
            .traces
            .iter()
            .find(|trace| trace.name == "Total Early Reflection")
            .unwrap();
        assert!(total.x.len() > 100 && total.x.len() == total.y.len());
        assert!(total.x.iter().all(|value| value.is_finite()));
        assert!(total.y.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn phase_null_samples_preserve_plot_gaps() {
        let plot = serde_json::json!({"data": [{"name": "Phase (deg)", "type": "scatter",
            "x": [100.0, 200.0, 200.0], "y": [-170.0, null, 170.0], "yaxis": "y2"}],
            "layout": {"yaxis2": {"range": [-180.0, 360.0], "title": {"text": "Phase (deg)"}}}});
        let parsed = parse_plot(&plot).unwrap();
        assert_eq!(parsed.traces[0].y.len(), 3);
        assert!(parsed.traces[0].y[1].is_nan());
        assert!(parsed.traces[0].secondary_axis);
    }

    #[test]
    fn phase_options_keep_wrap_crossings_out_of_cursor_interpolation() {
        use crate::types::trace::PhaseControls;
        use crate::types::{GraphDisplayOptions, apply_display_options};

        let mut payload = json!({"data": [{
            "name": "Phase (deg)", "x": [100, 200, 300, 400, 500],
            "y": [-100, -100, null, -100, -100], "yaxis": "y2",
            "meta": {"spinorama_phase": {
                "freq": [100, 200, 300, 400, 500],
                "measured": [-172, -244, null, -388, -460],
                "corrected": [-100, -100, null, -100, -100],
                "delay_seconds": 0.002
            }}
        }], "layout": {"yaxis2": {
            "range": [-180, 360], "title": {"text": "Phase (deg; 2.00 ms delay removed)"}
        }}});
        let plot = parse_plot(&payload).unwrap();
        let phase = PhaseControls::for_plots([&plot]);
        assert!(phase.show && phase.wrap && phase.remove_delay);
        let options = GraphDisplayOptions::default();
        let corrected = apply_display_options(&plot, &options);
        assert_eq!(
            corrected.traces[0].sample_at(200.0, true),
            Some((-100.0, true))
        );
        let measured = GraphDisplayOptions {
            phase_remove_delay: false,
            ..options
        };
        let wrapped = apply_display_options(&plot, &measured);
        assert_eq!(wrapped.traces[0].phase_wraps.len(), 1);
        assert!((100.0..200.0).contains(&wrapped.traces[0].phase_wraps[0]));
        assert!(corrected.traces[0].phase_wraps.is_empty());
        assert_eq!(
            wrapped.traces[0].sample_at(100.0, true),
            Some((-172.0, true))
        );
        assert_eq!(
            wrapped.traces[0].sample_at(200.0, true),
            Some((116.0, true))
        );
        assert_eq!(wrapped.traces[0].sample_at(150.0, true), None);
        assert_eq!(wrapped.traces[0].sample_at(350.0, true), None);
        let unwrapped = apply_display_options(
            &plot,
            &GraphDisplayOptions {
                phase_wrap: false,
                ..measured
            },
        );
        assert_eq!(
            unwrapped.traces[0].sample_at(200.0, true),
            Some((-244.0, true))
        );
        assert_eq!(
            unwrapped.traces[0].sample_at(500.0, true),
            Some((-460.0, true))
        );
        assert!(unwrapped.traces[0].sample_at(150.0, true).is_some());
        let axis = unwrapped.layout.y_axis2.unwrap();
        assert_eq!(axis.range, None);
        assert_eq!(axis.title, "Phase (deg)");
        assert_eq!(plot.traces[0].sample_at(200.0, true), Some((-100.0, true)));

        payload["data"][0]["meta"]["spinorama_phase"]["delay_seconds"] = Value::Null;
        let no_delay = parse_plot(&payload).unwrap();
        let phase = PhaseControls::for_plots([&no_delay]);
        assert!(phase.wrap && !phase.remove_delay);

        payload["data"][0]["meta"] = Value::Null;
        payload["layout"] = Value::Null;
        let legacy = parse_plot(&payload).unwrap();
        let phase = PhaseControls::for_plots([&plot, &legacy]);
        assert!(phase.show && !phase.wrap && !phase.remove_delay);
        assert_eq!(legacy.layout.y_axis2.as_ref().unwrap().title, "Phase (deg)");
        assert_eq!(
            apply_display_options(&legacy, &measured).traces[0].sample_at(200.0, true),
            Some((-100.0, true))
        );
    }

    #[test]
    fn real_api_fixture_preserves_samples_and_energy_weighted_pir() {
        let plot: Value =
            serde_json::from_str(include_str!("../tests/fixtures/kef-r3-asr-cea2034.json"))
                .unwrap();
        let curves = extract_cea2034_curves_original(&plot, "CEA2034").unwrap();
        assert_eq!(curves.len(), 7);
        let lw = &curves["Listening Window"];
        let er = &curves["Early Reflections"];
        let sp = &curves["Sound Power"];
        assert!(lw.freq.len() > 100);
        let expected = 10.0
            * (0.12 * 10f64.powf(lw.spl[20] / 10.0)
                + 0.44 * 10f64.powf(er.spl[20] / 10.0)
                + 0.44 * 10f64.powf(sp.spl[20] / 10.0))
            .log10();
        assert!((curves["Estimated In-Room Response"].spl[20] - expected).abs() < 1e-10);
        assert_eq!(curves["On Axis"].freq, lw.freq);
    }

    #[test]
    fn cea2034_keeps_missing_samples_in_the_response_and_predicted_in_room_curves() {
        let traces = [
            "On Axis",
            "Listening Window",
            "Early Reflections",
            "Sound Power",
            "Early Reflections DI",
            "Sound Power DI",
        ]
        .map(|name| {
            let spl = if name == "Sound Power" {
                json!([70, null, 80])
            } else {
                json!([70, 75, 80])
            };
            json!({"name": name, "x": [100, 1000, 10000], "y": spl})
        });
        let mut plot = json!({"data": traces});
        let curves = extract_cea2034_curves_original(&plot, "CEA2034").unwrap();
        let sound_power = &curves["Sound Power"];
        let in_room = &curves["Estimated In-Room Response"];
        assert_eq!(
            sound_power.freq.as_slice().unwrap(),
            &[100.0, 1000.0, 10000.0]
        );
        for curve in [sound_power, in_room] {
            assert!((curve.spl[0] - 70.0).abs() < 1e-10);
            assert!(curve.spl[1].is_nan());
            assert!((curve.spl[2] - 80.0).abs() < 1e-10);
        }
        assert_eq!(curves["On Axis"].spl[1], 75.0);

        for trace in plot["data"].as_array_mut().unwrap() {
            trace["y"] = json!([null, null, null]);
        }
        assert!(extract_cea2034_curves_original(&plot, "CEA2034").is_err());
    }

    #[test]
    fn api_wrappers_and_plain_angular_arrays_are_supported() {
        let plot = json!({"data": [
            {"name": "10°", "x": [100, 1000], "y": [1, 2]},
            {"name": "−10°", "x": [100, 1000], "y": [3, 4]},
            {"name": "ON", "x": [100, 1000], "y": [5, 6]},
            {"name":"N/A", "mode":"none", "fill":"toself",
             "x":[20,125,125,20], "y":[-45,-45,5,5]}
        ]});
        for wrapped in [
            plot.clone(),
            json!(plot.to_string()),
            json!([plot.to_string()]),
        ] {
            let plot = directivity(&normalize(wrapped).unwrap()).unwrap();
            let curves = plot.curves;
            assert_eq!(
                curves.iter().map(|c| c.angle).collect::<Vec<_>>(),
                [-10.0, 0.0, 10.0]
            );
            assert_eq!(curves[1].spl[1], 6.0);
            assert_eq!(plot.unmeasured, [(20.0, 125.0)]);
        }
    }

    #[test]
    fn malformed_grids_and_truncated_typed_arrays_are_rejected() {
        numbers(&json!({"dtype": "f8", "bdata": "AA=="})).unwrap_err();
        curve(&json!({"x": [100, 10], "y": [1, 2]}), line_numbers).unwrap_err();
        curve(&json!({"x": [100, 1000], "y": [1]}), line_numbers).unwrap_err();
        contour_plot_data(&json!({"data": [{"x": [100, 1000], "y": [-10, 10], "z": [[1, 2]]}]}))
            .unwrap_err();
    }

    #[test]
    fn contour_grid_keeps_angle_major_order() {
        let data = contour_plot_data(
            &json!({"data": [{"x": [100, 1000], "y": [-10, 10], "z": [[1, 2], [3, 4]]}]}),
        )
        .unwrap();
        assert_eq!(data.spl, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!((data.angle_count, data.freq_count), (2, 2));
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn requests_are_anonymous() {
        use std::io::{BufRead, BufReader, Write};
        use std::sync::mpsc;
        let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(listener) => listener,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                eprintln!("skipping local API socket test: local bind is not permitted");
                return;
            }
            Err(error) => panic!("bind: {error}"),
        };
        let addr = listener.local_addr().expect("addr");
        let (tx, rx) = mpsc::channel::<Vec<String>>();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
            let mut headers = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("read line");
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                headers.push(line.trim().to_string());
            }
            tx.send(headers).expect("send headers");
            let body = "{}";
            write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .expect("write response");
        });
        let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
        let url = format!("http://{addr}/v1/speakers");
        runtime.block_on(get(&url)).expect("anonymous request");
        let anon = rx.recv().expect("anon headers");
        assert!(
            !anon
                .iter()
                .any(|h| h.to_ascii_lowercase().starts_with("authorization:")),
            "unexpected Authorization header in {anon:?}"
        );
    }

    #[test]
    fn parse_plot_keeps_fills_secondary_annotations_and_order() {
        let plot = json!({
            "data": [
                {"type":"scatter","name":"zone","x":[100,1000],"y":[5,5],"fill":"tozeroy","fillcolor":"rgba(255,0,0,0.2)","line":{"color":"#ff0000"}},
                {"type":"scatter","name":"main","x":[100,1000],"y":[1,2],"yaxis":"y2","line":{"color":"rgb(0,128,0)","dash":"dash","width":3}},
                {"type":"bar","name":"bars","x":["a","b"],"y":[3,4]},
                {"type":"scatterpolar","name":"radar","theta":[0,90],"r":[-5,-10]},
                {"type":"scatterpolar","name":"spider","theta":["bass","treble"],"r":[1,2]}
            ],
            "layout": {
                "title":{"text":"T"},
                "xaxis":{"title":{"text":"Frequency (Hz)"},"type":"log"},
                "yaxis":{"title":{"text":"SPL (dB)"},"range":[-40,10]},
                "yaxis2":{"title":{"text":"DI (dB)"}},
                "annotations":[{"text":"note","x":1000,"y":2}]
            }
        });
        let data = parse_plot(&plot).unwrap();
        assert_eq!(data.traces.len(), 5);
        assert_eq!(data.traces[0].fill, Some(crate::types::TraceFill::ToZeroY));
        assert!(data.traces[1].secondary_axis);
        assert_eq!(data.traces[2].kind, crate::types::TraceKind::Bar);
        assert_eq!(data.traces[2].categories, ["a", "b"]);
        assert_eq!(data.traces[3].kind, crate::types::TraceKind::ScatterPolar);
        assert_eq!(
            data.traces[4].kind,
            crate::types::TraceKind::ScatterPolarCategorical
        );
        assert_eq!(data.layout.annotations[0].text, "note");
        assert!(data.layout.x_axis.log);
    }

    #[test]
    fn parse_plot_reads_hide_zero_line() {
        let with_flag = json!({
            "data": [{"type":"scatter","name":"main","x":[100,1000],"y":[1,2]}],
            "layout": {"hide_zero_line": true}
        });
        assert!(parse_plot(&with_flag).unwrap().layout.hide_zero_line);
        let without_flag = json!({
            "data": [{"type":"scatter","name":"main","x":[100,1000],"y":[1,2]}],
            "layout": {}
        });
        assert!(!parse_plot(&without_flag).unwrap().layout.hide_zero_line);
    }

    #[test]
    fn parse_plot_preserves_axis_bound_callouts_and_helper_legend_visibility() {
        let value = serde_json::json!({
            "data": [{"type":"scatter", "name":"Sound Power DI slope", "x":[100,12000],
                "y":[0,4], "yaxis":"y2", "showlegend":false}],
            "layout": {"xaxis":{"type":"log"}, "annotations":[
                {"text":"0.94 db/oct sm 0.74", "x":4.0, "y":8.0, "xref":"x", "yref":"y2",
                    "ax":3.5, "ay":12.0, "axref":"x", "font":{"color":"#000000"}},
                {"text":"hidden", "x":3.0, "y":1.0, "visible":false},
                {"text":"Figure note", "x":0.5, "y":1.0, "xref":"paper", "yref":"y domain"}
            ]}
        });
        let plot = parse_plot(&value).unwrap();
        assert!(!plot.traces[0].show_legend);
        assert_eq!(plot.layout.annotations.len(), 2);
        let annotation = &plot.layout.annotations[0];
        assert_eq!(annotation.x, 10000.0);
        assert!(annotation.secondary_axis);
        assert!(!annotation.figure_relative);
        assert!(plot.layout.annotations[1].figure_relative);
        let (x, y) = annotation.label.unwrap();
        assert!((x - 10f64.powf(3.5)).abs() < 1e-9);
        assert_eq!(y, 12.0);
        assert_eq!(annotation.color, Some(d3rs::color::D3Color::from_hex(0)));
    }

    #[test]
    fn surface_colors_match_contour_colors() {
        let colormap = crate::types::Colormap::Spinorama;
        let surface = colormap.surface_colormap();
        let stops = [
            0x0000a8, 0x0000c8, 0x004aff, 0x0098ff, 0x4affa1, 0xa1ff4a, 0xffff00, 0xea9f00,
            0xff4a00, 0xde4a00, 0xfd0e0d,
        ];
        for (index, hex) in stops.into_iter().enumerate() {
            let expected = d3rs::color::D3Color::from_hex(hex);
            let (r, g, b) = surface.color_at(index as f32 / 10.0);
            assert!((r - expected.r).abs() < 1e-6);
            assert!((g - expected.g).abs() < 1e-6);
            assert!((b - expected.b).abs() < 1e-6);
        }
        use crate::types::Colormap;
        let rgb8 = |color: d3rs::color::D3Color| {
            [color.r, color.g, color.b].map(|channel| (channel * 255.0).round() as u8)
        };
        for (palette, low, high) in [
            (Colormap::Spinorama, 0x0000a8, 0xfd0e0d),
            (Colormap::Viridis, 0x440154, 0xfde725),
            (Colormap::Plasma, 0x0d0887, 0xf0f921),
            (Colormap::Magma, 0x000004, 0xfcfdbf),
            (Colormap::Inferno, 0x000004, 0xfcffa4),
            (Colormap::Heat, 0x0571b0, 0xca0020),
            (Colormap::Coolwarm, 0x3b4cc0, 0xb40426),
        ] {
            let contour = palette.color_scale();
            let surface = palette.surface_colormap();
            assert_eq!(
                rgb8(contour(0.0)),
                rgb8(d3rs::color::D3Color::from_hex(low))
            );
            assert_eq!(
                rgb8(contour(1.0)),
                rgb8(d3rs::color::D3Color::from_hex(high))
            );
            for sample in -10..=110 {
                let t = f64::from(sample) / 100.0;
                let expected = contour(t);
                let (r, g, b) = surface.color_at(t as f32);
                assert!((r - expected.r).abs() < 1e-6, "{palette:?} at {t}");
                assert!((g - expected.g).abs() < 1e-6, "{palette:?} at {t}");
                assert!((b - expected.b).abs() < 1e-6, "{palette:?} at {t}");
            }
        }
    }

    #[test]
    fn spinorama_colormap_matches_python_stops() {
        let scale = crate::types::Colormap::Spinorama.color_scale();
        let low = scale(0.0);
        assert!((low.b - 168.0 / 255.0_f32).abs() < 1e-6 && low.r == 0.0 && low.g == 0.0);
        let high = scale(1.0);
        assert!(
            (high.r - 253.0 / 255.0_f32).abs() < 1e-6
                && (high.g - 14.0 / 255.0_f32).abs() < 1e-6
                && (high.b - 13.0 / 255.0_f32).abs() < 1e-6,
            "high stop: {high:?}"
        );
        assert_eq!(
            crate::types::Colormap::default(),
            crate::types::Colormap::Spinorama
        );
    }

    #[test]
    fn parse_plot_keeps_distinct_line_and_fill_colors() {
        // Band traces carry both an outline colour and a zone colour;
        // the fill colour must survive parsing even when a line colour
        // is present (spinorama's ±dB zones).
        let plot = json!({
            "data": [
                {"type":"scatter","name":"Band ±3dB","x":[20,20000,20000,20],"y":[3,3,-3,-3],"fill":"toself","fillcolor":"#E2F705","opacity":0.25,"line":{"color":"#0000ff"}}
            ],
            "layout": {"xaxis":{"type":"log"},"yaxis":{"range":[-45,5]}}
        });
        let data = parse_plot(&plot).unwrap();
        let trace = &data.traces[0];
        assert_eq!(trace.fill, Some(crate::types::TraceFill::ToSelf));
        assert_eq!(
            trace.fill_color,
            Some(d3rs::color::D3Color::rgb(0xE2, 0xF7, 0x05))
        );
        assert_eq!(trace.color, d3rs::color::D3Color::rgb(0, 0, 0xFF));
        assert!((trace.opacity - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn parses_subplot_cells_traces_and_titles() {
        let plot = json!({
            "data": [
                {"type": "scatter", "name": "eq", "x": [100.0, 1000.0], "y": [1.0, 2.0], "xaxis": "x", "yaxis": "y"},
                {"type": "scatter", "name": "target", "x": [100.0, 1000.0], "y": [0.0, 1.0], "xaxis": "x2", "yaxis": "y2"},
                {"type": "bar", "name": "err", "x": ["-1-0", "0-1"], "y": [3.0, 7.0], "xaxis": "x3", "yaxis": "y3"},
                {"type": "scatter", "name": "spin", "x": [100.0, 1000.0], "y": [80.0, 85.0], "xaxis": "x4", "yaxis": "y4"}
            ],
            "layout": {
                "title": {"text": "Sheet"},
                "xaxis": {"domain": [0.0, 0.48], "type": "log"},
                "yaxis": {"domain": [0.55, 1.0]},
                "xaxis2": {"domain": [0.52, 1.0], "type": "log"},
                "yaxis2": {"domain": [0.55, 1.0]},
                "xaxis3": {"domain": [0.0, 0.48]},
                "yaxis3": {"domain": [0.0, 0.45]},
                "xaxis4": {"domain": [0.52, 1.0], "type": "log"},
                "yaxis4": {"domain": [0.0, 0.45]},
                "annotations": [
                    {"text": "PEQ details", "x": 0.24, "y": 1.0, "xref": "paper", "yref": "paper", "showarrow": false},
                    {"text": "PEQ v.s. Target", "x": 0.76, "y": 1.0, "xref": "paper", "yref": "paper", "showarrow": false},
                    {"text": "Histogram", "x": 0.24, "y": 0.45, "xref": "paper", "yref": "paper", "showarrow": false},
                    {"text": "Spin", "x": 0.76, "y": 0.45, "xref": "paper", "yref": "paper", "showarrow": false}
                ]
            }
        });
        let data = parse_plot(&plot).unwrap();
        assert_eq!(data.layout.subplots.len(), 4);
        assert_eq!(
            data.layout.subplots[0].title.as_deref(),
            Some("PEQ details")
        );
        assert_eq!(
            data.layout.subplots[1].title.as_deref(),
            Some("PEQ v.s. Target")
        );
        assert_eq!(data.layout.subplots[2].title.as_deref(), Some("Histogram"));
        assert_eq!(data.layout.subplots[3].title.as_deref(), Some("Spin"));
        assert_eq!(data.traces[0].subplot, 0);
        assert_eq!(data.traces[1].subplot, 1);
        assert_eq!(data.traces[2].subplot, 2);
        assert_eq!(data.traces[2].kind, crate::types::TraceKind::Bar);
        assert_eq!(data.traces[3].subplot, 3);
        assert!(data.layout.annotations.is_empty());
        assert!(data.layout.subplots[0].x_axis.log);
    }

    #[test]
    fn real_contour_fixture_decodes_signed_integer_angles() {
        let plot: Value =
            serde_json::from_str(include_str!("../tests/fixtures/kef-r3-asr-contour.json"))
                .unwrap();
        let data = contour_plot_data(&plot).unwrap();
        assert_eq!(data.angles.first(), Some(&-180.0));
        assert_eq!(data.angles.last(), Some(&180.0));
        assert_eq!(data.spl.len(), data.angle_count * data.freq_count);
        assert!(data.freq_count > 100);
    }

    #[test]
    fn contour_plot_data_rejects_mismatched_grid_dimensions() {
        let plot = serde_json::json!({
            "data": [{
                "type": "contour",
                "x": [100.0, 1000.0, 10000.0],
                "y": [-30.0, 0.0, 30.0],
                "z": [1.0, 2.0, 3.0, 4.0]
            }]
        });
        let err = contour_plot_data(&plot).unwrap_err();
        assert_eq!(err, "Contour grid dimensions do not match");
    }

    #[test]
    fn api_base_defaults_to_measurements_host() {
        assert_eq!(API_BASE_URL, "https://measurements.spinorama.org/v1");
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn save_app_token_rejects_blank_input() {
        assert!(save_app_token("   ").is_err());
    }

    #[test]
    fn solve_session_pow_satisfies_difficulty_and_rejects_excessive_caps() {
        set_web_capabilities(5);
        assert_eq!(WEB_CAPABILITIES.load(Ordering::Relaxed), 5);
        assert_eq!(solve_session_pow("ch", 5, 0), Some(0));
        assert_eq!(solve_session_pow("ch", 5, 21), None);
        let counter = solve_session_pow("test-challenge-nonce", 5, 10).expect("10-bit PoW");
        let digest = Sha256::digest(format!("test-challenge-nonce:{counter}:5").as_bytes());
        assert_eq!(digest[0], 0);
        assert!(digest[1].leading_zeros() >= 2);
    }
}
