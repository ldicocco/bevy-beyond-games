//! The twin over the Bevy Remote Protocol (Chapter 6): `twin/command`,
//! which takes a console line, and `twin/status`; in a window of a build
//! with the `dev-tools` feature, also the methods of `bevy_brp_extras` and
//! descriptions of the twin's own methods for agents. The extras inject
//! keys, mouse and gamepad events and take screenshots: they need a
//! window's plugins, so the headless server leaves them out. A server can
//! be read-only, for a twin that watches real equipment.
//!
//! A BRP method runs between frames with the world to itself, so
//! `twin/command` carries its command out at once, through the authority's
//! `execute`, and returns the outcome: the same check, the same log, as
//! for a command from the workbench or a remote operator. It acts as the
//! process's local user.

use bevy::prelude::*;
use bevy::remote::builtin_methods::parse_some;
use bevy::remote::{
    BrpError, BrpResult, RemoteMethodSystemId, RemoteMethods, RemotePlugin, error_codes,
};
use serde::Deserialize;
use serde_json::{Value, json};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;

use crate::lines::{parse_line, resolve};

// ANCHOR: plugin
/// BRP with the twin's methods. The HTTP port is 15702, or
/// `BRP_EXTRAS_PORT` if it is set, as for Chapter 6's cell.
pub struct RemoteTwinPlugin {
    /// Refuse every method that changes the application.
    pub read_only: bool,
    /// `bevy_brp_extras` and the agents' descriptions: for a window, in
    /// builds with `dev-tools`.
    pub extras: bool,
}

impl Plugin for RemoteTwinPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(
            RemotePlugin::default()
                .with_method_main("twin/command", twin_command)
                .with_method_main("twin/status", twin_status),
        );
        #[cfg(feature = "dev-tools")]
        if self.extras {
            // The extras bring the HTTP transport along.
            app.add_plugins(bevy_brp_extras::BrpExtrasPlugin);
            register_agent_tools(app);
            return;
        }
        app.add_plugins(bevy::remote::http::RemoteHttpPlugin::default());
    }

    fn finish(&self, app: &mut App) {
        // After every plugin has registered its methods.
        if self.read_only {
            read_only(app.world_mut());
        }
    }
}
// ANCHOR_END: plugin

#[derive(Deserialize)]
struct CommandParams {
    line: String,
}

// ANCHOR: twin_command
/// `twin/command`: one console line, checked and carried out as the local
/// user's, with the outcome as the answer.
fn twin_command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let CommandParams { line } = parse_some(params)?;
    let invalid = |message: String| BrpError {
        code: error_codes::INVALID_PARAMS,
        message,
        data: None,
    };
    let named = parse_line(&line).map_err(invalid)?;
    let command = resolve(named, world).map_err(invalid)?;
    let mut users = world.query_filtered::<Entity, With<LocalUser>>();
    let user = users
        .iter(world)
        .next()
        .ok_or_else(|| invalid("this process has no local user".into()))?;
    match execute(world, user, &command) {
        Outcome::Applied => Ok(json!({ "applied": command.to_string() })),
        Outcome::Rejected(reason) => Err(invalid(reason)),
    }
}
// ANCHOR_END: twin_command

/// `twin/status`: the run, the KPIs, who has control, and every station
/// with its alarm, in one answer that no single component holds.
fn twin_status(In(_params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let mut lines = world.query::<(
        &RunState,
        &SimSpeed,
        &LineKpis,
        &SimClock,
        &LineRun,
        Option<&LineControl>,
    )>();
    let Some((run, speed, kpis, clock, line_run, control)) = lines.iter(world).next()
    else {
        return Ok(json!({ "ready": false }));
    };
    let mut status = json!({
        "ready": true,
        "run": line_run.number,
        "time_h": (clock.now_s - line_run.started_at_s) / 3600.0,
        "running": *run == RunState::Running,
        "speed": speed.0,
        "control": control.and_then(|c| c.holder.clone()),
        "good": kpis.completed,
        "throughput_per_hour": kpis.throughput_per_hour,
        "wip": kpis.wip,
        "line_oee": kpis.line_oee,
    });
    let mut stations = world.query::<(
        &Station,
        &Name,
        &StationStatus,
        &StationStats,
        Option<&StationAlarm>,
    )>();
    let mut rows: Vec<_> = stations.iter(world).collect();
    rows.sort_by_key(|(station, ..)| station.index);
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|(_, name, state, stats, alarm)| {
            json!({
                "name": name.as_str(),
                "status": format!("{state:?}"),
                "good": stats.good,
                "failures": stats.failures,
                "alarm": alarm.map(|a| json!({
                    "text": a.text,
                    "acknowledged_by": a.acknowledged_by,
                    "cleared": a.cleared,
                })),
            })
        })
        .collect();
    status["stations"] = Value::Array(rows);
    Ok(status)
}

