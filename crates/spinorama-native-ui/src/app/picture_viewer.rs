// Rust guideline compliant 2026-10-09

use super::SpinoramaApp;
use crate::public_assets::PlotImage;
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Corners, Div, FocusHandle, Image, MouseButton, Pixels, Point, PointerEvent,
    Role, ScrollDelta, Size, Stateful, TouchPhase, canvas, div, point, px, size,
};
use gpui_ui_kit::Button;
use gpui_ui_kit::ButtonSize;
use gpui_ui_kit::theme::ThemeExt;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

// Allow small axis labels to fill the viewport even on narrow screens.
const MAX_SCALE: f32 = 8.0;
const ZOOM_STEP: f32 = 2.0;
// Arrow keys move one quarter of the viewport at a time.
const PAN_STEP: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    scale: f32,
    center: Point<f32>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scale: 1.0,
            center: point(0.5, 0.5),
        }
    }
}

#[derive(Clone, Copy)]
struct Field {
    viewport: Bounds<Pixels>,
    fitted: Size<Pixels>,
}

impl Field {
    fn fit(viewport: Bounds<Pixels>, image: Size<Pixels>) -> Option<Self> {
        if viewport.size.width <= Pixels::ZERO
            || viewport.size.height <= Pixels::ZERO
            || image.width <= Pixels::ZERO
            || image.height <= Pixels::ZERO
        {
            return None;
        }
        let fit = (viewport.size.width / image.width).min(viewport.size.height / image.height);
        Some(Self {
            viewport,
            fitted: image.map(|axis| axis * fit),
        })
    }

    fn image(self, view: View) -> Bounds<Pixels> {
        let scaled = self.fitted.map(|axis| axis * view.scale);
        let offset = |viewport: Pixels, image: Pixels, center: f32| {
            if image <= viewport {
                (viewport - image) * 0.5
            } else {
                (viewport * 0.5 - image * center).clamp(viewport - image, Pixels::ZERO)
            }
        };
        Bounds {
            origin: self.viewport.origin
                + point(
                    offset(self.viewport.size.width, scaled.width, view.center.x),
                    offset(self.viewport.size.height, scaled.height, view.center.y),
                ),
            size: scaled,
        }
    }

    fn pan(self, view: &mut View, delta: Point<Pixels>) {
        let image = self.image(*view);
        view.center = image_point(image, self.viewport.center() - delta);
        view.center = image_point(self.image(*view), self.viewport.center());
    }

    fn zoom(self, view: &mut View, anchor: Point<Pixels>, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let scale = (view.scale * factor).clamp(1.0, MAX_SCALE);
        if scale == view.scale {
            return;
        }
        if scale == 1.0 {
            *view = View::default();
            return;
        }
        let old = self.image(*view);
        let offset = self.viewport.center() - anchor;
        let at = image_point(old, anchor);
        let scaled = self.fitted.map(|axis| axis * scale);
        view.scale = scale;
        view.center = at + point(offset.x / scaled.width, offset.y / scaled.height);
        view.center = image_point(self.image(*view), self.viewport.center());
    }
}

