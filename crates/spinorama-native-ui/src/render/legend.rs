use crate::types::{GraphDisplayOptions, LegendLabels, LegendPosition};
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, div, font, px};
use gpui_ui_kit::theme::ThemeExt;

pub(crate) struct LegendLayout {
    position: LegendPosition,
    side_width: f32,
    pub(crate) plot_width: f32,
    pub(crate) labels: LegendLabels,
}

pub(crate) fn label_width(text: &str, size: f32, weight: FontWeight, cx: &App) -> f32 {
    let mut face = font(cx.theme().font_family.clone());
    face.weight = weight;
    let system = cx.text_system();
    let face = system.resolve_font(&face);
    text.chars()
        .map(|character| f32::from(system.layout_width(face, px(size), character)))
        .sum()
}

impl LegendLayout {
    // Leave room for readable frequency axes before reserving a side legend.
    pub(crate) const SIDE_MIN_WIDTH: f32 = 680.0;

    pub(crate) fn position_at_width(position: LegendPosition, width: f32) -> LegendPosition {
        match position {
            LegendPosition::Auto => LegendPosition::Bottom,
            LegendPosition::Left if width < Self::SIDE_MIN_WIDTH => LegendPosition::Top,
            LegendPosition::Right if width < Self::SIDE_MIN_WIDTH => LegendPosition::Bottom,
            position => position,
        }
    }

    pub(crate) fn new(width: f32, gap: f32, position: Option<LegendPosition>) -> Self {
        let position = position
            .map(|position| Self::position_at_width(position, width))
            .unwrap_or(LegendPosition::Bottom);
        // Use a quarter of the row, capped to keep the plot wide on desktop.
        let side_width = if matches!(position, LegendPosition::Left | LegendPosition::Right) {
            (width * 0.25).min(220.0)
        } else {
            0.0
        };
        let plot_width = if side_width > 0.0 {
            (width - side_width - gap).max(1.0)
        } else {
            width
        };
        Self {
            position,
            side_width,
            plot_width,
            labels: LegendLabels::Published,
        }
    }

    pub(crate) fn for_names<'a>(
        width: f32,
        gap: f32,
        display: GraphDisplayOptions,
        names: impl IntoIterator<Item = &'a str>,
        cx: &App,
    ) -> Self {
        let names: Vec<_> = names.into_iter().filter(|name| !name.is_empty()).collect();
        let font = 12.0 * display.text_size.scale();
        let side_width = (width * 0.25).min(220.0);
        let entry_width = |name| label_width(name, font, FontWeight::NORMAL, cx) + 34.0;
        let auto_side = width >= Self::SIDE_MIN_WIDTH
            && names.len() as f32 * (font * 1.25).ceil().max(22.0) <= (width - side_width) / 1.8;
        let mut labels = display.legend_labels;
        if labels == LegendLabels::Auto {
            let full = names
                .iter()
                .map(|name| entry_width(LegendLabels::Full.format(name)));
            let crowded = (width < 550.0 && names.len() > 1)
                || if auto_side
                    || matches!(
                        display.legend_position,
                        LegendPosition::Left | LegendPosition::Right
                    )
                {
                    full.into_iter().any(|entry| entry > side_width)
                } else {
                    full.sum::<f32>() > width
                };
            labels = if crowded {
                LegendLabels::Short
            } else {
                LegendLabels::Full
            };
        }
        let position = display
            .visible_legend()
            .filter(|_| !names.is_empty())
            .map(|position| {
                if position == LegendPosition::Auto
                    && auto_side
                    && names
                        .iter()
                        .all(|name| entry_width(labels.format(name)) <= side_width)
                {
                    LegendPosition::Right
                } else {
                    position
                }
            });
        let mut layout = Self::new(width, gap, position);
        layout.labels = labels;
        layout
    }

    pub(crate) fn is_side(&self) -> bool {
        self.side_width > 0.0
    }

    pub(crate) fn arrange(self, frame: Div, plot: impl IntoElement, legend: Option<Div>) -> Div {
        let Some(legend) = legend else {
            return frame.child(plot);
        };
        match self.position {
            LegendPosition::Top => frame.child(legend).child(plot),
            LegendPosition::Auto | LegendPosition::Bottom => frame.child(plot).child(legend),
            LegendPosition::Left | LegendPosition::Right => {
                let plot = div().flex_none().w(px(self.plot_width)).child(plot);
                let legend = legend
                    .flex()
                    .flex_col()
                    .flex_nowrap()
                    .items_start()
                    .justify_start()
                    .flex_none()
                    .w(px(self.side_width));
                let row = frame.flex_row().items_start();
                if self.position == LegendPosition::Left {
                    row.child(legend).child(plot)
                } else {
                    row.child(plot).child(legend)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    async fn dense_legends_keep_the_data_width_and_move_below_wide_charts(cx: &mut TestAppContext) {
        cx.set_global(gpui_ui_kit::theme::ThemeState::new());
        let sparse = [
            "On Axis",
            "Listening Window",
            "Early Reflections",
            "Sound Power",
            "Early Reflections DI",
            "Sound Power DI",
            "Phase",
        ];
        let angular: Vec<_> = (0..36).map(|index| format!("{}°", index * 5)).collect();
        cx.update(|cx| {
            for (width, text_size) in [
                (362.0, crate::types::PlotTextSize::Standard),
                (362.0, crate::types::PlotTextSize::Large),
                (460.0, crate::types::PlotTextSize::Large),
                (1252.0, crate::types::PlotTextSize::Standard),
            ] {
                let options = GraphDisplayOptions {
                    text_size,
                    ..Default::default()
                };
                let short = LegendLayout::for_names(width, 8.0, options, sparse, cx);
                let dense = LegendLayout::for_names(
                    width,
                    8.0,
                    options,
                    angular.iter().map(String::as_str),
                    cx,
                );
                assert_eq!(dense.plot_width, width);
                if width == 1252.0 {
                    assert!(short.is_side());
                    assert!(short.plot_width >= 900.0);
                } else {
                    assert_eq!(short.plot_width, dense.plot_width);
                    assert_eq!(short.labels, LegendLabels::Short);
                }
            }
        });
    }
}
