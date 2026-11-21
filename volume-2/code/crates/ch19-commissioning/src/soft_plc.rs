//! A soft PLC in a few dozen lines: the cell's sequence from
//! `twin2-cell-logic` (the ESP32's own), run against the twin over Modbus
//! the way OpenPLC's Modbus master runs a program against remote I/O. Every
//! poll period it reads the switches and the arm's register, then writes
//! the outputs; in between, the program scans on its own clock. For tests,
//! and for measuring what the polling costs without a PLC at hand.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio_modbus::Slave;
use tokio_modbus::client::{Context, Reader, Writer, tcp};
use twin2_cell_logic::{Cause, Inputs, Outputs, Sequence, Step};

// ANCHOR: register_map
/// The cell's block in the twin's register map (`twin2_physics::cell_io`).
pub const SWITCHES: u16 = 64; // discrete inputs 64-69
pub const VALVES: u16 = 64; // coils 64-65: quill, vacuum valve
pub const ARM: u16 = 64; // holding register 64: command, feedback when read
// ANCHOR_END: register_map

/// How the soft PLC runs.
#[derive(Debug, Clone, Copy)]
pub struct PlcTiming {
    /// The I/O cycle: inputs read, then outputs written.
    pub poll: Duration,
    /// The program's task interval.
    pub scan: Duration,
    /// The PLC's clock runs this many times faster than the wall clock,
    /// for a twin served at the same `--speed`: tests run in seconds.
    pub speed: f64,
}

/// What the soft PLC shares with whoever watches it.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// Stops writing, as a PLC in STOP does: the twin's watchdog notices.
    silent: AtomicBool,
    state: Mutex<PlcState>,
}

/// The program's state, for whoever watches.
#[derive(Debug, Clone, Default)]
pub struct PlcState {
    pub step: Option<Step>,
    pub cause: Option<Cause>,
    pub picked: u32,
    pub placed: u32,
    pub io_cycles: u64,
    pub errors: u64,
    pub last_error: Option<String>,
}

// ANCHOR: soft_plc
/// The soft PLC on a thread of its own; dropping it stops it.
pub struct SoftPlc {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl SoftPlc {
    /// Starts the PLC against the twin's Modbus server at `twin`.
    pub fn start(twin: SocketAddr, timing: PlcTiming) -> Self {
        let shared = Arc::new(Shared::default());
        let plc = shared.clone();
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            runtime.block_on(run(twin, timing, &plc));
        });
        Self {
            shared,
            thread: Some(thread),
        }
    }

    /// The program's state, as the PLC last saw it.
    pub fn state(&self) -> PlcState {
        lock(&self.shared.state).clone()
    }

    /// A switch that stops the PLC's I/O (`true`), as a pulled cable does,
    /// and lets it talk again, for fault drills.
    pub fn silence_switch(&self) -> impl Fn(bool) + Send + Sync + 'static {
        let shared = self.shared.clone();
        move |silent| shared.silent.store(silent, Ordering::Relaxed)
    }
}
// ANCHOR_END: soft_plc

impl Drop for SoftPlc {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lock(state: &Mutex<PlcState>) -> MutexGuard<'_, PlcState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ANCHOR: io_cycle
/// The program and the I/O cycle, interleaved on one clock: the program
/// scans every `scan`, and every `poll` the inputs it scans on are read
/// anew and its outputs written.
async fn run(twin: SocketAddr, timing: PlcTiming, shared: &Shared) {
    let started = Instant::now();
    let mut sequence = Sequence::default();
    let (mut inputs, mut arm_at) = (Inputs::default(), -1);
    let mut modbus: Option<Context> = None;
    let wall = |period: Duration| period.div_f64(timing.speed);
    let mut next_io = Instant::now();
    let mut scan = tokio::time::interval(wall(timing.scan));
    while !shared.stop.load(Ordering::Relaxed) {
        scan.tick().await;
        let now_us = (started.elapsed().as_secs_f64() * timing.speed * 1e6) as u64;
        let outputs = sequence.scan(now_us, inputs, arm_at);
        if Instant::now() >= next_io {
            next_io += wall(timing.poll);
            if shared.silent.load(Ordering::Relaxed) {
                continue;
            }
            let result = io_cycle(&mut modbus, twin, outputs).await;
            let mut state = lock(&shared.state);
            state.io_cycles += 1;
            match result {
                Ok((read, at)) => (inputs, arm_at) = (read, at),
                Err(error) => {
                    modbus = None;
                    state.errors += 1;
                    state.last_error = Some(error.to_string());
                }
            }
        }
        let mut state = lock(&shared.state);
        state.step = Some(sequence.step);
        state.cause = sequence.cause;
        state.picked = sequence.picked;
        state.placed = sequence.placed;
    }
}

/// One I/O cycle: read the switches and the arm's feedback, write the
/// valves and the arm's command.
async fn io_cycle(
    modbus: &mut Option<Context>,
    twin: SocketAddr,
    outputs: Outputs,
) -> Result<(Inputs, i32), Box<dyn std::error::Error>> {
    if modbus.is_none() {
        *modbus = Some(tcp::connect_slave(twin, Slave(1)).await?);
    }
    let modbus = modbus.as_mut().expect("connected");
    let switches = modbus.read_discrete_inputs(SWITCHES, 6).await??;
    let arm_at = modbus.read_holding_registers(ARM, 1).await??[0] as i16;
    modbus
        .write_multiple_coils(VALVES, &[outputs.quill, outputs.vacuum])
        .await??;
    modbus
        .write_single_register(ARM, outputs.arm as u16)
        .await??;
    let bits = (0..)
        .zip(switches)
        .filter(|(_, on)| *on)
        .map(|(i, _)| 1 << i);
    Ok((Inputs(bits.sum()), i32::from(arm_at)))
}
// ANCHOR_END: io_cycle
