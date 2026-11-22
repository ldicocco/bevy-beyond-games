# Chapter 13 · Realistic Views

The twins of the earlier chapters are drawings. Volume 2's line is a row of boxes on a
gray floor, colored by status, and Chapter 7 put CAD models in their place. An engineer
reads such a view at a glance; a plant manager, a customer or an approval board often
does not. People recognize a place by its light and its materials: the sun on the floor
under a skylight, the gloss of lacquered machine housings, steel that mirrors the
luminaires. A view that shows those things is easier to read for people who do not
work with drawings, and easier to trust. It is also useful in its own right. Design
reviews ask how much daylight reaches a workstation, and documents and presentations
need still images.

Realism competes with legibility, though. Volume 1, Chapter 18 warned that light and
tonemapping change colors, so a view where color encodes a value must stay unlit. The
answer is not to choose between the two. In Bevy, how a scene looks is decided by the
camera and by the assets, not by the application. One world can be seen by two cameras:
an engineering camera that draws flat status colors, and a presentation camera that
renders the hall as it looks. This chapter builds both over the same hall, and then the
presentation camera's ingredients one by one: physical light, a sky and a sun placed by
a real site and date, materials, what it all costs, and finally still images rendered
by a path tracer, which computes the light that bounces through the hall.

Everything in this chapter is Bevy's own, except for the last section: a scanned hall,
drawn as Gaussian splats with `bevy_gaussian_splatting` behind the twin's own machines.

**In this chapter you will learn:**

- how one world is drawn twice, by cameras that see different render layers and render
  them differently
- how Bevy measures light (lux, lumens, nits, exposure) and how one luminaire is
  described both as a light and as a glowing surface
- how to place the sun for a site, a date and a time, test it against published
  values, and render a day in the hall without a window
- what the rasterizer can and cannot do indoors: environment light without a roof,
  area lights without shadows, materials that mirror the wrong surroundings
- what each feature of a realistic view costs in frame time
- how to render path-traced stills with Solari, and decide first whether the machine
  can
- how to place a scanned hall in the twin's coordinates from survey targets, check the
  fit, and draw the scan behind the twin's machines, at what cost

## Two views of one world

The chapter's crate is `code/crates/ch13-realistic-views/`. Its `hall` module builds a
hall of 44 by 24 meters around the five stations of Volume 2's line, at the positions
of its layout file: a floor, walls with a band of windows on the south side, columns,
beams, a roof with four skylights, 24 ceiling luminaires and the conveyor.

```rust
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
```

Every visible thing in the hall is built twice, on two **render layers**. A render
layer is a tag (`RenderLayers`, Volume 1, Chapter 24) that decides which cameras draw
an entity: a camera draws only the entities whose layers intersect its own. Layer 0
holds the hall as it looks, with painted steel, lacquer, glass and luminaires. Layer 1
holds the drawing: a light floor plate, the conveyor as a gray band, and a flat box per
station in its status color.

The station itself is one entity with the data. Its representations are children:

```rust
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
```

Both representations read the same status. The drawing's box shows it as a flat
color; the real machine shows it on its stack lamp, a small emissive cylinder on the
control cabinet, as a real machine does:

```rust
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
```

![The Drill station is one entity with its data; its children draw it, on two render layers. The presentation camera sees layer 0, the engineering camera layer 1, and show_status writes the status into both representations when it changes.](../images/ch13-two-looks.svg)

The cameras differ in two ways: which layer they see, and what they do with the light.
The engineering camera keeps colors as they are. Its materials are unlit, and
`Tonemapping::Linear` applies no tone curve:

```rust
/// The drawing: the engineering layer, unlit colors shown as they are, a
/// light background and multisampled edges.
pub fn engineering_camera() -> impl Bundle {
    (
        Camera3d::default(),
        RenderLayers::layer(ENGINEERING),
        // No tone curve: a status color on screen is the color in the code.
        Tonemapping::Linear,
        Msaa::Sample4,
    )
}
```

> [!NOTE]
> **Changed in 0.20:** `Tonemapping::None` is now a full pass-through, which also skips
> color grading and the deband dither. Code that used `None` to turn the tone curve off
> should use the new `Tonemapping::Linear`, as here.

The presentation camera is a bundle of the components the following sections explain:
high dynamic range, an exposure, a neutral tone curve, the sky, and the sky's light:

```rust
/// The view of the real hall: physical exposure, the sky's light, a neutral
/// tone curve. The effects that depend on quality come from `Quality`.
pub fn presentation_camera(quality: Quality) -> impl Bundle {
    (
        Camera3d::default(),
        RenderLayers::layer(PRESENTATION),
        // High dynamic range: values above 1.0 survive until tonemapping.
        Hdr,
        // A daylit interior: 0.7 stops brighter than Bevy's default (the
        // Blender-calibrated 9.7), 6 stops darker than a sunny day outside.
        Exposure { ev100: 9.0 },
        Tonemapping::AgX,
        // The sky: drawn behind the scene, and used as light. Indoors that
        // light must be scaled down: an environment map has no idea that a
        // roof is in the way (see `INDOOR_SKY`).
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight {
            intensity: INDOOR_SKY,
            ..default()
        },
        quality,
    )
}

/// The share of the sky's light an environment map may add inside the hall.
/// A crude stand-in for what the roof hides; light probes or ray tracing
/// would compute it. The intensity is read once, when the component is
/// inserted: to change it later, insert the component again.
pub const INDOOR_SKY: f32 = 0.03;
```

`ch13_two_views` puts the two side by side. The presentation camera is Bevy's free
camera (`FreeCamera`, from the `free_camera` cargo feature), and the engineering camera
copies its transform every frame, so both views move together.

```sh
cargo run -p ch13-realistic-views --example ch13_two_views
```

```rust
fn spawn_cameras(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // On a platform in the north-west corner, looking down the line toward
    // the windows in the south wall.
    let eye = Transform::from_xyz(-20.0, 4.0, -9.0)
        .looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y);
    let mut target = || {
        images.add(Image::new_target_texture(
            VIEW.x,
            VIEW.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ))
    };
    let (real, drawn) = (target(), target());

    commands.spawn((
        presentation_camera(quality_from_args()),
        RenderTarget::Image(real.clone().into()),
        eye,
        FreeCamera::default(),
    ));
    commands.spawn((
        engineering_camera(),
        Camera {
            clear_color: ClearColorConfig::Custom(Color::srgb(0.98, 0.98, 0.99)),
            ..default()
        },
        RenderTarget::Image(drawn.clone().into()),
        eye,
        Follower,
    ));
    // The window's own camera draws only the user interface: the two
    // images, side by side.
    commands.spawn(Camera2d);
```

The usual way to split a window is two viewports (Volume 1, Chapter 18). Here each
camera renders into an image of its own instead, and the window's only camera draws the
two images as user interface. The reason is a bug: in Bevy 0.20, temporal
anti-aliasing, which the presentation camera uses from `Quality::Medium` on, draws a
viewport's picture shifted or cropped. An image target is a full texture, and the bug
does not apply.

![Two cameras on one world. Left, the presentation view at quality Medium: sun from the south-east through the windows and the skylights, luminaires, lacquered housings with their stack lamps. Right, the engineering view: unlit status colors and edges drawn with gizmos, the Drill blocked (amber) and the Inspect station down (red).](../images/screens/ch13_two_views.png)

Press S and the Drill's status changes in both views at once. The data did not move;
only the cameras differ. This is the pattern for the twin: one model, as many looks as
there are audiences, each a camera with its layers and components.

## Light in physical units

Volume 1, Chapter 18 introduced Bevy's physical light units. A realistic view depends
on them, so here they are in full:

| Quantity | Unit | Used for | Typical values |
|---|---|---|---|
| Illuminance | lux (lm/m²) | `DirectionalLight` | 130,000 sunlight above the air, 100,000 direct sun, 500 a workshop |
| Luminous flux | lumen | `PointLight`, `SpotLight`, `RectLight` | 800 a household bulb, 20,000 a high-bay luminaire |
| Luminance | nit (cd/m²) | emissive materials, ambient light | 100 a monitor, 18,000 a luminaire's diffuser, 10,000 a clear sky |

`light_consts::lux` has named values from `MOONLESS_NIGHT` to `RAW_SUNLIGHT`, and
`light_consts::lumens` has a few for lamps.

### One luminaire, two descriptions

A ceiling luminaire is a light source and a visible object. The rasterizer needs the
light: a `RectLight`, a rectangular area light in Bevy 0.20, with the luminaire's flux
in lumens. The camera needs the object: a panel whose diffuser glows. Its emissive
color is a luminance in nits, and the two are related. A flat diffuse emitter of area
$A$ that sends a flux $\Phi$ to one side has the luminance

$$L = \frac{\Phi}{\pi A}$$

so a 20,000 lm high bay with a diffuser of 1.2 by 0.3 meters glows at 17,684 nits:

```rust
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
```

The diffuser's material sets `emissive_exposure_weight: 1.0`. By default (0.0) an
emissive color is not scaled by the camera's exposure at all, which suits a marker in a
diagram; for a luminaire, the exposure must apply as it applies to every other light, or
a 17,684 nit panel would wash the whole picture out:

```rust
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
```

Two things about rect lights matter here. They need the `area_light_luts` cargo
feature, which this crate turns on with three others it alone needs:

```toml
# Everything in this chapter is Bevy's own; the crate only turns on features
# that are off by default:
# - `area_light_luts`: the lookup tables rectangular area lights need;
# - `experimental_pbr_pcss`: soft shadows that widen with distance (PCSS);
# - `free_camera`: the built-in fly camera, to walk the hall;
# - `bevy_solari`: ray-traced lighting and its reference path tracer, for
#   the photo mode.
bevy = { workspace = true, features = [
    "area_light_luts",
    "experimental_pbr_pcss",
    "free_camera",
    "bevy_solari",
] }
```

And they cast no shadows: their documentation says so. In the hall, the floor under a
machine receives the luminaires' light as if the machine were not there. Shadows of the
sun are drawn; shadows of the luminaires are not, and only the path tracer at the end of
the chapter puts them back.

### Exposure

A camera turns the light that arrives at it into an image through its exposure. Bevy
expresses it as $EV_{100}$, the exposure value at ISO 100: each step of 1 halves the
light the image receives. The `Exposure` component holds it, with constants for common
scenes (`INDOOR` 7, `BLENDER` 9.7, the default, `OVERCAST` 12, `SUNLIGHT` 15), and
`Exposure::from_physical_camera` computes it from an aperture, a shutter time and an
ISO sensitivity, as a photographer would set them. Bevy then scales the light by
$1 / (1.2 \cdot 2^{EV_{100}})$.

The hall's presentation camera uses 9.0, 0.7 stops brighter than Bevy's default and
6 stops darker than a sunny scene outdoors. Every fixed exposure is a choice: the same
value makes a dawn interior black and a noon interior white. The next section shows
both, and the alternative, automatic exposure.

### Tonemapping

After exposure, the brightest parts of the image are still far above 1.0, the most a
screen can show: the sun patches on the floor and the luminaires. A tone curve maps
them into the screen's range. Bevy's default, `TonyMcMapface`, and `AgX`, used here, are
both neutral, with little shift of hue; `AcesFitted` raises contrast and shifts bright
colors on purpose. `Hdr` on the camera gives it a floating-point image to draw into, so
that the effects after the main pass, bloom and automatic exposure, see the values above
1.0; without it, the tone curve is applied as each object is drawn.

