//! Measuring inside a running app: custom diagnostics.

use std::time::Instant;

use bevy::{
    diagnostic::{
        Diagnostic, DiagnosticPath, Diagnostics, DiagnosticsStore,
        EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin, RegisterDiagnostic,
    },
    prelude::*,
};

use crate::{PARTICLES, Position, Velocity, particle, step};

// ANCHOR: diagnostic_path
/// Diagnostics are identified by a path; `/` separates name components.
const STEP_TIME: DiagnosticPath = DiagnosticPath::const_new("particles/step_time");
// ANCHOR_END: diagnostic_path

// ANCHOR: measured_system
fn integrate(
    mut particles: Query<(&mut Position, &mut Velocity)>,
    mut diagnostics: Diagnostics,
) {
    // With the `trace` feature this span shows up in a profiler; without it,
    // it compiles to (almost) nothing.
    let _span = info_span!("integrate_particles").entered();
    let start = Instant::now();
    particles
        .par_iter_mut()
        .for_each(|(mut position, mut velocity)| {
            step(&mut position.0, &mut velocity.0)
        });
    // The closure only runs if the diagnostic is enabled. The measurement
    // is queued and lands in the `DiagnosticsStore` at the next sync point.
    diagnostics.add_measurement(&STEP_TIME, || start.elapsed().as_secs_f64() * 1000.0);
}
// ANCHOR_END: measured_system

fn spawn_particles(mut commands: Commands) {
    commands.spawn_batch((0..PARTICLES).map(particle));
}

pub fn run() {
    println!();
    println!("5. Diagnostics after 120 frames of an App (last 60 frames kept)");

    // ANCHOR: diagnostic_app
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        FrameTimeDiagnosticsPlugin::new(60),
        EntityCountDiagnosticsPlugin::new(60),
    ))
    .register_diagnostic(
        Diagnostic::new(STEP_TIME)
            .with_suffix(" ms")
            .with_max_history_length(60),
    )
    .add_systems(Startup, spawn_particles)
    .add_systems(Update, integrate);

    app.finish();
    app.cleanup();
    for _ in 0..120 {
        app.update();
    }

    let store = app.world().resource::<DiagnosticsStore>();
    for (path, decimals) in [
        (&STEP_TIME, 3),
        (&FrameTimeDiagnosticsPlugin::FRAME_TIME, 3),
        (&EntityCountDiagnosticsPlugin::ENTITY_COUNT, 0),
    ] {
        let diagnostic = store.get(path).expect("diagnostic is registered");
        let unit = diagnostic.suffix.trim();
        println!(
            "  {:<22} average {:>9.*} {unit:<2}  latest {:>9.*} {unit:<2}  \
             ({} samples)",
            path.as_str(),
            decimals,
            diagnostic.average().unwrap_or(f64::NAN),
            decimals,
            diagnostic.value().unwrap_or(f64::NAN),
            diagnostic.history_len()
        );
    }
    // ANCHOR_END: diagnostic_app
}
