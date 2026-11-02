//! Flows at the stations as GPU particles (Chapter 12): coolant at the
//! Mill's spindle, vapor from the Wash station's stack. The view
//! configuration says where each station type's flow leaves its model and
//! which of the station's signals drive it, so a flow looks the same
//! whether the simulation, a replay or a device feeds the signals.
//!
//! The flows are illustrative, and a label says so: nobody computed the
//! coolant's path. They are visual only: nothing reads them back, and a
//! headless twin has none. An app adds `HanabiPlugin`, as Chapter 12's
//! programs do, and `StationFlowsPlugin`.

use bevy::prelude::*;
use bevy_hanabi::{
    AccelModifier, Attribute, ColorOverLifetimeModifier, CompiledParticleEffect,
    CpuValue, EffectAsset, EffectProperties, EffectSimulation, EffectSimulationTime,
    EffectSpawner, ExprWriter, Gradient, LinearDragModifier, ParticleEffect,
    RoundModifier, SetAttributeModifier, SetPositionCircleModifier,
    SetPositionSphereModifier, SetSizeModifier, ShapeDimension, SimulationSpace,
    SizeOverLifetimeModifier, SpawnerSettings, VectorType,
};
use twin2_core::prelude::*;
use twin2_signals::{Reading, SignalIndex};

use crate::cad::CadModel;
use crate::camera::TwinSceneCamera;
use crate::config::{FlowEntry, FlowKind, FlowScale, TwinView, TwinViewConfig};
use crate::models::{DressSystems, Dressed, StationLook, standing_offset};

/// The property the driver sets on every flow: the start speed, m/s.
pub const SPEED: &str = "speed";

impl FlowKind {
    /// Particles per second at full strength.
    pub fn full_rate(self) -> f32 {
        match self {
            FlowKind::Coolant => 2400.0,
            FlowKind::Vapor => 40.0,
        }
    }

    /// Start speed at full strength, m/s.
    pub fn full_speed(self) -> f32 {
        match self {
            FlowKind::Coolant => 2.0,
            FlowKind::Vapor => 0.5,
        }
    }
}

// ANCHOR: effects
/// Coolant: a jet down from the nozzle, within about 15 degrees of the
/// vertical, that falls. At full speed, its lifetime ends it where it
/// reaches the Mill's table, 0.22 m below the nozzle.
fn coolant_effect() -> EffectAsset {
    let w = ExprWriter::new();
    let speed = w.add_property(SPEED, 0.0.into());
    let position = SetPositionSphereModifier {
        center: w.lit(Vec3::ZERO).expr(),
        radius: w.lit(0.01).expr(),
        dimension: ShapeDimension::Volume,
    };
    let spread = (w.rand(VectorType::VEC3F) - w.lit(Vec3::splat(0.5)))
        * w.lit(Vec3::new(0.5, 0.0, 0.5));
    let direction = (spread + w.lit(Vec3::NEG_Y)).normalized();
    let velocity = SetAttributeModifier::new(
        Attribute::VELOCITY,
        (direction * w.prop(speed)).expr(),
    );
    let lifetime = SetAttributeModifier::new(Attribute::LIFETIME, w.lit(0.09).expr());
    let gravity = AccelModifier::new(w.lit(Vec3::new(0.0, -9.81, 0.0)).expr());
    let round = RoundModifier {
        roundness: w.lit(1.0).expr(),
    };
    EffectAsset::new(512, SpawnerSettings::rate(0.0.into()), w.finish())
        .with_name("coolant")
        .with_simulation_space(SimulationSpace::Local)
        .init(position)
        .init(velocity)
        .init(lifetime)
        .update(gravity)
        .render(SetSizeModifier {
            size: CpuValue::Single(Vec3::splat(0.008)),
        })
        .render(ColorOverLifetimeModifier::new(Gradient::constant(
            Vec4::new(0.55, 0.75, 1.0, 0.9),
        )))
        .render(round)
}

