//! The hall of Volume 2's line, built twice: once as it looks, for the
//! presentation camera, and once as a drawing, for the engineering camera.
//!
//! Each station is one entity with its data (`Station`, `StationStatus`).
//! Its children carry the two representations on two render layers, so each
//! camera sees only its own; the status is read from the station by both.

use bevy::camera::visibility::RenderLayers;
use bevy::color::palettes::css;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// The render layer of everything that looks like the real hall.
pub const PRESENTATION: usize = 0;
/// The render layer of the drawing: flat colors and edges.
pub const ENGINEERING: usize = 1;

/// The hall's inside dimensions in meters: length along x, width along z,
/// height of the roof's underside.
pub const HALL_LENGTH: f32 = 44.0;
pub const HALL_WIDTH: f32 = 24.0;
pub const HALL_HEIGHT: f32 = 8.0;

// ANCHOR: layout
/// One station of the line: its name and where it stands along the hall.
pub struct StationSpec {
    pub name: &'static str,
    pub x: f32,
}

/// The stations of line 1, as in Volume 2's `line1.layout.toml`: five
/// stations 7 m apart on the hall's axis, each 2.6 m by 2.6 m and 1.8 m high.
#[rustfmt::skip]
pub const LINE1: [StationSpec; 5] = [
    StationSpec { name: "Saw", x: -14.0 },
    StationSpec { name: "Mill", x: -7.0 },
    StationSpec { name: "Drill", x: 0.0 },
    StationSpec { name: "Wash", x: 7.0 },
    StationSpec { name: "Inspect", x: 14.0 },
];
pub const STATION_SIZE: Vec3 = Vec3::new(2.6, 1.8, 2.6);
// ANCHOR_END: layout

/// The skylights: openings in the roof, 2.5 m along the hall and 16 m across
/// it, centered at these x positions.
pub const SKYLIGHTS_X: [f32; 4] = [-16.5, -5.5, 5.5, 16.5];
pub const SKYLIGHT_SIZE: Vec2 = Vec2::new(2.5, 16.0);

// ANCHOR: station
/// A station of the line. Its children draw it; it holds the data.
#[derive(Component, Debug)]
pub struct Station {
    pub name: &'static str,
}

/// What a station is doing, as the twin reports it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StationStatus {
    Busy,
    Idle,
    Blocked,
    Down,
}

impl StationStatus {
    /// The flat color of the engineering view.
    pub fn color(self) -> Color {
        match self {
            StationStatus::Busy => Color::srgb(0.20, 0.66, 0.33),
            StationStatus::Idle => Color::srgb(0.62, 0.65, 0.70),
            StationStatus::Blocked => Color::srgb(0.96, 0.62, 0.04),
            StationStatus::Down => Color::srgb(0.86, 0.15, 0.15),
        }
    }

    /// The light of the stack lamp on the real machine, in nits.
    pub fn lamp(self) -> LinearRgba {
        let color = LinearRgba::from(self.color());
        color * 2_000.0
    }

    pub fn next(self) -> Self {
        match self {
            StationStatus::Busy => StationStatus::Idle,
            StationStatus::Idle => StationStatus::Blocked,
            StationStatus::Blocked => StationStatus::Down,
            StationStatus::Down => StationStatus::Busy,
        }
    }
}

/// The child that draws a station in the engineering view.
#[derive(Component)]
pub struct Schematic;

/// The child that shows a station's status on the real machine.
#[derive(Component)]
pub struct StackLamp;
// ANCHOR_END: station

// ANCHOR: luminaire
/// A ceiling luminaire: a glowing panel with a rectangular area light below
/// it. `lumens` is the luminous flux it emits downward.
#[derive(Component, Clone, Copy, Debug)]
pub struct Luminaire {
    pub lumens: f32,
    pub size: Vec2,
}

impl Luminaire {
    /// A 20,000 lm high-bay luminaire with a 1.2 m by 0.3 m diffuser.
    pub const HIGH_BAY: Luminaire = Luminaire {
        lumens: 20_000.0,
        size: Vec2::new(1.2, 0.3),
    };

