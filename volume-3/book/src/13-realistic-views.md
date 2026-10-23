# Realistic Views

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
{{#include ../../code/crates/ch13-realistic-views/src/hall.rs:layout}}
```

Every visible thing in the hall is built twice, on two **render layers**. A render
layer is a tag (`RenderLayers`, Volume 1, Chapter 24) that decides which cameras draw
an entity: a camera draws only the entities whose layers intersect its own. Layer 0
holds the hall as it looks, with painted steel, lacquer, glass and luminaires. Layer 1
holds the drawing: a light floor plate, the conveyor as a gray band, and a flat box per
station in its status color.

The station itself is one entity with the data. Its representations are children:

```rust
{{#include ../../code/crates/ch13-realistic-views/src/hall.rs:station}}
```

Both representations read the same status. The drawing's box shows it as a flat
color; the real machine shows it on its stack lamp, a small emissive cylinder on the
control cabinet, as a real machine does:

```rust
{{#include ../../code/crates/ch13-realistic-views/src/hall.rs:show_status}}
```

![The Drill station is one entity with its data; its children draw it, on two render layers. The presentation camera sees layer 0, the engineering camera layer 1, and show_status writes the status into both representations when it changes.](../images/ch13-two-looks.svg)

The cameras differ in two ways: which layer they see, and what they do with the light.
The engineering camera keeps colors as they are. Its materials are unlit, and
`Tonemapping::Linear` applies no tone curve:

```rust
{{#include ../../code/crates/ch13-realistic-views/src/looks.rs:engineering_camera}}
```

> [!NOTE]
> **Changed in 0.20:** `Tonemapping::None` is now a full pass-through, which also skips
> color grading and the deband dither. Code that used `None` to turn the tone curve off
> should use the new `Tonemapping::Linear`, as here.

The presentation camera is a bundle of the components the following sections explain:
high dynamic range, an exposure, a neutral tone curve, the sky, and the sky's light:

```rust
{{#include ../../code/crates/ch13-realistic-views/src/looks.rs:presentation_camera}}
```

`ch13_two_views` puts the two side by side. The presentation camera is Bevy's free
camera (`FreeCamera`, from the `free_camera` cargo feature), and the engineering camera
copies its transform every frame, so both views move together.

```sh
cargo run -p ch13-realistic-views --example ch13_two_views
```

```rust
{{#include ../../code/crates/ch13-realistic-views/examples/ch13_two_views.rs:spawn_cameras}}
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
{{#include ../../code/crates/ch13-realistic-views/src/hall.rs:luminaire}}
```

The diffuser's material sets `emissive_exposure_weight: 1.0`. By default (0.0) an
emissive color is not scaled by the camera's exposure at all, which suits a marker in a
diagram; for a luminaire, the exposure must apply as it applies to every other light, or
a 17,684 nit panel would wash the whole picture out:

```rust
{{#include ../../code/crates/ch13-realistic-views/src/hall.rs:spawn_luminaires}}
```

Two things about rect lights matter here. They need the `area_light_luts` cargo
feature, which this crate turns on with three others it alone needs:

```toml
{{#include ../../code/crates/ch13-realistic-views/Cargo.toml:features}}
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
{{#include ../../code/crates/ch13-realistic-views/src/sky.rs:spawn_sky}}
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
{{#include ../../code/crates/ch13-realistic-views/src/sun.rs:solar_position}}
```

Turning the position into a direction needs to know where north lies in the scene. The
hall's line runs from west to east along x, so north is -z; `SkyClock` holds the site,
the time and that direction, and a system moves the sun's light when the clock changes:

```rust
{{#include ../../code/crates/ch13-realistic-views/src/sun.rs:sun_direction}}
```

```rust
{{#include ../../code/crates/ch13-realistic-views/src/sky.rs:sky_clock}}
```

A formula like this one is easy to get subtly wrong, so it is tested against values
published by someone else. NREL's Solar Position Algorithm, a more precise method, has
a worked example in its paper; NOAA's formulas must agree with it to a few hundredths of
a degree:

```rust
{{#include ../../code/crates/ch13-realistic-views/tests/sun.rs:spa_reference}}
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
{{#include ../../code/crates/ch13-realistic-views/examples/ch13_daylight.rs:spawn_cameras}}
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
{{#include ../../code/crates/ch13-realistic-views/src/hall.rs:plant_materials}}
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
{{#include ../../code/crates/ch13-realistic-views/examples/ch13_plant_materials.rs:samples}}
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
{{#include ../../code/crates/ch13-realistic-views/examples/ch13_plant_materials.rs:decal}}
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
{{#include ../../code/crates/ch13-realistic-views/src/looks.rs:quality}}
```

`ch13_view_costs` measures them. It renders into an image, without a window, adds one
feature after another, renders 120 frames to let pipelines compile and temporal effects
settle, and then times 600 frames. With no display to wait for, the GPU sets the pace:
the CPU can queue only so many frames ahead of it.

```rust
{{#include ../../code/crates/ch13-realistic-views/examples/ch13_view_costs.rs:steps}}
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
{{#include ../../code/crates/ch13-realistic-views/src/photo.rs:support}}
```

The required features are Solari's own list. The adapter's name catches the case the
features miss: Apple's M1 and M2 chips report ray tracing to wgpu, but Solari's scene
exceeds their limits and the renderer fails with validation errors (Bevy issue #26131,
open in October 2026; ray tracing on a Mac needs an M3 or newer). The test documents the
classification:

```rust
{{#include ../../code/crates/ch13-realistic-views/tests/photo.rs:classify_test}}
```

### A scene for rays

The ray-traced scene is separate from the rasterized one. It contains exactly the
entities with `RaytracingMesh3d`, whatever their render layers, so the engineering
drawing, whose boxes would block light, must stay out of it. And it reads exactly four
vertex attributes, position, normal, UV and tangent, from triangle lists with 32-bit
indices. A CAD mesh often has no UVs and no tangents, and 16-bit indices;
`make_ready_for_rays` fills in what is missing:

```rust
{{#include ../../code/crates/ch13-realistic-views/src/photo.rs:ready_for_rays}}
```

The hall's meshes are built ready, through `add_mesh`, which generates tangents, and a
test keeps them so:

```rust
{{#include ../../code/crates/ch13-realistic-views/tests/hall.rs:ready_for_rays_test}}
```

Solari's materials are a subset of `StandardMaterial`: base color, metallic, roughness,
normal map, emissive and reflectance. Transmission, clearcoat and decals are not part of
it in 0.20, so the polycarbonate turns opaque and the lacquer loses its coat. Its light
sources are directional lights, emissive meshes and one environment map; point, spot and
rect lights are not, in 0.20. That is why the luminaires have glowing diffusers of the
right luminance: under the path tracer, they are the light.

### The plugin and the camera

```rust
{{#include ../../code/crates/ch13-realistic-views/src/photo.rs:plugin}}
```

Only two of Solari's plugins are added. The group `SolariPlugins` also contains the
real-time lighting, and that plugin switches every material in the app to deferred
rendering; a camera without a deferred prepass then makes the renderer panic.

```rust
{{#include ../../code/crates/ch13-realistic-views/src/photo.rs:enter_photo_mode}}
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
{{#include ../../code/crates/ch13-realistic-views/examples/ch13_photo_mode.rs:spawn_camera}}
```

The path tracer keeps a running average and restarts only when its camera moves (or
`Pathtracer::reset` is set). Samples taken while the scene is still being uploaded would
stay in that average for good, so the program resets it for the first 30 frames:

```rust
{{#include ../../code/crates/ch13-realistic-views/examples/ch13_photo_mode.rs:accumulate}}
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