## Sky and sun

### Bevy's atmosphere

Bevy 0.20 has a physical sky: `Atmosphere`, a planet's air, rendered and used as light.
An entity holds the planet, and each camera that should see it gets
`AtmosphereSettings`:

```rust
fn spawn_sky(
    mut commands: Commands,
    clock: Res<SkyClock>,
    mut media: ResMut<Assets<ScatteringMedium>>,
) {
    // The planet's atmosphere: Earth's air and aerosols. Placed at its
    // default, the planet's center lies one Earth radius below the origin,
    // so the floor is at sea level and the sky is overhead.
    commands.spawn(Atmosphere::earth(
        media.add(ScatteringMedium::earth(256, 256)),
    ));

    // The sun, with the illuminance it has above the atmosphere. The
    // atmosphere dims and reddens it along the way, as low as the sun is.
    commands.spawn((
        Sun,
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        // Shadow cascades sized for a hall: sharp shadows near the camera,
        // nothing beyond 80 m.
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 12.0,
            maximum_distance: 80.0,
            ..default()
        }
        .build(),
        sun_transform(&clock.position(), clock.north),
    ));
}
```

The sun is an ordinary `DirectionalLight`, with `SunDisk` for its visible disk and the
illuminance it has above the air, `RAW_SUNLIGHT`. With an atmosphere in the scene, Bevy
attenuates the light by the air between the sun and each surface: a low sun is dimmer
and redder, without any code of yours. `AtmosphereEnvironmentMapLight` on the
presentation camera turns the rendered sky into an environment map, the light that
reaches a surface from every direction of the sky, and the next section shows why the
hall needs only a little of it.

### Where the sun is

For a design review, the sun must stand where it stands on the site at that moment. Two
angles give its position: the **azimuth**, the compass bearing (0 north, 90 east, 180
south), and the **elevation** above the horizon. Both follow from four steps of
astronomy, here in the form of NOAA's solar calculator, after Jean Meeus:

1. **The day, as a number.** Dates become a *Julian day*, a continuous count of days,
   so that the time since the epoch J2000.0 is a subtraction.
2. **The sun along its orbit.** The sun's mean longitude and anomaly grow linearly with
   time; the *equation of center* corrects for the elliptical orbit, and the axial tilt
   (*obliquity*, 23.44 degrees) turns the result into the sun's **declination**, its
   latitude on the sky.
3. **The clock.** The sun crosses the meridian a few minutes before or after noon,
   depending on the season (the *equation of time*) and on how far the site lies from
   its time zone's meridian. The **hour angle** is the sun's distance from the meridian:
   15 degrees per hour, 0 at solar noon.
4. **The horizon.** Latitude, declination and hour angle give the elevation and the
   azimuth by spherical trigonometry.

```rust
/// The sun as seen from a site: compass bearing and height above the horizon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolarPosition {
    /// Degrees clockwise from north: 90 is east, 180 south, 270 west.
    pub azimuth_deg: f64,
    /// Degrees above the horizon, without atmospheric refraction.
    pub elevation_deg: f64,
    /// The sun's declination: how far north of the equator it stands today.
    pub declination_deg: f64,
    /// The equation of time, in minutes: how far the sun runs ahead of a
    /// clock that assumes it crosses the meridian at 12:00 every day.
    pub equation_of_time_min: f64,
}

/// NOAA's solar position algorithm for one site and one moment.
pub fn solar_position(site: Site, time: UtcTime) -> SolarPosition {
    // Julian centuries since the epoch J2000.0 (1 January 2000, 12:00 TT).
    let t = (time.julian_day() - 2451545.0) / 36525.0;

    // The sun's mean longitude and mean anomaly, and the orbit's eccentricity.
    let l0 = (280.46646 + t * (36000.76983 + t * 0.0003032)).rem_euclid(360.0);
    let m = 357.52911 + t * (35999.05029 - 0.0001537 * t);
    let e = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);

    // Equation of center: from the mean to the true position on the ellipse.
    let c = sin_d(m) * (1.914602 - t * (0.004817 + 0.000014 * t))
        + sin_d(2.0 * m) * (0.019993 - 0.000101 * t)
        + sin_d(3.0 * m) * 0.000289;
    let omega = 125.04 - 1934.136 * t;
    let apparent_longitude = l0 + c - 0.00569 - 0.00478 * sin_d(omega);

    // The tilt of Earth's axis, and the sun's declination.
    let mean_obliquity = 23.0
        + (26.0 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.0) / 60.0;
    let obliquity = mean_obliquity + 0.00256 * cos_d(omega);
    let declination = asin_d(sin_d(obliquity) * sin_d(apparent_longitude));

    // Equation of time, in minutes.
    let y = tan_d(obliquity / 2.0).powi(2);
    let equation_of_time = 4.0
        * (y * sin_d(2.0 * l0) - 2.0 * e * sin_d(m)
            + 4.0 * e * y * sin_d(m) * cos_d(2.0 * l0)
            - 0.5 * y * y * sin_d(4.0 * l0)
            - 1.25 * e * e * sin_d(2.0 * m))
        .to_degrees();

    // True solar time at the site, and the hour angle: 0 at local solar noon,
    // 15 degrees per hour, negative in the morning.
    let minutes_utc = time.day_fraction() * 1440.0;
    let solar_minutes =
        (minutes_utc + equation_of_time + 4.0 * site.longitude_deg).rem_euclid(1440.0);
    let hour_angle = solar_minutes / 4.0 - 180.0;

    // From the equatorial frame to the horizon: zenith angle and azimuth.
    let lat = site.latitude_deg;
    let cos_zenith = (sin_d(lat) * sin_d(declination)
        + cos_d(lat) * cos_d(declination) * cos_d(hour_angle))
    .clamp(-1.0, 1.0);
    let zenith = cos_zenith.acos().to_degrees();
    let cos_azimuth = ((sin_d(lat) * cos_zenith - sin_d(declination))
        / (cos_d(lat) * sin_d(zenith)))
    .clamp(-1.0, 1.0);
    let from_south = cos_azimuth.acos().to_degrees();
    let azimuth = if hour_angle > 0.0 {
        (from_south + 180.0).rem_euclid(360.0)
    } else {
        (540.0 - from_south).rem_euclid(360.0)
    };

    SolarPosition {
        azimuth_deg: azimuth,
        elevation_deg: 90.0 - zenith,
        declination_deg: declination,
        equation_of_time_min: equation_of_time,
    }
}
```

Turning the position into a direction needs to know where north lies in the scene. The
hall's line runs from west to east along x, so north is -z; `SkyClock` holds the site,
the time and that direction, and a system moves the sun's light when the clock changes:

```rust
/// The unit vector from the scene toward the sun, in a world where `north`
/// is the direction of geographic north on the floor and Y is up. East is
/// `north` turned 90 degrees clockwise seen from above.
pub fn direction_to_sun(position: &SolarPosition, north: Dir3) -> Vec3 {
    let north = Vec3::from(north);
    let east = north.cross(Vec3::Y);
    let (azimuth, elevation) = (
        (position.azimuth_deg as f32).to_radians(),
        (position.elevation_deg as f32).to_radians(),
    );
    let horizontal = north * azimuth.cos() + east * azimuth.sin();
    (horizontal * elevation.cos() + Vec3::Y * elevation.sin()).normalize()
}

/// The transform of a `DirectionalLight` standing for the sun. A directional
/// light shines along its local -Z, so it looks away from the sun.
pub fn sun_transform(position: &SolarPosition, north: Dir3) -> Transform {
    let to_sun = direction_to_sun(position, north);
    Transform::IDENTITY.looking_to(-to_sun, Vec3::Y)
}
```

```rust
/// Where and when the hall stands. Changing it moves the sun.
#[derive(Resource, Clone, Copy, Debug)]
pub struct SkyClock {
    pub site: Site,
    pub time: UtcTime,
    /// Geographic north on the hall's floor. The line runs along x, from
    /// west to east, so north is -z: the windows in the +z wall face south.
    pub north: Dir3,
}

impl Default for SkyClock {
    fn default() -> Self {
        Self {
            site: Site::MUNICH,
            // 21 June, 10:30 in Munich (CEST, UTC+2).
            time: UtcTime::new(2026, 6, 21, 8, 30),
            north: Dir3::NEG_Z,
        }
    }
}

impl SkyClock {
    pub fn position(&self) -> SolarPosition {
        solar_position(self.site, self.time)
    }
}

/// The directional light that stands for the sun.
#[derive(Component)]
pub struct Sun;
```

A formula like this one is easy to get subtly wrong, so it is tested against values
published by someone else. NREL's Solar Position Algorithm, a more precise method, has
a worked example in its paper; NOAA's formulas must agree with it to a few hundredths of
a degree:

```rust
/// NREL's Solar Position Algorithm (Reda and Andreas, 2004) gives a worked
/// example: Golden, Colorado, 17 October 2003, 12:30:30 local time (UTC-7).
/// Its topocentric zenith angle, with refraction, is 50.11162 degrees and its
/// azimuth 194.34024 degrees. NOAA's simpler formulas must agree within a
/// few hundredths of a degree.
#[test]
fn agrees_with_nrel_spa_example() {
    let golden = Site {
        latitude_deg: 39.742476,
        longitude_deg: -105.1786,
    };
    let time = UtcTime {
        second: 30.0,
        ..UtcTime::new(2003, 10, 17, 19, 30)
    };
    let sun = solar_position(golden, time);
    let apparent = refracted_elevation(sun.elevation_deg);
    assert!(
        (apparent - (90.0 - 50.11162)).abs() < 0.03,
        "elevation {apparent}"
    );
    assert!(
        (sun.azimuth_deg - 194.34024).abs() < 0.03,
        "azimuth {}",
        sun.azimuth_deg
    );
}
```

Two more tests check what any reader can verify with a protractor: at the solstices,
the noon sun in Munich stands at $90° - 48.14° \pm 23.44°$, and the directions point
north, east and south where they should. All pass:

```sh
cargo test -p ch13-realistic-views --test sun
```

`ch13_sun_path` prints the sun's course over the hall's site, the center of Munich,
Chapter 11's example. It is pure arithmetic and needs neither an app nor a GPU:

```sh
cargo run -p ch13-realistic-views --example ch13_sun_path
```

```text
Munich, 48.14 N 11.58 E. Times are local: CET (UTC+1) in winter, CEST (UTC+2) in summer.

Day          Sunrise  Noon   Sunset  Noon height  Daylight
20 March     06:17    12:21  18:27    41.8 deg   12 h 10 min
21 June      05:14    13:15  21:18    65.3 deg   16 h 04 min
23 September 07:02    13:06  19:10    41.7 deg   12 h 08 min
21 December  08:02    12:12  16:23    18.4 deg    8 h 21 min

21 June, CEST   azimuth  elevation  direction to the sun (x, y, z)
  06:00           60.7       5.6    ( 0.87,  0.10, -0.49)
  09:00           92.5      34.5    ( 0.82,  0.57,  0.04)
  12:00          142.1      61.1    ( 0.30,  0.88,  0.38)
  15:00          229.2      57.8    (-0.40,  0.85,  0.35)
  18:00          272.9      29.6    (-0.87,  0.49, -0.04)
  21:00          304.5       1.5    (-0.82,  0.03, -0.57)
```

