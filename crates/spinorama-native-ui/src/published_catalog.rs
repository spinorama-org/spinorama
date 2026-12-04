use crate::catalog::{Catalog, SITE};
use crate::eq::EqLibrary;
use crate::headphones::HeadphoneCatalog;
use futures_util::future::{join4, try_join4};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;

// Match the public website validator's limits for these JSON files.
const MAX_MANIFEST_BYTES: usize = 4 * 1024;
const MAX_CATALOG_BYTES: usize = 32 * 1024 * 1024;
// Allow time for a full feed over a constrained connection.
const CATALOG_TIMEOUT_SECONDS: u64 = 15;
const MANIFEST_NAME: &str = "native-catalog-v1.json";
#[cfg(not(target_family = "wasm"))]
const SNAPSHOT_NAME: &str = "catalog-snapshot-v1";

#[derive(Clone, Copy)]
pub(crate) enum CatalogFile {
    Speakers,
    Headphones,
    SpeakerEq,
    HeadphoneEq,
}

impl CatalogFile {
    const ALL: [Self; 4] = [
        Self::Speakers,
        Self::Headphones,
        Self::SpeakerEq,
        Self::HeadphoneEq,
    ];

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn cache_name(self) -> &'static str {
        match self {
            Self::Speakers => "speaker-catalog-v1.json",
            Self::Headphones => "headphone-catalog-v1.json",
            Self::SpeakerEq => "speaker-eq-v1.json",
            Self::HeadphoneEq => "headphone-eq-v1.json",
        }
    }

    fn published_name(self) -> &'static str {
        match self {
            Self::Speakers => "metadata.json",
            Self::Headphones => "headphone_metadata.json",
            Self::SpeakerEq => "eqdata.json",
            Self::HeadphoneEq => "headphone_eqdata.json",
        }
    }

    fn cache_path(self, directory: Option<&Path>) -> Option<std::path::PathBuf> {
        #[cfg(not(target_family = "wasm"))]
        return Some(directory?.join(self.cache_name()));
        #[cfg(target_family = "wasm")]
        {
            let _ = directory;
            None
        }
    }

    pub(crate) fn read<T>(path: Option<&Path>, parse: fn(&[u8]) -> Result<T, String>) -> Option<T> {
        #[cfg(not(target_family = "wasm"))]
        {
            parse(&read_cached_bytes(path?, MAX_CATALOG_BYTES)?).ok()
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = (path, parse);
            None
        }
    }

    async fn fetch_legacy<T>(
        self,
        site: &str,
        path: Option<&Path>,
        parse: fn(&[u8]) -> Result<T, String>,
    ) -> Result<T, String> {
        let bytes = self.download(site, None).await?;
        let catalog = parse(&bytes)?;
        #[cfg(not(target_family = "wasm"))]
        if let Some(path) = path {
            // Keep the validated online data available even if storage is full.
            let _ = crate::preferences::replace_file(path, &bytes);
        }
        #[cfg(target_family = "wasm")]
        let _ = path;
        Ok(catalog)
    }

    async fn download(self, site: &str, asset: Option<&Asset>) -> Result<Vec<u8>, String> {
        let mut url = format!("{site}json/{}", self.published_name());
        let limit = if let Some(asset) = asset {
            // A changed feed must bypass any cached response for its previous digest.
            url.push_str("?v=");
            url.push_str(&asset.sha256);
            asset.bytes
        } else {
            MAX_CATALOG_BYTES
        };
        let response = crate::public_http::response(url, CATALOG_TIMEOUT_SECONDS).await?;
        #[cfg(not(target_family = "wasm"))]
        if asset.is_none()
            && response.status() == reqwest::StatusCode::NOT_FOUND
            && crate::api::dev_site() == Some(site)
        {
            let kind = match self {
                Self::Speakers => Some(("speakers", "speaker")),
                Self::Headphones => Some(("headphones", "headphone")),
                _ => None,
            };
            if let Some((collection, item)) = kind {
                return api_catalog(crate::api::api_base()?, collection, item).await;
            }
        }
        response_bytes(response, limit).await
    }
}

