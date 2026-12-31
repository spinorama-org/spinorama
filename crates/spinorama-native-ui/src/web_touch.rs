//! Bridges browser touch `PointerEvent`s on `<canvas>` into GPUI
//! [`PlatformInput::Pointer`] and two-finger [`PlatformInput::Pinch`] events.
//!
//! `gpui_web` routes `pointerType == "touch"` exclusively into GPUI's
//! single-touch tap/scroll recognizer, which ignores additional fingers and
//! never dispatches `PointerEvent` or `PinchEvent`. Installing capture-phase
//! listeners on the WebGPU `<canvas>` lets interactive 3D and 2D views claim
//! direct multi-touch gestures (1-finger rotate, 2-finger pinch-to-zoom, and
//! 2-finger pan) via `window.capture_direct_pointer`, while unclaimed 1-finger
//! touches pass straight through to `gpui_web` for native taps, IME keyboard
//! focus, and momentum scrolling.

use gpui::{Pixels, Point, TouchPhase, point, px};

const MAX_ACTIVE_TOUCHES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActiveTouchPoint {
    pub id: i32,
    pub position: Point<Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PinchSample {
    pub position: Point<Pixels>,
    pub delta: f32,
    pub phase: TouchPhase,
}

/// Pure, testable multi-touch tracker driving WASM direct-pointer capture
/// and two-finger `PinchEvent` synthesis.
#[derive(Debug, Default)]
pub(crate) struct WebTouchTracker {
    active: [Option<ActiveTouchPoint>; MAX_ACTIVE_TOUCHES],
    direct_claimed: [Option<i32>; MAX_ACTIVE_TOUCHES],
    pinch_suppressed: [Option<i32>; MAX_ACTIVE_TOUCHES],
    pinching: bool,
    last_pinch_distance: f32,
}

impl WebTouchTracker {
    pub(crate) fn upsert_touch(&mut self, id: i32, position: Point<Pixels>) {
        for slot in self.active.iter_mut().flatten() {
            if slot.id == id {
                slot.position = position;
                return;
            }
        }
        if let Some(empty) = self.active.iter_mut().find(|slot| slot.is_none()) {
            *empty = Some(ActiveTouchPoint { id, position });
        } else {
            self.active[0] = Some(ActiveTouchPoint { id, position });
        }
    }

    pub(crate) fn remove_touch(&mut self, id: i32) {
        for slot in &mut self.active {
            if slot.is_some_and(|entry| entry.id == id) {
                *slot = None;
            }
        }
    }

    pub(crate) fn mark_direct_claimed(&mut self, id: i32) {
        if self.is_direct_claimed(id) {
            return;
        }
        if let Some(empty) = self.direct_claimed.iter_mut().find(|slot| slot.is_none()) {
            *empty = Some(id);
        }
    }

    pub(crate) fn is_direct_claimed(&self, id: i32) -> bool {
        self.direct_claimed.contains(&Some(id))
    }

    pub(crate) fn remove_direct_claimed(&mut self, id: i32) -> bool {
        let mut removed = false;
        for slot in &mut self.direct_claimed {
            if *slot == Some(id) {
                *slot = None;
                removed = true;
            }
        }
        removed
    }

    pub(crate) fn is_pinch_suppressed(&self, id: i32) -> bool {
        self.pinch_suppressed.contains(&Some(id))
    }

    pub(crate) fn remove_pinch_suppressed(&mut self, id: i32) -> bool {
        let mut removed = false;
        for slot in &mut self.pinch_suppressed {
            if *slot == Some(id) {
                *slot = None;
                removed = true;
            }
        }
        removed
    }

    pub(crate) fn active_count(&self) -> usize {
        self.active.iter().filter(|slot| slot.is_some()).count()
    }

    pub(crate) fn direct_claimed_count(&self) -> usize {
        self.direct_claimed
            .iter()
            .filter(|slot| slot.is_some())
            .count()
    }

    fn first_two_points(&self) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let mut iter = self.active.iter().flatten().map(|entry| entry.position);
        Some((iter.next()?, iter.next()?))
    }

    /// Collects active touch IDs not owned by `direct_claimed` and marks them
    /// as pinch-suppressed so their remaining moves/releases do not trigger a
    /// `gpui_web` tap or scroll after upgrading to a two-finger pinch.
    pub(crate) fn suppress_unclaimed_for_pinch(&mut self) -> Vec<i32> {
        let mut newly_suppressed = Vec::new();
        for id in self.active.iter().flatten().map(|entry| entry.id) {
            if !self.is_direct_claimed(id) && !self.is_pinch_suppressed(id) {
                if let Some(slot) = self.pinch_suppressed.iter_mut().find(|s| s.is_none()) {
                    *slot = Some(id);
                }
                newly_suppressed.push(id);
            }
        }
        newly_suppressed
    }

    /// Updates two-finger pinch synthesis when at least two fingers are down
    /// and fewer than two fingers are owned by a multi-pointer handler like
    /// `OrbitTouches` (which handles 2-finger pinch + 2-finger pan directly).
    pub(crate) fn update_pinch(&mut self) -> Option<PinchSample> {
        if self.active_count() < 2 || self.direct_claimed_count() >= 2 {
            return None;
        }
        let (first, second) = self.first_two_points()?;
        let dx = f32::from(second.x - first.x);
        let dy = f32::from(second.y - first.y);
        let distance = dx.hypot(dy);
        if distance <= f32::EPSILON {
            return None;
        }
        let midpoint = point(
            px((f32::from(first.x) + f32::from(second.x)) * 0.5),
            px((f32::from(first.y) + f32::from(second.y)) * 0.5),
        );
        if !self.pinching || self.last_pinch_distance <= f32::EPSILON {
            self.pinching = true;
            self.last_pinch_distance = distance;
            Some(PinchSample {
                position: midpoint,
                delta: 0.0,
                phase: TouchPhase::Started,
            })
        } else {
            let delta = distance / self.last_pinch_distance - 1.0;
            self.last_pinch_distance = distance;
            delta.is_finite().then_some(PinchSample {
                position: midpoint,
                delta,
                phase: TouchPhase::Moved,
            })
        }
    }

    pub(crate) fn end_pinch_if_needed(
        &mut self,
        fallback_pos: Point<Pixels>,
    ) -> Option<PinchSample> {
        if self.pinching && self.active_count() < 2 {
            self.pinching = false;
            self.last_pinch_distance = 0.0;
            Some(PinchSample {
                position: fallback_pos,
                delta: 0.0,
                phase: TouchPhase::Ended,
            })
        } else {
            None
        }
    }

    pub(crate) fn clear_if_idle(&mut self) {
        if self.active_count() == 0 {
            *self = Self::default();
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(target_family = "wasm")]
mod wasm {
    use super::WebTouchTracker;
    use gpui::{
        AnyWindowHandle, AppContext, AsyncApp, Context, Modifiers, PinchEvent, Pixels,
        PlatformInput, Point, PointerDevice, PointerEvent, PointerPhase, point, px,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};

    type DomClosure = Closure<dyn FnMut(JsValue)>;

    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
        static LISTENERS: RefCell<Vec<DomClosure>> = const { RefCell::new(Vec::new()) };
    }

    struct BridgeState {
        window_handle: AnyWindowHandle,
        async_cx: AsyncApp,
        canvas: web_sys::Element,
        cached_origin: (f64, f64),
        tracker: WebTouchTracker,
    }

    fn refresh_canvas_origin(state: &mut BridgeState) {
        let rect = state.canvas.get_bounding_client_rect();
        state.cached_origin = (rect.left(), rect.top());
    }

    fn pointer_id_u64(raw_id: i32) -> u64 {
        u64::from(u32::from_ne_bytes(raw_id.to_ne_bytes()))
    }

    fn canvas_position(origin: (f64, f64), event: &web_sys::PointerEvent) -> Point<Pixels> {
        let x = (f64::from(event.client_x()) - origin.0) as f32;
        let y = (f64::from(event.client_y()) - origin.1) as f32;
        point(px(x), px(y))
    }

    fn pointer_modifiers(event: &web_sys::PointerEvent) -> Modifiers {
        Modifiers {
            control: event.ctrl_key(),
            alt: event.alt_key(),
            shift: event.shift_key(),
            platform: event.meta_key(),
            function: false,
        }
    }

    fn pointer_pressure(event: &web_sys::PointerEvent) -> Option<f32> {
        let p = event.pressure();
        (p.is_finite() && p > 0.0).then(|| p.clamp(0.0, 1.0))
    }

    fn timestamp_ns(event: &web_sys::PointerEvent) -> u64 {
        let ms = event.time_stamp();
        if ms.is_finite() && ms >= 0.0 {
            (ms * 1_000_000.0).min(u64::MAX as f64) as u64
        } else {
            0
        }
    }

    fn consume_dom_event(event: &web_sys::Event) {
        if event.cancelable() {
            event.prevent_default();
        }
        event.stop_immediate_propagation();
    }

    fn dispatch_to_gpui(
        state: &mut BridgeState,
        input: PlatformInput,
    ) -> gpui::DispatchEventResult {
        let handle = state.window_handle;
        state
            .async_cx
            .update_window(handle, |_, window, cx| window.dispatch_event(input, cx))
            .unwrap_or_default()
    }

    fn attach_capture_listener(
        target: &web_sys::EventTarget,
        event_name: &'static str,
        handler: impl FnMut(JsValue) + 'static,
    ) {
        let closure = Closure::<dyn FnMut(JsValue)>::new(handler);
        let _ = target.add_event_listener_with_callback_and_bool(
            event_name,
            closure.as_ref().unchecked_ref(),
            true,
        );
        LISTENERS.with(|list| list.borrow_mut().push(closure));
    }

    pub(crate) fn ensure_installed<V: 'static>(
        window_handle: AnyWindowHandle,
        cx: &mut Context<V>,
    ) {
        if INSTALLED.with(Cell::get) {
            return;
        }
        let Some(browser_window) = web_sys::window() else {
            return;
        };
        let Some(document) = browser_window.document() else {
            return;
        };
        let Ok(Some(canvas)) = document.query_selector("canvas") else {
            return;
        };
        INSTALLED.with(|flag| flag.set(true));

        let initial_rect = canvas.get_bounding_client_rect();
        let shared = Rc::new(RefCell::new(BridgeState {
            window_handle,
            async_cx: cx.to_async(),
            canvas: canvas.clone(),
            cached_origin: (initial_rect.left(), initial_rect.top()),
            tracker: WebTouchTracker::default(),
        }));
        let canvas_target: &web_sys::EventTarget = canvas.as_ref();

        // Pointer Down (capture phase, runs before gpui_web's target listener).
        {
            let shared = Rc::clone(&shared);
            attach_capture_listener(canvas_target, "pointerdown", move |raw| {
                let Ok(event) = raw.dyn_into::<web_sys::PointerEvent>() else {
                    return;
                };
                if event.pointer_type() != "touch" {
                    return;
                }
                let raw_id = event.pointer_id();
                let position = {
                    let mut state = shared.borrow_mut();
                    refresh_canvas_origin(&mut state);
                    canvas_position(state.cached_origin, &event)
                };
                let modifiers = pointer_modifiers(&event);
                let gpui_event = PlatformInput::Pointer(PointerEvent {
                    phase: PointerPhase::Down,
                    device: PointerDevice::Touch,
                    pointer_id: pointer_id_u64(raw_id),
                    timestamp_ns: timestamp_ns(&event),
                    position,
                    pressure: pointer_pressure(&event),
                    buttons: Vec::new(),
                    modifiers,
                });

                let mut state = shared.borrow_mut();
                state.tracker.upsert_touch(raw_id, position);
                let result = dispatch_to_gpui(&mut state, gpui_event);
                if result.direct_pointer_captured {
                    state.tracker.mark_direct_claimed(raw_id);
                    let _ = state.canvas.set_pointer_capture(raw_id);
                    consume_dom_event(event.as_ref());
                    return;
                }

                // Two-finger pinch fallback for views using `.capture_pinch(...)`
                // rather than two-slot `capture_direct_pointer`.
                if let Some(pinch) = state.tracker.update_pinch() {
                    for unclaimed_id in state.tracker.suppress_unclaimed_for_pinch() {
                        // Releasing pointer capture makes the browser emit
                        // `lostpointercapture`, which cancels gpui_web's 1-finger
                        // tap/scroll recognizer cleanly.
                        let _ = state.canvas.release_pointer_capture(unclaimed_id);
                    }
                    let _ = dispatch_to_gpui(
                        &mut state,
                        PlatformInput::Pinch(PinchEvent {
                            position: pinch.position,
                            delta: pinch.delta,
                            modifiers,
                            phase: pinch.phase,
                        }),
                    );
                    consume_dom_event(event.as_ref());
                } else if state.tracker.direct_claimed_count() > 0 {
                    // Do not start a background scroll while another finger owns
                    // a direct-captured 3D/2D manipulation.
                    consume_dom_event(event.as_ref());
                }
            });
        }

        // Pointer Move (capture phase).
        {
            let shared = Rc::clone(&shared);
            attach_capture_listener(canvas_target, "pointermove", move |raw| {
                let Ok(event) = raw.dyn_into::<web_sys::PointerEvent>() else {
                    return;
                };
                if event.pointer_type() != "touch" {
                    return;
                }
                let raw_id = event.pointer_id();
                let modifiers = pointer_modifiers(&event);
                let mut state = shared.borrow_mut();
                let position = canvas_position(state.cached_origin, &event);
                state.tracker.upsert_touch(raw_id, position);

                if let Some(pinch) = state.tracker.update_pinch() {
                    for unclaimed_id in state.tracker.suppress_unclaimed_for_pinch() {
                        let _ = state.canvas.release_pointer_capture(unclaimed_id);
                    }
                    let _ = dispatch_to_gpui(
                        &mut state,
                        PlatformInput::Pinch(PinchEvent {
                            position: pinch.position,
                            delta: pinch.delta,
                            modifiers,
                            phase: pinch.phase,
                        }),
                    );
                    consume_dom_event(event.as_ref());
                    return;
                }

                let gpui_event = PlatformInput::Pointer(PointerEvent {
                    phase: PointerPhase::Move,
                    device: PointerDevice::Touch,
                    pointer_id: pointer_id_u64(raw_id),
                    timestamp_ns: timestamp_ns(&event),
                    position,
                    pressure: pointer_pressure(&event),
                    buttons: Vec::new(),
                    modifiers,
                });
                let _ = dispatch_to_gpui(&mut state, gpui_event);
                if state.tracker.is_direct_claimed(raw_id)
                    || state.tracker.is_pinch_suppressed(raw_id)
                {
                    consume_dom_event(event.as_ref());
                }
            });
        }

        // Pointer Up & Cancel (capture phase).
        for (dom_name, gpui_phase) in [
            ("pointerup", PointerPhase::Up),
            ("pointercancel", PointerPhase::Cancel),
        ] {
            let shared = Rc::clone(&shared);
            attach_capture_listener(canvas_target, dom_name, move |raw| {
                let Ok(event) = raw.dyn_into::<web_sys::PointerEvent>() else {
                    return;
                };
                if event.pointer_type() != "touch" {
                    return;
                }
                let raw_id = event.pointer_id();
                let modifiers = pointer_modifiers(&event);
                let mut state = shared.borrow_mut();
                let position = canvas_position(state.cached_origin, &event);
                state.tracker.remove_touch(raw_id);

                if let Some(ended_pinch) = state.tracker.end_pinch_if_needed(position) {
                    let _ = dispatch_to_gpui(
                        &mut state,
                        PlatformInput::Pinch(PinchEvent {
                            position: ended_pinch.position,
                            delta: ended_pinch.delta,
                            modifiers,
                            phase: ended_pinch.phase,
                        }),
                    );
                }

                let gpui_event = PlatformInput::Pointer(PointerEvent {
                    phase: gpui_phase,
                    device: PointerDevice::Touch,
                    pointer_id: pointer_id_u64(raw_id),
                    timestamp_ns: timestamp_ns(&event),
                    position,
                    pressure: None,
                    buttons: Vec::new(),
                    modifiers,
                });
                let _ = dispatch_to_gpui(&mut state, gpui_event);

                let was_claimed = state.tracker.remove_direct_claimed(raw_id);
                let was_suppressed = state.tracker.remove_pinch_suppressed(raw_id);
                if was_claimed {
                    let _ = state.canvas.release_pointer_capture(raw_id);
                }
                state.tracker.clear_if_idle();
                if was_claimed || was_suppressed {
                    consume_dom_event(event.as_ref());
                }
            });
        }

        // Refresh cached canvas origin on viewport resize/scroll so pointermove avoids layout reflows.
        {
            let window_target: &web_sys::EventTarget = browser_window.as_ref();
            for ev in ["resize", "scroll"] {
                let shared = Rc::clone(&shared);
                attach_capture_listener(window_target, ev, move |_| {
                    let mut state = shared.borrow_mut();
                    refresh_canvas_origin(&mut state);
                });
            }
        }

        // Clear all tracked touches if the browser window loses focus mid-gesture.
        {
            let shared = Rc::clone(&shared);
            let window_target: &web_sys::EventTarget = browser_window.as_ref();
            attach_capture_listener(window_target, "blur", move |_| {
                shared.borrow_mut().tracker.reset();
            });
        }
    }
}

