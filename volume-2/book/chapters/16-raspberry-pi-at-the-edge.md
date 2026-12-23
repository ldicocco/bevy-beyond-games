# Chapter 16 · Raspberry Pi at the Edge

Between the ESP32 next to the machine and the workstation in the office there is room
for a third computer: a small Linux board in the control cabinet. It runs for years
without a keyboard, hosts the broker the nodes talk to, reads a few sensors of its
own, and connects the shop floor's devices to the plant network. In this book that
board is a Raspberry Pi of the Pi 4 or Pi 5 class: the classic Linux boards, not the
Pico microcontrollers, whose role the ESP32 already plays.

For a Rust programmer the Pi is the easy part of Part III. It runs Linux, with the
standard library, threads, tokio, and Bevy. Two things differ from your workstation.
The hardware I/O (GPIO lines, I²C and SPI buses, a CAN interface) comes from the
kernel through device files. And the deployment: you build on a fast machine for a
slow one, and the program runs as a service that starts with the board, restarts when
it fails, and must leave its outputs in a defined state when it stops.

The chapter does three things with the Pi. It reads sensors and drives outputs through
Linux's interfaces, with the same `embedded-hal` driver the ESP32 used in Chapter 14.
It becomes a gateway: the broker for the nodes and the bridge to the plant network.
And it runs a twin headless next to the line, as Volume 1, Chapter 11 ran simulations
without a window, built with a slim Bevy as Volume 1, Chapter 28 taught. A touch panel
comes last, and only after measuring.

**In this chapter you will learn:**

- what a Raspberry Pi is for in a plant, next to ESP32 nodes and workstations
- how Linux exposes GPIO, I²C and CAN, and how to use them with `gpiocdev`,
  `linux-embedded-hal` and `socketcan`, and why `rppal` is no longer the default
- what happens to an output when your program stops, and how to make it safe
- how to make the Pi a gateway: Mosquitto for the nodes, a translation to the
  plant's JSON, and a bridge that keeps messages while the uplink is down
- how to run a slim headless Bevy application on the Pi, here a twin of the drying
  bench in shadow mode, and when a windowed panel is realistic
- how to cross-compile for 64-bit ARM Linux with `cargo-zigbuild`, and run the result
  as a systemd service
- how to try all of it without a Pi, in containers and a small Linux VM

## Why a third computer

Could the ESP32 nodes not talk to the workstation directly? On a bench they can, and
Chapter 14 does exactly that. In a plant, three things get in the way. The workstation
is not always on, but the nodes report all the time. The network the nodes live on is
usually separated from the plant network, for good reasons: Chapter 14's nodes speak
MQTT without TLS and accept writes to a relay. And when the uplink fails, someone has
to keep the readings until it returns. A Pi in the cabinet solves all three: it is
always on, it sits on both networks, and it can buffer. The device timestamps of
Chapter 6 make late delivery harmless, because a reading still says when it was true.

| | ESP32 node | Raspberry Pi | Workstation |
|---|---|---|---|
| Role | sensors and actuators next to the machine | gateway and edge computer | the twin, tools, operators |
| Runs | `no_std` firmware with Embassy | Linux, Rust services, a slim Bevy app | the full Bevy application |
| Decides within | milliseconds, with a watchdog | seconds, without guarantees | whenever someone looks |

![The chapter's Pi: ESP32 nodes publish to Mosquitto on the nodes' network; on the Pi, the gateway translates their messages and the edge twin follows them; a bridge carries JSON values and statuses to the plant broker, queued while the uplink is down; an engineer watches the edge twin's dashboard over SSH.](../images/ch16-edge.svg)

### The programs, with and without a Pi

The chapter's crate is `code/crates/ch16-raspberry-pi`. None of its programs needs a
Pi to build, and most need none to run:

| Program | What it does | Runs where |
|---|---|---|
| `ch16_gpio` | a light barrier and a lamp on GPIO lines | Linux: a Pi, or simulated lines |
| `ch16_i2c_sensor` | Chapter 14's SHT40 driver on the I²C bus | a Pi; `--simulated` anywhere |
| `ch16_gateway` | node messages to the plant's JSON | anywhere; Mosquitto in containers |
| `ch16_edge_twin` | a twin of the bench in shadow mode | anywhere |
| `ch16_panel_bench` | frame times of a 2D panel and a 3D view | anywhere with a GPU |
| `ch16_can` | a drive's status on a CAN bus | Linux: a CAN HAT, or `vcan` |

The Linux-only programs build on macOS too, and say there what they would need; their
Linux dependencies sit in the manifest under
`[target.'cfg(target_os = "linux")'.dependencies]`. To run them without a Pi, the book
used containers and a small virtual machine, and you can do the same. On an Apple
Silicon Mac, Docker's Linux containers are 64-bit ARM, the Pi's own architecture, so
the binaries cross-compiled for the Pi run in them unchanged. The kernel of Docker
Desktop's virtual machine, however, has no simulated GPIO chips and no CAN support at
all (Linux 7.0.14-linuxkit was built without `gpio-sim` and without `CONFIG_CAN`). The
crate's `vm/` folder therefore contains a container that boots Ubuntu's generic arm64
kernel under QEMU, which has both as modules; the GPIO and CAN runs below come from
it. On an x86-64 Linux machine you need none of this: Ubuntu's kernels load `gpio-sim`
and `vcan` directly. Debian 12's kernel, for the record, has `vcan` but not `gpio-sim`.

## GPIO, I²C and SPI from Linux

Linux owns the hardware, and programs reach it through device files: one character
device per GPIO chip (`/dev/gpiochipN`), one per I²C bus (`/dev/i2c-N`), one per SPI
device (`/dev/spidevB.C`). The older interface for GPIO, files under
`/sys/class/gpio`, is deprecated. Access is a matter of file permissions: on Raspberry
Pi OS, udev rules give the GPIO chips to the group `gpio`, the I²C buses to `i2c` and
the SPI devices to `spi`, each with mode 0660, so a service runs as a user in those
groups, not as root. I²C and SPI are off by default; `dtparam=i2c_arm=on` and
`dtparam=spi=on` in `/boot/firmware/config.txt` (or `raspi-config`) turn them on.

One electrical fact first: the Pi's pins are 3.3 V and unprotected. A plant's 24 V
signals reach them only through isolated input modules or a HAT made for it, and a
relay coil only through a driver stage.

### Not `rppal`

For years the answer to "GPIO from Rust on a Pi" was `rppal`. Its author retired it on
1 July 2025: the repository is archived, and its README says it works with every
model up to the Pi 5 and will get no further fixes or new boards. It also only ever
supported Raspberry Pis. The book uses the kernel's generic interfaces instead
(decision 19), which work on any Linux board:

- **`gpiocdev`** 0.8 for GPIO, through the character device's version 2 interface:
  requests with bias, edge detection, debouncing and kernel timestamps, synchronous or
  with tokio (feature `async_tokio`).
- **`gpiocdev-embedded-hal`** 0.1.3, by the same author, which gives a `gpiocdev`
  request the `embedded-hal` 1.0 pin traits.
- **`linux-embedded-hal`** 0.5 for I²C (`I2cdev`) and SPI (`SpidevDevice`), with the
  `embedded-hal` traits. It has GPIO pins too, but those build on the older `gpio-cdev`
  crate, so the book takes its pins from `gpiocdev-embedded-hal` and only I²C from
  here (`default-features = false, features = ["i2c"]`).

`gpiocdev-embedded-hal` is young (0.1.x) and small, under a thousand lines over
`gpiocdev`, and maintained with it; `gpiocdev` had about 350,000 downloads in the last
90 days.

### Lines by name

A Pi 4's header lines belong to the SoC's GPIO block; a Pi 5's belong to the RP1 I/O
controller, a separate chip. Their numbers have changed between kernel releases (the
Pi 5's header was `gpiochip4` before it became `gpiochip0`, and Raspberry Pi OS still
ships a udev rule that adds a `gpiochip4` link for old programs). The names are the
stable part: the device trees of both boards, in Raspberry Pi's kernel, name the
header's lines `GPIO2` to `GPIO27`, so a program asks for `GPIO17`, not for line 17 of
some chip. `ch16_gpio --list` shows what a system offers:

```rust
/// Every GPIO chip, and its lines that have a name or a user.
pub fn list_lines() -> Result<()> {
    for path in gpiocdev::chip::chips()? {
        let chip = Chip::from_path(&path)?;
        let info = chip.info()?;
        println!("{} [{}]: {} lines", info.name, info.label, info.num_lines);
        for line in chip.line_info_iter()? {
            let line = line?;
            if line.name.is_empty() && !line.used {
                continue;
            }
            let direction = match line.direction {
                Direction::Input => "input",
                Direction::Output => "output",
            };
            // A line held by another function, such as I2C, has no consumer.
            let user = if !line.used {
                String::new()
            } else if line.consumer.is_empty() {
                "used".to_string()
            } else {
                format!("used by {}", line.consumer)
            };
            println!(
                "  {:>3} {:<14} {direction:<7} {user}",
                line.offset, line.name
            );
        }
    }
    Ok(())
}
```

On a Pi 4 with Raspberry Pi OS trixie, with I²C and SPI on:

```text
gpiochip0 [pinctrl-bcm2711]: 58 lines
    0 ID_SDA         input
...
    2 GPIO2          input   used
    3 GPIO3          input   used
...
    7 GPIO7          output  used by spi0 CS1
    8 GPIO8          output  used by spi0 CS0
...
   17 GPIO17         input
...
   27 GPIO27         input
...
gpiochip1 [raspberrypi-exp-gpio]: 8 lines
    0 BT_ON          output  used by shutdown
...
```

Every line of the SoC's block has a name, from the HAT EEPROM's `ID_SDA` to the
Ethernet's `RGMII_TXD3`, and a second chip holds the board's own lines (Bluetooth,
Wi-Fi, the power LED). A line that another function holds shows as used: `GPIO2` and
`GPIO3`, the I²C bus, without a consumer's name, and `GPIO7` and `GPIO8` by the SPI
driver's chip selects. The `gpiochip4` link exists on the Pi 4 too; the program lists
the chip once.

### Inputs, edges and the kernel's timestamp

The chapter's GPIO program, `examples/ch16_gpio.rs`, watches a light barrier on
`GPIO17` and drives the green lamp of a stack light on `GPIO27`. The barrier is
requested once, with everything the kernel should do for it:

```rust
/// The barrier's line, found by its name, as an input with edge events.
fn request_barrier(name: &str) -> Result<AsyncRequest> {
    let line = gpiocdev::find_named_line(name)
        .ok_or_else(|| format!("no GPIO line is named {name}"))?;
    let request = Request::builder()
        .with_found_line(&line)
        .with_consumer("ch16-barrier")
        .as_input()
        // The sensor's output switches to ground while the beam is
        // interrupted, and floats otherwise: pull it up, and call low
        // "active".
        .with_bias(Bias::PullUp)
        .as_active_low()
        .with_edge_detection(EdgeDetection::BothEdges)
        .with_debounce_period(DEBOUNCE)
        // Wall-clock time: these readings leave the board.
        .with_event_clock(EventClock::Realtime)
        .request()?;
    Ok(AsyncRequest::new(request))
}
```

The sensor switches its output to ground while the beam is interrupted, as Chapter
14's barrier does, so the line gets a pull-up and is *active low*: the kernel reports
"active" for a low level, and a part arriving is a rising edge. The request asks for
edge events in both directions, and for a debounce period of 10 ms, which the kernel
implements in software when the GPIO controller cannot.

Every edge event carries a timestamp in nanoseconds, taken by the kernel, not by your
program. Which clock is the request's choice: `CLOCK_MONOTONIC` by default, which never
jumps but means nothing outside this boot; `CLOCK_REALTIME`, wall-clock time, which NTP
may step; or a hardware timestamping engine where the SoC has one. These readings leave
the board, so the program asks for wall-clock time. One detail is easy to miss and
matters for timing: with software debouncing, the kernel takes the timestamp when the
level has held for the debounce period, in its debounce work function, not at the
first edge. The program dates the edge back by the period, the same rule Chapter 14's
node applies to its own debouncer.

### Outputs, and `embedded-hal` pins

The lamp is requested as an output whose value is set in the same request, so the line
never shows anything but "off" before the program decides otherwise:

```rust
/// The lamp's line as an output, off from the moment it is requested, and
/// as an `embedded_hal::digital::OutputPin`.
fn request_lamp(name: &str) -> Result<gpiocdev_embedded_hal::OutputPin> {
    let line = gpiocdev::find_named_line(name)
        .ok_or_else(|| format!("no GPIO line is named {name}"))?;
    let request = Request::builder()
        .with_found_line(&line)
        .with_consumer("ch16-lamp")
        .as_output(Value::Inactive)
        .request()?;
    Ok(gpiocdev_embedded_hal::OutputPin::try_from(request)?)
}

/// Code written against embedded-hal's trait drives a pin on a Pi, on an
/// ESP32 (`esp-hal`), or in a test.
fn show(lamp: &mut impl OutputPin, on: bool) -> Result<()> {
    if on {
        lamp.set_high().map_err(|e| format!("lamp: {e:?}"))?;
    } else {
        lamp.set_low().map_err(|e| format!("lamp: {e:?}"))?;
    }
    Ok(())
}
```

`gpiocdev`'s builder sets what only it knows about (the consumer's name, shown to
anyone who lists the lines), and `gpiocdev-embedded-hal` turns the request into an
`OutputPin`. From then on the code sees only the trait: `show` would drive a pin of
`esp-hal` on an ESP32, or a mock in a test, unchanged. Inputs with timestamps are where
`embedded-hal` stops being enough: its async `Wait` trait says that an edge happened,
not when, so the barrier stays a `gpiocdev` request.

