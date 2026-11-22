//! Station models from the view configuration, and their colliders, which
//! picking sees and Volume 2's physics does not.

use std::time::{Duration, Instant};

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use twin2_core::prelude::*;
use twin2_physics::{PHYSICS_STEP_S, PhysicalTransportPlugin, TwinPhysicsPlugin};
use twin2_viz_extras::cad::{CadModel, CadPlugin, CadSettings};
use twin2_viz_extras::config::{
    TwinView, TwinViewConfig, ViewConfigPath, ViewConfigPlugin,
};
use twin2_viz_extras::models::{
    DressSystems, Dressed, MODEL_COLLIDERS, PickedPart, StationLook,
    StationModelsPlugin, standing_offset,
};

/// What Volume 2's view does for every station: a transform at its
/// footprint, so that the models below it stand where the station stands.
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

/// A headless twin with assets. With Avian's `collider-from-mesh` feature,
/// which this crate turns on for every crate of the build, Avian watches
/// mesh assets, so even a twin without a view needs them.
fn base_app(config: LineConfig) -> App {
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
    .add_plugins(TwinCorePlugin::default().with_config(config));
    app
}

fn view_app(config: LineConfig, view: Option<&str>) -> App {
    let mut app = base_app(config);
    app.add_plugins((CadPlugin, ViewConfigPlugin, StationModelsPlugin))
        .add_systems(Update, place_stations.before(DressSystems));
    if let Some(path) = view {
        app.insert_resource(ViewConfigPath(path.into()));
    }
    app
}

/// Updates until every station wears its model, giving the loaders time.
fn until_dressed(app: &mut App) {
    let started = Instant::now();
    loop {
        app.update();
        let world = app.world_mut();
        let mut stations = world.query_filtered::<Option<&Dressed>, With<Station>>();
        let all = stations
            .iter(world)
            .all(|dressed| dressed.is_some_and(|d| d.model.is_some()));
        if all {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "models did not load"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn every_station_of_line_1_wears_its_model() {
    let mut app = view_app(LineConfig::default(), Some("views/line1.view.toml"));
    app.finish();
    app.cleanup();
    until_dressed(&mut app);
    let world = app.world_mut();
    let mut stations = world.query::<(Entity, &Name, &Placement, &Children)>();
    let stations: Vec<_> = stations
        .iter(world)
        .map(|(e, n, p, c)| (e, n.to_string(), *p, c.to_vec()))
        .collect();
    let view = world.resource::<TwinView>().0.clone();
    let config = world
        .resource::<Assets<TwinViewConfig>>()
        .get(&view)
        .unwrap();
    assert_eq!(config.config.stations.len(), 5);
    for (_, name, placement, children) in stations {
        let look = children
            .iter()
            .copied()
            .find(|c| world.get::<StationLook>(*c).is_some())
            .expect("a look");
        let parts: Vec<Entity> = world.get::<Children>(look).unwrap().to_vec();
        let picked = parts
            .iter()
            .filter(|p| world.get::<PickedPart>(**p).is_some())
            .count();
        // Every part twice, once per look, and the stack lamp.
        assert_eq!(parts.len(), 2 * picked + 1, "{name}");
        let expected = match name.as_str() {
            "Saw" | "Wash" => 1,
            "Mill" | "Inspect" => 7,
            "Drill" => 6,
            other => panic!("unexpected station {other}"),
        };
        assert_eq!(picked, expected, "{name}");
        for part in parts
            .iter()
            .filter(|p| world.get::<PickedPart>(**p).is_some())
        {
            let layers = world.get::<CollisionLayers>(*part).expect("layers");
            assert_eq!(layers.memberships, MODEL_COLLIDERS);
            assert_eq!(layers.filters, LayerMask::NONE);
            assert!(world.get::<Collider>(*part).is_some(), "{name}");
        }
        // The model fits the station's footprint and height.
        let model = config.model_of(&name).unwrap();
        let model = world.resource::<Assets<CadModel>>().get(model).unwrap();
        let size = model.max - model.min;
        assert!(size.cmple(placement.size + 0.001).all(), "{name}: {size}");
    }
}

#[test]
fn a_model_stands_on_the_floor_centered_on_the_footprint() {
    let model = CadModel {
        parts: Vec::new(),
        settings: CadSettings::default(),
        min: Vec3::new(-1.0, 0.2, -2.0),
        max: Vec3::new(3.0, 2.0, 4.0),
    };
    let offset = standing_offset(&model);
    assert_eq!(offset, Vec3::new(-1.0, -0.2, -1.0));
    let (min, max) = (model.min + offset, model.max + offset);
    assert_eq!(min.y, 0.0);
    assert_eq!((min + max) * Vec3::new(1.0, 0.0, 1.0), Vec3::ZERO);
}

/// The physical mode, a few minutes, with or without boxes and colliders
/// below the stations.
fn physical_run(with_looks: bool) -> (LineKpis, Vec<(u64, [u32; 3])>) {
    let config = LineConfig {
        seed: 3,
        step_s: PHYSICS_STEP_S,
        ..default()
    };
    let mut app = if with_looks {
        view_app(config, None)
    } else {
        base_app(config)
    };
    app.add_plugins((TwinPhysicsPlugin, PhysicalTransportPlugin));
    let steps = (60.0 / PHYSICS_STEP_S).round() as u32;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(steps))
        .insert_resource(Time::<Virtual>::from_max_delta(Duration::from_secs(120)));
    app.finish();
    app.cleanup();
    while run_time_s(app.world()) < 4.0 * 60.0 - 1e-6 {
        app.update();
    }
    let world = app.world_mut();
    if with_looks {
        let mut colliders = world.query_filtered::<(), With<PickedPart>>();
        assert_eq!(colliders.iter(world).count(), 5, "a box per station");
    }
    let mut parts = world.query::<(&Part, &Position)>();
    let mut positions: Vec<(u64, [u32; 3])> = parts
        .iter(world)
        .map(|(part, position)| (part.serial, position.0.to_array().map(f32::to_bits)))
        .collect();
    positions.sort();
    (line_state::<LineKpis>(world).clone(), positions)
}

// ANCHOR: physics_untouched
#[test]
fn model_colliders_leave_the_physical_mode_alone() {
    let (kpis, positions) = physical_run(false);
    let (with_kpis, with_positions) = physical_run(true);
    assert!(!positions.is_empty());
    assert_eq!(kpis.completed, with_kpis.completed);
    assert_eq!(kpis.wip, with_kpis.wip);
    // Every part's position, bit for bit.
    assert_eq!(positions, with_positions);
}
// ANCHOR_END: physics_untouched
