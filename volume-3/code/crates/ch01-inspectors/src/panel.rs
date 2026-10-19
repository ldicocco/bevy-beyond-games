//! A panel for the machine the user selected, built from the inspector's own
//! pieces: the model's components only, and the ones the simulation writes
//! without widgets that could change them.

use std::any::TypeId;

use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use bevy::reflect::{CreateTypeData, TypeRegistration};
use bevy_egui::egui;
use bevy_inspector_egui::bevy_inspector::{guess_entity_name, ui_for_entity};
use bevy_inspector_egui::reflect_inspector::{Context, InspectorUi};
use bevy_inspector_egui::restricted_world_view::{ReflectBorrow, RestrictedWorldView};

use crate::cell::{MachineStats, SetpointWrites};
use crate::view::Selected;

// ANCHOR: read_only
/// Type data: a tool shows components of this type, but does not let the
/// user edit them. A derive registers it with `#[reflect(ReadOnly)]`;
/// `CellInspectorPlugin` registers it for the cell's types.
#[derive(Clone)]
pub struct ReflectReadOnly;

impl<T> CreateTypeData<T> for ReflectReadOnly {
    fn create_type_data(_input: ()) -> Self {
        ReflectReadOnly
    }
}
// ANCHOR_END: read_only

// ANCHOR: is_model
/// The crate whose types are the model. The panel shows its components and
/// leaves out the view's (transforms, meshes, visibility) and Bevy's.
const MODEL_CRATE: &str = "ch01_inspectors";

fn is_model(registration: &TypeRegistration) -> bool {
    registration.type_info().type_path_table().crate_name() == Some(MODEL_CRATE)
}
// ANCHOR_END: is_model

// ANCHOR: machine_panel
/// Shows the model components of `entity`: editable ones as the inspector
/// edits them, `ReadOnly` ones without widgets that write.
pub fn machine_panel(world: &mut World, entity: Entity, ui: &mut egui::Ui) {
    let registry = world.resource::<AppTypeRegistry>().clone();
    let registry = registry.read();

    // The entity's model components, by name, and whether they are read-only.
    let Ok(entity_ref) = world.get_entity(entity) else {
        ui.label("This machine no longer exists.");
        return;
    };
    let mut components: Vec<(&str, TypeId, bool)> = entity_ref
        .archetype()
        .components()
        .iter()
        .filter_map(|&id| world.components().get_info(id)?.type_id())
        .filter_map(|type_id| registry.get(type_id))
        .filter(|registration| is_model(registration))
        .map(|registration| {
            (
                registration.type_info().type_path_table().short_path(),
                registration.type_id(),
                registration.data::<ReflectReadOnly>().is_some(),
            )
        })
        .collect();
    components.sort();

    let mut queue = CommandQueue::default();
    let mut view = RestrictedWorldView::new(world);
    for (name, type_id, read_only) in components {
        // One component for the widgets to edit, and the rest of the world
        // for what they may look up (an entity reference, an asset).
        let (mut component, rest) = view.split_off_component((entity, type_id));
        let mut context = Context {
            world: Some(rest),
            queue: Some(&mut queue),
        };
        let mut env = InspectorUi::for_bevy(&registry, &mut context);
        let id = egui::Id::new((entity, type_id));
        egui::CollapsingHeader::new(name)
            .id_salt(id)
            .default_open(true)
            .show(ui, |ui| {
                match component.get_entity_component_reflect(entity, type_id, &registry)
                {
                    Ok(ReflectBorrow::Mutable(mut value)) if !read_only => {
                        // As the crate does it: no change tick unless a
                        // widget reports an edit.
                        let value_ref = value.bypass_change_detection();
                        let partial = value_ref.as_partial_reflect_mut();
                        if env.ui_for_reflect_with_options(partial, ui, id, &()) {
                            value.set_changed();
                        }
                    }
                    Ok(ReflectBorrow::Mutable(value)) => {
                        let partial = value.as_partial_reflect();
                        env.ui_for_reflect_readonly_with_options(partial, ui, id, &());
                    }
                    Ok(ReflectBorrow::Immutable(value)) => {
                        let partial = value.as_partial_reflect();
                        env.ui_for_reflect_readonly_with_options(partial, ui, id, &());
                    }
                    Err(error) => {
                        ui.label(format!("{error:?}"));
                    }
                }
            });
    }
    // Widgets may queue commands, such as a despawn; apply them now.
    queue.apply(world);
}
// ANCHOR_END: machine_panel

// ANCHOR: station_panel
/// The side panel of the station inspector: the selected machine's name,
/// what reflection cannot show, and the components. `show_all` switches to
/// the crate's `ui_for_entity`, which shows every component.
pub fn station_panel(world: &mut World, ui: &mut egui::Ui, show_all: &mut bool) {
    let Some(machine) = world.resource::<Selected>().0 else {
        ui.label("Click a machine to inspect it.");
        return;
    };
    ui.heading(guess_entity_name(world, machine));
    // Derived values are methods, not fields: a line written by hand.
    if let Some(stats) = world.get::<MachineStats>(machine) {
        ui.label(format!(
            "Utilization {:.0} %, {} parts done",
            100.0 * stats.utilization(),
            stats.parts_done
        ));
    }
    let writes = world.resource::<SetpointWrites>().count;
    ui.label(format!("Changed<Oven> has fired {writes} time(s)"));
    ui.checkbox(show_all, "Every component (ui_for_entity)");
    ui.separator();
    if *show_all {
        ui_for_entity(world, machine, ui);
    } else {
        machine_panel(world, machine, ui);
    }
}
// ANCHOR_END: station_panel
