//! The twin's controllers: one per kind of question, each routing the
//! question to the rule the station's `StationRules` names.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy_mod_scripting::core::script::ScriptContexts;
use bevy_mod_scripting::lua::LuaScriptingPlugin;
use bevy_mod_scripting::rune::RuneScriptingPlugin;
use iyes_progress::prelude::Progress;
use twin2_core::prelude::*;

use crate::builtin;
use crate::host::{
    RuleFile, RuleLog, ScriptQuestion, call_rule, has_loaded_context, load_rule,
};

// ANCHOR: external
/// Controllers outside the twin (Volume 2, Chapter 6 lowers the questions to
/// signals): the stations whose rule is `external` are asked through these.
/// `TwinControlPlugin` sets them to the core's `SignalControllers`, which
/// answer from the station's signals. Without one, such a station waits for
/// a decision (dispatch) or continues (service), as a machine under a
/// controller that has not decided yet.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct ExternalControllers {
    pub dispatch: Option<Controller<Dispatch>>,
    pub service: Option<Controller<Service>>,
}
// ANCHOR_END: external

/// Rule names already parsed, so that a decision does not parse its rule.
#[derive(Resource, Debug, Default)]
pub(crate) struct ParsedRules {
    dispatch: HashMap<String, Result<RuleRef, String>>,
    service: HashMap<String, Result<RuleRef, String>>,
}

/// The rule versions that already raised an alarm: one alarm per version of
/// a failing rule, not one per failed call.
#[derive(Resource, Debug, Default)]
pub(crate) struct Alarmed(HashSet<(String, u64)>);

// ANCHOR: route_dispatch
/// The dispatch controller: asks the rule the station's `StationRules` names.
/// A rule file that fails is answered by `fifo`, Volume 1's rule.
pub(crate) fn route_dispatch(
    In(question): In<Dispatch>,
    world: &mut World,
) -> DispatchDecision {
    let name = world
        .get::<StationRules>(question.station)
        .map_or_else(|| "fifo".to_string(), |rules| rules.dispatch.clone());
    let rule = parsed(
        world,
        &name,
        |parsed| &mut parsed.dispatch,
        RuleRef::dispatch,
    );
    match rule {
        Ok(RuleRef::Builtin(rule)) => builtin::dispatch(&rule, &question),
        Ok(RuleRef::Script(path)) => scripted(world, &path, question, "fifo", |q| {
            builtin::dispatch("fifo", q)
        }),
        Ok(RuleRef::External) => match world.resource::<ExternalControllers>().dispatch
        {
            Some(controller) => ask(world, controller, question),
            None => DispatchDecision::Wait,
        },
        Err(problem) => {
            raise_alarm(world, &name, 0, &question.station_name, &problem);
            builtin::dispatch("fifo", &question)
        }
    }
}
// ANCHOR_END: route_dispatch

/// The service controller: the same routing, with `run_to_failure` as the
/// fallback.
pub(crate) fn route_service(
    In(question): In<Service>,
    world: &mut World,
) -> ServiceDecision {
    let name = world.get::<StationRules>(question.station).map_or_else(
        || "run_to_failure".to_string(),
        |rules| rules.service.clone(),
    );
    let rule = parsed(world, &name, |parsed| &mut parsed.service, RuleRef::service);
    match rule {
        Ok(RuleRef::Builtin(rule)) => builtin::service(&rule, &question),
        Ok(RuleRef::Script(path)) => {
            scripted(world, &path, question, "run_to_failure", |_| {
                ServiceDecision::Continue
            })
        }
        Ok(RuleRef::External) => {
            match world.resource::<ExternalControllers>().service {
                Some(controller) => ask(world, controller, question),
                None => ServiceDecision::Continue,
            }
        }
        Err(problem) => {
            raise_alarm(world, &name, 0, &question.station_name, &problem);
            ServiceDecision::Continue
        }
    }
}

fn parsed(
    world: &mut World,
    name: &str,
    table: fn(&mut ParsedRules) -> &mut HashMap<String, Result<RuleRef, String>>,
    parse: fn(&str) -> Result<RuleRef, String>,
) -> Result<RuleRef, String> {
    let mut parsed = world.resource_mut::<ParsedRules>();
    table(&mut parsed)
        .entry(name.to_string())
        .or_insert_with(|| parse(name))
        .clone()
}

// ANCHOR: scripted
/// Asks a rule file; on any failure, counts it, raises one alarm per version
/// of the file, and answers with the built-in fallback.
fn scripted<Q: ScriptQuestion + Asked>(
    world: &mut World,
    path: &str,
    question: Q,
    fallback_name: &str,
    fallback: impl Fn(&Q) -> Q::Answer,
) -> Q::Answer {
    let rule = load_rule(world, path);
    let result = call_rule(world, rule, &question);
    let record = &mut world.resource_mut::<RuleLog>().rules[rule];
    record.calls += 1;
    let message = match result {
        Ok(answer) => return answer,
        Err(message) => message,
    };
    record.failures += 1;
    record.first_failure.get_or_insert_with(|| message.clone());
    let version = record.versions.last().map_or(0, |v| v.hash);
    let text = format!("rule {path} failed, {fallback_name} used: {message}");
    raise_alarm(world, path, version, question.station_name(), &text);
    fallback(&question)
}
// ANCHOR_END: scripted

/// The station a question comes from.
pub(crate) trait Asked {
    fn station_name(&self) -> &str;
}

impl Asked for Dispatch {
    fn station_name(&self) -> &str {
        &self.station_name
    }
}