The program's loop waits for whichever comes first: an edge, five seconds without a
part (the lamp goes off), or a signal:

```rust
pub async fn run(args: Args) -> Result<()> {
    let barrier = request_barrier(&args.barrier)?;
    let mut lamp = request_lamp(&args.lamp)?;
    let started = unix_s(SystemTime::now());
    println!(
        "barrier on {}, lamp on {}; Ctrl+C stops",
        args.barrier, args.lamp
    );
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let stop_at = args.run_for.map(|d| Instant::now() + d);
    let stop = async {
        match stop_at {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending().await,
        }
    };
    tokio::pin!(stop);
    let (mut parts, mut lamp_on, mut covered_since) = (0u32, false, None);
    let mut starved = Box::pin(tokio::time::sleep(STARVED_AFTER));
    let result: Result<()> = loop {
        tokio::select! {
            event = barrier.read_edge_event() => {
                // `break`, not `?`: an error must not skip the cleanup
                // after the loop.
                let event = match event {
                    Ok(event) => event,
                    Err(error) => break Err(error.into()),
                };
                // The kernel stamps a debounced edge when the level has
                // held for the debounce period: date it back to when the
                // level began, as Chapter 14's node does.
                let stamped_s = event.timestamp_ns as f64 / 1e9;
                let edge_s = stamped_s - DEBOUNCE.as_secs_f64();
                // From the kernel's stamp to this line of the program.
                let read_ms = (unix_s(SystemTime::now()) - stamped_s) * 1e3;
                let t = edge_s - started;
                match event.kind {
                    EdgeKind::Rising => {
                        parts += 1;
                        covered_since = Some(edge_s);
                        println!(
                            "{t:7.3}  part {parts}: beam broken \
                             (read {read_ms:.1} ms later)"
                        );
                        starved.as_mut().reset(Instant::now() + STARVED_AFTER);
                        if !lamp_on {
                            if let Err(error) = show(&mut lamp, true) {
                                break Err(error);
                            }
                            lamp_on = true;
                            println!("{t:7.3}  lamp on: parts arrive");
                        }
                    }
                    EdgeKind::Falling => {
                        let covered =
                            covered_since.take().map_or(0.0, |s| edge_s - s);
                        println!(
                            "{t:7.3}  part {parts}: beam clear \
                             after {covered:.3} s"
                        );
                    }
                }
            }
            _ = &mut starved, if lamp_on => {
                if let Err(error) = show(&mut lamp, false) {
                    break Err(error);
                }
                lamp_on = false;
                let t = unix_s(SystemTime::now()) - started;
                let quiet_s = STARVED_AFTER.as_secs();
                println!("{t:7.3}  lamp off: no part for {quiet_s} s");
            }
            _ = interrupt.recv() => break Ok(()),
            _ = terminate.recv() => break Ok(()),
            _ = &mut stop => break Ok(()),
        }
    };
    // The defined state on the way out, whatever ended the loop: the
    // lamp off, then the lines released (when `lamp` and `barrier` are
    // dropped).
    show(&mut lamp, false)?;
    let t = unix_s(SystemTime::now()) - started;
    println!(
        "{t:7.3}  stopped: {parts} part{}, lamp off, lines released",
        if parts == 1 { "" } else { "s" }
    );
    result
}
```

### What happens to an output when the program stops

When a program ends, normally or not, the kernel closes its files, and closing a
request releases its lines. What a released output does next is not defined by the
GPIO interface but by the driver of the chip, and here the Pi differs from its own
upstream. Raspberry Pi's kernel (its `rpi-6.12.y` and `rpi-6.18.y` branches) builds the
pin controllers of both the Pi 4 and the Pi 5 with a module parameter,
`persist_gpio_outputs`, that defaults to true: a released output **keeps driving its
last value**. The mainline kernel's driver for the Pi 4's controller has the same
parameter defaulting to false, and returns the pin to an input, where it floats unless
something pulls it. So on Raspberry Pi OS, a program that crashes with the lamp on
leaves it on, and on a distribution with a mainline kernel the relay module's input
floats.

Neither is a design you can rely on. `ch16_gpio` sets the lamp off on every path out of
its loop, Ctrl+C and `systemctl stop` included, before it lets go of the lines. That
covers the clean exits. A crash, a `kill -9`, a kernel panic or a power cut runs none of
your code, and only the wiring decides: a relay module whose de-energized state is the
safe one, and a pull resistor that holds its input in that state when the Pi's pin is
an input, at boot, or not driven at all.

> [!CAUTION]
> **Writing to real actuators.** The rules of Chapter 6, for every program in this
> chapter that drives an output:
>
> - **An explicit write mode.** The GPIO program drives one lamp, requested by name; a
>   program that drives more takes an option to enable each output.
> - **Confirmation for operator commands**, where an operator switches something; this
>   lamp only reports.
> - **Rate limits.** The lamp changes on part arrivals and after five quiet seconds,
>   never faster than the parts come.
> - **A heartbeat**, so that whatever holds the actuator notices when the program is
>   gone. A Pi's GPIO pin holds no watchdog of its own: anything that must stop when the
>   program stops belongs behind a controller with a watchdog (Chapter 14's node, a
>   PLC), or a hardware timer relay retriggered by the program.
> - **A defined state on disconnect**, set by the program on every clean exit, and by
>   the wiring for every other one.

> [!WARNING]
> Linux is no more real-time than Bevy. The kernel timestamps an edge precisely, but
> your program's reaction to it has no upper bound: a busy SD card, a page fault or
> the scheduler can delay it by tens of milliseconds. Closed loops with deadlines stay
> on the ESP32 or the PLC, and safety functions stay in hardware.

### Running it without a Pi: `gpio-sim`

The kernel's `gpio-sim` module creates GPIO chips whose input levels you set from a
shell, through configfs and sysfs. The chapter's VM test (`vm/gpio-test.sh`) creates a
chip whose lines 17 and 27 carry the Pi's names, so the program finds them unchanged:

```sh
# A simulated GPIO chip with 28 lines; lines 17 and 27 get the names they
# have on a Raspberry Pi's header, so ch16_gpio finds them unchanged.
G=/sys/kernel/config/gpio-sim/pi
mkdir $G $G/gpio-bank0
echo 28 > $G/gpio-bank0/num_lines
for i in 17 27; do
  mkdir $G/gpio-bank0/line$i
  echo GPIO$i > $G/gpio-bank0/line$i/name
done
echo 1 > $G/live
SIM=/sys/devices/platform/$(cat $G/dev_name)/$(cat $G/gpio-bank0/chip_name)
# The light barrier: low while a part interrupts the beam.
beam() { echo pull-down > $SIM/sim_gpio17/pull; }
clear() { echo pull-up > $SIM/sim_gpio17/pull; }
```

The script lists the lines, starts `ch16_gpio --for 10`, and then plays three parts,
the first of them with bouncing edges, by writing the simulated pull of line 17:

```sh
cargo zigbuild --release -p ch16-raspberry-pi --example ch16_gpio \
    --target aarch64-unknown-linux-gnu.2.36
docker build -t ch16-vm crates/ch16-raspberry-pi/vm
payload=$(mktemp -d)
cp crates/ch16-raspberry-pi/vm/gpio-test.sh $payload/test.sh
cp target/aarch64-unknown-linux-gnu/release/examples/ch16_gpio $payload/
docker run --rm -v "$payload:/payload" ch16-vm
```

```text
vm: Linux 6.8.0-147-generic
--- ch16_gpio --list
gpiochip0 [9030000.pl061]: 8 lines
gpiochip1 [gpio-sim.0-node0]: 28 lines
   17 GPIO17         input
   27 GPIO27         input
--- ch16_gpio --for 10
barrier on GPIO17, lamp on GPIO27; Ctrl+C stops
  0.926  part 1: beam broken (read 4.3 ms later)
  0.926  lamp on: parts arrive
  1.331  part 1: beam clear after 0.405 s
    [test] the lamp's line reads 1
  2.482  part 2: beam broken (read 2.0 ms later)
  2.901  part 2: beam clear after 0.419 s
  3.814  part 3: beam broken (read 2.1 ms later)
  4.228  part 3: beam clear after 0.414 s
  8.835  lamp off: no part for 5 s
 10.011  stopped: 3 parts, lamp off, lines released
    [test] the lamp's line reads 0
--- SIGTERM while the lamp is on
...
    [test] the lamp's line reads 1, sending SIGTERM
  1.573  stopped: 1 part, lamp off, lines released
    [test] exit code 0, the lamp's line reads 0
--- SIGKILL while the lamp is on
    [test] the lamp's line reads 1, sending SIGKILL
Killed
    [test] after the crash, the lamp's line reads 0
```

The bouncing first part is one edge, debounced by the kernel. "Read 4.3 ms later" is
the time from the kernel's stamp to the program's line, in an emulated machine, so
take it as a sign of life rather than a measurement. The two signals end the run
differently: SIGTERM lets the program switch the lamp off and exit with code 0, while
after SIGKILL nobody switched anything, and the line reads 0 only because `gpio-sim`
returns a released line to its simulated pull. On a Pi with Raspberry Pi OS it would
still read 1.

## Chapter 14's driver on the Pi

Chapter 14 read its SHT40 through the `sht4x` crate, written against `embedded-hal`
1.0: asynchronously on the ESP32, blocking from a simulated bus on your computer. On
the Pi the bus is `linux-embedded-hal`'s `I2cdev`, and the code that measures does not
know the difference (`examples/ch16_i2c_sensor.rs`):

```rust
/// Reads the serial number, then measures `count` times, a second apart.
/// Nothing here knows which bus, which board or which operating system.
fn measure<I: I2c, D: DelayNs>(
    i2c: I,
    mut delay: D,
    count: u32,
    pause: impl Fn(),
) -> Result<(), sht4x::Error<I::Error>> {
    let mut sensor: Sht4x<I, D> = Sht4x::new(i2c);
    let serial = sensor.serial_number(&mut delay)?;
    println!("SHT40 at 0x44, serial number {serial:#010x}");
    for n in 1..=count {
        let m = sensor.measure(Precision::High, &mut delay)?;
        println!(
            "{n}: {:.2} degC, {:.2} %RH",
            f64::from(m.temperature_milli_celsius()) / 1000.0,
            f64::from(m.humidity_milli_percent()) / 1000.0
        );
        if n < count {
            pause();
        }
    }
    Ok(())
}
```

```rust
/// The Pi's bus: `/dev/i2c-1` is the header's GPIO2 (SDA) and GPIO3 (SCL).
#[cfg(target_os = "linux")]
fn real(bus: &str, count: u32) -> Result<(), String> {
    use linux_embedded_hal::{Delay, I2cdev};
    let i2c = I2cdev::new(bus).map_err(|e| format!("{bus}: {e}"))?;
    let second = || std::thread::sleep(std::time::Duration::from_secs(1));
    measure(i2c, Delay, count, second).map_err(|e| match e {
        // The operating system's reason, as for opening the bus.
        sht4x::Error::I2c(e) => format!("{bus}: {e}"),
        e => format!("{bus}: {e:?}"),
    })
}
```