// API-only servers can supply the public catalogue without hosting the website feeds.
#[cfg(not(target_family = "wasm"))]
async fn api_catalog(base: &str, collection: &str, item: &str) -> Result<Vec<u8>, String> {
    let fetch = |url: String| crate::public_http::response(url, CATALOG_TIMEOUT_SECONDS);
    let bulk = fetch(format!("{base}/catalog/{collection}")).await?;
    if bulk.status() != reqwest::StatusCode::NOT_FOUND {
        return response_bytes(bulk, MAX_CATALOG_BYTES).await;
    }
    let index = fetch(format!("{base}/{collection}")).await?;
    let names: Vec<String> =
        serde_json::from_slice(&response_bytes(index, MAX_CATALOG_BYTES).await?)
            .map_err(|e| e.to_string())?;
    // Older servers return one record per request. Avoid exhausting their connection workers.
    let mut json = vec![b'{'];
    for name in names {
        let url = format!("{base}/{item}/{}/metadata", urlencoding::encode(&name));
        let response = match fetch(url.clone()).await {
            Ok(response) => response,
            Err(_) => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                fetch(url).await?
            }
        };
        let record = response_bytes(response, MAX_CATALOG_BYTES).await?;
        if json.len() > 1 {
            json.push(b',');
        }
        serde_json::to_writer(&mut json, &name).map_err(|e| e.to_string())?;
        if json.len() + record.len() + 2 > MAX_CATALOG_BYTES {
            return Err("API catalogue exceeds its size limit.".into());
        }
        json.push(b':');
        json.extend_from_slice(&record);
    }
    json.push(b'}');
    Ok(json)
}

#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct CatalogManifest {
    schema: u32,
    files: Assets,
}

#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Assets {
    #[serde(rename = "metadata.json")]
    speakers: Asset,
    #[serde(rename = "headphone_metadata.json")]
    headphones: Asset,
    #[serde(rename = "eqdata.json")]
    speaker_eq: Asset,
    #[serde(rename = "headphone_eqdata.json")]
    headphone_eq: Asset,
}

#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Asset {
    bytes: usize,
    sha256: String,
}

impl CatalogManifest {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let manifest: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if manifest.schema != 1
            || CatalogFile::ALL.into_iter().any(|file| {
                let asset = manifest.asset(file);
                !((1..=MAX_CATALOG_BYTES).contains(&asset.bytes)
                    && asset.sha256.len() == 64
                    && asset
                        .sha256
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
            })
        {
            return Err("The published catalog manifest is invalid.".into());
        }
        Ok(manifest)
    }

    fn asset(&self, file: CatalogFile) -> &Asset {
        match file {
            CatalogFile::Speakers => &self.files.speakers,
            CatalogFile::Headphones => &self.files.headphones,
            CatalogFile::SpeakerEq => &self.files.speaker_eq,
            CatalogFile::HeadphoneEq => &self.files.headphone_eq,
        }
    }

    fn decode(self, feeds: [&[u8]; 4]) -> Result<CatalogBatch, String> {
        for (file, data) in CatalogFile::ALL.into_iter().zip(feeds) {
            let asset = self.asset(file);
            if data.len() != asset.bytes || format!("{:x}", Sha256::digest(data)) != asset.sha256 {
                return Err(format!(
                    "{} changed during the catalog download. Retry to load one complete revision.",
                    file.published_name(),
                ));
            }
        }
        let [speakers, headphones, speaker_eq, headphone_eq] = feeds;
        Ok(CatalogBatch {
            speakers: Ok(Catalog::parse(speakers)?),
            headphones: Ok(HeadphoneCatalog::parse(headphones)?),
            speaker_eq: Ok(EqLibrary::parse(speaker_eq)?),
            headphone_eq: Ok(EqLibrary::parse(headphone_eq)?),
            revision: Some(self),
        })
    }
}

pub(crate) struct CatalogBatch {
    pub(crate) speakers: Result<Catalog, String>,
    pub(crate) headphones: Result<HeadphoneCatalog, String>,
    pub(crate) speaker_eq: Result<EqLibrary, String>,
    pub(crate) headphone_eq: Result<EqLibrary, String>,
    pub(crate) revision: Option<CatalogManifest>,
}

impl CatalogBatch {
    pub(crate) fn failed(error: String) -> Self {
        Self {
            speakers: Err(error.clone()),
            headphones: Err(error.clone()),
            speaker_eq: Err(error.clone()),
            headphone_eq: Err(error),
            revision: None,
        }
    }

    pub(crate) fn cached(directory: Option<&Path>) -> Self {
        #[cfg(not(target_family = "wasm"))]
        if let Some(directory) = directory
            && let Some(snapshot) = read_snapshot(&directory.join(SNAPSHOT_NAME))
        {
            return snapshot;
        }
        let read = |file: CatalogFile| file.cache_path(directory);
        let prompt = || "Connect once to download the catalogs.".to_owned();
        Self {
            speakers: CatalogFile::read(read(CatalogFile::Speakers).as_deref(), Catalog::parse)
                .ok_or_else(prompt),
            headphones: CatalogFile::read(
                read(CatalogFile::Headphones).as_deref(),
                HeadphoneCatalog::parse,
            )
            .ok_or_else(prompt),
            speaker_eq: CatalogFile::read(
                read(CatalogFile::SpeakerEq).as_deref(),
                EqLibrary::parse,
            )
            .ok_or_else(prompt),
            headphone_eq: CatalogFile::read(
                read(CatalogFile::HeadphoneEq).as_deref(),
                EqLibrary::parse,
            )
            .ok_or_else(prompt),
            revision: None,
        }
    }

