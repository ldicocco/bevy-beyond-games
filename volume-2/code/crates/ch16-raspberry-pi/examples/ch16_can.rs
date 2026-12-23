// harness: build-only
//! A belt drive's status on a CAN bus, read through Linux's SocketCAN and
//! decoded with CAN addresses in the tag map (`assets/drive.tags.csv`).
//!
//! The kernel filters the frames the tag map names, and stamps each one
//! when it arrives. Once a second the program prints the latest value of
//! every tag and how many frames arrived.
//!
//! Run with (on Linux, a CAN HAT as `can0`):
//! `cargo run -p ch16-raspberry-pi --example ch16_can`
//!
//! Without a CAN controller, a virtual interface and a simulated drive:
//! `sudo ip link add vcan0 type vcan && sudo ip link set vcan0 up`, then
//! `cargo run -p ch16-raspberry-pi --example ch16_can -- --interface vcan0
//! --simulate-drive`.
//!
//! Options: `--interface NAME`, `--tags FILE`, `--simulate-drive`,
//! `--for SECONDS`.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    match runtime.block_on(bus::run(bus::Args::from_env())) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ch16_can: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "ch16_can needs Linux's SocketCAN: run it on a Raspberry Pi with a CAN \
         HAT, on a Linux machine with a virtual interface (vcan0), or in the \
         chapter's VM (crates/ch16-raspberry-pi/vm)."
    );
    std::process::ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
mod bus {
    use std::collections::{BTreeMap, BTreeSet};
    use std::error::Error;
    use std::time::{Duration, SystemTime};

    use ch16_raspberry_pi::can::CanAddress;
    use ch16_raspberry_pi::tags::{TagMap, TagRow};
    use socketcan::tokio::CanSocket;
    use socketcan::{
        CanFilter, CanFrame, EmbeddedFrame, Frame, SocketOptions, StandardId,
    };
    use tokio::time::Instant;

    type Result<T> = std::result::Result<T, Box<dyn Error>>;

    pub struct Args {
        interface: String,
        tags: Option<String>,
        simulate_drive: bool,
        run_for: Option<Duration>,
    }

