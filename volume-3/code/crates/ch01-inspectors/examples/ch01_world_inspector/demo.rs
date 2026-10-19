//! `--demo`: what a user would do in the first seconds, for the screenshot.
//! Types "oven" into the World Inspector's search field, makes the window
//! larger and the speed window wider, and opens the oven's entity, its
//! `Oven` component and its `MachineState`.
//!
//! Pointer input goes to egui as `EguiInputEvent` messages, in egui's
//! points; window positions come from egui's memory, which knows each
//! window's rectangle by an id made from its title. The offsets inside a
//! window were measured on a screenshot.

use bevy::ecs::component::Components;
use bevy::prelude::*;
use bevy_egui::input::EguiInputEvent;
use bevy_egui::{EguiContexts, PrimaryEguiContext, egui};
use ch01_inspectors::cell::Oven;

/// Where the pointer goes, relative to a window's rectangle.
enum Target {
    /// Near the bottom-right corner, where egui's resize handle is.
    Corner(&'static str),
    /// The corner where the drag started, moved by a fraction of `delta`.
    Dragged(egui::Vec2, f32),
    /// An offset from the top-left corner.
    At(&'static str, egui::Vec2),
}

const WORLD: &str = "World Inspector";
const SPEED: &str = "CellSpeed";

/// Rows in the World Inspector, in points: the first entity's header below
/// the window's top, and the height of a row.
const FIRST_ROW: f32 = 92.0;
const ROW: f32 = 21.0;

/// The oven's components as the inspector lists them, sorted by their short
/// names: where the demo finds the rows it clicks.
pub fn find_rows(
    oven: Single<EntityRef, With<Oven>>,
    components: &Components,
    mut commands: Commands,
) {
    let mut names: Vec<String> = oven
        .archetype()
        .components()
        .iter()
        .filter_map(|&id| components.get_info(id))
        .map(|info| info.name().shortname().to_string())
        .collect();
    names.sort();
    let row = |name: &str| names.iter().position(|n| n == name).unwrap_or(0);
    commands.insert_resource(Rows {
        oven: row("Oven"),
        state: row("MachineState"),
    });
}

#[derive(Resource, Default)]
pub struct Rows {
    oven: usize,
    state: usize,
}

pub fn play(
    rows: Option<Res<Rows>>,
    mut frame: Local<u32>,
    mut drag_start: Local<Option<egui::Pos2>>,
    mut contexts: EguiContexts,
    context: Single<Entity, With<PrimaryEguiContext>>,
    mut input: MessageWriter<EguiInputEvent>,
) -> Result {
    *frame += 1;
    let ctx = contexts.ctx_mut()?;
    if *frame == 30 {
        // The search field keeps its text in egui's memory, under an id the
        // crate builds from a fixed name.
        let id = egui::Id::new("default_world_entities_filter").with("word");
        ctx.data_mut(|data| {
            *data.get_persisted_mut_or_default::<String>(id) = "oven".into()
        });
        return Ok(());
    }
    let enlarge = egui::vec2(170.0, 320.0);
    let widen = egui::vec2(150.0, 0.0);
    let entity = egui::vec2(80.0, FIRST_ROW);
    let rows = rows
        .as_deref()
        .map_or((0, 0), |rows| (rows.oven, rows.state));
    let oven = entity + egui::vec2(0.0, ROW * (1 + rows.0) as f32);
    let state = entity + egui::vec2(0.0, ROW * (1 + rows.1) as f32);
    let (target, press) = match *frame {
        40 => (Target::Corner(WORLD), None),
        41 => (Target::Corner(WORLD), Some(true)),
        42..=46 => (Target::Dragged(enlarge, (*frame - 41) as f32 / 5.0), None),
        47 => (Target::Dragged(enlarge, 1.0), Some(false)),
        60 => (Target::Corner(SPEED), None),
        61 => (Target::Corner(SPEED), Some(true)),
        62..=66 => (Target::Dragged(widen, (*frame - 61) as f32 / 5.0), None),
        67 => (Target::Dragged(widen, 1.0), Some(false)),
        // The only entity the search leaves, below the search field.
        80 => (Target::At(WORLD, entity), None),
        81 => (Target::At(WORLD, entity), Some(true)),
        82 => (Target::At(WORLD, entity), Some(false)),
        // Its `Oven` component, then `MachineState` above it.
        90 => (Target::At(WORLD, oven), None),
        91 => (Target::At(WORLD, oven), Some(true)),
        92 => (Target::At(WORLD, oven), Some(false)),
        95 => (Target::At(WORLD, state), None),
        96 => (Target::At(WORLD, state), Some(true)),
        97 => (Target::At(WORLD, state), Some(false)),
        // Out of the way.
        100 => (Target::At(WORLD, egui::vec2(900.0, 0.0)), None),
        _ => return Ok(()),
    };
    // egui 0.36 names a window's area after `Some(title)`.
    let rect =
        |title: &str| ctx.memory(|memory| memory.area_rect(egui::Id::new(Some(title))));
    let pos = match target {
        Target::Corner(title) => {
            let Some(rect) = rect(title) else {
                return Ok(());
            };
            let corner = rect.max - egui::vec2(3.0, 3.0);
            *drag_start = Some(corner);
            corner
        }
        Target::Dragged(delta, share) => match *drag_start {
            Some(start) => start + delta * share,
            None => return Ok(()),
        },
        Target::At(title, offset) => match rect(title) {
            Some(rect) => rect.min + offset,
            None => return Ok(()),
        },
    };
    let event = match press {
        None => egui::Event::PointerMoved(pos),
        Some(pressed) => egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    };
    input.write(EguiInputEvent {
        context: *context,
        event,
    });
    Ok(())
}
