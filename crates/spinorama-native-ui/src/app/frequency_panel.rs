use super::{SpinoramaApp, navigation::Page};
use crate::render::legend::LegendLayout;
use crate::types::{GraphRenderer, LoadState, PlotSection};
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, FontWeight, div, px};
use gpui_design::{DesignExt, DesignSystem};
use gpui_ui_kit::theme::{Theme, ThemeExt};

// Keep room for a readable dB range in unusually short windows.
pub(super) const MIN_FIELD_HEIGHT: f32 = 96.0;
// Below this content height, landscape plots trade vertical padding for chart space.
pub(super) const COMPACT_HEIGHT: f32 = 360.0;

pub(super) struct FrequencyPanel {
    pub(super) legend: LegendLayout,
    pub(super) height: f32,
    gap: f32,
    title_size: f32,
    title_row: Option<f32>,
    legend_row: Option<f32>,
}

impl FrequencyPanel {
    pub(super) fn header(&self, title: String, action: Option<AnyElement>, theme: &Theme) -> Div {
        let title = div()
            .text_size(px(self.title_size))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_primary)
            .when_some(self.title_row, |el, height| {
                let height = px(height);
                el.h(height).line_height(height).truncate()
            })
            .when(self.title_row.is_none(), |el| el.whitespace_normal())
            .child(title);
        if let Some(action) = action {
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(title.flex_1().min_w_0())
                .child(div().flex_shrink_0().child(action))
        } else {
            title
        }
    }
}

pub(super) fn graph_picker_line_height(ds: &DesignSystem) -> f32 {
    (ds.typography.small_size * 1.25).ceil()
}

pub(super) fn graph_picker_height(ds: &DesignSystem) -> f32 {
    graph_picker_line_height(ds) + ds.spacing.control_padding_y * 2.0 + 2.0
}

