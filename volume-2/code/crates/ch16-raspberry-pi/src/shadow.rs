//! The edge twin's model of the drying bench, in shadow mode: it is fed the
//! relay's measured state (an input) and predicts the plate's temperature
//! (an output), which the node measures; the difference is the residual.
//!
//! The model is the bench's own first-order law (Chapter 14): the plate
//! settles toward 50 degC while the relay is on and toward 22 degC while it
//! is off, with a time constant of 8 s. A failed thermostat breaks the law,
//! and the residual grows before any limit is reached.

use crate::sim::{AMBIENT_C, HEATED_C, TIME_CONSTANT_S};

// ANCHOR: plate_model
/// A first-order model of the heated plate, advanced exactly between the
/// times of the readings that drive it.
#[derive(Clone, Debug)]
pub struct PlateModel {
    pub ambient_c: f64,
    pub heated_c: f64,
    pub tau_s: f64,
    /// The predicted temperature at `at_s`, once a measurement started it.
    predicted: Option<f64>,
    at_s: f64,
    relay: bool,
}

impl PlateModel {
    /// The bench's nominal parameters.
    pub fn nominal() -> Self {
        Self {
            ambient_c: AMBIENT_C,
            heated_c: HEATED_C,
            tau_s: TIME_CONSTANT_S,
            predicted: None,
            at_s: 0.0,
            relay: false,
        }
    }

    /// Moves the prediction forward to `to_s` with the current relay state:
    /// `T(t + dt) = target + (T(t) - target) e^(-dt / tau)`.
    fn advance(&mut self, to_s: f64) {
        if let Some(t) = self.predicted.as_mut() {
            let dt = (to_s - self.at_s).max(0.0);
            let target = if self.relay {
                self.heated_c
            } else {
                self.ambient_c
            };
            *t = target + (*t - target) * (-dt / self.tau_s).exp();
        }
        self.at_s = self.at_s.max(to_s);
    }

    /// The relay was measured `on` at `at_s`: an input of the model.
    pub fn relay(&mut self, on: bool, at_s: f64) {
        self.advance(at_s);
        self.relay = on;
    }

    /// The plate was measured at `at_s`: returns the residual, measured
    /// minus predicted at that same instant. The first measurement only
    /// starts the model.
    pub fn measured(&mut self, celsius: f64, at_s: f64) -> Option<f64> {
        self.advance(at_s);
        match self.predicted {
            Some(predicted) => Some(celsius - predicted),
            None => {
                self.predicted = Some(celsius);
                None
            }
        }
    }

    pub fn predicted(&self) -> Option<f64> {
        self.predicted
    }
}
// ANCHOR_END: plate_model

// ANCHOR: drift
/// Raises an alarm when the residual stays above a bound for several
/// measurements in a row, and clears it when it stays below half of it.
#[derive(Clone, Debug, Default)]
pub struct Drift {
    above: u32,
    below: u32,
    pub raised: bool,
}

impl Drift {
    pub const BOUND_K: f64 = 3.0;
    pub const COUNT: u32 = 3;

    /// Returns the new state when it changes.
    pub fn update(&mut self, residual: f64) -> Option<bool> {
        if residual.abs() > Self::BOUND_K {
            (self.above, self.below) = (self.above + 1, 0);
        } else if residual.abs() < Self::BOUND_K / 2.0 {
            (self.above, self.below) = (0, self.below + 1);
        }
        let changed = if !self.raised && self.above >= Self::COUNT {
            Some(true)
        } else if self.raised && self.below >= Self::COUNT {
            Some(false)
        } else {
            None
        };
        if let Some(raised) = changed {
            self.raised = raised;
        }
        changed
    }
}
// ANCHOR_END: drift

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Bench;

    /// The model against the simulated bench itself, measured once a second.
    fn run(runaway_at_s: Option<f64>) -> (f64, Option<f64>) {
        let (mut bench, mut model, mut drift) =
            (Bench::new(1), PlateModel::nominal(), Drift::default());
        let (dt, mut largest, mut raised_at) = (0.002, 0.0f64, None);
        for step in 1..=10_000 {
            let t = f64::from(step) * dt;
            if t >= 1.5 && !bench.relay {
                bench.relay = true;
                model.relay(true, t);
            }
            bench.runaway = runaway_at_s.is_some_and(|at| t >= at);
            bench.step(t, dt);
            // The node measures once a second.
            if step % 500 == 0
                && let Some(r) = model.measured(bench.plate_c, t)
            {
                largest = largest.max(r.abs());
                if drift.update(r) == Some(true) {
                    raised_at.get_or_insert(t);
                }
            }
        }
        (largest, raised_at)
    }

    #[test]
    fn the_nominal_bench_matches_its_model() {
        let (largest, raised_at) = run(None);
        assert!(largest < 0.05, "largest residual {largest}");
        assert_eq!(raised_at, None);
    }

    #[test]
    fn the_model_follows_the_first_order_law() {
        let mut model = PlateModel::nominal();
        model.relay(true, 0.0); // before any measurement: no prediction yet
        assert_eq!(model.measured(22.0, 1.0), None);
        assert_eq!(model.predicted(), Some(22.0));
        // One time constant later: 1 - 1/e of the way to the heated plate.
        let expected = 50.0 - 28.0 * (-1.0f64).exp();
        let residual = model.measured(expected, 9.0).unwrap();
        assert!(residual.abs() < 1e-9, "{residual}");
        // Off again: back toward the ambient temperature.
        model.relay(false, 9.0);
        let residual = model.measured(22.0, 1000.0).unwrap();
        assert!(residual.abs() < 1e-9, "{residual}");
        // A reading from the past does not move the model back.
        assert!(model.measured(22.0, 500.0).unwrap().abs() < 1e-9);
    }

    #[test]
    fn drift_needs_three_in_a_row_both_ways() {
        let mut drift = Drift::default();
        let changes: Vec<Option<bool>> =
            [4.0, 4.0, 2.0, 4.0, -4.0, 4.0, 2.0, 1.0, 0.5, 1.0]
                .into_iter()
                .map(|residual| drift.update(residual))
                .collect();
        // A residual between half the bound and the bound counts for
        // neither side, and breaks no run.
        assert_eq!(
            changes,
            [
                None,
                None,
                None,
                Some(true),
                None,
                None,
                None,
                None,
                None,
                Some(false)
            ]
        );
        assert!(!drift.raised);
    }

    #[test]
    fn a_runaway_raises_drift_before_the_interlock() {
        let (_, raised_at) = run(Some(8.0));
        // The node's interlock trips at 60 degC, about 12.5 s into this run.
        let raised_at = raised_at.expect("drift raised");
        assert!((9.0..12.0).contains(&raised_at), "raised at {raised_at}");
    }
}
