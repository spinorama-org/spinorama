//! iOS staticlib — bridges the Spinorama GPUI app into the iOS host.
//!
//! The Swift `AppDelegate` calls `spinorama_ios_start()` to launch
//! the GPUI app (see `SpinoramaApp/BridgingHeader.h`). Adapted from
//! gpui-toolkit's gpui-showcase-ios host.

#[cfg(any(target_os = "ios", target_os = "tvos"))]
mod imp {
    use super::misc::ffi_guard;
    use gpui::*;
    use gpui_ui_kit::i18n::I18nState;
    use gpui_ui_kit::theme::{ThemeState, ThemeVariant};
    use spinorama_native_ui::SpinoramaApp;

    /// Called from Swift to start the GPUI application.
    #[unsafe(no_mangle)]
    pub extern "C" fn spinorama_ios_start() {
        ffi_guard(|| {
            oslog::OsLogger::new("org.spinorama.app")
                .level_filter(log::LevelFilter::Info)
                .init()
                .ok();

            log::info!("spinorama_ios_start: registering app callback");
            gpui_ios::ios::ffi::set_app_callback(Box::new(|cx: &mut App| {
                log::info!("GPUI app callback: setting up Spinorama");
                cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
                cx.set_global(I18nState::new());
                let open_result = cx.open_window(
                    WindowOptions {
                        window_bounds: None,
                        ..Default::default()
                    },
                    |_, cx| cx.new(SpinoramaApp::new),
                );
                if let Err(error) = open_result {
                    log::error!("[iOS] Failed to open Spinorama window: {error}");
                    return;
                }
                cx.activate(true);
            }));
            log::info!("spinorama_ios_start: calling run_app");
            gpui_ios::ios::ffi::run_app();
        })
    }
}

#[cfg(any(target_os = "ios", target_os = "tvos"))]
mod misc;
