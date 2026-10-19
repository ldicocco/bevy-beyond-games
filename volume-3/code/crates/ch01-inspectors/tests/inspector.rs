//! The inspector's behavior the chapter relies on, checked without a window:
//! when it marks components as changed, what limits do, and which
//! components it can show and edit.

use std::any::TypeId;
use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy_egui::egui;
use bevy_inspector_egui::bevy_inspector::ui_for_resource;
use bevy_inspector_egui::quick::WorldInspectorPlugin;
use bevy_inspector_egui::restricted_world_view::{
    Error, ReflectBorrow, RestrictedWorldView,
};
use ch01_inspectors::cell::{
    CellPlugin, CellSpeed, Load, OnConveyor, Oven, PartSource, Press,
};
use ch01_inspectors::panel::machine_panel;
use ch01_inspectors::registration::CellInspectorPlugin;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};

/// The values `Changed<Oven>` and `Changed<Press>` saw, one per change.
#[derive(Resource, Default)]
struct Seen(Vec<f32>);

fn record(
    ovens: Query<&Oven, Changed<Oven>>,
    presses: Query<&Press, Changed<Press>>,
    mut seen: ResMut<Seen>,
) {
    seen.0.extend(ovens.iter().map(|oven| oven.setpoint.0));
    seen.0.extend(presses.iter().map(|press| press.force_kn));
}

#[derive(Resource, Clone, Copy)]
struct Shown(Entity);

fn cell_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, CellPlugin))
        .add_plugins(CellInspectorPlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .init_resource::<Seen>()
        .add_systems(Update, record);
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn entity_with<T: Component>(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<T>>()
        .single(app.world())
        .unwrap()
}

/// A harness that draws the machine panel of `T`'s entity, then runs one
/// frame of the app, in every pass; the changes seen so far are dropped.
fn panel_of<T: Component>() -> Harness<'static, App> {
    let mut app = cell_app();
    let entity = entity_with::<T>(&mut app);
    app.insert_resource(Shown(entity));
    let mut harness = Harness::builder()
        .with_size(egui::vec2(520.0, 900.0))
        .build_ui_state(
            |ui, app: &mut App| {
                let shown = app.world().resource::<Shown>().0;
                machine_panel(app.world_mut(), shown, ui);
                app.update();
            },
            app,
        );
    seen(&mut harness);
    harness
}

fn seen(harness: &mut Harness<'_, App>) -> Vec<f32> {
    std::mem::take(&mut harness.state_mut().world_mut().resource_mut::<Seen>().0)
}

fn number_field(harness: &Harness<'_, App>, n: usize) -> egui::Rect {
    harness
        .query_all(By::new().role(Role::SpinButton))
        .nth(n)
        .expect("a number field")
        .rect()
}

fn type_into(harness: &mut Harness<'_, App>, field: usize, text: &str) {
    let at = number_field(harness, field).center();
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.step();
    for c in text.chars() {
        harness.event(egui::Event::Text(c.to_string()));
        harness.step();
    }
    harness.key_press(egui::Key::Enter);
    harness.step();
}

#[test]
fn showing_a_panel_changes_nothing() {
    let mut harness = panel_of::<Oven>();
    for _ in 0..120 {
        harness.step();
    }
    assert_eq!(seen(&mut harness), Vec::<f32>::new());
}

#[test]
fn a_drag_changes_the_oven_in_each_frame_it_moves_it() {
    let mut harness = panel_of::<Oven>();
    let at = number_field(&harness, 0).center();
    harness.hover_at(at);
    harness.drag_at(at);
    for x in [10.0, 20.0, 30.0] {
        harness.hover_at(at + egui::vec2(x, 0.0));
    }
    harness.drop_at(at + egui::vec2(30.0, 0.0));
    harness.step();
    assert_eq!(seen(&mut harness), vec![185.0, 190.0, 195.0]);
}

// ANCHOR: typing_test
#[test]
fn typing_into_the_crates_number_field_writes_every_keystroke() {
    let mut harness = panel_of::<Press>();
    type_into(&mut harness, 0, "200");
    // "2" is clamped to the lower limit of 50 kN and written; "20" is
    // clamped again and marked as changed with the same value.
    assert_eq!(seen(&mut harness), vec![50.0, 50.0, 200.0]);
}

#[test]
fn our_temperature_widget_writes_once_on_enter() {
    let mut harness = panel_of::<Oven>();
    type_into(&mut harness, 0, "200");
    assert_eq!(seen(&mut harness), vec![200.0]);
}
// ANCHOR_END: typing_test

