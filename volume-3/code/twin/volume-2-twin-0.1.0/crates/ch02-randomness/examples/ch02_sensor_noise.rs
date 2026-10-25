// harness: headless
//! A wash bath and its simulated temperature sensor, each with its own random
//! stream. The sensor's sample rate, noise, quantization and dropouts change
//! what the sensor reports, never what the plant does. Drawing the sensor's
//! noise from the plant's stream shows what goes wrong without that rule.
//!
//! Run with: `cargo run -p ch02-randomness --example ch02_sensor_noise`

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_rand::prelude::*;
use ch02_randomness::line::run_until;
use ch02_randomness::seeds::{global_seed, stream_rng};
use rand::RngExt;
use rand_distr::{Distribution, Exp, Normal, StandardNormal};

const RUN_SEED: u64 = 7;
const HOURS: u32 = 8;

// ANCHOR: plant
/// The plant: a heated wash bath. Parts arrive at random and cool it down;
/// the machine's own heater control pulls it back toward 60 degrees.
#[derive(Component)]
struct Bath {
    temperature: f64,
    until_next_part_s: f64,
    parts: u32,
    min_temperature: f64,
    /// Integral of the temperature over time, for the mean.
    temperature_area: f64,
    elapsed_s: f64,
}

/// The plant's random stream: when parts arrive and how much they cool the bath.
#[derive(Component, Deref, DerefMut)]
struct PartsRng(ChaCha8Rng);
// ANCHOR_END: plant

// ANCHOR: sensor
/// The imperfections of a temperature sensor.
#[derive(Clone, Copy, Debug)]
struct SensorModel {
    /// Time between samples, in seconds.
    period_s: f64,
    /// Standard deviation of the measurement noise, in kelvin.
    noise_sd: f64,
    /// Smallest step the sensor reports (quantization), in kelvin.
    resolution: f64,
    /// Probability that a sample is lost.
    dropout: f64,
}

impl SensorModel {
    const fn new(period_s: f64, noise_sd: f64, resolution: f64, dropout: f64) -> Self {
        Self {
            period_s,
            noise_sd,
            resolution,
            dropout,
        }
    }

    /// One sample: `None` if it was lost. Each sample draws the same amount of
    /// randomness whatever the settings.
    fn read(&self, true_value: f64, rng: &mut ChaCha8Rng) -> Option<f64> {
        let lost = rng.random_bool(self.dropout);
        let noise: f64 = rng.sample(StandardNormal);
        if lost {
            return None;
        }
        let measured = true_value + self.noise_sd * noise;
        Some((measured / self.resolution).round() * self.resolution)
    }
}

/// A simulated sensor: an entity of its own, with a stream of its own.
#[derive(Component)]
struct TemperatureSensor {
    model: SensorModel,
    until_sample_s: f64,
    samples: u32,
    lost: u32,
    max_error: f64,
}
// ANCHOR_END: sensor

/// Where the sensor's randomness comes from in a run.
#[derive(Resource, Clone, Copy, PartialEq)]
enum NoiseSource {
    OwnStream,
    PlantStream,
}

/// Three sensors: period (s), noise (K), resolution (K), probability of loss.
const SENSORS: [(&str, SensorModel); 3] = [
    ("ideal", SensorModel::new(1.0, 0.0, 0.01, 0.0)),
    ("typical", SensorModel::new(1.0, 0.2, 0.1, 0.01)),
    ("cheap", SensorModel::new(5.0, 0.5, 0.5, 0.05)),
];

fn main() {
    println!("Wash bath, {HOURS} h, run seed {RUN_SEED}, temperature sensor TT-201");
    for source in [NoiseSource::OwnStream, NoiseSource::PlantStream] {
        let stream = match source {
            NoiseSource::OwnStream => "its own stream",
            NoiseSource::PlantStream => "the plant's stream",
        };
        println!("\nthe sensor draws from {stream}");
        println!(
            "sensor   every noise  step lost | parts mean T min T | samples lost error"
        );
        let mut plants = Vec::new();
        for (label, model) in SENSORS {
            let (bath, sensor) = run(model, source);
            let settings = format!(
                "{label:<8} {:>3} s {:>5.1} {:>5.2} {:>3.0}%",
                model.period_s,
                model.noise_sd,
                model.resolution,
                model.dropout * 100.0
            );
            let plant = format!(
                "{:>5} {:>6.2} {:>5.2}",
                bath.parts,
                bath.temperature_area / bath.elapsed_s,
                bath.min_temperature
            );
            let readings = format!(
                "{:>7} {:>4} {:>5.2}",
                sensor.samples, sensor.lost, sensor.max_error
            );
            println!("{settings} | {plant} | {readings}");
            plants.push((bath.parts, bath.temperature_area, bath.min_temperature));
        }
        let same = plants.windows(2).all(|pair| pair[0] == pair[1]);
        let answer = if same { "yes" } else { "no" };
        println!("the plant did exactly the same in every row: {answer}");
    }
}