    // A server without the manifest still supplies the existing website feeds.
    async fn fetch_legacy(site: &str, directory: Option<&Path>) -> Self {
        let [
            speakers_path,
            headphones_path,
            speaker_eq_path,
            headphone_eq_path,
        ] = CatalogFile::ALL.map(|file| file.cache_path(directory));
        let (speakers, headphones, speaker_eq, headphone_eq) = join4(
            CatalogFile::Speakers.fetch_legacy(site, speakers_path.as_deref(), Catalog::parse),
            CatalogFile::Headphones.fetch_legacy(
                site,
                headphones_path.as_deref(),
                HeadphoneCatalog::parse,
            ),
            CatalogFile::SpeakerEq.fetch_legacy(site, speaker_eq_path.as_deref(), EqLibrary::parse),
            CatalogFile::HeadphoneEq.fetch_legacy(
                site,
                headphone_eq_path.as_deref(),
                EqLibrary::parse,
            ),
        )
        .await;
        Self {
            speakers,
            headphones,
            speaker_eq,
            headphone_eq,
            revision: None,
        }
    }

    pub(crate) async fn refresh(
        directory: Option<&Path>,
        current: Option<&CatalogManifest>,
    ) -> Result<Option<Self>, String> {
        Self::refresh_from(crate::api::dev_site().unwrap_or(SITE), directory, current).await
    }

    async fn refresh_from(
        site: &str,
        directory: Option<&Path>,
        current: Option<&CatalogManifest>,
    ) -> Result<Option<Self>, String> {
        let response = crate::public_http::response(
            format!("{site}json/{MANIFEST_NAME}"),
            CATALOG_TIMEOUT_SECONDS,
        )
        .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND && current.is_none() {
            return Ok(Some(Self::fetch_legacy(site, directory).await));
        }
        let header = response_bytes(response, MAX_MANIFEST_BYTES).await?;
        let manifest = CatalogManifest::parse(&header)?;
        if current == Some(&manifest) {
            return Ok(None);
        }
        let download = |file| CatalogFile::download(file, site, Some(manifest.asset(file)));
        let (speakers, headphones, speaker_eq, headphone_eq) = try_join4(
            download(CatalogFile::Speakers),
            download(CatalogFile::Headphones),
            download(CatalogFile::SpeakerEq),
            download(CatalogFile::HeadphoneEq),
        )
        .await?;
        let feeds = [
            speakers.as_slice(),
            headphones.as_slice(),
            speaker_eq.as_slice(),
            headphone_eq.as_slice(),
        ];
        let data = manifest.decode(feeds)?;
        #[cfg(not(target_family = "wasm"))]
        if let Some(directory) = directory {
            // Persistence is optional after the complete release has been verified.
            let _ = save_snapshot(&directory.join(SNAPSHOT_NAME), &header, feeds);
        }
        Ok(Some(data))
    }
}

pub(crate) async fn fetch_catalog_preview() -> Result<Catalog, String> {
    let site = crate::api::dev_site().unwrap_or(SITE);
    let response = crate::public_http::response(
        format!("{site}json/metadata-head.json"),
        CATALOG_TIMEOUT_SECONDS,
    )
    .await?;
    Catalog::parse(&response_bytes(response, 4 * 1024 * 1024).await?)
}

async fn response_bytes(response: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
    let response = response
        .error_for_status()
        .map_err(|error| error.to_string())?;
    const TOO_LARGE: &str = "A published catalog file exceeded its size limit.";
    #[cfg(not(target_family = "wasm"))]
    if response
        .content_length()
        .is_some_and(|bytes| bytes > limit as u64)
    {
        return Err(TOO_LARGE.into());
    }
    #[cfg(not(target_family = "wasm"))]
    let bytes = {
        let mut response = response;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
            if chunk.len() > limit - bytes.len() {
                return Err(TOO_LARGE.into());
            }
            bytes.extend_from_slice(&chunk);
        }
        bytes
    };
    #[cfg(target_family = "wasm")]
    let bytes = response
        .bytes()
        .await
        .map_err(|error| error.to_string())?
        .to_vec();
    if bytes.len() > limit {
        return Err(TOO_LARGE.into());
    }
    Ok(bytes)
}

