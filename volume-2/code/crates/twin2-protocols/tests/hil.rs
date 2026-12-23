//! The controller in the loop (Chapter 19) against a cell controller the
//! test plays on a pseudo-terminal. A board that boots while the twin
//! connects sends its own `Hello` and then the answer to `Describe`: one
//! boot, one session. Only a `Hello` from a new boot ends it.

#![cfg(all(unix, feature = "serial"))]

mod common;

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use common::*;
use serialport::{SerialPort, TTYPort};
use twin2_io::prelude::*;
use twin2_messages::frame::{self, Deframer, MAX_FRAME};
use twin2_messages::heapless::Vec as HVec;
use twin2_messages::{self as wire, HostMessage, NodeMessage, PROTOCOL, Point};
use twin2_messages::{PointInfo, PointName};
use twin2_protocols::node::hil::{LoopMap, NodeInTheLoop};
use twin2_protocols::node::sim::PTY_BAUD;

/// The cell controller's introduction, `uptime_us` after its boot.
fn hello(uptime_us: u64) -> NodeMessage {
    let mut points = HVec::new();
    for (index, name) in ["inputs", "arm_at", "arm", "quill", "vacuum"]
        .iter()
        .enumerate()
    {
        let name = PointName::try_from(*name).unwrap();
        points
            .push(PointInfo {
                name,
                writable: index < 2,
            })
            .unwrap();
    }
    NodeMessage::Hello(wire::Hello {
        protocol: PROTOCOL,
        node: "cell-ctl".try_into().unwrap(),
        uptime_us,
        points,
    })
}

fn send(port: &mut TTYPort, message: &NodeMessage) {
    let mut buf = [0u8; MAX_FRAME];
    let bytes = frame::encode(message, &mut buf).unwrap();
    let _ = port.write_all(bytes);
}

/// A controller that has just booted when the twin connects: it answers
/// the first `Describe` with the `Hello` it sent at boot and then its
/// answer, later ones with one `Hello`, and reports its word of inputs every
/// 50 ms. With `restart_after`, it restarts once: its clock starts again,
/// and it says `Hello` unasked.
struct PlayedNode {
    path: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl PlayedNode {
    fn start(restart_after: Option<Duration>) -> Self {
        let (mut port, other_end) = TTYPort::pair().unwrap();
        port.set_timeout(Duration::ZERO).unwrap();
        let path = other_end.name().unwrap();
        drop(other_end);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut deframer = Deframer::<HostMessage>::new();
            let mut buf = [0u8; 256];
            let mut boot = Instant::now();
            let mut restart = restart_after.map(|after| boot + after);
            let mut describes = 0;
            let mut next_report = boot;
            while !stopping.load(Ordering::Relaxed) {
                let uptime_us = boot.elapsed().as_micros() as u64 + 1_000;
                let mut received = Vec::new();
                while let Ok(n @ 1..) = port.read(&mut buf) {
                    deframer.feed(&buf[..n], |m| received.extend(m.ok()));
                }
                for message in received {
                    if message == HostMessage::Describe {
                        describes += 1;
                        if describes == 1 {
                            send(&mut port, &hello(1_000));
                        }
                        send(&mut port, &hello(uptime_us));
                    }
                }
                if restart.is_some_and(|at| Instant::now() >= at) {
                    restart = None;
                    boot = Instant::now();
                    send(&mut port, &hello(1_000));
                }
                if Instant::now() >= next_report {
                    next_report += Duration::from_millis(50);
                    send(
                        &mut port,
                        &NodeMessage::Reading(wire::Reading {
                            point: Point(0),
                            value: wire::Value::Int(0),
                            at_us: uptime_us,
                            quality: wire::Quality::Good,
                        }),
                    );
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        Self {
            path,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for PlayedNode {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Why the link's sessions ended or its attempts failed, as the twin heard.
#[derive(Resource, Default)]
struct Endings(Vec<String>);

fn note_endings(changed: On<LinkStateChanged>, mut endings: ResMut<Endings>) {
    endings.0.extend(changed.reason.clone());
}

/// The twin with the played node in the loop, updated until `done` holds
/// for the link's status (ten seconds at most), then for `then` more: the
/// link's status at the end, and why its sessions ended.
fn run_with(
    node: &PlayedNode,
    done: impl Fn(&LinkStatus) -> bool,
    then: Duration,
) -> (LinkStatus, Vec<String>) {
    let mut app = server_app();
    app.init_resource::<Endings>().add_observer(note_endings);
    let path = node.path.clone();
    let link = spawn_server(&mut app, |image| {
        let find = Box::new(move || Ok(path.clone()));
        NodeInTheLoop::new(find, PTY_BAUD, LoopMap::cell("cell"), image)
    });
    let status = |app: &App| app.world().get::<LinkStatus>(link).unwrap().clone();
    let start = Instant::now();
    while !done(&status(&app)) && start.elapsed() < Duration::from_secs(10) {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    let start = Instant::now();
    while start.elapsed() < then {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    let endings = app.world_mut().remove_resource::<Endings>().unwrap();
    (status(&app), endings.0)
}

#[test]
fn a_node_that_boots_while_the_twin_connects_keeps_its_session() {
    let node = PlayedNode::start(None);
    // Connected, and still in its first session a second later.
    let connected = |status: &LinkStatus| status.state == LinkState::Connected;
    let (status, _) = run_with(&node, connected, Duration::from_secs(1));
    assert_eq!(status.state, LinkState::Connected, "{status:?}");
    assert_eq!(status.sessions, 1, "{status:?}");
}

#[test]
fn a_node_that_restarts_ends_the_session() {
    let node = PlayedNode::start(Some(Duration::from_millis(500)));
    let again = |status: &LinkStatus| {
        status.state == LinkState::Connected && status.sessions >= 2
    };
    let (status, endings) = run_with(&node, again, Duration::from_millis(200));
    // The node never falls silent: the second session is the restart's.
    assert_eq!(status.state, LinkState::Connected, "{status:?}");
    assert_eq!(status.sessions, 2, "{status:?}");
    assert!(
        endings.iter().any(|reason| reason.contains("restarted")),
        "{endings:?}"
    );
}