fn image_point(image: Bounds<Pixels>, position: Point<Pixels>) -> Point<f32> {
    let offset = position - image.origin;
    point(offset.x / image.size.width, offset.y / image.size.height)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Contact {
    Mouse,
    Direct(u64),
}

#[derive(Clone, Copy)]
enum Move {
    Zoom(f32),
    Pan(f32, f32),
    Fit,
}

pub(super) struct PictureViewer {
    image: Arc<Image>,
    saved: bool,
    label: String,
    view: View,
    field: Rc<Cell<Option<Field>>>,
    drag: Option<(Contact, Point<Pixels>)>,
    pinching: bool,
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
}

impl PictureViewer {
    fn apply(&mut self, action: Move) -> bool {
        let old = self.view;
        match action {
            Move::Fit => self.view = View::default(),
            Move::Zoom(factor) => {
                if let Some(field) = self.field.get() {
                    field.zoom(&mut self.view, field.viewport.center(), factor);
                }
            }
            Move::Pan(x, y) => {
                if let Some(field) = self.field.get() {
                    field.pan(
                        &mut self.view,
                        point(
                            field.viewport.size.width * x,
                            field.viewport.size.height * y,
                        ),
                    );
                }
            }
        }
        self.view != old
    }

    fn begin_drag(&mut self, contact: Contact, at: Point<Pixels>) -> bool {
        if self.pinching
            || self.drag.is_some()
            || self.view.scale == 1.0
            || !self
                .field
                .get()
                .is_some_and(|field| field.viewport.contains(&at))
        {
            return false;
        }
        self.drag = Some((contact, at));
        true
    }

    fn move_drag(&mut self, contact: Contact, at: Point<Pixels>) -> bool {
        let Some((active, previous)) = self.drag.filter(|(active, _)| *active == contact) else {
            return false;
        };
        self.drag = Some((active, at));
        if let Some(field) = self.field.get() {
            field.pan(&mut self.view, at - previous);
        }
        true
    }

    fn end_drag(&mut self, contact: Contact) {
        if self.drag.is_some_and(|(active, _)| contact == active) {
            self.drag = None;
        }
    }

    pub(super) fn render(&self, cx: &mut Context<SpinoramaApp>) -> Stateful<Div> {
        let image = self.image.clone();
        let hit = self.field.clone();
        let view = self.view;
        let zoomed = view.scale > 1.0;
        let percentage = format!("{:.0}%", view.scale * 100.0);
        let theme = cx.theme();
        let figure = canvas(
            move |viewport, window, cx| {
                hit.set(None);
                let texture = image.clone().use_render_image(window, cx)?;
                let dimensions = texture.size(0).map(|pixels| px(pixels.0 as f32));
                let field = Field::fit(viewport, dimensions)?;
                hit.set(Some(field));
                Some((texture, field.image(view)))
            },
            |viewport, frame, window, _| {
                if let Some((texture, image)) = frame {
                    let _ =
                        window.paint_image(viewport, image, Corners::default(), texture, 0, false);
                }
            },
        )
        .size_full();

        let actions = [
            (
                "picture-viewer-zoom-in",
                "+",
                "Zoom in",
                Move::Zoom(ZOOM_STEP),
                view.scale < MAX_SCALE,
            ),
            (
                "picture-viewer-zoom-out",
                "−",
                "Zoom out",
                Move::Zoom(1.0 / ZOOM_STEP),
                zoomed,
            ),
            ("picture-viewer-fit", "Fit", "Fit image", Move::Fit, zoomed),
        ];
        div()
            .id("picture-viewer")
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                let action = match event.keystroke.key.as_str() {
                    "+" | "=" => Move::Zoom(ZOOM_STEP),
                    "-" => Move::Zoom(1.0 / ZOOM_STEP),
                    "0" => Move::Fit,
                    "left" => Move::Pan(PAN_STEP, 0.0),
                    "right" => Move::Pan(-PAN_STEP, 0.0),
                    "up" => Move::Pan(0.0, PAN_STEP),
                    "down" => Move::Pan(0.0, -PAN_STEP),
                    "escape" => {
                        app.close_picture_viewer(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                if let Some(viewer) = app.picture_viewer.as_mut() {
                    viewer.apply(action);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .bg(theme.surface)
                    .child(
                        div()
                            .id("picture-viewer-title")
                            .debug_selector(|| "picture-viewer-title".into())
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(self.label.clone())
                            .child(self.label.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(SpinoramaApp::plot_control_action(
                                "picture-viewer-done",
                                Button::new("picture-viewer-done", "Done"),
                                "Close plot image",
                                cx,
                                SpinoramaApp::close_picture_viewer,
                            ))
                            .children(actions.into_iter().map(
                                |(id, text, label, action, enabled)| {
                                    SpinoramaApp::plot_control_action(
                                        id,
                                        Button::new(id, text).disabled(!enabled),
                                        label,
                                        cx,
                                        move |app, _, _| {
                                            if let Some(viewer) = app.picture_viewer.as_mut() {
                                                viewer.apply(action);
                                            }
                                        },
                                    )
                                },
                            ))
                            .child(
                                div()
                                    .id("picture-viewer-scale")
                                    .role(Role::Status)
                                    .aria_label(format!("{percentage} zoom"))
                                    .child(percentage),
                            ),
                    ),
            )
            .child(
                self.bind_input(
                    div()
                        .id("picture-viewer-viewport")
                        .debug_selector(|| "picture-viewer-viewport".into())
                        .role(Role::Group)
                        .aria_label(if self.saved {
                            "Saved plot image"
                        } else {
                            "Published plot image"
                        })
                        .aria_description(
                            "Pinch or use the zoom buttons. Drag or use the arrow keys to pan.",
                        )
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(figure),
                    cx,
                ),
            )
    }

    fn bind_input(&self, figure: Stateful<Div>, cx: &mut Context<SpinoramaApp>) -> Stateful<Div> {
        let end = |app: &mut SpinoramaApp,
                   event: &PointerEvent,
                   _: &mut gpui::Window,
                   _: &mut Context<SpinoramaApp>| {
            if let Some(viewer) = app.picture_viewer.as_mut() {
                viewer.end_drag(Contact::Direct(event.pointer_id));
            }
        };
        figure
            .capture_pinch(cx.listener(|app, event: &gpui::PinchEvent, _, cx| {
                let Some(viewer) = app.picture_viewer.as_mut() else {
                    return;
                };
                let Some(field) = viewer.field.get() else {
                    return;
                };
                if !viewer.pinching && !field.viewport.contains(&event.position) {
                    return;
                }
                viewer.pinching = matches!(event.phase, TouchPhase::Started | TouchPhase::Moved);
                viewer.drag = None;
                if event.phase == TouchPhase::Moved {
                    field.zoom(&mut viewer.view, event.position, 1.0 + event.delta);
                    cx.notify();
                }
                cx.stop_propagation();
            }))
            .on_pointer_down(cx.listener(|app, event: &PointerEvent, window, _| {
                if let Some(viewer) = app.picture_viewer.as_mut()
                    && viewer.begin_drag(Contact::Direct(event.pointer_id), event.position)
                {
                    window.capture_direct_pointer(event.pointer_id);
                }
            }))
            .on_pointer_move(cx.listener(|app, event: &PointerEvent, _, cx| {
                if let Some(viewer) = app.picture_viewer.as_mut()
                    && viewer.move_drag(Contact::Direct(event.pointer_id), event.position)
                {
                    cx.notify();
                }
            }))
            .on_pointer_up(cx.listener(end))
            .on_pointer_cancel(cx.listener(end))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event: &gpui::MouseDownEvent, window, cx| {
                    if let Some(viewer) = app.picture_viewer.as_mut() {
                        viewer.begin_drag(Contact::Mouse, event.position);
                        window.focus(&viewer.focus, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|app, event: &gpui::MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left)
                    && let Some(viewer) = app.picture_viewer.as_mut()
                    && viewer.move_drag(Contact::Mouse, event.position)
                {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, _: &gpui::MouseUpEvent, _, _| {
                    if let Some(viewer) = app.picture_viewer.as_mut() {
                        viewer.end_drag(Contact::Mouse);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|app, _: &gpui::MouseUpEvent, _, _| {
                    if let Some(viewer) = app.picture_viewer.as_mut() {
                        viewer.end_drag(Contact::Mouse);
                    }
                }),
            )
            .on_scroll_wheel(cx.listener(|app, event: &gpui::ScrollWheelEvent, _, cx| {
                let Some(viewer) = app.picture_viewer.as_mut() else {
                    return;
                };
                if viewer.pinching || viewer.drag.is_some() || viewer.view.scale == 1.0 {
                    return;
                }
                if let (Some(field), ScrollDelta::Pixels(delta)) = (viewer.field.get(), event.delta)
                {
                    field.pan(&mut viewer.view, delta);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
    }
}

impl SpinoramaApp {
    pub(super) fn picture_zoom_button(
        id: &'static str,
        title: &str,
        plot: &PlotImage,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let title = title.to_owned();
        let image = plot.value.clone();
        let saved = plot.saved;
        let label = format!("Zoom image for {title}");
        Self::plot_control_action(
            id,
            Button::new(id, "Zoom image").size(ButtonSize::Sm),
            label,
            cx,
            move |app, window, cx| {
                app.open_picture_viewer(image.clone(), title.clone(), saved, window, cx);
            },
        )
    }

    pub(super) fn open_picture_viewer(
        &mut self,
        image: Arc<Image>,
        label: String,
        saved: bool,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        self.picture_viewer = Some(PictureViewer {
            image,
            saved,
            label,
            view: View::default(),
            field: Rc::new(Cell::new(None)),
            drag: None,
            pinching: false,
            focus: focus.clone(),
            return_focus: window.focused(cx),
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn close_picture_viewer(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(focus) = self
            .picture_viewer
            .take()
            .and_then(|viewer| viewer.return_focus)
        {
            window.focus(&focus, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_zoom_and_pan_stay_within_the_image_across_rotation() {
        let image_size = size(px(900.0), px(720.0));
        let portrait = Bounds::new(point(px(8.0), px(120.0)), size(px(390.0), px(600.0)));
        let field = Field::fit(portrait, image_size).unwrap();
        let mut view = View::default();
        let fitted = field.image(view);
        assert_eq!(fitted.size.width, portrait.size.width);
        assert_eq!(fitted.center(), portrait.center());

        let anchor = portrait.center() + point(px(65.0), px(26.0));
        let at = image_point(fitted, anchor);
        field.zoom(&mut view, anchor, 4.0);
        let zoomed = image_point(field.image(view), anchor);
        assert!((at.x - zoomed.x).abs() < 0.0001);
        assert!((at.y - zoomed.y).abs() < 0.0001);

        let landscape = Bounds::new(portrait.origin, size(px(720.0), px(260.0)));
        let rotated = Field::fit(landscape, image_size).unwrap();
        let center = image_point(rotated.image(view), landscape.center());
        assert!((center.x - view.center.x).abs() < 0.0001);
        assert!((center.y - view.center.y).abs() < 0.0001);

        rotated.pan(&mut view, point(px(10000.0), px(-10000.0)));
        let at_edge = rotated.image(view);
        assert!((at_edge.left() - landscape.left()).abs() < px(0.001));
        assert!((at_edge.bottom() - landscape.bottom()).abs() < px(0.001));
        rotated.zoom(&mut view, landscape.center(), 0.01);
        assert_eq!(view, View::default());
        assert_eq!(rotated.image(view).center(), landscape.center());
    }
}
