//! Android dynamic library for the Spinorama GPUI app.
//!
//! `NativeActivity` loads this `.so` and the `android-activity`
//! glue calls `android_main`. Adapted from gpui-toolkit's
//! gpui-showcase-android host.

#[cfg(target_os = "android")]
mod imp {
    use gpui::{
        App, AppContext, AssetSource, Context, Edges, Pixels, SharedString, Window, WindowOptions,
        px,
    };
    use gpui_ui_kit::i18n::I18nState;
    use gpui_ui_kit::theme::{ThemeState, ThemeVariant};
    use jni::EnvUnowned;
    use jni::objects::{JClass, JString, JValue};
    use jni::sys::{jboolean, jfloat, jstring};
    use spinorama_native_ui::{
        ActivitySession, MobileStartupFrame, MobileStartupTarget, SpinoramaApp,
    };
    use std::borrow::Cow;
    use std::sync::{Mutex, OnceLock};
    use tokio::sync::watch;

    static SESSION: Mutex<Option<ActivitySession>> = Mutex::new(None);

    struct ChartFonts;

    impl AssetSource for ChartFonts {
        fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
            let bytes: &[u8] = match path {
                "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" => {
                    include_bytes!("../fonts/IBMPlexSans-Regular.ttf")
                }
                "fonts/lilex/Lilex-Regular.ttf" => include_bytes!("../fonts/Lilex-Regular.ttf"),
                _ => return Ok(None),
            };
            Ok(Some(Cow::Borrowed(bytes)))
        }

        fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
            Ok(Vec::new())
        }
    }

    /// Stages saved activity state before Android starts the native window.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_gpui_mobile_GpuiActivity_nativeRestoreSpinoramaSession<
        'local,
    >(
        mut env: EnvUnowned<'local>,
        _activity: JClass<'local>,
        saved: JString<'local>,
    ) -> jboolean {
        env.with_env(|env| -> jni::errors::Result<jboolean> {
            let session = if saved.is_null() {
                None
            } else {
                ActivitySession::decode(&saved.try_to_string(env)?)
            };
            *SESSION.lock().unwrap_or_else(|error| error.into_inner()) = session.clone();
            Ok(if let Some(session) = session {
                spinorama_native_ui::deliver_activity_session(session);
                true
            } else {
                false
            })
        })
        .resolve::<jni::errors::LogErrorAndDefault>()
    }

    /// Returns the last view observed on the native UI thread.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_gpui_mobile_GpuiActivity_nativeSaveSpinoramaSession<'local>(
        mut env: EnvUnowned<'local>,
        _activity: JClass<'local>,
    ) -> jstring {
        let session = SESSION
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        env.with_env(|env| -> jni::errors::Result<jstring> {
            match session.and_then(|session| session.encode()) {
                Some(saved) => Ok(env.new_string(saved)?.into_raw()),
                None => Ok(std::ptr::null_mut()),
            }
        })
        .resolve::<jni::errors::LogErrorAndDefault>()
    }

    /// Delivers a URL from the Android activity on either startup or resume.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_gpui_mobile_GpuiActivity_nativeOnSpinoramaLink<'local>(
        mut env: EnvUnowned<'local>,
        _activity: JClass<'local>,
        url: JString<'local>,
    ) {
        env.with_env(|env| -> jni::errors::Result<()> {
            spinorama_native_ui::deliver_website_url(url.try_to_string(env)?);
            Ok(())
        })
        .resolve::<jni::errors::LogErrorAndDefault>();
    }

    fn system_back_presses() -> &'static watch::Sender<u64> {
        static PRESSES: OnceLock<watch::Sender<u64>> = OnceLock::new();
        PRESSES.get_or_init(|| watch::channel(0).0)
    }

    /// Queues a committed Android Back action for the native UI thread.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_gpui_mobile_GpuiActivity_nativeOnSystemBack<'local>(
        _env: EnvUnowned<'local>,
        _activity: JClass<'local>,
    ) {
        system_back_presses().send_modify(|count| *count = count.wrapping_add(1));
    }

    fn observe_system_back(window: &Window, cx: &mut Context<SpinoramaApp>) {
        let mut presses = system_back_presses().subscribe();
        let mut handled = *presses.borrow_and_update();
        let listener = cx.spawn_in(window, async move |app, cx| {
            while presses.changed().await.is_ok() {
                let requested = *presses.borrow_and_update();
                let pending = requested.wrapping_sub(handled);
                handled = requested;
                for _ in 0..pending {
                    if !matches!(
                        cx.update(
                            |window, cx| app.update(cx, |app, cx| app.system_back(window, cx))
                        ),
                        Ok(Ok(()))
                    ) {
                        return;
                    }
                }
            }
        });
        cx.on_release(move |_, _| drop(listener)).detach();
    }

    fn set_system_back_enabled(enabled: bool) -> bool {
        use gpui_android::android::jni::{activity, obtain_env};

        let result = obtain_env(|env| {
            let activity = activity(env)?;
            env.call_method(
                &activity,
                jni::jni_str!("gpuiSetSystemBackEnabled"),
                jni::jni_sig!("(Z)V"),
                &[JValue::Bool(enabled)],
            )
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
            Ok(())
        });
        if result.is_err() {
            log::warn!("Unable to update Android system Back handling");
        }
        result.is_ok()
    }

    fn startup_target() -> Option<MobileStartupTarget> {
        use gpui_android::android::jni::{activity, obtain_env};

        let code = obtain_env(|env| {
            let activity = activity(env)?;
            env.call_method(
                &activity,
                jni::jni_str!("gpuiStartupTarget"),
                jni::jni_sig!("()I"),
                &[],
            )
            .and_then(|result| result.i())
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })
        })
        .ok()?;
        MobileStartupTarget::from_host(code)
    }

    fn report_startup_frame(frame: MobileStartupFrame) {
        use gpui_android::android::jni::{activity, obtain_env};

        let result = obtain_env(|env| {
            let activity = activity(env)?;
            let content = env
                .new_string(frame.label().to_string_lossy())
                .map_err(|error| error.to_string())?;
            env.call_method(
                &activity,
                jni::jni_str!("gpuiReportStartupFrame"),
                jni::jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&content)],
            )
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
            Ok(())
        });
        if result.is_err() {
            log::warn!("Unable to report Android startup content");
        }
    }

    fn window_insets() -> &'static watch::Sender<Option<Edges<Pixels>>> {
        static INSETS: OnceLock<watch::Sender<Option<Edges<Pixels>>>> = OnceLock::new();
        INSETS.get_or_init(|| watch::channel(None).0)
    }

    /// Receives the Android activity's visible system insets in logical pixels.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_gpui_mobile_GpuiActivity_nativeOnSpinoramaInsets<'local>(
        _env: EnvUnowned<'local>,
        _activity: JClass<'local>,
        top: jfloat,
        right: jfloat,
        bottom: jfloat,
        left: jfloat,
    ) {
        let next = Some(Edges {
            top: px(top),
            right: px(right),
            bottom: px(bottom),
            left: px(left),
        });
        window_insets().send_if_modified(|current| {
            if *current == next {
                return false;
            }
            *current = next;
            true
        });
    }

    fn observe_window_insets(cx: &mut Context<SpinoramaApp>) {
        let mut insets = window_insets().subscribe();
        let listener = cx.spawn(async move |app, cx| {
            while insets.changed().await.is_ok() {
                if app.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        cx.on_release(move |_, _| drop(listener)).detach();
    }

    fn open_website(url: &str) {
        use gpui_android::android::jni::{activity, obtain_env};

        if obtain_env(|env| {
            let activity = activity(env)?;
            let url = env.new_string(url).map_err(|error| error.to_string())?;
            env.call_method(
                &activity,
                jni::jni_str!("gpuiOpenWebsite"),
                jni::jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&url)],
            )
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
            Ok(())
        })
        .is_err()
        {
            log::warn!("Unable to open the Android browser");
        }
    }

    fn export_eq_file(filename: &str, contents: &str) -> Result<(), String> {
        use gpui_android::android::jni::{activity, obtain_env};

        obtain_env(|env| {
            let activity = activity(env)?;
            let filename = env
                .new_string(filename)
                .map_err(|error| error.to_string())?;
            let bytes = env
                .byte_array_from_slice(contents.as_bytes())
                .map_err(|error| error.to_string())?;
            env.call_method(
                &activity,
                jni::jni_str!("gpuiExportEqFile"),
                jni::jni_sig!("(Ljava/lang/String;[B)V"),
                &[JValue::Object(&filename), JValue::Object(&bytes)],
            )
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })?;
            Ok(())
        })
    }

    fn share_link(url: &str) -> bool {
        use gpui_android::android::jni::{activity, obtain_env};

        obtain_env(|env| {
            let activity = activity(env)?;
            let url = env.new_string(url).map_err(|error| error.to_string())?;
            env.call_method(
                &activity,
                jni::jni_str!("gpuiShareWebsiteLink"),
                jni::jni_sig!("(Ljava/lang/String;)Z"),
                &[JValue::Object(&url)],
            )
            .and_then(|result| result.z())
            .map_err(|error| {
                env.exception_clear();
                error.to_string()
            })
        })
        .unwrap_or(false)
    }

    fn safe_area() -> Edges<Pixels> {
        if let Some(insets) = window_insets().borrow().clone() {
            return insets;
        }
        let Some(window) =
            gpui_android::android::jni::platform().and_then(|host| host.primary_window())
        else {
            return Edges::default();
        };
        let insets = window.safe_area_insets_logical();
        Edges {
            top: px(insets.top),
            bottom: px(insets.bottom),
            left: px(insets.left),
            right: px(insets.right),
        }
    }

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
        let settings_directory = app.internal_data_path();
        log::info!("android_main: entered");
        gpui_android::run_android_app_with_assets(app, ChartFonts, move |cx: &mut App| {
            log::info!("Application::run callback: opening Spinorama");
            cx.set_global(ThemeState::with_variant(ThemeVariant::Light));
            cx.set_global(I18nState::new());
            spinorama_native_ui::set_website_browser(cx, open_website);
            spinorama_native_ui::set_link_sharer(cx, share_link);
            spinorama_native_ui::set_eq_file_exporter(cx, export_eq_file);
            let result = cx.open_window(
                WindowOptions {
                    window_bounds: None,
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        observe_window_insets(cx);
                        observe_system_back(window, cx);
                        let app = SpinoramaApp::new_with_preferences_directory(
                            settings_directory.as_deref(),
                            cx,
                        )
                        .with_safe_area(safe_area);
                        let app = if let Some(target) = startup_target() {
                            app.with_mobile_startup(target, report_startup_frame)
                        } else {
                            app
                        };
                        let mut back_enabled =
                            app.handles_system_back() && set_system_back_enabled(true);
                        cx.observe_self(move |app, _| {
                            let session = app.activity_session();
                            *SESSION.lock().unwrap_or_else(|error| error.into_inner()) = session;
                            let enabled = app.handles_system_back();
                            if enabled != back_enabled && set_system_back_enabled(enabled) {
                                back_enabled = enabled;
                            }
                        })
                        .detach();
                        app
                    })
                },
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
