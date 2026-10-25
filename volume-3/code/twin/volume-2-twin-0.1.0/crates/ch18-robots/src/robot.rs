//! The robot on the network: the controller of [`crate::arm`] behind a
//! Zenoh session of its own, on a thread of its own, as a robot's computer
//! would run it.
//!
//! Under its root (`lab/arm1`) the robot offers three keys:
//!
//! | key | what | Zenoh primitive |
//! |---|---|---|
//! | `lab/arm1/state` | [`ArmState`], 100 times a second | publisher |
//! | `lab/arm1/command` | [`ArmCommand`] in, [`CommandReply`] out | queryable |
//! | `lab/arm1/alive` | present while the controller runs | liveliness token |

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::arm::{ArmCommand, ArmController, ArmState, CommandReply};

/// The keys of one robot, under its root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RobotKeys {
    pub root: String,
}

impl RobotKeys {
    pub fn new(root: impl Into<String>) -> Self {
        Self { root: root.into() }
    }

    pub fn state(&self) -> String {
        format!("{}/state", self.root)
    }

    pub fn command(&self) -> String {
        format!("{}/command", self.root)
    }

    pub fn alive(&self) -> String {
        format!("{}/alive", self.root)
    }
}

/// A Zenoh endpoint on a free port of 127.0.0.1, for programs that run
/// both sides in one process.
pub fn free_endpoint() -> std::io::Result<String> {
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    Ok(format!("tcp/127.0.0.1:{port}"))
}

// ANCHOR: robot_config
/// A Zenoh peer that listens on `endpoint` and finds no one by itself:
/// multicast scouting is off, so a program never joins a Zenoh network it
/// happens to share a LAN with.
pub fn listening_peer(endpoint: &str) -> zenoh::Config {
    let mut config = zenoh::Config::default();
    let set = |config: &mut zenoh::Config, key: &str, value: &str| {
        config
            .insert_json5(key, value)
            .unwrap_or_else(|e| panic!("{key}: {e}"));
    };
    set(&mut config, "mode", r#""peer""#);
    set(
        &mut config,
        "listen/endpoints",
        &format!(r#"["{endpoint}"]"#),
    );
    set(&mut config, "scouting/multicast/enabled", "false");
    config
}

/// A Zenoh peer that connects to `endpoint` and listens nowhere: the
/// application's side of a link to a robot. A peer notices at once when the
/// robot's session ends, and its liveliness token with it.
pub fn connecting_peer(endpoint: &str) -> zenoh::Config {
    let mut config = zenoh::Config::default();
    let set = |config: &mut zenoh::Config, key: &str, value: &str| {
        config
            .insert_json5(key, value)
            .unwrap_or_else(|e| panic!("{key}: {e}"));
    };
    set(&mut config, "mode", r#""peer""#);
    set(
        &mut config,
        "connect/endpoints",
        &format!(r#"["{endpoint}"]"#),
    );
    set(&mut config, "listen/endpoints", "[]");
    set(&mut config, "scouting/multicast/enabled", "false");
    config
}

/// A Zenoh client that connects to `endpoint`: a router, or a peer that
/// serves queries. Opening the session fails at once if no one answers
/// there. A client learns what leaves the network from its router, so it is
/// the wrong mode for a link straight to a robot.
pub fn client_of(endpoint: &str) -> zenoh::Config {
    let mut config = zenoh::Config::default();
    let set = |config: &mut zenoh::Config, key: &str, value: &str| {
        config
            .insert_json5(key, value)
            .unwrap_or_else(|e| panic!("{key}: {e}"));
    };
    set(&mut config, "mode", r#""client""#);
    set(
        &mut config,
        "connect/endpoints",
        &format!(r#"["{endpoint}"]"#),
    );
    set(&mut config, "scouting/multicast/enabled", "false");
    config
}
// ANCHOR_END: robot_config

/// The robot, running. Dropping it stops it.
pub struct Robot {
    publishing: Arc<AtomicBool>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Robot {
    /// Starts the controller on a thread of its own, with a Zenoh peer
    /// listening on `endpoint`, and returns once the robot is on the network.
    pub fn start(endpoint: &str, keys: RobotKeys) -> Result<Robot, zenoh::Error> {
        let publishing = Arc::new(AtomicBool::new(true));
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let (ready, is_ready) = std::sync::mpsc::channel();
        let config = listening_peer(endpoint);
        let flag = publishing.clone();
        let thread = std::thread::Builder::new()
            .name("robot".into())
            .spawn(move || {
                // Zenoh needs tokio's multithreaded scheduler: its blocking
                // calls panic on the current-thread one. One worker is enough.
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .expect("the robot's runtime");
                runtime.block_on(run_robot(config, keys, flag, stopped, ready));
            })
            .expect("the robot's thread");
        is_ready.recv().map_err(|_| "the robot's thread ended")??;
        Ok(Robot {
            publishing,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// Stops or resumes the state messages, while the robot stays on the
    /// network: a controller whose real-time loop stalls.
    pub fn set_publishing(&self, on: bool) {
        self.publishing.store(on, Ordering::Relaxed);
    }

    /// Closes the robot's session and waits for its thread: the robot
    /// leaves the network, and its liveliness token with it.
    pub fn stop(mut self) {
        self.shut_down();
    }

    fn shut_down(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Robot {
    fn drop(&mut self) {
        self.shut_down();
    }
}

// ANCHOR: run_robot
async fn run_robot(
    config: zenoh::Config,
    keys: RobotKeys,
    publishing: Arc<AtomicBool>,
    mut stopped: tokio::sync::oneshot::Receiver<()>,
    ready: std::sync::mpsc::Sender<Result<(), zenoh::Error>>,
) {
    let declared = async {
        let session = zenoh::open(config).await?;
        let token = session.liveliness().declare_token(keys.alive()).await?;
        let publisher = session.declare_publisher(keys.state()).await?;
        let queryable = session.declare_queryable(keys.command()).await?;
        Ok::<_, zenoh::Error>((session, token, publisher, queryable))
    };
    let (session, _token, publisher, queryable) = match declared.await {
        Ok(declared) => {
            let _ = ready.send(Ok(()));
            declared
        }
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let mut arm = ArmController::new();
    let period = Duration::from_millis(10);
    let mut tick = tokio::time::interval(period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                arm.step(period.as_secs_f32());
                let state: ArmState = arm.state();
                if publishing.load(Ordering::Relaxed) {
                    let bytes = postcard::to_allocvec(&state).expect("a state encodes");
                    if publisher.put(bytes).await.is_err() {
                        break;
                    }
                }
            }
            Ok(query) = queryable.recv_async() => {
                let reply = match query.payload().map(|p| p.to_bytes()) {
                    Some(bytes) => match postcard::from_bytes::<ArmCommand>(&bytes) {
                        Ok(command) => arm.command(&command),
                        Err(e) => CommandReply::Refused(format!("not a command: {e}")),
                    },
                    None => CommandReply::Refused("no command".into()),
                };
                let bytes = postcard::to_allocvec(&reply).expect("a reply encodes");
                let _ = query.reply(query.key_expr().clone(), bytes).await;
            }
            _ = &mut stopped => break,
        }
    }
    let _ = session.close().await;
}
// ANCHOR_END: run_robot
