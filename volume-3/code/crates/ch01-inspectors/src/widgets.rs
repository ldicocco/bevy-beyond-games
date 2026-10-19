//! Widgets of our own for two of the cell's types: a temperature with its
//! unit and limit band, and a machine state as a colored badge.
//!
//! A widget is an `InspectorPrimitive`: one function that may edit, one
//! that only shows. `CellInspectorPlugin` stores them in the type registry
//! as `InspectorEguiImpl` type data, where the inspector looks first.

use std::any::Any;
use std::ops::RangeInclusive;

use bevy::prelude::*;
use bevy_egui::egui;
use bevy_inspector_egui::inspector_egui_impls::InspectorPrimitive;
use bevy_inspector_egui::inspector_options::std_options::NumberOptions;
use bevy_inspector_egui::reflect_inspector::InspectorUi;

use crate::cell::{Celsius, MachineState};
use crate::view::state_color;

// ANCHOR: celsius_widget
impl InspectorPrimitive for Celsius {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        options: &dyn Any,
        _id: egui::Id,
        _env: InspectorUi<'_, '_>,
    ) -> bool {
        let range = range_of(options);
        let before = self.0;
        ui.horizontal(|ui| {
            let mut drag = egui::DragValue::new(&mut self.0)
                .suffix(" °C")
                .speed(0.5)
                // Apply a typed value when the user presses Enter, not after
                // every keystroke: "2" on the way to "200" is a setpoint too.
                .update_while_editing(false);
            if let Some(range) = range.clone() {
                // The user cannot drag or type past the limits, but a value
                // the model holds outside them is shown, not overwritten.
                drag = drag.range(range).clamp_existing_to_range(false);
            }
            ui.add(drag);
            limit_band(ui, self.0, range);
        });
        // A change is a new value. egui's `changed()` is also true for
        // every keystroke in the text field, before the value changes.
        self.0 != before
    }

    fn ui_readonly(
        &self,
        ui: &mut egui::Ui,
        options: &dyn Any,
        _id: egui::Id,
        _env: InspectorUi<'_, '_>,
    ) {
        ui.horizontal(|ui| {
            ui.monospace(format!("{:.1} °C", self.0));
            limit_band(ui, self.0, range_of(options));
        });
    }
}
// ANCHOR_END: celsius_widget

/// The range of a field's `NumberOptions<f32>`, if it has both limits.
fn range_of(options: &dyn Any) -> Option<RangeInclusive<f32>> {
    let options = options.downcast_ref::<NumberOptions<f32>>()?;
    Some(options.min?..=options.max?)
}

/// A small gauge: how far `value` is into `range`, red outside it.
fn limit_band(ui: &mut egui::Ui, value: f32, range: Option<RangeInclusive<f32>>) {
    let Some(range) = range else { return };
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(64.0, 10.0), egui::Sense::hover());
    let share = (value - range.start()) / (range.end() - range.start());
    let color = if (0.0..=1.0).contains(&share) {
        egui::Color32::from_rgb(80, 170, 100)
    } else {
        egui::Color32::from_rgb(210, 60, 50)
    };
    let filled = egui::Rect::from_min_max(
        rect.min,
        egui::pos2(
            rect.left() + rect.width() * share.clamp(0.0, 1.0),
            rect.bottom(),
        ),
    );
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    painter.rect_filled(filled, 2.0, color);
}

// ANCHOR: state_badge
impl InspectorPrimitive for MachineState {
    /// The simulation decides a machine's state, so even an inspector that
    /// may edit shows it as a badge, without a widget that could change it.
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        options: &dyn Any,
        id: egui::Id,
        env: InspectorUi<'_, '_>,
    ) -> bool {
        self.ui_readonly(ui, options, id, env);
        false
    }

    fn ui_readonly(
        &self,
        ui: &mut egui::Ui,
        _options: &dyn Any,
        _id: egui::Id,
        _env: InspectorUi<'_, '_>,
    ) {
        let [r, g, b, _] = state_color(*self).to_srgba().to_u8_array();
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(r, g, b))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("{self:?}"))
                        .color(egui::Color32::BLACK),
                );
            });
    }
}
// ANCHOR_END: state_badge
