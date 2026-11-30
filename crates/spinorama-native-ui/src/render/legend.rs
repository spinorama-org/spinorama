use crate::types::LegendPosition;
use gpui::prelude::*;
use gpui::{Div, div, px};

pub(crate) struct LegendLayout {
    position: LegendPosition,
    side_width: f32,
    pub(crate) plot_width: f32,
}

impl LegendLayout {
    // Leave room for readable frequency axes before reserving a side legend.
    pub(crate) const SIDE_MIN_WIDTH: f32 = 680.0;

    pub(crate) fn position_at_width(position: LegendPosition, width: f32) -> LegendPosition {
        match position {
            LegendPosition::Left if width < Self::SIDE_MIN_WIDTH => LegendPosition::Top,
            LegendPosition::Right if width < Self::SIDE_MIN_WIDTH => LegendPosition::Bottom,
            position => position,
        }
    }

    pub(crate) fn new(width: f32, gap: f32, position: Option<LegendPosition>) -> Self {
        let position = position
            .map(|position| Self::position_at_width(position, width))
            .unwrap_or_default();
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
        }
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
            LegendPosition::Bottom => frame.child(plot).child(legend),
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