The last column is what the sun's light is turned to: in June, the sun rises in the
north-east (negative z, positive x), and at noon it shines into the south windows from
above.

### A day in the hall

`ch13_daylight` renders the hall at six times of 21 June without a window, with Volume
1, Chapter 24's machinery: each camera renders into an image, and `ReadbackOnce` copies
it back to the CPU. There are two cameras with the same view. One keeps the fixed
exposure of 9.0; the other meters the scene like a photographer's camera, with
`AutoExposure`:

```rust
fn spawn_cameras(
    mut commands: Commands,
    mut day: ResMut<Day>,
    mut images: ResMut<Assets<Image>>,
    mut curves: ResMut<Assets<AutoExposureCompensationCurve>>,
) {
    // Metering aims at an average gray; a hall full of white machines and
    // windows wants to stay brighter than that, but not by this much: one
    // and a half stops darker at every brightness.
    let darker = curves.add(
        AutoExposureCompensationCurve::from_curve(LinearSpline::new([
            vec2(-8.0, -1.5),
            vec2(8.0, -1.5),
        ]))
        .expect("a valid curve"),
    );
    let eye = Transform::from_xyz(-20.0, 4.0, -9.0)
        .looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y);
    for row in 0..2 {
        let mut target = Image::new_target_texture(
            WIDTH,
            HEIGHT,
            TextureFormat::Rgba8UnormSrgb,
            None,
        );
        target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        target.asset_usage = RenderAssetUsages::RENDER_WORLD;
        let target = images.add(target);
        day.targets.push(target.clone());

        let mut camera = commands.spawn((
            presentation_camera(Quality::Medium),
            RenderTarget::Image(target.into()),
            eye,
            Row(row),
        ));
        if row == 1 {
            // Metering like a photographer's camera: the exposure follows
            // the scene's average brightness, quickly here, since a frame
            // of this program takes milliseconds.
            camera.insert(AutoExposure {
                speed_brighten: 20.0,
                speed_darken: 20.0,
                compensation_curve: darker.clone(),
                ..default()
            });
        }
        let camera = camera.id();
        commands.spawn((
            TimeLabel,
            Row(row),
            Text::default(),
            TextFont::from_font_size(14.0),
            TextColor(Color::WHITE),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            Node {
                position_type: PositionType::Absolute,
                top: px(6),
                left: px(6),
                padding: px(4).all(),
                ..default()
            },
            UiTargetCamera(camera),
        ));
    }
}
```

Automatic exposure is a plugin of its own, `AutoExposurePlugin`, which `DefaultPlugins`
does not contain; without it, `AutoExposure` on a camera does nothing, silently. It
measures the brightness of each frame in a histogram and moves the exposure toward an
average gray at `speed_brighten` and `speed_darken` stops per second. Metering aims at
gray, and a hall full of white machines and bright windows wants to look brighter than
that, but not as bright as metering made it in a first run; the compensation curve
moves every result one and a half stops darker.

```sh
cargo run -p ch13-realistic-views --example ch13_daylight
```

```text
Mean brightness of each frame (0 to 255):
              06:00  09:00  12:00  15:00  18:00  21:00
fixed EV 9       91    134    148    155    133     74
auto exposure   158    162    161    157    162    156
Saved 2880x540 pixels to /var/folders/.../T/bevy-beyond-games-ch13/ch13_day.png
```

![A day in the hall on 21 June, from 06:00 to 21:00 local time. Top, a fixed exposure of EV 9: dark at dawn, sunlit stripes on the floor from 09:00 to 18:00, an orange evening light at 21:00. Bottom, automatic exposure with a compensation of -1.5 stops: every hour about as bright as every other.](../images/ch13-daylight.png)

The two rows answer different questions. The fixed exposure shows how much light there
is: at 06:00 and at 21:00 the hall is much darker than at noon, and that is what a
daylight study needs. Automatic exposure shows what there is to see, as the eye does
after a while in a room: every hour looks alike, and the table's second row says so in
numbers. For a walkthrough, use it; for comparing times or variants, never.

## Light indoors

### The sky has no roof

An environment map is light from every direction, sampled from an image of the
surroundings. It is the cheapest way to light a scene with a sky, and outdoors it is
close to right. Indoors it is wrong: the map knows nothing about the roof. At its
default intensity of 1.0, `AtmosphereEnvironmentMapLight` lit the hall as if it had none.
Every surface received the clear sky's light, including the underside of the roof, and
the luminaires' light was lost in it. The presentation camera uses 3 percent of
it, `INDOOR_SKY`, chosen by eye: enough that shaded surfaces are not black, as they are
not in a real hall, where light reflects from walls and floor.

The fudge factor has a catch in the API: the intensity is copied when the component is
inserted, into the `GeneratedEnvironmentMapLight` it creates. Changing the field of
`AtmosphereEnvironmentMapLight` afterwards changes nothing; insert the component again.

Bevy has the tools to do this properly, but not at the press of a button. A
**reflection probe** (`LightProbe` with an `EnvironmentMapLight`) holds the
surroundings as seen from a point inside the hall, and an **irradiance volume** holds
the indirect light at points of a grid; **lightmaps** store the light on the surfaces
themselves. All three are made ahead of time, by a renderer that computes the light
that bounces, such as Blender's, and Bevy loads the results. None of them follows a
change in the scene. The path tracer at the end of this chapter computes the same light
without preparation, but not in real time.

The atmosphere adds one more effect that does not belong indoors: **aerial
perspective**, the haze of the air between the camera and a distant object. Bevy
computes it from the sky's light, as if every meter of air in the hall were outdoors,
which puts a faint blue veil on the far end of the hall.

### Shadows

The sun casts shadows from a shadow map, with **cascades**: several maps, each covering
a range of distance from the camera, so that shadows near the camera are sharp and the
whole hall is covered. `CascadeShadowConfigBuilder` sets the ranges; the hall's sun puts
the first cascade's end at 12 meters and the last at 80.

Three effects refine them at `Quality::High`. **Contact shadows** (`ContactShadows` on the
camera, `contact_shadows_enabled` on the light) trace short rays in screen space, which
finds the thin dark lines where an object stands on the floor that a shadow map is too
coarse to show. **Soft shadows** (PCSS, from the `experimental_pbr_pcss` feature) widen a
shadow's edge with the distance between the shadow and the object that casts it, as a
real sun's do; its `soft_shadow_size` is a tuning value for a directional light, not a
physical size, and it needs temporal filtering (`ShadowFilteringMethod::Temporal`) and
TAA to hide its noise. **Screen-space ambient occlusion** (`ScreenSpaceAmbientOcclusion`)
darkens corners and crevices that little light reaches, from the depth buffer alone, from
`Quality::Medium` on.

## Materials of a plant

`PlantMaterials` holds the hall's materials, made once and shared by every mesh that uses
them:

```rust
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
```

Bevy's `StandardMaterial` is a physically based material: base color, how metallic and
how rough the surface is, and how much light it reflects at normal incidence
(`reflectance`, whose default of 0.5 stands for the 4 percent of most paints and
plastics). Machines need a few of its other
features:

- **Clearcoat** is a second, glossy layer over the base: lacquer over paint. Its own
  roughness (`clearcoat_perceptual_roughness`) gives the sharp highlight of a lacquered
  housing over the blurred one of the paint below.
- **Transmission** lets light pass through: `specular_transmission` for clear materials
  such as safety glass and polycarbonate guards, with `ior` (the refractive index) and
  `thickness` for how much the light bends, and `diffuse_transmission` for translucent
  ones.
- **Anisotropy** (`anisotropy_strength`) stretches highlights along one direction, as on
  brushed steel. It is not used in this chapter: in Bevy 0.20, on the author's Mac,
  anisotropic materials came out uniformly white under the sun and under point lights,
  including the material of Bevy's own anisotropy example. The satin steel below is
  isotropic.

`ch13_plant_materials` puts samples on a board in the hall, under the hall's light and a
work light, a small and strong point source whose sharp highlights show what the large
diffusers blur:

```rust
fn samples(
    plant: &PlantMaterials,
    materials: &mut Assets<StandardMaterial>,
) -> Vec<(&'static str, Handle<StandardMaterial>)> {
    // The plant's materials are shared assets; the variants are copies.
    let mut variant = |of: &Handle<StandardMaterial>,
                       change: fn(&mut StandardMaterial)| {
        let mut material = materials.get(of).expect("made by HallPlugin").clone();
        change(&mut material);
        materials.add(material)
    };
    // The machines' blue paint, as it is (with lacquer) and without.
    let paint = variant(&plant.accent, |m| m.clearcoat = 0.0);
    let polished = variant(&plant.stainless, |m| m.perceptual_roughness = 0.08);
    let polycarbonate = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        // Light passes through and is bent: 90% transmitted, a refractive
        // index of 1.58, and a thickness (the ball's diameter) for the bend.
        specular_transmission: 0.9,
        ior: 1.58,
        thickness: 0.44,
        perceptual_roughness: 0.05,
        ..default()
    });
    vec![
        ("paint", paint),
        ("paint + lacquer", plant.accent.clone()),
        ("satin steel", plant.stainless.clone()),
        ("polished steel", polished),
        ("rubber", plant.rubber.clone()),
        ("polycarbonate", polycarbonate),
    ]
}
```

```sh
cargo run -p ch13-realistic-views --example ch13_plant_materials
```

![Six materials under the hall's light and a work light: the machines' blue paint without and with a clear lacquer, stainless steel with a satin and a polished finish, black rubber, and a polycarbonate ball. Hazard stripes are painted on the floor by a decal.](../images/screens/ch13_plant_materials.png)

The steel balls look right: metals reflect their surroundings, and the environment map
gives them a sky and a horizon to reflect. The lacquered ball does not: it looks milky,
paler than the paint without lacquer. Run the board without the environment light and the
roles swap:

```sh
cargo run -p ch13-realistic-views --example ch13_plant_materials -- --no-sky-light
```

