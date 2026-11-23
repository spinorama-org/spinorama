//! Encrypted measurement-pack data source.
//!
//! When a `.spack` file is installed, measurement plots are served
//! from it — decrypted in memory, one measurement at a time — and
//! the live API is only used for catalogue lists and for the pack
//! key itself:
//!
//! - The pack key is fetched once from `GET /v1/pack/key` with the
//!   user's bearer API key (or `/demo/v1/pack/key`, no key, for a
//!   demo pack) and cached in the OS credential store until the
//!   server-provided expiry. Nothing in this binary or in the pack
//!   file can decrypt the data without that server round-trip.
//! - Decoded curves are display-resolution only (see
//!   `spinorama-pack`) and carry the per-key fingerprint, applied
//!   in memory after decryption.
//! - Plaintext plots are never written to disk.
//!
//! Locations, in order: `$SPINORAMA_PACK_PATH`, `measurements.spack`
//! next to the executable, `measurements.spack` in the working
//! directory. Set `$SPINORAMA_PACK_URL` to download the pack there
//! on first use (the file is ciphertext; integrity is enforced by
//! the AEAD tags and the index hash). `$SPINORAMA_PACK=off`
//! disables the pack entirely. Mobile hosts set
//! `SPINORAMA_PACK_PATH` to the app-private documents directory.

// Rust guideline compliant 2026-02-21

use serde_json::Value;
use spinorama_pack::{PackKey, PackReader};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// Explicit pack file location.
pub const ENV_PACK_PATH: &str = "SPINORAMA_PACK_PATH";
/// Download URL used when no pack file exists yet.
pub const ENV_PACK_URL: &str = "SPINORAMA_PACK_URL";
/// Set to `off` to ignore any installed pack.
pub const ENV_PACK: &str = "SPINORAMA_PACK";

#[cfg_attr(
    target_family = "wasm",
    allow(dead_code, reason = "keyring is native-only")
)]
const PACK_KEY_ACCOUNT: &str = "pack-key-v1";
#[cfg_attr(
    target_family = "wasm",
    allow(dead_code, reason = "keyring is native-only")
)]
const DEMO_PACK_KEY_ACCOUNT: &str = "pack-key-demo-v1";

fn pack_disabled() -> bool {
    std::env::var(ENV_PACK).is_ok_and(|v| v.eq_ignore_ascii_case("off"))
}

fn pack_path() -> Option<PathBuf> {
    if pack_disabled() {
        return None;
    }
    if let Ok(path) = std::env::var(ENV_PACK_PATH)
        && !path.trim().is_empty()
    {
        return Some(PathBuf::from(path.trim()));
    }
    #[cfg(not(target_family = "wasm"))]
    {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let candidate = dir.join("measurements.spack");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let cwd = PathBuf::from("measurements.spack");
        if cwd.is_file() {
            return Some(cwd);
        }
    }
    None
}

fn reader() -> Option<&'static PackReader> {
    static READER: OnceLock<Option<PackReader>> = OnceLock::new();
    READER
        .get_or_init(|| pack_path().and_then(|path| PackReader::open(&path).ok()))
        .as_ref()
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(not(target_family = "wasm"))]
fn load_cached_key(demo: bool) -> Option<PackKey> {
    let account = if demo {
        DEMO_PACK_KEY_ACCOUNT
    } else {
        PACK_KEY_ACCOUNT
    };
    let raw = keyring::Entry::new(crate::auth::KEY_SERVICE, account)
        .ok()?
        .get_password()
        .ok()?;
    let (expiry, encoded) = raw.split_once(':')?;
    if expiry.parse::<i64>().ok()? <= now_unix() {
        return None;
    }
    PackKey::from_base64(encoded).ok()
}

#[cfg(not(target_family = "wasm"))]
fn store_cached_key(demo: bool, key: &PackKey, expires_at: i64) {
    let account = if demo {
        DEMO_PACK_KEY_ACCOUNT
    } else {
        PACK_KEY_ACCOUNT
    };
    if let Ok(entry) = keyring::Entry::new(crate::auth::KEY_SERVICE, account) {
        let _ = entry.set_password(&format!("{expires_at}:{}", key.to_base64()));
    }
}

/// In-memory pack key used only in unit tests so they never touch
/// the network or the real OS credential store.
#[cfg(test)]
static TEST_PACK_KEY: Mutex<Option<PackKey>> = Mutex::new(None);

