//! The schematic on Volume 2's line 1, headless: what is drawn, what a
//! status change and a belt's load cost, the symbols of the view
//! configuration, and selection by a click.

use std::time::{Duration, Instant};

use bevy::camera::NormalizedRenderTarget;
use bevy::picking::backend::HitData;
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy::state::app::StatesPlugin;
use bevy_prototype_lyon::prelude::*;
use twin2_core::prelude::*;
use twin2_schematic::prelude::*;
use twin2_viz::SelectedStation;
use twin2_viz_extras::cad::CadPlugin;
use twin2_viz_extras::config::{
    TwinView, TwinViewConfig, ViewConfigPath, ViewConfigPlugin,
};
use twin2_viz_extras::highlight::{ALARM, Selected, status_color};

/// How many shapes lyon tessellates in a frame: every changed `Shape`.
#[derive(Resource, Default)]
struct Tessellated(usize);

fn count_tessellations(
    changed: Query<(), Changed<Shape>>,
    mut count: ResMut<Tessellated>,
) {
    count.0 = changed.iter().count();
}

/// Volume 2's line 1, with the view configuration of this volume's view
/// assets and the schematic's drawing; no window, no camera.
fn schematic_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        AssetPlugin {
            file_path: concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../twin2-viz-extras/assets"
            )
            .into(),
            ..default()
        },
        TransformPlugin,
    ))
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    .init_asset::<ColorMaterial>()
    .add_plugins(TwinCorePlugin::default().with_config(LineConfig::default()))
    .add_plugins((CadPlugin, ViewConfigPlugin, SchematicDrawingPlugin))
    .insert_resource(ViewConfigPath("views/line1.view.toml".into()))
    .init_resource::<Tessellated>()
    .add_systems(
        PostUpdate,
        count_tessellations.before(bevy_prototype_lyon::plugin::BuildShapes),
    );
    app.finish();
    app.cleanup();
    app
}

