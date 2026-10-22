# Chapter 13 · Reality Capture

> [!NOTE]
> **Sketch, 15 October 2026.** Part II, seventh chapter. Builds on Volume 1, Chapters
> 16 (assets) and 18 (rendering, coordinate conventions), and on Chapter 7
> (engineering geometry).
> Crates: `bevy_gaussian_splatting`. Bevy 0.20 status: on 0.19 (8.0.2, 31 August),
> no 0.20 work found. Plan: Sections 5.2, 9.5 and 10.

A twin built from CAD models shows the machines as they were designed, standing in an
empty void. The real hall has columns, cable trays, pallets, a charging station for
the forklifts, the window of the shift leader's office. People recognize a place by
those things, and a twin that shows them is easier to read and easier to trust.
Modeling them by hand never pays. Capturing them does: walk through the hall with a
camera, and let software reconstruct what it saw.

**Gaussian splatting** is the reconstruction technique that made this practical for
real-time views. It represents a scene as millions of small, semi-transparent,
colored ellipsoids, each a 3D Gaussian with a position, a shape, an opacity and a
color that can vary with the viewing direction. The Gaussians are fitted to the
photographs so that rendering them reproduces the photos, and then they can be
rendered from new viewpoints. The result captures fine detail and shiny surfaces that
a photogrammetry mesh blurs, and it renders at interactive frame rates.
`bevy_gaussian_splatting` loads such clouds and draws them in a Bevy camera, next to
your meshes.

A splat cloud is a picture, not a model. It has no surfaces to collide with, no
clean edges to measure and no idea which blob is a column. This chapter puts a
scanned hall behind the twin's machines, aligns the two, and is precise about what
the scan can and cannot be used for.

**In this chapter you will learn:**
- what a Gaussian splat is, and how it differs from a point cloud and a mesh
- how a scan is captured and trained, outside Bevy
- how to load and render a splat cloud with `bevy_gaussian_splatting`
- how to register a scan with the twin's coordinates
- how splats and meshes share a view, and what splats cost
- what a scan must not be used for

## Three ways to capture a hall

| Representation | Made of | Good for | Limits |
|---|---|---|---|
| Point cloud (laser scanner) | colored points | measurement, as-built checks | holes, no surfaces, large files |
| Photogrammetry mesh | triangles and textures | collisions, Bevy's usual pipeline | blurs fine detail, poor on thin and shiny things |
| Gaussian splats | Gaussians with view-dependent color | a photorealistic backdrop | no surfaces, not reliably metric, sorting cost |

## From photographs to splats

Plan:
- Capture: overlapping photos or video, steady light, no moving people or vehicles;
  a shift change or a weekend.
- Camera poses from structure from motion (COLMAP is the usual tool; check current
  options), then training of the Gaussians (the reference implementation of the
  original 2023 paper, nerfstudio, commercial capture apps; check).
- Cleanup: crop the scene, remove floating artifacts, cut out the areas the twin
  models itself.
- Formats the crate reads: PLY, its own `.gcloud`, SPZ, and glTF with the
  `KHR_gaussian_splatting` extension (from the README; check which loaders are in the
  0.20 release); a PLY to gcloud converter is included.

> [!WARNING]
> A scan records everything the camera saw: screens, whiteboards, documents, faces,
> and machines that are a company's competitive edge. Clear the capture with the plant
> before it leaves the site, and crop or blur before sharing.

## Loading and rendering

Plan:
- `GaussianSplattingPlugin`; an entity with a `PlanarGaussian3dHandle` to the loaded
  cloud and `CloudSettings` (from the README; check 0.20 names).
- Sorting: transparent Gaussians must be drawn back to front, and the crate sorts
  them as the camera moves ("temporal depth sorting"); what that costs per million
  Gaussians (measure).
- Stable Rust: the crate's default features need nightly; the book disables
  `nightly_generic_alias` and the default features (from the README; check).
- The crate also lists level of detail, 4D (moving) Gaussians and other formats;
  the chapter uses static clouds only.

## Registering the scan

A scan has coordinates of its own. Its origin is wherever the reconstruction put it,
its axes are often z-up, and its scale is arbitrary, because structure from motion
recovers shape but not size unless something in the scene has a known length. Before
the scan can sit behind the twin, you need the transform that maps scan coordinates
to plant coordinates: a rotation, a translation and one uniform scale factor.

Plan:
- Reference points: three or more points known in both, such as column centers from
  the layout or markers placed on the floor before the capture.
- Solve for the similarity transform and print the residual per point; a residual of
  several centimeters means a bad pair or a distorted scan.
- Apply it as a parent `Transform` over the cloud, the z-up to y-up pattern of
  Volume 1, Chapter 18, and store it in the view configuration (Chapter 7).

## Splats and meshes together

Plan:
- Depth: whether splats and meshes occlude each other correctly (check how the crate
  composites with Bevy's opaque and transparent passes).
- Lighting: the scan has its light baked in; Bevy's lights only affect the meshes.
  Match them roughly, or keep the machines visually distinct on purpose.
- Crop the scan where the twin draws its own machines, so old and live geometry do
  not overlap.
- Cost: GPU memory and frame time for a hall-sized cloud on a laptop (measure).

## The example

Plan:
- `ch13_register` (headless): computes the similarity transform from pairs of
  reference points, prints scale, rotation and residuals.
- `ch13_hall_backdrop` (window): a scanned hall with five station meshes placed
  through that transform; toggles for the scan, a crop box and a reference-point
  overlay. The scan needs a license that allows redistribution with the book.

## The twin, version 2

Plan:
- Optional piece of the capstone (Chapter 15; plan, Section 9.5): a scanned hall as
  the backdrop of the 3D view, added by `twin2-viz-extras` beside `twin2-viz`, which
  stays as released (decision 30).
- The view configuration (Chapter 7) names the cloud file and its registration;
  without them, the view shows the plain floor as before.

## When not to use a scan

Plan:
- Measurement and as-built checks: a laser scanner's point cloud, not splats.
- Collisions and physics: meshes and colliders (Chapter 7, and Volume 2, Chapter 7).
- Halls that change weekly: the scan goes stale and misleads.
- Weak GPUs and web targets: test before promising a scan on an operator panel.

> [!IMPORTANT]
> **Open questions.** `bevy_gaussian_splatting` has no 0.20 work yet. Check after
> its port: the component names, the loaders, the stable-Rust feature set, and how
> splats composite with meshes in depth. Find a sample scan of an industrial interior
> whose license allows redistribution, or capture one. Measure memory and frame time
> before quoting numbers. Fallback (plan, Section 10): the chapter moves to the next
> edition.
