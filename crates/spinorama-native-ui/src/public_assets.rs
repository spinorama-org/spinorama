use gpui::{Image, ImageFormat};
use std::io::{BufRead, Cursor, Read, Seek};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) struct PublicAssets {
    #[cfg(not(target_family = "wasm"))]
    directory: Option<PathBuf>,
    pub(crate) online: bool,
}

pub(crate) struct Published<T> {
    pub(crate) value: T,
    pub(crate) saved: bool,
}

pub(crate) type PlotImage = Published<Arc<Image>>;

const MAX_ASSET_BYTES: u64 = 8 * 1024 * 1024;
// Keep slow transfers from occupying the shared preview queues indefinitely.
const ASSET_TIMEOUT_SECONDS: u64 = 15;
// A development photo can fall back to the published site, then to its manufacturer.
const MAX_PHOTO_FALLBACKS: usize = 2;

pub(crate) fn dev_asset_url(url: &str) -> Option<String> {
    let site = crate::api::dev_site()?;
    let path = url.strip_prefix(crate::catalog::SITE)?;
    Some(format!("{site}{path}"))
}

impl PublicAssets {
    pub(crate) fn new(directory: Option<PathBuf>, online: bool) -> Self {
        #[cfg(target_family = "wasm")]
        let _ = directory;
        Self {
            #[cfg(not(target_family = "wasm"))]
            directory,
            online,
        }
    }

    pub(crate) fn offline(&self) -> Self {
        Self {
            #[cfg(not(target_family = "wasm"))]
            directory: self.directory.clone(),
            online: false,
        }
    }

    pub(crate) fn has_saved_picture(&self, url: &str) -> bool {
        #[cfg(not(target_family = "wasm"))]
        {
            let dev_url = dev_asset_url(url);
            let url = dev_url.as_deref().unwrap_or(url);
            self.directory
                .as_ref()
                .is_some_and(|directory| disk::has_picture(&disk::path(directory, url)))
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = url;
            false
        }
    }

    /// Saves a locally generated raster plot image to the disk cache when allowed.
    /// Licence-restricted (`restricted == true`) measurements are never written to disk.
    pub(crate) fn save_generated_picture(
        &self,
        key_url: &str,
        bytes: &[u8],
        restricted: bool,
    ) -> Result<(), String> {
        if restricted {
            return Ok(());
        }
        #[cfg(not(target_family = "wasm"))]
        {
            if picture_format(Cursor::new(bytes)).is_none() {
                return Err("Generated raster is not a supported image format.".into());
            }
            let dev_url = dev_asset_url(key_url);
            let preferred = dev_url.as_deref().unwrap_or(key_url);
            if let Some(directory) = &self.directory {
                disk::write(&disk::path(directory, preferred), bytes)
                    .map_err(|error| error.to_string())?;
            }
        }
        #[cfg(target_family = "wasm")]
        let _ = (key_url, bytes);
        Ok(())
    }

    /// Reads a locally cached raster plot image from disk without performing network I/O.
    /// Always returns `None` for licence-restricted measurements and on WASM.
    pub(crate) fn read_cached_picture(&self, key_url: &str, restricted: bool) -> Option<PlotImage> {
        if restricted {
            return None;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let dev_url = dev_asset_url(key_url);
            let preferred = dev_url.as_deref().unwrap_or(key_url);
            let path = disk::path(self.directory.as_ref()?, preferred);
            let (value, _) = disk::read(&path, |bytes| {
                let format = picture_format(Cursor::new(bytes))
                    .ok_or("Cached raster is not a supported plot image.")?;
                Ok(Arc::new(Image::from_bytes(format, bytes.to_vec())))
            })?;
            Some(Published { value, saved: true })
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = key_url;
            None
        }
    }

    pub(crate) async fn picture(&self, url: String) -> Result<PlotImage, String> {
        self.load(url, |bytes| {
            let format = picture_format(Cursor::new(bytes))
                .ok_or("The server did not return a supported plot image.")?;
            Ok(Arc::new(Image::from_bytes(format, bytes.to_vec())))
        })
        .await
    }

    pub(crate) async fn picture_pair(&self, url: String) -> Result<[PlotImage; 2], String> {
        let Published { value, saved } = self.load(url, decode_picture_pair).await?;
        Ok(value.map(|value| Published { value, saved }))
    }

