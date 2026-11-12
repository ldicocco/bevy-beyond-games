//! SVG symbols as meshes: Chapter 9's asset loader, copied, as this
//! workspace copies Chapter 7's loaders. `usvg` parses the file and
//! simplifies it to groups and paths, and lyon's tessellator turns the
//! paths into triangles, as Chapter 8's shapes are. The twin keeps no
//! parsed document (it rasterizes nothing), and a symbol's meshes take
//! their symbol's render layers and pickability.
//!
//! A symbol is one mesh for its body and one per *part*: a group whose `id`
//! starts with `part-`, which becomes an entity of its own, so that a system
//! can turn it or tint it. Colors are vertex colors, as in lyon's shapes;
//! with `monochrome`, every color is white and a material's color is the
//! symbol's. What a mesh cannot show (gradients, filters, clipping, masks,
//! images) is drawn approximately or left out, and the asset says which.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext, RenderAssetUsages};
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy_prototype_lyon::prelude::tess;
use serde::{Deserialize, Serialize};
use tess::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, FillVertexConstructor,
    StrokeOptions, StrokeTessellator, StrokeVertex, StrokeVertexConstructor,
    VertexBuffers,
};
use usvg::tiny_skia_path::{self, PathSegment};

use crate::BookFonts;

// ANCHOR: settings
/// How to read one symbol file; a `.meta` file next to it, or
/// `load_builder().with_settings(..)`, can change them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct SymbolSettings {
    /// How far a flattened curve may stray from the true one, in the
    /// drawing's units (SVG pixels). A symbol of 64 units shown 400 pixels
    /// wide magnifies the error about six times.
    pub tolerance: f32,
    /// Every color becomes white, keeping its opacity, so that the color of
    /// each instance's material is the color of the symbol.
    pub monochrome: bool,
}

impl Default for SymbolSettings {
    fn default() -> Self {
        Self {
            tolerance: 0.02,
            monochrome: false,
        }
    }
}
// ANCHOR_END: settings

// ANCHOR: asset
/// A loaded symbol: its meshes, labeled sub-assets of the file
/// (`Body`, `Part/<name>`), and what the loader could not draw as written.
#[derive(Asset, TypePath)]
pub struct VectorSymbol {
    /// The drawing's size, in its own units: one unit is one world unit.
    pub size: Vec2,
    /// Everything outside the parts, centered on the drawing's middle.
    pub body: Handle<Mesh>,
    pub parts: Vec<SymbolPart>,
    pub stats: SymbolStats,
    /// Features drawn approximately or left out, one line each.
    pub approximations: Vec<String>,
}

/// A group whose `id` starts with `part-`: its own mesh, centered on its
/// pivot, the middle of its bounding box, which is where it turns.
#[derive(Clone, Debug)]
pub struct SymbolPart {
    pub name: String,
    pub mesh: Handle<Mesh>,
    /// Where the pivot sits in the symbol, from the drawing's middle.
    pub pivot: Vec2,
}

/// What loading cost and produced.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SymbolStats {
    pub paths: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub parse_ms: f64,
    pub tessellate_ms: f64,
}
// ANCHOR_END: asset

/// The meshes of a symbol before they become assets: what the loader adds,
/// and what tests and measurements look at.
pub struct Tessellated {
    pub size: Vec2,
    pub body: Mesh,
    pub parts: Vec<(String, Vec2, Mesh)>,
    pub stats: SymbolStats,
    pub approximations: Vec<String>,
}

// ANCHOR: parse
/// Parses an SVG document with the given fonts. usvg resolves styles,
/// `use` references and transforms, converts every shape (rectangles,
/// circles, polygons) to a path and every text to glyph outlines, and keeps
/// each `<g>` with its `id`.
pub fn parse(
    bytes: &[u8],
    fonts: Arc<usvg::fontdb::Database>,
) -> Result<usvg::Tree, usvg::Error> {
    let options = usvg::Options {
        fontdb: fonts,
        font_family: crate::FONT_FAMILY.into(),
        ..default()
    };
    usvg::Tree::from_data(bytes, &options)
}
// ANCHOR_END: parse

/// A vertex as lyon's shapes have them: a position and a linear color.
#[derive(Clone, Copy, Debug)]
struct Vertex {
    position: [f32; 2],
    color: [f32; 4],
}