    /// The luminance of the diffuser, in nits (cd/m^2). A flat, diffuse
    /// emitter of area A that sends a flux of F lumens to one side has a
    /// luminance of F / (pi A): the same luminaire, described as a surface.
    pub fn luminance(&self) -> f32 {
        self.lumens / (std::f32::consts::PI * self.size.x * self.size.y)
    }
}

/// The rows of luminaires: three rows across the hall, eight along it.
pub fn luminaire_positions() -> Vec<Vec3> {
    let mut positions = Vec::new();
    for z in [-7.0, 0.0, 7.0] {
        for i in 0..8 {
            let x = -19.25 + 5.5 * i as f32;
            positions.push(Vec3::new(x, HALL_HEIGHT - 0.9, z));
        }
    }
    positions
}
// ANCHOR_END: luminaire

/// The materials of the hall and its machines, made once and shared.
#[derive(Resource, Clone)]
pub struct PlantMaterials {
    pub floor: Handle<StandardMaterial>,
    pub concrete: Handle<StandardMaterial>,
    pub roof: Handle<StandardMaterial>,
    pub structure: Handle<StandardMaterial>,
    pub housing: Handle<StandardMaterial>,
    pub accent: Handle<StandardMaterial>,
    pub stainless: Handle<StandardMaterial>,
    pub aluminum: Handle<StandardMaterial>,
    pub rubber: Handle<StandardMaterial>,
    pub window: Handle<StandardMaterial>,
    pub floor_paint: Handle<StandardMaterial>,
    pub diffuser: Handle<StandardMaterial>,
}

// ANCHOR: plant_materials
impl PlantMaterials {
    pub fn new(materials: &mut Assets<StandardMaterial>) -> Self {
        let painted = |color: Color, roughness: f32| StandardMaterial {
            base_color: color,
            perceptual_roughness: roughness,
            ..default()
        };
        Self {
            // Epoxy-coated concrete: smooth enough to show a soft reflection.
            floor: materials.add(painted(Color::srgb(0.46, 0.49, 0.48), 0.45)),
            concrete: materials.add(painted(Color::srgb(0.70, 0.69, 0.66), 0.92)),
            roof: materials.add(painted(Color::srgb(0.78, 0.79, 0.80), 0.75)),
            // Painted steel of columns and beams.
            structure: materials.add(painted(Color::srgb(0.12, 0.22, 0.40), 0.5)),
            // Machine housings: light grey paint under a clear lacquer.
            housing: materials.add(StandardMaterial {
                clearcoat: 0.6,
                clearcoat_perceptual_roughness: 0.15,
                ..painted(Color::srgb(0.78, 0.79, 0.77), 0.4)
            }),
            accent: materials.add(StandardMaterial {
                clearcoat: 0.6,
                clearcoat_perceptual_roughness: 0.15,
                ..painted(Color::srgb(0.0, 0.36, 0.62), 0.4)
            }),
            // Stainless steel with a satin finish. Brushed steel would also
            // stretch its highlights (`anisotropy_strength`), but in Bevy
            // 0.20 anisotropic materials come out white under the sun and
            // point lights (see the chapter's pitfalls).
            stainless: materials.add(StandardMaterial {
                base_color: Color::srgb(0.80, 0.80, 0.79),
                metallic: 1.0,
                perceptual_roughness: 0.3,
                ..default()
            }),
            aluminum: materials.add(StandardMaterial {
                base_color: Color::srgb(0.91, 0.92, 0.92),
                metallic: 1.0,
                perceptual_roughness: 0.45,
                ..default()
            }),
            rubber: materials.add(painted(Color::srgb(0.04, 0.04, 0.04), 0.85)),
            // The machines' viewing windows, opaque here: dark and glossy.
            window: materials.add(StandardMaterial {
                reflectance: 0.6,
                ..painted(Color::srgb(0.04, 0.06, 0.07), 0.04)
            }),
            floor_paint: materials.add(painted(Color::srgb(0.95, 0.74, 0.05), 0.6)),
            // The luminaires' diffusers: the luminance of a 20,000 lm high
            // bay, weighted by the camera's exposure like any other light.
            diffuser: materials.add(StandardMaterial {
                base_color: Color::WHITE,
                emissive: LinearRgba::WHITE * Luminaire::HIGH_BAY.luminance(),
                emissive_exposure_weight: 1.0,
                ..default()
            }),
        }
    }
}
// ANCHOR_END: plant_materials

