// harness: build-only
//! A light barrier and a stack light on a Raspberry Pi's GPIO header,
//! through Linux's GPIO character device.
//!
//! The barrier (line `GPIO17`) is an input with a pull-up, active low,
//! debounced by the kernel, with an edge event for every change; each event
//! carries the kernel's timestamp. The stack light's green lamp (`GPIO27`)
//! is an output behind embedded-hal's `OutputPin`: on while parts arrive,
//! off once none has passed for five seconds. On Ctrl+C or SIGTERM the lamp
//! goes off before the program releases its lines.
//!
//! Run with (on Linux): `cargo run -p ch16-raspberry-pi --example ch16_gpio`
//!
//! Options: `--list` (the GPIO chips and their named or used lines),
//! `--barrier NAME`, `--lamp NAME`, `--for SECONDS` (stop by itself).
//!
//! On other systems the program only says what it needs. The book runs it
//! in a Linux VM with simulated GPIO lines (`vm/gpio-test.sh`).

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let args = pi::Args::from_env();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let result = if args.list {
        pi::list_lines()
    } else {
        runtime.block_on(pi::run(args))
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ch16_gpio: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "ch16_gpio needs Linux's GPIO character device (/dev/gpiochipN): run it \
         on a Raspberry Pi, on a Linux machine with simulated lines (gpio-sim), \
         or in the chapter's VM (crates/ch16-raspberry-pi/vm)."
    );
    std::process::ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
mod pi {
    use std::error::Error;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use embedded_hal::digital::OutputPin;
    use gpiocdev::Request;
    use gpiocdev::chip::Chip;
    use gpiocdev::line::{Bias, Direction, EdgeDetection, EdgeKind, EventClock, Value};
    use gpiocdev::tokio::AsyncRequest;
    use tokio::signal::unix::{SignalKind, signal};
    use tokio::time::Instant;

    type Result<T> = std::result::Result<T, Box<dyn Error>>;

    /// The kernel accepts a new level only once it has held this long.
    const DEBOUNCE: Duration = Duration::from_millis(10);
    /// Without a part for this long, the line counts as starved.
    const STARVED_AFTER: Duration = Duration::from_secs(5);

    pub struct Args {
        pub list: bool,
        barrier: String,
        lamp: String,
        run_for: Option<Duration>,
    }

    impl Args {
        pub fn from_env() -> Self {
            let mut args = Self {
                list: false,
                barrier: "GPIO17".into(),
                lamp: "GPIO27".into(),
                run_for: None,
            };
            let mut it = std::env::args().skip(1);
            while let Some(flag) = it.next() {
                let mut value =
                    || it.next().unwrap_or_else(|| panic!("{flag}: a value"));
                match flag.as_str() {
                    "--list" => args.list = true,
                    "--barrier" => args.barrier = value(),
                    "--lamp" => args.lamp = value(),
                    "--for" => {
                        let seconds: f64 = value().parse().expect("--for: seconds");
                        args.run_for = Some(Duration::from_secs_f64(seconds));
                    }
                    _ => panic!("unknown option {flag}"),
                }
            }
            args
        }
    }

    // ANCHOR: list_lines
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
    // ANCHOR_END: list_lines

    // ANCHOR: request_barrier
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
    // ANCHOR_END: request_barrier

    // ANCHOR: request_lamp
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
    // ANCHOR_END: request_lamp

    fn unix_s(time: SystemTime) -> f64 {
        time.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64()
    }

    // ANCHOR: run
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
    // ANCHOR_END: run
}
