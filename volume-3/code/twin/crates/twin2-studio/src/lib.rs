//! # twin2-studio: the twin as an engineering tool
//!
//! The binaries that assemble Volume 3's pieces around Volume 2's twin,
//! which they use as released: `twin2-studio`, the window with the
//! workbench (`window`), and, with this crate's other modules, the headless
//! authority and the developer tools. This module holds what they share:
//! their options and the twin's plugins.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use twin2_commands::prelude::*;
use twin2_control::TwinControlPlugin;
use twin2_core::prelude::*;
use twin2_scenarios::prelude::*;
use twin2_viz_extras::prelude::Look;

#[cfg(feature = "dev-tools")]
pub mod console;
pub mod lines;
pub mod remote;
pub mod window;

pub use window::studio_app;

/// Volume 2's plants, in the release this workspace depends on: the asset
/// folder of `twin2-app`.
pub const PLANT_ASSETS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../volume-2-twin-0.1.0/crates/twin2-app/assets"
);

// ANCHOR: options
/// Command-line options (`--name value` pairs, as in Volume 2's binaries).
#[derive(Resource, Debug, Clone)]
pub struct StudioArgs {
    /// The plant: `plants/<plant>.assets.ron` in Volume 2's assets.
    pub plant: String,
    pub seed: Option<u64>,
    pub speed: f64,
    /// Window: simulated hours to run before the first frame.
    pub warmup_hours: f64,
    /// The physical mode (Volume 2, Chapter 8).
    pub physical: bool,
    /// The view configuration: `views/<view>.view.toml` in this volume's
    /// view assets.
    pub view: String,
    pub look: Look,
    pub language: String,
    /// Who uses this window, and as what.
    pub name: String,
    pub role: Role,
    pub select: Option<String>,
    pub layout: Option<PathBuf>,
    /// Join the twin served at this address, as `--name` with `--role`,
    /// instead of running one (Chapter 15).
    pub connect: Option<SocketAddr>,
    /// A recording of the signals to open in the recording view, and where
    /// its cursor starts, in seconds (Chapter 16).
    pub recording: Option<PathBuf>,
    pub recording_at: Option<f64>,
}

impl Default for StudioArgs {
    fn default() -> Self {
        Self {
            plant: "line1".into(),
            seed: None,
            speed: 10.0,
            warmup_hours: 2.0,
            physical: false,
            view: "line1".into(),
            look: Look::Engineering,
            language: "en".into(),
            name: "engineer".into(),
            role: Role::Engineer,
            select: None,
            layout: None,
            connect: None,
            recording: None,
            recording_at: None,
        }
    }
}

impl StudioArgs {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut it = args.into_iter();
        while let Some(flag) = it.next() {
            if flag == "--physical" {
                out.physical = true;
                continue;
            }
            let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
            let number = |v: &str| v.parse::<f64>().map_err(|_| format!("{flag}: {v}"));
            match flag.as_str() {
                "--plant" => out.plant = value,
                "--seed" => {
                    out.seed =
                        Some(value.parse().map_err(|_| format!("{flag}: {value}"))?)
                }
                "--speed" => out.speed = number(&value)?,
                "--warmup-hours" => out.warmup_hours = number(&value)?,
                "--view" => out.view = value,
                "--look" => {
                    out.look = match value.as_str() {
                        "engineering" => Look::Engineering,
                        "presentation" => Look::Presentation,
                        _ => {
                            return Err(format!("{flag}: engineering or presentation"));
                        }
                    }
                }
                "--lang" => out.language = value,
                "--name" => out.name = value,
                "--role" => out.role = parse_role(&value)?,
                "--select" => out.select = Some(value),
                "--layout" => out.layout = Some(PathBuf::from(value)),
                "--connect" => {
                    let address =
                        value.parse().map_err(|_| format!("{flag}: {value}"))?;
                    out.connect = Some(address);
                }
                "--recording" => out.recording = Some(PathBuf::from(value)),
                "--recording-at" => out.recording_at = Some(number(&value)?),
                _ => return Err(format!("unknown option {flag}")),
            }
        }
        Ok(out)
    }

    /// The options of this process.
    pub fn from_env() -> Result<Self, String> {
        Self::parse(std::env::args().skip(1))
    }
}

pub fn parse_role(text: &str) -> Result<Role, String> {
    match text {
        "viewer" => Ok(Role::Viewer),
        "operator" => Ok(Role::Operator),
        "engineer" => Ok(Role::Engineer),
        other => Err(format!("{other}: viewer, operator or engineer")),
    }
}
// ANCHOR_END: options

