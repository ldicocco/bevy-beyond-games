//! The envelope of a trend keeps what a plot must show.

use ch02_workbench::trend::Trend;

/// A day of one-second samples around 2.0, with one two-second spike.
fn day_with_spike() -> Trend {
    let mut trend = Trend::with_capacity(86_400);
    for i in 0..86_400 {
        let t = i as f64;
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
