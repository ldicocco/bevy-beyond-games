//! Several apps in one process: an authority and its clients, stepped
//! together over real sockets on localhost.
//!
//! The headless programs and the tests use this to run a whole session
//! without a second terminal. Each app is a complete Bevy `App`, as it
//! would be in its own process; only the loop that updates them is shared.

use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;

/// Updates every app in turn, about `fps` times a second of wall time,
/// until `until` returns true or `limit` has passed. Returns the time it
/// took.
pub fn run_together(
    apps: &mut [&mut App],
    fps: f64,
    limit: Duration,
    mut until: impl FnMut(&mut [&mut App]) -> bool,
) -> Duration {
    let start = Instant::now();
    let frame = Duration::from_secs_f64(1.0 / fps);
    let mut next = start;
    loop {
        for app in apps.iter_mut() {
            app.update();
        }
        if until(apps) || start.elapsed() >= limit {
            return start.elapsed();
        }
        next += frame;
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
    }
}

/// Runs the apps for `duration` of wall time.
pub fn run_for(apps: &mut [&mut App], fps: f64, duration: Duration) {
    run_together(apps, fps, duration, |_| false);
}

/// A server started as a child process, stopped when this is dropped (when
/// the app that holds it exits).
#[derive(Resource)]
pub struct ChildServer(std::process::Child);

impl ChildServer {
    /// Runs this program again with `args`, in the background. The demos
    /// use it to start their own server: a separate process, as it would be
    /// in a plant.
    pub fn spawn(args: &[&str]) -> std::io::Result<ChildServer> {
        let child = std::process::Command::new(std::env::current_exe()?)
            .args(args)
            // The book's screenshot tool drives the window through Bevy's CI
            // testing plugin, which `MinimalPlugins` also contains when the
            // feature is on: without this, the server would read the same
            // script and exit at the frame the window does, before it.
            .env_remove("CI_TESTING_CONFIG")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        // Give it a moment to bind its port before the client knocks.
        thread::sleep(Duration::from_millis(500));
        Ok(ChildServer(child))
    }
}

impl Drop for ChildServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Updates `app` `fps` times a second, forever: a server's main loop.
pub fn serve_forever(app: &mut App, fps: f64) -> ! {
    let frame = Duration::from_secs_f64(1.0 / fps);
    let mut next = Instant::now();
    loop {
        app.update();
        next += frame;
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
    }
}
