//! The epidemic model: reproducible, conservative, and as slow as its agents.

use ch11_maps_and_grids::epidemic::{Epidemic, EpidemicParams};

#[test]
fn same_seed_same_epidemic() {
    let mut a = Epidemic::new(EpidemicParams::default());
    let mut b = Epidemic::new(EpidemicParams::default());
    for _ in 0..30 {
        a.step();
        b.step();
    }
    assert_eq!(a.totals(), b.totals());
    for y in 0..100 {
        for x in 0..100 {
            assert_eq!(a.counts(x, y), b.counts(x, y));
        }
    }
}

#[test]
fn every_agent_is_counted_once() {
    let params = EpidemicParams::default();
    let agents = params.agents;
    let mut model = Epidemic::new(params);
    for _ in 0..20 {
        model.step();
        let mut cells = 0u32;
        for y in 0..100 {
            for x in 0..100 {
                cells += model.counts(x, y).total() as u32;
            }
        }
        assert_eq!(cells, agents);
        assert_eq!(model.totals().total() as u32, agents);
    }
}

// ANCHOR: front_test
/// Agents move at most one cell a day, so the infection cannot reach a cell
/// earlier than its distance from the first case, in cells.
#[test]
fn the_front_never_outruns_the_agents() {
    let mut model = Epidemic::new(EpidemicParams::default());
    for _ in 0..60 {
        model.step();
    }
    let ring = |a: u32, b: u32| a.abs_diff(b).min(100 - a.abs_diff(b));
    for y in 0..100 {
        for x in 0..100 {
            if let Some(day) = model.first_infected(x, y) {
                assert!(
                    day >= ring(x, 50).max(ring(y, 50)),
                    "({x}, {y}) on day {day}"
                );
            }
        }
    }
}
// ANCHOR_END: front_test