/// Builds the hall at startup and keeps the stations' status visible.
pub struct HallPlugin;

impl Plugin for HallPlugin {
    fn build(&self, app: &mut App) {
        app.init_gizmo_group::<EngineeringLines>()
            .add_systems(Startup, (configure_engineering_lines, spawn_hall))
            .add_systems(Update, (show_status, draw_engineering_lines));
    }
}

/// The gizmos of the engineering view: on its layer only.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct EngineeringLines;

fn configure_engineering_lines(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<EngineeringLines>();
    config.render_layers = RenderLayers::layer(ENGINEERING);
    config.line.width = 1.5;
}

/// A mesh with tangents: normal maps and anisotropic materials need them,
/// and so does Solari, which reads normal, UV and tangent for every vertex.
pub fn add_mesh(meshes: &mut Assets<Mesh>, shape: impl Into<Mesh>) -> Handle<Mesh> {
    let mesh: Mesh = shape.into();
    meshes.add(
        mesh.with_generated_tangents()
            .expect("primitive meshes have UVs"),
    )
}

fn presentation() -> RenderLayers {
    RenderLayers::layer(PRESENTATION)
}

fn engineering() -> RenderLayers {
    RenderLayers::layer(ENGINEERING)
}

/// The boxes of the presentation layer: a cuboid of `size` centered at
/// `center`, with a material.
fn solid(
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    size: Vec3,
    center: Vec3,
) -> impl Bundle {
    (
        Mesh3d(add_mesh(meshes, Cuboid::from_size(size))),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(center),
        presentation(),
    )
}

// ANCHOR: spawn_hall
pub fn spawn_hall(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let plant = PlantMaterials::new(&mut materials);
    spawn_shell(&mut commands, &mut meshes, &plant);
    spawn_line(&mut commands, &mut meshes, &mut materials, &plant);
    spawn_luminaires(&mut commands, &mut meshes, &plant);
    spawn_drawing(&mut commands, &mut meshes, &mut materials);
    commands.insert_resource(plant);
}
// ANCHOR_END: spawn_hall

/// The line and the luminaires, without the building: for a view whose
/// building comes from a scan.
pub fn spawn_line_and_luminaires(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let plant = PlantMaterials::new(&mut materials);
    spawn_line(&mut commands, &mut meshes, &mut materials, &plant);
    spawn_luminaires(&mut commands, &mut meshes, &plant);
    commands.insert_resource(plant);
}

