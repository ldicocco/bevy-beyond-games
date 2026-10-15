//! The node's rules, tested on the computer with a scripted bench.

use std::vec::Vec;

use super::*;

/// A bench under the test's control.
struct Bench {
    now_us: u64,
    barrier: bool,
    climate: Option<Result<Climate, SensorFault>>,
    relay: bool,
}

impl NodeIo for Bench {
    fn now_us(&self) -> u64 {
        self.now_us
    }
    fn barrier(&mut self) -> bool {
        self.barrier
    }
    fn climate(&mut self) -> Option<Result<Climate, SensorFault>> {
        self.climate.take()
    }
    fn set_relay(&mut self, on: bool) {
        self.relay = on;
    }
}

const WARM: Climate = Climate {
    milli_celsius: 25_000,
    milli_percent: 40_000,
};

struct Test {
    node: Node,
    bench: Bench,
    sent: Vec<NodeMessage>,
}

impl Test {
    fn new() -> Self {
        let bench = Bench {
            now_us: 0,
            barrier: false,
            climate: None,
            relay: false,
        };
        Test {
            node: Node::new("bench-1", LIMITS),
            bench,
            sent: Vec::new(),
        }
    }

    /// Scans every 2 ms until `until_us`, with a measurement every second.
    fn run_until(&mut self, until_us: u64) {
        while self.bench.now_us < until_us {
            self.bench.now_us += 2_000;
            if self.bench.now_us.is_multiple_of(1_000_000) {
                self.bench.climate = Some(Ok(WARM));
            }
            let sent = &mut self.sent;
            self.node.scan(&mut self.bench, &mut |m| sent.push(m));
        }
    }

    fn send(&mut self, message: HostMessage) {
        let sent = &mut self.sent;
        self.node
            .receive(message, &mut self.bench, &mut |m| sent.push(m));
    }

    fn acks(&self) -> Vec<(u64, Option<Refusal>)> {
        let acks = self.sent.iter().filter_map(|m| match m {
            NodeMessage::Ack { seq, refused } => Some((*seq, *refused)),
            _ => None,
        });
        acks.collect()
    }

    fn readings(&self, point: Point) -> Vec<Reading> {
        let readings = self.sent.iter().filter_map(|m| match m {
            NodeMessage::Reading(r) if r.point == point => Some(*r),
            _ => None,
        });
        readings.collect()
    }
}

fn relay_on(seq: u64) -> HostMessage {
    HostMessage::Write {
        seq,
        point: RELAY,
        value: Value::Bool(true),
    }
}

#[test]
fn a_bouncing_barrier_counts_one_part_dated_to_when_it_settled() {
    let mut test = Test::new();
    test.run_until(100_000);
    // The beam is interrupted at 100 ms, but the contact bounces for 4 ms.
    for (level, at_us) in [(true, 100_000), (false, 102_000), (true, 104_000)] {
        test.bench.barrier = level;
        test.bench.now_us = at_us - 2_000;
        test.run_until(at_us);
    }
    test.run_until(200_000);
    let parts = test.readings(PARTS);
    let counted: Vec<_> = parts.iter().filter(|r| r.value == Value::Int(1)).collect();
    assert_eq!(counted.len(), 1, "one part");
    assert_eq!(counted[0].at_us, 104_000, "when the level settled");
    assert!(!parts.iter().any(|r| r.value == Value::Int(2)));
}

#[test]
fn the_relay_needs_a_living_application_and_a_good_sensor() {
    let mut test = Test::new();
    test.run_until(500_000);
    // No measurement yet: the sensor interlock refuses.
    test.send(relay_on(1));
    test.run_until(1_100_000);
    test.send(relay_on(2));
    assert_eq!(
        test.acks(),
        [(1, Some(Refusal::Interlocked)), (2, None)],
        "refused without a measurement, accepted after one"
    );
    assert!(test.bench.relay);
    // The application falls silent: after 1 s without a message, it drops.
    test.run_until(2_200_000);
    assert!(!test.bench.relay);
    assert_eq!(test.node.interlock(), Interlock::Heartbeat);
    // A heartbeat clears the interlock, but the relay stays off until asked.
    test.send(HostMessage::Heartbeat { seq: 3 });
    test.run_until(2_300_000);
    assert_eq!(test.node.interlock(), Interlock::None);
    assert!(!test.bench.relay, "the defined state holds");
}

#[test]
fn over_temperature_drops_the_relay_and_refuses_it_until_cool() {
    let mut test = Test::new();
    test.run_until(1_000_000);
    test.send(relay_on(1));
    assert!(test.bench.relay);
    let hot = Climate {
        milli_celsius: 61_000,
        ..WARM
    };
    test.bench.climate = Some(Ok(hot));
    test.run_until(1_010_000);
    assert!(!test.bench.relay);
    assert_eq!(test.node.interlock(), Interlock::OverTemperature);
    // 57 degrees is below the limit but not below the hysteresis.
    let cooling = Climate {
        milli_celsius: 57_000,
        ..WARM
    };
    test.bench.climate = Some(Ok(cooling));
    test.run_until(1_020_000);
    test.send(relay_on(2));
    assert_eq!(test.acks()[1], (2, Some(Refusal::Interlocked)));
}

#[test]
fn writes_are_checked_before_they_touch_a_pin() {
    let mut test = Test::new();
    test.run_until(1_000_000);
    test.send(HostMessage::Write {
        seq: 1,
        point: TEMPERATURE,
        value: Value::Int(0),
    });
    test.send(HostMessage::Write {
        seq: 2,
        point: Point(9),
        value: Value::Bool(true),
    });
    test.send(HostMessage::Write {
        seq: 3,
        point: RELAY,
        value: Value::Int(1),
    });
    test.send(relay_on(4));
    test.send(HostMessage::Write {
        seq: 5,
        point: RELAY,
        value: Value::Bool(false),
    });
    test.send(relay_on(6)); // 0 ms after switching on: too soon
    assert_eq!(
        test.acks(),
        [
            (1, Some(Refusal::NotWritable)),
            (2, Some(Refusal::UnknownPoint)),
            (3, Some(Refusal::WrongType)),
            (4, None),
            (5, None),
            (6, Some(Refusal::TooSoon)),
        ]
    );
}

#[test]
fn stamps_never_go_back_and_every_point_is_refreshed() {
    let mut test = Test::new();
    test.bench.barrier = true;
    test.run_until(3_000_000);
    let mut last = 0;
    for message in &test.sent {
        if let NodeMessage::Reading(r) = message {
            assert!(r.at_us >= last, "{r:?} after {last}");
            last = r.at_us;
        }
    }
    assert!(matches!(test.sent[0], NodeMessage::Hello(_)));
    for index in 0..POINTS.len() {
        assert!(
            test.readings(Point(index as u8)).len() >= 3,
            "point {index}"
        );
    }
}