    impl Args {
        pub fn from_env() -> Self {
            let mut args = Self {
                interface: "can0".into(),
                tags: None,
                simulate_drive: false,
                run_for: None,
            };
            let mut it = std::env::args().skip(1);
            while let Some(flag) = it.next() {
                let mut value =
                    || it.next().unwrap_or_else(|| panic!("{flag}: a value"));
                match flag.as_str() {
                    "--interface" => args.interface = value(),
                    "--tags" => args.tags = Some(value()),
                    "--simulate-drive" => args.simulate_drive = true,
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

    /// A tag with a CAN address, and its latest value.
    struct CanTag {
        row: TagRow,
        address: CanAddress,
        value: Option<f64>,
    }

    // ANCHOR: open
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
    // ANCHOR_END: open

    pub async fn run(args: Args) -> Result<()> {
        let text = match &args.tags {
            Some(path) => std::fs::read_to_string(path)?,
            None => include_str!("../assets/drive.tags.csv").to_string(),
        };
        let mut tags = Vec::new();
        for row in TagMap::parse(&text)?.rows() {
            if row.address.starts_with("can:") {
                let address = CanAddress::parse(&row.address)?;
                tags.push(CanTag {
                    row: row.clone(),
                    address,
                    value: None,
                });
            }
        }
        let socket = open(&args.interface, &tags)?;
        // Each identifier once, in order, wherever its tags are in the file.
        let ids: BTreeSet<u32> = tags.iter().map(|t| t.address.id).collect();
        let listed: Vec<String> = ids.iter().map(|id| format!("{id:#x}")).collect();
        println!("{}: listening for {}", args.interface, listed.join(", "));
        let drive = args
            .simulate_drive
            .then(|| tokio::spawn(simulated_drive(args.interface.clone())));

        let started = SystemTime::now();
        let end = args.run_for.map(|d| Instant::now() + d);
        let mut report = tokio::time::interval(Duration::from_secs(1));
        report.tick().await;
        let mut frames: BTreeMap<u32, u32> = BTreeMap::new();
        let mut header = true;
        let mut latency_us: Vec<f64> = Vec::new();
        loop {
            tokio::select! {
                // ANCHOR: read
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
                // ANCHOR_END: read
                _ = report.tick() => {
                    let t = started.elapsed().unwrap_or_default().as_secs_f64();
                    print_line(t, &tags, &frames, &mut header);
                    frames.clear();
                    if end.is_some_and(|end| Instant::now() >= end) {
                        break;
                    }
                }
                _ = tokio::signal::ctrl_c() => break,
            }
        }
        if let Some(drive) = drive {
            drive.abort();
        }
        if !latency_us.is_empty() {
            latency_us.sort_by(f64::total_cmp);
            let median = latency_us[latency_us.len() / 2];
            println!(
                "{} frames; from the kernel's stamp to the program: median {median:.0} us",
                latency_us.len()
            );
        }
        Ok(())
    }

    fn print_line(
        t: f64,
        tags: &[CanTag],
        frames: &BTreeMap<u32, u32>,
        header: &mut bool,
    ) {
        if std::mem::take(header) {
            let names: Vec<String> = tags
                .iter()
                .map(|tag| {
                    let short = tag.row.tag.rsplit('.').next().unwrap_or(&tag.row.tag);
                    format!("{:>10}", format!("{short} {}", tag.row.unit))
                })
                .collect();
            println!("    t {}  frames", names.join(" "));
        }
        let values: Vec<String> = tags
            .iter()
            .map(|tag| match tag.value {
                Some(v) if tag.row.unit == "code" => {
                    format!("{:>10}", format!("{:#06x}", v as u32))
                }
                Some(v) if tag.row.unit == "bool" => format!("{:>10}", v != 0.0),
                Some(v) => format!("{v:>10.2}"),
                None => format!("{:>10}", "-"),
            })
            .collect();
        let counts: Vec<String> = frames
            .iter()
            .map(|(id, n)| format!("{id:#x}:{n}"))
            .collect();
        println!("{t:5.1} {}  {}", values.join(" "), counts.join(" "));
    }

    // ANCHOR: simulated_drive
    /// A belt drive that reports like a CANopen device: its status word,
    /// speed and current every 100 ms on 0x181, its temperature every
    /// second on 0x281. It ramps up to 1450 rpm in its first two seconds.
    async fn simulated_drive(interface: String) -> std::io::Result<()> {
        let socket = CanSocket::open(&interface)?;
        let status_id = StandardId::new(0x181).expect("an 11-bit id");
        let temp_id = StandardId::new(0x281).expect("an 11-bit id");
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        for n in 0u32.. {
            tick.tick().await;
            let t = f64::from(n) * 0.1;
            // CiA 402: 0x0021 "ready to switch on", 0x0027 "operation enabled".
            let status: u16 = if t < 0.5 { 0x0021 } else { 0x0027 };
            let speed = (1450.0 * ((t - 0.5) / 2.0).clamp(0.0, 1.0)) as i16;
            let accelerating = (0.5..2.5).contains(&t);
            let current = if status == 0x0027 {
                120 + if accelerating { 180 } else { 0 }
            } else {
                0
            };
            let mut data = [0u8; 6];
            data[0..2].copy_from_slice(&status.to_le_bytes());
            data[2..4].copy_from_slice(&speed.to_le_bytes());
            data[4..6].copy_from_slice(&(current as u16).to_le_bytes());
            socket
                .write_frame(CanFrame::new(status_id, &data).expect("6 bytes"))
                .await?;
            if n % 10 == 0 {
                let temp = (312 + n / 10) as i16; // tenths of a degree
                let frame =
                    CanFrame::new(temp_id, &temp.to_le_bytes()).expect("2 bytes");
                socket.write_frame(frame).await?;
            }
        }
        Ok(())
    }
    // ANCHOR_END: simulated_drive
}
