use std::vec::Vec;

use super::*;

/// A scripted cell: the quill takes 0.3 s per stroke, the arm 1 s per move,
/// the vacuum 60 ms to build once the cup sits on a part.
struct Bench {
    now_us: u64,
    part_at_pick: bool,
    place_occupied: bool,
    /// The quill's stroke, 0 (up) to 300 000 us (down).
    quill_us: u64,
    vacuum_since_us: Option<u64>,
    leaking: bool,
    arm_at: i32,
    arm_arrives_us: Option<(i32, u64)>,
    reset: bool,
}

impl Bench {
    fn new() -> Self {
        Self {
            now_us: 0,
            part_at_pick: true,
            place_occupied: false,
            quill_us: 0,
            vacuum_since_us: None,
            leaking: false,
            arm_at: position::HOME,
            arm_arrives_us: None,
            reset: false,
        }
    }

    fn inputs(&self) -> Inputs {
        let bits = [
            (self.part_at_pick, Inputs::PART_AT_PICK),
            (self.place_occupied, Inputs::PLACE_OCCUPIED),
            (self.quill_us == 0, Inputs::QUILL_UP),
            (self.quill_us == 300_000, Inputs::QUILL_DOWN),
            (self.vacuum(), Inputs::VACUUM),
            (self.reset, Inputs::RESET),
        ];
        Inputs(bits.iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum())
    }

    fn vacuum(&self) -> bool {
        !self.leaking
            && self
                .vacuum_since_us
                .is_some_and(|since| self.now_us - since >= 60_000)
    }

    /// The plant follows the outputs for `dt_us`.
    fn follow(&mut self, outputs: Outputs, dt_us: u64) {
        self.now_us += dt_us;
        self.quill_us = if outputs.quill {
            (self.quill_us + dt_us).min(300_000)
        } else {
            self.quill_us.saturating_sub(dt_us)
        };
        let on_part = self.quill_us == 300_000;
        match (outputs.vacuum, on_part, self.vacuum_since_us) {
            (true, true, None) => self.vacuum_since_us = Some(self.now_us),
            (false, _, _) => self.vacuum_since_us = None,
            _ => {}
        }
        if outputs.arm != self.arm_at && self.arm_arrives_us.is_none() {
            self.arm_arrives_us = Some((outputs.arm, self.now_us + 1_000_000));
            self.arm_at = position::MOVING;
        }
        if let Some((goal, at)) = self.arm_arrives_us
            && self.now_us >= at
        {
            self.arm_at = goal;
            self.arm_arrives_us = None;
        }
    }
}

/// Scans the sequence every 2 ms for `for_us`.
fn run(sequence: &mut Sequence, bench: &mut Bench, for_us: u64) {
    let end = bench.now_us + for_us;
    while bench.now_us < end {
        let outputs = sequence.scan(bench.now_us, bench.inputs(), bench.arm_at);
        bench.follow(outputs, 2_000);
    }
}

#[test]
fn the_cell_picks_and_places_parts() {
    let (mut sequence, mut bench) = (Sequence::default(), Bench::new());
    run(&mut sequence, &mut bench, 20_000_000);
    // A cycle: two arm moves of 1 s and four strokes of 0.3 s, and more.
    assert!(sequence.placed >= 5, "{} placed", sequence.placed);
    assert!(sequence.picked <= sequence.placed + 1);
    assert_ne!(sequence.step, Step::Fault);
}

#[test]
fn a_vacuum_that_never_comes_stops_the_cell_holding_its_place() {
    let (mut sequence, mut bench) = (Sequence::default(), Bench::new());
    bench.leaking = true;
    run(&mut sequence, &mut bench, 5_000_000);
    assert_eq!(sequence.step, Step::Fault);
    assert_eq!(sequence.cause, Some(Cause::TimedOut(Step::Grip)));
    // Stopped where it was: the quill down on the part, the valve open, and
    // the arm still at the pick spot.
    let outputs = sequence.outputs();
    assert!(outputs.quill && outputs.vacuum);
    assert_eq!(outputs.arm, position::PICK);
    // Repaired and reset: the quill comes up empty, the cycle goes on.
    bench.leaking = false;
    bench.reset = true;
    run(&mut sequence, &mut bench, 100_000);
    bench.reset = false;
    run(&mut sequence, &mut bench, 10_000_000);
    assert!(sequence.placed >= 1, "{:?}", sequence.step);
}

