// harness: headless
//! A plant layout described declaratively with BSN and spawned in a headless app.
//!
//! Demonstrates: `bsn!` / `bsn_list!`, scene functions and `@` includes, field patching,
//! `#Name` entity references, `Children [ .. -- .. ]` and a custom relationship list,
//! `FromTemplate` for components holding entities and handles, `asset_value`,
//! `template(..)`, a `SceneComponent` with props, `on(..)` observers, the `Ready` event,
//! `.spawn()` systems and `commands.spawn_scene`.
//!
//! Run with: `cargo run --example ch15_bsn_plant_layout`

use bevy::{
    ecs::{system::SystemParam, template::EntityTemplate},
    prelude::*,
    scene::{Ready, ScenePlugin},
};

// ANCHOR: components
#[derive(Component, Default, Clone)]
struct Line;

/// Plain data: `Default + Clone` is all BSN needs.
#[derive(Component, Default, Clone, Debug)]
struct Station {
    cycle_time_s: f32,
    buffer_capacity: u32,
}

#[derive(Component, Default, Clone, Debug)]
enum Heating {
    #[default]
    None,
    Electric {
        kw: f32,
    },
}

/// Holds entity references, which only exist at spawn time: derive `FromTemplate`.
#[derive(Component, FromTemplate)]
struct Conveyor {
    from: Entity,
    to: Entity,
    length_m: f32,
}

/// A wall display that watches one station.
#[derive(Component, FromTemplate)]
struct Monitor {
    target: Entity,
}

#[derive(Component, Default, Clone)]
struct Sensor {
    alarm_above_c: f32,
}

/// A custom relationship (Chapter 8): a sensor is mounted on a station.
#[derive(Component)]
#[relationship(relationship_target = Sensors)]
struct MountedOn(Entity);

#[derive(Component)]
#[relationship_target(relationship = MountedOn, linked_spawn)]
struct Sensors(Vec<Entity>);

/// An asset, created inline by the scene with `asset_value`.
#[derive(Asset, TypePath)]
struct WorkInstruction {
    steps: Vec<&'static str>,
}

/// Holds an asset handle: derive `FromTemplate` so the handle is made at spawn time.
#[derive(Component, FromTemplate)]
struct Instructions(Handle<WorkInstruction>);

/// Inventory number assigned from a world resource while spawning.
#[derive(Component, Clone)]
struct AssetTag(u32);

#[derive(Resource, Default)]
struct NextAssetTag(u32);

#[derive(EntityEvent)]
struct OverTemperature {
    entity: Entity,
    celsius: f32,
}
// ANCHOR_END: components

// ANCHOR: station
/// The base "prefab" for every station.
fn station() -> impl Scene {
    bsn! {
        Station { cycle_time_s: 10.0, buffer_capacity: 4 }
        Heating::None
        // An ad-hoc template: runs at spawn time with access to the world.
        template(|ctx| {
            let mut next = ctx.resource_mut::<NextAssetTag>();
            next.0 += 1;
            Ok(AssetTag(next.0))
        })
    }
}
// ANCHOR_END: station

// ANCHOR: workcell
/// A station with temperature sensors and an alarm handler. As a `SceneComponent`,
/// spawning `@Workcell` always brings the whole scene along.
#[derive(SceneComponent, Default, Clone)]
#[scene(WorkcellProps)]
struct Workcell;

struct WorkcellProps {
    sensors: usize,
    alarm_above_c: f32,
}

impl Default for WorkcellProps {
    fn default() -> Self {
        Self {
            sensors: 1,
            alarm_above_c: 80.0,
        }
    }
}

impl Workcell {
    fn scene(props: WorkcellProps) -> impl Scene {
        let limit = props.alarm_above_c;
        // Plain Rust builds a Vec of scenes; a Vec of scenes is a SceneList.
        let sensors: Vec<_> = (1..=props.sensors)
            .map(|i| bsn! { Name({format!("T{i}")}) Sensor { alarm_above_c: limit } })
            .collect();
        bsn! {
            @station()
            Instructions(asset_value(WorkInstruction { steps: vec!["load", "process", "unload"] }))
            Sensors [ {sensors} ]
            on(|alarm: On<OverTemperature>, names: Query<&Name>| {
                let name = names.get(alarm.entity).unwrap();
                println!("ALARM {name}: {:.1} C", alarm.celsius);
            })
        }
    }
}
// ANCHOR_END: workcell

// ANCHOR: conveyor
/// Scene functions can take entity references as parameters.
fn conveyor(from: EntityTemplate, to: EntityTemplate, length_m: f32) -> impl Scene {
    bsn! {
        Conveyor { from, to, length_m }
    }
}
// ANCHOR_END: conveyor

