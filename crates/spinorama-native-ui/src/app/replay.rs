//! Drive native measurement journeys against the loopback HTTP fixture.
use super::{SpinoramaApp, navigation::Page};
use crate::{catalog::Catalog, headless, preferences::LocalState, types::PlotData};
use gpui::{
    AppContext as _, HeadlessAppContext, InputEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, PointerPhase, WindowHandle, px, size,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const GRAPH: &str = "Early Reflections";
const TRACE: &str = "Total Early Reflection";
const REFERENCE_DB: f64 = -0.8029482507288606;

struct Journey {
    context: HeadlessAppContext,
    window: WindowHandle<SpinoramaApp>,
}

impl Journey {
    fn draw(&mut self) -> Result<(), String> {
        self.context.run_until_parked();
        self.context
            .update_window(self.window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .map_err(|e| e.to_string())
    }

    fn wait(&mut self, label: &str, ready: impl Fn(&SpinoramaApp) -> bool) -> Result<(), String> {
        self.wait_for(label, Duration::from_secs(8), ready)
    }

    fn wait_for(
        &mut self,
        label: &str,
        timeout: Duration,
        ready: impl Fn(&SpinoramaApp) -> bool,
    ) -> Result<(), String> {
        let start = Instant::now();
        loop {
            self.draw()?;
            if self
                .window
                .update(&mut self.context, |app, _, _| ready(app))
                .map_err(|e| e.to_string())?
            {
                return Ok(());
            }
            if start.elapsed() >= timeout {
                return Err(format!("Timed out waiting for {label}"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn bounds(&mut self, id: &str) -> Result<gpui::Bounds<gpui::Pixels>, String> {
        let start = Instant::now();
        loop {
            self.draw()?;
            if let Some(bounds) = self
                .context
                .debug_bounds(self.window.into(), id)
                .map_err(|e| e.to_string())?
            {
                return Ok(bounds);
            }
            if start.elapsed() > Duration::from_secs(8) {
                return Err(format!("Missing control {id}"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn click(&mut self, id: &str) -> Result<(), String> {
        let bounds = self.bounds(id)?;
        self.context
            .update_window(self.window.into(), |_, window, cx| {
                let position = bounds.center();
                if !gpui::Bounds::new(gpui::Point::default(), window.viewport_size())
                    .contains(&position)
                {
                    return Err(format!("{id} is outside the viewport at {position:?}"));
                }
                window.dispatch_event(
                    MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.dispatch_event(
                    MouseUpEvent {
                        position,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .to_platform_input(),
                    cx,
                );
                Ok(())
            })
            .map_err(|e| e.to_string())?
    }

    fn pointer(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        phase: PointerPhase,
    ) -> Result<(), String> {
        self.context
            .update_window(self.window.into(), |_, window, cx| {
                let modifiers = Modifiers::default();
                let button = MouseButton::Left;
                let event = if window.viewport_size().width < px(500.) {
                    gpui::PointerEvent {
                        phase,
                        device: gpui::PointerDevice::Touch,
                        pointer_id: 1,
                        timestamp_ns: 0,
                        position,
                        pressure: None,
                        buttons: vec![],
                        modifiers,
                    }
                    .to_platform_input()
                } else {
                    match phase {
                        PointerPhase::Down => MouseDownEvent {
                            position,
                            button,
                            modifiers,
                            click_count: 1,
                            first_mouse: false,
                        }
                        .to_platform_input(),
                        PointerPhase::Move => gpui::MouseMoveEvent {
                            position,
                            pressed_button: Some(button),
                            modifiers,
                        }
                        .to_platform_input(),
                        PointerPhase::Up => MouseUpEvent {
                            position,
                            button,
                            modifiers,
                            click_count: 1,
                        }
                        .to_platform_input(),
                        PointerPhase::Cancel => return,
                    }
                };
                window.dispatch_event(event, cx);
            })
            .map_err(|err| err.to_string())?;
        self.draw()
    }

    fn drag_by(&mut self, from: gpui::Point<gpui::Pixels>, x: f32, y: f32) -> Result<(), String> {
        let to = from + gpui::point(px(x), px(y));
        self.pointer(from, PointerPhase::Down)?;
        self.pointer(to, PointerPhase::Move)?;
        self.pointer(to, PointerPhase::Up)
    }

    fn room_marker(&mut self, color: [u8; 3]) -> Result<gpui::Point<gpui::Pixels>, String> {
        let bounds = self.bounds("bass-room-view")?;
        let image = headless::draw_capture(&mut self.context, self.window.into())?;
        let scale = self
            .context
            .update_window(self.window.into(), |_, window, _| window.scale_factor())
            .map_err(|e| e.to_string())?;
        let pixel = |p| (f32::from(p) * scale).max(0.) as u32;
        // Pick the widest scanline of the filled marker, above its thin floor projection.
        let (mut width, mut center) = (0, None);
        for y in pixel(bounds.top())..pixel(bounds.bottom()).min(image.height()) {
            let mut run = 0;
            for x in pixel(bounds.left())..pixel(bounds.right()).min(image.width()) {
                let rgb = image.get_pixel(x, y).0;
                if rgb[..3] == color {
                    run += 1;
                    if run > width {
                        width = run;
                        center = Some(gpui::point(
                            px((x as f32 - run as f32 / 2.) / scale),
                            px(y as f32 / scale),
                        ));
                    }
                } else {
                    run = 0;
                }
            }
        }
        center.ok_or_else(|| format!("Room marker {color:?} is missing from the map"))
    }

    fn scroll_down(&mut self) -> Result<(), String> {
        self.context
            .update_window(self.window.into(), |_, window, cx| {
                let viewport = window.viewport_size();
                window.dispatch_event(
                    gpui::ScrollWheelEvent {
                        position: gpui::point(viewport.width * 0.5, viewport.height * 0.65),
                        delta: gpui::ScrollDelta::Pixels(gpui::point(
                            px(0.),
                            -viewport.height * 0.55,
                        )),
                        modifiers: Modifiers::default(),
                        touch_phase: gpui::TouchPhase::Moved,
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .map_err(|e| e.to_string())?;
        self.draw()
    }

    fn reveal_below(&mut self, id: &str) -> Result<(), String> {
        for _ in 0..8 {
            let bounds = self.bounds(id)?;
            let height = self
                .context
                .update_window(self.window.into(), |_, window, _| {
                    window.viewport_size().height
                })
                .map_err(|err| err.to_string())?;
            if bounds.bottom() <= height {
                return Ok(());
            }
            self.scroll_down()?;
        }
        Err(format!("Could not scroll to {id}"))
    }

    fn replace_field(&mut self, id: &str, value: &str) -> Result<(), String> {
        self.click(id)?;
        self.context
            .update_window(self.window.into(), |_, window, cx| {
                for key in ["cmd-a", value] {
                    window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                }
            })
            .map_err(|err| err.to_string())?;
        self.draw()
    }

    fn key(&mut self, key: &str) -> Result<(), String> {
        self.draw()?;
        let keystroke = gpui::Keystroke::parse(key).map_err(|e| e.to_string())?;
        self.context
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_event(
                    gpui::KeyDownEvent {
                        keystroke,
                        is_held: false,
                        prefer_character_input: false,
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .map_err(|e| e.to_string())
    }

    fn next_option(&mut self, selector: &str) -> Result<(), String> {
        self.click(selector)?;
        self.key("down")?;
        self.key("enter")
    }

    fn save(&mut self, path: &Path, screen: &str) -> Result<(), String> {
        self.draw()?;
        headless::draw_capture(&mut self.context, self.window.into())?
            .save(path.join(format!("{screen}.png")))
            .map_err(|e| e.to_string())
    }
}

fn sample(plot: Option<&PlotData>) -> Option<f64> {
    let trace = plot?.traces.iter().find(|trace| trace.name == TRACE)?;
    trace
        .x
        .iter()
        .copied()
        .zip(trace.y.iter().copied())
        .find(|(x, _)| *x == 1000.)
        .map(|(_, y)| y)
}

pub(crate) fn run(directory: &Path, scenario: &str, viewport: &str) -> Result<(), String> {
    let (width, height) = match viewport {
        "desktop" => (1440., 720.),
        "phone" => (390., 844.),
        _ => return Err(format!("Unknown replay viewport {viewport}")),
    };
    let public = match scenario {
        "public" | "stale" | "scroll" | "studio" | "autoeq" | "catalog" => true,
        "private" | "keyed" => false,
        _ => return Err(format!("Unknown replay scenario {scenario}")),
    };
    let base = crate::api::dev_site().ok_or("Replay requires a configured loopback HTTP server")?;
    if reqwest::Url::parse(base)
        .map_err(|e| e.to_string())?
        .host_str()
        != Some("127.0.0.1")
    {
        return Err("Replay requires a loopback HTTP server".into());
    }
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let cache = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut local = LocalState::open(Some(cache.path()));
    if std::env::var("SPINORAMA_REPLAY_STYLE").as_deref() == Ok("dark-large") {
        local.update(|settings| {
            settings.appearance = Some(crate::preferences::Appearance::Dark);
            settings.graph_options = Some(crate::types::GraphDisplayOptions {
                text_size: crate::types::PlotTextSize::Large,
                ..Default::default()
            });
            Ok(())
        })?;
    }
    let mut record = serde_json::json!({"Cambridge Audio LR S": {
        "brand":"Cambridge Audio","model":"LR S","default_measurement":"eac",
        "measurements":{"vendor":{"origin":"Vendor","quality":"high"}, "eac":{"origin":"ErinsAudioCorner","quality":"high","public_api":public,
        "pref_rating":{"pref_score":5.1},"plot_images":{"reference":[GRAPH],"eq":[GRAPH]}}}
    }});
    if scenario == "public" {
        let measurements = &mut record["Cambridge Audio LR S"]["measurements"];
        for (version, f3) in [
            ("vendor-v1-20220217", 34),
            ("vendor-v2-20230503-long-port", 36),
        ] {
            measurements[version] = serde_json::json!({"origin":"Vendors-Cambridge Audio",
                "quality":"high","estimates":{"ref_3dB":f3,"ref_band":1.6}});
        }
    }
    if scenario == "autoeq" && viewport == "desktop" {
        record["Cambridge Audio LR S"]["measurements"]["eac"]["plot_images"]["eq"] =
            serde_json::json!([]);
    }
    if scenario == "scroll" {
        let template = record["Cambridge Audio LR S"].clone();
        for i in 1..60 {
            let name = format!("Monitor {i:02}");
            record[&name] = template.clone();
            record[&name]["model"] = name.as_str().into();
        }
    } else if scenario == "stale" {
        record["Fixture Monitor"] = record["Cambridge Audio LR S"].clone();
        record["Fixture Monitor"]["model"] = "Fixture Monitor".into();
        for name in ["Cambridge Audio LR S", "Fixture Monitor"] {
            let versions = &mut record[name]["measurements"];
            versions["vendor"]["plot_images"] = serde_json::json!({"reference":[GRAPH],"eq":[]});
            versions["vendor2"] = versions["vendor"].clone();
        }
    }
    let catalog = Catalog::parse(&serde_json::to_vec(&record).map_err(|e| e.to_string())?)?;
    let mut context = headless::make_context()?;
    let window = context
        .open_window(size(px(width), px(height)), |_, cx| {
            cx.new(|cx| {
                let mut app = SpinoramaApp::with_local_state(local, cx);
                if scenario != "catalog" {
                    app.catalog = Some(catalog);
                    app.catalog_load = crate::types::LoadState::Loaded;
                }
                app.online_requests = true;
                app.page = Page::Browse;
                if scenario == "catalog" {
                    app.load_catalog(cx);
                }
                app
            })
        })
        .map_err(|e| e.to_string())?;
    let mut ui = Journey { context, window };
    if scenario == "catalog" {
        ui.wait("speaker from configured API", |app| {
            app.catalog
                .as_ref()
                .is_some_and(|catalog| catalog.default_measurement("Fixture New Monitor").is_some())
        })?;
        ui.click("open-settings")?;
        ui.click("settings-about")?;
        ui.click("catalog-source")?;
        ui.bounds("catalog-source-details")?;
        ui.wait("source count and last successful refresh", |app| {
            app.catalog_source_count == Some(1) && app.catalog_checked_at.is_some()
        })?;
        ui.click("sidebar-browse")?;
        ui.click("browse-speaker-0")?;
        return ui.wait("opened local speaker", |app| {
            app.selected_speaker.as_deref() == Some("Fixture New Monitor")
        });
    }
    let index = crate::types::GRAPH_CATALOG
        .iter()
        .position(|g| g.measurement == GRAPH)
        .unwrap();
    if scenario == "scroll" {
        return scroll_catalog(&mut ui, directory);
    }
    if scenario == "stale" {
        return switch_measurements(&mut ui, directory, index);
    }
    if scenario == "autoeq" {
        ui.wait("ready catalogue photo", |app| {
            matches!(
                app.browse.pictures.loaded.get("Cambridge Audio LR S"),
                Some(super::navigation::ProductPicture::Ready { .. })
            )
        })?;
        ui.save(directory, "catalogue-photo")?;
    }
    ui.click("browse-speaker-0")?;
    if scenario == "autoeq" {
        ui.click("product-eq")?;
        if viewport == "phone" {
            ui.wait("published EQ variant", |app| {
                app.selected_version.as_deref() == Some("eac_eq")
            })?;
        }
        ui.click("generate-product-eq")?;
        ui.reveal_below("autoeq-filter-count")?;
        ui.replace_field("autoeq-filter-count", "5")?;
        ui.save(directory, "autoeq-setup")?;
        ui.reveal_below("confirm-generate-eq")?;
        ui.click("confirm-generate-eq")?;
        ui.wait_for("AutoEQ to finish", Duration::from_secs(60), |app| {
            app.page == Page::EqPreset || (!app.eq.generating && app.eq.generation_status.is_some())
        })?;
        ui.window
            .update(&mut ui.context, |app, _, _| {
                if app.page != Page::EqPreset
                    || !app.eq.generated.iter().any(|entry| {
                        entry.product == "Cambridge Audio LR S"
                            && entry.preset.peq.len() == 5
                            && entry.generation.as_ref().is_some_and(|result| {
                                result.source.contains("eac")
                                    && result.before.is_finite()
                                    && result.after.is_finite()
                                    && result.before != result.after
                            })
                            && entry
                                .preset
                                .peq
                                .iter()
                                .any(|f| f.gain.is_finite() && f.gain.abs() > 0.01)
                    })
                {
                    return Err(format!(
                        "Expected generated speaker preset, got {:?}",
                        app.eq.generation_status
                    ));
                }
                Ok(())
            })
            .map_err(|e| e.to_string())??;
        ui.bounds("eq-generation-score")?;
        return ui.save(directory, "autoeq-preset");
    }
    if scenario == "studio" {
        ui.click("product-eq")?;
        ui.click("create-speaker-eq")?;
        ui.bounds("edit-eq-curve-trigger")?;
        ui.replace_field("eq-field-Gain (dB)", "6")?;
        let bypass = ui.bounds("eq-hold-bypass")?.center();
        ui.pointer(bypass, PointerPhase::Down)?;
        ui.bounds("eq-bypassed")?;
        ui.pointer(bypass + gpui::point(px(0.), px(50.)), PointerPhase::Up)?;
        if ui
            .context
            .debug_bounds(ui.window.into(), "eq-bypassed")
            .map_err(|e| e.to_string())?
            .is_some()
        {
            return Err("Bypass remained active after release".into());
        }
        let band = ui.bounds("eq-handle-0")?.center();
        ui.drag_by(band, 22., -8.)?;
        let moved = ui.bounds("eq-handle-0")?.center();
        if moved.x < band.x + px(18.) {
            return Err(format!("EQ band did not move: {band:?} to {moved:?}"));
        }
        ui.save(directory, "speaker-eq")?;
        ui.click("eq-save-draft")?;
        ui.wait("saved dragged peaking filter", |app| {
            app.eq.generated.iter().any(|e| {
                e.preset
                    .peq
                    .first()
                    .is_some_and(|f| f.freq > 1000. && f.gain != 6.)
            })
        })?;
        ui.click("navigation-back")?;
        ui.wait("speaker gallery", |app| app.page == Page::GraphGallery)?;
        ui.window
            .update(&mut ui.context, |app, _, cx| app.open_room_fit(cx))
            .map_err(|e| e.to_string())?;
        ui.click("room-fit-next")?;
        ui.click("room-fit-next")?;
        ui.bounds("bass-room-view")?;
        ui.bounds("room-speaker-response")?;
        for color in [[0x93, 0x3a, 0xa1], [0x08, 0x75, 0x4f]] {
            let start = ui.room_marker(color)?;
            ui.drag_by(start, 22., -4.)?;
            let end = ui.room_marker(color)?;
            if end.x < start.x + px(16.) {
                return Err(format!("Room marker stayed at {start:?}: {end:?}"));
            }
        }
        ui.save(directory, "room")?;
        if viewport == "phone" {
            ui.click("bass-view-Response")?;
        }
        ui.bounds("bass-response-plot")?;
        if viewport == "desktop" && std::env::var_os("SPINORAMA_SONIUM_PYTHON").is_some() {
            ui.scroll_down()?;
            ui.click("run-sonium")?;
            ui.bounds("sonium-complete")?;
        }
        ui.save(directory, "seat-response")?;
        return Ok(());
    }
    if scenario == "private" {
        return ui.wait("anonymous private measurement unavailable", |app| {
            app.gallery.unavailable_preview(index)
        });
    }
    ui.wait("reference gallery curve at 1 kHz", |app| {
        sample(app.gallery.plotted_preview(index)) == Some(REFERENCE_DB)
    })?;
    ui.save(directory, "gallery")?;
    ui.click(&format!("gallery-graph-{index}"))?;
    ui.wait("full reference curve at 1 kHz", |app| {
        sample(app.generic_plot.as_ref()) == Some(REFERENCE_DB)
    })?;
    ui.save(directory, "full")?;
    if scenario == "keyed" {
        return Ok(());
    }
    ui.click("product-eq")?;
    ui.wait("corrected gallery curve at 1 kHz", |app| {
        sample(app.gallery.plotted_preview(index)) == Some(REFERENCE_DB + 3.)
    })?;
    ui.click("product-graph-eq")?;
    let left = "graph-eq-Early Reflections-Original";
    let right = "graph-eq-Early Reflections-With EQ";
    let original = ui.bounds(left)?;
    let corrected = ui.bounds(right)?;
    if original.size != corrected.size
        || (viewport == "desktop"
            && (original.top() != corrected.top() || original.right() > corrected.left()))
        || (viewport == "phone" && original.bottom() > corrected.top())
    {
        return Err(format!(
            "Incorrect paired layout on {viewport}: {original:?}, {corrected:?}"
        ));
    }
    ui.save(directory, "paired")?;
    for (control, level) in [(left, REFERENCE_DB), (right, REFERENCE_DB + 3.)] {
        ui.click(control)?;
        ui.wait(control, |app| {
            sample(app.expanded_eq_graph.as_ref().map(|g| &g.plot)) == Some(level)
        })?;
        ui.click("expanded-eq-done")?;
    }
    ui.click("open-root-menu")?;
    ui.click("open-explore")?;
    ui.click("explore-ranking")?;
    ui.wait("ranking", |app| app.page == Page::Ranking)?;
    if viewport == "desktop" {
        for version in 0..4 {
            let review = ui.bounds(&format!("ranking-review-0-{version}"))?;
            let bass = ui.bounds(&format!("ranking-metric-0-{version}-0"))?;
            let last = ui.bounds(&format!("ranking-metric-0-{version}-5"))?;
            if review.right() > bass.left()
                || last.right() > px(width)
                || review.top() != bass.top()
                || review.bottom() != last.bottom()
            {
                return Err(format!(
                    "Misaligned ranking measurement {version}: {review:?}, {bass:?}, {last:?}"
                ));
            }
        }
    }
    ui.save(directory, "ranking")?;
    ui.click("ranking-filters")?;
    ui.click("browse-show-results")?;
    ui.click("ranking-versions-0")?;
    ui.click("ranking-open-measurement-0")?;
    ui.wait("ranked speaker", |app| {
        app.page == Page::GraphGallery
            && app.selected_speaker.as_deref() == Some("Cambridge Audio LR S")
            && app.selected_version.as_deref() == Some("eac")
    })?;
    ui.click("open-root-menu")?;
    ui.click("navigation-back")?;
    ui.bounds("ranking-open-measurement-0")?;
    ui.click("navigation-back")?;
    ui.bounds("ranking-versions-0")?;
    Ok(())
}

fn scroll_catalog(ui: &mut Journey, directory: &Path) -> Result<(), String> {
    use super::navigation::ProductPicture;
    let first = "Monitor 59";
    let thumbnail = |app: &SpinoramaApp| match app.browse.pictures.loaded.get(first) {
        Some(ProductPicture::Ready { image, .. }) => Some(image.clone()),
        _ => None,
    };
    ui.wait("decoded catalogue photograph", |app| {
        thumbnail(app).is_some()
    })?;
    let original = ui
        .window
        .update(&mut ui.context, |app, _, _| thumbnail(app))
        .map_err(|e| e.to_string())?
        .unwrap();
    let position = ui.bounds("browse-speaker-0")?.center();
    let mut times = Vec::new();
    for direction in [-1., 1.] {
        for _ in 0..16 {
            let start = Instant::now();
            ui.context
                .update_window(ui.window.into(), |_, window, cx| {
                    window.dispatch_event(
                        gpui::ScrollWheelEvent {
                            position,
                            modifiers: Modifiers::default(),
                            touch_phase: gpui::TouchPhase::Moved,
                            delta: gpui::ScrollDelta::Pixels(gpui::point(
                                px(0.),
                                px(direction * 180.),
                            )),
                        }
                        .to_platform_input(),
                        cx,
                    );
                })
                .map_err(|e| e.to_string())?;
            ui.draw()?;
            times.push(start.elapsed().as_secs_f64() * 1000.);
        }
        if direction < 0.
            && ui
                .context
                .debug_bounds(ui.window.into(), "browse-speaker-0")
                .map_err(|e| e.to_string())?
                .is_some()
        {
            return Err("Scroll did not move the first catalogue card out of view".into());
        }
    }
    ui.bounds("browse-speaker-0")?;
    ui.wait("same decoded photograph on return", |app| {
        thumbnail(app).is_some_and(|image| std::sync::Arc::ptr_eq(&image, &original))
    })?;
    std::fs::write(
        directory.join("scroll-frame-ms.json"),
        serde_json::to_vec(&times).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn switch_measurements(ui: &mut Journey, directory: &Path, index: usize) -> Result<(), String> {
    let gate = |name: &str| directory.join(name);
    ui.click("browse-speaker-1")?;
    ui.wait("old speaker request to reach server", |_| {
        gate("speaker-held").exists()
    })?;
    ui.next_option("product-origin-trigger")?;
    ui.wait("vendor curve", |app| {
        sample(app.gallery.plotted_preview(index)) == Some(6.)
    })?;
    ui.next_option("product-measurement-trigger")?;
    ui.wait("second vendor measurement", |app| {
        sample(app.gallery.plotted_preview(index)) == Some(7.)
    })?;
    ui.click("product-model")?;
    ui.click("product-model-option-1")?;
    ui.wait("new model", |app| {
        app.selected_speaker.as_deref() == Some("Fixture Monitor")
            && sample(app.gallery.plotted_preview(index)) == Some(10.)
    })?;
    std::fs::write(gate("speaker-release"), []).map_err(|e| e.to_string())?;
    ui.wait("old response sent", |_| gate("speaker-done").exists())?;
    ui.wait("original request retired", |app| {
        app.gallery.pending_previews() == 0
    })?;
    if ui
        .window
        .update(&mut ui.context, |app, _, _| {
            sample(app.gallery.plotted_preview(index))
        })
        .map_err(|e| e.to_string())?
        != Some(10.)
    {
        return Err("Old response replaced the current speaker curve".into());
    }
    std::fs::write(gate("compare-start"), []).map_err(|e| e.to_string())?;
    ui.window.update(&mut ui.context, |app, _, cx| app.open_website_link(
        "https://www.spinorama.org/compare.html?speaker0=Cambridge%20Audio%20LR%20S&version0=eac&speaker1=Fixture%20Monitor&version1=eac&measurement=Early%20Reflections", cx
    )).map_err(|e| e.to_string())?;
    ui.wait("old comparison to reach server", |_| {
        gate("compare-held").exists()
    })?;
    ui.next_option("compare-origin-0-trigger")?;
    ui.next_option("compare-origin-1-trigger")?;
    ui.next_option("compare-version-1-trigger")?;
    let selected = |app: &SpinoramaApp| {
        app.compare.request().is_some_and(|r| {
            r.measurements[0].version == "vendor" && r.measurements[1].version == "vendor2"
        }) && app
            .compare
            .curves_for_replay()
            .is_some_and(|[a, b]| sample(Some(a)) == Some(6.) && sample(Some(b)) == Some(17.))
    };
    ui.wait("independent comparison curves", selected)?;
    std::fs::write(gate("compare-release"), []).map_err(|e| e.to_string())?;
    ui.wait("old comparison sent", |_| gate("compare-done").exists())?;
    ui.draw()?;
    if !ui
        .window
        .update(&mut ui.context, |app, _, _| selected(app))
        .map_err(|e| e.to_string())?
    {
        return Err("Old response replaced the current comparison".into());
    }
    Ok(())
}
