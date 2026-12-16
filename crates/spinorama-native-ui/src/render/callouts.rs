#[derive(Clone, Copy, Debug, PartialEq)]
struct Callout {
    center: (f32, f32),
    size: (f32, f32),
    anchor: (f32, f32),
}

impl Callout {
    fn overlaps(self, other: Self, gap: f32) -> bool {
        (self.center.0 - other.center.0).abs() < (self.size.0 + other.size.0) / 2.0 + gap
            && (self.center.1 - other.center.1).abs() < (self.size.1 + other.size.1) / 2.0 + gap
    }

    fn crosses_leader(self, other: Self) -> bool {
        // Intersect the segment with each axis interval of this box.
        let mut enter: f32 = 0.0;
        let mut exit: f32 = 1.0;
        for (start, end, center, len) in [
            (other.center.0, other.anchor.0, self.center.0, self.size.0),
            (other.center.1, other.anchor.1, self.center.1, self.size.1),
        ] {
            let lower = center - len / 2.0;
            let upper = center + len / 2.0;
            if start == end {
                if start < lower || start > upper {
                    return false;
                }
            } else {
                let a = (lower - start) / (end - start);
                let b = (upper - start) / (end - start);
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
            }
        }
        enter <= exit
    }
}

pub(super) struct Callouts {
    extent: (f32, f32),
    gap: f32,
    placed: Vec<Callout>,
}

impl Callouts {
    pub(super) fn new(width: f32, height: f32, gap: f32) -> Self {
        Self {
            extent: (width, height),
            gap,
            placed: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(super) fn place(
        &mut self,
        preferred: (f32, f32),
        anchor: (f32, f32),
        size: (f32, f32),
    ) -> Option<(f32, f32)> {
        self.place_where(preferred, anchor, size, |_| true)
    }

    pub(super) fn place_where(
        &mut self,
        preferred: (f32, f32),
        anchor: (f32, f32),
        size: (f32, f32),
        allowed: impl Fn((f32, f32)) -> bool,
    ) -> Option<(f32, f32)> {
        if !preferred.0.is_finite()
            || !preferred.1.is_finite()
            || size.0 > self.extent.0
            || size.1 > self.extent.1
        {
            return None;
        }
        let clamp = |(x, y): (f32, f32)| {
            (
                x.clamp(size.0 / 2.0, self.extent.0 - size.0 / 2.0),
                y.clamp(size.1 / 2.0, self.extent.1 - size.1 / 2.0),
            )
        };
        let preferred = clamp(preferred);
        let anchor_box = Callout {
            center: anchor,
            anchor,
            size: (0.0, 0.0),
        };
        let step_x = (size.0 + self.gap) / 2.0;
        let step_y = (size.1 + self.gap) / 2.0;
        // Limit displacement so the callout stays near its original position.
        // The notes list retains text that cannot fit in the graph.
        let distance = |callout: &Callout| {
            (callout.center.0 - preferred.0).powi(2) + (callout.center.1 - preferred.1).powi(2)
        };
        let callout = (-4..=4)
            .flat_map(|row| (-4..=4).map(move |col| (col, row)))
            .map(|(col, row)| Callout {
                center: clamp((
                    preferred.0 + col as f32 * step_x,
                    preferred.1 + row as f32 * step_y,
                )),
                size,
                anchor,
            })
            .filter(|candidate| {
                !candidate.overlaps(anchor_box, self.gap)
                    && self.placed.iter().all(|placed| {
                        !candidate.overlaps(*placed, self.gap)
                            && !candidate.crosses_leader(*placed)
                            && !placed.crosses_leader(*candidate)
                    })
            })
            .filter(|candidate| allowed(candidate.center))
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        self.placed.push(callout);
        Some(callout.center)
    }
}

#[cfg(test)]
mod tests {
    use super::Callouts;

    #[test]
    fn clustered_callouts_stay_inside_a_short_plot() {
        let mut layout = Callouts::new(733.0, 135.0, 3.0);
        let size = (120.0, 24.0);
        let preferred = (673.0, 24.0);
        let first = layout.place(preferred, (690.0, 100.0), size);
        assert_eq!(first, Some(preferred));
        for y in [98.0, 102.0, 108.0, 114.0] {
            if let Some(moved) = layout.place(preferred, (680.0, y), size) {
                assert_ne!(moved, preferred);
            }
        }
        assert!(layout.placed.len() >= 3);
        for (i, callout) in layout.placed.iter().enumerate() {
            assert!((60.0..=673.0).contains(&callout.center.0));
            assert!((12.0..=123.0).contains(&callout.center.1));
            for prior in &layout.placed[..i] {
                assert!(!callout.overlaps(*prior, layout.gap));
                assert!(!callout.crosses_leader(*prior));
                assert!(!prior.crosses_leader(*callout));
            }
        }
        assert!(
            layout
                .place(preferred, (600.0, 50.0), (734.0, 24.0))
                .is_none()
        );
    }
}