// ANCHOR: plant
fn plant() -> impl SceneList {
    bsn_list! {
        #LineA
        Line
        on(|ready: On<Ready>, children: Query<&Children>| {
            let n = children.get(ready.entity).map_or(0, Children::len);
            println!("Ready<LineA>: {n} children are in place");
        })
        Children [
            #Press
            @Workcell
            Station { cycle_time_s: 4.0 }
            --
            #Oven
            @Workcell { @sensors: 2, @alarm_above_c: 90.0 }
            Station { cycle_time_s: 6.0 }
            Heating::Electric { kw: 12.5 }
            --
            #Packer
            @station()
            Station { buffer_capacity: 8 }
            --
            #Belt1
            @conveyor(#Press, #Oven, 4.5)
            --
            #Belt2
            Conveyor { from: #Oven, to: #Packer, length_m: 2.0 }
        ]
        --
        // A second root in the same list: it can still see names from the first.
        #OvenMonitor
        Monitor { target: #Oven }
    }
}
// ANCHOR_END: plant

// ANCHOR: main
fn main() {
    App::new()
        // BSN needs the scene plugin, which needs the asset system. No window.
        .add_plugins((MinimalPlugins, AssetPlugin::default(), ScenePlugin))
        .init_asset::<WorkInstruction>()
        .init_resource::<NextAssetTag>()
        // A global observer for comparison: `Add` runs top-down, before children exist.
        .add_observer(|add: On<Add<Line>>, children: Query<&Children>| {
            let n = children.get(add.entity).map_or(0, Children::len);
            println!("Add<Line>: {n} children so far");
        })
        // `.spawn()` turns a function returning a scene (list) into a system.
        .add_systems(Startup, plant.spawn())
        .add_systems(Update, script)
        .run();
}
// ANCHOR_END: main

/// Named entities without a parent: the roots of the printed layout.
type LayoutRoot = (Without<ChildOf>, Without<MountedOn>, With<Name>);

/// What printing the layout needs: its roots, a query over every component the
/// printout shows, and the work instructions.
#[derive(SystemParam)]
struct LayoutTree<'w, 's> {
    roots: Query<'w, 's, Entity, LayoutRoot>,
    world_dump: Query<'w, 's, EntityDump>,
    instructions: Res<'w, Assets<WorkInstruction>>,
}

// ANCHOR: script
fn script(
    mut frame: Local<u32>,
    mut commands: Commands,
    lines: Query<Entity, With<Line>>,
    stations: Query<(Entity, &Name), With<Station>>,
    tree: LayoutTree,
    mut exit: MessageWriter<AppExit>,
) {
    let LayoutTree {
        roots,
        world_dump,
        instructions,
    } = tree;
    *frame += 1;
    match *frame {
        1 => {
            println!("\n== spawned layout ==");
            for root in &roots {
                print_tree(root, 0, &world_dump, &instructions);
            }
            // Trigger the observer that the Workcell scene attached to the oven.
            let (oven, _) =
                stations.iter().find(|(_, n)| n.as_str() == "Oven").unwrap();
            commands.trigger(OverTemperature {
                entity: oven,
                celsius: 93.4,
            });
            // Spawning scenes at runtime: same scene functions, plus a ChildOf patch.
            let line = lines.single().unwrap();
            commands.spawn_scene(bsn! {
                #Labeler
                @station()
                Station { cycle_time_s: 2.5 }
                ChildOf(line)
            });
            // The equivalent with plain bundles: no patching, so every field is spelled out.
            commands.spawn((
                Name::new("Wrapper"),
                Station {
                    cycle_time_s: 2.5,
                    buffer_capacity: 4,
                },
                Heating::None,
                ChildOf(line),
            ));
        }
        _ => {
            let names: Vec<&str> = stations.iter().map(|(_, n)| n.as_str()).collect();
            println!("\nstations after runtime spawns: {}", names.join(", "));
            exit.write(AppExit::Success);
        }
    }
}
// ANCHOR_END: script

type EntityDump = (
    Entity,
    &'static Name,
    Option<&'static Station>,
    Option<&'static Heating>,
    Option<&'static Conveyor>,
    Option<&'static Monitor>,
    Option<&'static Sensor>,
    Option<&'static AssetTag>,
    Option<&'static Instructions>,
    Option<&'static Children>,
    Option<&'static Sensors>,
);

fn print_tree(
    entity: Entity,
    depth: usize,
    dump: &Query<EntityDump>,
    instructions: &Assets<WorkInstruction>,
) {
    let Ok((
        _,
        name,
        station,
        heating,
        conveyor,
        monitor,
        sensor,
        tag,
        docs,
        children,
        sensors,
    )) = dump.get(entity)
    else {
        return;
    };
    let mut line = format!("{}{name}", "  ".repeat(depth));
    if let Some(s) = station {
        line += &format!(
            " Station {{ cycle {} s, buffer {} }}",
            s.cycle_time_s, s.buffer_capacity
        );
    }
    if let Some(Heating::Electric { kw }) = heating {
        line += &format!(" heated {kw} kW");
    }
    if let Some(tag) = tag {
        line += &format!(" tag #{}", tag.0);
    }
    if let Some(doc) = docs.and_then(|d| instructions.get(&d.0)) {
        line += &format!(" ({} steps)", doc.steps.len());
    }
    if let Some(c) = conveyor {
        let from = dump.get(c.from).map_or("?", |d| d.1.as_str());
        let to = dump.get(c.to).map_or("?", |d| d.1.as_str());
        line += &format!(" Conveyor {from} -> {to}, {} m", c.length_m);
    }
    if let Some(m) = monitor {
        let target = dump.get(m.target).map_or("?", |d| d.1.as_str());
        line += &format!(" Monitor watching {target}");
    }
    if let Some(s) = sensor {
        line += &format!(" Sensor (alarm above {} C)", s.alarm_above_c);
    }
    println!("{line}");
    for sensor in sensors.into_iter().flat_map(Sensors::iter) {
        print_tree(sensor, depth + 2, dump, instructions);
    }
    for child in children.into_iter().flat_map(Children::iter) {
        print_tree(child, depth + 1, dump, instructions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spawns the plant (without the `script` system) and runs one update.
    fn spawned_plant() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), ScenePlugin))
            .init_asset::<WorkInstruction>()
            .init_resource::<NextAssetTag>()
            .add_systems(Startup, plant.spawn());
        app.update();
        app
    }

    fn entity_named(world: &mut World, name: &str) -> Entity {
        world
            .query::<(Entity, &Name)>()
            .iter(world)
            .find(|(_, n)| n.as_str() == name)
            .map(|(entity, _)| entity)
            .unwrap_or_else(|| panic!("no entity named {name}"))
    }

    #[test]
    fn patches_override_only_the_fields_they_name() {
        let mut app = spawned_plant();
        let world = app.world_mut();
        let station = |world: &mut World, name: &str| {
            let entity = entity_named(world, name);
            let s = world.get::<Station>(entity).unwrap();
            (s.cycle_time_s, s.buffer_capacity)
        };
        assert_eq!(station(world, "Press"), (4.0, 4));
        assert_eq!(station(world, "Oven"), (6.0, 4));
        assert_eq!(station(world, "Packer"), (10.0, 8));
        let oven = entity_named(world, "Oven");
        assert!(matches!(
            world.get::<Heating>(oven),
            Some(Heating::Electric { kw }) if *kw == 12.5
        ));
    }

    #[test]
    fn every_station_gets_a_distinct_asset_tag() {
        let mut app = spawned_plant();
        let world = app.world_mut();
        let mut tags: Vec<u32> = world
            .query_filtered::<&AssetTag, With<Station>>()
            .iter(world)
            .map(|tag| tag.0)
            .collect();
        tags.sort_unstable();
        assert_eq!(tags, [1, 2, 3]);
        assert_eq!(world.resource::<NextAssetTag>().0, 3);
    }

    #[test]
    fn workcell_props_set_the_sensors() {
        let mut app = spawned_plant();
        let world = app.world_mut();
        let oven = entity_named(world, "Oven");
        let sensors = world.get::<Sensors>(oven).unwrap().0.clone();
        assert_eq!(sensors.len(), 2);
        for sensor in sensors {
            assert_eq!(world.get::<Sensor>(sensor).unwrap().alarm_above_c, 90.0);
        }
        let press = entity_named(world, "Press");
        assert_eq!(world.get::<Sensors>(press).unwrap().0.len(), 1);
        let packer = entity_named(world, "Packer");
        assert!(world.get::<Sensors>(packer).is_none(), "not a workcell");
    }

    #[test]
    fn entity_references_resolve_across_the_scene_list() {
        let mut app = spawned_plant();
        let world = app.world_mut();
        let [press, oven, packer] =
            ["Press", "Oven", "Packer"].map(|n| entity_named(world, n));
        let belt_1 = entity_named(world, "Belt1");
        let belt_2 = entity_named(world, "Belt2");
        let monitor = entity_named(world, "OvenMonitor");
        let ends = |world: &World, belt| {
            let c = world.get::<Conveyor>(belt).unwrap();
            (c.from, c.to, c.length_m)
        };
        assert_eq!(ends(world, belt_1), (press, oven, 4.5));
        assert_eq!(ends(world, belt_2), (oven, packer, 2.0));
        assert_eq!(world.get::<Monitor>(monitor).unwrap().target, oven);
    }
}
