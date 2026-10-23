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

Everything in this chapter is Bevy's own: no third-party crate is needed except for the
last section, on scanned halls, which waits for one.

> [!NOTE]
> **Partly written, 23 October 2026.** The last section, "The scanned hall", needs
> `bevy_gaussian_splatting`, which has no release for Bevy 0.20; it is a plan until the
> crate is released, and it is dropped at Volume 3's cutoff in spring 2027 if the crate
> is still missing. The rest of the chapter is complete.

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
        let long = short.iter().map(|&i| i as u32).collect();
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

> [!NOTE]
> Planned: `bevy_gaussian_splatting` has no Bevy 0.20 release on 23 October 2026. A
> contributor's port with new features (#240, opened on 20 October) is open and blocked,
> and the crate's default features need nightly Rust.

The light and the materials make the twin's own machines look real. Everything else in
the hall, the columns, the cable trays, the pallets, the shift leader's office, is not in
the twin at all, and modeling it never pays. Capturing it does: walk through the hall
with a camera and let software reconstruct what it saw. **Gaussian splatting**
represents the result as millions of small, semi-transparent, colored ellipsoids fitted
to the photographs, which render the captured place from new viewpoints with fine detail
and shiny surfaces. `bevy_gaussian_splatting` loads and draws such clouds next to your
meshes. A splat cloud is a picture, not a model: it has no surfaces to collide with, no
edges to measure, and no idea which blob is a column.

Plan:
- Three representations of a captured hall compared: a laser scanner's point cloud (for
  measurement), a photogrammetry mesh (collisions, Bevy's usual pipeline), Gaussian
  splats (a photorealistic backdrop, not reliably metric).
- From photographs to splats, outside Bevy: overlapping photos or video with steady light
  and no moving people; camera poses from structure from motion (COLMAP); training;
  cleanup; the formats the crate reads (PLY, its own `.gcloud`, SPZ, glTF with
  `KHR_gaussian_splatting`, from the README; check in the 0.20 release). A scan records
  everything the camera saw: clear it with the plant before it leaves the site.
- Loading and rendering: the crate's plugin, the cloud's handle and settings components
  (check the 0.20 names); sorting back to front and its cost per million Gaussians
  (measure); the stable-Rust feature set.
- Registering the scan: a similarity transform (rotation, translation, one scale factor)
  from three or more reference points known in both, with the residual per point; stored
  in the view configuration.
- Splats and meshes together: depth compositing (check), baked light in the scan against
  Bevy's lights in the meshes, cropping the scan where the twin draws its own machines,
  memory and frame time for a hall-sized cloud (measure).
- `ch13_register` (headless): the similarity transform from reference points, with
  residuals; `ch13_scanned_hall` (window): a scanned hall behind the five stations,
  placed through that transform. The scan needs a license that allows redistribution
  with the book.
- When not to use a scan: for measurement and as-built checks (a laser scanner's point
  cloud), collisions and physics (meshes and colliders), halls that change weekly, weak
  GPUs and web targets.

## The twin, version 2

The realistic view is a piece of Volume 3's capstone (Chapter 15). It goes into
`twin2-viz-extras`, the plugins beside Volume 2's `twin2-viz`, since Volume 2's crates
stay as released (decision 30 of the plan). Like the other chapters' pieces, it is built
on the tagged release of Volume 2's twin, so this section describes it.

- **Two looks.** The view's stations get their schematic and presentation children on
  two render layers, as here; the station entity and its status stay Volume 2's.
  Chapter 10's highlights belong to the engineering layer, or to both.
- **A presentation camera plugin** with `Quality` and the camera bundle of this chapter,
  and a lighting section in Volume 3's view configuration: the site's latitude and
  longitude (Chapter 11's site reference), the hall's north, a time of day or "now", and
  the quality level.
- **Station models.** Chapter 7's loaders produce meshes without UVs or tangents;
  `make_ready_for_rays` gives them what Solari needs, and the view configuration gives
  each station type its materials.
- **A still on request.** `twin2-studio` gets a console command that renders the current
  view through the photo mode and saves it, when `probe_ray_tracing` allows it; elsewhere
  it saves the rasterized view.
- **Optionally, the scanned hall** of the previous section, as a backdrop.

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
