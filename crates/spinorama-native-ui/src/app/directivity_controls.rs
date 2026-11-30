// Rust guideline compliant 2026-10-09

use super::SpinoramaApp;
use d3rs::gpu3d::Surface3DState;
use gpui::prelude::*;
use gpui::{
    Context, Div, KeyDownEvent, Pixels, Point, PointerEvent, Role, Stateful, Window, div, px,
};
use gpui_design::DesignExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant, theme::ThemeExt};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, rc::Rc};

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
        state.last_mouse = None;
    }
}

#[derive(Clone, Copy)]
pub(super) enum OrbitPlot {
    Surface,
    Globe,
}

#[derive(Default)]
pub(super) struct OrbitTouches([Option<(u64, Point<Pixels>)>; 2]);

impl OrbitTouches {
    pub(super) fn is_active(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    fn span(&self) -> Option<f32> {
        let [Some((_, first)), Some((_, second))] = self.0 else {
            return None;
        };
        let delta = second - first;
        Some(f32::from(delta.x).hypot(f32::from(delta.y)))
    }

    fn position_mut(&mut self, id: u64) -> Option<&mut Option<(u64, Point<Pixels>)>> {
        self.0
            .iter_mut()
            .find(|slot| slot.is_some_and(|(pointer, _)| pointer == id))
    }

    fn move_camera(
        &mut self,
        id: u64,
        position: Point<Pixels>,
        state: &mut Surface3DState,
    ) -> bool {
        let previous_span = self.span();
        let Some(Some((_, last))) = self.position_mut(id) else {
            return false;
        };
        let from = std::mem::replace(last, position);
        if let (Some(before), Some(after)) = (previous_span, self.span()) {
            zoom_orbit(state, after / before);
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

    pub(super) fn bind_orbit_touches(
        &self,
        plot: OrbitPlot,
        scene: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        scene
            .on_pointer_down(cx.listener(|app, event: &PointerEvent, window, cx| {
                if let Some(slot) = app.orbit_touches.0.iter_mut().find(|slot| slot.is_none()) {
                    *slot = Some((event.pointer_id, event.position));
                    // Android converts unclaimed drags to scroll events.
                    window.capture_direct_pointer(event.pointer_id);
                    window.focus(&app.directivity_focus, cx);
                    cx.stop_propagation();
                }
            }))
            .on_pointer_move(cx.listener(move |app, event: &PointerEvent, _, cx| {
                let orbit = match plot {
                    OrbitPlot::Surface => &app.surface_state,
                    OrbitPlot::Globe => &app.sphere_state,
                };
                if app.orbit_touches.move_camera(
                    event.pointer_id,
                    event.position,
                    &mut orbit.borrow_mut(),
                ) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_pointer_up(cx.listener(Self::finish_orbit_touch))
            .on_pointer_cancel(cx.listener(Self::finish_orbit_touch))
    }

    fn finish_orbit_touch(&mut self, event: &PointerEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(slot) = self.orbit_touches.position_mut(event.pointer_id) {
            *slot = None;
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
            .aria_description("Drag or use arrow keys to rotate. Use Page Up and Page Down to zoom, or Home to reset the view.")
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

    pub(super) fn render_camera_controls(&self, plot: OrbitPlot, cx: &mut Context<Self>) -> Div {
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
            .child(div().flex().gap(gap).child(toggle).child(reset))
            .when(open, |el| {
                el.child(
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
                        })),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn a_pinch_zooms_without_rotating_and_leaves_the_remaining_finger_ready_to_drag() {
        let at = |x| point(px(x), px(100.0));
        let mut state = Surface3DState::new(5.0, 45.0, 30.0);
        let mut touches = OrbitTouches([Some((1, at(20.0))), Some((2, at(60.0)))]);
        let initial_angle = state.controls.azimuth;
        let initial_distance = state.controls.distance;

        assert!(touches.move_camera(2, at(70.0), &mut state));
        assert_eq!(state.controls.azimuth, initial_angle);
        assert_eq!(state.controls.distance, initial_distance / 1.25);

        *touches.position_mut(2).unwrap() = None;
        assert!(!touches.move_camera(2, at(80.0), &mut state));
        assert!(touches.move_camera(1, at(30.0), &mut state));
        assert_ne!(state.controls.azimuth, initial_angle);
        assert_eq!(state.controls.distance, initial_distance / 1.25);
    }
}
