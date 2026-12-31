//! Spinorama native viewer library: one GPUI app entity shared by
//! the desktop binaries (`spinorama`, macOS/Linux/Windows), the
//! wasm build, and the mobile host crates (`ios/`, `android/`).
//!
//! Measurements are fetched from the public Spinorama API. Saved graph
//! images can also be viewed offline.

// Rust guideline compliant 2026-02-21

use gpui::*;
use gpui_miniapp::{MiniApp, MiniAppConfig};

mod analytics;
pub mod api;
mod app;
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
mod capture_bench;
mod catalog;
mod catalog_search;
mod comparison;
mod data_export;
mod eq;
mod eq_export;
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
mod headless;
mod headphones;
mod links;
#[cfg(target_os = "macos")]
mod macos_urls;
mod measurement_import;
#[cfg(not(target_family = "wasm"))]
mod open_urls;
mod pdf_report;
mod preferences;
mod public_assets;
mod public_http;
mod published_catalog;
mod render;
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
mod render_images;
mod room_fit;
mod secure_window;
mod speaker_search;
mod spinorama_section;
mod strings;
pub mod types;
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
mod ui_bench;
mod utils;
#[cfg(all(target_os = "macos", feature = "capture-bench"))]
mod visual_capture;
#[cfg(not(target_family = "wasm"))]
mod visual_matrix;
#[cfg(any(test, target_family = "wasm"))]
pub mod web_fonts;
#[cfg(any(test, target_family = "wasm"))]
mod web_touch;

#[cfg(any(target_os = "android", target_os = "ios"))]
#[doc(inline)]
pub use app::ActivitySession;
pub use app::SpinoramaApp;
#[cfg(any(target_os = "android", target_os = "ios"))]
#[doc(inline)]
pub use app::{MobileStartupFrame, MobileStartupTarget};
#[cfg(any(target_os = "android", target_os = "ios"))]
#[doc(inline)]
pub use eq_export::set_eq_file_exporter;
#[cfg(any(target_os = "android", target_os = "ios"))]
#[doc(inline)]
pub use links::set_link_sharer;
#[cfg(target_os = "android")]
#[doc(inline)]
pub use links::set_website_browser;
#[cfg(any(target_os = "android", target_os = "ios"))]
#[doc(inline)]
pub use open_urls::deliver_activity_session;
#[cfg(not(target_family = "wasm"))]
#[doc(inline)]
pub use open_urls::deliver_website_url;
#[cfg(target_os = "ios")]
#[doc(inline)]
pub use secure_window::set_ios_capture_protector;

#[cfg(target_family = "wasm")]
pub(crate) fn wasm_system_theme() -> gpui_ui_kit::theme::ThemeVariant {
    let Some(window) = web_sys::window() else {
        return gpui_ui_kit::theme::ThemeVariant::Light;
    };
    if let Ok(search) = window.location().search() {
        for pair in search.trim_start_matches('?').split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == "theme"
                && let Some(variant) = gpui_miniapp::theme_from_name(v)
            {
                return variant;
            }
        }
    }
    let prefers_dark = window
        .match_media("(prefers-color-scheme: dark)")
        .ok()
        .flatten()
        .is_some_and(|query| query.matches());
    if prefers_dark {
        gpui_ui_kit::theme::ThemeVariant::Dark
    } else {
        gpui_ui_kit::theme::ThemeVariant::Light
    }
}

/// Opens the viewer in a desktop/wasm window (MiniApp shell).
pub fn run_app() {
    #[cfg(target_os = "macos")]
    let _url_handler = macos_urls::register();

    let preferences = preferences::LocalState::open(None);
    let saved = preferences.values();
    let config = MiniAppConfig::new("Spinorama")
        .size(1200.0, 800.0)
        .with_theme(true)
        .with_i18n(true)
        .scrollable(false);
    let config = match saved
        .language
        .as_deref()
        .and_then(gpui_miniapp::language_from_code)
    {
        Some(language) => config.initial_language(language),
        None => config,
    };
    let saved_theme = saved
        .theme
        .as_deref()
        .and_then(gpui_miniapp::theme_from_name)
        .or(match saved.appearance {
            Some(preferences::Appearance::Dark) => Some(gpui_ui_kit::theme::ThemeVariant::Dark),
            Some(preferences::Appearance::Light) => Some(gpui_ui_kit::theme::ThemeVariant::Light),
            Some(preferences::Appearance::System) => None,
            None => {
                #[cfg(target_family = "wasm")]
                {
                    None
                }
                #[cfg(not(target_family = "wasm"))]
                {
                    Some(gpui_ui_kit::theme::ThemeVariant::Light)
                }
            }
        });
    let config = match saved_theme {
        Some(variant) => config.initial_theme(variant),
        None => {
            #[cfg(target_family = "wasm")]
            {
                config.initial_theme(wasm_system_theme())
            }
            #[cfg(not(target_family = "wasm"))]
            {
                config
            }
        }
    };
    #[cfg(target_family = "wasm")]
    let config = config.initial_design(gpui_miniapp::web_initial_design_style());
    MiniApp::run(config, |cx| {
        #[cfg(target_family = "wasm")]
        {
            web_fonts::install_preloaded_fonts(cx);
            web_fonts::spawn_deferred_font_loading(cx);
        }
        cx.new(SpinoramaApp::new)
    });
}

