use super::{SpinoramaApp, navigation::Page};
use crate::render::{
    FrequencyCursor, FrequencyDomains, frequency_domains, primary_frequency_title,
    render_frequency_chart, render_generic_freq_chart, secondary_frequency_title,
};
use crate::types::inspection::{FrequencyViewport, InspectionSession, Probe};
use crate::types::{
    Annotation, GenericTrace, GraphDef, GraphDisplayOptions, GraphRenderer, LoadState, PlotData,
    PlotSection, TraceKind, TraceMode,
};
use gpui::prelude::*;
use gpui::{
    AccessibleAction, Bounds, Context, Div, FocusHandle, MouseButton, Pixels, Point, Role,
    ScrollDelta, ScrollHandle, SharedString, Stateful, TouchPhase, Window, div, px,
};
use gpui_design::DesignExt;
use gpui_ui_kit::theme::ThemeExt;
use gpui_ui_kit::{Button, ButtonSize, ButtonVariant};
use std::{cell::Cell, collections::HashSet, rc::Rc};

// Move one percent of the visible axis so the controls get finer when zoomed.
const CURSOR_STEP: f64 = 0.01;
const VALUES_HEADER_HEIGHT: f32 = 40.0;

pub(super) fn scrollable_plot_list(list: Stateful<Div>, scroll: &ScrollHandle) -> Stateful<Div> {
    accessible_plot_list(list.overflow_y_scroll().track_scroll(scroll), scroll)
}

pub(super) fn accessible_plot_list(list: Stateful<Div>, scroll: &ScrollHandle) -> Stateful<Div> {
    let forward = scroll.clone();
    let backward = scroll.clone();
    list.role(Role::List)
        // The mobile hosts dispatch scroll forward/back through these actions.
        .on_a11y_action(AccessibleAction::Increment, move |_, window, _| {
            scroll_plot_page(&forward, true, window);
        })
        .on_a11y_action(AccessibleAction::Decrement, move |_, window, _| {
            scroll_plot_page(&backward, false, window);
        })
}

pub(super) fn scroll_plot_page(scroll: &ScrollHandle, forward: bool, window: &mut Window) {
    let page = scroll.bounds().size.height;
    let start = scroll.offset();
    let mut end = start;
    end.y = (start.y + if forward { -page } else { page }).clamp(-scroll.max_offset().y, px(0.0));
    if end != start {
        scroll.set_offset(end);
        window.refresh();
    }
}

pub(super) struct ChartNote<'a> {
    annotation: &'a Annotation,
    axis_title: &'a str,
    source: Option<&'a str>,
}

pub(super) fn has_chart_notes(annotations: &[Annotation]) -> bool {
    annotations.iter().any(|note| !note.text.trim().is_empty())
}

