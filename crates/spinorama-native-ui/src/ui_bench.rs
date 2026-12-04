use crate::app::SpinoramaApp;
use crate::headless::{make_context, open_app_window};
use crate::preferences::{Appearance, LocalState, replace_file};
use crate::published_catalog::CatalogFile;
use crate::types::PlotTextSize;
use crate::visual_matrix::{NATIVE_CAPTURE_SCALE, NativeCapture, Screen, Viewport};
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Global, HeadlessAppContext, InputEvent,
    IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, Styled,
    WindowHandle, canvas, point, px, size,
};
use image::RgbaImage;
use serde::Serialize;
use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

const VIEWPORT: Viewport = Viewport {
    id: "phone",
    label: "Phone-sized headless viewport",
    width: 390,
    height: 844,
    scale_factor: NATIVE_CAPTURE_SCALE,
};
const USAGE: &str =
    "--benchmark-ui <browse|compare|contour|statistics> <out_dir> [interactions] [metadata.json]";
const SPEAKER_USAGE: &str = "--benchmark-ui speaker <out_dir> <speaker> <version> [--offline]";

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Workload {
    Browse,
    Speaker,
    Compare,
    Contour,
    Statistics,
}

impl Workload {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "browse" => Ok(Self::Browse),
            "speaker" => Ok(Self::Speaker),
            "compare" => Ok(Self::Compare),
            "contour" => Ok(Self::Contour),
            "statistics" => Ok(Self::Statistics),
            _ => Err(format!(
                "Unknown workload {name}. Usage: {USAGE}\n  {SPEAKER_USAGE}"
            )),
        }
    }

    fn selector(self) -> &'static str {
        match self {
            Self::Browse => "browse-speaker-0",
            Self::Speaker => "CEA2034 plot",
            Self::Compare => "compare-native-overlay",
            Self::Contour => "contour-map-field",
            Self::Statistics => "statistics-trend",
        }
    }

    fn interactive(self) -> bool {
        matches!(self, Self::Compare | Self::Contour | Self::Statistics)
    }
}

