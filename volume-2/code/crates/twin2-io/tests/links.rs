//! Tests of the link machinery with scripted drivers (no network).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use twin2_io::TrySendError;
use twin2_io::prelude::*;

/// What the scripted device does on the next connection attempt.
#[derive(Clone)]
enum Attempt {
    Refuse,
    /// Accept, send these values, then drop the connection.
    Serve(Vec<u32>),
}

/// A driver whose "device" follows a script; attempts past its end are refused.
struct Scripted {
    plan: Arc<Mutex<VecDeque<Attempt>>>,
}

impl Scripted {
    fn new(plan: impl IntoIterator<Item = Attempt>) -> Self {
        Self {
            plan: Arc::new(Mutex::new(plan.into_iter().collect())),
        }
    }
}

impl Driver for Scripted {
    type In = u32;
    type Out = u32;
    type Connection = Vec<u32>;

    async fn connect(&mut self) -> Result<Vec<u32>, DriverError> {
        match self.plan.lock().unwrap().pop_front() {
            Some(Attempt::Serve(values)) => Ok(values),
            Some(Attempt::Refuse) | None => Err("refused".into()),
        }
    }

    async fn run(
        &mut self,
        values: Vec<u32>,
        session: &mut Session<u32, u32>,
    ) -> Result<(), DriverError> {
        for value in values {
            session.send(value).await?;
        }
        Err("end of stream".into())
    }
}

/// A driver that echoes each command, times ten, and never ends a session.
/// It ignores `Session::stopping`, so stopping it relies on the grace period.
struct Echo {
    stopped: Arc<AtomicBool>,
}

/// Sets a flag when the driver's session future is dropped.
struct SetOnDrop(Arc<AtomicBool>);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Driver for Echo {
    type In = u32;
    type Out = u32;
    type Connection = ();

    async fn connect(&mut self) -> Result<(), DriverError> {
        Ok(())
    }

    async fn run(
        &mut self,
        _: (),
        session: &mut Session<u32, u32>,
    ) -> Result<(), DriverError> {
        let _guard = SetOnDrop(self.stopped.clone());
        while let Some(command) = session.next_command().await {
            session.send(command * 10).await?;
        }
        Ok(())
    }
}

/// A driver that never reads its commands and says goodbye when the link
/// stops, as a protocol client closing its session does.
struct Polite {
    said_goodbye: Arc<AtomicBool>,
}

impl Driver for Polite {
    type In = u32;
    type Out = u32;
    type Connection = ();

    async fn connect(&mut self) -> Result<(), DriverError> {
        Ok(())
    }

    async fn run(
        &mut self,
        _: (),
        session: &mut Session<u32, u32>,
    ) -> Result<(), DriverError> {
        session.stopping().await;
        self.said_goodbye.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// A device that never answers a connection attempt.
struct Silent;

impl Driver for Silent {
    type In = u32;
    type Out = u32;
    type Connection = ();

    async fn connect(&mut self) -> Result<(), DriverError> {
        std::future::pending().await
    }

    async fn run(
        &mut self,
        _: (),
        _: &mut Session<u32, u32>,
    ) -> Result<(), DriverError> {
        Ok(())
    }
}

/// A driver that panics as soon as it is connected.
struct Panicking;

impl Driver for Panicking {
    type In = u32;
    type Out = u32;
    type Connection = ();

    async fn connect(&mut self) -> Result<(), DriverError> {
        Ok(())
    }

    async fn run(
        &mut self,
        _: (),
        _: &mut Session<u32, u32>,
    ) -> Result<(), DriverError> {
        panic!("bug in the driver");
    }
}

#[derive(Resource, Default)]
struct Seen {
    states: Vec<(LinkState, LinkState, Option<String>)>,
    values: Vec<u32>,
}

fn fast_config() -> LinkConfig {
    LinkConfig {
        backoff: Backoff {
            initial: Duration::from_millis(5),
            max: Duration::from_millis(20),
            factor: 2.0,
        },
        lost_after: Duration::from_millis(40),
        shutdown_grace: Duration::from_millis(20),
        ..default()
    }
}

fn receive(mut inboxes: Query<&mut Inbox<u32>>, mut seen: ResMut<Seen>) {
    for mut inbox in &mut inboxes {
        seen.values.extend(inbox.drain(64));
    }
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TwinIoPlugin::default()))
        .init_resource::<Seen>()
        .add_systems(PreUpdate, receive.in_set(IoSystems::Receive))
        .add_observer(|changed: On<LinkStateChanged>, mut seen: ResMut<Seen>| {
            seen.states
                .push((changed.from, changed.to, changed.reason.clone()));
        });
    app
}

fn spawn<D: Driver>(app: &mut App, driver: D, config: LinkConfig) -> Entity {
    let link = app
        .world_mut()
        .commands()
        .spawn_link("test", driver, config)
        .id();
    app.world_mut().flush();
    link
}

