//! The flows at the stations (Chapter 12): where the view configuration
//! puts them, and how the stations' signals drive them. Headless: emitters
//! and spawners are components, and no GPU draws them.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy_hanabi::{EffectAsset, EffectSimulation, EffectSimulationTime, EffectSpawner};
use twin2_core::prelude::*;
use twin2_signals::tags::parse_tag_rows;
use twin2_signals::{Cause, Quality, Reading, SignalIndex, Value};
use twin2_viz_extras::cad::CadPlugin;
use twin2_viz_extras::config::{
    FlowKind, FlowScale, ViewConfig, ViewConfigPath, ViewConfigPlugin,
};
use twin2_viz_extras::flows::{StationFlow, StationFlowsPlugin, strength};
use twin2_viz_extras::models::{DressSystems, Dressed, StationModelsPlugin};

const VIEW: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/views/line1.view.toml");

/// Line 1's process values, as in its tag file.
const TAGS: &str =
    "tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
mill.spindle_temp,Mill,sensor,degC,ir:100,0.1,,1,,1,,70
mill.spindle_speed,Mill,sensor,rpm,ir:101,,,1,,,,
wash.tank_temp,Wash,sensor,degC,ir:102,0.1,,1,,1,50,
";

#[test]
fn line_1_has_coolant_at_the_mill_and_vapor_at_the_wash() {
    let config: ViewConfig =
        toml::from_str(&std::fs::read_to_string(VIEW).unwrap()).unwrap();
    assert_eq!(config.flows.len(), 2);
    let mill = &config.flows["mill"];
    assert_eq!(mill.kind, FlowKind::Coolant);
    assert_eq!(mill.active, "busy");
    assert_eq!(mill.scale.as_ref().unwrap().signal, "spindle_speed");
    assert_eq!(config.flows["wash"].kind, FlowKind::Vapor);
}

fn reading(value: Value, quality: Quality) -> Reading {
    Reading {
        value,
        at_s: 0.0,
        arrived_s: 0.0,
        quality,
    }
}

// ANCHOR: strength_test
#[test]
fn a_flow_runs_only_while_its_station_works_and_its_signals_are_good() {
    let busy = reading(Value::Bool(true), Quality::Good);
    let idle = reading(Value::Bool(false), Quality::Good);
    let lost = reading(Value::Bool(true), Quality::Bad(Cause::NoValue));
    assert_eq!(strength(Some(&busy), None), Some(1.0));
    assert_eq!(strength(Some(&idle), None), None);
    assert_eq!(strength(Some(&lost), None), None);
    assert_eq!(strength(None, None), None);

    let speed = FlowScale {
        signal: "mill.spindle_speed".into(),
        zero: 0.0,
        full: 12_000.0,
    };
    let rpm = |value| reading(Value::Number(value), Quality::Good);
    let at = |value| strength(Some(&busy), Some((&speed, Some(&rpm(value)))));
    assert_eq!(at(6_000.0), Some(0.5));
    assert_eq!(at(13_000.0), Some(1.0));
    // A spindle running up: in steps of 5 %.
    assert_eq!(at(700.0), Some(0.05));
    assert_eq!(at(100.0), Some(0.0));
    // No speed reading: no flow.
    assert_eq!(strength(Some(&busy), Some((&speed, None))), None);
}
// ANCHOR_END: strength_test

/// What Volume 2's view does for every station: a transform at its
/// footprint (as in `tests/models.rs`).
fn place_stations(
    stations: Query<(Entity, &Placement), Added<Station>>,
    mut commands: Commands,
) {
    for (entity, placement) in &stations {
        commands.entity(entity).insert((
            Transform::from_translation(placement.floor),
            Visibility::default(),
        ));
    }
}

/// A headless twin at ten times real time, one simulated second per
/// update, with line 1's process values, its models and its flows.
fn flows_app() -> App {
    let config = LineConfig::default();
    let tags = twin_tag_map(&config, &parse_tag_rows(TAGS).unwrap()).unwrap();
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        AssetPlugin {
            file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into(),
            ..default()
        },
        TransformPlugin,
    ))
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    // What `HanabiPlugin` adds that the flows use; it needs a GPU.
    .init_asset::<EffectAsset>()
    .init_resource::<Time<EffectSimulation>>()
    .add_plugins(
        TwinCorePlugin::default()
            .with_config(config)
            .with_speed(10.0),
    )
    .insert_resource(tags)
    .add_plugins((
        CadPlugin,
        ViewConfigPlugin,
        StationModelsPlugin,
        StationFlowsPlugin,
    ))
    .add_systems(Update, place_stations.before(DressSystems))
    .insert_resource(ViewConfigPath("views/line1.view.toml".into()))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        100,
    )))
    .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(10)));
    app.finish();
    app.cleanup();
    app
}

/// Updates until the Mill and the Wash have their flows, giving the loaders
/// time.
fn until_flowing(app: &mut App) {
    let started = Instant::now();
    loop {
        app.update();
        let world = app.world_mut();
        let dressed = world
            .query_filtered::<&Dressed, With<Station>>()
            .iter(world)
            .all(|dressed| dressed.model.is_some());
        let flows = world.query::<&StationFlow>().iter(world).count();
        if dressed && flows == 2 {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no flows");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn flows_leave_the_models_where_the_view_says_and_follow_the_signals() {
    let mut app = flows_app();
    until_flowing(&mut app);
    app.update();

    // The coolant leaves 10 mm below the spindle's tip, 0.22 m above the
    // table: the file's point, turned Y up, on a model centered on the
    // footprint (its bounds run from -1.15 to 1.3 m along x and from -0.85
    // to 0.87 m along z).
    let world = app.world_mut();
    let mill = world
        .query::<(&Name, &Placement)>()
        .iter(world)
        .find(|(name, _)| name.as_str() == "Mill")
        .map(|(_, placement)| placement.floor)
        .unwrap();
    let (coolant, at) = world
        .query::<(&StationFlow, &GlobalTransform)>()
        .iter(world)
        .find(|(flow, _)| flow.kind == FlowKind::Coolant)
        .map(|(flow, transform)| (flow.active.clone(), transform.translation()))
        .unwrap();
    assert_eq!(coolant, "mill.busy");
    let expected = mill + Vec3::new(-0.075, 1.04, 0.05 - 0.01);
    assert!(at.distance(expected) < 1e-4, "{at} is not {expected}");

    // Hanabi's clock runs at the inverse of the line's speed.
    let effects = app.world().resource::<Time<EffectSimulation>>();
    assert!((effects.relative_speed() - 0.1).abs() < 1e-6);

    // An hour of the line: the coolant runs exactly while the Mill works,
    // as its sensor reports it, and reaches full strength.
    let (mut on, mut off, mut full) = (0, 0, false);
    for _ in 0..3600 {
        app.update();
        let world = app.world_mut();
        let signal = world.resource::<SignalIndex>().tag("mill.busy").unwrap();
        let busy = world.get::<Reading>(signal).unwrap();
        let working = busy.quality.is_good() && busy.value == Value::Bool(true);
        let (flow, spawner) = world
            .query::<(&StationFlow, &EffectSpawner)>()
            .iter(world)
            .find(|(flow, _)| flow.kind == FlowKind::Coolant)
            .unwrap();
        assert_eq!(spawner.active, working);
        assert_eq!(flow.strength.is_some(), working);
        full |= flow.strength == Some(1.0);
        if working { on += 1 } else { off += 1 }
    }
    assert!(on > 1000 && off > 100, "on {on}, off {off}");
    assert!(full, "the spindle never reached full speed");
}
