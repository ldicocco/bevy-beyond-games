# Chapter 14 · ESP32 Nodes

Sooner or later a signal you need is on no network at all. A press has no free input
on its PLC, but you want the temperature of its tool; a test bench needs a light
barrier, a temperature probe and a relay, and nobody wants to buy a PLC for that. The
usual answer is a microcontroller next to the machine: it reads the sensors, drives
the actuators, decides what must be decided within milliseconds, and reports to the
application. This book uses the ESP32 family: inexpensive, with Wi-Fi and Bluetooth on
the chip, and well supported by Rust.

You will write the firmware in Rust as well, without an operating system and without
the standard library: `no_std`, with Embassy, an async runtime for microcontrollers. If
you followed Chapter 5, the shape will be familiar: tasks that wait, channels between
them, timers. What changes is the budget: a few hundred kilobytes of RAM, no
allocator unless you add one, and nobody to restart the program when it fails.

The firmware and the Bevy application share one crate with the message types, so the
compiler keeps both sides in agreement, and the crate's version is the protocol's. They
also share the node's logic, which knows no hardware, so the node runs on a computer
too, for readers without a board and for tests; and the firmware itself, the image you
would flash, runs in an emulator of the chip. The chapter then connects the node to
Chapter 6's signal layer over USB serial, Wi-Fi with MQTT, and Bluetooth LE.

**In this chapter you will learn:**

- what a microcontroller node is for, and what it decides on its own
- how a `no_std` firmware with Embassy is built, and how its tasks mirror the tokio
  tasks of Chapter 5
- how to keep a node's logic free of hardware, so that it runs on a computer and in
  tests, and, as Chapter 19 does for a node that controls a cell, against the twin
- how to share message types between firmware and application without an allocator,
  and how to frame them on a serial line with COBS
- how to connect a node to Bevy over USB serial, Wi-Fi with MQTT, and Bluetooth LE
- how one `embedded-hal` driver reads the same sensor on an ESP32, on a Raspberry Pi
  and in a simulation
- how a node keeps device time, watches a heartbeat and falls back to a safe state
- how to run the unmodified firmware in an emulator of the ESP32-S3, and what that
  shows that a simulation of the logic cannot

## A node next to the machine

A node does what the application cannot. It samples a sensor at an exact rate from a
hardware timer, debounces a switch, and can close a small control loop with a
deadline. Above all, it is the one that stays when the link goes. If the application
crashes or the Wi-Fi drops, the node notices the missing heartbeat and puts its
outputs into a defined state by itself. Chapter 6 said that Bevy is supervisory and
control stays in the controller; on a test bench, the ESP32 *is* that controller.

The chapter's node sits on a small drying station: parts on a belt pass a **light
barrier**, which the node debounces and counts; an **SHT40** sensor on I²C measures the
temperature and humidity above a heated plate; and a **relay** switches the plate's
heater. The node exposes six *points*, its inputs and outputs: `barrier`, `parts`,
`temp`, `humidity`, `relay` (the only one the application may write) and `interlock`,
which says why the node holds the relay off, if it does.

### The reference board

The examples use an **ESP32-S3**, on Espressif's ESP32-S3-DevKitC-1 board: two Xtensa
LX7 cores at up to 240 MHz, 512 KB of RAM, a floating-point unit, Wi-Fi and Bluetooth
LE. The firmware runs on one core; Embassy needs no second. The DevKitC-1 has two USB
ports, one wired to the chip's own USB serial and JTAG controller (marked USB) and one
to a USB-to-UART bridge (marked UART), so the node's messages and its log can travel on
separate cables.

Upstream Rust's LLVM has no Xtensa backend, so the S3 needs Espressif's fork of the
compiler, which `espup` installs as a toolchain named `esp`, together with the GCC
linker for Xtensa:

```sh
cargo install espup --locked
espup install --toolchain-version 1.100.0.0
. ~/export-esp.sh      # in every shell that builds the firmware
```

`export-esp.sh` sets `LIBCLANG_PATH` and puts Espressif's linker on the `PATH`; the
firmware's `rust-toolchain.toml` selects the toolchain:

```toml
# The ESP32-S3's Xtensa cores need Espressif's fork of Rust, which `espup`
# installs as the toolchain `esp`: `espup install --toolchain-version
# 1.100.0.0`, then `. ~/export-esp.sh` in each shell. (`esp-hal` 1.3 needs
# Rust 1.100; 1.99.0.0 and 1.100.0.0 could not link `esp-hal` 1.2 firmware.)
# Upstream stable Rust builds only the RISC-V members of the family, such
# as the ESP32-S31.
[toolchain]
channel = "esp"
```

`esp-hal` 1.3 needs Rust 1.100, hence Espressif's release 1.100.0.0. (That release and
1.99.0.0 could not link firmware built with `esp-hal` 1.2, not even `esp-generate`'s
unmodified template: "dangerous relocation: l32r: literal placed after use". With 1.3
they link.) 1.100 is the minimum of the rest of the book's code too, so the firmware's
workspace, its logic crates and `twin2-messages`, which the application's workspace
builds as well, all declare `rust-version` 1.100, without a patch number: Espressif's
toolchain is a 1.100.0, and Cargo refuses to build a crate whose `rust-version` is newer
than the compiler.

> [!NOTE]
> The **ESP32-S31**, in mass production since July 2026, is the S3's successor, with
> RISC-V cores that upstream stable Rust builds (`riscv32imafc-unknown-none-elf`), and
> `esp-hal` already knows it. With the versions this chapter pins, the firmware's
> builds compile for it with the chip feature and the target changed, Bluetooth LE
> included; the serial builds also need the S31's USB pins, GPIO34 (D+) and GPIO33
> (D-), instead of the S3's GPIO20 and GPIO19. `espflash` 4.6 built it a bootloader
> that could not map `esp-hal`'s images; 4.7.0, released on 29 October 2026, has the
> fixed one.

The pins below are free on the S3: none is a strapping pin read at reset (GPIO0, 3, 45
and 46), a USB pin (GPIO19 and 20), a UART0 pin (GPIO43 and 44), or a pin of the
module's flash and PSRAM (GPIO26 to 37).

| Signal | Pin | Wiring |
|---|---|---|
| light barrier | GPIO4 | switching output to ground, internal pull-up |
| relay | GPIO10 | relay module input, with a pull-down |
| I²C SDA, SCL | GPIO6, GPIO7 | SHT40 breakout at address 0x44, 3.3 V |

Between power-up and the moment the firmware configures GPIO10, the pin floats, and a
relay module whose input floats may switch on: the defined state starts in the wiring,
with the pull-down, before the firmware runs.

> [!WARNING]
> The ESP32's pins are 3.3 V and not 5 V tolerant. A plant's 24 V sensors, many with
> PNP outputs that switch to the supply instead of to ground, reach them only through
> isolated input modules; the same holds for the twin's station node later in this
> chapter, whose "cycle running" input on GPIO10 takes a dry contact to ground, never a
> 24 V signal. The firmware switches the relay on with a high level, so the pull-down
> holds it off only on a module whose input is active high and works at 3.3 V; many
> modules are active low, and on those the pull-down switches the relay on. The I²C
> lines rely on the SHT40 breakout's pull-up resistors; a bare sensor needs its own, to
> 3.3 V.

## Two workspaces, three shared pieces

The firmware builds for another target, with other dependencies, so it lives in a
Cargo workspace of its own, `code/firmware/`, with its own lock file and toolchain
file. Three pieces are shared between the two workspaces:

![The firmware's workspace and the application's share the message crate, twin2-messages, and the node's logic, ch14-node-logic. The application's drivers translate the node's messages into Chapter 6's device updates.](../images/ch14-crates-links.svg)

- **`twin2-messages`** (in `code/crates/`): the message types, `no_std`, used by the
  firmware by path. It belongs to the twin's version 2, whose own node speaks it too.
- **`ch14-node-logic`** (in `code/firmware/`): the node's decisions, `no_std`, with no
  hardware dependency at all. The firmware uses it, and so does the chapter's crate,
  `code/crates/ch14-esp32`, whose simulated node runs it on your computer.
- **`ch14-node`** (in `code/firmware/`): the firmware, which gives the logic the
  board's pins, its sensor and a link.

Three Cargo details make this work. A path dependency inside a workspace's directory
becomes a member of it, so `ch14-node-logic` belongs to both workspaces, and since
Cargo resolves `workspace = true` against whichever one builds it, the crate spells out
every field and dependency itself. Cargo also puts every optional dependency of a
member into the lock file, so nothing in `ch14-node-logic` may depend on `esp-hal`, not
even optionally: that is why logic and firmware are two crates. And `twin2-messages`
declares `postcard` and `serde` itself, with `default-features = false`, because the
application's workspace defines them with `std`.

## A `no_std` firmware with Embassy

`no_std` means the firmware links only `core` (and `alloc` if you add a heap): no
threads, no files, no heap. Embassy fills the gap with an async executor. Each task is
a future whose memory is reserved at compile time, and when no task can make progress,
the executor puts the CPU to sleep until an interrupt wakes it. On the ESP32, three
crates provide the rest: `esp-hal` for the peripherals, with the `embedded-hal` traits;
`esp-rtos`, a small scheduler that integrates Embassy (it replaced `esp-hal-embassy`);
and `esp-radio` for Wi-Fi, Bluetooth and ESP-NOW.

### Starting from `esp-generate`

New projects start from `esp-generate`, which asks a few questions (or takes them as
options) and writes a project that builds:

```sh
cargo install esp-generate --locked
esp-generate --headless -o esp32s3 -o unstable-hal -o embassy \
    -o log -o esp-backtrace my-node
```

Version 1.4.0 writes a `Cargo.toml` with the versions it was tested with, each Espressif
crate with the chip's feature (`esp32s3`); a `.cargo/config.toml` that selects the
target (`xtensa-esp32s3-none-elf`), has Cargo compile `core` for it (`build-std`, as the
`esp` toolchain ships no prebuilt one) and makes `cargo run` flash the board
(`espflash flash --monitor`); a `rust-toolchain.toml` for the `esp` toolchain; a
`build.rs` that adds `esp-hal`'s linker script; and a `main` with `#[esp_rtos::main]`.
Its options `wifi` and `ble-trouble` require `alloc`: the radio drivers allocate their
buffers, so radio firmware needs a heap (47 to 57 KB for a Wi-Fi station, says
`esp-radio`'s documentation). The chapter's firmware follows that layout, with the three
links selected by a feature. Version 2.0.0, released on 27 October 2026, changed how
templates are written, not what they produce. Version 2.1.0, released on 22 December
2026, moves the template to the crates of the next section, takes the heap's size from
the bootloader (`esp_bootloader_esp_idf::RECLAIMED_MEMORY_SIZE`), needs `espflash` 4.7.0,
and logs through `esp-log` instead of `esp-println`, on the USB serial port where the
chip has one, as the S3 does. The serial link needs that port for its frames, so its log
goes to UART0: `esp_log::init_uart!` would do that, handed the `UART0` peripheral;
`esp-println`'s `uart` feature does it without one, and the firmware keeps
`esp-println`.

`unstable-hal` turns on `esp-hal`'s `unstable` feature. Since 1.0, `esp-hal` divides
its API into stable drivers, which follow semantic versioning, and unstable ones, which
may change in a minor release. The timers are unstable, and `esp-rtos` needs one, so
every Embassy firmware enables `unstable`; so do `esp-radio` and the USB serial driver.

### One tested combination

`esp-radio` is still a release candidate, 1.0.0-rc.0, and its API may change before
1.0, so the firmware pins one tested combination, with the chip set once, in the
workspace: the crates `esp-generate` 1.4.0 chose for the S3 on 23 October 2026, moved to
Espressif's releases of 8 and 10 December 2026 (`esp-hal` 1.3.0, `esp-rtos` 0.5.0,
`esp-radio` 1.0.0-rc.0), the versions `esp-generate` 2.1.0 selects:

```toml
# One tested combination: the layout `esp-generate` 1.4.0 produced for the
# ESP32-S3 on 23 October 2026, with Espressif's crates moved to their
# releases of 8 and 10 December 2026 (`esp-hal` 1.3.0), the versions that
# `esp-generate` 2.1.0 selects. `esp-radio` is a release candidate whose
# API may change before 1.0, so it is pinned exactly. `Cargo.lock` pins
# everything else. Every Espressif crate names the chip, `esp32s3`.
[workspace.dependencies]
esp-hal = { version = "~1.3.0", features = ["esp32s3", "unstable", "log-04"] }
esp-rtos = { version = "0.5.0", features = ["esp32s3", "embassy", "log-04"] }
esp-bootloader-esp-idf = { version = "0.7.0", features = ["esp32s3", "log-04"] }
esp-println = { version = "0.19.0", default-features = false, features = [
    "esp32s3",
    "log-04",
    "critical-section",
    "colors",
] }
esp-backtrace = { version = "0.21.0", features = [
    "esp32s3",
    "panic-handler",
    "println",
] }
esp-alloc = { version = "0.12.0", features = ["esp32s3"] }
esp-radio = { version = "=1.0.0-rc.0", features = ["esp32s3", "unstable", "log-04"] }
embassy-executor = { version = "0.10.0", features = ["log"] }
embassy-time = { version = "0.5.1", features = ["log"] }
embassy-sync = "0.8.0"
embassy-futures = "0.1.2"
embassy-net = { version = "0.9.1", features = [
    "dhcpv4",
    "medium-ethernet",
    "proto-ipv4",
    "tcp",
    "log",
] }
embedded-io-async = "0.7.0"
trouble-host = { version = "0.8.0", features = ["gatt"] }
sht4x = { version = "0.2.0", features = ["embedded-hal-async"] }
heapless = "0.9.3"
postcard = { version = "1.1.3", default-features = false }
static_cell = "2.1.1"
log = "0.4.27"
```