// ANCHOR: run
/// Simulates the bath and its sensor for `HOURS` hours of one-second steps.
fn run(model: SensorModel, source: NoiseSource) -> (Bath, TemperatureSensor) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        EntropyPlugin::<ChaCha8Rng>::with_seed(global_seed(RUN_SEED)),
    ))
    .insert_resource(Time::<Fixed>::from_seconds(1.0))
    .insert_resource(TimeUpdateStrategy::FixedTimesteps(3600))
    .insert_resource(source)
    .add_systems(FixedUpdate, (simulate_bath, sample_sensor).chain());
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * 3600);

    // Each stream's seed comes from the run seed and a name: the station and
    // the purpose for the plant, the tag for the sensor.
    let bath = app
        .world_mut()
        .spawn((
            Bath {
                temperature: 60.0,
                until_next_part_s: 0.0,
                parts: 0,
                min_temperature: 60.0,
                temperature_area: 0.0,
                elapsed_s: 0.0,
            },
            PartsRng(stream_rng(RUN_SEED, "Wash", "parts")),
        ))
        .id();
    let sensor = app
        .world_mut()
        .spawn((
            Name::new("TT-201"),
            TemperatureSensor {
                model,
                until_sample_s: 0.0,
                samples: 0,
                lost: 0,
                max_error: 0.0,
            },
            stream_rng(RUN_SEED, "TT-201", "noise"),
        ))
        .id();

    run_until(&mut app, HOURS);
    let world = app.world_mut();
    let bath = world.entity_mut(bath).take::<Bath>().unwrap();
    let sensor = world
        .entity_mut(sensor)
        .take::<TemperatureSensor>()
        .unwrap();
    (bath, sensor)
}
// ANCHOR_END: run

// ANCHOR: simulate_bath
fn simulate_bath(time: Res<Time>, bath: Single<(&mut Bath, &mut PartsRng)>) {
    let dt = time.delta_secs_f64();
    let (mut bath, mut rng) = bath.into_inner();
    bath.until_next_part_s -= dt;
    if bath.until_next_part_s <= 0.0 {
        // A cold part takes about 0.8 K out of the bath.
        let cooling: f64 = Normal::new(0.8, 0.2).unwrap().sample(&mut rng.0);
        bath.temperature -= cooling.max(0.0);
        bath.parts += 1;
        bath.until_next_part_s = Exp::new(1.0 / 40.0).unwrap().sample(&mut rng.0);
    }
    // The machine's heater control acts on the true temperature; losses pull
    // the bath toward the 20 degrees of the hall.
    let heating = (0.02 + 0.05 * (60.0 - bath.temperature)).clamp(0.0, 0.08);
    let losses = 0.0005 * (bath.temperature - 20.0);
    bath.temperature += (heating - losses) * dt;
    bath.min_temperature = bath.min_temperature.min(bath.temperature);
    bath.temperature_area += bath.temperature * dt;
    bath.elapsed_s += dt;
}
// ANCHOR_END: simulate_bath

// ANCHOR: sample_sensor
fn sample_sensor(
    time: Res<Time>,
    source: Res<NoiseSource>,
    bath: Single<(&Bath, &mut PartsRng)>,
    mut sensors: Query<(&mut TemperatureSensor, &mut ChaCha8Rng)>,
) {
    let (bath, mut plant_rng) = bath.into_inner();
    for (mut sensor, mut own_rng) in &mut sensors {
        sensor.until_sample_s -= time.delta_secs_f64();
        if sensor.until_sample_s > 0.0 {
            continue;
        }
        sensor.until_sample_s += sensor.model.period_s;
        let rng: &mut ChaCha8Rng = match *source {
            NoiseSource::OwnStream => &mut own_rng,
            NoiseSource::PlantStream => &mut plant_rng,
        };
        sensor.samples += 1;
        match sensor.model.read(bath.temperature, rng) {
            None => sensor.lost += 1,
            Some(reading) => {
                let error = (reading - bath.temperature).abs();
                sensor.max_error = sensor.max_error.max(error);
            }
        }
    }
}
// ANCHOR_END: sample_sensor