/// Builds vertices of one color.
struct Painted([f32; 4]);

impl FillVertexConstructor<Vertex> for Painted {
    fn new_vertex(&mut self, vertex: FillVertex) -> Vertex {
        Vertex {
            position: vertex.position().to_array(),
            color: self.0,
        }
    }
}

impl StrokeVertexConstructor<Vertex> for Painted {
    fn new_vertex(&mut self, vertex: StrokeVertex) -> Vertex {
        Vertex {
            position: vertex.position().to_array(),
            color: self.0,
        }
    }
}

/// One mesh in the making: the body, or a part with its pivot (in the
/// document's coordinates, y down).
struct Layer {
    name: Option<String>,
    pivot: Vec2,
    buffers: VertexBuffers<Vertex, u32>,
}

impl Layer {
    fn new(name: Option<String>, pivot: Vec2) -> Self {
        Self {
            name,
            pivot,
            buffers: VertexBuffers::new(),
        }
    }
}

struct Builder<'a> {
    settings: &'a SymbolSettings,
    fill: FillTessellator,
    stroke: StrokeTessellator,
    paths: usize,
    notes: BTreeSet<String>,
}

// ANCHOR: tessellate
/// Tessellates every visible path of the document into the body's mesh or
/// a part's, in document order, which is the order they are drawn in.
pub fn tessellate(tree: &usvg::Tree, settings: &SymbolSettings) -> Tessellated {
    let started = Instant::now();
    let size = Vec2::new(tree.size().width(), tree.size().height());
    let mut builder = Builder {
        settings,
        fill: FillTessellator::new(),
        stroke: StrokeTessellator::new(),
        paths: 0,
        notes: BTreeSet::new(),
    };
    let mut body = Layer::new(None, size / 2.0);
    let mut parts = Vec::new();
    builder.walk(tree.root(), 1.0, &mut body, &mut parts);

    let center = size / 2.0;
    let mut stats = SymbolStats {
        paths: builder.paths,
        ..default()
    };
    let mut count = |layer: &Layer| {
        stats.vertices += layer.buffers.vertices.len();
        stats.triangles += layer.buffers.indices.len() / 3;
    };
    count(&body);
    parts.iter().for_each(&mut count);
    stats.tessellate_ms = started.elapsed().as_secs_f64() * 1e3;
    Tessellated {
        size,
        body: to_mesh(&body.buffers),
        parts: parts
            .into_iter()
            .map(|part| {
                // From the document's y-down frame to Bevy's, around the
                // drawing's middle.
                let pivot = Vec2::new(part.pivot.x - center.x, center.y - part.pivot.y);
                (part.name.unwrap_or_default(), pivot, to_mesh(&part.buffers))
            })
            .collect(),
        stats,
        approximations: builder.notes.into_iter().collect(),
    }
}
// ANCHOR_END: tessellate