In `trouble-host` 0.8, `HostResources` lost its controller parameter, and the firmware
no longer names `bt-hci`: `esp-radio`'s controller and `trouble-host`'s `bt-hci` 0.10
meet in the `Transport` trait of `bt-hci-transport`, on which both depend (`esp-radio`
itself still uses `bt-hci` 0.9). The firmware's lock file pins every other crate.

> [!NOTE]
> **Changed in `esp-rtos` 0.5:** `esp_rtos::start` takes the timer alone, because
> `esp_hal::init` now sets up the interrupts between the cores. Version 0.4 also took
> the `FROM_CPU_INTR0` peripheral, and 0.3 a software interrupt from
> `SoftwareInterruptControl::new(peripherals.SW_INTERRUPT).software_interrupt0`, as
> many examples online still show.

### `main`

The firmware's `main`, in `code/firmware/ch14-node/src/main.rs`:

```rust
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // The relay first, and off: the defined state from the first moment.
    let relay = Output::new(peripherals.GPIO10, Level::Low, OutputConfig::default());
    let barrier = Input::new(
        peripherals.GPIO4,
        InputConfig::default().with_pull(Pull::Up),
    );

    // The scheduler, on timer group 0; Embassy runs on top of it.
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

    let i2c = I2c::new(peripherals.I2C0, I2cConfig::default())
        .expect("I2C configuration")
        .with_sda(peripherals.GPIO6)
        .with_scl(peripherals.GPIO7)
        .into_async();
    spawner.spawn(board::climate_task(i2c).expect("climate task"));

    #[cfg(feature = "serial")]
    link_serial::start(
        &spawner,
        peripherals.USB_DEVICE,
        peripherals.GPIO20,
        peripherals.GPIO19,
    );
    #[cfg(feature = "mqtt")]
    link_mqtt::start(&spawner, peripherals.WIFI);
    #[cfg(feature = "ble")]
    link_ble::start(&spawner, peripherals.BT);

    // A hardware watchdog on timer group 1, armed last (starting the radio
    // takes a while): if the scan task stops feeding it for 500 ms, the chip
    // resets, and the relay starts off again.
    let mut watchdog = TimerGroup::new(peripherals.TIMG1).wdt;
    watchdog.set_timeout(MwdtStage::Stage0, esp_hal::time::Duration::from_millis(500));
    watchdog.enable();

    let io = BoardIo { barrier, relay };
    info!("{NODE_NAME}: up at {} us", io.now_us());
    let node = Node::new(NODE_NAME, LIMITS);
    let scan = SCAN_EXECUTOR
        .init(InterruptExecutor::new(peripherals.FROM_CPU_INTR2))
        .start(Priority::Priority1);
    scan.spawn(scan_task(node, io, watchdog).expect("scan task"));
    loop {
        Timer::after(Duration::from_secs(3600)).await;
    }
}
```

`esp_hal::init` returns the `Peripherals`, one singleton per hardware block; a driver
takes its pins by value, so two drivers cannot own the same pin. The relay comes first,
low. `esp_rtos::start` turns the current context into the scheduler's main task, on
timer group 0, and from then on Embassy's tasks run. The watchdog is armed last,
because starting a radio takes a while.

The scan task does not run on `main`'s executor but on one of its own, which
`main` starts last: an `InterruptExecutor` runs its tasks inside a software interrupt
(`FROM_CPU_INTR2`, since `esp-hal` keeps the first two for itself), above every thread
of the scheduler, the radios' included. That is the board's lesson, not the
emulator's. With the scan task on `main`'s executor, the Wi-Fi build never got online:
joining a WPA2 network derives the key from the password, 4,096 rounds of HMAC-SHA1
in the radio's supplicant thread, which held the CPU long enough that the scan task
missed the watchdog's 500 ms, and the chip reset about once a second. A longer timeout
would have hidden it; a scan task that runs above the radios keeps the rules and the
watchdog on time while the radio works. Without a board, `espflash save-image` shows
what would be flashed:

```sh
cargo build --release
espflash save-image --chip esp32s3 \
    target/xtensa-esp32s3-none-elf/release/ch14-node node.bin
```

```text
Chip type:         esp32s3
Merge:             false
Skip padding:      false
App/part. size:    134,624/4,128,768 bytes, 3.26%
```

