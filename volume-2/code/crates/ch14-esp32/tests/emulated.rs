//! The firmware's committed flash image (`code/firmware/node.bin`), booted
//! by the emulator on the simulated bench: it says hello on its USB port and
//! reports the bench's temperature.
//!
//! The emulator needs the chip's ROM (`emu::find_rom`); without it the test
//! says so and passes. It is slow in a debug build: run it with
//! `cargo test --release -p ch14-esp32`.

use ch14_esp32::emu::{EmulatedBench, find_rom};
use ch14_node_logic::{POINTS, TEMPERATURE};
use twin2_messages::frame::Deframer;
use twin2_messages::{NodeMessage, Quality, Value};

const IMAGE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../firmware/node.bin");

#[test]
fn the_firmware_boots_and_measures() {
    if let Err(problem) = find_rom() {
        eprintln!("skipped: {problem}");
        return;
    }
    let image = std::fs::read(IMAGE).expect("the committed image");
    let mut node = EmulatedBench::power_on(&image, 14).expect("power on");
    let mut usb = Deframer::<NodeMessage>::new();
    let mut messages = Vec::new();
    // The boot ROM, the bootloader, the application's start and its first
    // measurement: 20 ms of the chip's time.
    while node.now_us() < 20_000 {
        node.step().expect("the chip runs");
        usb.feed(&node.chip.usb_sent(), |m| messages.extend(m.ok()));
    }
    assert_eq!(node.chip.resets(), 0);
    let Some(NodeMessage::Hello(hello)) = messages.first() else {
        panic!("no Hello first: {messages:?}");
    };
    assert_eq!(hello.node.as_str(), "bench-1");
    let names: Vec<&str> = hello.points.iter().map(|p| p.name.as_str()).collect();
    let expected: Vec<&str> = POINTS.iter().map(|&(name, _)| name).collect();
    assert_eq!(names, expected);
    // Its first good temperature: the simulated plate's ambient 22 degC.
    let mut temperatures = messages.iter().filter_map(|m| match m {
        NodeMessage::Reading(r) if r.point == TEMPERATURE => Some(r),
        _ => None,
    });
    let good = temperatures.find(|r| r.quality == Quality::Good);
    assert_eq!(good.map(|r| r.value), Some(Value::Int(22_000)));
}
