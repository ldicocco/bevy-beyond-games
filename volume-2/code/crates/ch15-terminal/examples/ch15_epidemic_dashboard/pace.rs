//! The dashboard's pace: how many simulated days each update runs, and the
//! keys that change it.

use bevy::prelude::*;
use bevy_ratatui::event::KeyMessage;
use ch15_terminal::epidemic::{TimeSeries, run_day};
use crossterm::event::{KeyCode, KeyEventKind};

// ANCHOR: pace
/// How fast simulated days pass, in days per second of wall-clock time.
/// This is plain data: keys change it, the `advance_days` system obeys it.
#[derive(Resource, Debug)]
pub struct Pace {
    pub days_per_second: f64,
    pub paused: bool,
    /// Days requested with the step key while paused.
    pub steps: u32,
    /// The fraction of a day owed to the next update.
    owed: f64,
}

impl Pace {
    pub fn new(days_per_second: f64) -> Self {
        Self {
            days_per_second,
            paused: false,
            steps: 0,
            owed: 0.0,
        }
    }

    /// Whole days due after `elapsed` seconds of wall-clock time.
    fn days_due(&mut self, elapsed: f64) -> u32 {
        if self.paused {
            return std::mem::take(&mut self.steps);
        }
        // A long stall (the first frame, a suspended SSH session) must not
        // turn into a burst of hundreds of days: count at most 0.25 s.
        self.owed += elapsed.min(0.25) * self.days_per_second;
        let days = self.owed.floor();
        self.owed -= days;
        days as u32
    }
}

/// Runs as many simulated days as the pace allows in this update.
pub fn advance_days(world: &mut World) {
    let elapsed = world.resource::<Time<Real>>().delta_secs_f64();
    let days = world.resource_mut::<Pace>().days_due(elapsed);
    for _ in 0..days {
        if !run_day(world) {
            break;
        }
    }
}
// ANCHOR_END: pace

// ANCHOR: handle_keys
/// Keys arrive as `KeyMessage`s, written by bevy_ratatui in `PreUpdate`.
pub fn handle_keys(
    mut keys: MessageReader<KeyMessage>,
    mut pace: ResMut<Pace>,
    series: Res<TimeSeries>,
    mut exit: MessageWriter<AppExit>,
) {
    for key in keys.read() {
        // Terminals with the kitty keyboard protocol also report releases
        // and repeats; act on presses only.
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            KeyCode::Char(' ') => {
                pace.paused.toggle();
                let state = if pace.paused { "paused" } else { "resumed" };
                info!("{state} on day {}", series.today().day);
            }
            KeyCode::Char('n') | KeyCode::Right if pace.paused => pace.steps += 1,
            KeyCode::Char('+' | '=') => {
                pace.days_per_second = (pace.days_per_second * 2.0).min(640.0);
                info!("speed {} days/s", pace.days_per_second);
            }
            KeyCode::Char('-') => {
                pace.days_per_second = (pace.days_per_second / 2.0).max(1.25);
                info!("speed {} days/s", pace.days_per_second);
            }
            KeyCode::Char('q') | KeyCode::Esc => {
                exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
}
// ANCHOR_END: handle_keys

#[cfg(test)]
mod tests {
    use ch15_terminal::epidemic::DailyCounts;
    use crossterm::event::{KeyEvent, KeyModifiers};

    use super::*;

    fn key(code: KeyCode, kind: KeyEventKind) -> KeyMessage {
        KeyMessage(KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind))
    }

    /// Keys as a terminal with the kitty protocol reports them: every press
    /// is followed by its release, which must not toggle anything.
    #[test]
    fn keys_act_on_presses_only() {
        let mut app = App::new();
        app.add_message::<KeyMessage>()
            .insert_resource(Pace::new(20.0))
            .insert_resource(TimeSeries(vec![DailyCounts {
                day: 7,
                susceptible: 90,
                infected: 8,
                recovered: 2,
            }]))
            .add_systems(Update, handle_keys);
        let tap = |app: &mut App, code| {
            for kind in [KeyEventKind::Press, KeyEventKind::Release] {
                app.world_mut().write_message(key(code, kind));
            }
            app.update();
        };

        tap(&mut app, KeyCode::Char(' '));
        tap(&mut app, KeyCode::Char('n'));
        tap(&mut app, KeyCode::Char('+'));
        let pace = app.world().resource::<Pace>();
        assert!(pace.paused, "one press, one toggle");
        assert_eq!((pace.steps, pace.days_per_second), (1, 40.0));
        assert_eq!(app.should_exit(), None);

        tap(&mut app, KeyCode::Char('q'));
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn fractions_of_a_day_carry_over() {
        let mut pace = Pace::new(20.0);
        // 1/32 s at 20 days/s is 5/8 of a day: whole days come in most
        // updates, and no fraction is lost.
        let days: Vec<u32> = (0..10).map(|_| pace.days_due(1.0 / 32.0)).collect();
        assert_eq!(days, [0, 1, 0, 1, 1, 0, 1, 1, 0, 1]);
    }

    #[test]
    fn a_stall_counts_a_quarter_second_at_most() {
        let mut pace = Pace::new(20.0);
        assert_eq!(pace.days_due(30.0), 5);
    }

    #[test]
    fn paused_only_the_requested_steps_run() {
        let mut pace = Pace::new(20.0);
        pace.paused = true;
        assert_eq!(pace.days_due(1.0), 0);
        pace.steps = 2;
        assert_eq!(pace.days_due(1.0), 2);
        assert_eq!(pace.days_due(1.0), 0, "steps are used up");
    }
}