/// Updates the app until `done` holds, or fails after two seconds.
fn update_until(app: &mut App, mut done: impl FnMut(&mut World) -> bool) {
    let start = Instant::now();
    while !done(app.world_mut()) {
        assert!(start.elapsed() < Duration::from_secs(2), "timed out");
        app.update();
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn backoff_doubles_up_to_its_maximum() {
    let backoff = Backoff::default();
    let delays: Vec<u128> = (1..=8)
        .map(|failures| backoff.delay(failures).as_millis())
        .collect();
    assert_eq!(delays, [100, 200, 400, 800, 1600, 3200, 5000, 5000]);
}

#[test]
fn backoff_stays_at_its_maximum_however_long_the_outage() {
    let backoff = Backoff {
        initial: Duration::from_secs(1),
        max: Duration::from_secs(60),
        factor: 1000.0,
    };
    assert_eq!(backoff.delay(0), backoff.delay(1));
    assert_eq!(backoff.delay(u32::MAX), Duration::from_secs(60));
}

#[test]
fn reconnects_and_reports_every_state() {
    let mut app = app();
    let script = [
        Attempt::Serve(vec![1, 2, 3]),
        Attempt::Refuse,
        Attempt::Refuse,
        Attempt::Refuse,
        Attempt::Refuse,
        Attempt::Serve(vec![4, 5]),
    ];
    let link = spawn(&mut app, Scripted::new(script), fast_config());
    update_until(&mut app, |world| world.resource::<Seen>().states.len() >= 5);

    let seen = app.world().resource::<Seen>();
    use LinkState::*;
    let transitions: Vec<_> = seen.states.iter().map(|(f, t, _)| (*f, *t)).collect();
    assert_eq!(
        transitions[..5],
        [
            (Connecting, Connected),
            (Connected, Reconnecting),
            (Reconnecting, Lost),
            (Lost, Connected),
            (Connected, Reconnecting),
        ]
    );
    assert_eq!(seen.states[1].2.as_deref(), Some("end of stream"));
    assert_eq!(seen.states[2].2.as_deref(), Some("refused"));
    assert_eq!(seen.values, [1, 2, 3, 4, 5]);
    let status = app.world().get::<LinkStatus>(link).unwrap();
    assert_eq!(
        (status.sessions, status.received, status.dropped),
        (2, 5, 0)
    );
}

#[test]
fn a_link_that_never_connects_goes_from_connecting_to_lost() {
    let mut app = app();
    let config = LinkConfig {
        connect_timeout: Duration::from_millis(10),
        ..fast_config()
    };
    let link = spawn(&mut app, Silent, config);
    update_until(&mut app, |world| {
        !world.resource::<Seen>().states.is_empty()
    });

    let seen = app.world().resource::<Seen>();
    let lost = (
        LinkState::Connecting,
        LinkState::Lost,
        Some("connect timed out".to_string()),
    );
    assert_eq!(seen.states[0], lost);
    assert_eq!(app.world().get::<LinkStatus>(link).unwrap().sessions, 0);
}

#[test]
fn drop_newest_counts_what_did_not_fit() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TwinIoPlugin::default()));
    let config = LinkConfig {
        inbound_capacity: 4,
        when_full: WhenFull::DropNewest,
        ..fast_config()
    };
    let script = [Attempt::Serve((0..100).collect())];
    let link = spawn(&mut app, Scripted::new(script), config);
    // Nobody drains the inbox, so only four values fit.
    update_until(&mut app, |world| {
        let status = world.get::<LinkStatus>(link).unwrap();
        status.received + status.dropped == 100
    });
    let status = app.world().get::<LinkStatus>(link).unwrap();
    assert_eq!((status.received, status.dropped), (4, 96));
    let inbox = app.world().get::<Inbox<u32>>(link).unwrap();
    assert_eq!(inbox.len(), 4);
}

#[test]
fn wait_for_drops_what_found_no_room_in_time() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TwinIoPlugin::default()));
    let config = LinkConfig {
        inbound_capacity: 4,
        when_full: WhenFull::WaitFor(Duration::from_millis(1)),
        ..fast_config()
    };
    let script = [Attempt::Serve((0..10).collect())];
    let link = spawn(&mut app, Scripted::new(script), config);
    // Nobody drains the inbox: each value past the fourth waits 1 ms, then
    // is dropped and counted.
    update_until(&mut app, |world| {
        let status = world.get::<LinkStatus>(link).unwrap();
        status.received + status.dropped == 10
    });
    let status = app.world().get::<LinkStatus>(link).unwrap();
    assert_eq!((status.received, status.dropped), (4, 6));
}

#[test]
fn wait_loses_nothing_however_small_the_channel() {
    let mut app = app();
    let config = LinkConfig {
        inbound_capacity: 4,
        when_full: WhenFull::Wait,
        ..fast_config()
    };
    let script = [Attempt::Serve((0..100).collect())];
    let link = spawn(&mut app, Scripted::new(script), config);
    // The driver waits whenever the four places are taken, until `receive`
    // makes room in the next frame.
    update_until(&mut app, |world| {
        world.get::<LinkStatus>(link).unwrap().received == 100
            && world.resource::<Seen>().values.len() == 100
    });
    let values = &app.world().resource::<Seen>().values;
    assert!(values.iter().copied().eq(0..100));
    assert_eq!(app.world().get::<LinkStatus>(link).unwrap().dropped, 0);
}

