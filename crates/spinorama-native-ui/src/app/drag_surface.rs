use super::SpinoramaApp;
use gpui::{Bounds, Context, Div, MouseButton, Pixels, Point, Stateful, canvas, prelude::*};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
pub(super) enum Phase {
    Start,
    Move,
    End,
}

/// Canvas and pointer positions use window coordinates, including the scroll offset.
pub(super) fn interactive(
    surface: Stateful<Div>,
    cx: &Context<SpinoramaApp>,
    handle: impl Fn(&mut SpinoramaApp, Phase, Option<u64>, Bounds<Pixels>, Point<Pixels>) -> bool
    + 'static,
) -> Stateful<Div> {
    let area = Rc::new(Cell::new(None));
    let bounds = area.clone();
    let handler = Rc::new(
        move |app: &mut SpinoramaApp, phase, contact, position, cx: &mut Context<SpinoramaApp>| {
            if bounds
                .get()
                .is_some_and(|area| handle(app, phase, contact, area, position))
            {
                cx.stop_propagation();
                cx.notify();
                true
            } else {
                false
            }
        },
    );
    let mouse_down = handler.clone();
    let mouse_move = handler.clone();
    let mouse_up = handler.clone();
    let mouse_out = handler.clone();
    let down = handler.clone();
    let moved = handler.clone();
    let up = handler.clone();
    surface
        .child(
            canvas(move |bounds, _, _| area.set(Some(bounds)), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, e: &gpui::MouseDownEvent, _, cx| {
                mouse_down(app, Phase::Start, None, e.position, cx);
            }),
        )
        .on_mouse_move(cx.listener(move |app, e: &gpui::MouseMoveEvent, _, cx| {
            if e.pressed_button == Some(MouseButton::Left) {
                mouse_move(app, Phase::Move, None, e.position, cx);
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |app, e: &gpui::MouseUpEvent, _, cx| {
                mouse_up(app, Phase::End, None, e.position, cx);
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |app, e: &gpui::MouseUpEvent, _, cx| {
                mouse_out(app, Phase::End, None, e.position, cx);
            }),
        )
        .on_pointer_down(cx.listener(move |app, e: &gpui::PointerEvent, window, cx| {
            if down(app, Phase::Start, Some(e.pointer_id), e.position, cx) {
                window.capture_direct_pointer(e.pointer_id);
            }
        }))
        .on_pointer_move(cx.listener(move |app, e: &gpui::PointerEvent, _, cx| {
            moved(app, Phase::Move, Some(e.pointer_id), e.position, cx);
        }))
        .on_pointer_up(cx.listener(move |app, e: &gpui::PointerEvent, _, cx| {
            up(app, Phase::End, Some(e.pointer_id), e.position, cx);
        }))
        .on_pointer_cancel(cx.listener(move |app, e: &gpui::PointerEvent, _, cx| {
            handler(app, Phase::End, Some(e.pointer_id), e.position, cx);
        }))
}
