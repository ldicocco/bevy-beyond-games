//! The replications of `twin2-compare` (Volume 2, Chapter 20): the complete
//! twin, loaded from its files with its rules and signals, runs the same model
//! as `twin2-core` alone, and the statistics are Chapter 2's.

use twin2_app::compare::{
    HourRow, Window, pairs_needed, read_volume_1, run_core, run_twin,
};
use twin2_app::stats::replications_needed;

// ANCHOR: same_rows_test
#[test]
fn the_complete_twin_gives_the_rows_of_the_core_alone() {
    for seed in [7, 42] {
        let twin = run_twin("line1", seed, 3.0, false);
        assert_eq!(twin.rows, run_core(seed, 3.0), "seed {seed}");
    }
}
// ANCHOR_END: same_rows_test

#[test]
fn a_window_measures_only_the_hours_after_the_warm_up() {
    let row = |good, wip, avg_lead_time_min| HourRow {
        good,
        wip,
        avg_lead_time_min,
    };
    // 10 parts in the warm-up hour at 6 min, then 20 and 30 parts; the
    // averages since the start are 8 min after two hours, 9 after three.
    let rows = [row(10, 4.0, 6.0), row(20, 6.0, 8.0), row(30, 8.0, 9.0)];
    let window = Window {
        warmup_hours: 1,
        hours: 2,
    };
    let [throughput, lead_time, wip] = window.measure(&rows);
    assert_eq!(throughput, 25.0);
    // Lead times after the warm-up: 9 x 60 - 6 x 10 = 480 min for 50 parts.
    assert!((lead_time - 9.6).abs() < 1e-12);
    assert_eq!(wip, 7.0);
}

#[test]
fn pairs_need_half_the_replications_of_two_samples() {
    for (sd, margin) in [(1.0, 0.5), (2.5, 1.1), (0.3, 0.44)] {
        let pairs = pairs_needed(sd, margin, 0.05, 0.8);
        let independent = replications_needed(sd, margin, 0.05, 0.8);
        assert!(
            pairs.abs_diff(independent.div_ceil(2)) <= 1,
            "{pairs}, {independent}"
        );
    }
}

#[test]
fn volume_1_runs_are_read_by_seed_in_hour_order() {
    let text = "seed,hour,good_in_hour,scrapped_in_hour,wip,avg_lead_time_min\n\
                3,1,50,1,8,9.10\n3,2,55,0,9,9.20\n4,1,48,2,7,8.90\n";
    let runs = read_volume_1(text);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[&3][1].good, 55);
    assert_eq!(runs[&4][0].avg_lead_time_min, 8.9);
}
