//! Lossless WebP export contract tests.

use spinorama_generate::render::webp::{attributed_webp, attribution_text, is_lossless};

#[test]
fn export_preserves_plot_pixels() {
    let mut original = image::RgbImage::from_pixel(320, 240, image::Rgb([255, 255, 255]));
    for x in 20..300 {
        original.put_pixel(x, x / 2, image::Rgb([37, 129, 217]));
    }
    let mut png = std::io::Cursor::new(Vec::new());
    original
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let caption = attribution_text("Audio Science Review");
    let webp = attributed_webp(png.get_ref(), &caption, None).unwrap();
    assert_eq!(
        webp,
        attributed_webp(png.get_ref(), &caption, None).unwrap()
    );

    let decoded = image::load_from_memory(&webp).unwrap().to_rgb8();
    let plot = image::imageops::crop_imm(&decoded, 0, 0, 320, 240).to_image();
    assert_eq!(plot, original);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.webp");
    std::fs::write(&path, &webp).unwrap();
    assert!(is_lossless(&path));
}

#[test]
fn caption_includes_source() {
    assert_eq!(attribution_text(""), "spinorama.org  CC BY-NC-SA 4.0");
    assert_eq!(
        attribution_text("Audio Science Review"),
        "spinorama.org  CC BY-NC-SA 4.0  |  Audio Science Review"
    );
}