/// Vapor: a plume up from the stack's mouth that slows, keeps rising a
/// little, grows and fades over three seconds.
fn vapor_effect() -> EffectAsset {
    let w = ExprWriter::new();
    let speed = w.add_property(SPEED, 0.0.into());
    let position = SetPositionCircleModifier {
        center: w.lit(Vec3::ZERO).expr(),
        axis: w.lit(Vec3::Y).expr(),
        radius: w.lit(0.1).expr(),
        dimension: ShapeDimension::Volume,
    };
    let spread = (w.rand(VectorType::VEC3F) - w.lit(Vec3::splat(0.5)))
        * w.lit(Vec3::new(0.4, 0.0, 0.4));
    let direction = (spread + w.lit(Vec3::Y)).normalized();
    let velocity = SetAttributeModifier::new(
        Attribute::VELOCITY,
        (direction * w.prop(speed)).expr(),
    );
    let lifetime = SetAttributeModifier::new(Attribute::LIFETIME, w.lit(3.0).expr());
    let drag = LinearDragModifier::new(w.lit(1.5).expr());
    let lift = AccelModifier::new(w.lit(Vec3::new(0.0, 0.3, 0.0)).expr());
    let round = RoundModifier {
        roundness: w.lit(1.0).expr(),
    };
    let white = Vec3::new(0.92, 0.94, 0.96);
    EffectAsset::new(256, SpawnerSettings::rate(0.0.into()), w.finish())
        .with_name("vapor")
        .with_simulation_space(SimulationSpace::Local)
        .init(position)
        .init(velocity)
        .init(lifetime)
        .update(drag)
        .update(lift)
        .render(SizeOverLifetimeModifier {
            gradient: Gradient::linear(Vec3::splat(0.06), Vec3::splat(0.4)),
            screen_space_size: false,
        })
        .render(ColorOverLifetimeModifier::new(Gradient::linear(
            white.extend(0.35),
            white.extend(0.0),
        )))
        .render(round)
}
// ANCHOR_END: effects

/// The two effect assets, one per kind; each flow is an instance.
#[derive(Resource)]
pub struct FlowEffects {
    coolant: Handle<EffectAsset>,
    vapor: Handle<EffectAsset>,
}

impl FlowEffects {
    pub fn of(&self, kind: FlowKind) -> Handle<EffectAsset> {
        match kind {
            FlowKind::Coolant => self.coolant.clone(),
            FlowKind::Vapor => self.vapor.clone(),
        }
    }
}

// ANCHOR: station_flow
/// On a flow's emitter: the station's signals that drive it, by tag, and
/// the strength the driver set last (`None`: off).
#[derive(Component, Debug)]
pub struct StationFlow {
    pub kind: FlowKind,
    pub active: String,
    pub scale: Option<FlowScale>,
    pub strength: Option<f32>,
}
// ANCHOR_END: station_flow

/// The systems of the flows, in `Update`, after the stations are dressed.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FlowSystems;

pub struct StationFlowsPlugin;

impl Plugin for StationFlowsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (add_effects, spawn_label))
            .add_systems(
                Update,
                (place_flows, drive_flows, wall_clock, show_label)
                    .chain()
                    .in_set(FlowSystems)
                    .after(DressSystems)
                    .run_if(in_state(AppState::Ready)),
            );
    }
}

fn add_effects(mut effects: ResMut<Assets<EffectAsset>>, mut commands: Commands) {
    commands.insert_resource(FlowEffects {
        coolant: effects.add(coolant_effect()),
        vapor: effects.add(vapor_effect()),
    });
}

// ANCHOR: place_flows
/// Puts its type's flow on every station whose model stands, at the point
/// of the model file that the view configuration names. The flow is a
/// child of the station's look, so it goes when the station is dressed
/// again, and comes back with the new model.
#[allow(clippy::type_complexity)]
fn place_flows(
    mut commands: Commands,
    view: Option<Res<TwinView>>,
    configs: Res<Assets<TwinViewConfig>>,
    models: Res<Assets<CadModel>>,
    effects: Res<FlowEffects>,
    stations: Query<(&Name, &Dressed, &Children), Changed<Dressed>>,
    looks: Query<(), With<StationLook>>,
) {
    let Some(config) = view.as_ref().and_then(|view| configs.get(&view.0)) else {
        return;
    };
    for (name, dressed, children) in &stations {
        let Some(flow) = config.flow_of(name) else {
            continue;
        };
        let Some(model) = dressed.model.and_then(|id| models.get(id)) else {
            continue;
        };
        let Some(look) = children.iter().find(|child| looks.contains(*child)) else {
            continue;
        };
        let file_point = Vec3::from_array(flow.at);
        let at = standing_offset(model)
            + model.settings.to_bevy().transform_point(file_point);
        commands.spawn((
            Name::new(format!("{name} flow")),
            station_flow(&station_prefix(name), flow),
            ParticleEffect::new(effects.of(flow.kind)),
            EffectSpawner::new(&SpawnerSettings::rate(0.0.into())),
            EffectProperties::default(),
            Transform::from_translation(at),
            ChildOf(look),
        ));
    }
}
// ANCHOR_END: place_flows

/// A flow of the station whose tags start with `prefix`.
pub fn station_flow(prefix: &str, flow: &FlowEntry) -> StationFlow {
    StationFlow {
        kind: flow.kind,
        active: format!("{prefix}.{}", flow.active),
        scale: flow.scale.clone().map(|scale| FlowScale {
            signal: format!("{prefix}.{}", scale.signal),
            ..scale
        }),
        strength: None,
    }
}

