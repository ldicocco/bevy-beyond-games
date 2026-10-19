//! # twin2-cell-logic: the robot cell's controller, on an ESP32
//!
//! The pick-and-place sequence of the twin's robot cell (Volume 2, Chapter
//! 9), as the firmware of an ESP32 that controls the real cell runs it
//! (Chapter 19). The controller reads the cell's switches and the robot
//! controller's feedback, and drives two valves and the arm, through one
//! trait, [`CellIo`]. Its inputs come from one of two places, chosen when
//! the firmware is built, never both:
//!
//! - **pins**: the cell's switches are wired to the board, and the
//!   controller runs on its own; the application only watches.
//! - **the loop**: the application writes the inputs ([`HostInputs`]),
//!   from the twin's simulated cell, and takes the outputs the controller
//!   reports: hardware in the loop.
//!
//! The node declares which in its `Hello`: in the loop, its two input points
//! are writable. A twin refuses a node whose inputs come from pins, and the
//! node refuses writes to inputs it reads from pins.

#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

use twin2_messages::heapless;
use twin2_messages::{
    Hello, HostMessage, NodeMessage, NodeName, PROTOCOL, Point, PointInfo, PointName,
    Quality, Reading, Refusal, Value,
};

// ANCHOR: points
/// The node's points, in the order its `Hello` declares them: two inputs,
/// three outputs, and the sequence's step for whoever watches.
pub const INPUTS: Point = Point(0);
pub const ARM_AT: Point = Point(1);
pub const ARM: Point = Point(2);
pub const QUILL: Point = Point(3);
pub const VACUUM: Point = Point(4);
pub const STEP: Point = Point(5);

pub const POINTS: [&str; 6] = ["inputs", "arm_at", "arm", "quill", "vacuum", "step"];

/// The cell's switches and buttons as one word, a bit each, the way a
/// digital input module reports them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inputs(pub u8);

impl Inputs {
    pub const PART_AT_PICK: u8 = 1 << 0;
    pub const PLACE_OCCUPIED: u8 = 1 << 1;
    pub const QUILL_UP: u8 = 1 << 2;
    pub const QUILL_DOWN: u8 = 1 << 3;
    pub const VACUUM: u8 = 1 << 4;
    pub const RESET: u8 = 1 << 5;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

/// What the controller drives: the taught position the arm goes to, the
/// quill's valve (down while on) and the vacuum valve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outputs {
    pub arm: i32,
    pub quill: bool,
    pub vacuum: bool,
}

/// The robot controller's taught positions, and its feedback while the arm
/// moves.
pub mod position {
    pub const HOME: i32 = 0;
    pub const PICK: i32 = 1;
    pub const PLACE: i32 = 2;
    pub const MOVING: i32 = -1;
}
// ANCHOR_END: points

// ANCHOR: cell_io
/// Everything the controller needs from the hardware. The firmware reads
/// its pins or takes the inputs from the application; the simulated node
/// and the tests use [`LoopIo`].
pub trait CellIo {
    /// The node's clock: microseconds since boot.
    fn now_us(&self) -> u64;
    /// The switches and buttons, now.
    fn inputs(&mut self) -> Inputs;
    /// The robot controller's feedback: a position, or `MOVING`.
    fn arm_at(&mut self) -> i32;
    /// Drives the valves, and sends the arm to a position.
    fn drive(&mut self, outputs: Outputs);
    /// In the loop, the inputs the application writes; `None` when they
    /// come from pins.
    fn host_inputs(&mut self) -> Option<&mut HostInputs> {
        None
    }
}

/// The inputs as the application last wrote them, and when.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostInputs {
    pub inputs: Inputs,
    pub arm_at: i32,
    /// When the application last wrote anything, on the node's clock.
    pub written_us: Option<u64>,
}
// ANCHOR_END: cell_io

// ANCHOR: steps
/// The steps of the sequence: the same as the twin's own (Chapter 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Step {
    WaitPart,
    Down,
    Grip,
    Up,
    WaitPlace,
    ToPlace,
    PlaceDown,
    Release,
    Leave,
    Fault,
}

