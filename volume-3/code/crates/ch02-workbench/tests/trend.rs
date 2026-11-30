//! The envelope of a trend keeps what a plot must show.

use ch02_workbench::trend::Trend;

/// A day of one-second samples around 2.0, with one two-second spike.
fn day_with_spike() -> Trend {
    let mut trend = Trend::with_capacity(86_400);
    for i in 0..86_400 {
        let t = f64::from(i);
        let value = if (50_000..50_002).contains(&i) {
            9.0
        } else {
            2.0 + (t * 0.37).sin() * 0.1
        };
        trend.push(t, value);
    }
    trend
}

#[test]
fn the_envelope_has_at_most_two_points_per_column() {
    let trend = day_with_spike();
    let points = trend.envelope(0.0, 86_400.0, 800);
    assert!(points.len() <= 2 * 800 + 2, "{} points", points.len());
}

#[test]
fn the_envelope_keeps_a_short_spike_that_striding_loses() {
    let trend = day_with_spike();
    let envelope = trend.envelope(0.0, 86_400.0, 800);
    assert!(envelope.iter().any(|p| p[1] == 9.0));
    // Keeping every 108th sample gives as many points, and misses it.
    let strided: Vec<f64> = (0..86_400)
        .step_by(108)
        .map(|i| {
            if (50_000..50_002).contains(&i) {
                9.0
            } else {
                2.0
            }
        })
        .collect();
    assert!(strided.iter().all(|&v| v != 9.0));
}

#[test]
fn a_short_range_is_returned_as_it_is() {
    let trend = day_with_spike();
    let points = trend.envelope(1000.0, 1100.0, 800);
    // 101 samples in range, plus one beyond each end.
    assert_eq!(points.len(), 103);
}

#[test]
fn samples_out_of_order_are_dropped_and_the_oldest_go_first() {
    let mut trend = Trend::with_capacity(3);
    trend.push(1.0, 1.0);
    trend.push(2.0, 2.0);
    trend.push(1.5, 9.0); // older than the newest: dropped
    trend.push(3.0, 3.0);
    trend.push(4.0, 4.0); // full: 1.0 goes
    assert_eq!(trend.len(), 3);
    assert_eq!(trend.span(), Some((2.0, 4.0)));
}

#[test]
fn the_envelope_runs_forward_in_time_and_keeps_the_extremes() {
    let trend = day_with_spike();
    let points = trend.envelope(10_000.0, 60_000.0, 300);
    assert!(points.windows(2).all(|pair| pair[0][0] < pair[1][0]));
    // It starts and ends one sample beyond the range, so the line reaches
    // the plot's edges.
    assert_eq!(points.first().unwrap()[0], 9_999.0);
    assert_eq!(points.last().unwrap()[0], 60_001.0);
    let low = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let high = points
        .iter()
        .map(|p| p[1])
        .fold(f64::NEG_INFINITY, f64::max);
    let lowest = (9_999..=60_001)
        .filter(|i| !(50_000..50_002).contains(i))
        .map(|i| 2.0 + (f64::from(i) * 0.37).sin() * 0.1)
        .fold(f64::INFINITY, f64::min);
    assert_eq!(low, lowest);
    assert_eq!(high, 9.0);
}

#[test]
fn an_empty_trend_or_range_has_no_envelope() {
    let empty = Trend::with_capacity(10);
    assert!(empty.is_empty());
    assert_eq!(empty.span(), None);
    assert!(empty.envelope(0.0, 10.0, 100).is_empty());
    // Zero columns are taken as one: at most two points, plus the ends.
    let trend = day_with_spike();
    assert!(trend.envelope(0.0, 86_400.0, 0).len() <= 4);
    assert_eq!(
        trend.last(),
        Some([86_399.0, 2.0 + (86_399.0f64 * 0.37).sin() * 0.1])
    );
}
