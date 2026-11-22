//! The hall as built: its two layers, its luminaires and the status shown on
//! both, in an app without a renderer.

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use ch13_realistic_views::hall::{
    ENGINEERING, LINE1, Luminaire, PRESENTATION, Schematic, StackLamp, Station,
    StationStatus, luminaire_positions, show_status, spawn_hall,
};
use ch13_realistic_views::photo::is_ready_for_rays;

fn hall() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>();
    app.world_mut().run_system_once(spawn_hall).unwrap();
    app
}

#[test]
fn luminance_of_a_high_bay() {
    // 20,000 lm from a 1.2 m by 0.3 m diffuser: 20,000 / (pi * 0.36).
    let nits = Luminaire::HIGH_BAY.luminance();
    assert!((nits - 17_684.0).abs() < 1.0, "{nits}");
    assert_eq!(luminaire_positions().len(), 24);
}

#[test]
fn one_station_per_layout_entry_on_both_layers() {
    let mut app = hall();
    let world = app.world_mut();
    let names: Vec<_> = world
        .query::<&Station>()
        .iter(world)
        .map(|s| s.name)
        .collect();
    assert_eq!(names.len(), LINE1.len());
    let engineering = RenderLayers::layer(ENGINEERING);
    let mut schematics =
        world.query_filtered::<(&RenderLayers, &ChildOf), With<Schematic>>();
    assert_eq!(schematics.iter(world).count(), LINE1.len());
    for (layers, _) in schematics.iter(world) {
        assert_eq!(*layers, engineering);
    }
}

// ANCHOR: ready_for_rays_test
/// Every mesh of the presentation layer is built the way Solari wants it,
/// so that photo mode has nothing to fix.
#[test]
fn presentation_meshes_are_ready_for_rays() {
    let mut app = hall();
    let world = app.world_mut();
    let presentation = RenderLayers::layer(PRESENTATION);
    let handles: Vec<_> = world
        .query::<(&Mesh3d, &RenderLayers)>()
        .iter(world)
        .filter(|(_, layers)| layers.intersects(&presentation))
        .map(|(mesh, _)| mesh.0.clone())
        .collect();
    assert!(handles.len() > 100, "{} meshes", handles.len());
    let meshes = world.resource::<Assets<Mesh>>();
    for handle in handles {
        assert!(is_ready_for_rays(meshes.get(&handle).unwrap()));
    }
}
// ANCHOR_END: ready_for_rays_test

#[test]
fn a_status_change_reaches_both_views() {
    let mut app = hall();
    app.add_systems(Update, show_status);
    app.update();
    let world = app.world_mut();
    let (drill, children) = world
        .query::<(Entity, &Station)>()
        .iter(world)
        .find(|(_, s)| s.name == "Drill")
        .map(|(e, _)| e)
        .map(|e| (e, world.get::<Children>(e).unwrap().to_vec()))
        .unwrap();
    *world.get_mut::<StationStatus>(drill).unwrap() = StationStatus::Down;
    app.update();

    let world = app.world();
    let materials = world.resource::<Assets<StandardMaterial>>();
    let material_of = |entity: Entity| {
        let handle = &world
            .get::<MeshMaterial3d<StandardMaterial>>(entity)
            .unwrap()
            .0;
        materials.get(handle).unwrap()
    };
    let schematic = children
        .iter()
        .find(|&&c| world.get::<Schematic>(c).is_some())
        .unwrap();
    let lamp = children
        .iter()
        .find(|&&c| world.get::<StackLamp>(c).is_some())
        .unwrap();
    assert_eq!(
        material_of(*schematic).base_color,
        StationStatus::Down.color()
    );
    assert_eq!(material_of(*lamp).emissive, StationStatus::Down.lamp());
}

#[test]
fn every_luminaire_has_a_rect_light_facing_the_floor() {
    let mut app = hall();
    let world = app.world_mut();
    let luminaires: Vec<(Luminaire, Vec<Entity>)> = world
        .query::<(&Luminaire, &Children)>()
        .iter(world)
        .map(|(fixture, children)| (*fixture, children.to_vec()))
        .collect();
    assert_eq!(luminaires.len(), luminaire_positions().len());
    for (fixture, children) in luminaires {
        let [light] = children[..] else {
            panic!("{} children", children.len());
        };
        let rect = world.get::<RectLight>(light).unwrap();
        assert_eq!(rect.intensity, fixture.lumens);
        assert_eq!((rect.width, rect.height), (fixture.size.x, fixture.size.y));
        let shines = world.get::<Transform>(light).unwrap().forward();
        assert!(
            Vec3::from(shines).abs_diff_eq(Vec3::NEG_Y, 1e-6),
            "{shines:?}"
        );
    }
}

#[test]
fn statuses_cycle_through_all_four() {
    let mut status = StationStatus::Busy;
    let mut seen = Vec::new();
    for _ in 0..4 {
        assert!(!seen.contains(&status), "{status:?} twice");
        seen.push(status);
        status = status.next();
    }
    assert_eq!(status, StationStatus::Busy);
}
