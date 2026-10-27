// harness: headless args="--simulated"
//! Chapter 14's SHT40 driver (`sht4x`, blocking flavor) on a Raspberry Pi's
//! I2C bus, through `linux-embedded-hal`'s `I2cdev`.
//!
//! The program reads the sensor's serial number and then measures once a
//! second. The measuring code is generic over embedded-hal's `I2c` and
//! `DelayNs` traits: the same function reads the real bus on a Pi, and,
//! with `--simulated`, Chapter 14's simulated SHT40 on any computer.
//!
//! Run with (on a Pi, SHT40 on GPIO2/GPIO3, I2C enabled):
//! `cargo run -p ch16-raspberry-pi --example ch16_i2c_sensor`
//!
//! Options: `--bus PATH` (`/dev/i2c-1`), `--count N` (5), `--simulated`.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
use sht4x::{Precision, Sht4x};

// ANCHOR: measure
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
// ANCHOR_END: measure

struct Args {
    bus: String,
    count: u32,
    simulated: bool,
}

fn args() -> Args {
    let mut args = Args {
        bus: "/dev/i2c-1".into(),
        count: 5,
        simulated: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().unwrap_or_else(|| panic!("{flag}: a value"));
        match flag.as_str() {
            "--bus" => args.bus = value(),
            "--count" => args.count = value().parse().expect("--count: a number"),
            "--simulated" => args.simulated = true,
            _ => panic!("unknown option {flag}"),
        }
    }
    args
}

fn main() -> std::process::ExitCode {
    let args = args();
    let result = if args.simulated {
        simulated(args.count)
    } else {
        real(&args.bus, args.count)
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ch16_i2c_sensor: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

// ANCHOR: real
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
// ANCHOR_END: real

#[cfg(not(target_os = "linux"))]
fn real(bus: &str, _count: u32) -> Result<(), String> {
    Err(format!(
        "{bus} is a Linux I2C device: run this on a Raspberry Pi, or use \
         --simulated for Chapter 14's simulated sensor"
    ))
}

// ANCHOR: simulated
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
// ANCHOR_END: simulated
