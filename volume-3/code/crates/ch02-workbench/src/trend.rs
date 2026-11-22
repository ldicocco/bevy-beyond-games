//! Long signal histories, and how to draw them with far fewer points.

use std::collections::VecDeque;

// ANCHOR: trend
/// The history of one signal: samples `[t, value]` in device time, oldest
/// first, at most `capacity` of them.
#[derive(Clone, Debug)]
pub struct Trend {
    samples: VecDeque<[f64; 2]>,
    capacity: usize,
}
// ANCHOR_END: trend

impl Trend {
    /// An empty history that keeps at most `capacity` samples.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    // ANCHOR: push
    /// Appends a sample. Device time never runs backwards within one
    /// signal; a sample older than the newest one is a device fault, and is
    /// dropped so that the history stays sorted.
    pub fn push(&mut self, t: f64, value: f64) {
        if self.samples.back().is_some_and(|last| t < last[0]) {
            return;
        }
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back([t, value]);
    }
    // ANCHOR_END: push

    /// The number of samples kept.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether there is no sample yet.
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// The time span covered, oldest to newest sample.
    pub fn span(&self) -> Option<(f64, f64)> {
        Some((self.samples.front()?[0], self.samples.back()?[0]))
    }

    /// The newest sample.
    pub fn last(&self) -> Option<[f64; 2]> {
        self.samples.back().copied()
    }

    // ANCHOR: envelope
    /// The samples between `t0` and `t1`, reduced to at most two per column
    /// when there are more than that: the lowest and the highest value of
    /// each of `columns` equal slices of time, in the order they occurred.
    /// A line through them covers nearly the same pixels as the full line.
    pub fn envelope(&self, t0: f64, t1: f64, columns: usize) -> Vec<[f64; 2]> {
        // One sample beyond each end, so the line reaches the plot's edges.
        let start = self
            .samples
            .partition_point(|s| s[0] < t0)
            .saturating_sub(1);
        let end =
            (self.samples.partition_point(|s| s[0] <= t1) + 1).min(self.samples.len());
        if start >= end {
            return Vec::new();
        }
        let visible = self.samples.range(start..end);
        let columns = columns.max(1);
        if end - start <= 2 * columns {
            return visible.copied().collect();
        }

        let width = (t1 - t0) / columns as f64;
        let column_of =
            |t: f64| ((t - t0) / width).floor().clamp(-1.0, columns as f64) as i64;
        let mut out = Vec::with_capacity(2 * columns + 4);
        let mut current: Option<(i64, [f64; 2], [f64; 2])> = None; // column, min, max
        for &sample in visible {
            let column = column_of(sample[0]);
            match &mut current {
                Some((c, min, max)) if *c == column => {
                    if sample[1] < min[1] {
                        *min = sample;
                    }
                    if sample[1] > max[1] {
                        *max = sample;
                    }
                }
                _ => {
                    if let Some((_, min, max)) = current.take() {
                        push_pair(&mut out, min, max);
                    }
                    current = Some((column, sample, sample));
                }
            }
        }
        if let Some((_, min, max)) = current {
            push_pair(&mut out, min, max);
        }
        out
    }
    // ANCHOR_END: envelope
}

/// The minimum and maximum of one column, earlier one first.
fn push_pair(out: &mut Vec<[f64; 2]>, min: [f64; 2], max: [f64; 2]) {
    if min == max {
        out.push(min);
    } else if min[0] <= max[0] {
        out.extend([min, max]);
    } else {
        out.extend([max, min]);
    }
}
