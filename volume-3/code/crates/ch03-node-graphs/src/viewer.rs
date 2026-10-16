//! The editor's side: how `egui-snarl` shows and edits a `SignalNode`.

use bevy_egui::egui::{self, Color32, Ui};
use egui_snarl::ui::{PinInfo, PinPlacement, SnarlPin, SnarlStyle, SnarlViewer};
use egui_snarl::{InPin, NodeId, OutPin, Snarl};

use crate::compile::CompileError;
use crate::nodes::{PinType, SignalNode};
use crate::runtime::{RunningGraph, Value};

pub const SCALAR_COLOR: Color32 = Color32::from_rgb(90, 160, 230);
pub const FLAG_COLOR: Color32 = Color32::from_rgb(235, 170, 60);
pub const ERROR_COLOR: Color32 = Color32::from_rgb(235, 85, 85);

// ANCHOR: viewer
/// The viewer the widget calls back while it draws the graph. It lives for
/// one frame: the egui system builds it from data it borrowed from the world.
pub struct SignalViewer<'a> {
    /// The graph that runs, for the live values on the output pins.
    pub running: &'a RunningGraph,
    /// The problems of the last failed apply, to mark the nodes concerned.
    pub errors: &'a [CompileError],
}
// ANCHOR_END: viewer

// ANCHOR: pin_info
/// Scalars are blue circles, flags orange squares, and their wires take the
/// pin's color, so that a flag never looks like a measurement.
fn pin_info(ty: PinType) -> PinInfo {
    match ty {
        PinType::Scalar => PinInfo::circle().with_fill(SCALAR_COLOR),
        PinType::Flag => PinInfo::square().with_fill(FLAG_COLOR),
    }
}
// ANCHOR_END: pin_info

/// A labeled number field in a node's body.
fn param<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, value: &mut N, speed: f64) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).speed(speed));
    });
}

impl SignalViewer<'_> {
    fn has_errors(&self, node: NodeId) -> bool {
        self.errors.iter().any(|e| e.node == node)
    }
}

impl SnarlViewer<SignalNode> for SignalViewer<'_> {
    // ANCHOR: required
    fn title(&mut self, node: &SignalNode) -> String {
        node.kind_name().to_owned()
    }

    fn inputs(&mut self, node: &SignalNode) -> usize {
        node.inputs().len()
    }

    fn outputs(&mut self, node: &SignalNode) -> usize {
        node.outputs().len()
    }

    fn show_input(
        &mut self,
        pin: &InPin,
        _ui: &mut Ui,
        snarl: &mut Snarl<SignalNode>,
    ) -> impl SnarlPin + 'static {
        // Nothing next to an input: its color and shape say what it takes.
        pin_info(snarl[pin.id.node].inputs()[pin.id.input])
    }

    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut Ui,
        snarl: &mut Snarl<SignalNode>,
    ) -> impl SnarlPin + 'static {
        let node = &snarl[pin.id.node];
        let ty = node.outputs()[pin.id.output];
        let text = match self.running.output_value(pin.id, node) {
            Some(Value::Scalar(x)) => format!("{x:6.2}"),
            Some(Value::Flag(true)) => "ON".to_owned(),
            Some(Value::Flag(false)) => "off".to_owned(),
            None => "-".to_owned(),
        };
        ui.label(egui::RichText::new(text).monospace());
        pin_info(ty)
    }
    // ANCHOR_END: required

    // ANCHOR: connect
    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<SignalNode>) {
        let from_type = snarl[from.id.node].outputs()[from.id.output];
        let to_type = snarl[to.id.node].inputs()[to.id.input];
        if from_type != to_type {
            return; // refused: the wire the user dragged disappears
        }
        // An input takes one wire: a new wire replaces the old one.
        for &remote in &to.remotes {
            snarl.disconnect(remote, to.id);
        }
        snarl.connect(from.id, to.id);
    }
    // ANCHOR_END: connect

    // ANCHOR: body
    fn has_body(&mut self, _node: &SignalNode) -> bool {
        true
    }

    fn show_body(
        &mut self,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<SignalNode>,
    ) {
        ui.vertical(|ui| {
            match &mut snarl[node] {
                SignalNode::Sensor {
                    tag,
                    base,
                    swing,
                    noise,
                    ..
                } => {
                    ui.add_sized([80.0, 18.0], egui::TextEdit::singleline(tag));
                    param(ui, "base", base, 0.1);
                    param(ui, "swing", swing, 0.1);
                    param(ui, "noise", noise, 0.01);
                }
                SignalNode::MovingAverage { window } => {
                    param(ui, "window", window, 1.0)
                }
                SignalNode::Scale { gain, offset } => {
                    param(ui, "gain", gain, 0.001);
                    param(ui, "offset", offset, 0.01);
                }
                SignalNode::Limit { high, hysteresis } => {
                    param(ui, "high", high, 0.1);
                    param(ui, "hyst.", hysteresis, 0.01);
                }
                SignalNode::Plot { label } | SignalNode::Alarm { label } => {
                    ui.add_sized([130.0, 18.0], egui::TextEdit::singleline(label));
                }
            }
            for error in self.errors.iter().filter(|e| e.node == node) {
                let text = egui::RichText::new(&error.message).color(ERROR_COLOR);
                ui.add(egui::Label::new(text).extend());
            }
        });
    }
    // ANCHOR_END: body

    fn node_frame(
        &mut self,
        default: egui::Frame,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        _snarl: &Snarl<SignalNode>,
    ) -> egui::Frame {
        if self.has_errors(node) {
            default.stroke(egui::Stroke::new(2.0, ERROR_COLOR))
        } else {
            default
        }
    }

    // ANCHOR: menus
    fn has_graph_menu(
        &mut self,
        _pos: egui::Pos2,
        _snarl: &mut Snarl<SignalNode>,
    ) -> bool {
        true
    }

    fn show_graph_menu(
        &mut self,
        pos: egui::Pos2,
        ui: &mut Ui,
        snarl: &mut Snarl<SignalNode>,
    ) {
        ui.label("Add node");
        for node in SignalNode::palette() {
            if ui.button(node.kind_name()).clicked() {
                snarl.insert_node(pos, node);
                ui.close();
            }
        }
    }

    fn has_node_menu(&mut self, _node: &SignalNode) -> bool {
        true
    }

    fn show_node_menu(
        &mut self,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<SignalNode>,
    ) {
        if ui.button("Remove").clicked() {
            snarl.remove_node(node);
            ui.close();
        }
    }
    // ANCHOR_END: menus
}

// ANCHOR: style
/// The editor's look: pins on the edges of the nodes, nodes that collapse
/// to their header, and no zooming in beyond the natural size.
pub fn style() -> SnarlStyle {
    SnarlStyle {
        pin_placement: Some(PinPlacement::Edge),
        collapsible: Some(true),
        max_scale: Some(1.0),
        ..SnarlStyle::new()
    }
}
// ANCHOR_END: style