/// Floor, walls with a band of windows, columns, beams and a roof with
/// skylights. Openings are gaps between boxes: there is no glass.
fn spawn_shell(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    plant: &PlantMaterials,
) {
    let (l, w, h) = (HALL_LENGTH, HALL_WIDTH, HALL_HEIGHT);
    let wall = 0.3;
    // The floor slab, and the yard outside it.
    commands.spawn(solid(
        meshes,
        &plant.floor,
        Vec3::new(l, 0.2, w),
        Vec3::new(0.0, -0.1, 0.0),
    ));
    commands.spawn(solid(
        meshes,
        &plant.concrete,
        Vec3::new(160.0, 0.2, 160.0),
        Vec3::new(0.0, -0.11, 0.0),
    ));

    // End walls, full height.
    for x in [-l / 2.0 - wall / 2.0, l / 2.0 + wall / 2.0] {
        commands.spawn(solid(
            meshes,
            &plant.concrete,
            Vec3::new(wall, h + 0.6, w + 2.0 * wall),
            Vec3::new(x, (h + 0.6) / 2.0, 0.0),
        ));
    }
    // Long walls: solid below 3 m and above 5.5 m; on the south side (+z)
    // a band of windows between piers every 4 m, the north side closed.
    for (z, windows) in [(-w / 2.0 - wall / 2.0, false), (w / 2.0 + wall / 2.0, true)] {
        if windows {
            commands.spawn(solid(
                meshes,
                &plant.concrete,
                Vec3::new(l, 3.0, wall),
                Vec3::new(0.0, 1.5, z),
            ));
            commands.spawn(solid(
                meshes,
                &plant.concrete,
                Vec3::new(l, h + 0.6 - 5.5, wall),
                Vec3::new(0.0, (5.5 + h + 0.6) / 2.0, z),
            ));
            let piers = (l / 4.0) as i32;
            for i in 0..=piers {
                let x = -l / 2.0 + 4.0 * i as f32;
                commands.spawn(solid(
                    meshes,
                    &plant.concrete,
                    Vec3::new(0.4, 2.5, wall),
                    Vec3::new(x, 4.25, z),
                ));
            }
        } else {
            commands.spawn(solid(
                meshes,
                &plant.concrete,
                Vec3::new(l, h + 0.6, wall),
                Vec3::new(0.0, (h + 0.6) / 2.0, z),
            ));
        }
    }

    // Columns along both long walls, and a beam across the hall on each pair.
    for i in 0..5 {
        let x = -l / 2.0 + 0.3 + (l - 0.6) / 4.0 * i as f32;
        for z in [-w / 2.0 + 0.3, w / 2.0 - 0.3] {
            commands.spawn(solid(
                meshes,
                &plant.structure,
                Vec3::new(0.4, h, 0.4),
                Vec3::new(x, h / 2.0, z),
            ));
        }
        commands.spawn(solid(
            meshes,
            &plant.structure,
            Vec3::new(0.35, 0.7, w),
            Vec3::new(x, h - 0.35, 0.0),
        ));
    }

    // The roof: a slab with four skylight openings. Between and beside the
    // openings it is built from strips.
    let t = 0.3;
    let roof_y = h + t / 2.0;
    let mut edges = vec![-l / 2.0];
    for x in SKYLIGHTS_X {
        edges.push(x - SKYLIGHT_SIZE.x / 2.0);
        edges.push(x + SKYLIGHT_SIZE.x / 2.0);
    }
    edges.push(l / 2.0);
    for pair in edges.chunks(2) {
        let (x0, x1) = (pair[0], pair[1]);
        commands.spawn(solid(
            meshes,
            &plant.roof,
            Vec3::new(x1 - x0, t, w),
            Vec3::new((x0 + x1) / 2.0, roof_y, 0.0),
        ));
    }
    let side = (w - SKYLIGHT_SIZE.y) / 2.0;
    for x in SKYLIGHTS_X {
        for z in [-w / 2.0 + side / 2.0, w / 2.0 - side / 2.0] {
            commands.spawn(solid(
                meshes,
                &plant.roof,
                Vec3::new(SKYLIGHT_SIZE.x, t, side),
                Vec3::new(x, roof_y, z),
            ));
        }
    }

    // Walkway lines painted on the floor, 10 cm wide, along both sides of
    // the line: thin boxes, so that every renderer sees them.
    for z in [-2.6, 2.6] {
        commands.spawn((
            solid(
                meshes,
                &plant.floor_paint,
                Vec3::new(l - 4.0, 0.004, 0.1),
                Vec3::new(0.0, 0.002, z),
            ),
            NotShadowCaster,
        ));
    }
}