`I2cdev::new` opens the bus's device file; the address comes with every transaction,
and `I2cdev` switches it with an `ioctl` when it changes. `Delay` sleeps the thread,
which is what the blocking driver wants while the sensor measures. With `--simulated`,
the same function reads Chapter 14's simulated SHT40:

```rust
/// Chapter 14's simulated SHT40 on a simulated bus, warming by a tenth of a
/// degree per measurement. Its answers take no time, and so do the pauses.
fn simulated(count: u32) -> Result<(), String> {
    use ch16_raspberry_pi::sim::{Air, NoWait, SimSht40};
    let air = Air::default();
    air.celsius.set(22.4);
    air.percent.set(41.0);
    air.connected.set(true);
    let warm = || air.celsius.set(air.celsius.get() + 0.1);
    measure(SimSht40::new(air.clone()), NoWait, count, warm)
        .map_err(|e| format!("simulated bus: {e:?}"))
}
```

```sh
cargo run -p ch16-raspberry-pi --example ch16_i2c_sensor -- --simulated
```

```text
SHT40 at 0x44, serial number 0x0b4f33c1
1: 22.40 degC, 41.00 %RH
2: 22.50 degC, 41.00 %RH
3: 22.60 degC, 41.00 %RH
4: 22.70 degC, 41.00 %RH
5: 22.80 degC, 41.00 %RH
```

The serial number is worth reading at startup: it proves that the bus, the address and
the chip all answer, before the first value matters. Without a sensor, or without an I²C
bus, the program fails with the operating system's reason: on a Pi 4 with nothing on
the bus, `/dev/i2c-1: EIO: I/O error`; with I²C off, or in an arm64 container,
`/dev/i2c-1: No such file or directory (os error 2)`. Two Pi-specific pitfalls:
Raspberry Pi OS's `i2c-sensor` overlay can bind the kernel's own `sht4x` driver to the
chip, after which user space cannot claim the address, and the kernel offers the values
in `/sys/class/hwmon` instead; and SPI devices that have a kernel driver, such as the
CAN controller below, are used through that driver, not through `/dev/spidev`.

> [!NOTE]
> **Not yet run on hardware:** `ch16_gpio` and `ch16_i2c_sensor` have not been run
> with real wiring for this book. On a Pi 4 with Raspberry Pi OS (trixie), with a light
> barrier on GPIO17 and a relay module on GPIO27, `ch16_gpio --for 30` prints `part`
> lines with their "read ... ms later" delays; with an SHT40 on GPIO2 and GPIO3,
> `ch16_i2c_sensor` prints its readings.

## The gateway

The gateway has three jobs. It is the broker for the local nodes. It forwards selected
topics to the plant, which Mosquitto can do by itself with a bridge, so that part is
configuration, not code. And it translates where the plant wants something other than
what the nodes send. Chapter 13 fixed the plant's convention: values are JSON,
`{"value":21.5,"time":1792097626950,"quality":"good"}`, on `plant/<tag>` with the tag's
dots as slashes, in engineering units, dated in milliseconds since the Unix epoch.
Chapter 14's nodes publish `postcard` messages on the same layout, with raw integers
and microseconds since their own boot, which no SCADA system or historian decodes.

### A broker on the Pi

Raspberry Pi OS takes Mosquitto from Debian: version 2.0.21 on trixie. Two defaults of
Mosquitto 2 surprise people who learned version 1.6: without any `listener` line it
listens only on the local machine, and once a listener is configured, anonymous clients
are refused unless `allow_anonymous` says otherwise. Debian's main file,
`/etc/mosquitto/mosquitto.conf`, turns on persistence in `/var/lib/mosquitto/`, logs to
a file under `/var/log/mosquitto/`, and reads every file in `/etc/mosquitto/conf.d/`.
The chapter's configuration goes there, as `deploy/mosquitto/ch16.conf`:

```text
# Authentication and access control are set per listener.
per_listener_settings true

# The nodes' network: Chapter 14's ESP32 nodes connect here, without a
# password, on a network segment of their own. On the Pi, bind it to that
# network's address, for example `listener 1883 192.168.50.1`. The ACL file
# lets each node publish only under its own name.
listener 1883
allow_anonymous true
acl_file /etc/mosquitto/ch16.acl

# The Pi's own programs (the gateway, the edge twin) connect over loopback.
listener 1884 127.0.0.1
allow_anonymous true

# QoS 1 messages kept for a client that is away, such as the bridge while
# the plant's network is down (the default is 1000).
max_queued_messages 100000
```

Two listeners separate two kinds of client. The nodes' listener is where the ESP32s
connect, without passwords, because Chapter 14's firmware has none to give; what keeps
them in their place is the network segment and the access control list:

```text
# Chapter 16: what each client of the nodes' listener may do. %c is the
# client's id, which for Chapter 14's nodes is the node's name.

# A node publishes its readings, its Hello and its acknowledgments, and
# receives the writes and requests addressed to it.
pattern readwrite plant/%c/#
# Its status, and its last will.
pattern write plant/status/%c
# The heartbeats of the applications that write to it.
topic read plant/heartbeat/#
```

`%c` is the client's id, and Chapter 14's nodes use their name as their id, so
`bench-1` may publish under `plant/bench-1/` and its own status, and read its commands
and the heartbeats. A client id is easy to fake, so this keeps honest devices apart, not
an attacker; on a network you do not control, give each node a password
(`password_file`) and use `%u`. The loopback listener is for the Pi's own programs. On
startup, Mosquitto 2.0.21 warned that the ACL file was readable by everyone and not
owned by the `mosquitto` user, and that future versions will refuse it: install it with
`chown mosquitto: ch16.acl` and `chmod 0700 ch16.acl`.

### What the gateway translates

The translation is a plain type without any networking, in `src/gateway.rs`, so that its
decisions can be tested on their own:

```rust
/// Follows the nodes named in a tag map and translates their readings.
pub struct Gateway {
    tags: TagMap,
    root: String,
    /// One clock per node: each node counts from its own boot.
    clocks: HashMap<String, DeviceClock>,
    /// Nodes whose `Hello` arrived in this session.
    introduced: BTreeSet<String>,
    /// The last message published for each tag, to mark it bad when its
    /// node goes away.
    last: HashMap<String, (String, ValueMessage)>,
}
```

```rust
/// Handles one publication that arrived at `arrived_s` (seconds since the
/// Unix epoch, from the gateway's clock).
pub fn handle(&mut self, topic: &str, payload: &[u8], arrived_s: f64) -> Handled {
    match decode(topic, payload) {
        NodeEvent::Reading {
            node,
            point,
            reading,
        } => {
            let address = format!("{node}/{point}");
            let Some(row) = self.tags.by_address(&address) else {
                return Handled::default(); // a point the plant does not use
            };
            let clock = self.clocks.entry(node).or_default();
            let at_s = clock.map(reading.at_us as f64 / 1e6, arrived_s);
            let message = ValueMessage {
                value: match reading.value {
                    WireValue::Bool(b) => Json::Bool(b),
                    WireValue::Int(raw) => {
                        Json::Number(row.engineering(f64::from(raw)))
                    }
                },
                time: (at_s * 1000.0).round() as i64,
                quality: match reading.quality {
                    WireQuality::Good => "good",
                    WireQuality::Uncertain => "uncertain (device)",
                    WireQuality::Bad => "bad (device)",
                }
                .into(),
            };
            let topic = value_topic(&self.root, &row.tag);
            self.last
                .insert(row.tag.clone(), (topic.clone(), message.clone()));
            Handled {
                publish: vec![json(topic, &message)],
                note: None,
            }
        }
        NodeEvent::Hello { node, hello } => {
            // A node describes itself when it boots and after every
            // reconnect; only an uptime shorter than the time it already
            // reported means a new boot, and a new clock.
            let uptime_s = hello.uptime_us as f64 / 1e6;
            let clock = self.clocks.entry(node.clone()).or_default();
            let note = if self.introduced.insert(node.clone()) {
                let points = hello.points.len();
                Some(format!(
                    "{node}: protocol {}, {points} points",
                    hello.protocol
                ))
            } else if uptime_s < clock.last_device_s() {
                clock.reset();
                Some(format!("{node} restarted: its clock is learned again"))
            } else {
                None
            };
            Handled {
                publish: Vec::new(),
                note,
            }
        }
        NodeEvent::Status {
            node,
            online: false,
        } => self.node_gone(&node),
        NodeEvent::Status { node, online: true } => Handled {
            publish: Vec::new(),
            note: Some(format!("{node} is online")),
        },
        NodeEvent::WrongProtocol { node, protocol } => Handled {
            publish: Vec::new(),
            note: Some(format!("{node} speaks protocol {protocol}: ignored")),
        },
        NodeEvent::Other => Handled::default(),
    }
}
```

A reading's address is the node's name and the point's, as in Chapter 14's tag map,
which gives it a tag, a unit and a scale: the node's 21500 becomes 21.5 °C on
`plant/bench/temp`. The time is the interesting part. The node knows only microseconds
since its boot; the gateway maps them onto its own wall clock with Chapter 6's rule
(`src/clock.rs`): the smallest difference between arrival and device time is the
offset, because it belongs to the reading that traveled fastest. This is why the
translation belongs next to the nodes. The gateway sees a reading within milliseconds
of its sending, so its estimate is good; on the far side of a queued uplink, arrival
times say nothing at all. A node's `Hello` with an uptime shorter than the time it has
already reported means a new boot, and the offset is learned again; the same `Hello`
after a mere reconnect changes nothing.

When a node's last will arrives, its values are still the last ones measured, and they
should say so:

```rust
/// The node's last will: its values stay as they were, with their time,
/// and say that nobody measures them any more.
fn node_gone(&mut self, node: &str) -> Handled {
    let prefix = format!("{node}/");
    let mut publish = Vec::new();
    for row in self.tags.rows() {
        if !row.address.starts_with(&prefix) {
            continue;
        }
        if let Some((topic, message)) = self.last.get_mut(&row.tag) {
            message.quality = "bad (link lost)".into();
            publish.push(json(topic.clone(), message));
        }
    }
    let n = publish.len();
    let s = if n == 1 { "" } else { "s" };
    let note = format!("{node} is offline: {n} value{s} marked bad");
    Handled {
        publish,
        note: Some(note),
    }
}
```

Around the translation, `examples/ch16_gateway.rs` is one MQTT connection, with a last
will of its own, as Chapter 13's participants have:

```rust
/// The gateway: one MQTT connection to the broker on the Pi, a last will of
/// its own, and the translation of every node message it receives.
async fn serve(config: Config, stop: impl Future<Output = ()>) -> Result<()> {
    let mut gateway = Gateway::new(config.tags, config.root.as_str());
    let status = topics::status(&config.name);
    let mut options = options(&config.name, &config.broker);
    let will = LastWill::new(status.as_str(), "offline", QoS::AtLeastOnce, true, None);
    options.set_last_will(will);
    let (client, mut events) = AsyncClient::new(options, 256);
    let log = |what: &str| say(config.epoch, "gateway", what);
    tokio::pin!(stop);
    loop {
        tokio::select! {
            event = events.poll() => match event {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    // A new session after every reconnect: subscribe again.
                    for filter in gateway.subscriptions() {
                        client.try_subscribe(filter, QoS::AtLeastOnce)?;
                    }
                    client.try_publish(status.as_str(), QoS::AtLeastOnce, true, "online")?;
                    log(&format!("connected to {}", config.broker));
                }
                Ok(Event::Incoming(Packet::Publish(publish))) => {
                    let topic = String::from_utf8_lossy(&publish.topic);
                    let handled = gateway.handle(&topic, &publish.payload, unix_now_s());
                    if let Some(note) = handled.note {
                        log(&note);
                    }
                    for out in handled.publish {
                        // Retained, as Chapter 13's values are; QoS 1, so that
                        // a bridge keeps every one while its uplink is down.
                        client.try_publish(out.topic, QoS::AtLeastOnce, true, out.payload)?;
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    // The next poll reconnects; do not spin while the
                    // broker is away.
                    log(&format!("broker: {error}"));
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
            _ = &mut stop => break,
        }
    }
    // Leaving cleanly discards the will, so say `offline` ourselves.
    client.try_publish(status.as_str(), QoS::AtLeastOnce, true, "offline")?;
    client.try_disconnect()?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
    while let Ok(Ok(event)) = tokio::time::timeout_at(deadline, events.poll()).await {
        if let Event::Outgoing(rumqttc::Outgoing::Disconnect) = event {
            break;
        }
    }
    log("stopped");
    Ok(())
}
```

