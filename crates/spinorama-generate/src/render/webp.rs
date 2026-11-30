//! Lossless WebP export with a source caption below the plot.

// Rust guideline compliant 2026-02-21

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use fontdue::{Font, FontSettings};
use image::{GenericImage, ImageEncoder, Rgba, RgbaImage};

/// Base attribution line on public pictures.
pub const ATTRIBUTION_TEXT: &str = "spinorama.org  CC BY-NC-SA 4.0";

/// Returns the full attribution line for a measurement source label.
#[must_use]
pub fn attribution_text(source: &str) -> String {
    let source = source.split_whitespace().collect::<Vec<_>>().join(" ");
    if source.is_empty() {
        ATTRIBUTION_TEXT.to_owned()
    } else {
        format!("{ATTRIBUTION_TEXT}  |  {source}")
    }
}

fn load_font(explicit: Option<&Path>) -> Option<Font> {
    let env_font = std::env::var("SPINORAMA_FONT").unwrap_or_default();
    let candidates: Vec<PathBuf> = [
        explicit.map(Path::to_path_buf),
        (!env_font.is_empty()).then(|| PathBuf::from(env_font)),
        Some(PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        )),
        Some(PathBuf::from("/usr/share/fonts/TTF/DejaVuSans.ttf")),
        Some(PathBuf::from(
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        )),
        Some(PathBuf::from("/opt/homebrew/share/fonts/DejaVuSans.ttf")),
    ]
    .into_iter()
    .flatten()
    .collect();
    for candidate in candidates {
        if candidate.is_file()
            && let Ok(bytes) = std::fs::read(&candidate)
            && let Ok(font) = Font::from_bytes(bytes, FontSettings::default())
        {
            return Some(font);
        }
    }
    None
}

fn text_width(font: &Font, text: &str, px: f32) -> i32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "text width fits in i32 pixels"
    )]
    let width = text
        .chars()
        .map(|c| f64::from(font.metrics(c, px).advance_width))
        .sum::<f64>() as i32;
    width
}

fn draw_text(overlay: &mut RgbaImage, font: &Font, text: &str, px: f32, x0: i32, y0: i32) {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "font size fits in i32 pixels"
    )]
    let baseline = y0 + px as i32;
    let mut pen_x = f64::from(x0);
    for c in text.chars() {
        let (metrics, bitmap) = font.rasterize(c, px);
        #[expect(clippy::cast_possible_truncation, reason = "pen position fits in i32")]
        let gx = pen_x as i32 + metrics.xmin;
        let gy = baseline - metrics.height as i32 - metrics.ymin;
        for row in 0..metrics.height {
            for col in 0..metrics.width {
                let coverage = bitmap[row * metrics.width + col];
                if coverage == 0 {
                    continue;
                }
                let px_x = gx + col as i32;
                let px_y = gy + row as i32;
                if px_x < 0 || px_y < 0 {
                    continue;
                }
                #[expect(clippy::cast_sign_loss, reason = "coordinates checked non-negative")]
                let (ux, uy) = (px_x as u32, px_y as u32);
                if ux >= overlay.width() || uy >= overlay.height() {
                    continue;
                }
                let alpha = coverage;
                let pixel = overlay.get_pixel_mut(ux, uy);
                if alpha > pixel[3] {
                    *pixel = image::Rgba([65, 65, 65, alpha]);
                }
            }
        }
        pen_x += f64::from(metrics.advance_width);
    }
}

/// Converts a plot PNG to lossless WebP with a source caption.
///
/// # Errors
///
/// Returns an error when the PNG cannot be decoded or encoded as WebP.
pub fn attributed_webp(
    png_bytes: &[u8],
    caption: &str,
    font_path: Option<&Path>,
) -> Result<Vec<u8>> {
    attributed_webp_with_access(png_bytes, caption, font_path, false)
}

/// [`attributed_webp`] with licence gating: `monochrome` greyscales
/// the picture (public `public_api = false` measurements are
/// black-and-white on the web).
///
/// # Errors
///
/// Returns an error when the PNG cannot be decoded or encoded as WebP.
pub fn attributed_webp_with_access(
    png_bytes: &[u8],
    caption: &str,
    font_path: Option<&Path>,
    monochrome: bool,
) -> Result<Vec<u8>> {
    let font = load_font(font_path);
    encode(png_bytes, caption, font.as_ref(), monochrome)
}