impl Builder<'_> {
    // ANCHOR: walk
    fn walk(
        &mut self,
        group: &usvg::Group,
        opacity: f32,
        layer: &mut Layer,
        parts: &mut Vec<Layer>,
    ) {
        for node in group.children() {
            match node {
                usvg::Node::Group(g) => {
                    self.check(g);
                    // Group opacity applies to each path: exact as long as
                    // the group's paths do not overlap.
                    let opacity = opacity * g.opacity().get();
                    match g.id().strip_prefix("part-") {
                        Some(name) if layer.name.is_none() => {
                            let pivot = g
                                .abs_bounding_box()
                                .map(|r| {
                                    Vec2::new(
                                        r.x() + r.width() / 2.0,
                                        r.y() + r.height() / 2.0,
                                    )
                                })
                                .unwrap_or(layer.pivot);
                            let mut part = Layer::new(Some(name.to_string()), pivot);
                            self.walk(g, opacity, &mut part, parts);
                            parts.push(part);
                        }
                        _ => self.walk(g, opacity, layer, parts),
                    }
                }
                usvg::Node::Path(path) => self.path(path, opacity, layer),
                // usvg has laid the text out and turned its glyphs into
                // paths, in a group of their own.
                usvg::Node::Text(text) => {
                    self.walk(text.flattened(), opacity, layer, parts)
                }
                usvg::Node::Image(_) => {
                    self.note("an embedded image: left out");
                }
            }
        }
    }

    /// What a group can do that a mesh cannot.
    fn check(&mut self, group: &usvg::Group) {
        if !group.filters().is_empty() {
            self.note("a filter (blur, shadow): left out");
        }
        if group.clip_path().is_some() {
            self.note("a clip path: drawn unclipped");
        }
        if group.mask().is_some() {
            self.note("a mask: drawn unmasked");
        }
        if group.blend_mode() != usvg::BlendMode::Normal {
            self.note("a blend mode: drawn as normal");
        }
    }
    // ANCHOR_END: walk

    fn note(&mut self, what: &str) {
        self.notes.insert(what.to_string());
    }

    // ANCHOR: path
    fn path(&mut self, path: &usvg::Path, opacity: f32, layer: &mut Layer) {
        if !path.is_visible() {
            return;
        }
        self.paths += 1;
        let transform = path.abs_transform();
        match path.paint_order() {
            usvg::PaintOrder::FillAndStroke => {
                self.fill_path(path, transform, opacity, layer);
                self.stroke_path(path, transform, opacity, layer);
            }
            usvg::PaintOrder::StrokeAndFill => {
                self.stroke_path(path, transform, opacity, layer);
                self.fill_path(path, transform, opacity, layer);
            }
        }
    }

    fn fill_path(
        &mut self,
        path: &usvg::Path,
        transform: tiny_skia_path::Transform,
        opacity: f32,
        layer: &mut Layer,
    ) {
        let Some(fill) = path.fill() else { return };
        let color = self.color(fill.paint(), fill.opacity().get() * opacity);
        let rule = match fill.rule() {
            usvg::FillRule::NonZero => tess::FillRule::NonZero,
            usvg::FillRule::EvenOdd => tess::FillRule::EvenOdd,
        };
        let options =
            FillOptions::tolerance(self.settings.tolerance).with_fill_rule(rule);
        let outline = to_lyon(path.data(), transform, layer.pivot);
        let mut output = BuffersBuilder::new(&mut layer.buffers, Painted(color));
        if let Err(error) = self.fill.tessellate_path(&outline, &options, &mut output) {
            warn!("could not fill a path: {error:?}");
        }
    }

    fn stroke_path(
        &mut self,
        path: &usvg::Path,
        transform: tiny_skia_path::Transform,
        opacity: f32,
        layer: &mut Layer,
    ) {
        let Some(stroke) = path.stroke() else { return };
        let color = self.color(stroke.paint(), stroke.opacity().get() * opacity);
        // lyon strokes solid lines; tiny-skia, which usvg brings, cuts a
        // dashed path into its dashes first.
        let dashed = stroke.dasharray().and_then(|dashes| {
            let dash =
                tiny_skia_path::StrokeDash::new(dashes.to_vec(), stroke.dashoffset())?;
            path.data().dash(&dash, 1.0)
        });
        let data = dashed.as_ref().unwrap_or(path.data());
        // A stroke scales with its transform; the mean scale is exact for
        // the uniform scales symbols use.
        let scale = (transform.sx * transform.sy - transform.kx * transform.ky)
            .abs()
            .sqrt();
        let options = StrokeOptions::tolerance(self.settings.tolerance)
            .with_line_width(stroke.width().get() * scale)
            .with_line_cap(match stroke.linecap() {
                usvg::LineCap::Butt => tess::LineCap::Butt,
                usvg::LineCap::Round => tess::LineCap::Round,
                usvg::LineCap::Square => tess::LineCap::Square,
            })
            .with_line_join(match stroke.linejoin() {
                usvg::LineJoin::Miter => tess::LineJoin::Miter,
                usvg::LineJoin::MiterClip => tess::LineJoin::MiterClip,
                usvg::LineJoin::Round => tess::LineJoin::Round,
                usvg::LineJoin::Bevel => tess::LineJoin::Bevel,
            })
            .with_miter_limit(stroke.miterlimit().get().max(1.0));
        let outline = to_lyon(data, transform, layer.pivot);
        let mut output = BuffersBuilder::new(&mut layer.buffers, Painted(color));
        if let Err(error) = self.stroke.tessellate_path(&outline, &options, &mut output)
        {
            warn!("could not stroke a path: {error:?}");
        }
    }
    // ANCHOR_END: path

    // ANCHOR: color
    /// A paint as a linear vertex color. A mesh's color varies only from
    /// vertex to vertex, so a gradient becomes the average of its stops.
    fn color(&mut self, paint: &usvg::Paint, opacity: f32) -> [f32; 4] {
        let (rgb, alpha) = match paint {
            usvg::Paint::Color(c) => (srgb(*c), 1.0),
            usvg::Paint::LinearGradient(g) => {
                self.note("a linear gradient: drawn in the average of its stops");
                average(g.stops())
            }
            usvg::Paint::RadialGradient(g) => {
                self.note("a radial gradient: drawn in the average of its stops");
                average(g.stops())
            }
            usvg::Paint::Pattern(_) => {
                self.note("a pattern: drawn in gray");
                (Vec3::splat(0.5), 1.0)
            }
        };
        let rgb = if self.settings.monochrome {
            Vec3::ONE
        } else {
            rgb
        };
        Color::srgba(rgb.x, rgb.y, rgb.z, alpha * opacity)
            .to_linear()
            .to_f32_array()
    }
    // ANCHOR_END: color
}

