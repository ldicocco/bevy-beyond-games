// harness: window frame=400 args="--select Mill"
//! Volume 2's twin, line 1, with this crate's view in place of three of
//! Volume 2's view plugins: the camera with touch input, the station models
//! of the view configuration, and Chapter 10's highlighting. Volume 2's
//! panels and keys stay.
//!
//! Controls: left drag orbits (one finger on a touch screen), right drag
//! pans (two fingers, which also pinch to zoom), the wheel zooms; a click
//! selects a station, Ctrl or Cmd and a click toggles one, Shift and a drag
//! selects with a box, Escape clears. V switches between the engineering
//! and the presentation look, Q cycles the presentation's quality, 1, 2 and
//! 3 show the line, the top and the side view, F the selection, A
//! acknowledges the selected station's alarm. Volume 2's keys: Space
//! pauses, S and L save and load a scenario.
//!
//! The line starts warm, after two simulated hours, as in Volume 2's window:
//! the alarms of those hours that nobody acknowledged are still there.
//!
//! Run with: `cargo run -p twin2-viz-extras --example twin2_view`
//! Options: `-- --look presentation`, `--select STATION`, `--warmup-hours H`,
//! `--outlines` (hover and selection as outlines, with the crate's
//! `outlines` feature, which is on by default)

use std::time::Duration;

use bevy::prelude::*;
use twin2_commands::prelude::*;
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_viz::SelectedStation;
use twin2_viz_extras::prelude::*;

/// Volume 2's plants, in the release this workspace depends on.
const PLANT_ASSETS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../volume-2-twin-0.1.0/crates/twin2-app/assets"
);

#[derive(Resource, Default)]
struct Options {
    select: Option<String>,
}

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag)?;
        args.get(at + 1).cloned()
    };
    let look = match value("--look").as_deref() {
        Some("presentation") => Look::Presentation,
        _ => Look::Engineering,
    };
    let hours: f64 = value("--warmup-hours").map_or(2.0, |h| h.parse().expect("hours"));
    let warmup = Duration::from_secs_f64(hours * 3600.0);

    let mut app = App::new();
    add_view_assets(&mut app);
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: PLANT_ASSETS.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "The twin's view, Volume 3".into(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            }),
    )
    .add_plugins((
        TwinCorePlugin::default().with_speed(10.0),
        TwinScenariosPlugin {
            plant: "line1".into(),
            seed: None,
        },
        TwinControlPlugin,
        LocalCommandsPlugin::default(),
    ))
    .add_plugins(twin_view())
    .add_plugins((TwinVizExtrasPlugins, DiscreteColliderPickingPlugin))
    .insert_resource(ViewConfigPath(format!(
        "{VIEW_ASSETS}://views/line1.view.toml"
    )))
    .insert_resource(look)
    .insert_resource(Options {
        select: value("--select"),
    })
    .add_systems(
        OnEnter(AppState::Ready),
        (move |world: &mut World| fast_forward(world, warmup), select)
            .chain()
            .after(TwinStartup),
    )
    .add_systems(Update, keys.run_if(in_state(AppState::Ready)));
    // Chapter 10's outlines in place of the boxes.
    #[cfg(feature = "outlines")]
    if args.iter().any(|a| a == "--outlines") {
        app.add_plugins((
            bevy_mod_outline::OutlinePlugin::EXTRUDE_VERTEX,
            StationOutlinesPlugin,
        ));
    }
    app.run()
}

/// The station named with `--select`, once the line exists.
fn select(
    options: Res<Options>,
    stations: Query<(Entity, &Name), With<Station>>,
    mut selected: ResMut<SelectedStation>,
) {
    selected.0 = stations
        .iter()
        .find(|(_, name)| Some(name.as_str()) == options.select.as_deref())
        .map(|(entity, _)| entity);
}

fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut look: ResMut<Look>,
    mut quality: ResMut<Quality>,
    selected: Res<SelectedStation>,
    mut views: MessageWriter<SetView>,
    mut issue: MessageWriter<Issue>,
) {
    if keys.just_pressed(KeyCode::KeyV) {
        *look = look.next();
    }
    if keys.just_pressed(KeyCode::KeyQ) {
        *quality = match *quality {
            Quality::Low => Quality::Medium,
            Quality::Medium => Quality::High,
            Quality::High => Quality::Low,
        };
    }
    for (key, view) in [
        (KeyCode::Digit1, SetView::Line),
        (KeyCode::Digit2, SetView::Top),
        (KeyCode::Digit3, SetView::Side),
        (KeyCode::KeyF, SetView::Selection),
    ] {
        if keys.just_pressed(key) {
            views.write(view);
        }
    }
    if keys.just_pressed(KeyCode::KeyA)
        && let Some(station) = selected.0
    {
        issue.write(Issue(TwinCommand::Acknowledge { station }));
    }
}
