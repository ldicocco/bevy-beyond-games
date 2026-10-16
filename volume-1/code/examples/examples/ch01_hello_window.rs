// harness: window frame=150
//! Chapter 1 - the same rooms, now with a window.
//!
//! The simulation logic is the same as in `ch01_hello_headless` (its systems now
//! read `Time`); we add `DefaultPlugins` (window, renderer, text, input...) and a
//! few *more* systems that turn the simulation data into colored rectangles and
//! labels.
//!
//! Run with: `cargo run --example ch01_hello_window`

use bevy::prelude::*;

/// Simulated minutes that pass per real second.
const SIM_MINUTES_PER_SECOND: f32 = 10.0;

#[derive(Component)]
struct Temperature(f32);

#[derive(Component)]
struct Insulation {
    loss_per_minute: f32,
}

#[derive(Component)]
struct Heater {
    on: bool,
    gain_per_minute: f32,
}

/// Marks the text entity that displays a room's state.
#[derive(Component)]
struct RoomLabel;

/// Marks the on-screen clock.
#[derive(Component)]
struct ClockText;

#[derive(Resource)]
struct Outdoor {
    temperature: f32,
}

#[derive(Resource, Default)]
struct SimClock {
    minutes: f32,
}

/// The bundled font has the degree sign; Bevy's built-in font is ASCII only.
#[derive(Resource)]
struct UiFont(Handle<Font>);

// ANCHOR: main
fn main() {
    App::new()
        // DefaultPlugins = MinimalPlugins minus the runner + window, renderer, UI, ...
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Chapter 1 - Rooms and thermostats".into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.08, 0.09, 0.11)))
        .insert_resource(Outdoor { temperature: 4.0 })
        .init_resource::<SimClock>()
        .add_systems(
            Startup,
            (load_font, spawn_rooms, spawn_camera_and_clock).chain(),
        )
        // The simulation: the same logic as the headless version.
        .add_systems(Update, (advance_clock, thermostat, heat_flow).chain())
        // The visualization: extra systems that only *read* the simulation data.
        .add_systems(
            Update,
            (color_rooms, update_labels, update_clock).after(heat_flow),
        )
        .run();
}
// ANCHOR_END: main

fn load_font(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands
        .insert_resource(UiFont(asset_server.load("fonts/MonaSans-VariableFont.ttf")));
}

// ANCHOR: spawn
fn spawn_rooms(mut commands: Commands, font: Res<UiFont>) {
    let rooms = [
        ("Office", 16.0, 0.010, Some(0.45), -320.0),
        ("Lab", 19.5, 0.020, Some(0.60), 0.0),
        ("Corridor", 15.0, 0.015, None, 320.0),
    ];
    for (name, temperature, loss, heater, x) in rooms {
        let mut room = commands.spawn((
            Name::new(name),
            Temperature(temperature),
            Insulation {
                loss_per_minute: loss,
            },
            // Visual components: a colored rectangle at a position on screen.
            Sprite::from_color(Color::WHITE, Vec2::new(280.0, 220.0)),
            Transform::from_xyz(x, 0.0, 0.0),
            // A child entity holds the text label; children move with their parent.
            children![(
                RoomLabel,
                Text2d::new(""),
                TextLayout::justify(Justify::Center),
                TextFont {
                    font: FontSource::Handle(font.0.clone()),
                    font_size: FontSize::Px(26.0),
                    ..default()
                },
                TextColor(Color::srgb(0.05, 0.05, 0.08)),
                Transform::from_xyz(0.0, 0.0, 1.0),
            )],
        ));
        if let Some(gain) = heater {
            room.insert(Heater {
                on: false,
                gain_per_minute: gain,
            });
        }
    }
}
// ANCHOR_END: spawn

fn spawn_camera_and_clock(mut commands: Commands, font: Res<UiFont>) {
    commands.spawn(Camera2d);
    commands.spawn((
        ClockText,
        Text::new(""),
        TextFont {
            font: FontSource::Handle(font.0.clone()),
            font_size: FontSize::Px(28.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: px(24),
            left: px(28),
            ..default()
        },
    ));
}

// ANCHOR: sim
fn advance_clock(time: Res<Time>, mut clock: ResMut<SimClock>) {
    clock.minutes += time.delta_secs() * SIM_MINUTES_PER_SECOND;
}

fn thermostat(mut rooms: Query<(&Temperature, &mut Heater)>) {
    for (temperature, mut heater) in &mut rooms {
        if temperature.0 < 20.0 {
            heater.on = true;
        } else if temperature.0 > 21.0 {
            heater.on = false;
        }
    }
}

fn heat_flow(
    time: Res<Time>,
    outdoor: Res<Outdoor>,
    mut rooms: Query<(&mut Temperature, &Insulation, Option<&Heater>)>,
) {
    // Simulated minutes elapsed during this frame.
    let dt = time.delta_secs() * SIM_MINUTES_PER_SECOND;
    for (mut temperature, insulation, heater) in &mut rooms {
        let loss = insulation.loss_per_minute * (temperature.0 - outdoor.temperature);
        let gain = match heater {
            Some(heater) if heater.on => heater.gain_per_minute,
            _ => 0.0,
        };
        temperature.0 += (gain - loss) * dt;
    }
}
// ANCHOR_END: sim

// ANCHOR: visuals
/// Map 14 C (cold, blue) .. 22 C (warm, orange) onto the rectangle's color.
fn color_rooms(mut rooms: Query<(&Temperature, &mut Sprite)>) {
    let cold = Color::srgb(0.35, 0.55, 0.95);
    let warm = Color::srgb(0.98, 0.55, 0.25);
    for (temperature, mut sprite) in &mut rooms {
        let t = ((temperature.0 - 14.0) / 8.0).clamp(0.0, 1.0);
        sprite.color = cold.mix(&warm, t);
    }
}

/// Rewrite each label from its parent room's components.
fn update_labels(
    rooms: Query<(&Name, &Temperature, Option<&Heater>, &Children)>,
    mut labels: Query<&mut Text2d, With<RoomLabel>>,
) {
    for (name, temperature, heater, children) in &rooms {
        let status = match heater {
            Some(h) if h.on => "heating",
            Some(_) => "idle",
            None => "no heater",
        };
        for child in children.iter() {
            if let Ok(mut text) = labels.get_mut(child) {
                text.0 = format!("{name}\n{:.1} °C\n{status}", temperature.0);
            }
        }
    }
}

fn update_clock(clock: Res<SimClock>, mut text: Single<&mut Text, With<ClockText>>) {
    let minutes = clock.minutes as u32;
    text.0 = format!(
        "Simulated time {:02}:{:02}   (outdoor 4.0 °C)",
        minutes / 60,
        minutes % 60
    );
}
// ANCHOR_END: visuals