fn srgb(color: usvg::Color) -> Vec3 {
    Vec3::new(
        f32::from(color.red),
        f32::from(color.green),
        f32::from(color.blue),
    ) / 255.0
}

fn average(stops: &[usvg::Stop]) -> (Vec3, f32) {
    let n = stops.len().max(1) as f32;
    let rgb = stops.iter().map(|s| srgb(s.color())).sum::<Vec3>() / n;
    let alpha = stops.iter().map(|s| s.opacity().get()).sum::<f32>() / n;
    (rgb, alpha)
}

// ANCHOR: to_lyon
/// A usvg path as a lyon path, through the node's transform, around
/// `origin` and with y up.
fn to_lyon(
    data: &tiny_skia_path::Path,
    transform: tiny_skia_path::Transform,
    origin: Vec2,
) -> tess::path::Path {
    let map = |p: tiny_skia_path::Point| {
        let mut p = p;
        transform.map_point(&mut p);
        tess::math::point(p.x - origin.x, origin.y - p.y)
    };
    let mut builder = tess::path::Path::builder();
    let mut open = false;
    for segment in data.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                if open {
                    builder.end(false);
                }
                builder.begin(map(p));
                open = true;
            }
            PathSegment::LineTo(p) => _ = builder.line_to(map(p)),
            PathSegment::QuadTo(c, p) => {
                _ = builder.quadratic_bezier_to(map(c), map(p))
            }
            PathSegment::CubicTo(c1, c2, p) => {
                _ = builder.cubic_bezier_to(map(c1), map(c2), map(p))
            }
            PathSegment::Close => {
                if open {
                    builder.end(true);
                    open = false;
                }
            }
        }
    }
    if open {
        builder.end(false);
    }
    builder.build()
}
// ANCHOR_END: to_lyon

