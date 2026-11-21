//! The firmware itself on the computer, for readers without a board: the
//! image that `espflash` would flash, unmodified, run by esp32sim, an
//! emulator of the ESP32-S3 written in Rust
//! (<https://github.com/mikroverk/esp32sim>).
//!
//! - [`Esp32s3`]: the emulated chip, stepped by its owner: its USB port, its
//!   log on UART0, its pins and its reset button;
//! - [`EmulatedBench`]: the chip on the simulated bench of [`crate::sim`],
//!   wired as the board is: the barrier on GPIO4, the relay on GPIO10, the
//!   simulated SHT40 on the I²C bus;
//! - [`EmuNode`]: an emulated chip on a thread of its own, in real time,
//!   with its USB port on a pseudo-terminal, like [`crate::sim::SimNode`].
//!
//! The emulator boots the chip as silicon does, from its mask ROM, which it
//! needs as an ELF file ([`find_rom`]), through the bootloader in the image.

mod board;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use esp_soc::{BoardModel, NoBoard, RunUntil, SocBus, Stop};
use serialport::{SerialPort, TTYPort};
use twin2_io::DriverError;

use self::board::BenchBoard;
use crate::serial::FindPort;
use crate::sim::{Air, Bench};

/// The bench node's pins, as `ch14-node/src/board.rs` wires them: the light
/// barrier's input...
pub const BARRIER_GPIO: u8 = 4;
/// ...and the heater relay's output.
pub const RELAY_GPIO: u8 = 10;

/// The S3's clock in the emulator: 240 MHz, cycles per microsecond.
const CYCLES_PER_US: u64 = 240;

// ANCHOR: find_rom
/// The S3's mask ROM, `esp32s3_rev0_rom.elf`, from Espressif's esp-rom-elfs
/// (Apache-2.0): in the directory `ESP32SIM_ROM_DIR` names, as for
/// esp32sim's own command line, or where ESP-IDF installs it.
pub fn find_rom() -> Result<PathBuf, String> {
    const ROM: &str = "esp32s3_rev0_rom.elf";
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::var_os("ESP32SIM_ROM_DIR") {
        candidates.push(PathBuf::from(dir).join(ROM));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let installed = PathBuf::from(home).join(".espressif/tools/esp-rom-elfs");
        if let Ok(versions) = std::fs::read_dir(installed) {
            let mut dirs: Vec<PathBuf> = versions.flatten().map(|e| e.path()).collect();
            dirs.sort();
            candidates.extend(dirs.into_iter().rev().map(|d| d.join(ROM)));
        }
    }
    candidates.into_iter().find(|p| p.is_file()).ok_or_else(|| {
        format!(
            "no {ROM}: download esp-rom-elfs from \
             https://github.com/espressif/esp-rom-elfs/releases, unpack it, and \
             set ESP32SIM_ROM_DIR to its directory"
        )
    })
}
// ANCHOR_END: find_rom

// ANCHOR: esp32s3
/// The emulated ESP32-S3 with a flash image as `espflash save-image
/// --merge` writes it: bootloader, partition table and application.
pub struct Esp32s3 {
    machine: esp32s3::Machine,
    resets: u32,
}

impl Esp32s3 {
    /// Powers the chip on, with `board` around it: the ROM starts, loads
    /// the bootloader from the flash, and the bootloader the application.
    pub fn power_on(image: &[u8], board: Box<dyn BoardModel>) -> Result<Self, String> {
        let rom = std::fs::read(find_rom()?).map_err(|e| format!("the ROM: {e}"))?;
        let mut machine = esp32s3::machine([0x02, 0x00, 0x00, 0x14, 0x00, 0x01]);
        machine.console.capture = true; // the owner reads the consoles
        machine.bus.board = board;
        machine.bus.attach_board_devices();
        machine.load_rom(&rom)?;
        machine.write_flash(0, image)?;
        machine.boot_rom();
        let mut chip = Self { machine, resets: 0 };
        chip.enable_fpu();
        Ok(chip)
    }