impl Step {
    /// How long a step may wait for its confirmation. Waiting for material
    /// is not a fault.
    pub fn timeout_us(self) -> Option<u64> {
        match self {
            Step::WaitPart | Step::WaitPlace | Step::Fault => None,
            Step::Grip | Step::Release => Some(500_000),
            Step::Down | Step::Up | Step::PlaceDown | Step::Leave => Some(1_500_000),
            Step::ToPlace => Some(3_000_000),
        }
    }
}

/// Why the sequence stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// This step's confirmation did not come in time.
    TimedOut(Step),
    /// In the loop: the application stopped writing the inputs, so they
    /// say nothing any more.
    InputsLost,
}

/// In the loop, inputs older than this are not trusted: the application
/// refreshes them several times a second.
pub const INPUTS_TIMEOUT_US: u64 = 500_000;
// ANCHOR_END: steps

/// The sequence: where it is, since when, and what it counted.
#[derive(Clone, Debug)]
pub struct Sequence {
    pub step: Step,
    since_us: u64,
    pub cause: Option<Cause>,
    outputs: Outputs,
    reset_was: bool,
    pub picked: u32,
    pub placed: u32,
}

impl Default for Sequence {
    fn default() -> Self {
        Self {
            step: Step::WaitPart,
            since_us: 0,
            cause: None,
            outputs: Outputs {
                arm: position::HOME,
                quill: false,
                vacuum: false,
            },
            reset_was: false,
            picked: 0,
            placed: 0,
        }
    }
}

impl Sequence {
    pub fn outputs(&self) -> Outputs {
        self.outputs
    }

    // ANCHOR: scan
    /// One scan: from the inputs and the arm's feedback to the outputs. Each
    /// step gives its command once and waits for the switch that confirms
    /// it; a confirmation that does not come in time stops the cell.
    pub fn scan(&mut self, now_us: u64, inputs: Inputs, arm_at: i32) -> Outputs {
        let on = |bit| inputs.has(bit);
        let reset = on(Inputs::RESET) && !self.reset_was;
        self.reset_was = on(Inputs::RESET);
        let out = &mut self.outputs;
        let next = match self.step {
            Step::WaitPart => {
                out.arm = position::PICK;
                (arm_at == position::PICK
                    && on(Inputs::PART_AT_PICK)
                    && on(Inputs::QUILL_UP))
                .then(|| {
                    out.quill = true;
                    Step::Down
                })
            }
            Step::Down => on(Inputs::QUILL_DOWN).then(|| {
                out.vacuum = true;
                Step::Grip
            }),
            Step::Grip => on(Inputs::VACUUM).then(|| {
                out.quill = false;
                self.picked += 1;
                Step::Up
            }),
            Step::Up => on(Inputs::QUILL_UP).then_some(Step::WaitPlace),
            Step::WaitPlace => (!on(Inputs::PLACE_OCCUPIED)).then(|| {
                out.arm = position::PLACE;
                Step::ToPlace
            }),
            Step::ToPlace => (arm_at == position::PLACE).then(|| {
                out.quill = true;
                Step::PlaceDown
            }),
            Step::PlaceDown => on(Inputs::QUILL_DOWN).then(|| {
                out.vacuum = false;
                Step::Release
            }),
            Step::Release => (!on(Inputs::VACUUM)).then(|| {
                out.quill = false;
                self.placed += 1;
                Step::Leave
            }),
            Step::Leave => on(Inputs::QUILL_UP).then_some(Step::WaitPart),
            // The operator cleared the cause: the quill comes up with
            // whatever the cup holds.
            Step::Fault => reset.then(|| {
                out.quill = false;
                let holding = matches!(
                    self.cause,
                    Some(Cause::TimedOut(
                        Step::Up | Step::WaitPlace | Step::ToPlace | Step::PlaceDown
                    ))
                );
                if !holding {
                    out.vacuum = false;
                }
                self.cause = None;
                if holding { Step::Up } else { Step::Leave }
            }),
        };
        match next {
            Some(step) => self.enter(step, now_us),
            None => {
                let waited = now_us.saturating_sub(self.since_us);
                if self.step.timeout_us().is_some_and(|limit| waited > limit) {
                    self.stop(Cause::TimedOut(self.step), now_us);
                }
            }
        }
        self.outputs
    }
    // ANCHOR_END: scan