    pub(crate) async fn preset(&self, url: String) -> Result<Published<String>, String> {
        self.load(url, |bytes| {
            let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
            let trimmed = text.trim_start_matches('\u{feff}').trim_start();
            if trimmed.is_empty() || trimmed.starts_with('<') || text.contains('\0') {
                return Err("The server did not return an EQ preset file.".into());
            }
            Ok(text.to_owned())
        })
        .await
    }

    pub(crate) async fn load<T>(
        &self,
        url: String,
        parse: fn(&[u8]) -> Result<T, String>,
    ) -> Result<Published<T>, String> {
        let custom = dev_asset_url(&url);
        let preferred = custom.as_ref().unwrap_or(&url);
        #[cfg(not(target_family = "wasm"))]
        let path = self
            .directory
            .as_ref()
            .map(|directory| disk::path(directory, preferred));
        #[cfg(not(target_family = "wasm"))]
        let saved = path.as_deref().and_then(|path| disk::read(path, parse));
        #[cfg(target_family = "wasm")]
        let saved: Option<(T, bool)> = None;

        let saved = match saved {
            Some((value, fresh)) if fresh || !self.online => {
                return Ok(Published { value, saved: true });
            }
            saved => saved,
        };
        if !self.online {
            return Err("Open it while connected to save a copy on this device.".into());
        }
        let result = match download_asset(preferred, &url).await {
            Ok(bytes) => parse(&bytes).map(|value| (value, bytes)),
            Err(error) => Err(error),
        };
        match result {
            Ok((value, bytes)) => {
                #[cfg(not(target_family = "wasm"))]
                if let Some(path) = path {
                    let _ = disk::write(&path, &bytes);
                }
                #[cfg(target_family = "wasm")]
                let _ = bytes;
                Ok(Published {
                    value,
                    saved: false,
                })
            }
            Err(error) => saved.map_or(Err(error), |(value, _)| {
                Ok(Published { value, saved: true })
            }),
        }
    }
}

fn product_photo_path(url: &str) -> Option<&str> {
    url.strip_prefix(crate::catalog::SITE)?
        .strip_prefix("pictures/")
}

#[cfg(not(target_family = "wasm"))]
fn manufacturer_photo(published: &str) -> Option<&'static str> {
    let stem = urlencoding::decode(product_photo_path(published)?.strip_suffix(".webp")?).ok()?;
    Some(match stem.as_ref() {
        "Aune Audio AR3000" => {
            "https://api.en.auneaudio.com/storage/v1/object/public/products/plain-images/1792994729122_AR3000_2560_1.jpg"
        }
        "Aune Audio AR9000" => {
            "https://api.en.auneaudio.com/storage/v1/object/public/products/plain-images/1785467631509_aab30f0b206088af39dbdec291c16e897.jpg"
        }
        "German Maestro GMP 8.35 D" => {
            "https://www.german-maestro-shop.de/WebRoot/Store16/Shops/61902279/4924/50AD/5346/6055/042D/C0A8/28BA/4B2C/gmp835dmonitor.jpg"
        }
        "KZ Castor (Harman Target_Silver)" => "https://kz-audio.com/images/kz-castor-02-1.webp",
        "Lily Audio Genesis One (Revised tuning)" => {
            "https://images.squarespace-cdn.com/content/v1/6880b5a50c0f7912bc81d60c/87a4e2b9-81f4-45f7-b5c6-5c36ce7e6722/Genesis+One+Headphones.JPG?format=500w"
        }
        "Neumi BS5P-ARC" => {
            "https://www.neumitech.com/wp-content/uploads/2024/02/neumi-bs5p-arc-main-2000x1500-1.jpg"
        }
        "Qudelix T 71" => {
            "https://www.qudelix.com/cdn/shop/files/T71IEM3.jpg?v=1720138247&width=512"
        }
        "Soundpeats H3" => {
            "https://soundpeats.com/cdn/shop/files/5_b0259dac-05a9-4cab-9794-be18ad7e9467.jpg?v=1756451879&width=512"
        }
        "TINHIFI HUO" => {
            "https://ueeshop.ly200-cdn.com/u_file/UPAR/UPAR372/2607/06/products/HUO-1-18262611de.jpg"
        }
        "Takstar Pro 82" => {
            "https://takstarmall.com/cdn/shop/products/pro82-3_67d87bee-3305-4b08-b7e9-9836040d63d8_1200x1200.jpg?v=1646377878&width=512"
        }
        _ => return None,
    })
}

