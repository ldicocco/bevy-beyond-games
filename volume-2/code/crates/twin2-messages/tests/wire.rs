//! The wire format: round trips, sizes, framing, and the exact bytes.

use twin2_messages::frame::{Deframer, FrameError, MAX_FRAME, encode};
use twin2_messages::*;

fn largest_hello() -> NodeMessage {
    let mut points = heapless::Vec::new();
    for _ in 0..MAX_POINTS {
        let name = PointName::try_from("abcdefghijkl").unwrap();
        points
            .push(PointInfo {
                name,
                writable: true,
            })
            .unwrap();
    }
    NodeMessage::Hello(Hello {
        protocol: u16::MAX,
        node: NodeName::try_from("abcdefghijklmnop").unwrap(),
        uptime_us: u64::MAX,
        points,
    })
}

#[test]
fn every_message_fits_in_a_frame() {
    let mut buf = [0u8; MAX_FRAME];
    let hello = encode(&largest_hello(), &mut buf).expect("the largest Hello fits");
    assert!(hello.len() <= MAX_FRAME);
}

/// Bluetooth LE carries 20 bytes per notification or write unless both
/// sides agree on more: readings, acknowledgments and every host message
/// fit, even with the largest numbers. (`Hello` is read, not notified.)
#[test]
fn everything_but_hello_fits_in_one_bluetooth_packet() {
    let mut buf = [0u8; MAX_FRAME];
    let worst_reading = NodeMessage::Reading(Reading {
        point: Point(u8::MAX),
        value: Value::Int(i32::MIN),
        at_us: u64::MAX,
        quality: Quality::Bad,
    });
    let worst_ack = NodeMessage::Ack {
        seq: u64::MAX,
        refused: Some(Refusal::TooSoon),
    };
    let worst_write = HostMessage::Write {
        seq: u64::MAX,
        point: Point(u8::MAX),
        value: Value::Int(i32::MIN),
    };
    assert!(postcard::to_slice(&worst_reading, &mut buf).unwrap().len() <= 20);
    assert!(postcard::to_slice(&worst_ack, &mut buf).unwrap().len() <= 20);
    assert!(postcard::to_slice(&worst_write, &mut buf).unwrap().len() <= 20);
}

// ANCHOR: golden
/// The exact bytes of one reading. If this test fails, the wire format
/// changed: peers built from the previous version cannot read the new one,
/// and the crate needs a new major version.
#[test]
fn a_reading_has_these_bytes() {
    let reading = NodeMessage::Reading(Reading {
        point: Point(2),
        value: Value::Int(21_500),
        at_us: 1_000_000,
        quality: Quality::Good,
    });
    let mut buf = [0u8; MAX_FRAME];
    let frame = encode(&reading, &mut buf).unwrap();
    assert_eq!(
        frame,
        [10, 1, 2, 1, 248, 207, 2, 192, 132, 61, 1, 0],
        "COBS code, Reading (variant 1), point 2, Int (variant 1), 21500 \
         (zigzag varint), 1000000 (varint), COBS code for Good (0), end"
    );
}
// ANCHOR_END: golden

#[test]
fn frames_survive_any_split_and_garbage_between_them() {
    let messages = [
        HostMessage::Describe,
        HostMessage::Heartbeat { seq: 1 },
        HostMessage::Write {
            seq: 2,
            point: Point(4),
            value: Value::Bool(true),
        },
    ];
    let mut stream = Vec::new();
    stream.extend_from_slice(b"boot log line\n"); // not a frame
    stream.push(0);
    for message in &messages {
        let mut buf = [0u8; MAX_FRAME];
        stream.extend_from_slice(encode(message, &mut buf).unwrap());
    }
    // Any chunk size gives the same messages, after one garbled frame.
    for chunk in 1..stream.len() {
        let mut deframer = Deframer::<HostMessage>::new();
        let mut decoded = Vec::new();
        let mut garbled = 0;
        for piece in stream.chunks(chunk) {
            deframer.feed(piece, |result| match result {
                Ok(message) => decoded.push(message),
                Err(FrameError::Garbled) => garbled += 1,
                Err(error) => panic!("{error:?}"),
            });
        }
        assert_eq!(decoded, messages, "chunks of {chunk}");
        assert_eq!(garbled, 1);
    }
}

#[test]
fn an_overlong_frame_is_dropped_whole() {
    let mut deframer = Deframer::<HostMessage>::new();
    let mut results = Vec::new();
    let long = vec![1u8; MAX_FRAME * 2];
    deframer.feed(&long, |r| results.push(r));
    deframer.feed(&[1, 1, 0], |r| results.push(r)); // the end of the long frame
    let mut buf = [0u8; MAX_FRAME];
    let beat = HostMessage::Heartbeat { seq: 9 };
    deframer.feed(encode(&beat, &mut buf).unwrap(), |r| results.push(r));
    assert_eq!(results, [Err(FrameError::TooLong), Ok(beat)]);
}

#[test]
fn hello_names_its_points() {
    let NodeMessage::Hello(hello) = largest_hello() else {
        unreachable!()
    };
    assert_eq!(hello.point("abcdefghijkl"), Some(Point(0)));
    assert_eq!(hello.point_name(Point(7)), Some("abcdefghijkl"));
    assert_eq!(hello.point_name(Point(8)), None);
}