#[cfg(not(target_family = "wasm"))]
fn run_render_images(args: &[String]) {
    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    {
        if let Err(error) = render_images::run(args) {
            eprintln!("render-images failed: {error}");
            std::process::exit(1);
        }
    }
    #[cfg(not(all(target_os = "macos", feature = "capture-bench")))]
    {
        let _ = args;
        eprintln!("--render-images requires macOS and `--features capture-bench`");
        std::process::exit(1);
    }
}

/// Desktop binary entry point. The `spinorama-render-images` binary
/// shares it and defaults to the batch renderer without a flag.
#[cfg(not(target_family = "wasm"))]
pub fn main_entry() {
    let invoked_as_renderer = std::env::args()
        .next()
        .is_some_and(|arg0| arg0.contains("spinorama-render-images"));
    if invoked_as_renderer {
        let rest: Vec<String> = std::env::args().skip(1).collect();
        let rest = if rest.first().map(String::as_str) == Some("--render-images") {
            rest[1..].to_vec()
        } else {
            rest
        };
        run_render_images(&rest);
        return;
    }
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--visual-manifest" => {
                if args.any(|arg| arg == "--json") {
                    println!("{}", spinorama_section::visual_manifest_json());
                } else {
                    println!("spinorama-native-ui visual capture manifest");
                    for section in spinorama_section::SpinoramaSection::all() {
                        println!("- {}", section.label());
                    }
                }
                return;
            }
            "--capture-bench" => {
                #[cfg(all(target_os = "macos", feature = "capture-bench"))]
                {
                    let rest: Vec<String> = args.collect();
                    if let Err(error) = capture_bench::run(&rest) {
                        eprintln!("capture-bench failed: {error}");
                        std::process::exit(1);
                    }
                    return;
                }
                #[cfg(not(all(target_os = "macos", feature = "capture-bench")))]
                {
                    eprintln!("--capture-bench requires macOS and `--features capture-bench`");
                    std::process::exit(1)
                }
            }
            "--capture-visuals" => {
                #[cfg(all(target_os = "macos", feature = "capture-bench"))]
                {
                    let rest: Vec<String> = args.collect();
                    if let Err(error) = visual_capture::run(&rest) {
                        eprintln!("capture-visuals failed: {error}");
                        std::process::exit(1);
                    }
                    return;
                }
                #[cfg(not(all(target_os = "macos", feature = "capture-bench")))]
                {
                    eprintln!("--capture-visuals requires macOS and `--features capture-bench`");
                    std::process::exit(1);
                }
            }
            "--benchmark-ui" => {
                #[cfg(all(target_os = "macos", feature = "capture-bench"))]
                {
                    let rest: Vec<String> = args.collect();
                    if let Err(error) = ui_bench::run(&rest) {
                        eprintln!("benchmark-ui failed: {error}");
                        std::process::exit(1);
                    }
                    return;
                }
                #[cfg(not(all(target_os = "macos", feature = "capture-bench")))]
                {
                    eprintln!("--benchmark-ui requires macOS and `--features capture-bench`");
                    std::process::exit(1);
                }
            }
            "--render-images" => {
                let rest: Vec<String> = args.collect();
                run_render_images(&rest);
                return;
            }
            "--dev" => {
                let Some(url) = args.next() else {
                    eprintln!("--dev requires an API base URL");
                    std::process::exit(2);
                };
                if let Err(error) = api::set_dev_api_base(&url) {
                    eprintln!("--dev: {error}");
                    std::process::exit(2);
                }
            }
            "--open" => {
                if let Some(url) = args.next() {
                    deliver_website_url(url);
                }
            }
            url if url.starts_with("https://") || url.starts_with("spinorama://") => {
                deliver_website_url(url.to_owned());
            }
            "--help" | "-h" => {
                println!(
                    "Usage: spinorama [--dev <url_api>] [--open <url>] [--visual-manifest [--json]] [--capture-visuals <out_dir> [--filter SUBSTR]] [--capture-bench <cea2034|contour> <fixture.json> <out.png> [iterations]] [--benchmark-ui <browse|compare|contour|statistics> <out_dir> [interactions] [metadata.json]] [--benchmark-ui speaker <out_dir> <speaker> <version> [--offline]] [--render-images <private_root> <out_root> [--limit N] [--filter SUBSTR]]"
                );
                return;
            }
            _ => break,
        }
    }
    if let Err(error) = api::api_base() {
        eprintln!("{}: {error}", api::ENV_API_BASE_URL);
        std::process::exit(2);
    }
    run_app();
}