#[cfg(target_family = "wasm")]
fn photo_fallback<'a>(
    _current: &str,
    _preferred: &str,
    _published: &'a str,
    _status: reqwest::StatusCode,
) -> Option<&'a str> {
    // Under COEP: require-corp in the browser, cross-origin fallbacks to
    // www.spinorama.org or third-party manufacturer hosts are blocked by CORS.
    None
}

#[cfg(not(target_family = "wasm"))]
fn photo_fallback<'a>(
    current: &str,
    preferred: &str,
    published: &'a str,
    status: reqwest::StatusCode,
) -> Option<&'a str> {
    if !matches!(
        status,
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::GONE
    ) {
        return None;
    }
    if current == published {
        return manufacturer_photo(published);
    }
    (current == preferred && product_photo_path(published).is_some()).then_some(published)
}

#[cfg(not(target_family = "wasm"))]
fn local_dev_photo(published: &str) -> Option<Vec<u8>> {
    crate::api::dev_site()?;
    let encoded = product_photo_path(published)?;
    let decoded = urlencoding::decode(encoded).ok()?;
    let filename = decoded.as_ref();
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return None;
    }
    let dir = std::env::var_os("SPINORAMA_PICTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("dist/pictures"));
    if let Ok(bytes) = std::fs::read(dir.join(filename)) {
        return Some(bytes);
    }
    if let Some(stem) = filename.strip_suffix(".webp") {
        for ext in ["jpg", "png"] {
            if let Ok(bytes) = std::fs::read(dir.join(format!("{stem}.{ext}"))) {
                return Some(bytes);
            }
        }
    }
    None
}

async fn download_asset(url: &str, published: &str) -> Result<Vec<u8>, String> {
    if product_photo_path(published).is_none() {
        return crate::public_http::download(url.to_owned(), ASSET_TIMEOUT_SECONDS).await;
    }
    let mut current = url;
    for _ in 0..MAX_PHOTO_FALLBACKS {
        match download_photo(current).await {
            Ok(bytes) => return Ok(bytes),
            Err(error) => {
                let Some(next) = error
                    .status()
                    .and_then(|status| photo_fallback(current, url, published, status))
                else {
                    #[cfg(not(target_family = "wasm"))]
                    if let Some(bytes) = local_dev_photo(published) {
                        return Ok(bytes);
                    }
                    return Err(error.to_string());
                };
                current = next;
            }
        }
    }
    match download_photo(current).await {
        Ok(bytes) => Ok(bytes),
        Err(error) => {
            #[cfg(not(target_family = "wasm"))]
            if let Some(bytes) = local_dev_photo(published) {
                return Ok(bytes);
            }
            Err(error.to_string())
        }
    }
}

async fn download_photo(url: &str) -> Result<Vec<u8>, reqwest::Error> {
    let result = crate::public_http::download_bytes(url, ASSET_TIMEOUT_SECONDS).await;
    if result.as_ref().is_err_and(|error| {
        error.status().map_or_else(
            || error.is_request() || error.is_body() || error.is_decode(),
            |status| status.is_server_error() || status == reqwest::StatusCode::REQUEST_TIMEOUT,
        )
    }) {
        // Retry once within the same queue slot so failures never restart the queue.
        return crate::public_http::download_bytes(url, ASSET_TIMEOUT_SECONDS).await;
    }
    result
}

fn picture_format(reader: impl BufRead + Seek) -> Option<ImageFormat> {
    let reader = image::ImageReader::new(reader).with_guessed_format().ok()?;
    let format = match reader.format()? {
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        _ => return None,
    };
    reader.into_dimensions().ok()?;
    Some(format)
}

