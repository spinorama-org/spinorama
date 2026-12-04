use gpui::{App, Task};

#[cfg(any(target_os = "android", target_os = "ios"))]
type LaunchExport = dyn Fn(&str, &str) -> Result<(), String>;

#[cfg(any(target_os = "android", target_os = "ios"))]
struct EqFileExporter(Box<LaunchExport>);

#[cfg(any(target_os = "android", target_os = "ios"))]
impl gpui::Global for EqFileExporter {}

/// Registers the platform's EQ file export dialog.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn set_eq_file_exporter(
    cx: &mut App,
    launch: impl Fn(&str, &str) -> Result<(), String> + 'static,
) {
    cx.set_global(EqFileExporter(Box::new(launch)));
}

pub(crate) fn available(_cx: &App) -> bool {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return _cx.try_global::<EqFileExporter>().is_some();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    cfg!(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    ))
}

pub(crate) fn start(
    cx: &App,
    url: &str,
    contents: String,
) -> Task<Result<Option<&'static str>, String>> {
    export_text(cx, filename(url), contents, "EQ file saved.")
}

/// Saves generated text (measurement data exports) through the same
/// platform file flow as EQ presets.
pub(crate) fn export_text(
    cx: &App,
    suggested_name: String,
    contents: String,
    saved_message: &'static str,
) -> Task<Result<Option<&'static str>, String>> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        let home = std::env::home_dir().unwrap_or_else(|| ".".into());
        let downloads = home.join("Downloads");
        let directory = if downloads.is_dir() {
            &downloads
        } else {
            &home
        };
        let destination = cx.prompt_for_new_path(directory, Some(&suggested_name));
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_| {
            let Some(path) = destination
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())?
            else {
                return Ok(None);
            };
            executor
                .spawn(async move { crate::preferences::replace_file(&path, contents.as_bytes()) })
                .await
                .map_err(|error| error.to_string())?;
            Ok(Some(saved_message))
        })
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = saved_message;
        let result = cx
            .try_global::<EqFileExporter>()
            .ok_or_else(|| "The system file picker is unavailable.".to_owned())
            .and_then(|exporter| (exporter.0)(&suggested_name, &contents));
        Task::ready(result.map(|()| None))
    }
    #[cfg(not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    )))]
    {
        let _ = (cx, suggested_name, contents, saved_message);
        Task::ready(Err("The system file picker is unavailable.".into()))
    }
}

/// Saves generated binary content (PDF reports) through the desktop
/// save dialog; the mobile share flow is text-only.
pub(crate) fn export_bytes(
    cx: &App,
    suggested_name: String,
    contents: Vec<u8>,
    saved_message: &'static str,
) -> Task<Result<Option<&'static str>, String>> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        let home = std::env::home_dir().unwrap_or_else(|| ".".into());
        let downloads = home.join("Downloads");
        let directory = if downloads.is_dir() {
            &downloads
        } else {
            &home
        };
        let destination = cx.prompt_for_new_path(directory, Some(&suggested_name));
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_| {
            let Some(path) = destination
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())?
            else {
                return Ok(None);
            };
            executor
                .spawn(async move { crate::preferences::replace_file(&path, &contents) })
                .await
                .map_err(|error| error.to_string())?;
            Ok(Some(saved_message))
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (cx, suggested_name, contents, saved_message);
        Task::ready(Err("PDF export needs the desktop save dialog.".into()))
    }
}

fn filename(url: &str) -> String {
    url.rsplit_once('/')
        .and_then(|(_, last)| urlencoding::decode(last).ok())
        .filter(|name| {
            name.ends_with(".txt")
                && name.len() <= 120
                && name
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_. ".contains(&byte))
        })
        .map_or_else(|| "spinorama-eq.txt".into(), |name| name.into_owned())
}
