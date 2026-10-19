// harness: headless timeout=300
//! What an inspector costs per frame, measured without a window: the world
//! inspector's window, the same number of plain egui headers, and one
//! machine's panel, in worlds of 100 to 10,000 extra entities; then a list
//! of samples shown expanded.
//!
//! Each figure is the mean time of 20 egui passes after 3 warm-up passes,
//! layout and tessellation, in the build's profile (the workspace optimizes
//! dependencies even in the dev profile).
//!
//! Run with: `cargo run -p ch01-inspectors --example ch01_inspector_cost`

use std::time::Instant;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy_egui::egui;
use bevy_inspector_egui::bevy_inspector::ui_for_world;
use bevy_inspector_egui::reflect_inspector::{ui_for_value, ui_for_value_readonly};
use ch01_inspectors::cell::{CellPlugin, Oven};
use ch01_inspectors::panel::machine_panel;
use ch01_inspectors::registration::CellInspectorPlugin;

/// The extra entities: a reading each, like a plant's sensors.
#[derive(Component, Reflect)]
#[reflect(Component)]
struct Reading {
    value: f32,
    unit: String,
}

/// A long history, to show expanded.
#[derive(Reflect)]
struct TemperatureLog {
    samples_c: Vec<f32>,
}

fn main() {
    println!("extra entities   world inspector   headers only   oven panel");
    let mut added = 0;
    let mut app = cell_app();
    for total in [100, 1_000, 10_000] {
        let world = app.world_mut();
        world.spawn_batch((added..total).map(|i| {
            (
                Name::new(format!("Sensor {i:05}")),
                Reading {
                    value: i as f32,
                    unit: "bar".into(),
                },
            )
        }));
        added = total;
        let oven = oven(world);
        // ANCHOR: measure
        let world_window = mean_ms(world, |world, ui| {
            // What WorldInspectorPlugin draws, in the same window.
            egui::Window::new("World Inspector")
                .default_size((320.0, 160.0))
                .show(ui.ctx(), |ui| {
                    egui::ScrollArea::both().show(ui, |ui| {
                        ui_for_world(world, ui);
                        ui.allocate_space(ui.available_size());
                    });
                });
        });
        let panel = mean_ms(world, |world, ui| machine_panel(world, oven, ui));
        // ANCHOR_END: measure
        // egui alone: one collapsed header per entity, named as the
        // inspector names them, in a scroll area.
        let mut names = world.query::<(Entity, &Name)>();
        let names: Vec<String> = names
            .iter(world)
            .map(|(entity, name)| format!("{name} ({entity})"))
            .collect();
        let headers = mean_ms(world, |_, ui| {
            egui::ScrollArea::both().show(ui, |ui| {
                for (i, name) in names.iter().enumerate() {
                    egui::CollapsingHeader::new(name)
                        .id_salt(i)
                        .show(ui, |_| {});
                }
            });
        });
        println!(
            "{total:>14}   {world_window:>12.2} ms   {headers:>9.2} ms   {panel:>7.2} ms"
        );
    }

    // ANCHOR: list
    println!("\nsamples in a list   editable   read-only");
    let world = app.world_mut();
    let registry = world.resource::<AppTypeRegistry>().clone();
    for samples in [100, 1_000, 10_000] {
        let mut log = TemperatureLog {
            samples_c: (0..samples).map(|i| 180.0 + (i % 7) as f32).collect(),
        };
        let editable = mean_ms(world, |_, ui| {
            ui_for_value(&mut log, ui, &registry.read());
        });
        let read_only = mean_ms(world, |_, ui| {
            ui_for_value_readonly(&log, ui, &registry.read());
        });
        println!("{samples:>17}   {editable:>5.2} ms   {read_only:>6.2} ms");
    }
    // ANCHOR_END: list
}

fn cell_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, CellPlugin))
        .add_plugins(CellInspectorPlugin);
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn oven(world: &mut World) -> Entity {
    world
        .query_filtered::<Entity, With<Oven>>()
        .single(world)
        .expect("one oven")
}

/// The mean duration of an egui pass that draws `draw`, with tessellation.
fn mean_ms(world: &mut World, mut draw: impl FnMut(&mut World, &mut egui::Ui)) -> f64 {
    let ctx = egui::Context::default();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        ..default()
    };
    let mut pass = |world: &mut World| {
        let mut output = ctx.run_ui(input(), |ui| draw(world, ui));
        // No renderer here: the font texture's updates are dropped.
        output.textures_delta.clear();
        ctx.tessellate(output.shapes, output.pixels_per_point).len()
    };
    for _ in 0..3 {
        pass(world);
    }
    let start = Instant::now();
    for _ in 0..20 {
        pass(world);
    }
    start.elapsed().as_secs_f64() * 1000.0 / 20.0
}