// ANCHOR: agent_tools
/// Descriptions of the twin's methods for agents with `bevy_brp_mcp`,
/// served by `brp_extras/agent_tools`.
#[cfg(feature = "dev-tools")]
fn register_agent_tools(app: &mut App) {
    use bevy_brp_extras::{AgentTool, AppAgentToolExt};
    app.register_agent_tool(AgentTool::new(
        "twin_status",
        "twin/status",
        "The production line twin: its run, speed, who controls it, KPIs, and \
         every station's status and alarm. Read-only.",
    ))
    .register_agent_tool(AgentTool::new(
        "twin_command",
        "twin/command",
        "Run one console line in the twin, as its local user: pause, resume, \
         speed FACTOR, ack STATION, cycle STATION SECONDS, save [NAME], \
         load [NAME], restart [--seed SEED], take, release. Parameter: \
         {\"line\": \"...\"}. Checked against the user's role and who controls \
         the line, and logged; the answer says what was applied or why not.",
    ));
}
// ANCHOR_END: agent_tools

// ANCHOR: read_only
/// The methods a read-only server keeps (Chapter 6's list, with the twin's
/// `twin/status`).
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
    "twin/status",
    "brp_extras/get_diagnostics",
    "brp_extras/agent_tools",
];

/// Replaces every other method with one that refuses.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{batch_app, run_batch};

    /// A batch twin half an hour in, whose local user is an engineer with
    /// control.
    fn twin() -> App {
        let mut app = batch_app("line1", Some(7), true);
        run_batch(&mut app, 0.5).expect("the plant loads");
        app
    }

    fn command(world: &mut World, line: &str) -> BrpResult {
        let params = Some(json!({ "line": line }));
        world.run_system_cached_with(twin_command, params).unwrap()
    }

    #[test]
    fn a_command_line_is_carried_out_and_answered() {
        let mut app = twin();
        let world = app.world_mut();
        assert_eq!(
            command(world, "pause").unwrap(),
            json!({ "applied": "pause" })
        );
        assert_eq!(*line_state::<RunState>(world), RunState::Paused);
        let refused = |result: BrpResult| {
            let error = result.unwrap_err();
            assert_eq!(error.code, error_codes::INVALID_PARAMS);
            error.message
        };
        assert_eq!(
            refused(command(world, "speed 5000")),
            "speed 5000 is outside 0.1 to 1200"
        );
        assert_eq!(
            refused(command(world, "ack Lathe")),
            "no station named `Lathe`"
        );
        assert!(refused(command(world, "explode")).starts_with("unknown command"));
        // The authority logged the two it checked.
        assert_eq!(world.resource::<CommandLog>().0.len(), 2);
    }

    #[test]
    fn the_status_holds_the_line_and_its_stations() {
        let mut app = twin();
        let world = app.world_mut();
        let status = world.run_system_cached_with(twin_status, None).unwrap();
        let status = status.unwrap();
        assert_eq!(status["ready"], json!(true));
        assert_eq!(status["running"], json!(true));
        assert_eq!(status["control"], json!("batch"));
        let names: Vec<&str> = status["stations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|station| station["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Saw", "Mill", "Drill", "Wash", "Inspect"]);
    }

    #[test]
    fn a_read_only_server_refuses_what_changes_the_twin() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, RemotePlugin::default()));
        app.finish();
        let world = app.world_mut();
        // The system a method runs, by its id.
        let system = |world: &World, name: &str| {
            let methods = world.resource::<RemoteMethods>();
            format!("{:?}", methods.get(name).expect("a method"))
        };
        let (query, insert) = (
            system(world, "world.query"),
            system(world, "world.insert_components"),
        );
        read_only(world);
        // Reading stays as it was; every change goes to the one refusal.
        assert_eq!(system(world, "world.query"), query);
        let refused = system(world, "world.insert_components");
        assert_ne!(refused, insert);
        assert_eq!(system(world, "world.despawn_entity"), refused);
    }
}
