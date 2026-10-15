// harness: headless timeout=120
//! The forty-run parameter sweep of Volume 1, Chapter 11, with a terminal
//! dashboard: a row per run, live while it runs, and the summary tables when
//! all runs are done.
//!
//! Demonstrates: worker threads that each run an `App` and report progress
//! through a channel, a monitor `App` on the main thread that only displays,
//! cooperative cancellation, the same final report with or without a
//! terminal.
//!
//! Run with: `cargo run -p ch15-terminal --example ch15_sweep_monitor`
//!
//! Keys: Q or Esc stops the sweep and quits.
//!
//! Options: `--scale N` (N² times as many agents on an N times wider grid,
//! same density, so every run takes about N² times as long), `--workers N`,
//! `--report` (plain progress even in a terminal), `--frames N,N,...` (print
//! the dashboard when N runs have finished), `--size COLSxROWS`.

#[path = "ch15_sweep_monitor/monitor.rs"]
mod monitor;
#[path = "ch15_sweep_monitor/sweep.rs"]
mod sweep;

use std::io::IsTerminal;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::thread;
use std::time::Instant;

use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, TaskPoolBuilder};

use monitor::MonitorPlugin;

// ANCHOR: main
fn main() -> AppExit {
    let args = Args::from_env();
    let jobs = sweep::jobs(args.scale);
    // Every run is single-threaded; the workers are the parallelism
    // (Volume 1, Chapter 11). The monitor's app shares this pool.
    ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());

    let (sender, inbox) = crossbeam_channel::unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let next_job = AtomicUsize::new(0);
    let started = Instant::now();
    let (exit, results) = thread::scope(|scope| {
        let workers = sweep::spawn_workers(
            scope,
            &jobs,
            args.workers,
            sender,
            &cancel,
            &next_job,
        );
        let monitor = MonitorPlugin {
            jobs: jobs.clone(),
            workers: args.workers,
            inbox: inbox.clone(),
            cancel: cancel.clone(),
        };
        // The front end runs on the main thread while the workers simulate.
        let exit = match args.mode() {
            Mode::Terminal => monitor::run_in_terminal(monitor),
            Mode::Report => {
                sweep::print_progress(inbox, jobs.len());
                AppExit::Success
            }
            Mode::Frames(at) => monitor::print_frames(monitor, at, args.size),
        };
        (exit, sweep::join(workers, jobs.len()))
    });

    // The same report in every mode, on the normal screen.
    let finished: Vec<_> = results.iter().flatten().copied().collect();
    if finished.len() == jobs.len() {
        println!(
            "Sweep: {} runs on {} workers in {:.2} s\n",
            jobs.len(),
            args.workers,
            started.elapsed().as_secs_f64()
        );
        print!("{}", sweep::summary_text(&jobs, &finished));
    } else {
        println!(
            "Sweep stopped after {} of {} runs: no summary.",
            finished.len(),
            jobs.len()
        );
    }
    exit
}
// ANCHOR_END: main

enum Mode {
    Terminal,
    Report,
    Frames(Vec<usize>),
}

/// Command-line options (`--name value` pairs; no parser crate needed).
struct Args {
    scale: i32,
    workers: usize,
    report: bool,
    frames: Option<Vec<usize>>,
    size: (u16, u16),
}

impl Args {
    fn from_env() -> Self {
        let mut args = Args {
            scale: 1,
            workers: thread::available_parallelism().map_or(4, |n| n.get()),
            report: false,
            frames: None,
            size: (88, 40),
        };
        let mut it = std::env::args().skip(1);
        while let Some(flag) = it.next() {
            let mut value =
                || it.next().unwrap_or_else(|| panic!("{flag} needs a value"));
            match flag.as_str() {
                "--report" => args.report = true,
                "--scale" => args.scale = value().parse().expect("--scale: a number"),
                "--workers" => {
                    args.workers = value().parse().expect("--workers: a number")
                }
                "--frames" => {
                    let counts = value()
                        .split(',')
                        .map(|n| n.trim().parse().expect("--frames: run counts"))
                        .collect();
                    args.frames = Some(counts);
                }
                "--size" => {
                    let size = value();
                    let (cols, rows) = size.split_once('x').expect("--size: COLSxROWS");
                    args.size = (
                        cols.parse().expect("--size: columns"),
                        rows.parse().expect("--size: rows"),
                    );
                }
                _ => panic!("unknown option {flag}"),
            }
        }
        args
    }

    fn mode(&self) -> Mode {
        if let Some(at) = &self.frames {
            Mode::Frames(at.clone())
        } else if self.report || !std::io::stdout().is_terminal() {
            Mode::Report
        } else {
            Mode::Terminal
        }
    }
}
