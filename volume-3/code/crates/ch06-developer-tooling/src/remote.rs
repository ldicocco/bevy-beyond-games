//! The cell over the Bevy Remote Protocol: two methods of its own, the
//! methods of `bevy_brp_extras`, descriptions for agents, and a read-only
//! mode.

use bevy::diagnostic::FrameCount;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::remote::builtin_methods::parse_some;
use bevy::remote::{
    BrpError, BrpResult, RemoteMethodSystemId, RemoteMethods, RemotePlugin, error_codes,
};
use bevy_brp_extras::{AgentTool, AppAgentToolExt, BrpExtrasPlugin};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cell::{Belt, CellClock, CellRng, Kpis, Station, StationStatus};
use crate::command::{CellControl, RunControl, Via};
use crate::console::parse_line;

// ANCHOR: plugin
/// BRP with the cell's methods and `bevy_brp_extras`. The HTTP port is
/// 15702, or `BRP_EXTRAS_PORT` if it is set.
pub struct RemoteCellPlugin {
    /// Refuse every method that changes the application (see `read_only`).
    pub read_only: bool,
}

impl Plugin for RemoteCellPlugin {
    fn build(&self, app: &mut App) {
        // `RemotePlugin` first: `BrpExtrasPlugin` adds one only if none is
        // there, and registers its methods into the one it finds. It also
        // adds the HTTP transport and `FrameTimeDiagnosticsPlugin`.
        app.add_plugins(remote_plugin())
            .add_plugins(BrpExtrasPlugin);
        register_agent_tools(app);
    }

    fn finish(&self, app: &mut App) {
        // In `finish`, after every plugin has registered its methods.
        if self.read_only {
            read_only(app.world_mut());
        }
    }
}
// ANCHOR_END: plugin

// ANCHOR: remote_plugin
/// Bevy's built-in methods and the cell's two.
pub fn remote_plugin() -> RemotePlugin {
    RemotePlugin::default()
        .with_method_main("cell.status", cell_status)
        .with_method_main("cell.command", cell_command)
}
// ANCHOR_END: remote_plugin

// ANCHOR: cell_command
/// The parameters of `cell.command`: one console line.
#[derive(Deserialize, JsonSchema)]
pub struct CommandParams {
    /// A console command line, such as `speed 4` or `fail oven --for 60`.
    pub line: String,
}

#[derive(Serialize, JsonSchema)]
pub struct CommandReply {
    /// What happened, in a sentence.
    pub reply: String,
}

/// `cell.command`: the console's grammar over BRP. A handler runs between
/// frames with the world to itself, so it carries the command out at once
/// and can return the outcome.
fn cell_command(In(params): In<Option<Value>>, mut cell: CellControl) -> BrpResult {
    let CommandParams { line } = parse_some(params)?;
    let invalid = |message: String| BrpError {
        code: error_codes::INVALID_PARAMS,
        message,
        data: None,
    };
    let command = parse_line(&line).map_err(invalid)?;
    let reply = cell.execute(&command, Via::Remote).map_err(invalid)?;
    Ok(json!(CommandReply { reply }))
}
// ANCHOR_END: cell_command

/// What `cell.status` reports, read-only: the frame, the clock, the run
/// state, the seed, the KPIs, the stations and the belts.
#[derive(SystemParam)]
struct CellView<'w, 's> {
    frame: Res<'w, FrameCount>,
    clock: Res<'w, CellClock>,
    run: Res<'w, RunControl>,
    kpis: Res<'w, Kpis>,
    rng: Res<'w, CellRng>,
    stations: Query<'w, 's, (&'static Station, &'static StationStatus)>,
    belts: Query<'w, 's, &'static Belt>,
}

// ANCHOR: cell_status
/// `cell.status`: the run state, the KPIs and every station and belt, in
/// one answer that no single component holds.
fn cell_status(In(_params): In<Option<Value>>, cell: CellView) -> BrpResult {
    let CellView {
        frame,
        clock,
        run,
        kpis,
        rng,
        stations,
        belts,
    } = cell;
    let mut rows: Vec<_> = stations.iter().collect();
    rows.sort_by_key(|(station, _)| station.index);
    let stations: Vec<Value> = rows
        .iter()
        .map(|(station, status)| {
            json!({
                "name": station.name,
                "state": status.label(clock.now_s),
                "parts_done": status.parts_done,
                "busy": round2(status.busy_s / clock.now_s.max(1.0)),
            })
        })
        .collect();
    let belts: Vec<Value> = belts
        .iter()
        .map(|belt| {
            json!({
                "name": belt.name,
                "parts": belt.parts.len(),
                "capacity": belt.capacity,
            })
        })
        .collect();
    Ok(json!({
        "frame": frame.0,
        "time_s": round2(clock.now_s),
        "paused": run.paused,
        "speed": run.speed,
        "seed": rng.seed,
        "shipped": kpis.parts_out,
        "per_hour": round2(f64::from(kpis.per_hour)),
        "stations": stations,
        "belts": belts,
    }))
}
// ANCHOR_END: cell_status

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

// ANCHOR: agent_tools
/// Descriptions of the cell's methods for agents, served by
/// `brp_extras/agent_tools`. They document the methods; they do not
/// register them.
fn register_agent_tools(app: &mut App) {
    app.register_agent_tool(AgentTool::new(
        "cell_status",
        "cell.status",
        "Run state, speed, seed, KPIs and the state of every station and belt \
             of the production cell. Read-only.",
    ))
    .register_agent_tool(
        AgentTool::new(
            "cell_command",
            "cell.command",
            "Run one console command in the production cell: pause, resume, \
             speed FACTOR (0.25 to 8), fail STATION [--for SECONDS], seed SEED. \
             Changes the simulation; every command is written to the audit log.",
        )
        .params_schema_for::<CommandParams>()
        .result_schema_for::<CommandReply>(),
    );
}
// ANCHOR_END: agent_tools

// ANCHOR: read_only
/// The methods a read-only server keeps: they read the world and change
/// nothing, in the application or on the disk. Everything else, built in,
/// from `bevy_brp_extras` or our own, is refused.
const READ_ONLY_METHODS: [&str; 14] = [
    "rpc.discover",
    "registry.schema",
    "schedule.list",
    "schedule.graph",
    "world.query",
    "world.get_components",
    "world.get_components+watch",
    "world.list_components",
    "world.list_components+watch",
    "world.get_resources",
    "world.list_resources",
    "cell.status",
    "brp_extras/get_diagnostics",
    "brp_extras/agent_tools",
];

/// Replaces every method that is not on the list with one that refuses.
/// A later `insert` under the same name replaces a method (Volume 1,
/// Chapter 17); `RemoteMethods` has no way to remove one.
pub fn read_only(world: &mut World) {
    let refuse = world.register_system(refuse);
    let mut methods = world.resource_mut::<RemoteMethods>();
    for name in methods.methods() {
        if !READ_ONLY_METHODS.contains(&name.as_str()) {
            methods.insert(name, RemoteMethodSystemId::Instant(refuse));
        }
    }
}

fn refuse(In(_params): In<Option<Value>>) -> BrpResult {
    Err(BrpError {
        code: error_codes::INVALID_REQUEST,
        message: "this server is read-only".into(),
        data: None,
    })
}
// ANCHOR_END: read_only