/// Updates until every station's symbol is spawned, giving the loaders time.
fn until_drawn(app: &mut App) {
    let started = Instant::now();
    loop {
        app.update();
        let world = app.world_mut();
        let stations = world.query::<&Station>().iter(world).count();
        let symbols = world
            .query_filtered::<(), (With<StationSymbol>, With<SymbolSpawned>)>()
            .iter(world)
            .count();
        if stations > 0 && symbols == stations {
            // One more frame for the commands of the last spawn.
            app.update();
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the schematic was not drawn"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Pauses the line, so that only what a test changes changes.
fn pause(app: &mut App) {
    let world = app.world_mut();
    let mut run = world.query_filtered::<&mut RunState, With<ProductionLine>>();
    *run.single_mut(world).unwrap() = RunState::Paused;
    app.update();
    app.update();
}

fn station(app: &mut App, name: &str) -> Entity {
    let world = app.world_mut();
    let mut stations = world.query_filtered::<(Entity, &Name), With<Station>>();
    stations
        .iter(world)
        .find(|(_, n)| n.as_str() == name)
        .map(|(e, _)| e)
        .unwrap()
}

/// The drawing of a model entity, of the kind `T`.
fn drawing_of<T: Component>(app: &mut App, model: Entity) -> Entity {
    let world = app.world_mut();
    let drawings = world
        .get::<Drawings>(model)
        .expect("no drawings")
        .entities()
        .to_vec();
    drawings
        .into_iter()
        .find(|d| world.get::<T>(*d).is_some())
        .expect("no drawing of that kind")
}

// ANCHOR: drawn_test
#[test]
fn every_station_and_belt_of_line_1_is_drawn() {
    let mut app = schematic_app();
    until_drawn(&mut app);
    let world = app.world_mut();
    let count = |world: &mut World, f: fn(&World, Entity) -> bool| {
        let all: Vec<Entity> = world.query::<Entity>().iter(world).collect();
        all.into_iter().filter(|e| f(world, *e)).count()
    };
    assert_eq!(count(world, |w, e| w.get::<StationDrawing>(e).is_some()), 5);
    assert_eq!(
        count(world, |w, e| w.get::<ConveyorDrawing>(e).is_some()),
        4
    );
    assert_eq!(
        count(world, |w, e| w.get::<DimensionDrawing>(e).is_some()),
        4
    );
    // Each station's drawings are one relationship away, and every belt has
    // two: its line and its dimension.
    let mut stations = world.query_filtered::<&Drawings, With<Station>>();
    assert!(stations.iter(world).all(|d| d.entities().len() == 1));
    let mut belts = world.query_filtered::<&Drawings, With<Conveyor>>();
    assert!(belts.iter(world).all(|d| d.entities().len() == 2));
    // The saw's blade and the washer's fan are parts of their symbols.
    let mut parts: Vec<String> = world
        .query::<&SymbolMesh>()
        .iter(world)
        .filter(|m| !m.part.is_empty())
        .map(|m| m.part.clone())
        .collect();
    parts.sort();
    assert_eq!(parts, ["blade", "fan"]);
}
// ANCHOR_END: drawn_test

// ANCHOR: recolor_test
/// A breakdown recolors the station's body through its material, and its
/// symbol through theirs: no new mesh, no tessellation.
#[test]
fn a_status_change_recolors_without_a_new_mesh() {
    let mut app = schematic_app();
    until_drawn(&mut app);
    pause(&mut app);
    let mill = station(&mut app, "Mill");
    let body = drawing_of::<StationDrawing>(&mut app, mill);
    let mesh_before = app.world().get::<Mesh2d>(body).unwrap().0.clone();
    *app.world_mut().get_mut::<StationStatus>(mill).unwrap() = StationStatus::Down;
    app.update();
    assert_eq!(app.world().resource::<Tessellated>().0, 0);
    let world = app.world();
    assert_eq!(world.get::<Mesh2d>(body).unwrap().0, mesh_before);
    let material = &world.get::<MeshMaterial2d<ColorMaterial>>(body).unwrap().0;
    let materials = world.resource::<Assets<ColorMaterial>>();
    assert_eq!(
        materials.get(material).unwrap().color,
        status_color(StationStatus::Down)
    );
    let symbol = world
        .get::<Children>(body)
        .unwrap()
        .iter()
        .find_map(|child| world.get::<SymbolSpawned>(child))
        .unwrap();
    let ink = &world.get::<SymbolMesh>(symbol.body).unwrap().material;
    assert_eq!(materials.get(ink).unwrap().color, ALARM);
}
// ANCHOR_END: recolor_test

// ANCHOR: load_test
/// A part more on a belt fills one more slot: lyon tessellates that one
/// shape, and nothing else. The same count again tessellates nothing.
#[test]
fn a_change_of_a_belts_load_rebuilds_only_its_slots() {
    let mut app = schematic_app();
    until_drawn(&mut app);
    pause(&mut app);
    let world = app.world_mut();
    let mut belts = world.query_filtered::<(Entity, &Conveyor), With<Drawings>>();
    let (belt, load) = belts
        .iter(world)
        .find(|(_, c)| c.load.len() < c.capacity)
        .map(|(e, c)| (e, c.load.len()))
        .expect("a belt with room");
    let part = world.spawn_empty().id();
    world.get_mut::<Conveyor>(belt).unwrap().put_on(part, 0.0);
    app.update();
    assert_eq!(app.world().resource::<Tessellated>().0, 1);
    let drawing = drawing_of::<ConveyorDrawing>(&mut app, belt);
    let world = app.world();
    let fill = world
        .get::<Children>(drawing)
        .unwrap()
        .iter()
        .find_map(|child| world.get::<QueueFill>(child))
        .unwrap();
    assert_eq!(fill.shown, load + 1);
    // A change of the belt that leaves its count alone draws nothing.
    app.world_mut()
        .get_mut::<Conveyor>(belt)
        .unwrap()
        .entry_blocked = false;
    app.update();
    assert_eq!(app.world().resource::<Tessellated>().0, 0);
}
// ANCHOR_END: load_test

#[test]
fn every_station_type_has_a_symbol_that_loads_as_written() {
    let mut app = schematic_app();
    until_drawn(&mut app);
    let world = app.world();
    let view = world.resource::<TwinView>();
    let config = world
        .resource::<Assets<TwinViewConfig>>()
        .get(&view.0)
        .unwrap();
    let types: std::collections::BTreeSet<&String> =
        config.config.stations.values().collect();
    assert_eq!(types.len(), 5);
    let symbols = world.resource::<Assets<VectorSymbol>>();
    for kind in types {
        let path = config.symbols.get(kind).expect("a symbol per type");
        let handle = world.resource::<AssetServer>().get_handle(path.clone());
        let symbol = symbols.get(&handle.expect("loaded")).unwrap();
        assert_eq!(symbol.size, Vec2::splat(64.0), "{kind}");
        assert!(
            symbol.approximations.is_empty(),
            "{kind}: {:?}",
            symbol.approximations
        );
    }
}

// ANCHOR: click_test
/// A click on a station's symbol bubbles up to its drawing and selects the
/// station, for every view; its frame turns thick and blue.
#[test]
fn a_click_on_a_symbol_selects_its_station() {
    let mut app = schematic_app();
    until_drawn(&mut app);
    let wash = station(&mut app, "Wash");
    let body = drawing_of::<StationDrawing>(&mut app, wash);
    let world = app.world();
    let symbol = world
        .get::<Children>(body)
        .unwrap()
        .iter()
        .find_map(|child| world.get::<SymbolSpawned>(child))
        .unwrap()
        .body;
    // Pointer events bubble with a traversal that also looks for a
    // `Window`; a world without windows must at least know the component.
    app.world_mut().register_component::<Window>();
    let location = Location {
        target: NormalizedRenderTarget::None {
            width: 1280,
            height: 720,
        },
        position: Vec2::new(640.0, 360.0),
    };
    app.world_mut().trigger(PointerClick {
        entity: symbol,
        pointer: Pointer::new(PointerId::Mouse, location),
        button: PointerButton::Primary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        duration: Duration::from_millis(80),
        count: 1,
    });
    app.update();
    let world = app.world();
    assert!(world.get::<Selected>(wash).is_some());
    assert_eq!(world.resource::<SelectedStation>().0, Some(wash));
    let frame = world
        .get::<Children>(body)
        .unwrap()
        .iter()
        .find_map(|child| world.get::<Frame>(child))
        .unwrap();
    assert!(frame.selected);
}
// ANCHOR_END: click_test