fn encode(
    png_bytes: &[u8],
    caption: &str,
    font: Option<&Font>,
    monochrome: bool,
) -> Result<Vec<u8>> {
    let decoded = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
        .context("decoding rendered PNG")?;
    let mut image = if monochrome {
        image::DynamicImage::ImageLuma8(image::imageops::grayscale(&decoded)).to_rgba8()
    } else {
        decoded.to_rgba8()
    };
    if let Some(font) = font.filter(|_| !caption.is_empty()) {
        const FOOTER_HEIGHT: u32 = 24;
        let (width, height) = image.dimensions();
        let mut output = RgbaImage::from_pixel(width, height + FOOTER_HEIGHT, Rgba([255; 4]));
        output.copy_from(&image, 0, 0)?;
        let mut footer = RgbaImage::new(width, FOOTER_HEIGHT);
        let text_px = 12.0;
        let caption_width = text_width(font, caption, text_px).max(1);
        let available = width.saturating_sub(24).max(1);
        let scale = (available as f32 / caption_width as f32).min(1.0);
        draw_text(&mut footer, font, caption, text_px * scale, 12, 4);
        image::imageops::overlay(&mut output, &footer, 0, i64::from(height));
        image = output;
    }
    let mut bytes = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes).write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(bytes)
}

/// Checks for the lossless payload written by the graph encoder.
pub fn is_lossless(path: &Path) -> bool {
    let mut header = [0; 16];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .is_ok()
        && &header[..4] == b"RIFF"
        && &header[8..] == b"WEBPVP8L"
}

/// Converts every PNG under `png_root` to a lossless WebP under
/// `webp_root`, mirroring relative paths.
///
/// Files are converted in parallel across CPU cores (the font is loaded
/// once). Returns the number of images written. Existing WebP files
/// are overwritten; the write is atomic per file
/// (`<name>.webp.tmp` rename).
///
/// # Errors
///
/// Returns an error when a PNG cannot be read, encoded, or written.
pub fn convert_png_tree(
    png_root: &Path,
    webp_root: &Path,
    watermark: &str,
    font_path: Option<&Path>,
) -> Result<usize> {
    convert_png_tree_with_access(png_root, webp_root, watermark, font_path, false)
}

/// [`convert_png_tree`] with licence gating (see
/// [`attributed_webp_with_access`]).
///
/// # Errors
///
/// Returns an error when a PNG cannot be read, encoded, or written.
pub fn convert_png_tree_with_access(
    png_root: &Path,
    webp_root: &Path,
    watermark: &str,
    font_path: Option<&Path>,
    monochrome: bool,
) -> Result<usize> {
    let mut pngs = Vec::new();
    collect_pngs(png_root, &mut pngs)?;
    pngs.sort();
    if pngs.is_empty() {
        return Ok(0);
    }
    let font = load_font(font_path);
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(8);
    let chunk = pngs.len().div_ceil(threads).max(1);
    let results: Vec<Result<usize>> = std::thread::scope(|scope| {
        let handles: Vec<_> = pngs
            .chunks(chunk)
            .map(|chunk| {
                let font = &font;
                scope.spawn(move || -> Result<usize> {
                    let mut written = 0usize;
                    for png in chunk {
                        let relative = png.strip_prefix(png_root).unwrap_or(png);
                        let stem = relative.with_extension("");
                        let bytes = std::fs::read(png)
                            .with_context(|| format!("reading {}", png.display()))?;
                        let webp = encode(&bytes, watermark, font.as_ref(), monochrome)?;
                        let target = webp_root.join(&stem).with_extension("webp");
                        if let Some(parent) = target.parent() {
                            std::fs::create_dir_all(parent)
                                .with_context(|| format!("creating {}", parent.display()))?;
                        }
                        let tmp = target.with_extension("webp.tmp");
                        std::fs::write(&tmp, webp)
                            .with_context(|| format!("writing {}", tmp.display()))?;
                        std::fs::rename(&tmp, &target)
                            .with_context(|| format!("renaming to {}", target.display()))?;
                        written += 1;
                    }
                    Ok(written)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("WebP worker thread panicked")))
            })
            .collect()
    });
    let mut written = 0usize;
    for result in results {
        written += result?;
    }
    Ok(written)
}

fn collect_pngs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_pngs(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "png") {
            out.push(path);
        }
    }
    Ok(())
}