#[cfg(target_family = "wasm")]
pub(crate) use wasm::ensure_installed;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_direct_claimed_touches_bypass_pinch_synthesis_so_orbit_handles_pan_and_zoom() {
        let mut tracker = WebTouchTracker::default();
        tracker.upsert_touch(1, point(px(100.0), px(100.0)));
        tracker.mark_direct_claimed(1);
        tracker.upsert_touch(2, point(px(200.0), px(100.0)));
        tracker.mark_direct_claimed(2);

        assert_eq!(tracker.active_count(), 2);
        assert_eq!(tracker.direct_claimed_count(), 2);
        assert!(tracker.update_pinch().is_none());

        assert!(tracker.remove_direct_claimed(1));
        assert!(!tracker.remove_direct_claimed(99));
        tracker.reset();
        assert_eq!(tracker.active_count(), 0);
        assert_eq!(tracker.direct_claimed_count(), 0);
    }

    #[test]
    fn unclaimed_two_finger_gesture_synthesizes_pinch_started_moved_and_ended() {
        let mut tracker = WebTouchTracker::default();
        tracker.upsert_touch(10, point(px(100.0), px(200.0)));
        tracker.upsert_touch(11, point(px(200.0), px(200.0)));

        let started = tracker.update_pinch().expect("pinch started");
        assert_eq!(started.phase, TouchPhase::Started);
        assert_eq!(started.position, point(px(150.0), px(200.0)));
        assert_eq!(started.delta, 0.0);
        assert_eq!(tracker.suppress_unclaimed_for_pinch(), vec![10, 11]);

        tracker.upsert_touch(11, point(px(250.0), px(200.0)));
        let moved = tracker.update_pinch().expect("pinch moved");
        assert_eq!(moved.phase, TouchPhase::Moved);
        assert!((moved.delta - 0.5).abs() < 1e-6);

        tracker.remove_touch(11);
        let ended = tracker
            .end_pinch_if_needed(point(px(250.0), px(200.0)))
            .expect("pinch ended");
        assert_eq!(ended.phase, TouchPhase::Ended);
        assert!(tracker.is_pinch_suppressed(10));

        tracker.remove_touch(10);
        assert!(tracker.remove_pinch_suppressed(10));
        tracker.clear_if_idle();
        assert_eq!(tracker.active_count(), 0);
    }
}
