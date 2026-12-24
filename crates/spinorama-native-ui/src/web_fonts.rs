//! Deferred web font loading for the WASM bundle.
//!
//! On `wasm32-unknown-unknown`, `gpui-miniapp` is compiled with `minimal-font`,
//! embedding only `IBMPlexSans-Regular.ttf` (~196 KB) inside the `.wasm` binary.
//! The remaining UI weights, monospace faces, and Unicode fallback are served as
//! separate immutable files under `./fonts/`:
//!
//! 1. `index.html` preloads the primary `IBM Plex Sans` weights in parallel with
//!    the `.wasm` download and hands any completed buffers to
//!    [`register_preloaded_font`] before [`crate::run_app`] opens the window.
//! 2. Once the window is created, [`install_preloaded_fonts`] registers those
//!    faces before the first frame lays out text, and
//!    [`spawn_deferred_font_loading`] fetches any remaining weights, `Lilex`,
//!    and `DejaVuSans` in the background without blocking startup.

#[cfg(target_family = "wasm")]
use std::borrow::Cow;
#[cfg(target_family = "wasm")]
use std::collections::HashSet;
#[cfg(target_family = "wasm")]
use std::sync::{Mutex, OnceLock};

#[cfg(target_family = "wasm")]
const PRIMARY_FONT_BATCH: &[&str] = &[
    "IBMPlexSans-SemiBold.ttf",
    "IBMPlexSans-Italic.ttf",
    "IBMPlexSans-SemiBoldItalic.ttf",
];

#[cfg(target_family = "wasm")]
const MONO_FONT_BATCH: &[&str] = &[
    "Lilex-Regular.ttf",
    "Lilex-Bold.ttf",
    "Lilex-Italic.ttf",
    "Lilex-BoldItalic.ttf",
];

#[cfg(target_family = "wasm")]
const FALLBACK_FONT_BATCH: &[&str] = &["DejaVuSans.ttf"];

#[cfg(target_family = "wasm")]
const FONT_FETCH_TIMEOUT_SECS: u64 = 30;

#[cfg(target_family = "wasm")]
#[derive(Default)]
struct PreloadedFontState {
    pending: Vec<Vec<u8>>,
    loaded_names: HashSet<String>,
}

#[cfg(target_family = "wasm")]
fn preloaded_state() -> &'static Mutex<PreloadedFontState> {
    static STATE: OnceLock<Mutex<PreloadedFontState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(PreloadedFontState::default()))
}

/// Buffers a font preloaded by `index.html` so it can be registered before the
/// first frame renders.
#[cfg(target_family = "wasm")]
pub fn register_preloaded_font(name: &str, bytes: Vec<u8>) {
    if bytes.is_empty() {
        return;
    }
    if let Ok(mut state) = preloaded_state().lock()
        && state.loaded_names.insert(name.to_owned())
    {
        state.pending.push(bytes);
    }
}

/// Registers any fonts already buffered via [`register_preloaded_font`].
#[cfg(target_family = "wasm")]
pub(crate) fn install_preloaded_fonts(cx: &mut gpui::App) {
    let pending = preloaded_state()
        .lock()
        .map(|mut state| std::mem::take(&mut state.pending))
        .unwrap_or_default();
    if pending.is_empty() {
        return;
    }
    let fonts: Vec<Cow<'static, [u8]>> = pending.into_iter().map(Cow::Owned).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("spinorama web_fonts: failed to register preloaded fonts: {error:#}");
    }
}

/// Spawns a background task to fetch and register any remaining external fonts.
#[cfg(target_family = "wasm")]
pub(crate) fn spawn_deferred_font_loading(cx: &mut gpui::App) {
    let Some(base_url) = fonts_base_url() else {
        return;
    };
    let already_loaded = preloaded_state()
        .lock()
        .map(|state| state.loaded_names.clone())
        .unwrap_or_default();

    cx.spawn(async move |cx| {
        for batch in [PRIMARY_FONT_BATCH, MONO_FONT_BATCH, FALLBACK_FONT_BATCH] {
            let mut loaded: Vec<Cow<'static, [u8]>> = Vec::new();
            for &name in batch {
                if already_loaded.contains(name) {
                    continue;
                }
                let url = format!("{base_url}{name}");
                match crate::public_http::download_bytes(&url, FONT_FETCH_TIMEOUT_SECS).await {
                    Ok(bytes) if !bytes.is_empty() => loaded.push(Cow::Owned(bytes)),
                    Ok(_) => {}
                    Err(error) => {
                        eprintln!("spinorama web_fonts: skipping {name}: {error}");
                    }
                }
            }
            if loaded.is_empty() {
                continue;
            }
            let _ = cx.update(|cx| {
                if let Err(error) = cx.text_system().add_fonts(loaded) {
                    eprintln!("spinorama web_fonts: failed to register deferred fonts: {error:#}");
                    return;
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

#[cfg(target_family = "wasm")]
fn fonts_base_url() -> Option<String> {
    let location = web_sys::window()?.location();
    let origin = location.origin().ok()?;
    let pathname = location.pathname().ok()?;
    Some(build_fonts_base_url(&origin, &pathname))
}

#[cfg(any(test, target_family = "wasm"))]
fn build_fonts_base_url(origin: &str, pathname: &str) -> String {
    let dir = match pathname.rsplit_once('/') {
        Some((prefix, _)) => prefix,
        None => "",
    };
    let origin = origin.trim_end_matches('/');
    if dir.is_empty() {
        format!("{origin}/fonts/")
    } else {
        format!("{origin}{dir}/fonts/")
    }
}

#[cfg(test)]
mod tests {
    use super::build_fonts_base_url;

    #[test]
    fn resolves_fonts_url_from_app_directory() {
        assert_eq!(
            build_fonts_base_url("https://measurements.spinorama.org", "/app/"),
            "https://measurements.spinorama.org/app/fonts/"
        );
        assert_eq!(
            build_fonts_base_url("https://measurements.spinorama.org", "/app/index.html"),
            "https://measurements.spinorama.org/app/fonts/"
        );
        assert_eq!(
            build_fonts_base_url("https://measurements.spinorama.org/", "/"),
            "https://measurements.spinorama.org/fonts/"
        );
    }
}
