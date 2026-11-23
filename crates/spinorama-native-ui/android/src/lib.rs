//! Android dynamic library for the Spinorama GPUI app.
//!
//! `NativeActivity` loads this `.so` and the `android-activity`
//! glue calls `android_main`. Adapted from gpui-toolkit's
//! gpui-showcase-android host.

#[cfg(target_os = "android")]
mod imp {
    use gpui::{App, AppContext, WindowOptions};
    use gpui_ui_kit::i18n::I18nState;
    use gpui_ui_kit::theme::{ThemeState, ThemeVariant};
    use spinorama_native_ui::SpinoramaApp;

    #[unsafe(no_mangle)]
    pub fn android_main(app: android_activity::AndroidApp) {
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("spinorama"),
        );
        std::panic::set_hook(Box::new(|info| {
            log::error!("GPUI Android panic: {info}");
        }));
        // Point the pack loader at app-private storage. The pack is
        // ciphertext; its key is fetched from the API at runtime.
        if let Some(dir) = app.internal_data_path() {
            let pack = dir.join("measurements.spack");
            // SAFETY: single-threaded startup, before any other
            // thread reads the environment.
            unsafe {
                std::env::set_var("SPINORAMA_PACK_PATH", &pack);
            }
        }
        log::info!("android_main: entered");
        // GPUI runs on the first android_main call only; recreated
        // activities hand their surface to it and state is preserved.
        gpui_android::run_android_app(app, |cx: &mut App| {
            log::info!("Application::run callback: opening Spinorama");
            cx.set_global(ThemeState::with_variant(ThemeVariant::Dark));
            cx.set_global(I18nState::new());
            let result = cx.open_window(
                WindowOptions {
                    window_bounds: None,
                    ..Default::default()
                },
                |_, cx| cx.new(SpinoramaApp::new),
            );
            if let Err(error) = result {
                log::error!("failed to open Android Spinorama window: {error}");
                return;
            }
            cx.activate(true);
        });
        log::info!("android_main: Application::run returned");
    }
}
