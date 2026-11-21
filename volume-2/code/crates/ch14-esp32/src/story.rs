//! The bench's scripted story, which `ch14_node_sim` (the node's logic) and
//! `ch14_emulated_node` (the firmware itself, emulated) both tell: the
//! application's side, and what the node's messages say.

use ch14_node_logic::{INTERLOCK, Interlock, PARTS, POINTS, RELAY, TEMPERATURE};
use twin2_messages::frame::{self, Deframer, MAX_FRAME};
use twin2_messages::{HostMessage, NodeMessage, Quality, Value};

// ANCHOR: script
/// The application's side, in simulated time: heartbeats every 250 ms
/// except between 5 and 7 s, and three writes to the relay.
pub fn application(t_us: u64) -> Vec<HostMessage> {
    let mut messages = Vec::new();
    let silent = (5_000_000..7_000_000).contains(&t_us);
    if t_us.is_multiple_of(250_000) && !silent {
        messages.push(HostMessage::Heartbeat {
            seq: t_us / 250_000,
        });
    }
    let relay_on = |seq| HostMessage::Write {
        seq,
        point: RELAY,
        value: Value::Bool(true),
    };
    match t_us {
        1_500_000 => messages.push(relay_on(1)),
        7_500_000 => messages.push(relay_on(2)),
        14_500_000 => messages.push(relay_on(3)),
        _ => {}
    }
    messages
}
// ANCHOR_END: script

/// Microseconds as seconds, as the story prints them.
pub fn secs(t_us: u64) -> f64 {
    t_us as f64 / 1e6
}

/// Prints the node's messages that tell the story: its Hello, one frame on
/// the wire, and the changes of the parts count, the relay and the
/// interlock, with its answers. The refreshes, which repeat values, are not
/// printed.
#[derive(Default)]
pub struct Story {
    last: [Option<Value>; POINTS.len()],
    temp_c: f64,
    shown_frame: bool,
    dropped: bool,
}

impl Story {
    /// Prints what `message`, received at `t_us`, tells: the Hello and the
    /// acknowledgements always, a reading only when its value changed.
    pub fn tell(&mut self, message: &NodeMessage, t_us: u64) {
        let t = secs(t_us);
        let reading = match message {
            NodeMessage::Hello(hello) => {
                let points: Vec<&str> =
                    hello.points.iter().map(|p| p.name.as_str()).collect();
                println!(
                    "{t:7.3}  node:  hello, protocol {}, {}",
                    hello.protocol, hello.node
                );
                println!("         points: {}", points.join(" "));
                return;
            }
            NodeMessage::Ack { seq, refused: None } => {
                println!("{t:7.3}  node:  ack {seq}: done");
                return;
            }
            NodeMessage::Ack {
                seq,
                refused: Some(why),
            } => {
                println!("{t:7.3}  node:  ack {seq}: refused, {why:?}");
                return;
            }
            NodeMessage::Reading(reading) => reading,
        };
        if reading.point == TEMPERATURE
            && let Value::Int(milli) = reading.value
        {
            self.temp_c = f64::from(milli) / 1000.0;
            if !self.shown_frame && reading.quality == Quality::Good {
                self.shown_frame = true;
                show_frame(message);
            }
        }
        let index = usize::from(reading.point.0);
        let changed = match self.last[index] {
            Some(last) => last != reading.value,
            None => reading.point == INTERLOCK, // why the relay starts off
        };
        self.last[index] = Some(reading.value);
        if !changed {
            return;
        }
        match (reading.point, reading.value) {
            (PARTS, Value::Int(n)) => {
                println!(
                    "{t:7.3}  node:  part {n}, the barrier settled at {:.3} s",
                    secs(reading.at_us)
                );
            }
            (RELAY, Value::Bool(on)) => {
                let state = if on { "on" } else { "off" };
                println!("{t:7.3}  node:  relay {state} at {:.1} degC", self.temp_c);
            }
            (INTERLOCK, Value::Int(code)) => {
                let interlock = Interlock::from_code(code).unwrap();
                println!("{t:7.3}  node:  interlock: {}", interlock.describe());
            }
            _ => {}
        }
    }

    /// A frame that did not decode: on a real chip's USB port, the text the
    /// boot ROM printed before the firmware's first zero byte.
    pub fn dropped(&mut self, t_us: u64) {
        if !self.dropped {
            self.dropped = true;
            println!(
                "{:7.3}  usb:   bytes before the first zero, dropped",
                secs(t_us)
            );
        }
    }

    /// The parts count the node reported last.
    pub fn parts(&self) -> i64 {
        match self.last[usize::from(PARTS.0)] {
            Some(Value::Int(n)) => n.into(),
            _ => 0,
        }
    }
}

/// One message as the node sends it on the serial link, and back.
fn show_frame(message: &NodeMessage) {
    let mut buf = [0u8; MAX_FRAME];
    let bytes = frame::encode(message, &mut buf).unwrap();
    let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    println!("         frame: {} ({} bytes)", hex.join(" "), bytes.len());
    let mut decoded = None;
    Deframer::<NodeMessage>::new().feed(bytes, |m| decoded = m.ok());
    if let Some(NodeMessage::Reading(r)) = decoded {
        let (point, value, at, quality) = (r.point.0, r.value, r.at_us, r.quality);
        println!("         decoded: point {point}, {value:?} at {at} us, {quality:?}");
    }
}

#[cfg(test)]
mod tests {
    use twin2_messages::Reading;

    use super::*;

    #[test]
    fn heartbeats_pause_between_5_and_7_s() {
        let beats = |from_us: u64, to_us: u64| {
            (from_us..to_us)
                .step_by(2_000)
                .flat_map(application)
                .filter(|m| matches!(m, HostMessage::Heartbeat { .. }))
                .count()
        };
        assert_eq!(beats(0, 5_000_000), 20);
        assert_eq!(beats(5_000_000, 7_000_000), 0);
        assert_eq!(beats(7_000_000, 8_000_000), 4);
        // A heartbeat's sequence number is its time in quarter seconds.
        assert_eq!(application(7_000_000), [HostMessage::Heartbeat { seq: 28 }]);
    }

    #[test]
    fn the_relay_is_written_three_times() {
        let writes: Vec<(u64, u64)> = (0..=16_000_000)
            .step_by(2_000)
            .flat_map(|t_us| application(t_us).into_iter().map(move |m| (t_us, m)))
            .filter_map(|(t_us, m)| match m {
                HostMessage::Write { seq, point, value } => {
                    assert_eq!((point, value), (RELAY, Value::Bool(true)));
                    Some((t_us, seq))
                }
                _ => None,
            })
            .collect();
        assert_eq!(writes, [(1_500_000, 1), (7_500_000, 2), (14_500_000, 3)]);
    }

    #[test]
    fn the_story_keeps_the_last_parts_count() {
        let mut story = Story::default();
        assert_eq!(story.parts(), 0);
        let parts = |n, at_us| {
            NodeMessage::Reading(Reading {
                point: PARTS,
                value: Value::Int(n),
                at_us,
                quality: Quality::Good,
            })
        };
        story.tell(&parts(3, 4_000_000), 4_000_000);
        story.tell(&parts(3, 4_000_000), 4_250_000); // a refresh
        assert_eq!(story.parts(), 3);
        story.tell(&parts(4, 6_000_000), 6_000_000);
        assert_eq!(story.parts(), 4);
    }
}
