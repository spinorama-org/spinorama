//! Privacy-preserving app update check against `native-app-v1.json`.
//!
//! Store-managed builds (`SPINORAMA_DIST_CHANNEL=appstore|play|msstore`) suppress
//! direct binary download links to stay compliant with store guidelines.

use serde::Deserialize;
use std::collections::BTreeMap;

pub(crate) const APP_MANIFEST_PATH: &str = "json/native-app-v1.json";

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct AppReleaseManifest {
    pub(crate) schema: u32,
    pub(crate) latest_version: String,
    pub(crate) min_supported_version: String,
    pub(crate) release_notes_url: String,
    #[serde(default)]
    pub(crate) downloads: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateStatus {
    UpToDate,
    UpdateAvailable {
        latest: String,
        required: bool,
        release_notes_url: String,
        download_url: Option<String>,
    },
}

fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let core = version
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub(crate) fn is_newer(candidate: &str, current: &str) -> bool {
    matches!(
        (parse_semver(candidate), parse_semver(current)),
        (Some(cand), Some(curr)) if cand > curr
    )
}

pub(crate) fn is_store_managed() -> bool {
    matches!(
        option_env!("SPINORAMA_DIST_CHANNEL"),
        Some("appstore" | "play" | "msstore")
    )
}

fn current_platform_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux_deb"
    } else if cfg!(target_os = "android") {
        "android_apk"
    } else {
        "ios"
    }
}

pub(crate) fn evaluate_manifest(
    manifest: &AppReleaseManifest,
    current_version: &str,
    store_managed: bool,
) -> Result<UpdateStatus, String> {
    if manifest.schema != 1 {
        return Err(format!(
            "Unsupported app update manifest schema {}",
            manifest.schema
        ));
    }
    if !manifest.release_notes_url.starts_with("https://") {
        return Err("App update manifest release notes URL must use HTTPS".into());
    }
    if !is_newer(&manifest.latest_version, current_version) {
        return Ok(UpdateStatus::UpToDate);
    }
    let required = is_newer(&manifest.min_supported_version, current_version);
    let download_url = if store_managed {
        None
    } else {
        manifest
            .downloads
            .get(current_platform_key())
            .filter(|url| url.starts_with("https://"))
            .cloned()
    };
    Ok(UpdateStatus::UpdateAvailable {
        latest: manifest.latest_version.clone(),
        required,
        release_notes_url: manifest.release_notes_url.clone(),
        download_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> AppReleaseManifest {
        serde_json::from_str(include_str!("../../../conf/native-app-v1.json")).unwrap()
    }

    #[test]
    fn bundled_manifest_is_valid() {
        let manifest = sample_manifest();
        assert_eq!(manifest.schema, 1);
        assert_eq!(
            evaluate_manifest(&manifest, &manifest.latest_version, false).unwrap(),
            UpdateStatus::UpToDate
        );
    }

    #[test]
    fn detects_optional_and_required_updates_and_respects_store_channel() {
        let mut manifest = sample_manifest();
        manifest.latest_version = "0.3.0".into();
        manifest.min_supported_version = "0.2.5".into();

        let direct = evaluate_manifest(&manifest, "0.2.1", false).unwrap();
        assert!(matches!(
            direct,
            UpdateStatus::UpdateAvailable {
                required: true,
                download_url: Some(_),
                ..
            }
        ));

        let store = evaluate_manifest(&manifest, "0.2.1", true).unwrap();
        assert!(matches!(
            store,
            UpdateStatus::UpdateAvailable {
                required: true,
                download_url: None,
                ..
            }
        ));
    }
}
