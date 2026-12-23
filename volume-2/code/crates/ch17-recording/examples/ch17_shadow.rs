// harness: headless timeout=120
//! Shadow mode against a recording: the belt's inputs (parts passing the
//! entry barrier, the drive's measured speed) are replayed from the file
//! into a model of the belt, which predicts when each part will reach the
//! exit barrier. The prediction is compared with the exit barrier that was
//! recorded, at device time: the difference, the residual, is the model's
//! error. Three models that disagree about the distance between the two
//! barriers show how the residual calibrates a model.
//!
//! Demonstrates: a partial replay (three signals, selected by tag and read
//! through MCAP's topic filter), a model fed by replayed inputs, edges as
//! events with device time, residuals.
//!
//! Run with: `cargo run -p ch17-recording --example ch17_shadow`

use std::collections::VecDeque;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ch06_signals::cell::STEP_S;
use ch17_recording::open_or_record;
use ch17_recording::replay::{recording_time, spawn_replay};
use twin2_recording::prelude::*;
use twin2_signals::prelude::*;

// ANCHOR: model
/// The twin's model of the belt: parts enter at the entry barrier, ride at
/// the speed the drive reports, and reach the exit barrier `distance_m`
/// later. It knows nothing of the plant but these inputs.
#[derive(Resource)]
struct BeltModel {
    distance_m: f64,
    /// Parts that passed the entry barrier in this step; they start moving
    /// in the next one.
    entering: usize,
    /// Parts on the belt: how far each has travelled since the entry.
    travelled_m: VecDeque<f64>,
    /// When the model expects each part at the exit, and when the exit
    /// barrier saw one (device times), in order.
    predicted_s: VecDeque<f64>,
    measured_s: VecDeque<f64>,
}

// ANCHOR: on_edge
/// A part passed the entry barrier, or reached the exit: edges carry the
/// device time at which the barrier changed.
fn on_edge(edge: On<Edge>, signals: Query<&Signal>, mut model: ResMut<BeltModel>) {
    let Ok(signal) = signals.get(edge.entity) else {
        return;
    };
    match (signal.tag.as_str(), edge.rising) {
        ("cell.entry_barrier", true) => model.entering += 1,
        ("cell.exit_barrier", true) => model.measured_s.push_back(edge.at_s),
        _ => {}
    }
}
// ANCHOR_END: on_edge

/// `Control`: every part moves on at the measured speed; a part that passes
/// the exit's distance gets its predicted time, interpolated in the step.
fn move_parts(
    clock: Res<SignalClock>,
    readings: Query<(&Signal, &Reading)>,
    mut model: ResMut<BeltModel>,
) {
    let speed = (readings.iter())
        .find(|(s, _)| s.tag == "cell.belt_drive")
        .and_then(|(_, r)| r.value.as_number())
        .unwrap_or(0.0);
    let step = speed * STEP_S;
    let distance = model.distance_m;
    let mut arrived = Vec::new();
    for travelled in &mut model.travelled_m {
        let before = *travelled;
        *travelled += step;
        if before < distance && *travelled >= distance {
            arrived.push(clock.now_s - STEP_S + (distance - before) / speed);
        }
    }
    model.travelled_m.retain(|&t| t < distance);
    model.predicted_s.extend(arrived);
    let entering = std::mem::take(&mut model.entering);
    model.travelled_m.extend(std::iter::repeat_n(0.0, entering));
}

// ANCHOR: pair
/// `Publish`: each measured exit against the prediction for the same part
/// (the n-th part predicted is the n-th part measured).
fn residuals(mut model: ResMut<BeltModel>, mut residuals: ResMut<Residuals>) {
    let model = &mut *model;
    // As many pairs as both sides have; the rest waits for a later step.
    let pairs = model.predicted_s.len().min(model.measured_s.len());
    let predicted = model.predicted_s.drain(..pairs);
    let measured = model.measured_s.drain(..pairs);
    let differences = measured.zip(predicted).map(|(m, p)| m - p);
    residuals.0.extend(differences);
}
// ANCHOR_END: pair
// ANCHOR_END: model

/// Measured minus predicted exit times, in seconds.
#[derive(Resource, Default)]
struct Residuals(Vec<f64>);

fn main() -> Result {
    let recording = open_or_record()?;
    println!("shadow mode: parts and belt speed in, exit times predicted");
    for distance_m in [2.5, 2.6, 2.7] {
        // ANCHOR: shadow_app
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, SignalsPlugin::default(), ReplaySourcePlugin))
            .insert_resource(Time::<Fixed>::from_seconds(STEP_S))
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f64(STEP_S),
            ))
            .insert_resource(BeltModel {
                distance_m,
                entering: 0,
                travelled_m: VecDeque::new(),
                predicted_s: VecDeque::new(),
                measured_s: VecDeque::new(),
            })
            .init_resource::<Residuals>()
            .add_observer(on_edge)
            .add_systems(
                FixedUpdate,
                (
                    move_parts.in_set(SignalSystems::Control),
                    residuals.in_set(SignalSystems::Publish),
                ),
            );
        // Only the signals the shadow needs are read from the file.
        let tags = ["cell.entry_barrier", "cell.exit_barrier", "cell.belt_drive"];
        spawn_replay(
            app.world_mut(),
            &recording,
            &Selection::all().tags(tags),
            0.0,
        )?;
        // ANCHOR_END: shadow_app
        app.finish();
        app.cleanup();
        while recording_time(app.world()).is_some_and(|t| t < recording.end_s() - 1e-9)
        {
            app.update();
        }
        let residuals = &app.world().resource::<Residuals>().0;
        let n = residuals.len() as f64;
        let mean = residuals.iter().sum::<f64>() / n;
        let worst = residuals.iter().fold(0.0_f64, |m, r| m.max(r.abs()));
        println!(
            "  barriers {distance_m} m apart: {} parts, residual mean {mean:+.3} s, \
             largest {worst:.3} s",
            residuals.len()
        );
    }
    Ok(())
}
