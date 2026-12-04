use crate::app::SpinoramaApp;
use crate::headless::{draw_capture, make_context, open_app_window};
use crate::visual_matrix::{NATIVE_CAPTURE_SCALE, Screen, native_captures};
use gpui::{Context, HeadlessAppContext, Image, ImageFormat};
use image::RgbaImage;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

pub(super) fn run(args: &[String]) -> Result<(), String> {
    if let [directory, flag, scenario, viewport] = args
        && flag == "--replay"
    {
        return crate::app::replay::run(Path::new(directory), scenario, viewport);
    }
    let (directory, filter) = match args {
        [directory] => (directory, None),
        [directory, flag, filter] if flag == "--filter" && !filter.is_empty() => {
            (directory, Some(filter))
        }
        _ => return Err("Usage: --capture-visuals <out_dir> [--filter SUBSTR]".into()),
    };
    let captures: Vec<_> = native_captures()
        .into_iter()
        .filter(|capture| filter.is_none_or(|filter| capture.id.contains(filter)))
        .collect();
    if captures.is_empty() {
        return Err("No native captures matched the filter.".into());
    }
    let directory = Path::new(directory);
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("create output directory: {error}"))?;
    let mut context = make_context()?;
    let picture = if captures.iter().any(|entry| {
        matches!(
            entry.screen,
            Screen::SavedPicture | Screen::ComparePartialPair
        )
    }) {
        let image = render(&mut context, 760, 520, |app, _| {
            app.install_capture_picture_source()
        })?;
        let mut png = Cursor::new(Vec::new());
        image
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|error| format!("encode saved picture fixture: {error}"))?;
        Some(Arc::new(Image::from_bytes(
            ImageFormat::Png,
            png.into_inner(),
        )))
    } else {
        None
    };
    for capture in &captures {
        let viewport = capture.viewport;
        let image = render(&mut context, viewport.width, viewport.height, |app, cx| {
            app.install_capture(capture, picture.clone(), cx)
        })
        .map_err(|error| format!("{}: {error}", capture.id))?;
        let output = directory.join(format!("{}.png", capture.id));
        image
            .save(&output)
            .map_err(|error| format!("save {}: {error}", output.display()))?;
    }
    println!(
        "Captured {} native screenshots in {}",
        captures.len(),
        directory.display()
    );
    Ok(())
}

fn render(
    context: &mut HeadlessAppContext,
    width: u32,
    height: u32,
    install: impl FnOnce(&mut SpinoramaApp, &mut Context<SpinoramaApp>) -> Result<(), String>,
) -> Result<RgbaImage, String> {
    let window = open_app_window(context, width as f32, height as f32)?;
    window
        .update(context, |app, _, cx| install(app, cx))
        .map_err(|error| format!("prepare capture: {error}"))??;
    let handle = window.into();
    draw_capture(context, handle)?;
    context.run_until_parked();
    let image = draw_capture(context, handle)?;
    context
        .update_window(handle, |_, window, _| window.remove_window())
        .map_err(|error| format!("close capture: {error}"))?;
    context.run_until_parked();
    let (width, height) = (width * NATIVE_CAPTURE_SCALE, height * NATIVE_CAPTURE_SCALE);
    if image.dimensions() != (width, height) {
        return Err(format!(
            "expected {width} × {height} pixels, captured {} × {}",
            image.width(),
            image.height()
        ));
    }
    Ok(image)
}