/// The conveyor and the stations, each with a cabinet and a stack lamp.
fn spawn_line(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    plant: &PlantMaterials,
) {
    // The conveyor: a rubber belt on an aluminum frame, legs every 2 m.
    let length = 32.0;
    commands.spawn(solid(
        meshes,
        &plant.rubber,
        Vec3::new(length, 0.06, 0.6),
        Vec3::new(0.0, 0.83, 0.0),
    ));
    for z in [-0.34, 0.34] {
        commands.spawn(solid(
            meshes,
            &plant.aluminum,
            Vec3::new(length, 0.14, 0.06),
            Vec3::new(0.0, 0.8, z),
        ));
    }
    for i in 0..=16 {
        let x = -length / 2.0 + 2.0 * i as f32;
        for z in [-0.3, 0.3] {
            commands.spawn(solid(
                meshes,
                &plant.aluminum,
                Vec3::new(0.05, 0.73, 0.05),
                Vec3::new(x, 0.365, z),
            ));
        }
    }

    let statuses = [
        StationStatus::Busy,
        StationStatus::Busy,
        StationStatus::Blocked,
        StationStatus::Idle,
        StationStatus::Down,
    ];
    let lamp_mesh = add_mesh(meshes, Cylinder::new(0.06, 0.12));
    for (spec, status) in LINE1.iter().zip(statuses) {
        let s = STATION_SIZE;
        let lamp = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: status.lamp(),
            emissive_exposure_weight: 1.0,
            ..default()
        });
        commands
            .spawn((
                Station { name: spec.name },
                status,
                Transform::from_xyz(spec.x, 0.0, 0.0),
                Visibility::default(),
            ))
            .with_children(|station| {
                // The housing, with a blue base band and a stainless top.
                station.spawn(solid(
                    meshes,
                    &plant.housing,
                    s - Vec3::Y * 0.3,
                    Vec3::Y * (0.3 + (s.y - 0.3) / 2.0),
                ));
                station.spawn(solid(
                    meshes,
                    &plant.accent,
                    Vec3::new(s.x, 0.3, s.z),
                    Vec3::Y * 0.15,
                ));
                station.spawn(solid(
                    meshes,
                    &plant.stainless,
                    Vec3::new(s.x + 0.04, 0.04, s.z + 0.04),
                    Vec3::Y * (s.y + 0.02),
                ));
                // Viewing windows in the front and the back.
                for z in [s.z / 2.0 + 0.005, -s.z / 2.0 - 0.005] {
                    station.spawn(solid(
                        meshes,
                        &plant.window,
                        Vec3::new(1.4, 0.7, 0.01),
                        Vec3::new(0.0, 1.15, z),
                    ));
                }
                // The control cabinet beside the machine, and its stack lamp.
                station.spawn(solid(
                    meshes,
                    &plant.housing,
                    Vec3::new(0.8, 1.9, 0.45),
                    Vec3::new(0.5, 0.95, s.z / 2.0 + 0.6),
                ));
                station.spawn((
                    Mesh3d(lamp_mesh.clone()),
                    MeshMaterial3d(lamp),
                    Transform::from_xyz(0.5, 1.96, s.z / 2.0 + 0.6),
                    presentation(),
                    StackLamp,
                ));
                // The drawing: a flat box in the status color, no shadows.
                station.spawn((
                    Mesh3d(add_mesh(meshes, Cuboid::from_size(s))),
                    MeshMaterial3d(materials.add(StandardMaterial {
                        base_color: status.color(),
                        unlit: true,
                        ..default()
                    })),
                    Transform::from_translation(Vec3::Y * s.y / 2.0),
                    engineering(),
                    NotShadowCaster,
                    Schematic,
                ));
            });
    }
}

// ANCHOR: spawn_luminaires
fn spawn_luminaires(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    plant: &PlantMaterials,
) {
    let fixture = Luminaire::HIGH_BAY;
    let panel = add_mesh(meshes, Cuboid::new(fixture.size.x, 0.08, fixture.size.y));
    for position in luminaire_positions() {
        commands
            .spawn((
                fixture,
                Mesh3d(panel.clone()),
                MeshMaterial3d(plant.diffuser.clone()),
                Transform::from_translation(position),
                presentation(),
                NotShadowCaster,
            ))
            .with_child((
                // A rect light lies in its local XY plane and shines along
                // its local -Z: turned to face the floor, just below the
                // diffuser. Its intensity is the luminaire's flux.
                RectLight {
                    intensity: fixture.lumens,
                    width: fixture.size.x,
                    height: fixture.size.y,
                    range: 30.0,
                    ..default()
                },
                Transform::from_xyz(0.0, -0.05, 0.0).looking_to(Vec3::NEG_Y, Vec3::Z),
            ));
    }
}
// ANCHOR_END: spawn_luminaires