    /// Stops the sequence where it is: the outputs stay as they are.
    pub fn stop(&mut self, cause: Cause, now_us: u64) {
        if self.step != Step::Fault {
            self.cause = Some(cause);
            self.enter(Step::Fault, now_us);
        }
    }

    fn enter(&mut self, step: Step, now_us: u64) {
        self.step = step;
        self.since_us = now_us;
    }
}

// ANCHOR: loop_io
/// The I/O of a controller in the loop: inputs from the application,
/// outputs that go nowhere but into the node's reports. The simulated node
/// and the tests use it; the firmware's `loop` feature has its own, the same
/// but for the clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct LoopIo {
    pub now_us: u64,
    pub host: HostInputs,
    pub outputs: Outputs,
}

impl CellIo for LoopIo {
    fn now_us(&self) -> u64 {
        self.now_us
    }
    fn inputs(&mut self) -> Inputs {
        self.host.inputs
    }
    fn arm_at(&mut self) -> i32 {
        self.host.arm_at
    }
    fn drive(&mut self, outputs: Outputs) {
        self.outputs = outputs;
    }
    fn host_inputs(&mut self) -> Option<&mut HostInputs> {
        Some(&mut self.host)
    }
}
// ANCHOR_END: loop_io

/// What the node last reported of each point, so that it reports changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reported {
    inputs: Inputs,
    arm_at: i32,
    outputs: Outputs,
    step: Step,
}

/// The cell node: the sequence, and the messages it exchanges with the
/// application.
pub struct CellNode {
    name: NodeName,
    sequence: Sequence,
    reported: Option<Reported>,
    next_refresh_us: u64,
    last_at_us: u64,
    said_hello: bool,
}

/// Every point is reported at least this often: the outputs are the
/// controller's word, and the application's watchdog counts on hearing it.
pub const REFRESH_US: u64 = 200_000;