#[test]
fn our_widget_keeps_typed_values_within_the_limits() {
    let mut harness = panel_of::<Oven>();
    type_into(&mut harness, 0, "900");
    assert_eq!(seen(&mut harness), vec![250.0]);
}

#[test]
fn limits_overwrite_a_value_that_is_only_shown() {
    let mut harness = panel_of::<Press>();
    let press = harness.state().world().resource::<Shown>().0;
    harness
        .state_mut()
        .world_mut()
        .get_mut::<Press>(press)
        .unwrap()
        .force_kn = 450.0;
    harness.state_mut().update();
    seen(&mut harness);
    harness.step();
    assert_eq!(seen(&mut harness), vec![400.0]);
}

#[test]
fn our_widget_shows_a_value_outside_the_limits_unchanged() {
    let mut harness = panel_of::<Oven>();
    let oven = harness.state().world().resource::<Shown>().0;
    harness
        .state_mut()
        .world_mut()
        .get_mut::<Oven>(oven)
        .unwrap()
        .setpoint
        .0 = 300.0;
    harness.state_mut().update();
    seen(&mut harness);
    harness.step();
    harness.step();
    assert_eq!(seen(&mut harness), Vec::<f32>::new());
    let setpoint = harness
        .state()
        .world()
        .get::<Oven>(oven)
        .unwrap()
        .setpoint
        .0;
    assert_eq!(setpoint, 300.0);
}

// ANCHOR: access_test
/// What the inspector gets for a component of an entity, through the same
/// call its panels use.
fn access<T: Component>(app: &mut App, entity: Entity) -> &'static str {
    let registry = app.world().resource::<AppTypeRegistry>().clone();
    let registry = registry.read();
    let mut world = RestrictedWorldView::new(app.world_mut());
    match world.get_entity_component_reflect(entity, TypeId::of::<T>(), &registry) {
        Ok(ReflectBorrow::Mutable(_)) => "editable",
        Ok(ReflectBorrow::Immutable(_)) => "read-only",
        Err(Error::NoTypeRegistration(_)) => "not registered",
        Err(_) => "error",
    }
}

#[test]
fn relationships_are_read_only_and_unreflected_types_unknown() {
    let mut app = cell_app();
    // Run until the first part is on the infeed.
    for _ in 0..10 {
        app.update();
    }
    let part = entity_with::<OnConveyor>(&mut app);
    let infeed = entity_with::<PartSource>(&mut app);
    // A relationship is an immutable component: Bevy refuses `&mut`.
    assert_eq!(access::<OnConveyor>(&mut app, part), "read-only");
    // Its target is an ordinary component, and editable.
    assert_eq!(access::<Load>(&mut app, infeed), "editable");
    // No `Reflect`, no registration: the inspector can only name it.
    assert_eq!(access::<PartSource>(&mut app, infeed), "not registered");
    // `Reflect` without `#[reflect(Component)]` is enough: the inspector
    // reaches components through `ReflectFromPtr`, which every derive
    // registers, not through `ReflectComponent`.
    let tagged = app.world_mut().spawn(Tag { line: 2 }).id();
    assert_eq!(access::<Tag>(&mut app, tagged), "editable");
}

#[derive(Component, Reflect)]
struct Tag {
    line: u32,
}
// ANCHOR_END: access_test

#[test]
fn showing_a_resource_changes_nothing() {
    #[derive(Resource, Default)]
    struct SpeedChanges(u32);
    let mut app = cell_app();
    app.init_resource::<SpeedChanges>().add_systems(
        Update,
        |speed: Res<CellSpeed>, mut changes: ResMut<SpeedChanges>| {
            if speed.is_changed() {
                changes.0 += 1;
            }
        },
    );
    let mut harness = Harness::new_ui_state(
        |ui, app: &mut App| {
            ui_for_resource::<CellSpeed>(app.world_mut(), ui);
            app.update();
        },
        app,
    );
    for _ in 0..60 {
        harness.step();
    }
    // Once: the system's first run sees the resource as new.
    assert_eq!(harness.state().world().resource::<SpeedChanges>().0, 1);
}

#[test]
#[should_panic(expected = "needs to be added after `EguiPlugin`")]
fn the_quick_plugins_need_egui_plugin() {
    App::new().add_plugins(WorldInspectorPlugin::new());
}