pub(super) fn chart_notes<'a>(
    annotations: &'a [Annotation],
    axes: [&'a str; 2],
    source: Option<&'a str>,
) -> impl Iterator<Item = ChartNote<'a>> {
    annotations
        .iter()
        .filter(|note| !note.text.trim().is_empty())
        .map(move |annotation| ChartNote {
            annotation,
            axis_title: axes[usize::from(annotation.secondary_axis)],
            source,
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Contact {
    Mouse,
    Touch(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FrequencyField {
    Primary,
    Secondary,
}

#[derive(Clone, Copy)]
struct Drag {
    contact: Contact,
    field: FrequencyField,
    last: Point<Pixels>,
    moved: bool,
    pan: bool,
}

pub(super) struct FrequencyReading<'a> {
    name: &'a str,
    axis_title: &'a str,
    sample: Option<(f64, ReadingSource)>,
}

enum ReadingSource {
    Sample,
    Interpolated,
    Reference,
    ExtendedReference,
}

impl ReadingSource {
    fn label(self) -> &'static str {
        match self {
            Self::Sample => "Sample",
            Self::Interpolated => "Interpolated",
            Self::Reference => "Reference",
            Self::ExtendedReference => "Extended reference",
        }
    }
}

impl<'a> FrequencyReading<'a> {
    pub(super) fn measurement(
        name: &'a str,
        axis_title: &'a str,
        sample: Option<(f64, bool)>,
    ) -> Self {
        let sample = sample.map(|(value, exact)| {
            (
                value,
                if exact {
                    ReadingSource::Sample
                } else {
                    ReadingSource::Interpolated
                },
            )
        });
        Self {
            name,
            axis_title,
            sample,
        }
    }
}

impl FrequencyViewport {
    fn scale(self, frequency: f64) -> f64 {
        if self.logarithmic {
            frequency.ln()
        } else {
            frequency
        }
    }

    fn unscale(self, position: f64) -> f64 {
        if self.logarithmic {
            position.exp()
        } else {
            position
        }
    }

    fn frequency_at(self, fraction: f64) -> f64 {
        let (low, high) = self.visible;
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction == 0.0 || fraction == 1.0 {
            return if fraction == 0.0 { low } else { high };
        }
        let left = self.scale(low);
        self.unscale(left + (self.scale(high) - left) * fraction)
            .clamp(low, high)
    }

    fn fraction_at(self, frequency: f64) -> f64 {
        let left = self.scale(self.visible.0);
        (self.scale(frequency) - left) / (self.scale(self.visible.1) - left)
    }

    fn clamped_range(self, start: f64, span: f64) -> (f64, f64) {
        let min = self.scale(self.original.0);
        let max = self.scale(self.original.1);
        let upper = max - span;
        if upper <= min {
            return self.original;
        }
        let start = start.clamp(min, upper);
        (
            if start == min {
                self.original.0
            } else {
                self.unscale(start)
            },
            if start == upper {
                self.original.1
            } else {
                self.unscale(start + span)
            },
        )
    }
}

pub(super) struct FrequencyInspection {
    pub(super) bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus: FocusHandle,
    secondary_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    secondary_focus: FocusHandle,
    probe: Option<Probe>,
    notes_open: bool,
    drag: Option<Drag>,
    suppress_touch_scroll: bool,
    last_touch_tap: Option<(f64, Point<Pixels>)>,
    generic_viewport: Cell<Option<FrequencyViewport>>,
    pub(super) values_scroll: ScrollHandle,
}

fn monotonic_ms() -> f64 {
    #[cfg(target_family = "wasm")]
    {
        web_sys::window()
            .and_then(|window| window.performance())
            .map_or(0.0, |perf| perf.now())
    }
    #[cfg(not(target_family = "wasm"))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
            * 1000.0
    }
}

impl FrequencyInspection {
    pub(super) fn new(cx: &mut Context<SpinoramaApp>) -> Self {
        Self {
            bounds: Rc::new(Cell::new(None)),
            focus: cx.focus_handle(),
            secondary_bounds: Rc::new(Cell::new(None)),
            secondary_focus: cx.focus_handle(),
            probe: None,
            notes_open: false,
            drag: None,
            suppress_touch_scroll: false,
            last_touch_tap: None,
            generic_viewport: Cell::new(None),
            values_scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn reset(&mut self) {
        self.probe = None;
        self.notes_open = false;
        self.drag = None;
        self.suppress_touch_scroll = false;
        self.last_touch_tap = None;
        self.values_scroll.set_offset(Point::default());
    }

    pub(super) fn reset_view(&mut self) {
        self.reset();
        self.generic_viewport.set(None);
        self.bounds.set(None);
        self.secondary_bounds.set(None);
    }

    #[cfg(any(target_os = "android", target_os = "ios", test))]
    pub(super) fn session(&self) -> InspectionSession {
        InspectionSession {
            probe: self.probe,
            viewport: self.generic_viewport.get(),
        }
    }

    pub(super) fn restore(&mut self, session: InspectionSession) {
        self.notes_open = false;
        self.probe = session.probe.filter(|probe| probe.frequency.is_finite());
        self.generic_viewport.set(session.viewport.filter(|view| {
            let (low, high) = view.visible;
            low.is_finite()
                && high.is_finite()
                && low < high
                && low >= view.original.0
                && high <= view.original.1
                && (!view.logarithmic || low > 0.0)
        }));
    }

    pub(super) fn set_cursor(&mut self, frequency: f64) {
        let values_open = self.probe.is_some_and(|probe| probe.values_open);
        self.probe = Some(Probe {
            frequency,
            values_open,
        });
    }

    #[cfg(all(target_os = "macos", feature = "capture-bench"))]
    pub(super) fn capture_values_at(&mut self, frequency: f64) {
        self.probe = Some(Probe {
            frequency,
            values_open: true,
        });
    }

    pub(super) fn clear_plot_fields(&mut self) {
        self.bounds.set(None);
        self.secondary_bounds.set(None);
        self.drag = None;
        self.suppress_touch_scroll = false;
    }

    pub(super) fn set_notes_open(&mut self, open: bool) {
        self.notes_open = open;
        if open && let Some(probe) = &mut self.probe {
            probe.values_open = false;
        }
        self.clear_plot_fields();
    }

    pub(super) fn bounds_for(&self, field: FrequencyField) -> &Rc<Cell<Option<Bounds<Pixels>>>> {
        match field {
            FrequencyField::Primary => &self.bounds,
            FrequencyField::Secondary => &self.secondary_bounds,
        }
    }

    fn focus_for(&self, field: FrequencyField) -> &FocusHandle {
        match field {
            FrequencyField::Primary => &self.focus,
            FrequencyField::Secondary => &self.secondary_focus,
        }
    }

    pub(super) fn generic_frequency_range(&self, domains: FrequencyDomains) -> Option<(f64, f64)> {
        let (low, high) = domains.x;
        if !low.is_finite() || !high.is_finite() || low >= high || (domains.log_x && low <= 0.0) {
            self.generic_viewport.set(None);
            self.bounds.set(None);
            self.secondary_bounds.set(None);
            return None;
        }
        if let Some(view) = self.generic_viewport.get()
            && view.original == domains.x
            && view.logarithmic == domains.log_x
        {
            return Some(view.visible);
        }
        self.generic_viewport.set(Some(FrequencyViewport {
            original: domains.x,
            visible: domains.x,
            logarithmic: domains.log_x,
        }));
        Some(domains.x)
    }
}

impl SpinoramaApp {
    fn active_inspection(&self) -> &FrequencyInspection {
        match self.page {
            Page::Compare => &self.compare.inspection,
            Page::HeadphoneDetail => &self.headphones.inspection,
            _ => &self.frequency_inspection,
        }
    }

    pub(super) fn active_inspection_mut(&mut self) -> &mut FrequencyInspection {
        match self.page {
            Page::Compare => &mut self.compare.inspection,
            Page::HeadphoneDetail => &mut self.headphones.inspection,
            _ => &mut self.frequency_inspection,
        }
    }

    pub(super) fn inspection_available(&self) -> bool {
        self.supports_frequency_inspection()
            || self.comparison_interactive()
            || self.headphone_frequency_active()
    }

    fn uses_data_viewport(&self) -> bool {
        matches!(self.page, Page::Compare | Page::HeadphoneDetail)
            || self.current_section == PlotSection::FrequencyChart
    }

    pub(super) fn reset_active_frequency_view(&mut self) {
        match self.page {
            Page::Compare => self.compare.inspection.reset_view(),
            Page::HeadphoneDetail => self.headphones.reset_plot_view(),
            _ => self.reset_plot_view(),
        }
    }

    pub(super) fn chart_notes_open(&self) -> bool {
        self.active_inspection().notes_open
    }

    pub(super) fn supports_frequency_inspection(&self) -> bool {
        self.page == Page::Speaker
            && self.speaker_section.is_single_graph()
            && !self.chart_only
            && match self.current_section {
                PlotSection::CEA2034 | PlotSection::HorizontalSPL | PlotSection::VerticalSPL => {
                    self.base_plot_ready()
                }
                PlotSection::FrequencyChart => {
                    self.generic_load_state == LoadState::Loaded
                        && matches!(
                            self.current_graph().renderer,
                            GraphRenderer::FrequencyChart | GraphRenderer::Directivity
                        )
                        && self.generic_plot.as_ref().is_some_and(|plot| {
                            plot.layout.subplots.is_empty()
                                && (plot.logarithmic_x()
                                    || plot.layout.x_axis.title.is_empty()
                                    || plot.layout.x_axis.title.contains("Hz"))
                                && plot
                                    .traces
                                    .iter()
                                    .any(|trace| trace.kind == TraceKind::Scatter)
                        })
                }
                _ => false,
            }
    }

    fn frequency_viewport(&self) -> Option<FrequencyViewport> {
        if self.uses_data_viewport() {
            return self.active_inspection().generic_viewport.get();
        }
        Some(FrequencyViewport {
            original: self.freq_spl_zoom.original_x_domain(),
            visible: self.freq_spl_zoom.x_domain(),
            logarithmic: true,
        })
    }

    pub(super) fn visible_frequency_range(&self) -> Option<(f64, f64)> {
        self.frequency_viewport().map(|view| view.visible)
    }

    fn set_frequency_range(&mut self, (low, high): (f64, f64)) {
        if self.uses_data_viewport() {
            let viewport = &self.active_inspection().generic_viewport;
            if let Some(mut view) = viewport.get() {
                view.visible = (low, high);
                viewport.set(Some(view));
            }
        } else {
            let (bottom, top) = self.freq_spl_zoom.y_domain();
            self.freq_spl_zoom.set_viewport(low, high, bottom, top);
        }
    }

    pub(super) fn zoom_frequency(&mut self, anchor: f64, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 || factor == 1.0 {
            return;
        }
        let Some(view) = self.frequency_viewport() else {
            return;
        };
        let low = view.scale(view.visible.0);
        let span = view.scale(view.visible.1) - low;
        let max_span = view.scale(view.original.1) - view.scale(view.original.0);
        // Keep enough of the frequency range in view to inspect adjacent samples.
        let next_span = (span / factor).clamp(max_span / 32.0, max_span);
        self.set_frequency_range(view.clamped_range(low + (span - next_span) * anchor, next_span));
    }

    pub(super) fn active_frequency_cursor(&self) -> Option<f64> {
        if !self.inspection_available() {
            return None;
        }
        let (lo, hi) = self.frequency_viewport()?.visible;
        self.active_inspection()
            .probe
            .map(|probe| probe.frequency.clamp(lo, hi))
    }

    pub(super) fn frequency_values_open(&self) -> bool {
        self.inspection_available()
            && self
                .active_inspection()
                .probe
                .is_some_and(|probe| probe.values_open)
    }

    pub(super) fn select_frequency(&mut self, fraction: f64) {
        let Some(view) = self.frequency_viewport() else {
            return;
        };
        self.active_inspection_mut()
            .set_cursor(view.frequency_at(fraction));
    }

    pub(super) fn step_frequency_cursor(&mut self, step: f64) {
        if let (Some(view), Some(frequency)) =
            (self.frequency_viewport(), self.active_frequency_cursor())
        {
            self.select_frequency(view.fraction_at(frequency) + step);
        }
    }

    fn begin_frequency_drag(&mut self, contact: Contact, position: Point<Pixels>) -> bool {
        let hit = self.frequency_field_at(position);
        let pan = self.active_inspection().probe.is_none()
            && self
                .frequency_viewport()
                .is_some_and(|view| view.visible != view.original);
        let inspection = self.active_inspection_mut();
        if matches!(contact, Contact::Touch(_)) {
            // The main speaker page scrolls, so a touch only captures
            // after the horizontal-drag threshold below is crossed.
            inspection.suppress_touch_scroll = false;
        }
        inspection.drag = hit.map(|(field, _)| Drag {
            contact,
            field,
            last: position,
            moved: false,
            pan,
        });
        hit.is_some()
    }

    fn frequency_bounds(&self, field: FrequencyField) -> Option<Bounds<Pixels>> {
        if !self.inspection_available()
            || self.frequency_values_open()
            || self.display_open
            || self.graph_dropdown_open
            || self.options_menu_open.is_some()
        {
            return None;
        }
        self.active_inspection().bounds_for(field).get()
    }

    fn frequency_field_at(
        &self,
        position: Point<Pixels>,
    ) -> Option<(FrequencyField, Bounds<Pixels>)> {
        [FrequencyField::Primary, FrequencyField::Secondary]
            .into_iter()
            .find_map(|field| {
                self.frequency_bounds(field)
                    .filter(|bounds| bounds.contains(&position))
                    .map(|bounds| (field, bounds))
            })
    }

    pub(super) fn render_inspectable_frequency_chart(
        &mut self,
        plot: &PlotData,
        def: &GraphDef,
        (width, height): (f32, f32),
        options: &GraphDisplayOptions,
        cx: &mut Context<Self>,
    ) -> Div {
        let domains = frequency_domains(plot, def, options);
        let theme = cx.theme();
        let Some(range) = self.frequency_inspection.generic_frequency_range(domains) else {
            return render_generic_freq_chart(
                plot,
                def,
                &self.hidden_generic_traces,
                width,
                height,
                &theme,
                options,
            );
        };
        let cursor = FrequencyCursor {
            frequency: self.active_frequency_cursor(),
            range: Some(range),
            domains: Some(domains),
            bounds: self.frequency_inspection.bounds.clone(),
        };
        let chart = render_frequency_chart(
            plot,
            def,
            &self.hidden_generic_traces,
            (width, height),
            &theme,
            options,
            Some(cursor),
        );
        div().child(
            self.bind_frequency_chart(
                div()
                    .id("speaker-frequency-chart")
                    .debug_selector(|| "speaker-frequency-chart".into())
                    .child(chart),
                FrequencyField::Primary,
                cx,
            ),
        )
    }

    fn move_frequency_drag(&mut self, contact: Contact, position: Point<Pixels>) -> bool {
        let Some(mut drag) = self
            .active_inspection()
            .drag
            .filter(|drag| drag.contact == contact)
        else {
            return false;
        };
        let Some(bounds) = self.frequency_bounds(drag.field) else {
            return false;
        };
        let width = f64::from(f32::from(bounds.size.width));
        let dx = f64::from(f32::from(position.x - drag.last.x));
        let dy = f64::from(f32::from(position.y - drag.last.y));
        if matches!(contact, Contact::Touch(_)) && !drag.moved {
            if dy.abs() >= 3.0 && dy.abs() > dx.abs() {
                // Let vertical swipes scroll pages that include the plot.
                self.active_inspection_mut().drag = None;
                return false;
            }
            if dx.abs() >= 3.0 {
                self.active_inspection_mut().suppress_touch_scroll = true;
            }
        }
        // Ignore small movement before treating a press as a drag.
        if !drag.moved && dx.abs() < 3.0 {
            return false;
        }
        drag.moved = true;
        drag.last = position;
        self.active_inspection_mut().drag = Some(drag);
        if drag.pan
            && let Some(view) = self.frequency_viewport()
        {
            let low = view.scale(view.visible.0);
            let span = view.scale(view.visible.1) - low;
            self.set_frequency_range(view.clamped_range(low - dx * span / width, span));
        } else {
            self.select_frequency(f64::from(f32::from(position.x - bounds.origin.x)) / width);
        }
        true
    }

    fn end_frequency_drag(&mut self, contact: Contact) -> Option<Drag> {
        let inspection = self.active_inspection_mut();
        let drag = inspection.drag.filter(|drag| drag.contact == contact)?;
        inspection.drag = None;
        Some(drag)
    }

    pub(super) fn bind_frequency_inputs(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_pointer_down(cx.listener(|app, event: &gpui::PointerEvent, _, _| {
            app.begin_frequency_drag(Contact::Touch(event.pointer_id), event.position);
        }))
        .on_pointer_move(cx.listener(|app, event: &gpui::PointerEvent, _, cx| {
            if app.move_frequency_drag(Contact::Touch(event.pointer_id), event.position) {
                cx.notify();
            }
        }))
        .on_pointer_up(cx.listener(|app, event: &gpui::PointerEvent, _, cx| {
            let drag = app.end_frequency_drag(Contact::Touch(event.pointer_id));
            if let Some(drag) = drag.filter(|drag| !drag.moved) {
                let now = monotonic_ms();
                let prev = app.active_inspection_mut().last_touch_tap.take();
                let is_double_tap = prev.is_some_and(|(t, pos)| {
                    (now - t) <= 350.0
                        && f32::from(event.position.x - pos.x).abs() <= 28.0
                        && f32::from(event.position.y - pos.y).abs() <= 28.0
                });
                if is_double_tap && app.frequency_field_at(event.position).is_some() {
                    app.reset_active_frequency_view();
                    cx.notify();
                } else {
                    app.active_inspection_mut().last_touch_tap = Some((now, event.position));
                    if app.pick_frequency(drag.field, event.position) {
                        cx.notify();
                    }
                }
            }
        }))
        .on_pointer_cancel(cx.listener(|app, event: &gpui::PointerEvent, _, _| {
            app.end_frequency_drag(Contact::Touch(event.pointer_id));
        }))
        .capture_pinch(cx.listener(|app, event: &gpui::PinchEvent, _, cx| {
            app.active_inspection_mut().drag = None;
            let Some((_, bounds)) = app.frequency_field_at(event.position) else {
                return;
            };
            if event.phase == TouchPhase::Moved {
                let at = f64::from((event.position.x - bounds.origin.x) / bounds.size.width);
                app.zoom_frequency(at, f64::from(1.0 + event.delta));
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, _, cx| {
            if !app.inspection_available()
                || (app.chart_notes_open() && app.active_inspection().bounds.get().is_none())
                || app.display_open
            {
                return;
            }
            match event.keystroke.key.as_str() {
                "left" | "right" if app.active_frequency_cursor().is_some() => {
                    let step = if event.keystroke.key == "left" {
                        -CURSOR_STEP
                    } else {
                        CURSOR_STEP
                    };
                    app.step_frequency_cursor(step);
                }
                "=" | "+" => app.zoom_frequency(0.5, 2.0),
                "-" => app.zoom_frequency(0.5, 0.5),
                "0" => app.reset_active_frequency_view(),
                "escape" if app.active_frequency_cursor().is_some() => {
                    if let Some(probe) = &mut app.active_inspection_mut().probe
                        && probe.values_open
                    {
                        probe.values_open = false;
                    } else {
                        app.active_inspection_mut().reset();
                    }
                }
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
        }))
    }

    pub(super) fn speaker_frequency_cursor(&self) -> Option<FrequencyCursor> {
        self.supports_frequency_inspection()
            .then(|| FrequencyCursor {
                frequency: self.active_frequency_cursor(),
                range: None,
                domains: None,
                bounds: self.frequency_inspection.bounds.clone(),
            })
    }

    pub(super) fn wrap_frequency_chart(&self, chart: Div, cx: &mut Context<Self>) -> Div {
        let chart = div()
            .id("freq-spl-chart")
            .debug_selector(|| "freq-spl-chart".into())
            .child(chart);
        if !self.supports_frequency_inspection() {
            return div().child(chart);
        }
        div().child(self.bind_frequency_chart(chart, FrequencyField::Primary, cx))
    }

    pub(super) fn bind_frequency_chart(
        &self,
        chart: Stateful<Div>,
        field: FrequencyField,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = if self.page == Page::Compare && self.compare.uses_paired_charts() {
            match field {
                FrequencyField::Primary => "Speaker A frequency plot",
                FrequencyField::Secondary => "Speaker B frequency plot",
            }
        } else if self.headphone_frequency_active() {
            "Headphone frequency plot"
        } else {
            "Frequency plot"
        };
        let help = if self.page == Page::Compare || self.headphone_frequency_active() {
            self.visible_frequency_range().map(|(low, high)| {
                format!("{low:.0} to {high:.0} hertz. Tap or drag horizontally to inspect. Arrow keys move the cursor.")
            })
        } else {
            None
        };
        chart
            .track_focus(self.active_inspection().focus_for(field))
            .focusable()
            .role(Role::Group)
            .aria_label(label)
            .aria_description(help.unwrap_or_else(|| {
                "Select a frequency with Inspect. Arrow keys move the cursor.".into()
            }))
            .cursor_crosshair()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                    // iOS probes with a mouse-down when a finger starts moving
                    // horizontally. Keep the direct contact in charge.
                    if app
                        .active_inspection()
                        .drag
                        .is_some_and(|drag| matches!(drag.contact, Contact::Touch(_)))
                    {
                        cx.stop_propagation();
                        return;
                    }
                    if app.begin_frequency_drag(Contact::Mouse, event.position) {
                        window.focus(app.active_inspection().focus_for(field), cx);
                    }
                }),
            )
            .on_mouse_move(
                cx.listener(move |app, event: &gpui::MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(MouseButton::Left)
                        && app
                            .active_inspection()
                            .drag
                            .is_some_and(|drag| drag.field == field)
                        && app.move_frequency_drag(Contact::Mouse, event.position)
                    {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseUpEvent, _, cx| {
                    if !app
                        .active_inspection()
                        .drag
                        .is_some_and(|drag| drag.field == field)
                    {
                        return;
                    }
                    let Some(drag) = app.end_frequency_drag(Contact::Mouse) else {
                        return;
                    };
                    if drag.moved {
                        return;
                    }
                    if event.click_count >= 2 && app.frequency_field_at(event.position).is_some() {
                        app.reset_active_frequency_view();
                        cx.notify();
                    } else if app.pick_frequency(drag.field, event.position) {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |app, _, _, _| {
                    if app
                        .active_inspection()
                        .drag
                        .is_some_and(|drag| drag.field == field)
                    {
                        app.end_frequency_drag(Contact::Mouse);
                    }
                }),
            )
            .on_scroll_wheel(cx.listener(|app, event: &gpui::ScrollWheelEvent, _, cx| {
                if app.active_inspection().suppress_touch_scroll
                    && matches!(event.delta, ScrollDelta::Pixels(_))
                {
                    cx.stop_propagation();
                }
            }))
    }

    fn pick_frequency(&mut self, field: FrequencyField, position: Point<Pixels>) -> bool {
        let Some(bounds) = self
            .frequency_bounds(field)
            .filter(|bounds| bounds.contains(&position))
        else {
            return false;
        };
        self.select_frequency(f64::from(
            (position.x - bounds.origin.x) / bounds.size.width,
        ));
        true
    }

    pub(super) fn plot_control(
        id: &'static str,
        button: Button,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        activate: impl Fn(&mut Self) + Copy + 'static,
    ) -> Stateful<Div> {
        Self::plot_control_action(id, button, label, cx, move |app, _, _| activate(app))
    }

    /// Boolean plot option as a toolkit checkbox (the website uses
    /// checkboxes for the same options), replacing a toggle-button.
    /// Keeps the `plot_control` debug id so tests keep working.
    pub(super) fn plot_toggle(
        id: impl Into<String>,
        label: impl Into<SharedString>,
        checked: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, bool, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let id: String = id.into();
        let selector_id = id.clone();
        let label: SharedString = label.into();
        let entity = cx.entity().clone();
        div()
            .id(format!("{id}-area"))
            .debug_selector(move || selector_id.clone())
            .flex_none()
            .child(
                gpui_ui_kit::Checkbox::new(format!("{id}-checkbox"))
                    .checked(checked)
                    .aria_label(format!("{label}, {}", if checked { "on" } else { "off" }))
                    .label(label)
                    .size(gpui_ui_kit::CheckboxSize::Sm)
                    .on_change(move |value, _, cx| {
                        entity.update(cx, |app, cx| {
                            set(app, value, cx);
                            cx.notify();
                        });
                    }),
            )
    }

    pub(super) fn icon_control_action(
        id: impl Into<String>,
        button: gpui_ui_kit::IconButton,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        activate: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let id = id.into();
        let label = label.into();
        let activate = Rc::new(activate);
        let accessible = activate.clone();
        let accessible_activate = cx.listener(move |app, _: &(), window, cx| {
            accessible(app, window, cx);
            cx.notify();
        });
        let entity = cx.entity().downgrade();
        div()
            .id(format!("{id}-area"))
            .debug_selector(move || id.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                accessible_activate(&(), window, cx)
            })
            .child(button.aria_label(label).on_click(move |window, cx| {
                let _ = entity.update(cx, |app, cx| {
                    activate(app, window, cx);
                    cx.notify();
                });
            }))
    }

    pub(super) fn plot_control_action(
        id: impl Into<String>,
        button: Button,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        activate: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let id = id.into();
        let label = label.into();
        let activate = Rc::new(activate);
        let accessible = activate.clone();
        let accessible_activate = cx.listener(move |app, _: &(), window, cx| {
            accessible(app, window, cx);
            cx.notify();
        });
        // Toolkit Button registers keyboard actions. Expose the same action to the native host.
        div()
            .id(format!("{id}-area"))
            .debug_selector(move || id.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                accessible_activate(&(), window, cx)
            })
            .child(button.aria_label(label).on_click_event(cx.listener(
                move |app, _, window, cx| {
                    activate(app, window, cx);
                    cx.notify();
                },
            )))
    }

    pub(super) fn chart_notes_button(
        id: &'static str,
        showing: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = if showing { "Show plot" } else { "Chart notes" };
        Self::plot_control(
            id,
            Button::new(id, label)
                .size(ButtonSize::Xs)
                .variant(ButtonVariant::Secondary),
            label,
            cx,
            move |app| app.active_inspection_mut().set_notes_open(!showing),
        )
        .aria_expanded(showing)
    }

    pub(super) fn render_chart_notes<'a>(
        id: &'static str,
        notes: impl Iterator<Item = ChartNote<'a>>,
        height: f32,
        font_scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        div().child(
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::List)
                .aria_label("Chart notes")
                .w_full()
                .h(px(height))
                .overflow_y_scroll()
                .tab_index(0)
                .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.key.as_str() == "escape" {
                        app.active_inspection_mut().set_notes_open(false);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .text_size(px(design.typography.base_size.max(13.0) * font_scale))
                .children(notes.enumerate().map(|(index, note)| {
                    let a = note.annotation;
                    let text = a.text.trim();
                    let location =
                        (!a.figure_relative && a.x.is_finite() && a.x > 0.0 && a.y.is_finite())
                            .then(|| {
                                let (quantity, unit) = note
                                    .axis_title
                                    .strip_suffix(')')
                                    .and_then(|title| title.rsplit_once(" ("))
                                    .map_or(
                                        (note.axis_title, String::new()),
                                        |(quantity, unit)| (quantity, format!(" {unit}")),
                                    );
                                format!("{:.1} Hz · {quantity} {:.2}{unit}", a.x, a.y)
                            });
                    let context = note
                        .source
                        .into_iter()
                        .chain(location.as_deref())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let description = if context.is_empty() {
                        text.to_string()
                    } else {
                        format!("{text} · {context}")
                    };
                    div()
                        .id(("plot-note", index))
                        .role(Role::ListItem)
                        .aria_label(description)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(text.to_string())
                        .when(!context.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_color(theme.text_secondary)
                                    .text_size(px(design.typography.small_size * font_scale))
                                    .child(context),
                            )
                        })
                        .when(location.is_some(), |el| {
                            let frequency = a.x;
                            el.child(
                                Button::new(("focus-chart-note", index), "Show on chart")
                                    .aria_label(format!("Inspect the chart at {frequency:.1} Hz"))
                                    .size(ButtonSize::Sm)
                                    .on_click_event(cx.listener(move |app, _, _, cx| {
                                        if let Some(view) = app.frequency_viewport() {
                                            let frequency =
                                                frequency.clamp(view.original.0, view.original.1);
                                            if frequency < view.visible.0
                                                || frequency > view.visible.1
                                            {
                                                let span = view.scale(view.visible.1)
                                                    - view.scale(view.visible.0);
                                                app.set_frequency_range(view.clamped_range(
                                                    view.scale(frequency) - span * 0.5,
                                                    span,
                                                ));
                                            }
                                            app.active_inspection_mut().set_notes_open(false);
                                            app.active_inspection_mut().set_cursor(frequency);
                                            cx.notify();
                                        }
                                    })),
                            )
                        })
                })),
        )
    }

    pub(super) fn frequency_inspect_actions(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.inspection_available() {
            return None;
        }
        let active = self.active_frequency_cursor();
        let values_open = self.frequency_values_open();
        let (inspect, inspect_label) = if active.is_some() {
            ("Done", "Close inspection")
        } else {
            ("Inspect", "Inspect frequency")
        };
        Some(
            div()
                .flex()
                .gap_1()
                .child(Self::plot_control(
                    "plot-inspect-toggle",
                    Button::new("plot-inspect-toggle", inspect)
                        .size(ButtonSize::Xs)
                        .variant(ButtonVariant::Secondary),
                    inspect_label,
                    cx,
                    |app| {
                        if app.active_frequency_cursor().is_some() {
                            app.active_inspection_mut().reset();
                        } else {
                            app.select_frequency(0.5);
                        }
                    },
                ))
                .when_some(active, |el, frequency| {
                    let label = if values_open {
                        "Show plot".into()
                    } else if self.page == Page::HeadphoneDetail && self.content_width < 320.0 {
                        // Leave room for both zoom buttons and Reset in the same row.
                        "Values".into()
                    } else {
                        format!("Values · {frequency:.0} Hz")
                    };
                    let accessible_label = if values_open {
                        "Show plot".into()
                    } else {
                        format!("Show values at {frequency:.1} hertz")
                    };
                    el.child(Self::plot_control(
                        "plot-values-toggle",
                        Button::new("plot-values-toggle", label).size(ButtonSize::Xs),
                        accessible_label,
                        cx,
                        |app| {
                            if let Some(probe) = &mut app.active_inspection_mut().probe {
                                probe.values_open = !probe.values_open;
                                app.active_inspection_mut().clear_plot_fields();
                            }
                        },
                    ))
                }),
        )
    }

    pub(super) fn render_frequency_values<'a>(
        &self,
        header: Div,
        traces: impl Iterator<Item = &'a GenericTrace>,
        cx: &mut Context<Self>,
    ) -> Div {
        let frequency = self.active_frequency_cursor().unwrap_or_default();
        let readings = self.render_frequency_readings(
            frequency,
            traces.map(|trace| {
                let axis = if trace.secondary_axis {
                    "DI (dB)"
                } else {
                    "SPL (dB)"
                };
                FrequencyReading::measurement(&trace.name, axis, sample_trace(trace, frequency))
            }),
            None,
            self.font_scale(),
            cx,
        );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(header.flex_shrink_0())
            .child(readings)
    }

    pub(super) fn render_generic_frequency_values(
        &self,
        plot: &PlotData,
        def: &GraphDef,
        hidden: &HashSet<String>,
        height: Option<f32>,
        font_scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let frequency = self.active_frequency_cursor().unwrap_or_default();
        let log = plot.logarithmic_x();
        let primary = primary_frequency_title(plot, def);
        let secondary = secondary_frequency_title(plot);
        let mut listed_references = HashSet::new();
        let curves = plot
            .visible(TraceKind::Scatter)
            .into_iter()
            .filter(|trace| {
                trace.mode != TraceMode::None
                    && !trace.name.is_empty()
                    && trace.fill.is_none()
                    && !hidden.contains(&trace.name)
            })
            .filter_map(|trace| {
                let axis_title = if trace.secondary_axis {
                    secondary
                } else {
                    primary
                };
                if trace.group_delay_reference().is_some() {
                    if !listed_references.insert(trace.name.as_str()) {
                        return None;
                    }
                    // Prefer the solid segment at a shared endpoint.
                    let sample = plot
                        .traces
                        .iter()
                        .filter(|segment| segment.visible && segment.name == trace.name)
                        .filter_map(|segment| {
                            let (value, _) = segment.sample_at(frequency, log)?;
                            Some((value, segment.show_legend))
                        })
                        .max_by_key(|(_, solid)| *solid)
                        .map(|(value, solid)| {
                            (
                                value,
                                if solid {
                                    ReadingSource::Reference
                                } else {
                                    ReadingSource::ExtendedReference
                                },
                            )
                        });
                    return Some(FrequencyReading {
                        name: &trace.name,
                        axis_title,
                        sample,
                    });
                }
                let name = if self.page == Page::Speaker {
                    crate::types::LegendLabels::Full.format(&trace.name)
                } else {
                    &trace.name
                };
                Some(FrequencyReading::measurement(
                    name,
                    axis_title,
                    trace.sample_at(frequency, log),
                ))
            });
        self.render_frequency_readings(frequency, curves, height, font_scale, cx)
    }

    pub(super) fn render_frequency_readings<'a>(
        &self,
        frequency: f64,
        readings: impl Iterator<Item = FrequencyReading<'a>>,
        height: Option<f32>,
        font_scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let design = cx.design();
        let mut readings = readings.peekable();
        let title = format!("{frequency:.1} Hz");
        let stepper_ids = match self.page {
            Page::Speaker => Some(["speaker-lower-frequency", "speaker-higher-frequency"]),
            Page::HeadphoneDetail => {
                Some(["headphone-lower-frequency", "headphone-higher-frequency"])
            }
            _ => None,
        };
        let stepper = |id, text, label, step, cx: &mut Context<Self>| {
            Self::plot_control(
                id,
                Button::new(id, text)
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Secondary),
                label,
                cx,
                move |app| app.step_frequency_cursor(step),
            )
            .aria_description(format!("Current frequency {frequency:.1} hertz"))
        };
        div()
            .flex()
            .flex_col()
            .when(height.is_none(), |el| el.flex_1().min_h_0())
            .text_size(px(design.typography.base_size.max(13.0) * font_scale))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .when_some(stepper_ids, |el, [lower, _]| {
                        el.h(px(VALUES_HEADER_HEIGHT)).child(stepper(
                            lower,
                            "‹ Hz",
                            "Lower frequency",
                            -CURSOR_STEP,
                            cx,
                        ))
                    })
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                    .when_some(stepper_ids, |el, [_, higher]| {
                        el.child(stepper(higher, "Hz ›", "Higher frequency", CURSOR_STEP, cx))
                    }),
            )
            .child(
                scrollable_plot_list(
                    div()
                        .id("plot-values-list")
                        .debug_selector(|| "plot-values-list".into())
                        .aria_label(format!("Curve values at {frequency:.1} hertz")),
                    &self.active_inspection().values_scroll,
                )
                .when_some(height, |el, height| el.h(px(height)))
                .when(height.is_none(), |el| el.flex_1().min_h_0())
                .when(readings.peek().is_none(), |el| {
                    el.child(div().p_2().child("No visible measurement curves."))
                })
                .children(readings.enumerate().map(|(index, reading)| {
                    let (quantity, unit) = reading
                        .axis_title
                        .strip_suffix(')')
                        .and_then(|title| title.rsplit_once(" ("))
                        .map_or((reading.axis_title, "".to_string()), |(quantity, unit)| {
                            (quantity, format!(" {unit}"))
                        });
                    let value = reading.sample.map_or_else(
                        || "No sample".into(),
                        |(value, source)| format!("{value:.2}{unit} · {}", source.label()),
                    );
                    div()
                        .id(("plot-value-row", index))
                        .debug_selector(move || format!("plot-value-row-{index}"))
                        .role(Role::ListItem)
                        .aria_label(format!("{}, {quantity}, {value}", reading.name))
                        .flex()
                        .gap_2()
                        .justify_between()
                        .items_center()
                        .p_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(div().flex_1().min_w_0().child(reading.name.to_string()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_right()
                                .text_color(theme.text_secondary)
                                .child(format!("{quantity} · {value}")),
                        )
                })),
            )
    }
}

