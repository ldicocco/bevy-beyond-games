// harness: headless
//! A tiny text-driven "inspector" for production-line entities, built on bevy_reflect.
//!
//! Demonstrates: `#[derive(Reflect)]`, `#[reflect(Component, Default)]`, automatic type
//! registration, `TypeInfo`, reading every component of an entity without knowing its
//! types, editing fields by path (`GetPath`), parsing values with
//! `TypedReflectDeserializer`, and RON round trips with `ReflectSerializer` /
//! `ReflectDeserializer` + `FromReflect`.
//!
//! Run with: `cargo run --example ch15_reflect_inspector`

use bevy::{
    prelude::*,
    reflect::{
        ReflectRef, TypeRegistry,
        serde::{
            ReflectDeserializer, ReflectSerializer, TypedReflectDeserializer,
            TypedReflectSerializer,
        },
    },
};
use serde::de::DeserializeSeed;
use std::any::TypeId;

// ANCHOR: types
/// A machine on the production line.
#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
struct Station {
    cycle_time_s: f32,
    state: StationState,
    calibration: Calibration,
}

#[derive(Reflect, Default, Debug)]
enum StationState {
    #[default]
    Idle,
    Running {
        parts_per_hour: f32,
    },
    Fault(u16),
}

/// Not a component: just a plain value nested inside one.
#[derive(Reflect, Default, Debug)]
struct Calibration {
    offset: f32,
    gain: f32,
}

#[derive(Component, Reflect, Default)]
#[reflect(Component, Default)]
struct TemperatureSensor {
    celsius: f32,
    alarm_above: f32,
    history: Vec<f32>,
}
// ANCHOR_END: types

fn main() {
    // ANCHOR: app
    // `App::new()` creates the `AppTypeRegistry` resource. With the default
    // `reflect_auto_register` feature it already contains every type in the
    // program that derives `Reflect` - including the ones above.
    let mut app = App::new();
    let world = app.world_mut();
    let registry = world.resource::<AppTypeRegistry>().clone();
    // ANCHOR_END: app

    println!("== 1. Type information ==");
    print_type_info(&registry.read());

    // ANCHOR: spawn
    let press = world
        .spawn((
            Name::new("Press 1"),
            Station {
                cycle_time_s: 12.5,
                state: StationState::Running {
                    parts_per_hour: 288.0,
                },
                calibration: Calibration {
                    offset: -0.4,
                    gain: 1.0,
                },
            },
            TemperatureSensor {
                celsius: 61.0,
                alarm_above: 80.0,
                history: vec![58.5, 60.2, 61.0],
            },
        ))
        .id();
    // ANCHOR_END: spawn

    println!("\n== 2. Inspect 'Press 1' without knowing its types ==");
    dump_entity(world, press, &registry.read());

    // ANCHOR: script
    println!("\n== 3. Edit fields by path ==");
    // (entity name, component, field path, new value in RON syntax)
    let script = [
        ("Press 1", "Station", "cycle_time_s", "11.0"),
        ("Press 1", "Station", "calibration.gain", "1.02"),
        ("Press 1", "Station", "state", "Fault(17)"),
        ("Press 1", "TemperatureSensor", "history[0]", "59.0"),
        ("Press 1", "Station", "calibration.gain", "\"high\""),
        ("Press 1", "Station", "speed", "3.0"),
        ("Press 1", "Conveyor", "speed", "3.0"),
    ];
    for (name, component, path, value) in script {
        match set_field(world, &registry.read(), name, component, path, value) {
            Ok(()) => println!("ok    {component}.{path} = {value}"),
            Err(err) => println!("error {component}.{path}: {err}"),
        }
    }
    dump_entity(world, press, &registry.read());
    // ANCHOR_END: script

    println!("\n== 4. RON round trip ==");
    ron_round_trip(world, press, &registry.read());
}

// ANCHOR: type_info
/// Lists the fields of `Station` using only runtime type information.
fn print_type_info(registry: &TypeRegistry) {
    let registration = registry
        .get_with_short_type_path("Station")
        .expect("Station was registered automatically");
    let info = registration.type_info();
    println!("{} ({:?})", info.type_path(), info.kind());
    if let Ok(struct_info) = info.as_struct() {
        for field in struct_info.iter() {
            println!("  .{}: {}", field.name(), field.type_path());
        }
    }
    let has_component = registration.data::<ReflectComponent>().is_some();
    let has_default = registration.data::<ReflectDefault>().is_some();
    println!(
        "  type data: ReflectComponent={has_component} ReflectDefault={has_default}"
    );
}
// ANCHOR_END: type_info

