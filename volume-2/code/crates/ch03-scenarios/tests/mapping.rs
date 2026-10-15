//! Entity references across a save and a load: what `moonshine-save` and
//! Bevy's world serialization map, and what they do not.

use std::path::PathBuf;

use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use ch03_scenarios::line::*;
use ch03_scenarios::scenario::{load_scenario, save_scenario};
use moonshine_save::prelude::*;

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir()
        .join("ch03_scenarios_tests")
        .join(format!("{name}.scn.ron"))
}

/// A line after two hours, saved, and the snapshot it was saved with.
fn saved_line(name: &str) -> (PathBuf, LineSnapshot) {
    let path = temp_file(name);
    let mut app = build_app(demo_setup());
    spawn_line(app.world_mut());
    run_until(&mut app, 2.0);
    set_run_state(app.world_mut(), RunState::Paused);
    save_scenario(app.world_mut(), &path, name, "");
    (path, snapshot(app.world_mut()))
}

/// An app whose entity indices and generations differ from the saving app's.
fn crowded_app() -> App {
    let mut app = build_app(demo_setup());
    let world = app.world_mut();
    let spawned: Vec<Entity> = (0..50).map(|_| world.spawn_empty().id()).collect();
    // Despawn every other one, so freed indices come back with a new
    // generation.
    for entity in spawned.iter().step_by(2) {
        world.despawn(*entity);
    }
    app
}

// ANCHOR: mapping_test
#[test]
fn references_survive_a_load_into_a_crowded_world() {
    let (path, saved) = saved_line("crowded");
    let mut app = crowded_app();
    load_scenario(app.world_mut(), &path).unwrap();
    // Every reference points at an entity of the right kind...
    assert_eq!(check_references(app.world_mut()), Vec::<String>::new());
    // ...and the state, with parts named by serial, is the one saved.
    assert_eq!(snapshot(app.world_mut()), saved);
}
// ANCHOR_END: mapping_test

/// A component like `WorkSlot`, but whose entity field is not marked.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[require(Save)]
struct UnmarkedHolder {
    part: Entity,
}

/// The recipe of `moonshine-save` 0.8's README: derive and reflect
/// `MapEntities`, without `#[entities]` on the field.
#[derive(Component, MapEntities, Reflect, Debug)]
#[reflect(Component, MapEntities)]
#[require(Save)]
struct ReadmeHolder(Entity);

#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
#[require(Save)]
struct Target;

#[derive(Component)]
struct Bystander;

fn save_and_reload(spawn: impl FnOnce(&mut World, Entity), name: &str) -> App {
    let path = temp_file(name);
    let mut source = App::new();
    source.add_plugins((MinimalPlugins, AssetPlugin::default()));
    source.add_observer(save_on_default_event);
    let world = source.world_mut();
    let target = world.spawn(Target).id();
    spawn(world, target);
    world.trigger_save(SaveWorld::default_into_file(&path));
    world.flush();

    let mut loaded = App::new();
    loaded.add_plugins((MinimalPlugins, AssetPlugin::default()));
    loaded.add_observer(load_on_default_event);
    let world = loaded.world_mut();
    // Unrelated entities take the indices the saved entities had.
    for _ in 0..10 {
        world.spawn(Bystander);
    }
    world.trigger_load(LoadWorld::default_from_file(&path));
    world.flush();
    loaded
}

// ANCHOR: unmapped_test
#[test]
fn an_unmarked_entity_field_points_at_an_unrelated_entity() {
    let mut app = save_and_reload(
        |world, target| {
            world.spawn(UnmarkedHolder { part: target });
        },
        "unmarked",
    );
    let world = app.world_mut();
    let holder = world.query::<&UnmarkedHolder>().single(world).unwrap();
    // The field still holds the id from the saving world. Here, that id
    // belongs to a bystander: no error, just the wrong entity.
    let pointed_at = world.entity(holder.part);
    assert!(pointed_at.contains::<Bystander>());
    assert!(!pointed_at.contains::<Target>());
}
// ANCHOR_END: unmapped_test

#[test]
fn the_readme_recipe_alone_does_not_map_the_field() {
    let mut app = save_and_reload(
        |world, target| {
            world.spawn(ReadmeHolder(target));
        },
        "readme",
    );
    let world = app.world_mut();
    let holder = world.query::<&ReadmeHolder>().single(world).unwrap();
    // `#[derive(MapEntities)]` maps only fields marked `#[entities]`, and
    // `write_to_world` calls `Component::map_entities`, not the reflected
    // `MapEntities`: the field keeps its old value.
    assert!(world.entity(holder.0).contains::<Bystander>());
}

