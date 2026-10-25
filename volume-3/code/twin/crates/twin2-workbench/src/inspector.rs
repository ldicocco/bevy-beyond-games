//! The inspector tab (Chapter 1) for the twin's stations, and the
//! developer tab.
//!
//! Every model type of Volume 2's twin has `#[type_path = "twin"]`, and
//! Volume 3's additions `"twin3"`, so the station tab shows exactly those
//! components of the selected station, through `bevy-inspector-egui`'s
//! widgets. It shows them read-only: what the simulation writes must not be
//! edited, and what a user may change goes through the command layer, so
//! that it is checked, logged and the same on every client. The cycle time
//! above the components is such an edit: an engineer's change becomes a
//! `SetCycleTime` command.

use std::any::TypeId;

use bevy::prelude::*;
use bevy::reflect::{TypeData, TypeInfo, TypeRegistration};
use bevy_egui::egui;
use bevy_inspector_egui::DefaultInspectorConfigPlugin;
use bevy_inspector_egui::inspector_options::std_options::NumberOptions;
use bevy_inspector_egui::inspector_options::{ReflectInspectorOptions, Target};
use bevy_inspector_egui::reflect_inspector::{Context, InspectorUi};
use bevy_inspector_egui::restricted_world_view::{ReflectBorrow, RestrictedWorldView};
use twin2_commands::prelude::*;
use twin2_core::prelude::*;
use twin2_viz::SelectedStation;

use crate::i18n::Localization;
use crate::user_role;

// ANCHOR: registration
/// Teaches the inspector about the twin's types: units for the parameters
/// and the statistics. Needs no window, so tests can use it.
pub struct TwinInspectorPlugin;

impl Plugin for TwinInspectorPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<DefaultInspectorConfigPlugin>() {
            app.add_plugins(DefaultInspectorConfigPlugin);
        }
        for field in [
            "mean_cycle_s",
            "ideal_cycle_s",
            "mtbf_s",
            "mttr_s",
            "service_s",
        ] {
            field_options::<StationParams>(app, field, seconds::<f32>());
        }
        // The statistics count seconds in `f64`: options for another number
        // type would be silently ignored (Chapter 1).
        for field in [
            "starved_s",
            "working_s",
            "blocked_s",
            "down_s",
            "maintenance_s",
        ] {
            field_options::<StationStats>(app, field, seconds::<f64>());
        }
    }
}

fn seconds<T>() -> NumberOptions<T> {
    let mut options = NumberOptions::default();
    options.suffix = " s".to_string();
    options
}
// ANCHOR_END: registration

/// Chapter 1's `field_options`: inspector options for one field of `T`.
pub fn field_options<T: Reflect + TypePath>(
    app: &mut App,
    field: &str,
    options: impl TypeData,
) {
    let registry = app.world().resource::<AppTypeRegistry>().clone();
    let mut registry = registry.write();
    let registration = registry
        .get_mut(TypeId::of::<T>())
        .unwrap_or_else(|| panic!("{} is not registered", T::type_path()));
    let TypeInfo::Struct(info) = registration.type_info() else {
        panic!("{} is not a struct", T::type_path());
    };
    let index = info
        .index_of(field)
        .unwrap_or_else(|| panic!("{} has no field {field}", T::type_path()));
    let mut all = registration
        .data::<ReflectInspectorOptions>()
        .map(|data| data.0.clone())
        .unwrap_or_default();
    all.insert(Target::Field(index), options);
    registration.insert(ReflectInspectorOptions(all));
}

// ANCHOR: is_model
/// The model's types: Volume 2's (`twin::...`) and this volume's
/// (`twin3::...`). The tab leaves out the view's components and Bevy's.
fn is_model(registration: &TypeRegistration) -> bool {
    matches!(
        registration.type_info().type_path_table().crate_name(),
        Some("twin" | "twin3")
    )
}
// ANCHOR_END: is_model

