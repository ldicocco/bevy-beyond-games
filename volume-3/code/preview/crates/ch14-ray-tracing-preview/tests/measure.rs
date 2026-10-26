use ch14_ray_tracing_preview::measure::FrameStats;

#[test]
fn stats_of_a_steady_run_with_one_hitch() {
    let mut times = vec![10.0; 99];
    times.push(40.0);
    let stats = FrameStats::from_times(&times).unwrap();
    assert_eq!(stats.frames, 100);
    assert!((stats.mean_ms - 10.3).abs() < 1e-9);
    assert_eq!(stats.median_ms, 10.0);
    assert_eq!(stats.p10_ms, 10.0);
    assert_eq!(stats.p90_ms, 10.0);
}

#[test]
fn stats_of_nothing_are_none() {
    assert_eq!(FrameStats::from_times(&[]), None);
}
