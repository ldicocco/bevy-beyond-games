//! Where the controller's inputs come from, chosen when the firmware is
//! built: the cell's pins (`pins`) or the twin (`loop`).

use embassy_time::Instant;
use twin2_cell_logic::{CellIo, Inputs, Outputs};

#[cfg(feature = "pins")]
use esp_hal::gpio::{Input, Level, Output};
#[cfg(feature = "loop")]
use twin2_cell_logic::HostInputs;
#[cfg(feature = "pins")]
use twin2_cell_logic::position;

// ANCHOR: pin_io
/// The cell, wired to an ESP32-C6. Six switches and buttons switch to
/// ground, with the internal pull-ups; the robot controller says when its
/// arm stands at a taught position, and which, on three more inputs. Four
/// outputs, through valve drivers and the robot controller's inputs: the two
/// valves, and the two bits that select the arm's next position.
#[cfg(feature = "pins")]
pub struct PinIo {
    /// In the order of `Inputs`' bits: part at pick, place occupied, quill
    /// up, quill down, vacuum, reset button.
    pub switches: [Input<'static>; 6],
    pub in_position: Input<'static>,
    pub position_bits: [Input<'static>; 2],
    pub quill: Output<'static>,
    pub vacuum: Output<'static>,
    pub select_bits: [Output<'static>; 2],
}

#[cfg(feature = "pins")]
impl CellIo for PinIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn inputs(&mut self) -> Inputs {
        let bits = (0..).zip(&self.switches);
        Inputs(
            bits.filter(|(_, pin)| pin.is_low())
                .map(|(i, _)| 1 << i)
                .sum(),
        )
    }

    fn arm_at(&mut self) -> i32 {
        if self.in_position.is_high() {
            return position::MOVING;
        }
        let [low, high] = &self.position_bits;
        i32::from(low.is_low()) | i32::from(high.is_low()) << 1
    }

    fn drive(&mut self, outputs: Outputs) {
        let level = |on: bool| if on { Level::High } else { Level::Low };
        self.quill.set_level(level(outputs.quill));
        self.vacuum.set_level(level(outputs.vacuum));
        let [low, high] = &mut self.select_bits;
        low.set_level(level(outputs.arm & 1 != 0));
        high.set_level(level(outputs.arm & 2 != 0));
    }
}
// ANCHOR_END: pin_io

// ANCHOR: loop_io
/// In the loop: the inputs are what the twin last wrote, and the outputs go
/// nowhere but into the node's reports. No pin is touched, so a board in
/// the loop cannot move a real cell, whatever is wired to it.
#[cfg(feature = "loop")]
#[derive(Default)]
pub struct TwinIo {
    host: HostInputs,
}

#[cfg(feature = "loop")]
impl CellIo for TwinIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn inputs(&mut self) -> Inputs {
        self.host.inputs
    }

    fn arm_at(&mut self) -> i32 {
        self.host.arm_at
    }

    fn drive(&mut self, _outputs: Outputs) {}

    fn host_inputs(&mut self) -> Option<&mut HostInputs> {
        Some(&mut self.host)
    }
}
// ANCHOR_END: loop_io