Values are retained, as Chapter 13's are, but published with QoS 1 where Chapter 13's
publisher uses QoS 0. Chapter 13's reasoning was that a lost value is replaced by the
next one; a gateway that feeds a historian across an unreliable uplink wants every
value, and a bridge keeps only QoS 1 and 2 messages for a connection that is away.

Without options, the program runs the whole story in one process: a broker
(`rumqttd`, as in Chapter 13's examples), the simulated node `bench-1` running Chapter
14's logic and MQTT session, the gateway, and a spy that prints what the plant would
receive, after `>` and without the topics' root. The node's reset button is pressed at
3 s, and its network cable is out from 5 to 6.5 s:

```sh
cargo run -p ch16-raspberry-pi --example ch16_gateway
```

```text
 0.02  > status/bench-1 online
 0.12  gateway: connected to 127.0.0.1:57610
 0.12  gateway: bench-1 is online
 0.12  gateway: bench-1: protocol 1, 6 points
 0.12  > status/gateway online
 1.02  > bench/temp {"value":22.0,"time":1792110951025,"quality":"good"}
 2.02  > bench/temp {"value":22.0,"time":1792110952025,"quality":"good"}
 3.00  bench: the node's reset button is pressed
 3.00  node: reset: a new boot, relay off
 3.00  gateway: bench-1 restarted: its clock is learned again
 3.01  > bench/temp {"value":0.0,"time":1792110953013,"quality":"bad (device)"}
 3.01  > bench/humidity {"value":0.0,"time":1792110953013,"quality":"bad (device)"}
 4.01  > bench/temp {"value":22.0,"time":1792110954015,"quality":"good"}
 5.00  bench: the node's network cable is pulled
 5.01  > bench/temp {"value":22.0,"time":1792110955017,"quality":"good"}
 5.01  > status/bench-1 offline
 5.01  gateway: bench-1 is offline: 6 values marked bad
 5.01  > bench/barrier {"value":false,"time":1792110955017,"quality":"bad (link lost)"}
 ...
 5.01  > bench/interlock {"value":1.0,"time":1792110955017,"quality":"bad (link lost)"}
 6.50  bench: the cable is back
 6.62  gateway: bench-1 is online
 6.62  > status/bench-1 online
 6.62  > bench/temp {"value":22.0,"time":1792110955028,"quality":"good"}
 8.01  > bench/temp {"value":22.0,"time":1792110958021,"quality":"good"}
 8.50  gateway: stopped
 8.50  > status/gateway offline
```

Read the times inside the messages, not only the ones in front. After the reset the node
reports its temperature as bad until its first measurement, and the gateway passes the
node's own verdict on. When the cable is pulled, the broker publishes the node's will,
and the gateway republishes all six values with their old times and `bad (link lost)`.
The first value after the reconnect is dated a few milliseconds after the last one
before the cut (11 ms in this run): the node kept it in its outbox while the cable was
out (Chapter 14), and it arrives 1.6 s late but says when it was true. The heater stays
at 22 °C, because nobody sends the node a heartbeat, so it holds its relay off
(`interlock` 1, "no heartbeat").

### Should the gateway be a Bevy application?

This one is not. A gateway that only translates has nothing to simulate, schedule or
query, and a tokio loop with one connection is the simplest thing that works. Once a
program holds a model of the signals (quality, staleness, periods and limits, link
states, alarms that combine them), Chapter 6's signal layer pays off, and a headless
Bevy application is the natural home: that is the edge twin below. Volume 1, Chapter
28's `bevy_ecs` without `App` is the option in between.

### The uplink: a bridge that remembers

The bridge to the plant's broker is a file of its own,
`deploy/mosquitto/ch16-bridge.conf`, so that other bridges (the twin's, at the end of
the chapter) can sit next to it:

```text
# The bridge to the plant's broker: the gateway's JSON values and every
# participant's status go out; nothing comes in.
connection plant
address plant-broker:1883
bridge_protocol_version mqttv50
topic plant/bench/# out 1
topic plant/status/# out 1
# Keep the bridge's sessions, local and remote, across outages and
# restarts: what is queued while the plant is away is delivered later.
cleansession false
local_cleansession false
# Notice a dead uplink within seconds, not after the default minute.
keepalive_interval 5
restart_timeout 2 10
```

Only the gateway's JSON and the statuses go out; the nodes' `postcard` stays on the Pi,
and nothing comes in, so no one on the plant network can write to a node's relay
through this broker. `cleansession false` keeps the bridge's session on both brokers,
and Mosquitto queues QoS 1 messages for it while the plant is unreachable, up to
`max_queued_messages`. `keepalive_interval 5` makes the bridge notice a dead uplink
after about seven seconds instead of the default minute and a half. Mosquitto also
publishes the bridge's state, `1` or `0`, on `$SYS/broker/connection/<id>/state`,
retained and with a will of its own, on both brokers.

To check all of this without a cabinet, the book ran four containers on two Docker
networks: "the Pi" (Debian trixie with Debian's Mosquitto 2.0.21 and the chapter's two
files, plus the gateway built for the Pi, on the loopback listener), the
simulated node on the nodes' network, a plant broker (`eclipse-mosquitto:2`, version
2.1.2), and `mosquitto_sub` on the plant side, printing each message's arrival time.
Six seconds after the subscriber started, the Pi's container was disconnected from the
plant's network for 15 s, as a cut uplink would be (times in UTC):

```text
cut at 00:36:42
restored at 00:36:57
--- plant subscriber
00:36:36 plant/status/gateway online
00:36:36 plant/status/bench-1 online
00:36:36 $SYS/broker/connection/line1-pi.plant/state 1
00:36:37 plant/bench/temp {"value":22.0,"time":1792110997033,"quality":"good"}
...
00:36:42 plant/bench/temp {"value":22.0,"time":1792111002039,"quality":"good"}
00:36:49 $SYS/broker/connection/line1-pi.plant/state 0
00:36:59 $SYS/broker/connection/line1-pi.plant/state 1
00:36:59 plant/bench/temp {"value":22.0,"time":1792111003039,"quality":"good"}
00:36:59 plant/bench/temp {"value":22.0,"time":1792111004041,"quality":"good"}
...
00:36:59 plant/bench/temp {"value":22.0,"time":1792111019049,"quality":"good"}
00:37:00 plant/bench/temp {"value":22.0,"time":1792111020051,"quality":"good"}
```

The plant broker learned of the cut 7 s after it happened, through the bridge's will
(state 0). When the network came back, the bridge reconnected two seconds later, and
every value of the silent seconds arrived at once, in order, each with the time it was
measured (in a run that printed nanoseconds, the whole burst took 5 ms). The node sends
its temperature twice a second, when it measures and when it refreshes its points;
`...` hides the repetitions. A second run restarted Mosquitto on the Pi in the middle
of the outage: the values queued before the restart were saved to disk when it stopped
and arrived at the plant after the uplink returned. That is store and forward by
configuration. Its limits are worth knowing: Mosquitto writes its persistence file
when it stops and every `autosave_interval` seconds (30 minutes by default), so a power
cut loses what was queued since the last save, and a shorter interval means more writes
to the SD card. Chapter 17's MCAP recorder is a different tool for a different job: a
history of the signals for replay and analysis, written by the application that holds
them; it does not hand messages to a broker exactly once and in order, which is what an
uplink buffer must do.

### Two networks, one board

A Pi with a foot in each network is also a path between them. Bind the nodes' listener
to the nodes' address only, let the firewall (`nftables`) accept no more than MQTT and
SSH on that interface, and keep the Bevy Remote Protocol off the plant side entirely:
BRP has no authentication (Volume 1, Chapter 17). Across the plant network the bridge
should use TLS (`bridge_cafile` and the plant's credentials); the book's containers
bridged in plain text, so those lines are not shown. With several Pis feeding one plant
broker, the `topic` line's documented local and remote prefixes (such as
`topic # out 1 plant/ line1/plant/`) keep their topics apart.

## A headless twin on the Pi

