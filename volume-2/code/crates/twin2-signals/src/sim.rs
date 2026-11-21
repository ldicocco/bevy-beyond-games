//! The simulation source: signals fed from the application's own model.
//!
//! The model writes the true value of each simulated signal into
//! [`TrueValue`]. The source samples it at the signal's period, passes it
//! through the sensor's [`Imperfections`], and delivers it as a sample. For
//! an actuator, the source hands the command to the model in [`Actuation`];
//! the model writes the actuator's true state back into `TrueValue`, and
//! that becomes the feedback.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_rand::prelude::ChaCha8Rng;
use rand::RngExt;
use rand_distr::{Exp1, StandardNormal};

use crate::SignalSystems;
use crate::layer::{Sample, SignalClock};
use crate::model::*;
use crate::seeds::stream_rng;

/// Times closer than this count as equal (fixed steps are sums of floats).
const EPSILON_S: f64 = 1e-9;

// ANCHOR: model_side
/// Marks the source entity of the simulation.
#[derive(Component, Reflect, Debug, Default, Clone, Copy)]
#[reflect(Component)]
pub struct SimulationSource;

/// The model's side of a simulated signal: for a sensor, the true value of
/// what it measures; for an actuator, its true state (a speed, a closed
/// contactor). Written by the model.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct TrueValue(pub Value);

/// On a simulated actuator: the command as it reached the actuator.
/// Written by the simulation source, read by the model.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct Actuation(pub Value);
// ANCHOR_END: model_side

// ANCHOR: imperfections
/// How a simulated sensor's readings differ from the true value.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Default)]
pub struct Imperfections {
    /// Standard deviation of Gaussian noise, in the signal's unit.
    pub noise_sd: f64,
    /// Smallest step the sensor reports (0: no quantization).
    pub resolution: f64,
    /// Time from measuring a value to its arrival in the application.
    pub delay_s: f64,
    /// Probability that a sample is lost on its way.
    pub dropout: f64,
    /// Probability per sample that the sensor freezes at its last value...
    pub stuck: f64,
    /// ...for an exponentially distributed time with this mean.
    pub stuck_mean_s: f64,
}

/// The sensor's own random stream (Chapter 2): owner = tag, purpose `noise`.
#[derive(Component, Reflect, Clone, Debug, Deref, DerefMut)]
#[reflect(Component)]
pub struct NoiseRng(pub ChaCha8Rng);
// ANCHOR_END: imperfections

impl Imperfections {
    /// A perfect sensor.
    pub const IDEAL: Imperfections = Imperfections {
        noise_sd: 0.0,
        resolution: 0.0,
        delay_s: 0.0,
        dropout: 0.0,
        stuck: 0.0,
        stuck_mean_s: 0.0,
    };
}

/// The simulation source's state for one signal.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct SimulatedSignal {
    pub imperfections: Imperfections,
    /// Samples measured but not yet arrived: (arrival, measured at, value).
    in_flight: VecDeque<(f64, f64, Value)>,
    next_sample_s: f64,
    /// A frozen value and the time it thaws.
    stuck: Option<(Value, f64)>,
    /// The last value sent, for signals that report only on change.
    last_sent: Option<Value>,
    /// Samples measured, and samples lost on the way.
    pub measured: u64,
    pub lost: u64,
}

impl SimulatedSignal {
    pub fn new(imperfections: Imperfections) -> Self {
        Self {
            imperfections,
            in_flight: VecDeque::new(),
            next_sample_s: 0.0,
            stuck: None,
            last_sent: None,
            measured: 0,
            lost: 0,
        }
    }
}

/// The components that make `tag` a simulated signal, seeded from the run
/// seed and the tag. `initial` is the model's value before its first step.
pub fn simulated(
    run_seed: u64,
    tag: &str,
    initial: Value,
    imperfections: Imperfections,
) -> impl Bundle {
    (
        TrueValue(initial),
        SimulatedSignal::new(imperfections),
        NoiseRng(stream_rng(run_seed, tag, "noise")),
    )
}