// ANCHOR: twin
/// Volume 2's twin as its binaries assemble it, unchanged: the core, the
/// plant from its files, the stations' rules; with this volume's command
/// layer for the local user.
pub fn add_twin(app: &mut App, args: &StudioArgs) {
    app.add_plugins((
        TwinCorePlugin::default().with_speed(args.speed),
        TwinScenariosPlugin {
            plant: args.plant.clone(),
            seed: args.seed,
        },
        TwinControlPlugin,
        LocalCommandsPlugin {
            name: args.name.clone(),
            role: args.role,
            control: true,
        },
    ));
}
// ANCHOR_END: twin

/// Runs the first hours before the first frame, as Volume 2's window does.
/// The physical mode steps 230,400 times per simulated hour: a quarter of
/// an hour at most.
pub fn warm_up(args: &StudioArgs) -> impl FnMut(&mut World) + use<> {
    let hours = match args.physical {
        true => args.warmup_hours.min(0.25),
        false => args.warmup_hours,
    };
    let warmup = Duration::from_secs_f64(hours * 3600.0);
    move |world: &mut World| fast_forward(world, warmup)
}

// ANCHOR: dev_tools
/// Chapter 6's developer tools for a window: the console and BRP with the
/// twin's methods and `bevy_brp_extras`. Only in builds with `dev-tools`.
#[cfg(feature = "dev-tools")]
pub struct DevToolsPlugin {
    pub read_only: bool,
}

#[cfg(feature = "dev-tools")]
impl Plugin for DevToolsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            console::TwinConsolePlugin,
            remote::RemoteTwinPlugin {
                read_only: self.read_only,
                extras: true,
            },
        ));
    }
}
// ANCHOR_END: dev_tools

// ANCHOR: headless
/// Fixed steps per update of a batch run: Volume 2's `twin2-headless`
/// groups them the same way, an hour of the discrete mode per update.
pub const STEPS_PER_UPDATE: u32 = 7200;

/// A headless twin as Volume 2's `twin2-headless` builds it for a batch
/// run, plus, with `commands`, this volume's command layer and alarms, as
/// the studio's headless authority has them.
pub fn batch_app(plant: &str, seed: Option<u64>, commands: bool) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: PLANT_ASSETS.into(),
            ..default()
        },
        bevy::state::app::StatesPlugin,
        TwinCorePlugin::default(),
        TwinScenariosPlugin {
            plant: plant.to_string(),
            seed,
        },
        TwinControlPlugin,
    ))
    .insert_resource(bevy::time::TimeUpdateStrategy::FixedTimesteps(
        STEPS_PER_UPDATE,
    ));
    if commands {
        app.add_plugins(LocalCommandsPlugin {
            name: "batch".into(),
            role: Role::Engineer,
            control: true,
        });
    }
    app
}

/// Loads the plant and runs `hours` of it flat out, as `twin2-headless`
/// does. Returns the wall time the run took.
pub fn run_batch(app: &mut App, hours: f64) -> Result<Duration, Vec<String>> {
    app.finish();
    app.cleanup();
    twin2_app::load_plant(app)?;
    let step = app.world().resource::<Time<Fixed>>().timestep();
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_max_delta(step * STEPS_PER_UPDATE);
    let started = Instant::now();
    let target_s = hours * 3600.0;
    while run_time_s(app.world()) < target_s {
        app.update();
    }
    Ok(started.elapsed())
}
// ANCHOR_END: headless

// ANCHOR: join
/// A window that joins a twin served elsewhere: the model's types, the
/// network's client and this user's desk, never the simulation (Chapter
/// 14). A physical twin's parts arrive at the size of their bodies.
pub fn add_client(app: &mut App, args: &StudioArgs, server: SocketAddr) {
    let who = Operator {
        name: args.name.clone(),
        role: args.role,
    };
    app.add_plugins((
        twin2_net::prelude::TwinProtocolPlugin,
        twin2_net::prelude::TwinClientPlugin { who: who.clone() },
    ));
    if args.physical {
        app.insert_resource(twin2_viz::PartLook {
            size: twin2_physics::transport::PART_SIZE,
        });
    }
    // Any number will do, as long as each client has its own.
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    app.add_systems(Startup, move |world: &mut World| {
        if let Err(error) = twin2_net::prelude::connect(world, server, id, &who) {
            error!("cannot connect to {server}: {error}");
        }
    });
}
// ANCHOR_END: join