/// The buffers as a 2D mesh with vertex colors, the layout of lyon's shapes.
fn to_mesh(buffers: &VertexBuffers<Vertex, u32>) -> Mesh {
    let positions: Vec<[f32; 3]> = buffers
        .vertices
        .iter()
        .map(|v| [v.position[0], v.position[1], 0.0])
        .collect();
    let colors: Vec<[f32; 4]> = buffers.vertices.iter().map(|v| v.color).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_indices(Indices::U32(buffers.indices.clone()))
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

/// Why a symbol did not load.
#[derive(Debug, thiserror::Error)]
pub enum SymbolLoadError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid SVG: {0}")]
    Svg(#[from] usvg::Error),
}

// ANCHOR: loader
/// Loads `.svg` files as `VectorSymbol`s.
#[derive(TypePath)]
pub struct SymbolLoader {
    fonts: Arc<usvg::fontdb::Database>,
}

impl AssetLoader for SymbolLoader {
    type Asset = VectorSymbol;
    type Settings = SymbolSettings;
    type Error = SymbolLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        settings: &SymbolSettings,
        load_context: &mut LoadContext<'_>,
    ) -> Result<VectorSymbol, SymbolLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let started = Instant::now();
        let tree = parse(&bytes, self.fonts.clone())?;
        let parse_ms = started.elapsed().as_secs_f64() * 1e3;

        let symbol = tessellate(&tree, settings);
        for note in &symbol.approximations {
            warn!("{}: {note}", load_context.path());
        }
        let body = load_context.add_labeled_asset("Body".to_string(), symbol.body);
        let parts = symbol
            .parts
            .into_iter()
            .map(|(name, pivot, mesh)| SymbolPart {
                mesh: load_context.add_labeled_asset(format!("Part/{name}"), mesh),
                name,
                pivot,
            })
            .collect();
        Ok(VectorSymbol {
            size: symbol.size,
            body,
            parts,
            stats: SymbolStats {
                parse_ms,
                ..symbol.stats
            },
            approximations: symbol.approximations,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["svg"]
    }
}
// ANCHOR_END: loader

// ANCHOR: spawn
/// A symbol placed in the world: the entity gets the symbol's meshes as
/// children once it is loaded, again whenever the file changes (hot
/// reloading), each with a material of its own.
#[derive(Component, Clone, Debug, Default)]
#[require(Transform, Visibility)]
pub struct Symbol(pub Handle<VectorSymbol>);

/// The meshes of a symbol, spawned: which asset version they show.
#[derive(Component, Debug)]
pub struct SymbolSpawned {
    pub body: Entity,
    pub parts: Vec<Entity>,
}

/// On each child: the part's name (`""` for the body) and its material.
#[derive(Component, Clone, Debug)]
pub struct SymbolMesh {
    pub part: String,
    pub material: Handle<ColorMaterial>,
}

#[allow(clippy::type_complexity)]
fn spawn_symbols(
    symbols: Query<(
        Entity,
        &Symbol,
        Option<&SymbolSpawned>,
        Option<&RenderLayers>,
        Option<&Pickable>,
    )>,
    mut events: MessageReader<AssetEvent<VectorSymbol>>,
    assets: Res<Assets<VectorSymbol>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut commands: Commands,
) {
    let changed: Vec<AssetId<VectorSymbol>> = events
        .read()
        .filter_map(|event| match event {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    for (entity, symbol, spawned, layers, pickable) in &symbols {
        let modified = changed.contains(&symbol.0.id());
        if spawned.is_some() && !modified {
            continue;
        }
        let Some(asset) = assets.get(&symbol.0) else {
            continue;
        };
        if let Some(old) = spawned {
            for child in std::iter::once(old.body).chain(old.parts.iter().copied()) {
                commands.entity(child).despawn();
            }
        }
        let mut mesh = |part: &str, mesh: Handle<Mesh>, at: Vec2, z: f32| {
            let material = materials.add(Color::WHITE);
            let mut child = commands.spawn((
                Mesh2d(mesh),
                MeshMaterial2d(material.clone()),
                SymbolMesh {
                    part: part.to_string(),
                    material,
                },
                Transform::from_translation(at.extend(z)),
                ChildOf(entity),
            ));
            // Render layers are not inherited: each mesh takes its
            // symbol's, and its pickability.
            if let Some(layers) = layers {
                child.insert(layers.clone());
            }
            if let Some(pickable) = pickable {
                child.insert(*pickable);
            }
            child.id()
        };
        // Parts go in front of the body, in the order of the file.
        let body = mesh("", asset.body.clone(), Vec2::ZERO, 0.0);
        let parts = asset
            .parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                let z = 0.001 * (i + 1) as f32;
                mesh(&part.name, part.mesh.clone(), part.pivot, z)
            })
            .collect();
        commands
            .entity(entity)
            .insert(SymbolSpawned { body, parts });
    }
}
// ANCHOR_END: spawn

/// The loader, the asset, and the system that spawns symbols' meshes.
pub struct SymbolPlugin;

impl Plugin for SymbolPlugin {
    fn build(&self, app: &mut App) {
        let fonts = app
            .world_mut()
            .get_resource_or_init::<BookFonts>()
            .0
            .clone();
        app.init_asset::<VectorSymbol>()
            .register_asset_loader(SymbolLoader { fonts })
            .add_systems(PostUpdate, spawn_symbols);
    }
}