![The same board without the environment light. The lacquered paint is no longer milky and keeps the paint's color; the steel balls are black mirrors, reflecting nothing but the luminaires.](../images/screens/ch13_plant_materials_no_sky.png)

Both pictures are wrong in the same way. A glossy surface mirrors its surroundings, and
the rasterizer's only surroundings are the environment map: outdoors, a sky. Inside the
hall, the lacquer mirrors a bright sky where it should mirror walls and machines, and
without the map, the steel mirrors nothing at all. A reflection probe captured inside the
hall is the rasterizer's answer, made ahead of time; rays are the other.

### Glass and decals

The polycarbonate ball is clear only because the camera has `ScreenSpaceTransmission`,
which renders the scene behind transparent objects into a texture they can refract.

> [!NOTE]
> **Changed in 0.20:** `ScreenSpaceTransmission` is no longer added to every 3D camera.
> Without it, specular transmission does nothing and glass renders opaque; press T in
> `ch13_plant_materials` to see the difference.

The hazard stripes are a **decal**: an image projected onto whatever surface lies under
it, here the floor. Bevy has two kinds. **Clustered decals** (`ClusteredDecal`) project
onto every surface in a box and support normal and roughness maps, but they need binding
arrays of textures, and Bevy 0.20 disables them on macOS and iOS. **Forward decals**
(`ForwardDecal`) are quads with a material of their own that fade into the depth of
whatever lies behind them; they work everywhere, and need a `DepthPrepass` on the camera.
The stripes are a 128 by 16 pixel image made in memory:

```rust
// Hazard stripes in front of the board, painted by a decal: a textured
// quad that blends into whatever surface lies under it.
let stripes = images.add(hazard_stripes());
commands.spawn((
    ForwardDecal,
    MeshMaterial3d(decals.add(ForwardDecalMaterial {
        base: StandardMaterial {
            base_color_texture: Some(stripes),
            perceptual_roughness: 0.7,
            alpha_mode: AlphaMode::Blend,
            ..default()
        },
        extension: ForwardDecalMaterialExt {
            depth_fade_factor: 1.0,
        },
    })),
    // 4.8 m along the board, 0.3 m deep; the decal's quad lies in its
    // local XZ plane.
    Transform::from_xyz(-3.5, 0.0, BOARD_Z + 0.45)
        .with_scale(Vec3::new(4.8, 1.0, 0.3)),
));
```

The hall's own floor markings are not decals but thin painted boxes: the path tracer,
later, renders only meshes with materials it knows, and decals are not among them.

## Clean edges

A hall is full of thin things: conveyor legs, railings, cable trays, the edges of
skylights. Each pixel samples the scene at one point, and a line thinner than a pixel is
hit in one frame and missed in the next, so it flickers as the camera moves. Bevy has
four remedies, each a component on the camera:

| Technique | How | Cost and limits |
|---|---|---|
| `Msaa::Sample4` (the default) | several depth samples per pixel at the edges of triangles | cheap; nothing inside textures; incompatible with SSAO and TAA |
| `Fxaa`, `Smaa` | find edges in the finished image and blur along them | cheap; soft; no help with flicker |
| `TemporalAntiAliasing` | jitter the camera a little every frame and blend with earlier frames | smooth and stable; ghosting behind moving objects; needs `Msaa::Off` |
| `ContrastAdaptiveSharpening` | sharpen after TAA | a post pass |

The presentation camera uses MSAA at `Quality::Low` and TAA from `Quality::Medium` on,
because SSAO and soft shadows also need TAA to smooth their noise.

## What it costs

The `Quality` component bundles the presentation camera's effects in three levels, and
one system inserts and removes them when it changes:

```rust
/// How much a presentation camera spends on its picture.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Shadow maps and multisampling: runs anywhere.
    Low,
    /// Adds ambient occlusion, temporal anti-aliasing and bloom.
    #[default]
    Medium,
    /// Adds contact shadows and soft sun shadows (PCSS).
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

    pub fn next(self) -> Self {
        match self {
            Quality::Low => Quality::Medium,
            Quality::Medium => Quality::High,
            Quality::High => Quality::Low,
        }
    }
}

/// Inserts and removes a camera's effects when its `Quality` changes, and
/// sets the sun's soft shadows for the highest level.
pub fn apply_quality(
    mut commands: Commands,
    cameras: Query<(Entity, &Quality), Changed<Quality>>,
    mut sun: Query<&mut DirectionalLight, With<Sun>>,
) {
    for (camera, quality) in &cameras {
        let mut camera = commands.entity(camera);
        match quality {
            Quality::Low => {
                camera.insert(Msaa::Sample4).remove::<(
                    TemporalAntiAliasing,
                    ScreenSpaceAmbientOcclusion,
                    Bloom,
                )>();
            }
            Quality::Medium | Quality::High => {
                // Screen-space ambient occlusion and TAA both need the
                // camera without multisampling.
                camera.insert((
                    Msaa::Off,
                    TemporalAntiAliasing::default(),
                    ScreenSpaceAmbientOcclusion::default(),
                    Bloom::NATURAL,
                ));
            }
        }
        if *quality == Quality::High {
            camera.insert((ContactShadows::default(), ShadowFilteringMethod::Temporal));
        } else {
            camera
                .remove::<ContactShadows>()
                .insert(ShadowFilteringMethod::default());
        }
        for mut light in &mut sun {
            // PCSS widens a shadow's edge with the distance between the
            // shadow and the object that casts it. For a directional light
            // the size is not a physical one but a blur in the shadow map's
            // terms, tuned by eye (Bevy's `pcss` example uses 10).
            light.soft_shadow_size =
                (*quality == Quality::High).then_some(SUN_SOFTNESS);
            light.contact_shadows_enabled = *quality == Quality::High;
        }
    }
}
```

`ch13_view_costs` measures them. It renders into an image, without a window, adds one
feature after another, renders 120 frames to let pipelines compile and temporal effects
settle, and then times 600 frames. With no display to wait for, the GPU sets the pace:
the CPU can queue only so many frames ahead of it.

```rust
/// The steps, each adding to the one before; the last three take away.
const STEPS: [&str; 9] = [
    "presentation: sun shadows, 24 rect lights, sky, MSAA",
    "+ ambient occlusion (SSAO, MSAA off)",
    "+ temporal anti-aliasing",
    "+ bloom (= Quality::Medium)",
    "+ contact shadows",
    "+ soft sun shadows, PCSS (= Quality::High)",
    "High without the 24 rect lights",
    "High without the atmosphere",
    "engineering drawing (unlit, edges)",
];
```

```sh
cargo run -p ch13-realistic-views --example ch13_view_costs
```

```text
Mean frame time of 600 frames at 1280x720 on Apple M4 Pro

View                                                       ms    fps
presentation: sun shadows, 24 rect lights, sky, MSAA     9.91    101
+ ambient occlusion (SSAO, MSAA off)                    10.48     95
+ temporal anti-aliasing                                10.84     92
+ bloom (= Quality::Medium)                             17.27     58
+ contact shadows                                       16.52     61
+ soft sun shadows, PCSS (= Quality::High)              17.22     58
High without the 24 rect lights                         10.69     94
High without the atmosphere                             18.62     54
engineering drawing (unlit, edges)                       2.10    476
```

The drawing costs 2 ms; the plainest presentation costs five times as much, and the
richest more than eight. Two things dominate. The 24 rect lights cost about 6.5 ms: each
is evaluated, with its lookup tables, for every pixel it reaches, and since none casts a
shadow, each reaches a large part of the hall. Bloom costs about as much, 6 to 7 ms.
Ambient occlusion and TAA add half a millisecond each; contact shadows and PCSS cost
nothing measurable here, since the steps vary by about a millisecond between runs (the
contact-shadow step came out cheaper than the one before it). Removing the atmosphere
did not make the frame faster in any run: at this size, its cost is lost in that
variation.

Measuring is part of the result, so three cautions. The numbers depend on the GPU, the
image's size and the drivers: compare the steps with each other, not with another
machine's table. They also depend on how the frame is presented. An earlier version of
this program measured in a window, and there bloom cost under a millisecond; we did not
find the cause of the difference. Measure the way your application runs. And a window
is a poor stopwatch on macOS: one that is covered or sits on another desktop is paced at
the display's 60 Hz whatever its present mode, which is why the program renders
offscreen.

## Ray-traced stills

The rasterizer computes the light that travels from each light source straight to a
surface, and stops. In a light-colored hall that can be less than half of the light. Light from the
luminaires and the skylights reflects off the floor, the white walls and the roof, and
reaches surfaces again, and again. For an enclosed room whose surfaces reflect a fraction
$\rho$ of the light on average, the total light is about the direct light times

$$\frac{1}{1 - \rho}$$

so 2.5 times the direct light for $\rho = 0.6$, a light interior. The rasterizer's 3
percent of sky stands in for that light, crudely.

**Path tracing** computes it. For every pixel, it follows a ray into the scene, and at
each surface it hits it picks a new direction at random, weighted by the material, and
collects the light found along the way: one *path* per pixel and frame. A single path
is a poor estimate; the average of thousands converges to the right answer. Bevy's
`bevy_solari` crate (the `bevy_solari` feature) has such a path tracer, as the reference
for its real-time ray-traced lighting, and it is what a still image of the twin can be
made with.

### Deciding first

Solari needs ray-tracing hardware, and the decision whether to use it must be made before
the app exists. Its plugins cannot be removed once added, and on some machines they fail
while the renderer starts. `probe_ray_tracing` asks wgpu directly for the adapter Bevy
would choose, which is why this crate depends on `wgpu`, at the version Bevy uses:

```rust
/// Whether this machine can run Solari.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RayTracingSupport {
    Supported {
        adapter: String,
    },
    /// The GPU lacks features Solari needs (ray queries, binding arrays).
    MissingFeatures {
        adapter: String,
        missing: String,
    },
    /// The GPU reports the features but fails: Apple M1 and M2 chips have no
    /// ray-tracing hardware, and Solari's scene does not fit their limits
    /// (Bevy issue #26131, open in October 2026).
    KnownToFail {
        adapter: String,
    },
    NoAdapter,
}

impl RayTracingSupport {
    /// Classifies an adapter from its features and its name.
    pub fn classify(features: WgpuFeatures, adapter: &str) -> Self {
        let adapter = adapter.to_string();
        let missing = SolariPlugins::required_wgpu_features().difference(features);
        if !missing.is_empty() {
            return Self::MissingFeatures {
                adapter,
                missing: format!("{missing:?}"),
            };
        }
        let older_apple = ["Apple M1", "Apple M2"]
            .iter()
            .any(|chip| adapter.starts_with(chip));
        if older_apple {
            return Self::KnownToFail { adapter };
        }
        Self::Supported { adapter }
    }

    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported { .. })
    }
}

/// Asks wgpu for the adapter Bevy would choose, before any app exists.
pub fn probe_ray_tracing() -> RayTracingSupport {
    let instance = wgpu::Instance::new(
        wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
    );
    let request = instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..default()
    });
    match bevy::tasks::block_on(request) {
        Ok(adapter) => {
            RayTracingSupport::classify(adapter.features(), &adapter.get_info().name)
        }
        Err(_) => RayTracingSupport::NoAdapter,
    }
}
```

The required features are Solari's own list. The adapter's name catches the case the
features miss: Apple's M1 and M2 chips report ray tracing to wgpu, but Solari's scene
exceeds their limits and the renderer fails with validation errors (Bevy issue #26131,
open in October 2026; ray tracing on a Mac needs an M3 or newer). The test documents the
classification:

```rust
#[test]
fn classifies_adapters() {
    let all = SolariPlugins::required_wgpu_features();
    assert!(matches!(
        RayTracingSupport::classify(WgpuFeatures::empty(), "Intel(R) UHD Graphics 620"),
        RayTracingSupport::MissingFeatures { .. }
    ));
    assert!(matches!(
        RayTracingSupport::classify(all, "Apple M2 Max"),
        RayTracingSupport::KnownToFail { .. }
    ));
    assert!(RayTracingSupport::classify(all, "Apple M4 Pro").is_supported());
    assert!(RayTracingSupport::classify(all, "NVIDIA GeForce RTX 4070").is_supported());
}
```

### A scene for rays

The ray-traced scene is separate from the rasterized one. It contains exactly the
entities with `RaytracingMesh3d`, whatever their render layers, so the engineering
drawing, whose boxes would block light, must stay out of it. And it reads exactly four
vertex attributes, position, normal, UV and tangent, from triangle lists with 32-bit
indices. A CAD mesh often has no UVs and no tangents, and 16-bit indices;
`make_ready_for_rays` fills in what is missing:

```rust
/// Makes a mesh acceptable to Solari, which reads exactly four attributes
/// (position, normal, UV, tangent) from triangle lists with 32-bit indices.
/// Returns what it had to change.
pub fn make_ready_for_rays(mesh: &mut Mesh) -> Vec<&'static str> {
    let mut changed = Vec::new();
    let vertices = mesh.count_vertices();
    if !mesh.contains_attribute(Mesh::ATTRIBUTE_NORMAL) {
        mesh.compute_normals();
        changed.push("normals");
    }
    if !mesh.contains_attribute(Mesh::ATTRIBUTE_UV_0) {
        // A surface without a texture still needs UVs; zeros will do.
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0_f32, 0.0]; vertices]);
        changed.push("uvs");
    }
    if !mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT) {
        if mesh.generate_tangents().is_err() {
            // Degenerate UVs (all zeros) give no tangent frame: any unit
            // vector across the normal is as good as another without a
            // normal map.
            mesh.insert_attribute(
                Mesh::ATTRIBUTE_TANGENT,
                vec![[1.0_f32, 0.0, 0.0, 1.0]; vertices],
            );
        }
        changed.push("tangents");
    }
    for extra in [Mesh::ATTRIBUTE_UV_1, Mesh::ATTRIBUTE_COLOR] {
        if mesh.contains_attribute(extra) {
            mesh.remove_attribute(extra);
            changed.push("extra attributes");
        }
    }
    if let Some(Indices::U16(short)) = mesh.indices() {
        let long = short.iter().map(|&i| u32::from(i)).collect();
        mesh.insert_indices(Indices::U32(long));
        changed.push("u32 indices");
    }
    changed
}

/// Whether a mesh already meets Solari's requirements.
pub fn is_ready_for_rays(mesh: &Mesh) -> bool {
    let attributes: Vec<_> = mesh.attributes().map(|(a, _)| a.id).collect();
    let wanted = [
        Mesh::ATTRIBUTE_POSITION.id,
        Mesh::ATTRIBUTE_NORMAL.id,
        Mesh::ATTRIBUTE_UV_0.id,
        Mesh::ATTRIBUTE_TANGENT.id,
    ];
    let float3_positions = matches!(
        mesh.attribute(Mesh::ATTRIBUTE_POSITION),
        Some(VertexAttributeValues::Float32x3(_))
    );
    attributes.len() == wanted.len()
        && wanted.iter().all(|id| attributes.contains(id))
        && float3_positions
        && mesh.primitive_topology() == bevy::mesh::PrimitiveTopology::TriangleList
        && matches!(mesh.indices(), Some(Indices::U32(_)))
}
```

The hall's meshes are built ready, through `add_mesh`, which generates tangents, and a
test keeps them so:

```rust
/// Every mesh of the presentation layer is built the way Solari wants it,
/// so that photo mode has nothing to fix.
#[test]
fn presentation_meshes_are_ready_for_rays() {
    let mut app = hall();
    let world = app.world_mut();
    let presentation = RenderLayers::layer(PRESENTATION);
    let handles: Vec<_> = world
        .query::<(&Mesh3d, &RenderLayers)>()
        .iter(world)
        .filter(|(_, layers)| layers.intersects(&presentation))
        .map(|(mesh, _)| mesh.0.clone())
        .collect();
    assert!(handles.len() > 100, "{} meshes", handles.len());
    let meshes = world.resource::<Assets<Mesh>>();
    for handle in handles {
        assert!(is_ready_for_rays(meshes.get(&handle).unwrap()));
    }
}
```

Solari's materials are a subset of `StandardMaterial`: base color, metallic, roughness,
normal map, emissive and reflectance. Transmission, clearcoat and decals are not part of
it in 0.20, so the polycarbonate turns opaque and the lacquer loses its coat. Its light
sources are directional lights, emissive meshes and one environment map; point, spot and
rect lights are not, in 0.20. That is why the luminaires have glowing diffusers of the
right luminance: under the path tracer, they are the light.

### The plugin and the camera

```rust
/// Adds Solari's scene and its path tracer, and turns the presentation into a
/// scene for rays. Add it only when `probe_ray_tracing` says so.
pub struct PhotoModePlugin;

impl Plugin for PhotoModePlugin {
    fn build(&self, app: &mut App) {
        // Not the whole `SolariPlugins` group: its real-time lighting plugin
        // switches every material to deferred rendering, which a camera
        // without a deferred prepass cannot draw. The path tracer needs only
        // the scene (meshes, materials and lights uploaded for rays).
        app.add_plugins((RaytracingScenePlugin, PathtracingPlugin))
            .add_systems(PostStartup, rays_for_presentation)
            // After `apply_quality`, which would put the effects back.
            .add_systems(
                PostUpdate,
                enter_photo_mode.after(crate::looks::apply_quality),
            );
    }
}
```

Only two of Solari's plugins are added. The group `SolariPlugins` also contains the
real-time lighting, and that plugin switches every material in the app to deferred
rendering; a camera without a deferred prepass then makes the renderer panic.

```rust
/// A camera marked `PhotoCamera` becomes a path tracer's: no multisampling,
/// a main texture the tracer can write to, and none of the screen-space
/// effects, which the tracer replaces (TAA's jitter would even restart its
/// accumulation every frame). The sky's light is used at full strength,
/// since rays know where the roof is, and the exposure is one stop darker:
/// the light that bounces off walls, floor and roof, which the rasterizer
/// leaves out, about doubles the light in this white hall.
fn enter_photo_mode(
    mut commands: Commands,
    cameras: Query<Entity, Added<PhotoCamera>>,
) {
    for camera in &cameras {
        commands
            .entity(camera)
            .remove::<(
                Quality,
                TemporalAntiAliasing,
                ScreenSpaceAmbientOcclusion,
                ContactShadows,
                Bloom,
            )>()
            .insert((
                Pathtracer::default(),
                Exposure { ev100: 10.0 },
                Msaa::Off,
                CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
                // Inserted again, so that its intensity is read again.
                AtmosphereEnvironmentMapLight::default(),
            ));
    }
}
```

The sky's light goes back to full strength, since rays know where the roof is. Solari has
one environment light for the whole scene, taken from the first active camera that has
one, so a second camera with a different sky intensity in the same app would conflict;
that is why `ch13_photo_mode` renders its comparison in a second run, with `--raster`. The
exposure is one stop darker than the rasterized view's, because the bounced light about
doubles the light in this hall.

### Accumulating

A still needs no window. `ch13_photo_mode` renders into an image, as `ch13_daylight`
does, and saves it when enough samples have been added. That is also what makes it
reliable: a long render into a window that the user covers or moves to another desktop
can come out black on macOS, which stops presenting windows it does not show.

```rust
fn spawn_camera(
    mut commands: Commands,
    mut photo: ResMut<Photo>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut target =
        Image::new_target_texture(WIDTH, HEIGHT, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    photo.target = images.add(target);

    // At eye height beside the Saw, looking down the line.
    let eye = Transform::from_xyz(-19.0, 1.7, 4.5)
        .looking_at(Vec3::new(0.0, 1.6, -1.0), Vec3::Y);
    let mut camera = commands.spawn((
        presentation_camera(Quality::High),
        RenderTarget::Image(photo.target.clone().into()),
        eye,
    ));
    if photo.traced {
        camera.insert(PhotoCamera);
    }
}
```

The path tracer keeps a running average and restarts only when its camera moves (or
`Pathtracer::reset` is set). Samples taken while the scene is still being uploaded would
stay in that average for good, so the program resets it for the first 30 frames:

```rust
/// Frames before the scene counts as loaded: meshes are uploaded and their
/// acceleration structures built over the first frames.
const SETTLING_FRAMES: u32 = 30;

/// The path tracer keeps a running average and restarts only when its camera
/// moves. Samples taken while the scene was still loading would stay in that
/// average, so it is reset until the scene has settled; after that, every
/// frame adds one sample per pixel. When enough have been added, the image is
/// read back and saved.
fn accumulate(
    mut commands: Commands,
    mut photo: ResMut<Photo>,
    mut tracers: Query<&mut Pathtracer>,
) {
    if photo.saving {
        return;
    }
    photo.frames += 1;
    let done = if photo.traced {
        let Ok(mut tracer) = tracers.single_mut() else {
            return;
        };
        tracer.reset = photo.frames <= SETTLING_FRAMES;
        if photo.frames == SETTLING_FRAMES {
            photo.started = Some(Instant::now());
            println!(
                "Accumulating {} samples per pixel at {WIDTH}x{HEIGHT}...",
                photo.samples
            );
        }
        photo.frames == SETTLING_FRAMES + photo.samples
    } else {
        photo.frames == RASTER_FRAMES
    };
    if done {
        photo.saving = true;
        commands
            .spawn(ReadbackOnce::texture(photo.target.clone()))
            .observe(save);
    }
}
```

![The photo mode's steps. The decision comes before the app; with support, the scene and the path tracer's plugins are added, the presentation's meshes join the ray-traced scene, and the camera is converted. Every frame then adds one path per pixel to a running average, which restarts when the camera moves.](../images/ch13-photo-mode.svg)

```sh
cargo run -p ch13-realistic-views --example ch13_photo_mode
```

```text
Ray tracing: Supported { adapter: "Apple M4 Pro" }
Accumulating 6000 samples per pixel at 1280x720...
6000 samples in 110 s (18.3 ms per sample)
Saved /var/folders/.../T/bevy-beyond-games-ch13/ch13_photo.png
```

```sh
cargo run -p ch13-realistic-views --example ch13_photo_mode -- --raster
```

![The rasterized view at quality High, beside the Saw at eye height: direct light only, the sky's 3 percent standing in for everything else.](../images/ch13-photo-raster.png)

![The same view path traced with 6,000 samples per pixel, at one stop less exposure: light bounces off the floor, the walls and the roof, and the shaded sides of the machines are lit by it. The machines' blue bases show their paint, without the lacquer Solari does not read. The remaining grain is the cost of daylight that enters through small openings.](../images/ch13-photo.png)

The difference is mostly the light that bounces: the walls, the roof and the shaded sides
of the machines are lit by the sunlit floor and by each other, at one stop less exposure
than the rasterized view. The blue bands at the machines' feet differ for another
reason. In the rasterized view they look pale because their lacquer mirrors the bright
environment map, the problem of the material board; Solari reads no clearcoat, so it
renders the paint alone. The remaining grain has a cause worth knowing. Inside the hall, the sky is reached only
through the skylights and the windows: few random paths find it, and each that does
carries a lot of light. Interiors lit by daylight are the hardest case for a path tracer.

Real-time ray tracing with Solari is a different matter. Its real-time mode runs on this
Mac at about 7 ms per frame for Bevy's own Solari example, but without a denoiser the
picture is too noisy to show. Bevy's only denoiser for it is NVIDIA's DLSS ray
reconstruction, which needs an RTX card on Windows or Linux. A still is what Solari
gives a Mac today, and for documents and reviews it is what is needed.

## The scanned hall

The light and the materials make the twin's own machines look real. Everything else in
the hall, the columns, the cable trays, the pallets, the shift leader's office, is not in
the twin at all, and modeling it never pays. Capturing it does: walk through the hall
with a camera and let software reconstruct what it saw. **Gaussian splatting**
represents the result as millions of small, semi-transparent, colored ellipsoids fitted
to the photographs, which render the captured place from new viewpoints with fine detail
and shiny surfaces. `bevy_gaussian_splatting` loads and draws such clouds next to your
meshes. A splat cloud is a picture, not a model: it has no surfaces to collide with, no
edges to measure, and no idea which blob is a column.

### Three ways to capture a hall

A captured hall comes in one of three forms, and each answers a different question:

| Capture | What it is | Good for | Not for |
|---|---|---|---|
| Laser scan | a point cloud from a scanner on a tripod, accurate to millimeters | measuring, as-built checks against the CAD layout | a picture: points have color but no surface between them |
| Photogrammetry mesh | triangles and textures reconstructed from photographs | collisions, physics, Bevy's usual pipeline | thin, shiny and transparent things, which come out as lumps |
| Gaussian splats | millions of colored, semi-transparent ellipsoids fitted to photographs | a backdrop that looks like the place, reflections and fine detail included | measuring, collisions, anything that needs a surface |

For a view, the third is the one that looks right, and the one this section is about.
The other two belong to the tools that check and simulate: Chapter 7's geometry, and
Volume 2's colliders.

### From photographs to splats

The capture happens outside Bevy. Someone walks the hall with a camera or films it,
with overlapping views of everything, steady light and no people or forklifts moving
through the picture. *Structure from motion* (COLMAP is the classic tool) finds where
each photograph was taken and a sparse cloud of points. *Training* then fits the
Gaussians: starting from those points, it moves, grows, splits and recolors them until
renderings from the cameras' positions match the photographs. The crate's README lists
the trainers whose output it reads, among them the original implementation, gsplat and
Brush, which is written in Rust on wgpu. Last comes cleanup: cropping to the hall and
deleting the *floaters*, faint blobs that training leaves in the air where few
photographs agree.

What arrives is a file. Training tools write PLY; the crate also reads its own
`.gcloud` format and PlayCanvas's SOG, plain and streamed, and glTF scenes with the
`KHR_gaussian_splatting` extension. A scan records everything the camera saw, the
whiteboard with the shift plan included, so clear it with the plant before it leaves
the site.

The book ships no scan of a real plant, for that reason and because it would need a
license to share one.
Its programs make a **stand-in** instead, in `capture.rs`: flat Gaussians laid on every
surface of the chapter's hall, colored as a camera would have recorded them, with the
five machines, the things a twin never models (pallets, a rack, an office, cable
trays), six survey targets and one floater for every hundred Gaussians, all moved into
a frame of its own as structure from motion would have delivered it. From there on,
the programs treat it as they would treat a file. What it cannot show is what makes
splats worth having: detail and reflections that no description of the hall contains.

### Loading and drawing

The crate's default features include a viewer, loading over HTTP and more formats; this
chapter turns on only what it uses:

```toml
# Gaussian splatting, for the scanned hall. The default features add a
# viewer, loading over HTTP and PlayCanvas's SOG format; this crate takes
# PLY files (what training tools write), the crate's own `.gcloud` format
# (one of its two codecs must be on, even if no such file is read), the
# layout in GPU memory (`planar`, `buffer_storage`), third-degree spherical
# harmonics, and the three sorts: radix on the GPU, rayon and std on the CPU.
bevy_gaussian_splatting = { version = "9.0.0", default-features = false, features = [
    "io_flexbuffers",
    "io_ply",
    "planar",
    "buffer_storage",
    "sh3",
    "sort_radix",
    "sort_rayon",
    "sort_std",
    "file_asset",
] }
```

The 9.0.0 release is the first for Bevy 0.20 (25 October 2026), and its default build
compiles on stable Rust. One feature is not optional in practice: without a codec for
its own format, `io_flexbuffers` or `io_bincode2`, the crate stops compiling with "no
gcloud io enabled", even if no `.gcloud` file is ever read.

`GaussianSplattingPlugin` adds the loaders and the pipelines. A cloud is an asset,
`PlanarGaussian3d`, and an entity draws it with a `PlanarGaussian3dHandle` and a
`CloudSettings`:

```rust
commands.spawn((
    PlanarGaussian3dHandle(asset_server.load("scans/hall.ply")),
    CloudSettings::default(),
    Transform::default(),
));
```

A cloud made in code is added like any asset, from a `Vec<Gaussian3d>`, as the stand-in
is. Each `Gaussian3d` holds a position, a rotation (as a quaternion, $w$ first), a size
along each of its three axes, an opacity and its color as spherical harmonics: the first
coefficient of each channel is the base color, $c = 0.5 + 0.2821\,d$, and the other 15
make the color change with the direction of view, which is how a splat shows a
reflection. With third-degree harmonics in 32-bit floats, one Gaussian takes 240 bytes,
and a test keeps that number honest.

The camera needs a component of its own, `GaussianCamera`. Without it, nothing is drawn
and nothing says why; the README's example leaves it out.

```rust
fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Hdr,
        // Calibrated against the scan. Exposure scales the light on the
        // meshes and leaves the scan's recorded colors alone: at the
        // presentation's EV 9, the twin's housings render at 0.50, their copy
        // in the scan at 0.70; at EV 7.5 both come out at about 0.70.
        Exposure { ev100: 7.5 },
        Tonemapping::AgX,
        // Only cameras with this component draw clouds; without it, the
        // cloud is not drawn and nothing says so.
        GaussianCamera::default(),
        FreeCamera::default(),
        Transform::from_xyz(-20.0, 4.0, -9.0)
            .looking_at(Vec3::new(2.0, 1.0, 3.0), Vec3::Y),
    ));
}
```

Splats are drawn in Bevy's transparent pass, after the opaque meshes. Each one is tested
against the depth buffer, so a machine in front of a wall hides the wall's splats; none
writes depth, so a mesh behind a splatted wall is covered by blending, not by a depth
test. That blending is why the Gaussians must be sorted back to front for every view,
and sorting costs about as much as drawing, as the last part of this section measures.

### Registering the scan

Structure from motion recovers the cameras and the scene only up to a rotation, a
translation and one scale factor: the frame is wherever the first photograph put it,
and the unit is whatever the software chose. The stand-in's frame is a typical one: one
unit is 3.65 m of the hall, and its up axis is its $-y$, as when the first camera, whose
$y$ points down, sets the frame:

```rust
/// The frame the stand-in comes in, as structure from motion might have
/// chosen it: one unit is 3.65 m of the hall, the scan's up axis is its -y
/// (COLMAP's convention), tilted by 0.8 degrees, turned 37.2 degrees about the
/// vertical, and its origin is where the first photograph was taken. A real
/// scan's frame is unknown: registration finds it. The programs use this one
/// to make the stand-in, and to check what registration found.
pub fn capture_frame() -> Similarity {
    Similarity {
        scale: 3.65,
        rotation: DQuat::from_rotation_y(37.2_f64.to_radians())
            * DQuat::from_rotation_x(180.8_f64.to_radians()),
        translation: DVec3::new(6.3, 1.45, -4.1),
    }
}
```

Seven numbers place the scan in the hall, and a **similarity transform** holds them: a
rotation, a translation and one scale, which keeps angles and shapes and multiplies
every length by the same factor.

```rust
/// A similarity transform: `hall = scale * rotation * scan + translation`. It
/// keeps angles and shapes, and multiplies every length by `scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Similarity {
    /// Hall meters per scan unit.
    pub scale: f64,
    pub rotation: DQuat,
    pub translation: DVec3,
}

impl Similarity {
    pub const IDENTITY: Similarity = Similarity {
        scale: 1.0,
        rotation: DQuat::IDENTITY,
        translation: DVec3::ZERO,
    };

    pub fn apply(&self, scan: DVec3) -> DVec3 {
        self.scale * (self.rotation * scan) + self.translation
    }

    /// The transform from the hall back to the scan.
    pub fn inverse(&self) -> Similarity {
        let rotation = self.rotation.inverse();
        Similarity {
            scale: 1.0 / self.scale,
            rotation,
            translation: -(rotation * self.translation) / self.scale,
        }
    }

    /// The transform of the entity that holds the scan: Bevy applies scale,
    /// then rotation, then translation, the same order.
    pub fn transform(&self) -> Transform {
        Transform {
            translation: self.translation.as_vec3(),
            rotation: self.rotation.as_quat(),
            scale: Vec3::splat(self.scale as f32),
        }
    }
}
```

They are found from **reference points**: marks that can be picked in the scan and whose
positions in the hall are known. Survey targets are the best ones, printed checkerboards
whose centers a surveyor measures in the plant's coordinates; corners of columns and
floor markings will do. The stand-in has six, four on the floor around the line and two
on columns at eye level:

```rust
/// A survey target: a checkerboard of 40 cm whose center is surveyed in the
/// hall's coordinates, on the floor or on a column's face.
pub struct Target {
    pub name: &'static str,
    pub hall: Vec3,
    pub normal: Vec3,
}

/// Four targets on the floor around the line, two on columns at eye level.
#[rustfmt::skip]
pub const TARGETS: [Target; 6] = [
    Target { name: "T1 floor west",   hall: Vec3::new(-18.0, 0.0, -6.0), normal: Vec3::Y },
    Target { name: "T2 floor east",   hall: Vec3::new(18.0, 0.0, -6.0),  normal: Vec3::Y },
    Target { name: "T3 floor south",  hall: Vec3::new(18.0, 0.0, 6.5),   normal: Vec3::Y },
    Target { name: "T4 floor south",  hall: Vec3::new(-18.0, 0.0, 6.5),  normal: Vec3::Y },
    Target { name: "T5 column north", hall: Vec3::new(-10.85, 1.6, -11.5), normal: Vec3::Z },
    Target { name: "T6 column south", hall: Vec3::new(10.85, 1.6, 11.5), normal: Vec3::NEG_Z },
];
```

```rust
/// A mark found in both: where it is in the scan, in the scan's units, and
/// where it is in the hall, in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferencePoint {
    pub name: &'static str,
    pub scan: DVec3,
    pub hall: DVec3,
}
```

With three points, not on one line, the transform is fixed; with more, it is a least
squares fit, and what is left over at each point says how far to trust it. The fit has a
closed form. Moved to their centroids, the two sets differ by a rotation and a scale
only. The rotation is Horn's (1987): the eigenvector of the largest eigenvalue of a 4 × 4
matrix built from the two sets' cross-covariance, read as a quaternion, which is always
a rotation and never a mirror image. The scale is Umeyama's (1991), the one that best
maps the rotated scan onto the hall, and the translation joins the two centroids:

```rust
/// Fits the similarity transform that maps the points' scan positions onto
/// their hall positions, by least squares in the hall.
pub fn register(points: &[ReferencePoint]) -> Result<Registration, RegistrationError> {
    if points.len() < 3 {
        return Err(RegistrationError::TooFewPoints(points.len()));
    }
    let n = points.len() as f64;
    let scan_center = points.iter().map(|p| p.scan).sum::<DVec3>() / n;
    let hall_center = points.iter().map(|p| p.hall).sum::<DVec3>() / n;
    // Each set relative to its own centroid: what is left is rotation and
    // scale only.
    let a: Vec<DVec3> = points.iter().map(|p| p.scan - scan_center).collect();
    let b: Vec<DVec3> = points.iter().map(|p| p.hall - hall_center).collect();
    if is_collinear(&a) {
        return Err(RegistrationError::Collinear);
    }

    let rotation = horn_rotation(&a, &b);
    // The scale that best maps the rotated scan onto the hall.
    let along: f64 = a.iter().zip(&b).map(|(a, b)| b.dot(rotation * *a)).sum();
    let spread: f64 = a.iter().map(|a| a.length_squared()).sum();
    let scale = along / spread;
    let translation = hall_center - scale * (rotation * scan_center);

    let similarity = Similarity {
        scale,
        rotation,
        translation,
    };
    let residuals = points
        .iter()
        .map(|p| p.hall.distance(similarity.apply(p.scan)))
        .collect();
    Ok(Registration {
        similarity,
        residuals,
    })
}
```

`ch13_register` picks the six targets in the stand-in with an error of 1.5 cm in each
axis, as a careful pick in a viewer gets, and fits the transform:

```sh
cargo run -p ch13-realistic-views --example ch13_register
```

```text
Six survey targets, picked in the scan and surveyed in the hall:

target              scan x        y        z    hall x       y       z
T1 floor west      -4.9837   0.4608   4.4304    -18.00    0.00   -6.00
T2 floor east       2.8610   0.3829  -1.5342     18.00    0.00   -6.00
T3 floor south      0.7990   0.3400  -4.2563     18.00    0.00    6.50
T4 floor south     -7.0554   0.4183   1.7104    -18.00    0.00    6.50
T5 column north    -2.5144   0.0289   4.4559    -10.85    1.60  -11.50
T6 column south    -1.5883  -0.0980  -4.1549     10.85    1.60   11.50

Registered: hall = scale * rotation * scan + translation
  scale        3.6517 m per scan unit
  rotation     179.17° about (-0.948, 0.002, 0.319)
  the scan's -y points to (0.008, 1.000, 0.013) in the hall: its up axis
  translation  (6.30, 1.47, -4.10) m: where the scan's origin is

target             residual  left out
T1 floor west       0.009 m   0.014 m
T2 floor east       0.023 m   0.035 m
T3 floor south      0.014 m   0.021 m
T4 floor south      0.012 m   0.019 m
T5 column north     0.011 m   0.017 m
T6 column south     0.013 m   0.019 m
RMS                 0.014 m

Against the frame the stand-in was made in: scale off by 0.047 %, rotation by 0.096°,
the hall's far corner (22, 8, 12) off by 1.4 cm
```

The residuals are of the size of the picking error, which is what a good fit looks like.
The last line is possible only with a stand-in, whose frame is known: the transform is
good to 1.4 cm even at a corner of the hall far from every target. With a real scan,
the residuals are all there is, and two things limit what they can tell.

The first is a bad point. Picked 30 cm off, a target does not show a residual of 30 cm:
the fit leans toward it and spreads the error over the others. **Leaving one out**
helps: fit the other points, and see how far the transform misses the one left out.

```rust
/// For each point, the fit of all the others, and how far it misses this
/// one. A residual of the full fit hides a bad point: the fit leans toward it
/// and spreads its error over the rest. Left out, the bad point stands out.
pub fn leave_one_out(points: &[ReferencePoint]) -> Result<Vec<f64>, RegistrationError> {
    (0..points.len())
        .map(|i| {
            let others: Vec<ReferencePoint> = points
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, p)| *p)
                .collect();
            let fit = register(&others)?;
            Ok(points[i]
                .hall
                .distance(fit.similarity.apply(points[i].scan)))
        })
        .collect()
}
```

```text
With T5 column north picked 30 cm off:

target             residual  left out
T1 floor west       0.095 m   0.147 m
T2 floor east       0.059 m   0.094 m
T3 floor south      0.022 m   0.034 m
T4 floor south      0.077 m   0.120 m
T5 column north     0.206 m   0.294 m
T6 column south     0.009 m   0.017 m
RMS                 0.101 m
```

The bad target misses by twice as much as any other: a reason to pick it again, not a
proof. With six points, the five that remain when another one is left out still contain
the bad one, so the others miss by more than they should too. More targets, spread
around the area the view shows, make a bad one stand out further.

The second is a mirror image. A scan can lose its handedness in a conversion between
tools that disagree on whether $y$ points up or down, one axis flipped. Points on one
plane cannot tell: a mirrored set of floor targets is the same set turned over, and a
rotation fits it exactly, with the hall upside down. A test shows it, and the program
prints the numbers:

```rust
/// A scan whose handedness was lost in a conversion (one axis flipped). On
/// four targets on the floor it fits as well as a correct one, with the hall
/// upside down; a target off the floor gives it away.
#[test]
fn floor_targets_cannot_tell_a_mirrored_scan() {
    let mirrored: Vec<ReferencePoint> = exact_targets()
        .into_iter()
        .map(|p| ReferencePoint {
            scan: p.scan * DVec3::new(-1.0, 1.0, 1.0),
            ..p
        })
        .collect();
    let floor = register(&mirrored[..4]).unwrap();
    assert!(floor.rms() < 1e-6, "floor only: rms {}", floor.rms());
    // The scan's up, its -y, now points down in the hall.
    let up = floor.similarity.rotation * DVec3::NEG_Y;
    assert!(up.y < -0.99, "up maps to {up}");
    let all = register(&mirrored).unwrap();
    assert!(
        all.rms() > 0.5,
        "with the column targets: rms {}",
        all.rms()
    );
}
```

```text
A mirrored scan: on the four floor targets, RMS 0.014 m, and the scan's up
points to (0.01, -1.00, 0.01) in the hall; on all six, RMS 1.50 m.
```

So put targets off the floor as well, at different heights, and check where the
scan's up axis lands. The result goes into the view configuration, which the program
prints in the form the twin's view will read:

```text
[scan]
scale = 3.651725
rotation = [-0.947671, 0.001735, 0.319161, 0.007260]
translation = [6.2962, 1.4705, -4.1016]
```

### Splats and meshes together

`ch13_scanned_hall` puts the stand-in behind the twin's line: the conveyor, the five
stations with their stack lamps and the luminaires' light are the twin's own meshes and
lights, as in the rest of the chapter, and the building is the scan.

```rust
// Register it from the targets picked in it.
let targets = picked_targets(&frame, 0.015, 7);
let fit = register(&targets).expect("six targets, not on one line");
let to_hall = fit.similarity;
// Clean it: what lies outside the building, and faint floaters.
crop(&mut capture, &to_hall, |p| inside_hall(p, 0.3));
capture.retain(|g| g.scale_opacity.opacity >= 0.25);
// Crop it where the twin draws the machines and the conveyor itself.
let mut cropped = capture.clone();
crop(&mut cropped, &to_hall, |p| {
    !inside_station(p, 0.15) && !inside_conveyor(p, 0.1)
});
let counts = [captured, capture.len(), cropped.len()];
let (cropped, cleaned) = (clouds.add(cropped), clouds.add(capture));
let crop_on = !std::env::args().any(|a| a == "--no-crop");
commands.spawn((
    ScanCloud,
    PlanarGaussian3dHandle(if crop_on { &cropped } else { &cleaned }.clone()),
    CloudSettings::default(),
    // The registration is the cloud's transform: the Gaussians stay in
    // the scan's frame, as in its file.
    to_hall.transform(),
));
```

The registration becomes the cloud's `Transform`: Bevy applies scale, rotation and
translation in that order, as `Similarity::apply` does, and the crate transforms each
Gaussian's shape with it, not only its center. The Gaussians stay in the scan's frame, as
in its file. Cleaning and cropping are the same operation, a question asked in the
hall's coordinates about points in the scan's:

```rust
/// Keeps the Gaussians whose centers, mapped into the hall, `keep` accepts,
/// and returns how many it removed. Cleaning and cropping are both this: a
/// question asked in the hall's coordinates about points in the scan's.
pub fn crop(
    gaussians: &mut Vec<Gaussian3d>,
    to_hall: &Similarity,
    keep: impl Fn(Vec3) -> bool,
) -> usize {
    let before = gaussians.len();
    gaussians.retain(|g| {
        let scan = Vec3::from_array(g.position_visibility.position).as_dvec3();
        keep(to_hall.apply(scan).as_vec3())
    });
    before - gaussians.len()
}
```

Cleaning keeps what lies inside the walls, with a margin of 30 cm, and drops the faint
Gaussians; real cleanup tools offer the same two cuts, by region and by opacity. Cropping
removes the scan's own copy of the line, inside boxes 15 cm larger than the stations and
10 cm larger than the conveyor. Of the stand-in's 930,666 Gaussians, 921,452 remain after
cleaning and 841,397 after cropping.

```sh
cargo run -p ch13-realistic-views --example ch13_scanned_hall
```

![The twin's line in the stand-in scan. The conveyor, the five stations with their stack lamps and the luminaires' light are the twin's meshes and lights; the floor, the walls with the band of windows, the columns and beams, the roof, the pallets along the north wall and a survey target on a column are Gaussians, registered on six targets with an RMS of 1.4 cm.](../images/screens/ch13_scanned_hall.png)

![The scan alone, not cropped, as `-- --no-crop --no-meshes` starts it: its own copy of the line, which the twin's machines replace. The copy shows the machines as they were when the photographs were taken, whatever the twin reports now.](../images/screens/ch13_scanned_hall_scan_only.png)

Cropping matters for more than tidiness. The scan's copy of a machine shows it as it
was on the day of the capture: its covers, its position, its stack lamp off. The twin's
mesh shows what the twin reports now, so where the twin draws, the scan must not.

The two do not share their light. A scan's light is **baked**: its colors are what the
camera recorded, the luminaires and the daylight of that day included, and Bevy's
lights do nothing to them. Exposure does not touch them either, since the crate does
not read it; only the tone curve does, which here turns the housing's recorded 0.78 into
0.70 on screen. The meshes, on the other hand, are lit by Bevy's lights and scaled by
the exposure. At the presentation's EV 9, the twin's housings came out at 0.50, darker
than their copy in the scan; at EV 7.5 both come out at about 0.70, so the program
uses that. Such a
match holds for one exposure and one kind of surface, and the meshes' shadows still
fall on nothing: a scan receives no shadows and casts none. Since splats write no
depth, effects that read the depth buffer, such as ambient occlusion and depth of field,
see only the meshes.

### What a scan costs

`ch13_splat_costs` draws the stand-in at five sizes, into an image, with the camera
walking along the line, which the sorts on the CPU need in order to run at all:

```sh
cargo run -p ch13-realistic-views --example ch13_splat_costs
```

```text
Frame time over 300 frames at 1280x720 on Apple M4 Pro, the camera walking

 Gaussians     cloud        radix sort, GPU        rayon sort, CPU    unsorted
                            mean      worst        mean      worst        mean
      none      0 MB     2.08 ms    2.92 ms
    262553     63 MB     8.71 ms   12.52 ms     6.06 ms   10.91 ms     5.89 ms
    504689    121 MB    13.10 ms   18.40 ms     8.09 ms   17.55 ms     7.90 ms
    998351    239 MB    21.79 ms   30.65 ms    11.81 ms   28.47 ms    12.22 ms
   1974712    473 MB    37.98 ms   59.60 ms    19.00 ms   53.66 ms    20.08 ms
   3922083    941 MB    71.21 ms  121.43 ms    33.44 ms  100.38 ms    35.94 ms

240 bytes per Gaussian (third-degree spherical harmonics, 32-bit floats)
```

The unsorted column is wrong to look at, since the Gaussians blend in the order of the
file, but it shows what drawing alone costs: about 9 ms per million Gaussians at this
size, on top of the line's 2 ms. The GPU's radix sort, the default, sorts every frame
and doubles that. The sorts on the CPU are cheaper on average because they rarely run:
only after the camera has moved, and at most once per `SortConfig::period_ms`, which
starts at one second and grows to four times the last sort's duration, never shrinking.
In between, the picture is drawn in an order up to a second old, and the frame that
sorts stalls the app (the worst column). For a view that moves, the GPU sort is the one
that draws correctly; for a fixed camera, a CPU sort costs almost nothing.

Memory is simpler: 240 bytes per Gaussian on the GPU, almost a gigabyte for four million,
and the same again on the CPU while the asset is kept. A hall-sized capture of one to
three million Gaussians fits a desktop GPU; it does not fit an operator panel. The
levers are the training's own budget (many trainers take a maximum count), cropping to
what the view shows, and fewer harmonics: the `sh0` feature keeps the base color only,
for less memory and no view-dependent shine.

## The twin, version 2

The realistic view is in `twin2-viz-extras`, the plugins beside Volume 2's `twin2-viz`,
since Volume 2's crates stay as released (decision 30 of the plan).

- **Two looks.** Each station's model is drawn twice: on the engineering layer in the
  station's status color, on the presentation layer in its own materials, with a stack
  lamp in the status color on top. Volume 2's floor, belts and parts are on layer 0, which
  both looks show. A look is a set of components on the twin's one scene camera, which
  the workbench's View menu switches, and each look has its light: Volume 2's for the
  drawing, the sun for the presentation.
- **The presentation** has this chapter's sun, placed by the `[lighting]` section of
  Chapter 7's view configuration (the site, where north is, a time in UTC or `now`), the
  sky's light, AgX and `Exposure::SUNLIGHT`: the twin's line stands in daylight, with no
  hall around it, on a concrete floor of the presentation layer. Two of the Bevy 0.20 bugs
  in the pitfalls shape it. The twin's camera renders into the workbench's tab, a
  viewport, where TAA draws wrong, so the medium and high qualities smooth edges with SMAA
  and soften shadows with Gaussian rather than temporal filtering. And the camera is
  inactive while no tab shows it, so the atmosphere's light is on it only while it is
  active:

  ```rust
  /// The atmosphere's light on the camera only while the camera is active and
  /// shows the presentation: in Bevy 0.20, an inactive camera with it panics.
  fn guard_environment_light(
      look: Res<Look>,
      camera: Single<
          (Entity, &Camera, Has<AtmosphereEnvironmentMapLight>),
          With<TwinSceneCamera>,
      >,
      mut commands: Commands,
  ) {
      let (entity, camera, has) = *camera;
      let wanted = *look == Look::Presentation && camera.is_active;
      if wanted && !has {
          commands
              .entity(entity)
              .insert(AtmosphereEnvironmentMapLight::default());
      } else if !wanted && has {
          commands
              .entity(entity)
              .remove::<AtmosphereEnvironmentMapLight>();
      }
  }
  ```
- **A still on request.** The console of `twin2-studio` has `still`, which saves the
  window as it is drawn. The path-traced still of this chapter's photo mode is not built:
  it needs a camera and plugins of its own, added before the app is built when
  `probe_ray_tracing` allows it, and the models made ready for rays.
- **The scanned hall**, optional, is not built either.

The headless twin is unaffected: it has no cameras, and nothing in the model depends on
how the view looks.

## When not to use realistic views

**When color is data.** A view where color encodes a value, a status or a temperature,
stays unlit with a linear tone curve, as the engineering camera does. Realistic light
changes colors by design.

**For lighting calculations.** Bevy uses physical units, but neither the rasterizer nor
the path tracer is a validated photometric simulation, and the luminaires here have no
measured light distribution. Lighting design that must meet a standard stays with tools
made for it, such as DIALux or Relux; the view shows a design, it does not certify one.

**On weak hardware and the web.** The presentation view costs five to eight times the
drawing on a laptop-class GPU; an operator panel on a small board, or a browser, may not
afford it.
Solari does not run on the web at all. Keep the engineering view as the default and the
presentation as an option.

**A scan for measuring, colliding or a hall that changes.** Splats have no surfaces: an
as-built check against the CAD layout needs a laser scanner's point cloud, and physics
needs meshes and colliders. A hall whose racks and machines move every week makes a
scan out of date faster than anyone captures a new one.

**Headless.** A server, a test or a batch run has no camera and needs none of this.

## Common pitfalls

- **The environment light's intensity is read once.** `AtmosphereEnvironmentMapLight`
  copies it into the `GeneratedEnvironmentMapLight` it creates when inserted. Insert the
  component again to change it.
- **Automatic exposure needs its plugin.** `AutoExposurePlugin` is not in
  `DefaultPlugins`; without it, `AutoExposure` does nothing and says nothing.
- **An inactive camera with the atmosphere's environment light panics** in Bevy 0.20:
  the atmosphere's uniforms exist only for active cameras. Despawn the camera, or remove
  the component, instead of setting `is_active` to `false`.
- **TAA and viewports do not mix** in Bevy 0.20: a viewport's picture comes out shifted
  or cropped. Render into images and compose them, as `ch13_two_views` does.
- **`SolariPlugins` makes every material deferred.** A camera without a deferred prepass
  then makes the renderer panic. For the path tracer alone, add `RaytracingScenePlugin`
  and `PathtracingPlugin`.
- **The path tracer restarts only when its camera moves.** After any other change, the
  sun, a material, a light, set `Pathtracer::reset`, or the old samples stay in the
  average.
- **Solari's scene is opt-in and ignores render layers.** An entity without
  `RaytracingMesh3d` is invisible to rays; one with it blocks light whatever layer it is
  on.
- **Rect lights need the `area_light_luts` feature and cast no shadows.** The feature
  brings their lookup tables; the missing shadows let their light reach under every
  machine.
- **Clustered decals are off on macOS** in Bevy 0.20; forward decals work everywhere and
  need a `DepthPrepass`.
- **Anisotropic materials render white** under the sun and point lights in Bevy 0.20 on
  the author's Mac. Check them on your platform before using brushed metals.
- **A camera without `GaussianCamera` draws no splats**, and says nothing. The crate's
  README example omits the component.
- **`bevy_gaussian_splatting` without default features needs a `.gcloud` codec**,
  `io_flexbuffers` or `io_bincode2`, or it fails to compile with "no gcloud io enabled".
- **A scan's colors ignore exposure and lights.** They are what the camera recorded;
  match the meshes to them with the exposure, for one kind of surface at a time.
- **Targets on one plane cannot tell a mirrored scan.** Put some at other heights, and
  check where the scan's up axis lands.
- **The sorts on the CPU lag.** They run at most once a second, and only after the
  camera moved; between sorts, a moving view blends in an old order.
- **A covered window renders nothing on macOS.** A screenshot of a window that another
  window covers, or that sits on another desktop, can be black, and its frame rate is
  the display's. Render long stills and measurements into an image, as `ch13_photo_mode`
  and `ch13_view_costs` do.

## Summary

- A look is a camera: its render layers decide what it sees, its components how it
  renders. One world can be drawn as a drawing and as a picture at once, with one
  station entity holding the data and children on two layers drawing it.
- Bevy's light has physical units: lux for the sun, lumens for lamps, nits for glowing
  surfaces. A diffuse emitter of area $A$ and flux $\Phi$ glows at $\Phi / (\pi A)$, so
  one luminaire can be a light for the rasterizer and a surface for the path tracer.
- Exposure (`Exposure`, in $EV_{100}$) and a neutral tone curve (`AgX`) turn physical
  light into an image; automatic exposure (`AutoExposurePlugin`) hides how much light
  there is, which a daylight study needs to see.
- `Atmosphere` draws a physical sky and dims the sun through the air; NOAA's solar
  position, tested against NREL's published example, places the sun for a site and a
  moment.
- Indoors, the rasterizer has no light that bounces: an environment map lights through
  the roof, glossy materials mirror an outdoor sky, rect lights cast no shadows. Light
  probes and lightmaps, made ahead of time, are its answers.
- Each realistic feature costs frame time; on this hall the rect lights and bloom cost
  most, and the presentation several times the drawing. Measure offscreen, or with the
  window in front, and the way the application runs.
- Solari's path tracer renders the light that bounces, on machines with ray-tracing
  hardware, an M3 Mac or newer included. Decide before the app is built, give it meshes
  with UVs and tangents, describe lights as emissive surfaces, and accumulate thousands
  of samples for a still.
- A scan comes in a frame of its own; a similarity transform from three or more
  reference points, not all on one plane, places it, and residuals and leave-one-out
  misses say how well. Splats then draw behind the twin's meshes, cropped where the twin
  draws; their light is baked, and sorting them costs as much as drawing them.

## Exercises

1. **Winter.** Render the day of `ch13_daylight` on 21 December instead of 21 June. How
   far do the sun patches reach into the hall at noon, and which frames are dark with the
   fixed exposure?
   *Hint:* the month and the day are in `SkyClock`'s `time`; CET is UTC+1 in winter.
2. **A hall facing another way.** Turn the hall so that its windows face east, and find
   the hour at which the sun shines deepest into it on 21 June.
   *Hint:* `SkyClock::north` is the direction of geographic north on the floor; for
   windows in the +z wall to face east, north must be +x.
3. **Calibrate the sky.** Find the `INDOOR_SKY` at which the rasterized view's mean
   brightness matches the path-traced one at the same exposure, with the luminaires off.
   Does the same value fit at 09:00 and at 18:00?
   *Hint:* `write_sheet` in `ch13_daylight` computes a mean brightness from read-back
   pixels; the path tracer's camera needs `Exposure { ev100: 9.0 }` for the comparison.
4. **A photo of the board.** Add `PhotoModePlugin` to `ch13_plant_materials` and mark its
   camera as a `PhotoCamera`. What happens to the polycarbonate ball, the lacquer and the
   hazard stripes, and why?
   *Hint:* compare the material fields Solari reads with those the board's samples use.
5. **Quality from the configuration.** Read the presentation's `Quality` and the site's
   latitude and longitude from a configuration file, as Volume 2's twin reads its line.
   *Hint:* Volume 2, Chapter 1 loads TOML files through an asset loader; `Quality` needs
   `serde`'s `Deserialize`.
6. **Your own scan.** Capture a room with a phone, train it into a PLY file (Brush runs
   on a laptop), pick four or more points in it whose positions you have measured, and
   register it with `register`. Which residual is largest, and does leaving it out
   confirm it?
   *Hint:* the crate's viewer, `cargo install bevy_gaussian_splatting`, shows a cloud;
   load it in your program with `asset_server.load` and a `PlanarGaussian3dHandle`.
7. **A lighter cloud.** Build the crate with `sh0` instead of `sh3` and rerun
   `ch13_splat_costs`. What do memory and frame time become, and what does the stand-in
   lose?
   *Hint:* `size_of::<Gaussian3d>()` follows the feature; the stand-in has base colors
   only.
