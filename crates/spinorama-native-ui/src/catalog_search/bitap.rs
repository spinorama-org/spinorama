// Copyright 2017 Kirollos Risk
// SPDX-License-Identifier: Apache-2.0
// Adapted from Fuse.js 7.5.0 in Rust for Spinorama's fixed search settings.
// See LICENSE-FUSE in the crate directory.

const THRESHOLD: f64 = 0.6;
const DISTANCE: f64 = 100.0;
const MIN_SCORE: f64 = 0.001;
const WORD_BITS: usize = u32::BITS as usize;

pub(super) struct Bitap {
    pattern: Vec<u16>,
    chunks: Vec<Chunk>,
}

struct Chunk {
    offset: usize,
    symbols: [u32; 128],
}

impl Bitap {
    pub(super) fn new(word: &str) -> Self {
        let pattern: Vec<_> = word.encode_utf16().collect();
        let chunks = (0..pattern.len())
            .step_by(WORD_BITS)
            .map(|start| {
                // Overlap the final chunk so Fuse scores it at full width.
                let offset = start.min(pattern.len().saturating_sub(WORD_BITS));
                let units = &pattern[offset..(offset + WORD_BITS).min(pattern.len())];
                let mut symbols = [0; 128];
                for (bit, &symbol) in units.iter().rev().enumerate() {
                    if let Some(mask) = symbols.get_mut(usize::from(symbol)) {
                        *mask |= 1 << bit;
                    }
                }
                Chunk { offset, symbols }
            })
            .collect();
        Self { pattern, chunks }
    }

    pub(super) fn score(&self, field: &[u16]) -> Option<f64> {
        if self.pattern == field {
            return (field.len() >= 2).then_some(0.0);
        }
        let mut any = false;
        let mut sum = 0.0;
        for chunk in &self.chunks {
            let pattern =
                &self.pattern[chunk.offset..(chunk.offset + WORD_BITS).min(self.pattern.len())];
            let (matched, score) = chunk.score(pattern, field);
            any |= matched;
            sum += score;
        }
        any.then(|| sum / self.chunks.len() as f64)
    }
}

impl Chunk {
    fn score(&self, pattern: &[u16], field: &[u16]) -> (bool, f64) {
        let expected = self.offset.min(field.len());
        let width = pattern.len();
        let distance = |errors, location: usize| {
            errors as f64 / width as f64 + expected.abs_diff(location) as f64 / DISTANCE
        };
        let mut threshold = THRESHOLD;
        let mut matching = vec![false; field.len()];
        let mut exact_end = expected;
        for (start, window) in field.windows(width).enumerate().skip(expected) {
            if start >= exact_end && window == pattern {
                threshold = threshold.min(distance(0, start));
                exact_end = start + width;
                matching[start..exact_end].fill(true);
            }
        }

        let symbol = |unit| self.symbols.get(usize::from(unit)).copied().unwrap_or(0);
        let remaining: Vec<_> = field.iter().map(|unit| symbol(*unit)).collect();
        let last_bit = 1 << (width - 1);
        let mut previous = vec![0u32; field.len() + 2];
        let mut current = previous.clone();
        let mut best = None;
        let mut final_score = 1.0;
        for errors in 0..width {
            current.fill(0);
            current[field.len() + 1] = (1 << errors) - 1;
            let mut column = field.len();
            while column > 0 && (column > expected || distance(errors, column - 1) <= threshold) {
                let position = column - 1;
                let exact = ((current[column + 1] << 1) | 1) & remaining[position];
                let edits = if errors == 0 {
                    0
                } else {
                    let across = previous[column + 1];
                    ((across | previous[column]) << 1) | 1 | across
                };
                current[column] = exact | edits;
                if current[column] & last_bit != 0 {
                    final_score = distance(errors, position);
                    if final_score <= threshold {
                        threshold = final_score;
                        best = Some((position, errors));
                        if position <= expected {
                            break;
                        }
                    }
                }
                column -= 1;
            }
            if distance(errors + 1, expected) > threshold {
                break;
            }
            std::mem::swap(&mut current, &mut previous);
        }
        let matched = best.is_some_and(|(position, errors)| {
            let end = field.len().min(position + width + errors);
            for index in position..end {
                matching[index] |= remaining[index] != 0;
            }
            matching.windows(2).any(|pair| pair == [true, true])
        });
        (matched, final_score.max(MIN_SCORE))
    }
}