#[test]
fn a_reference_to_an_unsaved_entity_points_at_nothing() {
    let path = temp_file("unsaved");
    let mut app = build_app(demo_setup());
    spawn_line(app.world_mut());
    run_until(&mut app, 1.0);
    // The Mill holds an entity that is not saved: not a part, no `Save`.
    let mill = {
        let world = app.world_mut();
        let mut stations = world.query::<(Entity, &Name)>();
        stations
            .iter(world)
            .find(|(_, name)| name.as_str() == "Mill")
            .unwrap()
            .0
    };
    let stranger = app.world_mut().spawn_empty().id();
    app.world_mut().get_mut::<WorkSlot>(mill).unwrap().part = Some(stranger);
    save_scenario(app.world_mut(), &path, "unsaved", "");

    let mut loaded = build_app(demo_setup());
    load_scenario(loaded.world_mut(), &path).unwrap();
    let world = loaded.world_mut();
    let slot = world
        .query::<(&Name, &WorkSlot)>()
        .iter(world)
        .find(|(name, _)| name.as_str() == "Mill")
        .unwrap()
        .1
        .clone();
    // The mapper gives references to entities outside the file an id that
    // never belongs to a living entity: the first lookup fails.
    let held = slot.part.unwrap();
    assert!(world.get_entity(held).is_err());
    assert_eq!(
        check_references(world),
        vec![format!("Mill: holds {held}, which is not a part")]
    );
}

/// What an observer of `Add<Station>` sees while a scenario is being
/// written into the world.
#[derive(Resource, Default, Debug)]
struct SeenAtAdd(Vec<(bool, bool, bool, StationStatus)>);

/// Which of a station's components are there yet, and its status.
type Present = (
    Has<Name>,
    Has<StationParams>,
    Has<StationOf>,
    &'static StationStatus,
);

// ANCHOR: observer_test
#[test]
fn observers_run_while_the_loaded_entity_is_half_built() {
    let (path, _) = saved_line("observers");
    let mut app = build_app(demo_setup());
    app.init_resource::<SeenAtAdd>();
    app.add_observer(
        |add: On<Add<Station>>,
         stations: Query<Present>,
         mut seen: ResMut<SeenAtAdd>| {
            let (name, params, line, status) = stations.get(add.entity).unwrap();
            seen.0.push((name, params, line, *status));
        },
    );
    load_scenario(app.world_mut(), &path).unwrap();
    let seen = &app.world().resource::<SeenAtAdd>().0;
    // Components arrive in the order of their type paths: `Name` comes
    // before `line::Station`, `line::StationOf` and `line::StationParams`
    // after it. The status is still the default from `#[require]`.
    assert_eq!(seen.len(), 3);
    for &(name, params, line, status) in seen {
        assert!(name && !params && !line);
        assert_eq!(status, StationStatus::Starved);
    }
    // Once the load is done, the stations are complete, and two of them are
    // working.
    let world = app.world_mut();
    let working = world
        .query::<&StationStatus>()
        .iter(world)
        .filter(|status| **status == StationStatus::Working)
        .count();
    assert_eq!(working, 2);
}
// ANCHOR_END: observer_test

#[test]
fn a_load_replaces_saved_and_view_entities_and_nothing_else() {
    let (path, _) = saved_line("replace");
    let mut app = build_app(demo_setup());
    spawn_line(app.world_mut());
    app.world_mut().spawn(Bystander);
    run_until(&mut app, 1.0); // builds the stack lights of the app's line
    let old_line = line_entity(app.world_mut()).unwrap();
    let old_lights: Vec<Entity> = {
        let world = app.world_mut();
        let mut lights =
            world.query_filtered::<Entity, With<ch03_scenarios::view::StackLight>>();
        lights.iter(world).collect()
    };
    assert_eq!(old_lights.len(), 3);
    load_scenario(app.world_mut(), &path).unwrap();
    app.update();
    let world = app.world_mut();
    // The app's own line (marked `Save`) and its lights (marked `Unload`)
    // are gone; the bystander, which has neither marker, stays.
    assert!(world.get_entity(old_line).is_err());
    assert!(
        old_lights
            .iter()
            .all(|light| world.get_entity(*light).is_err())
    );
    assert_eq!(world.query::<&Bystander>().iter(world).count(), 1);
    // The view rebuilt one light per loaded station.
    let mut lights = world.query::<&ch03_scenarios::view::StackLight>();
    assert_eq!(lights.iter(world).count(), 3);
}
