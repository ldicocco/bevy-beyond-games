// harness: build-only
//! The node's firmware itself on the computer: the flash image that
//! `espflash` would write to the board, run by esp32sim, an emulator of the
//! ESP32-S3, on the simulated bench of `ch14_node_sim`, with the same
//! scripted application. The messages travel as COBS frames through the
//! emulated chip's USB port; the firmware's log comes from its UART0.
//!
//! The emulator runs on the chip's own clock, faster than real time and
//! the same way every run. With `--serve`, it instead runs in real time with
//! the chip's USB port on a pseudo-terminal, and prints the port's path, for
//! `ch14_serial_node --pty PATH` or the twin; `--bare` leaves the pins and
//! the I²C bus unconnected (Chapter 19's cell controller needs neither).
//!
//! It needs the image and the chip's ROM (see `emu::find_rom`), so the
//! book's checks only build it. From `code/firmware/`:
//!
//! ```text
//! cargo build --release
//! espflash save-image --chip esp32s3 --merge \
//!     target/xtensa-esp32s3-none-elf/release/ch14-node ../node.bin
//! ```
//!
//! Run with: `cargo run -p ch14-esp32 --example ch14_emulated_node -- node.bin`

use std::path::PathBuf;

use ch14_esp32::emu::{EmuConfig, EmuNode, EmulatedBench, from_firmware, log_lines};
use ch14_esp32::story::{Story, application, secs};
use twin2_messages::frame::{self, Deframer, MAX_FRAME};
use twin2_messages::{HostMessage, NodeMessage};

const SEED: u64 = 14;
const END_US: u64 = 16_000_000;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let image = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .ok_or("the flash image, from `espflash save-image --merge`")?;
    if args.iter().any(|a| a == "--serve") {
        let bench = !args.iter().any(|a| a == "--bare");
        return serve(PathBuf::from(image), bench);
    }
    let image = std::fs::read(image).map_err(|e| format!("{image}: {e}"))?;
    // ANCHOR: run
    let mut node = EmulatedBench::power_on(&image, SEED)?;
    let mut usb = Deframer::<NodeMessage>::new();
    let mut story = Story::default();
    let (mut log, mut boot_lines) = (Vec::new(), 0);
    while node.now_us() < END_US {
        let t_us = node.now_us();
        if t_us == 8_000_000 {
            node.bench.runaway = true;
            println!("{:7.3}  bench: the heater's thermostat fails", secs(t_us));
        }
        for message in application(t_us) {
            if let HostMessage::Write { seq, value, .. } = message {
                println!("{:7.3}  app:   write {seq}: relay := {value:?}", secs(t_us));
            }
            let mut buf = [0u8; MAX_FRAME];
            let bytes = frame::encode(&message, &mut buf).map_err(|e| e.to_string())?;
            node.chip.usb_receive(bytes);
        }
        node.step()?;
        usb.feed(&node.chip.usb_sent(), |decoded| match decoded {
            Ok(message) => story.tell(&message, t_us),
            Err(_) => story.dropped(t_us),
        });
        log.extend(node.chip.log());
        for line in log_lines(&mut log) {
            if !from_firmware(&line) {
                boot_lines += 1; // the boot ROM's and the bootloader's
            } else {
                println!("{:7.3}  log:   {line}", secs(t_us));
            }
        }
    }
    println!("         ({boot_lines} log lines from the boot ROM and the bootloader)");
    println!(
        "{:7.3}  done: {} parts counted",
        secs(END_US),
        story.parts()
    );
    // ANCHOR_END: run
    Ok(())
}

/// The emulated node in real time, on a pseudo-terminal, until Ctrl-C.
fn serve(image: PathBuf, bench: bool) -> Result<(), String> {
    let name = image.display().to_string();
    let node = EmuNode::start(EmuConfig {
        image,
        bench: bench.then_some(SEED),
        verbose: true,
    })?;
    match node.port() {
        Some(port) => println!("{name} on {port}"),
        None => println!("no pseudo-terminal"),
    }
    loop {
        std::thread::park();
    }
}