// ANCHOR: dump_entity
/// Prints every reflectable component of `entity` as `Component.path = value` lines.
fn dump_entity(world: &World, entity: Entity, registry: &TypeRegistry) {
    let entity_ref = world.entity(entity);
    let name = entity_ref.get::<Name>().map_or("?", |n| n.as_str());
    println!("{name} ({entity}):");
    // The archetype knows which components the entity has (as `ComponentId`s).
    for component_id in entity_ref.archetype().components().iter() {
        let Some(type_id) = world
            .components()
            .get_info(*component_id)
            .and_then(|info| info.type_id())
        else {
            continue; // a component without a Rust type (e.g. created by a script)
        };
        // From the `TypeId`, the registry gives us the "how to access it" functions.
        let Some(registration) = registry.get(type_id) else {
            continue; // not reflectable: skip it
        };
        if type_id == TypeId::of::<Name>() {
            continue; // already printed as the heading
        }
        let Some(reflect_component) = registration.data::<ReflectComponent>() else {
            continue;
        };
        let Some(value) = reflect_component.reflect(entity_ref) else {
            continue;
        };
        let name = registration.type_info().type_path_table().short_path();
        print_fields(name, value.as_partial_reflect());
    }
}

/// Walks structs recursively; everything else is printed with its reflected `Debug`.
fn print_fields(path: &str, value: &dyn PartialReflect) {
    match value.reflect_ref() {
        ReflectRef::Struct(s) => {
            for i in 0..s.field_len() {
                let field_name = s.name_at(i).unwrap();
                print_fields(&format!("{path}.{field_name}"), s.field_at(i).unwrap());
            }
        }
        _ => println!("  {path} = {value:?}"),
    }
}
// ANCHOR_END: dump_entity

// ANCHOR: set_field
/// Sets `component.path` on the entity called `name` to a value written in RON.
fn set_field(
    world: &mut World,
    registry: &TypeRegistry,
    name: &str,
    component: &str,
    path: &str,
    ron_value: &str,
) -> Result<(), String> {
    // 1. Find the entity by its `Name`.
    let entity = world
        .query::<(Entity, &Name)>()
        .iter(world)
        .find(|(_, n)| n.as_str() == name)
        .map(|(e, _)| e)
        .ok_or_else(|| format!("no entity named {name:?}"))?;

    // 2. Find the component type by its short name, and its ReflectComponent.
    let reflect_component = registry
        .get_with_short_type_path(component)
        .and_then(|registration| registration.data::<ReflectComponent>())
        .ok_or_else(|| format!("{component} is not a registered component"))?;

    // 3. Borrow the component mutably as `dyn Reflect` and follow the path.
    let mut entity_mut = world.entity_mut(entity);
    let mut reflected = reflect_component
        .reflect_mut(&mut entity_mut)
        .ok_or_else(|| format!("{name:?} has no {component}"))?;
    let field = reflected
        .reflect_path_mut(path)
        .map_err(|err| err.to_string())?;

    // 4. The field knows its own type, so we can parse the text as that type.
    let field_type = field
        .get_represented_type_info()
        .and_then(|info| registry.get(info.type_id()))
        .ok_or("field type is not registered")?;
    let mut ron =
        ron::Deserializer::from_str(ron_value).map_err(|err| err.to_string())?;
    let new_value = TypedReflectDeserializer::new(field_type, registry)
        .deserialize(&mut ron)
        .map_err(|err| err.to_string())?;

    // 5. Patch the field in place. This goes through `Mut`, so change
    //    detection sees the edit like any other mutation.
    field
        .try_apply(new_value.as_ref())
        .map_err(|err| err.to_string())
}
// ANCHOR_END: set_field