// ANCHOR: measure
impl SimulatedSignal {
    /// One measurement of `truth` at `now`: `None` if the sample is lost.
    /// Every call draws the same random numbers in the same order, whatever
    /// the settings, so changing one imperfection leaves the others' draws
    /// alone (Chapter 2).
    fn measure(
        &mut self,
        truth: Value,
        now: f64,
        rng: &mut ChaCha8Rng,
    ) -> Option<Value> {
        let lose: f64 = rng.random();
        let noise: f64 = rng.sample(StandardNormal);
        let stick: f64 = rng.random();
        let stuck_for: f64 = rng.sample(Exp1);
        let imperfect = self.imperfections;
        self.measured += 1;

        if self.stuck.is_some_and(|(_, until)| now >= until) {
            self.stuck = None;
        }
        let value = match (self.stuck, truth) {
            (Some((frozen, _)), _) => frozen,
            (None, Value::Number(x)) => {
                let noisy = x + imperfect.noise_sd * noise;
                Value::Number(quantize(noisy, imperfect.resolution))
            }
            (None, Value::Bool(b)) => Value::Bool(b),
        };
        if self.stuck.is_none() && stick < imperfect.stuck {
            self.stuck = Some((value, now + imperfect.stuck_mean_s * stuck_for));
        }
        if lose < imperfect.dropout {
            self.lost += 1;
            return None;
        }
        Some(value)
    }
}

fn quantize(x: f64, resolution: f64) -> f64 {
    if resolution > 0.0 {
        (x / resolution).round() * resolution
    } else {
        x
    }
}
// ANCHOR_END: measure

// ANCHOR: sample_simulated
/// `Acquire`: delivers the samples whose delay has passed, and measures the
/// signals whose next sample is due. Signals without a period are measured
/// every step and report only when their value changes.
fn sample_simulated(
    clock: Res<SignalClock>,
    sources: Query<&Feeds, With<SimulationSource>>,
    mut signals: Query<(&Signal, &TrueValue, &mut SimulatedSignal, &mut NoiseRng)>,
    mut samples: MessageWriter<Sample>,
) {
    let now = clock.now_s;
    for feeds in &sources {
        for entity in feeds.iter() {
            let Ok((signal, truth, mut sim, mut rng)) = signals.get_mut(entity) else {
                continue;
            };
            while let Some(&(arrival, at_s, value)) = sim.in_flight.front()
                && arrival <= now + EPSILON_S
            {
                sim.in_flight.pop_front();
                samples.write(Sample {
                    signal: entity,
                    value,
                    at_s,
                    arrived_s: now,
                    quality: Quality::Good,
                });
            }
            if now + EPSILON_S < sim.next_sample_s {
                continue;
            }
            sim.next_sample_s = match signal.period_s {
                // Keep the phase, but never catch up with a burst of samples.
                Some(period) if sim.next_sample_s + period > now => {
                    sim.next_sample_s + period
                }
                Some(period) => now + period,
                None => now,
            };
            let Some(value) = sim.measure(truth.0, now, &mut rng) else {
                continue;
            };
            if signal.period_s.is_none() && sim.last_sent == Some(value) {
                continue;
            }
            sim.last_sent = Some(value);
            let delay = sim.imperfections.delay_s;
            if delay > 0.0 {
                sim.in_flight.push_back((now + delay, now, value));
            } else {
                samples.write(Sample {
                    signal: entity,
                    value,
                    at_s: now,
                    arrived_s: now,
                    quality: Quality::Good,
                });
            }
        }
    }
}
// ANCHOR_END: sample_simulated

// ANCHOR: deliver_commands
/// `Dispatch`: hands pending commands to the model. In a simulation the
/// command arrives at once; the model decides how fast the actuator follows.
fn deliver_commands(
    clock: Res<SignalClock>,
    sources: Query<&Feeds, With<SimulationSource>>,
    mut actuators: Query<&mut ActuatorCommand>,
    mut commands: Commands,
) {
    let now = clock.now_s;
    for feeds in &sources {
        for entity in feeds.iter() {
            let Ok(mut command) = actuators.get_mut(entity) else {
                continue;
            };
            if let (CommandState::Pending, Some(value)) = (command.state, command.value)
            {
                commands.entity(entity).insert(Actuation(value));
                command.transition(entity, CommandState::Sent, now, &mut commands);
            }
        }
    }
}
// ANCHOR_END: deliver_commands

