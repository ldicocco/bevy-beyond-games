//! The twin for commissioning: the physical mode, at real time, with the
//! robot cell under outside control and the protocol servers its
//! controller reaches it through.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::Duration;

use bevy::app::{PluginGroup, PluginGroupBuilder, ScheduleRunnerPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use twin2_app::protocols::{ProtocolOptions, add_protocols, twin_writes};
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_protocols::ProcessImage;
use twin2_protocols::modbus::RegisterMap;
use twin2_scenarios::prelude::*;

/// The twin's plants, in the crate of its binaries.
pub const TWIN_ASSETS: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../twin2-app/assets");

/// The plant whose robot cell an outside controller runs.
pub const PLANT: &str = "line1-commissioning";

/// `MinimalPlugins`, updating every 2 ms, so that the twin answers its
/// controller within a few milliseconds of a step. With the `screenshots`
/// feature, without the CI testing plugin.
pub fn headless_plugins() -> PluginGroupBuilder {
    let plugins = MinimalPlugins
        .build()
        .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(2)));
    #[cfg(feature = "screenshots")]
    let plugins = plugins.disable::<bevy::dev_tools::ci_testing::CiTestingPlugin>();
    plugins
}

// ANCHOR: options
/// How to build a twin for commissioning.
#[derive(Debug, Clone)]
pub struct TwinOptions {
    pub plant: String,
    pub seed: Option<u64>,
    /// Simulated seconds per real second: 1 for any real controller.
    pub speed: f64,
    /// Serve Modbus TCP here.
    pub modbus: Option<SocketAddr>,
    /// The Modbus server's watchdog, in simulated seconds.
    pub watchdog_s: Option<f64>,
    /// Serve every value for at least this long, in simulated seconds.
    pub hold_s: Option<f64>,
    /// The actuators that keep their last command when the watchdog trips.
    pub watchdog_hold: HashSet<String>,
    /// Overrides the plant's `cell_control` once it is loaded.
    pub cell_control: Option<CellControl>,
}

impl Default for TwinOptions {
    fn default() -> Self {
        Self {
            plant: PLANT.to_string(),
            seed: Some(42),
            speed: 1.0,
            modbus: None,
            watchdog_s: Some(1.0),
            hold_s: None,
            watchdog_hold: HashSet::new(),
            cell_control: None,
        }
    }
}
// ANCHOR_END: options

// ANCHOR: build
/// The twin in the physical mode, without a window, with the servers the
/// options ask for. The caller adds its own systems, and runs it with
/// `run_until_exit` or `app.update()`.
pub fn commissioning_twin(options: &TwinOptions) -> Result<App, String> {
    let mut app = App::new();
    app.add_plugins((
        headless_plugins(),
        AssetPlugin {
            file_path: TWIN_ASSETS.to_string(),
            watch_for_changes_override: Some(false),
            ..default()
        },
        StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: options.plant.clone(),
            seed: options.seed,
        },
        TwinControlPlugin,
    ))
    .insert_resource(SimSpeed(options.speed));
    twin2_app::add_physics(&mut app, true)?;
    let protocols = ProtocolOptions {
        modbus: options.modbus,
        modbus_watchdog_s: options.watchdog_s,
        hold_s: options.hold_s,
        watchdog_hold: options.watchdog_hold.clone(),
        ..default()
    };
    add_protocols(&mut app, &protocols, &options.plant)?;
    if let Some(control) = options.cell_control {
        // The twin follows its configuration while it runs: the cell
        // changes hands as soon as the resource does.
        app.add_systems(
            OnEnter(AppState::Ready),
            move |mut config: ResMut<LineConfig>| {
                config.cell_control = control;
            },
        );
    }
    Ok(app)
}
// ANCHOR_END: build

// ANCHOR: cell_map
/// The cell's block of the register map, as the twin serves it: built from
/// the latest snapshot's layout, since the cell's signals are the physical
/// mode's and not in the plant's tag map. `None` before the first snapshot.
pub fn cell_register_map(world: &World) -> Option<String> {
    let snapshot = world.get_resource::<ProcessImage>()?.latest();
    if snapshot.step == 0 {
        return None;
    }
    let writes = twin_writes(world.resource::<LineConfig>());
    let map = RegisterMap::new(&snapshot.layout, &writes).ok()?;
    let table = map.describe();
    let mut lines = table.lines();
    let header = lines.next()?;
    let cell = lines.filter(|line| line.contains(" cell."));
    Some(
        std::iter::once(header)
            .chain(cell)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
// ANCHOR_END: cell_map
