//! Which changes to a saved type old files survive. Each test loads a world
//! file written for an older version of a type into a world that knows only
//! the new version, through Bevy's world serialization, as `moonshine-save`
//! does.

use std::any::TypeId;

use bevy::asset::{AssetPath, LoadFromPath, UntypedHandle};
use bevy::ecs::entity::EntityHashMap;
use bevy::ecs::reflect::AppTypeRegistry;
use bevy::prelude::*;
use bevy::reflect::GetTypeRegistration;
use bevy::world_serialization::serde::WorldDeserializer;
use serde::de::DeserializeSeed;

struct NoAssets;

impl LoadFromPath for NoAssets {
    fn load_from_path_erased(
        &mut self,
        _: TypeId,
        _: AssetPath<'static>,
    ) -> UntypedHandle {
        unreachable!("no asset handles in these files")
    }
}

/// Loads `file` into a world whose registry knows only `T` (and the types
/// `T` requires), and returns the world, or the error message.
fn load_world<T: Component + GetTypeRegistration>(file: &str) -> Result<World, String> {
    let mut world = World::new();
    let registry = AppTypeRegistry::default();
    registry.write().register::<T>();
    world.insert_resource(registry.clone());
    let state = {
        let registry = registry.read();
        let mut deserializer = ron::Deserializer::from_str(file).unwrap();
        WorldDeserializer {
            type_registry: &registry,
            load_from_path: &mut NoAssets,
        }
        .deserialize(&mut deserializer)
        .map_err(|error| error.to_string())?
    };
    state
        .write_to_world(&mut world, &mut EntityHashMap::default())
        .map_err(|error| error.to_string())?;
    Ok(world)
}

/// Loads `file` and returns the loaded component, or the error message.
fn load<T: Component + Clone + GetTypeRegistration>(file: &str) -> Result<T, String> {
    let mut world = load_world::<T>(file)?;
    let mut query = world.query::<&T>();
    Ok(query.single(&world).unwrap().clone())
}

/// A world file with one entity and one component.
fn file(type_path: &str, value: &str) -> String {
    format!(
        "(resources: {{}}, entities: {{ 4294967295: (components: {{ \"{type_path}\": {value} }}) }})"
    )
}

// Version 1 of every type in this file was `Station { cycle_s: f64 }`.

/// A field added with `#[reflect(default)]`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component)]
#[type_path = "compat"]
struct AddedWithDefault {
    cycle_s: f64,
    #[reflect(default)]
    cycle_cv: f64,
}

#[test]
fn a_field_added_with_a_default_loads() {
    let loaded =
        load::<AddedWithDefault>(&file("compat::AddedWithDefault", "(cycle_s: 40.0)"));
    assert_eq!(
        loaded,
        Ok(AddedWithDefault {
            cycle_s: 40.0,
            cycle_cv: 0.0
        })
    );
}

/// A field added without a default, in a type without `Default`.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
#[type_path = "compat"]
struct AddedWithout {
    cycle_s: f64,
    cycle_cv: f64,
}

#[test]
#[should_panic(expected = "Couldn't create an instance of")]
fn a_field_added_without_a_default_panics_while_loading() {
    let _ = load::<AddedWithout>(&file("compat::AddedWithout", "(cycle_s: 40.0)"));
}

/// A field added without a field default, in a type that reflects `Default`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "compat"]
struct AddedToDefaultType {
    cycle_s: f64,
    cycle_cv: f64,
}

impl Default for AddedToDefaultType {
    fn default() -> Self {
        Self {
            cycle_s: 60.0,
            cycle_cv: 0.25,
        }
    }
}

#[test]
fn a_type_that_reflects_default_fills_a_missing_field() {
    let loaded = load::<AddedToDefaultType>(&file(
        "compat::AddedToDefaultType",
        "(cycle_s: 40.0)",
    ));
    assert_eq!(
        loaded,
        Ok(AddedToDefaultType {
            cycle_s: 40.0,
            cycle_cv: 0.25
        })
    );
}

/// A component added to the model, required by a component old files have.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component)]
#[type_path = "compat"]
#[require(NewComponent)]
struct Holder {
    cycle_s: f64,
}

#[derive(Component, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Component, Default)]
#[type_path = "compat"]
struct NewComponent {
    count: u32,
}

#[test]
fn a_new_required_component_comes_with_its_default() {
    let mut world =
        load_world::<Holder>(&file("compat::Holder", "(cycle_s: 40.0)")).unwrap();
    let mut query = world.query::<(&Holder, &NewComponent)>();
    let (holder, new) = query.single(&world).unwrap();
    assert_eq!(holder, &Holder { cycle_s: 40.0 });
    assert_eq!(new, &NewComponent::default());
}

/// A field removed (or renamed: the old name is unknown).
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
#[type_path = "compat"]
struct Removed {
    cycle_cv: f64,
}

#[test]
fn a_removed_or_renamed_field_fails() {
    let error =
        load::<Removed>(&file("compat::Removed", "(cycle_s: 40.0, cycle_cv: 0.2)"))
            .unwrap_err();
    assert!(error.contains("unknown field `cycle_s`"), "{error}");
}

/// A type whose path was not fixed, after a move to another module: the old
/// file names the old path.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
struct Moved {
    cycle_s: f64,
}

#[test]
fn a_moved_type_without_a_fixed_path_fails() {
    let error =
        load::<Moved>(&file("old_module::Moved", "(cycle_s: 40.0)")).unwrap_err();
    assert!(
        error.contains("no registration found for `old_module::Moved`"),
        "{error}"
    );
}

mod somewhere_else {
    use bevy::prelude::*;

    /// The same move, with a fixed path: the path stays `compat::Fixed`.
    #[derive(Component, Reflect, Clone, Debug, PartialEq)]
    #[reflect(Component)]
    #[type_path = "compat"]
    pub struct Fixed {
        pub cycle_s: f64,
    }
}

#[test]
fn a_moved_type_with_a_fixed_path_loads() {
    let loaded =
        load::<somewhere_else::Fixed>(&file("compat::Fixed", "(cycle_s: 40.0)"));
    assert_eq!(loaded, Ok(somewhere_else::Fixed { cycle_s: 40.0 }));
}

/// A field whose type changed from `f64` to `Option<f64>`.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
#[type_path = "compat"]
struct Retyped {
    cycle_s: Option<f64>,
}

#[test]
fn a_field_with_a_new_type_fails() {
    let error =
        load::<Retyped>(&file("compat::Retyped", "(cycle_s: 40.0)")).unwrap_err();
    assert!(error.contains("Expected option"), "{error}");
}

/// An enum whose variant `Down` was renamed to `Broken`.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
#[type_path = "compat"]
enum Renamed {
    Working,
    Broken,
}

#[test]
fn a_renamed_variant_fails() {
    let error = load::<Renamed>(&file("compat::Renamed", "Down")).unwrap_err();
    assert!(error.contains("Down"), "{error}");
    let _ = (Renamed::Working, Renamed::Broken);
}

/// Prints every message, for the chapter: `cargo test -p ch03-scenarios
/// --test compatibility -- --nocapture messages`.
#[test]
fn messages() {
    let cases = [
        load::<Removed>(&file("compat::Removed", "(cycle_s: 40.0, cycle_cv: 0.2)"))
            .err(),
        load::<Moved>(&file("old_module::Moved", "(cycle_s: 40.0)")).err(),
        load::<Retyped>(&file("compat::Retyped", "(cycle_s: 40.0)")).err(),
        load::<Renamed>(&file("compat::Renamed", "Down")).err(),
    ];
    for message in cases.into_iter().flatten() {
        println!("{message}");
    }
}