impl Asked for Service {
    fn station_name(&self) -> &str {
        &self.station_name
    }
}

/// One alarm per rule and version, on the twin's alarm list.
fn raise_alarm(world: &mut World, rule: &str, version: u64, station: &str, text: &str) {
    if !world
        .resource_mut::<Alarmed>()
        .0
        .insert((rule.to_string(), version))
    {
        return;
    }
    let at_s = run_time_s(world);
    line_state_mut::<AlarmLog>(world).notice(at_s, station, text);
}

/// Simulated time since the start of the run, as alarms count it.
fn run_time_s(world: &mut World) -> f64 {
    let mut lines =
        world.query_filtered::<(&SimClock, &LineRun), With<ProductionLine>>();
    lines
        .iter(world)
        .next()
        .map_or(0.0, |(clock, run)| clock.now_s - run.started_at_s)
}

/// The rule files a configuration names.
pub(crate) fn rule_files(config: &LineConfig) -> Vec<String> {
    let mut paths = Vec::new();
    for station in &config.stations {
        for rule in [
            RuleRef::dispatch(&station.rules.dispatch),
            RuleRef::service(&station.rules.service),
        ] {
            if let Ok(RuleRef::Script(path)) = rule
                && !paths.contains(&path)
            {
                paths.push(path);
            }
        }
    }
    paths
}

/// Loads the rule files the configuration names, when it changes: a batch
/// run loads them once, while the plant loads; a live twin also when its
/// line file names a new one.
pub(crate) fn load_configured_rules(world: &mut World) {
    let paths = rule_files(world.resource::<LineConfig>());
    for path in paths {
        load_rule(world, &path);
    }
}

// ANCHOR: rules_ready
/// A loading task (Volume 2, Chapter 1): done when every rule file the
/// configuration names is loaded, or refused (its stations then use the
/// fallback, and an alarm says why). No decision is taken before.
pub(crate) fn rules_ready(
    config: Option<Res<LineConfig>>,
    log: Res<RuleLog>,
    lua: Res<ScriptContexts<LuaScriptingPlugin>>,
    rune: Res<ScriptContexts<RuneScriptingPlugin>>,
) -> Progress {
    let Some(config) = config else {
        return false.into();
    };
    rule_files(&config)
        .iter()
        .all(|path| log.get(path).is_some_and(|rule| settled(rule, &lua, &rune)))
        .into()
}
// ANCHOR_END: rules_ready

fn settled(
    rule: &RuleFile,
    lua: &ScriptContexts<LuaScriptingPlugin>,
    rune: &ScriptContexts<RuneScriptingPlugin>,
) -> bool {
    has_loaded_context(rule, lua, rune)
        || rule.versions.last().is_some_and(|v| v.refused.is_some())
}

// ANCHOR: record_versions
/// Keeps the line's `RuleVersions` up to date with the rule files, so that a
/// saved scenario records which version of each rule was active. A line
/// loaded from a scenario brings its own record: a rule file that changed
/// since then raises an alarm.
pub(crate) fn record_rule_versions(
    log: Res<RuleLog>,
    mut lines: Query<(&mut RuleVersions, &mut AlarmLog), With<ProductionLine>>,
    unrecorded: Query<Entity, (With<ProductionLine>, Without<RuleVersions>)>,
    clocks: Query<(&SimClock, &LineRun), With<ProductionLine>>,
    mut commands: Commands,
) {
    // A line saved before Chapter 4 has no record yet.
    for line in &unrecorded {
        commands.entity(line).insert(RuleVersions::default());
    }
    let run_time_s = clocks
        .iter()
        .next()
        .map_or(0.0, |(clock, run)| clock.now_s - run.started_at_s);
    for (mut versions, mut alarms) in &mut lines {
        let loaded = versions.is_added() && !versions.entries.is_empty();
        for rule in &log.rules {
            let Some(current) = rule.versions.last() else {
                continue;
            };
            let recorded = versions.entries.iter().rev().find(|v| v.path == rule.path);
            match recorded {
                Some(recorded)
                    if recorded.hash == current.hash
                        && recorded.refused == current.refused =>
                {
                    continue;
                }
                Some(recorded) if loaded && recorded.hash != current.hash => {
                    let text = format!(
                        "rule {} changed since the scenario was saved ({:08x} -> {:08x})",
                        rule.path,
                        recorded.hash >> 32,
                        current.hash >> 32
                    );
                    alarms.notice(run_time_s, "", text);
                }
                _ => {}
            }
            if let Some(reason) = &current.refused {
                // A save that does not load: the previous version decides on.
                let text = format!(
                    "rule {} refused, previous version kept: {reason}",
                    rule.path
                );
                alarms.notice(run_time_s, "", text);
            }
            versions.entries.push(current.clone());
        }
    }
}
// ANCHOR_END: record_versions

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_files_of_a_configuration_are_listed_once_in_order() {
        let mut config = LineConfig::default();
        let rules = [
            ("rules/edd.rn", "run_to_failure"),
            ("spt", "rules/service.lua"),
            ("rules/edd.rn", "rules/service.lua"),
            ("external", "every_hours(4)"),
            // An unknown name is the checks' business, not a file to load.
            ("rules/notes.txt", "rules/edd.rn"),
        ];
        for (station, (dispatch, service)) in config.stations.iter_mut().zip(rules) {
            station.rules = StationRules {
                dispatch: dispatch.to_string(),
                service: service.to_string(),
            };
        }
        assert_eq!(rule_files(&config), ["rules/edd.rn", "rules/service.lua"]);
        assert!(rule_files(&LineConfig::default()).is_empty());
    }
}