    /// Runs the chip for `us` microseconds of its own time. A reset, asked
    /// for by the firmware, its watchdog or the button, is a new boot.
    pub fn run_us(&mut self, us: u64) -> Result<(), String> {
        let target = self.machine.bus.cycles() + us * CYCLES_PER_US;
        loop {
            match self.machine.run_until_cycle(target) {
                RunUntil::Reached => return Ok(()),
                RunUntil::Yield => {}
                RunUntil::Stop(Stop::SwReset) => {
                    self.machine.reboot();
                    self.enable_fpu();
                    self.resets += 1;
                }
                RunUntil::Stop(stop) => {
                    return Err(format!("the chip stopped: {stop:?}"));
                }
            }
        }
    }

    /// The bytes the firmware sent on its USB port since the last call.
    pub fn usb_sent(&mut self) -> Vec<u8> {
        self.machine.drain_console();
        std::mem::take(&mut self.machine.console.usb)
    }

    /// The firmware's log on UART0 since the last call.
    pub fn log(&mut self) -> Vec<u8> {
        self.machine.drain_console();
        std::mem::take(&mut self.machine.console.uart0)
    }

    /// Bytes from the computer into the chip's USB port.
    pub fn usb_receive(&mut self, bytes: &[u8]) {
        self.machine.bus.serial_input(bytes);
        self.machine.sync_irq();
    }

    /// Drives an input pin, as a sensor's output does.
    pub fn set_input(&mut self, gpio: u8, high: bool) {
        self.machine.bus.gpio_set_input(gpio, high);
    }

    /// An output pin's level, low unless the firmware drives it high.
    pub fn output(&self, gpio: u8) -> bool {
        let state = self.machine.bus.gpio_state(gpio);
        state.is_some_and(|pin| pin.output_enable && pin.output)
    }

    /// The reset button: a power-on reset at the next instruction.
    pub fn press_reset(&mut self) {
        self.machine.bus.request_reset(esp_periph::RST_POWERON);
    }

    /// How many times the chip has reset since it was powered on.
    pub fn resets(&self) -> u32 {
        self.resets
    }

    /// The firmware saves the FPU's registers on every interrupt
    /// (`esp-hal`'s `float-save-restore`), so it needs coprocessor 0 enabled
    /// from the start. On silicon, CPENABLE reads 0xff when the application
    /// starts (an ESP32-S3 rev v0.2, after a power-on reset and after a USB
    /// reset), and nothing in the boot chain writes it; esp32sim's core
    /// resets it to 0.
    fn enable_fpu(&mut self) {
        self.machine.cores[0].cpenable = 0xff;
    }
}
// ANCHOR_END: esp32s3

// ANCHOR: emulated_bench
/// The emulated chip on the simulated bench, wired as the board is: the
/// barrier pulls GPIO4 low while a part breaks the beam, GPIO10 drives the
/// heater's relay, and the simulated SHT40 measures the bench's air.
pub struct EmulatedBench {
    pub chip: Esp32s3,
    pub bench: Bench,
    air: Air,
    world_us: u64,
}

impl EmulatedBench {
    pub fn power_on(image: &[u8], seed: u64) -> Result<Self, String> {
        let air = Air::default();
        air.connected.set(true);
        let board = Box::new(BenchBoard { air: air.clone() });
        Ok(Self {
            chip: Esp32s3::power_on(image, board)?,
            bench: Bench::new(seed),
            air,
            world_us: 0,
        })
    }

    /// One millisecond, for the bench and the chip: the bench moves with
    /// what the pins said, then the chip runs on what the bench shows.
    pub fn step(&mut self) -> Result<(), String> {
        const STEP_US: u64 = 1_000;
        self.world_us += STEP_US;
        let t_s = self.world_us as f64 / 1e6;
        self.bench.relay = self.chip.output(RELAY_GPIO);
        self.bench.step(t_s, STEP_US as f64 / 1e6);
        self.air.celsius.set(self.bench.plate_c);
        self.air.percent.set(self.bench.humidity_percent());
        self.chip.set_input(BARRIER_GPIO, !self.bench.barrier(t_s));
        self.chip.run_us(STEP_US)
    }

