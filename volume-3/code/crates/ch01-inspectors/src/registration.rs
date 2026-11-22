//! What the inspector needs to know about the cell's types: widgets, limits
//! and units for some fields, and which components tools must not edit.
//!
//! The cell's model does not depend on the inspector, so its types cannot
//! derive `InspectorOptions`. Everything is registered here instead, at
//! startup, in the type registry the inspector reads.

use std::any::TypeId;

use bevy::prelude::*;
use bevy::reflect::{TypeData, TypeInfo};
use bevy_inspector_egui::DefaultInspectorConfigPlugin;
use bevy_inspector_egui::inspector_egui_impls::InspectorEguiImpl;
use bevy_inspector_egui::inspector_options::std_options::{
    EntityDisplay, EntityOptions, NumberOptions,
};
use bevy_inspector_egui::inspector_options::{ReflectInspectorOptions, Target};

use crate::cell::{
    Celsius, Conveyor, MachineState, MachineStats, Oven, OvenTemperature, Placement,
    Press, Routing, WorkSlot,
};
use crate::panel::ReflectReadOnly;

// ANCHOR: plugin
/// Teaches the inspector about the cell. Needs no window and no egui
/// context, so tests can use it too.
pub struct CellInspectorPlugin;

impl Plugin for CellInspectorPlugin {
    fn build(&self, app: &mut App) {
        // Widgets for numbers, strings, vectors, colors, entities, handles.
        app.add_plugins(DefaultInspectorConfigPlugin);

        // Widgets of our own (`widgets.rs`).
        app.register_type_data::<Celsius, InspectorEguiImpl>()
            .register_type_data::<MachineState, InspectorEguiImpl>();

        // Limits and units, per field. The number type must be the field's:
        // options are `dyn Any`, and `NumberOptions<f64>` on an `f32` field
        // is silently ignored.
        field_options::<Oven>(
            app,
            "setpoint",
            NumberOptions::<f32>::between(20.0, 250.0),
        );
        field_options::<Oven>(app, "bake_s", with_unit(1.0, 60.0, " s"));
        field_options::<OvenTemperature>(
            app,
            "chamber",
            NumberOptions::<f32>::between(20.0, 250.0),
        );
        field_options::<OvenTemperature>(app, "heater_kw", with_unit(0.0, 30.0, " kW"));
        field_options::<Press>(app, "force_kn", with_unit(50.0, 400.0, " kN"));
        field_options::<Press>(app, "cycle_s", with_unit(1.0, 20.0, " s"));
        field_options::<Conveyor>(app, "speed_m_s", with_unit(0.0, 1.0, " m/s"));

        // An entity reference: the referenced entity's name and components,
        // without the button that would despawn it.
        let mut input = EntityOptions::default();
        input.display = EntityDisplay::Components;
        input.despawnable = false;
        field_options::<Routing>(app, "input", input);

        // What the simulation writes: shown, never edited, in our panel.
        app.register_type_data::<OvenTemperature, ReflectReadOnly>()
            .register_type_data::<MachineStats, ReflectReadOnly>()
            .register_type_data::<WorkSlot, ReflectReadOnly>()
            .register_type_data::<Routing, ReflectReadOnly>()
            .register_type_data::<Placement, ReflectReadOnly>();
    }
}
// ANCHOR_END: plugin

fn with_unit(min: f32, max: f32, unit: &str) -> NumberOptions<f32> {
    let mut options = NumberOptions::between(min, max);
    options.suffix = unit.to_string();
    options
}

// ANCHOR: field_options
/// Registers inspector options for one field of `T`, found by name: what
/// `#[inspector(...)]` on the field does in a derive.
pub fn field_options<T: Reflect + TypePath>(
    app: &mut App,
    field: &str,
    options: impl TypeData,
) {
    let registry = app.world().resource::<AppTypeRegistry>().clone();
    let mut registry = registry.write();
    let registration = registry
        .get_mut(TypeId::of::<T>())
        .expect("reflected types are registered automatically");
    let TypeInfo::Struct(info) = registration.type_info() else {
        panic!("{} is not a struct", T::type_path());
    };
    let index = info
        .index_of(field)
        .unwrap_or_else(|| panic!("{} has no field {field}", T::type_path()));
    // Keep the options the type's other fields already have.
    let mut all = registration
        .data::<ReflectInspectorOptions>()
        .map(|data| data.0.clone())
        .unwrap_or_default();
    all.insert(Target::Field(index), options);
    registration.insert(ReflectInspectorOptions(all));
}
// ANCHOR_END: field_options

#[cfg(test)]
mod tests {
    use bevy_inspector_egui::inspector_options::std_options::NumberOptions;

    use super::*;
    use crate::cell::Heating;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(CellInspectorPlugin);
        app
    }

    /// The `NumberOptions<f32>` registered for a field of `T`.
    fn number_options<T: Reflect + TypePath>(
        app: &App,
        field: &str,
    ) -> Option<NumberOptions<f32>> {
        let registry = app.world().resource::<AppTypeRegistry>().read();
        let registration = registry.get(TypeId::of::<T>())?;
        let TypeInfo::Struct(info) = registration.type_info() else {
            return None;
        };
        let options = registration.data::<ReflectInspectorOptions>()?;
        let any = options.0.get(Target::Field(info.index_of(field)?))?;
        any.downcast_ref::<NumberOptions<f32>>().cloned()
    }

    #[test]
    fn options_for_one_field_keep_those_of_the_others() {
        let app = app();
        let setpoint = number_options::<Oven>(&app, "setpoint").unwrap();
        assert_eq!((setpoint.min, setpoint.max), (Some(20.0), Some(250.0)));
        let bake = number_options::<Oven>(&app, "bake_s").unwrap();
        assert_eq!((bake.min, bake.max), (Some(1.0), Some(60.0)));
        assert_eq!(bake.suffix, " s");
        assert!(number_options::<Oven>(&app, "heating").is_none());
    }

    #[test]
    fn what_the_simulation_writes_is_read_only() {
        let app = app();
        let registry = app.world().resource::<AppTypeRegistry>().read();
        let read_only = |id| registry.get_type_data::<ReflectReadOnly>(id).is_some();
        assert!(read_only(TypeId::of::<OvenTemperature>()));
        assert!(read_only(TypeId::of::<MachineStats>()));
        assert!(!read_only(TypeId::of::<Oven>()));
        assert!(!read_only(TypeId::of::<Press>()));
    }

    #[test]
    #[should_panic(expected = "has no field temperature")]
    fn a_misspelled_field_is_a_panic_at_startup() {
        let mut app = app();
        field_options::<Oven>(&mut app, "temperature", NumberOptions::<f32>::default());
    }

    #[test]
    #[should_panic(expected = "is not a struct")]
    fn only_struct_fields_take_options() {
        let mut app = app();
        field_options::<Heating>(
            &mut app,
            "c_per_min",
            NumberOptions::<f32>::default(),
        );
    }
}
