// harness: headless
//! When does an inspector mark a component as changed? This program drives
//! the station panel with egui's test harness, without a window, clicks,
//! drags and types into it like a user, and logs every frame in which
//! `Changed<Oven>` or `Changed<Press>` fired, with the value it saw.
//!
//! Each egui pass is followed by one run of the app's schedule, as in a
//! windowed frame.
//!
//! Run with: `cargo run -p ch01-inspectors --example ch01_change_ticks`

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy_egui::egui;
use ch01_inspectors::cell::{CellPlugin, Oven, Press};
use ch01_inspectors::panel::machine_panel;
use ch01_inspectors::registration::CellInspectorPlugin;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};

/// What the harness draws in each pass.
#[derive(Resource, Clone, Copy)]
struct UnderTest {
    entity: Entity,
    hand_built: bool,
}

// ANCHOR: change_log
/// Every change the app's systems saw, in order.
#[derive(Resource, Default)]
struct ChangeLog(Vec<String>);

/// Egui passes drawn so far, and at the last report.
#[derive(Resource, Default)]
struct Passes {
    drawn: usize,
    reported: usize,
}

fn log_changes(
    ovens: Query<&Oven, Changed<Oven>>,
    presses: Query<&Press, Changed<Press>>,
    mut log: ResMut<ChangeLog>,
) {
    for oven in &ovens {
        log.0.push(format!("Oven {:.1} °C", oven.setpoint.0));
    }
    for press in &presses {
        log.0.push(format!("Press {:.0} kN", press.force_kn));
    }
}
// ANCHOR_END: change_log

// ANCHOR: hand_built
/// Volume 1, Chapter 23's pitfall: `&mut` through `Mut<Oven>` marks the
/// oven as changed whether or not the widget writes.
fn hand_built_panel(world: &mut World, oven: Entity, ui: &mut egui::Ui) {
    if let Some(mut oven) = world.get_mut::<Oven>(oven) {
        ui.add(egui::DragValue::new(&mut oven.setpoint.0));
    }
}
// ANCHOR_END: hand_built

fn main() {
    // ANCHOR: harness
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, CellPlugin))
        .add_plugins(CellInspectorPlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .init_resource::<ChangeLog>()
        .init_resource::<Passes>()
        .add_systems(Update, log_changes);
    app.finish();
    app.cleanup();
    app.update(); // spawns the cell
    let oven = entity_with::<Oven>(&mut app);
    let press = entity_with::<Press>(&mut app);
    app.insert_resource(UnderTest {
        entity: oven,
        hand_built: false,
    });

    // One egui pass draws the panel, then the app runs one frame.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(520.0, 900.0))
        .build_ui_state(
            |ui, app: &mut App| {
                let under_test = *app.world().resource::<UnderTest>();
                if under_test.hand_built {
                    hand_built_panel(app.world_mut(), under_test.entity, ui);
                } else {
                    machine_panel(app.world_mut(), under_test.entity, ui);
                }
                app.world_mut().resource_mut::<Passes>().drawn += 1;
                app.update();
            },
            app,
        );
    // ANCHOR_END: harness
    report(&mut harness, "cell spawned, panel created");

    // ANCHOR: script
    for _ in 0..120 {
        harness.step();
    }
    report(&mut harness, "oven panel only shown");

    // Drag the setpoint, the first number field of the oven's panel.
    let at = number_field(&harness, 0).center();
    harness.hover_at(at);
    harness.drag_at(at);
    for x in [10.0, 20.0, 30.0] {
        harness.hover_at(at + egui::vec2(x, 0.0));
    }
    harness.drop_at(at + egui::vec2(30.0, 0.0));
    harness.step(); // one frame per queued event
    report(&mut harness, "setpoint dragged 30 points to the right");

    // Type a setpoint: click into it, type 2, 0, 0, press Enter.
    type_into(&mut harness, 0, "200");
    report(&mut harness, "\"200\" and Enter typed into the setpoint");

    // The same into the press's force, the crate's own number widget.
    show(&mut harness, press, false);
    type_into(&mut harness, 0, "200");
    report(&mut harness, "\"200\" and Enter typed into the force");
    // ANCHOR_END: script

    // ANCHOR: limits
    // Values outside the limits, written by code, then only shown.
    set(&mut harness, |world| {
        world.get_mut::<Press>(press).unwrap().force_kn = 450.0;
        world.get_mut::<Oven>(oven).unwrap().setpoint.0 = 300.0;
    });
    harness.step();
    report(&mut harness, "force of 450 kN (limit 400) only shown");
    show(&mut harness, oven, false);
    report(&mut harness, "setpoint of 300 °C (limit 250) only shown");
    // ANCHOR_END: limits

    show(&mut harness, oven, true);
    for _ in 0..119 {
        harness.step();
    }
    report(&mut harness, "hand-built panel only shown");
}

/// Draws another panel, for one frame so far.
fn show(harness: &mut Harness<'_, App>, entity: Entity, hand_built: bool) {
    harness
        .state_mut()
        .insert_resource(UnderTest { entity, hand_built });
    harness.step();
}

/// Writes to the world as code would, outside the panel, and forgets the
/// change that write causes.
fn set(harness: &mut Harness<'_, App>, write: impl FnOnce(&mut World)) {
    let app = harness.state_mut();
    write(app.world_mut());
    app.update();
    app.world_mut().resource_mut::<ChangeLog>().0.clear();
}

/// The `n`th number field on screen, in the order the panel drew them.
fn number_field(harness: &Harness<'_, App>, n: usize) -> egui::Rect {
    harness
        .query_all(By::new().role(Role::SpinButton))
        .nth(n)
        .expect("a number field")
        .rect()
}

// ANCHOR: type_into
/// Clicks into a number field, types `text` one character per frame, and
/// presses Enter.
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
// ANCHOR_END: type_into

/// Prints what happened since the last report.
fn report(harness: &mut Harness<'_, App>, what: &str) {
    let world = harness.state_mut().world_mut();
    let log = std::mem::take(&mut world.resource_mut::<ChangeLog>().0);
    let mut passes = world.resource_mut::<Passes>();
    let frames = passes.drawn - passes.reported;
    passes.reported = passes.drawn;
    let plural =
        |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    println!(
        "{what} ({}): changed {}",
        plural(frames, "frame"),
        plural(log.len(), "time")
    );
    if !log.is_empty() && log.len() <= 6 {
        println!("    {}", log.join(", "));
    }
}

fn entity_with<T: Component>(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<T>>()
        .single(app.world())
        .expect("one of them")
}