A gateway forwards what the nodes say. A twin next to the line can say what the nodes
*should* be saying. In shadow mode (Chapter 6, and Chapter 17's "Shadow mode with
recorded data") it runs beside the plant, fed with the plant's inputs, and compares
its predictions with the plant's measurements. On the Pi, it answers within seconds and
keeps working when the uplink is down.

### Slim, for real

A Bevy application for the Pi should be slim, as Volume 1, Chapter 28's
`slim-headless` was. In this workspace that takes one more step than you might expect.
The workspace defines Bevy once, with its default features and the course's extras
(`dev`, `bevy_remote`, `bevy_feathers` and others), and a crate that writes

```toml
bevy = { workspace = true, default-features = false }
```

is still far from slim. With Cargo 1.100, the oldest the book supports, and this
workspace's edition, 2024, the key does turn Bevy's `default` feature off; older
Cargos, or edition 2021, ignore it, with a warning. But the features the workspace lists are inherited either way, and `dev`
alone brings `bevy_dev_tools`, which depends on Bevy's audio and rendering crates: for
the Pi's target such a crate's tree still holds 64 `bevy` crates, `wgpu` and
`alsa-sys`. A slim crate therefore declares Bevy itself, as this chapter's does:

```toml
[dependencies]
# Bevy, slim (Volume 1, Chapter 28). Not `bevy = { workspace = true }`, not
# even with `default-features = false`: the workspace's entry also lists
# features of its own (`dev`, `bevy_feathers`, ...), which every user
# inherits, and they bring rendering and audio back. So this crate declares
# Bevy itself, with what a headless service on a Pi needs.
bevy = { version = "0.20.1", default-features = false, features = [
    "std",            # the standard library
    "multi_threaded", # systems and tasks on several threads
    "async_executor", # the task pools' executor
    "bevy_log",       # LogPlugin and the info! family
] }
# With `termination`, Bevy's Ctrl+C handler also catches SIGTERM (`systemctl
# stop`) and SIGHUP (a closed SSH session), as in Chapter 15.
ctrlc = { version = "3.5.2", features = ["termination"] }
```

Its dependency tree for the Pi's target holds 22 `bevy` crates; the windowed twin's,
`twin2-app`, holds 93, among them `alsa-sys`, `libudev-sys` and `wayland-sys`. The
difference shows up in build times and binary sizes, which Volume 1, Chapter 28
measured, and decisively when you cross-compile (below): the windowed twin does not
cross-compile without the Pi's C libraries. The price of slimness is independence:
Chapter 14's crate uses the workspace's Bevy, and so did every crate of the twin until
this chapter's piece of the twin (at the end of the chapter), so this crate carries
copies of Chapter 14's simulated bench and sensor, and of Chapter 13's in-process
broker.

### The twin of the drying bench

The edge twin, `examples/ch16_edge_twin/`, follows Chapter 14's drying bench. Its model
is the bench's own law: the heated plate approaches 50 °C while the relay is on and
22 °C while it is off, with a time constant of 8 s. The relay's measured state is the
model's input; the plate's temperature is its output, which the node also measures:

```rust
/// A first-order model of the heated plate, advanced exactly between the
/// times of the readings that drive it.
#[derive(Clone, Debug)]
pub struct PlateModel {
    pub ambient_c: f64,
    pub heated_c: f64,
    pub tau_s: f64,
    /// The predicted temperature at `at_s`, once a measurement started it.
    predicted: Option<f64>,
    at_s: f64,
    relay: bool,
}

impl PlateModel {
    /// The bench's nominal parameters.
    pub fn nominal() -> Self {
        Self {
            ambient_c: AMBIENT_C,
            heated_c: HEATED_C,
            tau_s: TIME_CONSTANT_S,
            predicted: None,
            at_s: 0.0,
            relay: false,
        }
    }

    /// Moves the prediction forward to `to_s` with the current relay state:
    /// `T(t + dt) = target + (T(t) - target) e^(-dt / tau)`.
    fn advance(&mut self, to_s: f64) {
        if let Some(t) = self.predicted.as_mut() {
            let dt = (to_s - self.at_s).max(0.0);
            let target = if self.relay {
                self.heated_c
            } else {
                self.ambient_c
            };
            *t = target + (*t - target) * (-dt / self.tau_s).exp();
        }
        self.at_s = self.at_s.max(to_s);
    }

    /// The relay was measured `on` at `at_s`: an input of the model.
    pub fn relay(&mut self, on: bool, at_s: f64) {
        self.advance(at_s);
        self.relay = on;
    }

    /// The plate was measured at `at_s`: returns the residual, measured
    /// minus predicted at that same instant. The first measurement only
    /// starts the model.
    pub fn measured(&mut self, celsius: f64, at_s: f64) -> Option<f64> {
        self.advance(at_s);
        match self.predicted {
            Some(predicted) => Some(celsius - predicted),
            None => {
                self.predicted = Some(celsius);
                None
            }
        }
    }

    pub fn predicted(&self) -> Option<f64> {
        self.predicted
    }
}
```

The model is advanced exactly, from one reading's time to the next, rather than by a
fixed step: a reading's device time, mapped onto the app's timeline, is the only clock
that matters (Chapter 6's "Two clocks"), and comparing at the instant of each
measurement is Chapter 17's rule for shadow mode. A residual alone is noisy, so an
alarm needs it to stay large:

```rust
/// Raises an alarm when the residual stays above a bound for several
/// measurements in a row, and clears it when it stays below half of it.
#[derive(Clone, Debug, Default)]
pub struct Drift {
    above: u32,
    below: u32,
    pub raised: bool,
}

impl Drift {
    pub const BOUND_K: f64 = 3.0;
    pub const COUNT: u32 = 3;

    /// Returns the new state when it changes.
    pub fn update(&mut self, residual: f64) -> Option<bool> {
        if residual.abs() > Self::BOUND_K {
            (self.above, self.below) = (self.above + 1, 0);
        } else if residual.abs() < Self::BOUND_K / 2.0 {
            (self.above, self.below) = (0, self.below + 1);
        }
        let changed = if !self.raised && self.above >= Self::COUNT {
            Some(true)
        } else if self.raised && self.below >= Self::COUNT {
            Some(false)
        } else {
            None
        };
        if let Some(raised) = changed {
            self.raised = raised;
        }
        changed
    }
}
```

![The edge twin: a link thread runs the MQTT client and maps the node's clock onto the app's; a channel carries link events to the receive system in PreUpdate, which feeds the Shadow resource (the plate model and the drift alarm) and sends the model's outputs back through a second channel; the report or the dashboard shows the Shadow resource.](../images/ch16-edge-twin.svg)

The twin talks to the broker through Volume 1, Chapter 13's bridge: a thread with its
own tokio runtime, and channels to and from the app. `twin2-io` (Chapter 5) does this
in full, but it brings the workspace's Bevy; in a slim build, the thread and two
channels are a few dozen lines (`link.rs`). What crosses the channel is small:

```rust
/// What the link thread tells the app.
#[derive(Debug)]
pub enum LinkEvent {
    /// The twin's own connection to the broker.
    Broker(bool),
    /// The node's status: `online`, or `offline` (its last will).
    Node(bool),
    /// A reading of one of the node's points, dated on the app's timeline
    /// (seconds since the program started).
    Reading {
        point: String,
        value: f64,
        at_s: f64,
        good: bool,
    },
}
```

One resource holds the twin's view of the bench, and one system in `PreUpdate` drains
the channel and applies every reading in the order the node sent them:

```rust
/// Drains the link's channel once per update, in the order the node sent
/// its messages, and publishes the twin's outputs for each comparison.
fn receive(
    link: Res<Link>,
    epoch: Res<Epoch>,
    mut shadow: ResMut<Shadow>,
    mut noted: MessageWriter<Noted>,
) {
    for event in link.events.try_iter() {
        let mut notes = Notes::new(epoch.now_s());
        match event {
            LinkEvent::Broker(up) if up != shadow.broker_up => {
                shadow.broker_up = up;
                let state = if up { "connected" } else { "lost" };
                notes.event(format!("link: broker {state}"));
            }
            LinkEvent::Node(online) if online != shadow.node_online => {
                shadow.node_online = online;
                let state = if online {
                    "online"
                } else {
                    "offline (its last will)"
                };
                notes.event(format!("{}: {state}", shadow.node));
            }
            LinkEvent::Reading {
                point,
                value,
                at_s,
                good,
            } => {
                let compared = shadow.apply(&point, value, at_s, good, &mut notes);
                if let Some((predicted, residual)) = compared {
                    publish(&link, &shadow, at_s, predicted, residual);
                }
            }
            _ => {}
        }
        noted.write_batch(notes.lines);
    }
}
```

```rust
/// One reading of the node: the relay drives the model, the temperature
/// is compared with it. Returns the prediction and the residual after a
/// comparison.
fn apply(
    &mut self,
    point: &str,
    raw: f64,
    at_s: f64,
    good: bool,
    notes: &mut Notes,
) -> Option<(f64, f64)> {
    let address = format!("{}/{point}", self.node);
    let value = self.tags.by_address(&address)?.engineering(raw);
    match point {
        // An input of the model: the relay's measured state.
        "relay" => {
            let on = value > 0.5;
            if self.relay.is_some_and(|was| was != on) {
                let state = if on { "on" } else { "off" };
                notes.event(format!("model: relay {state} (measured)"));
            }
            self.model.relay(on, at_s);
            self.relay = Some(on);
            None
        }
        // The output the model predicts and the node measures. The node
        // measures once a second, and its refresh repeats the latest
        // measurement: compare each one once.
        "temp" if good && at_s - self.last_temp_at_s > 0.5 => {
            self.last_temp_at_s = at_s;
            self.measured_c = Some(value);
            let Some(residual) = self.model.measured(value, at_s) else {
                notes.event(format!("model: starts at {value:.2} degC"));
                return None;
            };
            let predicted = value - residual;
            self.residual_k = Some(residual);
            self.largest_residual_k = self.largest_residual_k.max(residual.abs());
            self.history.push_back((at_s, value, predicted));
            if self.history.len() > 120 {
                self.history.pop_front();
            }
            notes.measurement(
                at_s,
                format!(
                    "temp {value:6.2} degC, model {predicted:6.2}, \
                     residual {residual:+6.2} K"
                ),
            );
            match self.drift.update(residual) {
                Some(true) => {
                    self.drift_raised_at_s.get_or_insert(at_s);
                    let text = format!(
                        "twin: DRIFT, the plate is {residual:+.1} K off its model"
                    );
                    notes.event(text);
                }
                Some(false) => notes.event("twin: drift cleared".into()),
                None => {}
            }
            Some((predicted, residual))
        }
        "parts" => {
            self.parts = Some(value);
            None
        }
        "interlock" => {
            if self.interlock.is_some_and(|i| i != value) {
                let why = Interlock::from_code(value as i32);
                let why = why.map_or("unknown", Interlock::describe);
                notes.event(format!("{}: interlock {why}", self.node));
            }
            self.interlock = Some(value);
            None
        }
        _ => None,
    }
}
```

Which signals drive the model and which are only compared is a property of the setup,
as Chapter 17 put it: here the relay is an input, the temperature an output, and the
twin never commands anything. It publishes its prediction, the residual and the alarm
as Chapter 13's JSON values on `plant/bench/temp_model`, `.../temp_residual` and
`.../drift`, which the bridge carries to the plant with the gateway's.

Without options, the bench runs in the process: a broker, the simulated node, and a
stand-in for its operator panel, which sends the node its heartbeat and switches the
heater on at 1.5 s. At 8 s the heater's thermostat fails, and the plate heads for
90 °C:

```sh
cargo run -p ch16-raspberry-pi --example ch16_edge_twin | cat
```

```text
edge twin: following bench-1 through 127.0.0.1:55076
 0.05  link: broker connected
 0.05  bench-1: online
 1.02  model: starts at 22.00 degC
 1.52  operator: switches the heater on
 1.52  node: relay on at 22.0 degC
 1.54  model: relay on (measured)
 2.02  temp  23.68 degC, model  23.68, residual  -0.00 K
 3.02  temp  26.77 degC, model  26.78, residual  -0.00 K
...
 7.02  temp  35.92 degC, model  35.92, residual  -0.00 K
 8.02  bench: the heater's thermostat fails
 8.03  temp  37.61 degC, model  37.58, residual  +0.03 K
 9.03  temp  43.77 degC, model  39.04, residual  +4.73 K
10.03  temp  49.20 degC, model  40.33, residual  +8.87 K
11.03  temp  54.00 degC, model  41.46, residual +12.54 K
11.04  twin: DRIFT, the plate is +12.5 K off its model
12.03  temp  58.24 degC, model  42.47, residual +15.77 K
13.03  node: relay off at 62.0 degC: over temperature
13.03  temp  61.98 degC, model  43.36, residual +18.62 K
13.06  bench-1: interlock over temperature
13.06  model: relay off (measured)
14.03  temp  57.28 degC, model  40.85, residual +16.43 K
15.03  temp  53.13 degC, model  38.63, residual +14.50 K
15.05  bench-1: interlock none
largest residual 18.62 K, drift raised at 11.03 s
```

While the thermostat works, model and plate agree to a few hundredths of a degree. A
second after it fails, the residual is almost 5 K; the twin raises its alarm at 11 s,
at 54 °C, and the node's own interlock trips at 13 s, at 62 °C. On this bench the
difference is two seconds, because its time constant is eight; a real plate with a time
constant of ten minutes would give minutes of warning. The two do different jobs: the
node acts, at a limit, without asking anyone; the twin notices that the plant no longer
behaves like its model, long before any limit, and tells a person. The model does not
correct itself after the interlock: shadow mode compares, and re-synchronizing a model
is a decision of its own.

In a terminal the program shows a dashboard instead, Chapter 15's way: drawn at ten
frames per second from the same resource, with Q to quit. `--frames` prints it as text,
here at 12.5 s:

```sh
cargo run -p ch16-raspberry-pi --example ch16_edge_twin -- --frames 12.5
```

```text
 Edge twin - bench-1 online - broker connected - 12.5 s
┌ Plate temperature, degC ───────────────────────────────┐┌ Bench ─────────────────────┐
│70│                                                     ││ measured   58.23 degC      │
│  │                                                     ││ model      42.47 degC      │
│  │                               ▄                     ││ residual   +15.76 K        │
│  │                            ▗▄▀                      ││ relay      on              │
│  │                          ▄▞▘                        ││ interlock  none            │
│45│                       ▗▞▀                           ││ parts      5               │
│  │                     ▗▗▄▄▞▀▀▀▀▀▀                     ││                            │
│  │               ▄▄▞▀▀▀▀▘                              ││ drift      RAISED at 11.0 s│
│  │         ▗▄▄▀▀▀                                      ││                            │
│  │     ▗▄▀▀▘                                           ││                            │
│20│                                                     ││                            │
│  └─────────────────────────────────────────────────────││                            │
│  0                                                 20 s││                            │
└────────────────────────────────────────────────────────┘└────────────────────────────┘
┌ Events ──────────────────────────────────────────────────────────────────────────────┐
│   1.03  model: starts at 22.00 degC                                                  │
│   1.51  operator: switches the heater on                                             │
│   1.54  model: relay on (measured)                                                   │
│   8.02  bench: the heater's thermostat fails                                         │
│  11.03  twin: DRIFT, the plate is +12.5 K off its model                              │
└──────────────────────────────────────────────────────────────────────────────────────┘
 Q quit
largest residual 15.76 K, drift raised at 11.03 s
```

The two curves part at 8 s: the upper is the measured plate, the lower the model. On the
Pi, `ch16_edge_twin --broker 127.0.0.1:1884` follows the real node through the loopback
listener until Ctrl+C or SIGTERM; started over `ssh -t`, it shows the dashboard, and
as a service it prints its report to the journal (Chapter 15's "Over SSH and on a
Raspberry Pi"). Built for the Pi, it ran in an arm64 Debian 12 container and told the
same story: drift at 11.03 s, the interlock at 13.03 s.

## A touch panel, after measuring

A screen on the cabinet door, showing the line, is a tempting next step: the Pi has
display outputs and supports touchscreens, and Bevy runs on Linux. But Bevy renders
through wgpu, which on the Pi uses Mesa's Vulkan driver for the board's GPU (VideoCore
VI on the Pi 4, VideoCore VII on the Pi 5), and a 3D view that is smooth on a
workstation may not be smooth there. Measure before you plan around it, on the exact
board and display you will install.

`examples/ch16_panel_bench.rs` is that measurement. It shows a 2D panel (the line's five
stations as tiles that change state, a trend of 300 points, text) and then a 3D view of
the same stations, lit, with shadows and moving parts, at the 800×480 pixels of the
Raspberry Pi Touch Display by default. It needs rendering, which the crate's slim Bevy
does not have, so it sits behind a feature of the crate, as Volume 1, Chapter 28
suggested:

```toml
[features]
# A windowed panel needs rendering, which a headless service does not. The
# feature adds it for `ch16_panel_bench` only:
#   cargo run -p ch16-raspberry-pi --example ch16_panel_bench --features panel
panel = [
    "bevy/2d_bevy_render",
    "bevy/3d_bevy_render",
    "bevy/ui_bevy_render",
    "bevy/bevy_winit",
    "bevy/x11",
    "bevy/default_font",
]
screenshots = ["panel", "bevy/bevy_ci_testing"]

[[example]]
name = "ch16_panel_bench"
required-features = ["panel"]
```

```sh
cargo run -p ch16-raspberry-pi --example ch16_panel_bench --features panel
```

![The panel benchmark's 3D view: five station boxes on a floor, lit from the side with shadows, and a row of parts moving past them.](../images/screens/ch16_panel_bench.png)

What to measure took two attempts. The first version turned vsync off, to measure how
long a frame takes; on macOS the 2D view still ran at exactly 16.68 ms, paced by the
window system. The program now measures what an operator sees: frames with vsync, their
mean, 95th percentile and worst, and how many took longer than 25 ms, which at 60 Hz
means a missed refresh. It also warms up for 120 frames, not 30, because Bevy compiles
its render pipelines in the background while the first frames are drawn, and those
frames were still late. On the Apple M4 Pro this book was written on, with other builds
running:

```text
Panel2d  mean  16.67 ms ( 60 fps)  p95  16.73 ms  worst  16.94 ms  late 0/300
Scene3d  mean  16.67 ms ( 60 fps)  p95  16.71 ms  worst  17.01 ms  late 0/300
```

Both views keep up with the display, which is all a panel needs. Runs vary with what
else the machine does: of three later runs, one had no late frame, one had four in the
2D view, and one, while other work kept the machine busy, about thirty in each view. So
measure on a board that does nothing else, and more than once. The question for a Pi is
the same: whether it keeps up, at the resolution of the display, with how many late
frames.

The panel also answers a build question. Built with `cargo-zigbuild` for the Pi, with
the features above (X11 only, no Wayland, no audio, no gamepads), the binary's only
shared libraries, as `readelf` lists them, are the C library and `libm`: X11, the
keyboard library and Vulkan are opened at run time. It ran in an arm64 Debian 13
container under Xvfb, where Bevy's adapter was Mesa's software renderer:

```text
adapter: llvmpipe (LLVM 19.1.7, 128 bits) (Vulkan)
Panel2d  mean  16.66 ms ( 60 fps)  p95  18.51 ms  worst  21.87 ms  late 0/300
Scene3d  mean  19.93 ms ( 50 fps)  p95  29.84 ms  worst  42.66 ms  late 31/300
```

That says the binary works on a Pi's operating system, and what a panel costs when the
CPU does the GPU's work, here on the container's share of the M4 Pro; an earlier run,
while other builds kept the machine busy, managed 25 and 8 frames per second. It says
nothing about a Pi's GPU. It is also what a Pi would show if Bevy found no hardware
Vulkan driver, which is why the first thing to check there is the adapter line Bevy
logs at startup. Raspberry Pi OS's desktop runs on
Wayland, where X11 programs run through XWayland; Bevy's `wayland` feature would need
the Pi's Wayland libraries at build time, which a cross build does not have.

> [!NOTE]
> **Not yet measured on a Pi:** `ch16_panel_bench --features panel` has not been run
> on a Pi 4 for this book. To measure it, build it in release mode and run it on
> Raspberry Pi OS's desktop (trixie), at 800x480 on the Touch Display and at 1920x1080
> on HDMI (`--size 1920x1080`); Bevy logs the graphics adapter at startup.

If the numbers are poor, there are options before giving up on a screen: a 2D panel
only, a lower resolution, fewer redraws (an operator panel changes a few times a
second, and Bevy's `WinitSettings` can make it redraw only on input or changes), the
panel on another device as a client of the Pi over BRP on the cabinet's own network
(Volume 1, Chapter 17), or no panel at all and the terminal dashboard over SSH. Volume 3
returns to remote views with replication.

## Cross-compiling and running as a service

Building on the Pi works, slowly: Volume 1, Chapter 28 measured 1,500 seconds of CPU
time for the course's Bevy on an M4 Pro, and a Pi 5 has a fraction of that machine's
power. The usual route is to cross-compile on the workstation for
`aarch64-unknown-linux-gnu`, the target of 64-bit Raspberry Pi OS. The compiler is the
easy part (`rustup target add aarch64-unknown-linux-gnu`); linking against the target's
C library is where it gets awkward, because your workstation has no ARM `libc` to link
against.

### `cargo-zigbuild`

`cargo-zigbuild` uses Zig's toolchain as the linker and C compiler. Zig ships the
headers and stubs of many glibc versions, and you choose the oldest one your binary may
need by appending it to the target:

```sh
cargo install cargo-zigbuild --locked
cargo zigbuild --release -p ch16-raspberry-pi --example ch16_gateway \
    --target aarch64-unknown-linux-gnu.2.36
```

Version 2.36 is Debian 12's glibc; Debian 13, under today's Raspberry Pi OS, has 2.41,
and a binary linked against the older version runs on both. With `cargo-zigbuild`
0.23.4 and Zig 0.16 the release build printed one warning from the linker
(`ignoring deprecated linker optimization setting '1'`), which is harmless. The
results, built on macOS:

| Program | Size, release |
|---|---|
| `ch16_gpio` | 0.8 MB |
| `ch16_i2c_sensor` | 0.7 MB |
| `ch16_can` | 1.1 MB |
| `ch16_gateway` | 4.7 MB |
| `ch16_edge_twin` (with the demo's broker and node) | 8.1 MB |
| `ch16_panel_bench` (`--features panel`) | 87.7 MB |

The GPIO and CAN binaries ran in the VM described earlier, the others in arm64 Debian
containers. What does not cross-compile this way is anything whose build script asks
`pkg-config` for the target's C libraries. The windowed twin is the example at hand:

```sh
cargo zigbuild -p twin2-app --target aarch64-unknown-linux-gnu.2.36
```

```text
error: failed to run custom build command for `alsa-sys v0.4.0`
...
  pkg-config has not been configured to support cross-compilation.
```

`wayland-sys` (Wayland) and `libudev-sys` (gamepads) fail the same way; before this
chapter's piece of the twin, so did `twin2-core`, at `wayland-sys`. The ways out
are features that leave those crates out (the slim build, or the panel's feature set),
a sysroot with the Pi's libraries for `pkg-config`, or a build on the Pi. `cross`, the
other well-known tool, builds in containers that carry a target's libraries; its last
crates.io release is 0.2.5, from February 2023, and its README says to install it from
Git. The book did not use it.

### A service

On the Pi, programs and their files live in a directory per release, and a link
`current` points at the one in use, so that an update is a copy and a switch, and a
rollback is a switch back:

```sh
rsync -a dist/ pi@line1-pi:/opt/ch16/2026-10-16/
ssh pi@line1-pi 'sudo ln -sfn /opt/ch16/2026-10-16 /opt/ch16/current \
    && sudo systemctl restart ch16-gateway'
```

Configuration and the tag map travel with the binary, as Chapter 1's files travel with
the twin. systemd starts the program with the board, restarts it after a crash, and
keeps its output in the journal (`deploy/systemd/ch16-gateway.service`):

```text
[Unit]
Description=Chapter 16 gateway: node messages to JSON for the plant
# The broker runs on the same Pi. The gateway reconnects by itself if the
# broker restarts, so it only asks to start after it.
Wants=mosquitto.service
After=network-online.target mosquitto.service

[Service]
Type=exec
# A user of its own, with no login. A program that uses GPIO or I2C also
# needs the groups that own those devices on Raspberry Pi OS:
#SupplementaryGroups=gpio i2c
User=ch16
Group=ch16
WorkingDirectory=/opt/ch16/current
ExecStart=/opt/ch16/current/ch16_gateway --serve --broker 127.0.0.1:1884 \
    --tags /opt/ch16/current/bench.tags.csv
# Restart after a crash, not after `systemctl stop`.
Restart=on-failure
RestartSec=2
# Standard output and error go to the journal; no color codes there.
Environment=NO_COLOR=1
# The service reads its files and writes nothing.
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
```

The service runs as a user of its own (`useradd --system --no-create-home ch16`), which
for a program that drives GPIO or reads I²C also needs the groups `gpio` and `i2c`.
`Restart=on-failure` restarts it after a crash, and `systemctl stop` sends SIGTERM,
which the programs of this chapter, and Chapter 15's with `ctrlc`'s `termination`
feature, turn into a clean exit. `systemd-analyze verify ch16-gateway.service` (systemd
257, Debian 13) accepted the unit, and caught a missing binary when one was introduced.

SD cards wear out under constant small writes, and a Pi in a cabinet writes all the
time unless you decide otherwise. Debian's Mosquitto logs to a file under `/var/log`,
and recordings and persistence files grow. The journal is the exception: Raspberry Pi
OS trixie keeps it in RAM (`Storage=volatile`, in `raspberrypi-sys-mods`'
`40-rpi-volatile-storage.conf`), which spares the card but loses the logs at every power
cut, including those of whatever caused it. A drop-in in `/etc/systemd/journald.conf.d/`
with `Storage=persistent` and a `SystemMaxUse` keeps them, at the price of the writes.
Put what must survive a power cut on an SSD (the Pi 5 has a PCIe connector for one; a
Pi 4 boots from USB), send logs off the board where you can, and choose Mosquitto's
`autosave_interval` with the card in mind.

## CAN with `socketcan`

CAN is the bus of vehicles, and in a plant it connects drives, battery systems,
encoders and the automated guided vehicles of Chapter 12. Frames carry an identifier
and up to eight bytes; which bytes mean what is the device's documentation, often in
the form of a higher-layer protocol such as CANopen or J1939, which this chapter names
but does not teach. On Linux, a CAN controller is a network interface, `can0`, and
SocketCAN gives programs sockets that read and write frames.

A Pi has no CAN controller of its own. CAN HATs add one, usually Microchip's MCP2515 on
the SPI bus, with a transceiver: Raspberry Pi's kernel builds its driver as a module,
and an overlay in `config.txt` describes the wiring, such as
`dtoverlay=mcp2515-can0,oscillator=16000000,interrupt=25` (the HAT's documentation gives
its crystal's frequency and interrupt pin). Then the interface comes up with its bit
rate, `sudo ip link set can0 up type can bitrate 500000`.

The tag map gains CAN addresses, in the same `address` column that holds Modbus
registers in Chapter 13 (`assets/drive.tags.csv`):

```text
tag,station,kind,unit,address,scale,offset,period_s,timeout_s,deadband,low,high
drive.status,Belt,sensor,code,can:0x181:0:u16,,,0.1,,,,
drive.enabled,Belt,sensor,bool,can:0x181:0:bit2,,,0.1,,,,
drive.speed,Belt,sensor,rpm,can:0x181:2:i16,,,0.1,,,,
drive.current,Belt,sensor,A,can:0x181:4:u16,0.01,,0.1,,,,
drive.temp,Belt,sensor,degC,can:0x281:0:i16,0.1,,1,,,,80
```

```rust
/// Where a value sits in a CAN frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanAddress {
    pub id: u32,
    pub byte: usize,
    pub kind: CanType,
    pub big_endian: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanType {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    Bit(u8),
}

impl CanType {
    fn len(self) -> usize {
        match self {
            Self::U8 | Self::I8 | Self::Bit(_) => 1,
            Self::U16 | Self::I16 => 2,
            Self::U32 | Self::I32 => 4,
        }
    }
}

impl CanAddress {
    pub fn parse(address: &str) -> Result<Self, String> {
        let bad = || format!("not a CAN address: `{address}`");
        let mut parts = address.split(':');
        if parts.next() != Some("can") {
            return Err(bad());
        }
        let id = parts.next().ok_or_else(bad)?;
        let id = match id.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => id.parse(),
        }
        .map_err(|_| bad())?;
        let byte: usize = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let kind = match parts.next().ok_or_else(bad)? {
            "u8" => CanType::U8,
            "i8" => CanType::I8,
            "u16" => CanType::U16,
            "i16" => CanType::I16,
            "u32" => CanType::U32,
            "i32" => CanType::I32,
            bit => match bit.strip_prefix("bit").map(str::parse::<u8>) {
                Some(Ok(n)) if n < 8 => CanType::Bit(n),
                _ => return Err(bad()),
            },
        };
        let big_endian = match (parts.next(), parts.next()) {
            (None, _) => false,
            (Some("be"), None) => true,
            _ => return Err(bad()),
        };
        // The value must end within the frame's eight bytes.
        if id > 0x1FFF_FFFF || byte > 8 - kind.len() {
            return Err(bad());
        }
        Ok(Self {
            id,
            byte,
            kind,
            big_endian,
        })
    }

    /// The raw value in a frame's data, if the frame is long enough.
    pub fn decode(&self, data: &[u8]) -> Option<f64> {
        let bytes = data.get(self.byte..self.byte + self.kind.len())?;
        let mut word = [0u8; 4];
        word[..bytes.len()].copy_from_slice(bytes);
        if self.big_endian {
            word[..bytes.len()].reverse();
        }
        let raw = u32::from_le_bytes(word);
        Some(match self.kind {
            CanType::U8 | CanType::U16 | CanType::U32 => f64::from(raw),
            CanType::I8 => f64::from(i8::from_le_bytes([word[0]])),
            CanType::I16 => f64::from(i16::from_le_bytes([word[0], word[1]])),
            CanType::I32 => f64::from(i32::from_le_bytes(word)),
            CanType::Bit(n) => f64::from((raw >> n) & 1),
        })
    }
}
```

`examples/ch16_can.rs` opens the interface with `socketcan`'s tokio socket and asks the
kernel for two things: to drop every frame whose identifier the tag map does not name,
and to stamp every frame it keeps on arrival:

```rust
/// Opens the interface for the identifiers the tag map names: the kernel
/// drops every other frame before it reaches the program, and stamps the
/// ones it keeps on arrival.
fn open(interface: &str, tags: &[CanTag]) -> Result<CanSocket> {
    let socket = CanSocket::open(interface)
        .map_err(|e| format!("cannot open {interface}: {e}"))?;
    let mut ids: Vec<u32> = tags.iter().map(|t| t.address.id).collect();
    ids.sort_unstable();
    ids.dedup();
    // A filter matches when `received_id & mask == id & mask`.
    let filters: Vec<CanFilter> = ids
        .iter()
        .map(|&id| CanFilter::new(id, socketcan::id::CAN_SFF_MASK))
        .collect();
    socket.set_filters(&filters)?;
    socket.set_recv_timestamp(true)?;
    Ok(socket)
}
```

```rust
received = socket.read_frame_with_timestamp() => {
    let (frame, arrived) = received?;
    // How long the frame waited between the kernel's stamp
    // and this program.
    if let Ok(waited) = SystemTime::now().duration_since(arrived) {
        latency_us.push(waited.as_secs_f64() * 1e6);
    }
    let id = frame.raw_id();
    *frames.entry(id).or_default() += 1;
    for tag in tags.iter_mut().filter(|t| t.address.id == id) {
        if let Some(raw) = tag.address.decode(frame.data()) {
            tag.value = Some(tag.row.engineering(raw));
        }
    }
}
```

Without a HAT, Linux's virtual CAN driver, `vcan`, gives you a bus without wires: every
frame written to `vcan0` reaches every other socket on it. With `--simulate-drive`, the
program adds a drive that reports like a CANopen device and ramps up to 1450 rpm. In
the chapter's VM:

```sh
# A virtual CAN interface: frames written to it reach every other socket on
# it, as on a bus, without a controller or a transceiver.
ip link add dev vcan0 type vcan
ip link set vcan0 up
```

```text
--- ch16_can --interface vcan0 --simulate-drive --for 4
vcan0: listening for 0x181, 0x281
    t status code enabled bool  speed rpm  current A  temp degC  frames
  1.0     0x0027       true     290.00       3.00      31.20  0x181:10 0x281:1
  2.0     0x0027       true    1015.00       3.00      31.30  0x181:10 0x281:1
  3.0     0x0027       true    1450.00       1.20      31.40  0x181:10 0x281:1
  4.0     0x0027       true    1450.00       1.20      31.50  0x181:10 0x281:1
