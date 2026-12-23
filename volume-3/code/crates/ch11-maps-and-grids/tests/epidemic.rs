//! The epidemic model: reproducible, conservative, and as slow as its agents.

use ch11_maps_and_grids::epidemic::{CellCounts, Epidemic, EpidemicParams, Health};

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
                cells += u32::from(model.counts(x, y).total());
            }
        }
        assert_eq!(cells, agents);
        assert_eq!(u32::from(model.totals().total()), agents);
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

#[test]
fn susceptibles_only_fall_and_recovered_only_rise() {
    let mut model = Epidemic::new(EpidemicParams::default());
    let mut before = model.totals();
    for day in 1..=40 {
        model.step();
        let now = model.totals();
        assert_eq!(model.day, day);
        assert!(now.susceptible <= before.susceptible, "day {day}");
        assert!(now.recovered >= before.recovered, "day {day}");
        before = now;
    }
    assert!(before.recovered > 0 && before.susceptible < 30_000);
}

#[test]
fn the_agents_in_a_cell_are_its_counts() {
    let mut model = Epidemic::new(EpidemicParams::default());
    // Day 0: the first cases, all in the center cell, which is infected
    // from the start.
    assert_eq!(model.counts(50, 50).infected, 20);
    assert_eq!(model.first_infected(50, 50), Some(0));
    for _ in 0..25 {
        model.step();
    }
    for (x, y) in [(50, 50), (0, 0), (99, 99), (61, 42)] {
        let agents = model.agents_in(x, y);
        let counts = model.counts(x, y);
        assert_eq!(agents.len(), usize::from(counts.total()), "({x}, {y})");
        let infected = agents
            .iter()
            .filter(|&&i| model.agents[i].health == Health::Infected)
            .count();
        assert_eq!(infected, usize::from(counts.infected), "({x}, {y})");
    }
    assert_eq!(model.first_infected(50, 50), Some(0));
}

#[test]
fn without_transmission_the_first_cases_only_recover() {
    let params = EpidemicParams {
        transmission: 0.0,
        // A probability of 1 a day: every infected agent recovers at once.
        infectious_days: 1.0,
        ..EpidemicParams::default()
    };
    let mut model = Epidemic::new(params);
    model.step();
    let totals = model.totals();
    assert_eq!(
        (totals.susceptible, totals.infected, totals.recovered),
        (29_980, 0, 20)
    );
}

#[test]
fn agents_are_counted_by_compartment() {
    let mut counts: CellCounts =
        [Health::Infected, Health::Susceptible, Health::Infected]
            .into_iter()
            .collect();
    counts += Health::Recovered;
    assert_eq!(
        counts,
        CellCounts {
            susceptible: 1,
            infected: 2,
            recovered: 1,
        }
    );
    assert_eq!(counts.total(), 4);
    // On day 0, only the first cases are infected.
    let totals = Epidemic::new(EpidemicParams::default()).totals();
    assert_eq!(
        (totals.susceptible, totals.infected, totals.recovered),
        (29_980, 20, 0)
    );
}
