// harness: headless
//! What a script may touch: one tool script in Lua and one in Rune, run once
//! with the default plugins of `bevy_mod_scripting`, and once with the
//! configuration for rules.
//!
//! The tool finds every station through reflection and shortens its cycle
//! time: Volume 1, Chapter 15's function that edits any component, with a
//! language around it. The rule configuration gives the same scripts nothing
//! of the world.
//!
//! Demonstrates: `BMSPlugin`, the `bms` namespace and its `world`,
//! reflection from a script, what the rule host removes.
//!
//! Run with: `cargo run -p ch04-scripting --example ch04_world_access`

use bevy::asset::AssetPlugin;
use bevy::ecs::system::Command;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_mod_scripting::bindings::ScriptValue;
use bevy_mod_scripting::core::commands::AttachScript;
use bevy_mod_scripting::core::event::CallbackLabel;
use bevy_mod_scripting::lua::LuaScriptingPlugin;
use bevy_mod_scripting::prelude::BMSPlugin;
use bevy_mod_scripting::rune::RuneScriptingPlugin;
use bevy_mod_scripting::script::ScriptAttachment;
use ch04_scripting::host::{
    RuleHostPlugin, RuleLanguage, RuleLog, call_script, load_rule, wait_for_rules,
};

// ANCHOR: station
/// A station's engineering data, reflected like every component of the twin.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
struct StationParams {
    mean_cycle_s: f32,
}
// ANCHOR_END: station

const LUA: &str = "tools/speed_up.lua";
const RUNE: &str = "tools/speed_up.rn";

fn main() {
    // ANCHOR: tool
    println!("== as a tool, with BMSPlugin ==");
    let mut tool = App::new();
    tool.add_plugins((MinimalPlugins, AssetPlugin::default(), BMSPlugin))
        .register_type::<StationParams>();
    tool.finish();
    tool.cleanup();
    let lua = tool.world().resource::<AssetServer>().load(LUA);
    AttachScript::<LuaScriptingPlugin>::new(ScriptAttachment::StaticScript(
        lua.clone(),
    ))
    .apply(tool.world_mut());
    let rune = tool.world().resource::<AssetServer>().load(RUNE);
    AttachScript::<RuneScriptingPlugin>::new(ScriptAttachment::StaticScript(
        rune.clone(),
    ))
    .apply(tool.world_mut());
    // ANCHOR_END: tool
    tool.insert_resource(TimeUpdateStrategy::FixedTimesteps(0));
    let server = |app: &App| app.world().resource::<AssetServer>().clone();
    while !(server(&tool).is_loaded(&lua) && server(&tool).is_loaded(&rune)) {
        tool.update();
    }
    // One more update: the scripting pipeline loads the scripts in PreUpdate.
    tool.update();
    run(tool.world_mut(), RuleLanguage::Lua, lua);
    run(tool.world_mut(), RuleLanguage::Rune, rune);

    // ANCHOR: rule
    println!();
    println!("== as a rule, with the rule host ==");
    let mut rule = App::new();
    rule.add_plugins((MinimalPlugins, AssetPlugin::default(), RuleHostPlugin))
        .register_type::<StationParams>();
    rule.finish();
    rule.cleanup();
    let lua = load_rule(rule.world_mut(), LUA);
    let rune = load_rule(rule.world_mut(), RUNE);
    // ANCHOR_END: rule
    wait_for_rules(&mut rule);
    for (path, record) in [LUA, RUNE]
        .iter()
        .zip(&rule.world().resource::<RuleLog>().rules)
    {
        println!("loaded {path}, version {:016x}", record.versions[0].hash);
    }
    run(rule.world_mut(), RuleLanguage::Lua, lua);
    run(rule.world_mut(), RuleLanguage::Rune, rune);
}

/// Three stations, as the plant's engineering data has them.
fn spawn_stations(world: &mut World) {
    let mut old = world.query_filtered::<Entity, With<StationParams>>();
    let old: Vec<Entity> = old.iter(world).collect();
    for entity in old {
        world.despawn(entity);
    }
    for (name, cycle_s) in [("Saw", 40.0), ("Mill", 55.0), ("Drill", 45.0)] {
        world.spawn((
            Name::new(name),
            StationParams {
                mean_cycle_s: cycle_s,
            },
        ));
    }
}

// ANCHOR: run
/// Asks the Lua script what it can see, then lets the script speed up a
/// fresh set of stations.
fn run(
    world: &mut World,
    language: RuleLanguage,
    script: Handle<bevy_mod_scripting::asset::ScriptAsset>,
) {
    let call = |world: &mut World, function: &str| {
        let function = CallbackLabel::new(function).expect("a valid name");
        call_script(world, language, script.clone(), function, vec![])
    };
    spawn_stations(world);
    if language == RuleLanguage::Rune {
        println!("in Rune:");
    }
    match call(world, "inventory") {
        // Rune has no table of globals to count: its file has no inventory.
        Ok(ScriptValue::Unit) if language == RuleLanguage::Rune => {}
        Ok(ScriptValue::Map(seen)) => {
            let flag = |key: &str| match seen.get(key) {
                Some(ScriptValue::Bool(true)) => "yes",
                _ => "no",
            };
            let names = match seen.get("names") {
                Some(ScriptValue::Integer(n)) => *n,
                _ => 0,
            };
            println!(
                "global names: {names}; world: {}, io: {}, os: {}, math.random: {}",
                flag("world"),
                flag("io"),
                flag("os"),
                flag("random")
            );
        }
        other => println!("inventory: {other:?}"),
    }
    print_stations(world, "before");
    match call(world, "speed_up") {
        Ok(value) => println!("speed_up() returned {value:?}"),
        Err(message) => println!("speed_up() failed: {message}"),
    }
    print_stations(world, "after ");
}
// ANCHOR_END: run

fn print_stations(world: &mut World, when: &str) {
    let mut stations = world.query::<(&Name, &StationParams)>();
    let mut stations: Vec<String> = stations
        .iter(world)
        .map(|(name, params)| format!("{name} {:.1} s", params.mean_cycle_s))
        .collect();
    stations.sort();
    println!("{when}: {}", stations.join(", "));
}