44 frames; from the kernel's stamp to the program: median 1646 us
--- ch16_can (can0 does not exist here)
ch16_can: cannot open can0: No such device (os error 19)
```

Status word 0x0027 is CiA 402's "operation enabled", and bit 2 says so on its own; the
current is high while the drive accelerates. The ESP32 can sit on the same bus: its
TWAI controller (the name Espressif gives its CAN controller), with an external
transceiver, has a driver in `esp-hal` 1.2 for the S3, among the unstable ones (not yet
for the S31), and it implements the `embedded-can` traits, as `socketcan`'s frames do.

> [!NOTE]
> **Not yet run on hardware:** `ch16_can` has not been run on a real bus for this
> book. With an MCP2515 CAN HAT on a Pi 4, enabled by its `dtoverlay` line, and a
> second CAN device on the bus (or `cansend` on another machine), `ch16_can --for 5`
> shows the frames.

## The twin, version 2

Chapter 14 fed the twin's Mill from an ESP32 node (`--node`), Chapter 17 compared the
Mill with the model in shadow mode (`--shadow`), and Chapter 13 published the twin's
signals through a broker (`--mqtt`). On a Pi next to the line, all three run in the
twin's headless binary, at real speed:

```sh
twin2-headless --serve --plant line1-node --speed 1 --shadow \
    --node line1-mill@mqtt:127.0.0.1:1884 --mqtt 127.0.0.1:1884