    /// Microseconds since the bench was powered on.
    pub fn now_us(&self) -> u64 {
        self.world_us
    }

    /// Connects or disconnects the sensor's wires.
    pub fn set_sensor_connected(&self, connected: bool) {
        self.air.connected.set(connected);
    }
}
// ANCHOR_END: emulated_bench

/// What the emulated node runs, and on what.
#[derive(Clone, Debug)]
pub struct EmuConfig {
    /// The flash image (`espflash save-image --merge`).
    pub image: PathBuf,
    /// The simulated bench around the chip, with this seed; without it the
    /// pins and the I²C bus stay unconnected (Chapter 19's cell controller
    /// needs neither in the loop).
    pub bench: Option<u64>,
    /// Print the firmware's log, and the relay as the bench sees it.
    pub verbose: bool,
}

#[derive(Default)]
struct Controls {
    port: Mutex<Option<String>>,
    reset: AtomicBool,
    stop: AtomicBool,
    relay: AtomicBool,
}

// ANCHOR: emu_node
/// An emulated chip on a thread of its own, in real time, with its USB
/// port on a pseudo-terminal. Dropping the handle stops it.
pub struct EmuNode {
    controls: Arc<Controls>,
    thread: Option<JoinHandle<()>>,
}

impl EmuNode {
    /// Reads the image, checks that the ROM can be found, and starts the
    /// node's thread; returns once its port exists, or after two seconds.
    pub fn start(config: EmuConfig) -> Result<Self, String> {
        let image = std::fs::read(&config.image)
            .map_err(|e| format!("{}: {e}", config.image.display()))?;
        find_rom()?;
        let controls = Arc::new(Controls::default());
        let shared = controls.clone();
        let thread = std::thread::spawn(move || {
            if let Err(problem) = run(&config, &image, &shared) {
                eprintln!("emulated node: {problem}");
            }
        });
        let node = Self {
            controls,
            thread: Some(thread),
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while node.port().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(node)
    }

    /// The path of the node's port.
    pub fn port(&self) -> Option<String> {
        self.controls.port.lock().unwrap().clone()
    }

    /// Finds the port for `SerialNode`, as `find_esp32` finds a board.
    pub fn find_port(&self) -> FindPort {
        let controls = self.controls.clone();
        Box::new(move || -> Result<String, DriverError> {
            let port = controls.port.lock().unwrap().clone();
            port.ok_or_else(|| "the emulated node has no port".into())
        })
    }

    /// Presses the chip's reset button.
    pub fn restart(&self) {
        self.controls.reset.store(true, Ordering::Relaxed);
    }

    /// The relay's contact, as the bench sees it.
    pub fn relay(&self) -> bool {
        self.controls.relay.load(Ordering::Relaxed)
    }
}
// ANCHOR_END: emu_node

impl Drop for EmuNode {
    fn drop(&mut self) {
        self.controls.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The chip, with or without the bench, as one thing to step.
#[allow(clippy::large_enum_variant)] // one per node thread, on its stack
enum Emulated {
    Bench(EmulatedBench),
    Bare(Esp32s3),
}

impl Emulated {
    fn chip(&mut self) -> &mut Esp32s3 {
        match self {
            Self::Bench(bench) => &mut bench.chip,
            Self::Bare(chip) => chip,
        }
    }
}

// ANCHOR: emu_run
/// The node's thread: a millisecond of the chip's time at a time, never
/// ahead of the wall clock, with the USB port's bytes moved both ways.
fn run(config: &EmuConfig, image: &[u8], controls: &Controls) -> Result<(), String> {
    let mut node = match config.bench {
        Some(seed) => Emulated::Bench(EmulatedBench::power_on(image, seed)?),
        None => Emulated::Bare(Esp32s3::power_on(image, Box::new(NoBoard))?),
    };
    let (mut pty, other_end) = TTYPort::pair().map_err(|e| e.to_string())?;
    pty.set_timeout(Duration::ZERO).map_err(|e| e.to_string())?;
    *controls.port.lock().unwrap() = other_end.name();
    // The application opens the other end by its path. Held open here and
    // read by nobody, it would fill and block the writes below, and stop the
    // chip's clock until an application came.
    drop(other_end);
    let start = Instant::now();
    let (mut world_ms, mut relay, mut log) = (0u64, false, Vec::new());
    let mut buf = [0u8; 256];
    while !controls.stop.load(Ordering::Relaxed) {
        if controls.reset.swap(false, Ordering::Relaxed) {
            node.chip().press_reset();
        }
        match &mut node {
            Emulated::Bench(bench) => bench.step()?,
            Emulated::Bare(chip) => chip.run_us(1_000)?,
        }
        world_ms += 1;
        let chip = node.chip();
        let sent = chip.usb_sent();
        // Nobody reading, and the buffer full: the bytes are lost, as on a
        // USB port that no program has opened.
        let _ = pty.write_all(&sent);
        while let Ok(n @ 1..) = pty.read(&mut buf) {
            chip.usb_receive(&buf[..n]);
        }
        let t = world_ms as f64 / 1000.0;
        if config.verbose {
            log.extend(chip.log());
            for line in log_lines(&mut log).iter().filter(|l| from_firmware(l)) {
                println!("{t:5.2}  log:  {line}");
            }
            let on = chip.output(RELAY_GPIO);
            if config.bench.is_some() && on != relay {
                println!("{t:5.2}  node: relay {}", if on { "on" } else { "off" });
            }
        }
        relay = chip.output(RELAY_GPIO);
        controls.relay.store(relay, Ordering::Relaxed);
        let due = start + Duration::from_millis(world_ms);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    Ok(())
}
// ANCHOR_END: emu_run

/// Takes the complete lines out of the firmware's log, without the colors
/// `esp-println` adds.
pub fn log_lines(log: &mut Vec<u8>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(end) = log.iter().position(|&b| b == b'\n') {
        let line: Vec<u8> = log.drain(..=end).collect();
        let text = strip_ansi(&String::from_utf8_lossy(&line));
        if !text.trim().is_empty() {
            lines.push(text.trim_end().to_string());
        }
    }
    lines
}

/// Whether a log line is the firmware's own (`esp-println`'s "LEVEL - ..."),
/// not the boot ROM's or the bootloader's, which print on UART0 first.
pub fn from_firmware(line: &str) -> bool {
    ["ERROR - ", "WARN - ", "INFO - ", "DEBUG - ", "TRACE - "]
        .iter()
        .any(|level| line.starts_with(level))
}

/// The text without ANSI escape sequences (`ESC [ ... m`).
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_stripped() {
        assert_eq!(strip_ansi("\u{1b}[32mINFO - up\u{1b}[0m"), "INFO - up");
    }

    #[test]
    fn only_complete_lines_are_taken() {
        let mut log = b"ESP-ROM:esp32s3\r\n\r\n".to_vec();
        log.extend(b"\x1b[32mINFO - boot\x1b[0m\nINFO - ha");
        assert_eq!(log_lines(&mut log), ["ESP-ROM:esp32s3", "INFO - boot"]);
        // The unfinished line waits for the rest of it.
        assert_eq!(log, b"INFO - ha");
        log.extend(b"lf\n");
        assert_eq!(log_lines(&mut log), ["INFO - half"]);
        assert!(log.is_empty());
    }

    #[test]
    fn the_firmware_s_lines_have_a_level() {
        assert!(from_firmware("WARN - sensor: no answer"));
        assert!(!from_firmware("ESP-ROM:esp32s3-20210327"));
        assert!(!from_firmware("I (31) boot: ESP-IDF v5.1"));
    }
}