fn decode_picture_pair(bytes: &[u8]) -> Result<[Arc<Image>; 2], String> {
    const INVALID: &str = "The server did not return a complete pair of plot images.";
    if bytes.len() as u64 > MAX_ASSET_BYTES {
        return Err(INVALID.into());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    if archive.len() != 2 {
        return Err(INVALID.into());
    }
    let mut read_panel = |name: &str| -> Result<_, String> {
        let entry = archive.by_name(name).map_err(|_| INVALID)?;
        if entry.compression() != zip::CompressionMethod::Stored || entry.size() > MAX_ASSET_BYTES {
            return Err(INVALID.into());
        }
        let mut panel = Vec::new();
        entry
            .take(MAX_ASSET_BYTES + 1)
            .read_to_end(&mut panel)
            .map_err(|_| INVALID)?;
        if panel.len() as u64 > MAX_ASSET_BYTES {
            return Err(INVALID.into());
        }
        let dimensions =
            image::ImageReader::with_format(Cursor::new(&panel), image::ImageFormat::WebP)
                .into_dimensions()
                .map_err(|_| INVALID)?;
        if !matches!(dimensions.0, 900 | 1400) || !(1..=4096).contains(&dimensions.1) {
            return Err(INVALID.into());
        }
        Ok((panel, dimensions))
    };
    let (left, dimensions) = read_panel("a.webp")?;
    let (right, other_dimensions) = read_panel("b.webp")?;
    if dimensions != other_dimensions {
        return Err(INVALID.into());
    }
    Ok([left, right].map(|panel| Arc::new(Image::from_bytes(ImageFormat::Webp, panel))))
}

#[cfg(not(target_family = "wasm"))]
mod disk {
    use sha2::{Digest, Sha256};
    use std::fs::{self, File, Metadata, OpenOptions};
    use std::io::{self, BufReader, Read};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    const MAX_FILE_BYTES: u64 = super::MAX_ASSET_BYTES;
    const MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_FILES: usize = 512;
    const FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);

    pub(super) fn path(directory: &Path, url: &str) -> PathBuf {
        directory.join(format!("{:x}.asset", Sha256::digest(url.as_bytes())))
    }

    fn open(path: &Path) -> Option<(File, Metadata)> {
        let file = File::open(path).ok()?;
        let metadata = file.metadata().ok()?;
        (metadata.is_file() && metadata.len() <= MAX_FILE_BYTES).then_some((file, metadata))
    }

    pub(super) fn has_picture(path: &Path) -> bool {
        open(path).is_some_and(|(file, _)| super::picture_format(BufReader::new(file)).is_some())
    }

    pub(super) fn read<T>(path: &Path, parse: fn(&[u8]) -> Result<T, String>) -> Option<(T, bool)> {
        let (file, metadata) = open(path)?;
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return None;
        }
        let fresh = metadata
            .modified()
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age <= FRESH_FOR);
        Some((parse(&bytes).ok()?, fresh))
    }

    pub(super) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let size = bytes.len() as u64;
        if size > MAX_FILE_BYTES {
            return Ok(());
        }
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing cache directory"))?;
        fs::create_dir_all(directory)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(directory.join(".lock"))?;
        lock.lock()?;
        let mut entries = Vec::new();
        let mut total = size;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let candidate = entry.path();
            if candidate == path
                || candidate.extension().is_none_or(|ext| ext != "asset")
                || !entry.file_type()?.is_file()
            {
                continue;
            }
            let metadata = entry.metadata()?;
            total = total.saturating_add(metadata.len());
            entries.push((
                metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                candidate,
                metadata.len(),
            ));
        }
        entries.sort_unstable();
        let mut count = entries.len() + 1;
        for (_, candidate, len) in entries {
            if total <= MAX_CACHE_BYTES && count <= MAX_FILES {
                break;
            }
            fs::remove_file(candidate)?;
            total -= len;
            count -= 1;
        }
        crate::preferences::replace_file(path, bytes)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn inserting_a_new_asset_enforces_both_cache_limits() {
            for (existing_files, size) in [
                (MAX_FILES, 1),
                ((MAX_CACHE_BYTES / MAX_FILE_BYTES) as usize, MAX_FILE_BYTES),
            ] {
                let temporary = tempfile::tempdir().unwrap();
                let directory = temporary.path();
                for number in 0..existing_files {
                    fs::File::create(path(directory, &format!("earlier-{number}")))
                        .unwrap()
                        .set_len(size)
                        .unwrap();
                }
                let new = path(directory, "the newly opened graph");
                write(&new, b"plot").unwrap();
                assert_eq!(fs::read(new).unwrap(), b"plot");
                let assets: Vec<_> = fs::read_dir(directory)
                    .unwrap()
                    .map(Result::unwrap)
                    .filter(|entry| {
                        entry
                            .path()
                            .extension()
                            .is_some_and(|extension| extension == "asset")
                    })
                    .collect();
                assert_eq!(assets.len(), existing_files);
                assert!(
                    assets
                        .iter()
                        .map(|file| file.metadata().unwrap().len())
                        .sum::<u64>()
                        <= MAX_CACHE_BYTES
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{manufacturer_photo, photo_fallback};
    use reqwest::StatusCode;

    fn published_photo(stem: &str) -> String {
        format!(
            "{}pictures/{}.webp",
            crate::catalog::SITE,
            urlencoding::encode(stem)
        )
    }

    #[test]
    fn absent_product_photos_try_the_published_site_before_the_manufacturer() {
        let published = published_photo("Neumi BS5P-ARC");
        let local = "http://localhost:8000/pictures/Neumi%20BS5P-ARC.webp";
        let manufacturer = manufacturer_photo(&published).unwrap();

        for status in [StatusCode::NOT_FOUND, StatusCode::GONE] {
            assert_eq!(
                photo_fallback(local, local, &published, status),
                Some(published.as_str())
            );
            assert_eq!(
                photo_fallback(&published, local, &published, status),
                Some(manufacturer)
            );
            assert_eq!(
                photo_fallback(&published, &published, &published, status),
                Some(manufacturer)
            );
            assert_eq!(
                photo_fallback(manufacturer, local, &published, status),
                None
            );
        }

        for status in [
            StatusCode::OK,
            StatusCode::FORBIDDEN,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            assert_eq!(photo_fallback(local, local, &published, status), None);
            assert_eq!(photo_fallback(&published, local, &published, status), None);
        }

        let unmapped = published_photo("Unknown model");
        assert_eq!(
            photo_fallback(&unmapped, local, &unmapped, StatusCode::NOT_FOUND),
            None
        );
        let plot = format!(
            "{}speakers/Neumi%20BS5P-ARC/Early%20Reflections.webp",
            crate::catalog::SITE
        );
        assert_eq!(
            photo_fallback(local, local, &plot, StatusCode::NOT_FOUND),
            None
        );
    }

    #[test]
    fn manufacturer_product_photos_match_published_stems() {
        for (stem, host) in [
            ("Aune Audio AR3000", "api.en.auneaudio.com"),
            ("Aune Audio AR9000", "api.en.auneaudio.com"),
            ("German Maestro GMP 8.35 D", "www.german-maestro-shop.de"),
            ("KZ Castor (Harman Target_Silver)", "kz-audio.com"),
            (
                "Lily Audio Genesis One (Revised tuning)",
                "images.squarespace-cdn.com",
            ),
            ("Neumi BS5P-ARC", "www.neumitech.com"),
            ("Qudelix T 71", "www.qudelix.com"),
            ("Soundpeats H3", "soundpeats.com"),
            ("TINHIFI HUO", "ueeshop.ly200-cdn.com"),
            ("Takstar Pro 82", "takstarmall.com"),
        ] {
            let url =
                reqwest::Url::parse(manufacturer_photo(&published_photo(stem)).unwrap()).unwrap();
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.host_str(), Some(host));
        }
        assert_eq!(
            manufacturer_photo("https://example.com/pictures/Neumi%20BS5P-ARC.webp"),
            None
        );
    }

    #[test]
    fn restricted_measurements_never_write_or_read_generated_pictures() {
        use super::{ImageFormat, PublicAssets};
        use std::io::Cursor;

        let dir = tempfile::tempdir().unwrap();
        let assets = PublicAssets::new(Some(dir.path().into()), true);
        let url = "https://www.spinorama.org/speakers/Restricted/Origin/v1/CEA2034.webp";
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 120, 220, 255]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();

        // Restricted measurements must never write or read cached rasters.
        assert!(assets.save_generated_picture(url, &png, true).is_ok());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(assets.read_cached_picture(url, true).is_none());

        // Unrestricted measurements round-trip locally generated rasters cleanly.
        assert!(assets.save_generated_picture(url, &png, false).is_ok());
        let asset_files = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().and_then(|e| e.to_str()) == Some("asset"))
            .count();
        assert_eq!(asset_files, 1);
        assert!(assets.read_cached_picture(url, true).is_none());
        let loaded = assets.read_cached_picture(url, false).unwrap();
        assert!(loaded.saved);
        assert_eq!(loaded.value.format(), ImageFormat::Png);
    }
}