// ANCHOR: stuck_at
/// A sensor fault on purpose, for commissioning drills (Chapter 19): the
/// simulated sensor reports this value whatever the plant does. A reed
/// switch welded shut, a barrier knocked out of line, a broken wire on a
/// contact that then reads open. Insert it on the signal's entity, and
/// remove it to repair the sensor.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct StuckAt(pub Value);

/// `Acquire`, before the source measures: a stuck sensor's true value is
/// the one it is stuck at. The plant writes the real value again at its
/// next step, so a repaired sensor reports the plant at once.
fn apply_stuck(mut signals: Query<(&StuckAt, &mut TrueValue)>) {
    for (stuck, mut truth) in &mut signals {
        truth.0 = stuck.0;
    }
}
// ANCHOR_END: stuck_at

/// The simulation as a source. Spawn an entity with [`SimulationSource`]
/// and point signals at it with [`FedBy`].
pub struct SimulationSourcePlugin;

impl Plugin for SimulationSourcePlugin {
    fn build(&self, app: &mut App) {
        let schedule = crate::signal_schedule(app, "SimulationSourcePlugin");
        app.register_type::<(SimulationSource, TrueValue, Actuation)>()
            .register_type::<(SimulatedSignal, NoiseRng, StuckAt)>()
            .add_systems(
                schedule,
                (
                    (apply_stuck, sample_simulated)
                        .chain()
                        .in_set(SignalSystems::Acquire),
                    deliver_commands.in_set(SignalSystems::Dispatch),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use rand::RngExt;

    use super::*;

    #[test]
    fn every_measurement_draws_the_same_numbers_whatever_the_settings() {
        let noisy = Imperfections {
            noise_sd: 0.5,
            resolution: 0.1,
            dropout: 0.5,
            stuck: 0.5,
            stuck_mean_s: 3.0,
            ..Imperfections::IDEAL
        };
        let next_draw = |imperfections| {
            let mut sim = SimulatedSignal::new(imperfections);
            let mut rng = stream_rng(7, "cell.oven_temp", "noise");
            for step in 0..20 {
                sim.measure(Value::Number(180.0), f64::from(step) * 0.1, &mut rng);
            }
            rng.random::<u64>()
        };
        assert_eq!(next_draw(Imperfections::IDEAL), next_draw(noisy));
    }

    #[test]
    fn a_perfect_sensor_reports_the_truth_and_a_coarse_one_rounds_it() {
        let mut rng = stream_rng(7, "cell.oven_temp", "noise");
        let mut ideal = SimulatedSignal::new(Imperfections::IDEAL);
        let truth = Value::Number(182.37);
        assert_eq!(ideal.measure(truth, 0.0, &mut rng), Some(truth));
        let mut coarse = SimulatedSignal::new(Imperfections {
            resolution: 0.5,
            ..Imperfections::IDEAL
        });
        let measured = coarse.measure(truth, 0.0, &mut rng);
        assert_eq!(measured, Some(Value::Number(182.5)));
        assert_eq!(quantize(-0.26, 0.5), -0.5);
    }

    #[test]
    fn a_lost_sample_is_counted() {
        let mut rng = stream_rng(7, "cell.exit_barrier", "noise");
        let mut sim = SimulatedSignal::new(Imperfections {
            dropout: 1.0,
            ..Imperfections::IDEAL
        });
        assert_eq!(sim.measure(Value::Bool(true), 0.0, &mut rng), None);
        assert_eq!((sim.measured, sim.lost), (1, 1));
    }

    #[test]
    fn a_frozen_sensor_repeats_its_value_until_it_thaws() {
        let mut rng = stream_rng(7, "cell.oven_temp", "noise");
        let mut sim = SimulatedSignal::new(Imperfections {
            stuck: 1.0,
            stuck_mean_s: 1e6,
            ..Imperfections::IDEAL
        });
        let first = sim.measure(Value::Number(20.0), 0.0, &mut rng);
        let later = sim.measure(Value::Number(25.0), 1.0, &mut rng);
        assert_eq!((first, later), (Some(Value::Number(20.0)), first));
        let (_, until) = sim.stuck.unwrap();
        sim.imperfections.stuck = 0.0;
        let thawed = sim.measure(Value::Number(25.0), until, &mut rng);
        assert_eq!(thawed, Some(Value::Number(25.0)));
    }
}