```

This chapter's piece of the twin is getting that binary onto the Pi: built for 64-bit
ARM, slim, as a service, behind the Pi's broker and its bridge. Nothing in the model
changes, and the work is almost entirely in the manifests.

### The twin's crates, slim

Every crate of the twin declared `bevy = { workspace = true }`, so even `twin2-core`,
which uses only the ECS, compiled rendering, windows and audio. Each now declares the
Bevy the model needs (`crates/twin2-core/Cargo.toml`; `twin2-io`, `twin2-signals`,
`twin2-scenarios`, `twin2-control`, `twin2-protocols` and `twin2-recording` declare
the same):

```toml
# Bevy with what the model needs, and no rendering, windows or audio: the
# crate runs under `MinimalPlugins` (Volume 1, Chapter 27), and a headless
# build of the twin, such as the Raspberry Pi's (Volume 2, Chapter 16),
# should compile none of them either. Not the workspace's entry, whose
# features (rendering, `dev`, `bevy_feathers`, ...) every user inherits. The
# windowed binary gets the rest through `twin2-viz`: Cargo unifies the
# features of one build, so `-p twin2-app` builds the full Bevy and
# `-p twin2-edge` this one.
bevy = { version = "0.20.1", default-features = false, features = [
    "default_app",              # assets, log, states, executor, type registry
    "std",
    "multi_threaded",
    "serialize",                # serde for Bevy's types (saved scenarios)
    "bevy_world_serialization", # world snapshots (saved scenarios)
] }
```

Only the windowed binary needs more, and `twin2-app` now says so with features of its
own:

```toml
# Bevy as the headless binary needs it: the twin's crates' features (see
# twin2-core's manifest). The window's rendering and the Remote Protocol
# come with the features below.
bevy = { version = "0.20.1", default-features = false, features = [
    "default_app",
    "std",
    "multi_threaded",
    "serialize",
    "bevy_world_serialization",
] }
```

```toml
# The windowed binary `twin2-app`: the 3D view and its panels, with Bevy's
# rendering; the Remote Protocol of `twin2-headless --serve`, which in
# Bevy 0.20 brings Bevy's audio and rendering crates along; and the physical
# mode, `--physical` (Volume 2, Chapter 8), which brings Avian. All three on
# by default; a build without them (`twin2-edge`, Volume 2, Chapter 16) is
# the headless twin alone.
default = ["window", "brp", "physics"]
window = ["dep:twin2-viz", "bevy/default"]
brp = ["bevy/bevy_remote"]
physics = ["dep:twin2-physics", "twin2-viz?/physics"]
```

The third feature, `physics`, is Chapter 8's physical mode, which brings Avian; the
Pi's twin runs the discrete mode, and leaves it out with the other two. The binary
`twin2-app` has `required-features = ["window"]`. A plain `cargo build -p
twin2-app` builds exactly what it built before, the same compiled Bevy included,
because `twin2-viz` still asks for the workspace's Bevy and Cargo unifies the features
of one build. `brp` is the surprise. In Bevy 0.20 the facade's `bevy_remote` feature
enables the remote crate's own `bevy_render` feature, and `bevy_remote` depends on
`bevy_dev_tools`, which depends on `bevy_audio` unconditionally: the Remote Protocol
alone brings `wgpu` and `alsa-sys` into a headless build. So the headless binary adds
it through a small plugin that is empty without the feature, which keeps the order of
its plugins as it was:

```rust
/// The Bevy Remote Protocol on 127.0.0.1:15702 with the twin's own methods,
/// in builds with the feature `brp` (the default). `twin2-edge` leaves it
/// out: in Bevy 0.20, `bevy_remote` brings the audio and rendering crates
/// along (Volume 2, Chapter 16).
struct RemoteTwinPlugin;

impl Plugin for RemoteTwinPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "brp")]
        app.add_plugins((
            RemotePlugin::default()
                .with_method_main("twin/kpis", kpis_method)
                .with_method_main("twin/save", save_method)
                .with_method_main("twin/load", load_method),
            RemoteHttpPlugin::default(),
        ));
        #[cfg(not(feature = "brp"))]
        let _ = app;
    }
}
```

Three checks say the model did not notice. The batch run of `twin2-headless --hours 8
--seed 42` printed the same report and wrote the same hourly CSV, byte for byte, from
the slim build as from the full one; Chapter 17's golden recording test passed; and
every test of the twin's crates passed in a slim build. One test needed more:
`twin2-core`'s check that shuffled schedules give the same results uses
`ScheduleBuildSettings::shuffle_seed`, which exists only with Bevy's `debug` feature,
so `twin2-core` asks for it as a dev-dependency.

### `twin2-edge`

The binary for the Pi is a crate of its own, `crates/twin2-edge`, without code of its
own: it compiles `twin2-headless`'s source against `twin2-app` without its default
features.

```toml
# The edge binary is `twin2-headless`, from twin2-app's source, built here
# without the window and without the Remote Protocol. Cargo resolves the
# features of one build together, and this package asks `twin2-app` for
# neither, so `cargo build -p twin2-edge` compiles no rendering, no windows
# and no audio. Its plants are twin2-app's: `assets/` next to the binary.
[[bin]]
name = "twin2-edge"
path = "../twin2-app/src/bin/twin2-headless.rs"
```

```toml
twin2-app = { path = "../twin2-app", default-features = false }
# What `twin2-headless.rs` names directly. Bevy with the twin's own
# features (see twin2-core's manifest).
bevy = { version = "0.20.1", default-features = false, features = [
    "default_app",
    "std",
    "multi_threaded",
    "serialize",
    "bevy_world_serialization",
] }
twin2-control = { path = "../twin2-control" }
twin2-core = { path = "../twin2-core" }
twin2-scenarios = { path = "../twin2-scenarios" }
serde_json = { workspace = true, optional = true }
```

Its dependency tree for the Pi holds 53 `bevy` crates where the windowed twin's holds
93, and none of `wgpu`, `alsa-sys`, `wayland-sys` or `libudev-sys`. What C code is left,
`rustls`'s cryptography (`aws-lc-sys`, `ring`) under `rumqttc`, `zstd` and `lz4` under
MCAP, and Lua under Chapter 4's rules, Zig compiles:

```sh
cargo zigbuild --release -p twin2-edge --target aarch64-unknown-linux-gnu.2.36
```

On the M4 Pro the release build took 87 s (950 s of CPU time) and produced a binary of
64 MB: the whole headless twin, with the OPC UA and Modbus servers, Chapter 4's
scripting host and Chapter 17's MCAP recorder, which `twin2-headless` offers on the Pi
as everywhere. Built for the Mac, the same slim binary also passed the crate's test,
which runs it against a broker and Chapter 14's simulated station node in the test's
own process and checks that the node is followed, the Mill compared and the values
published.

### Values that survive the uplink

Chapter 13's publisher sends values with QoS 0, and the uplink section above showed
that a bridge keeps only QoS 1 and 2 messages while the plant is away. A builder method
changes that without changing Chapter 13's default
(`crates/twin2-protocols/src/mqtt/publisher.rs`), and `twin2-headless` passes it on as
`--mqtt-qos 1`:

```rust
/// The quality of service of the published values: QoS 0 by default,
/// since the next value replaces a lost one. A broker's bridge queues
/// only QoS 1 and 2 while its uplink is down, so a twin whose values
/// must survive an outage publishes with QoS 1 (Volume 2, Chapter 16).
pub fn qos(mut self, qos: QoS) -> Self {
    self.qos = qos;
    self
}
```

### On the Pi

On the Pi, systemd runs the edge binary with the options from the beginning of this
section (`crates/twin2-edge/deploy/systemd/twin2-edge.service`):

```text
[Unit]
Description=Twin, version 2, at the edge: the line's twin in shadow mode
Wants=mosquitto.service
After=network-online.target mosquitto.service

