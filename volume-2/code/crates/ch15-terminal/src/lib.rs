//! Shared code of the Chapter 15 programs: Volume 1's SIR epidemic, and two
//! small helpers for terminal dashboards.

use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;

pub mod epidemic;

// ANCHOR: wall_clock_interval
/// A run condition that is true at most once per `period` of wall-clock
/// time, and on its first evaluation.
///
/// It reads `std::time::Instant`, not Bevy's clocks: when a program drives
/// its app with `TimeUpdateStrategy::FixedTimesteps` or `ManualDuration`,
/// even `Time<Real>` advances by the simulated amount, not by wall time.
pub fn wall_clock_interval(period: Duration) -> impl FnMut() -> bool + Clone {
    let mut next_due: Option<Instant> = None;
    move || {
        let now = Instant::now();
        match next_due {
            Some(due) if now < due => false,
            _ => {
                next_due = Some(now + period);
                true
            }
        }
    }
}
// ANCHOR_END: wall_clock_interval

// ANCHOR: buffer_to_text
/// The characters of a ratatui buffer as plain text, one line per row,
/// without trailing spaces. Colors and other styles are dropped.
pub fn buffer_to_text(buffer: &Buffer) -> String {
    let width = usize::from(buffer.area.width);
    buffer
        .content
        .chunks(width)
        .map(|row| {
            let mut line = String::new();
            let mut cells = row.iter();
            while let Some(cell) = cells.next() {
                let symbol = cell.symbol();
                line.push_str(symbol);
                // A wide character covers the next cell(s); those hold a
                // placeholder that must not be printed.
                let covered = unicode_width(symbol).saturating_sub(1);
                cells.by_ref().take(covered).for_each(drop);
            }
            format!("{}\n", line.trim_end())
        })
        .collect()
}
// ANCHOR_END: buffer_to_text

/// Display width of a cell's symbol (1 for everything the dashboards draw,
/// 2 for wide characters such as CJK ideographs).
fn unicode_width(symbol: &str) -> usize {
    use ratatui::text::Span;
    Span::raw(symbol).width()
}
