//! The inspector panel: the epidemic's totals and the selected cell of each
//! map, read from the tile entities' components.

use bevy::prelude::*;
use bevy_ecs_tilemap::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use ch11_maps_and_grids::epidemic::{CellCounts, Health};
use ch11_maps_and_grids::floor::{Location, Zone};

use super::{Model, Selected, TileWrites};

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(EguiPrimaryContextPass, panel);
    }
}

const MUTED: egui::Color32 = egui::Color32::from_rgb(150, 156, 166);

// ANCHOR: panel
fn panel(
    mut contexts: EguiContexts,
    model: Res<Model>,
    writes: Res<TileWrites>,
    time: Res<Time<Virtual>>,
    cells: Query<(&TilePos, &CellCounts), With<Selected>>,
    floor: Query<(&TilePos, &Zone, Option<&Location>), With<Selected>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        "root".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::right("inspector")
        .exact_size(300.0)
        .show(&mut root, |ui| {
            let model = &model.0;
            ui.heading("Epidemic");
            let totals = model.totals();
            ui.label(format!(
                "day {}{}",
                model.day,
                if time.is_paused() { " (paused)" } else { "" }
            ));
            ui.label(format!(
                "{} susceptible, {} infected, {} recovered",
                totals.susceptible, totals.infected, totals.recovered
            ));
            ui.colored_label(
                MUTED,
                format!("tiles changed by the last day: {} of 10000", writes.0),
            );
            ui.separator();
            match cells.single() {
                Ok((position, counts)) => {
                    ui.strong(format!("Cell ({}, {})", position.x, position.y));
                    ui.label(format!(
                        "{} susceptible, {} infected, {} recovered",
                        counts.susceptible, counts.infected, counts.recovered
                    ));
                    let first = model.first_infected(position.x, position.y);
                    ui.label(match first {
                        Some(day) => format!("first infection here: day {day}"),
                        None => "no infection here yet".into(),
                    });
                    let agents = model.agents_in(position.x, position.y);
                    let list: Vec<String> = agents
                        .iter()
                        .map(|&i| {
                            let state = match model.agents[i].health {
                                Health::Susceptible => "S",
                                Health::Infected => "I",
                                Health::Recovered => "R",
                            };
                            format!("#{i} {state}")
                        })
                        .collect();
                    ui.label(format!("agents: {}", list.join(", ")));
                }
                Err(_) => {
                    ui.colored_label(MUTED, "Click a cell of the epidemic.");
                }
            }
            ui.separator();
            ui.heading("Warehouse floor");
            match floor.single() {
                Ok((position, zone, location)) => {
                    match location {
                        Some(l) => ui.strong(format!("{}, {}", l.code, zone.name())),
                        None => ui.strong(zone.name()),
                    };
                    ui.label(format!(
                        "cell ({}, {}), 1 m x 1 m",
                        position.x, position.y
                    ));
                    if let Some(l) = location {
                        ui.label(format!("pallets: {} of {}", l.pallets, l.capacity));
                    }
                    ui.label(format!("access: {}", zone.access()));
                }
                Err(_) => {
                    ui.colored_label(MUTED, "Click a cell of the floor.");
                }
            }
            ui.separator();
            ui.colored_label(MUTED, "Click a cell to inspect it. Space pauses.");
        });
    Ok(())
}
// ANCHOR_END: panel
