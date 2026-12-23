//! A small line for the chapter's programs: five stations whose status
//! changes on a fixed script, the conveyors between them with the parts
//! they hold, a rework loop back from the inspection, and a light barrier
//! at the end of each conveyor. Positions are in the schematic's units,
//! pixels at a zoom of 1, as a line's layout would give them (Volume 2,
//! Chapter 1).

use bevy::prelude::*;

// ANCHOR: model
/// A station of the line.
#[derive(Component, Debug)]
pub struct Station {
    pub name: &'static str,
}

/// What the model says a station is doing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Running,
    Idle,
    Blocked,
    Down,
}

/// A conveyor from one station to another, and how many parts fit on it.
#[derive(Component, Debug)]
pub struct Conveyor {
    pub from: Entity,
    pub to: Entity,
    pub capacity: usize,
}

/// The parts waiting on a conveyor.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queue(pub usize);

/// A light barrier at the end of a conveyor, and what it reads.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sensor {
    pub conveyor: Entity,
    pub blocked: bool,
    pub good: bool,
}

/// Where a station stands on the schematic: its center.
#[derive(Component, Clone, Copy, Debug)]
pub struct Place(pub Vec2);

/// The path a conveyor takes on the schematic, from its start to its end.
#[derive(Component, Clone, Debug)]
pub struct Route(pub Vec<Vec2>);
// ANCHOR_END: model

/// A station's size on the schematic.
pub const STATION_SIZE: Vec2 = Vec2::new(150.0, 90.0);

const STATIONS: [(&str, f32, Status); 5] = [
    ("Saw", -500.0, Status::Running),
    ("Mill", -250.0, Status::Blocked),
    ("Drill", 0.0, Status::Running),
    ("Wash", 250.0, Status::Down),
    ("Inspect", 500.0, Status::Idle),
];

/// Spawns the line: five stations in a row, four conveyors between them,
/// and the rework conveyor from Inspect back to the Mill, below the row.
pub fn spawn_line(mut commands: Commands) {
    let stations: Vec<Entity> = STATIONS
        .iter()
        .map(|&(name, x, status)| {
            commands
                .spawn((Station { name }, status, Place(Vec2::new(x, 60.0))))
                .id()
        })
        .collect();
    let half = STATION_SIZE / 2.0;
    // From each station's right side to the next one's left side, with the
    // parts already on the conveyor.
    let xs = STATIONS.map(|(_, x, _)| x);
    let mut conveyors: Vec<Entity> = stations
        .array_windows()
        .zip(xs.array_windows())
        .zip([3, 6, 1, 0])
        .map(|((&[from, to], &[from_x, to_x]), parts)| {
            commands
                .spawn((
                    Conveyor {
                        from,
                        to,
                        capacity: 6,
                    },
                    Queue(parts),
                    Route(vec![
                        Vec2::new(from_x + half.x, 60.0),
                        Vec2::new(to_x - half.x, 60.0),
                    ]),
                ))
                .id()
        })
        .collect();
    // The rework loop: down from Inspect, left below the row, up into the Mill.
    let rework = commands
        .spawn((
            Conveyor {
                from: stations[4],
                to: stations[1],
                capacity: 8,
            },
            Queue(2),
            Route(vec![
                Vec2::new(500.0, 60.0 - half.y),
                Vec2::new(500.0, -120.0),
                Vec2::new(-250.0, -120.0),
                Vec2::new(-250.0, 60.0 - half.y),
            ]),
        ))
        .id();
    conveyors.push(rework);
    for conveyor in conveyors {
        commands.spawn(Sensor {
            conveyor,
            blocked: false,
            good: true,
        });
    }
}

/// Plays the script: once a second, one thing on the line changes, the
/// same way in every run.
#[derive(Resource)]
pub struct LineScript {
    timer: Timer,
    step: usize,
}

impl Default for LineScript {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(1.0, TimerMode::Repeating),
            step: 0,
        }
    }
}

/// A station's status, a queue or a sensor changes, in turn.
pub fn play_script(
    time: Res<Time>,
    mut script: ResMut<LineScript>,
    mut stations: Query<&mut Status>,
    mut conveyors: Query<(&Conveyor, &mut Queue)>,
    mut sensors: Query<&mut Sensor>,
) {
    if !script.timer.tick(time.delta()).just_finished() {
        return;
    }
    script.step += 1;
    let step = script.step;
    match step % 3 {
        0 => {
            let order = [Status::Running, Status::Idle, Status::Blocked, Status::Down];
            let count = stations.iter().count();
            if let Some(mut status) = stations.iter_mut().nth(step % count) {
                *status = order[(step / 3) % order.len()];
            }
        }
        1 => {
            let count = conveyors.iter().count();
            if let Some((conveyor, mut queue)) = conveyors.iter_mut().nth(step % count)
            {
                queue.0 = (queue.0 + step) % (conveyor.capacity + 1);
            }
        }
        _ => {
            let count = sensors.iter().count();
            if let Some(mut sensor) = sensors.iter_mut().nth(step % count) {
                sensor.blocked.toggle();
                sensor.good = step % 7 != 2;
            }
        }
    }
}

/// The line and its script.
pub struct LinePlugin;

impl Plugin for LinePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LineScript>()
            .add_systems(Startup, spawn_line)
            .add_systems(Update, play_script);
    }
}