#[test]
fn waiting_for_the_place_spot_is_not_a_fault() {
    let (mut sequence, mut bench) = (Sequence::default(), Bench::new());
    bench.place_occupied = true;
    run(&mut sequence, &mut bench, 30_000_000);
    assert_eq!(sequence.step, Step::WaitPlace);
    assert_eq!(sequence.outputs().arm, position::PICK);
    bench.place_occupied = false;
    run(&mut sequence, &mut bench, 5_000_000);
    assert!(sequence.placed >= 1);
}

/// A board whose inputs are wired to pins.
struct Pins(LoopIo);

impl CellIo for Pins {
    fn now_us(&self) -> u64 {
        self.0.now_us
    }
    fn inputs(&mut self) -> Inputs {
        self.0.host.inputs
    }
    fn arm_at(&mut self) -> i32 {
        self.0.host.arm_at
    }
    fn drive(&mut self, outputs: Outputs) {
        self.0.outputs = outputs;
    }
}

fn writable(hello: &NodeMessage) -> Vec<bool> {
    match hello {
        NodeMessage::Hello(hello) => hello.points.iter().map(|p| p.writable).collect(),
        _ => panic!("not a Hello"),
    }
}

#[test]
fn the_hello_says_where_the_inputs_come_from() {
    let node = CellNode::new("cell-ctl");
    let in_loop = writable(&node.hello(&mut LoopIo::default()));
    assert_eq!(in_loop, [true, true, false, false, false, false]);
    let on_pins = writable(&node.hello(&mut Pins(LoopIo::default())));
    assert!(on_pins.iter().all(|w| !w));
}

#[test]
fn inputs_are_written_in_the_loop_and_refused_on_pins() {
    let mut node = CellNode::new("cell-ctl");
    let mut sent = Vec::new();
    let write = HostMessage::Write {
        seq: 1,
        point: INPUTS,
        value: Value::Int(i32::from(Inputs::QUILL_UP)),
    };
    let mut io = LoopIo::default();
    node.receive(write, &mut io, &mut |m| sent.push(m));
    assert_eq!(io.host.inputs, Inputs(Inputs::QUILL_UP));
    let mut pins = Pins(LoopIo::default());
    node.receive(write, &mut pins, &mut |m| sent.push(m));
    let output = HostMessage::Write {
        seq: 2,
        point: QUILL,
        value: Value::Bool(true),
    };
    node.receive(output, &mut io, &mut |m| sent.push(m));
    let refusals: Vec<_> = sent
        .iter()
        .map(|m| match m {
            NodeMessage::Ack { refused, .. } => *refused,
            _ => panic!("an Ack"),
        })
        .collect();
    assert_eq!(
        refusals,
        [None, Some(Refusal::NotWritable), Some(Refusal::NotWritable)]
    );
}

#[test]
fn inputs_that_stop_coming_stop_the_cell() {
    let mut node = CellNode::new("cell-ctl");
    let mut io = LoopIo::default();
    let mut sent = Vec::new();
    let bits = Inputs::QUILL_UP | Inputs::PART_AT_PICK;
    let write = |seq| HostMessage::Write {
        seq,
        point: INPUTS,
        value: Value::Int(i32::from(bits)),
    };
    // Written every 100 ms for a second: the sequence runs.
    for seq in 0..10 {
        node.receive(write(seq), &mut io, &mut |m| sent.push(m));
        for _ in 0..50 {
            io.now_us += 2_000;
            node.scan(&mut io, &mut |m| sent.push(m));
        }
    }
    assert_eq!(node.sequence().step, Step::WaitPart);
    // Then nothing: after half a second, the cell stops.
    for _ in 0..300 {
        io.now_us += 2_000;
        node.scan(&mut io, &mut |m| sent.push(m));
    }
    assert_eq!(node.sequence().cause, Some(Cause::InputsLost));
    // The step is reported, as a number, whenever it changes.
    let fault = Value::Int(Step::Fault as i32);
    assert!(sent.iter().any(
        |m| matches!(m, NodeMessage::Reading(r) if r.point == STEP && r.value == fault)
    ));
}
