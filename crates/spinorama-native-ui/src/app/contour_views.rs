// Rust guideline compliant 2026-10-09

mod cut;
pub(super) mod globe;
mod values;

use super::{CONTOUR_SPL_RANGE, SpinoramaApp, axis_bracket, navigation::Page};
use crate::api::ContourPlotData;
use crate::types::trace::PUBLISHED_FREQUENCY_WINDOW;
use crate::types::{Colormap, GRAPH_CATALOG, GraphDef, GraphRenderer, LoadState};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Div, KeyDownEvent, MouseButton, PathBuilder, Pixels, Point, PointerEvent,
    RenderImage, Role, ScrollDelta, Stateful, canvas, div, point, px,
};
use gpui_design::DesignExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, theme::ThemeExt};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};
use values::{ContourValues, ContourValuesAxis};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) enum ContourView {
    Map,
    Polar,
    Surface,
    Globe,
    Radiation,
}

impl ContourView {
    fn for_graph(graph: &GraphDef) -> Option<Self> {
        match graph.renderer {
            GraphRenderer::Contour => Some(Self::Map),
            GraphRenderer::Surface3d => Some(Self::Surface),
            GraphRenderer::Sphere => Some(Self::Globe),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(super) struct ContourPoint {
    frequency: f64,
    angle: f64,
}

#[derive(Clone, Copy)]
pub(super) struct ContourAxes {
    frequency: (f64, f64),
    pub(super) log_frequency: (f64, f64),
    pub(super) angle: (f64, f64),
}

impl ContourAxes {
    pub(super) fn from_grid(grid: &ContourPlotData) -> Option<Self> {
        let ends = |axis: &[f64]| Some((*axis.first()?, *axis.last()?));
        let (f1, f2) = ends(&grid.freq)?;
        let (a1, a2) = ends(&grid.angles)?;
        let low = f1.min(f2).max(PUBLISHED_FREQUENCY_WINDOW.0);
        let high = f1.max(f2).min(PUBLISHED_FREQUENCY_WINDOW.1);
        (low < high && a1 != a2).then_some(Self {
            frequency: (low, high),
            log_frequency: (low.ln(), high.ln()),
            angle: (a1.min(a2), a1.max(a2)),
        })
    }

    fn clamp(self, point: ContourPoint) -> ContourPoint {
        ContourPoint {
            frequency: point.frequency.clamp(self.frequency.0, self.frequency.1),
            angle: point.angle.clamp(self.angle.0, self.angle.1),
        }
    }

    fn position(self, point: ContourPoint) -> (f32, f32) {
        let (low, high) = self.log_frequency;
        let (bottom, top) = self.angle;
        (
            ((point.frequency.ln() - low) / (high - low)) as f32,
            ((top - point.angle) / (top - bottom)) as f32,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Projection {
    Map,
    Polar,
    Globe,
}

#[derive(Clone, Copy)]
struct Field {
    bounds: Bounds<Pixels>,
    axes: ContourAxes,
    projection: Projection,
}

impl Field {
    fn pick(self, at: Point<Pixels>, current: ContourPoint) -> ContourPoint {
        let x = f64::from((at.x - self.bounds.origin.x) / self.bounds.size.width);
        let y = f64::from((at.y - self.bounds.origin.y) / self.bounds.size.height);
        let next = match self.projection {
            Projection::Map => {
                let (low, high) = self.axes.log_frequency;
                let (bottom, top) = self.axes.angle;
                ContourPoint {
                    frequency: (low + (high - low) * x.clamp(0.0, 1.0)).exp(),
                    angle: top - (top - bottom) * y.clamp(0.0, 1.0),
                }
            }
            Projection::Polar => {
                let dx = x - 0.5;
                let dy = y - 0.5;
                if dx == 0.0 && dy == 0.0 {
                    return current;
                }
                let angle = dx.atan2(-dy).to_degrees();
                // Preserve the angle convention of grids that use 0°–360°.
                let angle = if self.axes.angle.0 >= 0.0 && self.axes.angle.1 > 180.0 {
                    angle.rem_euclid(360.0)
                } else {
                    angle
                };
                ContourPoint { angle, ..current }
            }
            Projection::Globe => return globe::pick(self.axes, x, y, current.angle),
        };
        self.axes.clamp(next)
    }
}

#[derive(Clone, Copy)]
struct ContourTouch {
    pointer_id: u64,
    start: Point<Pixels>,
    captured: bool,
}

#[derive(Default)]
pub(super) struct ContourInspection {
    view: Option<ContourView>,
    point: Option<ContourPoint>,
    field: Rc<Cell<Option<Field>>>,
    touch: Option<ContourTouch>,
    raster: RefCell<Option<ContourRaster>>,
    values: Option<ContourValues>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(super) struct ContourSession {
    view: Option<ContourView>,
    point: Option<ContourPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    values_axis: Option<ContourValuesAxis>,
}

impl ContourInspection {
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    pub(super) fn session(&self) -> Option<ContourSession> {
        let values_axis = self.values.as_ref().map(|values| values.axis);
        (self.view.is_some() || self.point.is_some() || values_axis.is_some()).then_some(
            ContourSession {
                view: self.view,
                point: self.point,
                values_axis,
            },
        )
    }

    pub(super) fn restore(&mut self, session: ContourSession) {
        self.view = session.view;
        self.point = session.point.filter(|point| {
            point.frequency.is_finite() && point.frequency > 0.0 && point.angle.is_finite()
        });
        self.values = session.values_axis.map(ContourValues::new);
    }
}

struct ContourRaster {
    revision: u64,
    projection: Projection,
    colors: ContourColors,
    image: Arc<RenderImage>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContourColors {
    pub(crate) palette: Colormap,
    pub(crate) bands: bool,
}

// The website's contour steps run from -30 to +3 dB in increments of 3 dB.
const CONTOUR_STEP_DB: f64 = 3.0;
pub(super) const CONTOUR_BAND_COUNT: u32 =
    ((CONTOUR_SPL_RANGE.1 - CONTOUR_SPL_RANGE.0) / CONTOUR_STEP_DB) as u32;

impl ContourColors {
    pub(super) fn color_fraction(self, value: f64) -> f64 {
        if !self.bands {
            return spl_fraction(value);
        }
        let (low, high) = CONTOUR_SPL_RANGE;
        let band = ((value.clamp(low, high) - low) / CONTOUR_STEP_DB).floor();
        Self::band_center(band.min(f64::from(CONTOUR_BAND_COUNT - 1)))
    }

    fn band_center(band: f64) -> f64 {
        (band + 0.5) / f64::from(CONTOUR_BAND_COUNT)
    }

    pub(super) fn colorbar_fractions(self) -> impl Iterator<Item = f64> {
        let steps = if self.bands { CONTOUR_BAND_COUNT } else { 64 };
        (0..steps).map(move |step| {
            if self.bands {
                Self::band_center(f64::from(step))
            } else {
                f64::from(step) / f64::from(steps - 1)
            }
        })
    }
}

impl ContourInspection {
    pub(super) fn clear_point(&mut self) {
        self.point = None;
        self.touch = None;
    }
}

#[derive(Clone, Copy)]
enum Step {
    Frequency(f64),
    Angle(f64),
}

pub(crate) fn preview_raster(
    grid: &ContourPlotData,
    colors: ContourColors,
    globe: bool,
) -> Option<image::RgbaImage> {
    let axes = ContourAxes::from_grid(grid)?;
    if globe {
        Some(globe::raster(grid, axes, colors))
    } else {
        map_raster(grid, axes, colors)
    }
}

fn map_raster(
    grid: &ContourPlotData,
    axes: ContourAxes,
    colors: ContourColors,
) -> Option<image::RgbaImage> {
    let width = grid.freq_count.clamp(512, 1600);
    let height = ((width as f32) / spinorama_dsp::plot_style::FREQ_PLOT_ASPECT)
        .round()
        .max(180.0) as usize;
    let centers = |start, end, count| {
        (0..count)
            .map(|i| super::interpolate_spl(start, end, (i as f64 + 0.5) / count as f64))
            .collect::<Vec<_>>()
    };
    let frequencies: Vec<_> = grid.freq.iter().map(|f| f.ln()).collect();
    let x = centers(axes.log_frequency.0, axes.log_frequency.1, width);
    let y = centers(axes.angle.1, axes.angle.0, height);
    let samples = super::sample_spl_field(&frequencies, &grid.angles, &grid.spl, &x, &y);
    let color_for = colors.palette.color_scale();
    let pixels = samples
        .into_iter()
        .flat_map(|value| {
            if value.is_finite() {
                let c = color_for(colors.color_fraction(value)).to_rgba();
                // GPUI textures consume BGRA bytes.
                [
                    (c.b * 255.0).round() as u8,
                    (c.g * 255.0).round() as u8,
                    (c.r * 255.0).round() as u8,
                    255,
                ]
            } else {
                [0; 4]
            }
        })
        .collect();
    image::RgbaImage::from_raw(width as u32, height as u32, pixels)
}

impl SpinoramaApp {
    fn cached_contour_texture(
        &self,
        projection: Projection,
        colors: ContourColors,
        draw: impl FnOnce(&ContourPlotData) -> Option<image::RgbaImage>,
    ) -> Option<Arc<RenderImage>> {
        let revision = self.contour_data_revision;
        let mut cache = self.contour_inspection.raster.borrow_mut();
        if let Some(raster) = cache.as_ref()
            && raster.revision == revision
            && raster.projection == projection
            && raster.colors == colors
        {
            return Some(raster.image.clone());
        }
        let rgba = draw(self.active_contour_data()?)?;
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
        *cache = Some(ContourRaster {
            revision,
            projection,
            colors,
            image: image.clone(),
        });
        Some(image)
    }

    pub(super) fn contour_texture(
        &self,
        axes: ContourAxes,
        colors: ContourColors,
    ) -> Option<Arc<RenderImage>> {
        self.cached_contour_texture(Projection::Map, colors, |grid| {
            map_raster(grid, axes, colors)
        })
    }

    pub(super) fn contour_view(&self) -> Option<ContourView> {
        if self.page != Page::Speaker
            || self.chart_only
            || !self.is_generic_section()
            || self.generic_load_state != LoadState::Loaded
            || self.pictures_only()
        {
            return None;
        }
        let initial = ContourView::for_graph(self.current_graph())?;
        let _ = self.contour_axes()?;
        let view = self.contour_inspection.view.unwrap_or(initial);
        let allowed = match initial {
            ContourView::Globe => matches!(view, ContourView::Globe | ContourView::Radiation),
            _ => matches!(
                view,
                ContourView::Map | ContourView::Polar | ContourView::Surface
            ),
        };
        Some(if allowed { view } else { initial })
    }

    pub(super) fn contour_axes(&self) -> Option<ContourAxes> {
        ContourAxes::from_grid(self.active_contour_data()?)
    }

    fn contour_point(&self, axes: ContourAxes) -> ContourPoint {
        let point = self.contour_inspection.point.unwrap_or(ContourPoint {
            frequency: 1000.0,
            angle: 0.0,
        });
        let clamped = axes.clamp(point);
        if self.current_graph().renderer == GraphRenderer::Sphere {
            // Unmeasured directions remain selectable and report no sample.
            ContourPoint {
                angle: point.angle,
                ..clamped
            }
        } else {
            clamped
        }
    }

    pub(super) fn globe_inspection_frequency(&self) -> Option<f64> {
        (self.contour_view() == Some(ContourView::Radiation))
            .then(|| {
                self.contour_axes()
                    .map(|axes| self.contour_point(axes).frequency)
            })
            .flatten()
    }

    pub(super) fn globe_frequency_range(&self) -> Option<(f64, f64)> {
        let axes = self.contour_axes()?;
        let data = self.directivity_data.as_ref()?;
        if data.horizontal.is_empty() || data.vertical.is_empty() {
            return None;
        }
        let (mut low, mut high) = data.horizontal.iter().chain(&data.vertical).try_fold(
            axes.frequency,
            |(low, high), curve| {
                let frequencies = curve.freq.as_slice()?;
                Some((
                    low.max(*frequencies.first()?),
                    high.min(*frequencies.last()?),
                ))
            },
        )?;
        // The API also marks extrapolated edges of a published curve as unmeasured.
        for &(start, end) in self.directivity_unmeasured.iter().flatten() {
            if start == PUBLISHED_FREQUENCY_WINDOW.0 {
                low = low.max(end);
            }
            if end == PUBLISHED_FREQUENCY_WINDOW.1 {
                high = high.min(start);
            }
        }
        (low <= high).then_some((low, high))
    }

    pub(super) fn step_globe_frequency(&mut self, up: bool) {
        let (Some(frequency), Some((low, high))) = (
            self.globe_inspection_frequency(),
            self.globe_frequency_range(),
        ) else {
            return;
        };
        if (up && frequency < high) || (!up && frequency > low) {
            let direction = if up { 1.0 } else { -1.0 };
            let next = if (low..=high).contains(&frequency) {
                step_directivity_frequency(frequency, direction).clamp(low, high)
            } else {
                frequency.clamp(low, high)
            };
            self.set_globe_inspection_frequency(next);
        }
    }

    pub(super) fn set_globe_inspection_frequency(&mut self, frequency: f64) -> bool {
        if self.contour_view() != Some(ContourView::Radiation) {
            return false;
        }
        let Some(axes) = self.contour_axes() else {
            return false;
        };
        let point = self.contour_point(axes);
        self.contour_inspection.point = Some(ContourPoint {
            frequency: axes.clamp(ContourPoint { frequency, ..point }).frequency,
            ..point
        });
        true
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn benchmark_contour_position(&self) -> Option<(f64, f64)> {
        self.contour_view()?;
        let point = self.contour_point(self.contour_axes()?);
        Some((point.frequency, point.angle))
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn benchmark_contour_bounds(&self) -> Option<Bounds<Pixels>> {
        Some(self.contour_inspection.field.get()?.bounds)
    }

    fn select_directivity_view(&mut self, view: ContourView, cx: &mut Context<Self>) {
        self.change_contour_view(view);
        if view == ContourView::Radiation {
            self.load_sphere_directivity(cx);
        }
        cx.notify();
    }

    pub(super) fn change_contour_view(&mut self, view: ContourView) {
        let measurement = self.current_graph().measurement;
        let canonical = if view == ContourView::Polar {
            ContourView::Map
        } else {
            view
        };
        if let Some(index) = GRAPH_CATALOG.iter().position(|graph| {
            graph.measurement == measurement && ContourView::for_graph(graph) == Some(canonical)
        }) {
            self.selected_graph_index = index;
        }
        self.contour_inspection.view = Some(view);
        self.close_contour_values();
        self.contour_inspection.field.set(None);
        self.contour_inspection.touch = None;
        self.orbit_touches = Default::default();
        self.camera_controls_open = false;
        self.options_menu_open = None;
        self.display_open = false;
        self.graph_dropdown_open = false;
    }

    pub(super) fn reuse_contour_graph(&mut self, next: &GraphDef) -> bool {
        let current = self.current_graph();
        let Some(view) = ContourView::for_graph(next) else {
            return false;
        };
        if !self.is_generic_section()
            || self.generic_load_state != LoadState::Loaded
            || self.generic_contour.is_none()
            || ContourView::for_graph(current).is_none()
            || current.measurement != next.measurement
        {
            return false;
        }
        self.change_contour_view(view);
        true
    }

    fn step_contour(&mut self, step: Step) {
        let Some(axes) = self.contour_axes() else {
            return;
        };
        let mut selected = self.contour_point(axes);
        match step {
            Step::Frequency(direction) => {
                selected.frequency = step_directivity_frequency(selected.frequency, direction)
            }
            Step::Angle(direction) => selected.angle += 5.0 * direction,
        }
        let next = if self.contour_view() == Some(ContourView::Globe) {
            let low_angle = if axes.angle.0 >= 0.0 && axes.angle.1 > 180.0 {
                0.0
            } else {
                -180.0
            };
            let high_angle = low_angle + 360.0;
            let angle = if (low_angle..=high_angle).contains(&selected.angle) {
                selected.angle
            } else {
                (selected.angle - low_angle).rem_euclid(360.0) + low_angle
            };
            ContourPoint {
                angle: if angle == -180.0 && axes.angle.0 > -180.0 && axes.angle.1 == 180.0 {
                    180.0
                } else {
                    angle
                },
                ..axes.clamp(selected)
            }
        } else {
            axes.clamp(selected)
        };
        self.contour_inspection.point = Some(next);
    }

    pub(super) fn contour_surface_marker(&self) -> Option<[f32; 3]> {
        if self.contour_view() != Some(ContourView::Surface) {
            return None;
        }
        let grid = self.active_contour_data()?;
        let axes = self.contour_axes()?;
        let point = self.contour_point(axes);
        sample(grid, point)?;
        surface_probe(grid, axes, point)
    }

    pub(super) fn render_surface_probe(&self, position: [f32; 3]) -> Stateful<Div> {
        let surface = self.surface_state.clone();
        div()
            .id("contour-surface-probe")
            .debug_selector(|| "contour-surface-probe".into())
            .absolute()
            .inset_0()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let width = f32::from(bounds.size.width);
                        let height = f32::from(bounds.size.height);
                        if width <= 0.0 || height <= 0.0 {
                            return;
                        }
                        let camera = surface.borrow().camera.clone().with_aspect(width / height);
                        let Some(screen) = camera.project_to_screen(position.into(), width, height)
                        else {
                            return;
                        };
                        let x = bounds.origin.x + px(screen.x);
                        let y = bounds.origin.y + px(screen.y);
                        for (radius, color) in [(px(7.0), gpui::black()), (px(5.0), gpui::white())]
                        {
                            let mut diamond = PathBuilder::fill();
                            diamond.move_to(point(x, y - radius));
                            diamond.line_to(point(x + radius, y));
                            diamond.line_to(point(x, y + radius));
                            diamond.line_to(point(x - radius, y));
                            diamond.close();
                            if let Ok(path) = diamond.build() {
                                window.paint_path(path, color);
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }

    fn pick_contour(&mut self, at: Point<Pixels>, require_hit: bool) -> bool {
        if self.display_open || self.options_menu_open.is_some() || self.graph_dropdown_open {
            return false;
        }
        let Some(field) = self.contour_inspection.field.get() else {
            return false;
        };
        if field.bounds.size.width <= px(0.0)
            || field.bounds.size.height <= px(0.0)
            || (require_hit && !field.bounds.contains(&at))
        {
            return false;
        }
        let point = field.pick(at, self.contour_point(field.axes));
        self.contour_inspection.point = Some(point);
        true
    }

    pub(super) fn bind_contour_pointers(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_pointer_down(cx.listener(|app, event: &PointerEvent, _, _| {
            if app.contour_inspection.touch.is_none()
                && app
                    .contour_inspection
                    .field
                    .get()
                    .is_some_and(|field| field.bounds.contains(&event.position))
            {
                // Defer direct pointer capture until touch movement proves horizontal
                // scrubbing; vertical swipes must continue scrolling the page on mobile.
                app.contour_inspection.touch = Some(ContourTouch {
                    pointer_id: event.pointer_id,
                    start: event.position,
                    captured: false,
                });
            }
        }))
        .on_pointer_move(cx.listener(|app, event: &PointerEvent, window, cx| {
            let Some(mut touch) = app
                .contour_inspection
                .touch
                .filter(|touch| touch.pointer_id == event.pointer_id)
            else {
                return;
            };
            if !touch.captured {
                let dx = f32::from(event.position.x - touch.start.x).abs();
                let dy = f32::from(event.position.y - touch.start.y).abs();
                if dy >= 4.0 && dy > dx {
                    app.contour_inspection.touch = None;
                    return;
                }
                if dx < 4.0 {
                    return;
                }
                touch.captured = true;
                app.contour_inspection.touch = Some(touch);
                window.capture_direct_pointer(event.pointer_id);
                window.focus(&app.directivity_focus, cx);
            }
            if app.pick_contour(event.position, false) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_pointer_up(cx.listener(|app, event: &PointerEvent, window, cx| {
            if let Some(touch) = app
                .contour_inspection
                .touch
                .filter(|touch| touch.pointer_id == event.pointer_id)
            {
                app.contour_inspection.touch = None;
                if !touch.captured && app.pick_contour(event.position, true) {
                    window.focus(&app.directivity_focus, cx);
                    cx.notify();
                }
                if touch.captured {
                    cx.stop_propagation();
                }
            }
        }))
        .on_pointer_cancel(cx.listener(|app, event: &PointerEvent, _, cx| {
            if let Some(touch) = app
                .contour_inspection
                .touch
                .filter(|touch| touch.pointer_id == event.pointer_id)
            {
                app.contour_inspection.touch = None;
                if touch.captured {
                    cx.stop_propagation();
                }
            }
        }))
    }

    fn bind_contour_field(
        &self,
        chart: Stateful<Div>,
        axes: ContourAxes,
        projection: Projection,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let field = self.contour_inspection.field.clone();
        let focus_color = cx.theme().accent;
        let focus = self.directivity_focus.clone();
        let label = match projection {
            Projection::Map => "Directivity map",
            Projection::Polar => "Polar cut",
            Projection::Globe => "Measured directivity globe",
        };
        chart
            .role(Role::Group)
            .aria_label(label)
            .aria_description(
                "Tap or drag to inspect. Arrow keys and the step controls move the probe. Use Home to reset it.",
            )
            .track_focus(&self.directivity_focus)
            .tab_index(0)
            .on_key_down(cx.listener(|app, event: &KeyDownEvent, _, cx| {
                if !app.directivity_key_available(event) {
                    return;
                }
                let step = match event.keystroke.key.as_str() {
                    "left" => Step::Frequency(-1.0),
                    "right" => Step::Frequency(1.0),
                    "down" => Step::Angle(-1.0),
                    "up" => Step::Angle(1.0),
                    "0" | "home" => {
                        app.contour_inspection.point = None;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    _ => return,
                };
                app.step_contour(step);
                cx.stop_propagation();
                cx.notify();
            }))
            .cursor_crosshair()
            .child(
                canvas(
                    move |bounds, _, _| {
                        field.set(Some(Field {
                            bounds,
                            axes,
                            projection,
                        }))
                    },
                    move |bounds, (), window, _| {
                        if focus.is_focused(window) {
                            window.paint_quad(gpui::outline(bounds, focus_color, Default::default()));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when(projection == Projection::Globe, |el| {
                self.bind_contour_pointers(el, cx)
            })
            .on_click(cx.listener(|app, event: &gpui::ClickEvent, window, cx| {
                if app.pick_contour(event.position(), true) {
                    window.focus(&app.directivity_focus, cx);
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|app, event: &gpui::MouseMoveEvent, _, cx| {
                if app.contour_inspection.touch.is_none()
                    && event.pressed_button == Some(MouseButton::Left)
                    && app.pick_contour(event.position, true)
                {
                    cx.notify();
                }
            }))
            .on_scroll_wheel(cx.listener(|app, event: &gpui::ScrollWheelEvent, _, cx| {
                if app.contour_inspection.touch.is_some()
                    && matches!(event.delta, ScrollDelta::Pixels(_))
                {
                    cx.stop_propagation();
                }
            }))
    }

    pub(super) fn bind_contour_map(
        &self,
        chart: Div,
        axes: ContourAxes,
        cx: &mut Context<Self>,
    ) -> Div {
        let (x, y) = axes.position(self.contour_point(axes));
        let theme = cx.theme();
        let marker = div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(x))
                    .top_0()
                    .bottom_0()
                    .w(px(1.0))
                    .bg(gpui::white()),
            )
            .child(
                div()
                    .absolute()
                    .top(gpui::relative(y))
                    .left_0()
                    .right_0()
                    .h(px(1.0))
                    .bg(gpui::white()),
            )
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(x))
                    .top(gpui::relative(y))
                    .ml(px(-4.0))
                    .mt(px(-4.0))
                    .size(px(9.0))
                    .rounded_full()
                    .border_1()
                    .border_color(theme.background)
                    .bg(gpui::white()),
            );
        div().child(
            self.bind_contour_field(
                chart
                    .id("contour-map-field")
                    .debug_selector(|| "contour-map-field".into())
                    .overflow_hidden()
                    .child(marker),
                axes,
                Projection::Map,
                cx,
            ),
        )
    }

    fn render_3d_fallback(&self, view: ContourView, cx: &mut Context<Self>) -> Div {
        let (fallback, label) = if view == ContourView::Radiation {
            (ContourView::Globe, "Show measured globe")
        } else {
            (ContourView::Map, "Show 2D map")
        };
        let theme = cx.theme();
        div()
            .size_full()
            .p_3()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .text_color(theme.text_primary)
            .child(
                div()
                    .id("3d-unavailable")
                    .debug_selector(|| "3d-unavailable".into())
                    .role(Role::Status)
                    .aria_label("3D rendering is unavailable.")
                    .child("3D rendering is unavailable."),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .child(Self::plot_control(
                        "open-3d-fallback",
                        Button::new("open-3d-fallback", label).size(ButtonSize::Sm),
                        label,
                        cx,
                        move |app| app.change_contour_view(fallback),
                    ))
                    .child(Self::plot_control(
                        "retry-3d",
                        Button::new("retry-3d", "Retry 3D")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Secondary),
                        "Retry 3D rendering",
                        cx,
                        move |app| {
                            if view == ContourView::Radiation {
                                app.sphere_element = None;
                            } else {
                                app.surface_element = None;
                            }
                        },
                    )),
            )
    }

    /// Opens the contour/globe values inspection table on the angle axis.
    pub(super) fn open_contour_values_angle(&mut self) {
        self.open_contour_values(ContourValuesAxis::Angle);
    }

    /// Whether the 3D surface camera toggle fits inline on the top toolbar row.
    pub(super) fn surface_camera_in_header(&self) -> bool {
        let Some(view) = self.contour_view() else {
            return false;
        };
        let render_failed = view == ContourView::Surface
            && self
                .surface_element
                .as_ref()
                .is_some_and(|element| element.render_failed());
        let surface_sidebar = view == ContourView::Surface
            && self.compact_contour_views()
            && self.content_width >= 2.0 * 224.0;
        const CAMERA_HEADER_WIDTH: f32 = 660.0;
        view == ContourView::Surface
            && !render_failed
            && surface_sidebar
            && self.has_full_plot_picker()
            && self.content_width >= CAMERA_HEADER_WIDTH
    }

    /// Renders the single-row `[Horizontal|Vertical]` and `[2D|Polar|3D]`
    /// directivity controls for the top graph options bar.
    pub(super) fn render_directivity_toolbar_controls(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let view = self.contour_view()?;
        let globe = self.current_graph().renderer == GraphRenderer::Sphere;
        let modes: &[_] = if globe {
            &[
                (ContourView::Globe, "globe-show-measured", "Measured"),
                (ContourView::Radiation, "globe-show-estimate", "3D"),
            ]
        } else {
            &[
                (ContourView::Map, "contour-show-map", "2D"),
                (ContourView::Polar, "contour-show-polar", "Polar"),
                (ContourView::Surface, "contour-show-surface", "3D"),
            ]
        };
        let mode_entity = cx.entity().clone();
        let mode_list: Vec<(ContourView, &'static str, &'static str)> = modes.to_vec();
        let wrapper_modes = mode_list.clone();
        let selected_label = modes
            .iter()
            .find(|&&(mode, _, _)| view == mode)
            .map_or("", |&(_, _, label)| label);
        let tight_phone = self.content_width < 420.0;
        let view_control = if super::use_phone_display(self.content_width) {
            let select = Self::choose(
                self,
                "directivity-view",
                None,
                view,
                modes
                    .iter()
                    .map(|&(mode, _, label)| (mode, label.into()))
                    .collect(),
                cx,
                Self::select_directivity_view,
            )
            .size(gpui_ui_kit::SelectSize::Sm)
            .aria_label("Directivity view");
            if tight_phone {
                select.width(if globe { 84.0 } else { 72.0 })
            } else {
                select
            }
            .into_any_element()
        } else {
            gpui_ui_kit::ButtonSet::new(if globe { "globe-mode" } else { "contour-mode" })
                .options(
                    modes
                        .iter()
                        .map(|&(_, _, label)| gpui_ui_kit::ButtonSetOption::new(label, label))
                        .collect(),
                )
                .selected(selected_label)
                .size(gpui_ui_kit::ButtonSetSize::Sm)
                .option_wrapper(move |index, segment| {
                    let (_, id, _) = wrapper_modes[index];
                    div()
                        .id(id)
                        .debug_selector(move || id.to_string())
                        .flex_none()
                        .child(segment)
                        .into_any_element()
                })
                .on_change(move |value, _, cx| {
                    let Some(&(mode, _, _)) = mode_list
                        .iter()
                        .find(|(_, _, label)| label == &value.as_ref())
                    else {
                        return;
                    };
                    mode_entity.update(cx, |app, cx| {
                        app.select_directivity_view(mode, cx);
                    });
                })
                .into_any_element()
        };

        let measurement = self.current_graph().measurement;
        let renderer = self.current_graph().renderer;
        let plane = |name: &str| {
            if name.contains("Vertical") {
                "Vertical"
            } else {
                "Horizontal"
            }
        };
        let plane_control =
            if measurement.contains("Horizontal") || measurement.contains("Vertical") {
                let current = plane(measurement);
                let other = if current == "Horizontal" {
                    "Vertical"
                } else {
                    "Horizontal"
                };
                let alternate = measurement.replacen(current, other, 1);
                let other_index = GRAPH_CATALOG
                    .iter()
                    .position(|graph| graph.measurement == alternate && graph.renderer == renderer);
                other_index.map(|index| {
                    let (current_label, other_label) = if tight_phone {
                        if current == "Horizontal" {
                            ("H", "V")
                        } else {
                            ("V", "H")
                        }
                    } else {
                        (current, other)
                    };
                    let select = self
                        .choose(
                            "directivity-plane",
                            None,
                            self.selected_graph_index,
                            [
                                (self.selected_graph_index, current_label.into()),
                                (index, other_label.into()),
                            ]
                            .into(),
                            cx,
                            |app, index, cx| {
                                if app.selected_graph_index != index {
                                    let probe = app.contour_inspection.point;
                                    let view = app.contour_view();
                                    app.show_speaker_graph(index, cx);
                                    app.contour_inspection.point = probe;
                                    if let Some(view) = view {
                                        app.select_directivity_view(view, cx);
                                    }
                                }
                            },
                        )
                        .size(gpui_ui_kit::SelectSize::Sm)
                        .aria_label("Measurement plane");
                    if tight_phone { select.width(56.0) } else { select }
                })
            } else {
                None
            };

        let camera_controls = self.surface_camera_in_header().then(|| {
            self.render_camera_controls(super::directivity_controls::OrbitPlot::Surface, cx)
        });
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .children(plane_control)
                .child(view_control)
                .children(camera_controls),
        )
    }

    pub(super) fn render_contour_views(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(view) = self.contour_view() else {
            return div();
        };
        let Some(axes) = self.contour_axes() else {
            return div();
        };
        if let Some(values) = &self.contour_inspection.values {
            return self.render_contour_values(axes, values.axis, cx);
        }
        let ds = cx.design();
        let theme = cx.theme();
        let compact = self.compact_contour_views();
        let gap = px(ds.spacing.control_gap);
        let display = self.speaker_display();
        let globe = self.current_graph().renderer == GraphRenderer::Sphere;
        let relative = globe && self.current_graph().measurement.ends_with(" Normalized");
        let render_failed = match view {
            ContourView::Surface => self.surface_element.as_ref(),
            ContourView::Radiation => self.sphere_element.as_ref(),
            _ => None,
        }
        .is_some_and(|element| element.render_failed());
        let surface_colorbar = matches!(view, ContourView::Surface | ContourView::Globe)
            && display.colorbar
            && !render_failed;
        let inspection_width = 224.0;
        let surface_sidebar = (view == ContourView::Surface && compact
            || view == ContourView::Globe)
            && self.content_width >= 2.0 * inspection_width;
        let camera_in_header = self.surface_camera_in_header();
        let scale_font = 11.0 * display.text_size.scale();
        let scale_width = if surface_sidebar {
            inspection_width
        } else {
            self.content_width
        };
        let scale_layout = super::ColorbarLayout::new(
            display,
            scale_width,
            if surface_sidebar {
                inspection_width - 2.0 * ds.spacing.control_gap
            } else {
                scale_width * 0.65
            },
            scale_font,
            11.0,
            (!surface_sidebar && !relative).then_some(ds.spacing.control_gap),
        );
        let modes: &[_] = if globe {
            &[
                (
                    ContourView::Globe,
                    "globe-show-measured",
                    "Measured",
                    "Measured globe",
                ),
                (
                    ContourView::Radiation,
                    "globe-show-estimate",
                    "3D estimate",
                    "3D estimate",
                ),
            ]
        } else {
            &[
                (ContourView::Map, "contour-show-map", "Map", "Contour map"),
                (
                    ContourView::Polar,
                    "contour-show-polar",
                    "Polar cut",
                    "Polar cut",
                ),
                (
                    ContourView::Surface,
                    "contour-show-surface",
                    "3D",
                    "3D surface",
                ),
            ]
        };
        let mode_entity = cx.entity().clone();
        let mode_list: Vec<(ContourView, &'static str, &'static str)> = modes
            .iter()
            .map(|&(mode, id, label, _)| (mode, id, label))
            .collect();
        let wrapper_modes = mode_list.clone();
        let selected_label = modes
            .iter()
            .find(|&&(mode, _, _, _)| view == mode)
            .map_or("", |&(_, _, label, _)| label);

        let view_control = if super::use_phone_display(self.content_width) {
            Self::choose(
                self,
                "directivity-view",
                None,
                view,
                modes
                    .iter()
                    .map(|&(mode, _, _, label)| (mode, label.into()))
                    .collect(),
                cx,
                Self::select_directivity_view,
            )
            .aria_label("Directivity view")
            .into_any_element()
        } else {
            gpui_ui_kit::ButtonSet::new(if globe { "globe-mode" } else { "contour-mode" })
                .options(
                    modes
                        .iter()
                        .map(|&(_, _, label, _)| gpui_ui_kit::ButtonSetOption::new(label, label))
                        .collect(),
                )
                .selected(selected_label)
                .size(gpui_ui_kit::ButtonSetSize::Xs)
                .option_wrapper(move |index, segment| {
                    let (_, id, _) = wrapper_modes[index];
                    div()
                        .id(id)
                        .debug_selector(move || id.to_string())
                        .flex_none()
                        .child(segment)
                        .into_any_element()
                })
                .on_change(move |value, _, cx| {
                    let Some(&(mode, _, _)) = mode_list
                        .iter()
                        .find(|(_, _, label)| label == &value.as_ref())
                    else {
                        return;
                    };
                    mode_entity.update(cx, |app, cx| {
                        app.select_directivity_view(mode, cx);
                    });
                })
                .into_any_element()
        };
        let measurement = self.current_graph().measurement;
        let renderer = self.current_graph().renderer;
        let plane = |name: &str| {
            if name.contains("Vertical") {
                "Vertical"
            } else {
                "Horizontal"
            }
        };
        let plane_control =
            if measurement.contains("Horizontal") || measurement.contains("Vertical") {
                let current = plane(measurement);
                let other = if current == "Horizontal" {
                    "Vertical"
                } else {
                    "Horizontal"
                };
                let alternate = measurement.replacen(current, other, 1);
                let other_index = GRAPH_CATALOG
                    .iter()
                    .position(|graph| graph.measurement == alternate && graph.renderer == renderer);
                other_index.map(|index| {
                    self.choose(
                        "directivity-plane",
                        None,
                        self.selected_graph_index,
                        [
                            (self.selected_graph_index, current.into()),
                            (index, other.into()),
                        ]
                        .into(),
                        cx,
                        |app, index, cx| {
                            if app.selected_graph_index != index {
                                let probe = app.contour_inspection.point;
                                let view = app.contour_view();
                                app.show_speaker_graph(index, cx);
                                app.contour_inspection.point = probe;
                                if let Some(view) = view {
                                    app.select_directivity_view(view, cx);
                                }
                            }
                        },
                    )
                    .aria_label("Measurement plane")
                })
            } else {
                None
            };
        let switch = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .children(plane_control)
            .child(view_control)
            .child(
                Self::plot_control(
                    "contour-values-toggle",
                    Button::new(
                        "contour-values-toggle",
                        if globe { "Measured values" } else { "Values" },
                    )
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Secondary),
                    if globe {
                        "Show measured values"
                    } else {
                        "Show values"
                    },
                    cx,
                    |app| app.open_contour_values(ContourValuesAxis::Angle),
                )
                .aria_expanded(false),
            );
        let header = if self.has_full_plot_picker() {
            // Plane, mode, and inline 3D camera controls all live on the
            // single-row top graph options bar.
            div()
        } else if compact {
            div()
                .flex()
                .items_center()
                .gap(gap)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.render_graph_dropdown(cx)),
                )
                .child(switch)
        } else {
            div()
                .flex()
                .flex_col()
                .gap(gap)
                .child(self.render_graph_dropdown(cx))
                .child(switch)
        };
        if view == ContourView::Radiation {
            let body = match self.sphere_directivity_load_state() {
                LoadState::Loaded if render_failed => self.render_3d_fallback(view, cx),
                LoadState::Loaded => self.render_sphere_plot(cx),
                LoadState::Error(_) => {
                    div().child("Both measured planes are required for the 3D estimate.")
                }
                _ => self.render_loading(cx),
            };
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap(gap)
                .child(header.flex_none())
                .child(body.flex_1().min_h_0());
        }
        let chosen = self.contour_point(axes);
        let reading = self
            .active_contour_data()
            .and_then(|grid| inspect_sample(grid, axes, chosen, globe));
        let colors = ContourColors {
            palette: display.contour_palette,
            bands: display.contour_bands,
        };
        let body = match view {
            ContourView::Map => self
                .render_contour_from_contour_data(
                    "",
                    display.contour_palette,
                    &ds,
                    &theme,
                    Some((axes, cx)),
                )
                .unwrap_or_else(div)
                .into_any_element(),
            ContourView::Polar => self
                .render_contour_cut(axes, chosen, reading, cx)
                .into_any_element(),
            ContourView::Globe => {
                let width = self.content_width
                    - if surface_sidebar {
                        inspection_width + f32::from(gap)
                    } else {
                        0.0
                    };
                // Leave room below the globe for the probe controls and the visible scale.
                let footer = if surface_colorbar {
                    scale_layout.height() + f32::from(gap)
                } else {
                    0.0
                };
                let height = self.content_height
                    - if surface_sidebar {
                        45.0
                    } else {
                        100.0 + footer
                    };
                let size = width.min(height).clamp(96.0, 640.0);
                self.render_measured_globe(axes, chosen, size, colors, cx)
                    .into_any_element()
            }
            ContourView::Radiation => {
                unreachable!("radiation returns before measuring the contour")
            }
            ContourView::Surface => {
                let available_width = self.content_width
                    - if surface_sidebar {
                        inspection_width + f32::from(gap)
                    } else {
                        0.0
                    };
                let legend_height = if surface_colorbar {
                    scale_layout.height() + ds.spacing.control_gap
                } else {
                    0.0
                };
                let max_height = if surface_sidebar {
                    // Reserve a row for the view selector above the surface.
                    (self.content_height - 44.0).max(128.0)
                } else {
                    // Reserve one row for the probe controls below the surface.
                    let controls_height = 30.0 + ds.spacing.control_gap;
                    (self.content_height - 124.0 - legend_height - controls_height).max(160.0)
                };
                let min_h = if surface_sidebar { 128.0 } else { 160.0 };
                let (surface_w, height) = spinorama_dsp::plot_style::fit_aspect_box(
                    available_width,
                    max_height,
                    spinorama_dsp::plot_style::SURFACE_3D_ASPECT,
                    min_h,
                );
                let surface_w = surface_w.max(available_width.min(200.0));
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("contour-surface-field")
                            .debug_selector(|| "contour-surface-field".into())
                            .relative()
                            .overflow_hidden()
                            .w(px(surface_w))
                            .h(px(height))
                            .child(if render_failed {
                                self.render_3d_fallback(view, cx)
                            } else {
                                self.render_surface_3d_plot(!camera_in_header, cx)
                            }),
                    )
                    .into_any_element()
            }
        };
        let reading = values::render_reading(chosen, reading, relative)
            .text_size(px(13.0 * self.font_scale()))
            .text_color(theme.text_primary);
        let step_buttons = [
            (
                "contour-frequency-down",
                "− Hz",
                "Lower frequency",
                Step::Frequency(-1.0),
            ),
            (
                "contour-frequency-up",
                "+ Hz",
                "Raise frequency",
                Step::Frequency(1.0),
            ),
            (
                "contour-angle-down",
                "− °",
                "Decrease angle",
                Step::Angle(-1.0),
            ),
            (
                "contour-angle-up",
                "+ °",
                "Increase angle",
                Step::Angle(1.0),
            ),
        ];
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(step_buttons.map(|(id, label, name, step)| {
                Self::plot_control(
                    id,
                    Button::new(id, label)
                        .size(ButtonSize::Xs)
                        .variant(ButtonVariant::Secondary),
                    name,
                    cx,
                    move |app| app.step_contour(step),
                )
            }))
            .child(Self::plot_control(
                "reset-directivity-probe",
                Button::new("reset-directivity-probe", "Reset probe")
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Secondary),
                "Reset probe",
                cx,
                |app| app.contour_inspection.point = None,
            ));
        let colorbar = surface_colorbar.then(|| {
            super::render_contour_colorbar(
                scale_layout,
                true,
                if relative {
                    super::ColorbarColors::RelativeContour(colors)
                } else {
                    super::ColorbarColors::Contour(colors)
                },
                &theme,
            )
        });
        let layout = div().flex().flex_col().gap(gap).child(header);
        if surface_sidebar {
            layout.child(
                div()
                    .flex()
                    .gap(gap)
                    .child(div().flex_1().min_w_0().child(body))
                    .child(
                        div()
                            .w(px(inspection_width))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(gap)
                            .child(reading)
                            .child(actions)
                            .children(colorbar),
                    ),
            )
        } else {
            layout
                .child(body)
                .children(colorbar)
                .child(reading)
                .child(actions)
                .when(!self.chart_only, |el| {
                    el.child(self.plot_attribution_footer(cx))
                })
        }
    }
}

fn step_directivity_frequency(frequency: f64, direction: f64) -> f64 {
    // Use the same one-sixth-octave step for the measured and estimated views.
    frequency * 2.0_f64.powf(direction / 6.0)
}

fn spl_fraction(value: f64) -> f64 {
    let (bottom, top) = CONTOUR_SPL_RANGE;
    ((value - bottom) / (top - bottom)).clamp(0.0, 1.0)
}

fn frequency_bracket(grid: &ContourPlotData, frequency: f64) -> (usize, f64) {
    let (lo, linear_fraction) = axis_bracket(&grid.freq, frequency);
    if linear_fraction == 0.0 || linear_fraction == 1.0 {
        return (lo, linear_fraction);
    }
    let left = grid.freq[lo];
    let right = grid.freq[lo + 1];
    (lo, (frequency / left).ln() / (right / left).ln())
}

fn sample_row(grid: &ContourPlotData, row: usize, (lo, fraction): (usize, f64)) -> Option<f64> {
    let left = row.checked_mul(grid.freq_count)?.checked_add(lo)?;
    let result = super::interpolate_spl(*grid.spl.get(left)?, *grid.spl.get(left + 1)?, fraction);
    result.is_finite().then_some(result)
}

fn inspect_sample(
    grid: &ContourPlotData,
    axes: ContourAxes,
    point: ContourPoint,
    globe: bool,
) -> Option<(f64, bool)> {
    if globe {
        globe::globe_sample(grid, axes, point)
    } else {
        sample(grid, point)
    }
}

fn sample(grid: &ContourPlotData, point: ContourPoint) -> Option<(f64, bool)> {
    let (column, u) = frequency_bracket(grid, point.frequency);
    let (row, v) = axis_bracket(&grid.angles, point.angle);
    let result = super::sample_contour_cell(contour_cell(grid, row, column)?, u, v);
    let exact = (u == 0.0 || u == 1.0) && (v == 0.0 || v == 1.0);
    result.is_finite().then_some((result, exact))
}

fn contour_cell(grid: &ContourPlotData, row: usize, column: usize) -> Option<[f64; 4]> {
    let top = row * grid.freq_count + column;
    let bottom = top + grid.freq_count;
    Some([
        *grid.spl.get(top)?,
        *grid.spl.get(top + 1)?,
        *grid.spl.get(bottom)?,
        *grid.spl.get(bottom + 1)?,
    ])
}

fn surface_probe(
    grid: &ContourPlotData,
    axes: ContourAxes,
    point: ContourPoint,
) -> Option<[f32; 3]> {
    let (column, u) = frequency_bracket(grid, point.frequency);
    let (row, v) = axis_bracket(&grid.angles, point.angle);
    let levels = contour_cell(grid, row, column)?.map(|spl| {
        if spl.is_finite() {
            spl_fraction(spl)
        } else {
            f64::NAN
        }
    });
    let level = super::sample_contour_triangle(levels, u, v);
    let (x, y) = axes.position(point);
    level
        .is_finite()
        .then_some([2.0 * x - 1.0, level as f32 - 0.5, 1.0 - 2.0 * y])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point, size};
    use serde_json::json;

    fn grid() -> ContourPlotData {
        crate::api::contour_plot_data(&json!({"data": [{
            "x": [100.0, 400.0, 1600.0],
            "y": [-90.0, 0.0, 90.0],
            "z": [[-16.0, -14.0, -10.0], [-10.0, -2.0, -4.0], [null, -8.0, -12.0]]
        }]}))
        .unwrap()
    }

    #[test]
    fn probe_uses_log_frequency_and_preserves_gaps() {
        let grid = grid();
        let pick = |frequency, angle| sample(&grid, ContourPoint { frequency, angle });
        assert_eq!(pick(400.0, 90.0), Some((-8.0, true)));
        assert_eq!(pick(200.0, -45.0), Some((-10.5, false)));
        assert_eq!(pick(150.0, 60.0), None);
    }

    #[test]
    fn surface_marker_follows_the_mesh_triangle_and_respects_missing_samples() {
        let grid = grid();
        let axes = ContourAxes::from_grid(&grid).unwrap();
        let project =
            |frequency, angle| surface_probe(&grid, axes, ContourPoint { frequency, angle });
        let [x, height, z] = project(200.0, -45.0).unwrap();
        assert!((x + 0.5).abs() < 1e-6);
        assert!((z + 0.5).abs() < 1e-6);
        assert!((f64::from(height) + 0.5 - spl_fraction(-12.0)).abs() < 1e-6);
        assert!(project(150.0, 60.0).is_none());
    }

    #[test]
    fn contour_views_keep_the_measured_half_of_a_cell_beside_a_gap() {
        let mut grid = crate::api::contour_plot_data(&json!({"data": [{
            "x": [100.0, 1600.0],
            "y": [-90.0, 90.0],
            "z": [[null, -3.0], [-12.0, 0.0]]
        }]}))
        .unwrap();
        let axes = ContourAxes::from_grid(&grid).unwrap();
        let mesh = d3rs::gpu3d::SurfaceMesh::from_data(
            &super::super::contour_surface_data(&grid, Some(axes)),
            d3rs::gpu3d::SurfacePlotType::Cartesian,
        );
        assert_eq!(
            mesh.index_count, 3,
            "one triangle has three measured corners"
        );
        for &index in &mesh.indices {
            let vertex = &mesh.vertices[index as usize];
            assert!(vertex.position.iter().all(|value| value.is_finite()));
            let [x, y, z] = vertex.normal;
            assert!((x * x + y * y + z * z - 1.0).abs() < 1e-6);
        }
        let samples = super::super::sample_spl_field(
            &[100.0_f64.ln(), 1600.0_f64.ln()],
            &grid.angles,
            &grid.spl,
            &[200.0_f64.ln(), 800.0_f64.ln()],
            &[-45.0, 45.0],
        );
        let gap = ContourPoint {
            frequency: 200.0,
            angle: -45.0,
        };
        assert!(sample(&grid, gap).is_none());
        assert!(surface_probe(&grid, axes, gap).is_none());
        assert!(samples[0].is_nan());

        let measured = ContourPoint {
            frequency: 800.0,
            angle: 45.0,
        };
        let (spl, exact) = sample(&grid, measured).unwrap();
        assert!(!exact);
        assert!((spl + 3.75).abs() < 1e-10);
        assert!((samples[3] - spl).abs() < 1e-10);
        let [_, height, _] = surface_probe(&grid, axes, measured).unwrap();
        assert!((f64::from(height) + 0.5 - spl_fraction(spl)).abs() < 1e-6);

        grid.spl[3] = f64::NAN;
        let diagonal = ContourPoint {
            frequency: 400.0,
            angle: 0.0,
        };
        assert!(sample(&grid, diagonal).is_none());
        assert!(
            sample(
                &grid,
                ContourPoint {
                    frequency: 1600.0,
                    angle: -90.0
                },
            )
            .is_some_and(|(spl, exact)| spl == -3.0 && exact)
        );

        for missing in 0..4 {
            grid.spl = vec![-18.0, -3.0, -12.0, 0.0];
            grid.spl[missing] = f64::NAN;
            let mesh = d3rs::gpu3d::SurfaceMesh::from_data(
                &super::super::contour_surface_data(&grid, Some(axes)),
                d3rs::gpu3d::SurfacePlotType::Cartesian,
            );
            assert_eq!(mesh.index_count, 3, "missing corner {missing}");
            let opposite = 3 - missing;
            let available = ContourPoint {
                frequency: if opposite % 2 == 0 { 200.0 } else { 800.0 },
                angle: if opposite < 2 { -45.0 } else { 45.0 },
            };
            let unavailable = ContourPoint {
                frequency: if missing % 2 == 0 { 200.0 } else { 800.0 },
                angle: if missing < 2 { -45.0 } else { 45.0 },
            };
            assert!(sample(&grid, available).is_some(), "{available:?}");
            assert!(sample(&grid, unavailable).is_none(), "{unavailable:?}");
            assert!(surface_probe(&grid, axes, available).is_some());
            assert!(surface_probe(&grid, axes, unavailable).is_none());
        }
    }

    #[test]
    fn band_colors_and_legend_share_three_db_steps() {
        let colors = ContourColors {
            palette: Colormap::default(),
            bands: true,
        };
        let swatches: Vec<_> = colors.colorbar_fractions().collect();
        assert_eq!(swatches.len(), 11);
        for (index, lower) in (-30..3).step_by(3).enumerate() {
            assert_eq!(colors.color_fraction(f64::from(lower)), swatches[index]);
            assert_eq!(
                colors.color_fraction(f64::from(lower) + 2.99),
                swatches[index]
            );
        }
        assert_eq!(colors.color_fraction(-31.0), swatches[0]);
        assert_eq!(colors.color_fraction(4.0), swatches[10]);
    }

    #[gpui::test]
    async fn contour_values_select_source_samples_and_return_to_the_plot(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.current_section = crate::types::PlotSection::FrequencyChart;
            app.selected_version = Some("asr".into());
            app.selected_graph_index = GRAPH_CATALOG
                .iter()
                .position(|graph| {
                    graph.measurement == "SPL Horizontal Contour"
                        && graph.renderer == GraphRenderer::Contour
                })
                .unwrap();
            app.generic_load_state = LoadState::Loaded;
            app.generic_contour = Some(grid());
            app
        });
        cx.simulate_window_resize(window.into(), size(px(320.0), px(640.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector| {
            let button = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("Missing {selector}"));
            cx.simulate_click(button.center(), Modifiers::default());
            cx.run_until_parked();
        };

        click(&mut cx, "phone-display");
        click(&mut cx, "contour-values-toggle");
        assert!(cx.debug_bounds("contour-map-field").is_none());
        click(&mut cx, "contour-values-angle-2");
        click(&mut cx, "contour-values-frequencies");
        if let Some(tree) = window
            .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
            .unwrap()
        {
            assert!(tree.contains("100 hertz, No sample"), "{tree}");
            assert!(tree.contains("400 hertz, -8.00 dB SPL · Sample"), "{tree}");
        }
        click(&mut cx, "contour-values-frequency-1");
        let row = cx.debug_bounds("contour-values-frequency-1").unwrap();
        assert_eq!(
            row.size.width,
            cx.debug_bounds("contour-values-list").unwrap().size.width
        );
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        let list = cx.debug_bounds("contour-values-list").unwrap();
        assert!(list.size.height >= px(44.0) && list.bottom() <= px(360.0));
        window
            .update(&mut cx, |app, window, cx| app.system_back(window, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.debug_bounds("contour-values-list").is_none());
        assert!(cx.debug_bounds("contour-map-field").is_some());
        window
            .update(&mut cx, |app, _, _| {
                assert_eq!(
                    app.contour_point(app.contour_axes().unwrap()),
                    ContourPoint {
                        frequency: 400.0,
                        angle: 90.0,
                    }
                );
            })
            .unwrap();
    }

    #[gpui::test]
    async fn contour_views_keep_the_selected_reading_and_offer_inspection_in_3d(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let directory = tempfile::tempdir().unwrap();
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::with_local_state(
                crate::preferences::LocalState::open(Some(directory.path())),
                cx,
            );
            app.page = Page::Speaker;
            app.current_section = crate::types::PlotSection::FrequencyChart;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.selected_graph_index = GRAPH_CATALOG
                .iter()
                .position(|graph| {
                    graph.measurement == "SPL Horizontal Contour"
                        && graph.renderer == GraphRenderer::Contour
                })
                .unwrap();
            app.generic_load_state = LoadState::Loaded;
            app.generic_contour = Some(grid());
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, at| {
            cx.simulate_click(at, Modifiers::default());
            cx.run_until_parked();
        };
        let chart = cx.debug_bounds("contour-map-field").unwrap();
        let inspected = point(
            chart.origin.x + chart.size.width / 2.0,
            chart.origin.y + chart.size.height / 4.0,
        );
        click(&mut cx, inspected);
        let read = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| {
                    let chosen = app.contour_point(app.contour_axes().unwrap());
                    let reading = sample(app.active_contour_data().unwrap(), chosen);
                    (chosen, reading)
                })
                .unwrap()
        };
        let (chosen, reading) = read(&mut cx);
        assert!((chosen.frequency - 400.0).abs() < 0.01, "{chosen:?}");
        assert!((chosen.angle - 45.0).abs() < 0.01, "{chosen:?}");
        assert!((reading.unwrap().0 + 5.0).abs() < 0.01, "{reading:?}");
        cx.simulate_keystrokes("right up");
        cx.run_until_parked();
        let (stepped, _) = read(&mut cx);
        assert!((stepped.frequency - chosen.frequency * 2.0_f64.powf(1.0 / 6.0)).abs() < 0.01);
        assert!((stepped.angle - chosen.angle - 5.0).abs() < 0.01);
        let reset_probe = cx.debug_bounds("reset-directivity-probe").unwrap().center();
        click(&mut cx, reset_probe);
        let (reset, _) = read(&mut cx);
        assert_eq!(
            reset,
            ContourPoint {
                frequency: 1000.0,
                angle: 0.0
            }
        );
        click(&mut cx, inspected);
        assert_eq!(read(&mut cx), (chosen, reading));

        let texture = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| {
                    app.contour_inspection
                        .raster
                        .borrow()
                        .as_ref()
                        .unwrap()
                        .image
                        .clone()
                })
                .unwrap()
        };
        let smooth = texture(&mut cx);
        let display = cx.debug_bounds("phone-display").unwrap().center();
        click(&mut cx, display);
        let bands = cx
            .debug_bounds("opt-contour-bands-toggle")
            .unwrap()
            .center();
        click(&mut cx, bands);
        for (trigger, downs) in [
            ("opt-scale-length-trigger", 1),
            ("opt-scale-thickness-trigger", 4),
        ] {
            let control = cx.debug_bounds(trigger).expect(trigger).center();
            click(&mut cx, control);
            for _ in 0..downs {
                cx.simulate_keystrokes("down");
                cx.run_until_parked();
            }
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
        }
        let map_scale = cx.debug_bounds("contour-colorbar-gradient").unwrap();
        assert_eq!(map_scale.size.height, px(32.0));
        assert!(map_scale.size.width < px(160.0));
        assert_eq!(read(&mut cx), (chosen, reading));
        let banded = texture(&mut cx);
        let palette = |image: &RenderImage| {
            image
                .as_bytes(0)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[3] == 255)
                .collect::<std::collections::HashSet<_>>()
                .len()
        };
        assert!(palette(&smooth) > CONTOUR_BAND_COUNT as usize);
        assert!((2..=CONTOUR_BAND_COUNT as usize).contains(&palette(&banded)));
        let smooth = smooth.as_bytes(0).unwrap().as_chunks::<4>().0.iter();
        let banded = banded.as_bytes(0).unwrap().as_chunks::<4>().0.iter();
        assert!(banded.clone().any(|pixel| pixel[3] == 0));
        assert_eq!(smooth.len(), banded.len());
        assert!(
            smooth
                .zip(banded)
                .all(|(before, after)| before[3] == after[3])
        );

        let save = cx.debug_bounds("save-family-display").unwrap().center();
        click(&mut cx, save);
        let saved = crate::preferences::LocalState::open(Some(directory.path()));
        let contour = saved.values().plot_families[&crate::preferences::PlotFamily::Contour];
        let contour = contour.apply(Default::default());
        assert!(contour.contour_bands);
        assert_eq!(
            contour.contour_scale_length,
            crate::types::ContourScaleLength::Percent40
        );
        assert_eq!(
            contour.contour_scale_thickness,
            crate::types::ContourScaleThickness::Px32
        );

        let view = cx
            .debug_bounds("directivity-view-trigger")
            .unwrap()
            .center();
        click(&mut cx, view);
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(read(&mut cx), (chosen, reading));
        let display = cx.debug_bounds("phone-display").unwrap().center();
        click(&mut cx, display);
        assert!(cx.debug_bounds("opt-contour-bands-toggle").is_none());
        assert!(cx.debug_bounds("opt-scale-thickness-trigger").is_none());
        click(&mut cx, display);
        let chart = cx.debug_bounds("contour-polar-field").unwrap();
        click(
            &mut cx,
            point(chart.origin.x + chart.size.width * 0.75, chart.center().y),
        );
        let (polar, reading) = read(&mut cx);
        assert_eq!(polar.frequency, chosen.frequency);
        assert!((polar.angle - 90.0).abs() < 0.01, "{polar:?}");
        assert!((reading.unwrap().0 + 8.0).abs() < 0.01, "{reading:?}");

        let catalog = r#"{"KEF R3":{"brand":"KEF","model":"R3","default_measurement":"asr","measurements":{"asr":{"origin":"ASR"}}}}"#;
        let state = window
            .update(&mut cx, |app, _, _| {
                app.catalog = Some(serde_json::from_str(catalog).unwrap());
                app.activity_session().unwrap().encode().unwrap()
            })
            .unwrap();
        cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.catalog = Some(serde_json::from_str(catalog).unwrap());
            app.catalog_load = LoadState::Loaded;
            let session = crate::app::session::ActivitySession::decode(&state).unwrap();
            app.restore_activity_session(session, cx);
            assert_eq!(app.page, Page::Speaker);
            assert_eq!(app.contour_inspection.view, Some(ContourView::Polar));
            assert_eq!(app.contour_inspection.point, Some(polar));
            app
        });

        let view = cx
            .debug_bounds("directivity-view-trigger")
            .unwrap()
            .center();
        click(&mut cx, view);
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(read(&mut cx), (polar, reading));
        if let Some(fallback) = cx.debug_bounds("open-3d-fallback") {
            assert!(cx.debug_bounds("3d-unavailable").is_some());
            click(&mut cx, fallback.center());
            assert!(cx.debug_bounds("contour-map-field").is_some());
            assert_eq!(read(&mut cx), (polar, reading));
            return;
        }
        assert_eq!(
            cx.debug_bounds("contour-colorbar-gradient")
                .unwrap()
                .size
                .height,
            px(32.0)
        );
        let display = cx.debug_bounds("phone-display").unwrap().center();
        click(&mut cx, display);
        let bands = cx
            .debug_bounds("opt-contour-bands-toggle")
            .expect("the 3D Display panel exposes the bands setting")
            .center();
        click(&mut cx, bands);
        window
            .update(&mut cx, |app, _, _| {
                assert!(!app.speaker_display().contour_bands)
            })
            .unwrap();
        click(&mut cx, bands);
        click(&mut cx, display);
        assert_eq!(read(&mut cx), (polar, reading));
        let angle = cx.debug_bounds("contour-angle-down").unwrap().center();
        let frequency = cx.debug_bounds("contour-frequency-down").unwrap().center();
        assert!(cx.debug_bounds("contour-surface-probe").is_some());
        let camera_state = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.surface_state.borrow().clone())
                .unwrap()
        };
        let assert_frame = |cx: &mut VisualTestContext| {
            let viewport = cx.debug_bounds("surface-3d-view").unwrap().size;
            let width = f32::from(viewport.width);
            let height = f32::from(viewport.height);
            let camera = camera_state(cx).camera.with_aspect(width / height);
            for point in super::super::surface_frame_points([-1.0, 1.0]) {
                let projected = camera
                    .project_to_screen(point.into(), width, height)
                    .unwrap();
                assert!(
                    (18.0..=width - 18.0).contains(&projected.x)
                        && (18.0..=height - 18.0).contains(&projected.y),
                    "{point:?} project to {projected:?} at {width} × {height}",
                );
            }
        };
        for (width, height) in [(320.0, 640.0), (390.0, 844.0)] {
            cx.simulate_window_resize(window.into(), size(px(width), px(height)));
            cx.run_until_parked();
            assert_frame(&mut cx);
        }
        let distance = |cx: &mut VisualTestContext| camera_state(cx).controls.distance;
        let center = cx.debug_bounds("contour-surface-field").unwrap().center();
        let before_zoom = distance(&mut cx);
        let set_text = |cx: &mut VisualTestContext| {
            for selector in ["phone-display", "opt-text-size-trigger"] {
                let position = cx.debug_bounds(selector).unwrap().center();
                click(cx, position);
            }
            cx.simulate_keystrokes("down enter");
            cx.run_until_parked();
            let position = cx.debug_bounds("phone-display").unwrap().center();
            click(cx, position);
        };
        set_text(&mut cx);
        assert!(distance(&mut cx) > before_zoom);
        assert_eq!(read(&mut cx), (polar, reading));
        for (width, height) in [(320.0, 640.0), (780.0, 360.0), (390.0, 844.0)] {
            cx.simulate_window_resize(window.into(), size(px(width), px(height)));
            cx.run_until_parked();
            assert_frame(&mut cx);
        }
        set_text(&mut cx);
        assert_eq!(distance(&mut cx), before_zoom);
        cx.simulate_mouse_move(center, None, Modifiers::default());
        cx.simulate_event(gpui::PinchEvent {
            position: center,
            delta: 0.5,
            phase: gpui::TouchPhase::Moved,
            modifiers: Modifiers::default(),
        });
        cx.run_until_parked();
        assert!(distance(&mut cx) < before_zoom);
        assert_eq!(read(&mut cx), (polar, reading));

        window
            .update(&mut cx, |app, window, cx| {
                window.focus(&app.directivity_focus, cx)
            })
            .unwrap();
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        let azimuth = camera_state(&mut cx).controls.azimuth;
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        let zoomed_landscape = distance(&mut cx);
        assert_eq!(camera_state(&mut cx).controls.azimuth, azimuth);
        let view_switch = cx.debug_bounds("contour-show-surface").unwrap();
        let camera_toggle = cx.debug_bounds("camera-controls").unwrap();
        assert!(view_switch.top() < camera_toggle.bottom());
        assert!(camera_toggle.top() < view_switch.bottom());
        click(&mut cx, camera_toggle.center());
        let bounds = cx.debug_bounds("surface-3d-view").unwrap();
        for control in ["camera-left", "camera-zoom-in", "reset-camera-view"] {
            assert!(cx.debug_bounds(control).unwrap().bottom() <= bounds.top());
        }
        let reset_camera = cx.debug_bounds("reset-camera-view").unwrap().center();
        click(&mut cx, reset_camera);
        assert!((zoomed_landscape * 1.5 - distance(&mut cx)).abs() < 0.00001);
        assert_frame(&mut cx);
        click(&mut cx, camera_toggle.center());
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        assert_eq!(distance(&mut cx), before_zoom);
        assert_eq!(read(&mut cx), (polar, reading));
        click(&mut cx, angle);
        let (on_surface, _) = read(&mut cx);
        assert_eq!(on_surface.frequency, polar.frequency);
        assert!((on_surface.angle - 85.0).abs() < 0.01);
        click(&mut cx, frequency);
        let (gap, missing) = read(&mut cx);
        assert!(gap.frequency < on_surface.frequency);
        assert_eq!(gap.angle, on_surface.angle);
        assert!(missing.is_none());
        assert!(cx.debug_bounds("contour-surface-probe").is_none());

        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        let controls = cx.debug_bounds("contour-frequency-up").unwrap();
        let chart = cx.debug_bounds("contour-surface-field").unwrap();
        assert!(controls.bottom() <= px(360.0), "{controls:?}");
        assert!(chart.bottom() <= px(360.0), "{chart:?}");
        assert!(controls.origin.x >= chart.right());
        let show_map = cx.debug_bounds("contour-show-map").unwrap().center();
        click(&mut cx, show_map);
        assert_eq!(read(&mut cx), (gap, missing));

        let show_surface = cx.debug_bounds("contour-show-surface").unwrap().center();
        click(&mut cx, show_surface);
        // Make the real renderer fail to produce a mesh while the measured
        // contour stays loaded and available to the fallback view.
        let fail_surface = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, cx| {
                    let empty = d3rs::gpu3d::SurfaceData::from_grid(
                        vec![1000.0],
                        vec![0.0],
                        vec![vec![0.0]],
                    );
                    app.surface_element.as_mut().unwrap().set_data(empty);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
            assert!(cx.debug_bounds("3d-unavailable").is_some());
            assert!(cx.debug_bounds("surface-3d-view").is_none());
        };
        fail_surface(&mut cx);
        let retry = cx.debug_bounds("retry-3d").unwrap().center();
        click(&mut cx, retry);
        assert!(cx.debug_bounds("surface-3d-view").is_some());
        assert!(cx.debug_bounds("3d-unavailable").is_none());
        assert_eq!(read(&mut cx), (gap, missing));

        fail_surface(&mut cx);
        let fallback = cx.debug_bounds("open-3d-fallback").unwrap().center();
        click(&mut cx, fallback);
        assert!(cx.debug_bounds("contour-map-field").is_some());
        assert_eq!(read(&mut cx), (gap, missing));
    }
}
