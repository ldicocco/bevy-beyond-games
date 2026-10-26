// harness: build-only
//! What the new interface costs per frame: the same twin, in the same
//! window, with Volume 2's interface (Volume 1's panels, boxes, camera and
//! keys, and Volume 2's signal panel) or with the engineering tool's, which
//! `twin2-studio` builds with `studio_app`. The time measured is the main
//! app's, from the start of `First` to the end of `Last`: the systems of
//! the twin, the interface and Bevy's own, without the wait for the display
//! and without the render world, which runs beside it. The first 300 frames
//! after the warm-up are skipped, the next 1,200 timed (Chapter 16). A
//! measurement, not a demo: it needs the display awake and the window in
//! front, and its numbers are the machine's.
//!
//! Run with: `cargo run -p twin2-studio --example twin2_frame_time -- volume2`
//!           (or `studio`, with the studio's options after it, such as
//!           `studio --look presentation`)

// The macOS linker reports that this debug binary's unwind tables no
// longer fit the compact encoding, as for the studio's window. Harmless.
#![allow(linker_messages)]

use std::time::Instant;

use bevy::prelude::*;
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_studio::{PLANT_ASSETS, StudioArgs, studio_app, warm_up};
use twin2_viz::{TwinSignalPanelPlugin, TwinVizPlugins};

const SKIP: usize = 300;
const FRAMES: usize = 1200;

fn main() -> AppExit {
    let mut args = std::env::args().skip(1);
    let interface = args.next().unwrap_or_default();
    let options = match StudioArgs::parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            return AppExit::error();
        }
    };
    let app = match interface.as_str() {
        "volume2" => Ok(volume2_app(&options)),
        "studio" => studio_app(&options),
        _ => Err("volume2 or studio".to_string()),
    };
    let mut app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("{error}");
            return AppExit::error();
        }
    };
    let label = match interface.as_str() {
        "studio" => format!("studio, {:?}", options.look).to_lowercase(),
        _ => interface,
    };
    app.insert_resource(Frames {
        label,
        started: Instant::now(),
        update_ms: Vec::new(),
        frame_ms: Vec::new(),
        seen: 0,
    })
    .add_systems(First, start_frame)
    .add_systems(Last, time_frames.run_if(in_state(AppState::Ready)))
    .run()
}

// ANCHOR: volume2_app
/// Volume 2's window, discrete mode, as its `twin2-app` assembles it.
fn volume2_app(args: &StudioArgs) -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: PLANT_ASSETS.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Production line digital twin, version 2".into(),
                    resolution: (1600, 900).into(),
                    ..default()
                }),
                ..default()
            }),
    )
    .add_plugins((
        TwinCorePlugin::default().with_speed(args.speed),
        TwinScenariosPlugin {
            plant: args.plant.clone(),
            seed: args.seed,
        },
        TwinControlPlugin,
        TwinVizPlugins,
        TwinSignalPanelPlugin,
    ))
    .add_systems(OnEnter(AppState::Ready), warm_up(args).after(TwinStartup));
    app
}
// ANCHOR_END: volume2_app

#[derive(Resource)]
struct Frames {
    label: String,
    started: Instant,
    update_ms: Vec<f64>,
    frame_ms: Vec<f64>,
    seen: usize,
}

fn start_frame(mut frames: ResMut<Frames>) {
    frames.started = Instant::now();
}

/// Mean, median and 95th percentile.
fn summary(values: &[f64]) -> (f64, f64, f64) {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    (mean, at(0.5), at(0.95))
}

fn time_frames(
    time: Res<Time<Real>>,
    mut frames: ResMut<Frames>,
    mut exit: MessageWriter<AppExit>,
) {
    frames.seen += 1;
    if frames.seen <= SKIP {
        return;
    }
    let update = frames.started.elapsed().as_secs_f64() * 1000.0;
    frames.update_ms.push(update);
    frames.frame_ms.push(time.delta_secs_f64() * 1000.0);
    if frames.update_ms.len() < FRAMES {
        return;
    }
    let (mean, median, p95) = summary(&frames.update_ms);
    let (frame, ..) = summary(&frames.frame_ms);
    println!(
        "{:<21}{mean:.2} ms per frame (median {median:.2}, 95th percentile {p95:.2}), \
         {:.0}/s",
        frames.label,
        1000.0 / frame
    );
    exit.write(AppExit::Success);
}