The serial firmware takes 135 KB of flash and about 13 KB of static RAM; the Wi-Fi build
takes 545 KB, with the radio's binary drivers, plus its 64 KB heap. With a board on
USB, `cargo run --release` flashes it and shows the log; without one, the section
"Without a board" runs this image in an emulator. The serial build logs on UART0, so
its log is on the board's UART port, which `espflash` can flash through too. On the
board used for this chapter's runs, an ESP32-S3 whose UART port has a WCH CH343
bridge, flashing through that port failed on macOS ("The bootloader returned an
error") while reading worked, so it was flashed through its USB port:

```sh
espflash flash --chip esp32s3 --port /dev/cu.usbmodem1101 \
    target/xtensa-esp32s3-none-elf/release/ch14-node
```

```text
Chip type:         esp32s3 (revision v0.2)
Crystal frequency: 40 MHz
Flash size:        8MB
Features:          WiFi, BLE, Embedded Flash
MAC address:       74:4d:bd:71:44:9c
App/part. size:    134,624/8,323,072 bytes, 1.62%
```

After a reset, the UART port shows the boot ROM, the bootloader, and then the
firmware's first line:

```text
ESP-ROM:esp32s3-20210327
Build:Mar 27 2021
rst:0x1 (POWERON),boot:0x9 (SPI_FAST_FLASH_BOOT)
...
I (29) boot: ESP-IDF v6.1-829-g9a97f6c54ec 2nd stage bootloader
...
I (60) boot:  2 factory          factory app      00 00 00010000 007f0000
...
I (122) boot: Loaded app from partition at offset 0x10000
INFO - bench-1: up at 133968 us
```

The bootloader is the one `espflash` puts in every image, built from ESP-IDF, and the
partition table gives the application the rest of the 8 MB. The node is up 134 ms after
the reset, most of it spent reading the image from flash.

## Embassy tasks, tokio tasks

| Concern | Application (tokio, Chapter 5) | Node (Embassy) |
|---|---|---|
| A task | a future passed to `tokio::spawn` | a function marked `#[embassy_executor::task]`, started by a `Spawner` |
| A channel | tokio's `mpsc` | `embassy_sync::channel::Channel`, fixed capacity, in a `static` |
| The latest value only | `watch` | `embassy_sync::signal::Signal` |
| Waiting | `tokio::time::sleep`, `interval` | `embassy_time::Timer`, `Ticker` |
| Memory | the heap | sized at compile time |

The node has three kinds of task, and the channels between them are statics:

```rust
/// Messages from the application, for the scan task. Fixed capacity, in a
/// `static`: the firmware has no heap to grow them.
pub static INBOX: Channel<CriticalSectionRawMutex, HostMessage, 8> = Channel::new();
/// Messages for the application, from the scan task to the link.
pub static OUTBOX: Channel<CriticalSectionRawMutex, NodeMessage, 16> = Channel::new();
```

![The node's tasks: the climate task measures once a second and leaves the result in a Signal; the scan task runs every 2 ms, takes the application's messages from the INBOX, runs the node's logic against the pins and puts messages into the OUTBOX; the link tasks move messages between the channels and the application.](../images/ch14-node-tasks.svg)

The sensor task measures once a second. A measurement takes about 9 ms on the I²C bus,
during which the executor runs the other tasks; the result goes into a `Signal`, which
keeps only the latest value, as a PLC's analog input module does:

```rust
/// The newest measurement, handed from the sensor task to the scan task.
/// A `Signal` keeps only the latest value, like a PLC's analog input.
static CLIMATE: Signal<CriticalSectionRawMutex, Result<Climate, SensorFault>> =
    Signal::new();

/// Measures once a second. A measurement takes about 9 ms on the I2C bus;
/// while it waits, the executor runs the other tasks.
#[embassy_executor::task]
pub async fn climate_task(i2c: I2c<'static, Async>) {
    let mut sensor: Sht4xAsync<_, Delay> = Sht4xAsync::new(i2c);
    let mut ticker = Ticker::every(Duration::from_secs(1));
    loop {
        let measured = sensor.measure(Precision::High, &mut Delay).await;
        let result = measured
            .map(|m| Climate {
                milli_celsius: m.temperature_milli_celsius(),
                milli_percent: m.humidity_milli_percent(),
            })
            .map_err(|_| SensorFault);
        CLIMATE.signal(result);
        ticker.next().await;
    }
}
```

The heart of the node is the scan task, which runs every 2 ms:

```rust
/// The node's heart: every 2 ms, take the application's messages, scan the
/// inputs, apply the rules, drive the outputs, and feed the watchdog. Never
/// waits for the link: a full outbox drops the message (the next refresh
/// repeats it), so a slow or absent application cannot stall the rules.
#[embassy_executor::task]
async fn scan_task(mut node: Node, mut io: BoardIo, mut watchdog: Wdt<TIMG1<'static>>) {
    let mut send = |message| {
        let _ = OUTBOX.try_send(message);
    };
    let mut ticker = Ticker::every(Duration::from_millis(2));
    loop {
        while let Ok(message) = INBOX.try_receive() {
            node.receive(message, &mut io, &mut send);
        }
        node.scan(&mut io, &mut send);
        watchdog.feed();
        ticker.next().await;
    }
}
```

The scan task awaits in one place only, its ticker. It takes the application's
messages with `try_receive`, which never waits, and queues its own with `try_send`,
which drops a message when the outbox is full: Chapter 5's `WhenFull::DropNewest`, safe
here because the node repeats every point at least once a second. A slow link, or no
application at all, can never stall the rules. The scan also feeds the hardware
watchdog: if the task ever stops, the chip resets after 500 ms and starts again with
the relay off. Since the task runs above the other tasks and the radios' threads, a
busy radio cannot hold it up; what is left for the watchdog is the fault it is there
for, a firmware that hangs.

## The node's logic, without hardware

The logic sees the hardware through one trait, in `ch14-node-logic`:

```rust
/// Everything the node's logic needs from the hardware. The firmware
/// implements it with the board's pins and sensor, the host simulation
/// with a simulated bench, the tests with a scripted one.
pub trait NodeIo {
    /// The node's clock: microseconds since boot.
    fn now_us(&self) -> u64;
    /// The light barrier's input, as wired: `true` while the beam is
    /// interrupted. Raw: it may bounce.
    fn barrier(&mut self) -> bool;
    /// A measurement that completed since the last call, if any. A sensor
    /// takes milliseconds to measure, so that happens elsewhere, and the
    /// logic only collects the result.
    fn climate(&mut self) -> Option<Result<Climate, SensorFault>>;
    /// Switches the relay.
    fn set_relay(&mut self, on: bool);
}

/// One measurement of the temperature and humidity sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Climate {
    pub milli_celsius: i32,
    pub milli_percent: i32,
}

/// The sensor did not answer, or its answer failed its checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorFault;
```

A clock, an input, a measurement and an output. The board implements them with its
pins and the sensor task's `Signal`:

```rust
/// The node's I/O on this board.
pub struct BoardIo {
    pub barrier: Input<'static>,
    pub relay: Output<'static>,
}

impl NodeIo for BoardIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn barrier(&mut self) -> bool {
        // The barrier's output pulls the pin low while the beam is broken.
        self.barrier.is_low()
    }

    fn climate(&mut self) -> Option<Result<Climate, SensorFault>> {
        CLIMATE.try_take()
    }

    fn set_relay(&mut self, on: bool) {
        self.relay
            .set_level(if on { Level::High } else { Level::Low });
    }
}
```

The simulated node implements them with a simulated bench, the tests with a scripted
one; Chapter 19 gives a node built the same way inputs from the twin, to run its logic
as hardware in the loop. Nothing in the trait is async, and nothing blocks: slow work, such as an I²C
transaction, happens in its own task, and the logic only collects the result.

### The rules

A node that drives an actuator must assume that the application will disappear at the
worst moment. Its rules are compiled in; the application learns about them only when a
command is refused:

```rust
/// Rules compiled into the node. The application cannot change them; it
/// can only find out about them, when a command is refused.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// A barrier change counts only once it has held this long.
    pub debounce_us: u64,
    /// No message from the application for this long: the relay drops.
    pub heartbeat_timeout_us: u64,
    /// Above this temperature the relay drops, and stays off until the
    /// temperature is `hysteresis_milli_celsius` lower.
    pub max_milli_celsius: i32,
    pub hysteresis_milli_celsius: i32,
    /// No good measurement for this long: the relay drops.
    pub sensor_timeout_us: u64,
    /// The relay switches on at most once in this interval.
    pub relay_min_interval_us: u64,
    /// Every point is reported at least this often.
    pub refresh_us: u64,
}

pub const LIMITS: Limits = Limits {
    debounce_us: 10_000,
    heartbeat_timeout_us: 1_000_000,
    max_milli_celsius: 60_000,
    hysteresis_milli_celsius: 5_000,
    sensor_timeout_us: 3_000_000,
    relay_min_interval_us: 500_000,
    refresh_us: 1_000_000,
};
```

Three of them are interlocks: conditions that hold the relay off, checked in order of
importance, since a dead application explains everything else:

```rust
/// Which rule, if any, holds the relay off now. The order is the order
/// of importance: a dead application explains everything else.
fn check_interlocks(&self, now: u64) -> Interlock {
    let heard = self.last_heard_us;
    if heard.is_none_or(|t| now - t > self.limits.heartbeat_timeout_us) {
        return Interlock::Heartbeat;
    }
    if let Some(climate) = self.climate {
        let limit = self.limits.max_milli_celsius;
        let release = limit - self.limits.hysteresis_milli_celsius;
        let hot = climate.milli_celsius > limit
            || (self.interlock == Interlock::OverTemperature
                && climate.milli_celsius > release);
        if hot {
            return Interlock::OverTemperature;
        }
    }
    let good = self.last_good_climate_us;
    if self.climate_quality != Quality::Good
        || good.is_none_or(|t| now - t > self.limits.sensor_timeout_us)
    {
        return Interlock::SensorFault;
    }
    Interlock::None
}
```

**No heartbeat:** without any message from the application for a second, the relay
drops; a write counts as a sign of life too. **Over temperature:** at 60 °C the relay
drops, and it may switch on again only below 55 °C, so that a temperature hovering
around the limit does not switch the heater on and off. **Sensor fault:** a heater
whose temperature is unknown is off. Each scan, like a PLC's, reads the inputs,
applies the rules and drives the outputs:

```rust
/// One scan, like a PLC's: read the inputs, apply the rules, drive the
/// outputs, and report what changed.
pub fn scan(&mut self, io: &mut impl NodeIo, out: &mut impl FnMut(NodeMessage)) {
    let now = io.now_us();
    if !self.said_hello {
        self.said_hello = true;
        out(self.hello(now)); // so that a host can tell the node restarted
    }
    // The light barrier: debounced, a part counted on each interruption.
    let raw = io.barrier();
    if let Some(edge_us) = self.barrier.update(raw, now, self.limits.debounce_us) {
        // Dated to when the new level began, not when it was confirmed.
        self.report(BARRIER, edge_us, out);
        if self.barrier.level() {
            self.parts += 1;
            self.report(PARTS, edge_us, out);
        }
    }
    // The sensor: a new measurement, or a failed one.
    if let Some(result) = io.climate() {
        match result {
            Ok(climate) => {
                self.climate = Some(climate);
                self.climate_quality = Quality::Good;
                self.last_good_climate_us = Some(now);
            }
            Err(SensorFault) => self.climate_quality = Quality::Bad,
        }
        self.report(TEMPERATURE, now, out);
        self.report(HUMIDITY, now, out);
    }
    // The rules, then the output.
    let interlock = self.check_interlocks(now);
    if interlock != self.interlock {
        self.interlock = interlock;
        self.report(INTERLOCK, now, out);
    }
    if interlock != Interlock::None {
        // The defined state holds until the application asks again.
        self.relay_wanted = false;
    }
    if self.relay_on && !self.relay_wanted {
        self.switch_relay(false, now, io, out);
    }
    // Every point at least once per refresh period.
    if now >= self.next_refresh_us {
        self.next_refresh_us = now + self.limits.refresh_us;
        self.report_all(now, out);
    }
}
```

When an interlock trips, the node also forgets what the application wanted: a heater
that switched itself back on when the Wi-Fi returned would surprise the person next to
it. A command is checked against the same rules before it touches a pin:

```rust
/// A message from the application. Any message is a sign of life.
pub fn receive(
    &mut self,
    message: HostMessage,
    io: &mut impl NodeIo,
    out: &mut impl FnMut(NodeMessage),
) {
    let now = io.now_us();
    self.last_heard_us = Some(now);
    match message {
        HostMessage::Describe => {
            out(self.hello(now));
            self.report_all(now, out);
        }
        HostMessage::Heartbeat { .. } => {}
        HostMessage::Write { seq, point, value } => {
            let refused = self.write(point, value, now, io, out).err();
            out(NodeMessage::Ack { seq, refused });
        }
    }
}

/// A write, checked against the node's rules before it touches a pin.
fn write(
    &mut self,
    point: Point,
    value: Value,
    now: u64,
    io: &mut impl NodeIo,
    out: &mut impl FnMut(NodeMessage),
) -> Result<(), Refusal> {
    if usize::from(point.0) >= POINTS.len() {
        return Err(Refusal::UnknownPoint);
    }
    if point != RELAY {
        return Err(Refusal::NotWritable);
    }
    let Value::Bool(on) = value else {
        return Err(Refusal::WrongType);
    };
    if on && !self.relay_on {
        // Switching off is always allowed; switching on must pass the
        // rules. This message is itself a heartbeat, so check them now.
        if self.check_interlocks(now) != Interlock::None {
            return Err(Refusal::Interlocked);
        }
        let last = self.relay_switched_on_us;
        if last.is_some_and(|t| now - t < self.limits.relay_min_interval_us) {
            return Err(Refusal::TooSoon);
        }
    }
    self.relay_wanted = on;
    if on != self.relay_on {
        self.switch_relay(on, now, io, out);
    }
    Ok(())
}
```

Switching off is always allowed; switching on passes the interlocks and a rate limit
that protects the relay's contacts.

### Debouncing, and the time of an edge

A light barrier's output chatters for a few milliseconds when a part's ragged edge
crosses the beam, as a mechanical switch bounces. The node accepts a new level only
once it has held for 10 ms, and dates the change to when that level began: when the
chatter stopped, at most a few milliseconds after the beam was broken:

```rust
/// Accepts a new level of a bouncing input only once it has held for a
/// while, and remembers when it started: when the bouncing stopped, a few
/// milliseconds after the input really changed.
#[derive(Clone, Copy, Debug)]
pub struct Debouncer {
    stable: bool,
    candidate: bool,
    since_us: u64,
}

impl Debouncer {
    pub const fn new(level: bool) -> Self {
        Self {
            stable: level,
            candidate: level,
            since_us: 0,
        }
    }

    /// Feeds one raw sample. Returns the time the new level started when the
    /// debounced level changes.
    pub fn update(&mut self, raw: bool, now_us: u64, hold_us: u64) -> Option<u64> {
        if raw != self.candidate {
            self.candidate = raw;
            self.since_us = now_us;
        }
        if self.candidate != self.stable && now_us - self.since_us >= hold_us {
            self.stable = self.candidate;
            return Some(self.since_us);
        }
        None
    }

    pub fn level(&self) -> bool {
        self.stable
    }
}
```

Dating an edge back has a subtle cost. While the debouncer waits, the node may send
another reading stamped with the current time, and the edge, sent 10 ms later with an
earlier time, would step back. Chapter 6's `DeviceClock` takes a device time that
steps back for a restart. So the node's `report` keeps one rule: it never stamps a
time earlier than one it already sent (`at_us.max(self.last_at_us)`).

The logic's tests run on your computer, with a scripted bench:

```sh
cargo test -p ch14-node-logic
```

```text
test tests::a_bouncing_barrier_counts_one_part_dated_to_when_it_settled ... ok
test tests::over_temperature_drops_the_relay_and_refuses_it_until_cool ... ok
test tests::the_relay_needs_a_living_application_and_a_good_sensor ... ok
test tests::stamps_never_go_back_and_every_point_is_refreshed ... ok
test tests::writes_are_checked_before_they_touch_a_pin ... ok
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; ...
```

## One message crate

The message types live in `twin2-messages`. The serial build has no allocator, and the
radio builds have one only for their drivers, so names and lists are `heapless`
strings and vectors with a capacity fixed in their type:

```rust
/// A node's name, such as `bench-1`: up to 16 bytes, stored inline.
pub type NodeName = String<16>;

/// A point's name, such as `barrier`: up to 12 bytes, stored inline.
pub type PointName = String<12>;

/// The most points (inputs and outputs) a node may declare.
pub const MAX_POINTS: usize = 8;
```

```rust
/// One of a node's inputs or outputs: its index in the node's [`Hello`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Point(pub u8);

/// A raw value, as the node measures or drives it: a bit, or an integer
/// that the application's tag map scales (a temperature in thousandths of a
/// degree, as the sensor's driver delivers it). An integer stays exact, is
/// short on the wire, and can be compared for equality, which a float
/// cannot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Int(i32),
}

/// What the node itself thinks of a value: a failed sensor read is `Bad`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Good,
    Uncertain,
    Bad,
}
```

A value is a bit or an integer. The node sends a temperature in thousandths of a
degree, as the sensor's driver delivers it, and the tag map scales it, as Chapter 6
scaled the oven's tenths: an integer stays exact, takes two or three bytes on the wire
where an `f32` always takes four, and compares exactly (`Value` derives `Eq`, which a
float could not). What the node sends, and what it accepts:

```rust
/// What a node sends. (Every value of this enum is as large as a `Hello`;
/// without an allocator it cannot be boxed, so channels of them stay short.)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum NodeMessage {
    /// Who the node is: sent at boot and whenever the application asks.
    Hello(Hello),
    /// A value of one point, stamped with the node's clock.
    Reading(Reading),
    /// The answer to a [`HostMessage::Write`]: done, or refused and why.
    Ack { seq: u64, refused: Option<Refusal> },
}

/// One measurement or one output's state, with the node's time: microseconds
/// since the node booted.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub point: Point,
    pub value: Value,
    pub at_us: u64,
    pub quality: Quality,
}

/// A node introduces itself: the protocol it speaks, its name, how long it
/// has been running, and its points (name, writable) in index order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hello {
    pub protocol: u16,
    pub node: NodeName,
    pub uptime_us: u64,
    pub points: Vec<PointInfo, MAX_POINTS>,
}
```

```rust
/// What the application sends.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum HostMessage {
    /// "Introduce yourself": the node answers with its [`Hello`] and the
    /// current value of every point.
    Describe,
    /// "The application is alive." A node that misses them puts its outputs
    /// into their safe state.
    Heartbeat { seq: u64 },
    /// Drive an output. The node answers with an `Ack` carrying `seq`.
    Write {
        seq: u64,
        point: Point,
        value: Value,
    },
}
```

These map one to one onto Chapter 6's device contract: a `Reading` becomes
`DeviceUpdate::Value`, an `Ack` an `Ack`, a `Hello` within a session `Restarted`, and
the device source's `Write` and `Heartbeat` the host messages of the same names.

### `postcard`, and what may change

The messages are encoded with `postcard`, which is compact and not self-describing. A
struct is its fields in order, with no names; an enum is a variant index followed by
its data; an integer is a *varint*, seven bits per byte, so a `u64` that holds a small
number costs one or two bytes; signed integers are zigzag-encoded first. A test pins
the exact bytes of one reading:

```rust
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
```

Because nothing on the wire names a field, both sides must use the same types, and the
crate's version says which. Its **major version is the protocol's version**, and every
node announces it in its `Hello`:

```rust
/// The protocol's version: this crate's major version. A change that a peer
/// built against the previous version could not decode is a new major
/// version; a node and the application compare it in [`Hello`].
pub const PROTOCOL: u16 = parse_u16(env!("CARGO_PKG_VERSION_MAJOR"));
```

The application refuses a node that speaks another version, with a clear error, rather
than decode its bytes as garbage. What counts as a new version follows from the
encoding. A variant added at the *end* of an enum keeps every old message valid; an old
peer fails only on the new variant, one message at a time, and skips it. Adding,
removing or reordering fields, or inserting a variant in the middle, changes the
meaning of existing bytes: a new major version, which the golden test catches if it
happens by accident. One cost of fixed-size types shows in memory: an enum is as large
as its largest variant, so every `NodeMessage` takes the room of a `Hello` with eight
point names, and the node's outbox has 16 slots rather than 32.

## Frames on a serial line

A serial line carries bytes, not messages. COBS (consistent overhead byte stuffing)
rewrites a message so that it contains no zero byte, at the cost of one byte per 254,
and a zero ends every frame. A receiver that starts in the middle of a stream, or loses
a byte, drops what it has at the next zero and is in step again. That matters on the
ESP32's USB port: before the firmware runs, the boot ROM and the bootloader can print
their own text on it, and a host that opens the port while the node is talking starts
in the middle of a frame.

`postcard` encodes into a COBS frame with `to_slice_cobs`, and its `accumulator`
module collects frames from bytes that arrive in pieces. The message crate wraps both:

```rust
/// Encodes one message as a COBS frame into `buf`, and returns the frame.
pub fn encode<'a, T: Serialize>(
    message: &T,
    buf: &'a mut [u8],
) -> Result<&'a [u8], postcard::Error> {
    postcard::to_slice_cobs(message, buf).map(|frame| &*frame)
}
```

The other direction is a `Deframer<T>`, which feeds whatever bytes arrived to the
accumulator and calls a closure once per complete frame, with the decoded message or a
`FrameError` (garbled, or longer than the buffer, in which case it skips to the next
zero). It holds at most one frame, in a fixed buffer, so it runs on the node too. The
node's serial link is two tasks, one per direction, on the chip's USB serial and JTAG
controller:

```rust
/// Bytes from the application, cut into frames, decoded, and queued for the
/// scan task. A frame that does not decode is dropped; the next zero byte
/// puts the reader back in step.
#[embassy_executor::task]
async fn receive_task(mut rx: UsbSerialJtagRx<'static, Async>) {
    let mut deframer = Deframer::<HostMessage>::new();
    let mut bytes = [0u8; 64];
    loop {
        // An async read has no timeout, so it never fails.
        let Ok(n) = rx.read_async(&mut bytes).await else {
            continue;
        };
        deframer.feed(&bytes[..n], |decoded| match decoded {
            Ok(message) => {
                if INBOX.try_send(message).is_err() {
                    warn!("inbox full: message dropped");
                }
            }
            Err(error) => warn!("bad frame: {error:?}"),
        });
    }
}
```

```rust
/// Messages for the application, one COBS frame each. A zero goes first: it
/// ends whatever the boot ROM printed on this port before the firmware ran.
#[embassy_executor::task]
async fn send_task(mut tx: UsbSerialJtagTx<'static, Async>) {
    let _ = tx.write_all(&[0]).await;
    let mut buf = [0u8; MAX_FRAME];
    loop {
        let message = OUTBOX.receive().await;
        match frame::encode(&message, &mut buf) {
            Ok(frame) => {
                // Waits while no one reads the port; the scan task does not.
                // A write only fills the port's buffer: the flush sends it.
                let _ = tx.write_all(frame).await;
                let _ = tx.flush_async().await;
            }
            Err(error) => warn!("cannot encode {message:?}: {error:?}"),
        }
    }
}
```

The node's first byte is a zero, which ends whatever came before, once the host has read
what came before. The controller's buffer holds 64 bytes, and the boot ROM's text can
still fill it when no program has opened the port; `esp-hal`'s asynchronous write waits
for room, so the zero waits until the host has taken that text. (Up to `esp-hal` 1.2.2,
the write did not wait, issue #6587, and on a board the zero was lost: the node's first
frame arrived glued to the bootloader's last line. 1.3.0 has the fix, #6630.) A write
only fills the buffer, though. The controller sends a packet when the buffer is full,
or when the firmware says the data is complete, which is what `flush_async` does,
waiting until the host has taken it; so the send task flushes after every frame.
Without that, since `esp-hal` 1.3, a frame waits in the buffer for the next ones to fill
it, and in the emulator below the node's messages came out up to a second late. A host
that opens the port after the node booted can get two `Hello`s, the boot's and the answer to `Describe`; the device source takes
the second as a restart and learns the clock's offset again, which costs nothing that
early. (On macOS, the `serialport` crate empties the port's buffers as it opens it,
which drops what the node sent before, if it has arrived by then.) The log must not
share the port, since text in the middle of a frame costs that frame: the feature
`serial` selects `esp-println`'s `uart` output, and the log goes to UART0, which the
DevKitC-1 wires to its second USB port. On a board with one port, turn the log off
(`esp-println`'s `no-op`), or send log lines as messages of their own.

### The node on your computer

`examples/ch14_node_sim.rs` runs the node's logic against the simulated bench, in
simulated time, with a scripted application: heartbeats every 250 ms except between 5
and 7 s, and three writes to the relay. At 8 s the heater's thermostat fails, and the
plate heats toward 90 °C:

```rust
let mut io = SimIo::new(SEED);
let mut node = Node::new("bench-1", LIMITS);
let mut story = Story::default();
let mut sent = Vec::new();
for step in 0..=END_US / STEP_US {
    let t_us = step * STEP_US;
    io.advance(t_us);
    if t_us == 8_000_000 {
        io.bench.runaway = true;
        println!("{:7.3}  bench: the heater's thermostat fails", secs(t_us));
    }
    for message in application(t_us) {
        if let HostMessage::Write { seq, value, .. } = message {
            println!("{:7.3}  app:   write {seq}: relay := {value:?}", secs(t_us));
        }
        node.receive(message, &mut io, &mut |m| sent.push(m));
    }
    node.scan(&mut io, &mut |m| sent.push(m));
    for message in sent.drain(..) {
        story.tell(&message, t_us);
    }
}
println!("{:7.3}  done: {} parts counted", secs(END_US), node.parts());
```

```sh
cargo run -p ch14-esp32 --example ch14_node_sim
```

```text
  0.000  node:  hello, protocol 1, bench-1
         points: barrier parts temp humidity relay interlock
  0.000  node:  interlock: sensor fault
         frame: 0a 01 02 01 e0 d7 02 c0 84 3d 01 00 (12 bytes)
         decoded: point 2, Int(22000) at 1000000 us, Good
  1.000  node:  interlock: none
  1.500  app:   write 1: relay := Bool(true)
  1.500  node:  relay on at 22.0 degC
  1.500  node:  ack 1: done
  2.568  node:  part 1, the barrier settled at 2.558 s
  5.752  node:  interlock: no heartbeat
  5.752  node:  relay off at 31.9 degC
  7.000  node:  interlock: none
  7.500  app:   write 2: relay := Bool(true)
  7.500  node:  relay on at 31.9 degC
  7.500  node:  ack 2: done
  8.000  bench: the heater's thermostat fails
  8.410  node:  part 2, the barrier settled at 8.400 s
 11.710  node:  part 3, the barrier settled at 11.700 s
 12.816  node:  part 4, the barrier settled at 12.806 s
 14.000  node:  interlock: over temperature
 14.000  node:  relay off at 62.8 degC
 14.500  app:   write 3: relay := Bool(true)
 14.500  node:  ack 3: refused, Interlocked
 16.000  node:  interlock: none
 16.000  done: 4 parts counted
```

The node starts with the relay held off: it has no measurement yet. The first arrives
at 1 s, in a twelve-byte frame: a COBS code, the variant `Reading`, point 2, `Int`,
22000 and 1 000 000 as varints, another COBS code where the quality's zero was, and the
closing zero. Each part is reported 10 ms after the barrier's level settled, the
debounce time, but dated to the moment it settled, a few milliseconds after the beam
was broken. The last heartbeat before the gap arrives at 4.75 s, and one second later
the relay drops; when the heartbeats return, the interlock clears, but the relay stays
off until the application writes again. After the thermostat fails, the measurement at
14 s finds 62.8 °C: the relay drops, and the node refuses to switch it on until the
plate is below 55 °C.

## One driver, two boards

`embedded-hal` 1.0 defines traits for I²C, SPI, digital pins and delays. `esp-hal`
implements them on the ESP32, `linux-embedded-hal` on a Raspberry Pi (Chapter 16), and
a sensor driver written against the traits reads the same sensor on both. The
chapter's sensor is the Sensirion SHT40, sold on inexpensive breakout boards, read by
the `sht4x` crate, version 0.2.0, written for `embedded-hal` 1.0 and downloaded about
160,000 times in the last 90 days.

Drivers face one design question: Linux code calls the blocking traits, Embassy code
the async ones (`embedded-hal-async`). `sht4x` answers it with two types: `Sht4x` for
the blocking traits, and `Sht4xAsync`, behind its feature `embedded-hal-async`, with the
same methods as `async fn`s. The firmware uses `Sht4xAsync` with `esp-hal`'s async I²C
driver and `embassy_time::Delay`; Chapter 16 uses `Sht4x` with `linux-embedded-hal`'s
`I2cdev` and `Delay`. The traits pay off a third time on your computer: the simulated
node reads its temperature through the blocking `Sht4x`, from a simulated SHT40 on a
simulated I²C bus (`code/crates/ch14-esp32/src/sim/sht40.rs`):

```rust
impl i2c::I2c for SimSht40 {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Nack> {
        if address != Self::ADDRESS || !self.air.connected.get() {
            return Err(Nack);
        }
        for operation in operations {
            match operation {
                Operation::Write([Self::MEASURE_HIGH_PRECISION]) => {
                    self.measured = Some(self.measure());
                }
                Operation::Write(_) => return Err(Nack), // not simulated
                Operation::Read(buf) => {
                    let words = self.measured.take().ok_or(Nack)?;
                    let n = buf.len().min(words.len());
                    buf[..n].copy_from_slice(&words[..n]);
                }
            }
        }
        Ok(())
    }
}
```

The driver sends the command byte, waits, reads six bytes and checks both CRCs; the
simulated chip answers from the bench's temperature. A disconnected sensor does not
acknowledge its address, and the driver's error reaches the node as a `SensorFault`,
as a cut wire would.

## Three links to Bevy

| Link | On the node | In the application | Good for | Limits |
|---|---|---|---|---|
| USB serial | USB-Serial-JTAG, COBS frames | `tokio-serial` in a `twin2-io` driver | a bench, one node, development | a cable, one host |
| Wi-Fi and MQTT | `esp-radio`, `embassy-net`, `minimq` | `rumqttc`, through a broker | many nodes, the plant network | a network, a broker, power |
| Bluetooth LE | `esp-radio`, `trouble-host` | `btleplug` | battery nodes, a laptop nearby | range, 20-byte packets |

Every link ends in a `twin2-io` driver (Chapter 5) whose messages are Chapter 6's
`DeviceUpdate` and `DeviceCommand`, with one translation for all three, `NodeMap`. It
lives in `twin2-protocols` (`code/crates/twin2-protocols/src/node/`), with the drivers,
because the twin uses them too (the section "The twin, version 2"). A point's address
is the node's name and the point's, such as `bench-1/temp`, and the node's `Hello` says
which points exist:

```rust
impl NodeMap {
    /// A message from the node, for the device source. A `Hello` after the
    /// first means the node restarted; the caller replaces the map and
    /// reports `Restarted`, which resets the device clock.
    pub fn update(&self, message: NodeMessage) -> Option<DeviceUpdate> {
        match message {
            NodeMessage::Hello(_) => Some(DeviceUpdate::Restarted),
            NodeMessage::Ack { seq, refused } => Some(DeviceUpdate::Ack {
                seq,
                ok: refused.is_none(),
            }),
            NodeMessage::Reading(reading) => Some(DeviceUpdate::Value {
                address: self.address(reading.point)?,
                raw: match reading.value {
                    wire::Value::Bool(b) => Value::Bool(b),
                    wire::Value::Int(i) => Value::Number(f64::from(i)),
                },
                // Microseconds since boot: the device clock of Chapter 6.
                device_time_s: Some(reading.at_us as f64 / 1e6),
                quality: match reading.quality {
                    wire::Quality::Good => Quality::Good,
                    wire::Quality::Uncertain => Quality::Uncertain(Cause::Device),
                    wire::Quality::Bad => Quality::Bad(Cause::Device),
                },
            }),
        }
    }
}
```

The tag map, `assets/bench.tags.csv`, gives the readings their scale, period and
limits:

```text
tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
bench.barrier,Bench,sensor,bool,bench-1/barrier,,,1,,,,
bench.parts,Bench,sensor,count,bench-1/parts,,,1,,,,
bench.temp,Bench,sensor,degC,bench-1/temp,0.001,,1,,0.5,,55
bench.humidity,Bench,sensor,%RH,bench-1/humidity,0.001,,1,,,,
bench.relay,Bench,actuator,bool,bench-1/relay,,,1,1,,,
bench.interlock,Bench,sensor,code,bench-1/interlock,,,1,,,,
```

Every point has a period of one second, the node's refresh, so silence makes any of
them stale. The application's alarm at 55 °C sits below the node's interlock at 60 °C:
the application warns, the node acts.

### USB serial

The ESP32-S3 has a USB serial and JTAG controller of its own (so do the C3, C6 and S31),
wired on the DevKitC-1 to its port marked USB: one cable flashes the chip, carries its
data, and powers it. To the computer it is a serial port (`/dev/cu.usbmodem...` on
macOS, `/dev/ttyACM0` on Linux, `COM3` on Windows) whose name may change when the cable
is plugged in again. The driver, `SerialNode` (in `node/serial.rs`, behind
`twin2-protocols`' feature `serial`), therefore finds the port anew before every
connection, by Espressif's USB vendor and product IDs (`0x303a` and `0x1001`, the
numbers `espflash` looks for), or with a closure that the simulated node supplies.

For the port, the driver uses `tokio-serial`, which makes a serial port a tokio stream.
`bevy_serialport` 0.13 (for Bevy 0.20) wraps the same crate as a plugin with a runtime
of its own; it delivers raw chunks as `SerialData` messages and writes bytes with
`send_message`, so it could carry COBS frames, but it has no reconnection and no link
state, and every link of this volume goes through Chapter 5's supervisor. Connecting
means an answer, not an open port:

```rust
impl Driver for SerialNode {
    type In = DeviceUpdate;
    type Out = DeviceCommand;
    type Connection = Connection;

    /// Opens the port, asks the node to introduce itself, and waits for its
    /// `Hello`: a link is up when the node has answered, not when a port
    /// opened. Whatever the port held from before is skipped.
    async fn connect(&mut self) -> Result<Connection, DriverError> {
        let path = (self.find)()?;
        let mut port = tokio_serial::new(&path, self.baud).open_native_async()?;
        send(&mut port, &HostMessage::Describe).await?;
        let mut deframer = Deframer::new();
        let mut received = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let n = timeout_at(deadline, port.read(&mut buf))
                .await
                .map_err(|_| "no Hello from the node")??;
            if n == 0 {
                return Err("end of stream".into());
            }
            deframer.feed(&buf[..n], |m| received.extend(m.ok()));
            let mut messages = received
                .drain(..)
                .skip_while(|m| !matches!(m, NodeMessage::Hello(_)));
            if let Some(NodeMessage::Hello(hello)) = messages.next() {
                let early = messages.collect();
                let map = NodeMap::from_hello(&hello)?;
                return Ok(Connection {
                    port,
                    map,
                    deframer,
                    early,
                });
            }
        }
    }
```

The driver asks the node to describe itself and waits for its `Hello`, whose protocol
version `NodeMap::from_hello` checks; the readings that arrive with it are kept. The
session then translates in both directions:

```rust
async fn run(
    &mut self,
    mut connection: Connection,
    session: &mut Session<DeviceUpdate, DeviceCommand>,
) -> Result<(), DriverError> {
    let mut map = connection.map;
    let mut received = std::mem::take(&mut connection.early);
    let mut buf = [0u8; 256];
    let mut deadline = Instant::now() + self.silence;
    let stopping = session.stopping();
    tokio::pin!(stopping);
    loop {
        for message in received.drain(..) {
            if let NodeMessage::Hello(hello) = &message {
                map = NodeMap::from_hello(hello)?; // the node restarted
            }
            if let Some(update) = map.update(message) {
                session.send(update).await?;
            }
        }
        tokio::select! {
            read = connection.port.read(&mut buf) => {
                let n = read?;
                if n == 0 {
                    return Err("end of stream".into());
                }
                deadline = Instant::now() + self.silence;
                connection.deframer.feed(&buf[..n], |m| received.extend(m.ok()));
            }
            Some(command) = session.next_command() => match map.command(command) {
                Ok(message) => send(&mut connection.port, &message).await?,
                Err(refusal) => session.send(refusal).await?,
            },
            _ = sleep_until(deadline) => return Err("node silent".into()),
            _ = &mut stopping => return Ok(()),
        }
    }
}
```

The node refreshes every point each second, so three seconds of silence end the
session even if the port is still there. Two details come from the operating system.
The driver never flushes, because flushing a serial port waits until the bytes have
left (`tcdrain`) and blocks a thread. And a pseudo-terminal on macOS refuses to have a
baud rate set (`Not a typewriter`), so the simulated node's port is opened with a baud
rate of 0, which `serialport` leaves alone; a USB port ignores the baud rate anyway.

`examples/ch14_serial_node.rs` puts the pieces together like Chapter 6's device
example: a link with this driver and a writable device source, and the six signals of
the tag map, fed by it:

```rust
/// The link with this chapter's driver and a writable device source, and the
/// six signals of the bench's tag map, fed by that link.
fn setup(mut commands: Commands, port: Res<Port>) -> Result {
    let driver = match &*port {
        Port::Simulated(node) => SerialNode::new(node.find_port(), PTY_BAUD),
        Port::Emulated(node) => SerialNode::new(node.find_port(), PTY_BAUD),
        Port::Path(path) => SerialNode::at(path),
        Port::Pty(path) => {
            let path = path.clone();
            SerialNode::new(Box::new(move || Ok(path.clone())), PTY_BAUD)
        }
        Port::FirstEsp32 => SerialNode::first_esp32(),
    };
    let config = LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(1),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(500),
        ..default()
    };
    // Writing is explicit: heartbeats every 250 ms (the node gives up after
    // 1 s), at most one write per actuator every 500 ms.
    let link = commands
        .spawn_link("bench-1", driver, config)
        .insert(DeviceSource::writable(0.25, 0.5))
        .id();
    let bench = commands.spawn(Name::new("Bench")).id();
    let map = TagMap::new(&parse_tag_rows(BENCH_TAGS)?)?;
    let signals = spawn_signals(&mut commands, &map, |_| Some(bench), link)?;
    let relay = signals[4];
    commands.insert_resource(Bench {
        link,
        signals,
        relay,
    });
    Ok(())
}
```

Without options, the node is the simulated one, on a pseudo-terminal, on a thread and
a clock of its own. The operator switches the relay on, looks at the readings, presses
the node's reset button, and sends the command again:

```sh
cargo run -p ch14-esp32 --example ch14_serial_node
```

```text
 0.01  link bench-1: Connecting -> Connected
 0.99  bench.temp: bad (device) -> good
 0.99  bench.humidity: bad (device) -> good
 1.51  app: relay on
 1.51  bench.relay command 1: pending -> sent
 1.52  node: relay on
 1.52  bench.relay command 1: sent -> acknowledged
 1.52  bench.relay command 1: acknowledged -> confirmed
 3.01  app: application time = node time -0.014 s
         bench.barrier     false bool  at  2.99 s, arrived  3.00 s, good
         bench.parts           1 count at  2.99 s, arrived  3.00 s, good
         bench.temp        26.73 degC  at  2.99 s, arrived  3.00 s, good
         bench.humidity    37.23 %RH   at  2.99 s, arrived  3.00 s, good
         bench.relay        true bool  at  2.99 s, arrived  3.00 s, good
         bench.interlock       0 code  at  2.99 s, arrived  3.00 s, good
 3.50  app: (someone presses the node's reset button)
 3.51  node: reset: a new boot, relay off
 3.51  bench.temp: good -> bad (device)
 3.51  bench.humidity: good -> bad (device)
 3.51  bench.relay feedback is now false, but the command says true
 3.99  bench.temp: bad (device) -> good
 3.99  bench.humidity: bad (device) -> good
 5.01  app: application time = node time +3.503 s
 5.01  app: relay on, again
 5.01  bench.relay command 2: pending -> sent
 5.02  node: relay on
 5.02  bench.relay command 2: sent -> acknowledged
 5.02  bench.relay command 2: acknowledged -> confirmed
parts counted by the node since its reset: 0
```

The example runs in real time, on threads, so its times and offsets vary by a few
milliseconds from run to run. The lines that start with `node:` come from the simulated
node and carry its own time, a few milliseconds ahead of the application's. The temperature starts as `bad
(device)`: the node reports it bad until its first measurement, and the device source
passes the node's quality through.

**Device time.** The node stamps every reading with microseconds since its boot, the
driver turns them into seconds, and Chapter 6's `DeviceClock` maps them onto the
application's timeline. At 3 s, application time is node time minus 14 ms (the node
booted first), and every reading is dated about 10 ms before it arrived, one turn of
the application's 10 ms loop.

**A restart.** The reset gives the node a new boot and a new clock. This port survives
the reset, as on boards whose port is a separate USB-to-UART chip, so the node's
spontaneous `Hello` arrives within the session, as `Restarted`, and the clock is
learned again: the offset is now 3.5 s. The node came back in its defined state, and
the relay's feedback contradicts a command confirmed long ago. Sending it again is the
application's decision (Chapter 6's rule), made at 5 s, once the node has a
measurement again; before that, the node would have refused. On the chip's own USB
port, a reset makes the port disappear instead: the session ends, and the device source
sends its commands again by itself after the reconnect.

> [!NOTE]
> **Not yet run with the sensor and relay wired:** the serial firmware has run on an
> ESP32-S3-DevKitC-1 for this book, but without the SHT40 and the relay module. Wired
> as in the pin table, `cargo run -p ch14-esp32 --example ch14_serial_node -- --usb`
> runs the same session with real readings, and shows the delay between "at" and
> "arrived" on the board.

### Wi-Fi and MQTT

Over Wi-Fi the node needs three more pieces: the station itself (`esp-radio`), a TCP/IP
stack (`embassy-net`, with DHCP) and an MQTT client. Two `no_std` MQTT clients without
an allocator exist, and the node speaks MQTT 5 with either, so the broker must too
(Mosquitto does, and so does `rumqttd`):

- **`rust-mqtt`** 0.6 implements the whole MQTT 5 specification, and no older
  version, as explicit, cancel-safe primitives, and leaves connection management,
  keepalive loops and retries to you, by design.
- **`minimq`** 0.13.5 manages one session over caller-provided buffers: keepalive,
  QoS handshakes and in-flight replay stay inside the client; connecting the transport
  and deciding when to reconnect stay outside. Since 0.13.6 (20 November 2026) a
  session can also speak MQTT 3.1.1 (`ConfigBuilder::protocol`), for a broker that
  offers nothing newer; MQTT 5 stays the default.

A node needs one session, a handful of topics and a last will, and session
management it does not write cannot be wrong, so the chapter uses `minimq`, released
four days before this chapter was written. It needs no allocator and runs over any
`embedded-io-async` byte stream.

The topics follow `twin2_messages::topics`:

```text
plant/status/<node>       node -> app   "online", or "offline" (its last will); retained
plant/heartbeat/<app>     app -> nodes  a counter, as text
plant/<node>/<point>      node -> app   NodeMessage::Reading of that point
plant/<node>/<point>/set  app -> node   HostMessage::Write to that point
plant/<node>/hello        node -> app   NodeMessage::Hello; retained
plant/<node>/ack          node -> app   NodeMessage::Ack
plant/<node>/describe     app -> node   HostMessage::Describe
```

One topic per point lets any MQTT tool watch one signal, and the broker's access
control decide who may write which point. Status and heartbeat follow the conventions
Chapter 13 uses for every participant: a retained status with a last will, and a
heartbeat from each application that writes, which the node watches. The payloads are
the serial line's `postcard` messages without COBS, since MQTT keeps message
boundaries itself; the status and the heartbeat are text, for any MQTT tool to show.

The session lives in `ch14-node-logic`, so that the firmware and the simulated node run
the same code:

```rust
/// The node's MQTT session: its client id is its name, and its last will,
/// which the broker publishes when the node vanishes, is `offline` on its
/// status topic, retained so that later subscribers see it too. The session
/// lives across connections, in the two buffers it is given.
pub fn session<'a>(node: &str, rx: &'a mut [u8], tx: &'a mut [u8]) -> Session<'a> {
    let will = Will::new(&topics::status(node), topics::OFFLINE.as_bytes(), &[])
        .expect("the status topic is short")
        .retained();
    let config = ConfigBuilder::new(Buffers::new(rx, tx))
        .client_id(node)
        .and_then(|config| config.will(will))
        .expect("the node's name is short")
        .keepalive_interval(KEEPALIVE_S);
    Session::new(config)
}
```

The *last will* is the important line. The broker publishes it on the node's behalf
when the node vanishes without saying goodbye: at once when its TCP connection breaks,
or 1.5 keepalive periods (7.5 s) after the node falls silent. Retained, it tells late
subscribers too that the node is gone. Serving one connection moves messages both ways
until the connection fails:

```rust
/// Runs one connection to the broker: subscribes to the node's commands and
/// its application's heartbeat, announces the node, and then moves messages
/// between the broker and the node's two channels until the connection
/// fails. Call it again with a new connection.
pub async fn serve<IO: Io, M: RawMutex, const I: usize, const O: usize>(
    session: &mut Session<'_>,
    io: IO,
    node: &str,
    app: &str,
    inbox: &Channel<M, HostMessage, I>,
    outbox: &Channel<M, NodeMessage, O>,
) -> Result<(), Ended> {
    let mut connection = session.connect(io).await.map_err(|_| Ended::Connection)?;
    let (sets, beat, describe) = (
        topics::all_sets(node),
        topics::heartbeat(app),
        topics::describe(node),
    );
    let filters = [
        TopicFilter::new(&sets),
        TopicFilter::new(&beat),
        TopicFilter::new(&describe),
    ];
    let status = topics::status(node);
    let online = Publication::text(&status, topics::ONLINE).retain();
    connection
        .subscribe(&filters, &[])
        .await
        .map_err(|_| Ended::Connection)?;
    connection
        .publish(online)
        .await
        .map_err(|_| Ended::Connection)?;
    // The Hello and every value, as after a Describe on the serial link.
    let _ = inbox.try_send(HostMessage::Describe);
    loop {
        // Whichever comes first: a message from the broker, or one to send.
        let event = match select(connection.recv(), outbox.receive()).await {
            Either::First(Ok(publish)) => {
                Event::Received(command(node, app, publish.topic(), publish.payload()))
            }
            Either::First(Err(_)) => return Err(Ended::Connection),
            Either::Second(message) => Event::Send(message),
        };
        match event {
            Event::Received(Some(message)) => {
                let _ = inbox.try_send(message);
            }
            Event::Received(None) => {} // not for this node, or malformed
            Event::Send(message) => {
                let (topic, retain) = topic_of(node, &message);
                let mut payload = [0u8; 192];
                let Ok(bytes) = postcard::to_slice(&message, &mut payload) else {
                    continue;
                };
                let mut publication = Publication::bytes(&topic, bytes);
                if retain {
                    publication = publication.retain();
                }
                connection
                    .publish(publication)
                    .await
                    .map_err(|_| Ended::Connection)?;
            }
        }
    }
}
```

`select` waits for whichever comes first, a message from the broker or one to send;
`minimq`'s `recv` is cancel-safe, so the losing branch loses nothing. On the board, the
firmware adds the Wi-Fi station and a socket, in `link_mqtt.rs`:

```rust
/// Waits for an address, connects a socket to the broker, and serves the
/// MQTT session on it; after a failure, tries again.
#[embassy_executor::task]
async fn mqtt_task(stack: Stack<'static>) {
    let broker: Ipv4Address = BROKER.parse().expect("MQTT_BROKER is an IPv4 address");
    let (mut rx, mut tx) = ([0u8; 512], [0u8; 1024]);
    let mut session = mqtt::session(NODE_NAME, &mut rx, &mut tx);
    let (mut socket_rx, mut socket_tx) = ([0u8; 1024], [0u8; 1024]);
    loop {
        stack.wait_config_up().await;
        let mut socket = TcpSocket::new(stack, &mut socket_rx, &mut socket_tx);
        socket.set_timeout(Some(Duration::from_secs(15)));
        match socket.connect((broker, 1883)).await {
            Ok(()) => {
                info!("MQTT: connected to {broker}");
                let served =
                    mqtt::serve(&mut session, socket, NODE_NAME, APP, &INBOX, &OUTBOX);
                if let Err(ended) = served.await {
                    warn!("MQTT: {ended:?}");
                }
            }
            Err(error) => warn!("MQTT: cannot reach the broker: {error:?}"),
        }
        Timer::after(Duration::from_secs(2)).await;
    }
}
```

The network's name and password and the broker's address are compiled in from
environment variables, and MQTT runs without TLS. `embedded-tls` 0.19 is a TLS 1.3
client for `no_std`, but without `std` it checks a server's certificate only against
one CA certificate compiled in (its `webpki` verifier needs `std`), and it wants two
16 KB record buffers. The chapter assumes the usual alternative: a separate network
segment for the nodes and their broker.

The application's side, `MqttNode` (in `twin2-protocols`' `node/mqtt.rs`), is a small
`rumqttc` driver with Chapter 13's `Topics` (root `plant`): it connects with a last
will of its own, subscribes to the node's topics, asks the node to describe itself,
and ends the link when the node's status says `offline`. `examples/ch14_mqtt_node.rs`
runs a broker in the process (`rumqttd`), the simulated node with the firmware's MQTT
session over a TCP socket, and the driver behind the device source. At 3 s the node's
network cable is pulled:

```sh
cargo run -p ch14-esp32 --example ch14_mqtt_node
```

```text
 0.01  link: Connecting -> Connected
 1.00  bench.temp: bad (device) -> good
 1.50  app: relay on
 1.50  bench.relay command 1: pending -> sent
 1.52  node: relay on
 1.51  bench.relay command 1: sent -> acknowledged
 1.51  bench.relay command 1: acknowledged -> confirmed
 3.00  bench: the node's network cable is pulled
 3.02  link: Connected -> Reconnecting: bench-1 is offline (its last will)
 3.02  bench.temp: good -> uncertain (link down)
 3.84  node: relay off: no heartbeat
 4.52  link: Reconnecting -> Lost: bench-1 is offline
 4.52  bench.temp: uncertain (link down) -> bad (link lost)
 5.01  bench: the cable is back
 5.24  link: Lost -> Connected
 5.24  bench.temp: bad (link lost) -> good
 5.24  bench.relay command 2: pending -> sent
 5.26  node: relay on
 5.25  bench.relay command 2: sent -> acknowledged
 5.25  bench.relay command 2: acknowledged -> confirmed
```

As before, the times vary by a few milliseconds from run to run. The broker announces
the node's last will about 20 ms after the cable is pulled, and the
application lowers the readings at once, although its own connection to the broker is
fine: a last will tells a subscriber about the publisher behind the broker. (The
simulation closes the node's socket, so the broker notices at once; a node that loses
its Wi-Fi sends nothing, and the will follows 7.5 s later.) The node, without
heartbeats, drops the relay within a second. When the cable is back, the node publishes
`online`, the link reconnects, and the device source sends the command again.

On a board, the Wi-Fi build is flashed with the network and the broker compiled in,
Mosquitto 2 runs on a Mac on the same network, and `mosquitto_sub` prints every
message under `plant/` with its payload in hex, since most payloads are binary. The
subscription was started first, and the board then reset:

```sh
WIFI_SSID=... WIFI_PASSWORD=... MQTT_BROKER=192.168.8.32 \
    cargo run --release --no-default-features --features mqtt
mosquitto_sub -h 192.168.8.32 -t 'plant/#' -F '%t %x'
```

```text
...
plant/status/bench-1 6f66666c696e65
plant/status/bench-1 6f6e6c696e65
plant/bench-1/hello 00010762656e63682d31c9c2100607626172726965720005706172747300...
plant/bench-1/barrier 01000000c9c21000
plant/bench-1/parts 01010100c9c21000
plant/bench-1/temp 01020100c9c21002
plant/bench-1/humidity 01030100c9c21002
plant/bench-1/relay 01040000c9c21000
plant/bench-1/interlock 01050102c9c21000
...
plant/bench-1/barrier 01000000b181bc0300
plant/bench-1/parts 01010100b181bc0300
...
```

After the previous session's messages, the first line is that boot's last will,
`offline` in ASCII: the reset cut the node off without a word, and the broker published
the will 7.5 s later, when the keepalive ran out. The next is the new session's
`online`, then the retained
`Hello` (shortened here), and then the readings, each the serial line's `postcard`
message without the frame: `01` a reading, `02` point 2, the temperature, `01 00`
`Int(0)`, `c9 c2 10` the node's time as a variable-length integer, 270,665 µs, and
`02` its quality, `Bad`, since nothing is wired to the board. The interlock says 1,
no heartbeat, as no application is running. The first readings are stamped 0.3 s
and 1.3 s, although the node took about 7 s to get online: they waited in the
outbox, which holds 16 messages, and the scan task dropped the rest while the outbox
was full. The next reading, stamped 7.3 s, is the current one, and from then on the
broker receives eight messages a second. The node's log, on the chip's USB port,
shows how it got there (the network's name and the access point's address are
left out):

```text
INFO - IPv4: DOWN
INFO - bench-1: up at 270239 us
WARN - Wi-Fi: Failed(DisconnectedInfo { ssid: "...", bssid: [...], reason: AuthenticationExpired, rssi: -55 })
INFO - link_up = true
INFO - IPv4: DOWN
INFO - Wi-Fi: connected to ...
INFO - MQTT: connected to 192.168.8.32
```

The first attempt to join failed on every boot with this access point, its
authentication timing out; the Wi-Fi task waits two seconds and tries again, and the
second attempt succeeds. (The node is up later than the serial build, after 270 ms,
because the radio starts first.) The `IPv4` and `link_up` lines come from
`embassy-net`, which logs a lost address at its info level and a new one only at
debug, so the address that DHCP hands out does not show. The station and the broker in
this run share a home network, without TLS; a plant gives them a segment of their own,
as said above.

### Bluetooth LE

Bluetooth LE organizes data as a GATT server: *services*, identified by UUIDs, contain
*characteristics*, values that a client (the *central*) can read, write, or subscribe
to, in which case the server *notifies* it of every new value. The node is the server,
a *peripheral*, with one service of its own:

```rust
/// The node's GATT server: one service.
#[gatt_server]
struct Server {
    node: NodeService,
}

/// The UUIDs are the book's own (random, 128 bits): no standard service
/// carries these messages.
#[gatt_service(uuid = "8a2b1000-1d5e-4c86-9b1a-2f6c3e5d7a01")]
struct NodeService {
    #[characteristic(uuid = "8a2b1001-1d5e-4c86-9b1a-2f6c3e5d7a01", read)]
    hello: Vec<u8, 192>,
    #[characteristic(uuid = "8a2b1002-1d5e-4c86-9b1a-2f6c3e5d7a01", notify)]
    messages: Vec<u8, 20>,
    #[characteristic(uuid = "8a2b1003-1d5e-4c86-9b1a-2f6c3e5d7a01", write)]
    commands: Vec<u8, 20>,
}
```

The `Hello`, with its point names, is too long for one notification, so it is read.
The other messages are notified, one per notification, and fit in 20 bytes, the payload
of a packet before the two sides negotiate a larger one; a test in `twin2-messages`
checks that even the largest reading, acknowledgment and command fit. Standard
services exist for some of this, such as Environmental Sensing with its Temperature
characteristic, which generic apps display; the chapter keeps its own messages so that
the three links carry the same ones.

On the ESP32, `esp-radio` provides the Bluetooth controller as a byte stream of HCI
packets, the standard interface between a controller and a host stack, and
`trouble-host` is the host. The firmware's `ble_task` (in `link_ble.rs`) builds the
stack, advertises the node's name and service, accepts a connection, and then runs two loops until
the central leaves: one turns writes to `commands` into messages for the scan task,
the other turns the outbox into notifications. On each new connection, the node drops
the messages that waited in the outbox and describes itself afresh.

On the application's side, `btleplug` is the central. `examples/ch14_ble_node.rs` scans
for the node's service, connects, reads the `Hello`, subscribes to the messages, and
writes heartbeats and a command, with the same `NodeMap` as the other links:

```rust
let node = find_node(Duration::from_secs(10)).await?;
node.connect().await?;
node.discover_services().await?;
let characteristic = |uuid| {
    let all = node.characteristics();
    all.into_iter()
        .find(|c| c.uuid == uuid)
        .ok_or("missing characteristic")
};
let (hello, messages, commands) = (
    characteristic(HELLO)?,
    characteristic(MESSAGES)?,
    characteristic(COMMANDS)?,
);
// The Hello is too long for one notification: it is read.
let NodeMessage::Hello(hello) = postcard::from_bytes(&node.read(&hello).await?)?
else {
    return Err("not a Hello".into());
};
let map = NodeMap::from_hello(&hello)?;
println!(
    "{}: protocol {}, {} points",
    map.node,
    hello.protocol,
    hello.points.len()
);
node.subscribe(&messages).await?;
let mut notifications = node.notifications().await?;
```

The scan asks for the service, so the node's advertisement must carry its UUID, next
to the name: macOS reports only the peripherals that advertise the service a scan asks
for. A computer has no simulated Bluetooth radio, so the book's checks only build this
program (`// harness: build-only`); `btleplug` builds on macOS, on Windows, and on
Linux with BlueZ's D-Bus headers. Pairing and encryption (`trouble-host`'s `security`
feature) are left out, as is ESP-NOW, Espressif's connectionless protocol between
ESP32s.

Flashed to a DevKitC-1 with nothing wired to it, the Bluetooth build is found from a Mac
within a second:

```sh
cargo run -p ch14-esp32 --example ch14_ble_node
```

```text
bench-1: protocol 1, 6 points
bench-1/interlock         3 at   11.740 s (node time)
bench-1/temp              0 at   12.236 s (node time)
bench-1/humidity          0 at   12.236 s (node time)
bench-1/barrier    false at   12.238 s (node time)
bench-1/parts             0 at   12.238 s (node time)
bench-1/temp              0 at   12.238 s (node time)
bench-1/humidity          0 at   12.238 s (node time)
bench-1/relay      false at   12.238 s (node time)
bench-1/interlock         3 at   12.238 s (node time)
ack 1: false
...
```

Every point arrives each second, and the temperature and humidity twice, once from the
refresh and once from the sensor task. Without its SHT40, the node measures nothing:
temperature and humidity are 0, with a bad quality, and the interlock says 3, a sensor
fault, so the node refuses the relay (`ack 1: false`), as the section "The node keeps
itself safe" explains. With the sensor wired, the command is accepted.

## The node keeps itself safe

The chapter's rules, collected, as every chapter that writes to a device repeats them:

> [!CAUTION]
> **Writing to real actuators.**
>
> - **An explicit write mode.** The device source is read-only until writing is
>   enabled (`DeviceSource::writable`); the node, too, refuses writes that break its
>   rules (`Refusal::Interlocked`).
> - **Confirmation for operator commands.** A button that switches a real heater asks
>   first (the chapter's panel, on a simulated bench, does not), and shows the
>   command's state until the feedback confirms it.
> - **Rate limits,** on both sides: one write per actuator per 500 ms in the device
>   source, and the relay switched on at most once per 500 ms by the node.
> - **A heartbeat,** sent by the application every 250 ms and watched by the node,
>   which drops the relay after one second without it.
> - **A defined state on disconnect,** kept by the node itself: the relay off after a
>   lost heartbeat, an over-temperature or a sensor fault, off at boot, off after a
>   watchdog reset, and off before the firmware runs, thanks to the pull-down. Once
>   the node has dropped the relay, it stays off until the application asks again.

> [!WARNING]
> Safety functions never depend on this firmware either. Emergency stops, guards and
> the over-temperature cutout of a real heater are hardware: a thermal fuse, a safety
> relay, a certified controller. The node's interlocks keep the bench in a sensible
> state; they are not a safety function.

## Putting it together: the node panel

`examples/ch14_node_panel.rs` is Chapter 6's signal panel with the node as its source,
through the serial driver and the device source. Its top bar plays the bench: the
cable, the heartbeats, the sensor's wires, a heater that runs away, the relay's buttons
and the node's reset button.

One difference from Chapter 6 is the clock. Chapter 6's cell was a model stepped in
the application's virtual time; this node is a program of its own, and its readings
live on the wall clock. So the panel clears `SignalClock::follow_time` in its setup and
writes the clock itself:

```rust
/// Before `Acquire`: the signal layer's time is the wall clock's (`setup`
/// cleared `SignalClock::follow_time`), because the node's readings live on
/// it, not on the app's virtual time.
fn wall_clock(bench: Option<Res<Bench>>, mut clock: ResMut<SignalClock>) {
    if let Some(bench) = bench {
        clock.now_s = bench.started.elapsed().as_secs_f64();
    }
}
```

A scripted story runs on the application's time: the relay on at 1.5 s, the cable out
from 4 to 6.5 s, the heartbeats paused from 9 to 12 s.

```sh
cargo run -p ch14-esp32 --example ch14_node_panel
```

![The node panel at 14 s: the relay's command is still "true: confirmed" but its feedback is false; the events show the cable pulled and the link reconnecting, then lost, the command sent again after the reconnect, and the node dropping its relay while the heartbeats were paused. The temperature plot has a dashed uncertain stretch and a shaded bad span during the outage; the switches plot shows the interlock raised while the heartbeats were paused.](../images/screens/ch14_node_panel.png)

Read the event list from the bottom. The cable comes out at 4 s: the link reconnects,
the readings turn uncertain, and two seconds later, with the link lost, bad (a dashed
stretch and a shaded span in the plots). Meanwhile the node drops its relay a second
after the last heartbeat, but the application learns it only at 7.18 s, when the link
is back; it sends the command again, confirmed at 7.20 s. The heartbeats pause at 9 s,
and at 9.97 s the relay's feedback falls while the link stays up, as the `interlock`
point rises (the purple line). When the heartbeats resume, the interlock clears, but
the relay stays off while its command says `true: confirmed`, the discrepancy that
Chapter 6's first exercise turns into an alarm.

## Without a board

Everything in this chapter that needs no radio and no pin runs on your computer, in two
ways. The simulated node, in `code/crates/ch14-esp32/src/sim/`, runs the node's logic on
its own thread, every 2 ms, against a simulated bench: a belt that brings a part every
2.5 s on average, from a seeded random stream, with edges that bounce for 6 ms; a plate
that heats with a time constant of 8 s; and the simulated SHT40. Its `SimIo` implements
`NodeIo`, as the board does.

Its serial link is a pseudo-terminal pair (`serialport`'s `TTYPort::pair`): the node
holds one end, and the other end has a path, which the application opens like any
serial port. Pulling the cable closes the node's end, and the path disappears, as a USB
port's does. Its MQTT link runs the firmware's session, `minimq` included, over a tokio
socket: `embedded-io-adapters` turns tokio's streams into `embedded-io-async` ones, and
`embassy-time`'s `std` feature gives `minimq` a clock. `ch14_node_sim --serve` runs the
node in real time on a pseudo-terminal and prints its path, for `ch14_serial_node --pty
PATH` or your own tools.

### The firmware in an emulator

The simulated node runs the node's logic, compiled for your computer. What it leaves
untested is everything the board adds: the firmware's tasks and channels, `esp-hal`'s
drivers, the timers and interrupts that wake the tasks, the USB port, the build itself.
For those, the chapter runs the very image you would flash in **esp32sim**, an
open-source emulator of the ESP32 family written in Rust (MIT,
<https://github.com/mikroverk/esp32sim>). It boots the chip as silicon does, from the
mask ROM through the bootloader in the image to the application, instruction by
instruction, with models of the peripherals the firmware touches. The S3 is its most
complete chip.

esp32sim is not on crates.io, so the workspace takes its crates from GitHub, at the
tag of its release 0.5.0, of 23 December 2026. Firmware built with `esp-hal` needed
fixes to some of its models, which ESP-IDF firmware, its main test material, never
exercised: the reset values of the system timer and the timer groups, the timer groups'
prescaler and alarms, a status bit of the I²C controller, byte-wide access to the
radio's registers, and the coprocessor-enable register, which on a board is already
set when the application starts and which `esp-hal`'s interrupt entry relies on to
save the floating-point registers. They went upstream in October
and November 2026; 0.4.0, of November, had all but the last, and 0.5.0 is the first
release with all of them.

The emulator needs two files. One is the image of the whole flash, as `espflash`
writes it with `--merge`: bootloader, partition table and application, at their
addresses:

```sh
cd code/firmware
cargo build --release
espflash save-image --chip esp32s3 --merge \
    target/xtensa-esp32s3-none-elf/release/ch14-node node.bin
```

The other is the chip's mask ROM, which Espressif publishes as an ELF file in its
`esp-rom-elfs` releases (Apache-2.0). `emu::find_rom` looks where ESP-IDF installs
them, and in the directory that `ESP32SIM_ROM_DIR` names, as esp32sim's own command
line does:

```sh
curl -LO https://github.com/espressif/esp-rom-elfs/releases/download/\
20260528/esp-rom-elfs-20260528.tar.gz
mkdir esp-rom-elfs && tar -xzf esp-rom-elfs-20260528.tar.gz -C esp-rom-elfs
export ESP32SIM_ROM_DIR=$PWD/esp-rom-elfs
```

The chapter's crate wraps the emulated chip in `emu::Esp32s3` (in
`code/crates/ch14-esp32/src/emu/`): `power_on` loads the ROM and the image and starts
the core at its reset vector, `run_us` runs it for some microseconds of its own time,
booting it again whenever the firmware, its watchdog or the reset button resets it, and
the USB port, the log on UART0, the pins and the reset button are methods. On the
bench, the chip is wired as the board is:

```rust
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
```

The sensor is the simulated node's SHT40, not a second model of it. The emulator hands
an I²C device the bus one byte at a time, so a small adapter collects a write's bytes
and replays them as one transaction, and asks for the measurement when a read starts:

```rust
/// The emulator hands a device the bus one byte at a time; the simulated
/// chip answers whole transactions, as the `sht4x` driver makes them on the
/// computer. This collects the bytes of a write and replays them, and asks
/// for the measurement when a read starts.
struct SensorOnBus {
    chip: SimSht40,
    air: Air,
    command: Vec<u8>,
    answer: [u8; 6],
    next: usize,
}

impl I2cDevice for SensorOnBus {
    /// The address phase: a disconnected sensor does not acknowledge it.
    fn start(&mut self, read: bool) -> bool {
        if !self.air.connected.get() {
            return false;
        }
        if read {
            self.answer = [0xff; 6];
            self.next = 0;
            let mut read = [Operation::Read(&mut self.answer)];
            return self.chip.transaction(SimSht40::ADDRESS, &mut read).is_ok();
        }
        self.command.clear();
        true
    }

    fn write(&mut self, byte: u8) -> bool {
        self.command.push(byte);
        true
    }

    fn read(&mut self) -> u8 {
        let byte = self.answer.get(self.next).copied().unwrap_or(0xff);
        self.next += 1;
        byte
    }

    fn stop(&mut self) {
        if !self.command.is_empty() {
            let mut write = [Operation::Write(&self.command)];
            let _ = self.chip.transaction(SimSht40::ADDRESS, &mut write);
            self.command.clear();
        }
    }
}
```

`examples/ch14_emulated_node.rs` runs the image with `ch14_node_sim`'s script and tells
the same story. The application's messages go into the emulated USB port as COBS
frames, the node's come out of it, and the firmware's log comes from UART0:

```rust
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
```

```sh
cd ..      # back in code/
cargo run -p ch14-esp32 --example ch14_emulated_node -- firmware/node.bin
```

```text
  0.000  usb:   bytes before the first zero, dropped
  0.007  node:  hello, protocol 1, bench-1
         points: barrier parts temp humidity relay interlock
  0.007  node:  interlock: no heartbeat
  0.007  log:   WARN - Ignoring out-of-range RC_FAST_CLK frequency: 38400375 Hz
  0.007  log:   INFO - bench-1: up at 7171 us
  0.009  node:  interlock: sensor fault
         frame: 0a 01 02 01 e0 d7 02 b2 86 01 01 00 (12 bytes)
         decoded: point 2, Int(22000) at 17202 us, Good
  0.017  node:  interlock: none
  1.500  app:   write 1: relay := Bool(true)
  1.501  node:  relay on at 22.0 degC
  1.501  node:  ack 1: done
  2.569  node:  part 1, the barrier settled at 2.557 s
  5.751  node:  interlock: no heartbeat
  5.751  node:  relay off at 31.9 degC
  7.001  node:  interlock: none
  7.500  app:   write 2: relay := Bool(true)
  7.501  node:  relay on at 31.9 degC
  7.501  node:  ack 2: done
  8.000  bench: the heater's thermostat fails
  8.409  node:  part 2, the barrier settled at 8.399 s
 11.703  node:  part 3, the barrier settled at 11.691 s
 12.815  node:  part 4, the barrier settled at 12.803 s
 14.017  node:  interlock: over temperature
 14.017  node:  relay off at 62.8 degC
 14.500  app:   write 3: relay := Bool(true)
 14.501  node:  ack 3: refused, Interlocked
         (25 log lines from the boot ROM and the bootloader)
 16.000  done: 4 parts counted
```

The emulator runs on the chip's clock, not on the wall clock: the 16 seconds take about
two, and every run prints the same lines. The parts, the relay and the interlocks follow
the simulated node's within a few milliseconds: the bench is the same, seeded alike, and
a message needs a frame's way through the USB port and the next scan. (The node's own
times, such as when the barrier settled, count from its boot, 7 ms after power-on.) The
other differences come from the firmware. The bytes
before the first zero are the boot ROM's text on the USB port, which the deframer drops,
as the section "Frames on a serial line" said it would. The log's warning is the
emulator's: `esp-hal` 1.3 measures the chip's internal 17.5 MHz oscillator against the
crystal as it starts, esp32sim's answer is out of range, and `esp-hal` keeps the nominal
frequency; a board does not print it. The firmware's first scan, at
7 ms, comes before its receive task has read the heartbeat waiting in the port, so it
starts with no heartbeat and only then with a sensor fault; and the sensor task
measures at once, so the fault clears after 17 ms rather than after a second.

With `--serve`, the example runs the image in real time instead, on a thread of its
own, with the chip's USB port on a pseudo-terminal, for `ch14_serial_node --pty PATH`;
`ch14_serial_node --emulated firmware/node.bin` starts it in the same process. The
operator's script is unchanged, and this time the reset is the chip's own: the pins fall
low, the ROM and the bootloader run again, and the firmware's `Hello` arrives within
the session:

```text
 0.01  log:  WARN - Ignoring out-of-range RC_FAST_CLK frequency: 38400375 Hz
 0.01  log:  INFO - bench-1: up at 7171 us
 0.02  link bench-1: Connecting -> Connected
 0.02  bench.temp: bad (device) -> good
 0.02  bench.humidity: bad (device) -> good
 1.50  app: relay on
 1.50  bench.relay command 1: pending -> sent
 1.52  node: relay on
 1.51  bench.relay command 1: sent -> acknowledged
 1.51  bench.relay command 1: acknowledged -> confirmed
 3.00  app: application time = node time -0.008 s
         bench.barrier     false bool  at  3.00 s, arrived  3.00 s, good
         bench.parts           1 count at  3.00 s, arrived  3.00 s, good
         bench.temp        23.67 degC  at  3.00 s, arrived  3.00 s, good
         bench.humidity    42.09 %RH   at  3.00 s, arrived  3.00 s, good
         bench.relay        true bool  at  3.00 s, arrived  3.00 s, good
         bench.interlock       0 code  at  3.00 s, arrived  3.00 s, good
 3.51  app: (someone presses the node's reset button)
 3.52  node: relay off
 3.53  log:  WARN - Ignoring out-of-range RC_FAST_CLK frequency: 38400375 Hz
 3.53  log:  INFO - bench-1: up at 7171 us
 3.55  bench.temp: good -> bad (device)
 3.55  bench.humidity: good -> bad (device)
 3.55  bench.relay feedback is now false, but the command says true
 3.55  bench.temp: bad (device) -> good
 3.55  bench.humidity: bad (device) -> good
 5.00  app: application time = node time +3.513 s
 5.00  app: relay on, again
 5.00  bench.relay command 2: pending -> sent
 5.02  node: relay on
 5.02  bench.relay command 2: sent -> acknowledged
 5.02  bench.relay command 2: acknowledged -> confirmed
parts counted by the node since its reset: 0
```

An emulated chip shows that the firmware builds, boots, schedules its tasks, talks on
its USB port and drives its pins as the logic intends. It does not show the chip's
timing: the emulator counts instructions, not cache misses or flash wait states (the
node is up 7 ms after power-on there, 134 ms on the board), and the timer group's
watchdog, which the scan task feeds, never fires in it. Nor does it show
the radios: esp32sim's Wi-Fi and Bluetooth were developed with ESP-IDF's firmware, and
the chapter runs only the serial build in it; the Wi-Fi build's watchdog resets,
described with `main`, showed only on the board. And the wiring, the relay module and the
sensor's pull-ups remain the board's to prove.

## The twin, version 2

Chapter 17 gave the twin a shadow mode: a station whose `<station>.good_count` comes
from the plant instead of the simulation is compared with the model, part by part. A
recording can play the plant, and so can a device. This chapter's piece of the twin is
that device: a node on one station of the real line, which counts the good parts the
station finishes and measures when it works, and a way to connect it.

### The station node

The twin's node is simpler than the bench node. It measures only, so it has no outputs,
refuses every write, and keeps no safe state; its logic is `twin2-node-logic`, in the
firmware's workspace, with three points:

```rust
/// The node's points, in the order its `Hello` declares them. None is
/// writable.
pub const BARRIER: Point = Point(0);
pub const PARTS: Point = Point(1);
pub const BUSY: Point = Point(2);

/// `barrier`: a part interrupts the exit light barrier (bool);
/// `parts`: good parts counted since boot (int); `busy`: the machine's
/// "cycle running" contact is closed (bool).
pub const POINTS: [&str; 3] = ["barrier", "parts", "busy"];
```

```rust
/// The station node's inputs, as wired. The firmware reads two pins, the
/// simulation a simulated station, a test a script.
pub trait NodeIo {
    /// The node's clock: microseconds since boot.
    fn now_us(&self) -> u64;
    /// The exit light barrier: `true` while a part interrupts the beam.
    fn barrier(&mut self) -> bool;
    /// The machine's "cycle running" contact: `true` while it works.
    fn busy(&mut self) -> bool;
}
```

The light barrier sits on the station's good-part exit (scrap leaves by another chute),
and the machine's "cycle running" contact, a relay contact that most machine
controllers can spare, says when it works. Both are debounced and dated as on the bench
node, and a part is counted when it breaks the beam. The firmware, `twin2-node`, gives
the logic two pins (GPIO4 and GPIO10, switching to ground) and the serial or MQTT link
of the bench node:

```rust
/// Two inputs, both switching to ground with the internal pull-up: the exit
/// light barrier on GPIO4, the machine's "cycle running" contact on GPIO10.
struct StationIo {
    barrier: Input<'static>,
    busy: Input<'static>,
}

impl NodeIo for StationIo {
    fn now_us(&self) -> u64 {
        Instant::now().as_micros()
    }

    fn barrier(&mut self) -> bool {
        self.barrier.is_low()
    }

    fn busy(&mut self) -> bool {
        self.busy.is_low()
    }
}
```

```sh
cargo build --release -p twin2-node      # in code/firmware/; 114,976 bytes of flash
```

### Nodes as sources of the twin

The drivers of this chapter, `NodeMap`, `SerialNode` and `MqttNode`, moved into
`twin2-protocols` (module `node`), beside Chapter 13's clients. A node is a source like
any other: a `twin2-io` link with a `DeviceSource`, read-only here, since the twin's
commands belong to its simulation. Which signals it feeds, the tag map says, by address.
The plant `line1-node` is line 1 with three rows more in its tag map:

```text
tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
mill.spindle_temp,Mill,sensor,degC,ir:100,0.1,,1,,1,,70
mill.spindle_speed,Mill,sensor,rpm,ir:101,,,1,,,,
wash.tank_temp,Wash,sensor,degC,ir:102,0.1,,1,,1,50,
mill.good_count,Mill,sensor,count,line1-mill/parts,,,,,,,
mill.busy,Mill,sensor,bool,line1-mill/busy,,,,,,,
mill.exit_barrier,Mill,sensor,bool,line1-mill/barrier,,,,,,,
```

The Mill's standard `good_count` and `busy` now have the node's addresses, and
`mill.exit_barrier` is a signal that only the node feeds. Without a node, the
simulation feeds the first two as before, and `line1-node` runs exactly like `line1`
(the report of an eight-hour run is the same, line for line, but for the plant's name
and the wall time). With `twin2-headless --serve --node line1-mill@LINK`, the twin
connects the node and points every sensor whose address starts with `line1-mill/` at
the node's link, after the twin's signals are built and before they acquire, as
Chapter 17's replay does:

```rust
/// Points every sensor whose address is `<node>/<point>` at that node's
/// link, including the sensors of a rebuilt or loaded line. Actuators stay
/// with the simulation.
fn follow_nodes(
    mut commands: Commands,
    nodes: Res<TwinNodes>,
    signals: Query<(Entity, &Signal), Added<Signal>>,
) {
    for (entity, signal) in &signals {
        let node = signal.address.split_once('/').map(|(node, _)| node);
        let link = nodes
            .nodes
            .iter()
            .find(|n| Some(n.option.name.as_str()) == node)
            .map(|n| n.link);
        if let (SignalKind::Sensor, Some(link)) = (signal.kind, link) {
            commands.entity(entity).insert(FedBy(link));
        }
    }
}
```

`LINK` is `serial:PATH`, `usb` (the first ESP32 on USB), `pty:PATH`, `mqtt:HOST:PORT`
(topics under `plant`), or `sim`. A node runs on the wall clock, so the twin must too:
with a real node, the twin refuses any `--speed` but 1.

### A shadow run

`sim` is the station node of `twin2_protocols::node::sim`: the firmware's logic on a
simulated station, behind a pseudo-terminal and the real serial driver. Its station is
the Mill of Chapter 17's `line1-slow-mill`:

```rust
/// A station of the real line, simulated: its cycle (log-normal, with a
/// mean and a coefficient of variation), its scrap, and the seconds it
/// takes to load the next part and to let a finished one out.
#[derive(Clone, Debug)]
pub struct SimStation {
    pub mean_cycle_s: f64,
    pub cycle_cv: f64,
    pub scrap_rate: f64,
    pub load_s: f64,
    pub unload_s: f64,
}

impl Default for SimStation {
    /// The Mill of `line1-slow-mill`: 60 s, where the model says 55 s.
    fn default() -> Self {
        Self {
            mean_cycle_s: 60.0,
            cycle_cv: 0.20,
            scrap_rate: 0.01,
            load_s: 5.0,
            unload_s: 1.0,
        }
    }
}
```

Its clock runs at the twin's speed, so that half an hour of the line takes thirty
seconds and the two timelines still agree:

```sh
cargo run -p twin2-app --bin twin2-headless -- --plant line1-node --serve \
    --speed 60 --hours 0.5 --report --shadow --node line1-mill@sim \
    --record-signals shadow.mcap
```

```text
Node line1-mill: simulated here, on a pseudo-terminal
Line KPIs after 0.5 h
  output        31 good, 1 scrapped, 1 failures
...
Node line1-mill: Connected, 5167 values, 3 sensors fed, 0 unknown addresses
Signals recorded to shadow.mcap: 11388 samples of 57 signals, 58 events, 372 KiB

Shadow mode: working time per good part, measured by the plant and predicted by the model
  station   parts  measured     model   residual (± standard error)
  Mill         26   61.01 s   55.56 s    +5.45 ± 2.61 s
```

Only the Mill is in shadow; the rest of the line is the twin's. The node's 26 parts put
the Mill's cycle 5.4 s above the model's, with a standard error of 2.6 s: half an hour
shows that the model is off, not by how much (Chapter 17 needed a shift for a second).
The node's station runs on the wall clock, on a thread of its own, so the number of
values, the measured time and the residual vary a little from run to run (another run
gave +5.23 ± 2.57 s). And unlike a twin replaying its own recording, the node's edges
do not fall on the twin's half-second steps: the node dates them with its own clock. The recording keeps
the node's samples with their source, `node line1-mill`. With a board, the same run is
`--node line1-mill@usb --speed 1`; Chapter 16 runs it on a Raspberry Pi next to the
line, with the node on the Pi's broker (`@mqtt:...`).

## When not to write firmware

- **The sensor already speaks a protocol.** A transmitter with Modbus or an IO-Link
  master with OPC UA needs a client (Chapter 13), not a node. So does a signal that a
  PLC already reads: ask for it on the PLC's network.
- **You need what an operating system gives.** Over-the-air updates, a full TLS stack,
  a web server, a database: a Raspberry Pi (Chapter 16), or the ESP-IDF route with
  `std` (`esp-idf-svc`), which this book does not take.
- **Safety functions.** Never on this node, whatever its interlocks do.

## Common pitfalls

- **Logs on the data port.** A log line in the middle of a COBS frame costs that frame,
  and a panic message costs more. Send the log elsewhere, or not at all.
- **Waiting in the scan.** A `send().await` into a full channel stalls the rules with
  the link. The scan task uses `try_send` and lets the refresh repeat what was lost.
- **A shell without Espressif's environment.** Without `. ~/export-esp.sh`, the build
  stops at the end with "linker `xtensa-esp32s3-elf-gcc` not found". Source it in
  every shell that builds the firmware.
- **Floats on the wire.** The S3 has a floating-point unit, but a float in a message
  costs four bytes whatever its value and cannot be compared exactly. Send integers in
  a fixed unit and let the tag map scale them.
- **Changing a message without changing the version.** `postcard` may decode old bytes
  into new types without complaint, and wrongly. Keep the golden test, and bump the
  major version.
- **Timestamps that step back.** A node that dates edges back must not send a time
  earlier than one it already sent, or the host takes it for a restart.
- **A heater that switches itself back on.** After an interlock, wait for the
  application to ask again.
- **Assuming a port's name.** USB serial ports come and go and change their names; find
  the node by its vendor and product IDs.

## Summary

- An ESP32 node samples, debounces and decides with deadlines next to the machine, and
  keeps its outputs in a defined state when the application or the link goes away.
- The firmware is `no_std` with Embassy: `esp-hal` for the peripherals, `esp-rtos` for
  the scheduler, `esp-radio` (a release candidate, pinned) for the radios, tasks and
  channels sized at compile time. `esp-generate` starts a project; `espflash` flashes
  it.
- The node's logic sees the hardware through one trait (`NodeIo`), so the same code
  runs on the board, in a simulation and in tests; Chapter 19 adds the twin, for a node
  that controls a cell.
- `twin2-messages` holds the messages, `no_std`, with `heapless` types and `postcard`
  encoding; its major version is the protocol's, checked in every `Hello`.
- On a serial line, COBS frames separate the messages and resynchronize after garbage.
  Over MQTT, a topic per point and a last will; over Bluetooth LE, a GATT service with
  packets of 20 bytes.
- All three links end in a `twin2-io` driver for Chapter 6's device source, which maps
  the node's clock, judges quality from the link, and resends after reconnects.
- One `embedded-hal` driver, `sht4x`, reads the SHT40 on the ESP32 (async), on a
  Raspberry Pi (blocking) and from a simulated I²C bus.
- Without a board, the simulated node runs the logic, and an emulator of the ESP32-S3,
  esp32sim, runs the unmodified firmware image on the same simulated bench, in the
  chip's own time or in real time behind a pseudo-terminal.

## Exercises

1. **A sensor task that gives up.** Make the climate task try the SHT40's soft reset
   after three failed measurements in a row, and report how often it did through a new
   point. Which version of `twin2-messages` does that need?
   *Hint:* a new point changes the node's `Hello`, not the message types; the crate's
   version stays. Without a board, try it in `ch14_emulated_node`, cutting the sensor's
   wires with `EmulatedBench::set_sensor_connected`.
2. **Heartbeat periods.** Measure, with `ch14_mqtt_node`, how long the node takes to
   drop the relay after the cable is pulled, for heartbeat periods of 100, 250 and
   900 ms. What happens at 900 ms with the cable plugged in?
   *Hint:* the node's timeout runs from the last heartbeat that arrived; a period close
   to the timeout leaves no room for a late one.
3. **A second node.** Run two simulated nodes, `bench-1` and `bench-2`, behind one
   broker, with one link each, and extend the tag map. What must be unique, and where
   is it checked?
   *Hint:* addresses carry the node's name; `TagMap::new` checks them for uniqueness.
4. **Protocol version 2.** Add a `Value::Float(f32)` variant at the end of the enum, and
   check with a test whether a peer built with the old types still decodes the old
   messages and how it fails on a new one.
   *Hint:* decode a frame of the new variant with a copy of the old enum; `postcard`
   reports an unknown variant, and the `Deframer` drops just that frame.
5. **Logs as messages.** Add a `NodeMessage::Log(heapless::String<48>)` and send the
   firmware's warnings through it on the serial link, so that a board with one USB port
   keeps its log.
   *Hint:* implement a `log::Log` that formats into a `heapless::String` and
   `try_send`s it to the outbox; mind the outbox's size.
