// Rust guideline compliant 2026-10-09

use super::SpinoramaApp;
use d3rs::gpu3d::Surface3DState;
use gpui::prelude::*;
use gpui::{
    Context, Div, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PinchEvent, Pixels, Point, PointerEvent, Role, ScrollDelta, Stateful, TouchPhase,
    Window, canvas, div, point, px,
};
use gpui_design::DesignExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, theme::ThemeExt};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(super) struct OrbitSnapshot {
    azimuth: f32,
    elevation: f32,
    distance: f32,
    fitted_distance: f32,
}

#[derive(Clone, Default)]
pub(super) struct OrbitFit(Rc<Cell<Option<f32>>>);

impl OrbitFit {
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    pub(super) fn snapshot(&self, state: &Surface3DState) -> Option<OrbitSnapshot> {
        Some(OrbitSnapshot {
            azimuth: state.controls.azimuth,
            elevation: state.controls.elevation,
            distance: state.controls.distance,
            fitted_distance: self.0.get()?,
        })
    }

    pub(super) fn restore(&self, state: &mut Surface3DState, saved: OrbitSnapshot) {
        let controls = &mut state.controls;
        let allowed = controls.min_distance..=controls.max_distance;
        if !saved.azimuth.is_finite()
            || !saved.elevation.is_finite()
            || !allowed.contains(&saved.distance)
            || !allowed.contains(&saved.fitted_distance)
        {
            return;
        }
        controls.azimuth = saved.azimuth;
        controls.elevation = saved
            .elevation
            .clamp(controls.min_elevation, controls.max_elevation);
        controls.distance = saved.distance;
        // The first layout after restoration refits relative to the saved viewport.
        self.0.set(Some(saved.fitted_distance));
        state.dragging = false;
        state.panning = false;
        state.last_mouse = None;
        state.update_camera();
    }

    pub(super) fn fit(&self, state: &mut Surface3DState, distance: f32) {
        if self.0.get() == Some(distance) {
            return;
        }
        let ratio = self
            .0
            .replace(Some(distance))
            .map_or(1.0, |previous| state.controls.distance / previous);
        state.controls.distance =
            (distance * ratio).clamp(state.controls.min_distance, state.controls.max_distance);
        state.update_camera();
    }

    fn reset(&self, state: &mut Surface3DState) {
        state.controls.reset();
        if let Some(distance) = self.0.get() {
            state.controls.distance = distance;
        }
        state.dragging = false;
        state.panning = false;
        state.last_mouse = None;
        state.update_camera();
    }
}

#[derive(Clone, Copy)]
pub(super) enum OrbitPlot {
    Surface,
    Globe,
}

#[derive(Clone)]
struct OrbitTarget {
    state: Rc<RefCell<Surface3DState>>,
    viewport_height: Rc<Cell<f32>>,
}

#[derive(Default)]
pub(super) struct OrbitTouches {
    contacts: [Option<(u64, Point<Pixels>)>; 2],
    target: Option<OrbitTarget>,
}

impl OrbitTouches {
    pub(super) fn is_active(&self) -> bool {
        self.contacts.iter().any(Option::is_some)
    }

    pub(super) fn has_one_finger(&self) -> bool {
        self.active_count() == 1
    }

    pub(super) fn has_two_fingers(&self) -> bool {
        self.active_count() == 2
    }

    fn active_count(&self) -> usize {
        self.contacts.iter().filter(|slot| slot.is_some()).count()
    }

    fn pair_geometry(&self) -> Option<(Point<Pixels>, f32)> {
        let [Some((_, first)), Some((_, second))] = self.contacts else {
            return None;
        };
        let delta = second - first;
        let span = f32::from(delta.x).hypot(f32::from(delta.y));
        let midpoint = point(
            px((f32::from(first.x) + f32::from(second.x)) * 0.5),
            px((f32::from(first.y) + f32::from(second.y)) * 0.5),
        );
        Some((midpoint, span))
    }

    fn position_mut(&mut self, id: u64) -> Option<&mut Option<(u64, Point<Pixels>)>> {
        self.contacts
            .iter_mut()
            .find(|slot| slot.is_some_and(|(pointer, _)| pointer == id))
    }