/// The engineering layer: a floor plate, the conveyor and the walkways, all
/// unlit. The stations' boxes are their own children.
fn spawn_drawing(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut flat = |color: Color, size: Vec3, center: Vec3| {
        (
            Mesh3d(add_mesh(meshes, Cuboid::from_size(size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                unlit: true,
                ..default()
            })),
            Transform::from_translation(center),
            engineering(),
            NotShadowCaster,
        )
    };
    commands.spawn(flat(
        Color::srgb(0.93, 0.94, 0.95),
        Vec3::new(HALL_LENGTH, 0.02, HALL_WIDTH),
        Vec3::new(0.0, -0.01, 0.0),
    ));
    commands.spawn(flat(
        Color::srgb(0.45, 0.47, 0.50),
        Vec3::new(32.0, 0.9, 0.7),
        Vec3::Y * 0.45,
    ));
    for z in [-2.6, 2.6] {
        commands.spawn(flat(
            css::GOLD.into(),
            Vec3::new(HALL_LENGTH - 4.0, 0.03, 0.1),
            Vec3::new(0.0, 0.01, z),
        ));
    }
}

/// Edges for the engineering view: the hall's outline, the columns and the
/// stations, so that flat colors still read as solids.
fn draw_engineering_lines(
    mut gizmos: Gizmos<EngineeringLines>,
    stations: Query<&GlobalTransform, With<Station>>,
) {
    let ink = Color::srgb(0.15, 0.17, 0.20);
    gizmos.cube(
        Transform::from_xyz(0.0, HALL_HEIGHT / 2.0, 0.0).with_scale(Vec3::new(
            HALL_LENGTH,
            HALL_HEIGHT,
            HALL_WIDTH,
        )),
        Color::srgb(0.55, 0.58, 0.62),
    );
    for i in 0..5 {
        let x = -HALL_LENGTH / 2.0 + 0.3 + (HALL_LENGTH - 0.6) / 4.0 * i as f32;
        for z in [-HALL_WIDTH / 2.0 + 0.3, HALL_WIDTH / 2.0 - 0.3] {
            gizmos.cube(
                Transform::from_xyz(x, HALL_HEIGHT / 2.0, z).with_scale(Vec3::new(
                    0.4,
                    HALL_HEIGHT,
                    0.4,
                )),
                Color::srgb(0.55, 0.58, 0.62),
            );
        }
    }
    gizmos.cube(
        Transform::from_xyz(0.0, 0.45, 0.0).with_scale(Vec3::new(32.0, 0.9, 0.7)),
        ink,
    );
    for station in &stations {
        let center = station.translation() + Vec3::Y * STATION_SIZE.y / 2.0;
        gizmos.cube(
            Transform::from_translation(center).with_scale(STATION_SIZE),
            ink,
        );
    }
}

// ANCHOR: show_status
/// Both views read the status from the station: the drawing's flat color and
/// the real machine's stack lamp follow it.
pub fn show_status(
    stations: Query<(&StationStatus, &Children), Changed<StationStatus>>,
    schematics: Query<&MeshMaterial3d<StandardMaterial>, With<Schematic>>,
    lamps: Query<&MeshMaterial3d<StandardMaterial>, With<StackLamp>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (status, children) in &stations {
        for child in children.iter() {
            if let Ok(material) = schematics.get(child)
                && let Some(mut m) = materials.get_mut(&material.0)
            {
                m.base_color = status.color();
            }
            if let Ok(material) = lamps.get(child)
                && let Some(mut m) = materials.get_mut(&material.0)
            {
                m.emissive = status.lamp();
            }
        }
    }
}
// ANCHOR_END: show_status
