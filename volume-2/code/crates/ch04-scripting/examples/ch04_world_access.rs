// harness: headless
//! What a script may touch: one Lua script, run once as a tool with the
//! default plugins of `bevy_mod_scripting`, and once with the configuration
//! for rules.
//!
//! The tool finds every station through reflection and shortens its cycle
//! time: Volume 1, Chapter 15's function that edits any component, with a
//! language around it. The rule configuration gives the same script nothing
//! of the world.
//!
//! Demonstrates: `BMSPlugin`, the `world` global, reflection from a script,
//! what the rule host removes.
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

const SCRIPT: &str = "tools/speed_up.lua";

fn main() {
    // ANCHOR: tool
    println!("== as a tool, with BMSPlugin ==");
    let mut tool = App::new();
    tool.add_plugins((MinimalPlugins, AssetPlugin::default(), BMSPlugin))
        .register_type::<StationParams>();
    tool.finish();
    tool.cleanup();
    let handle = tool.world().resource::<AssetServer>().load(SCRIPT);
    AttachScript::<LuaScriptingPlugin>::new(ScriptAttachment::StaticScript(
        handle.clone(),
    ))
    .apply(tool.world_mut());
    // ANCHOR_END: tool
    spawn_stations(tool.world_mut());
    tool.insert_resource(TimeUpdateStrategy::FixedTimesteps(0));
    while !tool.world().resource::<AssetServer>().is_loaded(&handle) {
        tool.update();
    }
    // One more update: the scripting pipeline loads the script in PreUpdate.
    tool.update();
    run(tool.world_mut(), handle);

    // ANCHOR: rule
    println!();
    println!("== as a rule, with the rule host ==");
    let mut rule = App::new();
    rule.add_plugins((MinimalPlugins, AssetPlugin::default(), RuleHostPlugin))
        .register_type::<StationParams>();
    rule.finish();
    rule.cleanup();
    let handle = load_rule(rule.world_mut(), SCRIPT);
    // ANCHOR_END: rule
    spawn_stations(rule.world_mut());
    wait_for_rules(&mut rule);
    let version = &rule.world().resource::<RuleLog>().rules[0].versions[0];
    println!("loaded {SCRIPT}, version {:016x}", version.hash);
    run(rule.world_mut(), handle);
}

fn spawn_stations(world: &mut World) {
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
/// Asks the script what it can see, then lets it speed up the stations.
fn run(world: &mut World, script: Handle<bevy_mod_scripting::asset::ScriptAsset>) {
    let call = |world: &mut World, function: &str| {
        let function = CallbackLabel::new(function).expect("a valid name");
        call_script(world, RuleLanguage::Lua, script.clone(), function, vec![])
    };
    match call(world, "inventory") {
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
