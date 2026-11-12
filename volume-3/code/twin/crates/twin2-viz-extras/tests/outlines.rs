//! The stations' outlines (Chapter 10): what each highlight asks for, and,
//! on line 1's models, that every mesh below a station can be extruded
//! without cracks and that the outline follows the selection. Headless:
//! outlines are components, and `OutlinePlugin`, which draws them, needs a
//! GPU.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy_mod_outline::{
    ATTRIBUTE_OUTLINE_NORMAL, OutlineStencil, OutlineVolume, PropagateOutline,
};
use twin2_commands::prelude::StationAlarm;
use twin2_core::prelude::*;
use twin2_viz_extras::cad::CadPlugin;
use twin2_viz_extras::config::{ViewConfigPath, ViewConfigPlugin};
use twin2_viz_extras::highlight::{
    ALARM, HOVER, Highlight, HighlightStyle, Machine, SELECTION,
};
use twin2_viz_extras::models::{DressSystems, Dressed, StationModelsPlugin};
use twin2_viz_extras::outlines::{StationOutlinesPlugin, outline_of};

#[test]
fn the_strongest_state_draws_the_outline() {
    let shown = |highlight: Highlight| {
        let o = outline_of(&highlight);
        o.visible.then_some((o.width, o.colour))
    };
    let mut highlight = Highlight::of(true, false, None);
    assert_eq!(shown(highlight), Some((2.0, HOVER)));
    highlight.selected = true;
    assert_eq!(shown(highlight), Some((4.0, SELECTION)));
    let alarm = StationAlarm {
        raised_s: 0.0,
        text: "breakdown".into(),
        acknowledged_by: None,
        cleared: false,
    };
    assert_eq!(
        shown(Highlight::of(true, true, Some(&alarm))),
        Some((5.0, ALARM))
    );
    assert_eq!(shown(Highlight::default()), None);
}

/// What Volume 2's view and the highlight plugin do for every station: a
/// transform at its footprint, and the station becomes a machine.
fn place_stations(
    stations: Query<(Entity, &Placement), Added<Station>>,
    mut commands: Commands,
) {
    for (entity, placement) in &stations {
        commands.entity(entity).insert((
            Transform::from_translation(placement.floor),
            Visibility::default(),
            Machine,
        ));
    }
}

fn outlines_app() -> App {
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
    .add_plugins(TwinCorePlugin::default().with_config(LineConfig::default()))
    .add_plugins((
        CadPlugin,
        ViewConfigPlugin,
        StationModelsPlugin,
        StationOutlinesPlugin,
    ))
    .add_systems(Update, place_stations.before(DressSystems))
    .insert_resource(ViewConfigPath("views/line1.view.toml".into()));
    app.finish();
    app.cleanup();
    app
}

/// Updates until every station wears its model, giving the loaders time.
fn until_dressed(app: &mut App) {
    let started = Instant::now();
    loop {
        app.update();
        let world = app.world_mut();
        let mut dressed = world.query_filtered::<&Dressed, With<Station>>();
        let all = dressed.iter(world).count() == 5
            && dressed.iter(world).all(|d| d.model.is_some());
        if all {
            // One more frame, for the parts that were just spawned.
            app.update();
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no models");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// ANCHOR: twin_test
#[test]
fn every_station_mesh_gets_outline_normals_and_the_outline_follows() {
    let mut app = outlines_app();
    until_dressed(&mut app);
    assert_eq!(
        *app.world().resource::<HighlightStyle>(),
        HighlightStyle::Outlines
    );

    let world = app.world_mut();
    let stations: Vec<Entity> = world
        .query_filtered::<Entity, With<Station>>()
        .iter(world)
        .collect();
    let mut meshes = 0;
    for &station in &stations {
        let entity = world.entity(station);
        assert!(entity.contains::<OutlineStencil>());
        assert!(entity.contains::<PropagateOutline>());
        let mut children = world.query::<&Children>();
        let below: Vec<Entity> =
            children.query(world).iter_descendants(station).collect();
        for part in below {
            let Some(Mesh3d(handle)) = world.get::<Mesh3d>(part) else {
                continue;
            };
            let mesh = world.resource::<Assets<Mesh>>().get(handle).unwrap();
            assert!(mesh.contains_attribute(ATTRIBUTE_OUTLINE_NORMAL));
            meshes += 1;
        }
    }
    assert!(meshes > 10, "{meshes} meshes below the stations");

    // Selecting the Mill shows its outline; the others stay without.
    let mill = stations
        .iter()
        .copied()
        .find(|&s| world.get::<Name>(s).is_some_and(|n| n.as_str() == "Mill"))
        .unwrap();
    app.world_mut().get_mut::<Highlight>(mill).unwrap().selected = true;
    app.update();
    let world = app.world_mut();
    for station in stations {
        let visible = world.get::<OutlineVolume>(station).unwrap().visible;
        assert_eq!(visible, station == mill);
    }
}
// ANCHOR_END: twin_test