// ANCHOR: round_trip
fn ron_round_trip(world: &mut World, press: Entity, registry: &TypeRegistry) {
    let station = world.get::<Station>(press).unwrap();

    // Untyped: the output is a map keyed by the full type path.
    let untyped = ReflectSerializer::new(station, registry);
    let text = ron::to_string(&untyped).unwrap();
    println!("ReflectSerializer:      {text}");

    // Typed: only the value; the reader must already know the type.
    let typed = TypedReflectSerializer::new(&station.calibration, registry);
    println!(
        "TypedReflectSerializer: {}",
        ron::to_string(&typed).unwrap()
    );

    // A complete document comes back as a real Station: the deserializer
    // builds a dynamic value, then converts it with the registered FromReflect.
    let mut ron = ron::Deserializer::from_str(&text).unwrap();
    let full = ReflectDeserializer::new(registry)
        .deserialize(&mut ron)
        .unwrap();
    println!(
        "full document -> {} (a real Reflect: {})",
        full.reflect_type_path(),
        full.try_as_reflect().is_some()
    );
    let copy: Station = full.try_take().expect("a complete document");
    println!(
        "  downcast to Station, cycle_time_s = {}",
        copy.cycle_time_s
    );

    // A partial document cannot become a Calibration (no `offset`, and no
    // `#[reflect(Default)]` to fill it in), so it stays a dynamic value that
    // merely *represents* a Calibration...
    let mut ron = ron::Deserializer::from_str("(gain: 0.98)").unwrap();
    let patch = TypedReflectDeserializer::of::<Calibration>(registry)
        .deserialize(&mut ron)
        .unwrap();
    println!(
        "partial patch -> {} (represents Calibration: {}, a real Reflect: {})",
        patch.reflect_type_path(),
        patch.represents::<Calibration>(),
        patch.try_as_reflect().is_some()
    );
    let converted = Calibration::from_reflect(patch.as_ref());
    println!(
        "  Calibration::from_reflect(patch) is_some: {}",
        converted.is_some()
    );
    // ...but it can be applied on top of a real one: only `gain` changes.
    let mut calibration = Calibration {
        offset: -0.4,
        gain: 1.02,
    };
    calibration.apply(patch.as_ref());
    println!("  after apply: {calibration:?}");

    // ReflectComponent can insert any reflected value as a component.
    let reflect_component = registry
        .get_with_short_type_path("Station")
        .and_then(|r| r.data::<ReflectComponent>())
        .unwrap();
    let mut press_2 = world.spawn(Name::new("Press 2"));
    reflect_component.insert(&mut press_2, &copy, registry);
    let press_2 = press_2.id();
    let cloned = world.get::<Station>(press_2).unwrap();
    println!(
        "'Press 2' got a Station with gain {}",
        cloned.calibration.gain
    );
}
// ANCHOR_END: round_trip

#[cfg(test)]
mod tests {
    use super::*;

    fn world_with_press() -> (App, Entity) {
        let mut app = App::new();
        let press = app
            .world_mut()
            .spawn((Name::new("Press 1"), Station::default()))
            .id();
        (app, press)
    }

    fn set(
        app: &mut App,
        component: &str,
        path: &str,
        value: &str,
    ) -> Result<(), String> {
        let registry = app.world().resource::<AppTypeRegistry>().clone();
        set_field(
            app.world_mut(),
            &registry.read(),
            "Press 1",
            component,
            path,
            value,
        )
    }

    #[test]
    fn set_field_parses_the_value_as_the_field_type() {
        let (mut app, press) = world_with_press();
        set(&mut app, "Station", "calibration.gain", "1.02").unwrap();
        set(
            &mut app,
            "Station",
            "state",
            "Running(parts_per_hour: 120.0)",
        )
        .unwrap();
        let station = app.world().get::<Station>(press).unwrap();
        assert_eq!(station.calibration.gain, 1.02);
        assert!(matches!(
            station.state,
            StationState::Running { parts_per_hour } if parts_per_hour == 120.0
        ));
    }

    #[test]
    fn set_field_reports_what_went_wrong() {
        let (mut app, press) = world_with_press();
        let errors = [
            set(&mut app, "Station", "calibration.gain", "\"high\""),
            set(&mut app, "Station", "speed", "3.0"),
            set(&mut app, "TemperatureSensor", "celsius", "3.0"),
            set(&mut app, "Conveyor", "speed", "3.0"),
        ];
        assert!(errors.iter().all(Result::is_err), "{errors:?}");
        assert_eq!(
            errors[2],
            Err("\"Press 1\" has no TemperatureSensor".into())
        );
        assert_eq!(
            errors[3],
            Err("Conveyor is not a registered component".into())
        );
        // A failed edit leaves the value alone.
        let station = app.world().get::<Station>(press).unwrap();
        assert_eq!(station.calibration.gain, 0.0);
    }

    #[test]
    fn set_field_marks_the_component_as_changed() {
        let (mut app, press) = world_with_press();
        let before = app
            .world()
            .entity(press)
            .get_ref::<Station>()
            .unwrap()
            .last_changed();
        app.world_mut().increment_change_tick();
        set(&mut app, "Station", "cycle_time_s", "11.0").unwrap();
        let after = app
            .world()
            .entity(press)
            .get_ref::<Station>()
            .unwrap()
            .last_changed();
        assert!(after.is_newer_than(before, app.world().read_change_tick()));
    }
}