// ANCHOR: strength
/// The strength of a flow, from its signals' readings: `None` (off) unless
/// `active` reads true, else the scale signal's place between `zero` and
/// `full`, in steps of 5 % so that a spindle running up does not reset the
/// spawner every frame. A signal that is missing or not good counts as
/// off: the view shows no flow it cannot vouch for.
pub fn strength(
    active: Option<&Reading>,
    scale: Option<(&FlowScale, Option<&Reading>)>,
) -> Option<f32> {
    fn good(reading: Option<&Reading>) -> Option<&Reading> {
        reading.filter(|r| r.quality.is_good())
    }
    if good(active)?.value.as_bool() != Some(true) {
        return None;
    }
    let Some((scale, reading)) = scale else {
        return Some(1.0);
    };
    let value = good(reading)?.value.as_number()?;
    let fraction = ((value - scale.zero) / (scale.full - scale.zero)).clamp(0.0, 1.0);
    Some(((fraction * 20.0).round() / 20.0) as f32)
}
// ANCHOR_END: strength

// ANCHOR: drive_flows
/// Each flow follows its station's signals: a spawn rate and a start speed
/// in proportion to its strength, as Chapter 12's `drive_emitters` passes
/// the clean room's flows. Particles already alive finish their flight.
fn drive_flows(
    index: Option<Res<SignalIndex>>,
    readings: Query<&Reading>,
    mut flows: Query<(&mut StationFlow, &mut EffectSpawner, &mut EffectProperties)>,
) {
    let Some(index) = index else {
        return;
    };
    let read = |tag: &str| index.tag(tag).and_then(|signal| readings.get(signal).ok());
    for (mut flow, mut spawner, mut properties) in &mut flows {
        let scale = flow
            .scale
            .as_ref()
            .map(|scale| (scale, read(&scale.signal)));
        let wanted = strength(read(&flow.active), scale);
        if wanted == flow.strength {
            continue;
        }
        flow.strength = wanted;
        let level = wanted.unwrap_or(0.0);
        spawner.settings =
            SpawnerSettings::rate((flow.kind.full_rate() * level).into());
        spawner.reset();
        spawner.active = wanted.is_some();
        properties.set(SPEED, (flow.kind.full_speed() * level).into());
    }
}
// ANCHOR_END: drive_flows

// ANCHOR: wall_clock
/// Hanabi's clock runs on the virtual clock, which the line's speed sets;
/// at its inverse, the flows move in wall-clock time while the line runs
/// ten times faster, and still stop when it pauses.
fn wall_clock(
    speed: Single<&SimSpeed, (With<ProductionLine>, Changed<SimSpeed>)>,
    mut time: ResMut<Time<EffectSimulation>>,
) {
    if speed.0 > 0.0 {
        time.set_relative_speed_f64(1.0 / speed.0);
    }
}
// ANCHOR_END: wall_clock

/// The label that says what the flows are, and whether their effects run
/// (Chapter 12's `effect_status`).
#[derive(Component)]
struct FlowsLabel;

fn spawn_label(mut commands: Commands) {
    commands.spawn((
        FlowsLabel,
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(13.0)),
        TextColor(Color::srgb(0.85, 0.87, 0.90)),
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            // Below Volume 2's top bar, in a view that has one.
            top: px(56),
            right: px(12),
            padding: UiRect::axes(px(10), px(6)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.06, 0.07, 0.09, 0.85)),
    ));
}

fn show_label(
    flows: Query<Option<&CompiledParticleEffect>, With<StationFlow>>,
    label: Single<
        (Entity, &mut Text, &mut Node, Has<UiTargetCamera>),
        With<FlowsLabel>,
    >,
    camera: Option<Single<Entity, With<TwinSceneCamera>>>,
    time: Res<Time<Real>>,
    mut commands: Commands,
) {
    let (entity, mut text, mut node, targeted) = label.into_inner();
    // On the 3D view's camera, so that the label is in its viewport: the
    // workbench's scene tab, where the workbench covers the window.
    if let Some(camera) = camera
        && !targeted
    {
        commands.entity(entity).insert(UiTargetCamera(*camera));
    }
    let total = flows.iter().count();
    let display = if total == 0 {
        Display::None
    } else {
        Display::Flex
    };
    if node.display != display {
        node.display = display;
    }
    let ready = flows.iter().flatten().filter(|e| e.is_ready()).count();
    let status = if ready == total {
        format!("{ready} of {total} effects ready")
    } else if time.elapsed_secs() < 5.0 {
        "compiling shaders".into()
    } else {
        format!(
            "{} of {total} effects NOT READY, see the log",
            total - ready
        )
    };
    let line = format!("Flows: illustrative, not computed ({status})");
    if text.0 != line {
        text.0 = line;
    }
}