// ANCHOR: machine_panel
/// Chapter 1's `machine_panel`, read-only: the model components of
/// `entity`, each under its own header.
pub fn machine_panel(world: &mut World, entity: Entity, ui: &mut egui::Ui) {
    let registry = world.resource::<AppTypeRegistry>().clone();
    let registry = registry.read();
    let Ok(entity_ref) = world.get_entity(entity) else {
        return;
    };
    let mut components: Vec<(&str, TypeId)> = entity_ref
        .archetype()
        .components()
        .iter()
        .filter_map(|&id| world.components().get_info(id)?.type_id())
        .filter_map(|type_id| registry.get(type_id))
        .filter(|registration| is_model(registration))
        .map(|r| (r.type_info().type_path_table().short_path(), r.type_id()))
        .collect();
    components.sort();
    let mut view = RestrictedWorldView::new(world);
    for (name, type_id) in components {
        let (mut component, rest) = view.split_off_component((entity, type_id));
        let mut context = Context {
            world: Some(rest),
            queue: None,
        };
        let mut env = InspectorUi::for_bevy(&registry, &mut context);
        let id = egui::Id::new((entity, type_id));
        egui::CollapsingHeader::new(name)
            .id_salt(id)
            .default_open(name != "Reliability" && name != "WorkSlot")
            .show(ui, |ui| {
                match component.get_entity_component_reflect(entity, type_id, &registry)
                {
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
}
// ANCHOR_END: machine_panel

// ANCHOR: station_tab
/// The inspector tab: the selected station's name and figures, what a user
/// may change through commands, and its components.
pub fn station_tab(world: &mut World, ui: &mut egui::Ui) {
    let role = user_role(world);
    let text = |world: &World, id: &str| world.resource::<Localization>().text(id);
    let Some(station) = world.resource::<SelectedStation>().0 else {
        ui.label(text(world, "inspector-none"));
        return;
    };
    let Some(name) = world.get::<Name>(station).map(|n| n.to_string()) else {
        ui.label(text(world, "inspector-gone"));
        return;
    };
    let (status, params, stats) = match (
        world.get::<StationStatus>(station),
        world.get::<StationParams>(station),
        world.get::<StationStats>(station),
    ) {
        (Some(status), Some(params), Some(stats)) => {
            (*status, params.clone(), stats.clone())
        }
        _ => return,
    };
    let alarm = world.get::<StationAlarm>(station).cloned();
    let oee = stats.oee(params.ideal_cycle_s);
    let (heading, figures, cycle, ack) = {
        let l = world.resource::<Localization>();
        (
            format!("{name}  {}", l.text(crate::views::status_id(status))),
            format!(
                "OEE {} %   {} {} %   {} {}",
                l.number(100.0 * oee.overall(), 1),
                l.text("col-utilization"),
                l.number(100.0 * stats.utilization(), 1),
                l.text("col-good"),
                stats.good
            ),
            l.text("inspector-cycle"),
            l.text("alarm-acknowledge"),
        )
    };
    ui.heading(heading);
    ui.label(figures);
    let mut issue = None;
    ui.horizontal(|ui| {
        ui.label(cycle);
        let mut seconds = params.mean_cycle_s;
        let drag = egui::DragValue::new(&mut seconds)
            .range(1.0..=3600.0)
            .suffix(" s")
            .speed(0.5)
            .update_while_editing(false);
        let response = ui.add_enabled(role >= Role::Engineer, drag);
        if response.changed() && seconds != params.mean_cycle_s {
            issue = Some(TwinCommand::SetCycleTime { station, seconds });
        }
    });
    if let Some(alarm) = &alarm {
        ui.horizontal(|ui| {
            ui.colored_label(ui.visuals().error_fg_color, &alarm.text);
            let can = role >= Role::Operator && !alarm.is_acknowledged();
            if ui.add_enabled(can, egui::Button::new(ack)).clicked() {
                issue = Some(TwinCommand::Acknowledge { station });
            }
        });
    }
    if let Some(command) = issue {
        world.write_message(Issue(command));
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| machine_panel(world, station, ui));
}
// ANCHOR_END: station_tab

/// The developer tab: the whole world in the crate's world inspector.
#[cfg(feature = "dev-tools")]
pub fn developer_tab(world: &mut World, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            bevy_inspector_egui::bevy_inspector::ui_for_world(world, ui)
        });
}