#[test]
fn an_inbox_hands_out_at_most_its_budget() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TwinIoPlugin::default()));
    let script = [Attempt::Serve((0..10).collect())];
    let link = spawn(&mut app, Scripted::new(script), fast_config());
    update_until(&mut app, |world| {
        world.get::<LinkStatus>(link).unwrap().received == 10
    });
    let mut inbox = app.world_mut().get_mut::<Inbox<u32>>(link).unwrap();
    assert!(inbox.drain(3).eq(0..3));
    assert_eq!(inbox.len(), 7);
    assert!(inbox.drain(64).eq(3..10));
    assert!(inbox.is_empty());
}

#[test]
fn commands_reach_the_driver() {
    let mut app = app();
    let stopped = Arc::new(AtomicBool::new(false));
    let driver = Echo {
        stopped: stopped.clone(),
    };
    let link = spawn(&mut app, driver, fast_config());
    update_until(&mut app, |world| {
        world.get::<LinkStatus>(link).unwrap().state == LinkState::Connected
    });
    let outbox = app.world().get::<Outbox<u32>>(link).unwrap();
    for command in [1, 2, 3] {
        outbox.try_send(command).unwrap();
    }
    update_until(&mut app, |world| world.resource::<Seen>().values.len() == 3);
    assert_eq!(app.world().resource::<Seen>().values, [10, 20, 30]);
}

#[test]
fn an_outbox_hands_back_what_does_not_fit_or_cannot_go() {
    let mut app = app();
    let said_goodbye = Arc::new(AtomicBool::new(false));
    let driver = Polite {
        said_goodbye: said_goodbye.clone(),
    };
    let config = LinkConfig {
        outbound_capacity: 2,
        ..fast_config()
    };
    let link = spawn(&mut app, driver, config);
    update_until(&mut app, |world| {
        world.get::<LinkStatus>(link).unwrap().state == LinkState::Connected
    });
    // The driver never reads its commands: two fit, the third comes back.
    let outbox = app.world().get::<Outbox<u32>>(link).unwrap();
    assert!(outbox.try_send(1).is_ok() && outbox.try_send(2).is_ok());
    assert!(matches!(outbox.try_send(3), Err(TrySendError::Full(3))));

    app.world_mut().write_message(AppExit::Success);
    app.update();
    let outbox = app.world().get::<Outbox<u32>>(link).unwrap();
    assert!(matches!(outbox.try_send(4), Err(TrySendError::Closed(4))));
}

#[test]
fn despawning_a_link_stops_its_driver() {
    let mut app = app();
    let stopped = Arc::new(AtomicBool::new(false));
    let driver = Echo {
        stopped: stopped.clone(),
    };
    let link = spawn(&mut app, driver, fast_config());
    update_until(&mut app, |world| {
        world.get::<LinkStatus>(link).unwrap().state == LinkState::Connected
    });
    app.world_mut().despawn(link);
    let start = Instant::now();
    while !stopped.load(Ordering::SeqCst) {
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "driver kept running"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn app_exit_stops_every_driver() {
    let mut app = app();
    let stopped = Arc::new(AtomicBool::new(false));
    let driver = Echo {
        stopped: stopped.clone(),
    };
    let link = spawn(&mut app, driver, fast_config());
    update_until(&mut app, |world| {
        world.get::<LinkStatus>(link).unwrap().state == LinkState::Connected
    });
    app.world_mut().write_message(AppExit::Success);
    app.update();
    // `stop_drivers` waited for the task, so the session is already gone.
    assert!(stopped.load(Ordering::SeqCst));
    assert!(!app.world().get::<LinkStatus>(link).unwrap().running);
}

#[test]
fn a_driver_that_watches_stopping_says_goodbye_in_time() {
    let mut app = app();
    let said_goodbye = Arc::new(AtomicBool::new(false));
    let driver = Polite {
        said_goodbye: said_goodbye.clone(),
    };
    // A grace far longer than the app's shutdown timeout (2 s): the driver
    // stops within that timeout only because it returns by itself.
    let config = LinkConfig {
        shutdown_grace: Duration::from_secs(30),
        ..fast_config()
    };
    let link = spawn(&mut app, driver, config);
    update_until(&mut app, |world| {
        world.get::<LinkStatus>(link).unwrap().state == LinkState::Connected
    });
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert!(said_goodbye.load(Ordering::SeqCst));
    assert!(!app.world().get::<LinkStatus>(link).unwrap().running);
}

#[test]
fn a_panicking_driver_marks_its_link_lost() {
    let mut app = app();
    let link = spawn(&mut app, Panicking, fast_config());
    update_until(&mut app, |world| {
        !world.get::<LinkStatus>(link).unwrap().running
    });
    let status = app.world().get::<LinkStatus>(link).unwrap();
    assert_eq!(status.state, LinkState::Lost);
    assert_eq!(status.reason.as_deref(), Some("driver panicked"));
}
