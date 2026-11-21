// harness: window frame=120
//! The change-detection pitfall of egui systems, and how to fix it.
//!
//! Three sliders edit three resources. An `Update` system counts, frame by frame,
//! how often each resource looks "changed". The naive slider marks its resource
//! changed every frame, even when nobody touches it; the fixed variants only
//! report real edits. After 120 frames the counts are printed.
//!
//! Run with: `cargo run -p egui-tools --bin ch23_change_detection`

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};

// ANCHOR: resources
#[derive(Resource, Clone, Copy, PartialEq)]
struct NaiveGain(f32);

#[derive(Resource, Clone, Copy, PartialEq)]
struct CopyGain(f32);

#[derive(Resource, Clone, Copy, PartialEq)]
struct BypassGain(f32);
// ANCHOR_END: resources

/// How many `Update` runs saw each resource as changed.
#[derive(Resource, Default)]
struct ChangeCounts {
    frames: u32,
    naive: u32,
    naive_compared: u32,
    copy: u32,
    bypass: u32,
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Change detection lab".into(),
                resolution: (640, 330).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .insert_resource(NaiveGain(2.5))
        .insert_resource(CopyGain(5.0))
        .insert_resource(BypassGain(7.5))
        .init_resource::<ChangeCounts>()
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        })
        .add_systems(EguiPrimaryContextPass, lab_ui)
        .add_systems(Update, count_changes)
        .run();
}

fn lab_ui(
    mut contexts: EguiContexts,
    mut naive: ResMut<NaiveGain>,
    mut copy: ResMut<CopyGain>,
    mut bypass: ResMut<BypassGain>,
    counts: Res<ChangeCounts>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui::CentralPanel::default().show(&mut root_ui(ctx), |ui| {
        ui.heading("Who marked my resource as changed?");
        ui.add_space(8.0);

        // ANCHOR: naive
        // Naive: `&mut naive.0` goes through `ResMut`'s `DerefMut`, which sets
        // the change tick unconditionally. egui runs every frame, so the
        // resource is "changed" every frame, even if the slider never moves.
        ui.add(egui::Slider::new(&mut naive.0, 0.0..=10.0).text("naive ResMut"));
        // ANCHOR_END: naive

        // ANCHOR: copy_fix
        // Fix 1: edit a copy; write back only if the value really differs.
        // Reading through `ResMut` (`Deref`, not `DerefMut`) does not flag it.
        let mut value = *copy;
        ui.add(egui::Slider::new(&mut value.0, 0.0..=10.0).text("copy + set_if_neq"));
        copy.set_if_neq(value);
        // ANCHOR_END: copy_fix

        // ANCHOR: bypass_fix
        // Fix 2: let the widget write without change detection, and flag the
        // change ourselves when egui reports that the user changed the value.
        let response = ui.add(
            egui::Slider::new(&mut bypass.bypass_change_detection().0, 0.0..=10.0)
                .text("bypass + set_changed"),
        );
        if response.changed() {
            bypass.set_changed();
        }
        // ANCHOR_END: bypass_fix

        ui.add_space(12.0);
        ui.separator();
        ui.label(format!("Update runs observed: {}", counts.frames));
        egui::Grid::new("counts")
            .striped(true)
            .num_columns(2)
            .show(ui, |ui| {
                let rows = [
                    ("NaiveGain.is_changed()", counts.naive),
                    ("NaiveGain != Local copy", counts.naive_compared),
                    ("CopyGain.is_changed()", counts.copy),
                    ("BypassGain.is_changed()", counts.bypass),
                ];
                for (label, count) in rows {
                    ui.label(label);
                    ui.monospace(format!("{count:4} of {} frames", counts.frames));
                    ui.end_row();
                }
            });
    });
    Ok(())
}

/// A `Ui` covering the whole window, for top-level panels (egui 0.36 shows
/// panels inside a `Ui`, not directly on the `Context`).
fn root_ui(ctx: &egui::Context) -> egui::Ui {
    egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    )
}

// ANCHOR: count_changes
fn count_changes(
    naive: Res<NaiveGain>,
    copy: Res<CopyGain>,
    bypass: Res<BypassGain>,
    mut counts: ResMut<ChangeCounts>,
    // The consumer-side workaround: remember the last value we reacted to.
    mut last_naive: Local<Option<NaiveGain>>,
) {
    counts.frames += 1;
    counts.naive += u32::from(naive.is_changed());
    if *last_naive != Some(*naive) {
        *last_naive = Some(*naive);
        counts.naive_compared += 1;
    }
    counts.copy += u32::from(copy.is_changed());
    counts.bypass += u32::from(bypass.is_changed());
    if counts.frames == 120 {
        let frames = counts.frames;
        println!("{frames} frames, no slider touched:");
        println!(
            "  NaiveGain.is_changed()   true in {:3} of {frames} frames",
            counts.naive
        );
        println!(
            "  NaiveGain != Local copy  true in {:3} of {frames} frames",
            counts.naive_compared
        );
        println!(
            "  CopyGain.is_changed()    true in {:3} of {frames} frames",
            counts.copy
        );
        println!(
            "  BypassGain.is_changed()  true in {:3} of {frames} frames",
            counts.bypass
        );
    }
}
// ANCHOR_END: count_changes
