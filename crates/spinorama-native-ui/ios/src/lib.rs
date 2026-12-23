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
    #[cfg(target_os = "ios")]
    use spinorama_native_ui::{ActivitySession, MobileStartupTarget, deliver_activity_session};
    use std::ffi::{CStr, c_char};
    #[cfg(target_os = "ios")]
    use std::{
        cell::RefCell,
        ffi::{CString, c_void},
    };

    #[cfg(target_os = "ios")]
    type ExportEqFile = extern "C" fn(*const c_char, *const u8, usize) -> bool;
    #[cfg(target_os = "ios")]
    type ShareLink = extern "C" fn(*const c_char) -> bool;
    #[cfg(target_os = "ios")]
    type ReportStartupFrame = extern "C" fn(*const c_char);
    #[cfg(target_os = "ios")]
    type SaveSession = unsafe extern "C" fn(*mut c_void, *const c_char);
    #[cfg(target_os = "ios")]
    type CaptureProtector = extern "C" fn(bool);

    #[cfg(target_os = "ios")]
    thread_local! {
        static SESSION_WINDOW: RefCell<Option<(WindowHandle<SpinoramaApp>, AsyncApp)>> = const { RefCell::new(None) };
    }

    #[cfg(target_os = "ios")]
    fn export_eq_file(export: ExportEqFile, filename: &str, contents: &str) -> Result<(), String> {
        let filename = std::ffi::CString::new(filename).map_err(|error| error.to_string())?;
        let presented = export(filename.as_ptr(), contents.as_ptr(), contents.len());
        if presented {
            Ok(())
        } else {
            Err("The iOS file picker could not open.".into())
        }
    }

    fn safe_area() -> Edges<Pixels> {
        let (top, left, bottom, right) = gpui_ios::safe_area_insets();
        Edges {
            top: px(top),
            left: px(left),
            bottom: px(bottom),
            right: px(right),
        }
    }

    #[cfg(target_os = "ios")]
    fn sync_status_bar(cx: &mut App) {
        use gpui_ios::StatusBarContentStyle;

        let style = if cx.global::<ThemeState>().theme.variant.is_dark() {
            StatusBarContentStyle::Light
        } else {
            StatusBarContentStyle::Dark
        };
        gpui_ios::ios::set_status_bar_style(style);
    }

    /// Delivers a URL received by the iOS scene.
    ///
    /// # Safety
    /// A non-null pointer must refer to a readable terminated C string for this call.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn spinorama_ios_open_url(url: *const c_char) {
        ffi_guard(|| {
            if url.is_null() {
                return;
            }
            // SAFETY: The scene passes a string borrowed for this call using Swift's withCString.
            let url = unsafe { CStr::from_ptr(url) };
            if let Ok(url) = url.to_str() {
                spinorama_native_ui::deliver_website_url(url.to_owned());
            }
        });
    }

    /// Copies the current restorable view into UIKit's scene activity.
    ///
    /// # Safety
    /// Call on the main thread with a context valid for the receiver. The
    /// receiver may read the encoded string for the duration of the call.
    #[cfg(target_os = "ios")]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn spinorama_ios_save_session(
        activity: *mut c_void,
        receive: Option<SaveSession>,
    ) -> bool {
        ffi_guard(|| {
            let Some(receive) = receive else {
                return false;
            };
            let Some((window, mut cx)) = SESSION_WINDOW.with_borrow(Clone::clone) else {
                return false;
            };
            let Some(encoded) = window
                .update(&mut cx, |app, _, _| app.activity_session())
                .ok()
                .flatten()
                .and_then(|session| session.encode())
                .and_then(|value| CString::new(value).ok())
            else {
                return false;
            };
            // SAFETY: The caller supplies a valid context and the string lives through the call.
            unsafe { receive(activity, encoded.as_ptr()) };
            true
        })
    }

    /// Queues a UIKit scene's saved view for restoration.
    ///
    /// # Safety
    /// A non-null pointer must refer to a readable terminated C string for this call.
    #[cfg(target_os = "ios")]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn spinorama_ios_restore_session(saved: *const c_char) {
        ffi_guard(|| {
            if saved.is_null() {
                return;
            }
            // SAFETY: Swift's withCString borrows the string for this call.
            if let Ok(saved) = unsafe { CStr::from_ptr(saved) }.to_str()
                && let Some(session) = ActivitySession::decode(saved)
            {
                deliver_activity_session(session);
            }
        });
    }

    /// Called from Swift to start the GPUI application.
    #[unsafe(no_mangle)]
    pub extern "C" fn spinorama_ios_start(
        #[cfg(target_os = "ios")] export: Option<ExportEqFile>,
        #[cfg(target_os = "ios")] share_link: Option<ShareLink>,
        #[cfg(target_os = "ios")] startup_target: i32,
        #[cfg(target_os = "ios")] report_startup_frame: Option<ReportStartupFrame>,
        #[cfg(target_os = "ios")] set_capture_protected: Option<CaptureProtector>,
    ) {
        ffi_guard(|| {
            oslog::OsLogger::new("org.spinorama.apps")
                .level_filter(log::LevelFilter::Info)
                .init()
                .ok();

            log::info!("spinorama_ios_start: registering app callback");
            gpui_ios::ios::ffi::set_app_callback(Box::new(move |cx: &mut App| {
                log::info!("GPUI app callback: setting up Spinorama");
                cx.set_global(ThemeState::with_variant(ThemeVariant::Light));
                #[cfg(target_os = "ios")]
                {
                    sync_status_bar(cx);
                    cx.observe_global::<ThemeState>(sync_status_bar).detach();
                }
                cx.set_global(I18nState::new());
                #[cfg(target_os = "ios")]
                if let Some(export) = export {
                    spinorama_native_ui::set_eq_file_exporter(cx, move |filename, contents| {
                        export_eq_file(export, filename, contents)
                    });
                }
                #[cfg(target_os = "ios")]
                if let Some(share) = share_link {
                    spinorama_native_ui::set_link_sharer(cx, move |url| {
                        CString::new(url).is_ok_and(|url| share(url.as_ptr()))
                    });
                }
                #[cfg(target_os = "ios")]
                if let Some(protect) = set_capture_protected {
                    spinorama_native_ui::set_ios_capture_protector(move |enabled| {
                        protect(enabled);
                    });
                }
                let open_result = cx.open_window(
                    WindowOptions {
                        window_bounds: None,
                        ..Default::default()
                    },
                    |_, cx| {
                        cx.new(|cx| {
                            let app = SpinoramaApp::new(cx).with_safe_area(safe_area);
                            #[cfg(target_os = "ios")]
                            if let Some((target, report)) =
                                MobileStartupTarget::from_host(startup_target)
                                    .zip(report_startup_frame)
                            {
                                return app.with_mobile_startup(target, move |frame| {
                                    report(frame.label().as_ptr());
                                });
                            }
                            app
                        })
                    },
                );
                match open_result {
                    Ok(_window) => {
                        #[cfg(target_os = "ios")]
                        SESSION_WINDOW.with(|slot| slot.replace(Some((_window, cx.to_async()))));
                    }
                    Err(error) => {
                        log::error!("[iOS] Failed to open Spinorama window: {error}");
                        return;
                    }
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