/// Fetches (or reuses) the pack key for the installed pack kind.
async fn pack_key(api_key: Option<&str>, demo_pack: bool) -> Result<PackKey, String> {
    #[cfg(test)]
    if let Ok(guard) = TEST_PACK_KEY.lock()
        && let Some(key) = &*guard
    {
        return Ok(key.clone());
    }
    static MEMO: Mutex<Option<(bool, PackKey, i64)>> = Mutex::new(None);
    if let Ok(guard) = MEMO.lock()
        && let Some((demo, key, expiry)) = &*guard
        && *demo == demo_pack
        && *expiry > now_unix()
    {
        return Ok(key.clone());
    }
    #[cfg(not(target_family = "wasm"))]
    if let Some(key) = load_cached_key(demo_pack) {
        return Ok(key);
    }
    if !demo_pack && api_key.is_none_or(|k| k.trim().is_empty()) {
        return Err("A Spinorama API key is required to unlock the measurement pack".into());
    }
    let base = crate::api::api_base_url(demo_pack)?;
    let client = reqwest::Client::new();
    let mut request = client.get(format!("{base}/pack/key"));
    if !demo_pack && let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        request = request.bearer_auth(key.trim());
    }
    let value: Value = request
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let encoded = value
        .get("key")
        .and_then(Value::as_str)
        .ok_or("pack key response has no key")?;
    let expires_at = value
        .get("expires_at")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| now_unix() + 24 * 3600);
    let key = PackKey::from_base64(encoded).map_err(|e| e.to_string())?;
    #[cfg(not(target_family = "wasm"))]
    store_cached_key(demo_pack, &key, expires_at);
    if let Ok(mut guard) = MEMO.lock() {
        *guard = Some((demo_pack, key.clone(), expires_at));
    }
    Ok(key)
}

/// Downloads the pack to its configured path when missing.
///
/// The downloaded bytes are ciphertext; a corrupt or substituted
/// file fails the index-hash/AEAD checks on use.
#[cfg(not(target_family = "wasm"))]
async fn ensure_pack_file() {
    if pack_path().is_some_and(|p| p.is_file()) {
        return;
    }
    let (Ok(url), Ok(target)) = (std::env::var(ENV_PACK_URL), std::env::var(ENV_PACK_PATH)) else {
        return;
    };
    if url.trim().is_empty() || target.trim().is_empty() {
        return;
    }
    let Ok(response) = reqwest::Client::new().get(url.trim()).send().await else {
        return;
    };
    let Ok(response) = response.error_for_status() else {
        return;
    };
    if let Ok(bytes) = response.bytes().await {
        let tmp = format!("{target}.part");
        if std::fs::write(&tmp, &bytes).is_ok()
            && PackReader::open(std::path::Path::new(&tmp)).is_ok()
        {
            let _ = std::fs::rename(&tmp, target.trim());
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Serves one measurement from the installed pack.
///
/// Returns `None` when no pack is installed or the measurement is
/// not in it (the caller falls back to the live API). A measurement
/// that *is* in the pack never falls back: key/decryption failures
/// are reported to the user instead of silently widening access.
pub async fn measurement_from_pack(
    speaker: &str,
    version: &str,
    measurement: &str,
    api_key: Option<&str>,
    use_demo: bool,
) -> Option<Result<Value, String>> {
    #[cfg(not(target_family = "wasm"))]
    ensure_pack_file().await;
    let pack = reader()?;
    if use_demo && !pack.is_demo() {
        return None; // demo mode must not widen to a full pack
    }
    if !pack.contains(speaker, version, measurement) {
        return None;
    }
    let demo_pack = pack.is_demo();
    let key = match pack_key(api_key, demo_pack).await {
        Ok(key) => key,
        Err(error) => return Some(Err(error)),
    };
    Some(
        pack.measurement(&key, speaker, version, measurement)
            .map(|mut plot| {
                let seed = if demo_pack {
                    "demo".to_string()
                } else {
                    format!(
                        "{}|{speaker}/{version}/{measurement}",
                        api_key.unwrap_or_default()
                    )
                };
                spinorama_pack::fingerprint_value(&mut plot, &seed);
                plot
            })
            .map_err(|e| e.to_string()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pack_serves_demo_measurement_offline() {
        let key =
            PackKey::from_base64("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=").expect("key");
        let freq: Vec<f64> = (0..256)
            .map(|i| 20.0 * (1000f64).powf(i as f64 / 255.0))
            .collect();
        let plot = json!({"data": [{"name": "On Axis", "type": "scatter",
            "x": freq.clone(), "y": freq.iter().map(|_| 83.0).collect::<Vec<_>>()}],
            "layout": {}});
        let dir =
            std::env::temp_dir().join(format!("spinorama-pack-ui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("measurements.spack");
        let mut writer = spinorama_pack::PackWriter::new(key.clone(), true);
        writer
            .add_plot("Demo Speaker", "asr", "CEA2034", &plot)
            .expect("add");
        writer
            .write_to(&mut std::fs::File::create(&path).expect("create"))
            .expect("write pack");
        // SAFETY: test process startup; no other test reads this var.
        unsafe {
            std::env::set_var(ENV_PACK_PATH, &path);
        }
        *TEST_PACK_KEY.lock().expect("lock") = Some(key);
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let value = runtime
            .block_on(measurement_from_pack(
                "Demo Speaker",
                "asr",
                "CEA2034",
                None,
                true,
            ))
            .expect("pack hit")
            .expect("decrypts");
        assert_eq!(value["data"][0]["y"].as_array().unwrap().len(), 200);
        assert!(
            (value["data"][0]["y"][10].as_f64().unwrap() - 83.0).abs() < 0.05,
            "demo pack data is pristine"
        );
        assert!(
            runtime
                .block_on(measurement_from_pack("Other", "asr", "CEA2034", None, true))
                .is_none(),
            "missing entries fall back to the API"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