struct Anchor {
    workload: Workload,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Global for Anchor {}

pub(crate) fn anchor(workload: Workload, app: &App) -> Option<impl IntoElement> {
    let anchor = app.try_global::<Anchor>()?;
    if anchor.workload != workload {
        return None;
    }
    let location = anchor.bounds.clone();
    Some(
        canvas(
            move |bounds, _, _| location.set(Some(bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "screen", rename_all = "lowercase")]
pub(crate) enum Evidence {
    Browse {
        speakers: usize,
    },
    Speaker {
        speaker: String,
        version: String,
        curves: usize,
        source: &'static str,
        offline: bool,
    },
    Compare {
        frequency_hz: f64,
    },
    Contour {
        frequencies: usize,
        angles: usize,
        frequency_hz: f64,
        angle_deg: f64,
    },
    Statistics {
        samples: usize,
        series: usize,
        trend: bool,
    },
}

#[derive(Serialize)]
struct Timing {
    input_ms: f64,
    scene_ms: f64,
    readback_ms: f64,
    total_ms: f64,
}

#[derive(Serialize)]
struct Interaction {
    timing: Timing,
    evidence: Evidence,
}

#[derive(Serialize)]
struct Report {
    workload: Workload,
    viewport: Viewport,
    cached_catalog_bytes: Option<usize>,
    startup_to_readback_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    plot_request_to_readback_ms: Option<f64>,
    first: Interaction,
    interactions: Vec<Interaction>,
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let [workload, directory, rest @ ..] = args else {
        return Err(format!("Usage: {USAGE}\n  {SPEAKER_USAGE}"));
    };
    let workload = Workload::parse(workload)?;
    let directory = Path::new(directory);
    let (iterations, metadata, speaker) = match (workload, rest) {
        (Workload::Speaker, [speaker, version]) => (0, None, Some((speaker, version, true))),
        (Workload::Speaker, [speaker, version, flag]) if flag == "--offline" => {
            (0, None, Some((speaker, version, false)))
        }
        (Workload::Speaker, _) => return Err(format!("Usage: {SPEAKER_USAGE}")),
        (_, []) => (30, None, None),
        (_, [count]) => (parse_iterations(count)?, None, None),
        (_, [count, metadata]) => (parse_iterations(count)?, Some(Path::new(metadata)), None),
        _ => return Err(format!("Usage: {USAGE}")),
    };
    if metadata.is_some() && !matches!(workload, Workload::Browse | Workload::Statistics) {
        return Err("Only Browse and Statistics accept a catalog path.".into());
    }
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("create output directory: {error}"))?;
    let local = if matches!(workload, Workload::Browse) {
        let metadata = metadata.ok_or("Browse needs the path to a published metadata.json.")?;
        let cache =
            tempfile::tempdir().map_err(|error| format!("create catalog cache: {error}"))?;
        let path = cache.path().join(CatalogFile::Speakers.cache_name());
        let bytes = std::fs::read(metadata).map_err(|error| format!("read metadata: {error}"))?;
        replace_file(&path, &bytes).map_err(|error| format!("seed catalog cache: {error}"))?;
        Some((cache, bytes.len()))
    } else {
        None
    };
    let cached_catalog_bytes = local.as_ref().map(|(_, bytes)| *bytes);
    let start = Instant::now();
    let mut context = make_context()?;
    context.update(|app| {
        app.set_global(Anchor {
            workload,
            bounds: Rc::new(Cell::new(None)),
        })
    });
    let (handle, plot_request) = if let Some((cache, _)) = &local {
        let state = LocalState::open(Some(cache.path()));
        let handle = context
            .open_window(
                size(px(VIEWPORT.width as f32), px(VIEWPORT.height as f32)),
                move |_, app| app.new(|cx| SpinoramaApp::benchmark_browse(state, cx)),
            )
            .map_err(|error| format!("open Browse: {error}"))?;
        (handle, None)
    } else {
        let handle = open_app_window(&mut context, VIEWPORT.width as f32, VIEWPORT.height as f32)?;
        if let Some((speaker, version, online)) = speaker {
            let started = handle
                .update(&mut context, |app, _, cx| {
                    app.benchmark_request_speaker(speaker, version, online, cx)
                })
                .map_err(|error| format!("open speaker: {error}"))??;
            wait_for_speaker(&mut context, handle, started)?;
            (handle, Some(started))
        } else {
            handle
                .update(&mut context, |app, _, cx| {
                    let result = install_fixture(app, workload, metadata, cx);
                    cx.notify();
                    result
                })
                .map_err(|error| format!("prepare fixture: {error}"))??;
            (handle, None)
        }
    };
    context.run_until_parked();
    let (first_timing, first) = frame(&mut context, handle.into(), None)?;
    let plot_request_to_readback_ms = plot_request.map(milliseconds);
    let startup_to_readback_ms = milliseconds(start);
    let evidence = verify_evidence(&mut context, handle, workload)?;
    verify_bounds(&mut context, handle, workload)?;
    let first_frame = Interaction {
        timing: first_timing,
        evidence,
    };
    save(&first, &directory.join("first.png"))?;
    let mut previous = first;
    let mut interactions: Vec<Interaction> = Vec::new();
    if workload.interactive() {
        for index in 0..iterations {
            let bounds = verify_bounds(&mut context, handle, workload)?;
            let at = if matches!(workload, Workload::Statistics) {
                bounds.center()
            } else {
                // Alternate inside the plot so every event moves the readout.
                let fraction = if index % 2 == 0 { 0.38 } else { 0.72 };
                point(
                    bounds.left() + bounds.size.width * fraction,
                    bounds.center().y,
                )
            };
            let (timing, current) = frame(&mut context, handle.into(), Some(at))?;
            let evidence = verify_evidence(&mut context, handle, workload)?;
            let before = interactions
                .last()
                .map_or(&first_frame.evidence, |last| &last.evidence);
            if &evidence == before || current.as_raw() == previous.as_raw() {
                return Err(format!(
                    "Interaction {} did not change the chart and readout.",
                    index + 1
                ));
            }
            interactions.push(Interaction { timing, evidence });
            previous = current;
        }
        save(&previous, &directory.join("last.png"))?;
    }
    let report = Report {
        workload,
        viewport: VIEWPORT,
        cached_catalog_bytes,
        startup_to_readback_ms,
        plot_request_to_readback_ms,
        first: first_frame,
        interactions,
    };
    let report_path = directory.join("report.json");
    let json =
        serde_json::to_vec_pretty(&report).map_err(|error| format!("encode report: {error}"))?;
    replace_file(&report_path, &json).map_err(|error| format!("write report: {error}"))?;
    println!("Wrote {}", report_path.display());
    Ok(())
}

fn wait_for_speaker(
    context: &mut HeadlessAppContext,
    handle: WindowHandle<SpinoramaApp>,
    started: Instant,
) -> Result<(), String> {
    while started.elapsed() < Duration::from_secs(30) {
        context.run_until_parked();
        let ready = handle
            .update(context, |app, _, _| app.benchmark_speaker_ready())
            .map_err(|error| format!("wait for CEA2034 plot: {error}"))??;
        if ready {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Err("Timed out waiting for the CEA2034 plot.".into())
}

fn parse_iterations(value: &str) -> Result<usize, String> {
    value
        .parse::<std::num::NonZeroUsize>()
        .map(std::num::NonZeroUsize::get)
        .map_err(|_| "The interaction count must be a positive integer.".into())
}

fn install_fixture(
    app: &mut SpinoramaApp,
    workload: Workload,
    metadata: Option<&Path>,
    cx: &mut gpui::Context<SpinoramaApp>,
) -> Result<(), String> {
    let screen = match workload {
        Workload::Browse | Workload::Speaker => {
            return Err("This workload requires its own data loading path.".into());
        }
        Workload::Compare => Screen::Compare,
        Workload::Contour => Screen::Contour,
        Workload::Statistics => {
            let catalog = metadata
                .map(|path| {
                    let file = std::fs::File::open(path)
                        .map_err(|error| format!("open metadata: {error}"))?;
                    serde_json::from_reader(std::io::BufReader::new(file))
                        .map_err(|error| format!("parse metadata: {error}"))
                })
                .transpose()?;
            return app.benchmark_statistics(catalog);
        }
    };
    app.install_capture(
        &NativeCapture {
            id: "benchmark".into(),
            screen,
            viewport: VIEWPORT,
            appearance: Appearance::Light,
            text_size: PlotTextSize::Standard,
        },
        None,
        cx,
    )
}

fn frame(
    context: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    click: Option<Point<Pixels>>,
) -> Result<(Timing, RgbaImage), String> {
    let started = Instant::now();
    let (input_ms, scene_ms) = context
        .update_window(handle, |_, window, app| {
            let input_ms = if let Some(position) = click {
                let input = Instant::now();
                window.dispatch_event(
                    MouseDownEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    app,
                );
                window.dispatch_event(
                    MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .to_platform_input(),
                    app,
                );
                milliseconds(input)
            } else {
                window.refresh();
                0.0
            };
            let scene = Instant::now();
            window.draw(app).clear(app);
            (input_ms, milliseconds(scene))
        })
        .map_err(|error| format!("draw UI: {error}"))?;
    let readback = Instant::now();
    let image = context
        .capture_screenshot(handle)
        .map_err(|error| format!("capture UI: {error}"))?;
    let timing = Timing {
        input_ms,
        scene_ms,
        readback_ms: milliseconds(readback),
        total_ms: milliseconds(started),
    };
    let expected = (
        VIEWPORT.width * NATIVE_CAPTURE_SCALE,
        VIEWPORT.height * NATIVE_CAPTURE_SCALE,
    );
    if image.dimensions() != expected {
        return Err(format!(
            "Expected {expected:?}, captured {:?}.",
            image.dimensions()
        ));
    }
    Ok((timing, image))
}

fn verify_bounds(
    context: &mut HeadlessAppContext,
    handle: WindowHandle<SpinoramaApp>,
    workload: Workload,
) -> Result<Bounds<Pixels>, String> {
    let selector = workload.selector();
    let bounds = if matches!(workload, Workload::Browse | Workload::Statistics) {
        context.update(|app| app.global::<Anchor>().bounds.get())
    } else {
        handle
            .update(context, |app, _, _| app.benchmark_plot_bounds(workload))
            .map_err(|error| format!("read {selector}: {error}"))?
    };
    bounds
        .filter(|bounds| {
            let center = bounds.center();
            bounds.size.width > px(1.0)
                && bounds.size.height > px(1.0)
                && center.x >= px(0.0)
                && center.x <= px(VIEWPORT.width as f32)
                && center.y >= px(0.0)
                && center.y <= px(VIEWPORT.height as f32)
        })
        .ok_or_else(|| format!("{selector} did not appear on screen."))
}

fn verify_evidence(
    context: &mut HeadlessAppContext,
    handle: WindowHandle<SpinoramaApp>,
    workload: Workload,
) -> Result<Evidence, String> {
    handle
        .update(context, |app, _, _| app.benchmark_evidence(workload))
        .map_err(|error| format!("check chart: {error}"))?
        .ok_or_else(|| format!("{} did not finish loading.", workload.selector()))
}

fn milliseconds(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn save(image: &RgbaImage, path: &Path) -> Result<(), String> {
    image
        .save(path)
        .map_err(|error| format!("save {}: {error}", path.display()))
}
