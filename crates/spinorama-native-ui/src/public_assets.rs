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
        let url = dev_asset_url(&url).unwrap_or(url);
        #[cfg(not(target_family = "wasm"))]
        let path = self
            .directory
            .as_ref()
            .map(|directory| disk::path(directory, &url));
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
        let result = match crate::public_http::download(url, 15).await {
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
