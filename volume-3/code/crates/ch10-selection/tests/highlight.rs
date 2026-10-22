//! The highlight's precedence, its derivation, and why each machine needs a
//! material of its own.

use bevy::prelude::*;
use ch10_selection::channels::own_material;
use ch10_selection::highlight::HighlightSystems;
use ch10_selection::{
    Alarm, AlarmMark, Highlight, HighlightPlugin, Level, Machine, MachineMaterial,
    Selected,
};

fn alarm(acknowledged: bool) -> Alarm {
    Alarm {
        text: "spindle overload".into(),
        acknowledged,
    }
}

// ANCHOR: precedence_test
#[test]
fn alarm_wins_over_selection_and_selection_over_hover() {
    let strongest = |hovered, selected, alarm: Option<Alarm>| {
        Highlight::of(hovered, selected, alarm.as_ref()).strongest()
    };
    assert_eq!(strongest(false, false, None), None);
    assert_eq!(strongest(true, false, None), Some(Level::Hover));
    assert_eq!(strongest(true, true, None), Some(Level::Selected));
    assert_eq!(
        strongest(true, true, Some(alarm(false))),
        Some(Level::Alarm)
    );
    // Acknowledged, the alarm gives the shared channel back.
    assert_eq!(
        strongest(true, true, Some(alarm(true))),
        Some(Level::Selected)
    );
    let mark = Highlight::of(false, false, Some(&alarm(true))).alarm;
    assert_eq!(mark, AlarmMark::Acknowledged);
}
// ANCHOR_END: precedence_test

// ANCHOR: removal_test
/// What a view sees: the highlights that changed in this frame.
#[derive(Resource, Default)]
struct Seen(Vec<bool>);

fn watch(changed: Query<&Highlight, Changed<Highlight>>, mut seen: ResMut<Seen>) {
    seen.0 = changed.iter().map(|h| h.selected).collect();
}

/// Removing `Selected` leaves no changed component behind, yet the
/// highlight follows, and changes once, not every frame.
#[test]
fn the_highlight_follows_removals() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HighlightPlugin))
        .init_resource::<Seen>()
        .add_systems(Update, watch.in_set(HighlightSystems));
    let machine = app.world_mut().spawn(Machine).id();
    app.update();
    let seen = |app: &mut App| {
        app.update();
        std::mem::take(&mut app.world_mut().resource_mut::<Seen>().0)
    };
    app.world_mut().entity_mut(machine).insert(Selected);
    assert_eq!(seen(&mut app), [true]);
    assert!(seen(&mut app).is_empty(), "no change, no write");
    app.world_mut().entity_mut(machine).remove::<Selected>();
    assert_eq!(seen(&mut app), [false]);
}
// ANCHOR_END: removal_test

// ANCHOR: shared_material_test
#[test]
fn a_shared_material_tints_every_machine_that_holds_it() {
    let mut materials = Assets::<StandardMaterial>::default();
    let shared = materials.add(StandardMaterial::default());
    let (a, b) = (shared.clone(), shared.clone());
    materials.get_mut(&a).unwrap().emissive = LinearRgba::gray(0.2);
    assert_eq!(materials.get(&b).unwrap().emissive, LinearRgba::gray(0.2));

    let (a, b) = (
        own_material(&mut materials, &shared),
        own_material(&mut materials, &shared),
    );
    materials.get_mut(&a).unwrap().emissive = LinearRgba::BLACK;
    assert_eq!(materials.get(&a).unwrap().emissive, LinearRgba::BLACK);
    assert_eq!(materials.get(&b).unwrap().emissive, LinearRgba::gray(0.2));
    // The component that keeps a machine's own handle.
    let _ = MachineMaterial(a);
}
// ANCHOR_END: shared_material_test