impl CellNode {
    /// A node named `name` (at most 16 bytes; longer names are cut).
    pub fn new(name: &str) -> Self {
        let mut node_name = NodeName::new();
        for c in name.chars() {
            if node_name.push(c).is_err() {
                break;
            }
        }
        Self {
            name: node_name,
            sequence: Sequence::default(),
            reported: None,
            next_refresh_us: 0,
            last_at_us: 0,
            said_hello: false,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn sequence(&self) -> &Sequence {
        &self.sequence
    }

    // ANCHOR: hello
    /// The node's introduction. Its inputs are writable exactly when they
    /// come from the application: that is how the application tells a node
    /// in the loop from one wired to a real cell.
    pub fn hello(&self, io: &mut impl CellIo) -> NodeMessage {
        let in_loop = io.host_inputs().is_some();
        let mut points = heapless::Vec::new();
        for (index, name) in POINTS.iter().enumerate() {
            let name = PointName::try_from(*name).expect("point names are short");
            let input =
                index == usize::from(INPUTS.0) || index == usize::from(ARM_AT.0);
            let writable = input && in_loop;
            let _ = points.push(PointInfo { name, writable });
        }
        NodeMessage::Hello(Hello {
            protocol: PROTOCOL,
            node: self.name.clone(),
            uptime_us: io.now_us(),
            points,
        })
    }
    // ANCHOR_END: hello

    // ANCHOR: node_scan
    /// One scan of the node: the sequence on the current inputs, the
    /// outputs driven, and what changed reported. In the loop, the sequence
    /// waits for the application's first inputs, and inputs that stop
    /// coming stop the cell.
    pub fn scan(&mut self, io: &mut impl CellIo, out: &mut impl FnMut(NodeMessage)) {
        let now = io.now_us();
        if !self.said_hello {
            self.said_hello = true;
            out(self.hello(io));
        }
        let written = io.host_inputs().map(|host| host.written_us);
        let (inputs, arm_at) = (io.inputs(), io.arm_at());
        let outputs = match written {
            // In the loop, before the first inputs: nothing to act on yet.
            Some(None) => self.sequence.outputs(),
            Some(Some(at)) if now.saturating_sub(at) > INPUTS_TIMEOUT_US => {
                self.sequence.stop(Cause::InputsLost, now);
                self.sequence.outputs()
            }
            _ => self.sequence.scan(now, inputs, arm_at),
        };
        io.drive(outputs);
        let current = Reported {
            inputs,
            arm_at,
            outputs,
            step: self.sequence.step,
        };
        let refresh = now >= self.next_refresh_us;
        if refresh {
            self.next_refresh_us = now + REFRESH_US;
        }
        self.report(current, refresh, now, out);
    }
    // ANCHOR_END: node_scan

    // ANCHOR: receive
    /// A message from the application. In the loop, a write to an input is
    /// the plant's new state; with pins, the inputs are the pins', and a
    /// write is refused. The outputs are the controller's alone.
    pub fn receive(
        &mut self,
        message: HostMessage,
        io: &mut impl CellIo,
        out: &mut impl FnMut(NodeMessage),
    ) {
        let now = io.now_us();
        match message {
            HostMessage::Describe => {
                out(self.hello(io));
                self.reported = None;
            }
            HostMessage::Heartbeat { .. } => {}
            HostMessage::Write { seq, point, value } => {
                let refused = match (io.host_inputs(), point, value) {
                    (Some(host), INPUTS, Value::Int(bits)) => {
                        host.inputs = Inputs(bits as u8);
                        host.written_us = Some(now);
                        None
                    }
                    (Some(host), ARM_AT, Value::Int(at)) => {
                        host.arm_at = at;
                        host.written_us = Some(now);
                        None
                    }
                    (Some(_), INPUTS | ARM_AT, Value::Bool(_)) => {
                        Some(Refusal::WrongType)
                    }
                    (_, p, _) if usize::from(p.0) >= POINTS.len() => {
                        Some(Refusal::UnknownPoint)
                    }
                    _ => Some(Refusal::NotWritable),
                };
                out(NodeMessage::Ack { seq, refused });
            }
        }
    }
    // ANCHOR_END: receive

    /// Reports the points that changed, or all of them on a refresh, never
    /// stamped earlier than a reading already sent.
    fn report(
        &mut self,
        now: Reported,
        all: bool,
        at_us: u64,
        out: &mut impl FnMut(NodeMessage),
    ) {
        let before = self.reported.filter(|_| !all);
        let changed = |point: Point| match before {
            None => true,
            Some(before) => match point {
                INPUTS => before.inputs != now.inputs,
                ARM_AT => before.arm_at != now.arm_at,
                ARM => before.outputs.arm != now.outputs.arm,
                QUILL => before.outputs.quill != now.outputs.quill,
                VACUUM => before.outputs.vacuum != now.outputs.vacuum,
                _ => before.step != now.step,
            },
        };
        let at_us = at_us.max(self.last_at_us);
        self.last_at_us = at_us;
        for index in 0..POINTS.len() {
            let point = Point(index as u8);
            if !changed(point) {
                continue;
            }
            let value = match point {
                INPUTS => Value::Int(i32::from(now.inputs.0)),
                ARM_AT => Value::Int(now.arm_at),
                ARM => Value::Int(now.outputs.arm),
                QUILL => Value::Bool(now.outputs.quill),
                VACUUM => Value::Bool(now.outputs.vacuum),
                _ => Value::Int(now.step as i32),
            };
            out(NodeMessage::Reading(Reading {
                point,
                value,
                at_us,
                quality: Quality::Good,
            }));
        }
        self.reported = Some(now);
    }
}

#[cfg(test)]
mod tests;