fn sample_trace(trace: &GenericTrace, frequency: f64) -> Option<(f64, bool)> {
    let next = trace.x.partition_point(|&x| x < frequency);
    let right_x = *trace.x.get(next)?;
    let right_y = *trace.y.get(next)?;
    if right_x == frequency {
        return right_y.is_finite().then_some((right_y, true));
    }
    let prev = next.checked_sub(1)?;
    let left_x = *trace.x.get(prev)?;
    let left_y = *trace.y.get(prev)?;
    let fraction = (frequency / left_x).ln() / (right_x / left_x).ln();
    let value = left_y + fraction * (right_y - left_y);
    value.is_finite().then_some((value, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use d3rs::color::D3Color;
    use gpui::{Modifiers, PinchEvent, TestAppContext, VisualTestContext, size};
    use serde_json::json;

    #[gpui::test]
    async fn phone_group_delay_values_show_one_row_per_reference(cx: &mut TestAppContext) {
        let payload = json!({
            "data": [
                {"name": "Group Delay (ms)", "x": [20, 200, 1000, 2000, 20000], "y": [3.0, 2.0, 1.0, 1.2, 0.5]},
                {"name": "GD audibility warning", "x": [500, 1000, 2000, 3000, 4000], "y": [0.77, 0.65, 0.27, 0.22, 0.25], "line": {"color": "#b36b00"}},
                {"name": "GD audibility warning", "x": [20, 500], "y": [0.77, 0.77], "showlegend": false, "line": {"color": "#b36b00", "dash": "dash"}},
                {"name": "GD audibility warning", "x": [4000, 20000], "y": [0.25, 0.25], "showlegend": false, "line": {"color": "#b36b00", "dash": "dash"}},
                {"name": "GD audibility alarm", "x": [500, 1000, 2000, 3000, 4000], "y": [1.47, 0.99, 0.81, 0.42, 0.69]},
                {"name": "GD audibility alarm", "x": [20, 500], "y": [1.47, 1.47], "showlegend": false, "line": {"dash": "dash"}},
                {"name": "GD audibility alarm", "x": [4000, 20000], "y": [0.69, 0.69], "showlegend": false, "line": {"dash": "dash"}}
            ],
            "layout": {"xaxis": {"type": "log", "range": [20, 20000]}, "yaxis": {"range": [-5, 20]}}
        });
        let plot = crate::api::parse_plot(&payload).unwrap();
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(move |_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.current_section = PlotSection::FrequencyChart;
            app.selected_speaker = Some("Group Delay fixture".into());
            app.selected_graph_index = crate::types::GRAPH_CATALOG
                .iter()
                .position(|graph| graph.measurement == "Group Delay")
                .unwrap();
            app.generic_load_state = LoadState::Loaded;
            app.generic_plot = Some(plot);
            let defaults = app.speaker_display();
            app.view_display = crate::preferences::PlotOverrides::between(
                defaults,
                GraphDisplayOptions {
                    smooth: crate::types::SmoothOption::Oct1,
                    markers: true,
                    palette: crate::types::GraphPalette::Vibrant,
                    ..defaults
                },
            );
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let actions = cx
            .debug_bounds("speaker-graph-actions-trigger")
            .unwrap()
            .center();
        cx.simulate_click(actions, Modifiers::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        let values = cx.debug_bounds("plot-values-toggle").unwrap().center();
        cx.simulate_click(values, Modifiers::default());
        cx.run_until_parked();
        let set_cursor = |cx: &mut VisualTestContext, frequency| {
            window
                .update(cx, |app, _, cx| {
                    app.frequency_inspection.set_cursor(frequency);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
        };
        set_cursor(&mut cx, 200.0);
        assert!(cx.debug_bounds("plot-value-row-2").is_some());
        assert!(cx.debug_bounds("plot-value-row-3").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = |cx: &mut VisualTestContext| {
                window
                    .update(cx, |_, window, _| window.debug_a11y_tree_json())
                    .unwrap()
                    .unwrap()
            };
            let low = tree(&mut cx);
            assert!(
                low.contains("GD audibility warning, Group Delay, 0.77 ms · Extended reference"),
                "{low}"
            );
            assert!(
                low.contains("GD audibility alarm, Group Delay, 1.47 ms · Extended reference"),
                "{low}"
            );
            set_cursor(&mut cx, 3000.0);
            let centre = tree(&mut cx);
            assert!(
                centre.contains("GD audibility warning, Group Delay, 0.22 ms · Reference"),
                "{centre}"
            );
            assert!(
                centre.contains("GD audibility alarm, Group Delay, 0.42 ms · Reference"),
                "{centre}"
            );
        }
    }

    #[gpui::test]
    async fn phone_on_axis_controls_switch_between_published_phase_variants(
        cx: &mut TestAppContext,
    ) {
        let payload = std::env::var_os("SPINORAMA_ON_AXIS_FIXTURE").map_or_else(
            || {
                json!({
                    "data": [
                        {"name": "On Axis", "x": [100, 200, 400], "y": [75, 80, 77]},
                        {"name": "Phase (deg)", "x": [100, 200, 400], "y": [-100, -100, -100],
                         "yaxis": "y2", "meta": {"spinorama_phase": {
                             "freq": [100, 200, 400], "measured": [-172, -244, -388],
                             "corrected": [-100, -100, -100], "delay_seconds": 0.002
                         }}}
                    ],
                    "layout": {"xaxis": {"type": "log"}, "yaxis2": {"range": [-180, 360]}}
                })
            },
            |path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap(),
        );
        let mut plot = crate::api::parse_plot(&payload).unwrap();
        let phase = plot.traces.iter().find(|trace| trace.is_phase()).unwrap();
        let variants = phase.phase.as_ref().unwrap();
        let (frequency, measured, corrected) = variants
            .frequency
            .iter()
            .copied()
            .zip(
                variants
                    .measured
                    .iter()
                    .copied()
                    .zip(variants.corrected.iter().copied()),
            )
            .rev()
            .find_map(|(frequency, (measured, corrected))| {
                (measured.is_finite()
                    && corrected.is_finite()
                    && (measured - corrected).abs() > 0.01)
                    .then_some((frequency, measured, corrected))
            })
            .unwrap();
        let wrap = |degrees: f64| (degrees + 180.0).rem_euclid(360.0) - 180.0;
        plot.layout
            .y_axis2
            .get_or_insert_with(Default::default)
            .title = "Phase (deg)".into();
        let note = "Phase values near the upper limit use the same timing reference as the rest of the measurement.";
        plot.layout.annotations.push(Annotation {
            text: note.into(),
            x: frequency,
            y: -100.0,
            secondary_axis: true,
            ..Default::default()
        });
        plot.layout.annotations.push(Annotation {
            text: "Figure timing reference".into(),
            x: 0.5,
            y: 1.0,
            figure_relative: true,
            ..Default::default()
        });
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(move |_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.current_section = PlotSection::FrequencyChart;
            app.selected_speaker = Some("On Axis fixture".into());
            app.selected_graph_index = crate::types::GRAPH_CATALOG
                .iter()
                .position(|graph| graph.measurement == "On Axis")
                .unwrap();
            app.generic_load_state = LoadState::Loaded;
            app.generic_plot = Some(plot);
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector| {
            let at = cx.debug_bounds(selector).unwrap().center();
            cx.simulate_click(at, Modifiers::default());
            cx.run_until_parked();
        };
        let read_phase = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| {
                    let plot = crate::types::apply_display_options(
                        app.generic_plot.as_ref().unwrap(),
                        &app.speaker_display(),
                    );
                    plot.traces
                        .iter()
                        .find(|trace| trace.is_phase())
                        .and_then(|trace| trace.sample_at(frequency, true))
                })
                .unwrap()
        };
        assert_eq!(read_phase(&mut cx), Some((wrap(corrected), true)));
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up up enter");
        cx.run_until_parked();
        let cursor = window
            .update(&mut cx, |app, _, _| app.active_frequency_cursor())
            .unwrap();
        assert!(cursor.is_some());
        click(&mut cx, "plot-values-toggle");
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("generic-notes-list").is_some());
        assert!(cx.debug_bounds("plot-values-list").is_none());
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains(note), "{tree}");
            assert!(tree.contains("Phase -100.00 deg"), "{tree}");
            assert!(tree.contains("Figure timing reference"), "{tree}");
            assert!(!tree.contains("0.5 Hz"), "{tree}");
        }
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("generic-notes-list").unwrap().bottom() <= px(360.0));
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("speaker-frequency-chart").is_some());
        assert_eq!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap(),
            cursor
        );
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        cx.run_until_parked();
        let range = |cx: &mut VisualTestContext| {
            window
                .update(cx, |app, _, _| app.visible_frequency_range())
                .unwrap()
                .unwrap()
        };
        let original = range(&mut cx);
        click(&mut cx, "zoom-frequency");
        let zoomed = range(&mut cx);
        assert_ne!(zoomed, original);
        click(&mut cx, "phone-display");
        click(&mut cx, "opt-annotations-toggle");
        assert!(cx.debug_bounds("generic-notes-toggle").is_none());
        click(&mut cx, "opt-phase-delay-toggle");
        assert_eq!(read_phase(&mut cx), Some((wrap(measured), true)));
        click(&mut cx, "opt-phase-wrap-toggle");
        assert_eq!(read_phase(&mut cx), Some((measured, true)));
        click(&mut cx, "opt-phase-toggle");
        assert_eq!(read_phase(&mut cx), None);
        assert!(cx.debug_bounds("opt-phase-wrap-toggle").is_none());
        assert!(cx.debug_bounds("opt-phase-delay-toggle").is_none());
        assert!(cx.debug_bounds("opt-group-delay-toggle").is_some());
        click(&mut cx, "opt-group-delay-toggle");
        assert!(cx.debug_bounds("opt-phase-delay-toggle").is_some());
        assert!(cx.debug_bounds("opt-phase-wrap-toggle").is_none());
        click(&mut cx, "phone-display");
        assert_eq!(range(&mut cx), zoomed);
        assert_eq!(
            window
                .update(&mut cx, |app, _, _| app.active_frequency_cursor())
                .unwrap(),
            cursor
        );
        if std::env::var("GPUI_A11Y_ACTIVE").as_deref() != Ok("0") {
            click(&mut cx, "plot-values-toggle");
            let tree = window
                .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
                .unwrap()
                .unwrap();
            assert!(tree.contains("Group Delay"), "{tree}");
            assert!(tree.contains(" ms"), "{tree}");
        }
    }

    #[gpui::test]
    async fn generic_frequency_plot_inspects_and_zooms_around_its_own_axis(
        cx: &mut TestAppContext,
    ) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        cx.set_global(gpui_design::DesignSystemState::new());
        let window = cx.add_window(|_, cx| {
            let mut app = SpinoramaApp::new_offline(cx);
            app.page = Page::Speaker;
            app.current_section = PlotSection::FrequencyChart;
            app.selected_speaker = Some("KEF R3".into());
            app.selected_version = Some("asr".into());
            app.selected_graph_index = crate::types::GRAPH_CATALOG
                .iter()
                .position(|graph| graph.measurement == "On Axis")
                .unwrap();
            app.generic_load_state = LoadState::Loaded;
            app.generic_plot = Some(crate::api::parse_plot(&json!({
                "data": [
                    {"name": "On Axis", "x": [100, 1000], "y": [75, 80]},
                    {"name": "Phase", "x": [100, 1000], "y": [-20, 20], "yaxis": "y2"}
                ],
                "layout": {
                    "xaxis": {"type": "log", "range": [2, 3], "title": {"text": "Frequency (Hz)"}},
                    "yaxis": {"title": {"text": "SPL (dB)"}},
                    "yaxis2": {"title": {"text": "Phase (deg)"}}
                }
            })).unwrap());
            app
        });
        cx.simulate_window_resize(window.into(), size(px(390.0), px(844.0)));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, selector| {
            let at = cx.debug_bounds(selector).unwrap().center();
            cx.simulate_click(at, Modifiers::default());
            cx.run_until_parked();
        };
        click(&mut cx, "speaker-graph-actions-trigger");
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        let (center, freq) = window
            .update(&mut cx, |app, _, _| {
                (
                    app.frequency_inspection.bounds.get().unwrap().center(),
                    app.active_frequency_cursor().unwrap(),
                )
            })
            .unwrap();
        assert!((freq - 100_000.0_f64.sqrt()).abs() < 1e-8);

        cx.simulate_event(PinchEvent {
            position: center,
            delta: 1.0,
            phase: TouchPhase::Moved,
            modifiers: Modifiers::default(),
        });
        cx.run_until_parked();
        window
            .update(&mut cx, |app, _, _| {
                let view = app.frequency_viewport().unwrap();
                assert!(view.visible.0 > 100.0);
                assert!(view.visible.1 < 1000.0);
                assert!((view.frequency_at(0.5) - freq).abs() < 1e-8);
            })
            .unwrap();
        click(&mut cx, "plot-values-toggle");
        assert!(cx.debug_bounds("plot-values-list").is_some());
        assert!(
            cx.debug_bounds("speaker-lower-frequency").is_some(),
            "speaker Values needs a lower frequency control"
        );
        let zoomed = window
            .update(&mut cx, |app, _, _| app.visible_frequency_range().unwrap())
            .unwrap();
        click(&mut cx, "speaker-lower-frequency");
        let lower = window
            .update(&mut cx, |app, _, _| {
                assert!(app.frequency_values_open());
                assert_eq!(app.visible_frequency_range(), Some(zoomed));
                app.active_frequency_cursor().unwrap()
            })
            .unwrap();
        assert!((lower - freq / (zoomed.1 / zoomed.0).powf(0.01)).abs() < 1e-8);
        if let Some(tree) = window
            .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
            .unwrap()
        {
            assert!(
                tree.contains(&format!("Curve values at {lower:.1} hertz")),
                "{tree}"
            );
            let level = 75.0 + 5.0 * (lower / 100.0).log10();
            assert!(
                tree.contains(&format!("On Axis, SPL, {level:.2} dB · Interpolated")),
                "{tree}"
            );
        }
        click(&mut cx, "phone-display");
        click(&mut cx, "opt-legend-trigger");
        cx.simulate_keystrokes("down down down down enter");
        cx.run_until_parked();
        click(&mut cx, "display-curves");
        click(&mut cx, "plot-curve-0");
        assert!(cx.debug_bounds("plot-values-list").is_none());
        click(&mut cx, "close-plot-curves");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.hidden_generic_traces.contains("On Axis"));
                assert_eq!(app.visible_frequency_range(), Some(zoomed));
                assert_eq!(app.active_frequency_cursor(), Some(lower));
            })
            .unwrap();
        if let Some(tree) = window
            .update(&mut cx, |_, window, _| window.debug_a11y_tree_json())
            .unwrap()
        {
            assert!(!tree.contains("On Axis, SPL,"), "{tree}");
        }
        click(&mut cx, "phone-display");
        click(&mut cx, "display-curves");
        click(&mut cx, "plot-curve-0");
        click(&mut cx, "close-plot-curves");
        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        for id in [
            "speaker-lower-frequency",
            "speaker-higher-frequency",
            "plot-values-list",
        ] {
            let bounds = cx.debug_bounds(id).expect(id);
            assert!(bounds.bottom() <= px(360.0), "{id}: {bounds:?}");
        }
        click(&mut cx, "speaker-higher-frequency");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.frequency_values_open());
                assert!((app.active_frequency_cursor().unwrap() - freq).abs() < 1e-8);
            })
            .unwrap();
        click(&mut cx, "open-root-menu");
        click(&mut cx, "reset-plot-view");
        window
            .update(&mut cx, |app, _, _| {
                assert!(app.active_frequency_cursor().is_none());
                assert_eq!(app.frequency_viewport().unwrap().visible, (100.0, 1000.0));
            })
            .unwrap();

        cx.simulate_window_resize(window.into(), size(px(780.0), px(360.0)));
        cx.run_until_parked();
        for legend in crate::types::LegendPosition::ALL {
            window
                .update(&mut cx, |app, _, cx| {
                    let mut display = app.speaker_display();
                    display.text_size = crate::types::PlotTextSize::Large;
                    display.legend_position = legend;
                    app.set_view_display(display);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
            let chart = cx.debug_bounds("speaker-frequency-chart").unwrap();
            assert!(chart.bottom() <= px(360.0), "{legend:?}: {chart:?}");
        }
    }

    #[test]
    fn inspect_reports_exact_and_log_interpolated_display_values() {
        let mut trace = GenericTrace::new(TraceKind::Scatter, "Test");
        trace.x = vec![100.0, 400.0, 800.0, 1600.0];
        trace.y = vec![-10.0, -2.0, f64::NAN, -3.0];
        trace.color = D3Color::rgb(0, 100, 200);
        assert_eq!(sample_trace(&trace, 400.0), Some((-2.0, true)));
        assert_eq!(sample_trace(&trace, 200.0), Some((-6.0, false)));
        assert_eq!(sample_trace(&trace, 600.0), None);
        assert_eq!(sample_trace(&trace, 50.0), None);
        assert_eq!(sample_trace(&trace, 3200.0), None);
    }
}