[Service]
Type=exec
User=twin2
Group=twin2
# The binary and its plants (assets/) live in one directory per release,
# /opt/twin2-edge/current points at the one in use. Scenarios and
# recordings would go to the state directory.
StateDirectory=twin2-edge
WorkingDirectory=/var/lib/twin2-edge
ExecStart=/opt/twin2-edge/current/twin2-edge --serve --plant line1-node \
    --speed 1 --hours 8 --shadow --node line1-mill@mqtt:127.0.0.1:1884 \
    --mqtt 127.0.0.1:1884 --mqtt-qos 1 --report
# One shift per run: after eight hours the report, with the shadow table,
# goes to the journal, and systemd starts the next shift.
Restart=always
RestartSec=2
Environment=NO_COLOR=1
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
```

The plants travel with the binary: without `BEVY_ASSET_ROOT` and `CARGO_MANIFEST_DIR`,
Bevy looks for `assets/` next to the executable, so a release directory holds
`twin2-edge` and a copy of `twin2-app`'s `assets/`. The edge twin talks to the broker
on the loopback listener of `ch16.conf`, and a bridge of its own carries its topics,
and the Mill node's, to the plant (`deploy/mosquitto/twin2-edge.conf`):

```text
connection plant-line1
address plant-broker:1883
bridge_protocol_version mqttv50
# The twin's signals and its status (`--mqtt-qos 1`, so the bridge keeps
# them while the plant is away), and the Mill node's readings and status,
# for a twin on the plant side that follows the node too.
topic twin/# out 1
topic plant/line1-mill/# out 1
topic plant/status/line1-mill out 1
cleansession false
local_cleansession false
keepalive_interval 5
restart_timeout 2 10
```

The book ran the line's Pi in containers, as for the gateway. On the nodes' network,
`twin2-sim-node`, the crate's second binary, played the ESP32 at the Mill: Chapter 14's
station node, the firmware's own logic, over MQTT. "The Pi" was Debian trixie with
Debian's Mosquitto 2.0.21, `ch16.conf` and the edge twin's bridge; `systemd-analyze
verify` accepted the unit there, and the edge twin, built for the Pi as above, ran in a
`tmux` session, as an SSH session would show it. A plant broker and a subscriber sat on
the plant's network. The run lasted a quarter of an hour at real speed (`--hours
0.25`), and five minutes into it the Pi lost the plant's network for 25 s. Fourteen
minutes in, the dashboard showed:

```text
 Line 1 - pump housings · seed 42                                  0.2 h · 1x real time
█████████████████████████████████████0.2 of 0.25 h ████████████████████████████████
┌ Stations ────────────────────────────────────────────────────────────────────────────┐
│station  avail   perf   qual    OEE   util starved blocked fails status               │
│Saw      57.3%  81.7% 100.0%  46.9%  48.5%   0.1%    8.8%      1 Working              │
│Mill    100.0%  76.2% 100.0%  76.2%  87.5%  12.5%    0.0%      0 Starved bottleneck   │
│Drill   100.0%  71.9% 100.0%  71.9%  82.8%  17.2%    0.0%      0 Starved              │
│Wash    100.0%  59.6% 100.0%  59.6%  69.5%  30.5%    0.0%      0 Working              │
│Inspect 100.0%  54.3%  94.1%  51.1%  60.9%  39.1%    0.0%      0 Starved              │
└──────────────────────────────────────────────────────────────────────────────────────┘
┌ Line ──────────────────────────┐┌ Good parts per hour, last 0 h ─────────────────────┐
│ output     16 good, 1 scrap    ││                                                    │
│ failures   1                   ││                                                    │
│ throughput 68.2 parts/h        ││                                                    │
│ lead time  5.0 min             ││                                                    │
│ WIP        3 now, 7.41 avg     ││                                                    │
│ line OEE   93.7 %              ││                                                    │
...
 Space pause · N next hour · Tab failures · Q stop and report
```

At that moment `ps` gave the edge twin 75 MB of resident memory and 6.9 % of one core,
averaged over the run, in a container on the M4 Pro. When the quarter of an hour was
over, the report closed with the node and the shadow comparison:

```text
Line KPIs after 0.2 h
  output        17 good, 1 scrapped, 1 failures
  throughput    68.0 parts/h
...
Node line1-mill: Connected, 2762 values, 3 sensors fed, 0 unknown addresses

Shadow mode: working time per good part, measured by the plant and predicted by the model
  station   parts  measured     model   residual (± standard error)
  Mill         11   67.01 s   55.56 s   +11.45 ± 4.02 s
```

Chapter 14's demonstration, run for the same quarter of an hour from the same seed at
sixty times real speed, gives +11.45 ± 4.01 s: the comparison does not care whether the
node lives in the twin's process or behind a broker on another computer. Eleven parts
are a small sample, though. Over Chapter 14's half hour the residual settles at
+5.45 s, close to the five seconds by which the simulated station is built to be slower
than the model. The plant's side saw the cut, and what
the bridge kept (times in UTC; the Mill's `busy` signal, the residual and the
statuses):

```text
02:39:41 twin/mill/busy {"value":true,"time":1792118381480,"quality":"good"}
02:39:49 $SYS/broker/connection/line1-pi.plant-line1/state 0
02:40:11 $SYS/broker/connection/line1-pi.plant-line1/state 1
02:40:11 twin/mill/busy {"value":true,"time":1792118382482,"quality":"good"}
02:40:11 twin/mill/busy {"value":true,"time":1792118383484,"quality":"good"}
...
02:40:11 twin/mill/busy {"value":false,"time":1792118410510,"quality":"good"}
02:40:11 twin/status/line1-node online
...
02:40:11 twin/mill/cycle_residual {"value":4.232904206987506,"time":1792118410510,"quality":"good"}
02:40:11 twin/mill/busy {"value":false,"time":1792118411511,"quality":"good"}
...
02:49:42 twin/status/line1-node offline
```

Every value of the outage arrived when the bridge came back, in order and with the time
it was measured. Some arrived twice, and the retained statuses several times: QoS 1
means at least once, which values that carry their own time can afford. At the end the
twin left cleanly and said `offline`.

> [!NOTE]
> **Not yet run for a shift:** `twin2-edge` has not run as a service at a real station
> for this book. Such a run, on a Pi 4 with Raspberry Pi OS (trixie), Mosquitto with
> `ch16.conf` and `twin2-edge.conf`, and the `twin2-node` firmware of Chapter 14 on an
> ESP32 at the station, shows the shadow table in the journal, the service's resident
> memory and CPU load, and, at the end of the shift, the Pi's temperature and
> throttling (`vcgencmd measure_temp`, `vcgencmd get_throttled`).

## When not to use a Raspberry Pi

- **Hard real-time I/O.** Closed loops with deadlines, counting fast pulses, generating
  waveforms: an ESP32 (Chapter 14) or a PLC. Linux timestamps edges well and reacts to
  them without guarantees.
- **Harsh environments.** Temperature ranges, 24 V supplies, DIN rails, vibration and
  certification are not a hobby board's: an industrial PC, or an industrial device
  built around a Raspberry Pi Compute Module, gives you the same software stack in a
  housing made for the cabinet.
- **Only a broker.** If the plant already runs a broker on a server, nodes on the same
  network need no Pi; it earns its place when it separates networks, buffers, or
  computes near the line.
- **Safety.** Never, whatever the program does.
- **One sensor, once.** A USB adapter and a laptop answer a question faster than a
  deployed service.

## Common pitfalls

- **Line numbers instead of names.** Chip and line numbers differ between boards and
  have changed between kernels; ask for `GPIO17`.
- **Trusting the release of an output.** On Raspberry Pi OS an output keeps its value
  after your program ends; elsewhere it floats. Set it yourself on every clean exit,
  and wire for every other one.
- **Edge times off by the debounce period.** With software debouncing the kernel
  stamps the end of the period; date the edge back if timing matters.
- **`default-features = false` next to `workspace = true`.** It turns off only the
  defaults, and only from edition 2024 on; the workspace's own features are inherited
  anyway. Declare a slim Bevy in the crate itself.
- **A dependency that drags the full Bevy back in.** One crate in the tree with the
  workspace's Bevy is enough; check with `cargo tree -i bevy_render`.
- **QoS 0 across a bridge.** Mosquitto queues only QoS 1 and 2 messages for a bridge
  that is down (unless `queue_qos0_messages` is set).
- **Measuring a panel too early or without vsync.** Pipelines compile during the first
  frames, and window systems may pace frames anyway.

## Summary

- A Raspberry Pi in the cabinet sits between the nodes and the plant: it hosts their
  broker, separates the networks, buffers when the uplink fails, and computes next to
  the line.
- Linux exposes GPIO, I²C, SPI and CAN as device files and network interfaces, owned by
  groups. `gpiocdev` with `gpiocdev-embedded-hal` (GPIO), `linux-embedded-hal` (I²C,
  SPI) and `socketcan` (CAN) work on any Linux board; `rppal` is archived.
- Ask for lines by name, let the kernel debounce and timestamp edges, and remember that
  a debounced edge is stamped at the end of the period.
- A released output keeps its value on Raspberry Pi OS: set a defined state on every
  clean exit, and make the de-energized state the safe one for every other exit.
- Chapter 14's `embedded-hal` driver reads the same SHT40 on the Pi's I²C bus.
- The gateway translates node messages into the plant's JSON next to the nodes, where
  their clocks can be mapped well; Mosquitto's bridge carries the result out and keeps
  QoS 1 messages, even across a restart, while the uplink is down.
- A Bevy application for the Pi declares a slim Bevy of its own; it builds faster, is
  smaller, and cross-compiles with `cargo-zigbuild`. The edge twin, in shadow mode,
  raised its alarm before the node's interlock tripped.
- A windowed panel cross-compiles with X11 and without Wayland, audio and gamepads;
  whether it is smooth depends on the board, and only a measurement there says so.
- The twin runs on the Pi as `twin2-edge`: its headless binary, built without the
  window and the Remote Protocol from crates that each declare a slim Bevy, in shadow
  mode next to the line's node, its values sent with QoS 1 through the bridge.

## Exercises

1. **The barrier as a source.** Turn `ch16_gpio`'s barrier into a stream of Chapter 6
   readings: the line's level with the kernel's timestamp as device time, and a
   quality that turns bad when the request fails.
   *Hint:* the kernel's realtime stamp in seconds is a device time like the node's
   microseconds; `DeviceClock` then learns an offset close to zero.
2. **A gateway with its own buffer.** When the uplink is not MQTT but an HTTP API, no
   bridge queues for you. Give the gateway a bounded queue on disk that survives a
   restart, and measure how many messages a minute of outage costs in bytes.
   *Hint:* one line of JSON per message in an append-only file, and the offset of the
   last one sent in a second file, written after each confirmed batch.
3. **A second node.** Run two simulated nodes against the containers' broker and extend
   the tag map and the ACL. What must change in `ch16.conf`'s bridge for both?
   *Hint:* each node publishes under its own name; the bridge forwards by the tags'
   topics, which name the station, not the node.
4. **A better model.** The edge twin's model has two parameters, the heated temperature
   and the time constant. Estimate them from the first minute of measurements with the
   relay on, and compare the residuals with the nominal model's.
   *Hint:* with the relay on, `ln(T_heated - T)` falls linearly in time with slope
   `-1/tau`; try a few values of `T_heated` and keep the best straight line.
5. **CAN to the plant.** Publish `ch16_can`'s values as Chapter 13's JSON, on the tags'
   topics, through the Pi's broker.
   *Hint:* the frame's kernel timestamp is the value's time; the tag map already has the
   scale and the unit.