#[cfg(not(target_family = "wasm"))]
fn read_cached_bytes(path: &Path, limit: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

#[cfg(not(target_family = "wasm"))]
fn read_snapshot(path: &Path) -> Option<CatalogBatch> {
    let bytes = read_cached_bytes(path, 4 + MAX_MANIFEST_BYTES + 4 * MAX_CATALOG_BYTES)?;
    let (length, bytes) = bytes.split_first_chunk::<4>()?;
    let length = u32::from_le_bytes(*length) as usize;
    if length > MAX_MANIFEST_BYTES {
        return None;
    }
    let (header, mut payload) = bytes.split_at_checked(length)?;
    let manifest = CatalogManifest::parse(header).ok()?;
    let mut feeds = [&[][..]; 4];
    for (feed, file) in feeds.iter_mut().zip(CatalogFile::ALL) {
        (*feed, payload) = payload.split_at_checked(manifest.asset(file).bytes)?;
    }
    if !payload.is_empty() {
        return None;
    }
    manifest.decode(feeds).ok()
}

#[cfg(not(target_family = "wasm"))]
fn save_snapshot(path: &Path, header: &[u8], feeds: [&[u8]; 4]) -> std::io::Result<()> {
    // Store the original bytes behind one atomic rename, including the checksums.
    let mut bytes =
        Vec::with_capacity(4 + header.len() + feeds.iter().map(|feed| feed.len()).sum::<usize>());
    bytes.extend_from_slice(&(header.len() as u32).to_le_bytes());
    bytes.extend_from_slice(header);
    for feed in feeds {
        bytes.extend_from_slice(feed);
    }
    crate::preferences::replace_file(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires SPINORAMA_API_BASE pointing to a local catalogue API"]
    fn configured_api_restores_its_own_speakers_offline() {
        let base = std::env::var(crate::api::ENV_API_BASE_URL).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let local = crate::preferences::LocalState::open(Some(tmp.path()));
        let directory = local.catalog_directory().unwrap();
        assert_ne!(directory, tmp.path());
        assert_eq!(crate::api::api_base().unwrap(), base.trim_end_matches('/'));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let names: std::collections::BTreeSet<_> = crate::api::fetch_available_speakers()
                .await
                .unwrap()
                .into_iter()
                .collect();
            let data = CatalogBatch::refresh(Some(&directory), None)
                .await
                .unwrap()
                .unwrap();
            let catalog = data.speakers.unwrap();
            let local_names: std::collections::BTreeSet<_> =
                catalog.names().map(str::to_owned).collect();
            assert_eq!(local_names, names);
            let saved = CatalogBatch::cached(Some(&directory)).speakers.unwrap();
            assert!(saved.names().eq(catalog.names()));
            assert!(CatalogBatch::cached(Some(tmp.path())).speakers.is_err());
            println!("Loaded and reopened {} speakers from {base}", names.len());
        });
    }

    #[test]
    #[ignore = "requires a local website fixture with first, mixed, manifest-only and second releases"]
    fn a_mixed_publication_preserves_the_previous_catalog_revision() {
        let site = std::env::var("SPINORAMA_CATALOG_FIXTURE_SITE").unwrap();
        let directory = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let path = Some(directory.path());
            let first = CatalogBatch::refresh_from(&format!("{site}first/"), path, None)
                .await
                .unwrap()
                .unwrap();
            let revision = first.revision.unwrap();
            assert!(
                first
                    .speakers
                    .unwrap()
                    .default_measurement("KEF R3")
                    .is_some()
            );
            assert!(first.headphones.unwrap().entries().count() > 100);
            assert!(first.speaker_eq.unwrap().get("KEF R3").is_some());
            assert!(first.headphone_eq.unwrap().get("1More P50").is_some());

            let saved_path = directory.path().join(SNAPSHOT_NAME);
            let original = std::fs::read(&saved_path).unwrap();
            let unchanged =
                CatalogBatch::refresh_from(&format!("{site}manifest-only/"), path, Some(&revision))
                    .await;
            assert!(matches!(unchanged, Ok(None)));

            let mixed =
                CatalogBatch::refresh_from(&format!("{site}mixed/"), path, Some(&revision)).await;
            assert!(
                matches!(mixed, Err(error) if error.contains("changed during the catalog download"))
            );
            assert_eq!(std::fs::read(&saved_path).unwrap(), original);
            assert!(CatalogBatch::cached(path).revision == Some(revision.clone()));

            let older_server =
                CatalogBatch::refresh_from(&format!("{site}legacy/"), path, Some(&revision)).await;
            assert!(older_server.is_err());
            let second =
                CatalogBatch::refresh_from(&format!("{site}second/"), path, Some(&revision))
                    .await
                    .unwrap()
                    .unwrap();
            assert!(second.revision.as_ref() != Some(&revision));
            assert!(CatalogBatch::cached(path).revision == second.revision);

            std::fs::write(saved_path, &original[..original.len() - 1]).unwrap();
            assert!(CatalogBatch::cached(path).revision.is_none());
        });
    }
}