impl SpinoramaApp {
    pub(super) fn frequency_header(
        &self,
        panel: &FrequencyPanel,
        title: String,
        extra: Option<AnyElement>,
        showing_notes: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let actions = if self.page == Page::Speaker && !self.chart_only {
            let has_notes = extra.is_some();
            let active_inspect = (!showing_notes && self.active_frequency_cursor().is_some())
                .then(|| self.frequency_inspect_actions(cx))
                .flatten();
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(active_inspect)
                    .child(self.speaker_graph_actions_dropdown(has_notes, showing_notes, cx))
                    .into_any_element(),
            )
        } else {
            let inspect = (!showing_notes)
                .then(|| self.frequency_inspect_actions(cx))
                .flatten();
            if let Some(inspect) = inspect {
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(inspect)
                        .children(extra)
                        .into_any_element(),
                )
            } else {
                extra
            }
        };
        panel.header(title, actions, &theme)
    }

    fn compact_plot(&self) -> bool {
        self.page == Page::Speaker
            && !self.chart_only
            && self.content_width > self.content_height
            && self.content_height < COMPACT_HEIGHT
    }

    pub(super) fn compact_frequency_plot(&self) -> bool {
        self.compact_plot()
            && matches!(
                self.current_section,
                PlotSection::CEA2034 | PlotSection::HorizontalSPL | PlotSection::VerticalSPL
            )
    }

    pub(super) fn compact_generic_frequency_plot(&self) -> bool {
        self.compact_plot()
            && self.current_section == PlotSection::FrequencyChart
            && self.supports_frequency_inspection()
    }

    pub(super) fn compact_contour_plot(&self) -> bool {
        self.compact_plot()
            && self.is_generic_section()
            && self.current_graph().renderer == GraphRenderer::Contour
            && self.generic_load_state == LoadState::Loaded
            && self.active_contour_data().is_some()
    }

    pub(super) fn compact_contour_views(&self) -> bool {
        self.compact_plot() && self.contour_view().is_some()
    }

    pub(super) fn frequency_panel<'a>(
        &self,
        height_fraction: f32,
        names: impl IntoIterator<Item = &'a str>,
        cx: &App,
    ) -> FrequencyPanel {
        let ds = cx.design();
        let display = self.speaker_display();
        let compact = self.compact_plot();
        let gap = if compact {
            ds.spacing.control_gap
        } else {
            ds.spacing.section_gap * 1.5
        };
        let mut legend = LegendLayout::for_names(self.content_width, gap, display, names, cx);
        let initial_width = legend.plot_width;
        let title_size = ds.typography.large_size * self.font_scale();
        let title_row = compact.then(|| (title_size * 1.25).ceil());
        let legend_row = (compact && display.legend && !legend.is_side()).then(|| {
            // One scrollable row with the same padding on either side of the text.
            (12.0 * self.font_scale() * 1.25).ceil().max(18.0) + ds.spacing.control_padding_y * 2.0
        });
        let text_scale = display.text_size.scale();
        // The bottom axis labels render below the field, so the
        // field must leave room for them within the content slot.
        let axis = if self.supports_frequency_inspection() {
            crate::render::interactive_frequency_axis_height(initial_width, text_scale)
        } else {
            crate::render::generic::preview_frequency_axis_height(initial_width, text_scale)
        };
        let vertical_budget = if !display.legend || legend.is_side() {
            // No legend above or below the plot: only leave room for the title row and axis.
            (self.content_height - 56.0 - axis).max(self.content_height * height_fraction)
        } else {
            self.content_height * height_fraction
        };
        let max_height = title_row.map_or(
            vertical_budget
                .min(self.content_height - axis)
                .max(MIN_FIELD_HEIGHT),
            |title_row| {
                let legend_h = legend_row.map_or(0.0, |height| height + gap);
                let available = self.content_height - title_row - gap - legend_h - axis;
                // Compact plots give their axes and legend priority. The plot reduces vertical
                // tick density as the field shrinks and still needs a nonzero scale range.
                vertical_budget.min(available).max(1.0)
            },
        );
        let min_h = if title_row.is_some() {
            1.0
        } else {
            MIN_FIELD_HEIGHT
        };
        let (fitted_w, height) = spinorama_dsp::plot_style::fit_aspect_box(
            initial_width,
            max_height,
            spinorama_dsp::plot_style::FREQ_PLOT_ASPECT,
            min_h,
        );
        legend.plot_width = fitted_w.max(initial_width.min(220.0));
        FrequencyPanel {
            legend,
            height,
            gap,
            title_size,
            title_row,
            legend_row,
        }
    }

    pub(super) fn finish_frequency_panel(
        &self,
        panel: FrequencyPanel,
        header: Div,
        chart: Div,
        legend: Option<Div>,
        theme: &Theme,
        ds: &DesignSystem,
    ) -> Div {
        let gap = px(panel.gap);
        let plot = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(gap)
            .child(chart)
            .when(
                self.freq_spl_zoom.is_zoomed() && panel.title_row.is_none(),
                |el| {
                    el.child(
                        div()
                            .text_size(px(ds.typography.small_size * self.font_scale()))
                            .text_color(theme.text_secondary)
                            .child("Zoomed (double-click to reset)"),
                    )
                },
            );
        let legend = legend.map(|legend| {
            if let Some(height) = panel.legend_row {
                let height = px(height);
                div().child(
                    div()
                        .id("frequency-legend-strip")
                        .w_full()
                        .h(height)
                        .overflow_x_scroll()
                        .child(
                            legend
                                .h(height)
                                .py_0()
                                .flex_nowrap()
                                .justify_start()
                                .whitespace_nowrap(),
                        ),
                )
            } else {
                legend_scroll(
                    "frequency-legend-scroll",
                    legend,
                    panel.legend.is_side(),
                    panel.height,
                    self.font_scale(),
                    ds,
                )
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(gap)
            .child(header)
            .child(
                panel
                    .legend
                    .arrange(div().flex().flex_col().gap(gap), plot, legend),
            )
    }
}

pub(super) fn legend_scroll(
    id: &'static str,
    legend: Div,
    sidebar: bool,
    plot_height: f32,
    text_scale: f32,
    ds: &DesignSystem,
) -> Div {
    let row = (12.0 * text_scale * 1.25).ceil().max(18.0);
    let height = if sidebar {
        plot_height
    } else {
        5.0 * row + 4.0 * ds.spacing.section_gap + 2.0 * ds.spacing.card_padding
    };
    div().child(
        div()
            .id(id)
            .max_h(px(height))
            .w_full()
            .overflow_y_scroll()
            .child(legend.when(sidebar, |legend| {
                legend.flex_col().flex_nowrap().items_start()
            })),
    )
}