    pub(super) fn begin(
        &mut self,
        id: u64,
        position: Point<Pixels>,
        state: Rc<RefCell<Surface3DState>>,
        viewport_height: Rc<Cell<f32>>,
    ) -> bool {
        if let Some(Some((_, existing))) = self.position_mut(id) {
            *existing = position;
            return true;
        }
        if !self.is_active() {
            self.target = Some(OrbitTarget {
                state,
                viewport_height,
            });
        } else if let Some(active) = &self.target
            && !Rc::ptr_eq(&active.state, &state)
        {
            return false;
        }
        if let Some(slot) = self.contacts.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some((id, position));
            true
        } else {
            false
        }
    }

    pub(super) fn join_active(&mut self, id: u64, position: Point<Pixels>) -> bool {
        if !self.has_one_finger() || self.target.is_none() || self.position_mut(id).is_some() {
            return false;
        }
        if let Some(slot) = self.contacts.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some((id, position));
            true
        } else {
            false
        }
    }

    pub(super) fn move_active(&mut self, id: u64, position: Point<Pixels>) -> bool {
        let Some(target) = self.target.clone() else {
            return false;
        };
        let vh = target.viewport_height.get();
        self.move_camera_with_height(id, position, &mut target.state.borrow_mut(), vh)
    }

    pub(super) fn end(&mut self, id: u64) -> bool {
        let Some(slot) = self.position_mut(id) else {
            return false;
        };
        *slot = None;
        if !self.is_active() {
            self.target = None;
        }
        true
    }

    #[cfg(test)]
    fn with_contacts(contacts: [Option<(u64, Point<Pixels>)>; 2]) -> Self {
        Self {
            contacts,
            target: None,
        }
    }

    #[cfg(test)]
    fn move_camera(
        &mut self,
        id: u64,
        position: Point<Pixels>,
        state: &mut Surface3DState,
    ) -> bool {
        self.move_camera_with_height(id, position, state, 400.0)
    }

    fn move_camera_with_height(
        &mut self,
        id: u64,
        position: Point<Pixels>,
        state: &mut Surface3DState,
        viewport_height: f32,
    ) -> bool {
        let previous_pair = self.pair_geometry();
        let Some(Some((_, last))) = self.position_mut(id) else {
            return false;
        };
        let from = std::mem::replace(last, position);
        state.dragging = false;
        state.panning = false;
        state.last_mouse = None;
        if let (Some((before_mid, before_span)), Some((after_mid, after_span))) =
            (previous_pair, self.pair_geometry())
        {
            if before_span > 4.0 && after_span > 4.0 {
                zoom_orbit(state, after_span / before_span);
            }
            pan_orbit(state, before_mid, after_mid, viewport_height);
        } else {
            rotate_orbit(state, from, position);
        }
        true
    }
}

pub(super) fn rotate_orbit(state: &mut Surface3DState, from: Point<Pixels>, to: Point<Pixels>) {
    let delta = to - from;
    state.controls.rotate(delta.x.into(), delta.y.into());
    state.update_camera();
}

pub(super) fn zoom_orbit(state: &mut Surface3DState, factor: f32) {
    if factor > 0.0 && factor.is_finite() {
        state.controls.distance = (state.controls.distance / factor)
            .clamp(state.controls.min_distance, state.controls.max_distance);
        state.update_camera();
    }
}

/// Pans the orbit camera target in the camera's screen plane (`billboard_axes`),
/// matching 1:1 finger/cursor travel at the target depth.
pub(super) fn pan_orbit(
    state: &mut Surface3DState,
    from: Point<Pixels>,
    to: Point<Pixels>,
    viewport_height: f32,
) {
    let dx = f32::from(to.x - from.x);
    let dy = f32::from(to.y - from.y);
    if (dx == 0.0 && dy == 0.0) || !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let (right, up) = state.camera.billboard_axes();
    let world_per_px = if viewport_height > 1.0 {
        2.0 * state.controls.distance * (state.camera.fov * 0.5).tan() / viewport_height
    } else {
        state.controls.pan_speed * state.controls.distance
    };
    state.controls.target += right * (-dx * world_per_px) + up * (dy * world_per_px);
    state.update_camera();
}

pub(super) fn wheel_pixel_delta(delta: ScrollDelta) -> (f32, f32) {
    match delta {
        ScrollDelta::Lines(lines) => (lines.x * 24.0, lines.y * 24.0),
        ScrollDelta::Pixels(pixels) => (f32::from(pixels.x), f32::from(pixels.y)),
    }
}

/// Attaches 1-finger rotate, 2-finger pinch-to-zoom, 2-finger pan, trackpad
/// pinch, and mouse rotate/pan interactions to a 3D viewport, returning the
/// interactive element and its live viewport height cell.
pub(super) fn bind_orbit_surface(
    scene: Stateful<Div>,
    orbit: Rc<RefCell<Surface3DState>>,
    focus: Option<FocusHandle>,
    cx: &mut Context<SpinoramaApp>,
) -> (Stateful<Div>, Rc<Cell<f32>>) {
    let viewport_height = Rc::new(Cell::new(400.0_f32));
    let measured_height = viewport_height.clone();

    let pointer_down_orbit = orbit.clone();
    let pointer_down_height = viewport_height.clone();
    let pointer_down_focus = focus.clone();

    let pinch_orbit = orbit.clone();
    let left_down_orbit = orbit.clone();
    let left_down_focus = focus.clone();
    let middle_down_orbit = orbit.clone();
    let middle_down_focus = focus.clone();
    let right_down_orbit = orbit.clone();
    let right_down_focus = focus;
    let move_orbit = orbit.clone();
    let move_height = viewport_height.clone();
    let up_left = orbit.clone();
    let up_left_out = orbit.clone();
    let up_middle = orbit.clone();
    let up_middle_out = orbit.clone();
    let up_right = orbit.clone();
    let up_right_out = orbit;

    let end_mouse = |state: &mut Surface3DState| {
        state.dragging = false;
        state.panning = false;
        state.last_mouse = None;
    };

    let scene = scene
        .child(
            canvas(
                move |bounds, _, _| {
                    let h = f32::from(bounds.size.height);
                    if h > 1.0 {
                        measured_height.set(h);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .on_pointer_down(cx.listener(move |app, event: &PointerEvent, window, cx| {
            if app.orbit_touches.begin(
                event.pointer_id,
                event.position,
                pointer_down_orbit.clone(),
                pointer_down_height.clone(),
            ) {
                window.capture_direct_pointer(event.pointer_id);
                if let Some(focus) = &pointer_down_focus {
                    window.focus(focus, cx);
                }
                cx.stop_propagation();
            }
        }))
        .on_pointer_move(cx.listener(|app, event: &PointerEvent, _, cx| {
            if app
                .orbit_touches
                .move_active(event.pointer_id, event.position)
            {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_pointer_up(cx.listener(SpinoramaApp::finish_orbit_touch))
        .on_pointer_cancel(cx.listener(SpinoramaApp::finish_orbit_touch))
        .capture_pinch(cx.listener(move |app, event: &PinchEvent, _, cx| {
            let factor = 1.0 + event.delta;
            if event.phase == TouchPhase::Moved && !app.orbit_touches.has_two_fingers() {
                let mut state = pinch_orbit.borrow_mut();
                state.dragging = false;
                state.panning = false;
                state.last_mouse = None;
                zoom_orbit(&mut state, factor);
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, window, cx| {
                if app.orbit_touches.is_active() {
                    return;
                }
                if let Some(focus) = &left_down_focus {
                    window.focus(focus, cx);
                }
                let mut state = left_down_orbit.borrow_mut();
                state.panning = event.modifiers.shift;
                state.dragging = !event.modifiers.shift;
                state.last_mouse = Some(event.position);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |app, event: &MouseDownEvent, window, cx| {
                if app.orbit_touches.is_active() {
                    return;
                }
                if let Some(focus) = &middle_down_focus {
                    window.focus(focus, cx);
                }
                let mut state = middle_down_orbit.borrow_mut();
                state.dragging = false;
                state.panning = true;
                state.last_mouse = Some(event.position);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &MouseDownEvent, window, cx| {
                if app.orbit_touches.is_active() {
                    return;
                }
                if let Some(focus) = &right_down_focus {
                    window.focus(focus, cx);
                }
                let mut state = right_down_orbit.borrow_mut();
                state.dragging = false;
                state.panning = true;
                state.last_mouse = Some(event.position);
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |app, event: &MouseMoveEvent, _, cx| {
            if app.orbit_touches.is_active() {
                return;
            }
            let mut state = move_orbit.borrow_mut();
            if state.panning
                && let Some(from) = state.last_mouse.replace(event.position)
            {
                pan_orbit(&mut state, from, event.position, move_height.get());
                cx.notify();
            } else if state.dragging
                && let Some(from) = state.last_mouse.replace(event.position)
            {
                rotate_orbit(&mut state, from, event.position);
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                end_mouse(&mut up_left.borrow_mut());
                cx.notify();
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                end_mouse(&mut up_left_out.borrow_mut());
                cx.notify();
            }),
        )
        .on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                end_mouse(&mut up_middle.borrow_mut());
                cx.notify();
            }),
        )
        .on_mouse_up_out(
            MouseButton::Middle,
            cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                end_mouse(&mut up_middle_out.borrow_mut());
                cx.notify();
            }),
        )
        .on_mouse_up(
            MouseButton::Right,
            cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                end_mouse(&mut up_right.borrow_mut());
                cx.notify();
            }),
        )
        .on_mouse_up_out(
            MouseButton::Right,
            cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                end_mouse(&mut up_right_out.borrow_mut());
                cx.notify();
            }),
        );

    (scene, viewport_height)
}

#[derive(Clone, Copy)]
enum CameraAction {
    Rotate(f32, f32),
    Zoom(f32),
    Reset,
}

// One step is small enough to inspect a feature and large enough to see movement.
const ROTATION_STEP_DEGREES: f32 = 15.0;
const ZOOM_STEP: f32 = 1.25;

fn camera_key(key: &str) -> Option<CameraAction> {
    let step = ROTATION_STEP_DEGREES;
    match key {
        "left" => Some(CameraAction::Rotate(-step, 0.0)),
        "right" => Some(CameraAction::Rotate(step, 0.0)),
        "up" => Some(CameraAction::Rotate(0.0, step)),
        "down" => Some(CameraAction::Rotate(0.0, -step)),
        "=" | "+" | "pageup" => Some(CameraAction::Zoom(ZOOM_STEP)),
        "-" | "pagedown" => Some(CameraAction::Zoom(1.0 / ZOOM_STEP)),
        "0" | "home" => Some(CameraAction::Reset),
        _ => None,
    }
}

impl SpinoramaApp {
    fn adjust_camera(&mut self, plot: OrbitPlot, action: CameraAction) {
        let (orbit, fit) = match plot {
            OrbitPlot::Surface => (&self.surface_state, &self.surface_fit),
            OrbitPlot::Globe => (&self.sphere_state, &self.sphere_fit),
        };
        let mut state = orbit.borrow_mut();
        match action {
            CameraAction::Rotate(horizontal, vertical) => {
                let speed = state.controls.rotate_speed;
                state.controls.rotate(
                    horizontal.to_radians() / speed,
                    vertical.to_radians() / speed,
                );
            }
            CameraAction::Zoom(factor) => {
                zoom_orbit(&mut state, factor);
                return;
            }
            CameraAction::Reset => {
                fit.reset(&mut state);
                self.orbit_touches = Default::default();
            }
        }
        state.update_camera();
    }

    pub(super) fn bind_root_orbit_second_touch(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_pointer_down(cx.listener(|app, event: &PointerEvent, window, cx| {
            if app
                .orbit_touches
                .join_active(event.pointer_id, event.position)
            {
                window.capture_direct_pointer(event.pointer_id);
                cx.stop_propagation();
            }
        }))
        .on_pointer_move(cx.listener(|app, event: &PointerEvent, _, cx| {
            if app
                .orbit_touches
                .move_active(event.pointer_id, event.position)
            {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_pointer_up(cx.listener(Self::finish_orbit_touch))
        .on_pointer_cancel(cx.listener(Self::finish_orbit_touch))
    }

    fn finish_orbit_touch(&mut self, event: &PointerEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.orbit_touches.end(event.pointer_id) {
            cx.stop_propagation();
        }
    }

    pub(super) fn directivity_key_available(&self, event: &KeyDownEvent) -> bool {
        let modifiers = event.keystroke.modifiers;
        !modifiers.control
            && !modifiers.alt
            && !modifiers.platform
            && !self.display_open
            && self.options_menu_open.is_none()
            && !self.graph_dropdown_open
    }

    pub(super) fn bind_orbit_keyboard(
        &self,
        plot: OrbitPlot,
        scene: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = match plot {
            OrbitPlot::Surface => "Directivity surface",
            OrbitPlot::Globe => "Directivity globe",
        };
        let focus_color = cx.theme().accent;
        scene.track_focus(&self.directivity_focus)
            .tab_index(0)
            .role(Role::Group)
            .aria_label(label)
            .aria_description("Drag with one finger or left mouse button to rotate, drag with two fingers or right mouse button to pan, pinch or use Page Up and Page Down to zoom, or press Home to reset the view.")
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(move |style| style.border_color(focus_color))
            .on_key_down(cx.listener(move |app, event: &KeyDownEvent, _, cx| {
                if app.directivity_key_available(event)
                    && let Some(action) = camera_key(event.keystroke.key.as_str())
                {
                    app.adjust_camera(plot, action);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
    }

    pub(super) fn render_camera_toggle_row(&self, plot: OrbitPlot, cx: &mut Context<Self>) -> Div {
        let gap = px(cx.design().spacing.control_gap);
        let open = self.camera_controls_open;
        let toggle = Self::plot_control(
            "camera-controls",
            Button::new("camera-controls", "Camera")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary),
            if open {
                "Hide camera controls"
            } else {
                "Show camera controls"
            },
            cx,
            |app| app.camera_controls_open = !app.camera_controls_open,
        )
        .aria_expanded(open);
        let reset = Self::plot_control(
            "reset-camera-view",
            Button::new("reset-camera-view", "Reset view")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary),
            "Reset camera view",
            cx,
            move |app| app.adjust_camera(plot, CameraAction::Reset),
        );
        div().flex_none().flex().gap(gap).child(toggle).child(reset)
    }

    pub(super) fn render_camera_step_buttons(
        &self,
        plot: OrbitPlot,
        cx: &mut Context<Self>,
    ) -> Div {
        let gap = px(cx.design().spacing.control_gap);
        let step = ROTATION_STEP_DEGREES;
        let steps = [
            (
                "camera-left",
                "←",
                "Rotate left",
                CameraAction::Rotate(-step, 0.0),
            ),
            (
                "camera-right",
                "→",
                "Rotate right",
                CameraAction::Rotate(step, 0.0),
            ),
            ("camera-up", "↑", "Tilt up", CameraAction::Rotate(0.0, step)),
            (
                "camera-down",
                "↓",
                "Tilt down",
                CameraAction::Rotate(0.0, -step),
            ),
            (
                "camera-zoom-out",
                "−",
                "Zoom out",
                CameraAction::Zoom(1.0 / ZOOM_STEP),
            ),
            (
                "camera-zoom-in",
                "+",
                "Zoom in",
                CameraAction::Zoom(ZOOM_STEP),
            ),
        ];
        div()
            .flex_none()
            .max_w_full()
            .flex()
            .flex_wrap()
            .gap(gap)
            .children(steps.map(|(id, text, label, action)| {
                Self::plot_control(
                    id,
                    Button::new(id, text)
                        .size(ButtonSize::Md)
                        .variant(ButtonVariant::Secondary),
                    label,
                    cx,
                    move |app| app.adjust_camera(plot, action),
                )
            }))
    }

    pub(super) fn render_camera_controls(&self, plot: OrbitPlot, cx: &mut Context<Self>) -> Div {
        let gap = px(cx.design().spacing.control_gap);
        div()
            .flex_none()
            .max_w_full()
            .flex()
            .flex_wrap()
            .gap(gap)
            .child(self.render_camera_toggle_row(plot, cx))
            .when(self.camera_controls_open, |el| {
                el.child(self.render_camera_step_buttons(plot, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinch_zooms_without_rotating_and_leaves_the_remaining_finger_ready_to_drag() {
        let at = |x| point(px(x), px(100.0));
        let mut state = Surface3DState::new(5.0, 45.0, 30.0);
        let mut touches = OrbitTouches::with_contacts([Some((1, at(20.0))), Some((2, at(60.0)))]);
        let initial_angle = state.controls.azimuth;
        let initial_distance = state.controls.distance;

        assert!(touches.move_camera(2, at(70.0), &mut state));
        assert_eq!(state.controls.azimuth, initial_angle);
        assert_eq!(state.controls.distance, initial_distance / 1.25);

        assert!(touches.end(2));
        assert!(!touches.move_camera(2, at(80.0), &mut state));
        assert!(touches.move_camera(1, at(30.0), &mut state));
        assert_ne!(state.controls.azimuth, initial_angle);
        assert_eq!(state.controls.distance, initial_distance / 1.25);
    }

    #[test]
    fn two_finger_parallel_drag_pans_camera_target_without_rotating_or_zooming() {
        let mut state = Surface3DState::new(5.0, 45.0, 30.0);
        let mut touches = OrbitTouches::with_contacts([
            Some((1, point(px(100.0), px(100.0)))),
            Some((2, point(px(200.0), px(100.0)))),
        ]);
        let initial_azimuth = state.controls.azimuth;
        let initial_elevation = state.controls.elevation;
        let initial_distance = state.controls.distance;
        let initial_target = state.controls.target;

        // Move both fingers right by +40 px and down by +20 px (constant 100 px span).
        assert!(touches.move_camera_with_height(1, point(px(140.0), px(120.0)), &mut state, 400.0));
        assert!(touches.move_camera_with_height(2, point(px(240.0), px(120.0)), &mut state, 400.0));

        assert_eq!(state.controls.azimuth, initial_azimuth);
        assert_eq!(state.controls.elevation, initial_elevation);
        assert!((state.controls.distance - initial_distance).abs() < 1e-5);
        assert!((state.controls.target - initial_target).length() > 0.05);

        // Reset restores target back to the origin.
        let fit = OrbitFit::default();
        fit.reset(&mut state);
        assert!((state.controls.target - initial_target).length() < 1e-6);
    }
}
